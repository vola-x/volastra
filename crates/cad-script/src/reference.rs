//! The reference and the skill, as text, made from the tables.

use crate::actions::{ALL, Action, GROUPS, Of};
use crate::guide::TOPICS;
use cad_brand::APP_ID;
use std::fmt::Write as _;

/// `help`: every action a line each under its heading, one whole, a topic,
/// or those `words` name or say.
pub fn help(words: &[&str]) -> String {
    let mut out = String::new();
    if words.is_empty() {
        for (heading, starts) in GROUPS {
            let _ = writeln!(out, "{heading}");
            for a in ALL.iter().filter(|a| in_group(a, starts)) {
                let _ = writeln!(out, "  {:<25} {}", a.id, a.what);
            }
            out.push('\n');
        }
        let _ = writeln!(out, "Topics");
        for (name, what) in TOPICS {
            let _ = writeln!(out, "  help {name:<20} {what}");
        }
        return out;
    }
    if let [id] = words
        && let Some(a) = crate::actions::find(id)
    {
        out.push_str(&entry(a));
        return out;
    }
    if let [name] = words
        && let Some(text) = crate::guide::topic(name)
    {
        return text;
    }
    let found: Vec<&Action> = ALL
        .iter()
        .filter(|a| {
            words.iter().all(|w| {
                let w = w.to_lowercase();
                a.id.contains(&w) || a.what.to_lowercase().contains(&w)
            })
        })
        .collect();
    if found.is_empty() {
        // a tool's name asked of help: tool.get says it
        let tool = words.join("_").to_lowercase();
        match crate::tools::about_tool(&tool) {
            Some(a) => {
                let _ = writeln!(
                    out,
                    "{tool} is a feature tool: {}\n    feature.make tool={}\n{APP_ID} tool.get {tool} says what it takes.",
                    a.what, a.example
                );
            }
            None => {
                let _ = writeln!(
                    out,
                    "No action is called {}. {APP_ID} find looks in everything.",
                    words.join(" ")
                );
            }
        }
    }
    for a in found {
        let _ = writeln!(out, "{}", signature(a));
    }
    out
}

/// An action and what it takes, in two lines: what it must have, then what
/// it may.
pub fn signature(a: &Action) -> String {
    let mut takes: Vec<String> = a
        .args
        .iter()
        .map(|x| match x.required {
            true => x.name.to_owned(),
            false => format!("[{}]", x.name),
        })
        .collect();
    if !a.open.is_empty() {
        takes.push(a.open.into());
    }
    let mut out = format!("{}  {}", a.id, a.what);
    if !takes.is_empty() {
        let _ = write!(out, "\n    {}", takes.join(" "));
    }
    out
}

/// One action, whole.
pub fn entry(a: &Action) -> String {
    let mut out = format!("{}\n{}.\n", a.id, a.what);
    if !a.more.is_empty() {
        let _ = writeln!(out, "{}", a.more);
    }
    for arg in a.args {
        let _ = writeln!(
            out,
            "  {} ({}{}): {}",
            arg.name,
            arg.takes,
            if arg.required { "" } else { ", optional" },
            arg.what
        );
    }
    if !a.answers.is_empty() {
        let _ = writeln!(out, "  answers {}", a.answers);
    }
    out
}

fn in_group(a: &Action, starts: &[&str]) -> bool {
    starts.iter().any(|s| a.id.starts_with(s))
}

/// The whole reference, as one page.
pub fn page() -> String {
    let mut out = format!("# The {APP_ID} command\n");
    for (name, _) in TOPICS {
        let mut heading = (*name).to_owned();
        heading[..1].make_ascii_uppercase();
        let text = crate::guide::topic(name).unwrap_or_default();
        let _ = write!(out, "\n## {heading}\n\n{text}");
    }
    for (heading, starts) in GROUPS {
        let _ = write!(out, "\n## {heading}\n");
        for a in ALL.iter().filter(|a| in_group(a, starts)) {
            let of = match a.of {
                Of::App => "",
                Of::Document => " (of a part or an assembly)",
                Of::Part => " (of a part)",
                Of::Assembly => " (of an assembly)",
                Of::Drawing => " (of a drawing)",
                Of::Any => " (of a part, an assembly or a drawing)",
            };
            let _ = write!(out, "\n### {}\n\n{}{of}.", a.id, a.what);
            if !a.more.is_empty() {
                let _ = write!(out, " {}", a.more);
            }
            out.push('\n');
            if !a.args.is_empty() {
                out.push('\n');
            }
            for arg in a.args {
                let _ = writeln!(
                    out,
                    "- `{}` ({}{}): {}",
                    arg.name,
                    arg.takes,
                    if arg.required { "" } else { ", optional" },
                    arg.what
                );
            }
            if !a.answers.is_empty() {
                let _ = write!(out, "\nAnswers {}.\n", a.answers);
            }
        }
    }
    out
}

/// " (there is …)" for an action that is not there.
pub fn alike(id: &str) -> String {
    // bodies, features, variables, configurations: listed together
    if id.ends_with(".list") {
        return " (doc.tree lists what a document holds)".into();
    }
    let near = crate::search::actions_like(id);
    if near.is_empty() {
        format!(" ({APP_ID} help lists them, {APP_ID} find looks for one)")
    } else {
        format!(" (there is {})", near.join(", "))
    }
}

/// The plugin an agent loads the skill from.
pub fn plugin(version: &str) -> String {
    format!(
        "{{\"name\": \"{}\", \"version\": \"{version}\", \"description\": \"Read and change the parts and assemblies open in {}\"}}\n",
        cad_brand::APP_ID,
        cad_brand::APP
    )
}
