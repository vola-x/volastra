//! The transfers' views: Imbrex's mark in the status bar for every
//! transfer, its rim how far, its eight coffers the requests moving; the
//! Transfers popover, a mosaic per transfer; and how far each open's
//! download is on its tab. What is shown is worked out in `pdm_transfers`.

use crate::app_state::AppState;
use crate::kit::{c, command, ic};
use crate::pdm_link::{Direction, Transfer};
use crate::pdm_transfers::{self as tr, Tile};
use cad_theme::{Rgba, Theme};
use cad_words::ui::pdm_transfer_views as words;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    PathBuilder, StatefulInteractiveElement, Styled, canvas, div, point, px,
};
use pdm_protocol::ItemId;
use serde_json::json;
use std::time::Instant;

/// Imbrex's mark, alive: the rim how far all of them are, the eight
/// coffers the requests moving now, the open sky lit once all is here.
fn oculus(t: &Theme, size: f32, fraction: f32, lit: usize, sky: Rgba) -> impl IntoElement {
    let (faint, strong, live) = (t.ui.text_faint, t.ui.text_strong, t.ui.info);
    div().size(px(size)).flex_none().child(
        canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let s = size / 16.;
                let (cx, cy) = (
                    f32::from(b.origin.x) + 8. * s,
                    f32::from(b.origin.y) + 8. * s,
                );
                // an arc from the top, clockwise, as a line of short steps
                let arc = |r: f32,
                           from: f32,
                           to: f32,
                           width: f32,
                           col: Rgba,
                           window: &mut gpui::Window| {
                    if to <= from {
                        return;
                    }
                    let steps = ((to - from) * 24.).ceil().max(2.) as usize;
                    let mut pb = PathBuilder::stroke(px(width * s));
                    for k in 0..=steps {
                        let a = from + (to - from) * k as f32 / steps as f32;
                        let ang = a * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                        let p = point(px(cx + r * s * ang.cos()), px(cy + r * s * ang.sin()));
                        if k == 0 {
                            pb.move_to(p);
                        } else {
                            pb.line_to(p);
                        }
                    }
                    if let Ok(p) = pb.build() {
                        window.paint_path(p, c(col));
                    }
                };
                arc(6.3, 0., 1., 1.1, faint, window);
                arc(6.3, 0., fraction.clamp(0., 1.), 1.4, strong, window);
                for k in 0..8 {
                    let from = k as f32 / 8. + 0.02;
                    let col = if k < lit { live } else { faint };
                    arc(3.7, from, from + 0.085, 1.5, col, window);
                }
                let mut dot = PathBuilder::fill();
                let pts: Vec<_> = (0..16)
                    .map(|k| {
                        let ang = k as f32 / 16. * std::f32::consts::TAU;
                        point(px(cx + 1.4 * s * ang.cos()), px(cy + 1.4 * s * ang.sin()))
                    })
                    .collect();
                dot.add_polygon(&pts, true);
                if let Ok(p) = dot.build() {
                    window.paint_path(p, c(sky));
                }
            },
        )
        .size_full(),
    )
}

/// What a transfer is called where it shows: an open's item, a commit's.
fn title_of(state: &AppState, t: &Transfer) -> String {
    let opening = &state.pdm.docs.opening;
    let item = match t.direction {
        Direction::Down => t
            .files
            .iter()
            .find(|f| opening.contains(&f.item))
            .or(t.files.first())
            .map(|f| f.item),
        Direction::Up => t.files.first().map(|f| f.item),
    };
    item.and_then(|i| state.pdm.summary(i).map(|s| s.title.clone()))
        .or_else(|| t.files.first().map(|f| f.title.clone()))
        .unwrap_or_else(|| words::FILES.text().into())
}

fn sky_of(t: &Theme, ts: &[&Transfer]) -> Rgba {
    if ts.iter().any(|x| x.failed.is_some()) {
        t.ui.error
    } else if !tr::moving(ts) {
        t.ui.success
    } else {
        t.ui.text_muted
    }
}

/// The status bar's item while anything moves or has just finished: the
/// mark and a few words; a click opens the popover. None at rest.
pub fn status_item(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let now = Instant::now();
    let ts = tr::shown(&state.pdm.transfers, now);
    let t = &state.theme;
    if ts.is_empty() {
        // an Add's items opening or saving between uploads: the mark stays,
        // a click showing what is queued
        let n = state.pdm_tree_queued();
        if n == 0 {
            return None;
        }
        let open = state.pdm_transfers_visible();
        return Some(
            div()
                .id("pdm-transfers")
                .h(px(22.))
                .px(px(7.))
                .mx(px(-7.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(crate::kit::radius(5.))
                .when_open(open, t)
                .cursor_pointer()
                .child(oculus(t, 18., 0., 0, t.ui.text_muted))
                .child(
                    div()
                        .text_color(c(t.ui.text))
                        .child(words::n_to_go(n).to_string()),
                )
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(command(state_entity, "pdm.transfers", json!({})))
                .into_any_element(),
        );
    }
    // how far and how long: the ones still moving, so one done leaves the
    // other's own figures
    let live: Vec<&Transfer> = ts
        .iter()
        .filter(|x| x.finished.is_none())
        .copied()
        .collect();
    let basis = if live.is_empty() { &ts } else { &live };
    let frac = tr::percent_of(basis) as f32 / 100.;
    let lit = tr::requests_of(&ts);
    let small = |text: String, col: Rgba| div().text_color(c(col)).child(text);
    let dot = || div().text_color(c(t.ui.text_faint)).child("·");
    let up = ts.iter().all(|x| x.direction == Direction::Up);
    let mut words = div().flex().items_center().gap(px(5.)).child(ic(
        if up { "upload" } else { "download" },
        11.,
        t.ui.text_muted,
    ));
    let failed = ts.iter().filter(|x| x.failed.is_some()).count();
    if failed > 0 {
        words = words.child(small(
            words::failed_transfers_stopped(&failed).to_string(),
            t.ui.error,
        ));
    } else if !tr::moving(&ts) {
        let what = if ts.len() == 1 {
            let name = title_of(state, ts[0]);
            if up {
                words::name_sent(&name).to_string()
            } else {
                words::name_is_here(&name).to_string()
            }
        } else {
            words::ALL_HERE.text().into()
        };
        words = words.child(small(what, t.ui.text));
    } else {
        let running = ts.iter().filter(|x| x.finished.is_none()).count();
        if running > 1 {
            words = words
                .child(small(
                    words::running_transfers(&running).to_string(),
                    t.ui.text_muted,
                ))
                .child(dot());
        }
        words = words.child(small(format!("{}%", tr::percent_of(basis)), t.ui.text));
        if let Some(l) = tr::left_of(basis) {
            words = words.child(dot()).child(small(
                words::l_left(&(tr::wait_words(l))).to_string(),
                t.ui.text_muted,
            ));
        }
    }
    let open = state.pdm_transfers_visible();
    Some(
        div()
            .id("pdm-transfers")
            .h(px(22.))
            .px(px(7.))
            .mx(px(-7.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(crate::kit::radius(5.))
            .when_open(open, t)
            .cursor_pointer()
            .child(oculus(t, 18., frac, lit, sky_of(t, &ts)))
            .child(words)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(command(state_entity, "pdm.transfers", json!({})))
            .into_any_element(),
    )
}

trait WhenOpen {
    fn when_open(self, open: bool, t: &Theme) -> Self;
}

impl WhenOpen for gpui::Stateful<Div> {
    fn when_open(self, open: bool, t: &Theme) -> Self {
        if open {
            self.bg(c(t.ui.bg_selected))
        } else {
            self.hover(|s| s.bg(c(t.ui.bg_hover)))
        }
    }
}

/// A tile, `w` by `h`: dark before it starts, light while it moves with
/// the share moved in colour from its left, all colour once moved.
fn tile_box(t: &Theme, tile: Tile, w: f32, h: f32) -> Div {
    let base = div().w(px(w)).h(px(h)).rounded(px(1.)).overflow_hidden();
    match tile {
        Tile::Here => base.bg(c(t.ui.info)),
        Tile::Waiting => base.bg(c(t.ui.bg_selected)),
        Tile::Bad => base.bg(c(t.ui.error)),
        Tile::Coming(share) => base.bg(c(t.ui.text_muted)).child(
            div()
                .h_full()
                .w(px(w * share.clamp(0., 1.)))
                .bg(c(t.ui.info)),
        ),
    }
}

/// The mosaic, laid column by column, its columns spread across the
/// card's width: a tile snaps to whole device pixels, so tiles of a
/// fixed size alone fall short of the edge the lines under it reach.
fn mosaic(t: &Theme, tiles: &[Tile], rows: usize, tile: f32, gap: f32) -> Div {
    let mut out = div().w_full().flex().justify_between().gap(px(gap));
    for col in tiles.chunks(rows) {
        let mut column = div().flex().flex_col().gap(px(gap));
        for &k in col {
            column = column.child(tile_box(t, k, tile, tile));
        }
        out = out.child(column);
    }
    out
}

/// The Transfers popover over the status bar: each transfer, its mosaic,
/// what is here and how long. The mosaic shows each piece moving; a line a
/// piece under it said the same again.
pub fn popover(
    state_entity: &Entity<AppState>,
    state: &AppState,
    in_view: bool,
) -> Option<AnyElement> {
    // opened on its own, only on its own document's tab
    if !state.pdm_transfers_visible() {
        return None;
    }
    let now = Instant::now();
    let ts = tr::shown(&state.pdm.transfers, now);
    let t = &state.theme;
    let rate: f64 = ts
        .iter()
        .filter(|x| x.finished.is_none())
        .filter_map(|x| x.rate)
        .sum();
    let mut card = div()
        .id("pdm-transfers-popover")
        .w(px(400.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(14.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 8., 24.))
        .text_size(px(12.5))
        .text_color(c(t.ui.text))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(oculus(
                    t,
                    15.,
                    tr::percent_of(&ts) as f32 / 100.,
                    tr::requests_of(&ts),
                    sky_of(t, &ts),
                ))
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(words::TRANSFERS.text()),
                )
                .children((rate > 0.).then(|| {
                    crate::pdm_marks::mono(
                        t,
                        format!("{}/s", tr::bytes_words(rate as u64)),
                        11.5,
                        t.ui.text_muted,
                    )
                })),
        );
    let queue = queued(state_entity, state);
    // opened on its own and all gone: it goes too
    if state.pdm.transfers_by_itself && ts.is_empty() && queue.is_none() {
        return None;
    }
    if ts.is_empty() && queue.is_none() {
        card = card.child(
            div()
                .text_color(c(t.ui.text_muted))
                .child(words::NO_TRANSFERS.text()),
        );
    }
    // the transfers scroll past a height: an Add's items going four at a
    // time with those just done stood taller than the view
    let mut list = div()
        .id("pdm-transfers-list")
        .flex()
        .flex_col()
        .gap(px(12.))
        .max_h(px(560.))
        .overflow_y_scroll();
    let (here, all) = state.pdm_files_transferred();
    for (n, x) in ts.iter().enumerate() {
        let mut block = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .when_first(n > 0, t)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(ic(
                        if x.direction == Direction::Up {
                            "upload"
                        } else {
                            "download"
                        },
                        13.,
                        t.ui.text_muted,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(t.ui.text_strong))
                            .child(title_of(state, x)),
                    )
                    .child(
                        div()
                            .text_color(c(t.ui.text))
                            .child(format!("{}%", tr::percent(x))),
                    ),
            )
            .child(mosaic(
                t,
                &tr::mosaic(x, tr::ROWS * tr::COLS),
                tr::ROWS,
                5.75,
                2.,
            ));
        let line = if let Some(why) = &x.failed {
            // an open's: tried again from its item
            let again = (x.direction == Direction::Down)
                .then(|| x.files.first().map(|f| f.item))
                .flatten();
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(c(t.ui.error))
                        .child(words::stopped_why(&why).to_string()),
                )
                .child(crate::pdm_marks::btn(
                    state_entity,
                    t,
                    format!("pdm-transfer-dismiss-{}", x.id),
                    words::DISMISS.text(),
                    None,
                    crate::pdm_marks::Btn::Quiet,
                    "pdm.transfers",
                    json!({ "dismiss": x.id }),
                ))
                .children(again.map(|_| {
                    crate::pdm_marks::btn(
                        state_entity,
                        t,
                        format!("pdm-transfer-again-{}", x.id),
                        words::TRY_AGAIN.text(),
                        None,
                        crate::pdm_marks::Btn::Outline,
                        "pdm.transfers",
                        json!({ "again": x.id }),
                    )
                }))
        } else if x.finished.is_some() {
            let files = words::all_all_files(&x.files.len()).to_string();
            div()
                .text_color(c(t.ui.text_muted))
                .child(if x.direction == Direction::Up {
                    words::files_sent_and_checked(&files).to_string()
                } else {
                    words::files_here_and_checked(&files).to_string()
                })
        } else {
            let (done, total) = (tr::bytes_words(x.done), tr::bytes_words(x.total));
            let mut words = if x.files.len() == all {
                // the only one: the last line says how many files
                words::done_of_total(&done, &total).to_string()
            } else {
                let (here, all) = tr::files_here(x);
                // the message's choice
                let way = match x.direction {
                    Direction::Up => "sent",
                    Direction::Down => "here",
                };
                words::done_of_total_here_of_all(&all, &done, &here, way, &total).to_string()
            };
            if let Some(l) = x.left {
                words.push_str(&words::l_left_2(&(tr::wait_words(l))).to_string());
            }
            div().text_color(c(t.ui.text_muted)).child(words)
        };
        block = block.child(line.text_size(px(11.5)));
        list = list.child(block);
    }
    if let Some(q) = queue {
        list = list.child(q.when_first(!ts.is_empty(), t));
    }
    if !ts.is_empty() || state.pdm_tree_queued() > 0 {
        card = card.child(list);
    }
    // how many files of all of them, once, under the list whatever it is
    // scrolled to
    if all > 0 && !ts.is_empty() {
        card = card.child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(words::here_of_all_transferred(all, here).to_string())
                .when_first(true, t),
        );
    }
    Some(over_status_bar(card, in_view))
}

/// What an Add or a Commit of an assembly still has to send, below what is
/// moving (parts waiting behind a big upload were shown nowhere): each item
/// not uploading yet, in the order they go, with what it is doing, and the
/// Add's own dialog a click away. None while no tree goes.
fn queued(state_entity: &Entity<AppState>, state: &AppState) -> Option<Div> {
    use crate::pdm_tree::{State, title_key};
    let tree = state.pdm.tree.as_ref().filter(|t| t.running)?;
    let t = &state.theme;
    let mut rows = div().flex().flex_col().gap(px(6.));
    let mut n = 0;
    for i in tree.order() {
        let it = &tree.items[i];
        if !tree.goes_now(i) {
            continue;
        }
        let (said, color): (String, _) = match &it.state {
            State::Added => continue,
            State::Pending => (words::WAITING.text().to_owned(), t.ui.text_faint),
            State::Refused(_) => (
                if tree.commit {
                    words::NOT_COMMITTED.text().to_owned()
                } else {
                    words::NOT_ADDED_TO_IMBREX.text().to_owned()
                },
                t.ui.error,
            ),
            State::Waits => (
                words::WAITS_FOR_A_PART_NOT_ADDED.text().to_owned(),
                t.ui.text_faint,
            ),
            State::Opening(_) | State::Adding => match state.pdm_tree_doing(i) {
                // moving: listed above with its pieces
                Some(crate::pdm_tree::Doing::Uploading(_)) => continue,
                Some(d) => (
                    crate::pdm_tree_view::doing_words(d, tree.commit).to_string(),
                    t.ui.text_muted,
                ),
                None => continue,
            },
        };
        n += 1;
        rows = rows.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .child(div().size(px(6.)).rounded_full().bg(c(color)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(state.pdm.view.text(&title_key(i)).trim().to_owned()),
                )
                .child(div().text_size(px(11.5)).text_color(c(color)).child(said)),
        );
    }
    if n == 0 {
        return None;
    }
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(t.ui.text_strong))
                            .child(words::n_more_to_go(n).to_string()),
                    )
                    .child(crate::pdm_marks::btn(
                        state_entity,
                        t,
                        "pdm-transfers-tree",
                        words::SHOW_ALL.text(),
                        None,
                        crate::pdm_marks::Btn::Quiet,
                        "pdm.commit",
                        json!({ "doc": tree.top.0 }),
                    )),
            )
            .child(rows),
    )
}

/// A popover opened from the status bar, standing 16 px off a bottom
/// right corner as every panel floating in the view does
/// (feature_overlay's keys_card). `in_view`: drawn inside the view's own
/// box (the shell's `docked`), so the corner is the view's whatever is
/// docked beside it; else (the start page, an extension's tab, which have
/// no view) the window's, above the status bar and inside the page's
/// gutter.
pub(crate) fn over_status_bar(card: impl IntoElement, in_view: bool) -> AnyElement {
    let (bottom, right) = if in_view {
        (px(16.), px(16.))
    } else {
        (
            crate::kit::dense(30.) + px(16.),
            crate::kit::gap(6.) + px(16.),
        )
    };
    gpui::deferred(div().absolute().bottom(bottom).right(right).child(card))
        .priority(4)
        .into_any_element()
}

trait WhenFirst {
    fn when_first(self, rule: bool, t: &Theme) -> Self;
}

impl WhenFirst for Div {
    fn when_first(self, rule: bool, t: &Theme) -> Self {
        if rule {
            self.pt(px(12.)).border_t_1().border_color(c(t.ui.border))
        } else {
            self
        }
    }
}

/// How far an open's download is, on its tab beside its name: the
/// percentage and how long, or what it waits for.
pub fn fetch_mark(state: &AppState, tab: crate::windows::TabKey) -> AnyElement {
    let t = &state.theme;
    let (said, done) = match state.pdm_fetch_transfer(tab) {
        None => (words::ASKING.text().to_owned(), false),
        Some(x) if x.finished.is_some() => (words::OPENING_2.text().to_owned(), true),
        Some(x) => {
            let mut s = format!("{}%", tr::percent(x));
            if let Some(l) = x.left {
                s.push_str(&format!(" · {}", tr::wait_words(l)));
            }
            (s, false)
        }
    };
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .children(done.then(|| ic("check", 11., t.ui.success)))
        .child(said)
        .into_any_element()
}

/// The line along the foot of an open's tab, as long as its download is
/// far.
pub fn fetch_line(state: &AppState, tab: crate::windows::TabKey) -> Div {
    let share = state.pdm_fetch_transfer(tab).map_or(0., tr::fraction);
    div()
        .absolute()
        .left_0()
        .bottom_0()
        .h(px(2.))
        .w(gpui::relative(share))
        .bg(c(state.theme.ui.info))
}

/// A commit's progress on its document's tab, while its files go up.
pub fn sending_words(state: &AppState, item: ItemId) -> Option<String> {
    let ts = tr::shown(&state.pdm.transfers, Instant::now());
    let x = tr::sending(&ts, item)?;
    if x.finished.is_some() {
        return None;
    }
    Some(format!("↑ {}%", tr::percent(x)))
}
