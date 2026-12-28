//! The Reference Image tool's panel and the Outliner's Reference Images. The panel is the tool's own, as Component Pattern's is,
//! made of the tool kit's parts: the plane in a pick box, the picture and
//! Choose Image…, the four edges and Maintain aspect ratio, Opacity, and
//! the keys with OK and Cancel. The Outliner lists each image under the
//! bodies, its eye hiding it, a double-click opening the panel on it, its
//! menu Edit (Re-attach where its plane is missing), Hide and Delete.

use crate::app_state::AppState;
use crate::app_state::ref_image_app::{FOLDED_KEY, row_note};
use crate::drawing_panels::{TreeRow, row_toggle, tree_row};
use crate::feature_overlay::{card_note, keys_card, tool_card, tool_card_at, tool_section};
use crate::kit::{c, command, ic};
use crate::ref_images::{Field, RefImageTool};
use crate::show_me::Target;
use crate::targets::Named as _;
use cad_core::ids::ObjectName;
use cad_core::ref_images::Edge;
use cad_tools::REFERENCE_IMAGE;
use cad_words::ui::ref_image_view as words;
use gpui::{
    AnyElement, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::json;

/// One value's row: its label and its field, a click typing in it.
fn value_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tool: &RefImageTool,
    f: Field,
) -> gpui::Div {
    let t = &state.theme;
    let open = tool.entry.as_ref().filter(|_| tool.field == f);
    let shown = match open {
        Some(e) => e.text().to_owned(),
        None => match f {
            Field::Opacity => {
                let share = (tool.value(f) * 10.0).round() / 10.0;
                cad_words::Shown::new(format!("{share}%")).to_string()
            }
            // in the part's units, as every value reads
            Field::Edge(_) => state
                .units()
                .show(tool.value(f), f.kind().into())
                .to_string(),
        },
    };
    crate::expression_view::row(
        t,
        param(f.word()).map_or(f.label(), |p| p.label.text()),
        crate::expression_view::field(
            format!("ref-image-{}", f.word()),
            t,
            state.variables(),
            open,
            shown,
            None,
            96.,
            true,
            Some(
                crate::field_mouse::ValueCaret::new(
                    state_entity,
                    crate::field_mouse::ref_image_buf(f),
                )
                .opens(move |s| {
                    s.run("ref_image.type", json!({ "field": f.word() }));
                }),
            ),
        ),
    )
}

/// Its contract's box `id`: its words.
fn input(id: &str) -> &'static cad_tools::Input {
    REFERENCE_IMAGE
        .inputs
        .iter()
        .find(|i| i.id == id)
        .expect("REFERENCE_IMAGE lists the boxes the panel draws")
}

/// Its contract's value `id`.
fn param(id: &str) -> Option<&'static cad_tools::Param> {
    REFERENCE_IMAGE.params.iter().find(|p| p.id == id)
}

/// `el` ringed where Show Me How's next click is `target`,
/// as the one tool panel rings a contract's controls.
fn guided(el: AnyElement, state: &AppState, target: Target, id: &str) -> AnyElement {
    match state.guide_ringed(&target) {
        Some(ring) => crate::show_me_view::ringed(el, state, &ring, 6., id)
            .w_full()
            .into_any_element(),
        None => el,
    }
}

/// A quiet line of words in the panel.
fn quiet(t: &cad_theme::Theme, text: String) -> gpui::Div {
    div()
        .min_w_0()
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .child(text)
}

/// The panel and the keys, while the tool runs.
pub fn panel(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let t = &state.theme;
    let Some(d) = state.active() else {
        return vec![];
    };
    let Some(tool) = d.ref_image_tool.as_ref() else {
        return vec![];
    };
    // only looked at: what it holds, greyed, nothing to choose or drag
    let why = tool.viewing.then(|| state.locked_why()).flatten();
    let greyed = |id: &str, el: AnyElement| {
        crate::kit::inert(format!("ref-image-{id}"), el, why.as_ref(), t)
    };
    let mut card = tool_card(
        state_entity,
        state,
        "reference-image",
        tool.title(),
        tool.editing.is_some(),
        None,
    );
    if let Some(error) = &tool.error {
        card = card.child(card_note(t, error.render().into_owned(), true));
    }

    // the plane, in a pick box (every tool's input)
    let plane: Vec<(String, ObjectName)> = tool
        .plane
        .iter()
        .map(|p| {
            let label = d
                .plane_of(p)
                .map_or_else(|| p.to_string(), |p| p.shown_label().to_owned());
            (label, p.clone())
        })
        .collect();
    let planes = crate::pick_box::pick_box("ref-image-plane")
        .active(tool.picking_plane)
        .tab(!tool.picking_plane)
        .target(|s| s.run("ref_image.box", serde_json::Value::Null))
        .empty(input("plane").prompt.text(), words::NONE_YET.text())
        .entries(plane.len(), |i| {
            let (label, name) = plane[i].clone();
            crate::pick_box::PickEntry::new("ref-image-plane", i, label)
                .remove_cmd("ref_image.unpick", serde_json::Value::Null)
                .on_hover(move |on, s| {
                    let want = on.then(|| name.clone());
                    match want {
                        Some(n) => s.set_hover(Some(n)),
                        None => s.leave_hover(&name),
                    }
                })
        })
        .looked(tool.viewing);
    let plane_box = guided(
        planes.render(state_entity, t).into_any_element(),
        state,
        Target::Input("plane"),
        "ring-ref-image-plane",
    );
    card = card.child(tool_section(
        state_entity,
        state,
        t,
        "ref-image.plane",
        input("plane").label.text(),
        div().child(plane_box),
    ));

    // the picture: its file, its size, Choose Image…
    let mut picture = div().flex().flex_col().gap(crate::kit::dense(6.));
    if let Some((_, name)) = &tool.reading {
        picture = picture.child(quiet(t, words::reading_name(&name).to_string()));
    } else if let Some(p) = tool.picture.and_then(|p| d.ref_pictures.get(&p)) {
        picture = picture.child(quiet(
            t,
            format!(
                "{} · {} × {} px",
                p.file_name, tool.pixels[0], tool.pixels[1]
            ),
        ));
    }
    let choose = if tool.picture.is_some() {
        words::REPLACE_IMAGE.text()
    } else {
        words::CHOOSE_IMAGE.text()
    };
    let button = div()
        .flex()
        .child(crate::file_views::button(
            state_entity,
            t,
            "ref-image-choose".into(),
            choose,
            None,
            tool.picture.is_none(),
            ("ref_image.choose", serde_json::Value::Null),
        ))
        .into_any_element();
    if !tool.viewing {
        picture = picture.child(div().flex().child(guided(
            button,
            state,
            Target::Input("image"),
            "ring-ref-image-image",
        )));
    }
    card = card.child(tool_section(
        state_entity,
        state,
        t,
        "ref-image.picture",
        input("image").label.text(),
        picture,
    ));

    // where it lies: its four edges from the plane's origin
    let mut place = div().flex().flex_col().child(quiet(
        t,
        words::EDGES_FROM_THE_PLANES_ORIGIN_ALONG.text().to_owned(),
    ));
    for e in [Edge::X1, Edge::Y1, Edge::X2, Edge::Y2] {
        place = place.child(guided(
            greyed(
                Field::Edge(e).word(),
                value_row(state_entity, state, tool, Field::Edge(e)).into_any_element(),
            ),
            state,
            Target::Param(Field::Edge(e).word()),
            &format!("ring-ref-image-{}", Field::Edge(e).word()),
        ));
    }
    let st = state_entity.clone();
    let aspect = REFERENCE_IMAGE
        .options
        .iter()
        .find(|o| o.id == "keep_aspect");
    let tip = aspect.and_then(|o| match &o.kind {
        cad_tools::OptKind::Switch { tip, .. } if !tip.is_empty() => {
            Some(gpui::SharedString::from(tip.text()))
        }
        _ => None,
    });
    let switch = crate::controls::switch_row(
        "ref-image-aspect",
        t,
        aspect.map_or(words::MAINTAIN_ASPECT_RATIO.text(), |o| o.label.text()),
        tip,
        tool.keep_aspect,
        move |_, _, cx| {
            st.update(cx, |s, cx| {
                s.run("ref_image.aspect", serde_json::Value::Null);
                cx.notify();
            })
        },
    )
    .into_any_element();
    place = place.child(div().mt(crate::kit::dense(4.)).child(guided(
        greyed("aspect", switch),
        state,
        Target::Option("keep_aspect"),
        "ring-ref-image-aspect",
    )));
    card = card.child(tool_section(
        state_entity,
        state,
        t,
        "ref-image.place",
        words::POSITION.text(),
        place,
    ));
    card = card.child(tool_section(
        state_entity,
        state,
        t,
        "ref-image.display",
        words::DISPLAY.text(),
        div().child(guided(
            greyed(
                "opacity",
                value_row(state_entity, state, tool, Field::Opacity).into_any_element(),
            ),
            state,
            Target::Param("opacity"),
            "ring-ref-image-opacity",
        )),
    ));

    let keys: Vec<(&'static str, Option<String>)> = if tool.viewing {
        crate::feature_overlay::view_keys(state)
    } else {
        vec![
            (
                cad_words::app::OK.text(),
                Some(crate::command_bar::OK_KEYS.text().to_owned()),
            ),
            (
                cad_words::app::CANCEL.text(),
                state.key_label("selection.clear"),
            ),
            (words::NEXT_VALUE.text(), Some(words::TAB.text().to_owned())),
            (words::DRAG_A_CORNER.text(), None),
            (words::DRAG_THE_ARROWS.text(), None),
        ]
    };
    vec![
        tool_card_at(state, card),
        keys_card(
            state_entity,
            t,
            &keys,
            "ref_image.accept",
            "ref_image.cancel",
            tool.ok_waits().map(|w| w.text().to_owned()),
        ),
    ]
}

/// The Outliner's Reference Images: a folder, each image a row in it.
/// Nothing while the part has none.
pub fn outliner_rows(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let t = &state.theme;
    let Some(d) = state.active() else {
        return vec![];
    };
    if d.ref_images.is_empty() {
        return vec![];
    }
    let pane_w = state.panel_w.get();
    let key = FOLDED_KEY.to_owned();
    let folded = d.expanded.contains(&ObjectName::from(FOLDED_KEY));
    let mut folder = TreeRow::new(
        "o-ref-images".into(),
        0,
        ic("reference-image", 13., t.ui.text_muted).into_any_element(),
        words::REFERENCE_IMAGES.text().into(),
    );
    folder.chevron = Some((folded, "tree.toggle", json!({ "object": key })));
    folder.meta = Some(
        div()
            .child(d.ref_images.images.len().to_string())
            .into_any_element(),
    );
    folder.pane_w = pane_w;
    let mut out = vec![
        tree_row(state_entity, t, folder)
            .on_click(command(
                state_entity,
                "tree.toggle",
                json!({ "object": key }),
            ))
            .named(|| "ref-images".into())
            .into_any_element(),
    ];
    if folded {
        return out;
    }
    let editing = d.ref_image_tool.as_ref().and_then(|t| t.editing);
    for image in &d.ref_images.images {
        let id = image.id;
        let hidden = d.ref_image_hidden(id);
        let note = row_note(d, image);
        let mut r = TreeRow::new(
            format!("o-ref-image-{id}"),
            1,
            ic(
                if note.is_some() {
                    "warn"
                } else {
                    "reference-image"
                },
                13.,
                if note.is_some() {
                    t.ui.warning
                } else {
                    t.ui.text_muted
                },
            )
            .into_any_element(),
            image.name.clone(),
        );
        r.dimmed = hidden;
        r.selected = editing == Some(id);
        r.pane_w = pane_w;
        if let Some(note) = note {
            r.suffix = vec![
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_faint))
                    .child(note)
                    .into_any_element(),
            ];
        }
        let eye = row_toggle(
            state_entity,
            t,
            format!("o-ref-image-{id}-eye"),
            if hidden { "hide" } else { "eye" },
            if hidden {
                words::SHOW.text()
            } else {
                words::HIDE.text()
            },
            !hidden,
            "ref_image.toggle_visible",
            json!({ "image": id }),
        );
        if hidden {
            r.pinned.push(eye);
        } else {
            r.actions = vec![eye];
            r.actions_w = 22.0;
        }
        let st = state_entity.clone();
        let menu = state_entity.clone();
        let name = format!("ref-image/{}", image.name);
        out.push(
            tree_row(state_entity, t, r)
                // a double-click opens it to change, as a feature's row does
                .on_click(move |ev, _, cx| {
                    if ev.click_count() >= 2 {
                        st.update(cx, |s, cx| {
                            s.run("ref_image.edit", json!({ "image": id }));
                            cx.notify();
                        });
                    }
                })
                .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                    cx.stop_propagation();
                    let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                    menu.update(cx, |s, cx| {
                        s.open_ref_image_menu(id, at);
                        cx.notify();
                    });
                })
                .named(|| name)
                .into_any_element(),
        );
    }
    out
}
