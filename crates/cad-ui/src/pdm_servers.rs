//! The PDM servers running on this computer (the user sees when more than
//! one runs, the app uses one that speaks its own version of the API when
//! there is one, and the others are stopped from the app). Before, a
//! server days old, a test's and another build's could each answer at this
//! computer's address in turn, every app all green against whichever it
//! found.
//!
//! Found by what listens: every process of the app's or the PDM's
//! listening on this computer, and whatever listens on the PDM's own
//! ports (7341 to 7360), is asked for its hello; those that answer as
//! the PDM are its servers. Then each says what runs it: a server program
//! of its own (`imbrex-server`: stopped as a service manager would), or an
//! app running one inside itself (a script's or a test's, in a
//! harness build alone: stopping it quits that run). Looked for at launch, every two minutes, and whenever
//! Settings › the PDM shows or checks. Unix only. No GPUI.

use crate::app_state::AppState;
use crate::pdm_link::{Server, http};
use crate::pdm_state::{Link, server_url};
use crate::pdm_worker::Apply;
use cad_brand::PDM;
use cad_words::ui::pdm_servers as words;
use futures::FutureExt as _;
use pdm_protocol::{Hello, PROTOCOL};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The PDM's own ports: where a server on this computer listens when one
/// is free (`imbrex-server`'s own port and the next 19).
#[cfg_attr(not(unix), allow(dead_code))] // asked of `lsof` and `ps`: macOS and Linux
const PORTS: std::ops::RangeInclusive<u16> = 7341..=7360;
/// How long a listener has to answer as the PDM.
const ASKED: Duration = Duration::from_millis(1500);
/// How often the app looks again by itself.
const EVERY: Duration = Duration::from_secs(120);

/// A PDM server running on this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub pid: u32,
    /// Where it listens, as an address Settings takes (`127.0.0.1:7341`).
    pub listen: String,
    /// What it said of itself.
    pub hello: Hello,
    /// Its program, when the system says.
    pub exe: Option<PathBuf>,
    /// Its program was deleted after it started (a worktree removed): it
    /// can run on, but never start again.
    pub gone: bool,
    pub runs: Runs,
}

/// What runs a server, and so how it is stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
    /// A server program of its own: asked to stop as a service manager
    /// would (SIGTERM), its database stopped with it.
    Program,
    /// Inside another copy of the app (a script's or a test's run): stopping it
    /// quits that app.
    App,
    /// Inside this app (the harness's, a test's).
    ThisApp,
    /// Another program: stopped where it was started, not from here.
    Other,
}

impl Found {
    /// It stays until stopped: not a scripted or test run's, which goes
    /// when its run ends. Only these make "more than one" (Settings'
    /// warning, the status bar, the question by itself): an agent's test
    /// running a minute's server is no reason to ask.
    pub fn lasting(&self) -> bool {
        matches!(self.runs, Runs::Program | Runs::Other)
    }

    /// It speaks this app's version of the API.
    pub fn ours(&self) -> bool {
        self.hello.protocol == PROTOCOL
    }

    /// Its organisation's name, or what it is when it has none.
    pub fn org(&self) -> String {
        match &self.hello.org {
            Some(o) => o.name.clone(),
            None if self.hello.set_up => words::A_SERVER_OF_SEVERAL_ORGANISATIONS.text().into(),
            None => words::NOT_SET_UP_YET.text().into(),
        }
    }

    /// What runs it, in words.
    pub fn how(&self) -> String {
        let program = || {
            self.exe.as_deref().map_or(String::new(), |e| {
                let gone = if self.gone {
                    words::SINCE_DELETED.text()
                } else {
                    ""
                };
                words::from_home_relative_gone(&gone, &(crate::file_views::home_relative(e)))
                    .to_string()
            })
        };
        match self.runs {
            Runs::Program => {
                words::a_server_program_process_pid_program(&self.pid, &program()).to_string()
            }
            Runs::App => words::inside_a_volastra_run_by_a(&self.pid).to_string(),
            Runs::ThisApp => words::INSIDE_THIS_VOLASTRA.text().into(),
            Runs::Other => words::home_relative_process_pid(
                &(self.exe.as_deref().map_or(
                    words::ANOTHER_PROGRAM.text().to_owned(),
                    crate::file_views::home_relative,
                )),
                &self.pid,
            )
            .to_string(),
        }
    }

    /// What it is, in a line under its name: its API, when it was built,
    /// and what runs it.
    pub fn facts(&self, now: i64) -> String {
        let mut words = vec![if self.ours() {
            words::api_protocol(&self.hello.protocol).to_string()
        } else {
            words::api_protocol_not_this_volastras_protocol2(&self.hello.protocol, &PROTOCOL)
                .to_string()
        }];
        match self.hello.build {
            Some(b) => {
                let ms = b.built_ms.min(i64::MAX as u64) as i64;
                words.push(
                    words::built_now_ms(
                        &(crate::pdm_time::clock(ms)),
                        &(crate::pdm_time::day(ms, now)),
                    )
                    .to_string(),
                );
            }
            // a server from before builds were said
            None => words.push(words::AN_OLDER_BUILD.text().into()),
        }
        words.push(self.how());
        words.join(cad_words::app::CLAUSE_SEPARATOR.text())
    }

    /// What stopping it does, as the question says it.
    pub fn stopping_does(&self) -> &'static str {
        match self.runs {
            Runs::Program => words::STOPPED_ITS_DATABASE_WITH_IT.text(),
            Runs::App => words::QUITS_THAT_VOLASTRA.text(),
            Runs::ThisApp => words::STOPPED.text(),
            Runs::Other => words::NOT_VOLASTRAS_STOP_IT_WHERE_IT.text(),
        }
    }
}

/// The question that asks to stop the servers but the one app uses.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// More than one runs: Keep Them Running, or Stop the Others.
    Ask,
    /// These are being stopped.
    Stopping(Vec<u32>),
    /// These would not stop, each with why.
    Failed(Vec<(u32, cad_words::Text)>),
}

/// The servers on this computer, as last looked.
#[derive(Debug, Default)]
pub struct Servers {
    pub list: Vec<Found>,
    /// Being looked for now.
    pub looking: bool,
    /// When they were last looked for.
    pub(crate) looked: Option<Instant>,
    /// The question, open.
    pub ask: Option<Ask>,
    /// The lasting servers the user kept running (Keep Them Running): not
    /// asked about again until another starts.
    pub(crate) kept: BTreeSet<u32>,
    /// Servers being stopped one at a time (each row's Stop).
    pub stopping: BTreeSet<u32>,
    /// What the question's last button was refused, said in it (its scrim
    /// hides the status bar).
    pub error: Option<cad_words::Text>,
    /// A script's stand-ins (`debug.pdm_servers`), found in place of
    /// what runs here and never signalled.
    pub(crate) debug: Option<Vec<Found>>,
    /// A script looks at what really runs here (`debug.pdm_servers
    /// {"here": true}`), and stops none of it.
    pub(crate) peek: bool,
}

impl Servers {
    /// Those that stay until stopped.
    pub fn lasting(&self) -> impl Iterator<Item = &Found> {
        self.list.iter().filter(|f| f.lasting())
    }

    /// More than one stays running here: said in Settings and the status
    /// bar, and asked about.
    pub fn too_many(&self) -> bool {
        self.lasting().count() > 1
    }
}

/// `host:port` of an address however it is typed (`http://` or not, a
/// trailing `/`).
fn authority(typed: &str) -> Option<String> {
    Server::parse(&server_url(typed))
        .ok()
        .map(|s| s.authority())
}

/// Whether `listen` (`127.0.0.1:7341`) is the server Settings has typed:
/// the same port on this computer, however its host is written.
pub fn is_address(listen: &str, typed: &str) -> bool {
    let (Some(listen), Some(typed)) = (authority(listen), authority(typed)) else {
        return false;
    };
    let local = |h: &str| {
        matches!(
            h.trim_start_matches('[').trim_end_matches(']'),
            "127.0.0.1" | "localhost" | "::1" | "0.0.0.0" | "::" | "*"
        )
    };
    let split = |a: &str| {
        a.rsplit_once(':')
            .map(|(h, p)| (h.to_owned(), p.to_owned()))
    };
    match (split(&listen), split(&typed)) {
        (Some((h1, p1)), Some((h2, p2))) => p1 == p2 && (h1 == h2 || (local(&h1) && local(&h2))),
        _ => false,
    }
}

/// What `lsof -F pcn` says listens: each process's id and name, and each
/// address it listens on.
#[cfg_attr(not(unix), allow(dead_code))] // asked of `lsof` and `ps`: macOS and Linux
fn parse_lsof(text: &str) -> Vec<(u32, String, String)> {
    let mut out = Vec::new();
    let (mut pid, mut name) = (None, String::new());
    for line in text.lines() {
        let (tag, rest) = line.split_at(line.len().min(1));
        match tag {
            "p" => {
                pid = rest.parse().ok();
                name.clear();
            }
            "c" => name = rest.to_owned(),
            "n" => {
                if let Some(pid) = pid {
                    out.push((pid, name.clone(), rest.to_owned()));
                }
            }
            _ => {}
        }
    }
    out
}

/// The address to ask a listener at (`*:7341` → `127.0.0.1:7341`): one
/// of the app's or the PDM's, or on the PDM's ports.
#[cfg_attr(not(unix), allow(dead_code))] // asked of `lsof` and `ps`: macOS and Linux
fn worth_asking(command: &str, address: &str) -> Option<String> {
    let (host, port) = address.rsplit_once(':')?;
    let port: u16 = port.parse().ok()?;
    // the app's programs and the server's, as `lsof` cuts them short
    let name = command.to_ascii_lowercase();
    let ours = cad_brand::APP_PROGRAMS
        .iter()
        .chain([&cad_brand::PDM_ID])
        .any(|p| name.starts_with(p));
    if !(ours || PORTS.contains(&port)) {
        return None;
    }
    let host = match host {
        "*" | "0.0.0.0" | "[::]" => "127.0.0.1",
        h => h,
    };
    Some(format!("{host}:{port}"))
}

/// What runs process `pid`, from its program.
fn runs(pid: u32, me: u32, exe: Option<&Path>) -> Runs {
    let name = exe
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if pid == me {
        Runs::ThisApp
    } else if name == cad_brand::SERVER_PROGRAM {
        Runs::Program
    } else if cad_brand::APP_PROGRAMS.iter().any(|p| name.starts_with(p)) {
        Runs::App
    } else {
        Runs::Other
    }
}

/// A server's program from its command line: its first word.
#[cfg_attr(not(unix), allow(dead_code))] // asked of `lsof` and `ps`: macOS and Linux
fn parse_command(command: &str) -> Option<PathBuf> {
    command.split_whitespace().next().map(PathBuf::from)
}

/// Process `pid`'s program as `ps` says its command line.
#[cfg(unix)]
fn command_of(pid: u32) -> Option<PathBuf> {
    std::process::Command::new("/bin/ps")
        .args(["-o", "command=", "-p", &pid.to_string()])
        .output()
        .ok()
        .and_then(|out| parse_command(&String::from_utf8_lossy(&out.stdout)))
}

/// The listeners worth asking, as `lsof` says.
#[cfg(unix)]
fn listening() -> Vec<(u32, String)> {
    let lsof = ["/usr/sbin/lsof", "/usr/bin/lsof"]
        .into_iter()
        .find(|p| Path::new(p).exists())
        .unwrap_or("lsof");
    let Ok(out) = std::process::Command::new(lsof)
        .args(["-nP", "-iTCP", "-sTCP:LISTEN", "-F", "pcn"])
        .output()
    else {
        return Vec::new();
    };
    let mut seen = BTreeSet::new();
    parse_lsof(&String::from_utf8_lossy(&out.stdout))
        .into_iter()
        .filter_map(|(pid, command, address)| worth_asking(&command, &address).map(|a| (pid, a)))
        .filter(|x| seen.insert(x.clone()))
        .collect()
}

#[cfg(not(unix))]
fn listening() -> Vec<(u32, String)> {
    Vec::new()
}

#[cfg(not(unix))]
fn command_of(_: u32) -> Option<PathBuf> {
    None
}

/// The PDM servers running on this computer, by address.
async fn look() -> Vec<Found> {
    let listeners = tokio::task::spawn_blocking(listening)
        .await
        .unwrap_or_default();
    let asked = listeners.into_iter().map(|(pid, listen)| async move {
        let server = Server::parse(&format!("http://{listen}")).ok()?;
        let hello = tokio::time::timeout(ASKED, http::hello(&server))
            .await
            .ok()?
            .ok()?;
        Some((pid, listen, hello))
    });
    let heard: Vec<_> = futures::future::join_all(asked)
        .await
        .into_iter()
        .flatten()
        .collect();
    if heard.is_empty() {
        return Vec::new();
    }
    tokio::task::spawn_blocking(move || {
        let me = std::process::id();
        let mut found: Vec<Found> = heard
            .into_iter()
            .map(|(pid, listen, hello)| {
                // a program deleted since it started is not said by the
                // system: as it was started, then
                let exe = crate::pdm_others::program(pid).or_else(|| command_of(pid));
                Found {
                    gone: exe
                        .as_deref()
                        .is_some_and(|e| e.is_absolute() && !e.exists()),
                    runs: runs(pid, me, exe.as_deref()),
                    pid,
                    listen,
                    hello,
                    exe,
                }
            })
            .collect();
        found.sort_by(|a, b| a.listen.cmp(&b.listen));
        found
    })
    .await
    .unwrap_or_default()
}

/// Stops the server `f` as what runs it allows: a program or another
/// copy of the app asked to stop (SIGTERM), waited for, and a
/// server program that will not made to. Why not, if it is still running.
#[cfg(unix)]
fn stop(f: &Found) -> Result<(), cad_words::Text> {
    use crate::pdm_others::alive;
    let wait = |within: Duration| {
        let until = Instant::now() + within;
        while alive(f.pid) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        !alive(f.pid)
    };
    let term = || {
        // SAFETY: kill has no memory preconditions; the pid was found
        // listening a moment ago and is checked for being the app's or
        // the PDM's by what runs it
        unsafe { libc::kill(f.pid as libc::pid_t, libc::SIGTERM) };
    };
    match f.runs {
        Runs::Program => {
            term();
            // it finishes its requests and stops its Postgres: seconds
            if wait(Duration::from_secs(25)) {
                return Ok(());
            }
            // SAFETY: as above
            unsafe { libc::kill(f.pid as libc::pid_t, libc::SIGKILL) };
            if wait(Duration::from_secs(3)) {
                Ok(())
            } else {
                Err(words::IT_WOULD_NOT_STOP.into())
            }
        }
        Runs::App => {
            term();
            if wait(Duration::from_secs(8)) {
                Ok(())
            } else {
                Err(words::THAT_VOLASTRA_IS_STILL_OPEN_IT.into())
            }
        }
        Runs::ThisApp => Ok(()),
        Runs::Other => Err(words::IT_IS_NOT_VOLASTRAS_STOP_IT.into()),
    }
}

#[cfg(not(unix))]
fn stop(_: &Found) -> Result<(), cad_words::Text> {
    Err(words::STOPPING_SERVERS_IS_BUILT_FOR_MACOS.into())
}

impl AppState {
    /// Looks for the servers on this computer, off the UI thread; `may_ask`
    /// lets the question open by itself if more than one runs that the
    /// user has not kept. Only the app itself looks: scripts and tests have
    /// stand-ins (`debug.pdm_servers`), never this computer's.
    pub(crate) fn pdm_servers_look(&mut self, may_ask: bool) {
        let s = &mut self.pdm.servers;
        if s.looking {
            return;
        }
        if let Some(list) = s.debug.clone() {
            s.looked = Some(Instant::now());
            return self.pdm_servers_found(list, may_ask);
        }
        if !(self.pdm.helpers || s.peek) || self.pdm.queue.maker {
            return;
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        let s = &mut self.pdm.servers;
        s.looking = true;
        s.looked = Some(Instant::now());
        w.spawn_any(move |_| {
            async move {
                let found = look().await;
                Box::new(move |s: &mut AppState| {
                    s.pdm.servers.looking = false;
                    s.pdm_servers_found(found, may_ask);
                }) as Apply
            }
            .boxed()
        });
    }

    /// Every two minutes, while the PDM is on: a server started since
    /// (another build's Set Up, one run by hand) is seen without opening
    /// Settings.
    pub(crate) fn pdm_servers_tick(&mut self) {
        if !self.pdm.on() || self.pdm.servers.debug.is_some() {
            return;
        }
        if self
            .pdm
            .servers
            .looked
            .is_some_and(|at| at.elapsed() >= EVERY)
        {
            self.pdm_servers_look(true);
        }
    }

    /// What a look found: kept, the app moved to a server of its own
    /// version when the one it uses speaks another and the same
    /// organisation runs here at its version, and the question asked when
    /// more than one stays running that the user has not kept.
    fn pdm_servers_found(&mut self, found: Vec<Found>, may_ask: bool) {
        let s = &mut self.pdm.servers;
        s.list = found;
        let alive: BTreeSet<u32> = s.list.iter().map(|f| f.pid).collect();
        s.stopping.retain(|p| alive.contains(p));
        self.pdm_servers_same_version();
        let s = &mut self.pdm.servers;
        let lasting: BTreeSet<u32> = s.lasting().map(|f| f.pid).collect();
        if s.ask == Some(Ask::Ask) && lasting.len() < 2 {
            s.ask = None;
        }
        if may_ask && s.ask.is_none() && lasting.len() > 1 && !lasting.is_subset(&s.kept) {
            s.ask = Some(Ask::Ask);
        }
    }

    /// The server Settings has typed among those found.
    pub fn pdm_server_in_use(&self) -> Option<&Found> {
        let typed = &self.settings.pdm.server;
        self.pdm
            .servers
            .list
            .iter()
            .find(|f| is_address(&f.listen, typed))
    }

    /// Servers here of this app's version that app could use in
    /// place of the one it does: lasting ones (or this app's own), set
    /// up, the one in use left out.
    pub fn pdm_servers_of_ours(&self) -> Vec<&Found> {
        let typed = &self.settings.pdm.server;
        self.pdm
            .servers
            .list
            .iter()
            .filter(|f| f.lasting() || f.runs == Runs::ThisApp)
            .filter(|f| f.ours() && f.hello.set_up && !is_address(&f.listen, typed))
            .collect()
    }

    /// At the least, the app uses a server of its own version when one
    /// is here: the server it uses speaking
    /// another, one here at its version that is the same organisation as
    /// this computer signed in to (by its id, or its name from a server
    /// that does not say it) is used in its place, and said. One of
    /// another organisation is only offered (Settings, the version card):
    /// moving to it would be another PDM altogether.
    fn pdm_servers_same_version(&mut self) {
        // the one in use, as found here (once moved, the one moved to:
        // never on to another); one not here, as the link last heard it
        let theirs = match self.pdm_server_in_use() {
            Some(f) => !f.ours(),
            None => matches!(self.pdm.link, Link::Mismatch { .. }),
        };
        if !theirs {
            return;
        }
        let Some(org) = self.settings.pdm.me.as_ref().map(|m| m.org.clone()) else {
            return;
        };
        let same = |f: &&Found| {
            f.hello.org.as_ref().is_some_and(|o| match o.id {
                Some(id) => id == org.id,
                None => o.name == org.name,
            })
        };
        let mut ours: Vec<&Found> = self
            .pdm_servers_of_ours()
            .into_iter()
            .filter(same)
            .collect();
        // this computer's service first, then the newest build
        ours.sort_by_key(|f| {
            (
                f.runs != Runs::Program,
                std::cmp::Reverse(f.hello.build.map_or(0, |b| b.built_ms)),
            )
        });
        let Some(to) = ours.first().map(|f| f.listen.clone()) else {
            return;
        };
        let from = self.settings.pdm.server.trim().to_owned();
        log::info!("{PDM}: {from} speaks another version; using {to}, which speaks {PROTOCOL}");
        if let Err(e) = self.pdm_setting("pdm.server", &Value::String(to.clone())) {
            log::warn!("{PDM}: could not move to {to}: {e}");
            return;
        }
        self.pdm_versions_match();
        self.say_status(
            words::the_imbrex_server_at_from_uses(&from, &org.name, &to),
            false,
        );
    }

    /// `pdm.servers`: `{}` (or `"what": "open"`) looks and asks about
    /// those but the one in use; `look` looks again; `stop` with `pid`
    /// stops one; `stop_others` stops all but the one in use; `use` with
    /// `listen` makes Settings use that one; `keep` closes the question,
    /// those running kept.
    pub(crate) fn pdm_servers(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let r = self.pdm_servers_run(args);
        self.pdm.servers.error = match (&r, &self.pdm.servers.ask) {
            (Err(e), Some(_)) => Some(e.clone()),
            _ => None,
        };
        r
    }

    fn pdm_servers_run(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let what = args.get("what").and_then(Value::as_str).unwrap_or("open");
        match what {
            "open" => {
                self.pdm.servers.ask = Some(Ask::Ask);
                self.pdm_servers_look(false);
                Ok(())
            }
            "look" => {
                self.pdm_servers_look(false);
                Ok(())
            }
            "keep" => {
                let s = &mut self.pdm.servers;
                s.kept = s.lasting().map(|f| f.pid).collect();
                s.ask = None;
                Ok(())
            }
            "use" => {
                let listen = args
                    .get("listen")
                    .and_then(Value::as_str)
                    .ok_or(cad_words::Text::from(
                        words::PDM_SERVERS_USE_WHICH_SERVER_LISTEN,
                    ))?
                    .to_owned();
                if !self.pdm.servers.list.iter().any(|f| f.listen == listen) {
                    return Err(words::no_imbrex_server_runs_at_listen(&listen));
                }
                self.pdm_versions_match();
                self.pdm_setting("pdm.server", &Value::String(listen))
            }
            "stop" => {
                let pid = args
                    .get("pid")
                    .and_then(Value::as_u64)
                    .ok_or(cad_words::Text::from(
                        words::PDM_SERVERS_STOP_WHICH_SERVER_PID,
                    ))? as u32;
                let f = self
                    .pdm
                    .servers
                    .list
                    .iter()
                    .find(|f| f.pid == pid)
                    .cloned()
                    .ok_or(cad_words::Text::from(words::THAT_SERVER_IS_NOT_RUNNING_NOW))?;
                self.pdm_servers_stop(vec![f], false)
            }
            "stop_others" => {
                let typed = self.settings.pdm.server.clone();
                if self.pdm_server_in_use().is_none() {
                    return Err(words::no_server_here_answers_at_typed(&typed.trim()));
                }
                let others: Vec<Found> = self
                    .pdm
                    .servers
                    .list
                    .iter()
                    .filter(|f| !is_address(&f.listen, &typed) && f.runs != Runs::Other)
                    .cloned()
                    .collect();
                if others.is_empty() {
                    self.pdm.servers.ask = None;
                    return Ok(());
                }
                self.pdm_servers_stop(others, true)
            }
            other => Err(words::pdm_servers_no_other(&other)),
        }
    }

    /// Stops `these`, off the UI thread, then looks again; `asked`, from
    /// the question, which says how it went.
    fn pdm_servers_stop(&mut self, these: Vec<Found>, asked: bool) -> Result<(), cad_words::Text> {
        if self.pdm.servers.peek {
            return Err(words::A_SCRIPT_ONLY_LOOKS_AT_THE.into());
        }
        if let Some(f) = these.iter().find(|f| f.runs == Runs::Other) {
            return Err(words::the_server_at_listen_is_not(&f.listen));
        }
        let pids: Vec<u32> = these.iter().map(|f| f.pid).collect();
        let s = &mut self.pdm.servers;
        if pids.iter().any(|p| s.stopping.contains(p)) {
            return Ok(());
        }
        s.stopping.extend(pids.iter().copied());
        if asked {
            s.ask = Some(Ask::Stopping(pids.clone()));
        }
        // stand-ins: gone at once, nothing signalled
        if let Some(d) = self.pdm.servers.debug.as_mut() {
            d.retain(|f| !pids.contains(&f.pid));
            self.pdm_servers_stopped(Vec::new(), pids.len(), asked);
            return Ok(());
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        let n = these.len();
        w.spawn_any(move |_| {
            async move {
                let failed = tokio::task::spawn_blocking(move || {
                    // one at a time: each waits for its own to go
                    these
                        .iter()
                        .filter(|f| f.runs != Runs::ThisApp)
                        .filter_map(|f| stop(f).err().map(|why| (f.pid, why)))
                        .collect::<Vec<_>>()
                })
                .await
                .unwrap_or_default();
                Box::new(move |s: &mut AppState| s.pdm_servers_stopped(failed, n, asked)) as Apply
            }
            .boxed()
        });
        Ok(())
    }

    /// Stopping ended, `failed` still running: said, and looked again.
    fn pdm_servers_stopped(&mut self, failed: Vec<(u32, cad_words::Text)>, n: usize, asked: bool) {
        let s = &mut self.pdm.servers;
        s.stopping.clear();
        let stopped = n - failed.len();
        if asked {
            s.ask = (!failed.is_empty()).then(|| Ask::Failed(failed.clone()));
        }
        if stopped > 0 {
            self.say_status(
                words::stopped_imbrex_servers_on_this_computer(&stopped),
                false,
            );
        }
        if let Some((_, why)) = failed.first().filter(|_| !asked) {
            self.pdm_say_failed(words::the_imbrex_server_was_not_stopped(why.clone()));
        }
        self.pdm_servers_look(false);
        // the one in use may have been among them
        let _ = self.pdm_check_server();
    }

    /// `debug.pdm_servers {"servers": [{pid, listen?, protocol?, org?,
    /// set_up?, built_ms?, exe?, gone?, runs?}]}` (scripts): stand-ins
    /// for the servers on this computer, found as if they ran here and
    /// never signalled (one without `listen` at Settings' address, the
    /// script's own server's); the question asked as at launch. `{"here":
    /// true}` looks at what really runs on this computer instead, and
    /// stops none of it.
    pub(crate) fn harness_servers(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        // what really runs here, looked at only
        if args.get("here").and_then(Value::as_bool) == Some(true) {
            let s = &mut self.pdm.servers;
            s.debug = None;
            s.peek = true;
            s.looked = None;
            self.pdm_servers_look(false);
            return Ok(());
        }
        let list = args
            .get("servers")
            .and_then(Value::as_array)
            .ok_or(cad_words::Text::from(words::DEBUG_PDM_SERVERS_SERVERS))?;
        let mut found = Vec::new();
        for v in list {
            let s = |k: &str| v.get(k).and_then(Value::as_str);
            let org = s("org").map(|name| pdm_protocol::HelloOrg {
                name: name.to_owned(),
                store_location: String::new(),
                id: None,
            });
            found.push(Found {
                pid: v.get("pid").and_then(Value::as_u64).unwrap_or(1) as u32,
                listen: s("listen")
                    .map(str::to_owned)
                    .or_else(|| authority(&self.settings.pdm.server))
                    .unwrap_or_default(),
                hello: Hello {
                    protocol: v
                        .get("protocol")
                        .and_then(Value::as_u64)
                        .map_or(PROTOCOL, |n| n as u32),
                    server_version: cad_brand::VERSION.to_owned(),
                    set_up: v.get("set_up").and_then(Value::as_bool).unwrap_or(true),
                    org,
                    build: v.get("built_ms").and_then(Value::as_u64).map(|built_ms| {
                        // its schema is the server's own business
                        pdm_protocol::ServerBuild {
                            built_ms,
                            schema: 0,
                        }
                    }),
                    needs_secret: false,
                    served: false,
                    link_version: None,
                    updates: false,
                },
                exe: s("exe").map(PathBuf::from),
                gone: v.get("gone").and_then(Value::as_bool) == Some(true),
                runs: match s("runs").unwrap_or("program") {
                    "app" => Runs::App,
                    "this" => Runs::ThisApp,
                    "other" => Runs::Other,
                    _ => Runs::Program,
                },
            });
        }
        self.pdm.servers.debug = Some(found);
        self.pdm.servers.kept.clear();
        self.pdm_servers_look(true);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_listens_is_read_as_lsof_says_it() {
        // the server's program as the products' names make it (renamed)
        let said = format!(
            "p8301\nccad\nf10\nn127.0.0.1:7341\np512\ncrapportd\nf4\nn*:49152\np900\nc{}\nf9\nn*:7400\nf10\nn[::1]:7400\np77\ncnode\nf3\nn*:7345\n",
            cad_brand::SERVER_PROGRAM
        );
        let said = said.as_str();
        let got = parse_lsof(said);
        assert_eq!(got.len(), 5);
        assert_eq!(got[0], (8301, "cad".into(), "127.0.0.1:7341".into()));
        // the app's and the PDM's anywhere, anything on the PDM's ports;
        // nothing else is asked
        let asked: Vec<Option<String>> = got.iter().map(|(_, c, a)| worth_asking(c, a)).collect();
        assert_eq!(
            asked,
            vec![
                Some("127.0.0.1:7341".into()),
                None,
                Some("127.0.0.1:7400".into()),
                Some("[::1]:7400".into()),
                Some("127.0.0.1:7345".into()),
            ]
        );
    }

    #[test]
    fn a_servers_program_is_read_from_its_command_line() {
        assert_eq!(
            parse_command("/usr/local/bin/imbrex-server --listen 127.0.0.1:7341\n"),
            Some(PathBuf::from("/usr/local/bin/imbrex-server"))
        );
        assert_eq!(parse_command(""), None);
    }

    #[test]
    fn what_runs_a_server_says_how_it_stops() {
        let app = Some(Path::new("/Applications/Cad.app/Contents/MacOS/cad"));
        assert_eq!(runs(5, 5, app), Runs::ThisApp);
        let server = Path::new("/usr/local/bin").join(cad_brand::SERVER_PROGRAM);
        assert_eq!(runs(9, 5, Some(&server)), Runs::Program);
        // a script's app, a test's
        assert_eq!(runs(10, 5, app), Runs::App);
        let test = Some(Path::new("/x/target/debug/deps/cad_ui-0a1b"));
        assert_eq!(runs(11, 5, test), Runs::App);
        assert_eq!(runs(12, 5, Some(Path::new("/usr/bin/node"))), Runs::Other);
    }

    #[test]
    fn the_server_in_use_is_found_however_its_address_is_typed() {
        assert!(is_address("127.0.0.1:7341", "127.0.0.1:7341"));
        assert!(is_address("127.0.0.1:7341", "localhost:7341"));
        assert!(is_address("127.0.0.1:7341", "http://127.0.0.1:7341/"));
        assert!(is_address("http://127.0.0.1:7341", "127.0.0.1:7341"));
        assert!(!is_address("127.0.0.1:7342", "127.0.0.1:7341"));
        assert!(!is_address("127.0.0.1:7341", "pdm.example:7341"));
    }

    fn found(pid: u32, listen: &str, protocol: u32, org: &str, runs: Runs) -> Found {
        Found {
            pid,
            listen: listen.into(),
            hello: Hello {
                protocol,
                server_version: "0.0.1".into(),
                set_up: true,
                org: Some(pdm_protocol::HelloOrg {
                    name: org.into(),
                    store_location: String::new(),
                    id: None,
                }),
                build: None,
                needs_secret: false,
                served: false,
                link_version: None,
                updates: false,
            },
            exe: None,
            gone: false,
            runs,
        }
    }

    fn app() -> AppState {
        AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap()
    }

    /// More than one server staying up here is asked about at once, once:
    /// a script's or test's server is no reason to, and kept ones are not
    /// asked about again until another starts.
    #[test]
    fn more_than_one_lasting_server_is_asked_about_until_kept() {
        let mut s = app();
        s.settings.pdm.server = "127.0.0.1:7341".into();
        let service = found(10, "127.0.0.1:7341", PROTOCOL, "Workshop", Runs::Program);
        let test = found(11, "127.0.0.1:41234", PROTOCOL, "Test", Runs::App);
        s.pdm_servers_found(vec![service.clone(), test.clone()], true);
        assert_eq!(
            s.pdm.servers.ask, None,
            "a test's server is not asked about"
        );
        assert!(!s.pdm.servers.too_many());
        let other = found(12, "127.0.0.1:7342", PROTOCOL, "Workshop", Runs::Program);
        s.pdm_servers_found(vec![service.clone(), other.clone(), test.clone()], true);
        assert_eq!(s.pdm.servers.ask, Some(Ask::Ask));
        assert!(s.pdm.servers.too_many());
        assert_eq!(s.pdm_server_in_use().map(|f| f.pid), Some(10));
        s.pdm_servers(&serde_json::json!({ "what": "keep" }))
            .unwrap();
        assert_eq!(s.pdm.servers.ask, None);
        s.pdm_servers_found(vec![service.clone(), other.clone()], true);
        assert_eq!(s.pdm.servers.ask, None, "kept: not asked again");
        let third = found(13, "127.0.0.1:7343", PROTOCOL, "Workshop", Runs::Program);
        s.pdm_servers_found(vec![service, other, third], true);
        assert_eq!(s.pdm.servers.ask, Some(Ask::Ask), "another started");
    }

    /// Stop the Others stops every server here but the one in use, a
    /// script's stand-ins never signalled.
    #[test]
    fn stop_the_others_leaves_the_one_in_use() {
        let mut s = app();
        s.settings.pdm.server = "127.0.0.1:7341".into();
        s.harness_servers(&serde_json::json!({ "servers": [
            { "pid": 10, "listen": "127.0.0.1:7341", "org": "Workshop" },
            { "pid": 12, "listen": "127.0.0.1:7342", "org": "Workshop", "protocol": PROTOCOL - 1 },
            { "pid": 13, "listen": "127.0.0.1:41234", "org": "Test", "runs": "app" },
        ]}))
        .unwrap();
        assert_eq!(s.pdm.servers.ask, Some(Ask::Ask));
        s.pdm_servers(&serde_json::json!({ "what": "stop_others" }))
            .unwrap();
        let left: Vec<u32> = s.pdm.servers.list.iter().map(|f| f.pid).collect();
        assert_eq!(left, vec![10]);
        assert_eq!(s.pdm.servers.ask, None);
        // nothing in use here: which to keep is the user's to say
        s.settings.pdm.server = "127.0.0.1:7399".into();
        let why = s
            .pdm_servers(&serde_json::json!({ "what": "stop_others" }))
            .unwrap_err();
        assert!(why.contains("Use This One"), "{why}");
    }

    /// The server in use speaking another version, the same organisation
    /// at this app's version here is used in its place; another
    /// organisation's is only offered.
    #[test]
    fn a_server_of_this_cads_version_is_used_when_the_same_organisation_runs_it() {
        let mut s = app();
        s.settings.pdm.server = "127.0.0.1:7341".into();
        let me = pdm_protocol::Me {
            user: pdm_protocol::User {
                id: pdm_protocol::UserId::new(),
                email: "ada@example.com".into(),
                name: "Ada".into(),
                admin: true,
            },
            org: pdm_protocol::Org {
                id: pdm_protocol::OrgId::new(),
                name: "Workshop".into(),
                store: pdm_protocol::StoreId::new(),
                store_location: String::new(),
                served: false,
            },
            device: pdm_protocol::Device {
                id: pdm_protocol::DeviceId::new(),
                name: "Ada's laptop".into(),
                created_at: 0,
                last_seen_at: 0,
            },
        };
        s.settings.pdm.me = Some(me);
        s.pdm.link = Link::Mismatch {
            server: Some(PROTOCOL + 1),
        };
        let old = found(
            10,
            "127.0.0.1:7341",
            PROTOCOL + 1,
            "Workshop",
            Runs::Program,
        );
        let theirs = found(11, "127.0.0.1:7342", PROTOCOL, "Elsewhere", Runs::Program);
        s.pdm_servers_found(vec![old.clone(), theirs.clone()], false);
        assert_eq!(s.settings.pdm.server, "127.0.0.1:7341", "only offered");
        assert_eq!(s.pdm_servers_of_ours().len(), 1);
        let ours = found(12, "127.0.0.1:7343", PROTOCOL, "Workshop", Runs::Program);
        let also = found(13, "127.0.0.1:7344", PROTOCOL, "Workshop", Runs::Program);
        s.pdm_servers_found(
            vec![old.clone(), theirs.clone(), ours.clone(), also.clone()],
            false,
        );
        assert_eq!(s.settings.pdm.server, "127.0.0.1:7343");
        // looked again from there: it stays, never on to the next
        s.pdm_servers_found(vec![old, theirs, ours, also], false);
        assert_eq!(s.settings.pdm.server, "127.0.0.1:7343");
    }
}
