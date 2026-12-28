//! Algorithmic parts: a part written as a script, run inside
//! the engine.
//!
//! The script's language is Ruby, as mruby 4.1.0 with Prism as its compiler,
//! kept in `mruby/` and built from its amalgamation (`build.rs`). This crate
//! answers for running a script safely; what a script can make (the part's
//! features, its arguments) is built on it.
//!
//! Responsibilities:
//! - a [`Runtime`] is one mruby state, with what a script needs and nothing
//!   that reaches outside it: no files, IO, processes, time, random numbers,
//!   eval of a string (`mruby-config.rb`, `src/c/host.c`'s `forbid`);
//! - a run stops within a few microseconds of its stop flag being set, and
//!   at a memory allowance, and a script calling itself without end is
//!   refused, the process running on in each case;
//! - a run's error names its line: a syntax error from the parser, a raised
//!   error from its backtrace;
//! - a script reaches the engine through one function, `__cad_call`: its value goes as JSON with the script's line, and the
//!   engine's answer comes back as a value, a refusal raised as a
//!   `RefusedError` with the engine's sentence ([`Runtime::run_calling`]).
//!
//! Every call into mruby is made in `src/c/host.c`; this side sees plain
//! numbers and strings, so mruby's `longjmp` never crosses a Rust frame and
//! nothing here can unwind into C.
//!
//! - the script's functions for the tools, and their reference, are made
//!   from the tool contracts ([`functions`]).

pub use cad_tools::script as functions;

use cad_words::algo::lib as words;
use std::ffi::{c_char, c_int, c_void};
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

mod sys {
    use std::ffi::{c_char, c_int, c_void};

    #[repr(C)]
    pub struct Host {
        _private: [u8; 0],
    }

    /// `cad_algo_outcome` in host.c.
    #[repr(C)]
    pub struct Outcome {
        pub kind: c_int,
        pub line: c_int,
        pub column: c_int,
        pub class_name: *mut c_char,
        pub message: *mut c_char,
        pub backtrace: *mut c_char,
        pub value: *mut c_char,
    }

    pub type Poll = unsafe extern "C" fn(*const c_void) -> c_int;
    pub type Call = unsafe extern "C" fn(*mut c_void, *mut Host, *const c_char, usize) -> c_int;

    unsafe extern "C" {
        pub fn cad_algo_open(
            allowance: usize,
            poll: Option<Poll>,
            data: *const c_void,
        ) -> *mut Host;
        pub fn cad_algo_close(h: *mut Host);
        pub fn cad_algo_run(h: *mut Host, src: *const c_char, len: usize, out: *mut Outcome);
        pub fn cad_algo_run_as(
            h: *mut Host,
            src: *const c_char,
            len: usize,
            name: *const c_char,
            out: *mut Outcome,
        );
        pub fn cad_algo_set_call(h: *mut Host, call: Option<Call>, data: *mut c_void);
        pub fn cad_algo_answer(h: *mut Host, s: *const c_char, len: usize);
        pub fn cad_algo_outcome_free(out: *mut Outcome);
        pub fn cad_algo_printed(h: *mut Host, len: *mut usize, cut: *mut c_int) -> *const c_char;
        pub fn cad_algo_memory(h: *mut Host, peak: *mut usize, baseline: *mut usize);
    }
}

/// How a run ended, as host.c numbers it.
const DONE: c_int = 0;
const SYNTAX: c_int = 1;
const RAISED: c_int = 2;
const STOPPED: c_int = 3;
const MEMORY: c_int = 4;
const DEPTH: c_int = 5;
const TOO_LONG: c_int = 6;

/// The longest script run, in bytes (host.c's SCRIPT_MAX).
pub const SCRIPT_MAX: usize = 256 << 10;

/// The version of the functions a script calls (the engine's, from the tool
/// contracts): raised when one changes what a script
/// written for it makes, so a part's kept results made by an older one are
/// made again.
pub const API: u32 = 2;

/// What a script may take.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Bytes a script may hold past what the runtime itself holds.
    pub memory: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { memory: 256 << 20 }
    }
}

/// Why a script did not finish.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ScriptError {
    #[error("{}", cad_words::algo::lib::line_line_column_column_message(.column, .line, .message))]
    Syntax {
        line: u32,
        column: u32,
        message: String,
    },
    #[error("{}{message} ({class})", at(*line))]
    Raised {
        line: Option<u32>,
        class: String,
        message: String,
        backtrace: Vec<String>,
        /// The name meant, where it is a name nothing has and one of the
        /// script's or its functions is nearly it.
        meant: Option<String>,
    },
    #[error("{}stopped", at(*line))]
    Stopped { line: Option<u32> },
    #[error("{}the script needs more memory than it is allowed", at(*line))]
    Memory { line: Option<u32> },
    #[error("{}the script calls itself too deep", at(*line))]
    TooDeep { line: Option<u32> },
    #[error("{}", cad_words::algo::lib::THE_SCRIPT_IS_LONGER_THAN_256)]
    TooLong,
}

impl ScriptError {
    /// The script's line it names, where one is known.
    pub fn line(&self) -> Option<u32> {
        match self {
            ScriptError::Syntax { line, .. } => Some(*line),
            ScriptError::Raised { line, .. }
            | ScriptError::Stopped { line }
            | ScriptError::Memory { line }
            | ScriptError::TooDeep { line } => *line,
            ScriptError::TooLong => None,
        }
    }

    /// What went wrong, as a sentence without its line: a call the engine
    /// refused is the engine's sentence alone, and so is a script's own
    /// `raise "…"` (a RuntimeError), which is written for a person; a name
    /// nothing has says so, and which was meant; any
    /// other error names its class (NoMethodError, ZeroDivisionError).
    /// What mruby and the script say stays as they said it.
    pub fn said(&self) -> cad_words::Text {
        match self {
            ScriptError::Syntax {
                column, message, ..
            } => words::column_column_message(column, message),
            ScriptError::Raised { class, message, .. }
                if class == "RefusedError" || class == "RuntimeError" =>
            {
                cad_words::Text::verbatim(message.clone())
            }
            ScriptError::Raised {
                class,
                message,
                meant,
                ..
            } => match (no_such_name(message), meant) {
                (Some((name, _)), Some(m)) => words::nothing_is_called_did_you_mean(m, name),
                (Some((name, "Object")), None) => words::nothing_is_called(name),
                _ => cad_words::Text::verbatim(format!("{message} ({class})")),
            },
            ScriptError::Stopped { .. } => words::STOPPED.into(),
            ScriptError::Memory { .. } => words::THE_SCRIPT_NEEDS_MORE_MEMORY_THAN.into(),
            ScriptError::TooDeep { .. } => words::THE_SCRIPT_CALLS_ITSELF_TOO_DEEP.into(),
            ScriptError::TooLong => words::THE_SCRIPT_IS_LONGER_THAN_256_2.into(),
        }
    }
}

/// The name mruby says nothing has, and the class it was asked of (Object: said
/// alone, not of something): its words are "undefined method 'x' for Object".
fn no_such_name(message: &str) -> Option<(&str, &str)> {
    let (name, rest) = message
        .strip_prefix("undefined method '")?
        .split_once('\'')?;
    Some((name, rest.strip_prefix(" for ").unwrap_or_default()))
}

fn at(line: Option<u32>) -> cad_words::Text {
    line.map(words::line_l).unwrap_or_default()
}

/// A run: how it ended and what the script printed.
#[derive(Clone, Debug)]
pub struct Run {
    /// The last expression's value, as Ruby's `inspect` writes it.
    pub outcome: Result<String, ScriptError>,
    pub printed: String,
    /// Whether the printing went past what is kept (1 MiB) and was cut.
    pub cut: bool,
}

/// What the runtime has held, in bytes.
#[derive(Clone, Copy, Debug)]
pub struct Memory {
    pub peak: usize,
    /// What mruby, its classes and the prelude hold before any script.
    pub baseline: usize,
}

/// The runtime could not be made: mruby refused to start.
#[derive(Clone, Debug, thiserror::Error)]
#[error("{}", cad_words::algo::lib::THE_SCRIPT_RUNTIME_COULD_NOT_START)]
pub struct OpenError;

/// What the engine answers a script's call.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// The answer, as JSON: what the call returns in the script.
    Value(String),
    /// The engine's sentence: the call raises a `RefusedError` with it.
    Refused(String),
    /// The engine was stopped inside the call: the run stops.
    Stop,
}

/// What a polled stop asks: whether to stop now.
pub type Poll = dyn Fn() -> bool + Send + Sync;

/// One mruby state. A run is meant to start from a fresh one: whatever a
/// script defines stays in its state.
pub struct Runtime {
    raw: NonNull<sys::Host>,
    stop: Arc<AtomicBool>,
    /// The functions the engine gave it (`load`), to tell one misspelt.
    functions: Vec<String>,
    // what host.c asks, kept alive (and at one address) as long as it can ask
    _poll: Box<Box<Poll>>,
}

// SAFETY: a host is used by one thread at a time (`&mut self`), and every
// call into it sets the thread's current host for its allocations first
// (host.c's `current`); mruby keeps nothing tied to a thread.
unsafe impl Send for Runtime {}

unsafe extern "C" fn poll(data: *const c_void) -> c_int {
    // SAFETY: `data` is the boxed poll the runtime holds.
    let poll = unsafe { &*(data as *const Box<Poll>) };
    // a panic must not unwind into C: taken as a stop
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(poll)).unwrap_or(true) as c_int
}

/// The script's call, handed to the engine's function `data` points at.
unsafe extern "C" fn call(
    data: *mut c_void,
    h: *mut sys::Host,
    req: *const c_char,
    len: usize,
) -> c_int {
    // SAFETY: `data` is the `&mut dyn FnMut` `run_calling` passes for the
    // length of the run; `req` is `len` bytes host.c holds for the call.
    let f = unsafe { &mut *(data as *mut &mut dyn FnMut(&str) -> Answer) };
    let req = String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(req as *const u8, len) });
    // a panic must not unwind into C: the call is refused, the run goes on
    let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&req)))
        .unwrap_or_else(|_| Answer::Refused("the engine failed on this call".into()));
    let (status, text) = match &answer {
        Answer::Value(t) => (0, t.as_str()),
        Answer::Refused(t) => (1, t.as_str()),
        Answer::Stop => (2, ""),
    };
    // SAFETY: the host is live; host.c copies the text.
    unsafe { sys::cad_algo_answer(h, text.as_ptr() as *const c_char, text.len()) };
    status
}

impl Runtime {
    /// A runtime whose runs stop when `stop` is set.
    pub fn new(limits: Limits, stop: Arc<AtomicBool>) -> Result<Runtime, OpenError> {
        let flag = stop.clone();
        Self::open(limits, stop, Box::new(move || flag.load(Ordering::Relaxed)))
    }

    /// A runtime whose runs stop when `asks` says so (the engine's cancel
    /// token), asked every 1024 instructions.
    pub fn polling(limits: Limits, asks: Box<Poll>) -> Result<Runtime, OpenError> {
        Self::open(limits, Arc::new(AtomicBool::new(false)), asks)
    }

    fn open(limits: Limits, stop: Arc<AtomicBool>, asks: Box<Poll>) -> Result<Runtime, OpenError> {
        let poll_box: Box<Box<Poll>> = Box::new(asks);
        let data = &*poll_box as *const Box<Poll> as *const c_void;
        // SAFETY: `poll` reads `data` only while the host lives, and the
        // runtime keeps the box, at its address, as long as the host.
        let raw = unsafe { sys::cad_algo_open(limits.memory, Some(poll), data) };
        let raw = NonNull::new(raw).ok_or(OpenError)?;
        Ok(Runtime {
            raw,
            stop,
            functions: vec![],
            _poll: poll_box,
        })
    }

    /// The flag that stops this runtime's runs.
    pub fn stop_flag(&self) -> &Arc<AtomicBool> {
        &self.stop
    }

    /// Runs `source`.
    pub fn run(&mut self, source: &str) -> Run {
        self.run_named(source, None)
    }

    /// Runs the engine's own code for scripts (its functions), known as
    /// `name` in backtraces, so a script's error never names its lines.
    pub fn load(&mut self, name: &str, source: &str) -> Run {
        let given = cad_tools::script_names::given(source);
        self.functions.extend(given.into_iter().map(|g| g.name));
        self.run_named(source, Some(name))
    }

    /// Runs `source`, each of its calls answered by `engine`.
    pub fn run_calling(&mut self, source: &str, engine: &mut dyn FnMut(&str) -> Answer) -> Run {
        let mut engine: &mut dyn FnMut(&str) -> Answer = engine;
        let data = &mut engine as *mut &mut dyn FnMut(&str) -> Answer as *mut c_void;
        // SAFETY: `call` reads `data` only during the run below, while
        // `engine` lives; it is taken away before this returns.
        unsafe { sys::cad_algo_set_call(self.raw.as_ptr(), Some(call), data) };
        let run = self.run_named(source, None);
        unsafe { sys::cad_algo_set_call(self.raw.as_ptr(), None, std::ptr::null_mut()) };
        run
    }

    fn run_named(&mut self, source: &str, name: Option<&str>) -> Run {
        let mut out = sys::Outcome {
            kind: DONE,
            line: 0,
            column: 0,
            class_name: std::ptr::null_mut(),
            message: std::ptr::null_mut(),
            backtrace: std::ptr::null_mut(),
            value: std::ptr::null_mut(),
        };
        // SAFETY: the host is ours and live; `out` is filled by the call and
        // freed below by the same library's `free`.
        let name = name.map(|n| std::ffi::CString::new(n).unwrap_or_default());
        unsafe {
            match &name {
                None => sys::cad_algo_run(
                    self.raw.as_ptr(),
                    source.as_ptr() as *const c_char,
                    source.len(),
                    &mut out,
                ),
                Some(n) => sys::cad_algo_run_as(
                    self.raw.as_ptr(),
                    source.as_ptr() as *const c_char,
                    source.len(),
                    n.as_ptr(),
                    &mut out,
                ),
            }
        }
        let text = |p: *mut c_char| -> String {
            if p.is_null() {
                String::new()
            } else {
                // SAFETY: host.c's texts end in a NUL.
                unsafe { std::ffi::CStr::from_ptr(p) }
                    .to_string_lossy()
                    .into_owned()
            }
        };
        let line = (out.line > 0).then_some(out.line as u32);
        let outcome = match out.kind {
            DONE => Ok(text(out.value)),
            SYNTAX => Err(ScriptError::Syntax {
                line: out.line.max(0) as u32,
                column: out.column.max(0) as u32,
                message: text(out.message),
            }),
            RAISED => Err(ScriptError::Raised {
                line,
                class: text(out.class_name),
                meant: self.meant(source, &text(out.message)),
                message: text(out.message),
                backtrace: text(out.backtrace).lines().map(str::to_owned).collect(),
            }),
            STOPPED => Err(ScriptError::Stopped { line }),
            MEMORY => Err(ScriptError::Memory { line }),
            DEPTH => Err(ScriptError::TooDeep { line }),
            TOO_LONG => Err(ScriptError::TooLong),
            _ => unreachable!("host.c names no other outcome"),
        };
        // SAFETY: as above.
        unsafe { sys::cad_algo_outcome_free(&mut out) };
        let (printed, cut) = self.printed();
        Run {
            outcome,
            printed,
            cut,
        }
    }

    /// The name `source` meant where `message` says nothing has the one it
    /// used: one of its own, else a function's.
    fn meant(&self, source: &str, message: &str) -> Option<String> {
        let (typed, _) = no_such_name(message)?;
        let own = cad_tools::script_names::given(source);
        let names = own.iter().map(|g| g.name.as_str());
        let functions = self.functions.iter().map(String::as_str);
        cad_tools::script_names::meant(typed, names.chain(functions)).map(str::to_owned)
    }

    /// What the runs so far printed.
    fn printed(&self) -> (String, bool) {
        let mut len = 0usize;
        let mut cut: c_int = 0;
        // SAFETY: the pointer is valid until the next call on the host,
        // and copied before then.
        let p = unsafe { sys::cad_algo_printed(self.raw.as_ptr(), &mut len, &mut cut) };
        let bytes = unsafe { std::slice::from_raw_parts(p as *const u8, len) };
        (String::from_utf8_lossy(bytes).into_owned(), cut != 0)
    }

    pub fn memory(&self) -> Memory {
        let (mut peak, mut baseline) = (0usize, 0usize);
        // SAFETY: the host is live.
        unsafe { sys::cad_algo_memory(self.raw.as_ptr(), &mut peak, &mut baseline) };
        Memory { peak, baseline }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // SAFETY: the host is ours, closed once.
        unsafe { sys::cad_algo_close(self.raw.as_ptr()) };
    }
}

/// Runs `source` in a fresh runtime: a run as a pure function of its script.
pub fn run(source: &str, limits: Limits, stop: Arc<AtomicBool>) -> Result<Run, OpenError> {
    Ok(Runtime::new(limits, stop)?.run(source))
}
