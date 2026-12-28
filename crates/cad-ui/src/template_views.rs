//! The sheet template pickers: New Drawing and Sheet Template… share one
//! body, papers and their way up on the left, the templates drawn for the
//! paper picked in the middle, the one chosen drawn large on the right
//! with what it sets. And a sheet drawn from its display list
//! ([`sheet_drawn`]), its words and logos as they print. State is
//! `sheet_templates`.

use crate::app_state::AppState;
use crate::drawing_edit::{DrawingEditor, SheetTemplateChoice};
use crate::drawing_panels::{backdrop, modal, primary_button, secondary_button, seg};
use crate::kit::{c, command};
use crate::sheet_templates::{PAPERS, Picker, paper_size_said, settings_said};
use cad_drawing::display::{Item, SheetDisplay};
use cad_drawing::library::{Library, Source, TemplateEntry};
use cad_drawing::standard::Orientation;
use cad_drawing::template::SheetRole;
use cad_theme::{Rgba, Theme};
use cad_words::ui::template_views as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    PathBuilder, StatefulInteractiveElement, Styled, canvas, div, point, px,
};
use serde_json::json;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

thread_local! {
    /// Pictures as GPUI images, by the picture's key: a logo is decoded
    /// once and drawn every frame.
    static IMAGES: RefCell<HashMap<u64, Arc<gpui::RenderImage>>> = RefCell::new(HashMap::new());
}

/// A sheet's picture as an image GPUI draws.
pub fn picture_image(p: &cad_drawing::picture::Picture) -> Option<Arc<gpui::RenderImage>> {
    IMAGES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() > 64 {
            cache.clear();
        }
        if let Some(i) = cache.get(&p.key()) {
            return Some(i.clone());
        }
        let [w, h] = p.size();
        let mut bgra = p.rgba().to_vec();
        // GPUI's images are BGRA
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        let buffer = image::RgbaImage::from_raw(w, h, bgra)?;
        let img = Arc::new(gpui::RenderImage::new(vec![image::Frame::new(buffer)]));
        cache.insert(p.key(), img.clone());
        Some(img)
    })
}

/// A sheet drawn into a `w` by `h` box from its display list: its paper,
/// lines, fills, its words as glyph outlines (`words`: else none, for a
/// thumbnail too small to read) and its logos, in the theme's colours.
pub fn sheet_drawn(
    sheet: SheetDisplay,
    w: f32,
    h: f32,
    t: &Theme,
    words: bool,
) -> impl IntoElement {
    sheet_canvas(sheet, t, words, false).w(px(w)).h(px(h))
}

/// The height of a caption over a picker's preview.
const CAPTION_H: f32 = 16.;

/// A picker's large preview: each sheet under its caption, `w` wide where
/// there is room, side by side, and as large as fits where the words
/// round them need the height. The row gives way, not the words, so what
/// the template sets is always seen (the dialog's height is fixed).
///
/// The row's height is said, and every height under it is a share of it
/// (`h_full`), so each sheet's box takes its width from a height known
/// when widths are asked (`aspect_ratio`) and a sheet beside another stays
/// beside it however far they shrink: a box sized by what is left
/// (`flex_1`) is asked its width before the row has given way, and comes
/// to nothing. Each caption sits in the room above the boxes (a margin
/// pulling it up) in its sheet's column, which is as wide as the wider of
/// the two, so captions never run into each other.
fn sheets_fitted(t: &Theme, sheets: Vec<(Div, SheetDisplay, f32)>) -> Div {
    use crate::kit::TextFit as _;
    let gap = crate::kit::dense_f(6.);
    let tallest = sheets
        .iter()
        .map(|(_, s, w)| w * (s.size[1] / s.size[0]) as f32)
        .fold(0., f32::max);
    let room = CAPTION_H + gap;
    let mut row = div()
        .flex()
        .min_h_0()
        .h(px(room + tallest))
        .pt(px(room))
        .gap(crate::kit::dense(18.));
    for (cap, sheet, w) in sheets {
        let ratio = (sheet.size[0] / sheet.size[1]) as f32;
        row = row.child(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(gap))
                .h_full()
                .child(
                    cap.h(px(CAPTION_H))
                        .mt(px(-room))
                        .flex_none()
                        .items_center()
                        .grows_to_text(),
                )
                .child(
                    sheet_canvas(sheet, t, true, true)
                        .h_full()
                        .max_w(px(w))
                        .aspect_ratio(ratio),
                ),
        );
    }
    row
}

/// A sheet drawn as large as fits its box, in its middle or (`at_start`)
/// at its top left.
fn sheet_canvas(sheet: SheetDisplay, t: &Theme, words: bool, at_start: bool) -> gpui::Canvas<()> {
    let theme = t.clone();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (bw, bh) = (f64::from(bounds.size.width), f64::from(bounds.size.height));
            let s = &sheet;
            let k = (bw / s.size[0]).min(bh / s.size[1]);
            let centre = if at_start { 0.0 } else { 0.5 };
            let ox = f64::from(bounds.origin.x) + (bw - s.size[0] * k) * centre;
            let oy = f64::from(bounds.origin.y) + (bh - s.size[1] * k) * centre;
            let q = |p: [f64; 2]| point(px((ox + p[0] * k) as f32), px((oy + p[1] * k) as f32));
            window.paint_quad(gpui::fill(
                gpui::Bounds::from_corners(q([0.0, 0.0]), q(s.size)),
                c(theme.drawing.paper),
            ));
            let ink = |i| c(crate::drawing_canvas::ink_color(&theme, i));
            for item in &s.items {
                match item {
                    Item::Stroke(st) => {
                        let mut path = PathBuilder::stroke(px((st.width * k).max(0.6) as f32));
                        for (i, p) in st.points.iter().enumerate() {
                            if i == 0 {
                                path.move_to(q(*p));
                            } else {
                                path.line_to(q(*p));
                            }
                        }
                        if let Ok(p) = path.build() {
                            window.paint_path(p, ink(st.ink));
                        }
                    }
                    Item::Fill(f) => {
                        let mut path = PathBuilder::fill();
                        for ring in &f.rings {
                            for (i, p) in ring.iter().enumerate() {
                                if i == 0 {
                                    path.move_to(q(*p));
                                } else {
                                    path.line_to(q(*p));
                                }
                            }
                            path.close();
                        }
                        if let Ok(p) = path.build() {
                            window.paint_path(p, ink(f.ink));
                        }
                    }
                    Item::Text(tx) if words => {
                        // a glyph smaller than a pixel reads as nothing
                        if tx.size * k < 2.0 {
                            continue;
                        }
                        let rings = cad_drawing::text::font().outline(tx, 0.4 / k);
                        let mut path = PathBuilder::fill();
                        for ring in &rings {
                            for (i, p) in ring.iter().enumerate() {
                                if i == 0 {
                                    path.move_to(q(*p));
                                } else {
                                    path.line_to(q(*p));
                                }
                            }
                            path.close();
                        }
                        if let Ok(p) = path.build() {
                            window.paint_path(p, ink(tx.ink));
                        }
                    }
                    Item::Text(_) => {}
                    Item::Picture(pic) => {
                        let b = gpui::Bounds::from_corners(q(pic.rect.min), q(pic.rect.max));
                        if let Some(img) = picture_image(&pic.picture) {
                            let _ = window.paint_image(b, b, Default::default(), img, 0, false);
                        }
                    }
                }
            }
        },
    )
}

/// The heading of a picker's column or group.
fn group_heading(t: &Theme, text: &str, note: &str, org: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .px(crate::kit::dense(10.))
        .mt(crate::kit::dense(6.))
        .mb(crate::kit::dense(2.))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(if org { t.ui.info } else { t.ui.text_muted }))
        .child(text.to_owned())
        .when(!note.is_empty(), |d| {
            d.child(
                div()
                    .font_weight(FontWeight::NORMAL)
                    .text_color(c(t.ui.text_faint))
                    .child(format!("· {note}")),
            )
        })
}

/// A chip of words: where a template is from, its status.
fn chip(t: &Theme, text: &str, color: Rgba) -> Div {
    div()
        .flex_none()
        .h(crate::kit::dense(20.))
        .px(crate::kit::dense(7.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_hover))
        .text_size(px(11.))
        .text_color(c(color))
        .child(text.to_owned())
}

/// What a template's list row says under its name.
fn row_meta(e: &TemplateEntry, s: &crate::settings::Settings) -> String {
    let said = settings_said(e, s);
    let standard = said
        .iter()
        .find(|(k, _)| *k == cad_words::ui::sheet_templates::STANDARD.text())
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    let units = crate::sheet_templates::units_of(e, s).in_words();
    match &e.source {
        Source::Pdm { revision, .. } => words::revision_revision_standard_units_papers_said(
            &e.papers_said(),
            &revision,
            &standard,
            &units,
        )
        .to_string(),
        _ if e.is_builtin() => cad_words::app::clauses(&standard, &units).to_string(),
        _ => cad_words::app::clauses(cad_words::app::clauses(&standard, &units), &e.papers_said())
            .to_string(),
    }
}

/// The picker's left column: papers, each with how many templates have a
/// sheet for it, then which way up.
fn papers_column(
    state_entity: &Entity<AppState>,
    state: &AppState,
    p: &Picker,
    cmd: &'static str,
) -> Div {
    let t = &state.theme;
    let lib = &state.templates.library;
    let mut col = div()
        .w(crate::kit::dense(220.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .p(crate::kit::dense(10.))
        .border_r_1()
        .border_color(c(t.ui.border))
        .child(group_heading(t, words::PAPER.text(), "", false));
    for paper in PAPERS {
        let Some(paper) = paper else {
            col = col.child(
                div()
                    .h(px(1.))
                    .mx(crate::kit::dense(8.))
                    .my(crate::kit::dense(4.))
                    .bg(c(t.ui.border)),
            );
            continue;
        };
        let on = p.paper == paper;
        let fit = cad_drawing::template::Fit::new(paper, p.orientation, SheetRole::First);
        let n = lib.count_for(&fit);
        let id = format!("pk-{cmd}-{}", paper.short());
        col = col.child(
            div()
                .id(gpui::SharedString::from(id))
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .h(crate::kit::dense(28.))
                .px(crate::kit::dense(10.))
                .rounded(crate::kit::radius(6.))
                .when(on, |d| {
                    d.bg(c(t.ui.accent_bg))
                        .border_1()
                        .border_color(c(t.ui.accent))
                })
                .when(!on, |d| d.hover(|s| s.bg(c(t.ui.bg_hover))))
                .child(
                    div()
                        .flex_none()
                        .text_color(c(if on { t.ui.text_strong } else { t.ui.text }))
                        .child(paper.short_name().to_owned()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.5))
                        .text_color(c(if on { t.ui.text } else { t.ui.text_faint }))
                        .child(paper_size_said(paper)),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.5))
                        .text_color(c(if on { t.ui.text } else { t.ui.text_faint }))
                        .child(n.to_string()),
                )
                .on_click(command(
                    state_entity,
                    cmd,
                    json!({ "paper": paper.short() }),
                )),
        );
        // under Custom, picked: any size (set in the sheet's panel after),
        // and each size a template has sheets for
        if paper == cad_drawing::standard::Paper::Custom && on {
            let sizes = crate::sheet_templates::custom_sizes(lib);
            let mut rows: Vec<(String, Option<[f64; 2]>)> =
                vec![(words::ANY_SIZE_SET_AFTER.text().into(), None)];
            rows.extend(sizes.into_iter().map(|s| (sheet_size(s[0], s[1]), Some(s))));
            for (i, (label, size)) in rows.into_iter().enumerate() {
                let picked = p.custom.map(|c| [c[0].max(c[1]), c[0].min(c[1])]) == size;
                col = col.child(
                    div()
                        .id(gpui::SharedString::from(format!("pk-{cmd}-custom-{i}")))
                        .flex()
                        .items_center()
                        .h(crate::kit::dense(24.))
                        .pl(crate::kit::dense(22.))
                        .pr(crate::kit::dense(10.))
                        .rounded(crate::kit::radius(6.))
                        .text_size(px(11.5))
                        .text_color(c(if picked {
                            t.ui.text_strong
                        } else {
                            t.ui.text_muted
                        }))
                        .when(picked, |d| d.bg(c(t.ui.bg_hover)))
                        .when(!picked, |d| d.hover(|s| s.bg(c(t.ui.bg_hover))))
                        .child(div().min_w_0().truncate().child(label))
                        .on_click(command(state_entity, cmd, json!({ "custom": size }))),
                );
            }
        }
    }
    let portrait = p.orientation == Orientation::Portrait;
    col.child(group_heading(t, words::ORIENTATION.text(), "", false).mt(crate::kit::dense(14.)))
        .child(seg(
            state_entity,
            t,
            &format!("pk-orient-{cmd}"),
            vec![
                (
                    words::LANDSCAPE.text().into(),
                    cmd,
                    json!({ "orientation": "landscape" }),
                ),
                (
                    words::PORTRAIT.text().into(),
                    cmd,
                    json!({ "orientation": "portrait" }),
                ),
            ],
            Some(usize::from(portrait)),
        ))
}

/// The picker's middle column: the templates drawn for the paper picked,
/// in groups, the one chosen lit; those drawn for others named below.
fn list_column(
    state_entity: &Entity<AppState>,
    state: &AppState,
    p: &Picker,
    cmd: &'static str,
    current: Option<&str>,
) -> Div {
    let t = &state.theme;
    let lib: &Library = &state.templates.library;
    let search = crate::pdm_marks::input(
        state_entity,
        state,
        crate::sheet_templates::SEARCH_KEY,
        words::SEARCH_TEMPLATES.text(),
        Some("search"),
        1,
    );
    let mut col = div()
        .id(gpui::SharedString::from(format!("pk-{cmd}-list")))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(3.));
    let groups = p.groups(lib);
    if groups.is_empty() {
        col = col.child(
            div()
                .px(crate::kit::dense(10.))
                .py(crate::kit::dense(8.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(if p.search.trim().is_empty() {
                    words::no_template_has_a_paper_label(&p.fit().paper_label()).to_string()
                } else {
                    words::nothing_matches_search_for_paper_label(
                        &p.fit().paper_label(),
                        &p.search.trim(),
                    )
                    .to_string()
                }),
        );
    }
    for g in groups {
        col = col.child(group_heading(t, g.heading, g.note, g.org));
        for e in g.entries {
            let on = e.key == p.chosen;
            let thumb = p
                .thumbs
                .iter()
                .find(|(k, _)| *k == e.key)
                .map(|(_, s)| s.clone());
            let id = format!("pk-{cmd}-t-{}", e.key);
            let tag: Option<(String, Rgba)> = if current == Some(e.key.as_str()) {
                Some((words::CURRENT.text().into(), t.ui.accent))
            } else {
                match &e.source {
                    Source::Pdm { revision, .. } => {
                        Some((words::rev_revision(&revision).to_string(), t.ui.info))
                    }
                    Source::File { .. }
                        if g.heading == cad_words::ui::sheet_templates::RECENT.text() =>
                    {
                        Some((words::YOURS.text().into(), t.ui.text_muted))
                    }
                    _ => None,
                }
            };
            col = col.child(
                div()
                    .id(gpui::SharedString::from(id))
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(12.))
                    .px(crate::kit::dense(10.))
                    .py(crate::kit::dense(7.))
                    .rounded(crate::kit::radius(8.))
                    .when(on, |d| {
                        d.bg(c(t.ui.accent_bg))
                            .border_1()
                            .border_color(c(t.ui.accent))
                    })
                    .when(!on, |d| d.hover(|s| s.bg(c(t.ui.bg_hover))))
                    .child(match thumb {
                        Some(s) => sheet_drawn(s, 58., 41., t, false).into_any_element(),
                        None => div().w(px(58.)).h(px(41.)).into_any_element(),
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(t.ui.text_strong))
                                    .child(p.title_of(e).to_owned()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(c(t.ui.text_muted))
                                    .child(row_meta(e, &state.settings)),
                            ),
                    )
                    .when_some(tag, |d, (text, col)| d.child(chip(t, &text, col)))
                    .on_click(command(state_entity, cmd, json!({ "template": e.key }))),
            );
        }
    }
    let missing = p.not_drawn_for(lib);
    let mut foot = div().flex().flex_col().gap(crate::kit::dense(4.));
    if !missing.is_empty() {
        let names: Vec<String> = missing.iter().map(|e| e.title.clone()).collect();
        foot = foot.child(
            div()
                .px(crate::kit::dense(10.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(
                    words::not_drawn_for_paper_label_join(
                        &names.join(cad_words::app::LIST_SEPARATOR.text()),
                        &p.fit().paper_label(),
                    )
                    .to_string(),
                ),
        );
    }
    if !lib.problems.is_empty() {
        let n = lib.problems.len();
        foot = foot.child(
            div()
                .px(crate::kit::dense(10.))
                .text_size(px(11.5))
                .text_color(c(t.ui.warning))
                .child(words::n_files_could_not_be_read(&n).to_string()),
        );
    }
    div()
        .w(crate::kit::dense(400.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(8.))
        .p(crate::kit::dense(10.))
        .border_r_1()
        .border_color(c(t.ui.border))
        .child(search)
        .child(col)
        .child(foot)
}

/// Where a template is from, as its preview's heading says it.
fn source_said(e: &TemplateEntry, state: &AppState) -> (String, Rgba) {
    let t = &state.theme;
    match &e.source {
        Source::Builtin { .. } => (words::BUILT_IN.text().into(), t.ui.text_muted),
        Source::File { name, .. } => (
            words::sheet_templates_name(&name).to_string(),
            t.ui.text_muted,
        ),
        Source::Pdm { revision, .. } => (
            words::organisation_revision_revision(
                &state
                    .pdm
                    .org_name()
                    .unwrap_or(words::YOUR_ORGANISATION.text()),
                &revision,
            )
            .to_string(),
            t.ui.info,
        ),
    }
}

/// The heading over a preview's sheet.
fn caption(t: &Theme, strong: &str, rest: &str) -> Div {
    div()
        .flex()
        .gap(crate::kit::dense(6.))
        .text_size(px(11.5))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(strong.to_owned()),
        )
        .child(div().text_color(c(t.ui.text_muted)).child(rest.to_owned()))
}

/// A list of what and how, two columns.
fn sets(t: &Theme, rows: Vec<(&str, String)>) -> Div {
    let mut g = div().flex().flex_col().gap(crate::kit::dense(6.));
    for (k, v) in rows {
        g = g.child(
            div()
                .flex()
                .gap(crate::kit::dense(14.))
                .text_size(px(12.5))
                .child(
                    div()
                        .w(crate::kit::dense(118.))
                        .flex_none()
                        .text_color(c(t.ui.text_muted))
                        .child(k.to_owned()),
                )
                .child(div().flex_1().min_w_0().text_color(c(t.ui.text)).child(v)),
        );
    }
    g
}

/// A line of information in a box (an `i` and its words).
fn note_box(t: &Theme, text: String) -> Div {
    div()
        .flex()
        .items_start()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(10.))
        .py(crate::kit::dense(8.))
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border))
        .child(crate::kit::ic("info", 14., t.ui.text_muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .child(text),
        )
}

const PREVIEW_W: f32 = 520.;
/// Sheet Template…'s one sheet, with no second beside it, fills more of
/// its column.
const SHEET_PREVIEW_W: f32 = 580.;

/// Why a picker's OK waits, if it does: nothing listed for the paper, or
/// the one chosen hidden by the search.
fn picker_waits(p: &Picker, lib: &Library) -> Option<String> {
    let listed = p
        .groups(lib)
        .iter()
        .any(|g| g.entries.iter().any(|e| e.key == p.chosen));
    if listed {
        return None;
    }
    Some(if p.search.trim().is_empty() {
        words::no_template_has_a_paper_label_2(&p.fit().paper_label()).to_string()
    } else {
        words::NOTHING_MATCHES_THE_SEARCH_PICK_A.text().to_owned()
    })
}

/// A template's name, where it is from and what it says it is for, over
/// its preview.
fn preview_heading(t: &Theme, state: &AppState, p: &Picker, e: &TemplateEntry) -> Div {
    let (from, from_col) = source_said(e, state);
    let description = p.description_of(e);
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .min_w_0()
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(10.))
                .min_w_0()
                .child(
                    div()
                        .flex_none()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(p.title_of(e).to_owned()),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.5))
                        .text_color(c(from_col))
                        .child(from),
                ),
        )
        .when(!description.trim().is_empty(), |d| {
            d.child(
                div()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(description.to_owned()),
            )
        })
}

/// The words beside a dialog's buttons saying why its OK waits.
fn waits_said(t: &Theme, why: &Option<String>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(px(11.5))
        .text_color(c(t.ui.warning))
        .child(why.clone().unwrap_or_default())
}

/// New Drawing: over a part, the paper picked on the left and a template
/// for it; the template sets the rest.
pub fn new_drawing_dialog(
    state_entity: &Entity<AppState>,
    state: &AppState,
) -> Option<impl IntoElement> {
    let nd = state.new_drawing.as_ref()?;
    let t = &state.theme;
    let p = &nd.picker;
    let part = nd.part.and_then(|d| {
        state
            .documents
            .iter()
            .find(|x| x.id == d)
            .map(|x| x.state.label.clone())
    });
    let cmd = "drawing.new_dialog";
    let entry = p.entry(&state.templates.library, &p.chosen);
    let mut right = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(12.))
        .p(crate::kit::dense(18.));
    let why = picker_waits(p, &state.templates.library);
    if let Some(e) = entry.filter(|_| why.is_none()) {
        right = right.child(preview_heading(t, state, p, e));
        if let Some(pv) = &p.preview {
            let mut sheets = vec![(
                caption(
                    t,
                    words::SHEET_1.text(),
                    &words::the_first_sheet_paper_label(&p.fit().paper_label()).to_string(),
                ),
                pv.first.clone(),
                PREVIEW_W,
            )];
            if let Some(f) = &pv.following {
                sheets.push((
                    caption(t, words::SHEET_2_ON.text(), words::FOLLOWING_SHEETS.text()),
                    f.clone(),
                    150.,
                ));
            }
            right = right.child(sheets_fitted(t, sheets));
        }
        right = right
            .child(crate::kit::heading(t, words::SETTINGS.text()))
            .child(sets(t, settings_said(e, &state.settings)))
            .child(div().flex_1())
            .child(note_box(
                t,
                words::CHANGES_TO_THE_MASTER_TEMPLATE_DO.text().into(),
            ));
    }
    let body = modal(
        t,
        &match &part {
            Some(p) => words::new_drawing_of_p(&p).to_string(),
            None => words::NEW_DRAWING.text().to_owned(),
        },
        1400.,
    )
    .child(
        div()
            .flex()
            .h(crate::kit::dense(600.))
            .border_t_1()
            .border_b_1()
            .border_color(c(t.ui.border))
            .child(papers_column(state_entity, state, p, cmd))
            .child(list_column(state_entity, state, p, cmd, None))
            .child(right.id("nd-preview").overflow_y_scroll()),
    )
    .child(
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .child(secondary_button(
                state_entity,
                t,
                "nd-folder",
                words::SHOW_IN_FINDER.text(),
                if matches!(entry.map(|e| &e.source), Some(Source::File { .. })) {
                    "template.reveal"
                } else {
                    "templates.show_folder"
                },
                json!({ "key": p.chosen }),
            ))
            .child(div().flex_1())
            .child(waits_said(t, &why))
            .child(secondary_button(
                state_entity,
                t,
                "nd-cancel",
                cad_words::app::CANCEL.text(),
                cmd,
                json!({ "cancel": true }),
            ))
            .child(crate::drawing_panels::primary_button_waits(
                state_entity,
                t,
                "nd-create",
                words::CREATE_DRAWING.text(),
                "drawing.create",
                json!({}),
                why.clone(),
            )),
    );
    Some(backdrop(t, body))
}

/// Sheet Template…: the same picker, for one sheet or every sheet,
/// saying which of the template's sheets the sheet takes, what changes
/// and what stays, and where the values typed go.
pub fn sheet_template_dialog(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
    choice: &SheetTemplateChoice,
) -> AnyElement {
    let t = &state.theme;
    let d = &e.drawing;
    let p = &choice.picker;
    let cmd = "sheet.template_dialog";
    let sheet = d.sheet(choice.sheet);
    let sheet_name = sheet.map(|s| s.name.clone()).unwrap_or_default();
    let role = d.role_of(choice.sheet);
    let current = sheet.and_then(|s| s.template.clone());
    let entry = p.entry(&state.templates.library, &p.chosen);
    let mut right = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(12.))
        .p(crate::kit::dense(18.));
    let why = picker_waits(p, &state.templates.library);
    if let Some(en) = entry.filter(|_| why.is_none()) {
        right = right.child(preview_heading(t, state, p, en));
        if let Some(pv) = &p.preview {
            let shown = match (role, &pv.following) {
                (SheetRole::Following, Some(f)) => f.clone(),
                _ => pv.first.clone(),
            };
            let takes = match (role, &pv.following) {
                (SheetRole::Following, Some(_)) => words::ITS_FOLLOWING_SHEET.text(),
                (SheetRole::Following, None) => words::ITS_FIRST_SHEET_IT_HAS_NO.text(),
                _ => words::ITS_FIRST_SHEET.text(),
            };
            right = right
                .child(sheets_fitted(
                    t,
                    vec![(
                        caption(
                            t,
                            if choice.every {
                                words::EACH_SHEET.text()
                            } else {
                                &sheet_name
                            },
                            &if choice.every {
                                words::TAKES_A_SHEET_OF_IT.text().to_owned()
                            } else {
                                words::takes_takes_paper_label(&p.fit().paper_label(), &takes)
                                    .to_string()
                            },
                        ),
                        shown,
                        SHEET_PREVIEW_W,
                    )],
                ))
                .child(sets(
                    t,
                    vec![
                        (
                            words::WHAT_CHANGES.text(),
                            if choice.every {
                                words::EVERY_SHEETS_BORDER_AND_TITLE_BLOCK.text().to_owned()
                            } else {
                                words::sheet_name_s_border_and_title(&sheet_name).to_string()
                            },
                        ),
                        (
                            words::WHAT_STAYS.text(),
                            words::VIEWS_NOTES_AND_DIMENSIONS_AND_THE.text().to_owned(),
                        ),
                    ],
                ));
        }
        // the values typed here, by the new template's field names
        if !choice.every
            && let Some(sh) = sheet
            && !sh.fields.is_empty()
        {
            let fit = cad_drawing::template::Fit { role, ..p.fit() };
            let names: Vec<String> = en
                .sheet_def(&fit)
                .map(|def| def.fields().map(|f| f.name.clone()).collect())
                .unwrap_or_default();
            let labels = |keep: bool| -> Vec<String> {
                sh.fields
                    .iter()
                    .filter(|(k, v)| !v.is_empty() && names.contains(k) == keep)
                    .map(|(k, v)| format!("{} ({v})", k.replace('_', " ")))
                    .collect()
            };
            let (across, aside) = (labels(true), labels(false));
            let mut rows = Vec::new();
            if !across.is_empty() {
                rows.push((
                    words::GO_ACROSS.text(),
                    across.join(cad_words::app::LIST_SEPARATOR.text()),
                ));
            }
            if !aside.is_empty() {
                rows.push((
                    words::KEPT_ASIDE.text(),
                    words::join_no_field_of_that_name(
                        &aside.join(cad_words::app::LIST_SEPARATOR.text()),
                    )
                    .to_string(),
                ));
            }
            if !rows.is_empty() {
                right = right
                    .child(crate::kit::heading(
                        t,
                        words::what_is_typed_in_sheet_name(&sheet_name).to_string(),
                    ))
                    .child(sets(t, rows));
            }
        }
        right = right.child(div().flex_1());
        if choice.every {
            // said before, not after: the sheets whose paper it has not
            let left: Vec<String> = d
                .sheets
                .iter()
                .filter(|s| d.fit_of(s.id).is_some_and(|f| !en.fits(&f)))
                .map(|s| s.name.clone())
                .collect();
            right = right.child(note_box(
                t,
                if left.is_empty() {
                    words::THE_FIRST_SHEET_TAKES_THE_TEMPLATES.text().into()
                } else {
                    words::the_first_sheet_takes_the_templates_2(
                        &(cad_words::and_list(&left)),
                        left.len(),
                        &en.title,
                    )
                    .to_string()
                },
            ));
        }
    }
    let body = modal(t, words::SHEET_TEMPLATE.text(), 1400.)
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(
                    div()
                        .text_color(c(t.ui.text_muted))
                        .child(words::FOR.text()),
                )
                .child(div().w(px(260.)).child(seg(
                    state_entity,
                    t,
                    "st-every",
                    vec![
                        (sheet_name.clone(), cmd, json!({ "every": false })),
                        (
                            words::EVERY_SHEET.text().into(),
                            cmd,
                            json!({ "every": true }),
                        ),
                    ],
                    Some(usize::from(choice.every)),
                ))),
        )
        .child(
            div()
                .flex()
                .h(crate::kit::dense(600.))
                .border_t_1()
                .border_b_1()
                .border_color(c(t.ui.border))
                .child(papers_column(state_entity, state, p, cmd))
                .child(list_column(state_entity, state, p, cmd, current.as_deref()))
                .child(right.id("st-preview").overflow_y_scroll()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(secondary_button(
                    state_entity,
                    t,
                    "st-folder",
                    words::SHOW_IN_FINDER.text(),
                    if matches!(entry.map(|e| &e.source), Some(Source::File { .. })) {
                        "template.reveal"
                    } else {
                        "templates.show_folder"
                    },
                    json!({ "key": p.chosen }),
                ))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_faint))
                        .child(if choice.every {
                            String::new()
                        } else {
                            words::PICKING_ANOTHER_PAPER_HERE_MAKES_THE
                                .text()
                                .to_owned()
                        }),
                )
                .child(div().flex_1())
                .child(waits_said(t, &why))
                .child(secondary_button(
                    state_entity,
                    t,
                    "st-cancel",
                    cad_words::app::CANCEL.text(),
                    cmd,
                    json!({ "cancel": true }),
                ))
                .child(crate::drawing_panels::primary_button_waits(
                    state_entity,
                    t,
                    "st-use",
                    words::USE_TEMPLATE.text(),
                    "sheet.use_template",
                    json!({}),
                    why.clone(),
                )),
        );
    backdrop(t, body).into_any_element()
}

/// A size on the paper, its number as a field shows it, through the one
/// way a value reads (`drawing_edit::PAPER`, millimetres).
fn mm(v: f64) -> String {
    crate::drawing_edit::PAPER
        .number(v, cad_core::units::Quantity::Length)
        .to_string()
}

/// A size on the paper with its unit: `5 mm`.
fn paper(v: f64) -> String {
    crate::drawing_edit::PAPER
        .show(v, cad_core::units::Quantity::Length)
        .to_string()
}

/// A sheet's size: `420 × 297 mm`.
fn sheet_size(w: f64, h: f64) -> String {
    format!("{} × {}", mm(w), paper(h))
}

// ------------------------------------------------- a drawing's sheet

/// The sheet panel's Template row: its label
/// with a ⋯ menu, the template as a field that opens Sheet Template…, and
/// under it one line when there is something to say, its action at its end
/// (Reload, Locate…, Change…).
pub fn template_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
    sheet: cad_drawing::model::SheetId,
) -> Div {
    let t = &state.theme;
    let d = &e.drawing;
    let Some(sh) = d.sheet(sheet) else {
        return div();
    };
    let title = d.template_title(sheet);
    let role = d.role_of(sheet);
    let place = match (&sh.template, role) {
        (None, _) => String::new(),
        (Some(_), r) => cad_words::app::clauses(
            sh.paper.short_name(),
            match r {
                SheetRole::First => words::TAB_FIRST_SHEET,
                SheetRole::Following => words::TAB_FOLLOWING_SHEET,
            },
        )
        .to_string(),
    };
    let st = state_entity.clone();
    let tip_theme = t.clone();
    let more = div()
        .id("tpl-more")
        .tooltip(move |_, cx| {
            crate::kit::Tooltip::view(
                words::CHANGE_OPEN_TEMPLATE_RELOAD_SHOW_IN.text(),
                None,
                &tip_theme,
                cx,
            )
        })
        .flex_none()
        .w(crate::kit::dense(22.))
        .h(crate::kit::dense(20.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(5.))
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(crate::kit::ic("more", 13., t.ui.text_muted))
        .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
            st.update(cx, |s, cx| {
                s.open_sheet_template_menu(sheet, at);
                cx.notify();
            });
        });
    let field = div()
        .id("tpl-field")
        .flex_1()
        .min_w_0()
        .h(crate::kit::dense(28.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border))
        .hover(|s| s.border_color(c(t.ui.border_strong)))
        .child(crate::kit::ic("d-format", 13., t.ui.text_muted))
        .child(
            div()
                .flex_none()
                .text_color(c(t.ui.text_strong))
                .child(title),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(place),
        )
        .child(crate::kit::ic("chevron-down", 11., t.ui.text_muted))
        .on_click(command(
            state_entity,
            "sheet.template",
            json!({ "sheet": sheet.0 }),
        ));
    let field = crate::kit::unless_refused("tpl-field", "sheet.template", field, t);
    let mut out = div().flex().flex_col().gap(crate::kit::dense(6.)).child(
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(10.))
            .min_h(crate::kit::dense(30.))
            .child(
                div()
                    .w(crate::kit::dense(96.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(4.))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(words::TEMPLATE.text())
                    .child(more),
            )
            .child(field),
    );
    let status = d.sheet_status(sheet, &state.templates.library);
    if let Some(line) = status.line {
        use cad_drawing::template::TemplateStatus as S;
        let (icon, color, button): (&str, Rgba, Option<(&'static str, &'static str)>) =
            match status.status {
                S::Newer => (
                    "rotate",
                    t.ui.warning,
                    Some((words::RELOAD.text(), "sheet.reload_template")),
                ),
                S::Missing => (
                    "alert",
                    t.ui.text_muted,
                    Some((words::LOCATE.text(), "sheet.locate_template")),
                ),
                S::Unchecked => ("cloud-off", t.ui.text_faint, None),
                S::NoSheet => (
                    "alert",
                    t.ui.warning,
                    Some((words::CHANGE.text(), "sheet.template")),
                ),
                _ => ("info", t.ui.text_muted, None),
            };
        // what the line means, in its tooltip: the drawing always draws
        // its own copy until told otherwise
        let why = match status.status {
            S::Newer => words::THE_TEMPLATE_WAS_SAVED_AGAIN_SINCE.text(),
            S::Missing => words::ITS_FILE_WAS_NOT_FOUND_WHERE.text(),
            S::Unchecked => words::YOUR_ORGANISATIONS_NOT_CHECKED_WHILE_IMBREX.text(),
            S::NoSheet => words::THE_TEMPLATE_HAS_NO_SHEET_FOR.text(),
            _ => "",
        };
        let tip_theme = t.clone();
        let quiet = status.status == S::Unchecked;
        let mut row = div()
            .id("tpl-status")
            .tooltip(move |_, cx| crate::kit::Tooltip::view(why, None, &tip_theme, cx))
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .pl(crate::kit::dense(10.))
            .pr(crate::kit::dense(5.))
            .py(crate::kit::dense(4.))
            .rounded(crate::kit::radius(7.))
            .bg(c(if quiet {
                t.ui.bg_hover
            } else {
                t.ui.warning_bg
            }))
            .child(crate::kit::ic(icon, 14., color))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_strong))
                    .child(line),
            );
        if let Some((label, cmd)) = button {
            row = row.child(crate::kit::unless_refused(
                "tpl-status",
                cmd,
                crate::controls::small_button(
                    format!("tpl-status-{cmd}"),
                    t,
                    label.to_owned(),
                    true,
                )
                .on_click(command(state_entity, cmd, json!({ "sheet": sheet.0 }))),
                t,
            ));
        }
        out = out.child(row);
    }
    out
}

// ---------------------------------------------- a template's own tab

/// A template sheet's own mark selected: a field's name, label, default and
/// sizes; a picture's shape; the projection symbol.
pub fn mark_panel(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
    sheet: cad_drawing::model::SheetId,
    mark: u32,
) -> Option<Div> {
    use crate::drawing_edit::{Field, TemplateProp};
    use crate::drawing_panels::{input, key_row, panel_shell, row, toggle};
    use cad_drawing::format::{HAlign, MarkKind};
    let t = &state.theme;
    let d = &e.drawing;
    let m = crate::drawing_edit::own_mark(d, sheet, mark)?;
    let set = |prop: &str, value: serde_json::Value| json!({ "sheet": sheet.0, "mark": mark, "prop": prop, "value": value });
    let keys = |p: Div| {
        p.child(key_row(
            state,
            t,
            vec![
                ("edit.delete", words::KEY_DELETE.text()),
                ("drawing.cancel", words::KEY_DESELECT.text()),
            ],
        ))
    };
    match &m.kind {
        MarkKind::Field(f) => {
            let arg = |prop: &str| json!({ "field": "template_field", "sheet": sheet.0, "name": f.name, "prop": prop });
            let tf = |prop| Field::TemplateField(sheet, f.name.clone(), prop);
            let mut p = panel_shell(t, "d-field", words::FIELD.text().into(), f.label.clone())
                .child(row(
                    t,
                    words::NAME.text(),
                    input(
                        state_entity,
                        t,
                        e,
                        tf(TemplateProp::Name),
                        arg("name"),
                        f.name.clone(),
                        Some(words::RENAMED_ON_EVERY_SHEET.text().into()),
                        true,
                    ),
                ))
                .child(row(
                    t,
                    words::LABEL.text(),
                    input(
                        state_entity,
                        t,
                        e,
                        tf(TemplateProp::Label),
                        arg("label"),
                        f.label.clone(),
                        None,
                        false,
                    ),
                ))
                .child(row(
                    t,
                    words::DEFAULT.text(),
                    input(
                        state_entity,
                        t,
                        e,
                        tf(TemplateProp::Default),
                        arg("default"),
                        f.default.clone(),
                        Some(words::UNTIL_A_DRAWING_TYPES_OVER_IT.text().into()),
                        f.default.contains("{{"),
                    ),
                ))
                .child(row(
                    t,
                    words::TEXT_HEIGHT.text(),
                    input(
                        state_entity,
                        t,
                        e,
                        tf(TemplateProp::Height),
                        arg("height"),
                        paper(f.height),
                        None,
                        true,
                    ),
                ))
                .child(row(
                    t,
                    words::LABEL_HEIGHT.text(),
                    input(
                        state_entity,
                        t,
                        e,
                        tf(TemplateProp::LabelHeight),
                        arg("label_height"),
                        paper(f.label_height),
                        None,
                        true,
                    ),
                ))
                .child(row(
                    t,
                    words::ALIGN.text(),
                    seg(
                        state_entity,
                        t,
                        "tpl-align",
                        vec![
                            (
                                words::LEFT.text().into(),
                                "template.set",
                                set("align", json!("left")),
                            ),
                            (
                                words::CENTRE.text().into(),
                                "template.set",
                                set("align", json!("centre")),
                            ),
                            (
                                words::RIGHT.text().into(),
                                "template.set",
                                set("align", json!("right")),
                            ),
                        ],
                        Some(match f.align {
                            HAlign::Left => 0,
                            HAlign::Centre => 1,
                            HAlign::Right => 2,
                        }),
                    ),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(8.))
                        .child(toggle(
                            state_entity,
                            t,
                            "tpl-show-label",
                            f.show_label,
                            "template.set",
                            set("show_label", json!(!f.show_label)),
                        ))
                        .child(
                            div()
                                .text_size(px(12.))
                                .child(words::SHOW_THE_LABEL_IN_THE_CELLS.text()),
                        ),
                );
            // the same field on every sheet, by its name
            let n = d
                .sheets
                .iter()
                .filter(|s| s.own.as_ref().is_some_and(|o| o.field(&f.name).is_some()))
                .count();
            let all = d.sheets.len();
            p = p.child(
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(if all == 1 {
                        words::ITS_NAME_IS_WHAT_A_DRAWING.text().to_owned()
                    } else if n == all {
                        words::on_all_all_sheets_one_field(&all).to_string()
                    } else {
                        words::on_n_of_all_sheets_a(&all, &n).to_string()
                    }),
            );
            Some(keys(p))
        }
        MarkKind::Picture {
            picture,
            keep_aspect,
            ..
        } => {
            let [w, h] = picture.size();
            let p = panel_shell(
                t,
                "d-picture",
                words::PICTURE.text().into(),
                format!("{w} × {h} px"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(8.))
                    .child(toggle(
                        state_entity,
                        t,
                        "tpl-keep-aspect",
                        *keep_aspect,
                        "template.set",
                        set("keep_aspect", json!(!*keep_aspect)),
                    ))
                    .child(
                        div()
                            .text_size(px(12.))
                            .child(words::KEEP_ITS_SHAPE_IN_ITS_BOX.text()),
                    ),
            )
            .child(
                div().flex().child(
                    crate::controls::small_button(
                        "tpl-replace",
                        t,
                        words::REPLACE.text().to_owned(),
                        true,
                    )
                    .on_click(command(
                        state_entity,
                        "template.picture",
                        json!({ "sheet": sheet.0, "mark": mark }),
                    )),
                ),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(words::A_PNG_KEPT_IN_THE_TEMPLATE.text()),
            );
            Some(keys(p))
        }
        MarkKind::Symbol { .. } => {
            let p = panel_shell(
                t,
                "d-symbol",
                words::PROJECTION_SYMBOL.text().into(),
                String::new(),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .child(words::FIRST_OR_THIRD_ANGLE_AS_EACH.text()),
            );
            Some(keys(p))
        }
        other => {
            let p = panel_shell(t, "d-format", other.noun().to_owned(), String::new());
            Some(keys(p))
        }
    }
}

/// A template sheet's own panel: which place it is for, its paper, its
/// border and zones.
pub fn template_sheet_panel(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
    sheet: cad_drawing::model::SheetId,
) -> Option<Div> {
    use crate::drawing_edit::Field;
    use crate::drawing_panels::{dropdown, input, key_row, label, panel_shell, row, toggle};
    use cad_drawing::format::ZoneStart;
    use cad_drawing::standard::Paper;
    let t = &state.theme;
    let d = &e.drawing;
    let sh = d.sheet(sheet)?;
    let own = sh.own.as_ref()?;
    let set = |prop: &str, value: serde_json::Value| json!({ "sheet": sheet.0, "prop": prop, "value": value });
    let role = sh.role.unwrap_or_default();
    let size = sh.size();
    let mut p = panel_shell(
        t,
        "d-sheet",
        sh.name.clone(),
        words::SHEET_OF_THE_TEMPLATE.text().into(),
    )
    .child(row(
        t,
        words::FOR.text(),
        seg(
            state_entity,
            t,
            "tpl-role",
            vec![
                (
                    words::FIRST_SHEET.text().into(),
                    "template.set_sheet",
                    set("role", json!("first")),
                ),
                (
                    words::FOLLOWING_SHEETS_2.text().into(),
                    "template.set_sheet",
                    set("role", json!("following")),
                ),
            ],
            Some(usize::from(role == SheetRole::Following)),
        ),
    ))
    .child(
        div()
            .pl(crate::kit::dense(106.))
            .text_size(px(11.5))
            .text_color(c(t.ui.text_faint))
            .child(words::A_DRAWINGS_SHEET1_TAKES_THE_FIRST.text()),
    )
    .child(row(
        t,
        words::PAPER.text(),
        dropdown(
            state_entity,
            t,
            e,
            "tpl-paper",
            cad_words::app::clauses(sh.paper.name(), &sheet_size(size[0], size[1])).to_string(),
            Paper::ALL
                .into_iter()
                .filter(|p| *p != Paper::Custom)
                .map(|p| {
                    let l = p.landscape();
                    (
                        cad_words::app::clauses(p.name(), &sheet_size(l[0], l[1])).to_string(),
                        "template.set_sheet",
                        set("paper", json!(p.label())),
                    )
                })
                .collect(),
        ),
    ))
    .child(row(
        t,
        words::ORIENTATION.text(),
        seg(
            state_entity,
            t,
            "tpl-orient",
            vec![
                (
                    words::LANDSCAPE.text().into(),
                    "template.set_sheet",
                    set("orientation", json!("landscape")),
                ),
                (
                    words::PORTRAIT.text().into(),
                    "template.set_sheet",
                    set("orientation", json!("portrait")),
                ),
            ],
            Some(usize::from(sh.orientation == Orientation::Portrait)),
        ),
    ))
    .child(label(t, words::BORDER.text()).mt(crate::kit::dense(4.)));
    let side = |which: &'static str, v: f64| {
        input(
            state_entity,
            t,
            e,
            Field::TemplateBorder(sheet, which),
            json!({ "field": "template_border", "sheet": sheet.0, "which": which }),
            paper(v),
            None,
            true,
        )
    };
    let m = own.border.as_ref().map(|b| b.margins);
    // four sides two to a row, each its own short label, so the fields
    // keep to the panel
    let cell = |name: &str, field: gpui::AnyElement| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(crate::kit::dense(6.))
            .child(
                div()
                    .w(crate::kit::dense(46.))
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(name.to_owned()),
            )
            .child(div().flex_1().min_w_0().child(field))
    };
    if let Some(m) = m {
        p = p.child(
            div()
                .flex()
                .gap(crate::kit::dense(10.))
                .child(cell(
                    words::LEFT.text(),
                    side("left", m.left).into_any_element(),
                ))
                .child(cell(
                    words::TOP.text(),
                    side("top", m.top).into_any_element(),
                )),
        );
        p = p.child(
            div()
                .flex()
                .gap(crate::kit::dense(10.))
                .child(cell(
                    words::RIGHT.text(),
                    side("right", m.right).into_any_element(),
                ))
                .child(cell(
                    words::BOTTOM.text(),
                    side("bottom", m.bottom).into_any_element(),
                )),
        );
        let centring = own.border.as_ref().is_some_and(|b| b.centring_marks);
        p = p.child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(toggle(
                    state_entity,
                    t,
                    "tpl-centring",
                    centring,
                    "template.set_sheet",
                    set("centring", json!(!centring)),
                ))
                .child(
                    div()
                        .text_size(px(12.))
                        .child(words::CENTRING_MARKS_ISO_5457.text()),
                ),
        );
    }
    let zones = own.zones.as_ref();
    p = p
        .child(label(t, words::ZONES.text()).mt(crate::kit::dense(4.)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(toggle(
                    state_entity,
                    t,
                    "tpl-zones",
                    zones.is_some(),
                    "template.set_sheet",
                    set("zones", json!(zones.is_none())),
                ))
                .child(
                    div()
                        .text_size(px(12.))
                        .child(words::ZONES_IN_THE_MARGIN.text()),
                ),
        );
    if let Some(z) = zones {
        p = p
            .child(row(t, words::ABOUT.text(), side("zones", z.size)))
            .child(row(
                t,
                words::COUNT_FROM.text(),
                seg(
                    state_entity,
                    t,
                    "tpl-zone-start",
                    vec![
                        (
                            words::TOP_LEFT.text().into(),
                            "template.set_sheet",
                            set("zone_start", json!("top_left")),
                        ),
                        (
                            words::BOTTOM_RIGHT.text().into(),
                            "template.set_sheet",
                            set("zone_start", json!("bottom_right")),
                        ),
                    ],
                    Some(usize::from(z.start == ZoneStart::BottomRight)),
                ),
            ));
    }
    // what is on it, each a click to select (the outliner lists sheets,
    // notes and views; a template's marks are listed here)
    p = p.child(label(t, words::ON_THIS_SHEET.text()).mt(crate::kit::dense(4.)));
    let lines = sh
        .sketch
        .as_ref()
        .map(|k| k.state.geometry.iter().filter(|g| !g.construction).count())
        .unwrap_or(0);
    let notes = d
        .annotations
        .iter()
        .filter(|a| a.placement == cad_drawing::model::Placement::Sheet(sheet))
        .count();
    let mut listed = 0;
    for b in &own.blocks {
        for m in &b.marks {
            let (icon, text) = match &m.kind {
                cad_drawing::format::MarkKind::Field(f) => (
                    "d-field",
                    if f.label.trim().is_empty() {
                        f.name.clone()
                    } else {
                        cad_words::app::clauses(&f.label, &f.name).to_string()
                    },
                ),
                cad_drawing::format::MarkKind::Picture { picture, .. } => {
                    let [w, h] = picture.size();
                    ("d-picture", words::picture_w_h_px(&h, &w).to_string())
                }
                cad_drawing::format::MarkKind::Symbol { .. } => {
                    ("d-symbol", words::PROJECTION_SYMBOL_2.text().to_owned())
                }
                _ => continue,
            };
            listed += 1;
            let on = e
                .selection
                .contains(&crate::drawing_edit::Sel::Mark(sheet, m.id.0));
            p = p.child(
                div()
                    .id(gpui::SharedString::from(format!("tpl-mark-{}", m.id.0)))
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(8.))
                    .h(crate::kit::dense(24.))
                    .px(crate::kit::dense(6.))
                    .rounded(crate::kit::radius(5.))
                    .when(on, |d| d.bg(c(t.ui.accent_bg)))
                    .when(!on, |d| d.hover(|s| s.bg(c(t.ui.bg_hover))))
                    .child(crate::kit::ic(icon, 13., t.ui.text_muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .child(text),
                    )
                    .on_click(command(
                        state_entity,
                        "drawing.select",
                        json!({ "sheet": sheet.0, "mark": m.id.0 }),
                    )),
            );
        }
    }
    p = p.child(
        div()
            .text_size(px(11.5))
            .text_color(c(t.ui.text_muted))
            .child(
                words::more_sketch_and_notes(
                    &(if listed == 0 {
                        words::NO_FIELDS_YET_FIELD_ON_THE.text()
                    } else {
                        words::FIELD_PICTURE_AND_PROJECTION_SYMBOL_ON.text()
                    }),
                    &words::n_notes(&notes).to_string(),
                    &words::n_lines_in_its_sketch(&lines).to_string(),
                )
                .to_string(),
            ),
    );
    Some(p.child(key_row(
        state,
        t,
        vec![
            ("sheet.previous", words::PREVIOUS_SHEET.text()),
            ("sheet.next", words::NEXT_SHEET.text()),
            ("edit.delete", words::KEY_DELETE.text()),
        ],
    )))
}

/// New Sheet in a template's tab: a paper and its way up, the place it
/// is for, and the sheet it starts from.
pub fn new_sheet_panel(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
    ch: &crate::template_docs::NewSheetChoice,
) -> Div {
    use crate::drawing_panels::{dropdown, panel_shell, row};
    use cad_drawing::standard::Paper;
    use cad_drawing::template::Fit;
    let t = &state.theme;
    let d = &e.drawing;
    let cmd = "template.new_sheet_dialog";
    let fit = Fit::new(ch.paper, ch.orientation, ch.role);
    let taken = d
        .sheets
        .iter()
        .any(|s| Fit::of(s, s.role.unwrap_or_default()).same(&fit));
    let l = ch.paper.landscape();
    use cad_drawing::template::SheetFrom;
    let from_name = match &ch.from {
        SheetFrom::Sheet(s) => d.sheet(*s).map(|s| s.name.clone()).unwrap_or_default(),
        SheetFrom::Builtin(k) if k == "ansi" => words::BUILT_IN_ANSI.text().into(),
        SheetFrom::Builtin(_) => words::BUILT_IN_ISO.text().into(),
        SheetFrom::Border => words::A_BORDER_ALONE.text().into(),
    };
    let mut froms: Vec<(String, &'static str, serde_json::Value)> = d
        .sheets
        .iter()
        .map(|s| (s.name.clone(), cmd, json!({ "from": s.id.0 })))
        .collect();
    froms.push((
        words::BUILT_IN_ISO.text().into(),
        cmd,
        json!({ "from": "iso" }),
    ));
    froms.push((
        words::BUILT_IN_ANSI.text().into(),
        cmd,
        json!({ "from": "ansi" }),
    ));
    froms.push((
        words::A_BORDER_ALONE.text().into(),
        cmd,
        json!({ "from": 0 }),
    ));
    let have: Vec<String> = d.sheets.iter().map(|s| s.name.clone()).collect();
    panel_shell(
        t,
        "d-add-sheet",
        words::NEW_SHEET.text().into(),
        d.name.clone(),
    )
    .child(row(
        t,
        words::PAPER.text(),
        dropdown(
            state_entity,
            t,
            e,
            "tpl-new-paper",
            cad_words::app::clauses(ch.paper.name(), &sheet_size(l[0], l[1])).to_string(),
            Paper::ALL
                .into_iter()
                .filter(|p| *p != Paper::Custom)
                .map(|p| {
                    let l = p.landscape();
                    (
                        cad_words::app::clauses(p.name(), &sheet_size(l[0], l[1])).to_string(),
                        cmd,
                        json!({ "paper": p.label() }),
                    )
                })
                .collect(),
        ),
    ))
    .child(row(
        t,
        words::ORIENTATION.text(),
        seg(
            state_entity,
            t,
            "tpl-new-orient",
            vec![
                (
                    words::LANDSCAPE.text().into(),
                    cmd,
                    json!({ "orientation": "landscape" }),
                ),
                (
                    words::PORTRAIT.text().into(),
                    cmd,
                    json!({ "orientation": "portrait" }),
                ),
            ],
            Some(usize::from(ch.orientation == Orientation::Portrait)),
        ),
    ))
    .child(row(
        t,
        words::FOR.text(),
        seg(
            state_entity,
            t,
            "tpl-new-role",
            vec![
                (
                    words::FIRST_SHEET.text().into(),
                    cmd,
                    json!({ "role": "first" }),
                ),
                (
                    words::FOLLOWING_SHEETS_2.text().into(),
                    cmd,
                    json!({ "role": "following" }),
                ),
            ],
            Some(usize::from(ch.role == SheetRole::Following)),
        ),
    ))
    .child(row(
        t,
        words::START_FROM.text(),
        dropdown(state_entity, t, e, "tpl-new-from", from_name, froms),
    ))
    .child(
        div()
            .text_size(px(11.5))
            .text_color(c(t.ui.text_muted))
            .child(match &ch.from {
                SheetFrom::Sheet(_) => words::A_COPY_ITS_TITLE_BLOCK_KEEPS.text(),
                SheetFrom::Builtin(_) if ch.role == SheetRole::Following => {
                    words::THE_BUILT_IN_BORDER_AND_ZONES.text()
                }
                SheetFrom::Builtin(_) => words::THE_BUILT_IN_BORDER_ZONES_AND.text(),
                SheetFrom::Border => words::ITS_BORDER_AND_ZONES_TO_DRAW.text(),
            }),
    )
    .child(
        div()
            .text_size(px(11.5))
            .text_color(c(if taken { t.ui.warning } else { t.ui.text_faint }))
            .child(if taken {
                words::there_is_fit_sheet_already_ok(&cad_drawing::template::fit_name(&fit))
                    .to_string()
            } else {
                words::it_has_join(&have.join(cad_words::app::REASON_SEPARATOR.text())).to_string()
            }),
    )
    .child(
        div()
            .flex()
            .justify_end()
            .gap(crate::kit::dense(6.))
            .child(secondary_button(
                state_entity,
                t,
                "tpl-new-cancel",
                cad_words::app::CANCEL.text(),
                cmd,
                json!({ "cancel": true }),
            ))
            .child(primary_button(
                state_entity,
                t,
                "tpl-new-ok",
                cad_words::app::OK.text(),
                "template.new_sheet_ok",
                json!({}),
            )),
    )
}

// ------------------------- New Sheet Template…, Save as Sheet Template…

/// New Sheet Template… and Save as Sheet Template…: a name, where it
/// goes, and what it starts from (the app's own, another template, a
/// border alone, or the drawing showing).
pub fn new_template_dialog(
    state_entity: &Entity<AppState>,
    state: &AppState,
) -> Option<impl IntoElement> {
    use crate::template_docs::{DESCRIPTION_KEY, NAME_KEY, START_PAPERS};
    let ch = state.new_template.as_ref()?;
    let t = &state.theme;
    let cmd = "template.new_dialog";
    let lib = &state.templates.library;
    let saving = ch.from_drawing.is_some();
    let copy_of = ch
        .copy_of
        .and_then(|id| state.drawings.iter().find(|d| d.id == id))
        .map(|d| d.drawing.name.clone());
    let field = |key: &'static str, placeholder: &str| {
        crate::pdm_marks::input(state_entity, state, key, placeholder, None, 1)
            .h(crate::kit::dense(28.))
            .rounded(crate::kit::radius(6.))
            .bg(c(t.ui.bg_base))
            .border_1()
            .border_color(c(t.ui.border))
    };
    let mut body = modal(
        t,
        if saving {
            words::SAVE_AS_SHEET_TEMPLATE.text()
        } else if copy_of.is_some() {
            words::SAVE_SHEET_TEMPLATE_AS.text()
        } else {
            words::NEW_SHEET_TEMPLATE.text()
        },
        640.,
    )
    .child(crate::drawing_panels::row(
        t,
        words::NAME.text(),
        field(
            NAME_KEY,
            if saving {
                words::WHAT_THE_PICKERS_LIST_IT_AS.text()
            } else {
                words::ACME.text()
            },
        ),
    ))
    .child(crate::drawing_panels::row(
        t,
        words::DESCRIPTION.text(),
        field(DESCRIPTION_KEY, words::WHAT_IT_IS_FOR.text()),
    ));
    // the organisation's only for its admins, signed in; one place is
    // said, not offered
    let can_share = state.pdm.worker.is_some() && state.pdm.org_admin();
    let org_name = state
        .pdm
        .org_name()
        .unwrap_or(words::YOUR_ORGANISATION.text())
        .to_owned();
    body = body.child(crate::drawing_panels::row(
        t,
        words::WHERE.text(),
        if can_share {
            seg(
                state_entity,
                t,
                "nt-where",
                vec![
                    (
                        words::YOUR_SHEET_TEMPLATES.text().into(),
                        cmd,
                        json!({ "org": false }),
                    ),
                    (org_name.clone(), cmd, json!({ "org": true })),
                ],
                Some(usize::from(ch.org)),
            )
            .into_any_element()
        } else {
            div()
                .child(words::YOUR_SHEET_TEMPLATES.text())
                .into_any_element()
        },
    ));
    body = body.child(
        div()
            .pl(crate::kit::dense(106.))
            .text_size(px(11.5))
            .text_color(c(t.ui.text_faint))
            .child(if ch.org && can_share {
                words::everyone_in_org_name_can_use(&org_name).to_string()
            } else {
                state.settings.templates_dir.clone()
            }),
    );
    if saving {
        let e = ch
            .from_drawing
            .and_then(|id| state.drawings.iter().find(|d| d.id == id))?;
        let d = &e.drawing;
        body = body
            .child(crate::kit::heading(t, words::FROM_THIS_DRAWING.text()))
            .child(sets(
                t,
                vec![
                    (words::SETTINGS.text(), {
                        let s = &d.settings;
                        format!(
                            "{}, {}, {}",
                            s.standard.label(),
                            match s.projection {
                                cad_drawing::standard::Projection::First =>
                                    words::FIRST_ANGLE.text(),
                                cad_drawing::standard::Projection::Third =>
                                    words::THIRD_ANGLE.text(),
                            },
                            s.units.label()
                        )
                    }),
                    (
                        words::STYLES.text(),
                        words::count_for_lines_text_and_dimensions(&d.styles.count()).to_string(),
                    ),
                    (
                        words::VARIABLES.text(),
                        if d.variables.is_empty() {
                            "none".into()
                        } else {
                            d.variables
                                .iter()
                                .map(|v| v.name.clone())
                                .collect::<Vec<_>>()
                                .join(cad_words::app::CLAUSE_SEPARATOR.text())
                        },
                    ),
                ],
            ));
        body = body.child(crate::kit::heading(t, words::ITS_SHEETS_BECOME.text()));
        for (id, role) in &ch.roles {
            let Some(s) = d.sheet(*id) else { continue };
            let fit = cad_drawing::template::Fit::of(s, *role);
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(10.))
                    .child(
                        div()
                            .w(crate::kit::dense(70.))
                            .flex_none()
                            .text_color(c(t.ui.text_strong))
                            .child(s.name.clone()),
                    )
                    .child(
                        div()
                            .w(crate::kit::dense(120.))
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(c(t.ui.text_muted))
                            .child(fit.paper_label()),
                    )
                    .child(div().flex_1().child(seg(
                        state_entity,
                        t,
                        &format!("nt-role-{}", id.0),
                        vec![
                            (
                                words::FIRST_SHEET.text().into(),
                                cmd,
                                json!({ "sheet": id.0, "role": "first" }),
                            ),
                            (
                                words::FOLLOWING_SHEETS_2.text().into(),
                                cmd,
                                json!({ "sheet": id.0, "role": "following" }),
                            ),
                        ],
                        Some(usize::from(*role == SheetRole::Following)),
                    ))),
            );
        }
        body = body
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(words::EACH_WITH_ITS_BORDER_TITLE_BLOCK.text()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(8.))
                    .child(crate::drawing_panels::toggle(
                        state_entity,
                        t,
                        "nt-keep",
                        ch.keep_values,
                        cmd,
                        json!({ "keep_values": !ch.keep_values }),
                    ))
                    .child(
                        div()
                            .text_size(px(12.))
                            .child(words::KEEP_WHAT_IS_TYPED_IN_THE.text()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(c(t.ui.text_faint))
                            .child(words::OFF_A_DRAWING_FROM_IT_STARTS.text()),
                    ),
            );
        if !ch.left.is_empty() {
            body = body.child(note_box(
                t,
                words::left_out_as_a_template_has(&ch.left.said()).to_string(),
            ));
        }
    } else if let Some(name) = &copy_of {
        body = body.child(note_box(t, words::a_copy_of_name_as_it(&name).to_string()));
    } else {
        body = body.child(crate::kit::heading(t, words::START_FROM.text()));
        let mut starts: Vec<(String, String, String)> = vec![
            (
                "iso".into(),
                words::ISO.text().into(),
                words::BUILT_IN_BORDER_ZONES_AND_TITLE.text().into(),
            ),
            (
                "ansi".into(),
                words::ANSI.text().into(),
                words::BUILT_IN_ASME_Y14_1S_SHEET.text().into(),
            ),
        ];
        for e in lib.templates.iter().filter(|e| !e.is_builtin()) {
            starts.push((
                e.key.clone(),
                e.title.clone(),
                words::place_a_copy_of_all_its(&e.source.place()).to_string(),
            ));
        }
        starts.push((
            "border".into(),
            words::A_BORDER_ALONE.text().into(),
            words::BORDER_AND_ZONES_NO_TITLE_BLOCK.text().into(),
        ));
        for (key, title, meta) in starts {
            let on = ch.start == key;
            body = body.child(
                div()
                    .id(gpui::SharedString::from(format!("nt-start-{key}")))
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(10.))
                    .px(crate::kit::dense(10.))
                    .py(crate::kit::dense(6.))
                    .rounded(crate::kit::radius(7.))
                    .when(on, |d| {
                        d.bg(c(t.ui.accent_bg))
                            .border_1()
                            .border_color(c(t.ui.accent))
                    })
                    .when(!on, |d| d.hover(|s| s.bg(c(t.ui.bg_hover))))
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(t.ui.text_strong))
                            .child(title),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.5))
                            .text_color(c(t.ui.text_muted))
                            .child(meta),
                    )
                    .on_click(command(state_entity, cmd, json!({ "start": key }))),
            );
        }
        let copying = !matches!(ch.start.as_str(), "iso" | "ansi" | "border");
        if !copying {
            body = body.child(crate::kit::heading(t, words::SHEETS_TO_START_WITH.text()));
            let mut grid = div().flex().flex_wrap().gap(crate::kit::dense(6.));
            for (paper, o) in START_PAPERS {
                let on = ch.papers.contains(&(paper, o));
                let way = if o == Orientation::Portrait {
                    "portrait"
                } else {
                    "landscape"
                };
                grid = grid.child(
                    div()
                        .w(px(190.))
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(8.))
                        .child(crate::drawing_panels::toggle(
                            state_entity,
                            t,
                            &format!("nt-paper-{}-{way}", paper.short()),
                            on,
                            cmd,
                            json!({ "paper": paper.short(), "orientation": way }),
                        ))
                        .child(div().text_size(px(12.)).child(
                            cad_words::drawing::standard::paper_way(paper.short(), way).to_string(),
                        )),
                );
            }
            body = body.child(grid).child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(8.))
                    .child(crate::drawing_panels::toggle(
                        state_entity,
                        t,
                        "nt-following",
                        ch.following,
                        cmd,
                        json!({ "following": !ch.following }),
                    ))
                    .child(
                        div()
                            .text_size(px(12.))
                            .child(words::FOLLOWING_SHEETS_TOO.text()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(c(t.ui.text_faint))
                            .child(words::A_SECOND_SHEET_PER_PAPER_WITH.text()),
                    ),
            );
        }
        let n = if copying {
            lib.template(&ch.start).map(|e| e.sheets.len()).unwrap_or(0)
        } else {
            ch.papers.len() * if ch.following { 2 } else { 1 }
        };
        body = body.child(note_box(t, words::opens_in_a_new_tab_with(n).to_string()));
    }
    let why = state.new_template_waits();
    body = body.child(
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .child(div().flex_1())
            .child(waits_said(t, &why))
            .child(secondary_button(
                state_entity,
                t,
                "nt-cancel",
                cad_words::app::CANCEL.text(),
                cmd,
                json!({ "cancel": true }),
            ))
            .child(crate::drawing_panels::primary_button_waits(
                state_entity,
                t,
                "nt-create",
                if saving || copy_of.is_some() {
                    words::SAVE_AND_OPEN.text()
                } else {
                    words::CREATE_TEMPLATE.text()
                },
                "template.create",
                json!({}),
                why.clone(),
            )),
    );
    Some(backdrop(t, body))
}
