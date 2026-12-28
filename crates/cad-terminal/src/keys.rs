//! A key, a paste or the mouse as the bytes a terminal's programs read
//! (xterm's).

use alacritty_terminal::term::TermMode;

/// The modifiers held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Held {
    /// xterm's number for them, 1 for none.
    fn number(self) -> u8 {
        1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.ctrl)
    }
}

/// The bytes of a key: `key` as gpui names it (`a`, `enter`, `up`, `f5`),
/// `text` what it types where it types something. None for a key that says
/// nothing to a terminal.
pub(crate) fn bytes(key: &str, text: Option<&str>, held: Held, mode: TermMode) -> Option<Vec<u8>> {
    let app = mode.contains(TermMode::APP_CURSOR);
    let n = held.number();
    // a cursor key: its own letter, after the modifiers where there are any
    let cursor = |letter: char| {
        Some(if n > 1 {
            format!("\x1b[1;{n}{letter}").into_bytes()
        } else if app {
            format!("\x1bO{letter}").into_bytes()
        } else {
            format!("\x1b[{letter}").into_bytes()
        })
    };
    let numbered = |code: u8| {
        Some(if n > 1 {
            format!("\x1b[{code};{n}~").into_bytes()
        } else {
            format!("\x1b[{code}~").into_bytes()
        })
    };
    // F1 to F4
    let pf = |letter: char| {
        Some(if n > 1 {
            format!("\x1b[1;{n}{letter}").into_bytes()
        } else {
            format!("\x1bO{letter}").into_bytes()
        })
    };
    let meta = |b: &[u8]| {
        let mut out = Vec::with_capacity(b.len() + 1);
        if held.alt {
            out.push(0x1b);
        }
        out.extend_from_slice(b);
        Some(out)
    };
    match key {
        // a new line in what is typed, not its end: what agents and shells'
        // editors read Option and Return as
        "enter" if held.shift => Some(b"\x1b\r".to_vec()),
        "enter" => meta(b"\r"),
        "escape" => meta(b"\x1b"),
        "tab" if held.shift => Some(b"\x1b[Z".to_vec()),
        "tab" => meta(b"\t"),
        "backspace" if held.ctrl => meta(b"\x08"),
        "backspace" => meta(b"\x7f"),
        "up" => cursor('A'),
        "down" => cursor('B'),
        // a word at a time, as macOS's own terminals have Option's
        "right" if held.alt && !held.ctrl && !held.shift => Some(b"\x1bf".to_vec()),
        "left" if held.alt && !held.ctrl && !held.shift => Some(b"\x1bb".to_vec()),
        "right" => cursor('C'),
        "left" => cursor('D'),
        "home" => cursor('H'),
        "end" => cursor('F'),
        "insert" => numbered(2),
        "delete" => numbered(3),
        "pageup" => numbered(5),
        "pagedown" => numbered(6),
        "f1" => pf('P'),
        "f2" => pf('Q'),
        "f3" => pf('R'),
        "f4" => pf('S'),
        "f5" => numbered(15),
        "f6" => numbered(17),
        "f7" => numbered(18),
        "f8" => numbered(19),
        "f9" => numbered(20),
        "f10" => numbered(21),
        "f11" => numbered(23),
        "f12" => numbered(24),
        "space" if held.ctrl => meta(&[0]),
        _ if held.ctrl => {
            let c = control(key)?;
            meta(&[c])
        }
        "space" => meta(text.unwrap_or(" ").as_bytes()),
        _ => {
            let typed = text.filter(|t| !t.is_empty())?;
            // what Option composes is typed as it is composed; a key it
            // leaves alone goes as Meta
            if held.alt && typed == key {
                meta(typed.as_bytes())
            } else {
                Some(typed.as_bytes().to_vec())
            }
        }
    }
}

/// Control and a key.
fn control(key: &str) -> Option<u8> {
    let mut chars = key.chars();
    let (c, None) = (chars.next()?, chars.next()) else {
        return None;
    };
    Some(match c.to_ascii_lowercase() {
        c @ 'a'..='z' => c as u8 - b'a' + 1,
        '@' | '2' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '-' | '/' | '7' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    })
}

/// A paste, as a program that asked to know one reads it.
pub(crate) fn paste(text: &str, mode: TermMode) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if mode.contains(TermMode::BRACKETED_PASTE) {
        // what would end the paste early is not part of it
        let inner = text.replace('\x1b', "");
        format!("\x1b[200~{inner}\x1b[201~").into_bytes()
    } else {
        text.into_bytes()
    }
}

/// The mouse, as a program that reads it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Press,
    Release,
    /// Moved with it held.
    Drag,
}

pub(crate) fn mouse(
    button: Mouse,
    act: Act,
    (col, row): (usize, usize),
    held: Held,
    mode: TermMode,
) -> Option<Vec<u8>> {
    if !mode.intersects(TermMode::MOUSE_MODE) {
        return None;
    }
    if act == Act::Drag && !mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) {
        return None;
    }
    let mut code: u8 = match button {
        Mouse::Left => 0,
        Mouse::Middle => 1,
        Mouse::Right => 2,
        Mouse::WheelUp => 64,
        Mouse::WheelDown => 65,
    };
    if act == Act::Drag {
        code += 32;
    }
    code += 4 * u8::from(held.shift) + 8 * u8::from(held.alt) + 16 * u8::from(held.ctrl);
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if act == Act::Release { 'm' } else { 'M' };
        return Some(format!("\x1b[<{code};{};{}{end}", col + 1, row + 1).into_bytes());
    }
    // the old way says no place past 223
    let place = |n: usize| u8::try_from(n + 33).ok();
    let code = if act == Act::Release { 3 } else { code };
    Some(vec![0x1b, b'[', b'M', 32 + code, place(col)?, place(row)?])
}
