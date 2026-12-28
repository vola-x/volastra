//! What a script changes of a drawing's sheets, its own settings and what it
//! draws.

use super::app::path_arg;
use super::change::text;
use super::drawing::{
    choice_arg, drawing_of, listed, model_arg, model_name, number_arg, paper_arg, point_arg,
    sheet_arg, sheet_named, switch_arg, view_arg,
};
use super::drawing_read::{models, projection_word, sheet_row, sheet_whole, variables};
use super::*;
use crate::drawing_edit::{DrawingEditor, Field, Node, apply_field};
use crate::drawing_state::set_property;
use cad_drawing::layout;
use cad_drawing::library::TemplateEntry;
use cad_drawing::model::{Drawing, ModelId, SheetId};
use cad_drawing::outline::DropAt;
use cad_drawing::standard::Scale;

/// What a field refuses, as a script is told.
pub(super) fn field(d: &mut Drawing, f: &Field, text: &str) -> Result<(), super::Refusal> {
    apply_field(d, f, text).map_or(Ok(()), |e| Err(e.into()))
}

/// A value as the text a field takes: a number's, a word's, or none.
pub(super) fn as_text(v: &Value, key: &str) -> Result<String, String> {
    match v {
        Value::Null => Ok(String::new()),
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        _ => Err(format!("{key} is text")),
    }
}

/// A scale as it is written: 1:2, 2:1, 0.5, or the numbers.
pub(super) fn scale_of(v: &Value, key: &str) -> Result<Scale, String> {
    let said = match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => String::new(),
    };
    Scale::parse(&said).ok_or_else(|| format!("{key} is a scale like 1:2, 2:1 or 0.5"))
}

/// What a sheet is to become.
struct SheetArgs {
    name: Option<String>,
    paper: Option<cad_drawing::standard::Paper>,
    orientation: Option<&'static str>,
    custom: Option<[f64; 2]>,
    scale: Option<Scale>,
    /// None said; no template; one.
    template: Option<Option<TemplateEntry>>,
    fields: Vec<(String, String)>,
    hidden: Option<bool>,
    locked: Option<bool>,
    /// Its top-left corner on the canvas.
    at: Option<[f64; 2]>,
    /// Which numbered sheet it is.
    number: Option<u64>,
}

impl SheetArgs {
    fn apply(&self, e: &mut DrawingEditor, id: SheetId) -> Result<(), super::Refusal> {
        let mut set = |prop: &str, value: Value| {
            let mut given = json!({
                "target": "sheet", "sheet": id.0, "prop": prop, "value": value,
            });
            if let Some(c) = self.custom {
                given["custom"] = json!([c[0].max(c[1]), c[0].min(c[1])]);
            }
            set_property(e, &given)
        };
        if let Some(p) = self.paper {
            set("paper", json!(p.label()))?;
        }
        if let Some(o) = self.orientation {
            set("orientation", json!(o))?;
        }
        if let Some(s) = self.scale {
            set("scale", json!(s.to_string()))?;
        }
        if let Some(at) = self.at {
            set("at", json!(at))?;
        }
        if let Some(n) = self.number {
            set("number", json!(n))?;
        }
        let mut wrong = None;
        e.change("Sheet Properties", |d| {
            if let Some(n) = &self.name
                && let Err(why) = d.rename_item(Node::Sheet(id), n)
            {
                wrong = Some(why.to_string());
            }
            if let Some(on) = self.hidden {
                d.set_hidden(Node::Sheet(id), on);
            }
            if let Some(on) = self.locked {
                d.set_locked(Node::Sheet(id), on);
            }
            match &self.template {
                None => {}
                Some(None) => {
                    if let Some(s) = d.sheet_mut(id) {
                        s.template = None;
                    }
                    d.prune_templates();
                }
                Some(Some(t)) => {
                    if !d.use_template(id, t) {
                        wrong = Some(format!(
                            "{} has no sheet for this paper: it has {}",
                            t.title,
                            t.papers_said()
                        ));
                    }
                }
            }
        });
        if let Some(why) = wrong {
            return Err(why.into());
        }
        let d = &e.drawing;
        let drawn = d.sheet(id).is_none_or(|s| s.template.is_none());
        if !drawn && d.sheet_def(id).is_none() {
            return Err(format!(
                "{} has no sheet for that paper: pass template, or template=none",
                d.template_title(id)
            )
            .into());
        }
        if self.fields.is_empty() {
            return Ok(());
        }
        let known: Vec<String> = d
            .sheet_format(id)
            .map(|f| f.fields.iter().map(|x| x.name.clone()).collect())
            .unwrap_or_default();
        if let Some((name, _)) = self.fields.iter().find(|(n, _)| !known.contains(n)) {
            return Err(format!(
                "The sheet's title block has no field called {name}: {}",
                listed(known)
            )
            .into());
        }
        e.change("Sheet Properties", |d| {
            for (name, value) in &self.fields {
                let _ = apply_field(d, &Field::SheetField(id, name.clone()), value);
            }
        });
        Ok(())
    }
}

impl AppState {
    fn sheet_args(&self, args: &Value) -> Result<SheetArgs, String> {
        use cad_drawing::standard::Paper;
        let custom = point_arg(args, "custom")?;
        if let Some(c) = custom
            && c.iter().any(|n| *n < 50.0)
        {
            return Err("custom is a sheet's size, 50 mm or more each way".into());
        }
        let paper = match text(args, "paper") {
            Some(p) => Some(paper_arg(p)?),
            None => custom.map(|_| Paper::Custom),
        };
        if custom.is_some() && paper != Some(Paper::Custom) {
            return Err("custom is the size of custom paper: pass paper=custom".into());
        }
        // a custom size says which way up it is
        let orientation = match choice_arg(args, "orientation", &["landscape", "portrait"])? {
            None => custom.map(|c| {
                if c[0] >= c[1] {
                    "landscape"
                } else {
                    "portrait"
                }
            }),
            o => o,
        };
        let template = match args.get("template") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::String(s)) if s.eq_ignore_ascii_case("none") => Some(None),
            Some(Value::String(s)) => Some(Some(self.script_template(s)?)),
            Some(_) => return Err("template is a sheet template's name, or none".into()),
        };
        let fields = match args.get("fields").filter(|v| !v.is_null()) {
            None => vec![],
            Some(Value::Object(o)) => o
                .iter()
                .map(|(k, v)| as_text(v, k).map(|t| (k.clone(), t)))
                .collect::<Result<_, _>>()?,
            Some(_) => return Err("fields is {field: text}, as sheet.get lists them".into()),
        };
        Ok(SheetArgs {
            name: text(args, "name").map(str::to_owned),
            paper,
            orientation,
            custom,
            scale: match args.get("scale").filter(|v| !v.is_null()) {
                Some(v) => Some(scale_of(v, "scale")?),
                None => None,
            },
            template,
            fields,
            hidden: switch_arg(args, "hidden")?,
            locked: switch_arg(args, "locked")?,
            at: point_arg(args, "at")?,
            number: match args.get("number").filter(|v| !v.is_null()) {
                None => None,
                Some(v) => Some(
                    v.as_u64()
                        .ok_or("number is a whole number: which numbered sheet it is")?,
                ),
            },
        })
    }

    /// What is changed of a drawing's settings, sheets and models.
    pub(super) fn drawing_sheets(
        &mut self,
        action: &str,
        args: &Value,
    ) -> Result<Did, super::Refusal> {
        match action {
            "drawing.set" => self.drawing_set(args),
            "sheet.make" => {
                let given = self.sheet_args(args)?;
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let after = match args.get("after") {
                    None => None,
                    Some(v) => Some(sheet_named(e, v, "after")?),
                };
                let (drawing, id) = self.drawing_step("New Sheet", |e| {
                    e.add_sheet();
                    let id = e.drawing.sheets.last().map(|s| s.id).ok_or("No sheet")?;
                    given.apply(e, id).en()?;
                    if let Some(after) = after {
                        e.change("New Sheet", |d| {
                            d.move_item(Node::Sheet(id), Node::Sheet(after), DropAt::After);
                        });
                    }
                    Ok(id)
                })?;
                Ok(sheet_after(drawing, id))
            }
            "sheet.change" => {
                let given = self.sheet_args(args)?;
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let id = sheet_arg(e, args, "sheet")?;
                let (drawing, ()) =
                    self.drawing_step("Sheet Properties", |e| given.apply(e, id).en())?;
                Ok(sheet_after(drawing, id))
            }
            // as Copy and Paste make it: a new sheet after the last, all
            // that is on it copied, its references made anew
            "sheet.copy" => {
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let id = sheet_arg(e, args, "sheet")?;
                let name = super::change::text(args, "name").map(str::to_owned);
                let (drawing, made) = self.drawing_step("Paste", |e| {
                    let kept = e.clip.take();
                    e.selection = vec![crate::drawing_edit::Sel::Sheet(id)];
                    let at = e.to_canvas(id, [0.0, 0.0]);
                    let done = e.copy() && e.paste(at);
                    e.clip = kept;
                    let made = e.selection.iter().find_map(|s| match s {
                        crate::drawing_edit::Sel::Sheet(x) => Some(*x),
                        _ => None,
                    });
                    let made = made.filter(|_| done).ok_or("It could not be copied")?;
                    if let Some(n) = &name {
                        let mut wrong = None;
                        e.change("Paste", |d| {
                            if let Err(why) =
                                d.rename_item(crate::drawing_edit::Node::Sheet(made), n)
                            {
                                wrong = Some(why.to_string());
                            }
                        });
                        if let Some(why) = wrong {
                            return Err(why);
                        }
                    }
                    Ok(made)
                })?;
                Ok(sheet_after(drawing, made))
            }
            "sheet.move" => {
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let id = sheet_arg(e, args, "sheet")?;
                let to = match args.get("after").filter(|v| !v.is_null()) {
                    Some(v) => (sheet_named(e, v, "after")?, DropAt::After),
                    None => (
                        e.drawing
                            .sheets
                            .first()
                            .ok_or(super::Refusal::from("No sheet"))?
                            .id,
                        DropAt::Before,
                    ),
                };
                let (drawing, ()) = self.drawing_step("Move in Outliner", |e| {
                    if to.0 != id {
                        e.change("Move in Outliner", |d| {
                            d.move_item(Node::Sheet(id), Node::Sheet(to.0), to.1);
                        });
                    }
                    Ok(())
                })?;
                Ok(sheets_after(drawing))
            }
            "sheet.delete" => {
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let list = match args.get("sheets") {
                    Some(Value::Array(list)) => list.clone(),
                    Some(v) => vec![v.clone()],
                    None => vec![],
                };
                let mut ids = vec![];
                for v in &list {
                    let id = sheet_named(e, v, "sheets")?;
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
                if ids.is_empty() {
                    return Err(super::Refusal::from("Which sheets?"));
                }
                if ids.len() >= e.drawing.sheets.len() {
                    return Err(super::Refusal::from(
                        "A drawing keeps at least one sheet: sheet.make another first",
                    ));
                }
                let (drawing, ()) = self.drawing_step("Delete", |e| {
                    e.change("Delete", |d| {
                        for id in ids {
                            d.remove_sheet(id);
                        }
                    });
                    Ok(())
                })?;
                Ok(sheets_after(drawing))
            }
            "model.add" => {
                let i = self.script_model_named(args.get("of").unwrap_or(&Value::Null), "of")?;
                let doc = self.documents[i].id;
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let drawing = e.id;
                self.script_run("drawing.add_model", json!({ "part": i }))?;
                if let Some(e) = self.drawing_mut() {
                    e.view_model = None;
                }
                Ok(Did::Then(Box::new(move |s, _| {
                    let e = drawing_of(s, drawing)
                        .ok_or(("The drawing was closed".to_owned(), None))?;
                    let all = models(s, e);
                    let made = all
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|m| m["doc"] == json!(doc.0))
                        .cloned();
                    Ok(made.unwrap_or(all))
                })))
            }
            "model.change" => self.model_change_script(args),
            "model.locate" => {
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let model = self.model_said(e, args, "model")?;
                let path = path_arg(args)?.ok_or(super::Refusal::from("path is the file"))?;
                if !path.is_file() {
                    return Err(format!("There is no file {}", path.display()).into());
                }
                let drawing = e.id;
                let given = json!({ "model": model.0, "path": path, "drawing": drawing.0 });
                self.script_run("drawing.locate_model", given)?;
                Ok(Did::Then(Box::new(move |s, _| {
                    Ok(drawing_of(s, drawing).map_or(Value::Null, |e| models(s, e)))
                })))
            }
            _ => Err(format!("{action} is not built yet").into()),
        }
    }

    /// The model `args` names by `key`, as its part is called now or as the
    /// drawing first had it.
    pub(super) fn model_said(
        &self,
        e: &DrawingEditor,
        args: &Value,
        key: &str,
    ) -> Result<ModelId, String> {
        if let Some(Value::String(said)) = args.get(key) {
            let found: Vec<ModelId> = e
                .drawing
                .models
                .iter()
                .filter(|m| model_name(self, e, m) == *said)
                .map(|m| m.id)
                .collect();
            if let [one] = found.as_slice() {
                return Ok(*one);
            }
        }
        model_arg(e, args, key)
    }

    fn drawing_set(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let standard = choice_arg(args, "standard", &["iso", "ansi"])?;
        let projection = choice_arg(args, "projection", &["first", "third"])?;
        let units = choice_arg(args, "units", &["mm", "cm", "m", "in", "ft"])?;
        let places = |key: &str, most: f64| -> Result<Option<String>, String> {
            match number_arg(args, key)? {
                None => Ok(None),
                Some(n) if n >= 0.0 && n <= most && n.fract() == 0.0 => {
                    Ok(Some((n as u64).to_string()))
                }
                Some(_) => Err(format!("{key} is a whole number, 0 to {most}")),
            }
        };
        let (decimals, angles) = (places("decimals", 6.0)?, places("angle_decimals", 4.0)?);
        let mut texts = vec![];
        for key in ["linear_text", "angle_text", "radius_text", "diameter_text"] {
            if let Some(v) = args.get(key).filter(|v| !v.is_null()) {
                let t = as_text(v, key)?;
                if !t.contains("{{dim") {
                    return Err(format!("{key} has {{{{dim}}}} in it, where the value goes").into());
                }
                texts.push((key, t));
            }
        }
        let vars = match args.get("variables").filter(|v| !v.is_null()) {
            None => Default::default(),
            Some(Value::Object(o)) => o.clone(),
            Some(_) => {
                return Err(super::Refusal::from(
                    "variables is {name: text}; null takes one away",
                ));
            }
        };
        let (drawing, ()) = self.drawing_step("Drawing Properties", |e| {
            let mut set = |prop: &str, value: &str| {
                set_property(
                    e,
                    &json!({ "target": "settings", "prop": prop, "value": value }),
                )
            };
            for (prop, value) in [
                ("standard", standard),
                ("projection", projection),
                ("units", units),
                ("precision", decimals.as_deref()),
                ("angle_precision", angles.as_deref()),
            ] {
                if let Some(v) = value {
                    set(prop, v).en()?;
                }
            }
            let mut wrong = Ok(());
            e.change("Drawing Properties", |d| {
                for (key, t) in &texts {
                    let _ = apply_field(d, &Field::DrawingText(key), t);
                }
                wrong = vars.iter().try_for_each(|(name, v)| variable(d, name, v));
            });
            wrong.en()
        })?;
        Ok(Did::Then(Box::new(move |s, _| {
            Ok(drawing_of(s, drawing).map_or(Value::Null, settings))
        })))
    }

    fn model_change_script(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let e = self
            .drawing()
            .ok_or(super::Refusal::from("Open a drawing first"))?;
        let model = self.model_said(e, args, "model")?;
        let link = e
            .drawing
            .model(model)
            .ok_or(super::Refusal::from("That model no longer exists"))?;
        let configuration = match args.get("configuration") {
            None => None,
            Some(v) => Some(configuration_of(link, v)?),
        };
        let properties = match args.get("properties").filter(|v| !v.is_null()) {
            None => vec![],
            Some(Value::Object(o)) => o
                .iter()
                .map(|(k, v)| {
                    if !cad_core::text_vars::is_name(k) {
                        return Err(format!(
                            "{k} cannot be a property's name: a letter, then letters, digits or _"
                        ));
                    }
                    as_text(v, k).map(|t| (k.clone(), t))
                })
                .collect::<Result<_, _>>()?,
            Some(_) => {
                return Err(super::Refusal::from(
                    "properties is {name: text}; null takes one away",
                ));
            }
        };
        let (drawing, model) = self.drawing_step("Model Property", |e| {
            let mut model = model;
            if let Some((id, name)) = configuration {
                let was: Vec<_> = e
                    .drawing
                    .views
                    .iter()
                    .filter(|v| v.model == model)
                    .map(|v| v.id)
                    .collect();
                e.set_model_configuration(model, id, name);
                // its views went to the link of that configuration
                model = was
                    .first()
                    .and_then(|v| e.drawing.view(*v))
                    .map(|v| v.model)
                    .or_else(|| {
                        e.drawing
                            .models
                            .iter()
                            .find(|m| m.id == model)
                            .map(|m| m.id)
                    })
                    .or_else(|| {
                        e.drawing
                            .models
                            .iter()
                            .rev()
                            .find(|m| m.configuration == id)
                            .map(|m| m.id)
                    })
                    .ok_or("That model no longer exists")?;
            }
            e.change("Model Property", |d| {
                for (key, t) in &properties {
                    let _ = apply_field(d, &Field::ModelProperty(model, key.clone()), t);
                }
            });
            Ok(model)
        })?;
        self.sync_part_names();
        Ok(Did::Then(Box::new(move |s, _| {
            let e = drawing_of(s, drawing).ok_or(("The drawing was closed".to_owned(), None))?;
            let all = models(s, e);
            let one = all
                .as_array()
                .into_iter()
                .flatten()
                .find(|m| m["id"] == json!(model.0))
                .cloned();
            Ok(one.unwrap_or(all))
        })))
    }
}

/// The configuration of a model's part by name: its id and name, none its
/// default.
pub(super) fn configuration_of(
    link: &cad_drawing::model::ModelLink,
    v: &Value,
) -> Result<(Option<cad_core::ids::ConfigurationId>, Option<String>), String> {
    let said = match v {
        Value::Null => return Ok((None, None)),
        Value::String(s) => s.trim(),
        _ => {
            return Err(format!(
                "configuration is a name, or null for {}'s default",
                link.label
            ));
        }
    };
    link.configurations
        .iter()
        .find(|c| c.name == said)
        .map(|c| (Some(c.id), Some(c.name.clone())))
        .ok_or_else(|| match link.configurations.len() {
            0 | 1 => format!("{} has one configuration", link.label),
            _ => format!(
                "{} has no configuration called {said}: {}",
                link.label,
                listed(link.configurations.iter().map(|c| c.name.clone()))
            ),
        })
}

/// A variable made, changed or taken away.
fn variable(d: &mut Drawing, name: &str, v: &Value) -> Result<(), super::Refusal> {
    let at = d.variables.iter().position(|x| x.name == name);
    if v.is_null() {
        let at = at.ok_or_else(|| {
            format!(
                "There is no variable called {name}: {}",
                listed(d.variables.iter().map(|x| x.name.clone()))
            )
        })?;
        d.variables.remove(at);
        return Ok(());
    }
    let value = as_text(v, name)?;
    let at = match at {
        Some(i) => i,
        None => {
            let i = d.variables.len();
            field(d, &Field::VariableName(i), name)?;
            i
        }
    };
    field(d, &Field::VariableValue(at), &value)
}

/// The drawing's own settings.
pub(super) fn settings(e: &DrawingEditor) -> Value {
    let s = &e.drawing.settings;
    json!({
        "standard": super::drawing::standard_word(s.standard),
        "projection": projection_word(s.projection),
        "units": s.units.suffix(),
        "decimals": s.precision,
        "angle_decimals": s.angle_precision,
        "linear_text": s.linear_text,
        "angle_text": s.angle_text,
        "radius_text": s.radius_text,
        "diameter_text": s.diameter_text,
        "variables": variables(e),
    })
}

/// The sheet as it is once what was asked is drawn.
fn sheet_after(drawing: crate::drawing_edit::DrawingId, id: SheetId) -> Did {
    Did::Then(Box::new(move |s, _| {
        Ok(drawing_of(s, drawing)
            .and_then(|e| sheet_whole(e, id))
            .unwrap_or(Value::Null))
    }))
}

/// The sheets, in order.
fn sheets_after(drawing: crate::drawing_edit::DrawingId) -> Did {
    Did::Then(Box::new(move |s, _| {
        Ok(drawing_of(s, drawing).map_or(Value::Null, |e| {
            e.drawing.sheets.iter().map(|x| sheet_row(e, x)).collect()
        }))
    }))
}

/// `drawing.names`: what `{{name}}` in a text comes to.
pub(super) fn names(e: &DrawingEditor, args: &Value) -> Result<Value, String> {
    let d = &e.drawing;
    let r = match args.get("view").filter(|v| !v.is_null()) {
        Some(_) => {
            let v = d
                .view(view_arg(e, args, "view")?)
                .ok_or("That view no longer exists")?;
            layout::view_resolver(d, v, &e.system)
        }
        None => {
            let s = d
                .sheet(sheet_arg(e, args, "sheet")?)
                .ok_or("That sheet no longer exists")?;
            layout::sheet_resolver(d, s, &e.system)
        }
    };
    Ok(Value::Array(
        r.suggest("")
            .into_iter()
            .map(|s| {
                let mut o = json!({ "name": s.name, "value": s.value, "of": s.source });
                if !s.description.is_empty() {
                    o["what"] = json!(s.description);
                }
                o
            })
            .collect(),
    ))
}
