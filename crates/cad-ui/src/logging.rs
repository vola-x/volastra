//! The app's log: one plain-text file in the app's support folder, beside
//! Recovery, so that a crash leaves a trace.
//!
//! - `<support>/Logs/cad.log`, one record a line: local time, level,
//!   target (the crate and module; `engine` for what the engine wrote,
//!   `panic` and `crash` for how the app stopped) and message, a record's
//!   further lines (a backtrace, the engine's traceback) indented under it.
//!   A session's first record follows a line saying when it started.
//! - What goes in is Settings' level (General › Diagnostics), Error by
//!   default: errors, exceptions and panics only. Warning, Info, Debug and
//!   Trace each add more; other crates' Debug and Trace never go in (wgpu's
//!   alone would fill it in seconds). `log::set_max_level` follows it, so a
//!   record below it is never formatted: `log!` checks the level before
//!   anything else, and the file is written only past that.
//! - At most [`MAX_BYTES`] a file: past that it becomes [`PREVIOUS`] (the
//!   one before goes) and a new one starts, so the log never holds more
//!   than twice that. At launch any other file of ours there goes, and any
//!   not written for [`KEEP_DAYS`] days. Nothing is written until there is
//!   something to say.
//! - A panic is written with where it happened and a backtrace, and pushed
//!   to the disk, before Rust's own hook runs; a fatal signal (an abort that
//!   is no panic: an Objective-C exception, a fault) writes one line from
//!   its handler, which then lets the system do what it would have.
//! - A run a crash ended is said once, at the next launch
//!   ([`tell_of_crash`]): the log is read as it opens, before this run
//!   writes, and says itself that it was told, so nothing else keeps track.
//! - Echoed on stderr as before (`env_logger`, `RUST_LOG`, the app's
//!   `cad-app`) where someone reads it: a terminal, the harness, a
//!   helper's own log file. The harness's lines (`harness: …`) are echoed
//!   as they are whatever the level: the visual tests read them.
//!
//! The harness and the outputs helper (`--outputs`, whose stderr is its own
//! log file) write no file unless `CAD_LOG_DIR`
//! names a folder for one; tests install nothing. No GPUI.

use cad_words::ui::logging as words;
use serde::{Deserialize, Serialize};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError, TryLockError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The log's folder in the support folder, beside Recovery.
pub const FOLDER: &str = "Logs";
/// The file written to, named for the app (cad-brand).
pub const FILE: &str = concat!(cad_brand::app_id!(), ".log");
/// The one before it, once it reached [`MAX_BYTES`].
pub const PREVIOUS: &str = concat!(cad_brand::app_id!(), ".1.log");
/// How big the file grows before it starts afresh: 2 MB, so the log never
/// takes more than 4 MB with the one before. At the Error level that is
/// thousands of failures; at Debug, a long session.
pub const MAX_BYTES: u64 = 2 * 1024 * 1024;
/// The most one record holds; a longer one is cut, saying by how much.
pub const MAX_RECORD: usize = 64 * 1024;
/// A file of ours not written for this many days goes at launch.
pub const KEEP_DAYS: u64 = 30;
/// A folder for the log under the harness or as a helper, where none is
/// written otherwise (a script that wants to read it, a forced crash).
pub const DIR_ENV: &str = "CAD_LOG_DIR";
/// The harness's own lines' target (`harness.rs`).
pub const HARNESS: &str = "harness";

/// How much goes in the log: Settings › General › Log level.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Errors, exceptions and panics: what went wrong, nothing else.
    #[default]
    Error,
    Warning,
    Info,
    Debug,
    Trace,
}

impl Level {
    pub const ALL: [Level; 5] = [
        Level::Error,
        Level::Warning,
        Level::Info,
        Level::Debug,
        Level::Trace,
    ];

    /// Its name in Settings.
    pub fn label(self) -> &'static str {
        match self {
            Level::Error => words::ERROR.text(),
            Level::Warning => words::WARNING.text(),
            Level::Info => words::INFO.text(),
            Level::Debug => words::DEBUG.text(),
            Level::Trace => words::TRACE.text(),
        }
    }

    /// Its name in the settings file and `settings.set`'s value.
    pub fn id(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warning => "warning",
            Level::Info => "info",
            Level::Debug => "debug",
            Level::Trace => "trace",
        }
    }

    /// A level by its id or name, `warn` too (as `RUST_LOG` says it).
    pub fn parse(s: &str) -> Option<Level> {
        let s = s.trim();
        if s.eq_ignore_ascii_case("warn") {
            return Some(Level::Warning);
        }
        Level::ALL
            .into_iter()
            .find(|l| l.id().eq_ignore_ascii_case(s))
    }

    pub fn filter(self) -> log::LevelFilter {
        match self {
            Level::Error => log::LevelFilter::Error,
            Level::Warning => log::LevelFilter::Warn,
            Level::Info => log::LevelFilter::Info,
            Level::Debug => log::LevelFilter::Debug,
            Level::Trace => log::LevelFilter::Trace,
        }
    }
}

/// What this process is, for where its log goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The app with its window.
    App,
    /// A scripted run (`--script`, `--screenshot`).
    Harness,
    /// `--outputs`: no window, stderr its log.
    Helper,
}

impl Mode {
    /// Whether records are echoed on stderr: when `RUST_LOG` asks, and
    /// where someone reads it (a terminal, the harness's caller, a
    /// helper's log file). Opened from the Finder nobody does, and nothing
    /// is formatted for it.
    pub fn echoes(self, rust_log: bool, terminal: bool) -> bool {
        rust_log || terminal || self != Mode::App
    }

    /// The log's folder: `env` (`CAD_LOG_DIR`) when set, else the
    /// app's in the support folder; none for a scripted run or a helper.
    pub fn folder(self, env: Option<PathBuf>, support: Option<PathBuf>) -> Option<PathBuf> {
        match (env, self) {
            (Some(dir), _) => Some(dir),
            (None, Mode::App) => support.map(|s| s.join(FOLDER)),
            (None, _) => None,
        }
    }
}

/// Records never logged, at any level: `tracing`'s span lifecycle, which
/// gpui's instrumented code (its sum tree's cursor, text layout's hot
/// path) sends to `log` for every span once `log::max_level` is past
/// Info, many lines a frame.
pub fn noise(target: &str) -> bool {
    target.starts_with("tracing::span")
}

/// Whether a record of `target` below Info goes in the file: the app's
/// own, the engine's and the harness's do, other crates' never.
pub fn ours(target: &str) -> bool {
    ["cad", "pdm", "velarium"]
        .iter()
        .any(|p| target.starts_with(p))
        || [
            cad_kernel::launcher::LOG_TARGET,
            HARNESS,
            "panic",
            "crash",
            "session",
        ]
        .contains(&target)
}

/// Seconds east of UTC at `secs` here (summer time included), from the C
/// library: the app has no time-zone database.
fn local_offset(secs: i64) -> i64 {
    #[cfg(unix)]
    {
        let t = secs as libc::time_t;
        // SAFETY: localtime_r writes into `tm`, which outlives the call; a
        // null result leaves it unread
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if !unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
            return tm.tm_gmtoff;
        }
    }
    let _ = secs;
    0
}

/// The offset last worked out, for the signal handler (which may not ask
/// the C library).
static OFFSET: AtomicI64 = AtomicI64::new(0);

/// A fixed buffer written without allocating: a signal handler's line.
struct Buf<'a> {
    bytes: &'a mut [u8],
    len: usize,
}

impl<'a> Buf<'a> {
    fn new(bytes: &'a mut [u8]) -> Self {
        Buf { bytes, len: 0 }
    }

    fn push(&mut self, s: &[u8]) {
        let n = s.len().min(self.bytes.len() - self.len);
        self.bytes[self.len..self.len + n].copy_from_slice(&s[..n]);
        self.len += n;
    }

    /// `n` in decimal, at least `width` digits.
    fn num(&mut self, n: u64, width: usize) {
        let mut digits = [b'0'; 20];
        let mut i = digits.len();
        let mut n = n;
        loop {
            i -= 1;
            digits[i] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        let width = width.min(digits.len());
        let start = i.min(digits.len() - width);
        self.push(&digits[start..]);
    }

    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

/// `local` seconds (UTC shifted by the offset) as `2026-10-30 14:03:12.345`:
/// arithmetic only, so the signal handler can use it (Howard Hinnant's
/// civil-from-days, as `pdm_time`).
fn stamp_into(w: &mut Buf, local: i64, ms: u32) {
    let days = local.div_euclid(86_400);
    let rem = local.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    w.num(y.max(0) as u64, 4);
    w.push(b"-");
    w.num(m as u64, 2);
    w.push(b"-");
    w.num(d as u64, 2);
    w.push(b" ");
    w.num((rem / 3600) as u64, 2);
    w.push(b":");
    w.num(((rem % 3600) / 60) as u64, 2);
    w.push(b":");
    w.num((rem % 60) as u64, 2);
    w.push(b".");
    w.num(u64::from(ms.min(999)), 3);
}

/// Local seconds and milliseconds as a record's time.
pub fn stamp_at(local: i64, ms: u32) -> String {
    let mut bytes = [0u8; 32];
    let mut w = Buf::new(&mut bytes);
    stamp_into(&mut w, local, ms);
    String::from_utf8_lossy(w.as_bytes()).into_owned()
}

/// `at` in local time, as a record says it.
pub fn stamp(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs() as i64;
    let offset = local_offset(secs);
    OFFSET.store(offset, Ordering::Relaxed);
    stamp_at(secs + offset, since.subsec_millis())
}

/// One record as the file has it: `2026-10-30 14:03:12.345 ERROR
/// target: message`, the message's further lines indented under it, cut
/// at [`MAX_RECORD`]; ends in a newline.
pub fn record(stamp: &str, level: &str, target: &str, message: &str) -> String {
    let (kept, cut) = if message.len() > MAX_RECORD {
        let mut end = MAX_RECORD;
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        (&message[..end], message.len() - end)
    } else {
        (message, 0)
    };
    let mut out = String::with_capacity(stamp.len() + level.len() + target.len() + kept.len() + 16);
    out.push_str(stamp);
    out.push(' ');
    out.push_str(level);
    for _ in level.len()..5 {
        out.push(' ');
    }
    out.push(' ');
    out.push_str(target);
    out.push(':');
    for (i, line) in kept.trim_end().split('\n').enumerate() {
        out.push_str(if i == 0 { " " } else { "\n    " });
        out.push_str(line.trim_end_matches('\r'));
    }
    if cut > 0 {
        out.push_str(&format!("\n    … ({cut} bytes more, not kept)"));
    }
    out.push('\n');
    out
}

/// Opens `path` to add to it, made if it is not there.
fn open_append(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
}

/// Housekeeping at launch: in `folder`, every file of ours but the log
/// and the one before it goes (an older app's, a third rotation),
/// and so does either when not written for [`KEEP_DAYS`] days; a log at
/// its limit becomes the one before. Never fails: a file it cannot touch
/// stays.
pub fn tidy(folder: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let keep = Duration::from_secs(KEEP_DAYS * 86_400);
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.starts_with(cad_brand::APP_ID) && name.ends_with(".log")) {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|age| age > keep);
        if stale || (name != FILE && name != PREVIOUS) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let file = folder.join(FILE);
    if std::fs::metadata(&file).is_ok_and(|m| m.len() >= MAX_BYTES) {
        let _ = std::fs::rename(&file, folder.join(PREVIOUS));
    }
}

/// The file being written, opened at its first record.
#[derive(Debug)]
pub struct Sink {
    folder: Option<PathBuf>,
    file: Option<std::fs::File>,
    /// Its length as this app knows it.
    size: u64,
    /// The session's line, written before its first record.
    session: Option<String>,
    /// Writing failed (the disk full, the folder not ours): not tried
    /// again this session, rather than fail at every record.
    failed: bool,
}

impl Sink {
    const fn none() -> Sink {
        Sink {
            folder: None,
            file: None,
            size: 0,
            session: None,
            failed: false,
        }
    }

    /// A log in `folder`, opened at its first record, `session` before it.
    pub fn new(folder: PathBuf, session: String) -> Sink {
        let size = std::fs::metadata(folder.join(FILE)).map_or(0, |m| m.len());
        Sink {
            folder: Some(folder),
            size,
            session: Some(session),
            ..Sink::none()
        }
    }

    /// How many bytes the file holds.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Adds `text` (whole lines): the file starts afresh first when it
    /// would go past [`MAX_BYTES`], the one it was kept as [`PREVIOUS`].
    pub fn append(&mut self, text: &str) -> std::io::Result<()> {
        let Some(folder) = self.folder.clone() else {
            return Ok(());
        };
        if self.failed {
            return Ok(());
        }
        let written = self.append_in(&folder, text);
        if written.is_err() {
            self.failed = true;
            self.file = None;
        }
        written
    }

    fn append_in(&mut self, folder: &Path, text: &str) -> std::io::Result<()> {
        if self.file.is_none() {
            std::fs::create_dir_all(folder)?;
            let file = open_append(&folder.join(FILE))?;
            self.size = file.metadata()?.len();
            self.file = Some(file);
            if let Some(session) = self.session.take() {
                self.write(folder, &session)?;
            }
        }
        self.write(folder, text)
    }

    fn write(&mut self, folder: &Path, text: &str) -> std::io::Result<()> {
        let len = text.len() as u64;
        if self.size > 0 && self.size + len > MAX_BYTES {
            self.file = None;
            match std::fs::rename(folder.join(FILE), folder.join(PREVIOUS)) {
                // another copy of the app moved it a moment ago
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            self.file = Some(open_append(&folder.join(FILE))?);
            self.size = 0;
        }
        if let Some(file) = &mut self.file {
            file.write_all(text.as_bytes())?;
            self.size += len;
        }
        Ok(())
    }

    /// Pushes what was written to the disk: a panic's record, before the
    /// process goes.
    fn sync(&self) {
        if let Some(file) = &self.file {
            let _ = file.sync_data();
        }
    }
}

/// The one logger, `log`'s.
struct Logger {
    /// Settings' level, a `log::LevelFilter` as a number.
    level: AtomicUsize,
    mode: OnceLock<Mode>,
    /// stderr's (`env_logger`), and how much it takes.
    echo: OnceLock<(Box<dyn log::Log>, log::LevelFilter)>,
    sink: Mutex<Sink>,
    /// The log's folder, when there is a file: also for a panic that finds
    /// the sink taken.
    folder: OnceLock<PathBuf>,
}

static LOGGER: Logger = Logger {
    level: AtomicUsize::new(log::LevelFilter::Error as usize),
    mode: OnceLock::new(),
    echo: OnceLock::new(),
    sink: Mutex::new(Sink::none()),
    folder: OnceLock::new(),
};

/// `log` has this logger (`init`): tests and other binaries never do.
static INSTALLED: AtomicBool = AtomicBool::new(false);

fn filter_of(n: usize) -> log::LevelFilter {
    [
        log::LevelFilter::Off,
        log::LevelFilter::Error,
        log::LevelFilter::Warn,
        log::LevelFilter::Info,
        log::LevelFilter::Debug,
        log::LevelFilter::Trace,
    ]
    .get(n)
    .copied()
    .unwrap_or(log::LevelFilter::Error)
}

impl Logger {
    fn file_filter(&self) -> log::LevelFilter {
        filter_of(self.level.load(Ordering::Relaxed))
    }

    fn harness(&self) -> bool {
        self.mode.get() == Some(&Mode::Harness)
    }

    /// The most any record can reach: the file's level, stderr's, and the
    /// harness's lines (Info).
    fn max(&self) -> log::LevelFilter {
        let echo = self
            .echo
            .get()
            .map_or(log::LevelFilter::Off, |(_, filter)| *filter);
        let harness = if self.harness() {
            log::LevelFilter::Info
        } else {
            log::LevelFilter::Off
        };
        self.file_filter().max(echo).max(harness)
    }

    fn to_file(&self, level: log::Level, target: &str) -> bool {
        self.folder.get().is_some()
            && level <= self.file_filter()
            && (level <= log::Level::Info || ours(target))
    }

    /// A record formatted already, written at once whatever holds the
    /// sink, and pushed to the disk: a panic's.
    fn write_now(&self, text: &str) {
        let until = Instant::now() + Duration::from_millis(200);
        loop {
            let mut sink = match self.sink.try_lock() {
                Ok(sink) => sink,
                Err(TryLockError::Poisoned(p)) => p.into_inner(),
                // this thread panicked writing, or another is a moment
                // from done
                Err(TryLockError::WouldBlock) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(2));
                    continue;
                }
                Err(TryLockError::WouldBlock) => break,
            };
            let _ = sink.append(text);
            sink.sync();
            return;
        }
        if let Some(folder) = self.folder.get()
            && let Ok(mut file) = open_append(&folder.join(FILE))
        {
            let _ = file.write_all(text.as_bytes());
            let _ = file.sync_data();
        }
    }
}

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        if noise(m.target()) {
            return false;
        }
        self.to_file(m.level(), m.target())
            || self.echo.get().is_some_and(|(e, _)| e.enabled(m))
            || (self.harness() && m.target() == HARNESS)
    }

    fn log(&self, record: &log::Record) {
        // a log line is English whatever language shows: a message formatted into it is asked for in English
        cad_words::in_english(|| self.log_english(record));
    }

    fn flush(&self) {
        self.flush_sinks();
    }
}

impl Logger {
    fn log_english(&self, record: &log::Record) {
        let (level, target) = (record.level(), record.target());
        if noise(target) {
            return;
        }
        if self.harness() && target == HARNESS {
            // as they are: the visual tests read them (`tools/visual`)
            eprintln!("{}", record.args());
        } else if let Some((echo, _)) = self.echo.get()
            && echo.enabled(record.metadata())
        {
            echo.log(record);
        }
        if self.to_file(level, target) {
            // formatted before the sink is taken: a Display that panics
            // never holds it
            let message = record.args().to_string();
            // the harness's lines name it already, as stderr needs
            let message = match target {
                HARNESS => message.strip_prefix("harness: ").unwrap_or(&message),
                _ => &message,
            };
            let line = self::record(&stamp(SystemTime::now()), level.as_str(), target, message);
            let mut sink = self.sink.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = sink.append(&line);
        }
    }

    fn flush_sinks(&self) {
        if let Some((echo, _)) = self.echo.get() {
            echo.flush();
        }
    }
}

/// Makes this logger `log`'s, at launch (`cad-app`'s `main`): the
/// file for `mode` (its folder tidied, made if missing), `echo` for
/// stderr, the panic hook and the fatal signals' handler. Once only.
pub fn init(mode: Mode, echo: Option<(Box<dyn log::Log>, log::LevelFilter)>) {
    if LOGGER.mode.set(mode).is_err() {
        return;
    }
    if let Some(echo) = echo {
        let _ = LOGGER.echo.set(echo);
    }
    let env = std::env::var_os(DIR_ENV)
        .filter(|d| !d.is_empty())
        .map(PathBuf::from);
    if let Some(folder) = mode.folder(env, crate::settings::support_dir()) {
        let now = SystemTime::now();
        let _ = std::fs::create_dir_all(&folder);
        tidy(&folder, now);
        // before this run writes: its session's first record would hide it
        *LAST_CRASH.lock().unwrap_or_else(PoisonError::into_inner) =
            log_end(&folder.join(FILE)).and_then(|text| crash_in(&text));
        // the log's own records are English, as every other line is
        // (`Logger::log`): they are written past it
        let who = words::volastra_cad_brand_pid_id(&(cad_brand::VERSION), &(std::process::id()))
            .english();
        let session = record(
            &stamp(now),
            "INFO",
            "session",
            &words::who_started(&who).english(),
        );
        *LOGGER.sink.lock().unwrap_or_else(PoisonError::into_inner) =
            Sink::new(folder.clone(), session);
        let _ = LOGGER.folder.set(folder.clone());
        #[cfg(unix)]
        fatal::install(&folder.join(FILE), who);
        install_panic_hook();
    }
    if log::set_logger(&LOGGER).is_ok() {
        INSTALLED.store(true, Ordering::Relaxed);
        log::set_max_level(LOGGER.max());
    }
}

/// The `crash` records' target, and what one says once the next launch
/// has told of the one before it.
const CRASH: &str = "crash";
/// The record after a panic a command's guard caught (`panic_caught`).
const CAUGHT: &str = "caught";
const TOLD: cad_words::Msg = words::TOLD_OF_THE_STOP_ABOVE_AT;

/// How much of the log's end is read for it: a panic's record with its
/// backtrace is far less, and a launch reads no more than it needs.
const CRASH_TAIL: u64 = 256 * 1024;

/// A crash nobody has been told of, found as the log opened.
static LAST_CRASH: Mutex<Option<LastCrash>> = Mutex::new(None);

/// How the last run ended, when a crash ended it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastCrash {
    /// When, to the minute, as the log has it: `2026-11-06 18:56`.
    pub when: String,
    /// What stopped it, in the log's words: the panic's first line, or the
    /// signal's where no panic came first (a fault, an abort in C).
    pub why: String,
}

/// A record's first line: its stamp, target and message.
fn head(line: &str) -> Option<(&str, &str, &str)> {
    let stamp = line.get(..23)?;
    if !stamp.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let (_level, rest) = line.get(24..)?.trim_start().split_once(' ')?;
    let (target, message) = rest.trim_start().split_once(": ")?;
    Some((stamp, target, message))
}

/// The crash `log` ends on, if nobody has been told of it. A session
/// started since it means a run that went on without saying so (a build
/// from before this), and it is old news.
pub fn crash_in(log: &str) -> Option<LastCrash> {
    let mut crash: Option<(&str, &str)> = None;
    for (stamp, target, message) in log.lines().rev().filter_map(head) {
        match (target, crash) {
            // by its English, as it is written whatever language shows
            (CRASH, None) if message == TOLD.english() => return None,
            (CRASH, None) => crash = Some((stamp, message)),
            ("session", None) => return None,
            // the app went on past that one: it did not stop this run
            ("session" | CAUGHT, Some(_)) => break,
            // the panic that reached AppKit's frames comes second, saying
            // only that it could not unwind: the one before it is the cause
            ("panic", Some(_)) if !message.ends_with("panic in a function that cannot unwind") => {
                let (when, _) = crash?;
                return Some(LastCrash {
                    when: when.get(..16)?.to_owned(),
                    why: message.to_owned(),
                });
            }
            _ => {}
        }
    }
    let (when, why) = crash?;
    Some(LastCrash {
        when: when.get(..16)?.to_owned(),
        why: why.to_owned(),
    })
}

/// The end of the log at `path`, when there is one.
fn log_end(path: &Path) -> Option<String> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(CRASH_TAIL)))
        .ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The crash that ended the last run, once: the log then says it was told,
/// so the next launch says nothing. None under the harness and in tests,
/// which read no log.
pub fn tell_of_crash() -> Option<LastCrash> {
    let crash = LAST_CRASH
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()?;
    LOGGER.write_now(&record(
        &stamp(SystemTime::now()),
        "INFO",
        CRASH,
        TOLD.english(),
    ));
    Some(crash)
}

/// A panic of `what` was caught and the app goes on. Written after the panic's
/// own record, so that a later fault's note does not blame it (`crash_in`).
pub fn panic_caught(what: &str) {
    let said = words::what_caught_and_volastra_went_on(&what).english();
    LOGGER.write_now(&record(&stamp(SystemTime::now()), "ERROR", CAUGHT, &said));
}

/// Settings' level, live: what goes in the file from now on.
pub fn set_level(level: Level) {
    LOGGER
        .level
        .store(level.filter() as usize, Ordering::Relaxed);
    if INSTALLED.load(Ordering::Relaxed) {
        log::set_max_level(LOGGER.max());
    }
}

/// Where the log is and how many bytes it holds, for Settings: under the
/// harness, where none is written, where the app's would be, empty.
pub fn shown() -> (Option<PathBuf>, u64) {
    match LOGGER.folder.get() {
        Some(folder) => {
            let size = LOGGER
                .sink
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .size();
            (Some(folder.join(FILE)), size)
        }
        None => (
            Mode::App
                .folder(None, crate::settings::support_dir())
                .map(|f| f.join(FILE)),
            0,
        ),
    }
}

/// What Settings says of the file under its path.
pub fn note(bytes: u64) -> String {
    let size = match bytes {
        0 => words::NOTHING_LOGGED_YET.text().to_owned(),
        b if b < 1024 => words::b_bytes(&b).to_string(),
        b if b < 1024 * 1024 => format!("{} KB", b.div_ceil(1024)),
        b => cad_words::Shown::new(format!("{:.1} MB", b as f64 / (1024.0 * 1024.0))).to_string(),
    };
    words::size_at_max_bytes_mb_it(&(MAX_BYTES / (1024 * 1024)), &size).to_string()
}

fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        LOGGER.write_now(&panic_record(info, SystemTime::now()));
        default(info);
    }));
}

/// A panic as the file has it: the thread, where, the message, and a
/// backtrace (captured whatever `RUST_BACKTRACE` says: a release build
/// has line tables, `Cargo.toml`'s profile).
fn panic_record(info: &std::panic::PanicHookInfo<'_>, at: SystemTime) -> String {
    let thread = std::thread::current();
    let payload = info.payload();
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or(words::NO_MESSAGE.english());
    let place = info
        .location()
        .map(|l| words::at_file_line_column(&l.column(), &l.file(), &l.line()).english())
        .unwrap_or_default();
    let backtrace = std::backtrace::Backtrace::force_capture();
    record(
        &stamp(at),
        "ERROR",
        "panic",
        &words::thread_unnamed_panicked_place_message_backtrace(
            &backtrace,
            &message,
            &place,
            &thread.name().unwrap_or("<unnamed>"),
        )
        .english(),
    )
}

/// A process that stops by a signal writes one line: a panic that could
/// not unwind (it reached AppKit's frames) or Rust's abort says SIGABRT
/// after the panic's record; an Objective-C exception through Rust, a
/// fault or an abort in C code says it alone. Only what a signal handler
/// may do: the line made in a buffer on the stack, `open`, `write`,
/// `close`; then the handler that was there before runs (Rust's, which
/// tells a stack overflow), or the system's own, so a crash report is
/// still written.
#[cfg(unix)]
mod fatal {
    use super::{Buf, OFFSET, stamp_into};
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt as _;
    use std::path::Path;
    use std::sync::OnceLock;
    use std::sync::atomic::Ordering;

    const SIGNALS: [libc::c_int; 6] = [
        libc::SIGABRT,
        libc::SIGSEGV,
        libc::SIGBUS,
        libc::SIGILL,
        libc::SIGFPE,
        libc::SIGTRAP,
    ];

    /// The log file, and who says it (`CAD 0.0.1 (pid 4242)`).
    static PATH: OnceLock<CString> = OnceLock::new();
    static WHO: OnceLock<String> = OnceLock::new();
    /// The handlers there before, in `SIGNALS`' order.
    static BEFORE: OnceLock<[libc::sigaction; 6]> = OnceLock::new();

    pub(super) fn install(path: &Path, who: String) {
        let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
            return;
        };
        let _ = PATH.set(path);
        let _ = WHO.set(who);
        // SAFETY: sigaction(2) with a zeroed struct to read into, then
        // ours filled as it asks; the handler only does what a signal
        // handler may (`on_fatal`)
        unsafe {
            let mut before: [libc::sigaction; 6] = std::mem::zeroed();
            for (i, &sig) in SIGNALS.iter().enumerate() {
                libc::sigaction(sig, std::ptr::null(), &mut before[i]);
            }
            if BEFORE.set(before).is_err() {
                return;
            }
            for &sig in &SIGNALS {
                let mut act: libc::sigaction = std::mem::zeroed();
                act.sa_sigaction = on_fatal as *const () as libc::sighandler_t;
                // on the thread's alternate stack where it has one, as
                // Rust's own handler for a stack overflow needs
                act.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
                libc::sigemptyset(&mut act.sa_mask);
                libc::sigaction(sig, &act, std::ptr::null_mut());
            }
        }
    }

    fn name(sig: libc::c_int) -> &'static [u8] {
        match sig {
            libc::SIGABRT => b"SIGABRT (aborted)",
            libc::SIGSEGV => b"SIGSEGV (a bad memory access)",
            libc::SIGBUS => b"SIGBUS (a bad memory access)",
            libc::SIGILL => b"SIGILL (an illegal instruction)",
            libc::SIGFPE => b"SIGFPE (an arithmetic fault)",
            libc::SIGTRAP => b"SIGTRAP (a trap)",
            _ => b"a signal",
        }
    }

    /// The line for `sig` at `local` seconds and `ms` into `buf`; its
    /// length.
    pub(super) fn line(buf: &mut [u8], local: i64, ms: u32, who: &[u8], sig: libc::c_int) -> usize {
        let mut w = Buf::new(buf);
        stamp_into(&mut w, local, ms);
        w.push(b" ERROR crash: ");
        w.push(who);
        w.push(b" stopped by ");
        w.push(name(sig));
        w.push(b"\n");
        w.len
    }

    extern "C" fn on_fatal(sig: libc::c_int, info: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
        if let Some(path) = PATH.get() {
            let mut buf = [0u8; 256];
            // SAFETY: clock_gettime, open, write, fsync and close are
            // async-signal-safe; the buffer is this frame's
            unsafe {
                let mut ts: libc::timespec = std::mem::zeroed();
                libc::clock_gettime(libc::CLOCK_REALTIME, &mut ts);
                let who = WHO
                    .get()
                    .map_or(cad_brand::APP.as_bytes(), |w| w.as_bytes());
                let n = line(
                    &mut buf,
                    ts.tv_sec as i64 + OFFSET.load(Ordering::Relaxed),
                    (ts.tv_nsec / 1_000_000) as u32,
                    who,
                    sig,
                );
                let fd = libc::open(
                    path.as_ptr(),
                    libc::O_WRONLY | libc::O_APPEND | libc::O_CREAT | libc::O_CLOEXEC,
                    0o644 as libc::c_uint,
                );
                if fd >= 0 {
                    libc::write(fd, buf.as_ptr().cast(), n);
                    libc::fsync(fd);
                    libc::close(fd);
                }
            }
        }
        // SAFETY: the handler there before, called as it was installed to
        // be, else the system's default with the signal raised again
        unsafe { chain(sig, info, ctx) }
    }

    unsafe fn chain(sig: libc::c_int, info: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
        let before = BEFORE
            .get()
            .and_then(|b| SIGNALS.iter().position(|&s| s == sig).map(|i| b[i]));
        let handler = before.map_or(libc::SIG_DFL, |b| b.sa_sigaction);
        unsafe {
            if handler == libc::SIG_DFL || handler == libc::SIG_IGN {
                // blocked while this runs: delivered, as the system's,
                // once it returns (a fault comes back by itself)
                let mut act: libc::sigaction = std::mem::zeroed();
                act.sa_sigaction = libc::SIG_DFL;
                libc::sigemptyset(&mut act.sa_mask);
                libc::sigaction(sig, &act, std::ptr::null_mut());
                libc::raise(sig);
            } else if before.is_some_and(|b| b.sa_flags & libc::SA_SIGINFO != 0) {
                let f: extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void) =
                    std::mem::transmute(handler);
                f(sig, info, ctx);
            } else {
                let f: extern "C" fn(libc::c_int) = std::mem::transmute(handler);
                f(sig);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cad-logging-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A panic the app went on past is not what stopped it later.
    #[test]
    fn a_panic_caught_is_no_cause_of_a_later_crash() {
        let log = "\
2026-11-06 18:49:29.867 INFO  session: CAD 0.0.1 (pid 7) started
2026-11-06 18:50:00.000 ERROR panic: thread 'main' panicked at a.rs:1:1: it went wrong
2026-11-06 18:50:00.100 ERROR caught: Extruded Cut: caught, and the app went on
";
        assert_eq!(crash_in(log), None, "it went on");
        let fault = "2026-11-06 18:56:38.015 ERROR crash: CAD 0.0.1 (pid 7) stopped by SIGSEGV (a bad memory access)\n";
        assert_eq!(
            crash_in(&format!("{log}{fault}")).map(|c| c.why),
            Some("CAD 0.0.1 (pid 7) stopped by SIGSEGV (a bad memory access)".to_owned())
        );
    }

    /// A crash is said with the panic that caused it, not the second one
    /// saying it could not unwind; once told, or with a run since, not again.
    #[test]
    fn the_next_launch_is_told_of_a_crash_once() {
        let log = "\
2026-11-06 18:49:29.867 INFO  session: CAD 0.0.1 (pid 7) started
2026-11-06 18:50:00.000 ERROR engine: feature.update failed: it could not
2026-11-06 18:56:37.844 ERROR panic: thread 'main' panicked at a.rs:1:1: it went wrong
       0: std::backtrace_rs::backtrace::libunwind::trace
                 at /rustc/library/std/src/backtrace.rs:117:9
2026-11-06 18:56:37.999 ERROR panic: thread 'main' panicked at /rustc/core/src/panicking.rs:225:5: panic in a function that cannot unwind
       0: std::backtrace_rs::backtrace::libunwind::trace
2026-11-06 18:56:38.015 ERROR crash: CAD 0.0.1 (pid 7) stopped by SIGABRT (aborted)
";
        assert_eq!(
            crash_in(log),
            Some(LastCrash {
                when: "2026-11-06 18:56".into(),
                why: "thread 'main' panicked at a.rs:1:1: it went wrong".into(),
            })
        );
        let told = record("2026-11-06 19:00:00.000", "INFO", CRASH, TOLD.english());
        assert_eq!(crash_in(&format!("{log}{told}")), None, "said once");
        let since = record("2026-11-06 19:00:00.000", "INFO", "session", "started");
        assert_eq!(crash_in(&format!("{log}{since}")), None, "old news");
        // no panic came first: the signal's line says it
        let fault = "2026-11-06 18:49:29.867 INFO  session: CAD 0.0.1 (pid 7) started\n\
                     2026-11-06 18:56:38.015 ERROR crash: CAD 0.0.1 (pid 7) stopped by SIGSEGV (a bad memory access)\n";
        assert_eq!(
            crash_in(fault).map(|c| c.why),
            Some("CAD 0.0.1 (pid 7) stopped by SIGSEGV (a bad memory access)".to_owned())
        );
        // a panic on a thread that did not stop the app is no crash
        assert_eq!(
            crash_in("2026-11-06 18:56:37.844 ERROR panic: thread 'x' panicked: it went wrong\n"),
            None
        );
        // a read that starts part way through a record, or an empty log
        assert_eq!(crash_in("    at /rustc/library\n"), None);
        assert_eq!(crash_in(""), None);
    }

    #[test]
    fn a_record_is_one_line_its_further_lines_indented_under_it() {
        let r = record(
            "2026-10-30 14:03:12.345",
            "ERROR",
            "cad_ui::files",
            "Save failed\nTraceback:\r\n  File x\n",
        );
        assert_eq!(
            r,
            "2026-10-30 14:03:12.345 ERROR cad_ui::files: Save failed\n    Traceback:\n      File x\n"
        );
        let w = record("t", "WARN", "a", "b");
        assert_eq!(w, "t WARN  a: b\n", "levels line up");
    }

    #[test]
    fn a_long_record_is_cut_and_says_by_how_much() {
        let long = "é".repeat(MAX_RECORD);
        let r = record("t", "ERROR", "a", &long);
        assert!(r.len() < MAX_RECORD + 100);
        assert!(r.contains(&format!(
            "({} bytes more, not kept)",
            long.len() - MAX_RECORD
        )));
    }

    #[test]
    fn times_are_local_and_read_as_written() {
        // 2026-10-30 06:03:12 UTC, and eight hours east
        let secs = 1_793_340_192;
        assert_eq!(stamp_at(secs, 17), "2026-10-30 06:03:12.017");
        assert_eq!(stamp_at(secs + 8 * 3600, 999), "2026-10-30 14:03:12.999");
        assert_eq!(stamp_at(0, 0), "1970-01-01 00:00:00.000");
        assert_eq!(
            stamp_at(951_825_600, 5),
            "2000-02-29 12:00:00.005",
            "a leap day"
        );
    }

    #[test]
    fn levels_read_and_write_as_settings_has_them() {
        for l in Level::ALL {
            assert_eq!(Level::parse(l.id()), Some(l));
            assert_eq!(Level::parse(l.label()), Some(l));
            let json = serde_json::to_value(l).unwrap();
            assert_eq!(json, serde_json::json!(l.id()));
        }
        assert_eq!(Level::parse("warn"), Some(Level::Warning));
        assert_eq!(Level::parse("loud"), None);
        assert_eq!(Level::default(), Level::Error, "errors only unless asked");
        assert!(Level::Error.filter() < Level::Trace.filter());
    }

    #[test]
    fn only_the_app_writes_a_file_unless_a_folder_is_named() {
        let support = Some(PathBuf::from("/support"));
        assert_eq!(
            Mode::App.folder(None, support.clone()),
            Some(PathBuf::from("/support/Logs"))
        );
        assert_eq!(Mode::Harness.folder(None, support.clone()), None);
        assert_eq!(Mode::Helper.folder(None, support.clone()), None);
        let named = Some(PathBuf::from("/tmp/x"));
        assert_eq!(Mode::Harness.folder(named.clone(), support), named);
        // stderr: a terminal, RUST_LOG, the harness and the helpers
        assert!(!Mode::App.echoes(false, false), "opened from the Finder");
        assert!(Mode::App.echoes(false, true));
        assert!(Mode::App.echoes(true, false));
        assert!(Mode::Harness.echoes(false, false));
        assert!(Mode::Helper.echoes(false, false));
    }

    #[test]
    fn other_crates_say_little() {
        assert!(ours("cad_ui::files"));
        assert!(ours("pdm_client"));
        assert!(ours("engine"));
        assert!(ours("harness"));
        assert!(!ours("wgpu_core::device"));
        assert!(!ours("gpui"));
        assert!(noise("tracing::span") && noise("tracing::span::active"));
        assert!(!noise("cad_ui"));
    }

    #[test]
    fn the_file_starts_afresh_at_its_limit_keeping_the_one_before() {
        let dir = scratch("rotate");
        let mut sink = Sink::new(dir.clone(), "session\n".into());
        assert!(!dir.join(FILE).exists(), "nothing written until a record");
        let line = format!("{}\n", "x".repeat(1023));
        let lines = (MAX_BYTES / 1024) as usize;
        // the session's line and all but one fill it to just under
        for _ in 0..lines - 1 {
            sink.append(&line).unwrap();
        }
        let first = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(first.starts_with("session\n"), "the session's line first");
        assert_eq!(first.len() as u64, sink.size());
        // a short one still fits; the one that would go past it starts a
        // new file
        sink.append("last\n").unwrap();
        let full = first.len() as u64 + 5;
        assert_eq!(sink.size(), full);
        sink.append(&line).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), line);
        assert_eq!(std::fs::metadata(dir.join(PREVIOUS)).unwrap().len(), full);
        assert!(full <= MAX_BYTES);
        assert_eq!(sink.size(), 1024);
        // and again: still two files
        for _ in 0..=lines {
            sink.append(&line).unwrap();
        }
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn launch_removes_what_is_old_or_not_ours_to_keep() {
        let dir = scratch("tidy");
        for name in [
            FILE,
            PREVIOUS,
            concat!(cad_brand::app_id!(), ".2.log"),
            concat!(cad_brand::app_id!(), ".3.log"),
            "notes.txt",
        ] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        tidy(&dir, SystemTime::now());
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, vec!["notes.txt", PREVIOUS, FILE]);
        // a month on, nothing written since: both go
        let later = SystemTime::now() + Duration::from_secs((KEEP_DAYS + 1) * 86_400);
        tidy(&dir, later);
        assert!(!dir.join(FILE).exists() && !dir.join(PREVIOUS).exists());
        assert!(dir.join("notes.txt").exists(), "never what is not ours");
        // a log at its limit is the one before at launch
        std::fs::write(dir.join(FILE), vec![b'x'; MAX_BYTES as usize]).unwrap();
        tidy(&dir, SystemTime::now());
        assert!(!dir.join(FILE).exists());
        assert_eq!(
            std::fs::metadata(dir.join(PREVIOUS)).unwrap().len(),
            MAX_BYTES
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_says_how_big_it_is_and_how_big_it_gets() {
        assert_eq!(
            note(0),
            "Nothing logged yet. When it reaches 2 MB, a new log is started and the previous one is kept."
        );
        assert!(note(512).starts_with("512 bytes."));
        assert!(note(1500).starts_with("2 KB."));
        assert!(note(3 * 1024 * 1024 / 2).starts_with("1.5 MB."));
    }

    #[cfg(unix)]
    #[test]
    fn a_signal_says_when_who_and_which_without_allocating() {
        let mut buf = [0u8; 256];
        let n = fatal::line(
            &mut buf,
            1_793_340_192,
            17,
            b"CAD 0.0.1 (pid 4242)",
            libc::SIGABRT,
        );
        assert_eq!(
            std::str::from_utf8(&buf[..n]).unwrap(),
            "2026-10-30 06:03:12.017 ERROR crash: CAD 0.0.1 (pid 4242) stopped by SIGABRT (aborted)\n"
        );
    }
}
