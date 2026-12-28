//! The panel of a drawing symbol: the symbol itself is the form. A tolerance
//! frame is a row of cells, each opening its choices under it; a weld and a
//! surface finish are drawn as they will be over their settings. The same
//! for the running tool and for a placed one (`ann`). Logic is
//! `drawing_symbols`.

use crate::app_state::AppState;
use crate::drawing_edit::{DrawingEditor, Field};
use crate::drawing_panels::{dropdown, input_with, key_row, label, row, seg, small_button};
use crate::drawing_symbols::{Cell, CellKind};
use crate::kit::{Tooltip, c};
use cad_drawing::display::{Ink, Owner, Text as Lettering};
use cad_drawing::geom::{Bounds, P2};
use cad_drawing::model::AnnId;
use cad_drawing::symbols::{
    self, Characteristic, Contour, DatumRef, Finish, Form, Lay, Limit, Made, Modified, Prim, Row,
    Tolerance, Weld, WeldKind, What, Zone,
};
use cad_theme::{Rgba, Theme};
use cad_words::ui::drawing_symbols as words;
use gpui::prelude::*;
use gpui::{AnyElement, Div, Entity, PathBuilder, Stateful, canvas, div, point, px};
use serde::Serialize;
use serde_json::{Value, json};

/// A capital's height in a cell, screen points.
const LETTER: f64 = 9.0;

/// What every part of the panel is drawn with.
struct Cx<'a> {
    st: &'a Entity<AppState>,
    t: &'a Theme,
    e: &'a DrawingEditor,
    ann: Option<AnnId>,
}

impl Cx<'_> {
    fn set(&self, prop: &str, value: impl Serialize) -> Value {
        let mut a = json!({ "target": "symbol", "prop": prop, "value": value });
        if let Some(n) = self.ann {
            a["ann"] = json!(n.0);
        }
        a
    }

    fn with(&self, prop: &str, value: impl Serialize, more: &[(&str, Value)]) -> Value {
        let mut a = self.set(prop, value);
        for (k, v) in more {
            a[*k] = v.clone();
        }
        a
    }

    fn field(&self, name: String, shown: &str, hint: Option<&str>) -> impl IntoElement {
        let mut args = json!({ "field": "symbol", "which": name });
        if let Some(n) = self.ann {
            args["ann"] = json!(n.0);
        }
        input_with(
            self.st,
            self.t,
            self.e,
            Field::Symbol(self.ann, name),
            args,
            shown.to_owned(),
            None,
            false,
            hint.map(str::to_owned),
        )
    }

    fn switch(&self, id: &'static str, title: &str, on: bool, prop: &str) -> impl IntoElement {
        let st = self.st.clone();
        let args = self.set(prop, Value::Null);
        crate::kit::unless_refused(
            id,
            "drawing.set",
            crate::controls::switch_row(id, self.t, title, None, on, move |on, _, cx| {
                let mut args = args.clone();
                args["value"] = json!(on);
                st.update(cx, |s, cx| {
                    s.run("drawing.set", args);
                    cx.notify();
                })
            }),
            self.t,
        )
    }

    /// A box to click with a sign in it: on, it is ringed.
    fn cell(
        &self,
        id: String,
        inside: impl IntoElement,
        on: bool,
        tip: Option<String>,
        args: Value,
    ) -> Stateful<Div> {
        let t = self.t;
        let st = self.st.clone();
        let theme = t.clone();
        div()
            .id(gpui::SharedString::from(id))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(6.))
            .border_1()
            .border_color(c(if on { t.ui.accent } else { t.ui.border }))
            .bg(c(if on { t.ui.accent_bg } else { t.ui.bg_base }))
            .hover(|s| s.border_color(c(if on { t.ui.accent } else { t.ui.border_strong })))
            .cursor(gpui::CursorStyle::PointingHand)
            .child(inside)
            .when_some(tip, |d, tip| {
                d.tooltip(move |_, cx| Tooltip::why(tip.clone(), None, None, &theme, cx))
            })
            .on_click(move |_, _, cx| {
                st.update(cx, |s, cx| {
                    s.commit_typing();
                    s.run("drawing.set", args.clone());
                    cx.notify();
                })
            })
    }
}

/// A symbol's picture in the panel, `k` points to its millimetre, its box
/// `b` in the middle of its element.
fn drawn(prims: Vec<Prim>, b: Bounds, k: f64, color: Rgba) -> impl IntoElement {
    let [w, h] = b.size();
    canvas(
        |_, _, _| {},
        move |at, _, window, _| {
            let mid = b.center();
            let (ox, oy) = (
                f64::from(at.origin.x) + f64::from(at.size.width) / 2.0,
                f64::from(at.origin.y) + f64::from(at.size.height) / 2.0,
            );
            let q = |p: P2| {
                point(
                    px((ox + (p[0] - mid[0]) * k) as f32),
                    px((oy + (p[1] - mid[1]) * k) as f32),
                )
            };
            let mut paint = |mut path: PathBuilder, rings: &[Vec<P2>], close: bool| {
                for ring in rings {
                    for (i, p) in ring.iter().enumerate() {
                        if i == 0 {
                            path.move_to(q(*p));
                        } else {
                            path.line_to(q(*p));
                        }
                    }
                    if close {
                        path.close();
                    }
                }
                if let Ok(p) = path.build() {
                    window.paint_path(p, c(color));
                }
            };
            let pen = px(1.2);
            for p in &prims {
                match p {
                    Prim::Line(pts) => {
                        paint(PathBuilder::stroke(pen), std::slice::from_ref(pts), false)
                    }
                    Prim::Dashed(pts) => paint(
                        PathBuilder::stroke(pen).dash_array(&[px(5.), px(3.)]),
                        std::slice::from_ref(pts),
                        false,
                    ),
                    Prim::Fill(pts) => paint(PathBuilder::fill(), std::slice::from_ref(pts), true),
                    Prim::Text { text, at, size } => {
                        let rings = cad_drawing::text::font().outline(
                            &Lettering {
                                text: text.clone(),
                                origin: *at,
                                dir: [1.0, 0.0],
                                size: *size,
                                ink: Ink::AnnotationText,
                                owner: Owner::None,
                                color: None,
                            },
                            0.2 / k,
                        );
                        if !rings.is_empty() {
                            paint(PathBuilder::fill(), &rings, true);
                        }
                    }
                }
            }
        },
    )
    .w(px((w * k) as f32))
    .h(px((h * k) as f32))
}

/// A sign alone, in a box of its own size.
fn sign(prims: Vec<Prim>, color: Rgba) -> impl IntoElement {
    let b = prims
        .iter()
        .fold(Bounds::EMPTY, |b, p| b.union(&p.bounds()));
    drawn(prims, b, LETTER, color)
}

/// The panel's rows, under its title.
pub(crate) fn form(
    st: &Entity<AppState>,
    t: &Theme,
    e: &DrawingEditor,
    ann: Option<AnnId>,
    p: Div,
) -> Div {
    let Some((what, own)) = e.symbol_what(ann) else {
        return p;
    };
    let cx = Cx { st, t, e, ann };
    let form = e.symbol_form(own);
    // what is being typed shows in the symbol at once
    let typed = if ann.is_none() {
        e.symbol_typed()
    } else {
        None
    };
    let what = typed.as_ref().unwrap_or(what);
    let forms: Vec<(Form, &'static str)> = match what {
        What::Tolerance(_) => vec![
            (Form::Iso, words::ISO_1101.text()),
            (Form::Asme, words::ASME_Y14_5.text()),
        ],
        // the two draw a datum alike
        What::Datum { .. } => vec![],
        What::Weld(_) => vec![
            (Form::Iso, words::ISO_2553.text()),
            (Form::Asme, words::AWS_A2_4.text()),
        ],
        What::Finish(_) => vec![
            (Form::Iso, words::ISO_21920_1.text()),
            (Form::Iso1302, words::ISO_1302.text()),
            (Form::Asme, words::ASME_Y14_36.text()),
        ],
    };
    let mut p = p;
    if let Some(now) = forms
        .iter()
        .find(|f| f.0 == form)
        .or(forms.first())
        .map(|f| f.1)
    {
        p = p.child(row(
            t,
            words::STANDARD.text(),
            dropdown(
                st,
                t,
                e,
                "symbol-form",
                now.to_owned(),
                forms
                    .iter()
                    .map(|(f, l)| ((*l).to_owned(), "drawing.set", cx.set("form", f)))
                    .collect(),
            ),
        ));
    }
    let command = crate::drawing_symbols::command_of(what);
    let p = match what {
        What::Tolerance(x) => tolerance(&cx, x, form, p),
        What::Datum { letter } => p.child(row(
            t,
            words::LETTER.text(),
            div()
                .w(crate::kit::dense(64.))
                .child(cx.field("letter".into(), letter, None)),
        )),
        What::Weld(x) => weld(&cx, x, form, p),
        What::Finish(x) => finish(&cx, x, form, p),
    };
    p.when_some(ann, |p, a| {
        p.child(div().flex().child(small_button(
            st,
            t,
            "symbol-attach",
            words::ATTACH_TO.text(),
            command,
            json!({ "attach": a.0 }),
        )))
    })
}

// ------------------------------------------------------------- tolerance

fn tolerance(cx: &Cx, x: &Tolerance, form: Form, mut p: Div) -> Div {
    let t = cx.t;
    let open = cx.e.symbol_cell;
    for (i, r) in x.rows.iter().enumerate() {
        p = p.child(frame_row(cx, r, i, open, x.rows.len() > 1));
        if open.row == i {
            p = p.child(match open.is {
                CellKind::Characteristic => characteristics(cx, r, i, form),
                CellKind::Tolerance => zone(cx, r, i, form),
                CellKind::Datum(k) => datum(cx, r, i, k, form),
            });
        }
    }
    p.child(div().flex().child(small_button(
        cx.st,
        t,
        "symbol-add-row",
        words::ADD_ROW.text(),
        "drawing.set",
        cx.set("add_row", Value::Null),
    )))
    .child(row(
        t,
        words::TEXT_ABOVE.text(),
        cx.field("above".into(), &x.above, Some("4× Ø5.5")),
    ))
}

/// A row of the frame: its cells, each opening its choices.
fn frame_row(cx: &Cx, r: &Row, i: usize, open: Cell, many: bool) -> Div {
    let t = cx.t;
    let at = |is: CellKind| open == Cell { row: i, is };
    let ink = |on: bool| if on { t.ui.accent } else { t.ui.text_strong };
    let args =
        |value: &str, k: usize| cx.with("cell", value, &[("row", json!(i)), ("datum", json!(k))]);
    let big = |d: Stateful<Div>| {
        d.h(crate::kit::dense(34.))
            .min_w(crate::kit::dense(34.))
            .px(crate::kit::dense(8.))
    };
    let on = at(CellKind::Characteristic);
    let mut line = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(crate::kit::dense(4.))
        .child(big(cx.cell(
            format!("symbol-char-{i}"),
            sign(
                symbols::characteristic(r.characteristic, [0.0, 0.0], 1.0),
                ink(on),
            ),
            on,
            Some(words::CHARACTERISTIC.text().into()),
            args("characteristic", 0),
        )));
    let on = at(CellKind::Tolerance);
    let blank = r.value.trim().is_empty() && r.zone == Zone::Width && r.modifiers.is_empty();
    line = line.child(big(cx.cell(
        format!("symbol-tol-{i}"),
        if blank {
            faint(t, "0.1")
        } else {
            sign(symbols::zone_cell(r, 1.0).0, ink(on)).into_any_element()
        },
        on,
        Some(words::TOLERANCE.text().into()),
        args("tolerance", 0),
    )));
    if r.characteristic.takes_datums() {
        let used = r.used().len();
        // the ones there, and where the next goes
        for k in 0..(used + 1).min(3) {
            let on = at(CellKind::Datum(k));
            let d = &r.datums[k];
            let (inside, tip) = if k < used {
                (
                    sign(symbols::datum_cell(d, 1.0).0, ink(on)).into_any_element(),
                    datum_name(k),
                )
            } else {
                (
                    crate::kit::ic("plus", 12., t.ui.text_faint).into_any_element(),
                    words::ADD_DATUM.text(),
                )
            };
            line = line.child(big(cx.cell(
                format!("symbol-datum-{i}-{k}"),
                inside,
                on,
                Some(tip.into()),
                args("datum", k),
            )));
        }
    }
    if many {
        line = line
            .child(div().flex_1())
            .child(crate::drawing_panels::small_icon(
                cx.st,
                t,
                format!("symbol-remove-row-{i}"),
                "x",
                12.,
                words::REMOVE_ROW.text().into(),
                "drawing.set",
                cx.with("remove_row", Value::Null, &[("row", json!(i))]),
                true,
            ));
    }
    line
}

fn faint(t: &Theme, text: &str) -> AnyElement {
    div()
        .text_size(px(12.))
        .text_color(c(t.ui.text_faint))
        .child(text.to_owned())
        .into_any_element()
}

fn datum_name(k: usize) -> &'static str {
    match k {
        0 => words::FIRST_DATUM,
        1 => words::SECOND_DATUM,
        _ => words::THIRD_DATUM,
    }
    .text()
}

fn column() -> Div {
    div().flex().flex_col().gap(crate::kit::dense(6.))
}

fn wrap() -> Div {
    div().flex().flex_wrap().gap(crate::kit::dense(4.))
}

fn characteristics(cx: &Cx, r: &Row, i: usize, form: Form) -> Div {
    let t = cx.t;
    let mut grid = wrap();
    for ch in Characteristic::ALL.into_iter().filter(|x| x.offered(form)) {
        let on = ch == r.characteristic;
        grid = grid.child(
            cx.cell(
                format!("symbol-ch-{}", ch as u8),
                sign(
                    symbols::characteristic(ch, [0.0, 0.0], 0.85),
                    if on { t.ui.accent } else { t.ui.text_strong },
                ),
                on,
                Some(ch.name().into()),
                cx.with("characteristic", ch, &[("row", json!(i))]),
            )
            .w(crate::kit::dense(32.))
            .h(crate::kit::dense(30.)),
        );
    }
    column()
        .child(label(t, r.characteristic.name()))
        .child(grid)
}

fn zone(cx: &Cx, r: &Row, i: usize, form: Form) -> Div {
    let t = cx.t;
    let mut out = column().child(label(t, words::TOLERANCE.text()));
    if r.characteristic.round() {
        let mut zones = vec![
            (Zone::Width, words::WIDTH.text()),
            (Zone::Round, words::ROUND.text()),
        ];
        if r.characteristic == Characteristic::Position {
            zones.push((Zone::Sphere, words::SPHERE.text()));
        }
        out = out.child(seg(
            cx.st,
            t,
            "symbol-zone",
            zones
                .iter()
                .map(|(z, l)| {
                    (
                        (*l).to_owned(),
                        "drawing.set",
                        cx.with("zone", z, &[("row", json!(i))]),
                    )
                })
                .collect(),
            zones.iter().position(|z| z.0 == r.zone),
        ));
    }
    out = out.child(row(
        t,
        words::VALUE.text(),
        cx.field(format!("value.{i}"), &r.value, Some("0.1")),
    ));
    modifiers(
        cx,
        out,
        r.characteristic.modifiers(form),
        &r.modifiers,
        form,
        i,
        None,
    )
}

fn datum(cx: &Cx, r: &Row, i: usize, k: usize, form: Form) -> Div {
    let t = cx.t;
    let now: &DatumRef = &r.datums[k];
    let args = |letter: &str| cx.with("datum", letter, &[("row", json!(i)), ("datum", json!(k))]);
    let word = |s: &str, on: bool| {
        div()
            .text_size(px(12.))
            .text_color(c(if on { t.ui.accent } else { t.ui.text_strong }))
            .child(s.to_owned())
    };
    let small = |d: Stateful<Div>| {
        d.h(crate::kit::dense(26.))
            .min_w(crate::kit::dense(28.))
            .px(crate::kit::dense(8.))
    };
    let mut line = wrap().items_center();
    for l in symbols::datums(&cx.e.drawing) {
        let on = l == now.letter;
        line = line.child(small(cx.cell(
            format!("symbol-letter-{l}"),
            word(&l, on),
            on,
            None,
            args(&l),
        )));
    }
    let none = now.letter.is_empty();
    line = line
        .child(small(cx.cell(
            "symbol-letter-none".into(),
            word(words::NO_DATUM.text(), none),
            none,
            None,
            args(""),
        )))
        // a common datum, or one not on the drawing yet
        .child(div().w(crate::kit::dense(64.)).child(cx.field(
            format!("datum.{i}.{k}"),
            &now.letter,
            Some(words::LETTER.text()),
        )));
    let out = column().child(label(t, datum_name(k))).child(line);
    if none {
        return out;
    }
    use symbols::Modifier::{Least, Maximum};
    modifiers(cx, out, &[Maximum, Least], &now.modifiers, form, i, Some(k))
}

/// The modifiers offered, each a switch of its own, and the number of one
/// that takes one.
fn modifiers(
    cx: &Cx,
    mut out: Div,
    offered: &[symbols::Modifier],
    now: &[Modified],
    form: Form,
    i: usize,
    datum: Option<usize>,
) -> Div {
    let t = cx.t;
    let mut line = wrap();
    for m in offered {
        let on = now.iter().any(|x| x.is == *m);
        let mut args = cx.with("modifier", m, &[("row", json!(i))]);
        if let Some(k) = datum {
            args["datum"] = json!(k);
        }
        let color = if on { t.ui.accent } else { t.ui.text_strong };
        let one = DatumRef {
            letter: String::new(),
            modifiers: vec![Modified {
                is: *m,
                amount: String::new(),
            }],
        };
        line = line.child(
            cx.cell(
                format!("symbol-mod-{}", m.letters()),
                sign(symbols::datum_cell(&one, 0.95).0, color),
                on,
                Some(m.name(form, datum.is_some()).into()),
                args,
            )
            .h(crate::kit::dense(28.))
            .min_w(crate::kit::dense(32.))
            .px(crate::kit::dense(6.)),
        );
    }
    out = out.child(label(t, words::MODIFIERS.text())).child(line);
    for (k, m) in now.iter().enumerate() {
        if let (None, Some(said)) = (datum, m.is.amount()) {
            out = out.child(row(
                t,
                said,
                cx.field(format!("amount.{i}.{k}"), &m.amount, None),
            ));
        }
    }
    out
}

// ------------------------------------------------------------------ weld

/// The symbol as it will be on the sheet, in the panel's own colours.
fn live(t: &Theme, pic: symbols::Picture) -> Div {
    let b = pic.bounds();
    let [w, h] = b.size();
    // smaller where it is long or tall
    let k = (1.5 * LETTER)
        .min(280.0 / w.max(1e-6))
        .min(84.0 / h.max(1e-6));
    div()
        .h(crate::kit::dense(100.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_base))
        .overflow_hidden()
        .child(drawn(pic.prims, b, k, t.ui.text_strong))
}

fn weld(cx: &Cx, w: &Weld, form: Form, mut p: Div) -> Div {
    let t = cx.t;
    p = p.child(live(t, symbols::weld(w, form, 1.0, false)));
    let other = cx.e.symbol_cell.row == 1;
    let (s, side) = if other {
        (&w.other, "other")
    } else {
        (&w.arrow, "arrow")
    };
    p = p.child(seg(
        cx.st,
        t,
        "symbol-side",
        vec![
            (
                words::ARROW_SIDE.text().into(),
                "drawing.set",
                cx.with("cell", "characteristic", &[("row", json!(0))]),
            ),
            (
                words::OTHER_SIDE.text().into(),
                "drawing.set",
                cx.with("cell", "characteristic", &[("row", json!(1))]),
            ),
        ],
        Some(usize::from(other)),
    ));
    let mut grid = wrap();
    for k in WeldKind::ALL {
        let on = k == s.kind;
        let color = if on { t.ui.accent } else { t.ui.text_strong };
        let inside = if k == WeldKind::None {
            crate::kit::ic("minus", 12., if on { t.ui.accent } else { t.ui.text_faint })
                .into_any_element()
        } else {
            sign(
                symbols::weld_sign(k, Contour::None, [0.0, 0.0], other == form.asme(), 0.9).0,
                color,
            )
            .into_any_element()
        };
        grid = grid.child(
            cx.cell(
                format!("symbol-weld-{}", k as u8),
                inside,
                on,
                Some(k.name().into()),
                cx.with("kind", k, &[("side", json!(side))]),
            )
            .w(crate::kit::dense(32.))
            .h(crate::kit::dense(30.)),
        );
    }
    p = p.child(grid);
    if s.kind != WeldKind::None {
        let narrow = |name: &str, shown: &str| {
            div().w(crate::kit::dense(64.)).flex_none().child(cx.field(
                format!("{name}.{side}"),
                shown,
                None,
            ))
        };
        let mut size = div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(6.))
            .child(narrow("size", &s.size));
        // ISO says which of a fillet's two sizes it is
        if !form.asme() && s.kind == WeldKind::Fillet {
            size = size.child(div().flex_1().min_w_0().child(seg(
                cx.st,
                t,
                "symbol-leg",
                vec![
                    (
                        words::THROAT.text().into(),
                        "drawing.set",
                        cx.set("leg", false),
                    ),
                    (words::LEG.text().into(), "drawing.set", cx.set("leg", true)),
                ],
                Some(usize::from(w.leg)),
            )));
        }
        p = p.child(row(t, words::SIZE.text(), size));
        let titled = |title: &str, name: &str, shown: &str| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(crate::kit::dense(3.))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(title.to_owned()),
                )
                .child(cx.field(format!("{name}.{side}"), shown, None))
        };
        let mut lengths = div().flex().gap(crate::kit::dense(6.));
        // AWS writes no count
        if !form.asme() {
            lengths = lengths.child(titled(words::WELDS.text(), "count", &s.count));
        }
        p = p.child(
            lengths
                .child(titled(words::LENGTH.text(), "length", &s.length))
                .child(titled(
                    if form.asme() {
                        words::PITCH.text()
                    } else {
                        words::GAP.text()
                    },
                    "gap",
                    &s.gap,
                )),
        );
        let all = [
            (Contour::None, words::NO_CONTOUR.text()),
            (Contour::Flat, words::FLAT.text()),
            (Contour::Convex, words::CONVEX.text()),
            (Contour::Concave, words::CONCAVE.text()),
        ];
        p = p.child(label(t, words::CONTOUR.text())).child(seg(
            cx.st,
            t,
            "symbol-contour",
            all.iter()
                .map(|(k, l)| {
                    (
                        (*l).to_owned(),
                        "drawing.set",
                        cx.with("contour", k, &[("side", json!(side))]),
                    )
                })
                .collect(),
            all.iter().position(|x| x.0 == s.contour),
        ));
    }
    // the usual processes, by ISO 4063's number or AWS's letters
    let processes = [
        ("135", "GMAW", words::MAG.text()),
        ("136", "FCAW", words::FLUX_CORED.text()),
        ("111", "SMAW", words::MANUAL_ARC.text()),
        ("141", "GTAW", words::TIG.text()),
        ("121", "SAW", words::SUBMERGED_ARC.text()),
    ];
    let mut options = vec![(
        words::NO_PROCESS.text().to_owned(),
        "drawing.set",
        cx.set("process", ""),
    )];
    let mut now = if w.process.is_empty() {
        words::NO_PROCESS.text().to_owned()
    } else {
        w.process.clone()
    };
    for (iso, aws, name) in processes {
        let code = if form.asme() { aws } else { iso };
        let said = words::code_name(&code, &name).to_string();
        if w.process == code {
            now = said.clone();
        }
        options.push((said, "drawing.set", cx.set("process", code)));
    }
    p.child(cx.switch("symbol-round", words::ALL_ROUND.text(), w.round, "round"))
        .child(cx.switch("symbol-site", words::SITE_WELD.text(), w.site, "site"))
        .child(row(
            t,
            words::PROCESS.text(),
            dropdown(cx.st, t, cx.e, "symbol-process", now, options),
        ))
}

// ---------------------------------------------------------------- finish

fn finish(cx: &Cx, f: &Finish, form: Form, mut p: Div) -> Div {
    let t = cx.t;
    p = p.child(live(t, symbols::finish(f, form, 1.0)));
    let made = [
        (Made::Any, words::ANY_PROCESS.text()),
        (Made::Removed, words::MATERIAL_REMOVED.text()),
        (Made::NotRemoved, words::NOT_REMOVED.text()),
    ];
    p = p.child(seg(
        cx.st,
        t,
        "symbol-made",
        made.iter()
            .map(|(m, l)| ((*l).to_owned(), "drawing.set", cx.set("made", m)))
            .collect(),
        made.iter().position(|m| m.0 == f.made),
    ));
    let limit = |i: usize, l: &Limit| {
        let all = ["Ra", "Rz", "Rt"];
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(6.))
            .child(
                div().flex_1().min_w_0().child(seg(
                    cx.st,
                    t,
                    if i == 0 {
                        "symbol-par-0"
                    } else {
                        "symbol-par-1"
                    },
                    all.iter()
                        .map(|k| {
                            (
                                (*k).to_owned(),
                                "drawing.set",
                                cx.with("parameter", k, &[("limit", json!(i))]),
                            )
                        })
                        .collect(),
                    all.iter().position(|k| *k == l.parameter),
                )),
            )
            .child(div().w(crate::kit::dense(56.)).flex_none().child(cx.field(
                format!("limit.{i}"),
                &l.value,
                None,
            )))
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(words::MICROMETRES.text()),
            )
    };
    p = p
        .child(label(t, words::LIMIT.text()))
        .child(limit(0, &f.limit))
        .child(cx.switch(
            "symbol-second",
            words::SECOND_LIMIT.text(),
            f.second.is_some(),
            "second",
        ));
    if let Some(l) = &f.second {
        p = p.child(limit(1, l));
    }
    p = p.child(row(
        t,
        words::RULE.text(),
        seg(
            cx.st,
            t,
            "symbol-rule",
            vec![
                (
                    words::MAXIMUM.text().into(),
                    "drawing.set",
                    cx.set("sixteen", false),
                ),
                (
                    words::SIXTEEN_PERCENT.text().into(),
                    "drawing.set",
                    cx.set("sixteen", true),
                ),
            ],
            Some(usize::from(f.sixteen)),
        ),
    ));
    let mut lays = wrap();
    for l in Lay::ALL {
        let on = l == f.lay;
        let color = if on { t.ui.accent } else { t.ui.text_strong };
        let inside = if l == Lay::None {
            crate::kit::ic("minus", 12., if on { t.ui.accent } else { t.ui.text_faint })
                .into_any_element()
        } else {
            sign(symbols::lay(l, [0.0, 0.0], 1.0), color).into_any_element()
        };
        lays = lays.child(
            cx.cell(
                format!("symbol-lay-{}", l as u8),
                inside,
                on,
                Some(l.name().into()),
                cx.set("lay", l),
            )
            .w(crate::kit::dense(32.))
            .h(crate::kit::dense(28.)),
        );
    }
    p.child(label(t, words::LAY.text()))
        .child(lays)
        .child(row(
            t,
            words::PROCESS.text(),
            cx.field("process".into(), &f.process, None),
        ))
        .child(cx.switch(
            "symbol-around",
            words::ALL_AROUND.text(),
            f.around,
            "around",
        ))
}

pub(crate) fn keys(state: &AppState, t: &Theme) -> Div {
    key_row(
        state,
        t,
        vec![
            ("drawing.grab", words::KEY_MOVE.text()),
            ("edit.delete", words::KEY_DELETE.text()),
        ],
    )
}
