//! What a script reads and changes in an assembly, run on the engine as a
//! part's changes are (`change`): components put in, moved, fixed, hidden,
//! replaced and deleted, and mates. A mate that cannot be met with the
//! others is taken back, its reason answered.

use super::change::{Ctx, Done, names, need, text};
use super::*;
use cad_core::assembly::{
    Assembly, Component, Datum, Definition, Mate, MateAlign, MateKind, MateRef, MateStatus,
    Placement,
};
use cad_kernel::{KernelClient, MateAsk};
use cad_protocol::assembly::PartSource;
use cad_protocol::methods::configuration as pc;
use cad_script::elements::{Find, Kind};
use cad_script::sketch::value;
use glam::{DQuat, DVec3};
use serde_json::Map;
use std::fmt::Write as _;

/// A document open in a tab, as it goes into an assembly.
pub(crate) struct OpenPart {
    pub doc: DocId,
    pub label: String,
    pub path: Option<std::path::PathBuf>,
    pub uid: Option<String>,
    /// Something there is open that is a step of its own.
    pub editing: bool,
    pub part: bool,
}

/// A component as the user reads it.
pub(super) fn called(c: &Component) -> String {
    format!("{}<{}>", c.label, c.instance)
}

fn rounded(v: [f64; 3]) -> [f64; 3] {
    v.map(|x| {
        let r = (x * 1e6).round() / 1e6;
        if r == 0.0 { 0.0 } else { r }
    })
}

/// How a component is turned: about an axis, by an angle.
fn turned(p: &Placement) -> Value {
    let (axis, angle) = p.rotation().to_axis_angle();
    let angle = (angle.to_degrees() * 1e6).round() / 1e6;
    if angle.abs() < 1e-6 {
        return Value::Null;
    }
    json!({ "axis": rounded(axis.to_array()), "angle": angle })
}

/// A component, as a script reads it.
pub(super) fn component_said(a: &Assembly, c: &Component) -> Value {
    let mut o = Map::new();
    o.insert("component".into(), json!(called(c)));
    if let Some(p) = &c.part.path {
        o.insert("path".into(), json!(p));
    }
    o.insert(
        "at".into(),
        json!(rounded(c.placement.translation().to_array())),
    );
    let turn = turned(&c.placement);
    if !turn.is_null() {
        o.insert("turn".into(), turn);
    }
    o.insert("fixed".into(), json!(c.fixed));
    o.insert("free".into(), json!(c.dof));
    o.insert("shows".into(), json!(c.visible));
    if c.over {
        o.insert("over".into(), json!(true));
    }
    if c.left_out {
        o.insert("left_out".into(), json!(true));
    }
    // drawn Fast; Normal goes unsaid
    if !c.mesh.is_normal() {
        o.insert("mesh".into(), json!(c.mesh.name()));
    }
    if c.part.missing {
        o.insert("missing".into(), json!(true));
    }
    if let Some(name) = a
        .parts
        .get(&c.part.key())
        .and_then(|p| p.configuration_name())
    {
        o.insert("configuration".into(), json!(name));
    }
    // the set of its script's arguments it uses
    if let Some(set) = a.parts.get(&c.part.key()).and_then(|p| p.algo.as_ref()) {
        o.insert("arguments".into(), json!(set.values));
        if let Some(n) = &set.part_number {
            o.insert("part_number".into(), json!(n));
        }
    }
    // one its part no longer has: it shows the default
    if let Some(gone) = &c.missing_configuration {
        o.insert(
            "missing_configuration".into(),
            json!(if gone.is_empty() {
                "one its part no longer has"
            } else {
                gone.as_str()
            }),
        );
    }
    if let Some(sub) = &c.sub {
        o.insert(
            "assembly".into(),
            json!(
                sub.iter()
                    .map(|i| format!("{}<{}>", i.label, i.instance))
                    .collect::<Vec<_>>()
            ),
        );
    }
    Value::Object(o)
}

/// One side of a mate, as a script reads it.
fn side_said(a: &Assembly, r: &MateRef) -> String {
    let owner = a
        .component(&r.component)
        .map(called)
        .unwrap_or_else(|| r.component.as_str().to_owned());
    let what = match r.datum {
        Some(d) => d.kept_name().to_owned(),
        None => r.element.as_str().to_owned(),
    };
    match (r.component == a.name, what.is_empty()) {
        (true, _) => what,
        (false, true) => owner,
        (false, false) => format!("{owner}:{what}"),
    }
}

fn word<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// A mate, as a script reads it.
pub(super) fn mate_said(a: &Assembly, m: &Mate) -> Value {
    let mut o = Map::new();
    o.insert("mate".into(), json!(m.label));
    o.insert("kind".into(), word(&m.kind));
    o.insert("first".into(), json!(side_said(a, &m.first)));
    o.insert("second".into(), json!(side_said(a, &m.second)));
    o.insert("align".into(), word(&m.align));
    if let Some(v) = m.value {
        o.insert("value".into(), json!(v));
    }
    if let Some(e) = &m.expression {
        o.insert("expression".into(), json!(e));
    }
    if let Some(l) = &m.limits {
        let mut said = Map::new();
        for (key, v, e) in [
            ("minimum", l.least, &l.least_expression),
            ("maximum", l.most, &l.most_expression),
        ] {
            if let Some(v) = v {
                said.insert(key.into(), e.as_ref().map_or(json!(v), |e| json!(e)));
            }
        }
        o.insert("limits".into(), Value::Object(said));
    }
    if m.suppressed {
        o.insert("suppressed".into(), json!(true));
    }
    match &m.status {
        MateStatus::Ok => {}
        MateStatus::Redundant => {
            o.insert("redundant".into(), json!(true));
        }
        MateStatus::Conflicting => {
            o.insert("conflicting".into(), json!(true));
        }
        MateStatus::Broken { message } => {
            o.insert("broken".into(), json!(message.english()));
        }
    }
    Value::Object(o)
}

/// How defined an assembly is.
pub(super) fn defined(a: &Assembly) -> Value {
    match &a.definition {
        Definition::Empty => json!({ "state": "empty" }),
        Definition::Fully => json!({ "state": "fully" }),
        Definition::Under { dof } => json!({ "state": "under", "free": dof }),
        Definition::Over { mates } => json!({
            "state": "over",
            "mates": mates
                .iter()
                .filter_map(|n| a.mates.iter().find(|m| &m.name == n))
                .map(|m| &m.label)
                .collect::<Vec<_>>(),
        }),
        Definition::Failed { message } => json!({ "state": "failed", "why": message }),
    }
}

/// The assembly in a tree.
fn asm(tree: &DocumentState) -> Done<&Assembly> {
    tree.assembly
        .as_ref()
        .ok_or_else(|| "That is not an assembly".into())
}

impl Ctx {
    /// The component a script names: `Plate<1>`, or `Plate` where there is
    /// one.
    pub(super) fn component(&self, said: &str) -> Done<&Component> {
        let a = asm(&self.tree)?;
        let said = said.trim();
        if let Some(c) = a
            .components
            .iter()
            .find(|c| called(c).eq_ignore_ascii_case(said) || c.name.as_str() == said)
        {
            return Ok(c);
        }
        let found: Vec<&Component> = a
            .components
            .iter()
            .filter(|c| c.label.eq_ignore_ascii_case(said))
            .collect();
        match found.as_slice() {
            [one] => Ok(one),
            [] => Err(format!("No component is called {said}").into()),
            several => Err(format!(
                "{} components are called {said}: {}",
                several.len(),
                several
                    .iter()
                    .map(|c| called(c))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
            .into()),
        }
    }

    pub(super) fn mate(&self, said: &str) -> Done<&Mate> {
        let a = asm(&self.tree)?;
        a.mates
            .iter()
            .find(|m| m.label.eq_ignore_ascii_case(said.trim()) || m.name.as_str() == said.trim())
            .ok_or_else(|| format!("No mate is called {said}").into())
    }

    fn components(&self, args: &Value, key: &str) -> Done<Vec<ObjectName>> {
        let out = names(args.get(key))?
            .iter()
            .map(|n| self.component(n).map(|c| c.name.clone()))
            .collect::<Done<Vec<_>>>()?;
        if out.is_empty() {
            return Err("No components were given".into());
        }
        Ok(out)
    }

    /// What a side of a mate says.
    async fn side(&self, k: &KernelClient, v: &Value) -> Done<MateRef> {
        let a = asm(&self.tree)?;
        let datum = |said: &str| {
            Datum::ALL.into_iter().find(|d| {
                let name = d.kept_name();
                let said = said.trim();
                name.eq_ignore_ascii_case(said)
                    || name
                        .strip_suffix(" Plane")
                        .is_some_and(|n| n.eq_ignore_ascii_case(said))
                    || word(d).as_str() == Some(said)
            })
        };
        match v {
            Value::String(s) => {
                let s = s.trim();
                if let Some((owner, what)) = s.rsplit_once(':') {
                    let c = self.component(owner)?.name.clone();
                    let what = what.trim();
                    return match (datum(what), Kind::of(what)) {
                        (Some(d), _) => Ok(MateRef::datum(c.as_str(), d)),
                        (None, Some(_)) => Ok(MateRef::new(c.as_str(), what)),
                        _ => Err(format!(
                            "{what} is not a face, an edge, a vertex or one of its planes and axes"
                        )
                        .into()),
                    };
                }
                if let Some(d) = datum(s) {
                    return Ok(MateRef::datum(a.name.as_str(), d));
                }
                Ok(MateRef::new(self.component(s)?.name.as_str(), ""))
            }
            Value::Object(o) => {
                let owner = match o.get("component").and_then(Value::as_str) {
                    Some(c) => Some(self.component(c)?.name.clone()),
                    None => None,
                };
                if let Some(d) = o.get("datum").and_then(Value::as_str) {
                    let d = datum(d).ok_or_else(|| format!("{d} is no plane, axis or origin"))?;
                    return Ok(MateRef::datum(
                        owner.as_ref().unwrap_or(&a.name).as_str(),
                        d,
                    ));
                }
                let owner = owner.ok_or("A side of a mate names its component")?;
                if let Some(e) = o.get("element").and_then(Value::as_str) {
                    return Ok(MateRef::new(owner.as_str(), e));
                }
                let Some(find) = o.get("find") else {
                    return Ok(MateRef::new(owner.as_str(), ""));
                };
                let found = self.find_in(k, &owner, &Find::read(find)?).await?;
                match found.as_slice() {
                    [one] => Ok(MateRef::new(
                        owner.as_str(),
                        one.candidate.element.as_str(),
                    )),
                    [] => Err(format!("Nothing is found by {find}").into()),
                    several => Err(format!(
                        "{} elements are found by {find}: say more of the one meant (near, largest, first)",
                        several.len()
                    )
                    .into()),
                }
            }
            v => Err(format!("{v} is not a side of a mate").into()),
        }
    }
}

impl Ctx {
    /// The components `tree` has that the document had not.
    pub(super) fn new_in(&self, tree: &DocumentState) -> Vec<ObjectName> {
        let had = self.tree.assembly.as_ref();
        tree.assembly
            .iter()
            .flat_map(|a| &a.components)
            .filter(|c| had.is_none_or(|a| a.component(&c.name).is_none()))
            .map(|c| c.name.clone())
            .collect()
    }
}

/// `[x, y, z]`, or `x`, `y`, `z`, `-x`…
fn direction(v: &Value) -> Done<DVec3> {
    match v {
        Value::String(s) => {
            let (sign, axis) = match s.trim().strip_prefix('-') {
                Some(a) => (-1.0, a),
                None => (1.0, s.trim().trim_start_matches('+')),
            };
            Ok(sign
                * match axis {
                    "x" | "X" => DVec3::X,
                    "y" | "Y" => DVec3::Y,
                    "z" | "Z" => DVec3::Z,
                    _ => return Err(format!("{s} is no axis: x, y, z or [x, y, z]").into()),
                })
        }
        v => {
            let d = vector(v)?;
            d.try_normalize()
                .ok_or_else(|| "An axis has a length".into())
        }
    }
}

fn vector(v: &Value) -> Done<DVec3> {
    let list: Option<Vec<f64>> = v
        .as_array()
        .map(|l| l.iter().filter_map(Value::as_f64).collect());
    match list.as_deref() {
        Some([x, y, z]) => Ok(DVec3::new(*x, *y, *z)),
        _ => Err(format!("{v} is not [x, y, z]").into()),
    }
}

/// A turn, or several in turn: `{"axis", "angle"}` (degrees).
fn turns(v: &Value) -> Done<DQuat> {
    let one = |v: &Value| -> Done<DQuat> {
        let axis = direction(v.get("axis").ok_or("A turn has an axis and an angle")?)?;
        let angle = v
            .get("angle")
            .and_then(Value::as_f64)
            .ok_or("A turn has an angle, in degrees")?;
        Ok(DQuat::from_axis_angle(axis, angle.to_radians()))
    };
    match v {
        Value::Array(list) => {
            let mut q = DQuat::IDENTITY;
            for v in list {
                q = one(v)? * q;
            }
            Ok(q)
        }
        v => one(v),
    }
}

/// Where the arguments put something that is at `now`.
fn placed(args: &Value, now: Placement) -> Done<Placement> {
    let given = |k: &str| args.get(k).filter(|v| !v.is_null());
    let mut at = now.translation();
    let mut turn = now.rotation();
    if let Some(v) = given("at") {
        at = vector(v)?;
    }
    if let Some(v) = given("by") {
        at += vector(v)?;
    }
    if let Some(v) = given("turn") {
        turn = turns(v)?;
    }
    if let Some(v) = given("turn_by") {
        turn = turns(v)? * turn;
    }
    Ok(Placement::new(turn, at))
}

/// The file a script names to go in: an open document by its name or
/// number, or a path.
async fn source(k: &KernelClient, ctx: &Ctx, said: &Value) -> Done<PartSource> {
    let number = said.as_u64();
    let name = said.as_str().map(str::trim);
    let open = ctx.open.iter().find(|o| {
        number == Some(u64::from(o.doc.0))
            || name.is_some_and(|n| {
                o.label == n
                    || o.path.as_deref().is_some_and(|p| {
                        p.as_os_str() == n || crate::files::same_path(p, n.as_ref())
                    })
            })
    });
    let Some(o) = open else {
        let Some(n) = name else {
            return Err(format!("{said} is no open document and no path").into());
        };
        let path = crate::files::absolute(std::path::PathBuf::from(n));
        if !path.is_file() {
            return Err(
                format!("No document called {n} is open, and there is no such file").into(),
            );
        }
        return Ok(PartSource::file(path));
    };
    if o.doc == ctx.doc {
        return Err("An assembly cannot contain itself".into());
    }
    if o.editing {
        return Err(format!("Something is open in {}: finish it there first", o.label).into());
    }
    let Some(path) = o.path.clone() else {
        return Err(format!(
            "Save {} first (doc.save path=…): an assembly links its parts by their files",
            o.label
        )
        .into());
    };
    // what is open in a tab goes over as it is now, unsaved edits too
    if ctx.publishes {
        k.forward_part_result(o.doc, ctx.doc, Some(path.clone()), o.uid.clone())
            .await?;
        let called = Some(o.label.clone());
        Ok(PartSource::File { path, called })
    } else {
        Ok(PartSource::Open { part: o.doc })
    }
}

/// The configuration of its part a script names, for a component.
fn configuration_of(
    a: &Assembly,
    c: &Component,
    said: &Value,
) -> Done<Option<cad_core::ids::ConfigurationId>> {
    let Some(said) = said.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
        // the part's default
        return Ok(None);
    };
    let list = a
        .parts
        .get(&c.part.key())
        .map(|p| p.configurations.as_slice())
        .unwrap_or_default();
    list.iter()
        .find(|x| x.name.eq_ignore_ascii_case(said))
        .map(|x| Some(x.id))
        .ok_or_else(|| {
            let names: Vec<&str> = list.iter().map(|x| x.name.as_str()).collect();
            if names.is_empty() {
                format!("{} has one configuration", c.label).into()
            } else {
                format!("{} has no {said}: {}", c.label, names.join(", ")).into()
            }
        })
}

/// A component as the assembly now has it, and how defined that is.
fn said_of(tree: &DocumentState, name: &ObjectName) -> Done<Value> {
    let a = asm(tree)?;
    let mut v = a
        .component(name)
        .map(|c| component_said(a, c))
        .ok_or("The component is not there")?;
    v["definition"] = defined(a);
    Ok(v)
}

/// Runs a change of an assembly in the transaction open round it.
pub(super) async fn run(k: &KernelClient, ctx: &Ctx, action: &str, args: &Value) -> Done<Value> {
    asm(&ctx.tree)?;
    match action {
        "component.insert" => insert(k, ctx, args).await,
        "component.move" => {
            let c = ctx.component(need(args, "component")?)?;
            if c.fixed {
                return Err(
                    format!("{} is fixed: component.fix fixed=false first", called(c)).into(),
                );
            }
            let to = placed(args, c.placement)?;
            let turns_it = to.rotation().angle_between(c.placement.rotation()) > 1e-9;
            let r = k
                .assembly_move(ctx.doc, &c.name, to, None, None, turns_it, vec![])
                .await?;
            let mut v = said_of(&r.tree, &c.name)?;
            let now = asm(&r.tree)?.component(&c.name).map(|c| c.placement);
            if now.is_some_and(|now| !now.near(&to, 1e-4)) {
                v["note"] = json!("Its mates kept it from going all the way");
            }
            Ok(v)
        }
        "component.fix" => {
            let list = ctx.components(args, "components")?;
            let fixed = args.get("fixed").and_then(Value::as_bool) != Some(false);
            let r = k.assembly_fix(ctx.doc, list.clone(), fixed).await?;
            let a = asm(&r.tree)?;
            Ok(json!({
                "components": list.iter().filter_map(|n| a.component(n)).map(|c| component_said(a, c)).collect::<Vec<_>>(),
                "definition": defined(a),
            }))
        }
        "component.show" => {
            let list = ctx.components(args, "components")?;
            let show = args.get("show").and_then(Value::as_bool) != Some(false);
            let r = k.assembly_set_visible(ctx.doc, list, show).await?;
            let a = asm(&r.tree)?;
            Ok(json!({
                "hidden": a.components.iter().filter(|c| !c.visible).map(called).collect::<Vec<_>>(),
            }))
        }
        "component.mesh" => {
            let list = ctx.components(args, "components")?;
            let level = cad_core::assembly::MeshLevel::parse(need(args, "level")?)
                .ok_or("level is Normal or Fast")?;
            let r = k.assembly_set_mesh(ctx.doc, list, level).await?;
            let a = asm(&r.tree)?;
            Ok(json!({
                "fast": a.components.iter().filter(|c| !c.mesh.is_normal()).map(called).collect::<Vec<_>>(),
            }))
        }
        "component.pattern" => {
            use cad_core::assembly::PatternHow;
            let a = asm(&ctx.tree)?;
            let was = match text(args, "pattern") {
                Some(n) => Some(
                    a.patterns
                        .iter()
                        .find(|p| p.name.as_str() == n || p.label == n)
                        .ok_or_else(|| format!("There is no pattern called {n}"))?
                        .clone(),
                ),
                None => None,
            };
            let seeds = match args.get("components") {
                Some(_) => ctx.components(args, "components")?,
                None => was
                    .as_ref()
                    .map(|p| p.seeds.clone())
                    .ok_or("components says which to copy")?,
            };
            let along = match args.get("along") {
                Some(v) => ctx.side(k, v).await?,
                None => was
                    .as_ref()
                    .map(|p| p.along.clone())
                    .ok_or("along says its direction or axis")?,
            };
            let num = |key: &str| args.get(key).and_then(Value::as_f64);
            let count = args.get("count").and_then(Value::as_u64).map(|n| n as u32);
            // Direction 2: `across` with its spacing and count, else
            // as it was; `across: false` takes it off
            let off = args.get("across").and_then(Value::as_bool) == Some(false);
            let kept = was.as_ref().filter(|_| !off);
            let across = match args.get("across").filter(|_| !off) {
                Some(v) => Some(ctx.side(k, v).await?),
                None => kept.and_then(|p| p.across.clone()),
            };
            let rows_were = kept.and_then(|p| p.how.rows());
            let rows = match &across {
                None => None,
                Some(_) => Some(cad_core::assembly::PatternRows {
                    spacing: num("spacing2")
                        .or(rows_were.map(|r| r.spacing))
                        .ok_or("spacing2 says how far apart across")?,
                    count: args
                        .get("count2")
                        .and_then(Value::as_u64)
                        .map(|n| n as u32)
                        .or(rows_were.map(|r| r.count))
                        .ok_or("count2 says how many across")?,
                }),
            };
            let how = match (num("spacing"), num("angle"), was.as_ref().map(|p| p.how)) {
                (Some(spacing), None, _) => PatternHow::Linear {
                    spacing,
                    count: count
                        .or(was.as_ref().map(|p| p.how.count()))
                        .ok_or("count says how many")?,
                    rows,
                },
                (None, Some(angle), _) => PatternHow::Circular {
                    angle,
                    count: count
                        .or(was.as_ref().map(|p| p.how.count()))
                        .ok_or("count says how many")?,
                    equal: args.get("equal").and_then(Value::as_bool).unwrap_or(false),
                },
                (
                    None,
                    None,
                    Some(PatternHow::Linear {
                        spacing, count: n, ..
                    }),
                ) => PatternHow::Linear {
                    spacing,
                    count: count.unwrap_or(n),
                    rows,
                },
                (
                    None,
                    None,
                    Some(PatternHow::Circular {
                        angle,
                        count: n,
                        equal,
                    }),
                ) => PatternHow::Circular {
                    angle,
                    count: count.unwrap_or(n),
                    equal: args.get("equal").and_then(Value::as_bool).unwrap_or(equal),
                },
                (Some(_), Some(_), _) => {
                    return Err("spacing makes a row, angle a ring: give one".into());
                }
                (None, None, None) => {
                    return Err(
                        "spacing (a row) or angle (round an axis) says how far apart".into(),
                    );
                }
            };
            let flip = args
                .get("flip")
                .and_then(Value::as_bool)
                .or(was.as_ref().map(|p| p.flip))
                .unwrap_or(false);
            let flip_across = args
                .get("flip2")
                .and_then(Value::as_bool)
                .or(kept.map(|p| p.flip_across))
                .unwrap_or(false);
            // the instances left out, else as it was
            let skip: Vec<u32> = match args.get("skip").and_then(Value::as_array) {
                Some(s) => s
                    .iter()
                    .filter_map(Value::as_u64)
                    .map(|i| i as u32)
                    .collect(),
                None => was.as_ref().map(|p| p.skip.clone()).unwrap_or_default(),
            };
            // the values' expressions, else as they were
            let expressions: std::collections::BTreeMap<String, String> =
                match args.get("expressions").and_then(Value::as_object) {
                    Some(m) => m
                        .iter()
                        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                        .collect(),
                    None => was
                        .as_ref()
                        .map(|p| p.expressions.clone())
                        .unwrap_or_default(),
                };
            let r = k
                .assembly_pattern(cad_protocol::assembly::PatternParams {
                    doc: ctx.doc,
                    pattern: was.map(|p| p.name),
                    seeds,
                    how,
                    along,
                    flip,
                    across,
                    flip_across,
                    skip,
                    expressions,
                })
                .await?;
            let made = r.made.clone().ok_or("The engine made no pattern")?;
            let a = asm(&r.tree)?;
            let p = a
                .patterns
                .iter()
                .find(|p| p.name == made)
                .ok_or("The pattern is gone")?;
            let copies: Vec<String> = a
                .components
                .iter()
                .filter(|c| c.pattern.as_ref().is_some_and(|x| x.pattern == made))
                .map(called)
                .collect();
            let mut said = json!({ "pattern": p.label, "copies": copies });
            if let Some(why) = &p.problem {
                said["problem"] = json!(why);
            }
            Ok(said)
        }
        "component.copy" => {
            let c = ctx.component(need(args, "component")?)?;
            let to = placed(args, c.placement)?;
            let r = k
                .assembly_copy(ctx.doc, vec![c.name.clone()], vec![to])
                .await?;
            let made = r.copies.first().ok_or("Nothing was copied")?;
            said_of(&r.tree, made)
        }
        "component.delete" => {
            let list = ctx.components(args, "components")?;
            let mut last = None;
            for c in &list {
                last = Some(k.object_delete(ctx.doc, c).await?);
            }
            let tree = last.ok_or("No components were given")?;
            let a = asm(&tree)?;
            let kept: Vec<&ObjectName> = a.mates.iter().map(|m| &m.name).collect();
            let gone: Vec<&String> = asm(&ctx.tree)?
                .mates
                .iter()
                .filter(|m| !kept.contains(&&m.name))
                .map(|m| &m.label)
                .collect();
            Ok(json!({ "mates_deleted": gone, "definition": defined(a) }))
        }
        "component.replace" => {
            let list = ctx.components(args, "components")?;
            let with = args
                .get("part")
                .ok_or("part is an open document or a path")?;
            let from = source(k, ctx, with).await?;
            let r = k.assembly_replace(ctx.doc, list.clone(), from).await?;
            let a = asm(&r.tree)?;
            Ok(json!({
                "components": list.iter().filter_map(|n| a.component(n)).map(|c| component_said(a, c)).collect::<Vec<_>>(),
                "broken": a.mates.iter().filter(|m| matches!(m.status, MateStatus::Broken { .. })).map(|m| &m.label).collect::<Vec<_>>(),
                "definition": defined(a),
            }))
        }
        "component.configuration" => {
            let list = ctx.components(args, "components")?;
            let a = asm(&ctx.tree)?;
            let said = args.get("configuration").cloned().unwrap_or(Value::Null);
            let mut to = None;
            let mut named = vec![];
            for n in &list {
                if let Some(c) = a.component(n) {
                    to = configuration_of(a, c, &said)?;
                    named.push(named_configuration(a, c, &said));
                }
            }
            let tree = k
                .configuration_set_use(pc::SetUseParams {
                    doc: ctx.doc,
                    id: None,
                    components: list.clone(),
                    configuration: to,
                })
                .await?;
            let a = asm(&tree)?;
            Ok(json!({
                "components": list
                    .iter()
                    .filter_map(|n| a.component(n))
                    .zip(named)
                    .map(|(c, name)| using(component_said(a, c), name))
                    .collect::<Vec<_>>(),
            }))
        }
        "component.arguments" => {
            let list = ctx.components(args, "components")?;
            let said = args.get("values").ok_or("values is {argument: value}")?;
            let tree = arguments(k, ctx, &ctx.tree, &list, said).await?;
            let a = asm(&tree)?;
            Ok(json!({
                "components": list
                    .iter()
                    .filter_map(|n| a.component(n))
                    .map(|c| component_said(a, c))
                    .collect::<Vec<_>>(),
            }))
        }
        "component.rename" => {
            let c = ctx.component(need(args, "component")?)?.name.clone();
            k.object_set_label(ctx.doc, &c, need(args, "name")?).await?;
            said_of(&k.doc_tree(ctx.doc).await?, &c)
        }
        "mate.make" => mate_make(k, ctx, args).await,
        "mate.change" => mate_change(k, ctx, args).await,
        "mate.delete" => {
            let list = names(args.get("mates"))?
                .iter()
                .map(|n| ctx.mate(n).map(|m| m.name.clone()))
                .collect::<Done<Vec<_>>>()?;
            let mut last = None;
            for m in &list {
                last = Some(k.object_delete(ctx.doc, m).await?);
            }
            let tree = last.ok_or("Which mates?")?;
            Ok(json!({ "definition": defined(asm(&tree)?) }))
        }
        "mate.suppress" => {
            let list = names(args.get("mates"))?
                .iter()
                .map(|n| ctx.mate(n).map(|m| m.name.clone()))
                .collect::<Done<Vec<_>>>()?;
            let off = args.get("suppress").and_then(Value::as_bool) != Some(false);
            let r = k.mate_suppress(ctx.doc, list, off).await?;
            Ok(json!({ "definition": defined(asm(&r.tree)?) }))
        }
        _ => Err(format!("{action} is no change to an assembly").into()),
    }
}

/// A component's answer, with the configuration it was just given: the
/// assembly hears of that from the part's own engine only once this is done,
/// so what its tree says of it may still be what it was.
fn using(mut component: Value, name: Option<String>) -> Value {
    if let Some(name) = name {
        component["configuration"] = json!(name);
        if let Some(o) = component.as_object_mut() {
            o.remove("missing_configuration");
        }
    }
    component
}

/// The name of the configuration of its part `said` names, as the part
/// lists them; none said, the part's default's.
fn named_configuration(a: &Assembly, c: &Component, said: &Value) -> Option<String> {
    let list = a
        .parts
        .get(&c.part.key())
        .map(|p| p.configurations.as_slice())
        .unwrap_or_default();
    match said.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => list.iter().find(|x| x.name.eq_ignore_ascii_case(s)),
        None => list.iter().find(|x| x.default),
    }
    .map(|x| x.name.clone())
}

/// The arguments `said` of the components' algorithmic part, each as it is
/// now where it is not said; text for a number is an expression of the
/// assembly's variables, which the argument then follows.
async fn arguments(
    k: &KernelClient,
    ctx: &Ctx,
    tree: &DocumentState,
    list: &[ObjectName],
    said: &Value,
) -> Done<DocumentState> {
    let said = said
        .as_object()
        .ok_or("An algorithmic part's arguments are given as {argument: value}")?;
    let a = asm(tree)?;
    let mut now = None;
    for n in list {
        // one set for all of them: what is not said stays each one's own
        let c = a.component(n).ok_or("The component is not there")?;
        let set = a
            .parts
            .get(&c.part.key())
            .and_then(|p| p.algo.as_ref())
            .ok_or_else(|| {
                format!(
                    "{} has no arguments: only an algorithmic part has them",
                    called(c)
                )
            })?;
        let mut values = set.values.clone();
        let mut expressions = c.argument_expressions.clone();
        for (name, v) in said {
            let decl = set
                .declared
                .iter()
                .find(|d| &d.name == name)
                .ok_or_else(|| {
                    let names: Vec<&str> = set.declared.iter().map(|d| d.name.as_str()).collect();
                    format!("{} has no argument {name}: {}", called(c), names.join(", "))
                })?;
            expressions.remove(name);
            match v.as_str() {
                Some(t) if decl.kind.numeric() => {
                    expressions.insert(name.clone(), t.trim_start_matches('=').to_owned());
                }
                _ => {
                    let v = decl.regular(v).map_err(|e| e.english())?;
                    values.insert(name.clone(), v);
                }
            }
        }
        now = Some(
            k.assembly_set_arguments(cad_protocol::assembly::SetArgumentsParams {
                doc: ctx.doc,
                components: vec![n.clone()],
                arguments: values,
                expressions,
            })
            .await?,
        );
    }
    now.ok_or_else(|| "No components were given".into())
}

async fn insert(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let said = args
        .get("part")
        .ok_or("part is an open document or a path")?;
    let from = source(k, ctx, said).await?;
    let first = asm(&ctx.tree)?.components.is_empty();
    let moved = ["at", "by", "turn", "turn_by"]
        .iter()
        .any(|k| args.get(*k).is_some_and(|v| !v.is_null()));
    // beside what is there, as the app puts one in
    let placement = if moved {
        Some(placed(args, Placement::IDENTITY)?)
    } else if first {
        None
    } else {
        ctx.landing
    };
    let r = k
        .assembly_insert_hiding(
            ctx.doc,
            from,
            placement,
            Some(vec![]).filter(|_| ctx.part_named(said)),
        )
        .await?;
    let made = r.made.clone().ok_or("The engine made no component")?;
    let mut tree = r.tree;
    if let Some(fixed) = args.get("fixed").and_then(Value::as_bool) {
        tree = k
            .assembly_fix(ctx.doc, vec![made.clone()], fixed)
            .await?
            .tree;
    }
    let mut named = None;
    if let Some(said) = args.get("configuration").filter(|v| !v.is_null()) {
        let a = asm(&tree)?;
        let c = a.component(&made).ok_or("The component is not there")?;
        let to = configuration_of(a, c, said)?;
        named = named_configuration(a, c, said);
        // in every configuration of the assembly, not only the one showing:
        // none has said another for a component new to all of them
        let mut each: Vec<Option<cad_core::ids::ConfigurationId>> =
            a.configurations.iter().map(|x| Some(x.id)).collect();
        if each.is_empty() {
            each.push(None);
        }
        for id in each {
            tree = k
                .configuration_set_use(pc::SetUseParams {
                    doc: ctx.doc,
                    id,
                    components: vec![made.clone()],
                    configuration: to,
                })
                .await?;
        }
    }
    if let Some(said) = args.get("arguments").filter(|v| !v.is_null()) {
        tree = arguments(k, ctx, &tree, std::slice::from_ref(&made), said).await?;
    }
    if let Some(name) = text(args, "name") {
        k.object_set_label(ctx.doc, &made, name).await?;
        tree = k.doc_tree(ctx.doc).await?;
    }
    Ok(using(said_of(&tree, &made)?, named))
}

/// What the arguments say of a mate, over `ask`.
async fn mate_asked(k: &KernelClient, ctx: &Ctx, args: &Value, mut ask: MateAsk) -> Done<MateAsk> {
    if let Some(a) = text(args, "align") {
        ask.align = Some(match a {
            "aligned" => MateAlign::Aligned,
            "anti_aligned" | "anti-aligned" => MateAlign::AntiAligned,
            a => return Err(format!("align is aligned or anti_aligned, not {a}").into()),
        });
    }
    if let Some(v) = args.get("first").filter(|v| !v.is_null()) {
        ask.first = ctx.side(k, v).await?;
    }
    if let Some(v) = args.get("second").filter(|v| !v.is_null()) {
        ask.second = ctx.side(k, v).await?;
    }
    if let Some(on) = args.get("align_axes").and_then(Value::as_bool) {
        ask.align_axes = on;
    }
    if let Some(on) = args.get("flip").and_then(Value::as_bool) {
        ask.flip = on;
    }
    if let Some(v) = args.get("value").filter(|v| !v.is_null()) {
        let angle = ask.kind == MateKind::Angle;
        let (n, e) =
            value(v, angle, &|t, a| ctx.values(t, a)).map_err(|e| format!("value: {e}"))?;
        ask.value = Some(n);
        ask.expression = e;
    }
    let given = args.get("value").is_some_and(|v| !v.is_null());
    if let Some(v) = args.get("limits").filter(|v| !v.is_null()) {
        ask.limits = match v {
            Value::Bool(false) => None,
            Value::Object(ends) => {
                let mut l = ask.limits.take().unwrap_or_default();
                for (key, v) in ends {
                    let (end, bound) = match key.as_str() {
                        "minimum" => (&mut l.least, &mut l.least_expression),
                        "maximum" => (&mut l.most, &mut l.most_expression),
                        k => {
                            return Err(format!("limits takes minimum and maximum, not {k}").into());
                        }
                    };
                    (*end, *bound) = if v.is_null() {
                        (None, None)
                    } else {
                        let angle = ask.kind == MateKind::Angle;
                        let (n, e) = value(v, angle, &|t, a| ctx.values(t, a))
                            .map_err(|e| format!("{key}: {e}"))?;
                        (Some(n), e)
                    };
                }
                Some(l)
            }
            _ => return Err("limits is an object with minimum and maximum, or false".into()),
        };
    }
    // with limits it stays where it is unless a value is given; without, it is
    // held there
    if ask.limits.is_some() && !given {
        ask.value = None;
    }
    match ask.kind {
        MateKind::Distance | MateKind::Angle if ask.value.is_none() && ask.limits.is_none() => {
            return Err(format!("{} needs a value", ask.kind.display_name()).into());
        }
        MateKind::Distance | MateKind::Angle => {}
        _ => {
            ask.value = None;
            ask.expression = None;
            ask.limits = None;
        }
    }
    Ok(ask)
}

pub(super) fn kind_of(said: &str) -> Done<MateKind> {
    MateKind::ALL
        .into_iter()
        .find(|k| word(k).as_str() == Some(said) || k.display_name().eq_ignore_ascii_case(said))
        .ok_or_else(|| {
            format!(
                "There is no mate called {said}: {}",
                MateKind::ALL
                    .iter()
                    .filter_map(|k| word(k).as_str().map(str::to_owned))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
            .into()
        })
}

/// A mate after it is made or changed: refused where it cannot hold, or where
/// another that held is not met with it, saying which ones it cannot be met
/// with (`against`).
async fn held(
    k: &KernelClient,
    ctx: &Ctx,
    tree: DocumentState,
    name: &ObjectName,
    against: &[ObjectName],
    label: Option<&str>,
) -> Done<Value> {
    let mut tree = tree;
    if let Some(l) = label {
        k.object_set_label(ctx.doc, name, l).await?;
        tree = k.doc_tree(ctx.doc).await?;
    }
    let a = asm(&tree)?;
    let m = a
        .mates
        .iter()
        .find(|m| &m.name == name)
        .ok_or("The mate is not there")?;
    match &m.status {
        MateStatus::Broken { message } => return Err(message.english().into()),
        MateStatus::Conflicting => {
            return Err(over_defines(a, m, against).into());
        }
        _ => {}
    }
    // one that held, not met now this one is
    let was = ctx.tree.assembly.as_ref();
    let fought: Vec<ObjectName> = a
        .mates
        .iter()
        .filter(|x| x.name != *name && x.status == MateStatus::Conflicting)
        .filter(|x| {
            was.and_then(|w| w.mate(&x.name))
                .is_some_and(|w| w.status != MateStatus::Conflicting)
        })
        .map(|x| x.name.clone())
        .collect();
    if !fought.is_empty() {
        return Err(over_defines(a, m, &fought).into());
    }
    let mut v = mate_said(a, m);
    v["definition"] = defined(a);
    v["components"] = json!(
        [&m.first.component, &m.second.component]
            .iter()
            .filter_map(|n| a.component(n))
            .map(|c| component_said(a, c))
            .collect::<Vec<_>>()
    );
    Ok(v)
}

/// Why a mate cannot be held, with the mates that it fights by name: which
/// way two things point is what most often does, as nothing in a mate's value
/// says it.
fn over_defines(a: &Assembly, m: &Mate, against: &[ObjectName]) -> String {
    let named: Vec<&str> = against
        .iter()
        .filter_map(|n| a.mate(n))
        .map(|x| x.label.as_str())
        .collect();
    let mut why = format!("{} cannot be met with ", m.kind.display_name());
    match named.as_slice() {
        [] => why.push_str("the other mates"),
        [one] => why.push_str(one),
        [.., last] => {
            let _ = write!(why, "{} or {last}", named[..named.len() - 1].join(", "));
        }
    }
    why.push_str(": it would over-define the assembly");
    // two of a kind on the same two things fight by their values
    let points = m.kind.has_alignment()
        && against
            .iter()
            .filter_map(|n| a.mate(n))
            .any(|x| x.kind.has_alignment() && x.kind != m.kind);
    if points {
        why.push_str(". Which way they point may be why: try the other align, of one or the other");
    }
    why
}

async fn mate_make(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let kind = kind_of(need(args, "kind")?)?;
    let first = ctx
        .side(k, args.get("first").ok_or("first is a side of the mate")?)
        .await?;
    let second = ctx
        .side(k, args.get("second").ok_or("second is a side of the mate")?)
        .await?;
    let mut given = args.clone();
    if let Some(o) = given.as_object_mut() {
        o.remove("first");
        o.remove("second");
    }
    let ask = mate_asked(k, ctx, &given, MateAsk::new(kind, first, second)).await?;
    let r = k.mate_create(ctx.doc, &ask).await?;
    refused(&r.verdicts)?;
    let made = r.made.clone().ok_or("The engine made no mate")?;
    held(k, ctx, r.tree, &made, &r.against, text(args, "name")).await
}

async fn mate_change(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let m = ctx.mate(need(args, "mate")?)?.clone();
    let kind = match text(args, "kind") {
        Some(said) => kind_of(said)?,
        None => m.kind,
    };
    let was = MateAsk {
        kind,
        first: m.first.clone(),
        second: m.second.clone(),
        align: Some(m.align),
        value: m.value,
        flip: m.flip,
        limits: m.limits.clone().filter(|_| kind == m.kind),
        align_axes: m.align_axes,
        expression: m.expression.clone(),
    };
    let ask = mate_asked(k, ctx, args, was).await?;
    let r = k.mate_update(ctx.doc, &m.name, &ask).await?;
    refused(&r.verdicts)?;
    held(k, ctx, r.tree, &m.name, &r.against, text(args, "name")).await
}

/// What the engine would not take of a mate's two sides.
fn refused(verdicts: &cad_protocol::methods::feature::Verdicts) -> Done<()> {
    use cad_tools::Verdict;
    let mut sides = verdicts.values().flatten();
    for (name, v) in ["first", "second"].iter().zip(&mut sides) {
        if let Verdict::Refused { reason } | Verdict::Lost { reason } = v {
            return Err(format!("{name}: {reason}").into());
        }
    }
    Ok(())
}
