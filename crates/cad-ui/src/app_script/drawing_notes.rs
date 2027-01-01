//! Notes, leaders and marks on a drawing, as a script puts them there.

use super::drawing::{
    choice_arg, listed, number_arg, point_arg, point_of, sheet_arg, switch_arg, view_arg,
};
use super::drawing_annotations::{anns_after, anns_arg};
use super::drawing_elements::{all_picked, picked};
use super::drawing_places::{Space, first_clear, round};
use super::*;
use crate::drawing_edit::DrawingEditor;
use cad_drawing::geom::{self, P2};
use cad_drawing::layout::from_sheet;
use cad_drawing::model::{
    Anchor, AnchorAt, AnnId, AnnKind, Corner, Note, NoteAlign, Placement, Tip, ViewId,
};
use cad_drawing::pick::{ModelPick, PickKind};
use cad_drawing::style::StyleKind;
use cad_protocol::methods::drawing::Curve2;

/// What a note says and how, as given.
#[derive(Default)]
struct NoteArgs {
    text: Option<String>,
    border: Option<bool>,
    align: Option<&'static str>,
    height: Option<Option<f64>>,
    corner: Option<&'static str>,
    style: Option<Option<String>>,
    hide_leaders: Option<bool>,
}

impl NoteArgs {
    fn read(args: &Value) -> Result<NoteArgs, String> {
        Ok(NoteArgs {
            text: match args.get("text") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) => Some(s.replace("\\n", "\n")),
                Some(Value::Number(n)) => Some(n.to_string()),
                Some(_) => return Err("text is what it says; \\n starts a line".into()),
            },
            border: switch_arg(args, "border")?,
            align: choice_arg(args, "align", &["left", "centre", "right"])?,
            height: match args.get("height") {
                None => None,
                Some(Value::Null) => Some(None),
                Some(_) => {
                    match number_arg(args, "height")? {
                        Some(h) if h >= 0.5 => Some(Some(h)),
                        _ => return Err(
                            "height is the text's cap height, 0.5 mm or more; null: its style's"
                                .into(),
                        ),
                    }
                }
            },
            corner: choice_arg(
                args,
                "corner",
                &[
                    "auto",
                    "top_left",
                    "top_right",
                    "bottom_left",
                    "bottom_right",
                ],
            )?,
            style: match args.get("style") {
                None => None,
                Some(Value::Null) => Some(None),
                Some(Value::String(s)) => Some(Some(s.trim().to_owned())),
                Some(_) => return Err("style is a font style's name (style.list)".into()),
            },
            hide_leaders: switch_arg(args, "hide_leaders")?,
        })
    }

    fn apply(&self, e: &mut DrawingEditor, a: AnnId) -> Result<(), super::Refusal> {
        if let Some(Some(s)) = &self.style
            && !e.drawing.styles.has(StyleKind::Font, s)
        {
            return Err(format!(
                "There is no font style called {s}: {}",
                listed(
                    e.drawing
                        .styles
                        .entries(StyleKind::Font)
                        .into_iter()
                        .map(|x| x.0)
                )
            )
            .into());
        }
        if !matches!(
            e.drawing.annotation(a).map(|x| &x.kind),
            Some(AnnKind::Note(_))
        ) {
            return Err(format!("{} is no note", a.0).into());
        }
        e.change("Note Properties", |d| {
            let Some(AnnKind::Note(n)) = d.annotation_mut(a).map(|x| &mut x.kind) else {
                return;
            };
            if let Some(t) = &self.text {
                n.text = t.clone();
            }
            if let Some(on) = self.border {
                n.border = on;
            }
            if let Some(x) = self.align {
                n.align = match x {
                    "centre" => NoteAlign::Center,
                    "right" => NoteAlign::Right,
                    _ => NoteAlign::Left,
                };
            }
            if let Some(h) = self.height {
                n.height = h;
            }
            if let Some(c) = self.corner {
                n.corner = match c {
                    "top_left" => Some(Corner::TopLeft),
                    "top_right" => Some(Corner::TopRight),
                    "bottom_left" => Some(Corner::BottomLeft),
                    "bottom_right" => Some(Corner::BottomRight),
                    _ => None,
                };
                for t in &mut n.leaders {
                    match t {
                        Tip::Model { bend, .. } | Tip::Free { bend, .. } => *bend = None,
                    }
                }
            }
            if let Some(s) = &self.style {
                n.style = s.clone();
            }
            if let Some(on) = self.hide_leaders {
                n.hide_leaders = on;
            }
        });
        Ok(())
    }
}

/// The leaders `to` says: elements of `view` (an arrow that follows it, an
/// assembly's line through its component) or places on the
/// sheet (a dot).
fn tips(
    e: &DrawingEditor,
    view: Option<ViewId>,
    placement: Placement,
    to: Option<&Value>,
) -> Result<Vec<(Tip, P2)>, String> {
    let list: Vec<&Value> = match to.filter(|v| !v.is_null()) {
        None => return Ok(vec![]),
        Some(v @ Value::Array(a)) if a.len() == 2 && a.iter().all(Value::is_number) => vec![v],
        Some(Value::Array(a)) => a.iter().collect(),
        Some(v) => vec![v],
    };
    let d = &e.drawing;
    list.into_iter()
        .map(|v| {
            if let Value::Array(_) = v {
                let p = point_of(v, "to")?;
                return Ok((
                    Tip::Free {
                        at: from_sheet(d, placement, p),
                        bend: None,
                    },
                    p,
                ));
            }
            let view = view.ok_or("A leader to an element is of a view: pass view")?;
            if placement != Placement::View(view) {
                return Err("A note on the sheet points at places, [x, y]: one in a view points at its elements".into());
            }
            let m = picked(e, view, v)?;
            let at = from_sheet(d, placement, m.point);
            Ok((
                Tip::Model {
                    anchor: anchor_of(&m),
                    at,
                    bend: None,
                },
                m.point,
            ))
        })
        .collect()
}

fn anchor_of(m: &ModelPick) -> Anchor {
    Anchor {
        reference: String::new(),
        element: m.element.clone(),
        at: m.at,
        last: Some(m.provisional.clone()),
        component: m.component.clone(),
        hole: None,
    }
}

fn round_one(m: &ModelPick) -> bool {
    matches!(m.curve, Some(Curve2::Circle { .. } | Curve2::Arc { .. }))
        && matches!(m.kind, PickKind::Edge | PickKind::Centre)
}

impl AppState {
    pub(super) fn drawing_notes(
        &mut self,
        action: &str,
        args: &Value,
    ) -> Result<Did, super::Refusal> {
        match action {
            "note.make" => self.note_make(args),
            "note.change" => {
                let given = NoteArgs::read(args)?;
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let ids = anns_arg(e, args, "notes")?;
                let leaders = match args.get("to") {
                    None => None,
                    Some(to) => {
                        let mut all = vec![];
                        for a in &ids {
                            let x = e
                                .drawing
                                .annotation(*a)
                                .ok_or(super::Refusal::from("That is gone"))?;
                            let view = match x.placement {
                                Placement::View(v) => Some(v),
                                Placement::Sheet(_) => None,
                            };
                            all.push(tips(e, view, x.placement, Some(to))?);
                        }
                        Some(all)
                    }
                };
                let (drawing, ()) = self.drawing_step("Note Properties", |e| {
                    for (i, a) in ids.iter().enumerate() {
                        given.apply(e, *a).en()?;
                        if let Some(all) = &leaders {
                            let new: Vec<Tip> = all[i].iter().map(|t| t.0.clone()).collect();
                            e.change("Note Properties", |d| {
                                if let Some(AnnKind::Note(n)) =
                                    d.annotation_mut(*a).map(|x| &mut x.kind)
                                {
                                    n.leaders = new;
                                }
                            });
                            e.queue_refs(*a);
                        }
                    }
                    Ok(())
                })?;
                let made = leaders.is_some().then_some("Note Properties");
                Ok(anns_after(drawing, ids, made))
            }
            "mark.make" => self.mark_make(args),
            _ => Err(format!("{action} is not built yet").into()),
        }
    }

    fn note_make(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let given = NoteArgs::read(args)?;
        let text = given.text.clone().ok_or(super::Refusal::from(
            "text is what it says; \\n starts a line",
        ))?;
        let e = self
            .drawing()
            .ok_or(super::Refusal::from("Open a drawing first"))?;
        let view = match args.get("view").filter(|v| !v.is_null()) {
            Some(_) => Some(view_arg(e, args, "view")?),
            None => None,
        };
        let on_sheet = switch_arg(args, "on_sheet")? == Some(true);
        let sheet = match view {
            Some(v) => {
                e.drawing
                    .view(v)
                    .ok_or(super::Refusal::from("That view no longer exists"))?
                    .sheet
            }
            None => sheet_arg(e, args, "sheet")?,
        };
        let placement = match (view, on_sheet) {
            (Some(v), false) => Placement::View(v),
            _ => Placement::Sheet(sheet),
        };
        let leaders = tips(e, view, placement, args.get("to"))?;
        let at = point_arg(args, "at")?;
        let first = leaders.first().map(|t| t.1);
        if at.is_none() && first.is_none() {
            return Err(super::Refusal::from(
                "at is where its top left corner goes, mm from the sheet's top left",
            ));
        }
        let name = super::change::text(args, "name").map(str::to_owned);
        let tips_only: Vec<Tip> = leaders.into_iter().map(|t| t.0).collect();
        let (drawing, a) = self.drawing_step("Note", |e| {
            let note = |at: P2| Note {
                at,
                text: text.clone(),
                leaders: tips_only.clone(),
                ..Default::default()
            };
            let sheet_at = match (at, first) {
                (Some(p), _) => p,
                (None, Some(tip)) => {
                    let centre = view
                        .and_then(|v| e.layout().views.get(&v))
                        .map(|i| i.bounds.center())
                        .unwrap_or(tip);
                    let space = Space::of(e, sheet);
                    // outside the views first, where a note's text reads clear
                    let boxes: Vec<_> = e
                        .layout()
                        .views
                        .values()
                        .filter(|i| i.sheet == sheet)
                        .map(|i| i.bounds.inflate(3.0))
                        .collect();
                    let (mut places, inside): (Vec<P2>, Vec<P2>) =
                        round(tip, 12.0, 8.0, 6, geom::sub(tip, centre))
                            .into_iter()
                            .partition(|p| !boxes.iter().any(|b| b.contains(*p)));
                    places.extend(inside);
                    first_clear(e, &space, placement, &places, |p| AnnKind::Note(note(p)))
                        .unwrap_or(tip)
                }
                (None, None) => return Err("at is where it goes".into()),
            };
            let mut made = None;
            e.change("Note", |d| {
                let at = from_sheet(d, placement, sheet_at);
                let a = d.add_annotation(placement, AnnKind::Note(note(at)));
                if let (Some(n), Some(x)) = (&name, d.annotation_mut(a)) {
                    x.name = Some(n.clone());
                }
                made = Some(a);
            });
            let a = made.ok_or("No note was made")?;
            given.apply(e, a).en()?;
            e.queue_refs(a);
            Ok(a)
        })?;
        Ok(anns_after(drawing, vec![a], Some("Note")))
    }

    fn mark_make(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let kinds = ["centre_mark", "centreline", "intersection"];
        let kind = choice_arg(args, "kind", &kinds)?.ok_or(super::Refusal::from(
            "kind is centre_mark, centreline or intersection",
        ))?;
        let e = self
            .drawing()
            .ok_or(super::Refusal::from("Open a drawing first"))?;
        let view = view_arg(e, args, "view")?;
        let on = args
            .get("on")
            .filter(|v| !v.is_null())
            .ok_or(super::Refusal::from(
                "on is what it marks: elements of the view (view.elements)",
            ))?;
        let picks = all_picked(e, view, on)?;
        let straight = |m: &ModelPick| {
            m.kind == PickKind::Edge && matches!(m.curve, Some(Curve2::Line { .. }))
        };
        let name_of = |m: &ModelPick| m.element.as_str().to_owned();
        let label = match kind {
            "centre_mark" => {
                if let Some(m) = picks.iter().find(|m| !round_one(m)) {
                    return Err(format!(
                        "{} is no circle or arc: centre marks go on circles and arcs",
                        name_of(m)
                    )
                    .into());
                }
                "Centre Mark"
            }
            "centreline" => {
                if picks.len() != 2 {
                    return Err(super::Refusal::from(
                        "A centreline is between two circles, or two edges",
                    ));
                }
                "Centreline"
            }
            _ => {
                let [a, b] = picks.as_slice() else {
                    return Err(super::Refusal::from(
                        "An intersection is of two straight edges",
                    ));
                };
                if let Some(m) = [a, b].into_iter().find(|m| !straight(m)) {
                    return Err(format!(
                        "{} is not straight: an intersection is of two straight edges",
                        name_of(m)
                    )
                    .into());
                }
                let line = |m: &ModelPick| match m.curve {
                    Some(Curve2::Line { start, end }) => (start, end),
                    _ => ([0.0, 0.0], [0.0, 0.0]),
                };
                let ((a1, a2), (b1, b2)) = (line(a), line(b));
                if geom::line_intersection(a1, a2, b1, b2).is_none() {
                    return Err(super::Refusal::from(
                        "Those edges are parallel, so they never meet",
                    ));
                }
                "Intersection Point"
            }
        };
        let (drawing, made) = self.drawing_step(label, |e| {
            let mut made = vec![];
            e.change(label, |d| match kind {
                "centre_mark" => {
                    for m in &picks {
                        let mut anchor = anchor_of(m);
                        anchor.at = AnchorAt::Whole;
                        made.push(
                            d.add_annotation(Placement::View(view), AnnKind::CentreMark { anchor }),
                        );
                    }
                }
                "centreline" => {
                    let centre = |m: &ModelPick| {
                        let mut a = anchor_of(m);
                        if round_one(m) {
                            a.at = AnchorAt::Centre;
                        }
                        a
                    };
                    let (a, b) = (centre(&picks[0]), centre(&picks[1]));
                    made.push(
                        d.add_annotation(Placement::View(view), AnnKind::Centreline { a, b }),
                    );
                }
                _ => {
                    let (a, b) = (anchor_of(&picks[0]), anchor_of(&picks[1]));
                    made.push(
                        d.add_annotation(Placement::View(view), AnnKind::Intersection { a, b }),
                    );
                }
            });
            for a in &made {
                e.queue_refs(*a);
            }
            Ok(made)
        })?;
        Ok(anns_after(drawing, made, Some(label)))
    }
}
