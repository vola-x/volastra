//! A drawing's annotations as a script lists, reads, moves, renames,
//! re-attaches and deletes them, whatever they are.

use super::drawing::{ann_named, choice_arg, drawing_of, listed, point_arg, switch_arg, view_arg};
use super::drawing_elements::picked;
use super::drawing_read::{annotation, kind_word, near, place};
use super::*;
use crate::drawing_edit::{DrawingEditor, DrawingId, Node};
use cad_drawing::geom;
use cad_drawing::model::{
    AnchorAt, AnnId, AnnKind, DimKind, Measure, Placement, TextAlign, TextPlace, Tip, Tolerance,
};
use cad_drawing::style::StyleKind;
use cad_protocol::methods::drawing::{Curve2, RefState};

/// The annotations `args` names by `key`: one, or a list.
pub(super) fn anns_arg(e: &DrawingEditor, args: &Value, key: &str) -> Result<Vec<AnnId>, String> {
    match args.get(key).filter(|v| !v.is_null()) {
        None => Err(format!("{key} is an id an answer gave, or a list of them")),
        Some(Value::Array(list)) if !list.is_empty() => {
            list.iter().map(|v| ann_named(e, v, key)).collect()
        }
        Some(v) => Ok(vec![ann_named(e, v, key)?]),
    }
}

/// An element as a script names it: `Edge12`, `Edge12.centre`.
fn element_said(x: &cad_drawing::model::Anchor) -> String {
    let point = match x.at {
        AnchorAt::Centre => ".centre",
        AnchorAt::Start => ".start",
        AnchorAt::End => ".end",
        AnchorAt::Quadrant(0) | AnchorAt::Outline(0) => ".right",
        AnchorAt::Quadrant(1) | AnchorAt::Outline(1) => ".top",
        AnchorAt::Quadrant(2) | AnchorAt::Outline(2) => ".left",
        AnchorAt::Quadrant(_) | AnchorAt::Outline(_) => ".bottom",
        AnchorAt::Whole | AnchorAt::Silhouette => "",
    };
    match cad_drawing::sketch_geo::is_sketch(&x.element) {
        // the drawing's own point: an intersection's id
        true => x
            .element
            .as_str()
            .split(':')
            .nth(1)
            .unwrap_or_default()
            .to_owned(),
        false => format!("{}{point}", x.element.as_str()),
    }
}

/// A tolerance as it is typed, in the drawing's units.
fn tolerance_said(e: &DrawingEditor, t: Tolerance, angle: bool) -> Option<String> {
    let per = match angle {
        true => 1.0,
        false => e.drawing.units().per(cad_core::units::Quantity::Length),
    };
    let n = |v: f64| cad_drawing::vars::format_number(v / per, 6, true);
    match t {
        Tolerance::None => None,
        Tolerance::Symmetric { value } => Some(n(value)),
        Tolerance::Deviation { upper, lower } => Some(format!("+{}/-{}", n(upper), n(lower))),
        Tolerance::Limits { upper, lower } => Some(format!("limits {}/{}", n(upper), n(lower))),
    }
}

/// An annotation, whole.
pub(super) fn annotation_whole(e: &DrawingEditor, id: AnnId) -> Option<Value> {
    let d = &e.drawing;
    let a = d.annotation(id)?;
    let mut o = annotation(e, a);
    let on: Vec<String> = a.anchors().into_iter().map(element_said).collect();
    if !on.is_empty() {
        o["on"] = json!(on);
    }
    match &a.kind {
        AnnKind::Dimension(dim) => {
            let angle = matches!(dim.kind, DimKind::Angle { .. });
            match dim.kind {
                DimKind::Linear { measure } => {
                    o["measure"] = json!(match measure {
                        Measure::Horizontal => "horizontal",
                        Measure::Vertical => "vertical",
                        Measure::Aligned => "aligned",
                        Measure::Auto => "auto",
                    })
                }
                DimKind::Angle { reflex: true, .. } => o["reflex"] = json!(true),
                _ => {}
            }
            o["template"] = json!(cad_drawing::layout::template_of(d, dim));
            if let Some(t) = tolerance_said(e, dim.tolerance, angle) {
                o["tolerance"] = json!(t);
            }
            if let Some(v) = dim.value_override {
                o["override"] = json!(near(v));
            }
            if let Some(p) = dim.precision {
                o["decimals"] = json!(p);
            }
            o["text_align"] = json!(match dim.align {
                TextAlign::Parallel => "parallel",
                TextAlign::Perpendicular => "perpendicular",
                TextAlign::Horizontal => "horizontal",
            });
            o["text_place"] = json!(match dim.place {
                TextPlace::Inline => "inline",
                TextPlace::Offset => "offset",
            });
            if dim.arrows_out {
                o["arrows"] = json!("out");
            }
            if dim.far_side {
                o["far_side"] = json!(true);
            }
            if let Some(s) = &dim.style {
                o["style"] = json!(s);
            }
        }
        AnnKind::Note(n) => {
            o["text"] = json!(n.text);
            if let Some(shows) = e.layout().annotations.get(&id).and_then(|i| i.text.clone())
                && shows != n.text
            {
                o["shows"] = json!(shows);
            }
            let x = e.layout().views.get(&match a.placement {
                Placement::View(v) => v,
                Placement::Sheet(_) => cad_drawing::model::ViewId(0),
            });
            o["leaders"] = n
                .leaders
                .iter()
                .map(|t| match t {
                    Tip::Model { anchor, .. } => json!({ "to": element_said(anchor) }),
                    Tip::Free { at, .. } => json!({
                        "to": place(match (a.placement, x) {
                            (Placement::View(_), Some(i)) => i.xform.to_sheet(*at),
                            _ => *at,
                        }),
                    }),
                })
                .collect();
            if n.border {
                o["border"] = json!(true);
            }
            if n.hide_leaders {
                o["hide_leaders"] = json!(true);
            }
            o["align"] = json!(match n.align {
                cad_drawing::model::NoteAlign::Left => "left",
                cad_drawing::model::NoteAlign::Center => "centre",
                cad_drawing::model::NoteAlign::Right => "right",
            });
            if let Some(h) = n.height {
                o["height"] = json!(near(h));
            }
            if let Some(s) = &n.style {
                o["style"] = json!(s);
            }
        }
        AnnKind::Balloon(b) => {
            o["component"] = json!(e.component_display(
                match a.placement {
                    Placement::View(v) => v,
                    Placement::Sheet(_) => cad_drawing::model::ViewId(0),
                },
                &b.component
            ));
            if let Some(el) = &b.element {
                o["on"] = json!([el.as_str()]);
            }
        }
        _ => {}
    }
    if let Some(l) = &a.line {
        o["line_style"] = json!(l);
    }
    // what is lost, what it was, and what it could be now
    let lost: Vec<Value> = a
        .anchors()
        .iter()
        .enumerate()
        .filter(|(_, x)| {
            e.refs
                .get(&x.reference)
                .is_some_and(|r| r.state != RefState::Ok)
        })
        .map(|(i, x)| {
            let options: Vec<String> = e
                .reattach_options(id, i)
                .iter()
                .map(|m| {
                    element_said(&cad_drawing::model::Anchor {
                        reference: String::new(),
                        element: m.element.clone(),
                        at: m.at,
                        last: None,
                        component: m.component.clone(),
                        hole: None,
                    })
                })
                .collect();
            let _ = x;
            json!({ "which": i + 1, "was": e.reattach_was(id, i), "could_be": options })
        })
        .collect();
    if !lost.is_empty() {
        o["lost"] = json!(lost);
    }
    Some(o)
}

/// What annotations `ids` are once their references are held. Made by a
/// step called `made`: one the engine could not hold is taken back, with
/// why.
pub(super) fn anns_after(drawing: DrawingId, ids: Vec<AnnId>, made: Option<&'static str>) -> Did {
    Did::Then(Box::new(move |s, _| {
        let failed = s
            .script
            .drawing_failed
            .take_if(|f| f.0 == drawing)
            .map(|f| f.1);
        let e = s
            .drawings
            .iter_mut()
            .find(|e| e.id == drawing)
            .ok_or(("The drawing was closed".to_owned(), None))?;
        let d = &e.drawing;
        let unheld = ids.iter().any(|a| {
            d.annotation(*a).is_some_and(|x| {
                let open = match x.placement {
                    Placement::View(v) => d
                        .view(v)
                        .and_then(|v| e.models.get(&v.model))
                        .is_some_and(|m| !m.missing),
                    Placement::Sheet(_) => false,
                };
                open && x.anchors().iter().any(|y| {
                    y.reference.is_empty() && !cad_drawing::sketch_geo::is_sketch(&y.element)
                })
            })
        });
        // what the engine did not hold is taken back, with why: a
        // reference not made, a re-attach not held
        if let (true, Some(label)) = (unheld, made) {
            e.drop_step(label);
            return Err((
                failed.map(|f| f.english()).unwrap_or_else(|| {
                    "The engine could not keep track of what it is on, so it was not made".into()
                }),
                None,
            ));
        }
        let e = drawing_of(s, drawing).ok_or(("The drawing was closed".to_owned(), None))?;
        Ok(match ids.as_slice() {
            [one] => annotation_whole(e, *one).unwrap_or(Value::Null),
            many => Value::Array(
                many.iter()
                    .filter_map(|a| annotation_whole(e, *a))
                    .collect(),
            ),
        })
    }))
}

/// `annotation.list`.
pub(super) fn list(e: &DrawingEditor, args: &Value) -> Result<Value, String> {
    let d = &e.drawing;
    let sheet = match args.get("sheet").filter(|v| !v.is_null()) {
        Some(v) => Some(super::drawing::sheet_named(e, v, "sheet")?),
        None => None,
    };
    let view = match args.get("view").filter(|v| !v.is_null()) {
        Some(_) => Some(view_arg(e, args, "view")?),
        None => None,
    };
    let kinds = [
        "linear",
        "radius",
        "diameter",
        "angle",
        "note",
        "centre_mark",
        "centreline",
        "intersection",
        "bom",
        "balloon",
        "bend_table",
        "revision_table",
        "revision_cloud",
        "revision_mark",
        "geometric_tolerance",
        "datum",
        "weld",
        "surface_finish",
        "dimension",
    ];
    let kind = choice_arg(args, "kind", &kinds)?;
    let lost = switch_arg(args, "lost")? == Some(true);
    let gone = e.lost();
    Ok(Value::Array(
        d.annotations
            .iter()
            .filter(|a| sheet.is_none_or(|s| d.annotation_sheet(a) == Some(s)))
            .filter(|a| view.is_none_or(|v| a.placement == Placement::View(v)))
            .filter(|a| {
                kind.is_none_or(|k| {
                    k == kind_word(a)
                        || (k == "dimension" && matches!(a.kind, AnnKind::Dimension(_)))
                })
            })
            .filter(|a| !lost || gone.contains(&a.id))
            .map(|a| annotation(e, a))
            .collect(),
    ))
}

/// `annotation.get`.
pub(super) fn get(e: &DrawingEditor, args: &Value) -> Result<Value, String> {
    let id = ann_named(
        e,
        args.get("annotation").unwrap_or(&Value::Null),
        "annotation",
    )?;
    annotation_whole(e, id).ok_or_else(|| "That is gone".into())
}

impl AppState {
    pub(super) fn drawing_annotations(
        &mut self,
        action: &str,
        args: &Value,
    ) -> Result<Did, super::Refusal> {
        let e = self
            .drawing()
            .ok_or(super::Refusal::from("Open a drawing first"))?;
        let key = match action {
            "annotation.attach" => "annotation",
            _ => "annotations",
        };
        let ids = anns_arg(e, args, key)?;
        match action {
            "annotation.move" => {
                let (at, by) = (point_arg(args, "at")?, point_arg(args, "by")?);
                if at.is_some() == by.is_some() {
                    return Err(super::Refusal::from(
                        "annotation.move takes at, where it goes, or by",
                    ));
                }
                if at.is_some() && ids.len() > 1 {
                    return Err(super::Refusal::from(
                        "at is where one goes: by moves several",
                    ));
                }
                let label = match ids.len() {
                    1 => "Move Annotation",
                    _ => "Move Items",
                };
                let (drawing, ()) = self.drawing_step(label, |e| {
                    for a in &ids {
                        let row = e.row_label(Node::Ann(*a));
                        if e.drawing.is_locked(Node::Ann(*a)) {
                            return Err(format!(
                                "{row} is locked: annotation.change locked=false (or its view's or sheet's)"
                            ));
                        }
                        let x = e.drawing.annotation(*a).ok_or("That is gone")?;
                        if matches!(
                            x.kind,
                            AnnKind::CentreMark { .. }
                                | AnnKind::Centreline { .. }
                                | AnnKind::Intersection { .. }
                        ) {
                            return Err(format!("{row} stays on what it marks"));
                        }
                        let delta = match (at, by) {
                            (Some(p), _) => {
                                let now = annotation(e, x)["at"].clone();
                                let now = super::drawing::point_of(&now, "at")?;
                                geom::sub(p, now)
                            }
                            (_, Some(d)) => d,
                            _ => [0.0, 0.0],
                        };
                        e.move_annotation(*a, delta);
                        e.settle_boms(&[*a]);
                    }
                    e.relayout();
                    Ok(())
                })?;
                Ok(anns_after(drawing, ids, None))
            }
            "annotation.change" => {
                let name = super::change::text(args, "name").map(str::to_owned);
                let (hidden, locked) = (switch_arg(args, "hidden")?, switch_arg(args, "locked")?);
                let on_sheet = switch_arg(args, "on_sheet")?;
                let line = match args.get("line_style") {
                    None => None,
                    Some(Value::Null) => Some(None),
                    Some(Value::String(s)) => Some(Some(s.trim().to_owned())),
                    Some(_) => {
                        return Err(super::Refusal::from("line_style is a line style's name"));
                    }
                };
                if let Some(Some(l)) = &line
                    && !e.drawing.styles.has(StyleKind::Line, l)
                {
                    return Err(format!(
                        "There is no line style called {l}: {}",
                        listed(
                            e.drawing
                                .styles
                                .entries(StyleKind::Line)
                                .into_iter()
                                .map(|x| x.0)
                        )
                    )
                    .into());
                }
                if name.is_some() && ids.len() > 1 {
                    return Err(super::Refusal::from("name is of one"));
                }
                let (drawing, ()) = self.drawing_step("Annotation Properties", |e| {
                    for a in &ids {
                        if let Some(want) = on_sheet {
                            let x = e.drawing.annotation(*a).ok_or("That is gone")?;
                            let now = matches!(x.placement, Placement::Sheet(_));
                            if now != want {
                                if !x.anchors().is_empty() {
                                    return Err(
                                        "It is on the model, so it stays in its view".into()
                                    );
                                }
                                crate::drawing_state::move_between(e, *a);
                                if let Some((m, _)) = e.messages.pop() {
                                    return Err(m.to_string());
                                }
                            }
                        }
                        let mut wrong = None;
                        e.change("Annotation Properties", |d| {
                            if let Some(n) = &name
                                && let Err(why) = d.rename_item(Node::Ann(*a), n)
                            {
                                wrong = Some(why.to_string());
                            }
                            if let Some(on) = hidden {
                                d.set_hidden(Node::Ann(*a), on);
                            }
                            if let Some(on) = locked {
                                d.set_locked(Node::Ann(*a), on);
                            }
                            if let (Some(l), Some(x)) = (&line, d.annotation_mut(*a)) {
                                x.line = l.clone();
                            }
                        });
                        if let Some(why) = wrong {
                            return Err(why);
                        }
                    }
                    Ok(())
                })?;
                Ok(anns_after(drawing, ids, None))
            }
            "annotation.attach" => {
                let [a] = ids[..] else {
                    return Err(super::Refusal::from(
                        "annotation.attach puts one back on the model",
                    ));
                };
                let x = e
                    .drawing
                    .annotation(a)
                    .ok_or(super::Refusal::from("That is gone"))?;
                let Placement::View(view) = x.placement else {
                    return Err(super::Refusal::from(
                        "It is on the sheet, on nothing of the model",
                    ));
                };
                let lost: Vec<usize> = x
                    .anchors()
                    .iter()
                    .enumerate()
                    .filter(|(_, y)| {
                        e.refs
                            .get(&y.reference)
                            .is_some_and(|r| r.state != RefState::Ok)
                    })
                    .map(|(i, _)| i)
                    .collect();
                let which = match args.get("which").filter(|v| !v.is_null()) {
                    Some(v) => v
                        .as_u64()
                        .filter(|n| *n >= 1 && (*n as usize) <= x.anchors().len())
                        .map(|n| n as usize - 1)
                        .ok_or_else(|| format!("which is 1 to {}: which of what it is on", x.anchors().len()))?,
                    None => *lost.first().ok_or(
                        super::Refusal::from("Nothing of it is lost: it holds what it is on (delete it and make another to measure something else)"),
                    )?,
                };
                if !lost.contains(&which) {
                    return Err(format!(
                        "Its {} holds: only what is lost is put back (annotation.get says what is)",
                        ["first", "second", "third"].get(which).unwrap_or(&"one")
                    )
                    .into());
                }
                let to = picked(
                    e,
                    view,
                    args.get("to").ok_or(super::Refusal::from(
                        "to is what it goes on now: an element of its view",
                    ))?,
                )?;
                // what it is decides what it can go on, as when it was made
                let round = to.kind != cad_drawing::pick::PickKind::Vertex
                    && matches!(to.curve, Some(Curve2::Circle { .. } | Curve2::Arc { .. }));
                let straight = to.kind == cad_drawing::pick::PickKind::Edge
                    && matches!(to.curve, Some(Curve2::Line { .. }));
                let wants = match &x.kind {
                    AnnKind::Dimension(d) => match d.kind {
                        DimKind::Radius | DimKind::Diameter => {
                            (!round).then_some("a circle or an arc")
                        }
                        DimKind::Angle { .. } => (!straight).then_some("a straight edge"),
                        DimKind::Linear { .. } => None,
                    },
                    AnnKind::CentreMark { .. } => (!round).then_some("a circle or an arc"),
                    AnnKind::Intersection { .. } => (!straight).then_some("a straight edge"),
                    _ => None,
                };
                if let Some(w) = wants {
                    return Err(format!("{} goes on {w}", e.row_label(Node::Ann(a))).into());
                }
                let (drawing, ()) = self.drawing_step("Re-attach", |e| {
                    e.reattach_to(to, a, which);
                    Ok(())
                })?;
                Ok(anns_after(drawing, ids, Some("Re-attach")))
            }
            "annotation.delete" => {
                let label = match ids.len() {
                    1 => "Delete",
                    _ => "Delete Items",
                };
                let (_, gone) = self.drawing_step(label, |e| {
                    let gone: Vec<u32> = ids.iter().map(|a| a.0).collect();
                    e.change(label, |d| {
                        for a in &ids {
                            d.remove_annotation(*a);
                        }
                    });
                    Ok(gone)
                })?;
                Ok(Did::Done(json!({ "deleted": gone })))
            }
            _ => Err(format!("{action} is not built yet").into()),
        }
    }
}
