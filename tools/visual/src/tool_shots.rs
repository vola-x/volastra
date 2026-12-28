//! A visual test per tool, written from its contract: `--suite tools`. For
//! every contract the one tool panel draws (`cad_tools::ON_PANEL`), a
//! script opens the showcase part on the app's engine (solids, surfaces
//! and a sheet metal body: what every tool takes is there), starts the tool
//! with nothing selected and captures its panel waiting; then filled from its sets' examples, an
//! entry refused, one lost, one noted changed (`debug.tool_state`: nothing built, the boxes
//! lit as the engine's verdicts light them). No picture is held to an
//! accepted one: the shots are looked at when a tool or the panel changes,
//! and a script that fails says which tool would not start or fill.

use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::path::Path;

/// A tool's scripts' name: `tool-` and its id after `feature.`, dashed.
pub fn name_of(tool: &cad_tools::Tool) -> String {
    let id = tool.id.strip_prefix("feature.").unwrap_or(tool.id);
    format!("tool-{}", id.replace('_', "-"))
}

/// The script for `tool`.
pub fn script(tool: &cad_tools::Tool) -> Value {
    let name = name_of(tool);
    // the pointer off the panel and the model before each capture
    let away = json!({"move": {"on": "view", "by": [401, 405]}});
    let mut steps = vec![
        json!({"command": "file.showcase"}),
        json!({"command": "selection.clear"}),
        json!({"command": tool.id}),
        away.clone(),
    ];
    steps.push(json!({"check": format!("{name}.waiting")}));
    for state in ["filled", "refused", "lost", "changed"] {
        steps.push(json!({"command": "debug.tool_state", "args": {"state": state}}));
        steps.push(away.clone());
        steps.push(json!({"check": format!("{name}.{state}")}));
    }
    steps.push(json!({"key": "escape"}));
    json!({
        "description": format!(
            "{}: its panel as its contract draws it (generated): started \
             on the showcase part with nothing selected, waiting for its first input; filled \
             from its sets' examples; its first entry refused; lost; changed.",
            tool.title
        ),
        "needs": "engine",
        "steps": steps,
    })
}

/// Every tool's script, written to `dir` (emptied first).
pub fn write(dir: &Path) -> Result<()> {
    if dir.is_dir() {
        std::fs::remove_dir_all(dir).with_context(|| format!("empty {}", dir.display()))?;
    }
    std::fs::create_dir_all(dir).with_context(|| format!("make {}", dir.display()))?;
    for tool in cad_tools::ON_PANEL {
        let path = dir.join(format!("{}.json", name_of(tool)));
        let text = serde_json::to_string_pretty(&script(tool))?;
        std::fs::write(&path, text + "\n").with_context(|| format!("write {}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One script a tool on the panel, each named apart, each capturing
    /// its four states and ending in Esc.
    #[test]
    fn every_tool_on_the_panel_has_a_script_of_four_shots() {
        let mut names: Vec<String> = cad_tools::ON_PANEL.iter().map(|t| name_of(t)).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n, "two tools of one name");
        let s = script(&cad_tools::FILLET);
        let checks: Vec<&str> = s["steps"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| x["check"].as_str())
            .collect();
        assert_eq!(
            checks,
            [
                "tool-fillet.waiting",
                "tool-fillet.filled",
                "tool-fillet.refused",
                "tool-fillet.lost",
                "tool-fillet.changed"
            ]
        );
        assert_eq!(s["steps"][2]["command"], "feature.fillet");
        assert_eq!(s["needs"], "engine");
    }
}
