//! Bills of materials, balloons and bend tables on a drawing, as a script
//! puts them there and reads them.

use super::drawing::{choice_arg, listed, point_arg, sheet_arg, view_arg};
use super::drawing_annotations::{anns_after, anns_arg};
use super::drawing_elements::{component_missing, shown};
use super::drawing_places::{Space, clear_at, round};
use super::*;
use crate::drawing_edit::{DrawingEditor, Field, Sel, apply_field};
use cad_drawing::geom::{self, P2};
use cad_drawing::model::{AnnId, AnnKind, Balloon, Bom, ModelId, Placement, ViewId, ViewKind};

/// How far in from the sheet's top right corner a new BOM hangs, as the
/// app hangs one (mm).
const BOM_INSET: f64 = 10.0;

/// The assembly a BOM lists: the one named, else the drawing's only one.
fn assembly_of(s: &AppState, e: &DrawingEditor, args: &Value) -> Result<ModelId, String> {
    let assemblies: Vec<&cad_drawing::model::ModelLink> =
        e.drawing.models.iter().filter(|m| m.assembly).collect();
    if args.get("of").is_some_and(|v| !v.is_null()) {
        let m = s.model_said(e, args, "of")?;
        return match e.drawing.model(m) {
            Some(l) if l.assembly => Ok(m),
            Some(l) => Err(format!(
                "{} is a part: a bill of materials lists an assembly",
                l.label
            )),
            None => Err("That model no longer exists".into()),
        };
    }
    match assemblies.as_slice() {
        [one] => Ok(one.id),
        [] => Err("A bill of materials lists an assembly: this drawing shows parts only (model.add adds one)".into()),
        many => Err(format!(
            "It shows several assemblies: say which by of: {}",
            listed(many.iter().map(|m| m.label.clone()))
        )),
    }
}

/// A table's rows, as `table.get` says them.
pub(super) fn table(e: &DrawingEditor, args: &Value) -> Result<Value, String> {
    let ids = anns_arg(e, args, "table")?;
    let [a] = ids[..] else {
        return Err("table is one table's id".into());
    };
    let d = &e.drawing;
    let x = d.annotation(a).ok_or("That is gone")?;
    let mut o = super::drawing_read::annotation(e, x);
    match &x.kind {
        AnnKind::Bom(b) => {
            let link = d.model(b.model).ok_or("Its assembly is gone")?;
            o["of"] = json!(link.label);
            o["columns"] = json!(cad_drawing::bom::headings(&b.columns));
            o["rows_per_column"] = json!(b.rows_per_column);
            let items = cad_drawing::bom::items(&link.components);
            o["rows"] = cad_drawing::bom::rows(&link.components, &b.cells, &b.expanded)
                .iter()
                .map(|r| {
                    let of = || {
                        link.components
                            .iter()
                            .zip(&items)
                            .filter(|(_, i)| **i == r.part)
                            .map(|(c, _)| c)
                    };
                    let comps: Vec<&str> = of().map(|c| c.display.as_str()).collect();
                    let part = of().next().map(|c| c.label.as_str());
                    json!({
                        "item": r.item,
                        "part_number": r.part_number,
                        "description": r.description,
                        "qty": r.qty,
                        "material": r.material,
                        "mass": r.mass,
                        "part": part,
                        "components": comps,
                    })
                })
                .collect();
            if link.components.is_empty() {
                o["wrong"] = json!(format!(
                    "{} is not open: its rows are as it last was",
                    link.label
                ));
            }
        }
        AnnKind::BendTable(t) => {
            o["view"] = json!(d.view(t.view).map(|v| v.name.as_str()));
            o["columns"] = json!(cad_drawing::bends::COLUMNS);
            let bends = e.lines(t.view).map(|p| p.bends.clone()).unwrap_or_default();
            o["rows"] = cad_drawing::bends::rows(&bends)
                .into_iter()
                .map(|r| json!(r))
                .collect();
        }
        AnnKind::RevisionTable(t) => {
            o["columns"] = json!(cad_drawing::revisions::COLUMNS);
            o["rows"] = cad_drawing::revisions::rows(&d.revisions, t)
                .into_iter()
                .map(|r| json!(r.cells))
                .collect();
        }
        _ => {
            return Err(format!(
                "{} is no table: a bill of materials, a bend table or a revision table is",
                a.0
            ));
        }
    }
    Ok(o)
}

/// The columns a script asks a BOM for besides its four, if it says.
fn columns_arg(
    args: &Value,
) -> Result<Option<std::collections::BTreeSet<cad_drawing::model::BomColumn>>, super::Refusal> {
    match args.get("columns") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => serde_json::from_value(v.clone()).map(Some).map_err(|_| {
            super::Refusal::from("columns is a list of material and mass, [] for neither")
        }),
    }
}

/// A component a script names in an assembly's view: its display name
/// (`Pin<1>`) or its engine's.
fn component_named(e: &DrawingEditor, view: ViewId, said: &str) -> Result<ObjectName, String> {
    let d = &e.drawing;
    d.view(view)
        .and_then(|v| d.model(v.model))
        .filter(|m| m.assembly)
        .and_then(|m| {
            m.components
                .iter()
                .find(|c| c.display == said || c.name.as_str() == said)
        })
        .map(|c| c.name.clone())
        .ok_or_else(|| component_missing(e, view, said))
}

impl AppState {
    pub(super) fn drawing_tables(
        &mut self,
        action: &str,
        args: &Value,
    ) -> Result<Did, super::Refusal> {
        match action {
            "table.make" => self.table_make(args),
            "table.change" => {
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let ids = anns_arg(e, args, "table")?;
                let [a] = ids[..] else {
                    return Err(super::Refusal::from("table is one table's id"));
                };
                let Some(AnnKind::Bom(b)) = e.drawing.annotation(a).map(|x| &x.kind) else {
                    return Err(super::Refusal::from(
                        "Only a bill of materials has cells to fill in: a bend table says what the flat's bends are",
                    ));
                };
                let link = e
                    .drawing
                    .model(b.model)
                    .ok_or(super::Refusal::from("Its assembly is gone"))?;
                let rows = cad_drawing::bom::rows(&link.components, &b.cells, &b.expanded);
                let columns = columns_arg(args)?;
                // null: every row under the last
                let per_column = args.get("rows_per_column").map(|v| match v {
                    Value::Null => Ok(None),
                    v => v
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .filter(|n| *n > 0)
                        .map(Some)
                        .ok_or(super::Refusal::from(
                            "rows_per_column is a number from 1, or null",
                        )),
                });
                let per_column = per_column.transpose()?;
                let items = cad_drawing::bom::items(&link.components);
                let none = serde_json::Map::new();
                let given = match args.get("rows").and_then(Value::as_object) {
                    Some(rows) => rows,
                    None if (columns.is_some() || per_column.is_some())
                        && args.get("rows").is_none_or(Value::is_null) =>
                    {
                        &none
                    }
                    None => {
                        return Err(super::Refusal::from(
                            "rows is {\"<item or part>\": {\"part_number\": …, \"description\": …}}",
                        ));
                    }
                };
                let mut set: Vec<(Field, String)> = vec![];
                for (k, v) in given {
                    let row = rows
                        .iter()
                        .find(|r| {
                            k.parse::<u32>().is_ok_and(|n| n == r.item)
                                || link.components.iter().zip(&items).any(|(c, i)| {
                                    *i == r.part && (c.label == *k || c.display == *k)
                                })
                        })
                        .ok_or_else(|| {
                            format!(
                                "No row is {k}: rows are named by their item number or part ({})",
                                listed(
                                    rows.iter().map(|r| format!("{} {}", r.item, r.part_number))
                                )
                            )
                        })?;
                    let o = v.as_object().ok_or(super::Refusal::from(
                        "each row is {\"part_number\": …, \"description\": …}",
                    ))?;
                    for (col, value) in o {
                        let n = match col.as_str() {
                            "part_number" => 1,
                            "description" => 2,
                            other => {
                                return Err(format!(
                                    "A row's cells are part_number and description, not {other}: the item number and quantity come from the assembly"
                                ).into());
                            }
                        };
                        let text = match value {
                            Value::Null => String::new(),
                            Value::String(s) => s.clone(),
                            Value::Number(n) => n.to_string(),
                            _ => return Err(format!("{col} is a text").into()),
                        };
                        set.push((Field::BomCell(a, row.part.clone(), n), text));
                    }
                }
                let (drawing, ()) = self.drawing_step("Edit Bill of Materials", |e| {
                    let mut wrong = None;
                    e.change("Edit Bill of Materials", |d| {
                        if let Some(c) = &columns
                            && let Some(AnnKind::Bom(b)) = d.annotation_mut(a).map(|x| &mut x.kind)
                        {
                            b.columns.clone_from(c);
                        }
                        if let Some(n) = per_column
                            && let Some(AnnKind::Bom(b)) = d.annotation_mut(a).map(|x| &mut x.kind)
                        {
                            b.rows_per_column = n;
                        }
                        for (f, t) in &set {
                            if wrong.is_none() {
                                wrong = apply_field(d, f, t);
                            }
                        }
                    });
                    wrong.map_or(Ok(()), |w| Err(w.english()))
                })?;
                Ok(table_after(drawing, a))
            }
            "balloon.make" => self.balloon_make(args),
            _ => Err(format!("{action} is not built yet").into()),
        }
    }

    fn table_make(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let kind = choice_arg(args, "kind", &["bom", "bend"])?
            .ok_or(super::Refusal::from("kind is bom or bend"))?;
        let e = self
            .drawing()
            .ok_or(super::Refusal::from("Open a drawing first"))?;
        let at = point_arg(args, "at")?;
        match kind {
            "bom" => {
                let model = assembly_of(self, e, args)?;
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let sheet = sheet_arg(e, args, "sheet")?;
                let size = e
                    .drawing
                    .sheet(sheet)
                    .map(|s| s.size())
                    .ok_or(super::Refusal::from("That sheet no longer exists"))?;
                let (drawing, a) = self.drawing_step("Bill of Materials", |e| {
                    let mut made = None;
                    e.change("Bill of Materials", |d| {
                        made = Some(d.add_annotation(
                            Placement::Sheet(sheet),
                            AnnKind::Bom(Bom {
                                model,
                                at: [size[0] - BOM_INSET, BOM_INSET],
                                stands: false,
                                cells: Default::default(),
                                expanded: Default::default(),
                                columns: Default::default(),
                                rows_per_column: None,
                            }),
                        ));
                    });
                    let a = made.ok_or("No table was made")?;
                    place_table(e, a, at);
                    Ok(a)
                })?;
                Ok(table_after(drawing, a))
            }
            _ => {
                let view = view_arg(e, args, "view").map_err(|_| {
                    let flats: Vec<String> = e
                        .drawing
                        .views
                        .iter()
                        .filter(|v| matches!(v.kind, ViewKind::Flat { .. }))
                        .map(|v| v.name.clone())
                        .collect();
                    match flats.is_empty() {
                        true => "A bend table lists a flat pattern view's bends: view.make kind=flat first".to_owned(),
                        false => format!("view is the flat pattern view whose bends it lists: {}", listed(flats)),
                    }
                })?;
                if !matches!(
                    e.drawing.view(view).map(|v| &v.kind),
                    Some(ViewKind::Flat { .. })
                ) {
                    return Err(super::Refusal::from(
                        "A bend table lists a flat pattern view's bends",
                    ));
                }
                let (drawing, a) = self.drawing_step("Bend Table", |e| {
                    e.selection = vec![Sel::View(view)];
                    e.add_bend_table().en()?;
                    let a = e
                        .drawing
                        .annotations
                        .iter()
                        .rev()
                        .find(|x| matches!(&x.kind, AnnKind::BendTable(t) if t.view == view))
                        .map(|x| x.id)
                        .ok_or("No table was made")?;
                    place_table(e, a, at);
                    Ok(a)
                })?;
                Ok(table_after(drawing, a))
            }
        }
    }

    fn balloon_make(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let e = self
            .drawing()
            .ok_or(super::Refusal::from("Open a drawing first"))?;
        let view = view_arg(e, args, "view")?;
        let v = e
            .drawing
            .view(view)
            .ok_or(super::Refusal::from("That view no longer exists"))?;
        if !e.drawing.model(v.model).is_some_and(|m| m.assembly) {
            return Err(format!(
                "Balloons number an assembly's parts: {} is of a part",
                v.name
            )
            .into());
        }
        let said: Vec<String> = match args.get("on").filter(|v| !v.is_null()) {
            Some(Value::Array(list)) => list
                .iter()
                .map(|v| {
                    v.as_str().map(str::to_owned).ok_or(super::Refusal::from(
                        "on names components, or their elements",
                    ))
                })
                .collect::<Result<_, _>>()?,
            Some(Value::String(s)) => vec![s.clone()],
            _ => {
                return Err(super::Refusal::from(
                    "on is the component, or several (Pin<1>), or an element of one (Pin<1>:Edge3)",
                ));
            }
        };
        let at = point_arg(args, "at")?;
        if at.is_some() && said.len() > 1 {
            return Err(super::Refusal::from(
                "at is where one balloon goes: several are put round the view",
            ));
        }
        let all = shown(e, view, false)?;
        let info = e
            .layout()
            .views
            .get(&view)
            .cloned()
            .ok_or(super::Refusal::from("That view is not ready yet"))?;
        let x = info.xform;
        // each: its component, and the edges its leader may go to (the
        // element named, or any it shows)
        let mut picks: Vec<(ObjectName, Vec<&super::drawing_elements::Shown>)> = vec![];
        for s in &said {
            let (comp, element) = match s.split_once(':') {
                Some((c, el)) => (c, Some(el)),
                None => (s.as_str(), None),
            };
            let name = component_named(e, view, comp)?;
            let mine: Vec<&super::drawing_elements::Shown> = all
                .iter()
                .filter(|x| x.component_is(&name) && x.is_edge())
                .filter(|x| element.is_none_or(|el| x.element_is(el)))
                .collect();
            if mine.is_empty() {
                return Err(match element {
                    Some(_) => format!(
                        "{} shows no {s}: view.elements component={comp} lists what it shows of it",
                        v.name
                    )
                    .into(),
                    None => component_missing(e, view, comp).into(),
                });
            }
            picks.push((name, mine));
        }
        let plan: Vec<(ObjectName, Option<P2>, Vec<super::drawing_elements::Shown>)> = picks
            .into_iter()
            .map(|(c, edges)| (c, at, edges.into_iter().map(|s| s.clone()).collect()))
            .collect();
        let (drawing, made) = self.drawing_step("Balloon", |e| {
            let mut made = vec![];
            for (comp, at, edges) in &plan {
                let edges: Vec<&super::drawing_elements::Shown> = edges.iter().collect();
                let near = |p: P2| {
                    let q = x.to_view(p);
                    edges
                        .iter()
                        .filter_map(|s| {
                            let c = s.curve.as_ref()?;
                            let pts = geom::flatten(c, 0.05);
                            let n = pts
                                .windows(2)
                                .map(|w| geom::closest_on_segment(q, w[0], w[1]).0)
                                .min_by(|a, b| geom::dist(*a, q).total_cmp(&geom::dist(*b, q)))
                                .or(pts.first().copied())?;
                            Some((geom::dist(n, q), s.element(), n))
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, el, tip)| (el, tip))
                };
                let balloon = |p: P2| -> Option<Balloon> {
                    let (element, tip) = near(p)?;
                    Some(info.balloon(comp.clone(), Some(element), tip, p))
                };
                let chosen = match at {
                    Some(p) => balloon(*p),
                    None => {
                        let space = Space::of(e, info.sheet);
                        let middle = edges
                            .iter()
                            .map(|s| x.to_sheet(s.halfway()))
                            .fold(geom::Bounds::EMPTY, |b, p| {
                                let mut b = b;
                                b.add(p);
                                b
                            })
                            .center();
                        let vb = info.bounds.inflate(3.0);
                        let (mut places, inside): (Vec<P2>, Vec<P2>) = round(
                            middle,
                            12.0,
                            8.0,
                            10,
                            geom::sub(middle, info.bounds.center()),
                        )
                        .into_iter()
                        .partition(|p| !vb.contains(*p));
                        places.extend(inside);
                        places
                            .iter()
                            .filter_map(|p| balloon(*p))
                            .find(|b| {
                                let tip = x.to_sheet(b.tip);
                                clear_at(
                                    e,
                                    &space,
                                    Placement::View(view),
                                    AnnKind::Balloon(b.clone()),
                                    Some(tip),
                                )
                            })
                            .or_else(|| places.first().and_then(|p| balloon(*p)))
                    }
                };
                let b = chosen.ok_or("Its edges could not be pointed at")?;
                let mut id = None;
                e.change("Balloon", |d| {
                    id = Some(d.add_annotation(Placement::View(view), AnnKind::Balloon(b)));
                });
                made.extend(id);
            }
            Ok(made)
        })?;
        Ok(anns_after(drawing, made, None))
    }
}

/// A new table where `at` (its top left corner) says.
fn place_table(e: &mut DrawingEditor, a: AnnId, at: Option<P2>) {
    let Some(at) = at else { return };
    let Some(now) = e.layout().annotations.get(&a).map(|i| i.bounds.min) else {
        return;
    };
    e.move_annotation(a, geom::sub(at, now));
    e.settle_boms(&[a]);
    e.relayout();
}

fn table_after(drawing: crate::drawing_edit::DrawingId, a: AnnId) -> Did {
    Did::Then(Box::new(move |s, _| {
        let e = super::drawing::drawing_of(s, drawing)
            .ok_or(("The drawing was closed".to_owned(), None))?;
        table(e, &json!({ "table": a.0 })).map_err(|why| (why, None))
    }))
}
