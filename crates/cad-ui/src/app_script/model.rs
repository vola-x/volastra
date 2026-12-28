//! What a script changes of a part or an assembly that is no feature, run on
//! the engine as features are (`change`): its variables, configurations and
//! properties, and its bodies' names. And what it reads there: a feature
//! whole, distances and masses.

use super::assembly::called;
use super::change::{Ctx, Done, names, need, text};
use super::*;
use cad_core::document::{Configuration, ConfigurationStatus};
use cad_core::ids::ConfigurationId;
use cad_core::properties::PropertyState;
use cad_kernel::KernelClient;
use cad_protocol::evaluate::{
    DistanceParams, InterferencesParams, MassPropertiesParams, PerformanceParams,
};
use cad_protocol::methods::configuration as pc;
use cad_protocol::methods::feature::OptValue;
use cad_protocol::methods::part::{BodyChange, SetBodiesParams};
use cad_protocol::methods::{property as pp, variable as pv};
use cad_script::elements::Kind;
use serde_json::Map;

/// A document's own configurations.
pub(super) fn configurations(tree: &DocumentState) -> &[Configuration] {
    match (&tree.part, &tree.assembly) {
        (Some(p), _) => &p.configurations,
        (_, Some(a)) => &a.configurations,
        _ => &[],
    }
}

pub(super) fn properties(tree: &DocumentState) -> &[PropertyState] {
    match (&tree.part, &tree.assembly) {
        (Some(p), _) => &p.properties,
        (_, Some(a)) => &a.properties,
        _ => &[],
    }
}

/// A configuration, as a script reads it.
pub(super) fn configuration_said(c: &Configuration) -> Value {
    let mut o = Map::new();
    o.insert("name".into(), json!(c.name));
    if c.default {
        o.insert("default".into(), json!(true));
    }
    if c.showing {
        o.insert("showing".into(), json!(true));
    }
    if let Some(s) = c.status {
        o.insert("status".into(), json!(status_word(s)));
    }
    Value::Object(o)
}

fn status_word(s: ConfigurationStatus) -> &'static str {
    match s {
        ConfigurationStatus::Built => "built",
        ConfigurationStatus::OutOfDate => "out of date",
        ConfigurationStatus::Fails => "fails",
    }
}

/// A property, as a script reads it.
pub(super) fn property_said(p: &PropertyState) -> Value {
    let mut o = Map::new();
    o.insert("name".into(), json!(p.property.name));
    o.insert("key".into(), json!(p.property.key));
    o.insert("value".into(), json!(p.here));
    if p.shown != p.here {
        o.insert("shown".into(), json!(p.shown));
    }
    if p.varies {
        o.insert("varies".into(), json!(true));
    }
    if p.property.required {
        o.insert("required".into(), json!(true));
    }
    if !p.problems.is_empty() {
        o.insert("problems".into(), json!(p.problems));
    }
    Value::Object(o)
}

/// A value as a variable or a property keeps it: what was typed.
fn typed(v: &Value) -> Done<String> {
    match v {
        Value::String(s) => Ok(s.trim().to_owned()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(on) => Ok(if *on { "Yes" } else { "No" }.into()),
        v => Err(format!("{v} is not a value").into()),
    }
}

impl Ctx {
    pub(super) fn configuration(&self, said: &str) -> Done<&Configuration> {
        let list = configurations(&self.tree);
        list.iter()
            .find(|c| c.name.eq_ignore_ascii_case(said.trim()))
            .ok_or_else(|| {
                if list.is_empty() {
                    format!("{} has one configuration", self.tree.label).into()
                } else {
                    format!(
                        "There is no configuration called {said}: {}",
                        list.iter()
                            .map(|c| c.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                    .into()
                }
            })
    }

    fn property(&self, said: &str) -> Done<&PropertyState> {
        let said = said.trim();
        properties(&self.tree)
            .iter()
            .find(|p| p.property.name.eq_ignore_ascii_case(said) || p.property.key == said)
            .ok_or_else(|| {
                format!(
                    "There is no property called {said}: {}",
                    properties(&self.tree)
                        .iter()
                        .map(|p| p.property.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
                .into()
            })
    }

    /// What a configuration can leave out: features, components, mates.
    fn left_out(&self, said: &str) -> Done<ObjectName> {
        if self.tree.assembly.is_some() {
            return match self.component(said) {
                Ok(c) => Ok(c.name.clone()),
                Err(e) => self.mate(said).map(|m| m.name.clone()).map_err(|_| e),
            };
        }
        self.feature(said)
    }
}

/// A variable, as a script reads it.
pub(super) fn variables_said(tree: &DocumentState) -> Value {
    Value::Array(
        tree.variables()
            .iter()
            .map(|v| {
                let mut o = Map::new();
                o.insert("name".into(), json!(v.name));
                o.insert("expression".into(), json!(v.expression));
                o.insert("value".into(), json!(v.value));
                if let Some(e) = &v.error {
                    o.insert("error".into(), json!(e));
                }
                if v.varies {
                    o.insert("varies".into(), json!(true));
                }
                Value::Object(o)
            })
            .collect(),
    )
}

/// What fails in a part, answered with what changed it.
fn with_failing(mut o: Map<String, Value>, tree: &DocumentState) -> Value {
    let failed = super::change::failing(tree);
    if !failed.is_empty() {
        o.insert("failing".into(), Value::Array(failed));
    }
    Value::Object(o)
}

/// Runs a change in the transaction open round it; `None`: not one of these.
pub(super) async fn run(
    k: &KernelClient,
    ctx: &Ctx,
    action: &str,
    args: &Value,
) -> Option<Done<Value>> {
    Some(match action {
        "variable.set" => variable_set(k, ctx, args).await,
        "variable.delete" => variable_delete(k, ctx, args).await,
        "configuration.make" => configuration_make(k, ctx, args).await,
        "configuration.change" => configuration_change(k, ctx, args).await,
        "configuration.delete" => configuration_delete(k, ctx, args).await,
        "configuration.show" => configuration_show(k, ctx, args).await,
        "property.set" => property_set(k, ctx, args).await,
        "property.make" => property_make(k, ctx, args).await,
        "property.delete" => property_delete(k, ctx, args).await,
        "body.rename" => body_rename(k, ctx, args).await,
        _ => return None,
    })
}

async fn variable_set(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let name = need(args, "name")?;
    let mut called = name.to_owned();
    if let Some(to) = text(args, "rename") {
        k.variable_rename(pv::RenameParams {
            doc: ctx.doc,
            from: name.to_owned(),
            to: to.to_owned(),
        })
        .await?;
        called = to.to_owned();
    }
    let value = args.get("value").filter(|v| !v.is_null());
    let tree = k
        .variable_set(pv::SetParams {
            doc: ctx.doc,
            name: called.clone(),
            expression: value.map(typed).transpose()?,
            comment: text(args, "comment").map(str::to_owned),
        })
        .await?;
    let v = tree
        .variables()
        .iter()
        .find(|v| v.name == called)
        .ok_or("The variable is not there")?;
    if let Some(e) = &v.error {
        return Err(format!("{called}: {e}").into());
    }
    let mut o = Map::new();
    o.insert("name".into(), json!(v.name));
    o.insert("expression".into(), json!(v.expression));
    o.insert("value".into(), json!(v.value));
    Ok(with_failing(o, &tree))
}

async fn variable_delete(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let list = names(args.get("names"))?;
    let mut tree = None;
    for name in &list {
        tree = Some(
            k.variable_delete(pv::DeleteParams {
                doc: ctx.doc,
                name: name.clone(),
            })
            .await?,
        );
    }
    let tree = tree.ok_or("Which variables?")?;
    Ok(variables_said(&tree))
}

/// What the arguments set in the configuration `id`.
async fn configuration_set(
    k: &KernelClient,
    ctx: &Ctx,
    id: ConfigurationId,
    args: &Value,
) -> Done<()> {
    if let Some(values) = args.get("values").filter(|v| !v.is_null()) {
        let o = values
            .as_object()
            .ok_or("values is {\"<variable>\": value}")?;
        for (name, v) in o {
            let var = ctx
                .tree
                .variables()
                .iter()
                .find(|v| &v.name == name)
                .ok_or_else(|| format!("No variable is called {name}"))?;
            if !var.varies {
                k.configuration_vary(pc::VaryParams {
                    doc: ctx.doc,
                    variable: name.clone(),
                    varies: true,
                })
                .await?;
            }
            k.configuration_set_value(pc::SetValueParams {
                doc: ctx.doc,
                id,
                variable: name.clone(),
                expression: typed(v)?,
            })
            .await?;
        }
    }
    for (key, left_out) in [("leave_out", true), ("put_back", false)] {
        let features = names(args.get(key))?
            .iter()
            .map(|n| ctx.left_out(n))
            .collect::<Done<Vec<_>>>()?;
        if !features.is_empty() {
            k.configuration_leave_out(pc::LeaveOutParams {
                doc: ctx.doc,
                id,
                features,
                left_out,
            })
            .await?;
        }
    }
    if let Some(v) = args.get("materials").filter(|v| !v.is_null()) {
        let o = v.as_object().ok_or("materials is {\"<body>\": material}")?;
        for (body, m) in o {
            k.configuration_set_material(pc::SetMaterialParams {
                doc: ctx.doc,
                id,
                body: ctx.body(body)?.id.clone(),
                material: m.as_str().map(str::to_owned),
                step: None,
            })
            .await?;
        }
    }
    if let Some(v) = args.get("properties").filter(|v| !v.is_null()) {
        let o = v
            .as_object()
            .ok_or("properties is {\"<property>\": value}")?;
        for (name, v) in o {
            k.configuration_set_property(pc::SetPropertyParams {
                doc: ctx.doc,
                id,
                property: ctx.property(name)?.property.key.clone(),
                value: if v.is_null() {
                    String::new()
                } else {
                    typed(v)?
                },
            })
            .await?;
        }
    }
    Ok(())
}

/// The configurations there are, answered for a change to them.
async fn configurations_said(k: &KernelClient, ctx: &Ctx) -> Done<Value> {
    let tree = k.doc_tree(ctx.doc).await?;
    let mut o = Map::new();
    o.insert(
        "configurations".into(),
        Value::Array(
            configurations(&tree)
                .iter()
                .map(configuration_said)
                .collect(),
        ),
    );
    Ok(with_failing(o, &tree))
}

async fn configuration_make(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let name = need(args, "name")?;
    if configurations(&ctx.tree)
        .iter()
        .any(|c| c.name.eq_ignore_ascii_case(name))
    {
        return Err(format!("There is a configuration called {name} already").into());
    }
    let was = configurations(&ctx.tree)
        .iter()
        .find(|c| c.showing)
        .map(|c| c.id);
    let tree = k
        .configuration_add(pc::AddParams {
            doc: ctx.doc,
            name: name.to_owned(),
        })
        .await?;
    let all = configurations(&tree);
    let id = all
        .iter()
        .find(|c| c.name == name)
        .map(|c| c.id)
        .ok_or("The configuration is not there")?;
    // the one there was, which had no name until there were two
    let was = was.or_else(|| all.iter().find(|c| c.id != id).map(|c| c.id));
    configuration_set(k, ctx, id, args).await?;
    if args.get("show").and_then(Value::as_bool) == Some(false)
        && let Some(was) = was
    {
        k.configuration_show(pc::IdParams {
            doc: ctx.doc,
            id: was,
        })
        .await?;
    }
    configurations_said(k, ctx).await
}

async fn configuration_change(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let id = ctx.configuration(need(args, "configuration")?)?.id;
    if let Some(name) = text(args, "name") {
        k.configuration_rename(pc::RenameParams {
            doc: ctx.doc,
            id,
            name: name.to_owned(),
        })
        .await?;
    }
    if args.get("default").and_then(Value::as_bool) == Some(true) {
        k.configuration_set_default(pc::IdParams { doc: ctx.doc, id })
            .await?;
    }
    configuration_set(k, ctx, id, args).await?;
    configurations_said(k, ctx).await
}

async fn configuration_delete(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let c = ctx.configuration(need(args, "configuration")?)?;
    if c.default {
        return Err(
            "The default configuration cannot be deleted. Make another the default first.".into(),
        );
    }
    let users = ctx
        .users
        .iter()
        .find(|u| u.id == c.id)
        .cloned()
        .unwrap_or_default();
    // in the PDM one something uses is not deleted, as the app refuses it
    if !users.pdm.is_empty() {
        return Err(format!(
            "{} is used in {}: point {} at another configuration first",
            c.name,
            users.pdm.join(", "),
            if users.pdm.len() == 1 { "it" } else { "them" }
        )
        .into());
    }
    k.configuration_delete(pc::IdParams {
        doc: ctx.doc,
        id: c.id,
    })
    .await?;
    let mut said = configurations_said(k, ctx).await?;
    // outside the PDM what used it shows the part's default and says it is
    // missing: said, not left to be found
    if !users.open.is_empty() {
        said["note"] = json!(format!(
            "{} used {}: {} now the part's default, and says {} missing until component.configuration picks another",
            users.open.join(", "),
            c.name,
            if users.open.len() == 1 {
                "it is"
            } else {
                "they are"
            },
            c.name,
        ));
    }
    Ok(said)
}

async fn configuration_show(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let c = ctx.configuration(need(args, "configuration")?)?;
    if !c.showing {
        k.configuration_show(pc::IdParams {
            doc: ctx.doc,
            id: c.id,
        })
        .await?;
    }
    configurations_said(k, ctx).await
}

async fn property_set(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let key = ctx.property(need(args, "name")?)?.property.key.clone();
    let v = args.get("value").ok_or("value is a text")?;
    let value = if v.is_null() {
        String::new()
    } else {
        typed(v)?
    };
    let tree = match text(args, "configuration") {
        Some(c) => {
            let id = ctx.configuration(c)?.id;
            k.configuration_set_property(pc::SetPropertyParams {
                doc: ctx.doc,
                id,
                property: key.clone(),
                value,
            })
            .await?
        }
        None => {
            k.property_set(pp::SetParams {
                doc: ctx.doc,
                key: key.clone(),
                value,
            })
            .await?
        }
    };
    Ok(properties(&tree)
        .iter()
        .find(|p| p.property.key == key)
        .map_or(Value::Null, property_said))
}

async fn property_make(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let name = need(args, "name")?;
    let kind = match args.get("kind").filter(|v| !v.is_null()) {
        None => Default::default(),
        Some(Value::String(s)) => match s.as_str() {
            "text" => cad_core::properties::Kind::Text,
            "number" => cad_core::properties::Kind::Number {
                unit: text(args, "unit").unwrap_or_default().to_owned(),
            },
            "choice" => cad_core::properties::Kind::Choice {
                choices: names(args.get("choices"))?,
            },
            "yes_no" => cad_core::properties::Kind::YesNo,
            s => return Err(format!("kind is text, number, choice or yes_no, not {s}").into()),
        },
        Some(v) => return Err(format!("{v} is no kind").into()),
    };
    let mut tree = k
        .property_add(pp::AddParams {
            doc: ctx.doc,
            name: name.to_owned(),
            kind,
            required: args.get("required").and_then(Value::as_bool) == Some(true),
            starts: String::new(),
        })
        .await?;
    let key = properties(&tree)
        .iter()
        .rfind(|p| p.property.name == name)
        .map(|p| p.property.key.clone())
        .ok_or("The property is not there")?;
    if let Some(v) = args.get("value").filter(|v| !v.is_null()) {
        tree = k
            .property_set(pp::SetParams {
                doc: ctx.doc,
                key: key.clone(),
                value: typed(v)?,
            })
            .await?;
    }
    Ok(properties(&tree)
        .iter()
        .find(|p| p.property.key == key)
        .map_or(Value::Null, property_said))
}

async fn property_delete(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let key = ctx.property(need(args, "name")?)?.property.key.clone();
    k.property_delete(pp::KeyParams { doc: ctx.doc, key })
        .await?;
    Ok(Value::Null)
}

async fn body_rename(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let b = ctx.body(need(args, "body")?)?;
    let name = text(args, "name").map(str::trim).filter(|n| !n.is_empty());
    // two bodies of one name can then be named by neither
    if let Some(n) = name
        && let Some(other) = ctx
            .tree
            .part
            .iter()
            .flat_map(|p| &p.bodies)
            .find(|o| o.id != b.id && o.label.eq_ignore_ascii_case(n))
    {
        return Err(format!(
            "Another body is called {}: give {} a name of its own",
            other.label, b.label
        )
        .into());
    }
    let tree = k
        .part_set_bodies(SetBodiesParams {
            doc: ctx.doc,
            bodies: vec![b.name.clone()],
            change: BodyChange::Label(name.map(str::to_owned)),
            part: false,
            step: None,
        })
        .await?;
    let mut o = Map::new();
    o.insert(
        "bodies".into(),
        json!(
            tree.part
                .iter()
                .flat_map(|p| &p.bodies)
                .map(|b| &b.label)
                .collect::<Vec<_>>()
        ),
    );
    // a piece named takes its number from the others, which say what they
    // are called now
    super::change::bodies_became(&ctx.tree, &tree, &mut o);
    Ok(Value::Object(o))
}

// ------------------------------------------------------------------- reads

/// What varies with the configurations, as the Configuration table has it.
pub(super) async fn configuration_table(k: &KernelClient, ctx: &Ctx) -> Done<Value> {
    let t = k
        .configuration_table(pc::TableParams {
            doc: ctx.doc,
            configurations: vec![],
        })
        .await?;
    let list = configurations(&ctx.tree);
    let mut out = vec![];
    for (i, id) in t.configurations.iter().enumerate() {
        let mut o = Map::new();
        let c = list.iter().find(|c| &c.id == id);
        o.insert("name".into(), json!(c.map(|c| c.name.as_str())));
        if c.is_some_and(|c| c.default) {
            o.insert("default".into(), json!(true));
        }
        if c.is_some_and(|c| c.showing) {
            o.insert("showing".into(), json!(true));
        }
        if let Some(s) = t.statuses.get(i) {
            o.insert("status".into(), json!(status_word(*s)));
        }
        let values: Map<String, Value> = t
            .variables
            .iter()
            .filter_map(|r| {
                let c = r.cells.get(i)?;
                Some((
                    r.name.clone(),
                    json!({ "expression": c.expression, "value": c.value }),
                ))
            })
            .collect();
        if !values.is_empty() {
            o.insert("values".into(), Value::Object(values));
        }
        let left: Vec<&String> = t
            .features
            .iter()
            .filter(|r| r.left_out.get(i) == Some(&true))
            .map(|r| &r.label)
            .collect();
        if !left.is_empty() {
            o.insert("left_out".into(), json!(left));
        }
        // by name
        let named = |m: &Option<String>| {
            m.as_deref().map(|m| {
                ctx.looks
                    .name_of(cad_core::materials::LookKind::Material, m)
                    .unwrap_or(m)
                    .to_owned()
            })
        };
        let materials: Map<String, Value> = t
            .materials
            .iter()
            .filter_map(|r| Some((r.label.clone(), json!(named(r.cells.get(i)?)))))
            .collect();
        if !materials.is_empty() {
            o.insert("materials".into(), Value::Object(materials));
        }
        let properties: Map<String, Value> = t
            .properties
            .iter()
            .filter_map(|r| {
                let v = r.cells.get(i)?;
                (!v.is_empty()).then(|| (r.property.clone(), json!(v)))
            })
            .collect();
        if !properties.is_empty() {
            o.insert("properties".into(), Value::Object(properties));
        }
        out.push(Value::Object(o));
    }
    Ok(Value::Array(out))
}

/// A feature, as it is made and as a script would make it.
pub(super) async fn feature_get(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let said = need(args, "feature")?;
    if let Some(body) = super::change::noted_body(ctx, said)? {
        // Freeform: the tool that made it, put back and read, then taken
        // away again with nothing changed
        k.transaction_begin(ctx.doc, cad_words::StepName::plain("Read"))
            .await?;
        let read = async {
            let remade = k.part_remake(ctx.doc, body.id.clone()).await?;
            let tree = k.doc_tree(ctx.doc).await?;
            let remade_ctx = Ctx::new(ctx.doc, tree, ctx.mesh);
            feature_read(k, &remade_ctx, remade.feature).await
        }
        .await;
        let _ = k.transaction_abort(ctx.doc).await;
        let mut out = read?;
        out["feature"] = json!(body.label);
        return Ok(out);
    }
    let feature = ctx.feature(said)?;
    feature_read(k, ctx, feature).await
}

/// A feature, with what it was made from, as feature.get says it.
async fn feature_read(k: &KernelClient, ctx: &Ctx, feature: ObjectName) -> Done<Value> {
    let got = k
        .feature_get(pfeature::GetParams {
            doc: ctx.doc,
            feature: feature.clone(),
        })
        .await?;
    let mut o = Map::new();
    o.insert("feature".into(), json!(got.label));
    let Some(call) = &got.call else {
        o.insert(
            "note".into(),
            json!("It cannot be changed by a script: its tool has no inputs to name"),
        );
        return Ok(Value::Object(o));
    };
    o.insert(
        "tool".into(),
        json!(call.tool.strip_prefix("feature.").unwrap_or(&call.tool)),
    );
    for (id, picks) in &call.inputs {
        let said: Vec<Value> = picks
            .iter()
            .map(|p| {
                let owner = ctx.called(&p.object);
                // a point alone, where its input takes those
                if let Some(at) = p.at.filter(|_| super::change::is_place(id)) {
                    return json!(at);
                }
                // a pattern's copy, by its number as a script names one
                if let Some((i, j)) = p
                    .element
                    .as_str()
                    .split_once(',')
                    .and_then(|(i, j)| Some((i.parse::<u64>().ok()?, j.parse::<u64>().ok()?)))
                    .filter(|_| p.object.as_str().is_empty())
                {
                    return match j {
                        0 => json!(i + 1),
                        _ => json!([i + 1, j + 1]),
                    };
                }
                // more than its name says it: as a pick says it
                if p.inside.is_some()
                    || p.at.is_some()
                    || p.choice.is_some()
                    || p.joined.is_some()
                    || p.other_face
                {
                    let mut o = match serde_json::to_value(p) {
                        Ok(Value::Object(o)) => o,
                        _ => Map::new(),
                    };
                    match ctx.is_part(&p.object) {
                        true => o.remove("object"),
                        false => o.insert("object".into(), json!(owner)),
                    };
                    return Value::Object(o);
                }
                json!(match p.element.as_str() {
                    // a body, as the part before the feature calls it: what a
                    // change of it names it by
                    "" => got
                        .refs
                        .iter()
                        .chain(&got.only)
                        .filter(|r| r.element.element.as_str().is_empty())
                        .find(|r| r.element.object == p.object)
                        .and_then(|r| r.label.clone())
                        .unwrap_or(owner),
                    e if ctx.is_part(&p.object) => e.to_owned(),
                    e => format!("{owner}:{}", super::change::element_said(e)),
                })
            })
            .collect();
        o.insert(id.clone(), json!(said));
    }
    for (id, v) in &call.params {
        o.insert(
            id.clone(),
            match got.expressions.get(id) {
                Some(e) => json!({ "expression": e, "value": v }),
                None => json!(v),
            },
        );
    }
    for (id, v) in &call.options {
        // its value says it is on
        if o.contains_key(id) {
            continue;
        }
        o.insert(
            id.clone(),
            match v {
                OptValue::Switch(on) => json!(on),
                OptValue::Choice(c) => json!(c),
            },
        );
    }
    let rows = super::came_to::rows_of(ctx, &got.refs);
    if !rows.is_empty() {
        o.insert("came_to".into(), Value::Array(rows));
    }
    Ok(Value::Object(o))
}

/// What is measured: an element, a body whole, or an element of a curve.
enum Measured {
    Element(Box<cad_script::elements::Found>),
    Body(cad_core::document::Body),
    /// An edge or a vertex of a curve (a Projected Curve's), its own.
    Curve(ObjectName, Box<cad_script::elements::Found>),
}

impl Measured {
    fn said(&self, ctx: &Ctx) -> Value {
        match self {
            Measured::Element(f) => cad_script::elements::describe(f, &|n| ctx.called(n)),
            Measured::Body(b) => json!(b.label),
            Measured::Curve(c, f) => {
                let mut v = cad_script::elements::describe(f, &|n| ctx.called(n));
                if let Some(o) = v.as_object_mut() {
                    on_curve(o, &ctx.called(c));
                }
                v
            }
        }
    }

    /// As the engine measures from it: its object and its element.
    fn named(&self, part: &ObjectName) -> (ObjectName, ElementName) {
        match self {
            Measured::Element(f) => (part.clone(), f.candidate.element.clone()),
            Measured::Body(b) => (b.id.clone(), ElementName(String::new())),
            Measured::Curve(c, f) => (c.clone(), f.candidate.element.clone()),
        }
    }
}

/// An element of curve `label` as a script reads it: named `Label:Edge1`,
/// as a pick names it, and said to be of that curve.
pub(super) fn on_curve(o: &mut Map<String, Value>, label: &str) {
    if let Some(e) = o.get("element").and_then(Value::as_str) {
        let named = format!("{label}:{e}");
        o.insert("element".into(), json!(named));
    }
    o.remove("body");
    o.insert("curve".into(), json!(label));
}

/// What is measured: one element or body, or the distance between two.
pub(super) async fn measure(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let object = ctx.part_name()?;
    let pick = async |key: &str| -> Done<Option<Measured>> {
        let Some(v) = args.get(key).filter(|v| !v.is_null()) else {
            return Ok(None);
        };
        let find = match v {
            Value::String(s) if Kind::of(s.trim()).is_some() => {
                let found = ctx.named(k, s.trim()).await?;
                return Ok(found.map(|f| Measured::Element(Box::new(f))));
            }
            // an element of a curve, as `Projected Curve1:Edge1`
            Value::String(s)
                if let Some((c, e)) = s.trim().rsplit_once(':')
                    && Kind::of(e.trim()).is_some()
                    && let Some(curve) = ctx.curve(c) =>
            {
                let found = ctx.curve_element(k, &curve, e.trim()).await?;
                return Ok(Some(Measured::Curve(curve, Box::new(found))));
            }
            // a body's element by the body's name (`Block:Edge3`), as a
            // tool's picks take it: numbered in the part, checked to be that
            // body's (it was "Nothing is called")
            Value::String(s)
                if let Some((b, e)) = s.trim().rsplit_once(':')
                    && Kind::of(e.trim()).is_some()
                    && ctx.body(b).is_ok() =>
            {
                let p = ctx.pick_said(k, s.trim(), true, &mut None).await?;
                let found = ctx.named(k, p.element.as_str()).await?;
                return Ok(found.map(|f| Measured::Element(Box::new(f))));
            }
            Value::String(s) => return Ok(Some(Measured::Body(ctx.body(s)?))),
            Value::Object(o) => cad_script::elements::Find::read(o.get("find").unwrap_or(v))?,
            v => return Err(format!("{v} is no element or body, and nothing to find").into()),
        };
        let curve = find.body.as_deref().and_then(|b| ctx.curve(b));
        let mut found = match &curve {
            Some(c) => ctx.find_curve(k, c, &find).await?,
            None => ctx.find(k, &find).await?,
        };
        match found.len() {
            1 if let Some(c) = curve => Ok(Some(Measured::Curve(c, Box::new(found.remove(0))))),
            1 => Ok(Some(Measured::Element(Box::new(found.remove(0))))),
            0 => Err(format!("{key}: nothing is found by {v}").into()),
            n => Err(format!("{key}: {n} are found by {v}: say more of the one meant").into()),
        }
    };
    let a = pick("a").await?.ok_or("a is an element or a body")?;
    let Some(b) = pick("b").await? else {
        let Measured::Body(body) = &a else {
            return Ok(a.said(ctx));
        };
        let r = k
            .part_mass_properties(MassPropertiesParams::of(ctx.doc))
            .await?;
        let m = r
            .bodies
            .iter()
            .find(|m| m.body == body.name)
            .ok_or_else(|| format!("{} is not built", body.label))?;
        return Ok(json!({
            "body": body.label,
            "volume": m.volume,
            "area": m.area,
            "centre": m.centre,
        }));
    };
    let ((object, from), (object_b, to)) = (a.named(&object), b.named(&object));
    let d = k
        .shape_distance(DistanceParams {
            doc: ctx.doc,
            object,
            a: from,
            b: to,
            object_b: Some(object_b),
            flat: false,
            section: None,
        })
        .await?;
    let mut o = Map::new();
    o.insert("distance".into(), json!(d.distance));
    o.insert("between".into(), json!(d.points));
    match (&a, &b) {
        (Measured::Element(x), Measured::Element(y)) => {
            if let (Some(x), Some(y)) = (x.info.direction, y.info.direction) {
                let dot: f64 = (0..3).map(|i| x[i] * y[i]).sum();
                let cross = [
                    x[1] * y[2] - x[2] * y[1],
                    x[2] * y[0] - x[0] * y[2],
                    x[0] * y[1] - x[1] * y[0],
                ];
                let sin = cross.iter().map(|c| c * c).sum::<f64>().sqrt();
                let angle = sin.atan2(dot).to_degrees();
                o.insert("angle".into(), json!((angle * 1e6).round() / 1e6));
            }
        }
        // two bodies 0 apart touch or overlap
        (Measured::Body(x), Measured::Body(y)) if d.distance < 1e-5 => {
            let r = k
                .part_interferences(InterferencesParams {
                    doc: ctx.doc,
                    bodies: vec![x.id.clone(), y.id.clone()],
                    ..InterferencesParams::default()
                })
                .await?;
            let overlap = r.interferences.iter().find_map(|c| c.overlap.as_ref());
            o.insert("overlap".into(), json!(overlap.map_or(0.0, |x| x.volume)));
        }
        _ => {}
    }
    o.insert("a".into(), a.said(ctx));
    o.insert("b".into(), b.said(ctx));
    Ok(Value::Object(o))
}

/// How many pairs of two components' bodies an answer names.
const BODIES_SAID: usize = 12;

/// Which bodies, or components, overlap, touch or come near. A few seconds'
/// worth: what the user does to the model waits behind it, so the rest is asked
/// for again.
pub(super) async fn interference(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let assembly = ctx.tree.assembly.as_ref();
    let bodies = names(args.get("among"))?
        .iter()
        .map(|n| match assembly {
            Some(_) => Ok(ctx.component(n)?.name.clone()),
            None => Ok(ctx.body(n)?.id),
        })
        .collect::<Done<Vec<_>>>()?;
    let number = |key: &str| -> Done<Option<f64>> {
        match args.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Number(n)) => Ok(n.as_f64()),
            Some(Value::String(s)) => Ok(Some(ctx.values(s, false)?)),
            Some(v) => Err(format!("{key}: {v} is not a number").into()),
        }
    };
    let near = number("near")?;
    let mut from = number("from")?.unwrap_or(0.0).max(0.0) as u32;
    let began = std::time::Instant::now();
    // two components come once for each two of their bodies that overlap
    let mut found: Vec<cad_protocol::evaluate::Interference> = vec![];
    let mut inside: std::collections::HashMap<(ObjectName, ObjectName), Vec<(f64, [String; 2])>> =
        Default::default();
    let label = |n: &ObjectName| match assembly.and_then(|a| a.component(n)) {
        Some(c) => super::assembly::called(c),
        None => ctx.called(n),
    };
    let (pairs, left, mut surfaces, missing) = loop {
        let r = k
            .part_interferences(InterferencesParams {
                doc: ctx.doc,
                bodies: bodies.clone(),
                near,
                from,
            })
            .await?;
        for c in r.interferences {
            if let (Some(bodies), Some(x)) = (&c.bodies, &c.overlap) {
                inside
                    .entry((c.a.clone(), c.b.clone()))
                    .or_default()
                    .push((x.volume, bodies.clone()));
            }
            let Some(f) = found.iter_mut().find(|f| f.a == c.a && f.b == c.b) else {
                found.push(c);
                continue;
            };
            match (&mut f.overlap, c.overlap) {
                (Some(x), Some(y)) => {
                    x.volume += y.volume;
                    x.low = std::array::from_fn(|i| x.low[i].min(y.low[i]));
                    x.high = std::array::from_fn(|i| x.high[i].max(y.high[i]));
                }
                (none @ None, Some(y)) => *none = Some(y),
                _ => {}
            }
            let nearer = match (f.distance, c.distance) {
                (Some(x), Some(y)) => y < x,
                (x, y) => x.is_none() && y.is_some(),
            };
            if nearer {
                f.distance = c.distance;
                f.points = c.points;
            }
            f.problem = f.problem.take().or(c.problem);
        }
        match r.next {
            Some(next) if began.elapsed().as_secs() < 5 => from = next,
            next => break (r.pairs, next, r.surfaces, r.missing),
        }
    };
    // a pair it gave up on is no interference: listed apart and not counted
    // as compared
    let (failed, found): (Vec<_>, Vec<_>) = found
        .into_iter()
        .partition(|c| c.problem.is_some() && c.overlap.is_none() && c.distance.is_none());
    let not_compared: Vec<Value> = failed
        .iter()
        .map(|c| json!({ "a": label(&c.a), "b": label(&c.b), "why": c.problem }))
        .collect();
    let interferences: Vec<Value> = found
        .iter()
        .map(|c| {
            let mut o = Map::new();
            o.insert("a".into(), json!(label(&c.a)));
            o.insert("b".into(), json!(label(&c.b)));
            if let Some(x) = &c.overlap {
                o.insert("overlap".into(), json!(x.volume));
                o.insert("box".into(), json!([x.low, x.high]));
            }
            // which of their bodies, the most first: a structure of a thousand
            // plates is no answer by itself
            if let Some(its) = inside.get(&(c.a.clone(), c.b.clone())) {
                let mut its = its.clone();
                its.sort_by(|x, y| y.0.total_cmp(&x.0));
                let most: Vec<Value> = its
                    .iter()
                    .take(BODIES_SAID)
                    .map(|(v, [a, b])| json!({ "a": a, "b": b, "overlap": v }))
                    .collect();
                o.insert("bodies".into(), Value::Array(most));
                if its.len() > BODIES_SAID {
                    o.insert("more_bodies".into(), json!(its.len() - BODIES_SAID));
                }
            }
            if let Some(d) = c.distance.filter(|_| c.overlap.is_none()) {
                o.insert("distance".into(), json!(d));
                o.insert("between".into(), json!(c.points));
            }
            if let Some(why) = &c.problem {
                o.insert("problem".into(), json!(why));
            }
            Value::Object(o)
        })
        .collect();
    let mut o = Map::new();
    o.insert("interferences".into(), Value::Array(interferences));
    let looked = left.unwrap_or(pairs) as usize;
    o.insert(
        "compared".into(),
        json!(looked.saturating_sub(not_compared.len())),
    );
    if !not_compared.is_empty() {
        o.insert("not_compared".into(), Value::Array(not_compared));
    }
    if let Some(next) = left {
        o.insert("of".into(), json!(pairs));
        o.insert("from".into(), json!(next));
        o.insert(
            "note".into(),
            json!(format!("Not all are compared: go on with from={next}")),
        );
    }
    if !missing.is_empty() {
        o.insert("missing_not_compared".into(), json!(missing));
    }
    surfaces.dedup();
    if !surfaces.is_empty() {
        let list: Vec<String> = surfaces.iter().map(label).collect();
        o.insert("surfaces_not_compared".into(), json!(list));
    }
    Ok(Value::Object(o))
}

/// Each body's volume, area and centre, and its mass by its material.
/// `part.performance`: the part rebuilt whole apart, each
/// feature timed, the slowest first, and each body's triangles as the view
/// draws them (`meshes`, counted in the app).
pub(super) async fn performance(
    k: &KernelClient,
    ctx: &Ctx,
    meshes: &[(String, u64)],
) -> Done<Value> {
    ctx.tree.part.as_ref().ok_or("That is asked of a part")?;
    let r = k
        .part_performance(PerformanceParams { doc: ctx.doc })
        .await?;
    let features: Vec<Value> = crate::evaluate::time_rows(&r)
        .iter()
        .map(|row| {
            let mut f = json!({ "feature": row.label, "seconds": row.seconds });
            if row.failed {
                f["failed"] = json!(true);
            }
            f
        })
        .collect();
    let bodies: Vec<Value> = meshes
        .iter()
        .map(|(body, triangles)| json!({ "body": body, "triangles": triangles }))
        .collect();
    Ok(json!({
        "total": r.total,
        "added": r.objects.iter().map(|o| o.seconds).sum::<f64>(),
        "features": features,
        "triangles": meshes.iter().map(|(_, n)| n).sum::<u64>(),
        "bodies": bodies,
    }))
}

pub(super) async fn mass(
    k: &KernelClient,
    params: MassPropertiesParams,
    ctx: &Ctx,
    materials: &std::collections::BTreeMap<String, cad_core::materials::Material>,
) -> Done<Value> {
    let r = k.part_mass_properties(params).await?;
    let p = ctx.tree.part.as_ref().ok_or("That is asked of a part")?;
    let mut total = 0.0;
    let mut unknown: Vec<&str> = vec![];
    // a surface has no volume, so no mass but one typed for it, as Mass
    // Properties weighs it: not a body whose material is missing, and not one
    // that keeps the solids' total from being said
    let mut surfaces: Vec<&str> = vec![];
    let bodies: Vec<Value> = r
        .bodies
        .iter()
        .filter_map(|m| {
            let b = p.bodies.iter().find(|b| b.name == m.body)?;
            let found = b.material.as_ref().and_then(|n| materials.get(n));
            let weighed =
                found.and_then(|f| f.weigh(m.volume?, m.centre, &m.inertia, m.empty.as_ref()));
            let typed = b.mass.as_ref().and_then(|o| o.mass);
            let mass = typed.or(weighed.map(|w| w.mass));
            match mass {
                Some(m) => total += m,
                None if m.volume.is_none() => surfaces.push(&b.label),
                None => unknown.push(&b.label),
            }
            Some(json!({
                "body": b.label,
                "material": found.map(|f| &f.name).or(b.material.as_ref()),
                "volume": m.volume,
                "area": m.area,
                "centre": weighed.map_or(m.centre, |w| w.centre),
                "mass": mass,
            }))
        })
        .collect();
    let mut o = Map::new();
    o.insert(
        "units".into(),
        json!({ "volume": "mm3", "area": "mm2", "centre": "mm", "mass": "kg" }),
    );
    o.insert("bodies".into(), Value::Array(bodies));
    if unknown.is_empty() {
        o.insert("mass".into(), json!(total));
    } else {
        o.insert("no_material".into(), json!(unknown));
    }
    if !surfaces.is_empty() {
        o.insert("surfaces_not_weighed".into(), json!(surfaces));
    }
    Ok(Value::Object(o))
}

/// What an assembly's tree says besides its parts'.
pub(super) fn assembly_said(tree: &DocumentState, out: &mut Value) {
    let Some(a) = &tree.assembly else { return };
    out["components"] = Value::Array(
        a.components
            .iter()
            .map(|c| super::assembly::component_said(a, c))
            .collect(),
    );
    out["mates"] = Value::Array(
        a.mates
            .iter()
            .map(|m| super::assembly::mate_said(a, m))
            .collect(),
    );
    out["definition"] = super::assembly::defined(a);
    let missing: Vec<String> = a
        .components
        .iter()
        .filter(|c| c.part.missing)
        .map(called)
        .collect();
    if !missing.is_empty() {
        out["missing"] = json!(missing);
    }
}
