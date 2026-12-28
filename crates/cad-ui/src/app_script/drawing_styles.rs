//! A drawing's styles, as the Styles tab lists, makes, changes and deletes
//! them. What takes one says so itself: view.change
//! line_style, hatch and edge_styles, dimension.change style, note.change
//! style, annotation.change line_style.

use super::drawing::{choice_arg, listed, or_list};
use super::drawing_read::near;
use super::*;
use crate::drawing_edit::DrawingEditor;
use cad_drawing::style::{self, StyleKind, Styles};

const KINDS: &[&str] = &["line", "hatch", "font", "dimension"];

fn kind_arg(args: &Value) -> Result<Option<StyleKind>, String> {
    Ok(choice_arg(args, "kind", KINDS)?.and_then(StyleKind::parse))
}

/// A style's own settings, as its file keeps them: only those it sets.
fn own(styles: &Styles, kind: StyleKind, name: &str) -> Option<Value> {
    fn find<T: serde::Serialize>(v: &[T], name: &str, key: impl Fn(&T) -> &str) -> Option<Value> {
        v.iter()
            .find(|x| key(x) == name)
            .and_then(|x| serde_json::to_value(x).ok())
    }
    match kind {
        StyleKind::Line => find(&styles.lines, name, |x| &x.name),
        StyleKind::Hatch => find(&styles.hatches, name, |x| &x.name),
        StyleKind::Font => find(&styles.fonts, name, |x| &x.name),
        StyleKind::Dimension => find(&styles.dims, name, |x| &x.name),
    }
}

/// What a style comes to, what it inherits filled in.
fn comes_to(styles: &Styles, kind: StyleKind, name: &str) -> Value {
    match kind {
        StyleKind::Line => {
            let l = styles.line(name);
            json!({
                "width": near(l.width),
                "line_type": serde_json::to_value(l.line_type).unwrap_or_default(),
                "dash_scale": near(l.dash_scale),
                "colour": l.color,
                "layer": l.layer,
                "export": l.export,
            })
        }
        StyleKind::Hatch => {
            let h = styles.hatch(name);
            json!({
                "pattern": serde_json::to_value(h.pattern).unwrap_or_default(),
                "angle": near(h.angle),
                "spacing": near(h.spacing),
                "line": h.line,
                "alternate_angle": near(h.alternate_angle),
            })
        }
        StyleKind::Font => {
            let f = styles.font(name);
            json!({
                "height": near(f.height),
                "width_factor": near(f.width_factor),
                "case": serde_json::to_value(f.case).unwrap_or_default(),
                "embed": f.embed,
            })
        }
        StyleKind::Dimension => {
            let d = styles.dim(name);
            json!({
                "text_height": near(d.text_height),
                "arrow": serde_json::to_value(d.arrow).unwrap_or_default(),
                "arrow_length": near(d.arrow_length),
                "arrow_width": near(d.arrow_width),
                "gap": near(d.gap),
                "overshoot": near(d.overshoot),
                "precision": d.precision,
                "trim_zeros": d.trim_zeros,
                "line": d.line,
            })
        }
    }
}

fn row(e: &DrawingEditor, kind: StyleKind, name: &str) -> Value {
    let st = &e.drawing.styles;
    let mut o = own(st, kind, name).unwrap_or_else(|| json!({ "name": name }));
    if let Some(m) = o.as_object_mut() {
        if let Some(c) = m.remove("color") {
            m.insert("colour".into(), c);
        }
        let n = m.remove("name").unwrap_or_default();
        m.insert("style".into(), n);
        m.insert("kind".into(), json!(kind.arg()));
    }
    if Styles::is_builtin(e.drawing.settings.standard, kind, name) {
        o["standard"] = json!(true);
    }
    if kind == StyleKind::Dimension && st.dim_default == name {
        o["default"] = json!(true);
    }
    o["comes_to"] = comes_to(st, kind, name);
    o
}

/// `style.list`.
pub(super) fn list(e: &DrawingEditor, args: &Value) -> Result<Value, String> {
    let kinds = match kind_arg(args)? {
        Some(k) => vec![k],
        None => StyleKind::ALL.to_vec(),
    };
    Ok(Value::Array(
        kinds
            .into_iter()
            .flat_map(|k| {
                e.drawing
                    .styles
                    .entries(k)
                    .into_iter()
                    .map(move |(n, _)| (k, n))
            })
            .map(|(k, n)| row(e, k, &n))
            .collect(),
    ))
}

/// The style `args` names, of its kind.
fn style_arg(e: &DrawingEditor, args: &Value) -> Result<(StyleKind, String), String> {
    let name = super::change::text(args, "style").ok_or("style is a style's name (style.list)")?;
    let kinds: Vec<StyleKind> = match kind_arg(args)? {
        Some(k) => vec![k],
        None => StyleKind::ALL
            .into_iter()
            .filter(|k| e.drawing.styles.has(*k, name))
            .collect(),
    };
    match kinds.as_slice() {
        [k] if e.drawing.styles.has(*k, name) => Ok((*k, name.to_owned())),
        [k] => Err(format!(
            "There is no {} called {name}: {}",
            k.noun(),
            listed(e.drawing.styles.entries(*k).into_iter().map(|x| x.0))
        )),
        [] => Err(format!(
            "There is no style called {name}: style.list says what there is"
        )),
        _ => Err(format!(
            "Styles of several kinds are called {name}: say which by kind ({})",
            or_list(KINDS)
        )),
    }
}

/// `fields` merged into style `name`'s own settings; a field set to null
/// goes back to what it inherits.
fn merged(
    styles: &mut Styles,
    kind: StyleKind,
    name: &str,
    fields: &serde_json::Map<String, Value>,
) -> Result<(), super::Refusal> {
    fn merge<T: serde::Serialize + serde::de::DeserializeOwned>(
        v: &mut [T],
        name: &str,
        key: impl Fn(&T) -> &str,
        fields: &serde_json::Map<String, Value>,
        allowed: &[&str],
    ) -> Result<(), super::Refusal> {
        let x = v
            .iter_mut()
            .find(|x| key(x) == name)
            .ok_or(super::Refusal::from("That style is gone"))?;
        let mut o = serde_json::to_value(&*x).map_err(|e| e.to_string())?;
        for (k, val) in fields {
            // its file says color; a script says colour
            let k = &match k.as_str() {
                "colour" => "color".to_owned(),
                k => k.to_owned(),
            };
            if !allowed.contains(&k.as_str()) {
                return Err(format!("Its settings are {}, not {k}", or_list(allowed)).into());
            }
            match val {
                Value::Null => {
                    o.as_object_mut().map(|m| m.remove(k));
                }
                v => o[k] = v.clone(),
            }
        }
        *x = serde_json::from_value(o).map_err(|e| {
            // which setting, and what it takes, in words
            let e = e.to_string();
            let what = if e.contains("expected f64") {
                "a number".to_owned()
            } else if e.contains("expected u8") {
                "a whole number".to_owned()
            } else if e.contains("expected a boolean") {
                "true or false".to_owned()
            } else if let Some((_, one_of)) = e.split_once("expected one of ") {
                format!("one of {}", one_of.replace('`', ""))
            } else {
                e.split(" at line").next().unwrap_or_default().to_owned()
            };
            let which: Vec<&str> = fields.keys().map(String::as_str).collect();
            format!(
                "{} takes {what} (style.list's comes_to shows each)",
                which.join(" or ")
            )
        })?;
        Ok(())
    }
    match kind {
        StyleKind::Line => merge(
            &mut styles.lines,
            name,
            |x| &x.name,
            fields,
            &[
                "based_on",
                "colour",
                "color",
                "width",
                "line_type",
                "dash_scale",
                "layer",
                "no_export",
            ],
        ),
        StyleKind::Hatch => merge(
            &mut styles.hatches,
            name,
            |x| &x.name,
            fields,
            &[
                "based_on",
                "pattern",
                "angle",
                "spacing",
                "line",
                "alternate_angle",
                "material",
            ],
        ),
        StyleKind::Font => merge(
            &mut styles.fonts,
            name,
            |x| &x.name,
            fields,
            &["based_on", "height", "width_factor", "case", "embed"],
        ),
        StyleKind::Dimension => merge(
            &mut styles.dims,
            name,
            |x| &x.name,
            fields,
            &[
                "based_on",
                "text_height",
                "arrow",
                "arrow_length",
                "arrow_width",
                "gap",
                "overshoot",
                "precision",
                "trim_zeros",
                "line",
            ],
        ),
    }
}

impl AppState {
    pub(super) fn drawing_styles(
        &mut self,
        action: &str,
        args: &Value,
    ) -> Result<Did, super::Refusal> {
        let e = self
            .drawing()
            .ok_or(super::Refusal::from("Open a drawing first"))?;
        let standard = e.drawing.settings.standard;
        let (label, kind, name) = match action {
            "style.make" => {
                let kind = kind_arg(args)?.ok_or_else(|| format!("kind is {}", or_list(KINDS)))?;
                let copy = super::change::text(args, "copy_of").map(str::to_owned);
                let base = super::change::text(args, "based_on").map(str::to_owned);
                for n in copy.iter().chain(&base) {
                    if !e.drawing.styles.has(kind, n) {
                        return Err(format!(
                            "There is no {} called {n}: {}",
                            kind.noun(),
                            listed(e.drawing.styles.entries(kind).into_iter().map(|x| x.0))
                        )
                        .into());
                    }
                }
                let name = super::change::text(args, "name").map(str::to_owned);
                if let Some(n) = &name
                    && e.drawing.styles.has(kind, n)
                {
                    return Err(format!("There is a {} called {n} already", kind.noun()).into());
                }
                let label = if copy.is_some() {
                    "Duplicate Style"
                } else {
                    "New Style"
                };
                let fields = match args.get("settings") {
                    None | Some(Value::Null) => None,
                    Some(Value::Object(o)) => Some(o.clone()),
                    Some(_) => {
                        return Err(super::Refusal::from(
                            "settings is {setting: value}: style.list's comes_to shows what a style has",
                        ));
                    }
                };
                // made, named and set as one step: a setting refused leaves nothing
                let (_, made) = self.drawing_step(label, |e| {
                    let mut made = String::new();
                    let mut wrong = None;
                    e.change(label, |d| {
                        made = match &copy {
                            Some(c) => {
                                let n = d.styles.free_name(kind, &format!("{c} copy"));
                                if let Some(mut o) = own(&d.styles, kind, c) {
                                    o["name"] = json!(n);
                                    let fields = o.as_object().cloned().unwrap_or_default();
                                    let fresh = d.styles.add(kind, None, None);
                                    let _ = d.rename_style(kind, &fresh, &n);
                                    let mut f = fields;
                                    f.remove("name");
                                    f.remove("folder");
                                    if let Err(why) = merged(&mut d.styles, kind, &n, &f) {
                                        wrong = Some(why);
                                    }
                                }
                                n
                            }
                            None => d.styles.add(kind, base.as_deref(), None),
                        };
                        if let Some(n) = &name
                            && let Err(why) = d.rename_style(kind, &made, n)
                        {
                            wrong = Some(super::Refusal::from(why.text()));
                        }
                        let called = name.clone().unwrap_or_else(|| made.clone());
                        if wrong.is_none()
                            && let Some(f) = &fields
                            && let Err(why) = merged(&mut d.styles, kind, &called, f)
                        {
                            wrong = Some(why);
                        }
                    });
                    if let Some(why) = wrong {
                        return Err(why.english());
                    }
                    Ok(name.clone().unwrap_or(made))
                })?;
                (label, kind, made)
            }
            "style.change" => {
                let (kind, mut name) = style_arg(e, args)?;
                let fields = match args.get("settings") {
                    None | Some(Value::Null) => serde_json::Map::new(),
                    Some(Value::Object(o)) => o.clone(),
                    Some(_) => {
                        return Err(super::Refusal::from(
                            "settings is {setting: value}: style.list says what a style has",
                        ));
                    }
                };
                let rename = super::change::text(args, "name").map(str::to_owned);
                let default = super::drawing::switch_arg(args, "default")?;
                if default.is_some() && kind != StyleKind::Dimension {
                    return Err(super::Refusal::from(
                        "default is of dimension styles: the one new dimensions take",
                    ));
                }
                self.drawing_step("Edit Style", |e| {
                    let mut wrong = None;
                    e.change("Edit Style", |d| {
                        if !fields.is_empty() {
                            wrong = merged(&mut d.styles, kind, &name, &fields).err();
                        }
                        if wrong.is_none()
                            && let Some(n) = &rename
                            && let Err(why) = d.rename_style(kind, &name, n)
                        {
                            wrong = Some(super::Refusal::from(why.text()));
                        }
                        if default == Some(true) {
                            d.styles.dim_default = rename.clone().unwrap_or_else(|| name.clone());
                        }
                    });
                    wrong.map_or(Ok(()), |w: super::Refusal| Err(w.english()))
                })?;
                if let Some(n) = rename {
                    name = n;
                }
                ("Edit Style", kind, name)
            }
            "style.delete" => {
                let (kind, name) = style_arg(e, args)?;
                if Styles::is_builtin(standard, kind, &name) {
                    return Err(format!(
                        "{name} is one of the standard's styles; it can be changed, not deleted"
                    )
                    .into());
                }
                self.drawing_step("Delete Style", |e| {
                    e.change("Delete Style", |d| {
                        d.clear_style(kind, &name);
                        let st = &mut d.styles;
                        match kind {
                            StyleKind::Line => st.lines.retain(|x| x.name != name),
                            StyleKind::Hatch => st.hatches.retain(|x| x.name != name),
                            StyleKind::Font => st.fonts.retain(|x| x.name != name),
                            StyleKind::Dimension => st.dims.retain(|x| x.name != name),
                        }
                    });
                    Ok(())
                })?;
                return Ok(Did::Done(json!({ "deleted": name })));
            }
            _ => return Err(format!("{action} is not built yet").into()),
        };
        let _ = (label, style::role::TEXT);
        let e = self
            .drawing()
            .ok_or(super::Refusal::from("The drawing was closed"))?;
        Ok(Did::Done(row(e, kind, &name)))
    }
}
