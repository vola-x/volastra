//! A drawing's views, as a script makes, changes, moves and deletes them.

use super::change::{names as names_arg, text};
use super::drawing::{
    choice_arg, drawing_of, listed, number_arg, or_list, point_arg, point_of, sheet_arg,
    sheet_named, switch_arg, view_arg, views_arg,
};
use super::drawing_elements::{component_missing, point_in};
use super::drawing_read::{view_row, view_whole};
use super::drawing_sheets::{configuration_of, scale_of};
use super::*;
use crate::drawing_edit::{DrawingEditor, DrawingId, Node, Sel};
use crate::drawing_state::set_property;
use cad_drawing::geom::{self, P2};
use cad_drawing::model::{ModelId, Orient, SheetId, ViewId, ViewKind};
use cad_drawing::outline::DropAt;
use cad_drawing::snap::{self, Lock};
use cad_drawing::standard::Projection;
use cad_drawing::style::StyleKind;

/// How far apart views are put where nothing says, mm of paper.
const GAP: f64 = 25.0;

/// The ways a projected view goes from its parent on the sheet.
const WAYS: &[(&str, [i8; 2])] = &[
    ("right", [1, 0]),
    ("left", [-1, 0]),
    ("up", [0, 1]),
    ("down", [0, -1]),
    ("up_right", [1, 1]),
    ("up_left", [-1, 1]),
    ("down_right", [1, -1]),
    ("down_left", [-1, -1]),
];

/// The sides a view of a model can look from.
const SIDES: &[(&str, Orient)] = &[
    ("front", Orient::Front),
    ("back", Orient::Back),
    ("top", Orient::Top),
    ("bottom", Orient::Bottom),
    ("left", Orient::Left),
    ("right", Orient::Right),
    ("isometric", Orient::ISO),
];

/// Where a new view goes, once it is known how large it is.
#[derive(Clone, Copy)]
enum Where {
    /// Its middle, on its sheet.
    Middle(P2),
    /// Beside another, that way.
    Beside(ViewId, [i8; 2]),
}

/// What a view is to become: only what is said of it.
#[derive(Default)]
struct ViewArgs {
    name: Option<String>,
    /// `sheet`, `parent` or a scale.
    scale: Option<String>,
    hidden_lines: Option<&'static str>,
    tangent: Option<&'static str>,
    label: Option<bool>,
    label_by: Option<P2>,
    /// Turned on the sheet, degrees counter-clockwise.
    turn: Option<f64>,
    letter: Option<String>,
    orientation: Option<&'static str>,
    flip: Option<bool>,
    aligned: Option<bool>,
    locked: Option<bool>,
    hidden: Option<bool>,
    ghosts: Option<bool>,
    configuration: Option<Value>,
    line: Option<Option<String>>,
    hatch: Option<Option<String>>,
    edge_styles: Vec<(String, Option<String>)>,
    cut: Option<[P2; 2]>,
    centre: Option<Value>,
    radius: Option<f64>,
    body: Option<String>,
    hide: Vec<String>,
    show: Vec<String>,
    only: Option<Vec<String>>,
    whole: Vec<String>,
    cut_again: Vec<String>,
    hatches: Vec<(String, Option<String>)>,
}

fn style_arg(args: &Value, key: &str) -> Result<Option<Option<String>>, String> {
    Ok(match args.get(key) {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(s)) if s == "none" => Some(None),
        Some(Value::String(s)) => Some(Some(s.trim().to_owned())),
        Some(_) => return Err(format!("{key} is a style's name, or null for none")),
    })
}

fn line_arg(v: &Value) -> Result<[P2; 2], String> {
    match v.as_array().map(Vec::as_slice) {
        Some([a, b]) => {
            let (a, b) = (point_of(a, "cut")?, point_of(b, "cut")?);
            if geom::dist(a, b) < 1e-3 {
                return Err("cut's two ends are one point".into());
            }
            Ok([a, b])
        }
        _ => Err("cut is [[x, y], [x, y]], the ends of the cut line in the view it cuts".into()),
    }
}

impl ViewArgs {
    fn read(args: &Value) -> Result<ViewArgs, String> {
        Ok(ViewArgs {
            name: text(args, "name").map(str::to_owned),
            scale: match args.get("scale").filter(|v| !v.is_null()) {
                None => None,
                Some(Value::String(s)) if s == "sheet" || s == "parent" => Some(s.clone()),
                Some(v) => Some(
                    scale_of(v, "scale")
                        .map_err(|e| format!("{e}, or sheet, or parent"))?
                        .to_string(),
                ),
            },
            hidden_lines: choice_arg(args, "hidden_lines", &["visible", "removed", "wireframe"])?,
            tangent: choice_arg(args, "tangent", &["visible", "thin", "removed"])?,
            label: switch_arg(args, "label")?,
            label_by: point_arg(args, "label_by")?,
            turn: super::drawing::number_arg(args, "turn")?,
            letter: text(args, "letter").map(str::to_owned),
            orientation: {
                let all: Vec<&'static str> = SIDES.iter().map(|(w, _)| *w).collect();
                choice_arg(args, "orientation", &all)?
            },
            flip: switch_arg(args, "flip")?,
            aligned: switch_arg(args, "aligned")?,
            locked: switch_arg(args, "locked")?,
            hidden: switch_arg(args, "hidden")?,
            ghosts: switch_arg(args, "ghosts")?,
            configuration: args.get("configuration").cloned(),
            line: style_arg(args, "line_style")?,
            edge_styles: match args.get("edge_styles").filter(|v| !v.is_null()) {
                None => vec![],
                Some(Value::Object(o)) => o
                    .iter()
                    .map(|(k, v)| match v {
                        Value::Null => Ok((k.clone(), None)),
                        Value::String(s) => Ok((k.clone(), Some(s.clone()))),
                        _ => Err("edge_styles is {element: line style}".to_owned()),
                    })
                    .collect::<Result<_, _>>()?,
                Some(_) => return Err("edge_styles is {element: line style}".into()),
            },
            hatch: style_arg(args, "hatch")?,
            cut: args
                .get("cut")
                .filter(|v| !v.is_null())
                .map(line_arg)
                .transpose()?,
            centre: args.get("centre").filter(|v| !v.is_null()).cloned(),
            radius: match number_arg(args, "radius")? {
                Some(r) if r <= 0.0 => return Err("radius is more than 0".into()),
                r => r,
            },
            body: text(args, "body").map(str::to_owned),
            hide: names_arg(args.get("hide"))?,
            show: names_arg(args.get("show"))?,
            only: match args.get("only").filter(|v| !v.is_null()) {
                None => None,
                some => Some(names_arg(some)?),
            },
            whole: names_arg(args.get("leave_whole"))?,
            cut_again: names_arg(args.get("cut_again"))?,
            hatches: match args.get("hatches").filter(|v| !v.is_null()) {
                None => vec![],
                Some(Value::Object(o)) => o
                    .iter()
                    .map(|(k, v)| match v {
                        Value::Null => Ok((k.clone(), None)),
                        Value::String(s) => Ok((k.clone(), Some(s.clone()))),
                        _ => Err("hatches is {component: hatch style}".to_owned()),
                    })
                    .collect::<Result<_, _>>()?,
                Some(_) => return Err("hatches is {component: hatch style}".into()),
            },
        })
    }

    fn apply(&self, e: &mut DrawingEditor, id: ViewId) -> Result<(), super::Refusal> {
        let view = e
            .drawing
            .view(id)
            .ok_or(super::Refusal::from("That view no longer exists"))?
            .clone();
        let name = view.name.clone();
        let back = match self.flip {
            Some(_) => looks_back(e, id)?,
            None => None,
        };
        let mut set = |prop: &str, value: Value| {
            set_property(
                e,
                &json!({ "target": "view", "view": id.0, "prop": prop, "value": value }),
            )
        };
        if let Some(o) = self.orientation {
            if !matches!(view.kind, ViewKind::Model { .. }) {
                return Err(format!(
                    "{name} is made from another view: its side follows that one's"
                )
                .into());
            }
            set("orient", json!(o))?;
        }
        // as view.make's: whether it looks the other way than the side of its
        // cut it is on says, so asked twice it stays
        if let Some(want) = self.flip {
            match back {
                Some(now) if now != want => set("flip", Value::Null)?,
                Some(_) => {}
                None => return Err(format!("{name} is no section: there is no flip to it").into()),
            }
        }
        if let Some(s) = &self.scale {
            if s == "parent" && view.kind.parent().is_none() {
                return Err(
                    format!("{name} has no parent view: scale=sheet is the sheet's").into(),
                );
            }
            set("scale", json!(s))?;
        }
        if let Some(h) = self.hidden_lines {
            set("hidden_lines", json!(h))?;
        }
        if let Some(t) = self.tangent {
            set("tangent", json!(if t == "thin" { "font" } else { t }))?;
        }
        if let Some(on) = self.label {
            set("label", json!(on))?;
        }
        if let Some(l) = &self.letter {
            if !matches!(
                view.kind,
                ViewKind::Section { .. } | ViewKind::Detail { .. }
            ) {
                return Err(format!("{name} has no letter: a section and a detail have").into());
            }
            set("letter", json!(l))?;
        }
        if let Some(on) = self.aligned {
            if !matches!(
                view.kind,
                ViewKind::Section { .. } | ViewKind::Projected { .. }
            ) {
                return Err(format!(
                    "{name} lines up with no other: a projected view and a section do"
                )
                .into());
            }
            set("aligned", json!(on))?;
        }
        if let Some(on) = self.locked {
            set("locked", json!(on))?;
        }
        if let Some(t) = self.turn {
            if !t.is_finite() {
                return Err(format!("turn is degrees: {t} is none").into());
            }
            set("turn", json!(t))?;
        }
        if let Some(b) = &self.body {
            if !matches!(view.kind, ViewKind::Flat { .. }) {
                return Err(format!("{name} is no flat pattern: body is a flat pattern's").into());
            }
            set("flat_body", json!(b))?;
        }
        for (kind, given) in [
            (StyleKind::Line, &self.line),
            (StyleKind::Hatch, &self.hatch),
        ] {
            let Some(style) = given else { continue };
            if let Some(s) = style
                && !e.drawing.styles.has(kind, s)
            {
                return Err(format!(
                    "There is no {} called {s}: {}",
                    kind.noun(),
                    listed(e.drawing.styles.entries(kind).into_iter().map(|x| x.0))
                )
                .into());
            }
            if kind == StyleKind::Hatch && !matches!(view.kind, ViewKind::Section { .. }) {
                return Err(format!("{name} is no section: it has nothing hatched").into());
            }
            e.change("Apply Style", |d| {
                if let Some(v) = d.view_mut(id) {
                    match kind {
                        StyleKind::Line => v.line = style.clone(),
                        _ => v.hatch = style.clone(),
                    }
                }
            });
        }
        if !self.edge_styles.is_empty() {
            let shows = super::drawing_elements::shown(e, id, true)?;
            // kept by the element of the part (an assembly's: every
            // component's of that number, as the Styles tab keeps them)
            let mut keyed: Vec<(String, Option<String>)> = vec![];
            for (el, st) in &self.edge_styles {
                let found = shows
                    .iter()
                    .find(|x| x.is_edge() && x.name.eq_ignore_ascii_case(el))
                    .ok_or_else(|| {
                        format!("{name} shows no edge {el}: view.elements lists them")
                    })?;
                if let Some(s) = st
                    && !e.drawing.styles.has(StyleKind::Line, s)
                {
                    return Err(format!(
                        "There is no line style called {s}: {}",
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
                keyed.push((found.element().as_str().to_owned(), st.clone()));
            }
            e.change("Apply Style", |d| {
                if let Some(v) = d.view_mut(id) {
                    for (el, st) in &keyed {
                        match st {
                            Some(s) => {
                                v.edge_lines.insert(el.clone(), s.clone());
                            }
                            None => {
                                v.edge_lines.remove(el);
                            }
                        }
                    }
                }
            });
        }
        if let Some([a, b]) = self.cut {
            let ViewKind::Section { .. } = view.kind else {
                return Err(format!("{name} is no section: cut is a section's").into());
            };
            e.change("Move Section Line", |d| {
                if let Some(ViewKind::Section { a: x, b: y, .. }) =
                    d.view_mut(id).map(|v| &mut v.kind)
                {
                    (*x, *y) = (a, b);
                }
            });
        }
        if self.centre.is_some() || self.radius.is_some() {
            let ViewKind::Detail { parent, .. } = view.kind else {
                return Err(
                    format!("{name} is no detail: centre and radius are a detail's").into(),
                );
            };
            let c = match &self.centre {
                Some(v) => Some(point_in(e, parent, v)?),
                None => None,
            };
            e.change("Move Detail", |d| {
                if let Some(ViewKind::Detail { center, radius, .. }) =
                    d.view_mut(id).map(|v| &mut v.kind)
                {
                    *center = c.unwrap_or(*center);
                    *radius = self.radius.unwrap_or(*radius);
                }
            });
        }
        if let Some(v) = &self.configuration {
            let link = e
                .drawing
                .model(view.model)
                .ok_or(super::Refusal::from("Its model is gone"))?;
            let (conf, called) = configuration_of(link, v)?;
            e.set_view_configuration(id, conf, called);
        }
        let mut wrong = None;
        e.change("View Properties", |d| {
            if let Some(n) = &self.name
                && let Err(why) = d.rename_item(Node::View(id), n)
            {
                wrong = Some(why.to_string());
            }
            if let Some(on) = self.hidden {
                d.set_hidden(Node::View(id), on);
            }
            if let Some(by) = self.label_by
                && let Some(v) = d.view_mut(id)
            {
                v.label_at = (by != [0.0, 0.0]).then_some(by);
            }
        });
        if let Some(why) = wrong {
            return Err(why.into());
        }
        self.components(e, id)
    }

    /// Which components it hides, shows, leaves whole and hatches.
    fn components(&self, e: &mut DrawingEditor, id: ViewId) -> Result<(), super::Refusal> {
        let find = |e: &DrawingEditor, said: &str| -> Result<ObjectName, String> {
            let d = &e.drawing;
            d.view(id)
                .and_then(|v| d.model(v.model))
                .filter(|m| m.assembly)
                .and_then(|m| {
                    m.components
                        .iter()
                        .find(|c| c.display == said || c.name.as_str() == said)
                })
                .map(|c| c.name.clone())
                .ok_or_else(|| component_missing(e, id, said))
        };
        let list = |e: &DrawingEditor, said: &[String]| -> Result<Vec<ObjectName>, String> {
            said.iter().map(|s| find(e, s)).collect()
        };
        let all_shown = self.show.iter().any(|s| s == "all");
        let hide = list(e, &self.hide)?;
        let show = match all_shown {
            true => vec![],
            false => list(e, &self.show)?,
        };
        let only = match &self.only {
            None => None,
            Some(said) => Some(list(e, said)?),
        };
        if only.as_ref().is_some_and(Vec::is_empty) {
            return Err(super::Refusal::from(
                "only names the components it shows: show=all shows every one",
            ));
        }
        let d = &e.drawing;
        let every: Vec<ObjectName> = d
            .view(id)
            .and_then(|v| d.model(v.model))
            .map(|m| m.components.iter().map(|c| c.name.clone()).collect())
            .unwrap_or_default();
        // a detail draws what its parent does
        if (!hide.is_empty() || !show.is_empty() || only.is_some() || all_shown)
            && let Some(ViewKind::Detail { parent, .. }) = d.view(id).map(|v| &v.kind)
        {
            return Err(format!(
                "A detail draws what {} does: change that",
                d.view(*parent).map_or("its parent", |p| p.name.as_str())
            )
            .into());
        }
        e.change("Hide Components", |d| {
            let Some(v) = d.view_mut(id) else { return };
            if all_shown {
                v.hidden_parts.clear();
            }
            if let Some(only) = &only {
                v.hidden_parts = every
                    .iter()
                    .filter(|c| !only.contains(c))
                    .cloned()
                    .collect();
            }
            v.hidden_parts.retain(|c| !show.contains(c));
            for c in &hide {
                if !v.hidden_parts.contains(c) {
                    v.hidden_parts.push(c.clone());
                }
            }
            if let Some(on) = self.ghosts {
                v.ghosts = on;
            }
        });
        for (said, cut) in [(&self.whole, false), (&self.cut_again, true)] {
            for c in list(e, said)? {
                e.set_part_cut(id, &c, cut)?;
            }
        }
        for (said, style) in &self.hatches {
            let c = find(e, said)?;
            e.set_part_hatch(id, &c, style.clone())?;
        }
        Ok(())
    }
}

impl AppState {
    /// What is changed of a drawing's views.
    pub(super) fn drawing_views(
        &mut self,
        action: &str,
        args: &Value,
    ) -> Result<Did, super::Refusal> {
        match action {
            "view.make" => self.view_make(args),
            "view.change" => {
                let mut given = ViewArgs::read(args)?;
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let ids = views_arg(e, args, "views")?;
                if ids.len() > 1 && (given.name.is_some() || given.letter.is_some()) {
                    return Err(super::Refusal::from("name and letter are of one view"));
                }
                if let Some(b) = &given.body {
                    let model = e.drawing.view(ids[0]).map(|v| v.model);
                    given.body = Some(self.flat_body(model, Some(b))?.0.to_string());
                }
                let (drawing, ()) = self.drawing_step("View Properties", |e| {
                    ids.iter().try_for_each(|id| given.apply(e, *id)).en()
                })?;
                self.sync_part_names();
                Ok(views_after(drawing, ids))
            }
            "view.move" => {
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let id = view_arg(e, args, "view")?;
                let (at, by) = (point_arg(args, "at")?, point_arg(args, "by")?);
                let sheet = match args.get("sheet").filter(|v| !v.is_null()) {
                    Some(v) => Some(sheet_named(e, v, "sheet")?),
                    None => None,
                };
                if at.is_some() == by.is_some() && (at.is_some() || sheet.is_none()) {
                    return Err(super::Refusal::from(
                        "view.move takes at, the middle it goes to, or by",
                    ));
                }
                let (drawing, ()) = self.drawing_step("Move View", |e| {
                    if e.drawing.is_locked(Node::View(id)) {
                        return Err(format!(
                            "{} is locked: view.change locked=false (or its sheet's)",
                            e.row_label(Node::View(id))
                        ));
                    }
                    if let Some(s) = sheet
                        && e.drawing.view(id).is_some_and(|v| v.sheet != s)
                    {
                        e.change("Move View", |d| {
                            d.move_item(Node::View(id), Node::Sheet(s), DropAt::Into);
                        });
                    }
                    let now = middle(e, id)?;
                    let to = match (at, by) {
                        (Some(p), _) => p,
                        (_, Some(d)) => geom::add(now, d),
                        _ => now,
                    };
                    shift(e, id, geom::sub(to, now));
                    Ok(())
                })?;
                Ok(views_after(drawing, vec![id]))
            }
            "view.copy" => {
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let ids = views_arg(e, args, "views")?;
                let sheet = match args.get("sheet").filter(|v| !v.is_null()) {
                    Some(v) => sheet_named(e, v, "sheet")?,
                    None => {
                        e.drawing
                            .view(ids[0])
                            .ok_or(super::Refusal::from("That view no longer exists"))?
                            .sheet
                    }
                };
                let at = point_arg(args, "at")?.ok_or(super::Refusal::from(
                    "at is where the middle of the copy goes",
                ))?;
                let (drawing, made) = self.drawing_step("Paste", |e| {
                    let kept = e.clip.take();
                    e.selection = ids.iter().map(|v| Sel::View(*v)).collect();
                    let p = e.to_canvas(sheet, at);
                    // where it goes is on a sheet of its own
                    let done = e.copy() && e.paste(p);
                    e.clip = kept;
                    if !done {
                        return Err("It could not be copied".into());
                    }
                    let made: Vec<ViewId> = e
                        .selection
                        .iter()
                        .filter_map(|s| match s {
                            Sel::View(v) => Some(*v),
                            _ => None,
                        })
                        .collect();
                    if made
                        .iter()
                        .any(|v| e.drawing.view(*v).is_some_and(|x| x.sheet != sheet))
                    {
                        let name = e.drawing.sheet(sheet).map_or("", |s| s.name.as_str());
                        return Err(format!(
                            "at is off {name}: give a place on it (sheet.get says its size)"
                        ));
                    }
                    Ok(made)
                })?;
                Ok(views_after(drawing, made))
            }
            "view.delete" => {
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let ids = views_arg(e, args, "views")?;
                let (_, gone) = self.drawing_step("Delete", |e| {
                    let before: Vec<String> =
                        e.drawing.views.iter().map(|v| v.name.clone()).collect();
                    e.change("Delete", |d| {
                        for id in ids {
                            d.remove_view(id);
                        }
                    });
                    let left: Vec<&str> = e.drawing.views.iter().map(|v| v.name.as_str()).collect();
                    Ok(before
                        .into_iter()
                        .filter(|n| !left.contains(&n.as_str()))
                        .collect::<Vec<_>>())
                })?;
                Ok(Did::Done(json!({ "deleted": gone })))
            }
            _ => Err(format!("{action} is not built yet").into()),
        }
    }

    /// The sheet metal body `said` is, of the model views of `model` show;
    /// without a name, the only one.
    fn flat_body(
        &mut self,
        model: Option<ModelId>,
        said: Option<&str>,
    ) -> Result<(ObjectName, String), super::Refusal> {
        let was = self.drawing_mut().and_then(|e| {
            let model = model.or(e.view_model);
            std::mem::replace(&mut e.view_model, model)
        });
        let bodies = self.drawing_sheet_bodies();
        if let Some(e) = self.drawing_mut() {
            e.view_model = was;
        }
        let bodies = bodies?;
        match (said, bodies.as_slice()) {
            (None, [one]) => Ok(one.clone()),
            (None, many) => Err(format!(
                "body is which sheet metal body: {}",
                listed(many.iter().map(|b| b.1.clone()))
            )
            .into()),
            (Some(s), many) => many
                .iter()
                .find(|b| b.1 == s || b.0.as_str() == s)
                .cloned()
                .ok_or_else(|| {
                    format!(
                        "No sheet metal body is called {s}: {}",
                        listed(many.iter().map(|b| b.1.clone()))
                    )
                    .into()
                }),
        }
    }

    fn view_make(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let given = ViewArgs::read(args)?;
        let kinds: Vec<&'static str> = SIDES
            .iter()
            .map(|(w, _)| *w)
            .chain(["standard3", "projected", "section", "detail", "flat"])
            .collect();
        let kind = choice_arg(args, "kind", &kinds)?
            .ok_or_else(|| format!("kind is {}", or_list(&kinds)))?;
        let e = self
            .drawing()
            .ok_or(super::Refusal::from("Open a drawing first"))?;
        // what only some kinds take is refused by the rest, not let go
        let made_from = matches!(kind, "projected" | "section" | "detail");
        let takes = |k: &str| match k {
            "from" | "direction" => made_from,
            "cut" | "through" | "along" | "flip" => kind == "section",
            "centre" | "radius" => kind == "detail",
            "body" => kind == "flat",
            "orientation" => false,
            _ => true,
        };
        if let Some(k) = [
            "from",
            "direction",
            "cut",
            "through",
            "along",
            "flip",
            "centre",
            "radius",
            "body",
            "orientation",
        ]
        .into_iter()
        .find(|k| args.get(*k).is_some_and(|v| !v.is_null()) && !takes(k))
        {
            return Err(match k {
                "orientation" => "kind says which side a view looks from: kind=front, top, isometric and the rest".to_owned().into(),
                k => format!("A {kind} view takes no {k}").into(),
            });
        }
        let from = match kind {
            "projected" | "section" | "detail" => Some(view_arg(e, args, "from").map_err(
                |_| match e.drawing.views.is_empty() {
                    true => format!("A {kind} view is made from another: view.make one first"),
                    false => format!(
                        "from is the view a {kind} view is made from: {}",
                        listed(e.drawing.views.iter().map(|v| v.name.clone()))
                    ),
                },
            )?),
            _ => None,
        };
        let model = match (from, kind) {
            (Some(p), _) => e
                .drawing
                .view(p)
                .map(|v| v.model)
                .ok_or(super::Refusal::from("That view no longer exists"))?,
            _ => self.model_said(e, args, "of")?,
        };
        let at = point_arg(args, "at")?;
        let sheet = match (args.get("sheet").filter(|v| !v.is_null()), from) {
            (Some(v), _) => sheet_named(e, v, "sheet")?,
            (None, Some(p)) => {
                e.drawing
                    .view(p)
                    .ok_or(super::Refusal::from("That view no longer exists"))?
                    .sheet
            }
            (None, None) => sheet_arg(e, args, "sheet")?,
        };
        let way = {
            let all: Vec<&'static str> = WAYS.iter().map(|(w, _)| *w).collect();
            choice_arg(args, "direction", &all)?
                .and_then(|w| WAYS.iter().find(|(x, _)| *x == w))
                .map(|(_, d)| *d)
        };
        if let Some(p) = from {
            let v = e
                .drawing
                .view(p)
                .ok_or(super::Refusal::from("That view no longer exists"))?;
            if kind != "detail" && sheet != v.sheet {
                return Err(format!(
                    "A {kind} view is made on its parent's sheet: view.move puts it on another"
                )
                .into());
            }
            if kind != "detail" && e.view_flat(p).is_some() {
                return Err(super::Refusal::from(
                    "A flat pattern is drawn as it lies: make it from a view of the part",
                ));
            }
        }
        let label = match kind {
            "standard3" => "Standard 3 View",
            "projected" => "Projected View",
            "section" => "Section View",
            "detail" => "Detail View",
            "flat" => "Flat Pattern View",
            _ => "Model View",
        };
        if kind == "standard3" {
            return self.standard_three(sheet, model);
        }
        let flat = match kind {
            "flat" => Some(self.flat_body(Some(model), given.body.as_deref())?.0),
            _ => None,
        };
        let mut given = given;
        given.body = None;
        let cut = match kind {
            "section" => {
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let parent = from.ok_or(super::Refusal::from("from is the view it cuts"))?;
                Some(cut_line(e, parent, args, &given)?)
            }
            _ => None,
        };
        let flip = given.flip.take();
        if kind == "section" {
            given.cut = None;
        }
        let (centre, radius) = (given.centre.take(), given.radius.take());
        let (drawing, (id, place)) = self.drawing_step(label, |e| {
            // the middle is made exact once it is known how large it is
            let rough = at.unwrap_or_else(|| match from.and_then(|p| middle(e, p).ok()) {
                Some(p) => p,
                None => room(e, sheet),
            });
            let d = &e.drawing;
            let (kind_of, place) = match kind {
                "projected" => {
                    let parent = from.ok_or("from is the view it is projected from")?;
                    let way = match (way, at) {
                        (Some(w), _) => w,
                        (None, Some(p)) => {
                            let c = middle(e, parent)?;
                            snap::sector(c, p)
                        }
                        (None, None) => {
                            let all: Vec<&str> = WAYS.iter().map(|(w, _)| *w).collect();
                            return Err(format!(
                                "direction is which way it goes from its parent: {}",
                                or_list(&all)
                            ));
                        }
                    };
                    (
                        ViewKind::Projected { parent, dir: way },
                        match at {
                            Some(p) => Where::Middle(p),
                            None => Where::Beside(parent, way),
                        },
                    )
                }
                "section" => {
                    let parent = from.ok_or("from is the view it cuts")?;
                    let [a, b] = cut.ok_or("cut is the line it cuts along")?;
                    let third = d.settings.projection == Projection::Third;
                    let u = geom::norm(geom::sub(b, a));
                    let level = u[0].abs() >= u[1].abs();
                    let way = match (way, at) {
                        (Some(w), _) => w,
                        (None, Some(p)) => {
                            let c = middle(e, parent)?;
                            let o = geom::sub(p, c);
                            match level {
                                true => [0, if o[1] < 0.0 { 1 } else { -1 }],
                                false => [if o[0] >= 0.0 { 1 } else { -1 }, 0],
                            }
                        }
                        (None, None) => match (level, third) {
                            (true, true) => [0, 1],
                            (true, false) => [0, -1],
                            (false, _) => [1, 0],
                        },
                    };
                    // the side it is put on says which way it looks, as it
                    // does by hand; flip turns it round
                    let n = geom::perp(u);
                    let side = geom::dot([f64::from(way[0]), f64::from(way[1])], n) >= 0.0;
                    (
                        ViewKind::Section {
                            parent,
                            a,
                            b,
                            flip: (side != third) ^ (flip == Some(true)),
                        },
                        match at {
                            Some(p) => Where::Middle(p),
                            None => Where::Beside(parent, way),
                        },
                    )
                }
                "detail" => {
                    let parent = from.ok_or("from is the view it enlarges")?;
                    let c = centre
                        .as_ref()
                        .ok_or("centre is the middle of what it enlarges, in its view: [x, y], or an element")?;
                    let center = point_in(e, parent, c)?;
                    let radius = radius.ok_or("radius is how much round it, in mm of the model")?;
                    let s = d.view_scale(parent).value();
                    if radius * s < 1.0 {
                        return Err(format!(
                            "radius is under 1 mm on the sheet there: {} at least",
                            super::drawing_read::near(1.0 / s)
                        ));
                    }
                    (
                        ViewKind::Detail {
                            parent,
                            center,
                            radius,
                        },
                        match (at, way) {
                            (Some(p), _) => Where::Middle(p),
                            (None, Some(w)) => Where::Beside(parent, w),
                            (None, None) => Where::Beside(parent, [1, 0]),
                        },
                    )
                }
                "flat" => (
                    ViewKind::Flat {
                        body: flat.clone().ok_or("body is which sheet metal body")?,
                    },
                    Where::Middle(rough),
                ),
                side => {
                    let orient = SIDES
                        .iter()
                        .find(|(w, _)| *w == side)
                        .map(|(_, o)| *o)
                        .ok_or("That is no side")?;
                    (ViewKind::Model { orient }, Where::Middle(rough))
                }
            };
            // a view in line with its parent starts in line with it
            let start = match (&kind_of, from.and_then(|p| d.view(p))) {
                (ViewKind::Projected { .. } | ViewKind::Section { .. }, Some(p)) => p.at,
                (_, _) => rough,
            };
            let in_line = match &kind_of {
                ViewKind::Projected { dir, .. } => dir[0] == 0 || dir[1] == 0,
                ViewKind::Section { a, b, .. } => {
                    let u = geom::norm(geom::sub(*b, *a));
                    u[0].abs() < 1e-9 || u[1].abs() < 1e-9
                }
                _ => false,
            };
            let mut made = None;
            e.change(label, |d| {
                let id = d.add_view(sheet, model, kind_of, start);
                if let Some(v) = d.view_mut(id) {
                    v.aligned = in_line && given.aligned != Some(false);
                }
                made = Some(id);
            });
            let id = made.ok_or("No view was made")?;
            if !matches!(
                e.drawing.view(id).map(|v| &v.kind),
                Some(ViewKind::Projected { .. } | ViewKind::Section { .. })
            ) {
                given.aligned = None;
            } else if !in_line {
                given.aligned = None;
            }
            given.apply(e, id).en()?;
            Ok((id, place))
        })?;
        self.sync_part_names();
        Ok(Did::Then(Box::new(move |s, _| {
            view_placed(s, drawing, id, place, label)
        })))
    }

    fn standard_three(&mut self, sheet: SheetId, model: ModelId) -> Result<Did, super::Refusal> {
        let before: Vec<ViewId> = self
            .drawing()
            .map(|e| e.drawing.views.iter().map(|v| v.id).collect())
            .unwrap_or_default();
        // it waits for its lines: a step of its own once they are there
        let e = self
            .drawing_mut()
            .ok_or(super::Refusal::from("Open a drawing first"))?;
        if let Some(why) = e.standard_3_refusal(sheet) {
            return Err(why.into());
        }
        let drawing = e.id;
        let was = std::mem::replace(&mut e.view_model, Some(model));
        e.standard_3_view(sheet);
        // the views it waits for are of this model
        let waits = !e.settled();
        if !waits {
            e.view_model = was;
        }
        Ok(Did::Then(Box::new(move |s, _| {
            let Some(e) = s.drawings.iter_mut().find(|e| e.id == drawing) else {
                return Err(("The drawing was closed".into(), None));
            };
            e.view_model = was;
            let made: Vec<Value> = e
                .drawing
                .views
                .iter()
                .filter(|v| !before.contains(&v.id))
                .map(|v| view_row(e, v))
                .collect();
            if made.is_empty() {
                let why = e.failed_view_names();
                return Err((
                    match why.is_empty() {
                        true => "The engine could not draw its views".into(),
                        false => format!("{} could not be drawn", listed(why)),
                    },
                    None,
                ));
            }
            Ok(json!({ "views": made }))
        })))
    }
}

/// The line a section cuts along, through the whole of its view.
fn cut_line(
    e: &DrawingEditor,
    parent: ViewId,
    args: &Value,
    given: &ViewArgs,
) -> Result<[P2; 2], String> {
    let [a, b] = match (given.cut, args.get("through").filter(|v| !v.is_null())) {
        (Some(l), None) => l,
        (None, Some(v)) => {
            let p = point_in(e, parent, v)?;
            let u = match args.get("along").filter(|v| !v.is_null()) {
                Some(Value::String(s)) if s == "x" => [1.0, 0.0],
                Some(Value::String(s)) if s == "y" => [0.0, 1.0],
                Some(v @ Value::Array(_)) => geom::norm(point_of(v, "along")?),
                None => return Err("along is which way the cut runs: x, y or [x, y]".into()),
                Some(_) => return Err("along is x, y or [x, y], a way in the view".into()),
            };
            if geom::len(u) < 0.5 {
                return Err("along is a way: two numbers, not both 0".into());
            }
            [p, geom::add(p, u)]
        }
        (None, None) => {
            return Err("A section is cut along cut, [[x, y], [x, y]] in the view it cuts, or through a point along x or y".into());
        }
        (Some(_), Some(_)) => return Err("cut is the whole line, or through and along".into()),
    };
    Ok(e.extend_cut(parent, a, b).into())
}

/// The middle of what a view draws, on its sheet.
/// Which way a section `u` along its cut, put at `p` beside `parent`, looks as
/// it is drawn by hand: whether its flag is set when it is not flipped
/// (view.make's `side != third`).
fn placed_flag(e: &DrawingEditor, parent: ViewId, u: P2, p: P2) -> Result<bool, String> {
    let third = e.drawing.settings.projection == Projection::Third;
    let level = u[0].abs() >= u[1].abs();
    let o = geom::sub(p, middle(e, parent)?);
    let way = match level {
        true => [0, if o[1] < 0.0 { 1 } else { -1 }],
        false => [if o[0] >= 0.0 { 1 } else { -1 }, 0],
    };
    let side = geom::dot([f64::from(way[0]), f64::from(way[1])], geom::perp(u)) >= 0.0;
    Ok(side != third)
}

/// Whether section `id` looks the other way than the side of its cut it is
/// on says (view.make's and view.change's flip); none for a view that is no
/// section.
pub(super) fn looks_back(e: &DrawingEditor, id: ViewId) -> Result<Option<bool>, String> {
    let Some(ViewKind::Section { parent, a, b, flip }) = e.drawing.view(id).map(|v| v.kind.clone())
    else {
        return Ok(None);
    };
    let u = geom::norm(geom::sub(b, a));
    Ok(Some(flip != placed_flag(e, parent, u, middle(e, id)?)?))
}

fn middle(e: &DrawingEditor, id: ViewId) -> Result<P2, String> {
    e.layout()
        .views
        .get(&id)
        .map(|i| i.bounds.center())
        .ok_or_else(|| "That view is hidden, or its sheet is".into())
}

/// The middle of a sheet's room.
fn room(e: &DrawingEditor, sheet: SheetId) -> P2 {
    match e.drawing.sheet_format(sheet) {
        Some(f) => f.room().center(),
        None => e
            .drawing
            .sheet(sheet)
            .map(|s| geom::mul(s.size(), 0.5))
            .unwrap_or([0.0, 0.0]),
    }
}

/// Moves a view by `by`, what is in line with it with it.
fn shift(e: &mut DrawingEditor, id: ViewId, by: P2) {
    if geom::len(by) < 1e-9 {
        return;
    }
    e.change("Move View", |d| {
        if let Some(at) = d.view(id).map(|v| v.at) {
            d.move_view(id, geom::add(at, by));
        }
    });
}

/// A new view put where it goes, its lines drawn; one the engine could not
/// draw is taken back.
fn view_placed(
    s: &mut AppState,
    drawing: DrawingId,
    id: ViewId,
    place: Where,
    label: &str,
) -> Outcome {
    let Some(e) = s.drawings.iter_mut().find(|e| e.id == drawing) else {
        return Err(("The drawing was closed".into(), None));
    };
    if let Some(why) = e.view_failure(id).map(|w| w.english()) {
        let back = e.drop_step(label);
        return Err((
            match back {
                true => format!("The engine could not draw it, so it was not made: {why}"),
                false => format!("The engine could not draw it: {why}"),
            },
            None,
        ));
    }
    let ready = e.layout().views.get(&id).map(|i| i.bounds);
    let Some(b) = ready.filter(|b| !b.is_empty()) else {
        return Ok(view_whole(e, id).unwrap_or(Value::Null));
    };
    // the step it was made in still the last: where it goes is part of that
    if e.undo_label() == Some(label) {
        let to = match place {
            Where::Middle(p) => p,
            Where::Beside(parent, way) => {
                let p = e.layout().views.get(&parent).map(|i| i.bounds);
                let p = p.unwrap_or(b);
                let (c, half) = (p.center(), geom::mul(geom::add(p.size(), b.size()), 0.5));
                [
                    c[0] + f64::from(way[0]) * (half[0] + GAP),
                    c[1] - f64::from(way[1]) * (half[1] + GAP),
                ]
            }
        };
        // one in line with its parent goes along that line alone
        let mut by = geom::sub(to, b.center());
        let v = e.drawing.view(id);
        match v.map(|v| snap::lock(&e.drawing, v)) {
            Some(Lock::KeepX(_)) => by[0] = 0.0,
            Some(Lock::KeepY(_)) => by[1] = 0.0,
            _ => {}
        }
        if let Some(v) = e.drawing.view_mut(id) {
            v.at = geom::add(v.at, by);
        }
        e.relayout();
    }
    Ok(view_whole(e, id).unwrap_or(Value::Null))
}

/// The views as they are once what was asked is drawn.
fn views_after(drawing: DrawingId, ids: Vec<ViewId>) -> Did {
    Did::Then(Box::new(move |s, _| {
        let e = drawing_of(s, drawing).ok_or(("The drawing was closed".to_owned(), None))?;
        Ok(match ids.as_slice() {
            [one] => view_whole(e, *one).unwrap_or(Value::Null),
            many => json!({
                "views": many
                    .iter()
                    .filter_map(|v| e.drawing.view(*v))
                    .map(|v| view_row(e, v))
                    .collect::<Vec<_>>()
            }),
        })
    }))
}
