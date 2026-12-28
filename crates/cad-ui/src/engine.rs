//! The app's engine as the window sees it. No GPUI.
//!
//! The window opens at once and the engine starts behind it, on the
//! kernel's job thread (`app_state::KernelWorker`, [`Starter`]): what is
//! asked of it meanwhile waits in its queue, the status bar says
//! "Starting the engine…" and a hold names it ([`STARTING`]). An engine
//! that cannot start (missing, ending or hanging while it starts, of
//! another version) never stops the app: the window says
//! [`COULD_NOT_START`], why in plain words ([`start_reason`]), the
//! engine's own text under Details, with Quit and Try Again
//! (`engine.restart`). One that keeps stopping (`recovery`'s three times
//! in five minutes) is not started again by itself: a toast says so with
//! Restart, the same command, and its autosaves are kept while it is down.
//!
//! What the user reads is a sentence in the app's words ([`say`]);
//! what the connection or the engine said goes under Details
//! (`KernelError::detail`) and into the log, never into the sentence.

use cad_brand::app;
use cad_kernel::launcher::{KernelLauncher, StartFailure};
use cad_kernel::{KernelClient, KernelError, KernelMessage, Output};
use cad_words::ui::engine as words;
use std::path::PathBuf;
use std::process::Child;
use std::sync::OnceLock;

/// Where every engine started keeps the results an open had to build
/// again, for the next open of the same save: the system's
/// cache folder for the app, none for the harness and tests
/// ([`keep_results`], from `AppState::new`; never set, none).
static RESULTS_CACHE: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Sets where engines keep results: once, the first state made deciding.
pub(crate) fn keep_results(dir: Option<PathBuf>) {
    let _ = RESULTS_CACHE.set(dir);
}

/// Where engines put the parts an open assembly keeps in its own file, as [`RESULTS_CACHE`] is set; none, a temporary folder.
static INSIDE: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Sets where those lie: once, the first state made deciding.
pub(crate) fn keep_inside(dir: Option<PathBuf>) {
    let _ = INSIDE.set(dir);
}

/// The card's title when the engine could not start.
pub const COULD_NOT_START: cad_words::Msg = words::VOLASTRAS_ENGINE_COULD_NOT_START;

/// What a hold says while the engine starts: a job asked of it waits.
pub const STARTING: cad_words::Msg = words::STARTING_THE_ENGINE;

/// The status bar, the hint and Settings while the engine starts.
pub const STARTING_NOW: cad_words::Msg = words::STARTING_THE_ENGINE_NOW;

/// A request made with the engine gone: it never reached it.
pub const NOT_RUNNING: cad_words::Msg = words::THE_ENGINE_IS_NOT_RUNNING;

/// A request the engine stopped while working on.
pub const STOPPED_WORKING: cad_words::Msg = words::THE_ENGINE_STOPPED_WHILE_WORKING_ON;

/// What starts the engine, on the kernel's job thread.
pub(crate) enum Starter {
    /// The in-process mock (`--mock-kernel`, tests), saving `.vola`
    /// files as the engine does.
    Mock,
    /// The app's engine (`cad-engine`).
    Engine,
    /// A start that fails so (the harness's `debug.engine`, tests).
    Fail(StartFailure),
    /// Waits until told, then starts as the other would (`debug.engine
    /// {"start": "held"}`): the window while the engine starts, posed.
    Held(crossbeam_channel::Receiver<()>, Box<Starter>),
}

/// An engine started.
pub(crate) struct Started {
    pub client: KernelClient,
    pub events: crossbeam_channel::Receiver<KernelMessage>,
    /// The engine's name and version, "Mock kernel": the status bar's. A
    /// `Text`, so the mock's words follow a change of language.
    pub label: cad_words::Text,
    /// Its parts and versions, for the status bar's tooltip and Settings.
    pub description: cad_words::Text,
    /// It builds solids (the mock does not).
    pub solids: bool,
    /// It has sheet metal's tools and lays sheets flat: the
    /// engine, not the mock.
    pub sheet_metal: bool,
    /// It keeps configurations: the engine and the mock.
    pub configurations: bool,
    /// It answers `part.result` and takes one from another engine, so no
    /// document moves between engines.
    pub publishes: bool,
    /// A drawing's own document there draws a part's published result
    /// (`drawing.published`): a drawing projects in an engine of its own.
    pub draws: bool,
    /// The tool contracts it builds, by id and version (its hello's `tools`):
    /// the others are hidden.
    pub tools: std::collections::BTreeMap<String, u32>,
    /// Its Import takes a CAD part's file (`import.cad`): Import
    /// offers CAD Part… and PDM Part….
    pub imports_parts: bool,
    /// It has algorithmic parts (`algo::CAPABILITY`): New
    /// Algorithmic Part is offered.
    pub algorithmic: bool,
    /// Its process; none for the mock.
    pub process: Option<Child>,
    /// Its last words, for when it stops.
    pub output: Option<Output>,
    /// The engines it fronts (`engines`), once the worker has made them.
    pub pool: Option<crate::engines::Pool>,
}

/// Whether a hello's capabilities say a drawing's own document there draws
/// a part's published result (`drawing.published`).
fn draws(capabilities: &[String]) -> bool {
    capabilities
        .iter()
        .any(|c| c == cad_protocol::methods::drawing::PUBLISHED_CAPABILITY)
}

/// The tool contracts a hello lists, by id, each at its version.
fn tools(
    listed: &[cad_protocol::methods::kernel::ToolVersion],
) -> std::collections::BTreeMap<String, u32> {
    listed.iter().map(|t| (t.id.clone(), t.version)).collect()
}

/// Whether a hello's capabilities say an engine keeps configurations.
fn configures(capabilities: &[String]) -> bool {
    capabilities
        .iter()
        .any(|c| c == cad_protocol::methods::configuration::CAPABILITY)
}

/// Whether a hello's capabilities say an engine has algorithmic parts.
fn algorithmic(capabilities: &[String]) -> bool {
    capabilities
        .iter()
        .any(|c| c == cad_protocol::methods::algo::CAPABILITY)
}

/// Whether a hello's capabilities say an engine's Import takes a part.
fn imports_parts(capabilities: &[String]) -> bool {
    capabilities
        .iter()
        .any(|c| c == cad_protocol::methods::doc::IMPORT_CAD_CAPABILITY)
}

/// Whether a hello's capabilities say an engine publishes parts' results.
fn publishes(capabilities: &[String]) -> bool {
    capabilities
        .iter()
        .any(|c| c == cad_protocol::methods::part::RESULT_CAPABILITY)
}

impl Starter {
    /// What starts the engines after the first (`engines`).
    pub(crate) fn kind(&self) -> crate::engines::Kind {
        match self {
            Starter::Mock => crate::engines::Kind::Mock,
            Starter::Engine | Starter::Fail(_) => crate::engines::Kind::Engine,
            Starter::Held(_, then) => then.kind(),
        }
    }

    /// Starts the engine (blocks: the job thread's), numbering its documents
    /// after `base` (`engines`), or says why not; `stop`
    /// hearing anything, or losing its sender, gives up.
    pub(crate) fn run_numbered(
        self,
        base: u32,
        stop: &crossbeam_channel::Receiver<()>,
    ) -> Result<Started, StartFailure> {
        match self {
            Starter::Mock => {
                let mock = cad_kernel::mock::MockKernel::spawn_from(base).map_err(|e| {
                    StartFailure::Spawn {
                        path: words::MOCK_KERNEL.text().into(),
                        error: e.to_string(),
                    }
                })?;
                // what it saves, as it says, as an engine's is taken: asked
                // on a thread of its own, as a document's new engine starts
                // inside the request that asked for it (`engines`)
                let client = mock.client.clone();
                let hello = std::thread::scope(|s| {
                    s.spawn(|| futures::executor::block_on(client.hello()))
                        .join()
                })
                .map_err(|_| words::IT_STOPPED.text().to_owned())
                .and_then(|r| r.map_err(|e| e.to_string()))
                .map_err(|error| StartFailure::NoAnswer {
                    error,
                    output: String::new(),
                })?;
                Ok(Started {
                    client: mock.client,
                    events: mock.events,
                    label: words::MOCK_KERNEL_2.into(),
                    description: words::THE_IN_PROCESS_STAND_IN_FOR.into(),
                    solids: false,
                    sheet_metal: false,
                    configurations: configures(&hello.capabilities),
                    publishes: publishes(&hello.capabilities),
                    draws: draws(&hello.capabilities),
                    tools: tools(&hello.tools),
                    imports_parts: imports_parts(&hello.capabilities),
                    algorithmic: algorithmic(&hello.capabilities),
                    process: None,
                    output: None,
                    pool: None,
                })
            }
            Starter::Engine => {
                let as_failure = |e: KernelError| match e {
                    KernelError::Start(f) => f,
                    other => StartFailure::NoAnswer {
                        error: other.to_string(),
                        output: String::new(),
                    },
                };
                let mut launcher = KernelLauncher::discover().map_err(as_failure)?;
                launcher.doc_base = base;
                // what an open built again, kept for the next
                launcher.results_cache = RESULTS_CACHE.get().cloned().flatten();
                launcher.inside = INSIDE.get().cloned().flatten();
                let spawned = launcher
                    .spawn_until(KernelLauncher::timeout(), stop)
                    .map_err(as_failure)?;
                let hello = &spawned.hello;
                let label = format!("{} {}", hello.engine, hello.engine_version);
                let description = std::iter::once(label.clone())
                    .chain(hello.components.iter().map(|(k, v)| format!("{k} {v}")))
                    .collect::<Vec<_>>()
                    .join(" / ");
                let solids = hello.capabilities.iter().any(|c| c == "solids");
                let sheet_metal = hello
                    .capabilities
                    .iter()
                    .any(|c| c == cad_protocol::methods::part::SHEET_METAL_CAPABILITY);
                Ok(Started {
                    client: spawned.client,
                    events: spawned.events,
                    label: cad_words::Text::verbatim(label),
                    description: cad_words::Text::verbatim(description),
                    solids,
                    sheet_metal,
                    configurations: configures(&hello.capabilities),
                    publishes: publishes(&hello.capabilities),
                    draws: draws(&hello.capabilities),
                    tools: tools(&hello.tools),
                    imports_parts: imports_parts(&hello.capabilities),
                    algorithmic: algorithmic(&hello.capabilities),
                    process: Some(spawned.child),
                    output: Some(spawned.output),
                    pool: None,
                })
            }
            Starter::Fail(failure) => Err(failure),
            Starter::Held(release, then) => {
                crossbeam_channel::select! {
                    recv(release) -> _ => then.run_numbered(base, stop),
                    recv(stop) -> _ => Err(StartFailure::Stopped),
                }
            }
        }
    }
}

/// Why the engine is not running and nothing starts it by itself
/// (`KernelStatus::Down`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Down {
    /// It could not start: the window's card says so. Else it kept
    /// stopping: a toast said so.
    pub start_failed: bool,
    /// Why, in the app's words.
    pub reason: cad_words::Text,
    /// What the engine or the connection said, for Details.
    pub details: String,
}

impl Down {
    /// A start that failed.
    pub fn start(failure: &StartFailure) -> Self {
        Self {
            start_failed: true,
            reason: start_reason(failure),
            details: failure.to_string(),
        }
    }
}

/// Why the engine could not start, in the app's words: what a user can
/// make of it, and what to do where there is something.
pub fn start_reason(failure: &StartFailure) -> cad_words::Text {
    match failure {
        StartFailure::NotFound { .. } => words::IT_IS_NOT_WHERE_VOLASTRA_LOOKS.into(),
        StartFailure::Spawn { .. } => words::ITS_PROGRAM_COULD_NOT_BE_RUN.into(),
        StartFailure::Exited { .. } => words::IT_STOPPED_WHILE_IT_WAS_STARTING.into(),
        StartFailure::TimedOut { secs, .. } => words::it_was_not_ready_after_secs(&duration(*secs)),
        StartFailure::Protocol { .. } => words::IT_BELONGS_TO_ANOTHER_VERSION_OF.into(),
        StartFailure::NoAnswer { .. } => words::IT_STARTED_BUT_DID_NOT_ANSWER.into(),
        StartFailure::Stopped => words::ITS_START_WAS_STOPPED.into(),
    }
}

/// Seconds as a person says them: "45 seconds", "1 minute", "2 minutes".
fn duration(secs: u64) -> String {
    match secs {
        s if s < 60 || s % 60 != 0 => words::s_seconds(&s).to_string(),
        s => words::s_minutes(&(s / 60)).to_string(),
    }
}

/// A kernel error in the app's words: the engine's own message when it
/// answered (already in them, in the app's language where the engine sent
/// it by id), else what became of the request, never the connection's text
/// ("failed to fill whole buffer", "header is not valid JSON"), which
/// `KernelError::detail` keeps for Details.
pub fn say(e: &KernelError) -> cad_words::Text {
    match e {
        KernelError::Rpc(rpc) => rpc.shown(),
        e if e.never_reached() => NOT_RUNNING.into(),
        KernelError::Disconnected(_) => STOPPED_WORKING.into(),
        KernelError::Transport(_) | KernelError::Attachments(_) | KernelError::Pieces(_) => {
            words::THE_ENGINES_ANSWER_COULD_NOT_BE.into()
        }
        KernelError::Serde(_) => words::THE_ENGINES_ANSWER_WAS_NOT_ONE.into(),
        KernelError::Start(f) => start_reason(f),
    }
}

/// A failure the harness and the visual tests start with (`debug.engine
/// {"fail": kind}`), worded as the real one with nothing of this machine
/// in it, so a capture is the same everywhere.
pub fn sample_failure(kind: &str) -> Option<StartFailure> {
    Some(match kind {
        "missing" => StartFailure::NotFound {
            looked: vec![
                concat!(
                    "/Applications/",
                    app!(),
                    ".app/Contents/MacOS/",
                    cad_brand::app_id!(),
                    "-engine"
                )
                .into(),
            ],
        },
        "exits" => StartFailure::Exited {
            status: words::EXIT_STATUS_1.text().into(),
            output: words::THREAD_MAIN_PANICKED_AT_CRATES_CAD.text().into(),
        },
        "hangs" => StartFailure::TimedOut {
            secs: 60,
            output: String::new(),
        },
        "version" => StartFailure::Protocol {
            expected: 41,
            actual: 40,
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_brand::app;
    use cad_protocol::envelope::{ErrorCode, RpcError};

    #[test]
    fn a_start_that_failed_says_why_in_words_and_keeps_the_text_for_details() {
        let missing = sample_failure("missing").unwrap();
        let down = Down::start(&missing);
        assert!(down.start_failed);
        assert_eq!(
            down.reason.english(),
            concat!(
                "The engine is missing from ",
                app!(),
                "'s folder. Install ",
                app!(),
                " again to fix this."
            )
        );
        assert!(
            down.details.contains(cad_brand::ENGINE_PROGRAM)
                && down.details.contains("CAD_ENGINE_BIN"),
            "the developer's words are the Details: {}",
            down.details
        );
        // none of the plain words is the engine's or the pipe's
        for kind in ["missing", "exits", "hangs", "version"] {
            let f = sample_failure(kind).unwrap();
            let reason = start_reason(&f).english();
            for raw in [
                cad_brand::ENGINE_PROGRAM,
                "CAD_",
                "exit status",
                "protocol",
                "Traceback",
            ] {
                assert!(!reason.contains(raw), "{kind}: {reason}");
            }
            assert!(reason.ends_with('.'), "{kind}: a sentence");
        }
        let exits = Down::start(&sample_failure("exits").unwrap());
        assert!(exits.details.contains("panicked"), "its last words");
        assert_eq!(
            start_reason(&sample_failure("hangs").unwrap()),
            "The engine was not ready after 1 minute, so it was stopped."
        );
        assert_eq!(sample_failure("nonsense"), None);
    }

    #[test]
    fn the_connections_words_never_reach_the_message() {
        // "transport: header is not valid JSON" and the
        // pipe's "failed to fill whole buffer" were shown as they came
        let transport =
            KernelError::Transport(cad_protocol::framing::FrameError::HeaderTooLarge(1 << 30));
        assert_eq!(say(&transport), "The engine's response could not be read");
        assert!(transport.detail().is_some(), "kept for Details");
        let serde = KernelError::Serde(serde_json::from_str::<u32>("\"x\"").unwrap_err());
        assert_eq!(
            say(&serde),
            concat!(app!(), " did not recognise the engine's response")
        );
        let died = KernelError::Disconnected("failed to fill whole buffer".into());
        assert_eq!(say(&died), STOPPED_WORKING);
        let rpc = KernelError::Rpc(RpcError {
            code: ErrorCode::InvalidParams,
            message: "Type a distance".into(),
            data: None,
            text: None,
        });
        assert_eq!(say(&rpc), "Type a distance", "the engine's own words");
        let start = KernelError::Start(sample_failure("version").unwrap());
        assert!(say(&start).starts_with("The engine belongs to another version"));
    }

    /// Whatever failed, `app_state::human_text` says a
    /// capitalised sentence and the pipe's, the parser's or the start's
    /// own text is only its Details.
    #[test]
    fn every_failure_is_a_sentence_its_text_the_details() {
        let parse = serde_json::from_str::<serde_json::Value>("{\"tree\": ").unwrap_err();
        let pipe = std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "failed to fill whole buffer",
        );
        let failures = [
            KernelError::Serde(parse),
            KernelError::Transport(cad_protocol::framing::FrameError::Io(pipe)),
            KernelError::Disconnected("reply channel dropped".into()),
            KernelError::Pieces("piece 3 of 2".into()),
            KernelError::Start(sample_failure("version").unwrap()),
        ];
        for e in &failures {
            let said = say(e).english();
            assert!(said.starts_with(char::is_uppercase), "{said}");
            for raw in [
                "line 1",
                "fill whole buffer",
                "channel",
                "piece 3",
                "FreeCAD",
                "serialisation",
                "transport",
                "kernel",
            ] {
                assert!(!said.contains(raw), "{said:?} shows {raw:?}");
            }
            assert!(e.detail().is_some_and(|d| !d.is_empty()), "{e}: no Details");
        }
    }

    #[test]
    fn durations_read_as_said() {
        assert_eq!(duration(1), "1 second");
        assert_eq!(duration(45), "45 seconds");
        assert_eq!(duration(60), "1 minute");
        assert_eq!(duration(90), "90 seconds");
        assert_eq!(duration(120), "2 minutes");
    }
}
