//! What there is (tools, materials, commands), laid out in a few words to be
//! read: an agent reads every one of them, so a label or a prompt it does
//! not need is left to the JSON (`--json`).

use serde_json::Value;
use std::fmt::Write as _;

/// An answer of an action that lists what there is, as text; `None` for any
/// other, which is JSON.
pub fn answer(action: &str, v: &Value) -> Option<String> {
    let rows = |row: fn(&Value) -> String| -> Option<String> {
        let list = v.as_array()?;
        Some(list.iter().map(row).collect::<Vec<_>>().join("\n"))
    };
    match action {
        "tool.get" => match v {
            Value::Array(list) => Some(list.iter().map(tool).collect::<Vec<_>>().join("\n\n")),
            v => Some(tool(v)),
        },
        "tool.list" => Some(crate::tools::listed().trim_end().to_owned()),
        "command.list" => rows(command),
        "material.list" | "finish.list" => rows(look),
        "find" => found(v),
        _ => None,
    }
}

fn word<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn number(v: &Value) -> String {
    match v.as_f64() {
        Some(n) if n.fract() == 0.0 && n.abs() < 1e12 => format!("{}", n as i64),
        Some(n) => format!("{n}"),
        None => v.as_str().unwrap_or_default().to_owned(),
    }
}

fn list<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> + use<'a> {
    v.get(key).and_then(Value::as_array).into_iter().flatten()
}

/// What one thing a tool takes is given, in a word or two: what can be
/// picked, a number with its start, or its choices with the start starred.
fn takes(v: &Value, e: &Value, of: Takes) -> String {
    let id = word(e, "id");
    match of {
        Takes::Picks => {
            let mut kinds: Vec<&str> = vec![];
            for t in list(e, "takes").filter_map(Value::as_str) {
                let t = t.strip_suffix(" of a sketch").unwrap_or(t);
                if !kinds.contains(&t) {
                    kinds.push(t);
                }
            }
            let many = match word(e, "how_many") {
                "1" => String::new(),
                n => format!(", {}", n.replace(" or more", "+")),
            };
            let optional = match e.get("optional").and_then(Value::as_bool) {
                Some(true) => ", optional",
                _ => "",
            };
            format!("{}{many}{optional}", kinds.join("|"))
        }
        Takes::Number => {
            let unit = match word(e, "unit") {
                "degrees" => " degrees",
                "mm" => " mm",
                _ => "",
            };
            format!("{}{unit}", number(e.get("default").unwrap_or(&Value::Null)))
        }
        Takes::Choice => {
            // a switch and the value it brings, of one name
            if let Some(p) = list(v, "params").find(|p| word(p, "id") == id) {
                return format!("false*, true, or a value ({})", takes(v, p, Takes::Number));
            }
            let default = e.get("default").unwrap_or(&Value::Null);
            match e.get("choices") {
                Some(Value::Array(list)) => list
                    .iter()
                    .map(|c| {
                        let star = if c == default { "*" } else { "" };
                        match c {
                            Value::Bool(b) => format!("{b}{star}"),
                            c => format!("{}{star}", c.as_str().unwrap_or_default()),
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("|"),
                _ => "text".into(),
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Takes {
    Picks,
    Number,
    Choice,
}

/// Inputs, options and values of a tool, each with how a call gives it.
type Taken<'a> = Vec<(&'a Value, Takes)>;

/// Everything a tool takes, in order: what is asked for as it starts, then
/// what is only with something else given, under that. One id is said once
/// where it is asked for as the tool starts.
fn sorted(v: &Value) -> (Taken<'_>, Vec<(String, Taken<'_>)>) {
    let mut always: Taken<'_> = vec![];
    let mut under: Vec<(String, Taken<'_>)> = vec![];
    let options = |id: &str| list(v, "options").any(|o| word(o, "id") == id);
    let all = list(v, "inputs")
        .map(|e| (e, Takes::Picks))
        .chain(
            list(v, "params")
                .filter(|p| !options(word(p, "id")))
                .map(|e| (e, Takes::Number)),
        )
        .chain(list(v, "options").map(|e| (e, Takes::Choice)));
    for (e, of) in all {
        match word(e, "with") {
            "" => {
                if !always.iter().any(|(x, _)| word(x, "id") == word(e, "id")) {
                    always.push((e, of));
                }
            }
            with => match under.iter_mut().find(|(w, _)| w == with) {
                Some((_, list)) => list.push((e, of)),
                None => under.push((with.to_owned(), vec![(e, of)])),
            },
        }
    }
    for (_, list) in &mut under {
        list.retain(|(e, _)| !always.iter().any(|(x, _)| word(x, "id") == word(e, "id")));
    }
    under.retain(|(_, list)| !list.is_empty());
    // a second direction's, which few ask for, last
    under.sort_by_key(|(with, _)| with.contains("second="));
    (always, under)
}

/// What an input, a value or an option is, in the panel's own words: a
/// prompt says it without where to click for it.
fn said(e: &Value) -> String {
    let label = word(e, "label");
    let what = match (word(e, "prompt"), word(e, "tip")) {
        ("", "") => return label.to_owned(),
        ("", tip) => tip.to_owned(),
        (prompt, _) => cad_tools::script::prompt_said(prompt),
    };
    format!("{label}: {what}")
}

/// A tool, whole: what it is for, an example, and what it takes a line each
/// with what each is; what is only with something else given comes after,
/// under that.
pub fn tool(v: &Value) -> String {
    let mut out = format!("{}  {}", word(v, "tool"), word(v, "title"));
    for key in ["what", "mind"] {
        if !word(v, key).is_empty() {
            let _ = write!(out, "\n  {}", word(v, key));
        }
    }
    if !word(v, "example").is_empty() {
        let _ = write!(out, "\n    feature.make tool={}", word(v, "example"));
    }
    let row = |out: &mut String, pad: &str, e: &Value, of: Takes| {
        let _ = write!(
            out,
            "\n{pad}{}: {}  -- {}",
            word(e, "id"),
            takes(v, e, of),
            said(e)
        );
        if word(e, "id") == "operation" && e.get("default").is_none_or(Value::is_null) {
            out.push_str(" (none given: it cuts where it starts inside a body and adds elsewhere)");
        }
        // what each pick chooses for itself, or one for them all
        if let Some(each) = e.get("each") {
            let _ = write!(
                out,
                "; each may have a {} of its own: {}",
                word(each, "id"),
                list(each, "choices")
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("|")
            );
        }
        for (choice, tip) in e
            .get("tips")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            let _ = write!(
                out,
                "\n{pad}    {choice}: {}",
                tip.as_str().unwrap_or_default()
            );
        }
    };
    let (always, under) = sorted(v);
    out.push_str("\n  Takes:");
    for (e, of) in always {
        row(&mut out, "    ", e, of);
    }
    for (with, list) in under {
        let _ = write!(out, "\n  With {with}, also:");
        for (e, of) in list {
            row(&mut out, "    ", e, of);
        }
    }
    out
}

/// What a tool takes, in as few lines as say it: what a refusal answers with.
pub fn tool_brief(v: &Value) -> String {
    let say = |(e, of): &(&Value, Takes)| format!("{}: {}", word(e, "id"), takes(v, e, *of));
    let (always, under) = sorted(v);
    let mut out = format!(
        "{} takes {}",
        word(v, "tool"),
        always.iter().map(say).collect::<Vec<_>>().join("; ")
    );
    for (with, list) in under {
        let _ = write!(
            out,
            "\nwith {with}: {}",
            list.iter().map(say).collect::<Vec<_>>().join("; ")
        );
    }
    let _ = write!(out, "\ntool.get {} says what each is", word(v, "tool"));
    out
}

/// A material or a finish.
fn look(v: &Value) -> String {
    let mut out = word(v, "name").to_owned();
    if let Some(d) = v.get("density") {
        let _ = write!(out, "  {} kg/m³", number(d));
    }
    let _ = write!(out, "  {}", word(v, "color"));
    if v.get("metal").and_then(Value::as_bool) == Some(true) {
        out.push_str(" metal");
    }
    if let Some(r) = v.get("roughness") {
        let _ = write!(out, " rough {}", number(r));
    }
    for (key, name) in [("clear", "clear"), ("coat", "coat")] {
        if let Some(n) = v.get(key) {
            let _ = write!(out, " {name} {}", number(n));
        }
    }
    if v.get("wood").is_some() {
        out.push_str(" wood");
    }
    let places: Vec<&str> = list(v, "in").filter_map(Value::as_str).collect();
    if !places.is_empty() {
        let _ = write!(out, "  ({})", places.join(", "));
    }
    if v.get("this_part").and_then(Value::as_bool) == Some(true) {
        out.push_str("  this part's");
    }
    out
}

fn command(v: &Value) -> String {
    format!("{:<30} {}", word(v, "command"), word(v, "title"))
}

/// What a find found, under what kind of thing each is.
fn found(v: &Value) -> Option<String> {
    let all = v.get("found")?.as_array()?;
    if all.is_empty() {
        return Some(
            "Nothing here is called that. Say what you want to make or know in other words; tool.list has every feature tool by what it is for, help every action."
                .into(),
        );
    }
    let mut kinds: Vec<&str> = vec![];
    for f in all {
        let kind = word(f, "kind");
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    let mut out = String::new();
    for kind in kinds {
        let _ = writeln!(out, "{kind}");
        for f in all.iter().filter(|f| word(f, "kind") == kind) {
            let text = match (f.get("whole"), kind) {
                (Some(whole), "tools") => tool(whole),
                (Some(whole), "materials" | "finishes") => look(whole),
                (Some(whole), "commands") => command(whole),
                _ => word(f, "text").to_owned(),
            };
            for line in text.lines() {
                let _ = writeln!(out, "  {line}");
            }
        }
    }
    if let Some(more) = v.get("more").and_then(Value::as_u64).filter(|n| *n > 0) {
        let _ = writeln!(out, "{more} more: say more words");
    }
    if all.iter().any(|f| word(f, "kind") == crate::search::TOOLS) {
        out.push_str("tool.get <tool> says what one takes; help <action> says an action whole\n");
    }
    Some(out.trim_end().to_owned())
}
