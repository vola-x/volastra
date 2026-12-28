//! What a material or finish looks like, a row each: its colour, metal,
//! surface, clarity and clearcoat. One set of controls wherever they are
//! changed, a part's panel (`part_panels::material_panel`) and the Library's
//! page (`look_edit_views`); and the same rows only to be read.

use crate::app_state::AppState;
use crate::drawing_panels::row;
use crate::kit::{Tooltip, c, command};
use crate::part_panels::rgba;
use cad_core::materials::{Look, Rgb, Wood};
use cad_theme::Theme;
use cad_words::ui::app_templates as said;
use cad_words::ui::part_panels as words;
use gpui::{
    AnyElement, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::{Value, json};

/// Colours to pick from in one click: paints and plastics' usual.
const PALETTE: [[u8; 3]; 12] = [
    [0xf2, 0xf2, 0xef],
    [0xb9, 0xbc, 0xc0],
    [0x6b, 0x70, 0x76],
    [0x2a, 0x2c, 0x31],
    [0x12, 0x12, 0x14],
    [0xb5, 0x1d, 0x1a],
    [0xe0, 0x6a, 0x1b],
    [0xf2, 0xc1, 0x2e],
    [0x2f, 0x8a, 0x4c],
    [0x2f, 0x6f, 0xb3],
    [0x1f, 0x2f, 0x5c],
    [0x7a, 0x4a, 0x9a],
];

/// The slider's properties: which, its name and its ends.
fn sliders(look: &Look) -> [(&'static str, &'static str, &'static str, f32, Ends); 4] {
    [
        // on or off, drawn as a switch
        (
            "metallic",
            "mt-metal",
            words::METAL.text(),
            look.metallic,
            ("", ""),
        ),
        (
            "roughness",
            "mt-roughness",
            words::SURFACE.text(),
            look.roughness,
            (words::POLISHED.text(), words::MATTE.text()),
        ),
        // glass, clear plastics; what is behind shows through when rendered
        (
            "clear",
            "mt-clear",
            words::CLARITY.text(),
            look.clear,
            (words::OPAQUE.text(), words::CLEAR.text()),
        ),
        // a glossy lacquer over the base
        (
            "coat",
            "mt-coat",
            words::CLEARCOAT.text(),
            look.coat,
            (words::NONE.text(), words::FULL.text()),
        ),
    ]
}

type Ends = (&'static str, &'static str);

/// How a wood is made up.
#[derive(Clone, Copy, PartialEq)]
enum Made {
    Solid,
    Boards,
    Plywood,
}

impl Made {
    fn of(w: &Wood) -> Made {
        match (w.plies > 0.0, w.boards > 0.0) {
            (true, _) => Made::Plywood,
            (_, true) => Made::Boards,
            _ => Made::Solid,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Made::Solid => words::ONE_PIECE.text(),
            Made::Boards => words::BOARDS.text(),
            Made::Plywood => words::PLYWOOD.text(),
        }
    }
}

/// From a slider's end to the other, as many times as much: rings of 1 to 16 mm,
/// boards of 30 to 300, layers of 0.5 to 4.
type Reach = (f32, f32);

/// A wood's sliders: which, its name, what it is in what the property is said
/// in, its reach where that is mm, and its ends.
#[allow(clippy::type_complexity)]
fn wood_sliders(
    w: &Wood,
) -> Vec<(
    &'static str,
    &'static str,
    &'static str,
    f32,
    Option<Reach>,
    Ends,
)> {
    let mut out = vec![
        (
            "wood_rings",
            "mt-wood-rings",
            words::RINGS.text(),
            w.rings,
            Some((1.0, 16.0)),
            (words::FINE.text(), words::BROAD.text()),
        ),
        (
            "wood_contrast",
            "mt-wood-contrast",
            words::CONTRAST.text(),
            w.contrast,
            None,
            (words::FAINT.text(), words::STRONG.text()),
        ),
        (
            "wood_waves",
            "mt-wood-waves",
            words::GRAIN.text(),
            w.waves,
            None,
            (words::STRAIGHT.text(), words::WAVY.text()),
        ),
        (
            "wood_pores",
            "mt-wood-pores",
            words::PORES.text(),
            w.pores,
            None,
            (words::NONE.text(), words::OPEN.text()),
        ),
    ];
    match Made::of(w) {
        Made::Solid => {}
        Made::Boards => out.push((
            "wood_boards",
            "mt-wood-boards",
            words::BOARD_WIDTH.text(),
            w.boards,
            Some((30.0, 300.0)),
            (words::NARROW.text(), words::WIDE.text()),
        )),
        Made::Plywood => out.push((
            "wood_plies",
            "mt-wood-plies",
            words::LAYERS.text(),
            w.plies,
            Some((0.5, 4.0)),
            (words::THIN.text(), words::THICK.text()),
        )),
    }
    out
}

/// Where on its slider a property is, and what it is there.
fn along(value: f32, reach: Option<Reach>) -> f32 {
    reach.map_or(value, |(a, b)| {
        ((value.max(a) / a).ln() / (b / a).ln()).min(1.0)
    })
}

fn there(at: f32, reach: Option<Reach>) -> f64 {
    let v = reach.map_or(at, |(a, b)| a * (b / a).powf(at));
    (f64::from(v) * 100.0).round() / 100.0
}

/// As wide as a slider or the picker gets on a page wider than a panel.
const WIDEST: f32 = 360.;

/// The rows that change it, each by the command `cmd` with `args` and the
/// `prop` and `value` set; `preview` too while a slider or the picker is
/// dragged. `hex` is the field its colour is typed in, `picker` the id of its
/// colour picker.
pub(crate) fn rows(
    st: &Entity<AppState>,
    t: &Theme,
    look: &Look,
    cmd: &'static str,
    args: Value,
    hex: AnyElement,
    picker: String,
) -> Vec<AnyElement> {
    let set = move |prop: &str, value: Value, done: bool| {
        let mut args = args.clone();
        args["prop"] = json!(prop);
        args["value"] = value;
        if !done {
            args["preview"] = json!(true);
        }
        args
    };
    let mut out = vec![];
    // a swatch and #rrggbb, the palette under them
    let mut swatches = div().flex().flex_wrap().gap(crate::kit::dense(4.));
    for (i, rgb) in PALETTE.iter().enumerate() {
        let picked = look.color.0 == *rgb;
        let to = set("color", json!(Rgb(*rgb).hex()), true);
        swatches = swatches.child(
            div()
                .id(("mt-swatch", i))
                .size(crate::kit::dense(16.))
                .rounded(crate::kit::radius(4.))
                .bg(c(rgba(Rgb(*rgb))))
                .border_1()
                .border_color(c(match picked {
                    true => t.ui.accent,
                    false => t.ui.border_strong,
                }))
                .cursor_pointer()
                .hover(|s| s.border_color(c(t.ui.text_strong)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(command(st, cmd, to)),
        );
    }
    // the colour block opens a picker under the row, and closes it; one look's at a time
    let picking = crate::controls::picker_open(&picker);
    let block = {
        let (picker, rgb) = (picker.clone(), look.color.0);
        let theme = t.clone();
        div()
            .id("mt-colour-block")
            .children(crate::targets::mark(|| "material/colour".to_owned()))
            .size(crate::kit::dense(26.))
            .flex_none()
            .rounded(crate::kit::radius(6.))
            .bg(c(rgba(look.color)))
            .border_1()
            .border_color(c(match picking {
                true => t.ui.accent,
                false => t.ui.border_strong,
            }))
            .cursor_pointer()
            .hover(|s| s.border_color(c(t.ui.text_strong)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, _| {
                crate::controls::toggle_picker(picker.clone(), rgb);
                window.refresh();
            })
            .tooltip(move |_, cx| {
                let tip = match picking {
                    true => words::CLOSE_THE_COLOUR_PICKER.text(),
                    false => words::PICK_A_COLOUR.text(),
                };
                Tooltip::view(tip, None, &theme, cx)
            })
    };
    let refused = |id: &'static str, el| crate::kit::unless_refused(id, cmd, el, t);
    let colour = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(6.))
                .child(block)
                .child(hex),
        )
        .child(swatches);
    out.push(refused("mt-colour", row(t, words::COLOUR.text(), colour)).into_any_element());
    if picking {
        let (st, set) = (st.clone(), set.clone());
        out.push(
            crate::controls::colour_picker(picker, t, look.color.0, move |rgb, done, _, cx| {
                let args = set("color", json!(Rgb(rgb).hex()), done);
                st.update(cx, |s, cx| {
                    s.run(cmd, args);
                    cx.notify();
                })
            })
            .max_w(px(WIDEST + 106.))
            .into_any_element(),
        );
    }
    for (prop, id, name, value, ends) in sliders(look) {
        let (st, set) = (st.clone(), set.clone());
        let control = if prop == "metallic" {
            div().flex().child(crate::controls::switch(
                id,
                t,
                value >= 0.5,
                move |on, _, cx| {
                    let args = set(prop, json!(on), true);
                    st.update(cx, |s, cx| {
                        s.run(cmd, args);
                        cx.notify();
                    })
                },
            ))
        } else {
            // shown as it is dragged, kept where it is let go
            crate::controls::slider(id, t, value, ends, move |v, done, _, cx| {
                let args = set(prop, json!((v * 100.0).round() / 100.0), done);
                st.update(cx, |s, cx| {
                    s.run(cmd, args);
                    cx.notify();
                })
            })
        };
        out.push(refused(id, row(t, name, control.max_w(px(WIDEST)))).into_any_element());
    }
    let go = {
        let (st, set) = (st.clone(), set.clone());
        move |prop: &str, value: Value, done: bool, cx: &mut gpui::App| {
            let args = set(prop, value, done);
            st.update(cx, |s, cx| {
                s.run(cmd, args);
                cx.notify();
            })
        }
    };
    let grained = {
        let go = go.clone();
        div().flex().child(crate::controls::switch(
            "mt-wood",
            t,
            look.wood.is_some(),
            move |on, _, cx| go("wood", json!(on), true, cx),
        ))
    };
    out.push(refused("mt-wood", row(t, words::WOOD_GRAIN.text(), grained)).into_any_element());
    let Some(w) = &look.wood else {
        return out;
    };
    let made = {
        let go = go.clone();
        crate::controls::segmented(
            "mt-wood-made",
            t,
            crate::controls::Tone::Subtle,
            [Made::Solid, Made::Boards, Made::Plywood]
                .map(|m| crate::controls::Segment::new(m, m.name()))
                .into(),
            Some(&Made::of(w)),
            move |m, _, cx| {
                let (prop, mm) = match m {
                    Made::Solid => ("wood_boards", 0.0),
                    Made::Boards => ("wood_boards", 95.0),
                    Made::Plywood => ("wood_plies", 1.5),
                };
                go(prop, json!(mm), true, cx)
            },
        )
    };
    out.push(refused("mt-wood-made", row(t, words::MADE_OF.text(), made)).into_any_element());
    for (prop, id, name, value, reach, ends) in wood_sliders(w) {
        let go = go.clone();
        let at = along(value, reach);
        let control = crate::controls::slider(id, t, at, ends, move |v, done, _, cx| {
            go(prop, json!(there(v, reach)), done, cx)
        });
        out.push(refused(id, row(t, name, control.max_w(px(WIDEST)))).into_any_element());
    }
    out
}

/// The same rows, to be read.
pub(crate) fn shown(t: &Theme, look: &Look) -> Vec<AnyElement> {
    let text = |s: String| div().truncate().text_color(c(t.ui.text_strong)).child(s);
    let mut out = vec![
        row(
            t,
            words::COLOUR.text(),
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(
                    div()
                        .size(crate::kit::dense(16.))
                        .flex_none()
                        .rounded(crate::kit::radius(4.))
                        .bg(c(rgba(look.color)))
                        .border_1()
                        .border_color(c(t.ui.border_strong)),
                )
                .child(text(look.color.hex())),
        )
        .into_any_element(),
    ];
    for (prop, _, name, value, ends) in sliders(look) {
        let control = if prop == "metallic" {
            text(match value >= 0.5 {
                true => said::YES.text().to_owned(),
                false => said::NO.text().to_owned(),
            })
        } else {
            crate::controls::meter(t, value, ends)
        };
        out.push(row(t, name, control.max_w(px(WIDEST))).into_any_element());
    }
    if let Some(w) = &look.wood {
        let made = text(Made::of(w).name().to_owned());
        out.push(row(t, words::WOOD_GRAIN.text(), made).into_any_element());
        for (_, _, name, value, reach, ends) in wood_sliders(w) {
            let control = crate::controls::meter(t, along(value, reach), ends);
            out.push(row(t, name, control.max_w(px(WIDEST))).into_any_element());
        }
    }
    out
}
