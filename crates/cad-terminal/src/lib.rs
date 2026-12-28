//! # cad-terminal
//!
//! The Terminal panel's terminals: the user's own login shell on a pty, its screen as runs of
//! text in theme colours, the keys and the mouse as a shell's programs read
//! them, and the AI agents found on this computer to start in one.
//!
//! - [`session`]: a terminal, its shell and what it says.
//! - [`screen`]: what a terminal shows, for a view to draw.
//! - [`keys`]: a key or the mouse, as bytes.
//! - [`agents`]: which agents there are and how each starts.
//!
//! The emulator is Alacritty's (`alacritty_terminal`), which nothing
//! outside this crate sees. On Windows the shell is PowerShell on ConPTY
//! ([`windows`]).
//!
//! Rules for this crate: no GPUI, no colours of its own (a run says which of
//! the theme's, or the program's own).

pub mod agents;
pub mod keys;
pub mod screen;
pub mod session;
#[cfg(windows)]
pub mod windows;

pub use screen::{Colour, Cursor, CursorShape, Run, Screen, Style};
pub use session::{Event, Launch, Palette, Session, Size};

/// Whether terminals run on this system.
pub const BUILT: bool = cfg!(any(unix, windows));
