//! What a terminal shows: each line as runs of one style, for a view to
//! draw. Taken from the emulator under its lock, and drawn outside it.

use alacritty_terminal::Term;
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions as _;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::vte::ansi::{Color, CursorShape as Shape, NamedColor};

/// A colour a program asked for: the theme's, or one of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour {
    /// The text's own.
    Text,
    /// The terminal's background.
    Ground,
    /// One of the sixteen, the theme's.
    Ansi(u8),
    Rgb(u8, u8, u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// How a run looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub fg: Colour,
    /// None: the terminal's own background, not drawn.
    pub bg: Option<Colour>,
    pub bold: bool,
    pub italic: bool,
    pub dim: bool,
    pub underline: Underline,
    pub strike: bool,
    /// Inside the selection.
    pub selected: bool,
}

/// Text of one style, `cells` wide from `col`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub col: usize,
    pub cells: usize,
    pub text: String,
    pub style: Style,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Underline,
    Beam,
    Hollow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub col: usize,
    pub row: usize,
    pub shape: CursorShape,
    /// It is on a wide character.
    pub wide: bool,
}

/// What a terminal shows now.
#[derive(Clone, Debug, Default)]
pub struct Screen {
    pub cols: usize,
    pub rows: Vec<Vec<Run>>,
    /// Where typing goes, while it shows.
    pub cursor: Option<Cursor>,
    /// How many lines back of the newest it shows, of how many there are.
    pub back: usize,
    pub history: usize,
    /// A program reads the mouse itself (Shift and a drag selects still).
    pub mouse: bool,
    /// A program has the whole screen (an editor, an agent).
    pub whole: bool,
}

/// A palette colour as a program names it: the sixteen are the theme's, the
/// rest the standard cube and greys.
fn indexed(i: u8) -> Colour {
    match i {
        0..=15 => Colour::Ansi(i),
        16..=231 => {
            let n = i - 16;
            let step = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Colour::Rgb(step(n / 36), step(n / 6 % 6), step(n % 6))
        }
        _ => {
            let v = 8 + (i - 232) * 10;
            Colour::Rgb(v, v, v)
        }
    }
}

fn colour(c: Color, term_colour: impl Fn(usize) -> Option<(u8, u8, u8)>) -> Colour {
    // one a program set over the palette's (OSC 4)
    let over = |i: usize, c: Colour| match term_colour(i) {
        Some((r, g, b)) => Colour::Rgb(r, g, b),
        None => c,
    };
    match c {
        Color::Spec(rgb) => Colour::Rgb(rgb.r, rgb.g, rgb.b),
        Color::Indexed(i) => over(usize::from(i), indexed(i)),
        Color::Named(n) => match n {
            NamedColor::Background => Colour::Ground,
            NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::Cursor => {
                Colour::Text
            }
            NamedColor::DimForeground => Colour::Text,
            n if (n as usize) < 16 => over(n as usize, Colour::Ansi(n as u8)),
            // a dim one is its own, drawn dim
            n => Colour::Ansi((n as usize - NamedColor::DimBlack as usize).min(15) as u8),
        },
    }
}

/// The whole of what `term` shows.
pub(crate) fn of<T: EventListener>(term: &Term<T>, focused: bool) -> Screen {
    let content = term.renderable_content();
    let mode = content.mode;
    let back = content.display_offset;
    let (cols, lines) = (term.columns(), term.screen_lines());
    let selection = content.selection;
    let colors = content.colors;
    let own = |i: usize| colors[i].map(|c| (c.r, c.g, c.b));
    let mut rows = Vec::with_capacity(lines);
    for row in 0..lines {
        let line = Line(row as i32 - back as i32);
        let cells = &term.grid()[line];
        let mut runs: Vec<Run> = vec![];
        let mut col = 0;
        while col < cols {
            let at = Point::new(line, Column(col));
            let cell: &Cell = &cells[Column(col)];
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                col += 1;
                continue;
            }
            let width = if cell.flags.contains(Flags::WIDE_CHAR) {
                2
            } else {
                1
            };
            let selected = selection.is_some_and(|s| s.contains(at));
            let style = style_of(cell, selected, &own);
            let blank = cell.c == ' ' || cell.c == '\t' || cell.flags.contains(Flags::HIDDEN);
            let shown = if blank { ' ' } else { cell.c };
            let mut text = shown.to_string();
            if !blank && let Some(more) = cell.zerowidth() {
                text.extend(more);
            }
            // a wide or a composed character keeps its own place
            let alone = width == 2 || !text.is_ascii();
            match runs.last_mut() {
                Some(r)
                    if r.style == style
                        && !alone
                        && r.col + r.cells == col
                        && r.text.is_ascii() =>
                {
                    r.text.push_str(&text);
                    r.cells += width;
                }
                _ => runs.push(Run {
                    col,
                    cells: width,
                    text,
                    style,
                }),
            }
            col += width;
        }
        // what is blank to the end and has no look is not drawn
        while runs.last().is_some_and(|r| {
            r.text.trim().is_empty()
                && r.style.bg.is_none()
                && !r.style.selected
                && r.style.underline == Underline::None
                && !r.style.strike
        }) {
            runs.pop();
        }
        rows.push(runs);
    }
    let cursor = (mode.contains(TermMode::SHOW_CURSOR) && content.cursor.shape != Shape::Hidden)
        .then(|| {
            let p = content.cursor.point;
            let row = p.line.0 + back as i32;
            (row >= 0 && (row as usize) < lines).then(|| Cursor {
                col: p.column.0,
                row: row as usize,
                shape: match content.cursor.shape {
                    _ if !focused => CursorShape::Hollow,
                    Shape::Underline => CursorShape::Underline,
                    Shape::Beam => CursorShape::Beam,
                    Shape::HollowBlock => CursorShape::Hollow,
                    _ => CursorShape::Block,
                },
                wide: term.grid()[p].flags.contains(Flags::WIDE_CHAR),
            })
        })
        .flatten();
    Screen {
        cols,
        rows,
        cursor,
        back,
        history: term.history_size(),
        mouse: mode.intersects(TermMode::MOUSE_MODE),
        whole: mode.contains(TermMode::ALT_SCREEN),
    }
}

fn style_of(cell: &Cell, selected: bool, own: &impl Fn(usize) -> Option<(u8, u8, u8)>) -> Style {
    let f = cell.flags;
    let mut fg = colour(cell.fg, own);
    let mut bg = colour(cell.bg, own);
    // bold text in one of the first eight is in its bright one, as
    // terminals have it
    if f.contains(Flags::BOLD)
        && let Colour::Ansi(n @ 0..=7) = fg
    {
        fg = Colour::Ansi(n + 8);
    }
    if f.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    Style {
        fg,
        bg: (bg != Colour::Ground).then_some(bg),
        bold: f.contains(Flags::BOLD),
        italic: f.contains(Flags::ITALIC),
        dim: f.contains(Flags::DIM),
        underline: if f.contains(Flags::UNDERLINE) {
            Underline::Single
        } else if f.contains(Flags::DOUBLE_UNDERLINE) {
            Underline::Double
        } else if f.contains(Flags::UNDERCURL) {
            Underline::Curly
        } else if f.contains(Flags::DOTTED_UNDERLINE) {
            Underline::Dotted
        } else if f.contains(Flags::DASHED_UNDERLINE) {
            Underline::Dashed
        } else {
            Underline::None
        },
        strike: f.contains(Flags::STRIKEOUT),
        selected,
    }
}
