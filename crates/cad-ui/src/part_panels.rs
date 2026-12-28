//! The part's left pane tabs beyond the feature tree, and what goes with
//! them over the view:
//!
//! - the Outliner: Solid Bodies and Surface Bodies, rows as
//!   the drawing's outliner draws them (`drawing_panels::tree_row`): a
//!   click selects the body (Shift or ⌘ adds), double-click or F2 renames
//!   it in its row, the eye hides it, its look shows as a chip, and a
//!   mark after it when its mass is typed over its material's, which opens Mass Properties at it;
//! - the Materials tab: Materials | Finishes, New Category and New, the search, a fixed first row
//!   (None, Raw), then a tree of categories (`look_tree`), each with its count, an entry with a
//!   sphere of itself under each category it is in, Apply on hover onto the selected bodies,
//!   double-click renames, rows drag onto categories, right-click menus; the selected entry's card
//!   at the foot (its categories as tags, + Category, the bodies that use it);
//! - the material panel: the selected material's or finish's colour,
//!   metal, roughness, clarity, clearcoat and density, at the view's
//!   bottom left;
//! - the display controls left of the navigator (kg0): Render,
//!   its looks (materials, or a matcap), Edges, Perspective,
//!   Shadows and Ambient Occlusion.
//!
//! State and commands: `part_state.rs`.

use crate::app_state::face_finishes::FinishTarget;
use crate::app_state::{AppState, OpenDocument};
use crate::drawing_panels::{
    TreeRow, key_row, pane, row, row_button, row_toggle, small_icon, tree_row, typed_text,
};
use crate::kit::{Tooltip, c, command, ic};
use crate::look_tree::{self, Lit, RowKind};
use crate::part_state::PartField;
use crate::targets::Named as _;
use cad_core::document::Body;
use cad_core::ids::{ElementName, ObjectName};
use cad_core::materials::{Library, Look, LookKind, Rgb};
use cad_core::units::Quantity;
use cad_render::environment::Preset;
use cad_render::looks::{LookParams, Matcap, sphere_rgba, sphere_with};
use cad_theme::{Rgba, Theme};
use cad_words::Shown;
use cad_words::ui::part_panels as words;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px,
};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

// ------------------------------------------------------------------ chips

thread_local! {
    /// Sphere images by what they show and their size in pixels.
    static CHIPS: RefCell<HashMap<(u64, u32), Arc<gpui::RenderImage>>> =
        RefCell::new(HashMap::new());
}

fn image_of(key: u64, size: u32, make: impl FnOnce() -> Vec<u8>) -> Arc<gpui::RenderImage> {
    CHIPS.with(|chips| {
        let mut chips = chips.borrow_mut();
        // a slider dragged makes one a step: keep the cache small
        if chips.len() > 512 {
            chips.clear();
        }
        chips
            .entry((key, size))
            .or_insert_with(|| {
                let mut rgba = make();
                // GPUI's images are BGRA
                for p in rgba.chunks_exact_mut(4) {
                    p.swap(0, 2);
                }
                // `sphere_rgba` and `sphere_with` make exactly size² pixels
                let buffer = image::RgbaImage::from_raw(size, size, rgba)
                    .expect("a sphere image is size x size pixels");
                Arc::new(gpui::RenderImage::new(vec![image::Frame::new(buffer)]))
            })
            .clone()
    })
}

fn params_key(p: &LookParams) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for v in p
        .color
        .iter()
        .chain([p.metallic, p.roughness, p.clear, p.coat].iter())
    {
        v.to_bits().hash(&mut h);
    }
    if let Some(w) = p.grain {
        for v in [w.rings, w.contrast, w.waves, w.pores, w.boards, w.plies] {
            v.to_bits().hash(&mut h);
        }
    }
    h.finish()
}

/// A material's or finish's preview: a sphere lit as the view lights it,
/// `size` logical pixels across (drawn at twice that for Retina).
pub fn look_chip(look: &Look, size: f32) -> AnyElement {
    let p = LookParams::from_look(look);
    let n = (size * 2.0).ceil() as u32;
    let img = image_of(params_key(&p), n, || sphere_rgba(&p, n));
    gpui::img(img).size(px(size)).flex_none().into_any_element()
}

/// A matcap's preview, as `look_chip`.
pub fn matcap_chip(m: Matcap, size: f32) -> AnyElement {
    let n = (size * 2.0).ceil() as u32;
    let img = image_of(0xC0FFEE00 + m as u64, n, || sphere_with(n, |v| m.color(v)));
    gpui::img(img).size(px(size)).flex_none().into_any_element()
}

/// The chip of a section's fixed row: no material, or Raw.
fn fixed_chip(t: &Theme, kind: LookKind, size: f32) -> AnyElement {
    let icon = match kind {
        LookKind::Material => "chip-none",
        LookKind::Finish => "chip-raw",
    };
    ic(icon, size, t.ui.text_faint).into_any_element()
}

pub(crate) fn rgba(c: Rgb) -> Rgba {
    let [r, g, b] = c.unit();
    Rgba::new(r, g, b, 1.0)
}

// ------------------------------------------------------------ text fields

/// Records where the field being typed in is drawn: an empty layer over
/// its box (see `PartPane::in_edit_box`).
pub(crate) fn edit_probe(d: &OpenDocument) -> AnyElement {
    let cell = d.pane.edit_box.clone();
    gpui::canvas(
        move |b, _, _| {
            cell.set(Some([
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            ]))
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// A name being typed in its Features row (F2): a feature's, or a body's
/// listed there (an Import's, Freeform's), the field as a
/// row's rename field looks.
pub fn rename_field(
    state_entity: &Entity<AppState>,
    t: &Theme,
    d: &OpenDocument,
    target: &PartField,
) -> Option<AnyElement> {
    let edit = d.pane.typing.as_ref().filter(|e| &e.target == target)?;
    // presses in the name stay in it: the caret where it lands, a drag
    // selecting (field_mouse)
    let mouse = crate::field_mouse::Mouse::new(
        state_entity,
        &edit.buf.shown(),
        crate::assets::SANS,
        13.,
        crate::field_mouse::part_buf(),
        |_| {},
    );
    // a name in use: ringed in the error colour, why in its tooltip and
    // the status bar
    let refused = d.pane.name_error.clone();
    let mut el = div()
        .flex_1()
        .min_w_0()
        .h(crate::kit::dense(22.))
        .px(crate::kit::dense(4.))
        .flex()
        .items_center()
        .overflow_hidden()
        .rounded(crate::kit::radius(4.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if refused.is_some() {
            t.ui.error
        } else {
            t.ui.accent
        }))
        .text_color(c(t.ui.text_strong))
        .relative()
        .child(edit_probe(d))
        .child(mouse.wrap(typed_text(t, &edit.buf)))
        .id("feature-rename");
    if let Some(why) = refused {
        let theme = t.clone();
        el = el.tooltip(move |_, cx| {
            crate::kit::Tooltip::why(
                words::RENAME.text(),
                None,
                Some(why.render().into_owned()),
                &theme,
                cx,
            )
        });
    }
    Some(
        mouse
            .on(el)
            .on_click(|_, _, cx| cx.stop_propagation())
            .into_any_element(),
    )
}

/// The material panel's fields, for Tab (`tab_order`).
const LOOK_FORM: &str = "look";

/// A value typed in the material panel (a colour, a density): click to
/// type, the caret where clicked; Enter or a click away keeps it.
fn input(
    state_entity: &Entity<AppState>,
    t: &Theme,
    d: &OpenDocument,
    field: PartField,
    args: Value,
    shown: String,
    unit: Option<String>,
) -> AnyElement {
    d.pane
        .tab_order
        .add(LOOK_FORM, field.clone(), "part.edit", args.clone());
    let editing = d.pane.typing.as_ref().filter(|e| e.target == field);
    let id = gpui::SharedString::from(format!("part-input-{args}"));
    let size = 11.5;
    // a press puts the caret where it lands (and starts typing), a drag
    // selects (field_mouse)
    let mouse = crate::field_mouse::Mouse::new(
        state_entity,
        &editing.map_or(shown.as_str().into(), |e| e.buf.shown()),
        crate::assets::MONO,
        size,
        crate::field_mouse::part_buf_for(field.clone()),
        move |s| {
            s.commit_typing();
            s.run("part.edit", args.clone());
        },
    );
    let mut el = div()
        .id(id)
        .relative()
        .flex_1()
        .min_w_0()
        .h(crate::kit::dense(26.))
        .flex()
        .items_center()
        .px(crate::kit::dense(8.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .text_size(px(size))
        .font_family(crate::assets::MONO)
        .text_color(c(t.ui.text_strong))
        .overflow_hidden()
        .cursor(gpui::CursorStyle::IBeam);
    match editing {
        Some(e) => {
            el = el
                .border_color(c(t.ui.accent))
                .child(edit_probe(d))
                .child(mouse.wrap(typed_text(t, &e.buf)));
        }
        None => {
            el = el
                .border_color(c(t.ui.border))
                .hover(|s| s.border_color(c(t.ui.border_strong)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(mouse.wrap(div().truncate().child(shown))),
                );
        }
    }
    let mut el = mouse.on(el);
    if let Some(unit) = unit {
        el = el.child(
            div()
                .flex_none()
                .pl(crate::kit::dense(6.))
                .text_color(c(t.ui.text_faint))
                .child(unit),
        );
    }
    el.into_any_element()
}

// --------------------------------------------------------------- outliner

/// The bodies' rows: two folders, each body under its own
/// (`feature_tree::outliner_rows`).
/// The Outliner: the part's bodies, and under them its display states
/// (`states`; the docks show those in a panel of their own,
/// and the bodies then need no heading to fold them).
pub fn outliner(state_entity: &Entity<AppState>, state: &AppState, states: bool) -> AnyElement {
    let t = &state.theme;
    let Some(d) = state.active() else {
        return div().into_any_element();
    };
    let lib = d.library();
    let pane_w = state.panel_w.get();
    // each row's body by its name, found once: looked for in the list, a
    // row at a time, it was the bodies squared every render
    let bodies: std::collections::HashMap<&ObjectName, &Body> =
        d.bodies().iter().map(|b| (&b.name, b)).collect();
    // the rows a row is drawn for: the folders and the bodies
    let rows: Vec<crate::feature_tree::Row> = crate::feature_tree::outliner_rows(state)
        .into_iter()
        .filter(|r| {
            r.object.as_ref().is_some_and(|o| {
                r.folder || r.group.is_some() || r.member || bodies.contains_key(o)
            })
        })
        .collect();
    // each body's face finishes under it while it is open
    let rows = with_face_rows(d, &bodies, rows);
    let (pane, scroll) = crate::controls::scroll_y_in("part-outliner-scroll", Some(d.id));
    // Only the rows in view are built, and a screen either side
    // (`controls::rows_in_view`): a part of thousands of bodies built
    // every row on every render. Each row is as tall
    // as `tree_row` makes it, its margins too.
    let row_h = crate::kit::dense_f(26.) + 2. * crate::kit::dense_f(0.5);
    let tops = crate::controls::tops_of(std::iter::repeat_n(row_h, rows.len()));
    let (range, above, below) = crate::controls::rows_in_view(&scroll, &tops);
    // the row a pick lit (in the view, or the row itself): scrolled into
    // sight when it changes, by where it is, as it may
    // not be built
    let lit = rows
        .iter()
        .position(|r| r.selected || r.related)
        .and_then(|ix| Some((ix, rows[ix].object.clone()?)));
    if d.pane.reveal(lit.as_ref().map(|(_, o)| o))
        && let Some((ix, _)) = lit
    {
        crate::controls::reveal(&scroll, tops[ix], tops[ix + 1]);
    }
    // the Bodies heading folds them (the Outliner holds
    // Bodies over Display states)
    let bodies_head = crate::display_states_view::heading(
        state_entity,
        t,
        "ob",
        words::BODIES.text(),
        d.bodies().len(),
        d.pane.bodies_folded,
        json!({ "section": "bodies" }),
        None,
    );
    let states = states.then(|| crate::display_states_view::section(state_entity, state));
    let bodies_head = states.is_some().then_some(bodies_head);
    if d.pane.bodies_folded && states.is_some() {
        return div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .pt(crate::kit::dense(4.))
            .children(bodies_head)
            .child(div().flex_1())
            .child(crate::display_states_view::rule(t))
            .children(states)
            .into_any_element();
    }
    let mut list: Vec<AnyElement> = Vec::new();
    if rows.is_empty() {
        list.push(empty_note(t, words::NO_BODIES_YET.text()).into_any_element());
    }
    if above > 0. {
        list.push(div().flex_none().h(px(above)).into_any_element());
    }
    for r in rows.into_iter().skip(range.start).take(range.len()) {
        let Some(object) = r.object.clone() else {
            continue;
        };
        if let (Some(face), Some(b)) = (&r.face_finish, bodies.get(&object)) {
            let name = format!("face/{}", r.label);
            list.push(
                face_finish_row(state_entity, state, d, &lib, b, face, &r)
                    .named(|| name)
                    .into_any_element(),
            );
        } else if let Some(g) = r.group {
            let name = format!("group/{}", r.label);
            list.push(
                group_row(state_entity, state, d, g, &r)
                    .named(|| name)
                    .into_any_element(),
            );
        } else if r.member {
            let name = format!("member/{}", r.label);
            list.push(
                member_row(state_entity, state, d, &r)
                    .named(|| name)
                    .into_any_element(),
            );
        } else if r.folder {
            let key = object.to_string();
            let mut folder = TreeRow::new(
                format!("o-{key}"),
                r.depth as usize,
                ic(r.icon, 13., t.ui.text_muted).into_any_element(),
                r.label.clone(),
            );
            folder.chevron = Some((
                r.expanded == Some(false),
                "tree.toggle",
                json!({ "object": key }),
            ));
            folder.meta = r.badge.clone().map(|b| div().child(b).into_any_element());
            folder.related = r.related;
            folder.pane_w = pane_w;
            // the Groups heading: a group's row let go on it goes to the top
            let groups = key == crate::app_state::groups::GROUPS_FOLDER;
            let me = json!({ "groups": true });
            if groups {
                folder.drop = d
                    .pane
                    .body_drop
                    .as_ref()
                    .filter(|(k, _)| *k == me)
                    .map(|(_, at)| *at);
            }
            let name = format!("body/{}", r.label);
            let mut el = tree_row(state_entity, t, folder);
            if groups {
                el = crate::outline_drag::row(el, state_entity, t, BODY_ROWS, me, None, true);
            }
            list.push(
                el.on_click(command(
                    state_entity,
                    "tree.toggle",
                    json!({ "object": key }),
                ))
                .named(|| name)
                .into_any_element(),
            );
        } else if let Some(b) = bodies.get(&object) {
            let name = format!("body/{}", r.label);
            list.push(
                body_row(state_entity, state, d, &lib, b, &r)
                    .named(|| name)
                    .into_any_element(),
            );
        }
    }
    if below > 0. {
        list.push(div().flex_none().h(px(below)).into_any_element());
    }
    // the part's reference images under its bodies
    list.extend(crate::ref_image_view::outliner_rows(state_entity, state));
    // its saved sections
    list.extend(crate::section_views::outliner_rows(state_entity, state));
    // the sketches and planes it offers other parts, and theirs
    list.extend(crate::interface_view::outliner_rows(state_entity, state));
    // a row let go over none of them forgets where it would have landed
    let pane = crate::outline_drag::forget_on_up(
        pane.flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .pb(crate::kit::dense(4.))
            .children(list),
        state_entity,
        BODY_ROWS,
    );
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .pt(crate::kit::dense(4.))
        .children(bodies_head)
        .children(part_row(state_entity, state, d, &lib))
        .child(crate::controls::with_thumb(pane, scroll, true, t))
        .children(
            states
                .is_some()
                .then(|| crate::display_states_view::rule(t)),
        )
        .children(states)
        .into_any_element()
}

/// A part's bodies and groups in the Outliner as `outline_drag` drags them, each row by its key
/// (`groups::OutlineRow`): a body before or after another of its kind, or
/// into a group; a curve or reference in a group beside another of its kind
/// or into a group; a group into another, beside one, or to the top on the
/// Groups heading (`body.drag_over` says where each may land).
pub(crate) const BODY_ROWS: crate::outline_drag::Tree = crate::outline_drag::Tree {
    name: "bodies",
    over: "body.drag_over",
    drop: "body.drop_row",
    now: body_drop_now,
    carrying: body_carrying,
    picked_up: body_picked_up,
};

fn body_drop_now(s: &AppState) -> Option<(serde_json::Value, crate::outline_drag::DropAt)> {
    s.active()?.pane.body_drop.clone()
}

fn body_carrying(s: &AppState) -> bool {
    s.active().is_some_and(|d| d.pane.body_carried.is_some())
}

fn body_picked_up(s: &mut AppState, key: &serde_json::Value) {
    if let Some(d) = s.active_mut() {
        d.pane.body_carried = Some(key.clone());
    }
}

/// The Outliner's key saying a body's face finishes are folded away.
pub fn faces_folded_key(body: &ObjectName) -> ObjectName {
    ObjectName::from(format!("__faces_folded:{body}").as_str())
}

/// `rows` with each body's face finishes after it, unless folded: named by its body, numbered where it has several.
fn with_face_rows(
    d: &OpenDocument,
    bodies: &HashMap<&ObjectName, &Body>,
    rows: Vec<crate::feature_tree::Row>,
) -> Vec<crate::feature_tree::Row> {
    if d.state_showing().faces.is_empty() {
        return rows;
    }
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let body = r
            .object
            .as_ref()
            .filter(|_| r.group.is_none() && !r.folder && !r.member)
            .and_then(|o| bodies.get(o).copied());
        let faces = body.map(|b| crate::app_state::face_finishes::of_body(d, &b.id));
        let depth = r.depth;
        out.push(r);
        let (Some(b), Some(faces)) = (body, faces) else {
            continue;
        };
        if d.expanded.contains(&faces_folded_key(&b.id)) {
            continue;
        }
        let many = faces.len() > 1;
        for (i, (f, lost)) in faces.iter().enumerate() {
            out.push(crate::feature_tree::Row {
                depth: depth + 1,
                icon: if *lost { "warn" } else { "select-faces" },
                label: match (lost, many) {
                    (true, _) => words::FACE_LOST.text().into(),
                    (false, true) => words::face_i_of_label(&(i + 1), &b.label).to_string(),
                    (false, false) => words::face_of_label(&b.label).to_string(),
                },
                object: Some(b.name.clone()),
                face_finish: Some(f.face.clone()),
                ..Default::default()
            });
        }
    }
    out
}

/// A face finish's row under its body: the face, its finish's chip and ×
/// on hover; a lost one in the warning's colour, its menu offering
/// Re-attach. A click selects the face.
fn face_finish_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    d: &OpenDocument,
    lib: &Library,
    b: &Body,
    face: &str,
    row: &crate::feature_tree::Row,
) -> gpui::Stateful<gpui::Div> {
    let t = &state.theme;
    let lost = row.icon == "warn";
    let key = format!("o-face-{}", face.replace(':', "-"));
    let mut r = TreeRow::new(
        key.clone(),
        row.depth as usize,
        ic(
            row.icon,
            13.,
            if lost { t.ui.warning } else { t.ui.text_muted },
        )
        .into_any_element(),
        row.label.clone(),
    );
    let finish = d.state_showing().face_finish(face).map(str::to_owned);
    let at: Vec<ElementName> = d.face_finishes.at.get(face).cloned().unwrap_or_default();
    let part = d.state.part.as_ref().map(|p| p.name.clone());
    r.selected = !at.is_empty()
        && part.as_ref().is_some_and(|p| {
            at.iter().all(|e| {
                d.selection.contains(&cad_core::selection::SelectionItem {
                    object: p.clone(),
                    element: Some(e.clone()),
                })
            })
        });
    if let Some(look) = finish
        .as_deref()
        .and_then(|f| lib.look(b.material.as_deref(), Some(f)))
    {
        let tip = finish
            .as_deref()
            .map(|f| d.look_name(LookKind::Finish, f))
            .unwrap_or_default();
        let theme = t.clone();
        r.suffix.push(
            div()
                .id(gpui::SharedString::from(format!("{key}-look")))
                .flex_none()
                .child(look_chip(&look, 14.))
                .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
                .into_any_element(),
        );
    }
    if lost {
        r.meta = Some(
            div()
                .text_color(c(t.ui.warning))
                .child(words::RIGHT_CLICK_TO_RE_ATTACH.text())
                .into_any_element(),
        );
    }
    r.actions = vec![row_toggle(
        state_entity,
        t,
        format!("{key}-x"),
        "x",
        words::REMOVE_FACE_FINISH.text(),
        false,
        "look.remove_face_finish",
        json!({ "face": face }),
    )];
    r.actions_w = 22.0;
    r.pane_w = state.panel_w.get();
    let st = state_entity.clone();
    let menu = state_entity.clone();
    let (face_menu, items) = (
        face.to_owned(),
        part.map(|p| {
            at.iter()
                .map(|e| json!({ "object": p.to_string(), "element": e.0 }))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default(),
    );
    tree_row(state_entity, t, r)
        .on_click(move |ev, _, cx| {
            let extend = ev.modifiers().shift || crate::shell::primary(ev.modifiers());
            if items.is_empty() {
                return;
            }
            st.update(cx, |s, cx| {
                s.run(
                    "selection.set",
                    json!({ "items": items.clone(), "extend": extend }),
                );
                cx.notify();
            })
        })
        .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
            menu.update(cx, |s, cx| {
                s.open_face_finish_menu(face_menu.clone(), at);
                cx.notify();
            });
        })
}

/// The part's row at the top of the Outliner: its own
/// material, which every body without one of its own takes; a click picks
/// the part, what Apply then gives a material to; its chip opens the
/// Materials panel.
fn part_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    d: &OpenDocument,
    lib: &Library,
) -> Option<AnyElement> {
    let t = &state.theme;
    let part = d.state.part.as_ref()?;
    let mut r = TreeRow::new(
        "o-part".into(),
        0,
        ic("part", 13., t.ui.text_muted).into_any_element(),
        part.label.clone(),
    );
    r.selected = crate::part_state::part_target(d);
    let what = part.material.clone();
    // its finish in the display state showing over it
    let finish = d.state_showing().part_finish.clone();
    let chip = match lib.look(what.as_deref(), finish.as_deref()) {
        Some(look) => look_chip(&look, 14.),
        None => ic("chip-none", 14., t.ui.text_faint).into_any_element(),
    };
    // by name
    let what = what.map(|m| d.look_name(LookKind::Material, &m));
    let finish = finish.map(|f| d.look_name(LookKind::Finish, &f));
    let tip = match (&what, &finish) {
        (Some(m), Some(f)) => words::m_f_every_body_without_its(&f, &m).to_string(),
        (Some(m), None) => words::m_every_body_without_a_material(&m).to_string(),
        (None, Some(f)) => words::f_every_body_without_a_finish(&f).to_string(),
        (None, None) => words::NO_MATERIAL_A_CLICK_HERE_GIVES.text().to_owned(),
    };
    let what = match (what, finish) {
        (Some(m), Some(f)) => Some(format!("{m}, {f}")),
        (m, f) => m.or(f),
    };
    let theme = t.clone();
    let st = state_entity.clone();
    r.suffix.push(
        div()
            .id("o-part-look")
            .flex_none()
            .child(chip)
            .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |ev, _, cx| {
                cx.stop_propagation();
                let at = (f32::from(ev.position().x), f32::from(ev.position().y));
                st.update(cx, |s, cx| {
                    s.commit_typing();
                    s.open_part_menu(at);
                    cx.notify();
                })
            })
            .into_any_element(),
    );
    r.meta = Some(
        div()
            .child(what.unwrap_or_else(|| words::NO_MATERIAL.text().into()))
            .into_any_element(),
    );
    r.pane_w = state.panel_w.get();
    let menu = state_entity.clone();
    Some(
        tree_row(state_entity, t, r)
            .on_click(command(state_entity, "part.select", Value::Null))
            .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                cx.stop_propagation();
                let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                menu.update(cx, |s, cx| {
                    s.open_part_menu(at);
                    cx.notify();
                });
            })
            .named(|| "part-row".into())
            .into_any_element(),
    )
}

/// A group's row in the Outliner: its chevron opens it, a
/// click selects the group alone, so F2 renames it, two
/// clicks rename it, a right-click offers its menu (Select All selects
/// everything in it and below it).
fn group_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    d: &OpenDocument,
    group: cad_core::groups::GroupId,
    row: &crate::feature_tree::Row,
) -> gpui::Stateful<gpui::Div> {
    let t = &state.theme;
    let key = row
        .object
        .as_ref()
        .map(|o| o.to_string())
        .unwrap_or_default();
    let mut r = TreeRow::new(
        format!("o-{key}"),
        row.depth as usize,
        ic(
            row.icon,
            13.,
            if row.related {
                t.ui.accent
            } else {
                t.ui.text_muted
            },
        )
        .into_any_element(),
        row.label.clone(),
    );
    r.chevron = Some((
        row.expanded == Some(false),
        "tree.toggle",
        json!({ "object": key }),
    ));
    r.meta = row.badge.clone().map(|b| div().child(b).into_any_element());
    r.selected = row.selected;
    r.related = row.related;
    r.renaming = d
        .pane
        .typing
        .as_ref()
        .filter(|e| e.target == PartField::GroupName(group))
        .map(|e| e.buf.clone());
    if r.renaming.is_some() {
        r.probe = Some(edit_probe(d));
        r.rename_buf = Some(crate::field_mouse::part_buf());
    }
    r.pane_w = state.panel_w.get();
    // a row carried into it, and it carried itself, all it
    // holds with it
    let me = json!({ "group": group });
    r.drop = d
        .pane
        .body_drop
        .as_ref()
        .filter(|(k, _)| *k == me)
        .map(|(_, at)| *at);
    r.dragging = d.pane.body_carried.as_ref() == Some(&me);
    let label = r.renaming.is_none().then(|| row.label.clone());
    let st = state_entity.clone();
    let menu = state_entity.clone();
    let el = tree_row(state_entity, t, r);
    crate::outline_drag::row(el, state_entity, t, BODY_ROWS, me, label, true)
        .on_click(move |ev, _, cx| {
            st.update(cx, |s, cx| {
                if ev.click_count() >= 2 {
                    s.run("group.rename", json!({ "group": group }));
                } else {
                    // Shift: every group's row between; ⌘: this one added or
                    // taken out
                    let c = crate::shell::row_click(ev.modifiers());
                    s.run(
                        "group.select_row",
                        json!({
                            "group": group,
                            "extend": c.extends(),
                            "range": c.ranges(),
                        }),
                    );
                }
                cx.notify();
            })
        })
        .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
            menu.update(cx, |s, cx| {
                s.open_group_menu(group, at);
                cx.notify();
            });
        })
}

/// An item of a group that is not a body, in the Outliner:
/// a curve of the Curves, a face, edge or vertex, a plane or sketch. A
/// click selects it as one in the view does (Shift or ⌘ adds), a
/// right-click offers what the view's would.
fn member_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    d: &OpenDocument,
    row: &crate::feature_tree::Row,
) -> gpui::Stateful<gpui::Div> {
    let t = &state.theme;
    let object = row.object.clone().unwrap_or_default();
    let element = row.element.clone();
    let key = match &element {
        Some(e) => format!("o-member-{object}-{e}"),
        None => format!("o-member-{object}"),
    };
    let mut r = TreeRow::new(
        key,
        row.depth as usize,
        ic(row.icon, 13., t.ui.text_muted).into_any_element(),
        row.label.clone(),
    );
    r.selected = row.selected;
    r.dimmed = row.hidden;
    r.pane_w = state.panel_w.get();
    // dragged to another group, or beside another of its kind in one, by what the group holds it as
    let member = d.member_of(&cad_core::selection::SelectionItem {
        object: object.clone(),
        element: element.clone(),
    });
    let me = member.map(|m| json!({ "member": m }));
    if let Some(me) = &me {
        r.drop = d
            .pane
            .body_drop
            .as_ref()
            .filter(|(k, _)| k == me)
            .map(|(_, at)| *at);
        r.dragging = d.pane.body_carried.as_ref() == Some(me);
    }
    let st = state_entity.clone();
    let menu = state_entity.clone();
    let (o, e) = (
        object.to_string(),
        element.as_ref().map(|e| e.as_str().to_owned()),
    );
    let mut el = tree_row(state_entity, t, r);
    if let Some(me) = me {
        el = crate::outline_drag::row(
            el,
            state_entity,
            t,
            BODY_ROWS,
            me,
            Some(row.label.clone()),
            false,
        );
    }
    el.on_click(move |ev, _, cx| {
        let c = crate::shell::row_click(ev.modifiers());
        // Shift: every row inside a group between; ⌘: this one added or
        // taken out
        let mut args = json!({
            "object": o,
            "extend": c.extends(),
            "range": c.ranges(),
            "member": true,
        });
        if let Some(e) = &e {
            args["element"] = json!(e);
        }
        st.update(cx, |s, cx| {
            s.run("selection.set", args);
            cx.notify();
        })
    })
    .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
        cx.stop_propagation();
        let at = (f32::from(ev.position.x), f32::from(ev.position.y));
        menu.update(cx, |s, cx| {
            match &element {
                Some(e) => s.open_element_menu(object.clone(), e.clone(), at),
                None => s.open_tree_menu(object.clone(), at),
            }
            cx.notify();
        });
    })
}

/// A body's row: `row` says how it is lit (selected, or a face, edge or
/// vertex of it picked in the view) and whether it is hidden.
fn body_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    d: &OpenDocument,
    lib: &Library,
    b: &Body,
    row: &crate::feature_tree::Row,
) -> AnyElement {
    let t = &state.theme;
    let key = format!("o-body-{}", b.id);
    let (selected, hidden) = (row.selected, row.hidden);
    // lit by a pick, its icon in the accent, as the feature tree's
    let icon = if row.related && !selected {
        t.ui.accent
    } else {
        t.ui.text_muted
    };
    // a modelling helper's mark in place of its kind's
    let helper = b.role == cad_core::properties::BodyRole::Helper;
    let mut r = TreeRow::new(
        key.clone(),
        row.depth as usize,
        ic(if helper { "construction" } else { row.icon }, 13., icon).into_any_element(),
        b.label.clone(),
    );
    if helper {
        r.tip = Some(cad_core::properties::BodyRole::Helper.means().text().into());
    }
    r.related = row.related;
    r.renaming = d
        .pane
        .typing
        .as_ref()
        .filter(|e| e.target == PartField::BodyName(b.id.clone()))
        .map(|e| e.buf.clone());
    if r.renaming.is_some() {
        r.probe = Some(edit_probe(d));
        r.rename_buf = Some(crate::field_mouse::part_buf());
    }
    r.selected = selected;
    r.dimmed = hidden;
    r.suffix = body_marks(state_entity, state, d, lib, b, &key);
    // its face finishes: a chevron folds them, a pill
    // counts them, lost ones apart
    let faces = crate::app_state::face_finishes::of_body(d, &b.id);
    if !faces.is_empty() {
        let folded = faces_folded_key(&b.id);
        r.chevron = Some((
            d.expanded.contains(&folded),
            "tree.toggle",
            json!({ "object": folded.to_string() }),
        ));
        let lost = faces.iter().filter(|(_, l)| *l).count();
        let kept = faces.len() - lost;
        let pill = |text: String, colour: cad_theme::Rgba| {
            div()
                .flex_none()
                .px(px(5.))
                .rounded(crate::kit::radius(8.))
                .border_1()
                .border_color(c(colour))
                .text_size(px(10.5))
                .text_color(c(colour))
                .child(text)
                .into_any_element()
        };
        let mut pills = vec![];
        if kept > 0 {
            let n = words::kept_faces(&kept).to_string();
            pills.push(pill(n, t.ui.text_muted));
        }
        if lost > 0 {
            pills.push(pill(words::lost_lost(&lost).to_string(), t.ui.warning));
        }
        pills.append(&mut r.suffix);
        r.suffix = pills;
    }
    // its part number: read here, typed in the
    // Configuration table; the name wins, the number sharing what is left. A
    // number that is only the body's own name (the part has no part number) is not said again beside the name: each thing is said
    // once. It is said in the name's tooltip, and the Configuration table
    // shows it; a clash or a problem still shows here.
    let only_name = |n: &cad_core::properties::BodyNumber| {
        n.part_number.shown.trim() == b.label.trim()
            && n.part_number.problems.is_empty()
            && !crate::app_state::body_numbers::clashes(d, &b.id, None)
    };
    let source = |n: &cad_core::properties::BodyNumber| {
        use cad_core::properties::BodySource;
        match n.part_number.source {
            BodySource::Part => words::FROM_THE_PARTS_RULE,
            BodySource::Body => words::FROM_ITS_OWN_RULE,
            BodySource::Configuration => words::TYPED_FOR_THIS_CONFIGURATION,
        }
    };
    if let Some(n) = crate::app_state::body_numbers::number_of(d, &b.id)
        && only_name(n)
    {
        r.tip = Some(words::its_own_part_its_part_number(source(n)).to_string());
        // its own part, said where its number is not
        r.suffix
            .push(ic("tag", 11., t.ui.text_faint).into_any_element());
    } else if let Some(n) = crate::app_state::body_numbers::number_of(d, &b.id) {
        let tip = words::its_part_number_configuration_its_own(source(n)).to_string();
        // a clash: its number in the warning's colour
        let clash = crate::app_state::body_numbers::clashes(d, &b.id, None);
        let tip = if clash {
            words::tip_bodies_of_different_shapes_are(&tip).to_string()
        } else {
            tip
        };
        let theme = t.clone();
        r.suffix.push(
            div()
                .id(gpui::SharedString::from(format!("{key}-number")))
                .flex_1()
                .min_w_0()
                .max_w(crate::kit::dense(130.))
                .flex()
                .items_center()
                .justify_end()
                .font_family(crate::assets::MONO)
                .text_size(px(11.))
                .gap(px(4.))
                .text_color(c(if !n.part_number.problems.is_empty() {
                    t.ui.error
                } else if clash {
                    t.ui.warning
                } else {
                    t.ui.text_faint
                }))
                .children(clash.then(|| ic("warn", 11., t.ui.warning)))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(n.part_number.shown.clone()),
                )
                .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
                .into_any_element(),
        );
    }
    let eye = body_eye(state_entity, t, &key, b, hidden);
    if hidden {
        r.pinned.push(eye);
    } else {
        r.actions = vec![eye];
        r.actions_w = 22.0;
    }
    r.pane_w = state.panel_w.get();
    // dragged to another place in the Outliner
    let me = json!({ "body": b.id.as_str() });
    r.drop = d
        .pane
        .body_drop
        .as_ref()
        .filter(|(k, _)| *k == me)
        .map(|(_, at)| *at);
    r.dragging = d.pane.body_carried.as_ref() == Some(&me);
    let st = state_entity.clone();
    let (id, name) = (b.id.to_string(), b.name.to_string());
    let menu = state_entity.clone();
    let menu_id = b.id.clone();
    let label = r.renaming.is_none().then(|| b.label.clone());
    let el = tree_row(state_entity, t, r);
    crate::outline_drag::row(el, state_entity, t, BODY_ROWS, me, label, false)
        // clicks: one selects (⌘ adds or takes one, Shift every body from
        // the last clicked), two rename, or edit how a tool
        // made it where Freeform keeps that
        .on_click(move |ev, _, cx| {
            let c = crate::shell::row_click(ev.modifiers());
            let (extend, range) = (c.extends(), c.ranges());
            st.update(cx, |s, cx| {
                if ev.click_count() >= 2 {
                    let twice =
                        crate::app_state::edit_note::double_click(s.active(), &id.as_str().into());
                    s.run(twice, json!({ "body": id }));
                } else {
                    s.run(
                        "selection.body",
                        json!({ "body": name, "extend": extend, "range": range }),
                    );
                }
                cx.notify();
            })
        })
        .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
            menu.update(cx, |s, cx| {
                s.open_body_menu(menu_id.clone(), at);
                cx.notify();
            });
        })
        .into_any_element()
}

/// What follows a body's name in its row, in the Outliner and wherever a
/// tree lists bodies (an Import's, Freeform's Features panel): a dot where Hide or Show is held over the display
/// state showing, its look (a click picks its finish), a mass typed over
/// its material's. `key` is the row's, unique in the window.
pub(crate) fn body_marks(
    state_entity: &Entity<AppState>,
    state: &AppState,
    d: &OpenDocument,
    lib: &Library,
    b: &Body,
    key: &str,
) -> Vec<AnyElement> {
    let t = &state.theme;
    let mut marks = Vec::new();
    // shown otherwise than the display state showing has it: Hide and
    // Show held on top of it (G's right half)
    let showing = d.state_showing();
    if showing.hidden.contains(&b.id) != d.hidden.contains(&crate::part_state::body_key(&b.id)) {
        marks.push(crate::display_states_view::change_dot(
            t,
            format!("{key}-chg"),
            words::not_in_name_yet_update_keeps(&showing.name).to_string(),
        ));
    }
    // what it looks like, after its name, its finish the display state
    // showing's
    let finish = d.finish_of(b).map(str::to_owned);
    {
        let look = lib.look(b.material.as_deref(), finish.as_deref());
        // by name
        let material = b
            .material
            .as_deref()
            .map(|m| d.look_name(LookKind::Material, m));
        let named = finish.as_deref().map(|f| d.look_name(LookKind::Finish, f));
        let what = match (&material, &named) {
            (Some(m), Some(f)) => format!("{m}, {f}"),
            (Some(m), None) => m.clone(),
            (None, Some(f)) => f.clone(),
            (None, None) => words::RAW.text().into(),
        };
        // a click picks its finish in the display state showing, without
        // the Materials tab (the Details board)
        let tip = words::what_a_click_picks_its_finish(&d.state_showing().name, &what).to_string();
        let theme = t.clone();
        let st = state_entity.clone();
        let body = b.id.clone();
        let chip = match &look {
            Some(look) => look_chip(look, 14.),
            None => ic("chip-raw", 14., t.ui.text_faint).into_any_element(),
        };
        // the part's material, shown on a body with none of its own: faint
        let from_part = finish.is_none() && crate::part_state::material_from_part(d, b);
        let tip = if from_part {
            words::tip_the_material_is_the_parts(&tip).to_string()
        } else {
            tip
        };
        let chip = div()
            .when(from_part, |d| d.opacity(0.45))
            .child(chip)
            .into_any_element();
        marks.push(
            div()
                .id(gpui::SharedString::from(format!("{key}-look")))
                .flex_none()
                .child(chip)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |ev, _, cx| {
                    cx.stop_propagation();
                    let at = (f32::from(ev.position().x), f32::from(ev.position().y));
                    st.update(cx, |s, cx| {
                        s.commit_typing();
                        s.open_finish_menu(body.clone(), at);
                        cx.notify();
                    })
                })
                .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
                .into_any_element(),
        );
    }
    // a mass typed over its material's: a mark after its
    // look that opens Mass Properties at it
    if let Some(o) = b.mass.and_then(cad_core::mass::MassOverride::some_typed) {
        let axes: Vec<&str> = ["X", "Y", "Z"]
            .into_iter()
            .zip(o.centre)
            .filter(|(_, v)| v.is_some())
            .map(|(a, _)| a)
            .collect();
        let mut tip = match o.mass {
            Some(kg) => words::mass_typed_kg(d.units.show(kg, Quantity::Mass)).to_string(),
            None => String::new(),
        };
        if !axes.is_empty() {
            if !tip.is_empty() {
                tip.push_str(" · ");
            }
            tip.push_str(
                &words::centre_typed_on_join(&axes.join(cad_words::app::LIST_SEPARATOR.text()))
                    .to_string(),
            );
        }
        let theme = t.clone();
        marks.push(
            div()
                .id(gpui::SharedString::from(format!("{key}-mass")))
                .flex_none()
                .size(crate::kit::dense(16.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(4.))
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(ic("mass", 12., t.ui.text_muted))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click({
                    let st = state_entity.clone();
                    let args = json!({ "body": b.id.to_string(), "open": true });
                    move |_, _, cx| {
                        cx.stop_propagation();
                        st.update(cx, |s, cx| {
                            s.commit_typing();
                            s.run("evaluate.body_details", args.clone());
                            cx.notify();
                        })
                    }
                })
                .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
                .into_any_element(),
        );
    }
    // how a tool made it, while the body is as it left it (Freeform's
    // note): the tool's mark at the row's end, gone with nothing said once
    // another tool changes the body
    if let Some(tool) = b.made.as_deref().filter(|_| d.is_free()) {
        let theme = t.clone();
        let tip = words::made_by_tool(&tool).to_string();
        let note = crate::app_state::edit_note::what_edit_does(tool, &b.label);
        marks.push(
            div()
                .id(gpui::SharedString::from(format!("{key}-made")))
                .flex_none()
                .size(crate::kit::dense(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(5.))
                .bg(c(t.ui.bg_base))
                .border_1()
                .border_color(c(t.ui.border))
                .child(ic(
                    crate::app_state::edit_note::made_icon(tool),
                    12.,
                    t.ui.accent,
                ))
                .tooltip(move |_, cx| {
                    Tooltip::why(tip.clone(), None, Some(note.clone()), &theme, cx)
                })
                .into_any_element(),
        );
    }
    marks
}

/// A body's eye in its row: Hide, Show while it is hidden.
pub(crate) fn body_eye(
    state_entity: &Entity<AppState>,
    t: &Theme,
    key: &str,
    b: &Body,
    hidden: bool,
) -> AnyElement {
    row_toggle(
        state_entity,
        t,
        format!("{key}-eye"),
        if hidden { "hide" } else { "eye" },
        if hidden {
            words::SHOW.text()
        } else {
            words::HIDE.text()
        },
        !hidden,
        "body.toggle_visible",
        json!({ "body": b.id.to_string() }),
    )
}

fn empty_note(t: &Theme, text: &'static str) -> Div {
    div()
        .px(crate::kit::dense(10.))
        .py(crate::kit::dense(10.))
        .text_size(px(11.5))
        .text_color(c(t.ui.text_faint))
        .child(text)
}

// ---------------------------------------------------------- materials tab

/// Apply with no body selected: picks bodies from then on (lit while it
/// does).
fn apply_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    d: &OpenDocument,
    kind: LookKind,
    name: Option<&str>,
    id: String,
) -> AnyElement {
    let on = d.pane.applying.as_ref() == Some(&(kind, name.map(str::to_owned)));
    let args = json!({ "kind": kind.arg(), "name": name });
    if on {
        // applying: the button says so, and ends it
        let st = state_entity.clone();
        let (accent, fg) = (c(t.ui.accent), c(t.ui.accent_fg));
        return div()
            .id(gpui::SharedString::from(id))
            .px(crate::kit::dense(6.))
            .h(crate::kit::dense(18.))
            .flex()
            .items_center()
            .rounded(crate::kit::radius(4.))
            .bg(accent)
            .text_size(px(10.5))
            .text_color(fg)
            .child(words::DONE.text())
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                st.update(cx, |s, cx| {
                    s.run("selection.clear", Value::Null);
                    cx.notify();
                })
            })
            .into_any_element();
    }
    row_button(
        state_entity,
        t,
        id,
        words::APPLY.text(),
        words::CLICK_BODIES_TO_APPLY_IT_TO.text(),
        "look.apply",
        args,
    )
}

/// The Materials tab: Materials | Finishes
/// with New Category and New beside them, the search, the tree of
/// categories (`look_tree`) under the fixed row (None, Raw), and the
/// selected entry's card at the foot. The Materials panel, or the
/// Finishes panel (`kind`): each its own panel.
pub fn materials(state_entity: &Entity<AppState>, state: &AppState, kind: LookKind) -> AnyElement {
    let t = &state.theme;
    let Some(d) = state.active() else {
        return div().into_any_element();
    };
    let k = kind.arg();
    let pane_w = state.panel_w.get();
    // the library's rows show the library's own; the
    // part's, what it sees (a slider's preview too)
    let app = &state.library;
    let lib = d.library();
    let selected_bodies = d.selected_bodies();
    // an assembly's Finishes: Apply sets a finish over the
    // selected components' parts', in the state showing
    let assembly = d.state.assembly.is_some();
    let components = if assembly {
        crate::assembly_state::selected_components(d)
    } else {
        vec![]
    };
    // the part's row picked: a material goes on the part
    let to_part = crate::part_state::part_target(d);
    let takes = to_part || !selected_bodies.is_empty() || !components.is_empty();
    let apply_label = match kind {
        LookKind::Material => crate::part_state::material_target_label(d),
        LookKind::Finish => crate::app_state::face_finishes::finish_target_label(d),
    }
    .unwrap_or_else(|| words::APPLY.text().to_owned());
    // what makes things in it
    let noun = match kind {
        LookKind::Material => words::MATERIAL.text(),
        LookKind::Finish => words::FINISH.text(),
    };
    let new = (!assembly).then(|| {
        small_icon(
            state_entity,
            t,
            format!("mt-new-{k}"),
            "plus",
            15.,
            words::new_noun(&noun).to_string(),
            "look.new",
            json!({ "kind": k }),
            false,
        )
    });
    let library = small_icon(
        state_entity,
        t,
        format!("mt-library-{k}"),
        "library",
        15.,
        cad_words::ui::look_library::OPEN_THE_LIBRARY
            .text()
            .to_owned(),
        "library.show",
        json!({ "kind": "material" }),
        false,
    );
    // the search, + beside it: the tree follows each key; one search typed
    // in at a time, the panel worked in last's
    let typing = d
        .pane
        .typing
        .as_ref()
        .filter(|e| e.target == PartField::LookSearch && state.looks.section == kind);
    let query = typing
        .map(|e| e.text.clone())
        .unwrap_or_else(|| state.looks.search(kind).to_owned());
    let search = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(crate::kit::dense(2.))
        .pt(crate::kit::dense(4.))
        .pr(crate::kit::dense(6.))
        .child(div().flex_1().min_w_0().child(search_field(
            state_entity,
            t,
            d,
            typing,
            &query,
            kind,
        )))
        .children(new)
        .child(library);
    // the tree: the organisation's, the user's and the app's own, then the
    // part's below them
    let rows = look_tree::sections(
        app,
        &lib,
        &d.own_looks,
        kind,
        &d.stood_in(kind),
        &state.looks.open,
        &query,
    );
    let selected = d
        .pane
        .look_selected
        .as_ref()
        .filter(|s| s.0 == kind)
        .map(|s| s.1.as_str());
    let lit = look_tree::lit(&rows, selected, d.pane.look_under.as_deref());
    let stood_in = app.stood_in(kind);
    let mut list = div().flex().flex_col().pb(crate::kit::dense(8.));
    // which the selected bodies have
    let showing = d.state_showing();
    let part_material = d.state.part.as_ref().and_then(|p| p.material.clone());
    let part_finish = showing.part_finish.clone();
    let target = crate::app_state::face_finishes::finish_target(d);
    // two references to one entry, an id and a name from before ids too
    let same = |a: Option<&str>, b: Option<&str>| match (a, b) {
        (Some(a), Some(b)) => lib.same(kind, a, b),
        (a, b) => a == b,
    };
    let has = |name: Option<&str>| {
        if to_part {
            return match kind {
                LookKind::Material => same(part_material.as_deref(), name),
                LookKind::Finish => same(part_finish.as_deref(), name),
            };
        }
        if assembly {
            return takes
                && components.iter().all(|c| {
                    showing
                        .finishes
                        .get(c)
                        .is_some_and(|f| same(f.as_deref(), name))
                });
        }
        // faces picked: each face's own, else its body's
        if let (LookKind::Finish, Some(FinishTarget::Faces(faces))) = (kind, &target) {
            return faces
                .iter()
                .all(|e| same(crate::app_state::face_finishes::finish_of_face(d, e), name));
        }
        takes
            && selected_bodies.iter().all(|b| match kind {
                LookKind::Material => same(b.material.as_deref(), name),
                LookKind::Finish => same(d.finish_of(b), name),
            })
    };
    if query.trim().is_empty() {
        list = list.child(fixed_look_row(
            state_entity,
            t,
            d,
            pane_w,
            kind,
            takes,
            has(None),
            &apply_label,
        ));
    }
    if rows.is_empty() && !query.trim().is_empty() {
        list = list.child(
            div()
                .px(crate::kit::dense(10.))
                .py(crate::kit::dense(10.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(words::no_plural_match_query(&kind.plural(), &query.trim()).to_string()),
        );
    }
    for (row, lit) in rows.iter().zip(lit) {
        list = list.child(match &row.kind {
            RowKind::Divider => div()
                .h(px(1.))
                .mx(crate::kit::dense(10.))
                .my(crate::kit::dense(6.))
                .bg(c(t.ui.border))
                .into_any_element(),
            RowKind::Category { .. } | RowKind::Uncategorized { .. } => {
                category_row(state_entity, t, pane_w, kind, row)
            }
            RowKind::Owner { owner, count } => {
                use look_tree::Owner;
                let title = match owner {
                    Owner::Organisation => {
                        state.library_org().unwrap_or(words::ORGANISATION.text())
                    }
                    Owner::Mine => cad_words::ui::look_library::MY_LIBRARY.text(),
                    Owner::BuiltIn => words::BUILT_IN.text(),
                };
                own_heading(t, title, *count)
            }
            RowKind::Own { count } => {
                own_heading(t, &words::in_this_what(d.what()).to_string(), *count)
            }
            RowKind::Imported { count } => own_heading(
                t,
                match kind {
                    LookKind::Material => words::IMPORTED_MATERIALS.text(),
                    LookKind::Finish => words::IMPORTED_FINISHES.text(),
                },
                *count,
            ),
            RowKind::Entry { id, name, under } => {
                let shows = (lit == Lit::Selected && state.looks.to_show.get())
                    .then(|| state.looks.to_show.clone());
                let applying = d.pane.applying.as_ref() == Some(&(kind, Some(id.clone())));
                let own = under == look_tree::OWN;
                let row = entry_row(
                    state_entity,
                    t,
                    d,
                    &lib,
                    EntryRow {
                        app,
                        own,
                        edited: !own && d.owns_look(kind, id),
                        in_use: stood_in.contains(id),
                        pane_w,
                        kind,
                        row,
                        id,
                        name,
                        under,
                        lit,
                        current: has(Some(id)),
                        takes,
                        applying,
                        apply_label: &apply_label,
                    },
                );
                match shows {
                    Some(shows) => div()
                        .relative()
                        .child(row)
                        .child(
                            gpui::canvas(
                                move |bounds, window, _| {
                                    if shows.take() {
                                        window.request_autoscroll(bounds);
                                    }
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .size_full(),
                        )
                        .into_any_element(),
                    None => row,
                }
            }
        });
    }
    let (scroller, scroll) = crate::controls::scroll_y(match kind {
        LookKind::Material => "part-materials-scroll",
        LookKind::Finish => "part-finishes-scroll",
    });
    let scroller = scroller
        .flex_1()
        .min_h_0()
        .px(crate::kit::dense(6.))
        .child(list);
    let mut out = div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(6.))
        .child(search)
        .child(crate::controls::with_thumb(scroller, scroll, true, t));
    // an entry's card edits it as the part's own: a part's alone
    if let Some(name) = selected.filter(|_| !assembly) {
        out = out.children(look_card(state, t, d, app, &lib, kind, name));
    }
    out.into_any_element()
}

/// The search above the tree: click to type, Esc or × empties it.
fn search_field(
    state_entity: &Entity<AppState>,
    t: &Theme,
    d: &OpenDocument,
    typing: Option<&crate::part_state::PartEdit>,
    query: &str,
    kind: LookKind,
) -> AnyElement {
    let k = kind.arg();
    let mut field = div()
        .id(gpui::SharedString::from(format!("mt-search-{k}")))
        .relative()
        .flex_none()
        .mx(crate::kit::dense(8.))
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if typing.is_some() {
            t.ui.border_focus
        } else {
            t.ui.border
        }))
        .text_size(px(12.5))
        .text_color(c(t.ui.text))
        .cursor_text()
        .child(ic("search", 12., t.ui.text_faint));
    // a press puts the caret where it lands (and starts typing), a drag
    // selects (field_mouse)
    let mouse = crate::field_mouse::Mouse::new(
        state_entity,
        typing.map_or(query, |e| e.buf.text.as_str()),
        crate::assets::SANS,
        12.5,
        crate::field_mouse::part_buf_for(PartField::LookSearch),
        move |s| s.run("look.edit_search", json!({ "kind": k })),
    );
    field = match typing {
        Some(e) => field.child(edit_probe(d)).child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(mouse.wrap(typed_text(t, &e.buf))),
        ),
        None if query.is_empty() => field.child(
            div()
                .flex_1()
                .text_color(c(t.ui.text_faint))
                .child(words::search_plural(&kind.plural()).to_string()),
        ),
        None => field.child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(mouse.wrap(div().truncate().child(query.to_owned()))),
        ),
    };
    let mut field = mouse.on(field);
    if !query.is_empty() {
        let st = state_entity.clone();
        let theme = t.clone();
        field = field.child(
            div()
                .id(gpui::SharedString::from(format!("mt-search-clear-{k}")))
                .flex_none()
                .size(crate::kit::dense(16.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(4.))
                .hover(move |s| s.bg(c(theme.ui.bg_hover)))
                .cursor_pointer()
                .child(ic("x", 10., t.ui.text_muted))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    st.update(cx, |s, cx| {
                        s.run("look.search", json!({ "text": "", "kind": k }));
                        cx.notify();
                    })
                }),
        );
    }
    field.into_any_element()
}

/// The fixed first row: no material, or Raw (the material shows), with
/// its Apply.
fn fixed_look_row(
    state_entity: &Entity<AppState>,
    t: &Theme,
    d: &OpenDocument,
    pane_w: f32,
    kind: LookKind,
    takes: bool,
    current: bool,
    apply_label: &str,
) -> AnyElement {
    let k = kind.arg();
    let key = format!("mrow-{k}-fixed");
    let mut tr = TreeRow::new(
        key.clone(),
        0,
        fixed_chip(t, kind, 16.),
        cad_core::materials::fixed_row_shown(kind).into(),
    );
    if current {
        tr.suffix.push(
            div()
                .flex_none()
                .child(ic("check", 12., t.ui.accent))
                .into_any_element(),
        );
    }
    tr.pane_w = pane_w;
    if takes {
        tr.pinned = vec![row_button(
            state_entity,
            t,
            format!("mt-apply-{k}-fixed"),
            apply_label.to_owned(),
            match kind {
                LookKind::Material => words::TAKE_THE_MATERIAL_OFF_A_BODY.text(),
                LookKind::Finish => words::TAKE_THE_FINISH_OFF_THE_ONE.text(),
            },
            "look.apply",
            json!({ "kind": k, "name": Value::Null }),
        )];
    } else {
        // what it means, until Apply needs the room
        tr.meta = Some(
            div()
                .child(match kind {
                    LookKind::Material => words::MODELLING_LOOK.text(),
                    LookKind::Finish => words::THE_MATERIAL_SHOWS.text(),
                })
                .into_any_element(),
        );
        tr.actions = vec![apply_button(
            state_entity,
            t,
            d,
            kind,
            None,
            format!("mt-apply-{k}-fixed"),
        )];
        tr.actions_w = 44.0;
        tr.keep_actions = d.pane.applying.as_ref() == Some(&(kind, None));
    }
    tree_row(state_entity, t, tr).into_any_element()
}

/// A category's row (the library's): its chevron and count;
/// a click opens or closes it. The library is not changed from the tab: no rename, menu or drag.
fn category_row(
    state_entity: &Entity<AppState>,
    t: &Theme,
    pane_w: f32,
    kind: LookKind,
    row: &look_tree::Row,
) -> AnyElement {
    let k = kind.arg();
    let rkey = row.key();
    let key = format!("mrow-{k}-{rkey}");
    let (id, label, count, open, chevron) = match &row.kind {
        RowKind::Category {
            id,
            name,
            count,
            open,
            chevron,
            ..
        } => (Some(id.clone()), name.clone(), *count, *open, *chevron),
        RowKind::Uncategorized { count, open, .. } => (
            None,
            words::NOT_IN_A_CATEGORY.text().to_owned(),
            *count,
            *open,
            true,
        ),
        _ => return div().into_any_element(),
    };
    let at = match &row.kind {
        RowKind::Uncategorized { under, .. } => under,
        _ => id.as_ref().unwrap_or(&rkey),
    };
    let toggle = json!({ "kind": k, "category": at });
    let mut tr = TreeRow::new(
        key,
        row.depth,
        ic("d-folder", 13., t.ui.text_muted).into_any_element(),
        label,
    );
    tr.chevron = chevron.then(|| (!open, "look.toggle_category", toggle.clone()));
    tr.secondary = id.is_none();
    tr.meta = Some(div().child(count.to_string()).into_any_element());
    tr.pane_w = pane_w;
    let st = state_entity.clone();
    tree_row(state_entity, t, tr)
        .on_click(move |ev, _, cx| {
            if ev.click_count() == 1 && chevron {
                st.update(cx, |s, cx| {
                    s.run("look.toggle_category", toggle.clone());
                    cx.notify();
                })
            }
        })
        .into_any_element()
}

/// Whose the entries below are: the organisation's, the user's,
/// the app's own; "In this part" over the part's own, or
/// "Imported materials" over those an Import brought; and how
/// many there are.
fn own_heading(t: &Theme, title: &str, count: usize) -> AnyElement {
    div()
        .flex()
        .items_center()
        .px(crate::kit::dense(8.))
        .pt(crate::kit::dense(12.))
        .pb(crate::kit::dense(4.))
        .child(crate::kit::heading(t, title))
        .child(div().flex_1())
        .child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(count.to_string()),
        )
        .into_any_element()
}

/// What an entry's row needs beyond the pane's.
struct EntryRow<'a> {
    app: &'a Library,
    /// One of the part's own, under "In this part".
    own: bool,
    /// The library's, the part having its own of the name.
    edited: bool,
    /// The app's own, listed beside the library's of its name because the
    /// part uses it.
    in_use: bool,
    pane_w: f32,
    kind: LookKind,
    row: &'a look_tree::Row,
    /// Its id, what its commands name it by.
    id: &'a str,
    /// The name it shows.
    name: &'a str,
    under: &'a str,
    lit: Lit,
    /// The selected bodies have it.
    current: bool,
    /// Bodies are selected: Apply puts it on them.
    takes: bool,
    /// Its Apply is picking bodies.
    applying: bool,
    /// What its Apply says, naming what it goes on.
    apply_label: &'a str,
}

/// A material's or finish's row, the library's under a category or the
/// part's own: its sphere, its name, its density (materials), Apply on
/// hover; a click selects it here, a double-click renames one of the
/// part's own, a right-click offers what it can do. A library row whose
/// name the part has its own of says "edited".
fn entry_row(
    state_entity: &Entity<AppState>,
    t: &Theme,
    d: &OpenDocument,
    lib: &Library,
    e: EntryRow,
) -> AnyElement {
    let (kind, name) = (e.kind, e.id);
    let k = kind.arg();
    let rkey = e.row.key();
    let key = format!("mrow-{k}-{rkey}");
    let chip = match lib.look_of(kind, name) {
        Some(l) => look_chip(&l, 16.),
        None => fixed_chip(t, kind, 16.),
    };
    let mut tr = TreeRow::new(key.clone(), e.row.depth, chip, e.name.to_owned());
    tr.selected = e.lit == Lit::Selected;
    tr.echo = e.lit == Lit::Elsewhere;
    tr.secondary = e.edited;
    // renamed in the row that is the selection
    if tr.selected && e.own {
        tr.renaming = d
            .pane
            .typing
            .as_ref()
            .filter(|x| x.target == PartField::LookName(kind, name.to_owned()))
            .map(|x| x.buf.clone());
        if tr.renaming.is_some() {
            tr.probe = Some(edit_probe(d));
            tr.rename_buf = Some(crate::field_mouse::part_buf());
        }
    }
    if e.current {
        tr.suffix.push(
            div()
                .flex_none()
                .child(ic("check", 12., t.ui.accent))
                .into_any_element(),
        );
    }
    let faint = c(if tr.selected || tr.echo {
        t.ui.text
    } else {
        t.ui.text_faint
    });
    // the library's is newer than the part's
    let said = if e.edited {
        match crate::look_library::behind(e.app, &d.own_looks, kind, name) {
            Some(_) => Some(words::OLDER.text()),
            None => Some(words::EDITED.text()),
        }
    } else {
        e.in_use.then(|| words::IN_USE.text())
    };
    if let Some(said) = said {
        tr.meta = Some(div().text_color(faint).child(said).into_any_element());
    } else if let Some(bulk) = lib
        .material(name)
        .filter(|_| kind == LookKind::Material)
        .and_then(|m| m.bulk())
    {
        let family: gpui::SharedString = crate::assets::MONO.into();
        tr.meta = Some(
            div()
                .font_family(family)
                .text_color(faint)
                .child(d.units.number(bulk, Quantity::Density).to_string())
                .into_any_element(),
        );
    }
    let apply_id = format!("mt-apply-{k}-{rkey}");
    tr.actions = vec![if e.takes {
        row_button(
            state_entity,
            t,
            apply_id,
            e.apply_label.to_owned(),
            words::APPLY_TO_WHAT_IS_SELECTED.text(),
            "look.apply",
            json!({ "kind": k, "name": name }),
        )
    } else {
        apply_button(state_entity, t, d, kind, Some(name), apply_id)
    }];
    // as wide as what it says (Apply to Part, Apply to a body's name)
    tr.actions_w = if e.takes {
        (16.0 + 5.6 * e.apply_label.chars().count() as f32).clamp(44.0, 150.0)
    } else {
        44.0
    };
    tr.keep_actions = e.applying;
    tr.pane_w = e.pane_w;
    let mut el = tree_row(state_entity, t, tr);
    let st = state_entity.clone();
    let select = json!({ "kind": k, "name": name, "under": e.under });
    let rename = json!({ "kind": k, "name": name });
    let own = e.own;
    el = el.on_click(move |ev, _, cx| {
        st.update(cx, |s, cx| {
            if ev.click_count() >= 2 && own {
                s.run("part.rename", rename.clone());
            } else {
                s.run("look.select", select.clone());
            }
            cx.notify();
        })
    });
    let menu = state_entity.clone();
    let (menu_name, under) = (name.to_owned(), e.under.to_owned());
    el.on_mouse_down(MouseButton::Right, move |ev, _, cx| {
        cx.stop_propagation();
        let at = (f32::from(ev.position.x), f32::from(ev.position.y));
        menu.update(cx, |s, cx| {
            s.open_look_menu(kind, &menu_name, Some(under.clone()), at);
            cx.notify();
        });
    })
    .into_any_element()
}

/// The selected entry's card at the foot of the tab (G1): its sphere, its
/// name and density, the library's categories it is in as tags, or, one
/// of the part's own, that it is. `app` is the library, `lib` what the
/// part sees.
fn look_card(
    state: &AppState,
    t: &Theme,
    d: &OpenDocument,
    app: &Library,
    lib: &Library,
    kind: LookKind,
    name: &str,
) -> Option<AnyElement> {
    let look = lib.look_of(kind, name)?;
    let shown = lib.name_of(kind, name).unwrap_or(name).to_owned();
    let family: gpui::SharedString = crate::assets::MONO.into();
    let mut top = div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .child(look_chip(&look, 18.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(shown),
        );
    if let Some(bulk) = lib
        .material(name)
        .filter(|_| kind == LookKind::Material)
        .and_then(|m| m.bulk())
    {
        top = top.child(
            div()
                .flex_none()
                .font_family(family)
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .child(d.units.show(bulk, Quantity::Density).to_string()),
        );
    }
    // the library's categories it is in, or whose it is
    let mut tags = div()
        .flex()
        .flex_wrap()
        .gap(crate::kit::dense(4.))
        .text_size(px(11.5));
    // a version is where its material is
    let base = (kind == LookKind::Material)
        .then(|| lib.base_of(name))
        .flatten();
    if d.owns_look(kind, name) {
        let said = if crate::look_library::behind(app, &d.own_looks, kind, name).is_some() {
            cad_words::ui::look_library::A_NEW_REVISION_IS_AVAILABLE
                .text()
                .to_owned()
        } else if d.look_imported(kind, name) {
            words::IMPORTED_FROM_ANOTHER_PART.text().to_owned()
        } else if d.own_looks.as_copied(app, kind, name) {
            cad_words::ui::look_library::THE_SAME_AS_THE_LIBRARYS
                .text()
                .to_owned()
        } else if crate::look_library::both_changed(app, &d.own_looks, kind, name) {
            cad_words::ui::look_library::CHANGED_HERE_AND_IN_THE_LIBRARY
                .text()
                .to_owned()
        } else if d.own_looks.reverts_to(app, kind, name).is_some() {
            // a copy of a library entry
            words::changed_in_this_what_only_the(d.what()).to_string()
        } else {
            words::only_in_this_what(d.what()).to_string()
        };
        tags = tags
            .text_color(c(t.ui.text_muted))
            .child(div().w_full().min_w_0().child(said));
    } else {
        // whose it is, on a line of its own
        tags = tags.children(whose_said(state, kind, name).map(|whose| {
            div()
                .w_full()
                .truncate()
                .text_color(c(t.ui.text_muted))
                .child(whose)
        }));
        for (i, id) in app
            .categories_of(kind, base.map_or(name, |b| b.id.as_str()))
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            let Some(cat) = app.category(id) else {
                continue;
            };
            let path = app.category_path_shown(id);
            let theme = t.clone();
            tags = tags.child(
                div()
                    .id(("mt-tag", i))
                    .h(crate::kit::dense(20.))
                    .px(crate::kit::dense(6.))
                    .flex()
                    .items_center()
                    .rounded(crate::kit::radius(4.))
                    .bg(c(t.ui.bg_selected))
                    .text_color(c(t.ui.text))
                    .child(cat.shown_name().to_owned())
                    .tooltip(move |_, cx| Tooltip::view(path.clone(), None, &theme, cx)),
            );
        }
    }
    Some(
        div()
            .id("mt-card")
            .flex_none()
            .mx(crate::kit::dense(8.))
            .mb(crate::kit::dense(8.))
            .p(crate::kit::dense(10.))
            .flex()
            .flex_col()
            .gap(crate::kit::dense(6.))
            .rounded(crate::kit::radius(8.))
            .bg(c(t.ui.bg_base))
            .text_size(px(12.5))
            .child(top)
            .child(tags)
            .into_any_element(),
    )
}

// ---------------------------------------------------------- material panel

/// The selected material's or finish's panel, at the view's bottom left
/// (the drawing's style panel): what it looks like and, for a material,
/// how heavy it is.
pub fn material_panel(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let t = &state.theme;
    let d = state.active()?;
    // one floating panel at a time (an evaluation's)
    if d.feature_tool.is_some() || d.session().is_some() || d.evaluate.panel.is_some() {
        return None;
    }
    let (kind, name) = d.pane.look_selected.clone()?;
    d.pane.tab_order.begin(LOOK_FORM);
    let lib = d.library();
    let look = lib.look_of(kind, &name)?;
    // what it is called: `name` is its id
    let shown = lib.name_of(kind, &name).unwrap_or(&name).to_owned();
    // the part's own is renamed and deleted here; the library's is copied
    // into the part by a change
    let own = d.owns_look(kind, &name);
    // a copy of a library entry: Revert to Library
    let copy_of = d
        .own_looks
        .reverts_to(&state.library, kind, &name)
        .is_some();
    let k = kind.arg();
    // header: the chip, the name, what it is
    let mut header = div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .child(look_chip(&look, 22.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(shown.clone()),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(c(t.ui.text_faint))
                .child(match kind {
                    LookKind::Material => words::MATERIAL.text(),
                    LookKind::Finish => words::FINISH.text(),
                }),
        );
    // its own button says so below
    let behind = crate::look_library::behind(&state.library, &d.own_looks, kind, &name);
    if own && behind.is_none() {
        let (id, icon, tip) = match copy_of {
            true => (
                "mt-panel-revert",
                "undo",
                words::REVERT_TO_THE_LIBRARYS.text().to_owned(),
            ),
            false => (
                "mt-panel-delete",
                "trash",
                words::delete_name(&shown).to_string(),
            ),
        };
        header = header.child(small_icon(
            state_entity,
            t,
            id.into(),
            icon,
            13.,
            tip,
            "look.delete",
            json!({ "kind": k, "name": name }),
            true,
        ));
    }
    // what it is set to, between its name and its keys
    let mut p = div()
        .flex_none()
        .w_full()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(8.));
    // the library's is newer than what the part was saved with
    if let Some(b) = behind {
        use cad_words::ui::look_library as said;
        let update = panel_button(
            state_entity,
            t,
            "mt-use-latest",
            "refresh",
            said::UPDATE.text(),
            "look.delete",
            json!({ "kind": k, "name": name }),
        )
        .flex_none();
        let update = match behind_said(state, b) {
            Some(tip) => {
                let theme = t.clone();
                update.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
            }
            None => update,
        };
        p = p.child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.warning))
                        .child(said::A_NEW_REVISION_IS_AVAILABLE.text()),
                )
                .child(crate::kit::unless_refused(
                    "mt-use-library",
                    "look.delete",
                    div().child(update),
                    t,
                )),
        );
    }
    if !own && crate::kit::refused("look.set").is_none() {
        p = p.child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(words::a_change_here_applies_only_to(d.what()).to_string()),
        );
    }
    // the name: the library's is not renamed here
    p = p.child(crate::kit::unless_refused(
        "mt-name",
        "look.set",
        row(
            t,
            words::NAME.text(),
            if !own {
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap(crate::kit::dense(2.))
                    .child(
                        div()
                            .truncate()
                            .text_color(c(t.ui.text))
                            .child(shown.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(10.5))
                            .text_color(c(t.ui.text_faint))
                            .child(if Library::is_builtin(kind, &name) {
                                words::BUILT_IN.text().to_owned()
                            } else {
                                whose_said(state, kind, &name)
                                    .unwrap_or_else(|| words::LIBRARY.text().to_owned())
                            }),
                    )
                    .into_any_element()
            } else {
                let field = PartField::LookName(kind, name.clone());
                let typing = d.pane.typing.as_ref().filter(|e| e.target == field);
                // a press puts the caret where it lands (and starts renaming),
                // a drag selects (field_mouse)
                let args = json!({ "kind": k, "name": name });
                d.pane
                    .tab_order
                    .add(LOOK_FORM, field.clone(), "part.rename", args.clone());
                let mouse = crate::field_mouse::Mouse::new(
                    state_entity,
                    typing.map_or(shown.as_str(), |e| e.buf.text.as_str()),
                    crate::assets::SANS,
                    12.5,
                    crate::field_mouse::part_buf_for(field.clone()),
                    move |s| {
                        s.commit_typing();
                        s.run("part.rename", args.clone());
                    },
                );
                match typing {
                    Some(e) => {
                        let el = div()
                            .id("mt-panel-name")
                            .h(crate::kit::dense(26.))
                            .px(crate::kit::dense(8.))
                            .flex()
                            .items_center()
                            .rounded(crate::kit::radius(6.))
                            .bg(c(t.ui.bg_base))
                            .border_1()
                            .border_color(c(t.ui.accent))
                            .relative()
                            .child(edit_probe(d))
                            .child(mouse.wrap(typed_text(t, &e.buf)));
                        mouse.on(el).into_any_element()
                    }
                    None => {
                        let el = div()
                            .id("mt-panel-name")
                            .h(crate::kit::dense(26.))
                            .px(crate::kit::dense(8.))
                            .flex()
                            .items_center()
                            .rounded(crate::kit::radius(6.))
                            .bg(c(t.ui.bg_base))
                            .border_1()
                            .border_color(c(t.ui.border))
                            .hover(|s| s.border_color(c(t.ui.border_strong)))
                            .cursor(gpui::CursorStyle::IBeam)
                            .text_color(c(t.ui.text_strong))
                            .child(mouse.wrap(shown.clone()));
                        mouse.on(el).into_any_element()
                    }
                }
            },
        ),
        t,
    ));
    // what it weighs: under its look, or, of a version, over it, which is what
    // a version is for
    let weighs = lib
        .material(&name)
        .filter(|_| kind == LookKind::Material)
        .map(|m| weight_rows(state_entity, t, d, &name, m));
    let version =
        lib.material(&name).is_some_and(|m| m.fill.is_some()) && kind == LookKind::Material;
    let (over, under) = match version {
        true => (weighs, None),
        false => (None, weighs),
    };
    p = p.children(over.into_iter().flatten());
    let hex = input(
        state_entity,
        t,
        d,
        PartField::LookColor(kind, name.clone()),
        json!({ "field": "look_color", "kind": k, "name": name }),
        look.color.hex(),
        None,
    );
    p = p.children(crate::look_controls::rows(
        state_entity,
        t,
        &look,
        "look.set",
        json!({ "kind": k, "name": name }),
        hex,
        format!("mt-colour/{k}/{name}"),
    ));
    p = p.children(under.into_iter().flatten());
    p = p.children(save_row(state_entity, state, d, kind, &name));
    let keys = key_row(
        state,
        t,
        vec![
            ("look.duplicate", words::KEY_DUPLICATE.text()),
            ("escape", words::KEY_CLOSE.text()),
        ],
    );
    let (rows, handle) = crate::controls::scroll_y(format!("mt-panel/{k}/{name}"));
    let rows = rows.min_h_0().w_full().flex().flex_col().child(p);
    let panel = pane(t)
        .w(crate::kit::dense(300.))
        .max_h_full()
        .min_h_0()
        .p(crate::kit::dense(12.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(8.))
        .text_size(px(12.5))
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
        .child(header.flex_none())
        .child(crate::controls::with_thumb(rows, handle, false, t))
        .child(keys.flex_none());
    // up to what is at the view's top, and what does not fit scrolls: a wood's
    // settings in a small window
    let top = match free_select_pane_shows(state) {
        true => free_select_pane_reach() + 8.,
        false => 12.,
    };
    Some(
        div()
            .absolute()
            .left(px(12.))
            .top(px(top))
            .bottom(px(12.))
            .flex()
            .flex_col()
            .justify_end()
            .child(panel)
            .into_any_element(),
    )
}

/// A small button in the material panel: its icon, its label.
fn panel_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    icon: &'static str,
    label: &str,
    cmd: &'static str,
    args: Value,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .max_w_full()
        .h(crate::kit::dense(24.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(5.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border))
        .hover(|s| s.border_color(c(t.ui.border_strong)))
        .cursor_pointer()
        .text_size(px(11.5))
        .text_color(c(t.ui.text))
        .child(div().flex_none().child(ic(icon, 10., t.ui.text_muted)))
        .child(div().min_w_0().truncate().child(label.to_owned()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(command(state_entity, cmd, args))
}

/// Which revision of the organisation's the part has and which there is, in the
/// tooltip of what takes the newer; none of the user's own.
fn behind_said(state: &AppState, b: crate::look_library::Behind) -> Option<String> {
    let org = state.library_org()?;
    let (has, latest) = (b.has?, b.latest?);
    Some(cad_words::ui::look_library::org_has_a_newer_revision(&has, &latest, &org).to_string())
}

/// Whose the library's entry `id` is, where it is not the app's own: the
/// organisation's at its revision, or the user's.
fn whose_said(state: &AppState, kind: LookKind, id: &str) -> Option<String> {
    use cad_core::materials::Shelf;
    use cad_words::ui::look_library as said;
    let app = &state.library;
    Some(match app.shelf_of(kind, id)? {
        Shelf::Mine => said::MY_LIBRARY.text().to_owned(),
        Shelf::Organisation => {
            let revision = app.revision_of(kind, id)?;
            said::org_revision(&state.library_org()?, &revision).to_string()
        }
    })
}

/// The buttons that save an entry to a library; none where
/// there is nothing to save.
fn save_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    d: &OpenDocument,
    kind: LookKind,
    id: &str,
) -> Option<Div> {
    use cad_core::materials::Shelf;
    use cad_words::ui::look_library as said;
    let t = &state.theme;
    let to = state.look_choices_to_save(&d.own_looks, kind, id);
    let there = state.look_in_library(&d.own_looks, kind, id);
    if to.is_empty() && there.is_none() {
        return None;
    }
    let mut buttons = div().flex().flex_wrap().gap(crate::kit::dense(6.));
    for c in to {
        let (key, icon) = match c.to {
            Shelf::Mine => ("mt-save-mine", "library"),
            Shelf::Organisation => ("mt-save-org", "upload"),
        };
        let args = c.args(kind, id);
        let button = panel_button(
            state_entity,
            t,
            key,
            icon,
            &c.label,
            "look.save_to_library",
            args,
        );
        let theme = t.clone();
        buttons = buttons.child(match c.update {
            true => button.tooltip(move |_, cx| {
                Tooltip::view(said::OTHER_PARTS_KEEP_THEIRS.text(), None, &theme, cx)
            }),
            false => button,
        });
    }
    // where it is changed for everyone, and versions of it are made
    let buttons = buttons.children(there.map(|there| {
        panel_button(
            state_entity,
            t,
            "mt-open-library",
            "open",
            said::OPEN_IN_LIBRARY.text(),
            "library.show",
            json!({ "kind": "material", "key": format!("{}:{there}", kind.arg()) }),
        )
    }));
    Some(row(t, said::LIBRARY.text(), buttons))
}

/// A material's density and, of a version, what it is filled with.
fn weight_rows(
    state_entity: &Entity<AppState>,
    t: &Theme,
    d: &OpenDocument,
    name: &str,
    m: &cad_core::materials::Material,
) -> Vec<AnyElement> {
    let density = crate::kit::unless_refused(
        "mt-density",
        "look.set",
        row(
            t,
            match m.fill {
                Some(_) => words::SOLID_DENSITY.text(),
                None => words::DENSITY.text(),
            },
            div().flex().child(input(
                state_entity,
                t,
                d,
                PartField::Density(name.to_owned()),
                json!({ "field": "density", "kind": "material", "name": name }),
                d.units.number(m.density, Quantity::Density).to_string(),
                Some(d.units.suffix(Quantity::Density)),
            )),
        ),
        t,
    )
    .into_any_element();
    let mut rows = fill_rows(state_entity, t, d, name, m);
    match m.fill {
        Some(_) => rows.push(density),
        None => rows.insert(0, density),
    }
    rows
}

/// What a version is filled with, each a number to type.
fn fill_rows(
    state_entity: &Entity<AppState>,
    t: &Theme,
    d: &OpenDocument,
    name: &str,
    m: &cad_core::materials::Material,
) -> Vec<AnyElement> {
    use cad_core::mass::Fill;
    let rowed = |id: &'static str, el: Div| {
        crate::kit::unless_refused(id, "look.set", el, t).into_any_element()
    };
    let Some(fill) = &m.fill else {
        return vec![];
    };
    let field = |prop: &'static str, unit: Option<String>| {
        input(
            state_entity,
            t,
            d,
            PartField::Fill(name.to_owned(), prop),
            json!({ "field": prop, "kind": "material", "name": name }),
            Shown::new(crate::part_state::fill_text(fill, prop, d.units).unwrap_or_default())
                .to_string(),
            unit,
        )
    };
    let one = |id: &'static str, label: &str, prop: &'static str, unit: Option<String>| {
        rowed(id, row(t, label, div().flex().child(field(prop, unit))))
    };
    let length = || Some(d.units.suffix(Quantity::Length));
    let percent = || Some("%".to_owned());
    match fill {
        Fill::Share { .. } => vec![one(
            "mt-share",
            words::OF_SOLID.text(),
            "share",
            Some(words::PERCENT_OF_SOLID.text().to_owned()),
        )],
        Fill::Printed(p) => vec![
            rowed(
                "mt-walls",
                row(
                    t,
                    words::WALLS.text(),
                    div()
                        .flex()
                        .flex_col()
                        .gap(crate::kit::dense(3.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(crate::kit::dense(6.))
                                .child(
                                    div()
                                        .w(crate::kit::dense(48.))
                                        .flex()
                                        .child(field("walls", None)),
                                )
                                .child(div().text_color(c(t.ui.text_faint)).child("\u{d7}"))
                                .child(field("line", length())),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(c(t.ui.text_faint))
                                .child(
                                    words::wall_thickness(d.units.show(
                                        (p.thickness() * 100.0).round() / 100.0,
                                        Quantity::Length,
                                    ))
                                    .to_string(),
                                ),
                        ),
                ),
            ),
            one("mt-infill", words::INFILL.text(), "infill", percent()),
            one("mt-top", words::TOP_LAYERS.text(), "top", None),
            one("mt-bottom", words::BOTTOM_LAYERS.text(), "bottom", None),
            one("mt-layer", words::LAYER_HEIGHT.text(), "layer", length()),
        ],
    }
}

// -------------------------------------------------------- display controls

/// What the display controls show: the part's view's, or an extension
/// tab's (its own, opened as the part's).
struct Display {
    /// The Reference Geometry switch: a part's or an
    /// assembly's, none in an extension's tab.
    references: Option<bool>,
    render: bool,
    matcap: Matcap,
    edges: bool,
    perspective: bool,
    shadows: bool,
    occlusion: bool,
    ground: bool,
    looks_open: bool,
    environment: Option<Preset>,
    environments_open: bool,
}

fn display_of(state: &AppState) -> Option<Display> {
    let persp =
        |c: &cad_render::Camera| matches!(c.projection, cad_render::Projection::Perspective { .. });
    if let Some(d) = state.active() {
        return Some(Display {
            references: Some(d.references),
            render: d.render,
            matcap: d.matcap,
            edges: d.edges,
            perspective: persp(&d.camera),
            shadows: d.shadows,
            occlusion: d.occlusion,
            ground: d.ground,
            looks_open: d.pane.looks_open,
            environment: d.environment,
            environments_open: d.pane.environments_open,
        });
    }
    let t = state.ext_tab()?;
    Some(Display {
        references: None,
        render: t.render,
        matcap: t.matcap,
        edges: !t.scene.hide_edges,
        perspective: persp(&t.camera),
        shadows: t.scene.shadows,
        occlusion: t.scene.occlusion,
        ground: t.scene.ground,
        looks_open: t.looks_open,
        environment: t.environment,
        environments_open: t.environments_open,
    })
}

/// Opens or closes the looks menu of the view showing (`None`: toggles),
/// the environments menu closed.
fn set_looks_open(s: &mut AppState, open: Option<bool>) {
    if let Some(d) = s.active_mut() {
        d.pane.looks_open = open.unwrap_or(!d.pane.looks_open);
        d.pane.environments_open = false;
    } else if let Some(t) = s.ext_tab_mut() {
        t.looks_open = open.unwrap_or(!t.looks_open);
        t.environments_open = false;
    }
}

/// Opens or closes the environments menu, as
/// `set_looks_open`.
fn set_environments_open(s: &mut AppState, open: Option<bool>) {
    if let Some(d) = s.active_mut() {
        d.pane.environments_open = open.unwrap_or(!d.pane.environments_open);
        d.pane.looks_open = false;
    } else if let Some(t) = s.ext_tab_mut() {
        t.environments_open = open.unwrap_or(!t.environments_open);
        t.looks_open = false;
    }
}

/// About how wide `display_controls`' bar is at Regular density in a part
/// (its seven toggles, the looks' chevron, the environment's button, two
/// separators):
/// what the sketch's docks at the top centre keep clear of
/// (`sketch_docks::docks_for`'s `clear_right`).
pub const DISPLAY_BAR_WIDTH: f32 = 300.;

/// About how wide Freeform's selection pane is at Regular density
/// (`free_select_pane`: the filter's four switches, a separator, Sketches),
/// from the view's left edge with its margin: what the Curves' docks at
/// the top centre keep clear of (`docks_for`'s `clear_left`).
pub const FREE_SELECT_WIDTH: f32 = 12. + 5. * 30. + 6. + 12.;

/// Whether the view shows the selection pane (`free_select_pane`): wherever the selection filter
/// applies (`OpenDocument::select_filter_applies`: a part's model in Features mode or Freeform; a
/// sketch, an assembly, an algorithmic part), a tool running or not, as the display bar stays. Not
/// while a branch is merged into the part: nothing is selected for a tool there, and the switch
/// between the merge and its branches has the place.
pub fn free_select_pane_shows(state: &AppState) -> bool {
    state.ext_tab().is_none()
        && state.merging().is_none()
        && state
            .active()
            .is_some_and(crate::app_state::OpenDocument::select_filter_applies)
}

/// How far down from the view's top Freeform's selection pane reaches, its
/// margin with it: what a card at the left stops under
/// (`feature_overlay::card_top`).
pub fn free_select_pane_reach() -> f32 {
    12. + crate::kit::dense_f(40.)
}

/// A selection filter switch's click: alone, its
/// kind only (`only`, as its number); with Shift, its kind turned on or off
/// beside the others (`toggle`, as Shift and its number), which keeps the
/// last one on and says why. One command either way, so the keys and the
/// pane never differ.
fn switch_click(
    state: &Entity<AppState>,
    only: &'static str,
    toggle: &'static str,
) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    let state = state.clone();
    move |ev, _, cx| {
        let id = if ev.modifiers().shift { toggle } else { only };
        state.update(cx, |s, cx| {
            s.run(id, Value::Null);
            cx.notify();
        });
    }
}

/// A selection filter switch's note under its name: what a Shift-click and
/// `toggle`'s key do, then the key taking every kind.
fn switch_why(toggle: Option<String>, every: Option<String>) -> String {
    [
        Some(match toggle {
            Some(k) => words::shift_click_or_k_turns_it_on_or_off(&k).to_string(),
            None => words::SHIFT_CLICK_TURNS_IT_ON_OR_OFF.text().to_owned(),
        }),
        every.map(|k| words::k_every_kind(&k).to_string()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(cad_words::app::CLAUSE_SEPARATOR.text())
}

/// The selection pane (split from the display bar at the top right): at the top left of the view,
/// what a click takes and, in Freeform, whether the sketches show. The selection filter's switches,
/// Points, Edges, Faces and Bodies, each lit while on; a click takes that kind alone, as its number
/// does, and a Shift-click turns it on or off beside the others, as Shift and its number do, never
/// the last one off (`switch_click`); its tooltip says both keys and the one for every kind; Groups
/// the same; then in Freeform alone the Sketches switch (`sketches_on`: Features mode shows its
/// sketches by Hide and Show). In a part's model in either mode. There while a tool runs, as the
/// display bar is (a tool's boxes still take what its contract says); a card at the left stops
/// under it (`feature_overlay::card_top`).
pub fn free_select_pane(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    use cad_tools::FilterKind;
    let t = &state.theme;
    if !free_select_pane_shows(state) {
        return None;
    }
    let d = state.active()?;
    let every = state.key_label("selection.every_kind");
    // the filter in effect here, lit; a kind this place has none of greyed,
    // saying so, its click and key refused
    let here = d.filter_place().unwrap_or(cad_tools::Filter::EVERY);
    let now = d.filter_in_effect();
    let switches = FilterKind::ALL
        .into_iter()
        .map(|kind| {
            let has = here.of(kind);
            let on = has && now.of(kind);
            let (only, toggle) = crate::app_state::select_filter::commands_of(kind);
            let icon = match kind {
                FilterKind::Points => "select-points",
                FilterKind::Edges => "select-edges",
                FilterKind::Faces => "select-faces",
                FilterKind::Bodies => "select-bodies",
            };
            let label = kind.label();
            let theme = t.clone();
            let keys = state.key_label(only);
            let why = match has {
                true => switch_why(state.key_label(toggle), every.clone()),
                false => words::NONE_TO_SELECT_HERE.text().to_owned(),
            };
            div()
                .id(gpui::SharedString::from(format!("select-filter-{icon}")))
                .size(crate::kit::dense(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(6.))
                .when(!has, |el| el.opacity(0.45))
                .when_on(on, t)
                .child(ic(
                    icon,
                    16.,
                    if on { t.ui.accent } else { t.ui.text_muted },
                ))
                .tooltip(move |_, cx| {
                    Tooltip::why(
                        label,
                        keys.clone(),
                        (!why.is_empty()).then(|| why.clone()),
                        &theme,
                        cx,
                    )
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(switch_click(state_entity, only, toggle))
                .named(move || format!("select-filter/{label}"))
                .into_any_element()
        })
        .collect::<Vec<_>>();
    // Groups: what is clicked stands for the lowest group it
    // is in and every group below that, beside the kinds or alone
    let groups = {
        let has = here.groups;
        let on = has && now.groups;
        let theme = t.clone();
        let keys = state.key_label("selection.groups_only");
        let why = match has {
            true => switch_why(state.key_label("selection.toggle_groups"), every.clone()),
            false => words::NONE_TO_SELECT_HERE.text().to_owned(),
        };
        div()
            .id("select-filter-select-groups")
            .size(crate::kit::dense(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(6.))
            .when(!has, |el| el.opacity(0.45))
            .when_on(on, t)
            .child(ic(
                "select-groups",
                16.,
                if on { t.ui.accent } else { t.ui.text_muted },
            ))
            .tooltip(move |_, cx| {
                Tooltip::why(
                    words::GROUPS.text(),
                    keys.clone(),
                    (!why.is_empty()).then(|| why.clone()),
                    &theme,
                    cx,
                )
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(switch_click(
                state_entity,
                "selection.groups_only",
                "selection.toggle_groups",
            ))
            .named(|| "select-filter/Groups".into())
    };
    let on = d.sketch_switch;
    let theme = t.clone();
    let hint = crate::drawing_panels::keys(state, "view.toggle_sketches");
    let sketches = div()
        .id("display-sketches")
        .size(crate::kit::dense(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(6.))
        .when_on(on, t)
        .child(ic(
            "sketch",
            16.,
            if on { t.ui.accent } else { t.ui.text_muted },
        ))
        .tooltip(move |_, cx| Tooltip::view(words::SKETCHES.text(), hint.clone(), &theme, cx))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(command(state_entity, "view.toggle_sketches", Value::Null))
        .named(|| "select-filter/Sketches".into());
    // the display bar's pane and height, mirrored at the left
    let bar = crate::sketch_docks::pane(t)
        .h(crate::kit::dense(40.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(2.))
        .px(crate::kit::dense(6.))
        .children(switches)
        .child(groups)
        .when(d.is_free(), |bar| {
            bar.child(div().w(px(1.)).h(px(16.)).mx(px(2.)).bg(c(t.ui.border)))
                .child(sketches)
        });
    Some(
        div()
            .absolute()
            .left(px(12.))
            .top(px(12.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .child(bar)
            .region(|| "free-select-pane".into())
            .into_any_element(),
    )
}

/// Left of the navigator, against the view's top: Render (bodies in their materials, or a modelling
/// look), its looks, the environment lighting it (the mountain), Reference geometry (a part's or an assembly's), Edges,
/// Sketches (a part's) and Perspective, Shadows and Ambient Occlusion
/// and the Ground catching them, each on
/// or off;
/// in an extension's tab too, `below` under them (its
/// motion's chip).
pub fn display_controls(
    state_entity: &Entity<AppState>,
    state: &AppState,
    right: f32,
    below: Option<AnyElement>,
) -> AnyElement {
    let t = &state.theme;
    let Some(d) = display_of(state) else {
        return div().into_any_element();
    };
    let perspective = d.perspective;
    let keys = |cmd: &str| crate::drawing_panels::keys(state, cmd);
    let toggle =
        |id: &'static str, icon: &'static str, on: bool, tip: &'static str, cmd: &'static str| {
            let theme = t.clone();
            let hint = keys(cmd);
            div()
                .id(id)
                .size(crate::kit::dense(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(6.))
                .when_on(on, t)
                .child(ic(
                    icon,
                    16.,
                    if on { t.ui.accent } else { t.ui.text_muted },
                ))
                .tooltip(move |_, cx| Tooltip::view(tip, hint.clone(), &theme, cx))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(command(state_entity, cmd, Value::Null))
        };
    let open = d.looks_open;
    let st = state_entity.clone();
    let chevron = div()
        .id("display-looks")
        .w(px(16.))
        .h(crate::kit::dense(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(6.))
        .when_on(open, t)
        .child(ic("chevron-down", 10., t.ui.text_muted))
        .tooltip({
            let theme = t.clone();
            move |_, cx| Tooltip::view(words::RENDERED_OR_A_MODELLING_LOOK.text(), None, &theme, cx)
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            st.update(cx, |s, cx| {
                set_looks_open(s, None);
                cx.notify();
            })
        });
    // the environment: its own menu, the mountain lit while one lights
    // the Render look
    let env_open = d.environments_open;
    let lit = d.render && d.environment.is_some();
    let st = state_entity.clone();
    let environments = div()
        .id("display-environments")
        .h(crate::kit::dense(28.))
        .px(px(4.))
        .flex()
        .items_center()
        .gap(px(2.))
        .rounded(crate::kit::radius(6.))
        .when_on(env_open, t)
        .child(ic(
            "mountain",
            16.,
            if lit { t.ui.accent } else { t.ui.text_muted },
        ))
        .child(ic("chevron-down", 10., t.ui.text_muted))
        .tooltip({
            let theme = t.clone();
            let hint = keys("view.environment");
            move |_, cx| Tooltip::view(words::ENVIRONMENT.text(), hint.clone(), &theme, cx)
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            st.update(cx, |s, cx| {
                set_environments_open(s, None);
                cx.notify();
            })
        });
    let sep = || div().w(px(1.)).h(px(16.)).mx(px(2.)).bg(c(t.ui.border));
    // the sketch's snapping dock's pane and height; Freeform's selection
    // filter and Sketches switch are its own pane's at the left
    // (`free_select_pane`)
    let bar = crate::sketch_docks::pane(t)
        .h(crate::kit::dense(40.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(2.))
        .px(crate::kit::dense(6.))
        .child(toggle(
            "display-render",
            "render",
            d.render,
            words::RENDER_MATERIALS.text(),
            "view.toggle_render",
        ))
        .child(chevron)
        .child(environments)
        .child(sep())
        // every plane, sketch, axis, point and curve at once, the bodies
        // alone left
        .children(d.references.map(|on| {
            toggle(
                "display-references",
                "references",
                on,
                words::REFERENCE_GEOMETRY_PLANES_SKETCHES_AXES_POINTS.text(),
                "view.toggle_references",
            )
        }))
        .child(toggle(
            "display-edges",
            "edges",
            d.edges,
            words::EDGES.text(),
            "view.toggle_edges",
        ))
        .child(toggle(
            "display-perspective",
            "perspective",
            perspective,
            words::PERSPECTIVE.text(),
            "view.toggle_perspective",
        ))
        .child(sep())
        .child(toggle(
            "display-shadows",
            "shadows",
            d.shadows,
            words::SHADOWS.text(),
            "view.toggle_shadows",
        ))
        .child(toggle(
            "display-occlusion",
            "occlusion",
            d.occlusion,
            words::AMBIENT_OCCLUSION.text(),
            "view.toggle_occlusion",
        ))
        .child(toggle(
            "display-ground",
            "ground",
            d.ground,
            words::GROUND_CATCHES_THE_SHADOWS_AND_OCCLUSION.text(),
            "view.toggle_ground",
        ));
    let mut col = div()
        .absolute()
        .right(px(right))
        .top(px(12.))
        .flex()
        .flex_col()
        .items_end()
        .gap(px(6.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        // the wheel over the bar and its looks leaves the view as it is
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
        .child(bar);
    if open {
        col = col.child(looks_menu(state_entity, t, &d));
    }
    if env_open {
        col = col.child(environments_menu(state_entity, t, &d));
    }
    col.children(below).into_any_element()
}

trait OnTone {
    fn when_on(self, on: bool, t: &Theme) -> Self;
}

impl OnTone for gpui::Stateful<Div> {
    /// A toggle that is on sits on the accent's quiet background.
    fn when_on(self, on: bool, t: &Theme) -> Self {
        if on {
            self.bg(c(t.ui.accent_bg))
        } else {
            let hover = c(t.ui.bg_hover);
            self.hover(move |s| s.bg(hover))
        }
    }
}

/// Rendered, or one of the modelling looks: one of them shows.
fn looks_menu(state_entity: &Entity<AppState>, t: &Theme, d: &Display) -> AnyElement {
    let item = |id: gpui::SharedString,
                chip: AnyElement,
                label: &'static str,
                chosen: bool,
                run: Option<(&'static str, Value)>| {
        let st = state_entity.clone();
        div()
            .id(id)
            .h(px(30.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(crate::kit::radius(6.))
            .text_size(px(12.5))
            .text_color(c(if chosen { t.ui.text_strong } else { t.ui.text }))
            .when_on(chosen, t)
            .child(chip)
            .child(div().flex_1().child(label))
            .children(chosen.then(|| ic("check", 13., t.ui.accent)))
            .on_click(move |_, _, cx| {
                st.update(cx, |s, cx| {
                    if let Some((cmd, args)) = &run {
                        s.run(cmd, args.clone());
                    }
                    set_looks_open(s, Some(false));
                    cx.notify();
                })
            })
    };
    // sentence case, as every heading
    let heading = |text: &'static str| {
        crate::kit::heading(t, text)
            .px(px(8.))
            .pt(px(6.))
            .pb(px(2.))
    };
    let steel = Library::builtin()
        .look_of(LookKind::Material, words::STEEL.text())
        .map(|l| look_chip(&l, 18.))
        .unwrap_or_else(|| ic("render", 18., t.ui.text_muted).into_any_element());
    let mut menu = div()
        .w(px(200.))
        .p(px(4.))
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 6., 20.))
        .child(heading(words::RENDERED.text()))
        .child(item(
            "look-materials".into(),
            steel,
            words::MATERIALS.text(),
            d.render,
            // on already: the pick only closes the menu
            (!d.render).then_some(("view.toggle_render", Value::Null)),
        ))
        .child(heading(words::MODELLING.text()));
    for m in Matcap::ALL {
        menu = menu.child(item(
            format!("look-{}", m.id()).into(),
            matcap_chip(m, 18.),
            m.label().text(),
            !d.render && d.matcap == m,
            Some(("view.matcap", json!({ "matcap": m.id() }))),
        ));
    }
    menu.into_any_element()
}

/// What lights the Render look: the studio, or one of
/// the environments the app comes with, each a mirror ball in it; a pick
/// turns Render on to show it.
fn environments_menu(state_entity: &Entity<AppState>, t: &Theme, d: &Display) -> AnyElement {
    let item = |id: String, chip: AnyElement, label: &'static str, pick: Option<Preset>| {
        let chosen = d.render && d.environment == pick;
        let st = state_entity.clone();
        let arg = json!({ "environment": pick.map(Preset::id) });
        div()
            .id(gpui::SharedString::from(id))
            .h(px(30.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(crate::kit::radius(6.))
            .text_size(px(12.5))
            .text_color(c(if chosen { t.ui.text_strong } else { t.ui.text }))
            .when_on(chosen, t)
            .child(chip)
            .child(div().flex_1().child(label))
            .children(chosen.then(|| ic("check", 13., t.ui.accent)))
            .on_click(move |_, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("view.environment", arg.clone());
                    set_environments_open(s, Some(false));
                    cx.notify();
                })
            })
    };
    let mut menu = div()
        .w(px(200.))
        .p(px(4.))
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 6., 20.))
        .child(
            crate::kit::heading(t, words::ENVIRONMENT.text())
                .px(px(8.))
                .pt(px(6.))
                .pb(px(2.)),
        )
        .child(item(
            "env-studio".into(),
            studio_chip(18.),
            words::SOFTBOX_STUDIO.text(),
            None,
        ));
    for p in Preset::ALL {
        menu = menu.child(item(
            format!("env-{}", p.id()),
            environment_chip(p, 18.),
            p.label().text(),
            Some(p),
        ));
    }
    menu.into_any_element()
}

/// The studio's chip in the environments menu: a mirror ball in it, as
/// `environment_chip`.
fn studio_chip(size: f32) -> AnyElement {
    let n = (size * 2.0).ceil() as u32;
    let img = image_of(0xE7E7_0000, n, || {
        sphere_with(n, |v| {
            let reflected = v * (2.0 * v.z) - glam::Vec3::Z;
            cad_render::looks::encode(
                cad_render::looks::environment(reflected, 0.0) * cad_render::environment::MIRROR,
            )
        })
    });
    gpui::img(img).size(px(size)).flex_none().into_any_element()
}

/// An environment's chip: a mirror ball in it (`Preset::chip`), made once.
fn environment_chip(p: Preset, size: f32) -> AnyElement {
    let n = (size * 2.0).ceil() as u32;
    let img = image_of(0xE7E7_0100 + p as u64, n, || p.chip(n));
    gpui::img(img).size(px(size)).flex_none().into_any_element()
}
