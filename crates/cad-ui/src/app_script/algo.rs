//! An algorithmic part from the command line:
//! its script read (`algo.get`), changed and run (`algo.set`), its
//! arguments set (`algo.arguments`), and what does not apply to it refused
//! with a sentence naming `algo.set`. A change goes the way the Script
//! panel's does: the text into its editor, then Run Script
//! (`AppState::run_script`), so what the user typed and has not run is
//! where `replace` looks, and a run is one step of Undo.
//!
//! A run that fails is an answer, not a refusal: the script is kept and the
//! part built up to the failing line, so it changed the part.

use super::*;
use cad_core::algo::{AlgoState, Run};
use serde_json::Map;

/// Why `action` does not apply to an algorithmic part; none where it does.
pub(super) fn refused(action: &str) -> Option<&'static str> {
    Some(match action {
        "sketch.make" | "sketch.change" | "feature.make" | "feature.change" | "feature.delete"
        | "feature.suppress" | "feature.move" | "feature.rename" | "feature.roll" => {
            "An algorithmic part is made by its script: change the script with algo.set \
             (help algorithmic)"
        }
        "part.mode" => {
            "An algorithmic part is made by its script, so it has no Freeform: \
             change the script with algo.set (help algorithmic)"
        }
        "variable.set" | "variable.delete" => {
            "An algorithmic part has arguments, not variables: declare one in the script with \
             arg (algo.set), and set its value with algo.arguments"
        }
        "configuration.make"
        | "configuration.change"
        | "configuration.show"
        | "configuration.delete" => {
            "An algorithmic part has arguments, not configurations: declare one in the script \
             with arg (algo.set), and set its values with algo.arguments"
        }
        "body.material" | "body.finish" | "body.rename" | "material.make" | "material.change"
        | "material.delete" | "finish.make" | "finish.change" | "finish.delete" => {
            "An algorithmic part's file is its script alone: name its bodies and give them \
             materials and finishes with body in the script (algo.set)"
        }
        "display_state.make"
        | "display_state.update"
        | "display_state.rename"
        | "display_state.default"
        | "display_state.delete" => {
            "An algorithmic part's file is its script alone, so it keeps no display states: \
             hide and show its bodies with body.show, or change what it makes with algo.set"
        }
        _ => return None,
    })
}

/// How a run went, as an answer says it.
fn run_said(algo: &AlgoState, bodies: Vec<String>) -> Value {
    let mut out = match &algo.run {
        Run::Built => json!({ "run": "built", "bodies": bodies }),
        Run::Failed {
            line,
            message,
            built_to,
        } => json!({
            "run": "failed",
            "line": line,
            "message": message,
            "built_to": built_to,
            "bodies": bodies,
        }),
        Run::Stopped { line, built_to } => json!({
            "run": "stopped",
            "line": line,
            "built_to": built_to,
            "bodies": bodies,
        }),
    };
    if let Some(n) = &algo.base_number {
        out["base_number"] = json!(n);
    }
    if let Some(t) = &algo.base_description {
        out["base_description"] = json!(t);
    }
    if let Some(n) = &algo.part_number {
        out["part_number"] = json!(n);
    }
    if let Some(d) = &algo.description {
        out["description"] = json!(d);
    }
    out
}

/// Every argument's value showing, by name: those set, else the default.
fn values_said(algo: &AlgoState) -> Value {
    Value::Object(
        algo.declared
            .iter()
            .map(|a| {
                let v = algo.values.get(&a.name).unwrap_or(&a.default).clone();
                (a.name.clone(), v)
            })
            .collect(),
    )
}

/// The part's bodies, by name.
fn bodies_of(d: &OpenDocument) -> Vec<String> {
    d.state
        .part
        .as_ref()
        .map(|p| p.bodies.iter().map(|b| b.label.clone()).collect())
        .unwrap_or_default()
}

/// What doc.tree says of an algorithmic part: how its last run went, its
/// arguments' values, and where its script is read.
pub(super) fn tree_said(d: &OpenDocument, algo: &AlgoState) -> Value {
    let mut out = run_said(algo, vec![]);
    if let Some(o) = out.as_object_mut() {
        o.remove("bodies");
    }
    out["values"] = values_said(algo);
    out["script"] = json!(format!(
        "{} lines: algo.get reads it, algo.set changes it",
        d.script.text_now(&d.state).lines().count()
    ));
    out
}

impl AppState {
    /// [`Self::script_do`] for an algorithmic part's own actions; none for
    /// any other.
    pub(super) fn script_algo_do(
        &mut self,
        action: &str,
        args: &Value,
    ) -> Option<Result<Did, super::Refusal>> {
        let did = match action {
            "algo.get" => self.algo_get(),
            "algo.set" => self.algo_set(args),
            "algo.arguments" => self.algo_arguments(args),
            _ => return None,
        };
        Some(did)
    }

    /// The algorithmic part showing, or why there is none.
    fn algo_doc(&self) -> Result<&OpenDocument, String> {
        let d = self.active().ok_or("There is no part open")?;
        if d.state.algo.is_none() {
            return Err(format!(
                "{} is not an algorithmic part: doc.new kind=algorithmic makes one",
                d.state.label
            ));
        }
        Ok(d)
    }

    fn algo_get(&mut self) -> Result<Did, super::Refusal> {
        let d = self.algo_doc()?;
        let Some(algo) = &d.state.algo else {
            return Err(super::Refusal::from("Not an algorithmic part"));
        };
        let mut out = run_said(algo, bodies_of(d));
        out["script"] = json!(d.script.text_now(&d.state));
        // what the user typed in the Script panel and has not run
        if d.script.typed.is_some() {
            out["not_run"] = json!(true);
        }
        out["arguments"] = Value::Array(
            algo.declared
                .iter()
                .map(|a| serde_json::to_value(a).unwrap_or_default())
                .collect(),
        );
        out["values"] = values_said(algo);
        if !algo.lines.is_empty() {
            out["lines"] = Value::Object(
                algo.lines
                    .iter()
                    .filter_map(|(name, line)| {
                        let label = d.state.objects.get(name)?.label.clone();
                        Some((label, json!(line)))
                    })
                    .collect(),
            );
        }
        if let Some(here) = algo.here {
            out["built_to_here"] = json!(here);
        }
        Ok(Did::Done(out))
    }

    fn algo_set(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let d = self.algo_doc()?;
        let doc = d.id;
        let now = d.script.text_now(&d.state);
        let given = |key: &str| args.get(key).filter(|v| !v.is_null());
        // the text, and the piece of the editor's it replaces, where one
        let (text, replaced) = match (given("script"), given("replace"), given("with")) {
            (Some(s), None, None) => (
                s.as_str()
                    .ok_or(super::Refusal::from(
                        "script is the script's text: script=@file reads it from a file",
                    ))?
                    .to_owned(),
                None,
            ),
            (None, Some(r), Some(w)) => {
                let r = r.as_str().ok_or(super::Refusal::from(
                    "replace is a piece of the script's text",
                ))?;
                let w = match w {
                    Value::String(s) => s.clone(),
                    // a number or a word read as JSON on the command line
                    v => v.to_string(),
                };
                if r.is_empty() {
                    return Err(super::Refusal::from(
                        "replace is a piece of the script's text, not nothing",
                    ));
                }
                match now.matches(r).count() {
                    0 => {
                        return Err(super::Refusal::from(
                            "That text is not in the script: algo.get shows it as it is now",
                        ));
                    }
                    1 => {
                        let at = now.find(r).unwrap_or_default();
                        (now.replacen(r, &w, 1), Some((at..at + r.len(), w)))
                    }
                    n => {
                        return Err(format!(
                            "That text is in the script {n} times: give more of the text round it, \
                             so it is there once"
                        )
                        .into());
                    }
                }
            }
            (None, Some(_), None) => {
                return Err(super::Refusal::from("Say what goes in its place: with=…"));
            }
            (None, None, Some(_)) => {
                return Err(super::Refusal::from("Say what with replaces: replace=…"));
            }
            _ => {
                return Err(super::Refusal::from(
                    "Give the whole script (script=@file), or replace=… with=…, not both",
                ));
            }
        };
        let trees = d.script.trees;
        // into the Script panel's editor as well, which shows what runs:
        // the piece replaced as one step of its Undo
        if let Some(d) = self.doc_mut(doc) {
            let p = &mut d.script.pending;
            p.next();
            match replaced {
                Some(piece) if p.text.is_none() && p.insert.is_none() => p.insert = Some(piece),
                _ => {
                    p.text = Some(text.clone());
                    p.insert = None;
                }
            }
        }
        self.script_typed(doc, text);
        self.run_script(doc)?;
        Ok(self.algo_ran(doc, trees))
    }

    fn algo_arguments(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let d = self.algo_doc()?;
        let doc = d.id;
        let Some(algo) = &d.state.algo else {
            return Err(super::Refusal::from("Not an algorithmic part"));
        };
        if d.script.running.is_some() {
            return Err(super::Refusal::from(
                "The script is running. Wait until it finishes, or press Stop.",
            ));
        }
        if self.script_read_only(doc) {
            return Err(
                format!("Lock {} in {} to change it", d.state.label, cad_brand::PDM).into(),
            );
        }
        // {values: {...}}, or each argument by its name
        let given: Map<String, Value> = match args.get("values") {
            Some(Value::Object(m)) => m.clone(),
            Some(_) => return Err(super::Refusal::from("values is {name: value}")),
            None => args.as_object().cloned().unwrap_or_default(),
        };
        if given.is_empty() {
            let names: Vec<&str> = algo.declared.iter().map(|a| a.name.as_str()).collect();
            return Err(match names.is_empty() {
                true => super::Refusal::from("Its script declares no arguments"),
                false => format!(
                    "Give each as name=value: its arguments are {}",
                    names.join(", ")
                )
                .into(),
            });
        }
        let mut values = algo.values.clone();
        for (name, v) in &given {
            let Some(decl) = algo.declared.iter().find(|a| a.name == *name) else {
                let names: Vec<&str> = algo.declared.iter().map(|a| a.name.as_str()).collect();
                return Err(format!(
                    "{} has no argument {name}: its arguments are {}",
                    d.state.label,
                    names.join(", ")
                )
                .into());
            };
            // a word given bare is text, as the command line reads it
            values.insert(name.clone(), decl.regular(v)?);
        }
        let values = crate::app_algo_args::values_of(&algo.declared, &values, None, None);
        let trees = d.script.trees;
        self.send_arguments(doc, values);
        Ok(self.algo_ran(doc, trees))
    }

    /// The answer to a run of part `doc`'s, read once it has ended: none
    /// where no new build came (the engine refused it, which said why).
    fn algo_ran(&self, doc: DocId, trees: u64) -> Did {
        Did::Then(Box::new(move |s, _| {
            let Some(d) = s.doc(doc) else {
                return Err(("The part was closed".into(), None));
            };
            let Some(algo) = &d.state.algo else {
                return Ok(Value::Null);
            };
            if d.script.trees == trees {
                return Ok(Value::Null);
            }
            Ok(run_said(algo, bodies_of(d)))
        }))
    }
}
