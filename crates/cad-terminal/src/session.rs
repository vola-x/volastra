//! A terminal: the shell on its pty, the emulator reading what it writes,
//! and what the view does to it. The shell's output is read on a thread of
//! its own; the view is woken once there is something new to draw, however
//! much came.

use crate::keys::{self, Act, Held, Mouse};
use crate::screen::{self, Screen};
use alacritty_terminal::Term;
use alacritty_terminal::event::{Event as TermEvent, EventListener, Notify as _, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg, Notifier};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::Rgb;
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// How many lines are kept behind the screen.
const HISTORY: usize = 10_000;

/// A terminal's size: cells, and a cell in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
    pub cell: (u16, u16),
}

impl Default for Size {
    fn default() -> Self {
        Size {
            cols: 100,
            rows: 24,
            cell: (8, 17),
        }
    }
}

impl Size {
    fn window(self) -> WindowSize {
        WindowSize {
            num_lines: self.rows,
            num_cols: self.cols,
            cell_width: self.cell.0,
            cell_height: self.cell.1,
        }
    }
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        usize::from(self.rows)
    }

    fn screen_lines(&self) -> usize {
        usize::from(self.rows)
    }

    fn columns(&self) -> usize {
        usize::from(self.cols)
    }
}

/// The theme's colours, for a program that asks which they are (an agent
/// choosing its light or dark look).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Palette {
    pub text: (u8, u8, u8),
    pub ground: (u8, u8, u8),
    pub cursor: (u8, u8, u8),
    pub ansi: [(u8, u8, u8); 16],
}

/// What a terminal starts.
#[derive(Clone, Debug, Default)]
pub struct Launch {
    /// The program and its arguments; none, the login shell.
    pub run: Option<(String, Vec<String>)>,
    pub folder: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    pub size: Size,
    pub palette: Palette,
}

/// What a terminal tells the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Its program named it; `None`, its own name again.
    Title(Option<String>),
    /// A program put text on the clipboard.
    Copy(String),
    Bell,
    /// Its shell ended.
    Ended,
}

/// What the emulator hears.
#[derive(Clone)]
struct Ear {
    shared: Arc<Shared>,
}

struct Shared {
    events: Mutex<Vec<Event>>,
    palette: Mutex<Palette>,
    size: Mutex<Size>,
    /// To write to the shell, once it runs.
    to: OnceLock<EventLoopSender>,
    /// The view was woken and has not drawn yet.
    woken: AtomicBool,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn say(&self, event: Event) {
        if let Ok(mut e) = self.events.lock() {
            e.push(event);
        }
        self.wake();
    }

    fn wake(&self) {
        if !self.woken.swap(true, Ordering::AcqRel) {
            (self.wake)();
        }
    }

    fn write(&self, bytes: Vec<u8>) {
        if let Some(to) = self.to.get() {
            let _ = to.send(Msg::Input(bytes.into()));
        }
    }
}

impl EventListener for Ear {
    fn send_event(&self, event: TermEvent) {
        let s = &self.shared;
        match event {
            TermEvent::Wakeup | TermEvent::MouseCursorDirty | TermEvent::CursorBlinkingChange => {
                s.wake();
            }
            TermEvent::Title(t) => s.say(Event::Title(Some(t))),
            TermEvent::ResetTitle => s.say(Event::Title(None)),
            TermEvent::ClipboardStore(_, text) => s.say(Event::Copy(text)),
            // the clipboard is the user's: a program does not read it
            TermEvent::ClipboardLoad(..) => {}
            TermEvent::ColorRequest(i, answer) => {
                let Ok(p) = s.palette.lock().map(|p| *p) else {
                    return;
                };
                let (r, g, b) = match i {
                    0..=15 => p.ansi[i],
                    257 => p.ground,
                    258 => p.cursor,
                    _ => p.text,
                };
                s.write(answer(Rgb { r, g, b }).into_bytes());
            }
            TermEvent::PtyWrite(text) => s.write(text.into_bytes()),
            TermEvent::TextAreaSizeRequest(answer) => {
                if let Ok(size) = s.size.lock().map(|z| *z) {
                    s.write(answer(size.window()).into_bytes());
                }
            }
            TermEvent::Bell => s.say(Event::Bell),
            TermEvent::Exit | TermEvent::ChildExit(_) => s.say(Event::Ended),
        }
    }
}

/// How much a press selects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Select {
    Text,
    /// A word (a double-click).
    Word,
    /// A line (a triple).
    Line,
}

/// A terminal.
pub struct Session {
    shared: Arc<Shared>,
    term: Arc<FairMutex<Term<Ear>>>,
    to: Notifier,
    size: Size,
    #[cfg(unix)]
    shell: i32,
    /// The shell's process, to ask what it started.
    #[cfg(windows)]
    shell: u32,
    /// The pty, to ask what runs in it.
    #[cfg(unix)]
    pty: std::fs::File,
}

impl Session {
    /// Starts one; `wake` is called, from any thread, once there is
    /// something new of it (until [`Session::drawn`], not again).
    pub fn start(launch: Launch, wake: impl Fn() + Send + Sync + 'static) -> io::Result<Session> {
        let shared = Arc::new(Shared {
            events: Mutex::default(),
            palette: Mutex::new(launch.palette),
            size: Mutex::new(launch.size),
            to: OnceLock::new(),
            woken: AtomicBool::new(false),
            wake: Box::new(wake),
        });
        let ear = Ear {
            shared: shared.clone(),
        };
        let mut env: HashMap<String, String> = HashMap::new();
        env.insert("TERM".into(), "xterm-256color".into());
        env.insert("COLORTERM".into(), "truecolor".into());
        env.insert("TERM_PROGRAM".into(), "xterm".into());
        // a windowed app has no locale of a shell's: its text is UTF-8
        // (Windows' console speaks UTF-16 to ConPTY, which writes UTF-8)
        if cfg!(unix)
            && ["LC_ALL", "LC_CTYPE", "LANG"]
                .iter()
                .all(|v| std::env::var_os(v).is_none())
        {
            let utf8 = if cfg!(target_os = "macos") {
                "UTF-8"
            } else {
                "C.UTF-8"
            };
            env.insert("LC_CTYPE".into(), utf8.into());
        }
        env.extend(launch.env);
        let shell = launch.run.unwrap_or_else(|| {
            (
                login_shell(),
                LOGIN.iter().map(|a| (*a).to_owned()).collect(),
            )
        });
        // ConPTY's command line names the program as it is given: one in a
        // folder with a space in its name is quoted here
        #[cfg(windows)]
        let shell = match shell.0.contains(' ') && !shell.0.starts_with('"') {
            true => (format!("\"{}\"", shell.0), shell.1),
            false => shell,
        };
        let options = tty::Options {
            shell: Some(tty::Shell::new(shell.0, shell.1)),
            working_directory: launch.folder.filter(|f| f.is_dir()),
            drain_on_exit: true,
            env,
            #[cfg(target_os = "windows")]
            escape_args: true,
        };
        let pty = tty::new(&options, launch.size.window(), 0)?;
        #[cfg(unix)]
        let (shell, file) = (pty.child().id() as i32, pty.file().try_clone()?);
        #[cfg(windows)]
        let shell = pty.child_watcher().pid().map_or(0, |p| p.get());
        let config = Config {
            scrolling_history: HISTORY,
            ..Config::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(config, &launch.size, ear.clone())));
        let reader = EventLoop::new(term.clone(), ear, pty, true, false)?;
        let sender = reader.channel();
        let _ = shared.to.set(sender.clone());
        reader.spawn();
        Ok(Session {
            shared,
            term,
            to: Notifier(sender),
            size: launch.size,
            #[cfg(any(unix, windows))]
            shell,
            #[cfg(unix)]
            pty: file,
        })
    }

    /// What it said since it was last asked.
    pub fn events(&self) -> Vec<Event> {
        self.shared
            .events
            .lock()
            .map(|mut e| std::mem::take(&mut *e))
            .unwrap_or_default()
    }

    /// What it shows; what comes after this wakes the view again.
    pub fn drawn(&self, focused: bool) -> Screen {
        self.shared.woken.store(false, Ordering::Release);
        screen::of(&self.term.lock(), focused)
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// As large as its view is.
    pub fn resize(&mut self, size: Size) {
        if size == self.size || size.cols < 2 || size.rows < 1 {
            return;
        }
        self.size = size;
        if let Ok(mut s) = self.shared.size.lock() {
            *s = size;
        }
        self.term.lock().resize(size);
        let _ = self.to.0.send(Msg::Resize(size.window()));
    }

    /// The theme changed.
    pub fn set_palette(&self, palette: Palette) {
        if let Ok(mut p) = self.shared.palette.lock() {
            *p = palette;
        }
    }

    fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    /// Writes to the shell, the screen at its newest line.
    pub fn write(&self, bytes: Vec<u8>) {
        {
            let mut t = self.term.lock();
            t.scroll_display(Scroll::Bottom);
            t.selection = None;
        }
        self.to.notify(bytes);
        self.shared.wake();
    }

    /// A key pressed; whether it says anything to a terminal.
    pub fn key(&self, key: &str, text: Option<&str>, held: Held) -> bool {
        match keys::bytes(key, text, held, self.mode()) {
            Some(b) => {
                self.write(b);
                true
            }
            None => false,
        }
    }

    pub fn paste(&self, text: &str) {
        if !text.is_empty() {
            self.write(keys::paste(text, self.mode()));
        }
    }

    /// Whether a program in it reads the mouse.
    pub fn reads_mouse(&self) -> bool {
        self.mode().intersects(TermMode::MOUSE_MODE)
    }

    /// The mouse, to a program that reads it.
    pub fn mouse(&self, button: Mouse, act: Act, cell: (usize, usize), held: Held) -> bool {
        match keys::mouse(button, act, cell, held, self.mode()) {
            Some(b) => {
                self.to.notify(b);
                true
            }
            None => false,
        }
    }

    /// The wheel: the lines kept, or the program's own where it has the
    /// whole screen.
    pub fn scroll(&self, lines: i32, cell: (usize, usize), held: Held) {
        if lines == 0 {
            return;
        }
        let mode = self.mode();
        let up = lines > 0;
        if mode.intersects(TermMode::MOUSE_MODE) {
            let button = if up { Mouse::WheelUp } else { Mouse::WheelDown };
            for _ in 0..lines.unsigned_abs().min(20) {
                self.mouse(button, Act::Press, cell, held);
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            let key = if up { "up" } else { "down" };
            let mut out = vec![];
            for _ in 0..lines.unsigned_abs().min(50) {
                out.extend(keys::bytes(key, None, Held::default(), mode).unwrap_or_default());
            }
            self.to.notify(out);
        } else {
            self.term.lock().scroll_display(Scroll::Delta(lines));
            self.shared.wake();
        }
    }

    /// To a page back or on, the oldest line or the newest.
    pub fn page(&self, up: bool) {
        self.term
            .lock()
            .scroll_display(if up { Scroll::PageUp } else { Scroll::PageDown });
        self.shared.wake();
    }

    fn point(&self, t: &Term<Ear>, (col, row): (usize, usize)) -> Point {
        let back = t.grid().display_offset() as i32;
        Point::new(
            Line(row as i32 - back),
            Column(col.min(t.columns().saturating_sub(1))),
        )
    }

    /// A press that begins a selection, in the left or right half of a cell.
    pub fn select(&self, what: Select, cell: (usize, usize), right: bool) {
        let mut t = self.term.lock();
        let at = self.point(&t, cell);
        let ty = match what {
            Select::Text => SelectionType::Simple,
            Select::Word => SelectionType::Semantic,
            Select::Line => SelectionType::Lines,
        };
        t.selection = Some(Selection::new(ty, at, side(right)));
        drop(t);
        self.shared.wake();
    }

    /// The selection carried on to a cell.
    pub fn select_to(&self, cell: (usize, usize), right: bool) {
        let mut t = self.term.lock();
        let at = self.point(&t, cell);
        if let Some(s) = &mut t.selection {
            s.update(at, side(right));
        }
        drop(t);
        self.shared.wake();
    }

    pub fn select_all(&self) {
        let mut t = self.term.lock();
        let top = Point::new(t.topmost_line(), Column(0));
        let end = Point::new(t.bottommost_line(), t.last_column());
        let mut s = Selection::new(SelectionType::Simple, top, Side::Left);
        s.update(end, Side::Right);
        t.selection = Some(s);
        drop(t);
        self.shared.wake();
    }

    pub fn clear_selection(&self) {
        self.term.lock().selection = None;
        self.shared.wake();
    }

    /// The text selected, if any.
    pub fn selected(&self) -> Option<String> {
        self.term
            .lock()
            .selection_to_string()
            .filter(|s| !s.is_empty())
    }

    /// Everything it shows and kept, as text (a test's, a script's).
    pub fn text(&self) -> String {
        let t = self.term.lock();
        t.bounds_to_string(
            Point::new(t.topmost_line(), Column(0)),
            Point::new(t.bottommost_line(), t.last_column()),
        )
    }

    /// The program running in it, where that is not its shell.
    #[cfg(unix)]
    pub fn running(&self) -> Option<String> {
        use std::os::fd::AsRawFd as _;
        // SAFETY: asks of a descriptor this holds open.
        let group = unsafe { libc::tcgetpgrp(self.pty.as_raw_fd()) };
        if group <= 0 || group == self.shell {
            return None;
        }
        Some(process_name(group).unwrap_or_else(|| "A program".into()))
    }

    /// Windows has no foreground of a console's: the program the shell
    /// started last that still runs.
    #[cfg(windows)]
    pub fn running(&self) -> Option<String> {
        crate::windows::started_by(self.shell)
    }

    #[cfg(not(any(unix, windows)))]
    pub fn running(&self) -> Option<String> {
        None
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // the reader ends, and with it the pty: the shell hears it hang up
        let _ = self.to.0.send(Msg::Shutdown);
    }
}

fn side(right: bool) -> Side {
    if right { Side::Right } else { Side::Left }
}

/// What the user's shell is started with, to start as a terminal's does.
#[cfg(unix)]
pub const LOGIN: &[&str] = &["-l"];
#[cfg(not(unix))]
pub const LOGIN: &[&str] = &["-NoLogo"];

/// The user's own shell: on Windows PowerShell, the newer (`pwsh`) where it
/// is installed.
#[cfg(windows)]
pub fn login_shell() -> String {
    crate::windows::powershell()
}

/// Its name, as a tab shows it.
pub fn shell_name() -> String {
    let shell = login_shell();
    let file = shell.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = file
        .strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".EXE"))
        .unwrap_or(file);
    match name {
        "" => "Terminal".into(),
        n => n.to_owned(),
    }
}

/// The user's own shell.
#[cfg(not(windows))]
pub fn login_shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if cfg!(target_os = "macos") {
                "/bin/zsh".into()
            } else {
                "/bin/sh".into()
            }
        })
}

/// A process's program, by the name it was run as (Claude Code's own file
/// is named for its version).
#[cfg(unix)]
fn process_name(pid: i32) -> Option<String> {
    first_arg(pid)
        .and_then(|run_as| {
            let name = run_as.rsplit('/').next()?;
            // a login shell's is "-zsh"
            let name = name.trim_start_matches('-');
            (!name.is_empty()).then(|| name.to_owned())
        })
        .or_else(|| kernel_name(pid))
}

/// What a process was run as: its first argument.
#[cfg(target_os = "macos")]
fn first_arg(pid: i32) -> Option<String> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size = 0usize;
    // SAFETY: asks how much there is, writing nothing but the size.
    let asked = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as u32,
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if asked != 0 || size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size];
    // SAFETY: writes at most the size given, which is the buffer's.
    let read = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as u32,
            buf.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if read != 0 {
        return None;
    }
    // how many arguments, the file's path, zeros to a whole word, then the
    // arguments
    let rest = buf.get(4..size)?;
    let path = rest.iter().position(|b| *b == 0)?;
    let args = &rest[path..];
    let start = args.iter().position(|b| *b != 0)?;
    let end = args[start..].iter().position(|b| *b == 0)?;
    String::from_utf8(args[start..start + end].to_vec()).ok()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn first_arg(pid: i32) -> Option<String> {
    let args = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let first = args.split(|b| *b == 0).next()?;
    String::from_utf8(first.to_vec()).ok()
}

/// A process's program, by the kernel's name for it.
#[cfg(target_os = "macos")]
fn kernel_name(pid: i32) -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: writes at most the length given.
    let n = unsafe { libc::proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    let n = usize::try_from(n).ok().filter(|n| *n > 0)?;
    String::from_utf8(buf[..n.min(buf.len())].to_vec()).ok()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn kernel_name(pid: i32) -> Option<String> {
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|s| s.trim().to_owned())
}
