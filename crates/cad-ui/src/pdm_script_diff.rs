//! What changed between two versions of an algorithmic part's script, line
//! by line. An algorithmic part is text, so its versions compare as text,
//! which no other kind of item can: the lines added, removed and kept, in
//! hunks with a little of what is round them, each line in the editor's
//! colours.
//!
//! Worked out off the UI thread, once both scripts are read (a script is
//! at most 256 KiB), by `cad_core::lines`. No GPUI but the styles the
//! kit's highlighter gives.

use cad_core::lines::{Op, edits, lines_of};
use cad_words::ui::pdm_script_diff as words;
use gpui::HighlightStyle;
use gpui_component::highlighter::{HighlightTheme, SyntaxHighlighter};
use gpui_component::input::Rope;
use std::ops::Range;

/// Lines kept round a change, on each side.
const CONTEXT: usize = 2;

/// What a line of the compare is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Same,
    Added,
    Removed,
}

/// A line of the compare.
#[derive(Clone, Debug)]
pub struct Line {
    pub mark: Mark,
    /// Its number in the newer version; a line removed, in the older.
    pub number: usize,
    pub text: String,
    /// Its words' colours, by bytes of `text`, in order and apart.
    pub styles: Vec<(Range<usize>, HighlightStyle)>,
}

/// A run of changes with the lines round them.
#[derive(Clone, Debug)]
pub struct Hunk {
    /// The lines of the newer version it spans, from one: where it only
    /// removes, the line after which it did.
    pub first: usize,
    pub last: usize,
    pub lines: Vec<Line>,
}

/// What changed from one script to another.
#[derive(Clone, Debug, Default)]
pub struct ScriptDiff {
    pub hunks: Vec<Hunk>,
    pub added: usize,
    pub removed: usize,
}

impl ScriptDiff {
    /// "3 lines added, 2 removed"; "No line changed".
    pub fn words(&self) -> String {
        match (self.added, self.removed) {
            (0, 0) => words::NO_LINE_CHANGED.text().into(),
            (a, 0) => words::a_a2_added(&a).to_string(),
            (0, r) => words::r_lines_removed(&r).to_string(),
            (a, r) => words::a_a2_added_r_removed(&a, &r).to_string(),
        }
    }
}

/// A script's words' colours, line by line, as the editor has them.
struct Colours<'a> {
    text: &'a str,
    /// Where each line starts, in bytes.
    starts: Vec<usize>,
    highlighter: Option<SyntaxHighlighter>,
    theme: Option<&'a HighlightTheme>,
}

impl<'a> Colours<'a> {
    fn new(text: &'a str, theme: Option<&'a HighlightTheme>) -> Colours<'a> {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        let highlighter = theme.map(|_| {
            let mut h = SyntaxHighlighter::new("ruby");
            h.update(None, &Rope::from(text), None);
            h
        });
        Colours {
            text,
            starts,
            highlighter,
            theme,
        }
    }

    /// Line `i`'s styles, by its own bytes: in order, apart, inside it.
    fn of(&self, i: usize, line: &str) -> Vec<(Range<usize>, HighlightStyle)> {
        let (Some(h), Some(theme), Some(&start)) =
            (&self.highlighter, self.theme, self.starts.get(i))
        else {
            return vec![];
        };
        let end = (start + line.len()).min(self.text.len());
        if start >= end {
            return vec![];
        }
        let mut out: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        let mut styles = h.styles(&(start..end), theme);
        styles.sort_by_key(|(r, _)| r.start);
        for (r, style) in styles {
            let from = r
                .start
                .max(start)
                .max(out.last().map_or(0, |(p, _)| p.end + start));
            let to = r.end.min(end);
            if from < to && line.is_char_boundary(from - start) && line.is_char_boundary(to - start)
            {
                out.push((from - start..to - start, style));
            }
        }
        out
    }
}

/// A script's lines, each with its words' colours by `theme` (none: plain).
pub(crate) fn coloured(
    text: &str,
    theme: Option<&HighlightTheme>,
) -> Vec<(String, Vec<(Range<usize>, HighlightStyle)>)> {
    let colours = Colours::new(text, theme);
    (lines_of(text).into_iter().enumerate())
        .map(|(i, line)| (line.to_owned(), colours.of(i, line)))
        .collect()
}

/// What changed from script `a` to script `b`, in hunks, each line coloured
/// by `theme` (none: plain).
pub fn script_diff(a: &str, b: &str, theme: Option<&HighlightTheme>) -> ScriptDiff {
    let (al, bl) = (lines_of(a), lines_of(b));
    let ops = edits(&al, &bl);
    let changed: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, op)| !matches!(op, Op::Same(..)))
        .map(|(i, _)| i)
        .collect();
    let mut out = ScriptDiff {
        added: ops.iter().filter(|o| matches!(o, Op::Added(_))).count(),
        removed: ops.iter().filter(|o| matches!(o, Op::Removed(_))).count(),
        ..Default::default()
    };
    // runs of changes CONTEXT * 2 or fewer lines apart are one hunk
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for &i in &changed {
        let from = i.saturating_sub(CONTEXT);
        let to = (i + CONTEXT).min(ops.len() - 1);
        match spans.last_mut() {
            Some(last) if from <= last.1 + 1 => last.1 = to,
            _ => spans.push((from, to)),
        }
    }
    let (ca, cb) = (Colours::new(a, theme), Colours::new(b, theme));
    for (from, to) in spans {
        let mut lines = Vec::new();
        let (mut first, mut last) = (usize::MAX, 0);
        // the newer version's line each op stands at or after
        let mut newer_at = |j: usize| {
            first = first.min(j + 1);
            last = last.max(j + 1);
        };
        for op in &ops[from..=to] {
            let line = match *op {
                Op::Same(_, j) => {
                    newer_at(j);
                    Line {
                        mark: Mark::Same,
                        number: j + 1,
                        text: bl[j].to_owned(),
                        styles: cb.of(j, bl[j]),
                    }
                }
                Op::Added(j) => {
                    newer_at(j);
                    Line {
                        mark: Mark::Added,
                        number: j + 1,
                        text: bl[j].to_owned(),
                        styles: cb.of(j, bl[j]),
                    }
                }
                Op::Removed(i) => Line {
                    mark: Mark::Removed,
                    number: i + 1,
                    text: al[i].to_owned(),
                    styles: ca.of(i, al[i]),
                },
            };
            lines.push(line);
        }
        if first == usize::MAX {
            // only lines removed, none round them: after the newer line
            // before them
            let before = ops[..from]
                .iter()
                .rev()
                .find_map(|o| match o {
                    Op::Same(_, j) | Op::Added(j) => Some(*j + 1),
                    Op::Removed(_) => None,
                })
                .unwrap_or(0);
            first = before;
            last = before;
        }
        out.hunks.push(Hunk { first, last, lines });
    }
    out
}

/// A hunk as its caption names it: "Lines 8 to 9", "Line 4".
pub fn hunk_words(h: &Hunk) -> String {
    match (h.first, h.last) {
        (0, 0) => words::AT_THE_START.text().into(),
        (a, b) if a == b => words::line_a(&a).to_string(),
        (a, b) => words::lines_a_to_b(&a, &b).to_string(),
    }
}
