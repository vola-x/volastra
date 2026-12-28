//! The script's functions for the tools: one for
//! each tool contract in `cad_tools::ALL` that makes or changes bodies,
//! curves or reference geometry, its named arguments the contract's input,
//! param and option ids. Nothing is written by hand per tool but a name that
//! is not the contract's ([`NAMES`]) and whether each contract is a function
//! or why not ([`SCRIPTED`]), a row for every contract in `ALL`, so a tool
//! added does not compile until its row says which. The Ruby that
//! defines them ([`ruby`]) and the reference a person reads ([`reference`])
//! are made from the same table.
//!
//! Here, beside the contracts, rather than in the script's runtime
//! (`cad-algo`, which re-exports it as `functions`), so the command
//! line's help reads the reference without mruby.
//!
//! A call's key takes its kind from the contract's id, never from the name
//! here, so a function renamed moves no element's id.

use crate::{ALL, OptKind, Options, ParamKind, Tool, Value, When};
use std::fmt::Write;

/// The functions whose name is not their contract's id without its area.
pub const NAMES: &[(&str, &str)] = &[("feature.cut_bodies", "cut")];

/// One tool's function.
#[derive(Clone, Debug)]
pub struct Function {
    pub name: &'static str,
    pub tool: &'static Tool,
    /// The arguments it takes by place, in order: its required inputs as the
    /// tool starts, then its main value. Under other options it takes others
    /// ([`positional_with`], [`positional_otherwise`]).
    pub positional: Vec<&'static str>,
}

/// The contract's id without its area: the kind a call's key counts by.
pub fn kind_of(tool: &'static Tool) -> &'static str {
    tool.id.split_once('.').map_or(tool.id, |(_, k)| k)
}

/// The script's name for `tool`.
pub fn name_of(tool: &'static Tool) -> &'static str {
    NAMES
        .iter()
        .find(|(id, _)| *id == tool.id)
        .map_or_else(|| kind_of(tool), |(_, n)| *n)
}

/// Why a sheet metal tool is no function of a script.
const SHEET_METAL_LATER: &str = "Sheet metal is not built for algorithmic parts yet";

/// Why an assembly's tool is none.
const ASSEMBLY_TOOL: &str = "That is an assembly's tool: an algorithmic part is a part";

/// Each tool of [`ALL`], in its order, with whether a script calls it: none
/// where it does (its function made from its contract), else why not, which
/// the function of its name raises. A tool put in `ALL` does not compile
/// until it has its row here: whoever adds a tool says
/// whether an algorithmic part can make it.
pub const SCRIPTED: &[(&str, Option<&str>)] = &[
    ("feature.revolve", None),
    ("feature.fillet", None),
    ("feature.cut_bodies", None),
    ("feature.loft", None),
    ("feature.extrude", None),
    ("feature.boundary", None),
    (
        "feature.bridge_curve",
        Some("Bridge Curve is retired: it makes no new curves"),
    ),
    ("feature.base_flange", Some(SHEET_METAL_LATER)),
    ("feature.edge_flange", Some(SHEET_METAL_LATER)),
    ("feature.hem", Some(SHEET_METAL_LATER)),
    ("feature.normal_cut", Some(SHEET_METAL_LATER)),
    ("feature.break_corner", Some(SHEET_METAL_LATER)),
    ("feature.corner_relief", Some(SHEET_METAL_LATER)),
    ("feature.bend_notch", Some(SHEET_METAL_LATER)),
    ("feature.sketched_bend", Some(SHEET_METAL_LATER)),
    ("feature.jog", Some(SHEET_METAL_LATER)),
    ("feature.tab", Some(SHEET_METAL_LATER)),
    ("feature.closed_corner", Some(SHEET_METAL_LATER)),
    ("feature.velar", None),
    ("feature.knit", None),
    ("feature.sweep", None),
    ("feature.draft", None),
    ("feature.shell", None),
    ("feature.projected_curve", None),
    ("feature.thicken", None),
    ("feature.offset_surface", None),
    ("feature.extend_surface", None),
    ("feature.delete_face", None),
    (
        "feature.repair_surface",
        Some("Repair Surface is not built for algorithmic parts yet"),
    ),
    ("feature.split_surface", None),
    ("feature.axis", None),
    ("feature.point", None),
    ("feature.plane", None),
    ("feature.mirror", None),
    ("feature.combine", None),
    ("feature.delete_body", None),
    ("feature.hole", None),
    ("feature.linear_pattern", None),
    ("feature.circular_pattern", None),
    ("feature.move_bodies", None),
    ("feature.scale", None),
    (
        "feature.import",
        Some("A script reads no file: an algorithmic part is made by its script alone"),
    ),
    ("assembly.mate", Some(ASSEMBLY_TOOL)),
];

const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

// Every tool of ALL has its row in SCRIPTED, in ALL's order, and each row is
// a tool's: a tool added, taken away or moved does not compile until its row
// says the same.
const _: () = {
    assert!(
        SCRIPTED.len() == ALL.len(),
        "cad_tools::script::SCRIPTED must have a row for each tool of ALL, in its order: say whether a script calls the tool (None) or why not"
    );
    let mut i = 0;
    while i < ALL.len() {
        assert!(
            same(SCRIPTED[i].0, ALL[i].id),
            "cad_tools::script::SCRIPTED must have a row for each tool of ALL, in its order: say whether a script calls the tool (None) or why not"
        );
        i += 1;
    }
};

/// Why `tool` is no function of a script; none where it is one
/// ([`SCRIPTED`]).
pub fn refusal(tool: &Tool) -> Option<&'static str> {
    SCRIPTED
        .iter()
        .find(|(id, _)| *id == tool.id)
        .map_or(Some(ASSEMBLY_TOOL), |(_, why)| *why)
}

/// The arguments `tool`'s function takes by place as the tool starts.
fn positional(tool: &'static Tool) -> Vec<&'static str> {
    positional_with(tool, &tool.defaults())
}

/// The arguments `tool`'s function takes by place under `options`, the
/// options a call gives by name (never by place): its required inputs under
/// them, then its main value. A mirror's first is its features, and with
/// `of: :bodies` its bodies.
pub fn positional_with(tool: &'static Tool, options: &Options) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = tool
        .inputs_now(options)
        .filter(|i| !i.optional && i.count.least() > 0)
        .map(|i| i.id)
        .collect();
    out.extend(tool.params_now(options).filter(|p| p.main).map(|p| p.id));
    out
}

/// What `tool`'s function takes by place under each option's value that
/// changes it from [`Function::positional`], the option as a script writes
/// it: `("of: :bodies", ["bodies", "plane"])`.
pub fn positional_otherwise(tool: &'static Tool) -> Vec<(String, Vec<&'static str>)> {
    let first = positional(tool);
    let mut out: Vec<(String, Vec<&'static str>)> = vec![];
    for o in tool.options {
        let values: Vec<(String, Value)> = match &o.kind {
            OptKind::OneOf { choices, .. } => choices
                .iter()
                .filter(|c| c.built)
                .map(|c| {
                    (
                        format!("{}: :{}", o.id, c.id),
                        Value::Choice(c.id.to_owned()),
                    )
                })
                .collect(),
            OptKind::Switch {
                default,
                built: true,
                ..
            } => vec![(format!("{}: {}", o.id, !default), Value::Switch(!default))],
            OptKind::Switch { .. } | OptKind::Text => vec![],
        };
        for (said, value) in values {
            let mut options = tool.defaults();
            options.set(o.id, value);
            let p = positional_with(tool, &options);
            if p != first && !out.iter().any(|(_, q)| *q == p) {
                out.push((said, p));
            }
        }
    }
    out
}

/// How an option's value is written: in a script (`of: :bodies`) or on the
/// command line (`of=bodies`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spelling {
    Script,
    Command,
}

/// The options an input, a value or an option of `tool` is asked for under,
/// as `spelling` writes them: `of: :bodies`. Empty where it always is.
pub fn only_with(tool: &Tool, only: &[When], spelling: Spelling) -> String {
    let choices = |o: &str, ids: &[&str]| -> String {
        let words: Vec<String> = ids
            .iter()
            .map(|c| match spelling {
                Spelling::Script => format!(":{c}"),
                Spelling::Command => (*c).to_owned(),
            })
            .collect();
        match spelling {
            Spelling::Script => format!("{o}: {}", words.join(" or ")),
            Spelling::Command => format!("{o}={}", words.join(" or ")),
        }
    };
    let switch = |o: &str, on: bool| match spelling {
        Spelling::Script => format!("{o}: {on}"),
        Spelling::Command => format!("{o}={on}"),
    };
    let all: Vec<String> = only
        .iter()
        .map(|w| match *w {
            When::Is(o, ids) => choices(o, ids),
            When::IsNot(o, ids) => {
                // the choices it is asked for under, where the option says
                let others: Vec<&str> = tool
                    .options
                    .iter()
                    .find(|x| x.id == o)
                    .map(|x| match &x.kind {
                        OptKind::OneOf { choices, .. } => choices
                            .iter()
                            .filter(|c| c.built && !ids.contains(&c.id))
                            .map(|c| c.id)
                            .collect(),
                        _ => vec![],
                    })
                    .unwrap_or_default();
                choices(o, &others)
            }
            When::On(o) => switch(o, true),
            When::Off(o) => switch(o, false),
        })
        .collect();
    all.join(" and ")
}

/// Every tool's function.
pub fn functions() -> Vec<Function> {
    ALL.iter()
        .copied()
        .filter(|t| refusal(t).is_none())
        .map(|tool| Function {
            name: name_of(tool),
            tool,
            positional: positional(tool),
        })
        .collect()
}

/// The function called `name`.
pub fn function(name: &str) -> Option<Function> {
    functions().into_iter().find(|f| f.name == name)
}

/// The contracts a script has no function for, each by the name it would
/// have, and why.
pub fn refused() -> Vec<(&'static str, &'static str)> {
    ALL.iter()
        .copied()
        .filter_map(|t| Some((name_of(t), refusal(t)?)))
        .collect()
}

/// The Ruby that defines every function: each sends its arguments as they
/// were given, and the engine reads them by the contract
/// (`Script.tool`), so a word Ruby keeps for itself (`end:`) is an argument
/// too; each refused one says why.
pub fn ruby() -> String {
    let mut out = String::new();
    for f in functions() {
        let _ = writeln!(
            out,
            "def {}(*a, name: nil, **k)\n  Script.tool({:?}, {:?}, name, a, k)\nend",
            f.name,
            f.name,
            kind_of(f.tool)
        );
    }
    for (name, why) in refused() {
        let _ = writeln!(
            out,
            "def {name}(*a, **k)\n  raise RefusedError, {why:?}\nend"
        );
    }
    out
}

/// An input's prompt as a script's reader takes it: what it is, not where
/// to click for it in the app.
pub fn prompt_said(prompt: &str) -> String {
    let out = ["Select ", "Click "]
        .iter()
        .find_map(|verb| prompt.strip_prefix(verb))
        .unwrap_or(prompt);
    out.replace(", or their rows in the Outliner", "")
        .replace(", or its row in the Outliner", "")
}

/// What a value of `kind` is, as the reference says it.
fn unit(kind: ParamKind) -> &'static str {
    match kind {
        ParamKind::Length => "a length",
        ParamKind::Angle => "an angle",
        ParamKind::Count => "a whole number",
        ParamKind::Factor => "a number",
    }
}

/// Every tool's function as a person reads it: its name, what it takes by
/// place, and each named argument with what it is (an id the contract has
/// under several options, once, each meaning beside the others).
pub fn reference() -> String {
    let mut out = String::new();
    for f in functions() {
        let t = f.tool;
        let _ = writeln!(
            out,
            "{}({}) — {}",
            f.name,
            f.positional.join(", "),
            t.title.english()
        );
        for (said, p) in positional_otherwise(t) {
            let _ = writeln!(out, "  with {said}, by place: {}({})", f.name, p.join(", "));
        }
        let mut said: Vec<(&str, Vec<String>)> = vec![];
        let mut say = |id: &'static str, what: String| match said.iter_mut().find(|(i, _)| *i == id)
        {
            Some((_, all)) if !all.contains(&what) => all.push(what),
            Some(_) => {}
            None => said.push((id, vec![what])),
        };
        for i in t.inputs.iter().filter(|i| i.built) {
            let many = match i.count.most() {
                Some(1) => "one",
                _ => "one or more",
            };
            let need = if i.optional || i.count.least() == 0 {
                ", optional"
            } else {
                ""
            };
            say(
                i.id,
                format!(
                    "{} ({many}{need}): {}",
                    i.label.english(),
                    prompt_said(i.prompt.english())
                ),
            );
        }
        for p in t.params {
            say(
                p.id,
                format!(
                    "{}, {} (as the tool starts, {})",
                    p.label.english(),
                    unit(p.kind),
                    p.default
                ),
            );
        }
        for o in t.options {
            match &o.kind {
                OptKind::OneOf {
                    choices, default, ..
                } => {
                    let words: Vec<&str> =
                        choices.iter().filter(|c| c.built).map(|c| c.id).collect();
                    say(
                        o.id,
                        format!(
                            "{}, one of {}{}",
                            o.label.english(),
                            words.join(", "),
                            match (default, o.id) {
                                (Some(d), _) => format!(" (as the tool starts, {d})"),
                                // what a script that says neither gets
                                // (a wall drawn on a plate's
                                // face was cut out of it)
                                (None, "operation") => " (with neither, it cuts where it \
                                    starts inside a body and adds elsewhere)"
                                    .to_owned(),
                                (None, _) => String::new(),
                            }
                        ),
                    );
                }
                OptKind::Switch { default, built, .. } if *built => {
                    say(
                        o.id,
                        format!(
                            "{}, true or false (as the tool starts, {default})",
                            o.label.english()
                        ),
                    );
                }
                OptKind::Switch { .. } | OptKind::Text => {}
            }
        }
        for (id, all) in said {
            let _ = writeln!(out, "  {id}: {}", all.join("; or "));
        }
        let _ = writeln!(out, "  name: what the feature is called (optional)");
        out.push('\n');
    }
    for (name, why) in refused() {
        let _ = writeln!(out, "{name}: refused. {why}.");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The functions' names are each one's alone, and none is a refused
    /// tool's; each name in [`NAMES`] is a tool's; sheet metal is refused.
    #[test]
    fn every_function_has_a_name_of_its_own() {
        let names: Vec<&str> = functions().iter().map(|f| f.name).collect();
        let mut sorted = names.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            names.len(),
            "two functions share a name: {names:?}"
        );
        for (name, _) in refused() {
            assert!(
                !names.contains(&name),
                "{name} is both a function and refused"
            );
        }
        for (id, name) in NAMES {
            assert!(ALL.iter().any(|t| t.id == *id), "NAMES names no tool {id}");
            assert!(names.contains(name), "{name} is no function");
        }
        for t in crate::SHEET_METAL {
            assert_eq!(refusal(t), Some(SHEET_METAL_LATER), "{}", t.id);
        }
        assert_eq!(functions().len() + refused().len(), ALL.len());
    }

    /// What a function takes by place follows the options given by name: a
    /// mirror's or a pattern's first is its bodies with `of: :bodies`, and the
    /// reference says so; an option asked for only under
    /// another says which.
    #[test]
    fn by_place_follows_the_options() {
        let mirror = function("mirror").expect("mirror is a function");
        assert_eq!(mirror.positional, ["features", "plane"]);
        let mut options = mirror.tool.defaults();
        options.set("of", Value::Choice("bodies".into()));
        assert_eq!(positional_with(mirror.tool, &options), ["bodies", "plane"]);
        assert_eq!(
            positional_otherwise(mirror.tool),
            [("of: :bodies".to_owned(), vec!["bodies", "plane"])]
        );
        for name in ["linear_pattern", "circular_pattern"] {
            let f = function(name).expect("a pattern is a function");
            assert!(
                positional_otherwise(f.tool)
                    .iter()
                    .any(|(said, p)| said == "of: :bodies" && p[0] == "bodies"),
                "{name}"
            );
        }
        assert!(reference().contains("  with of: :bodies, by place: mirror(bodies, plane)"));
        let merge = mirror
            .tool
            .options
            .iter()
            .find(|o| o.id == "merge")
            .expect("a mirror merges");
        assert_eq!(
            only_with(mirror.tool, merge.only, Spelling::Script),
            "of: :bodies"
        );
        assert_eq!(
            only_with(mirror.tool, merge.only, Spelling::Command),
            "of=bodies"
        );
    }

    /// The Ruby defines each function and each refusal once, and the
    /// reference says every function.
    #[test]
    fn the_ruby_and_the_reference_say_every_function() {
        let ruby = ruby();
        let reference = format!("\n{}", reference());
        for f in functions() {
            assert_eq!(
                ruby.matches(&format!("def {}(", f.name)).count(),
                1,
                "{}",
                f.name
            );
            assert!(reference.contains(&format!("\n{}(", f.name)), "{}", f.name);
        }
        for (name, why) in refused() {
            assert!(ruby.contains(&format!(
                "def {name}(*a, **k)\n  raise RefusedError, {why:?}"
            )));
        }
    }
}
