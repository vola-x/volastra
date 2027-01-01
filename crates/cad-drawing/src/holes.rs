//! Hole callouts: a note on a hole's edge that says what the Hole feature that
//! made it has, `{{hole_callout}}` in its text. It follows the feature; what is
//! typed round the field stays. And the signs it is written with, which no
//! font the exports embed has: counterbore, countersink and depth, drawn as
//! lines wherever a note has them.

use crate::geom::P2;
use crate::layout::format_value;
use crate::model::{DimKind, Drawing, Note, Tip};
use crate::standard::Standard;
use crate::symbols::Prim;
use crate::text::Font;
use cad_protocol::methods::drawing::{HoleCallout, HoleCut};

/// The field's name in a note's text.
pub const FIELD: &str = "hole_callout";
/// A callout's text as it is placed.
pub const TEXT: &str = "{{hole_callout}}";

pub const COUNTERBORE: char = '⌴';
pub const COUNTERSINK: char = '⌵';
pub const DEPTH: char = '↧';

/// What a callout says, in the drawing's standard and units: how many, the
/// size and the depth, then what is cut round the mouth on a line of its own.
/// A thread is always millimetres, as it is named; ISO leaves out a coarse
/// one's pitch and ANSI does not.
pub fn said(h: &HoleCallout, d: &Drawing) -> String {
    let style = d.styles.default_dim();
    let mm = |v: f64| format_value(d, DimKind::Diameter, v, None, &style);
    let plain = |v: f64| crate::vars::format_number(v, 3, true);
    let by = match d.settings.standard {
        Standard::Iso => '×',
        Standard::Ansi => 'X',
    };
    let many = if h.count > 1 {
        format!("{}{by} ", h.count)
    } else {
        String::new()
    };
    let size = match (&h.thread, d.settings.standard) {
        (Some(t), Standard::Iso) => format!("M{}", plain(t.diameter)),
        (Some(t), Standard::Ansi) => format!("M{}X{}", plain(t.diameter), plain(t.pitch)),
        (None, _) => format!("Ø{}", mm(h.diameter)),
    };
    let depth = match h.depth {
        Some(v) => format!("{DEPTH}{}", mm(v)),
        None => "THRU".into(),
    };
    let first = format!("{many}{size} {depth}");
    match h.cut {
        None => first,
        Some(HoleCut::Counterbore { diameter, depth }) => {
            format!(
                "{first}\n{COUNTERBORE}Ø{} {DEPTH}{}",
                mm(diameter),
                mm(depth)
            )
        }
        Some(HoleCut::Countersink { diameter, angle }) => format!(
            "{first}\n{COUNTERSINK}Ø{} {by} {}°",
            mm(diameter),
            plain(angle)
        ),
    }
}

/// The hole note `n` is on, as last seen: its first leader's that is on one.
pub fn of_note<'a>(
    n: &'a Note,
    now: impl Fn(&str) -> Option<&'a HoleCallout>,
) -> Option<&'a HoleCallout> {
    n.leaders.iter().find_map(|t| match t {
        Tip::Model { anchor, .. } => now(&anchor.reference).or(anchor.hole.as_ref()),
        Tip::Free { .. } => None,
    })
}

/// A piece of a line of text: letters, or one of the signs.
#[derive(Clone, Debug, PartialEq)]
pub enum Run {
    Text(String),
    Sign(char),
}

/// How wide a sign is, in cap heights, the space after it with it; none for
/// what the font has.
fn sign_width(c: char) -> Option<f64> {
    match c {
        COUNTERBORE | COUNTERSINK => Some(2.45),
        DEPTH => Some(1.35),
        _ => None,
    }
}

/// `line` in pieces at em `size`, each with how far along it starts, and how
/// wide it all is (mm).
pub fn runs(line: &str, f: &Font, size: f64) -> (Vec<(f64, Run)>, f64) {
    let cap = f.cap_height(size);
    let mut out: Vec<(f64, Run)> = vec![];
    let (mut x, mut text, mut from) = (0.0, String::new(), 0.0);
    for c in line.chars() {
        let Some(w) = sign_width(c) else {
            text.push(c);
            continue;
        };
        if !text.is_empty() {
            x = from + f.width(&text, size);
            out.push((from, Run::Text(std::mem::take(&mut text))));
        }
        out.push((x, Run::Sign(c)));
        x += w * cap;
        from = x;
    }
    if !text.is_empty() || out.is_empty() {
        x = from + f.width(&text, size);
        out.push((from, Run::Text(text)));
    }
    (out, x)
}

/// Sign `c` for capitals `h` tall, its foot on the baseline starting at `at`.
pub fn sign(c: char, at: P2, h: f64) -> Vec<Prim> {
    let p = |x: f64, y: f64| [at[0] + x * h, at[1] - y * h];
    match c {
        COUNTERBORE => vec![Prim::Line(vec![
            p(0.1, 1.0),
            p(0.1, 0.0),
            p(2.1, 0.0),
            p(2.1, 1.0),
        ])],
        COUNTERSINK => vec![Prim::Line(vec![p(0.1, 1.0), p(1.1, 0.0), p(2.1, 1.0)])],
        DEPTH => vec![
            Prim::Line(vec![p(0.1, 1.0), p(1.1, 1.0)]),
            Prim::Line(vec![p(0.6, 1.0), p(0.6, 0.45)]),
            Prim::Fill(vec![p(0.6, 0.0), p(0.38, 0.5), p(0.82, 0.5)]),
        ],
        _ => vec![],
    }
}
