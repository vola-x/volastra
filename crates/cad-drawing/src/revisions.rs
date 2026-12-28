//! A drawing's revisions: the rows its revision table
//! lists, the letter its title block's REV says, which revision each cloud
//! and mark belongs to, and the shapes of all three. Pure.
//!
//! Outside Imbrex the rows are typed (New Revision). In Imbrex they are the
//! drawing's releases: the app gives them ([`Released`]), they are no step of
//! the drawing's history, and the file keeps what it was last given, so it
//! reads the same with no server. A version committed names no release of its
//! own (that is made after it), so nothing in the file names the revision
//! being worked on: a cloud, a mark and the next revision's text say which
//! release they come *after* ([`RevisionOf::After`], [`Next`]), and are the
//! next one's as soon as there is one.

use crate::bom::Table;
use crate::geom::{self, P2};
use crate::text::font;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// The table's columns.
pub const COLUMNS: [&str; 4] = ["REV", "DESCRIPTION", "DATE", "APPROVED"];
/// What a sheet template that names no word of its own writes in REV while
/// the drawing is not released.
pub const DRAFT: &str = "DRAFT";
/// The letter of a revision not released yet, in its row and its marks.
pub const NOT_YET: &str = "–";
/// The date and the name a release fills in.
const AT_RELEASE: &str = "At release";
/// A drawing with no revision at all is at its first.
pub const FIRST: &str = "A";
/// Letters left out of revisions, as they read as numbers or each other
/// (ASME Y14.35).
const SKIP: [char; 6] = ['I', 'O', 'Q', 'S', 'X', 'Z'];

/// One revision of the drawing: a row of its table.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Revision {
    /// What clouds and marks know it by: its release's id, or one of the
    /// drawing's own.
    pub key: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// As it is written (`2026-12-23`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub date: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub approved: String,
    /// A Prototype release: a row only where the table shows them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prototype: bool,
}

/// What Imbrex says of a drawing's revisions, as the app last heard it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Released {
    /// Its releases, the oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Revision>,
    /// The revision the version shown was released as; none: a draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// The next revision's description, written before it is released.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Next {
    /// The production release it was written after; none: before any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    pub text: String,
}

/// Which clouds and marks the sheets show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Marked {
    /// The newest revision's alone.
    #[default]
    Latest,
    All,
    None,
}

impl Marked {
    fn is_latest(&self) -> bool {
        *self == Marked::Latest
    }
}

/// The revision a cloud or a mark belongs to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "is", content = "key")]
pub enum RevisionOf {
    Row(String),
    /// The first production release after this one (none: the first there
    /// is); the next, while there is none.
    After(Option<String>),
}

/// The drawing's revisions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Revisions {
    /// Typed ones, the oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub typed: Vec<Revision>,
    /// In Imbrex: its releases. They follow the typed ones, which are from
    /// before it was added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released: Option<Released>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<Next>,
    #[serde(default, skip_serializing_if = "Marked::is_latest")]
    pub marked: Marked,
}

impl Revisions {
    pub fn is_empty(&self) -> bool {
        *self == Revisions::default()
    }

    /// Every revision, the oldest first.
    pub fn rows(&self) -> impl DoubleEndedIterator<Item = &Revision> {
        self.typed
            .iter()
            .chain(self.released.iter().flat_map(|r| r.rows.iter()))
    }

    pub fn row(&self, key: &str) -> Option<&Revision> {
        self.rows().find(|r| r.key == key)
    }

    /// The newest revision, prototypes apart.
    pub fn latest(&self) -> Option<&Revision> {
        self.rows().rev().find(|r| !r.prototype)
    }

    /// A draft of a drawing in Imbrex: its revision is named at release.
    pub fn draft(&self) -> bool {
        self.released.as_ref().is_some_and(|r| r.label.is_none())
    }

    /// What REV says, `word` in a draft.
    pub fn label(&self, word: &str) -> String {
        match &self.released {
            Some(Released { label: None, .. }) => word.to_owned(),
            Some(Released { label: Some(l), .. }) => l.clone(),
            None => self
                .latest()
                .map_or_else(|| FIRST.to_owned(), |r| r.label.clone()),
        }
    }

    /// The next revision's text, until there is a release after the one it
    /// was written after.
    pub fn next_text(&self) -> &str {
        match &self.next {
            Some(n) if n.after.as_deref() == self.latest().map(|r| r.key.as_str()) => &n.text,
            _ => "",
        }
    }

    pub fn set_next(&mut self, text: &str) {
        let text = text.trim();
        self.next = (!text.is_empty()).then(|| Next {
            after: self.latest().map(|r| r.key.clone()),
            text: text.to_owned(),
        });
    }

    /// The revision a new cloud or mark belongs to: the one being worked on
    /// in a draft, else the newest.
    pub fn current(&self) -> RevisionOf {
        match self.latest() {
            Some(r) if !self.draft() => RevisionOf::Row(r.key.clone()),
            r => RevisionOf::After(r.map(|r| r.key.clone())),
        }
    }

    /// The row a cloud or mark belongs to; none: not released (or typed)
    /// yet.
    pub fn of(&self, of: &RevisionOf) -> Option<&Revision> {
        match of {
            RevisionOf::Row(k) => self.row(k),
            RevisionOf::After(None) => self.rows().find(|r| !r.prototype),
            RevisionOf::After(Some(k)) => self
                .rows()
                .skip_while(|r| r.key != *k)
                .skip(1)
                .find(|r| !r.prototype),
        }
    }

    /// Whether the sheets show the clouds and marks of `of`.
    pub fn shows(&self, of: &RevisionOf) -> bool {
        match self.marked {
            Marked::All => true,
            Marked::None => false,
            // a draft's are the next revision's; anywhere else the newest
            // row's
            Marked::Latest => {
                let row = self.of(of).map(|r| &r.key);
                if self.draft() {
                    row.is_none()
                } else {
                    row.is_none() || row == self.latest().map(|r| &r.key)
                }
            }
        }
    }

    /// The letter on a cloud's mark.
    pub fn letter(&self, of: &RevisionOf) -> &str {
        self.of(of).map_or(NOT_YET, |r| &r.label)
    }

    /// A key no typed row has.
    pub fn next_key(&self) -> String {
        (1..)
            .map(|n| format!("r{n}"))
            .find(|k| self.row(k).is_none())
            .unwrap_or_default()
    }

    /// Typed again after Imbrex (a copy saved outside it): its releases
    /// become typed rows, so what the table says stays.
    pub fn leave_imbrex(&mut self) {
        if let Some(r) = self.released.take() {
            self.typed.extend(r.rows);
        }
    }
}

/// The label after `label`: 1 after 0, B after A, AA after Y, P2 after P1.
pub fn following(label: &str) -> String {
    let digits = label.len() - label.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 {
        let (head, n) = label.split_at(label.len() - digits);
        return match n.parse::<u64>() {
            Ok(v) => format!("{head}{:0digits$}", v + 1),
            Err(_) => label.to_owned(),
        };
    }
    let mut out: Vec<char> = label.chars().collect();
    if out.is_empty() || !out.iter().all(|c| c.is_ascii_uppercase()) {
        return FIRST.to_owned();
    }
    for i in (0..out.len()).rev() {
        let up = (out[i] as u8 + 1..=b'Z')
            .map(char::from)
            .find(|c| !SKIP.contains(c));
        match up {
            Some(c) => {
                out[i] = c;
                return out.into_iter().collect();
            }
            None => out[i] = 'A',
        }
    }
    out.insert(0, 'A');
    out.into_iter().collect()
}

/// The revision table on a sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RevisionTable {
    /// The corner it stays put by (sheet mm): its bottom right where it
    /// grows up, its top right where it grows down.
    pub at: P2,
    /// As wide as the title block it stands on.
    pub width: f64,
    /// Grows up from its headings, the newest at the top, above the title
    /// block (ISO); else down from the sheet's upper right corner (ASME
    /// Y14.35).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub up: bool,
    /// The newest rows it lists; none: every one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prototypes: bool,
    /// Lists the revision being worked on, in a draft.
    #[serde(default = "yes")]
    pub next_row: bool,
}

fn yes() -> bool {
    true
}

/// A row as the table writes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub cells: [String; 4],
    /// Not released yet.
    pub draft: bool,
}

/// The rows `t` lists, the oldest first.
pub fn rows(r: &Revisions, t: &RevisionTable) -> Vec<Row> {
    let mut out: Vec<Row> = r
        .rows()
        .filter(|x| t.prototypes || !x.prototype)
        .map(|x| Row {
            cells: [
                x.label.clone(),
                x.description.clone(),
                x.date.clone(),
                x.approved.clone(),
            ],
            draft: false,
        })
        .collect();
    if let Some(n) = t.rows {
        out.drain(..out.len().saturating_sub(n as usize));
    }
    if r.draft() && t.next_row {
        out.push(Row {
            cells: [
                NOT_YET.into(),
                r.next_text().into(),
                AT_RELEASE.into(),
                AT_RELEASE.into(),
            ],
            draft: true,
        });
    }
    out
}

/// `text` in lines no wider than `most`; a word wider than that on a line of
/// its own.
fn lines(text: &str, size: f64, most: f64) -> Vec<String> {
    let f = font();
    let mut out: Vec<String> = Vec::new();
    for w in text.split_whitespace() {
        match out.last_mut() {
            Some(l) if f.width(&format!("{l} {w}"), size) <= most => {
                l.push(' ');
                l.push_str(w);
            }
            _ => out.push(w.to_owned()),
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// The table's lines and cells, at text size `size`: a cell of several lines
/// is several cells of the same row and column. Row 0 is the headings, then
/// `rows` as they are given. `at` is the corner it stays put by.
pub fn table(rows: &[Row], t: &RevisionTable, at: P2, size: f64) -> Table {
    let f = font();
    let cap = f.cap_height(size);
    let (pad, step) = (cap * 0.8, cap * 1.7);
    let head = COLUMNS.map(str::to_owned);
    // the description takes what the others leave
    let widest = |k: usize| {
        rows.iter()
            .map(|r| f.width(&r.cells[k], size))
            .fold(f.width(COLUMNS[k], size), f64::max)
            + 2.0 * pad
    };
    let (rev, date, by) = (widest(0), widest(2), widest(3));
    let said = (t.width - rev - date - by).max(f.width(COLUMNS[1], size) * 2.0);
    let right = at[0];
    let left = right - (rev + said + date + by);
    let columns = vec![left, left + rev, left + rev + said, right - by, right];
    let mut cells = Vec::new();
    let mut ys = vec![at[1]];
    let mut y = at[1];
    for (r, texts) in std::iter::once(&head)
        .chain(rows.iter().map(|r| &r.cells))
        .enumerate()
    {
        let wrapped: Vec<Vec<String>> = texts
            .iter()
            .enumerate()
            .map(|(k, x)| match k {
                1 => lines(x, size, said - 2.0 * pad),
                _ => vec![x.clone()],
            })
            .collect();
        let most = wrapped.iter().map(Vec::len).max().unwrap_or(1);
        let h = cap * 2.4 + (most - 1) as f64 * step;
        let top = if t.up { y - h } else { y };
        for (k, ls) in wrapped.into_iter().enumerate() {
            let block = cap + (ls.len() - 1) as f64 * step;
            for (i, l) in ls.into_iter().enumerate() {
                let x = match k {
                    1 => columns[1] + pad,
                    _ => (columns[k] + columns[k + 1] - f.width(&l, size)) / 2.0,
                };
                let base = top + (h - block) / 2.0 + cap + i as f64 * step;
                cells.push((r, k, l, [x, base]));
            }
        }
        y = if t.up { top } else { y + h };
        ys.push(y);
    }
    let (top, bottom) = (at[1].min(y), at[1].max(y));
    let mut out = Vec::new();
    for y in &ys {
        out.push([[left, *y], [right, *y]]);
    }
    for x in &columns {
        out.push([[*x, top], [*x, bottom]]);
    }
    Table {
        cells,
        lines: out,
        min: [left, top],
        max: [right, bottom],
        columns,
        rows: ys,
    }
}

/// A cloud round what a revision changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RevisionCloud {
    pub of: RevisionOf,
    /// The closed outline its bumps stand on, in its owner's frame: a
    /// rectangle's corners, or the line drawn freehand.
    pub outline: Vec<P2>,
}

/// A triangle with its revision's letter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RevisionMark {
    pub of: RevisionOf,
    /// The triangle's middle, in its owner's frame.
    pub at: P2,
}

/// A cloud's bump along its outline, sheet mm.
pub const BUMP: f64 = 7.0;
/// How far a bump stands out, of its length.
const BULGE: f64 = 0.32;

/// The bumps of a cloud standing outward on the closed `outline` (sheet
/// mm, y down), each an arc: its centre, radius, start and sweep.
pub fn bumps(outline: &[P2]) -> Vec<(P2, f64, f64, f64)> {
    let n = outline.len();
    if n < 3 {
        return Vec::new();
    }
    // a corner sharper than this starts a bump, so a rectangle keeps its
    // corners; a freehand line is followed at even steps
    let sharp = |i: usize| {
        let (a, b, c) = (outline[(i + n - 1) % n], outline[i], outline[(i + 1) % n]);
        let (u, v) = (geom::norm(geom::sub(b, a)), geom::norm(geom::sub(c, b)));
        geom::dot(u, v) < 0.8
    };
    let start = (0..n).find(|i| sharp(*i)).unwrap_or(0);
    let mut stops: Vec<P2> = Vec::new();
    let mut run = vec![outline[start]];
    for k in 1..=n {
        let i = (start + k) % n;
        run.push(outline[i]);
        if k == n || sharp(i) {
            let len = geom::polyline_length(&run);
            let steps = ((len / BUMP).round() as usize).max(1);
            stops.extend((0..steps).map(|s| along(&run, len * s as f64 / steps as f64)));
            run = vec![outline[i]];
        }
    }
    let m = stops.len();
    // which side is out
    let area: f64 = (0..m)
        .map(|i| geom::cross(stops[i], stops[(i + 1) % m]))
        .sum();
    let out = if area > 0.0 { 1.0 } else { -1.0 };
    (0..m)
        .filter_map(|i| {
            let (a, b) = (stops[i], stops[(i + 1) % m]);
            let c = geom::dist(a, b);
            if c < 1e-6 {
                return None;
            }
            let h = c * BULGE;
            let r = (c * c / 4.0 + h * h) / (2.0 * h);
            let u = geom::norm(geom::sub(b, a));
            // outward, square to the chord
            let o = [u[1] * out, -u[0] * out];
            let centre = geom::add(geom::mid(a, b), geom::mul(o, h - r));
            let at = |p: P2| (p[1] - centre[1]).atan2(p[0] - centre[0]);
            let (s, e) = (at(a), at(b));
            let mut sweep = e - s;
            while sweep > PI {
                sweep -= 2.0 * PI;
            }
            while sweep < -PI {
                sweep += 2.0 * PI;
            }
            Some((centre, r, s, sweep))
        })
        .collect()
}

/// The point `d` along a line.
fn along(line: &[P2], d: f64) -> P2 {
    let mut left = d;
    for w in line.windows(2) {
        let l = geom::dist(w[0], w[1]);
        if left <= l && l > 0.0 {
            return geom::lerp(w[0], w[1], left / l);
        }
        left -= l;
    }
    line.last().copied().unwrap_or_default()
}

/// A mark's triangle round `letter` at text size `size`, its middle at `at`
/// (sheet mm): its corners, and where the letter starts.
pub fn mark(letter: &str, at: P2, size: f64) -> ([P2; 3], P2) {
    let f = font();
    let cap = f.cap_height(size);
    let w = f.width(letter, size);
    // the circle inside it holds the letter
    let r = (w / 2.0).hypot(cap / 2.0) + cap * 0.35;
    let half = r * 3f64.sqrt();
    let tri = [
        [at[0], at[1] - 2.0 * r],
        [at[0] + half, at[1] + r],
        [at[0] - half, at[1] + r],
    ];
    (tri, [at[0] - w / 2.0, at[1] + cap / 2.0])
}
