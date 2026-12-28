//! Show Me How: a plan of steps an agent sends for the app
//! to show the user in the view, instead of doing the work itself.
//!
//! Each step says what to do and points at one thing by an id scripts
//! already use: a command, or a box, value or option of the tool a step
//! before opened (its contract's ids, as `tool.get` lists them), that
//! tool's OK, or nothing (a note). Never a place on the screen or a label:
//! the app works out where each is drawn now, in this user's layout.
//!
//! [`read`] checks a plan against the app's commands and the tools'
//! contracts before anything shows, so a plan naming what the app does
//! not have is refused with the reason and the agent tries again. What a
//! pick's elements are is the app's to resolve, as `feature.make`'s are.

use cad_tools::{OptKind, Tool};
use serde_json::{Map, Value};
use std::f64::consts::FRAC_PI_2;

/// The most steps a plan has: more is a plan for a tutorial, not a step
/// the user is on.
pub const MOST_STEPS: usize = 40;

/// The longest a step's words are, in characters: a card, not a page.
pub const MOST_WORDS: usize = 400;

/// How long `guide.wait` waits when not told, seconds.
pub const WAIT: u64 = 50;

/// The longest `guide.wait` waits, seconds.
pub const MOST_WAIT: u64 = 300;

/// The keys a step takes.
const KEYS: &[&str] = &[
    "say", "tip", "label", "command", "pick", "elements", "value", "to", "option", "ok", "outline",
];

/// The keys that say what a step points at; a step has one or none.
const AIMS: &[&str] = &["command", "pick", "value", "option", "ok", "outline"];

/// What an option of the tool is to be.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    /// A switch, on or off.
    On(bool),
    /// One of several, by its choice's id.
    Is(&'static str),
}

/// What a step points at.
#[derive(Clone, Debug, PartialEq)]
pub enum Aim {
    /// One of the app's commands, by its id: run, it is done.
    Command(&'static str),
    /// A feature tool, by the command that opens it: open, it is done.
    Tool(&'static str, &'static Tool),
    /// A box of the tool, and what to click into it, named as
    /// `feature.make`'s picks are: holding a pick, it is done.
    Pick {
        input: &'static str,
        elements: Option<Value>,
        /// What an earlier step makes instead (`{"step": n}`), counted
        /// from 0: the sketch an outline step keeps, the feature a tool
        /// step's OK makes; known once that step is done.
        made_by: Option<usize>,
    },
    /// A value of the tool, and what Do This Step for Me types: entered,
    /// it is done.
    Value {
        param: &'static str,
        to: Option<f64>,
    },
    /// An option of the tool: set to `to`, it is done; with none it is a
    /// tip about the option, and Next goes on.
    Option {
        option: &'static str,
        to: Option<Choice>,
    },
    /// The tool's OK: the feature made, it is done.
    Ok,
    /// A sketch shown faint to draw over (`sketch.make`'s `on`, `shapes`,
    /// `relations` and `dimensions`), never picked: done once a sketch is
    /// kept with a curve near each of its curves, or by Next; Do This Step
    /// for Me makes it.
    Outline {
        on: String,
        shapes: Value,
        /// Its relations and dimensions, as sketch.make takes them: drawn
        /// faint with it, for the user to add.
        relations: Value,
        dimensions: Value,
        /// Where to click, in order, on its plane (mm): a rectangle's
        /// corners, a line's ends, a circle's centre and a point on it.
        clicks: Vec<[f64; 2]>,
    },
    /// Nothing to click: read, then Next.
    Note,
}

/// One step.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// What the user does, as the card says it.
    pub say: String,
    /// One sentence more: a shortcut, or why. Empty where none.
    pub tip: String,
    /// What the label beside its picks in the view says ("The centre
    /// line"); empty where none.
    pub label: String,
    pub aim: Aim,
    /// The tool the step is in: the one the last tool step before it
    /// opened, until its OK. A tool step is in its own.
    pub tool: Option<&'static Tool>,
}

/// A plan, checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// What it shows how to do, as the card's title.
    pub title: String,
    pub steps: Vec<Step>,
}

/// The tool `command` opens, as the command runs it: its contract, or the
/// contract of the tool it opens another way (Extruded Cut is Extrude
/// cutting); a tool with a panel of its own too (Reference Image,
/// `cad_tools::OWN_PANEL`).
pub fn tool_of_command(command: &str) -> Option<&'static Tool> {
    use cad_tools::{EXTRUDE, FILLET, LOFT, REVOLVE, SWEEP};
    if let Some(t) = cad_tools::ALL
        .iter()
        .chain(cad_tools::OWN_PANEL)
        .find(|t| t.id == command)
    {
        return Some(*t);
    }
    Some(match command {
        "feature.cut" | "feature.surface_extrude" => &EXTRUDE,
        "feature.cut_loft" | "feature.surface_loft" => &LOFT,
        "feature.cut_revolve" | "feature.surface_revolve" => &REVOLVE,
        "feature.cut_sweep" | "feature.surface_sweep" => &SWEEP,
        "feature.chamfer" => &FILLET,
        _ => return None,
    })
}

/// The command a step's `command` names: one of the app's (`has` answers
/// for its id), or a tool as `feature.make` names one (`circular_pattern`,
/// its title).
fn command_named(said: &str, has: &dyn Fn(&str) -> Option<&'static str>) -> Option<&'static str> {
    let said = said.trim();
    has(said)
        .or_else(|| has(&format!("feature.{said}")))
        .or_else(|| {
            cad_tools::ALL
                .iter()
                .chain(cad_tools::OWN_PANEL)
                .find(|t| t.title.english().eq_ignore_ascii_case(said))
                .and_then(|t| has(t.id))
        })
}

fn text<'a>(o: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    o.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Reads a plan and checks it: every command one `has` knows (it answers
/// with the command's id), every box, value and option one of the tool
/// open at that step. Refused with why, naming the step.
pub fn read(v: &Value, has: &dyn Fn(&str) -> Option<&'static str>) -> Result<Plan, String> {
    let o = v
        .as_object()
        .ok_or("A plan is an object: {\"title\": …, \"steps\": [ … ]}")?;
    if let Some(k) = o.keys().find(|k| !matches!(k.as_str(), "title" | "steps")) {
        return Err(format!("A plan takes title and steps, not {k}"));
    }
    let title = text(o, "title").ok_or("Type a title for the plan")?;
    let list = o
        .get("steps")
        .and_then(Value::as_array)
        .ok_or("A plan needs steps: a list of them")?;
    if list.is_empty() {
        return Err("A plan needs at least one step".into());
    }
    if list.len() > MOST_STEPS {
        return Err(format!(
            "A plan has at most {MOST_STEPS} steps: show the first part, then the next"
        ));
    }
    let mut steps = vec![];
    let mut tool: Option<&'static Tool> = None;
    for (i, s) in list.iter().enumerate() {
        let n = i + 1;
        let s = s
            .as_object()
            .ok_or_else(|| format!("Step {n} is not an object: {{\"say\": …}}"))?;
        if let Some(k) = s.keys().find(|k| !KEYS.contains(&k.as_str())) {
            return Err(format!(
                "Step {n} has {k}, which a step does not take: it takes {}",
                KEYS.join(", ")
            ));
        }
        let say = text(s, "say").ok_or_else(|| {
            format!("Step {n} needs say: what the user does, as the card shows it")
        })?;
        let tip = text(s, "tip").unwrap_or_default();
        let label = text(s, "label").unwrap_or_default();
        if say.chars().count() > MOST_WORDS || tip.chars().count() > MOST_WORDS {
            return Err(format!(
                "Step {n} says too much for the card: {MOST_WORDS} characters at most"
            ));
        }
        let aims: Vec<&str> = AIMS
            .iter()
            .copied()
            .filter(|k| s.contains_key(*k))
            .collect();
        if let [a, b, ..] = aims.as_slice() {
            return Err(format!(
                "Step {n} points at {a} and {b}: a step points at one thing"
            ));
        }
        if s.contains_key("elements") && aims.first() != Some(&"pick") {
            return Err(format!("Step {n} has elements, which go with pick"));
        }
        if s.contains_key("label") && aims.first() != Some(&"pick") {
            return Err(format!("Step {n} has label, which goes with pick"));
        }
        if s.contains_key("to") && !matches!(aims.first(), Some(&"value" | &"option")) {
            return Err(format!("Step {n} has to, which goes with value or option"));
        }
        // the tool the step's box, value or option is of
        let open = |what: &str| {
            tool.ok_or_else(|| {
                format!(
                    "Step {n} names a {what} with no tool open: a step with command opens the tool first"
                )
            })
        };
        let said = |key: &str| {
            text(s, key).ok_or_else(|| format!("Step {n}'s {key} is a name: the {key}'s id"))
        };
        let aim = match aims.first().copied() {
            None => Aim::Note,
            Some("command") => {
                let name = said("command")?;
                let id = command_named(name, has)
                    .filter(|id| !id.starts_with("guide."))
                    .ok_or_else(|| {
                        format!(
                            "Step {n}: there is no command or tool called {name}: tool.list and command.list say what there is"
                        )
                    })?;
                match tool_of_command(id) {
                    Some(t) => {
                        tool = Some(t);
                        Aim::Tool(id, t)
                    }
                    None => Aim::Command(id),
                }
            }
            Some("pick") => {
                let t = open("box")?;
                let name = said("pick")?;
                let bare = name.strip_prefix("inputs.").unwrap_or(name);
                let input = t.inputs.iter().find(|i| i.id == bare).ok_or_else(|| {
                    let ids: Vec<&str> = t.inputs.iter().map(|i| i.id).collect();
                    format!(
                        "Step {n}: {} has no box called {name}: its boxes are {}",
                        t.title,
                        ids.join(", ")
                    )
                })?;
                // what an earlier step makes: {"step": n}
                let made_by = match s.get("elements") {
                    Some(Value::Object(o)) => {
                        let j = o
                            .get("step")
                            .and_then(Value::as_u64)
                            .filter(|_| o.len() == 1)
                            .ok_or_else(|| {
                                format!(
                                    "Step {n}'s elements are a name, a list of them, or \
                                     {{\"step\": n}}: what step n makes"
                                )
                            })? as usize;
                        let made = j
                            .checked_sub(1)
                            .and_then(|k| steps.get(k))
                            .map(|s: &Step| &s.aim);
                        match made {
                            Some(Aim::Outline { .. } | Aim::Tool(..)) => Some(j - 1),
                            Some(_) => {
                                return Err(format!(
                                    "Step {n}'s elements are what step {j} makes, and step \
                                     {j} makes nothing: an outline step makes a sketch, a \
                                     tool's step a feature"
                                ));
                            }
                            None => {
                                return Err(format!(
                                    "Step {n}'s elements are what step {j} makes: it names a \
                                     step before it"
                                ));
                            }
                        }
                    }
                    _ => None,
                };
                Aim::Pick {
                    input: input.id,
                    elements: s.get("elements").cloned().filter(|_| made_by.is_none()),
                    made_by,
                }
            }
            Some("value") => {
                let t = open("value")?;
                let name = said("value")?;
                let p = t.params.iter().find(|p| p.id == name).ok_or_else(|| {
                    let ids: Vec<&str> = t.params.iter().map(|p| p.id).collect();
                    format!(
                        "Step {n}: {} has no value called {name}: its values are {}",
                        t.title,
                        ids.join(", ")
                    )
                })?;
                let to = match s.get("to") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(v.as_f64().ok_or_else(|| {
                        format!("Step {n}'s to is the number Do This Step for Me types")
                    })?),
                };
                Aim::Value { param: p.id, to }
            }
            Some("option") => {
                let t = open("option")?;
                let name = said("option")?;
                let opt = t.options.iter().find(|x| x.id == name).ok_or_else(|| {
                    let ids: Vec<&str> = t.options.iter().map(|x| x.id).collect();
                    format!(
                        "Step {n}: {} has no option called {name}: its options are {}",
                        t.title,
                        ids.join(", ")
                    )
                })?;
                let to = match (s.get("to"), &opt.kind) {
                    (None | Some(Value::Null), _) => None,
                    (Some(Value::Bool(b)), OptKind::Switch { .. }) => Some(Choice::On(*b)),
                    (Some(_), OptKind::Switch { .. }) => {
                        return Err(format!("Step {n}: {name} is a switch: to is true or false"));
                    }
                    (Some(v), OptKind::OneOf { choices, .. }) => {
                        let word = v.as_str().unwrap_or_default();
                        let c = choices.iter().find(|c| c.id == word).ok_or_else(|| {
                            let ids: Vec<&str> = choices.iter().map(|c| c.id).collect();
                            format!("Step {n}: {name} is one of {}", ids.join(", "))
                        })?;
                        Some(Choice::Is(c.id))
                    }
                    (Some(_), OptKind::Text) => {
                        return Err(format!("Step {n}: {name} is not set from a step"));
                    }
                };
                Aim::Option { option: opt.id, to }
            }
            Some("ok") => {
                open("tool's OK")?;
                if s.get("ok") != Some(&Value::Bool(true)) {
                    return Err(format!("Step {n}'s ok is true"));
                }
                Aim::Ok
            }
            Some("outline") => {
                if tool.is_some() {
                    return Err(format!(
                        "Step {n} has an outline while a tool is open: its ok comes first"
                    ));
                }
                let o = s.get("outline").and_then(Value::as_object).ok_or_else(|| {
                    format!("Step {n}'s outline is a sketch: {{\"on\", \"shapes\"}}")
                })?;
                if let Some(k) = o
                    .keys()
                    .find(|k| !matches!(k.as_str(), "on" | "shapes" | "relations" | "dimensions"))
                {
                    return Err(format!(
                        "Step {n}'s outline takes on, shapes, relations and dimensions, not {k}"
                    ));
                }
                let on = o
                    .get("on")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("Step {n}'s outline goes on a plane, by its name"))?;
                let shapes = o
                    .get("shapes")
                    .cloned()
                    .ok_or_else(|| format!("Step {n}'s outline needs shapes"))?;
                let relations = o.get("relations").cloned().unwrap_or(Value::Null);
                let dimensions = o.get("dimensions").cloned().unwrap_or(Value::Null);
                outline_drawing(&shapes, &relations, &dimensions)
                    .map_err(|e| format!("Step {n}'s outline: {e}"))?;
                Aim::Outline {
                    on: on.to_owned(),
                    clicks: clicks_of(&shapes),
                    shapes,
                    relations,
                    dimensions,
                }
            }
            Some(_) => unreachable!("AIMS lists each key matched above"),
        };
        steps.push(Step {
            say: say.to_owned(),
            tip: tip.to_owned(),
            label: label.to_owned(),
            aim: aim.clone(),
            tool,
        });
        // the tool's OK ends the steps in it
        if aim == Aim::Ok {
            tool = None;
        }
    }
    Ok(Plan {
        title: title.to_owned(),
        steps,
    })
}

/// The drawing tool each of an outline's shapes is drawn with, by its
/// command, and how many curves it makes, in order: a rectangle by its
/// corners (Corner Rectangle) or its centre (Centre Rectangle), an arc by its
/// centre (Centrepoint Arc) or three points (3 Point Arc), a line or
/// polyline by Line, and each other shape by its own tool, the spline's
/// control points by Bezier.
pub fn tools_of(shapes: &Value) -> Vec<(&'static str, usize)> {
    shapes
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            let tool = match shape_of(s) {
                Some(("rectangle", v)) if v.is_array() => "sketch.rectangle",
                Some(("rectangle", _)) => "sketch.rectangle_center",
                Some(("arc", v)) if v.get("centre").is_some() => "sketch.arc_center",
                Some(("arc", _)) => "sketch.arc_three_point",
                Some(("circle", _)) => "sketch.circle",
                Some(("point", _)) => "sketch.point",
                Some(("ellipse", _)) => "sketch.ellipse",
                Some(("spline", _)) => "sketch.bezier",
                Some(("slot", _)) => "sketch.slot",
                Some(("polygon", _)) => "sketch.polygon",
                Some(("text", _)) => "sketch.text",
                _ => "sketch.line",
            };
            let mut d = crate::sketch::Drawing::default();
            let made = d
                .shapes(&Value::Array(vec![s.clone()]))
                .map(|_| {
                    d.ops
                        .iter()
                        .filter(|op| {
                            matches!(op, cad_protocol::sketch::SketchOp::AddGeometry { .. })
                        })
                        .count()
                })
                .unwrap_or(1);
            (tool, made)
        })
        .collect()
}

/// A shape's kind and what it says, as `sketch.make` reads one: its key
/// that names a shape (a text's `at` and `height` are beside it).
fn shape_of(s: &Value) -> Option<(&str, &Value)> {
    s.as_object()?
        .iter()
        .find(|(k, _)| crate::sketch::SHAPES.contains(&k.as_str()))
        .map(|(k, v)| (k.as_str(), v))
}

/// The words and capitals' height of an outline's first text, as the Text
/// tool's pane takes them.
pub fn text_of(shapes: &Value) -> Option<(String, f64)> {
    shapes.as_array()?.iter().find_map(|s| {
        let v = s.get("text")?;
        let words = match v {
            Value::String(w) => w.clone(),
            _ => v.get("text")?.as_str()?.to_owned(),
        };
        let height = v
            .get("height")
            .or_else(|| s.get("height"))
            .and_then(Value::as_f64)
            .unwrap_or(10.0);
        Some((words, height))
    })
}

/// Where a shape is clicked, in order, as the sketcher's tool for it takes
/// the clicks: a rectangle's corners (or its centre and a corner), a line's
/// ends, a polyline's points (its first again where it is closed), a
/// circle's centre and a point on it, an arc's centre, start and end (or its
/// start, end and a point it passes through), an ellipse's centre, the end
/// of its major axis and a point at its minor radius, a spline's control
/// points, a slot's two ends' centres and a point at its radius off its
/// centreline, a polygon's centre and first vertex, a text's start.
fn clicks_of(shapes: &Value) -> Vec<[f64; 2]> {
    let pt = |v: &Value| -> Option<[f64; 2]> {
        let a = v.as_array()?;
        Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])
    };
    let num = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64);
    let radius = |v: &Value| num(v, "radius").or_else(|| num(v, "diameter").map(|d| d / 2.));
    let polar = |c: [f64; 2], r: f64, a: f64| [c[0] + r * a.cos(), c[1] + r * a.sin()];
    let mut out = vec![];
    for s in shapes.as_array().into_iter().flatten() {
        let Some((kind, v)) = shape_of(s) else {
            continue;
        };
        match kind {
            "rectangle" => match v.as_array() {
                Some(two) => out.extend(two.iter().filter_map(pt)),
                None => {
                    if let (Some(c), Some(size)) =
                        (v.get("centre").and_then(pt), v.get("size").and_then(pt))
                    {
                        out.push(c);
                        out.push([c[0] + size[0] / 2., c[1] + size[1] / 2.]);
                    }
                }
            },
            "line" | "polyline" => {
                let points: Vec<[f64; 2]> =
                    v.as_array().into_iter().flatten().filter_map(pt).collect();
                let closed = s.get("closed").and_then(Value::as_bool) == Some(true);
                out.extend(&points);
                if let (true, Some(first)) = (closed, points.first()) {
                    out.push(*first);
                }
            }
            "circle" => {
                if let Some(c) = v.get("centre").and_then(pt) {
                    out.push(c);
                    out.push(polar(c, radius(v).unwrap_or(0.), 0.));
                }
            }
            "arc" => match v.get("centre").and_then(pt) {
                Some(c) => {
                    let r = radius(v).unwrap_or(0.);
                    let at = |k: &str| num(v, k).unwrap_or(0.).to_radians();
                    out.extend([c, polar(c, r, at("from")), polar(c, r, at("to"))]);
                }
                None => out.extend(
                    ["start", "end", "through"]
                        .into_iter()
                        .filter_map(|k| v.get(k).and_then(pt)),
                ),
            },
            "point" => out.extend(pt(v)),
            "ellipse" => {
                if let Some(c) = v.get("centre").and_then(pt) {
                    let a = num(v, "angle").unwrap_or(0.).to_radians();
                    out.push(c);
                    out.push(polar(c, num(v, "major").unwrap_or(0.), a));
                    out.push(polar(c, num(v, "minor").unwrap_or(0.), a + FRAC_PI_2));
                }
            }
            "spline" => {
                let points = v.get("points").unwrap_or(v);
                out.extend(points.as_array().into_iter().flatten().filter_map(pt));
            }
            "slot" => {
                if let (Some(a), Some(b)) = (v.get("from").and_then(pt), v.get("to").and_then(pt)) {
                    let r = radius(v).unwrap_or(0.);
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    let l = dx.hypot(dy).max(f64::EPSILON);
                    out.extend([a, b, [b[0] - dy / l * r, b[1] + dx / l * r]]);
                }
            }
            "polygon" => {
                if let Some(c) = v.get("centre").and_then(pt) {
                    let turn = num(v, "angle").unwrap_or(0.).to_radians();
                    out.push(c);
                    out.push(polar(c, radius(v).unwrap_or(0.), turn));
                }
            }
            "text" => out.push(
                v.get("at")
                    .or_else(|| s.get("at"))
                    .and_then(pt)
                    .unwrap_or([0., 0.]),
            ),
            _ => {}
        }
    }
    out
}

/// An outline's shapes, relations and dimensions as a sketch's operations,
/// each batch after the last; a value written as an expression of
/// variables is read as 1, the outline being only drawn.
pub fn outline_drawing(
    shapes: &Value,
    relations: &Value,
    dimensions: &Value,
) -> Result<crate::sketch::Drawing, String> {
    let mut d = crate::sketch::Drawing::default();
    d.shapes(shapes)?;
    if !relations.is_null() {
        d.relations(relations)?;
    }
    if !dimensions.is_null() {
        let values = |v: &str, _angle: bool| -> Result<f64, String> {
            match v.trim().strip_prefix('=') {
                Some(_) => Ok(1.),
                None => v
                    .trim()
                    .parse::<f64>()
                    .map_err(|_| format!("{v} is not a number")),
            }
        };
        d.dimensions_of(dimensions, &values)?;
    }
    Ok(d)
}

/// `help show`: how an agent shows the user how, as the skill points to it.
pub const HOW: &str = r#"When the user asks how to do something ("show me how to …", "how do I …"), show them in the app rather than doing it for them: guide.show puts the steps in the view, rings what to click next, lights what to click on the model, and checks each step itself as the user does it.

1. guide.begin first: the card shows at once, saying a plan is coming. Then read what you need (doc.tree, tool.get, element.list).
2. guide.show with the plan, one JSON object:

    {cli} guide.show '{"title": "Pattern the cube round the centre line", "steps": [
      {"say": "Click Circular Pattern on the Solids tab.", "tip": "It is the small button beside Linear.", "command": "circular_pattern"},
      {"say": "Click a face of the cube.", "pick": "features", "elements": "Boss-Extrude1", "label": "Any face of the cube"},
      {"say": "Click the centre line.", "pick": "axis", "elements": "Sketch2:Geo0", "label": "The centre line"},
      {"say": "Type how many you want in Instances, for example 6.", "value": "count", "to": 6},
      {"say": "Leave Equal spacing on: the copies share the whole 360°.", "option": "equal"},
      {"say": "Click OK, or press ↵.", "ok": true}]}'

Send the whole job as one plan, from the first click to the last. A step can pick what an earlier step makes ({"step": n}, below), so no part of the job waits for a second plan.

3. guide.wait, again each time it answers: it answers when the user finishes a step, goes off the plan, asks for a new plan or ends the guide, or after `seconds` (50 when not said, 300 at most). On state "asked", make a new plan from where the user is now (doc.tree) and guide.show it; on "done" or "ended", stop.

The card always offers Next, so the user can go on past a step they did another way. Still write each step so the app sees it done when the user does it: Next is for when they do it another way.

A step has `say`, what the user does, as one instruction ("Click …", "Type …"), an optional `tip`, one sentence (a shortcut, or why), and points at one thing:

- command: a tool, as feature.make's tool, or one of the app's commands (command.list). A tool's command opens it, and the steps after it are in that tool until its ok.
- pick: a box of the tool, by its id (tool.get), with elements: what to click, named as feature.make's picks are (help picks), and label: a few words shown beside them in the view ("The centre line"). They are lit in the view, and Do This Step for Me clicks them. For something an earlier step makes, elements is {"step": n}: the sketch outline step n keeps, or the feature tool step n's OK makes.
- value: a value of the tool, by its id, with to: what Do This Step for Me types. The step is done when the user enters a value.
- option: an option of the tool, with to: the choice's id, or true or false. Without to, it is a tip about the option, and Next goes on.
- ok: true, the tool's OK.
- outline: a sketch for the user to draw, as sketch.make takes one, on a plane by name: {"on": "Top Plane", "shapes": [...], "relations": [...], "dimensions": [...]}. It shows faint on its plane with the order to click in, its relations and dimensions with it, and is never picked or snapped to. With relations or dimensions, the card asks the user to add them until the sketch is fully defined (Exit Sketch still keeps it). The app leads the user through the sketch: it rings the plane, then New Sketch, then the drawing tool, then Exit Sketch. Write no steps for those, and in say, describe the sketch, not how to start or leave it; each shape is drawn with its own tool, which the card names (say how many sides a polygon has). The step is done once the sketch is kept with a curve near each of the outline's (drawn roughly is enough: the dimensions make it exact), or by Next. Do This Step for Me makes the sketch. Not inside a tool's steps.
- none of these: a note, and Next goes on.

Reference Image (command ref_image.new, tool.get ref_image.new) lays a picture on a plane to model over; it makes no feature. Its boxes: plane (elements: the plane by name, as "Top Plane"), then image: the user's own file, so give it no elements; its step rings Choose Image… and is done once a picture is chosen. Its values: x1, y1, x2, y2, the picture's left, bottom, right and top edges in mm from the plane's origin along the plane's axes, and opacity, a percentage. Its option keep_aspect (Maintain aspect ratio, on to start) keeps the picture's proportions: a change to x1 or x2 moves y2, one to y1 or y2 moves x2. Then ok. The user can also drag its corners in the view.

In say, name things as the user sees them: the button's name, the box's heading. The app finds each target wherever this user's layout draws it (another tab, under More) and rings the clicks on the way itself: write no steps for those. Do not change the part while the guide shows: the user is doing it.

Show the user how to model it well, not only which buttons to click. A sketch that is modelled well:
- is placed on the origin: a corner on it, or the shape symmetric about it (Midpoint, or Symmetric about a centre line);
- has a relation for each thing that is straight, level or equal, and a dimension for each size, until it is fully defined;
- uses Equal for sizes that must match, rather than the same dimension twice, so a change is made once.

Match the detail to the user. If they say they are stuck or new, or their part is empty or its sketches are not fully defined, give these basics: put every relation and dimension in the outline, and say why in a tip (a fully defined sketch changes only when a dimension is changed). If their part's sketches are already fully defined, or they ask about one tool, they know the basics: the outline needs only its dimensions, and one tip at most.
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use cad_commands::CommandRegistry;
    use serde_json::json;

    /// A plan read against every built-in command, as the app reads one.
    fn plan(v: Value) -> Result<Plan, String> {
        let reg = CommandRegistry::with_builtins();
        read(&v, &|c| reg.get(c).map(|s| s.id.0))
    }

    /// A plan of these steps.
    fn steps(steps: Value) -> Result<Plan, String> {
        plan(json!({"title": "A plan", "steps": steps}))
    }

    /// The plan's refusal, which must name `why`.
    fn refused(v: Value, why: &str) {
        match plan(v.clone()) {
            Ok(_) => panic!("{v} was read"),
            Err(e) => assert!(e.contains(why), "{v}: {e:?} does not say {why:?}"),
        }
    }

    fn refused_steps(s: Value, why: &str) {
        refused(json!({"title": "A plan", "steps": s}), why);
    }

    /// The plan `help show` gives as its example reads as it is written, so
    /// help never shows the agent a plan the app refuses.
    #[test]
    fn the_plan_help_shows_reads() {
        let at = HOW.find("guide.show '").expect("help has an example") + "guide.show '".len();
        let len = HOW[at..].find("'\n").expect("the example ends");
        let v: Value = serde_json::from_str(&HOW[at..at + len]).expect("the example is JSON");
        let p = plan(v).expect("the example reads");
        assert_eq!(p.steps.len(), 6);
        assert!(matches!(
            p.steps[0].aim,
            Aim::Tool("feature.circular_pattern", _)
        ));
        assert!(
            p.steps
                .iter()
                .all(|s| s.tool.map(|t| t.id) == Some("feature.circular_pattern")),
            "every step is in the tool its first opens"
        );
        assert_eq!(
            p.steps[3].aim,
            Aim::Value {
                param: "count",
                to: Some(6.0)
            }
        );
        assert_eq!(
            p.steps[4].aim,
            Aim::Option {
                option: "equal",
                to: None
            }
        );
        assert_eq!(p.steps[5].aim, Aim::Ok);
        assert_eq!(p.steps[1].label, "Any face of the cube");
    }

    /// A tool is named as feature.make names it, by its command or by its
    /// title; any other command by its id. The guide's own are not steps.
    #[test]
    fn a_tool_is_named_by_its_command_its_id_or_its_title() {
        for name in [
            "circular_pattern",
            "feature.circular_pattern",
            "circular pattern",
        ] {
            let p = steps(json!([{"say": "Open it.", "command": name}])).expect(name);
            assert!(
                matches!(p.steps[0].aim, Aim::Tool("feature.circular_pattern", _)),
                "{name}: {:?}",
                p.steps[0].aim
            );
        }
        // a cut opens Extrude's contract, cutting
        let p = steps(json!([{"say": "Cut.", "command": "feature.cut"}])).unwrap();
        assert!(matches!(p.steps[0].aim, Aim::Tool("feature.cut", t) if t.id == "feature.extrude"));
        let p = steps(json!([{"say": "Fit.", "command": "view.fit"}])).unwrap();
        assert_eq!(p.steps[0].aim, Aim::Command("view.fit"));
        assert_eq!(p.steps[0].tool, None);
        refused_steps(
            json!([{"say": "Next.", "command": "guide.next"}]),
            "no command or tool called guide.next",
        );
        refused_steps(
            json!([{"say": "Go.", "command": "nothing.here"}]),
            "no command or tool called nothing.here",
        );
    }

    /// The tool's OK ends the steps in it: a box after it names no tool.
    #[test]
    fn ok_ends_the_steps_in_its_tool() {
        let p = steps(json!([
            {"say": "Open it.", "command": "circular_pattern"},
            {"say": "OK.", "ok": true},
            {"say": "Done.", "label": "x", "pick": "axis"}]));
        assert!(
            p.unwrap_err()
                .contains("Step 3 names a box with no tool open")
        );
        let p = steps(json!([
            {"say": "Open it.", "command": "circular_pattern"},
            {"say": "OK.", "ok": true},
            {"say": "Look."}]))
        .unwrap();
        assert_eq!(
            p.steps[1].tool.map(|t| t.id),
            Some("feature.circular_pattern")
        );
        assert_eq!(p.steps[2].tool, None);
        assert_eq!(p.steps[2].aim, Aim::Note);
    }

    /// What is wrong with a plan is said, naming the step, before anything
    /// shows.
    #[test]
    fn a_plan_wrong_says_what_is_wrong_with_it() {
        refused(json!([]), "A plan is an object");
        refused(json!({"title": "t", "steps": [], "x": 1}), "not x");
        refused(json!({"steps": [{"say": "a"}]}), "Type a title");
        refused(json!({"title": "t"}), "needs steps");
        refused(json!({"title": "t", "steps": []}), "at least one step");
        let many: Vec<Value> = (0..=MOST_STEPS).map(|_| json!({"say": "a"})).collect();
        refused(json!({"title": "t", "steps": many}), "at most 40 steps");
        refused_steps(json!(["a"]), "Step 1 is not an object");
        refused_steps(json!([{"say": "a", "where": 1}]), "Step 1 has where");
        refused_steps(json!([{"tip": "a"}]), "Step 1 needs say");
        refused_steps(
            json!([{"say": "x".repeat(MOST_WORDS + 1)}]),
            "too much for the card",
        );
        let open = json!({"say": "Open it.", "command": "circular_pattern"});
        refused_steps(
            json!([open, {"say": "a", "pick": "axis", "ok": true}]),
            "points at pick and ok",
        );
        refused_steps(
            json!([open, {"say": "a", "elements": "Edge1"}]),
            "elements, which go with pick",
        );
        refused_steps(
            json!([open, {"say": "a", "label": "x"}]),
            "label, which goes with pick",
        );
        refused_steps(
            json!([open, {"say": "a", "ok": true, "to": 1}]),
            "to, which goes with value or option",
        );
        refused_steps(
            json!([{"say": "a", "value": "count"}]),
            "names a value with no tool open",
        );
        refused_steps(
            json!([open, {"say": "a", "pick": "edges"}]),
            "no box called edges: its boxes are features, bodies, axis",
        );
        refused_steps(
            json!([open, {"say": "a", "value": "radius"}]),
            "no value called radius: its values are count, angle",
        );
        refused_steps(
            json!([open, {"say": "a", "value": "count", "to": "six"}]),
            "the number Do This Step for Me types",
        );
        refused_steps(
            json!([open, {"say": "a", "option": "colour"}]),
            "no option called colour",
        );
        refused_steps(
            json!([open, {"say": "a", "option": "equal", "to": "yes"}]),
            "equal is a switch",
        );
        refused_steps(
            json!([open, {"say": "a", "option": "of", "to": "faces"}]),
            "of is one of features, bodies",
        );
        refused_steps(
            json!([open, {"say": "a", "ok": false}]),
            "Step 2's ok is true",
        );
        refused_steps(
            json!([open, {"say": "a", "pick": 3}]),
            "Step 2's pick is a name",
        );
        let outline = json!({"on": "Top Plane", "shapes": [{"line": [[0, 0], [10, 0]]}]});
        refused_steps(
            json!([open, {"say": "a", "outline": outline}]),
            "an outline while a tool is open",
        );
        refused_steps(
            json!([{"say": "a", "outline": "Top Plane"}]),
            "outline is a sketch",
        );
        refused_steps(
            json!([{"say": "a", "outline": {"on": "Top Plane", "shapes": [], "name": "s"}}]),
            "not name",
        );
        refused_steps(
            json!([{"say": "a", "outline": {"shapes": []}}]),
            "goes on a plane",
        );
        refused_steps(
            json!([{"say": "a", "outline": {"on": "Top Plane"}}]),
            "needs shapes",
        );
        refused_steps(
            json!([{"say": "a", "outline": {"on": "Top Plane", "shapes": [{"blob": [0, 0]}]}}]),
            "Step 1's outline:",
        );
    }

    /// A step picks what an earlier step makes, `{"step": n}` counted from
    /// 1: the sketch an outline step keeps, the feature a tool step's OK
    /// makes. Only an earlier step that makes something is named.
    #[test]
    fn a_pick_names_what_an_earlier_step_makes() {
        let outline = json!({"say": "Draw a square.", "outline": {"on": "Top Plane",
            "shapes": [{"rectangle": [[0, 0], [20, 20]]}]}});
        let p = steps(json!([
            outline,
            {"say": "Extrude.", "command": "extrude"},
            {"say": "Click the sketch.", "pick": "profile", "elements": {"step": 1}},
            {"say": "OK.", "ok": true},
            {"say": "Pattern.", "command": "circular_pattern"},
            {"say": "Click the block.", "pick": "features", "elements": {"step": 2}}]))
        .unwrap();
        assert_eq!(
            p.steps[2].aim,
            Aim::Pick {
                input: "profile",
                elements: None,
                made_by: Some(0)
            }
        );
        assert_eq!(
            p.steps[5].aim,
            Aim::Pick {
                input: "features",
                elements: None,
                made_by: Some(1)
            }
        );
        let open = json!({"say": "Extrude.", "command": "extrude"});
        let pick = |n: Value| json!({"say": "Click it.", "pick": "profile", "elements": n});
        refused_steps(
            json!([open, pick(json!({"step": 2}))]),
            "names a step before it",
        );
        refused_steps(
            json!([open, pick(json!({"step": 3}))]),
            "names a step before it",
        );
        refused_steps(
            json!([open, pick(json!({"step": 0}))]),
            "names a step before it",
        );
        refused_steps(
            json!([{"say": "Look."}, open, pick(json!({"step": 1}))]),
            "step 1 makes nothing",
        );
        refused_steps(
            json!([open, pick(json!({"step": 1, "or": 2}))]),
            "{\"step\": n}",
        );
        // a name or a list of them is kept for the app to find on the part
        let p = steps(json!([open, pick(json!(["Sketch1"]))])).unwrap();
        assert_eq!(
            p.steps[1].aim,
            Aim::Pick {
                input: "profile",
                elements: Some(json!(["Sketch1"])),
                made_by: None
            }
        );
    }

    /// An outline's clicks are where the sketcher's tools are clicked, in
    /// order, shape by shape.
    #[test]
    fn an_outlines_clicks_are_where_its_tools_are_clicked() {
        let shapes = json!([
            {"rectangle": [[0, 0], [40, 20]]},
            {"rectangle": {"centre": [0, 0], "size": [40, 20]}},
            {"line": [[1, 2], [3, 4]]},
            {"polyline": [[0, 0], [5, 0], [5, 5]], "closed": true},
            {"circle": {"centre": [10, 0], "radius": 5}},
            {"circle": {"centre": [0, 10], "diameter": 4}},
            {"point": [7, 8]},
            {"arc": {"centre": [0, 0], "radius": 10, "from": 0, "to": 90}},
            {"arc": {"start": [10, 0], "through": [0, 10], "end": [-10, 0]}},
            {"ellipse": {"centre": [0, 0], "major": 8, "minor": 3, "angle": 90}},
            {"spline": [[0, 0], [10, 10], [20, 0]]},
            {"spline": {"points": [[0, 0], [5, 5], [10, 0]], "degree": 2}},
            {"slot": {"from": [0, 0], "to": [20, 0], "radius": 3}},
            {"polygon": {"centre": [0, 0], "radius": 10, "sides": 6, "angle": 90}},
            {"text": "AB", "at": [5, 5]}]);
        let p = steps(json!([{"say": "Draw.", "outline": {"on": "Top Plane", "shapes": shapes}}]))
            .unwrap();
        let Aim::Outline { clicks, .. } = &p.steps[0].aim else {
            panic!("an outline: {:?}", p.steps[0].aim);
        };
        let want: Vec<[f64; 2]> = vec![
            // corners; centre and a corner
            [0., 0.],
            [40., 20.],
            [0., 0.],
            [20., 10.],
            // a line's ends; a closed polyline's points, the first again
            [1., 2.],
            [3., 4.],
            [0., 0.],
            [5., 0.],
            [5., 5.],
            [0., 0.],
            // a circle's centre and a point on it
            [10., 0.],
            [15., 0.],
            [0., 10.],
            [2., 10.],
            [7., 8.],
            // Centrepoint Arc: centre, start, end; 3 Point Arc: start, end,
            // the point it passes through
            [0., 0.],
            [10., 0.],
            [0., 10.],
            [10., 0.],
            [-10., 0.],
            [0., 10.],
            // an ellipse's centre, its major axis' end, its minor radius
            [0., 0.],
            [0., 8.],
            [-3., 0.],
            // control points
            [0., 0.],
            [10., 10.],
            [20., 0.],
            [0., 0.],
            [5., 5.],
            [10., 0.],
            // a slot's ends' centres, then its radius off the centreline
            [0., 0.],
            [20., 0.],
            [20., 3.],
            // a polygon's centre and first vertex
            [0., 0.],
            [0., 10.],
            // where a text starts
            [5., 5.],
        ];
        assert_eq!(clicks.len(), want.len(), "{clicks:?}");
        for (k, (c, w)) in clicks.iter().zip(&want).enumerate() {
            assert!(
                (c[0] - w[0]).abs() < 1e-9 && (c[1] - w[1]).abs() < 1e-9,
                "click {k}: {c:?}, not {w:?}"
            );
        }
    }

    /// Each shape names the tool it is drawn with and how many curves it
    /// makes, and those add up to the outline's curves, which the guide
    /// counts through shape by shape.
    #[test]
    fn each_shape_says_its_tool_and_its_curves() {
        let shapes = json!([
            {"rectangle": [[0, 0], [40, 20]]},
            {"rectangle": {"centre": [0, 0], "size": [40, 20]}},
            {"circle": {"centre": [10, 0], "radius": 5}},
            {"arc": {"centre": [0, 0], "radius": 5, "from": 0, "to": 90}},
            {"arc": {"start": [10, 0], "through": [0, 10], "end": [-10, 0]}},
            {"point": [1, 1]},
            {"polyline": [[0, 0], [5, 0], [5, 5]]},
            {"line": [[0, 0], [0, 9]], "name": "l", "construction": true},
            {"ellipse": {"centre": [0, 0], "major": 8, "minor": 3}},
            {"spline": [[0, 0], [10, 10], [20, 0]]},
            {"slot": {"from": [0, 0], "to": [20, 0], "radius": 3}},
            {"polygon": {"centre": [0, 0], "radius": 10, "sides": 6}},
            {"text": "I", "at": [5, 5]}]);
        let tools = tools_of(&shapes);
        let names: Vec<&str> = tools.iter().map(|t| t.0).collect();
        assert_eq!(
            names,
            [
                "sketch.rectangle",
                "sketch.rectangle_center",
                "sketch.circle",
                "sketch.arc_center",
                "sketch.arc_three_point",
                "sketch.point",
                "sketch.line",
                "sketch.line",
                "sketch.ellipse",
                "sketch.bezier",
                "sketch.slot",
                "sketch.polygon",
                "sketch.text",
            ]
        );
        assert_eq!(tools[0].1, 4, "a rectangle is four lines");
        assert_eq!(tools[2].1, 1);
        assert_eq!(tools[6].1, 2, "three points, two lines");
        assert_eq!(tools[7].1, 1);
        assert_eq!(tools[10].1, 4, "a slot is two lines and two arcs");
        let d = outline_drawing(&shapes, &Value::Null, &Value::Null).unwrap();
        let curves = d
            .ops
            .iter()
            .filter(|op| matches!(op, cad_protocol::sketch::SketchOp::AddGeometry { .. }))
            .count();
        assert_eq!(tools.iter().map(|t| t.1).sum::<usize>(), curves);
        assert_eq!(text_of(&shapes), Some(("I".to_owned(), 10.0)));
        assert_eq!(
            text_of(&json!([{"text": {"text": "AB", "height": 5}}])),
            Some(("AB".to_owned(), 5.0))
        );
    }

    /// An outline is only drawn, so a dimension written as an expression of
    /// the part's variables reads; one that is neither is refused.
    #[test]
    fn an_outlines_dimension_may_be_an_expression() {
        let shapes = json!([{"line": [[0, 0], [10, 0]], "name": "a"}]);
        let relations = json!([{"horizontal": "a"}]);
        let d = outline_drawing(
            &shapes,
            &relations,
            &json!([{"distance": "a", "value": "=width/2"}]),
        )
        .unwrap();
        assert!(!d.ops.is_empty());
        let e = outline_drawing(
            &shapes,
            &Value::Null,
            &json!([{"distance": "a", "value": "wide"}]),
        )
        .unwrap_err();
        assert!(e.contains("wide is not a number"), "{e}");
        refused_steps(
            json!([{"say": "a", "outline": {"on": "Top Plane", "shapes": shapes,
                "relations": [{"horizontal": "b"}]}}]),
            "Step 1's outline:",
        );
    }
}
