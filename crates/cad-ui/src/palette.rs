//! The command palette (⌘K or the search pill): every command the moment
//! allows, fuzzy-searched by title, id and keywords (`cad_commands::search`),
//! the current mode's first, each with its key. Typing filters, Up and Down
//! or Tab move, Enter or a right-click runs, Esc closes. Under the PDM, items
//! whose title or part number match are listed under the commands, always in
//! sight (the commands first): Enter opens one, ⌥↵ opens its page to pick a
//! version, ⌘↵ its page. The state is here (GPUI-free, tested); the overlay
//! below draws it.

use crate::app_state::AppState;
use crate::kit::{c, float_shadow, ic, key_hint};
use cad_brand::pdm;
use cad_commands::{Category, PaletteMatch};
use cad_words::ui::palette as words;
use gpui::{
    Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};

/// The open palette.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Palette {
    /// What is typed: a field as every other, its caret, selection,
    /// ⌘A, ⌘Z, cut, copy and paste its own.
    pub query: crate::text_field::TextField,
    pub selected: usize,
    /// Where the pointer rested as the list last changed under it: a hand
    /// resting on the mouse while the other types lights no row. Moved
    /// [`POINTS`] from there, it points (`pointing`).
    pub rest: Option<(f32, f32)>,
    pub pointing: bool,
    /// The right button went down over the palette, so its release is a
    /// click here.
    pub right_down: bool,
}

/// How far the pointer moves, in pixels, before it lights the row under it.
const POINTS: f32 = 6.;

/// Rows shown at most.
pub const ROWS: usize = 10;
/// The PDM items listed at most.
pub const ITEMS: usize = 5;

/// One row of the palette: a PDM item, its page, or a command.
pub enum Row<'a> {
    /// An item, and the bytes of its title the query matched.
    Item(
        &'a pdm_protocol::ItemSummary,
        Option<std::ops::Range<usize>>,
    ),
    /// "Open <item>'s Item Page", for the first item.
    ItemPage(&'a pdm_protocol::ItemSummary),
    Command(PaletteMatch<'a>),
}

/// The PDM's items whose title or part number has the query in it,
/// titles that start with it first.
pub fn item_matches<'a>(
    state: &'a AppState,
    query: &str,
) -> Vec<(
    &'a pdm_protocol::ItemSummary,
    Option<std::ops::Range<usize>>,
)> {
    let q = query.trim().to_lowercase();
    if q.is_empty() || !state.pdm.on() {
        return vec![];
    }
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<(
        u8,
        &pdm_protocol::ItemSummary,
        Option<std::ops::Range<usize>>,
    )> = Vec::new();
    for s in state.pdm.lists.known() {
        if !seen.insert(s.id) {
            continue;
        }
        let title = s.title.to_lowercase();
        // byte offsets agree while lowercasing keeps lengths (ASCII titles)
        let same_len = title.len() == s.title.len();
        if let Some(i) = title.find(&q) {
            let range = same_len.then(|| i..i + q.len());
            out.push((if i == 0 { 0 } else { 1 }, s, range));
        } else if s
            .part_number
            .as_deref()
            .is_some_and(|n| n.to_lowercase().contains(&q))
            // or one of its configurations, by its part number or its name: listed as that configuration of it
            || s.configuration_found(&q).is_some()
        {
            out.push((2, s, None));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.title.cmp(&b.1.title)));
    out.into_iter()
        .take(ITEMS)
        .map(|(_, s, r)| (s, r))
        .collect()
}

/// Everything the palette lists for its query, in order: the commands,
/// then the PDM's items that match and the first one's page (commands
/// at the top, the files under them).
pub fn rows<'a>(state: &'a AppState, query: &str) -> Vec<Row<'a>> {
    let items = item_matches(state, query);
    let mut out: Vec<Row> = matches(state, query)
        .into_iter()
        .map(Row::Command)
        .collect();
    let first = items.first().map(|(s, _)| *s);
    out.extend(items.into_iter().map(|(s, r)| Row::Item(s, r)));
    out.extend(first.map(Row::ItemPage));
    out
}

/// The rows in sight, by their place in [`rows`], of `len` rows of which
/// the first `commands` are commands, `selected` lit: the items and their
/// page always, under the commands, which scroll in the rows left above
/// them to keep the selection in sight. However many commands match, the
/// items found show.
pub fn shown(len: usize, commands: usize, selected: usize) -> Vec<usize> {
    let commands = commands.min(len);
    let slots = ROWS.saturating_sub(len - commands).max(1);
    let start = if selected < commands {
        selected.saturating_sub(slots - 1)
    } else {
        // in the items, the commands as they were left, at their end
        commands.saturating_sub(slots)
    };
    (start..commands.min(start + slots))
        .chain(commands..len)
        .collect()
}

/// The app's tools: every command on a command bar, and what a category
/// of tools holds beside them. The palette lists them before what looks
/// after the app (Show Log, New Material).
fn is_tool(spec: &cad_commands::CommandSpec) -> bool {
    matches!(
        spec.category,
        Category::Sketch
            | Category::Constraint
            | Category::Assembly
            | Category::Annotate
            | Category::Drawing
    ) || on_bar(spec.id.0)
}

/// Whether a command is on any of the command bar's tabs as the app lays
/// them out.
fn on_bar(id: &str) -> bool {
    static BAR: std::sync::OnceLock<std::collections::HashSet<&'static str>> =
        std::sync::OnceLock::new();
    use crate::bar_layout::{BarTab, Entry, default_layout};
    BAR.get_or_init(|| {
        BarTab::ALL
            .into_iter()
            .flat_map(default_layout)
            .filter_map(|e| match e {
                Entry::Button { command, .. } => Some(command),
                _ => None,
            })
            .collect()
    })
    .contains(id)
}

/// How near the hand each command's key is where keys go now: 0 a key
/// alone, 1 with Shift, 2 with Option. What has a key is what is used most,
/// so the palette ranks by it.
fn key_tiers(state: &AppState) -> std::collections::HashMap<&str, u8> {
    let mut out = std::collections::HashMap::new();
    for (chord, id) in state.keymap.bound(Some(state.key_context())) {
        let Ok(k) = cad_commands::keymap::Chord::parse(chord) else {
            continue;
        };
        let letter = k.key.len() == 1 && !k.key.starts_with(|c: char| c.is_ascii_digit());
        if k.cmd || k.ctrl || !(letter || k.key == "tab") {
            continue;
        }
        let tier = if k.alt { 2 } else { u8::from(k.shift) };
        let had = out.entry(id).or_insert(tier);
        *had = tier.min(*had);
    }
    out
}

/// What the palette lists for its query: how well the words match first,
/// then the commands with a key here, the tools and the rest
/// ([`key_tiers`], [`is_tool`]). With nothing typed, the last tool run
/// that applies here, then the mode's own commands.
pub fn matches<'a>(state: &'a AppState, query: &str) -> Vec<PaletteMatch<'a>> {
    let ctx = state.command_context();
    let mut out = cad_commands::search(&state.commands, &ctx, query);
    // a tool the engine does not build is left out
    // and what would change a version that cannot be changed here
    let ro = state.read_only();
    out.retain(|m| {
        let id = &m.spec.id.0;
        state.engine_builds(id) && state.fits_tab(id) && ro.refuses(id).is_none()
    });
    if query.trim().is_empty() {
        let assembly = ctx.assembly_active;
        let rank = |c: Category| match (ctx.drawing_active, ctx.sketch_active, c) {
            (true, _, Category::Drawing | Category::Annotate) => 0,
            (false, false, Category::Assembly) if assembly => 0,
            // an extension's tab: its own commands first
            (_, _, Category::Extension) if ctx.extension_active => 0,
            (false, true, Category::Sketch | Category::Constraint) => 0,
            (false, false, Category::Feature) => 0,
            (_, _, Category::Debug) => 3,
            (_, _, Category::File | Category::Edit | Category::View) => 1,
            _ => 2,
        };
        let last = state.last_run;
        out.sort_by_key(|m| {
            let id = m.spec.id.0;
            (Some(id) != last, rank(m.spec.category), !on_bar(id))
        });
    } else {
        let tiers = key_tiers(state);
        // stable: the search's own order within each
        out.sort_by_key(|m| {
            let tier = tiers
                .get(m.spec.id.0)
                .copied()
                .unwrap_or(if is_tool(m.spec) { 3 } else { 4 });
            (m.class, tier)
        });
    }
    out
}

impl AppState {
    pub fn toggle_palette(&mut self) {
        self.palette = match self.palette {
            Some(_) => None,
            None => Some(Palette::default()),
        };
    }

    /// Keeps `id` as the last tool run, for the palette's first row: F and
    /// a right-click run it again.
    /// What ends a tool or sets one of its options is none.
    pub(crate) fn note_last_run(&mut self, id: &'static str) {
        use crate::app_state::{SketchTool, starts_something};
        let Some(spec) = self.commands.get(id) else {
            return;
        };
        let looks_after = matches!(
            spec.category,
            Category::Internal | Category::Debug | Category::File | Category::Edit
        );
        let tool = starts_something(id)
            || SketchTool::from_command(id).is_some()
            || SketchTool::from_construction(id).is_some()
            || cad_sketch::relations::Relation::from_command(id).is_some()
            || (on_bar(id) && spec.category != Category::View);
        if tool && !looks_after && id != "tool.repeat" {
            self.last_run = Some(id);
        }
    }

    /// The palette's lit row runs: Enter, or a right-click anywhere over
    /// the palette. `page`: an item opens its page (⌘↵, ⌥↵).
    pub(crate) fn palette_run(&mut self, page: bool) {
        let Some(p) = self.palette.take() else { return };
        let query = p.query.text;
        let run: Option<(&'static str, serde_json::Value)> = match rows(self, &query)
            .into_iter()
            .nth(p.selected)
        {
            Some(Row::Item(s, _)) if page => {
                Some(("pdm.open_item", serde_json::json!({ "item": s.id })))
            }
            // found by a configuration: opened showing it
            Some(Row::Item(s, _)) => Some((
                "pdm.open_version",
                match s.configuration_found(&query.to_lowercase()) {
                    Some(c) => serde_json::json!({ "item": s.id, "configuration": c.id }),
                    None => serde_json::json!({ "item": s.id }),
                },
            )),
            Some(Row::ItemPage(s)) => Some(("pdm.open_item", serde_json::json!({ "item": s.id }))),
            Some(Row::Command(m)) => Some((m.spec.id.0, serde_json::Value::Null)),
            None => None,
        };
        if let Some((id, args)) = run {
            self.run(id, args);
        }
    }

    /// The pointer moved to (x, y) over row `i`: lit once the hand means
    /// it ([`POINTS`]). Whether the lit row changed.
    fn palette_point(&mut self, i: usize, x: f32, y: f32) -> bool {
        let Some(p) = &mut self.palette else {
            return false;
        };
        if !p.pointing {
            let (rx, ry) = *p.rest.get_or_insert((x, y));
            p.pointing = (x - rx).hypot(y - ry) >= POINTS;
        }
        let changed = p.pointing && p.selected != i;
        if changed {
            p.selected = i;
        }
        changed
    }

    /// A key while the palette is open. Returns whether it took it: it
    /// takes every key, ⌘ ones by the overlays' rule
    /// (`AppState::overlay_cmd_key`).
    pub fn palette_key(&mut self, key: &str, ch: Option<char>, cmd: bool) -> bool {
        let chord = if cmd {
            format!("cmd-{key}")
        } else {
            key.to_owned()
        };
        self.palette_key_chord(key, ch, &chord)
    }

    /// [`Self::palette_key`] with the whole chord: Shift extends the
    /// query's selection, ⌥↵ on an item opens its page to pick a version.
    pub fn palette_key_chord(&mut self, key: &str, ch: Option<char>, chord: &str) -> bool {
        let m = crate::text_field::KeyMods::from_chord(chord);
        let (cmd, alt) = (m.cmd, m.alt);
        let Some(p) = &self.palette else { return false };
        // every row, the items under however many commands
        let count = rows(self, &p.query.text).len();
        let Some(p) = &mut self.palette else {
            return false;
        };
        match key {
            "escape" => self.palette = None,
            // Tab goes down and ⇧Tab up, for the hand on the letters
            "up" | "down" | "tab" => {
                p.selected = if key == "up" || (key == "tab" && m.shift) {
                    p.selected.saturating_sub(1)
                } else {
                    (p.selected + 1).min(count.saturating_sub(1))
                };
                p.pointing = false;
                p.rest = None;
            }
            "enter" => self.palette_run(cmd || alt),
            _ => {
                let before = p.query.text.clone();
                let used = p.query.key(key, ch, m);
                if p.query.text != before {
                    p.selected = 0;
                    p.pointing = false;
                    p.rest = None;
                }
                if !used && cmd {
                    return self.overlay_cmd_key(chord, &["window.palette"], |s| s.palette = None);
                }
            }
        }
        true
    }
}

/// The palette's overlay, under the title bar's search pill.
pub fn render(state_entity: &Entity<AppState>, state: &AppState) -> Option<impl IntoElement> {
    let p = state.palette.as_ref()?;
    let t = &state.theme;
    let all = rows(state, &p.query.text);
    let n_items = all.iter().filter(|r| matches!(r, Row::Item(..))).count();
    let n_commands = all.iter().filter(|r| matches!(r, Row::Command(_))).count();
    let selected = p.selected.min(all.len().saturating_sub(1));
    let context = state.key_context();
    let mut list = div().flex().flex_col().p(crate::kit::dense(4.));
    // a group's name in sentence case as written
    let section = |title: &str, hint: Option<&str>| {
        crate::kit::heading(t, title.to_owned())
            .h(crate::kit::dense(26.))
            .px(crate::kit::dense(10.))
            .flex()
            .items_center()
            .justify_between()
            .children(hint.map(|h| {
                div()
                    .font_weight(FontWeight::NORMAL)
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_faint))
                    .child(h.to_owned())
            }))
    };
    let mut said_items = false;
    let mut said_commands = false;
    // the selection kept in sight, the items always (`shown`)
    let found: Vec<(usize, &Row)> = shown(all.len(), n_commands, selected)
        .into_iter()
        .map(|i| (i, &all[i]))
        .collect();
    for (i, row) in found {
        let on = i == selected;
        let st = state_entity.clone();
        let hover = state_entity.clone();
        let hovered = move |ev: &gpui::MouseMoveEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
            let (x, y) = (f32::from(ev.position.x), f32::from(ev.position.y));
            hover.update(cx, |s, cx| {
                if s.palette_point(i, x, y) {
                    cx.notify();
                }
            })
        };
        let bg = c(if on {
            t.ui.accent_bg
        } else {
            cad_theme::Rgba::default()
        });
        let m = match row {
            Row::Item(s, range) => {
                if !said_items {
                    said_items = true;
                    list = list.child(section(
                        words::ITEMS_IN_IMBREX.text(),
                        Some(words::OPENS_A_VERSION_THE_ITEM.text()),
                    ));
                }
                let highlights: Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> = range
                    .clone()
                    .map(|r| {
                        vec![(
                            r,
                            gpui::HighlightStyle {
                                color: Some(c(t.ui.accent)),
                                font_weight: Some(FontWeight::SEMIBOLD),
                                ..Default::default()
                            },
                        )]
                    })
                    .unwrap_or_default();
                let project = state.pdm.project_name(s.project);
                // found by one of its configurations: "Angle Bracket › 80 mm",
                // that configuration's part number under it
                let found = s.configuration_found(&p.query.text.to_lowercase());
                let shown_title = match found {
                    Some(c) => format!("{} › {}", s.title, c.name),
                    None => s.title.clone(),
                };
                let shown_number = found
                    .and_then(|c| c.part_number.clone())
                    .or_else(|| s.part_number.clone());
                let item_state = crate::pdm_tab::row_state(state, s);
                let me = state.pdm.me_id();
                let id = s.id;
                list = list.child(
                    div()
                        .id(("palette-item", i))
                        .h(crate::kit::dense(42.))
                        .px(crate::kit::dense(8.))
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(10.))
                        .rounded(crate::kit::radius(6.))
                        .bg(bg)
                        .child(crate::pdm_marks::item_thumb(state, s, 30.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(c(t.ui.text_strong))
                                        .truncate()
                                        .child(
                                            gpui::StyledText::new(shown_title)
                                                .with_highlights(highlights),
                                        ),
                                )
                                .child(crate::pdm_marks::mono(
                                    t,
                                    match &shown_number {
                                        Some(n) => {
                                            cad_words::app::clauses(&n, &project).to_string()
                                        }
                                        None => project,
                                    },
                                    10.5,
                                    t.ui.text_faint,
                                )),
                        )
                        .children(
                            s.revision
                                .as_ref()
                                .map(|r| crate::pdm_marks::revision(t, r, 11.5, false)),
                        )
                        .child(crate::pdm_marks::state_mark(t, item_state, 11.5))
                        .children(s.locks.first().map(|l| {
                            crate::pdm_marks::lock_mark(
                                t,
                                Some(l.user.id) == me,
                                &l.user.name,
                                11.5,
                            )
                        }))
                        .on_mouse_move(hovered)
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                s.palette = None;
                                s.run("pdm.open_version", serde_json::json!({ "item": id }));
                                cx.notify();
                            })
                        }),
                );
                continue;
            }
            Row::ItemPage(s) => {
                if !said_commands {
                    said_commands = true;
                    list = list.child(section(words::COMMANDS.text(), None));
                }
                let id = s.id;
                list = list.child(
                    div()
                        .id(("palette-page", i))
                        .h(crate::kit::dense(32.))
                        .px(crate::kit::dense(10.))
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(10.))
                        .rounded(crate::kit::radius(6.))
                        .bg(bg)
                        .text_size(px(13.))
                        // an item's title is anyone's: it ends in … in its row
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(c(t.ui.text_strong))
                                .child(words::open_title_s_item_page(&s.title).to_string()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(c(t.ui.text_faint))
                                .child(pdm!()),
                        )
                        .on_mouse_move(hovered)
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                s.palette = None;
                                s.run("pdm.open_item", serde_json::json!({ "item": id }));
                                cx.notify();
                            })
                        }),
                );
                continue;
            }
            Row::Command(m) => {
                if n_items > 0 && !said_commands {
                    said_commands = true;
                    list = list.child(section(words::COMMANDS.text(), None));
                }
                m
            }
        };
        // the matched letters stand out, in one run of text
        let highlights: Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> = m
            .title_highlights
            .iter()
            .map(|&b| {
                let len = m.spec.title()[b..]
                    .chars()
                    .next()
                    .map(char::len_utf8)
                    .unwrap_or(1);
                (
                    b..b + len,
                    gpui::HighlightStyle {
                        color: Some(c(t.ui.accent)),
                        font_weight: Some(FontWeight::SEMIBOLD),
                        ..Default::default()
                    },
                )
            })
            .collect();
        let title = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_color(c(t.ui.text_strong))
            .child(gpui::StyledText::new(m.spec.title()).with_highlights(highlights));
        // the key here, or none where another command has it (Spline's B
        // is Fillet's in a part)
        let keys = state.key_label_in(m.spec.id.0, Some(context));
        // the UI's word for the group, not the enum's
        let category = m.spec.category.label();
        let id = m.spec.id.0;
        list = list.child(
            div()
                .id(("palette-row", i))
                .h(crate::kit::dense(32.))
                .px(crate::kit::dense(10.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(10.))
                .rounded(crate::kit::radius(6.))
                .bg(bg)
                .text_size(px(13.))
                .child(title)
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(category),
                )
                .children(keys.map(|k| {
                    div()
                        .px(crate::kit::dense(5.))
                        .rounded(crate::kit::radius(3.))
                        .border_1()
                        .border_color(c(t.ui.border_strong))
                        .child(key_hint(k, t.ui.text_muted, 11.))
                }))
                .on_mouse_move(hovered)
                .on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| {
                        s.palette = None;
                        s.run(id, serde_json::Value::Null);
                        cx.notify();
                    })
                }),
        );
    }
    if all.is_empty() {
        list = list.child(
            div()
                .h(crate::kit::dense(40.))
                .px(crate::kit::dense(10.))
                .flex()
                .items_center()
                .text_size(px(12.5))
                .text_color(c(t.ui.text_faint))
                // what was typed can be long: it ends in …
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(words::nothing_here_is_called_text(&p.query.text).to_string()),
                ),
        );
    }
    let close = state_entity.clone();
    let (pressed, released) = (state_entity.clone(), state_entity.clone());
    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .pt(crate::kit::dense(40.))
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                close.update(cx, |s, cx| {
                    s.palette = None;
                    cx.notify();
                })
            })
            // a right-click anywhere over the palette runs the lit row, on
            // the button's release so that the view under it never takes
            // the release for its own click, OK on the tool just started
            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                cx.stop_propagation();
                pressed.update(cx, |s, _| {
                    if let Some(p) = &mut s.palette {
                        p.right_down = true;
                    }
                })
            })
            .on_mouse_up(MouseButton::Right, move |_, _, cx| {
                cx.stop_propagation();
                released.update(cx, |s, cx| {
                    if s.palette.as_ref().is_some_and(|p| p.right_down) {
                        s.palette_run(false);
                        cx.notify();
                    }
                })
            })
            .child(
                div()
                    .w(crate::kit::dense(640.))
                    .h_full()
                    .max_h(crate::kit::dense(460.))
                    .flex()
                    .flex_col()
                    .rounded(crate::kit::radius(12.))
                    .bg(c(t.ui.bg_elevated))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .shadow(float_shadow(t, 12., 40.))
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .h(crate::kit::dense(44.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(crate::kit::dense(10.))
                            .px(crate::kit::dense(14.))
                            .border_b_1()
                            .border_color(c(t.ui.border))
                            .child(ic("search", 16., t.ui.text_muted))
                            .child({
                                // a press puts the caret where it lands, a
                                // drag selects (field_mouse)
                                let mouse = crate::field_mouse::Mouse::new(
                                    state_entity,
                                    &p.query.text,
                                    crate::assets::SANS,
                                    14.,
                                    crate::field_mouse::buf(|s| {
                                        s.palette.as_mut().map(|p| &mut p.query)
                                    }),
                                    |_| {},
                                );
                                let field = div()
                                    .id("palette-query")
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .flex()
                                    .items_center()
                                    .text_size(px(14.))
                                    .text_color(c(t.ui.text_strong))
                                    .cursor_text()
                                    // its caret and selection, as every field's
                                    .child(mouse.wrap(crate::settings_view::typed(t, &p.query)))
                                    .children(p.query.text.is_empty().then(|| {
                                        div()
                                            .ml(crate::kit::dense(4.))
                                            .text_color(c(t.ui.text_faint))
                                            .child(words::TYPE_A_COMMAND.text())
                                    }));
                                mouse.on(field)
                            })
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(c(t.ui.text_faint))
                                    .child(count_label(n_items, n_commands)),
                            ),
                    )
                    .child(div().flex_1().min_h_0().child(list))
                    .children(search_all(state_entity, state, &p.query.text)),
            ),
    )
}

/// What the palette found, counted: "1 command", "2 items · 3 commands"
/// (the first item's page is a command too).
pub fn count_label(items: usize, commands: usize) -> String {
    match items {
        0 => words::n_commands(commands).to_string(),
        n => words::n_items_n_commands(commands + 1, n).to_string(),
    }
}

/// "Search all of <org> in the PDM tab" at the palette's foot.
fn search_all(
    state_entity: &Entity<AppState>,
    state: &AppState,
    query: &str,
) -> Option<impl IntoElement> {
    if !state.pdm.on() || query.trim().is_empty() {
        return None;
    }
    let t = &state.theme;
    let org = state.pdm.org_name().unwrap_or(pdm!()).to_owned();
    let q = query.trim().to_owned();
    let st = state_entity.clone();
    Some(
        div()
            .id("palette-search-all")
            .h(crate::kit::dense(34.))
            .flex_none()
            .px(crate::kit::dense(14.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .border_t_1()
            .border_color(c(t.ui.border))
            .text_size(px(12.))
            .text_color(c(t.ui.text_faint))
            .cursor_pointer()
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .child(ic("filter", 12., t.ui.text_faint))
            .child(
                div()
                    .flex_1()
                    .child(words::search_all_of_org_in_the(&org).to_string()),
            )
            .child(
                div()
                    .px(crate::kit::dense(5.))
                    .rounded(crate::kit::radius(3.))
                    .border_1()
                    .border_color(c(t.ui.border_strong))
                    .children(
                        state
                            .key_label("pdm.find")
                            .map(|k| key_hint(k, t.ui.text_muted, 11.)),
                    ),
            )
            .on_click(move |_, _, cx| {
                st.update(cx, |s, cx| {
                    s.palette = None;
                    s.run("pdm.find", serde_json::json!({ "q": q }));
                    cx.notify();
                })
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LaunchOptions;

    fn state() -> AppState {
        AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap()
    }

    /// A tool the engine does not build (its hello leaves its contract
    /// out, or lists it at another version) is left out of the palette and
    /// the keymap, under every name that starts it; before an
    /// engine answers, nothing is hidden.
    #[test]
    fn a_tool_the_engine_does_not_build_is_left_out() {
        // a part open: what its tools need
        let mut s = crate::files::tests::state();
        // found by its own title
        let listed = |s: &AppState, id: &str| {
            let title = s.commands.get(id).unwrap().title().to_lowercase();
            matches(s, &title).iter().any(|m| m.spec.id.0 == id)
        };
        // the mock lists every contract, as the app's engine does
        assert!(
            s.kernel_tools
                .as_ref()
                .is_some_and(|t| t.len() == cad_tools::ALL.len())
        );
        assert!(s.engine_builds("feature.split_surface") && s.engine_builds("feature.chamfer"));
        s.kernel_tools = None;
        assert!(
            s.engine_builds("feature.split_surface"),
            "no engine yet: nothing hidden"
        );
        let mut tools: std::collections::BTreeMap<String, u32> = cad_tools::ALL
            .iter()
            .filter(|t| !matches!(t.id, "feature.split_surface" | "feature.fillet"))
            .map(|t| (t.id.to_owned(), t.version))
            .collect();
        // Extrude listed at a version this app does not know
        tools.insert("feature.extrude".into(), cad_tools::EXTRUDE.version + 1);
        s.kernel_tools = Some(tools);
        for id in [
            "feature.split_surface",
            "feature.fillet",
            "feature.chamfer",
            "feature.extrude",
            "feature.cut",
        ] {
            assert!(!s.engine_builds(id), "{id}");
            assert!(!listed(&s, id), "{id} is in the palette");
        }
        for id in [
            "feature.revolve",
            "feature.cut_revolve",
            "feature.shell",
            "view.fit",
        ] {
            assert!(s.engine_builds(id), "{id}");
        }
        assert!(listed(&s, "feature.shell"));
        // Fillet's key does nothing
        assert_eq!(s.key_command("b"), None);
    }

    #[test]
    fn typing_filters_and_enter_runs() {
        let mut s = state();
        s.toggle_palette();
        // the left dock's toggle, the tree's since the docks
        for ch in "toggle left dock".chars() {
            s.palette_key(&ch.to_string(), Some(ch), false);
        }
        let found = matches(&s, &s.palette.as_ref().unwrap().query.text);
        assert_eq!(found[0].spec.id.0, "window.toggle_tree");
        let before = s.show_tree;
        s.palette_key("enter", None, false);
        assert!(s.palette.is_none());
        assert_ne!(s.show_tree, before);
    }

    /// Under the PDM the commands come first, then the items whose title
    /// or part number match, then the first one's page (the commands
    /// first); Enter runs what is lit, the first command, an item's
    /// opening it, ⌘↵ on one its page.
    #[test]
    fn items_in_pdm_come_under_the_commands() {
        use pdm_protocol::*;
        let mut s = state();
        s.pdm.link = crate::pdm_state::Link::Online;
        let project = ProjectId::new();
        let item = |title: &str, number: &str| ItemSummary {
            id: ItemId::new(),
            project,
            kind: ItemKind::Part,
            title: title.into(),
            part_number: Some(number.into()),
            latest: VersionId::new(),
            main: None,
            revision: None,
            locks: vec![],
            in_review: false,
            created_by: None,
            changed_at: 0,
            configurations: Vec::new(),
        };
        s.pdm.lists.insert(
            project,
            vec![
                item("Pump Housing Drawing", "PL-1001-D"),
                item("Pump Housing", "PL-1001"),
                item("Impeller", "PL-1002"),
                item("Toggle Left Dock Bracket", "PL-1003"),
            ],
        );
        let titles = |r: &[Row]| -> Vec<String> {
            r.iter()
                .map(|x| match x {
                    Row::Item(i, _) => i.title.clone(),
                    Row::ItemPage(i) => format!("page {}", i.title),
                    Row::Command(m) => m.spec.id.0.to_owned(),
                })
                .collect()
        };
        // the first that is not a command
        let items_at = |r: &[Row]| {
            r.iter()
                .position(|x| !matches!(x, Row::Command(_)))
                .unwrap_or(r.len())
        };
        let r = rows(&s, "pump hou");
        let k = items_at(&r);
        assert_eq!(
            titles(&r)[k..],
            ["Pump Housing", "Pump Housing Drawing", "page Pump Housing"]
        );
        let Row::Item(_, Some(range)) = &r[k] else {
            panic!("the match is marked")
        };
        assert_eq!(*range, 0..8);
        // by part number too
        let r = rows(&s, "pl-1002");
        assert!(matches!(&r[items_at(&r)], Row::Item(i, None) if i.title == "Impeller"));
        // a command and an item alike: the command first, the item under
        // every command
        let r = rows(&s, "toggle left dock");
        let k = items_at(&r);
        assert!(k > 0, "a command found: {:?}", titles(&r));
        assert!(titles(&r)[..k].contains(&"window.toggle_tree".to_owned()));
        assert_eq!(
            titles(&r)[k..],
            ["Toggle Left Dock Bracket", "page Toggle Left Dock Bracket"]
        );
        // nothing typed: commands only
        assert!(rows(&s, "").iter().all(|r| matches!(r, Row::Command(_))));
        // the items in sight under however many commands, the commands
        // scrolled above them as the selection moves
        assert_eq!(shown(12, 12, 0), (0..ROWS).collect::<Vec<_>>());
        assert_eq!(shown(12, 12, 11), (2..12).collect::<Vec<_>>());
        assert_eq!(shown(40, 37, 0), [0, 1, 2, 3, 4, 5, 6, 37, 38, 39]);
        assert_eq!(shown(40, 37, 20), [14, 15, 16, 17, 18, 19, 20, 37, 38, 39]);
        assert_eq!(shown(40, 37, 38), [30, 31, 32, 33, 34, 35, 36, 37, 38, 39]);
        assert_eq!(shown(3, 0, 1), [0, 1, 2]);
        // Enter with nothing moved runs the first command
        s.toggle_palette();
        for ch in "toggle left dock".chars() {
            s.palette_key(&ch.to_string(), Some(ch), false);
        }
        let first = rows(&s, "toggle left dock");
        let Row::Command(m) = &first[0] else {
            panic!("a command first")
        };
        assert_eq!(m.spec.id.0, "window.toggle_tree");
        let before = s.show_tree;
        s.palette_key("enter", None, false);
        assert!(s.palette.is_none());
        assert_ne!(s.show_tree, before);
        // ⌘↵ on an item, under the commands: its page in the PDM tab
        s.toggle_palette();
        for ch in "impeller".chars() {
            s.palette_key(&ch.to_string(), Some(ch), false);
        }
        for _ in 0..items_at(&rows(&s, "impeller")) {
            s.palette_key("down", None, false);
        }
        s.palette_key("enter", None, true);
        assert!(s.palette.is_none());
        assert!(matches!(
            s.pdm.view.page,
            crate::pdm_view::Page::Item { .. }
        ));
    }

    /// In a part, "cut" lists Cut (bodies cut into
    /// pieces) first and Extruded Cut beside it; Edit's Cut is a
    /// drawing's, not listed. Split is gone: "split" finds Split Surface
    /// by its title, then Cut by its keyword.
    #[test]
    fn cut_beside_extruded_cut() {
        // a part open: what its commands need
        let mut s = state();
        s.settle();
        let found: Vec<(&str, &str)> = matches(&s, "cut")
            .iter()
            .map(|m| (m.spec.id.0, m.spec.title()))
            .collect();
        assert_eq!(
            found[..2],
            [
                ("feature.cut_bodies", "Cut"),
                ("feature.cut", "Extruded Cut")
            ],
            "{found:?}"
        );
        assert!(!found.iter().any(|(id, _)| *id == "edit.cut"));
        assert!(s.commands.get("feature.split").is_none());
        let split: Vec<&str> = matches(&s, "split").iter().map(|m| m.spec.id.0).collect();
        assert_eq!(split[..2], ["feature.split_surface", "feature.cut_bodies"]);
    }

    /// One of a thing is singular.
    #[test]
    fn counts_read_as_words() {
        assert_eq!(count_label(0, 1), "1 command");
        assert_eq!(count_label(0, 3), "3 commands");
        assert_eq!(count_label(1, 0), "1 item · 1 command");
        assert_eq!(count_label(2, 4), "2 items · 5 commands");
    }

    /// A category reads as the
    /// UI says it; nothing unbuilt is listed, nor a drawing's tool twice.
    #[test]
    fn categories_read_as_the_ui_says_and_nothing_is_listed_twice() {
        let s = state();
        assert_eq!(Category::Constraint.label(), "Relation");
        for id in [
            "selection.filter_faces",
            "constraint.delete_all",
            "window.new",
        ] {
            assert!(s.commands.get(id).is_none(), "{id} is not built");
        }
        // a drawing's Line is the sketcher's, listed once
        let mut s = s;
        s.settle();
        s.run("drawing.new_from_part", serde_json::Value::Null);
        s.run("drawing.create", serde_json::Value::Null);
        s.settle();
        assert!(s.drawing().is_some());
        let titles: Vec<&str> = matches(&s, "").iter().map(|m| m.spec.title()).collect();
        let mut seen = std::collections::HashSet::new();
        for t in &titles {
            assert!(seen.insert(*t), "{t} listed twice: {titles:?}");
        }
        assert!(titles.contains(&"Line"));
    }

    #[test]
    fn internal_commands_are_not_listed() {
        let s = state();
        assert!(
            matches(&s, "")
                .iter()
                .all(|m| m.spec.category != Category::Internal)
        );
        assert!(
            matches(&s, "drawing.set")
                .iter()
                .all(|m| m.spec.id.0 != "drawing.set")
        );
    }
}
