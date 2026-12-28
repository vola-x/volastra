//! Starting an extension's process and keeping it from hurting the app:
//! spawn the manifest's program with piped stdio in its own
//! folder, wait for its ready line on a thread (a program that never
//! says it is ready cannot hang the app), say hello, and keep its stderr
//! in the log and its last lines for the message when it stops. Dropping
//! the process kills it; the extension also exits by itself when its
//! stdin closes.

use crate::connection::{CallError, Connection, Incoming};
use crate::manifest::Manifest;
use crate::protocol::{self, HelloParams, HelloResult, PROTOCOL_VERSION, READY_SENTINEL, method};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;

/// How long an extension has to print its ready line and answer hello.
pub const START_TIMEOUT: Duration = Duration::from_secs(20);
/// Lines of its stderr kept for the message when it stops.
const TAIL: usize = 20;

#[derive(Debug, Error)]
pub enum StartError {
    #[error("{0}")]
    Program(crate::manifest::ManifestRule),
    #[error("{}", cad_words::extension::process::could_not_start_program_source(&.program.display(), .source))]
    Spawn {
        program: PathBuf,
        source: std::io::Error,
    },
    #[error("{}", cad_words::extension::process::it_stopped_before_it_was_ready(.tail))]
    Exited { tail: String },
    #[error("{}", cad_words::extension::process::timeout(format!("{:?}", .0)))]
    Timeout(Duration),
    #[error("{}", cad_words::extension::process::protocol(.actual, .expected))]
    Protocol { expected: u32, actual: u32 },
    #[error("{}", cad_words::extension::process::it_did_not_answer_hello_value(.0.text()))]
    Hello(#[from] CallError),
}

impl StartError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            // worded otherwise: as it says itself
            Self::Program(..) => cad_words::Text::verbatim(self.to_string()),
            Self::Spawn { program, source } => {
                cad_words::extension::process::could_not_start_program_source(
                    &program.display(),
                    source,
                )
            }
            Self::Exited { tail } => {
                cad_words::extension::process::it_stopped_before_it_was_ready(tail)
            }
            Self::Timeout(what) => cad_words::extension::process::timeout(format!("{:?}", what)),
            Self::Protocol { expected, actual } => {
                cad_words::extension::process::protocol(actual, expected)
            }
            Self::Hello(what) => {
                cad_words::extension::process::it_did_not_answer_hello_value(what.text())
            }
        }
    }
}

/// How to start one: the environment the host gives it.
#[derive(Clone, Debug)]
pub struct StartOptions {
    pub data_dir: PathBuf,
    /// Recorded runs instead of live ones (harness, tests).
    pub replay: bool,
    pub app_version: String,
    /// What the user told it in Settings (`Manifest::settings`): each
    /// setting's variable and value, set in its environment.
    pub env: Vec<(String, String)>,
}

/// A running extension.
pub struct ExtensionProcess {
    pub connection: Connection,
    pub incoming: crossbeam_channel::Receiver<Incoming>,
    pub hello: HelloResult,
    child: Mutex<Option<Child>>,
    /// The last lines it wrote to stderr.
    tail: Arc<Mutex<VecDeque<String>>>,
}

impl ExtensionProcess {
    /// Starts the extension and says hello. Blocks up to
    /// [`START_TIMEOUT`]: call it off the UI thread.
    pub fn start(manifest: &Manifest, options: &StartOptions) -> Result<Self, StartError> {
        let (program, args) = manifest.command_line().map_err(StartError::Program)?;
        let _ = std::fs::create_dir_all(&options.data_dir);
        log::info!(
            "starting extension {}: {} {}",
            manifest.id,
            program.display(),
            args.join(" ")
        );
        let mut command = Command::new(&program);
        if crate::host::packaged_dir().is_some() {
            // a packaged app's files are read-only (on macOS sealed by its
            // signature): an extension's Python writes no bytecode there.
            // One started with `-I` (Flow) ignores this: `macos.sh`
            // compiles the extensions' Python instead
            command.env("PYTHONDONTWRITEBYTECODE", "1");
        }
        // Windows: Python is a console program and the app has no console, so
        // each extension would open a console window of its own; it runs
        // without one, and what it starts shares that (cad-app's main.rs)
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .args(&args)
            .current_dir(&manifest.dir)
            .env(protocol::env::PROTOCOL, PROTOCOL_VERSION.to_string())
            .env(protocol::env::DATA, &options.data_dir)
            .env(
                protocol::env::REPLAY,
                if options.replay { "1" } else { "0" },
            )
            .env("PYTHONUNBUFFERED", "1")
            .envs(options.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| StartError::Spawn {
                program: program.clone(),
                source,
            })?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");

        let tail = Arc::new(Mutex::new(VecDeque::new()));
        {
            let tail = Arc::clone(&tail);
            let id = manifest.id.clone();
            std::thread::Builder::new()
                .name(format!("extension-{id}-stderr"))
                .spawn(move || {
                    for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                        log::info!(target: "cad::extension", "{id}: {line}");
                        let mut t = tail.lock();
                        if t.len() == TAIL {
                            t.pop_front();
                        }
                        t.push_back(line);
                    }
                })
                .expect("spawn stderr thread");
        }

        // the ready line, on a thread so a silent program cannot hang us
        let (ready_tx, ready_rx) = crossbeam_channel::bounded(1);
        std::thread::Builder::new()
            .name(format!("extension-{}-ready", manifest.id))
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                let result = wait_for_ready(&mut reader);
                let _ = ready_tx.send(result.map(|v| (v, reader)));
            })
            .expect("spawn ready thread");
        let tail_text = |tail: &Arc<Mutex<VecDeque<String>>>| {
            let t = tail.lock();
            if t.is_empty() {
                String::new()
            } else {
                format!(": {}", t.iter().cloned().collect::<Vec<_>>().join("\n"))
            }
        };
        let (version, reader) = match ready_rx.recv_timeout(START_TIMEOUT) {
            Ok(Ok(ok)) => ok,
            Ok(Err(())) => {
                let _ = child.wait();
                // its last words reach the tail a moment after it exits
                std::thread::sleep(Duration::from_millis(50));
                return Err(StartError::Exited {
                    tail: tail_text(&tail),
                });
            }
            Err(_) => {
                let _ = child.kill();
                return Err(StartError::Timeout(START_TIMEOUT));
            }
        };
        if version != PROTOCOL_VERSION {
            let _ = child.kill();
            return Err(StartError::Protocol {
                expected: PROTOCOL_VERSION,
                actual: version,
            });
        }
        let (connection, incoming, _) = Connection::new(Box::new(reader), Box::new(stdin));
        let hello = futures::executor::block_on(connection.call(
            method::HELLO,
            HelloParams {
                protocol: PROTOCOL_VERSION,
                app: cad_brand::APP.into(),
                app_version: options.app_version.clone(),
                data_dir: options.data_dir.display().to_string(),
                replay: options.replay,
            },
        ))
        .and_then(|r| r.parse::<HelloResult>());
        let hello = match hello {
            Ok(h) => h,
            Err(e) => {
                let _ = child.kill();
                return Err(StartError::Hello(e));
            }
        };
        log::info!(
            "extension {} ready: {} {}",
            manifest.id,
            hello.name,
            hello.version
        );
        Ok(Self {
            connection,
            incoming,
            hello,
            child: Mutex::new(Some(child)),
            tail,
        })
    }

    /// Its last stderr lines, for saying why it stopped.
    pub fn last_words(&self) -> Vec<String> {
        self.tail.lock().iter().cloned().collect()
    }

    /// Whether the process is still there.
    pub fn alive(&self) -> bool {
        match self.child.lock().as_mut() {
            Some(c) => matches!(c.try_wait(), Ok(None)),
            None => false,
        }
    }

    /// Asks it to shut down, gives it `grace`, then kills it.
    pub fn stop(&self, grace: Duration) {
        let asked = self
            .connection
            .call(method::SHUTDOWN, serde_json::json!({}));
        let deadline = std::time::Instant::now() + grace;
        drop(asked);
        let mut child = self.child.lock();
        if let Some(c) = child.as_mut() {
            while std::time::Instant::now() < deadline {
                if matches!(c.try_wait(), Ok(Some(_))) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = c.kill();
            let _ = c.wait();
        }
        *child = None;
    }

    /// Kills it at once (a test's crash, a hang).
    pub fn kill(&self) {
        if let Some(c) = self.child.lock().as_mut() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for ExtensionProcess {
    fn drop(&mut self) {
        if let Some(c) = self.child.get_mut().as_mut() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Reads lines until the ready line; its protocol version. `Err` when
/// the stream ends first.
fn wait_for_ready<R: BufRead>(reader: &mut R) -> Result<u32, ()> {
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return Err(()),
            Ok(_) => {}
        }
        let text = line.trim_end();
        if let Some(rest) = text.strip_prefix(READY_SENTINEL) {
            return rest.trim().parse().map_err(|_| ());
        }
        log::info!(target: "cad::extension", "before ready: {text}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn the_ready_line_follows_any_chatter() {
        let mut r = Cursor::new(b"hello there\nEXTENSION_READY 2\n\x01\x02".to_vec());
        assert_eq!(wait_for_ready(&mut r), Ok(2));
        let mut rest = Vec::new();
        std::io::Read::read_to_end(&mut r, &mut rest).unwrap();
        assert_eq!(rest, vec![1, 2]);
        assert_eq!(
            wait_for_ready(&mut Cursor::new(b"no line".to_vec())),
            Err(())
        );
    }
}
