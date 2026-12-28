//! An algorithmic part's branches merged: its script in the merge's three
//! columns, as code is merged. Each row of the merge is a run of lines
//! (`What::Lines`), on the same lines in all three columns, so what either
//! branch changed is beside what the merge has of it. Lines both changed are
//! a conflict with a tick on each side, as a feature's is.
//!
//! What the columns show ([`Code`]) is worked out off the UI thread, with the
//! engine's answer.

use crate::app_state::AppState;
use crate::kit::{Tooltip, c, command, ic};
use crate::pdm_merge::{Merging, Which};
use crate::pdm_merge_models::ground;
use crate::pdm_merge_rows::{change_of, unchanged};
use crate::pdm_merge_view::{
    COLS, Col, Tick, across, col_word, from_dots, stepped_to, text_button_of, tick, word,
};
use cad_core::algo::Run;
use cad_core::lines::{Op, edits, lines_of};
use cad_protocol::merge::{Answer, Change, Conflict, Lines, Row, SetResult, Side, What};
use cad_theme::{Rgba, Theme};
use cad_words::ui::{pdm_merge as words, pdm_script_diff as lines_words};
use gpui::prelude::*;
use gpui::{AnyElement, Entity, HighlightStyle, StyledText, div, px};
use gpui_component::highlighter::HighlightTheme;
use serde_json::json;
use std::ops::Range;

/// A line of code; a conflict's head, and the room under it.
const LINE: f32 = 20.;
const HEAD: f32 = 36.;
const FOOT: f32 = 12.;
const FOLDED: f32 = 26.;
/// The room round a conflict, in its head and its foot.
const ROUND: f32 = 3.;
/// The room for a line's number.
const NUMBER: f32 = 38.;
/// The lines kept round what changed, where the rest are folded.
const CONTEXT: usize = 3;
/// A line longer than this may not fit its column: its tooltip has it whole.
const LONG: usize = 48;

/// A line of a script as it shows.
pub struct CodeLine {
    text: String,
    styles: Vec<(Range<usize>, HighlightStyle)>,
    /// In lines both branches changed: this branch put it in.
    new: bool,
}

/// The scripts as the columns show them, and how the merge's own ran.
pub struct Code {
    base: Vec<CodeLine>,
    ours: Vec<CodeLine>,
    theirs: Vec<CodeLine>,
    merged: Vec<CodeLine>,
    /// The script as it was before the merge: what its file is held to while
    /// the merge has the document's own.
    pub(crate) before: String,
    /// Why the merged script fails, and its line, where it is a line's.
    fails: Option<(Option<u32>, cad_words::Text)>,
}

fn at_line(l: &Lines) -> Range<usize> {
    let first = l.first.saturating_sub(1) as usize;
    first..first + l.count as usize
}

impl Code {
    /// Of the engine's answer, coloured by `theme`; none of a part that is no
    /// script.
    pub(crate) fn of(r: &SetResult, theme: Option<&HighlightTheme>) -> Option<Code> {
        let scripts = r.scripts.as_ref()?;
        let algo = r.tree.algo.as_ref()?;
        let coloured = |text: &str| -> Vec<CodeLine> {
            crate::pdm_script_diff::coloured(text, theme)
                .into_iter()
                .map(|(text, styles)| CodeLine {
                    text,
                    styles,
                    new: false,
                })
                .collect()
        };
        let mut out = Code {
            base: coloured(&scripts.base),
            ours: coloured(&scripts.ours),
            theirs: coloured(&scripts.theirs),
            merged: coloured(&algo.script),
            before: scripts.ours.clone(),
            fails: match &algo.run {
                Run::Failed { line, message, .. } => Some((*line, message.clone())),
                _ => None,
            },
        };
        let (base, ours, theirs) = (
            lines_of(&scripts.base),
            lines_of(&scripts.ours),
            lines_of(&scripts.theirs),
        );
        for r in r.rows.iter().filter(|r| r.conflict.is_some()) {
            let What::Lines {
                base: b,
                ours: o,
                theirs: t,
                ..
            } = &r.what
            else {
                continue;
            };
            for (of, lines, there) in [
                (&mut out.ours, &ours, at_line(o)),
                (&mut out.theirs, &theirs, at_line(t)),
            ] {
                let (Some(was), Some(is)) = (base.get(at_line(b)), lines.get(there.clone())) else {
                    continue;
                };
                for op in edits(was, is) {
                    if let Op::Added(j) = op
                        && let Some(l) = of.get_mut(there.start + j)
                    {
                        l.new = true;
                    }
                }
            }
        }
        Some(out)
    }

    fn lines(&self, of: Of) -> &[CodeLine] {
        match of {
            Of::Which(Which::Base) => &self.base,
            Of::Which(Which::Side(Side::Ours)) => &self.ours,
            Of::Which(Which::Side(Side::Theirs)) => &self.theirs,
            Of::Merged => &self.merged,
        }
    }
}

/// Which of the four scripts a line is of.
#[derive(Clone, Copy, PartialEq)]
enum Of {
    Which(Which),
    Merged,
}

impl Merging {
    /// Why the merged script fails, and its line.
    pub(crate) fn script_fails(&self) -> Option<&(Option<u32>, cad_words::Text)> {
        self.code.as_ref()?.fails.as_ref()
    }
}

/// How a script that fails is said in a line.
pub(crate) fn fails_said(line: Option<u32>, why: &cad_words::Text) -> String {
    match line {
        Some(n) => words::the_script_fails_at_line(&n).to_string(),
        None => words::the_script_fails_why(why.clone()).to_string(),
    }
}

/// What a run of lines is called: "Lines 12 to 15".
pub(crate) fn lines_said(l: &Lines) -> String {
    match (l.first, l.count) {
        (0 | 1, 0) => lines_words::AT_THE_START.text().into(),
        (n, 0) => words::after_line_n(&(n - 1)).to_string(),
        (n, 1) => lines_words::line_a(&n).to_string(),
        (n, count) => lines_words::lines_a_to_b(&n, &(n + count - 1)).to_string(),
    }
}

/// Where a run of lines is in one of the three.
pub(crate) fn lines_in(what: &What, which: Which) -> Option<&Lines> {
    let What::Lines {
        base, ours, theirs, ..
    } = what
    else {
        return None;
    };
    Some(match which {
        Which::Base => base,
        Which::Side(Side::Ours) => ours,
        Which::Side(Side::Theirs) => theirs,
    })
}

/// A run's lines as text, for a program that merges.
pub(crate) fn text_in(m: &Merging, r: &Row, which: Which) -> Option<String> {
    let lines = m.code.as_ref()?.lines(Of::Which(which));
    let there = lines.get(at_line(lines_in(&r.what, which)?))?;
    let there: Vec<&str> = there.iter().map(|l| l.text.as_str()).collect();
    Some(there.join("\n"))
}

/// What one column has of a run of lines.
struct Shown {
    of: Of,
    lines: Lines,
    /// The first one's number there; none of lines that are not there any
    /// more, or not chosen yet.
    first: Option<u32>,
    /// They are not there any more: as they were, struck through.
    gone: bool,
}

/// What column `col` has of row `r`: nothing where that script has none of it.
fn shown(m: &Merging, r: &Row, col: Col) -> Option<Shown> {
    let What::Lines {
        base,
        ours,
        theirs,
        merged,
    } = &r.what
    else {
        return None;
    };
    let has = |of: Of, lines: &Lines, first: Option<u32>| {
        (lines.count > 0).then_some(Shown {
            of,
            lines: *lines,
            first,
            gone: false,
        })
    };
    let was = |first| has(Of::Which(Which::Base), base, first);
    let gone = || was(None).map(|s| Shown { gone: true, ..s });
    let of_side = |side| match side {
        Side::Ours => ours,
        Side::Theirs => theirs,
    };
    match col {
        Col::Side(side) => {
            let lines = of_side(side);
            let deleted = r.from == Some(side) && r.change == Some(Change::Deleted);
            if lines.count == 0 && (r.conflict.is_some() || deleted) {
                return gone();
            }
            has(Of::Which(Which::Side(side)), lines, Some(lines.first))
        }
        Col::Merged if m.before => was(Some(base.first)),
        Col::Merged => match r.conflict.as_ref().map(|q| (q.answered, &q.answer)) {
            Some((false, _)) => was(None),
            // that branch's at once, before the merge is built with them
            Some((_, Some(Answer::One(side)))) => match of_side(*side) {
                lines if lines.count == 0 => gone(),
                lines => {
                    let first = (!m.working()).then_some(merged.first);
                    has(Of::Which(Which::Side(*side)), lines, first)
                }
            },
            _ if merged.count == 0 => gone(),
            _ => has(Of::Merged, merged, Some(merged.first)),
        },
    }
}

/// A line of the three columns.
#[derive(Clone, Copy)]
enum Piece<'a> {
    /// Lines the same in both, folded: how many.
    Folded(usize),
    /// Over a conflict's lines: its ticks.
    Head(&'a Row, &'a Conflict),
    /// A row's line, from 0.
    Line(&'a Row, usize),
    Foot(&'a Row, &'a Conflict),
}

fn height(p: &Piece) -> f32 {
    match p {
        Piece::Folded(_) => FOLDED,
        Piece::Head(..) => HEAD,
        Piece::Line(..) => LINE,
        Piece::Foot(..) => FOOT,
    }
}

fn pieces(m: &Merging) -> Vec<Piece<'_>> {
    let mut out = vec![];
    let last = m.rows.len().saturating_sub(1);
    for (n, r) in m.rows.iter().enumerate() {
        let tall = (COLS.iter())
            .filter_map(|col| shown(m, r, *col))
            .map(|s| s.lines.count as usize)
            .max()
            .unwrap_or(0);
        if let Some(q) = &r.conflict {
            out.push(Piece::Head(r, q));
            out.extend((0..tall).map(|i| Piece::Line(r, i)));
            out.push(Piece::Foot(r, q));
            continue;
        }
        let (above, below) = (
            if n == 0 { 0 } else { CONTEXT },
            if n == last { 0 } else { CONTEXT },
        );
        // two lines folded are no shorter than one that says so
        if m.folded && unchanged(r) && tall > above + below + 2 {
            out.extend((0..above).map(|i| Piece::Line(r, i)));
            out.push(Piece::Folded(tall - above - below));
            out.extend((tall - below..tall).map(|i| Piece::Line(r, i)));
        } else {
            out.extend((0..tall).map(|i| Piece::Line(r, i)));
        }
    }
    out
}

/// The key of the row a line is of.
fn of<'a>(p: &Piece<'a>) -> Option<&'a str> {
    match p {
        Piece::Head(r, _) | Piece::Line(r, _) | Piece::Foot(r, _) => Some(&r.key),
        Piece::Folded(_) => None,
    }
}

/// The three columns of code, scrolled together.
pub(crate) fn list(
    st: &Entity<AppState>,
    state: &AppState,
    m: &Merging,
    cols: [Rgba; 2],
) -> Option<AnyElement> {
    let code = m.code.as_deref()?;
    let t = &state.theme;
    let all = pieces(m);
    let mut tops = vec![0.];
    for p in &all {
        tops.push(tops[tops.len() - 1] + height(p));
    }
    let total = tops[all.len()];
    let (pane, handle) = crate::controls::scroll_y("merge-script");
    if m.reveal.take()
        && let Some(key) = m.revealed()
        && let Some(i) = all.iter().position(|p| of(p) == Some(key))
    {
        let end = all.iter().rposition(|p| of(p) == Some(key)).unwrap_or(i);
        crate::controls::centre(&handle, tops[i], tops[end + 1], total);
    }
    let (range, above, below) = crate::controls::rows_in_view(&handle, &tops);
    let mut rows = div()
        .flex()
        .flex_col()
        .child(div().h(px(above)).flex_none());
    for p in &all[range] {
        let cells = COLS.map(|col| match p {
            Piece::Folded(n) => folded(t, *n, col),
            Piece::Head(r, q) => match col {
                Col::Side(side) => side_head(st, state, m, r, q, side),
                Col::Merged => merged_head(st, state, m, r, q, cols),
            },
            Piece::Line(r, i) => line(st, t, m, code, r, *i, col, cols),
            Piece::Foot(r, q) => foot(t, m, r, q, col),
        });
        let at = of(p).is_some_and(|k| Some(k) == m.change.as_deref());
        let conflict = match p {
            Piece::Head(..) | Piece::Foot(..) => true,
            Piece::Line(r, _) => r.conflict.is_some(),
            Piece::Folded(_) => false,
        };
        rows = rows.child(stepped_to(t, at, conflict, across(cells)).h(px(height(p))));
    }
    let pane = pane
        .size_full()
        .child(rows.child(div().h(px(below)).flex_none()));
    Some(
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(crate::controls::with_thumb(pane, handle, true, t))
            .into_any_element(),
    )
}

fn folded(t: &Theme, n: usize, col: Col) -> AnyElement {
    if col == Col::Side(Side::Theirs) {
        return div().into_any_element();
    }
    div()
        .size_full()
        .pl(px(NUMBER + 10.))
        .flex()
        .items_center()
        .text_size(px(12.))
        .text_color(c(t.ui.text_faint))
        .child(words::count_unchanged_lines(&n).to_string())
        .into_any_element()
}

/// What a conflict stands on in one column: a branch's card, or the merge's
/// own until it is resolved.
fn card(t: &Theme, m: &Merging, r: &Row, q: &Conflict, col: Col) -> Option<Rgba> {
    match col {
        Col::Side(_) => Some(t.ui.bg_surface.mix(t.ui.text, 0.06)),
        Col::Merged if q.answered || m.before => None,
        Col::Merged => {
            let current = m.current.as_ref() == Some(&r.key);
            Some(ground(t, true).mix(t.ui.warning, if current { 0.14 } else { 0.07 }))
        }
    }
}

/// The other branch's was selected.
fn lost(q: &Conflict, col: Col) -> bool {
    let Col::Side(side) = col else { return false };
    matches!(&q.answer, Some(Answer::One(s)) if *s != side)
}

/// The tick over a branch's lines, and what they are called there.
fn side_head(
    st: &Entity<AppState>,
    state: &AppState,
    m: &Merging,
    r: &Row,
    q: &Conflict,
    side: Side,
) -> AnyElement {
    let t = &state.theme;
    let col = Col::Side(side);
    let is = match &q.answer {
        Some(Answer::One(s)) if *s == side => Tick::On,
        Some(Answer::Both(_)) => Tick::On,
        _ => Tick::Off,
    };
    let only = is == Tick::On && !matches!(q.answer, Some(Answer::Both(_)));
    let gone = change_of(q, side) == Change::Deleted;
    let name = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_color(c(t.ui.text_muted))
        .child(state.merge_label_in(r, Which::Side(side)));
    let said = gone.then(|| {
        div()
            .flex_none()
            .text_color(c(t.ui.error))
            .child(words::DELETED.text())
    });
    let ours = side == Side::Ours;
    let hover = t.ui.bg_hover;
    let theme = t.clone();
    let branch = &m.head(side).branch;
    let tip = if gone {
        words::delete_these_lines_as_branch_does(branch).to_string()
    } else {
        words::take_these_lines_from_branch(branch).to_string()
    };
    let mut head = div()
        .id(gpui::SharedString::from(format!(
            "merge-{}-{}",
            word(side),
            r.key
        )))
        .size_full()
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded_t(crate::kit::radius(9.))
        .text_size(px(12.5))
        .cursor_pointer()
        .when_some(card(t, m, r, q, col), |d, g| d.bg(c(g)))
        .when(lost(q, col), |d| d.opacity(0.45))
        .hover(move |s| s.bg(c(hover)));
    let mark = tick(t, is, 17.);
    head = if ours {
        head.child(name).children(said).child(mark)
    } else {
        head.child(mark).child(name).children(said)
    };
    div()
        .size_full()
        .pt(px(ROUND))
        .child(
            head.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
                .on_click(command(
                    st,
                    "pdm.merge_answer",
                    json!({ "key": r.key, "answer": if only { "none" } else { word(side) } }),
                )),
        )
        .into_any_element()
}

/// Over the merge's own lines: that they are still to be chosen, or whose they
/// are.
fn merged_head(
    st: &Entity<AppState>,
    state: &AppState,
    m: &Merging,
    r: &Row,
    q: &Conflict,
    cols: [Rgba; 2],
) -> AnyElement {
    let t = &state.theme;
    let open = !q.answered && !m.before;
    let both = matches!(q.answer, Some(Answer::Both(_)));
    let current = m.current.as_ref() == Some(&r.key);
    let (text, tone) = if open {
        (words::NOT_RESOLVED.text().to_owned(), t.ui.warning)
    } else {
        let What::Lines { base, merged, .. } = &r.what else {
            return div().into_any_element();
        };
        let lines = if m.before { base } else { merged };
        (lines_said(lines), t.ui.text_muted)
    };
    let dots = if q.answered && !m.before {
        let has = |s: Side| match &q.answer {
            Some(Answer::One(x)) => *x == s,
            Some(Answer::Both(_)) => true,
            None => false,
        };
        let sides = [has(Side::Ours), has(Side::Theirs)];
        from_dots(t, m, r, sides, cols, HEAD - ROUND)
    } else {
        vec![]
    };
    let gone = !m.before
        && matches!(&q.answer, Some(Answer::One(s)) if change_of(q, *s) == Change::Deleted);
    let theme = t.clone();
    let key = json!({ "key": r.key });
    div()
        .size_full()
        .pt(px(ROUND))
        .child(
            div()
                .id(gpui::SharedString::from(format!("merge-merged-{}", r.key)))
                .relative()
                .size_full()
                .px(px(18.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded_t(crate::kit::radius(9.))
                .text_size(px(12.5))
                .when_some(card(t, m, r, q, Col::Merged), |d, g| d.bg(c(g)))
                .when(open && !current, |d| {
                    d.on_click(command(st, "pdm.merge_step", key))
                })
                .when(open, |d| {
                    let tip = words::THE_LINES_AS_THEY_WERE.text();
                    let theme = theme.clone();
                    d.tooltip(move |_, cx| Tooltip::view(tip, None, &theme, cx))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c(tone))
                        .child(text),
                )
                .children((q.both && !m.before && !both).then(|| {
                    text_button_of(t, format!("merge-both-{}", r.key))
                        .flex_none()
                        .h(px(24.))
                        .child(words::USE_BOTH.text())
                        .tooltip(move |_, cx| {
                            let tip = words::KEEPS_THE_LINES_OF_BOTH_BRANCHES.text();
                            Tooltip::view(tip, None, &theme, cx)
                        })
                        .on_click(command(
                            st,
                            "pdm.merge_answer",
                            json!({ "key": r.key, "answer": "both" }),
                        ))
                }))
                .children(gone.then(|| {
                    div()
                        .flex_none()
                        .text_color(c(t.ui.error))
                        .child(words::DELETED.text())
                }))
                .children(dots),
        )
        .into_any_element()
}

fn foot(t: &Theme, m: &Merging, r: &Row, q: &Conflict, col: Col) -> AnyElement {
    div()
        .size_full()
        .pb(px(ROUND))
        .child(
            div()
                .size_full()
                .rounded_b(crate::kit::radius(9.))
                .when_some(card(t, m, r, q, col), |d, g| d.bg(c(g)))
                .when(lost(q, col), |d| d.opacity(0.45)),
        )
        .into_any_element()
}

/// One line of code in one column, on the colour of what happened to it.
#[allow(clippy::too_many_arguments)]
fn line(
    st: &Entity<AppState>,
    t: &Theme,
    m: &Merging,
    code: &Code,
    r: &Row,
    i: usize,
    col: Col,
    cols: [Rgba; 2],
) -> AnyElement {
    let q = r.conflict.as_ref();
    let ground = q
        .and_then(|q| card(t, m, r, q, col))
        .unwrap_or_else(|| ground(t, col == Col::Merged));
    let open = q.is_some_and(|q| !q.answered) && col == Col::Merged && !m.before;
    let faded = q.is_some_and(|q| lost(q, col));
    let what = shown(m, r, col).filter(|s| i < s.lines.count as usize);
    let number = (what.as_ref()).and_then(|s| Some(s.first? + i as u32));
    let of = (what.as_ref()).and_then(|s| code.lines(s.of).get(at_line(&s.lines).start + i));
    // whose change it is, where it is one branch's and this column has it
    let by = r.from.filter(|side| match col {
        Col::Side(s) => s == *side,
        Col::Merged => !m.before,
    });
    let fails = (code.fails.as_ref())
        .filter(|(at, _)| col == Col::Merged && !m.before && at.is_some() && *at == number)
        .map(|(_, why)| why.to_string());
    let gone = what.as_ref().is_some_and(|s| s.gone);
    let new = of.is_some_and(|l| l.new) && matches!(col, Col::Side(_));
    let wash = if of.is_none() {
        None
    } else if fails.is_some() {
        Some(ground.mix(t.ui.error, 0.18))
    } else if gone {
        Some(ground.mix(t.ui.error, 0.09))
    } else if by.is_some() || new {
        Some(ground.mix(t.ui.success, 0.13))
    } else {
        None
    };
    let dots = match by {
        Some(side) if col == Col::Merged && i == 0 => from_dots(
            t,
            m,
            r,
            [side == Side::Ours, side == Side::Theirs],
            cols,
            LINE,
        ),
        _ => vec![],
    };
    let mut row = div()
        .id(gpui::SharedString::from(format!(
            "merge-{}-{}-{i}",
            col_word(col),
            r.key
        )))
        .relative()
        .size_full()
        .pr(px(10.))
        .flex()
        .items_center()
        .font_family(crate::assets::MONO)
        .text_size(px(12.))
        .line_height(px(LINE))
        .text_color(c(t.code.text))
        .when(q.is_some(), |d| d.bg(c(ground)))
        .when_some(wash, |d, w| d.bg(c(w)))
        .when(faded, |d| d.opacity(0.45));
    if let Some(l) = of {
        let text: AnyElement = if gone || open {
            div()
                .text_color(c(if gone { t.ui.error } else { t.ui.text_muted }))
                .when(gone, |d| d.line_through())
                .child(l.text.clone())
                .into_any_element()
        } else {
            StyledText::new(l.text.clone())
                .with_highlights(l.styles.clone())
                .into_any_element()
        };
        let whole = fails.clone().or_else(|| {
            let long = l.text.chars().count() > LONG;
            long.then(|| l.text.trim().to_owned())
        });
        let theme = t.clone();
        row = row
            .child(
                div()
                    .flex_none()
                    .w(px(NUMBER))
                    .pr(px(10.))
                    .flex()
                    .justify_end()
                    .text_size(px(11.))
                    // the editor's own is lost on a line's colour
                    .text_color(c(t.ui.text_muted.with_alpha(0.75)))
                    .children(number.map(|n| n.to_string())),
            )
            .child(div().flex_1().min_w_0().truncate().child(text))
            .children(fails.map(|why| {
                div()
                    .flex_none()
                    .max_w(gpui::relative(0.6))
                    .pl(px(12.))
                    // clear of the dot at the row's edge
                    .pr(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .font(crate::assets::ui_font())
                    .text_color(c(t.ui.error))
                    .child(ic("alert", 13., t.ui.error))
                    .child(div().min_w_0().truncate().child(why))
            }))
            .children(dots)
            .when_some(whole, |d, tip| {
                d.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
            });
    }
    if let (Some(q), Col::Side(side)) = (q, col) {
        let only = matches!(&q.answer, Some(Answer::One(s)) if *s == side);
        row = row.cursor_pointer().on_click(command(
            st,
            "pdm.merge_answer",
            json!({ "key": r.key, "answer": if only { "none" } else { word(side) } }),
        ));
    }
    row.into_any_element()
}
