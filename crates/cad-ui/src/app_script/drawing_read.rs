//! A drawing as a script reads it: what is on it, by name and id, where it
//! is on its sheet (mm from the top left corner, down) and what is wrong
//! with it.

use super::drawing::{model_name, sheet_arg, standard_word, view_arg};
use super::*;
use crate::drawing_edit::DrawingEditor;
use cad_drawing::display::Item;
use cad_drawing::geom::Bounds;
use cad_drawing::model::{
    AnnKind, Annotation, HiddenLines, Placement, Sheet, TangentEdges, View, ViewKind, ViewScale,
};
use cad_drawing::standard::{Orientation, Paper, Projection};

/// To a thousandth: what a sheet's places are read at.
pub(super) fn near(x: f64) -> f64 {
    let y = (x * 1e3).round() / 1e3;
    if y == 0.0 { 0.0 } else { y }
}

pub(super) fn place(p: [f64; 2]) -> Value {
    json!([near(p[0]), near(p[1])])
}

pub(super) fn boxed(b: &Bounds) -> Value {
    match b.is_empty() {
        true => Value::Null,
        false => json!([place(b.min), place(b.max)]),
    }
}

/// A drawing, whole: what there is, by name.
pub(super) fn tree(s: &AppState, e: &DrawingEditor) -> Value {
    let d = &e.drawing;
    let set = &d.settings;
    let mut out = json!({
        "doc": crate::pdm_docs::drawing_doc(e.id).0,
        "name": e.label(),
        "kind": "drawing",
        "path": e.path,
        "standard": standard_word(set.standard),
        "projection": projection_word(set.projection),
        "units": set.units.suffix(),
        "decimals": set.precision,
        "angle_decimals": set.angle_precision,
        "models": models(s, e),
        "sheets": d.sheets.iter().map(|sh| {
            let mut row = sheet_row(e, sh);
            row["views"] = d.views_on(sh.id).map(|v| view_row(e, v)).collect();
            let anns = d.annotations.iter().filter(|a| d.annotation_sheet(a) == Some(sh.id));
            let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
            for a in anns {
                *counts.entry(kind_word(a)).or_default() += 1;
            }
            if !counts.is_empty() {
                row["annotations"] = json!(counts);
            }
            row
        }).collect::<Vec<_>>(),
    });
    if !d.variables.is_empty() {
        out["variables"] = variables(e);
    }
    let wrong = wrong(e);
    if !wrong.is_empty() {
        out["wrong"] = json!(wrong);
    }
    out["undo"] = json!(
        e.undo
            .iter()
            .rev()
            .take(20)
            .map(|u| &u.0)
            .collect::<Vec<_>>()
    );
    out
}

pub(super) fn variables(e: &DrawingEditor) -> Value {
    Value::Object(
        e.drawing
            .variables
            .iter()
            .map(|v| (v.name.clone(), json!(v.value)))
            .collect(),
    )
}

pub(super) fn projection_word(p: Projection) -> &'static str {
    match p {
        Projection::First => "first",
        Projection::Third => "third",
    }
}

/// What the drawing draws.
pub(super) fn models(s: &AppState, e: &DrawingEditor) -> Value {
    Value::Array(
        e.drawing
            .models
            .iter()
            .map(|m| {
                let mut o = json!({
                    "model": model_name(s, e, m),
                    "id": m.id.0,
                    "kind": if m.assembly { "assembly" } else { "part" },
                });
                let at = e.models.get(&m.id);
                match at.filter(|a| !a.missing).and_then(|a| s.doc(a.doc)) {
                    Some(d) => o["doc"] = json!(d.id.0),
                    None => {
                        o["open"] = json!(false);
                        o["path"] = json!(m.path);
                    }
                }
                if let Some(c) = m
                    .configuration_used()
                    .filter(|_| m.configurations.len() > 1)
                {
                    o["configuration"] = json!(c.name);
                }
                if !m.properties.is_empty() {
                    o["properties"] = json!(m.properties);
                }
                let n = e.drawing.views.iter().filter(|v| v.model == m.id).count();
                o["views"] = json!(n);
                o
            })
            .collect(),
    )
}

pub(super) fn sheet_row(e: &DrawingEditor, s: &Sheet) -> Value {
    let mut o = json!({
        "sheet": s.name,
        "id": s.id.0,
        "paper": paper_word(s),
        "size": place(s.size()),
        "scale": s.scale.to_string(),
        "template": e.drawing.template_title(s.id),
    });
    if s.hidden {
        o["hidden"] = json!(true);
    }
    if s.locked {
        o["locked"] = json!(true);
    }
    o
}

pub(super) fn paper_word(s: &Sheet) -> String {
    let name = match s.paper {
        Paper::Custom => "custom".to_owned(),
        p => p.short().to_owned(),
    };
    match s.orientation {
        Orientation::Landscape => name,
        Orientation::Portrait => format!("{name} portrait"),
    }
}

/// `sheet.get`.
pub(super) fn sheet(e: &DrawingEditor, args: &Value) -> Result<Value, String> {
    let id = sheet_arg(e, args, "sheet")?;
    sheet_whole(e, id).ok_or_else(|| "That sheet no longer exists".into())
}

pub(super) fn sheet_whole(e: &DrawingEditor, id: cad_drawing::model::SheetId) -> Option<Value> {
    let d = &e.drawing;
    let s = d.sheet(id)?;
    let mut o = sheet_row(e, s);
    let format = d.sheet_format(id);
    let room = match &format {
        Some(f) => f.room(),
        None => Bounds::new([0.0, 0.0], s.size()),
    };
    o["room"] = boxed(&room);
    if let Some(f) = &format {
        if !f.title_block.is_empty() {
            o["title_block"] = boxed(&f.title_block);
        }
        o["fields"] = f.fields.iter().map(|x| field(e, id, x)).collect();
    }
    o["views"] = d.views_on(id).map(|v| view_row(e, v)).collect();
    o["annotations"] = d
        .annotations
        .iter()
        .filter(|a| d.annotation_sheet(a) == Some(id))
        .map(|a| annotation(e, a))
        .collect();
    if s.sketch.as_ref().is_some_and(|k| !k.is_empty()) {
        o["drawn_on"] = json!(true);
    }
    Some(o)
}

/// A cell of a title block: what it is called, what it is set to (or falls
/// back to) and what it shows.
fn field(
    e: &DrawingEditor,
    sheet: cad_drawing::model::SheetId,
    f: &cad_drawing::format::Field,
) -> Value {
    let set = e
        .drawing
        .sheet(sheet)
        .and_then(|s| s.fields.get(&f.name))
        .cloned();
    // what is drawn in its cell, its label left out
    let shows: Vec<&str> = e
        .layout()
        .sheet(sheet)
        .into_iter()
        .flat_map(|s| &s.items)
        .filter_map(|i| match i {
            Item::Text(t) => Some(t),
            _ => None,
        })
        .filter(|t| t.text != f.label && f.cell.inflate(0.1).contains(t.origin))
        .map(|t| t.text.as_str())
        .collect();
    let mut o = json!({ "field": f.name });
    if !f.label.is_empty() {
        o["label"] = json!(f.label);
    }
    match set {
        Some(v) => o["value"] = json!(v),
        None => o["default"] = json!(f.default),
    }
    o["shows"] = json!(shows.join(" "));
    o
}

pub(super) fn view_row(e: &DrawingEditor, v: &View) -> Value {
    let d = &e.drawing;
    let mut o = json!({
        "view": v.name,
        "id": v.id.0,
        "kind": view_kind(e, v),
        "scale": d.view_scale(v.id).to_string(),
    });
    if d.models.len() > 1
        && let Some(m) = d.model(v.model)
    {
        o["of"] = json!(m.label);
    }
    if let Some(i) = e.layout().views.get(&v.id) {
        o["at"] = place(i.bounds.center());
        o["box"] = boxed(&i.bounds);
    }
    if let Some(why) = view_wrong(e, v) {
        o["wrong"] = json!(why);
    } else if let (Some(i), Some(s)) = (e.layout().views.get(&v.id), d.sheet(v.sheet)) {
        let size = s.size();
        let b = i.bounds;
        if b.min[0] < -0.01
            || b.min[1] < -0.01
            || b.max[0] > size[0] + 0.01
            || b.max[1] > size[1] + 0.01
        {
            o["wrong"] = json!("It goes off its sheet: view.move it, or give it a smaller scale");
        }
    }
    if v.hidden {
        o["hidden"] = json!(true);
    }
    if v.locked {
        o["locked"] = json!(true);
    }
    o
}

/// What kind of view it is: the side it looks from, or what it is made of.
pub(super) fn view_kind(e: &DrawingEditor, v: &View) -> String {
    match &v.kind {
        ViewKind::Model { .. } => {
            let f = e.drawing.view_frame(v.id);
            // the Terminal answers in English, whatever language shows
            let name = cad_words::in_english(|| DrawingEditor::direction_name(&f));
            match name.strip_suffix(" View") {
                Some("Projected") | None => "custom".into(),
                Some(n) => n.to_lowercase(),
            }
        }
        ViewKind::Projected { .. } => "projected".into(),
        ViewKind::Section { .. } => "section".into(),
        ViewKind::Detail { .. } => "detail".into(),
        ViewKind::Flat { .. } => "flat".into(),
    }
}

/// Why a view does not draw what its model is now.
pub(super) fn view_wrong(e: &DrawingEditor, v: &View) -> Option<String> {
    if e.models.get(&v.model).is_none_or(|m| m.missing) {
        let of = e.drawing.model(v.model).map(|m| m.label.clone());
        return Some(format!(
            "{} is not open: doc.open it, or model.locate says where it is",
            of.unwrap_or_default()
        ));
    }
    if let Some(why) = e.view_failure(v.id) {
        return Some(format!("It could not be drawn: {why}"));
    }
    if e.projecting(v.id) || e.stale_views().contains(&v.id) {
        return Some("It is still being drawn".into());
    }
    let nothing = matches!(v.kind, ViewKind::Section { .. })
        && e.lines(v.id).is_some_and(|p| p.regions.is_empty());
    nothing.then(|| "Its line cuts nothing of the model: view.change cut=… moves it".into())
}

/// `view.get`.
pub(super) fn view(e: &DrawingEditor, args: &Value) -> Result<Value, String> {
    let id = view_arg(e, args, "view")?;
    view_whole(e, id).ok_or_else(|| "That view no longer exists".into())
}

pub(super) fn view_whole(e: &DrawingEditor, id: cad_drawing::model::ViewId) -> Option<Value> {
    let d = &e.drawing;
    let v = d.view(id)?;
    let mut o = view_row(e, v);
    o["of"] = json!(d.model(v.model).map(|m| m.label.as_str()));
    o["sheet"] = json!(d.sheet(v.sheet).map(|s| s.name.as_str()));
    if v.scale != ViewScale::Sheet {
        o["scale_from"] = match v.scale {
            ViewScale::Sheet => json!("sheet"),
            ViewScale::Parent => json!("parent"),
            ViewScale::Custom(_) => json!("own"),
        };
    }
    let f = d.view_frame(id);
    let way = |v: [f64; 3]| json!(v.map(near));
    o["x"] = way(f.right);
    o["y"] = way(f.up());
    o["toward"] = way(f.toward_viewer);
    if let Some(i) = e.layout().views.get(&id) {
        o["origin"] = place(i.xform.to_sheet([0.0, 0.0]));
    }
    if let Some(m) = d.model(v.model)
        && m.configurations.len() > 1
        && let Some(c) = m.configuration_used()
    {
        o["configuration"] = json!(c.name);
    }
    o["hidden_lines"] = json!(match v.hidden_lines {
        HiddenLines::Visible => "visible",
        HiddenLines::Wireframe => "wireframe",
        HiddenLines::Removed => "removed",
    });
    o["tangent"] = json!(match v.tangent {
        TangentEdges::Visible => "visible",
        TangentEdges::Font => "thin",
        TangentEdges::Removed => "removed",
    });
    o["label"] = json!(v.show_label);
    if v.turn != 0.0 {
        o["turn"] = json!(v.turn);
    }
    if let Some(p) = v.kind.parent().and_then(|p| d.view(p)) {
        o["parent"] = json!(p.name);
        if matches!(
            v.kind,
            ViewKind::Projected { .. } | ViewKind::Section { .. }
        ) {
            o["aligned"] = json!(v.aligned);
        }
    }
    if !v.letter.is_empty() {
        o["letter"] = json!(v.letter);
    }
    match &v.kind {
        ViewKind::Section { a, b, .. } => {
            o["cut"] = json!([place(*a), place(*b)]);
            if let Ok(Some(back)) = super::drawing_views::looks_back(e, id) {
                o["flip"] = json!(back);
            }
        }
        ViewKind::Detail { center, radius, .. } => {
            o["centre"] = place(*center);
            o["radius"] = json!(near(*radius));
        }
        _ => {}
    }
    let children: Vec<&str> = d
        .children_of(id)
        .into_iter()
        .filter_map(|c| d.view(c))
        .map(|c| c.name.as_str())
        .collect();
    if !children.is_empty() {
        o["children"] = json!(children);
    }
    let called = |c: &ObjectName| {
        d.model(v.model)
            .and_then(|m| m.components.iter().find(|x| &x.name == c))
            .map_or_else(|| c.as_str().to_owned(), |x| x.display.clone())
    };
    for (key, list) in [("hides", &v.hidden_parts), ("leaves_whole", &v.uncut_parts)] {
        if !list.is_empty() {
            o[key] = json!(list.iter().map(called).collect::<Vec<_>>());
        }
    }
    if v.ghosts {
        o["ghosts"] = json!(true);
    }
    if !v.part_hatches.is_empty() {
        o["hatches"] = v
            .part_hatches
            .iter()
            .map(|(c, h)| (called(&ObjectName(c.clone())), json!(h)))
            .collect::<serde_json::Map<_, _>>()
            .into();
    }
    if let Some(h) = &v.hatch {
        o["hatch"] = json!(h);
    }
    if let Some(l) = &v.line {
        o["line_style"] = json!(l);
    }
    if !v.edge_lines.is_empty() {
        o["edge_styles"] = json!(v.edge_lines);
    }
    if v.sketch.as_ref().is_some_and(|k| !k.is_empty()) {
        o["drawn_on"] = json!(true);
    }
    o["annotations"] = d
        .annotations
        .iter()
        .filter(|a| a.placement == Placement::View(id))
        .map(|a| annotation(e, a))
        .collect();
    Some(o)
}

/// What a dimension measures, in words.
pub(super) fn dim_word(k: cad_drawing::model::DimKind) -> &'static str {
    use cad_drawing::model::DimKind;
    match k {
        DimKind::Linear { .. } => "a length",
        DimKind::Radius => "a radius",
        DimKind::Diameter => "a diameter",
        DimKind::Angle { .. } => "an angle",
    }
}

/// What an annotation is, in a word.
pub(super) fn kind_word(a: &Annotation) -> &'static str {
    use cad_drawing::model::DimKind;
    match &a.kind {
        AnnKind::Dimension(d) => match d.kind {
            DimKind::Linear { .. } => "linear",
            DimKind::Radius => "radius",
            DimKind::Diameter => "diameter",
            DimKind::Angle { .. } => "angle",
        },
        AnnKind::Note(_) => "note",
        AnnKind::CentreMark { .. } => "centre_mark",
        AnnKind::Centreline { .. } => "centreline",
        AnnKind::Intersection { .. } => "intersection",
        AnnKind::Bom(_) => "bom",
        AnnKind::Balloon(_) => "balloon",
        AnnKind::BendTable(_) => "bend_table",
        AnnKind::RevisionTable(_) => "revision_table",
        AnnKind::RevisionCloud(_) => "revision_cloud",
        AnnKind::RevisionMark(_) => "revision_mark",
        AnnKind::Symbol(s) => match s.what {
            cad_drawing::symbols::What::Tolerance(_) => "geometric_tolerance",
            cad_drawing::symbols::What::Datum { .. } => "datum",
            cad_drawing::symbols::What::Weld(_) => "weld",
            cad_drawing::symbols::What::Finish(_) => "surface_finish",
        },
    }
}

/// An annotation, as a list says it.
pub(super) fn annotation(e: &DrawingEditor, a: &Annotation) -> Value {
    let d = &e.drawing;
    let mut o = json!({ "id": a.id.0, "kind": kind_word(a) });
    if let Some(n) = &a.name {
        o["name"] = json!(n);
    }
    let on = match a.placement {
        Placement::View(v) => d.view(v).map(|v| ("view", v.name.clone())),
        Placement::Sheet(s) => d.sheet(s).map(|s| ("sheet", s.name.clone())),
    };
    if let Some((k, n)) = on {
        o[k] = json!(n);
    }
    let Some(i) = e.layout().annotations.get(&a.id) else {
        return o;
    };
    if let Some(t) = i.text.as_ref().filter(|t| !t.is_empty()) {
        o["text"] = json!(t);
    } else if let AnnKind::Note(n) = &a.kind {
        o["text"] = json!(n.text);
    }
    if let Some(v) = i.value {
        o["value"] = json!(near(v));
    }
    // a dimension's or balloon's middle; a note's or table's top left
    // corner, as each is placed
    o["at"] = match (&a.kind, i.text_box) {
        (AnnKind::Dimension(_) | AnnKind::Balloon(_), Some(b)) => place(b.center()),
        (AnnKind::Note(_), Some(b)) => place(b.min),
        (AnnKind::Bom(_) | AnnKind::BendTable(_) | AnnKind::RevisionTable(_), _) => {
            place(i.bounds.min)
        }
        _ => place(i.bounds.center()),
    };
    o["box"] = boxed(&i.bounds);
    if i.lost {
        o["lost"] = json!(true);
    }
    if a.hidden {
        o["hidden"] = json!(true);
    }
    if a.locked {
        o["locked"] = json!(true);
    }
    o
}

/// What is wrong with a drawing, a sentence each; more is said by
/// `drawing.check`.
pub(super) fn wrong(e: &DrawingEditor) -> Vec<String> {
    let mut out = vec![];
    for (_, label) in e.closed_models() {
        out.push(format!(
            "{label} is not open: its views do not change until it is (doc.open, or model.locate)"
        ));
    }
    for v in &e.drawing.views {
        if let Some(why) = e.view_failure(v.id) {
            out.push(format!("{} could not be drawn: {why}", v.name));
        }
    }
    for a in e.lost() {
        out.push(format!(
            "{} ({}) has lost what it was on: annotation.attach puts it on something else, annotation.delete takes it away",
            e.row_label(cad_drawing::outline::Item::Ann(a)),
            a.0
        ));
    }
    for (owner, why) in &e.layout().problems {
        out.push(match owner {
            cad_drawing::display::Owner::Annotation(a) => format!("{}: {why}", a.0),
            cad_drawing::display::Owner::Format(s) => format!(
                "{}: {why}",
                e.drawing.sheet(*s).map_or("", |s| s.name.as_str())
            ),
            _ => why.clone(),
        });
    }
    out
}
