//! What a script asks of the app itself rather than the engine: documents
//! opened, saved and closed, materials and finishes, what is selected,
//! pictures, the tools there are and the app's own commands.

use super::change::{Ctx, names, need, text};
use super::*;
use cad_brand::pdm;
use cad_core::display_states::{DisplayStates, StateId};
use cad_core::materials::LookKind;
use cad_protocol::methods::part::{ExportFormat, ExportParams};
use cad_render::camera::StandardView;
use cad_render::scene::Shading;
use cad_tools::{OptKind, ParamKind, Tool, When};
use serde_json::Map;
use std::path::{Path, PathBuf};

/// What `command.run` runs, by how commands' ids begin: what acts on a part,
/// an assembly or how it is looked at. Named rather than left out, so a
/// command added later is not a script's until it is meant to be.
const RUN: &[&str] = &[
    "assembly.",
    "body.",
    "configuration.",
    "constraint.",
    "curves.",
    "display_state.",
    "document.units",
    "edit.rebuild",
    "evaluate.",
    "feature.",
    "group.",
    "interface.",
    "mate.",
    "part.convert_",
    "part.rename",
    "part.return_to_assembly",
    "part.show_context",
    "part.show_interfaces",
    "plane.",
    "property.",
    "sketch.",
    "transform.",
    "tree.",
    "variable.",
    "view.",
];

/// Of those, what it runs none of: what asks for a file, opens a tab, or
/// goes into the user's or the organisation's library.
const NOT_RUN: &[&str] = &[
    "assembly.insert_browse",
    "assembly.locate_part",
    "assembly.open_part",
    "evaluate.table_keep",
    "evaluate.table_share",
    "evaluate.table_forget",
    "evaluate.table_source",
    "feature.import",
    "property.templates",
];

/// Of those, what `command.list` says unless it is asked for all: what acts
/// by itself and has no action of its own. The rest open a tool, or take
/// what is picked in the view.
const LISTED: &[&str] = &[
    "assembly.exit_isolate",
    "assembly.isolate",
    "assembly.show_all",
    "assembly.toggle_planes",
    "configuration.rebuild_all",
    "edit.rebuild",
    "evaluate.",
    "feature.show_final",
    "assembly.edit_in_context",
    "group.",
    "interface.",
    "part.convert_",
    "part.return_to_assembly",
    "part.show_",
    "view.",
];

fn listed(c: &cad_commands::CommandSpec) -> bool {
    c.category != cad_commands::Category::Internal && LISTED.iter().any(|p| c.id.0.starts_with(p))
}

fn runs(c: &cad_commands::CommandSpec) -> bool {
    use cad_commands::Category as C;
    let begins = |list: &[&str]| list.iter().any(|p| c.id.0.starts_with(p));
    !matches!(
        c.category,
        C::File | C::Window | C::Debug | C::Drawing | C::Annotate | C::Extension | C::Pdm
    ) && begins(RUN)
        && !begins(NOT_RUN)
}

/// How many a find says.
const FOUND: usize = 9;

/// A text that may have been read as a number.
fn need_text(args: &Value, key: &str) -> Result<String, String> {
    match args.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(s.trim().to_owned()),
        Some(v @ (Value::Number(_) | Value::Bool(_))) => Ok(v.to_string()),
        Some(Value::Array(list)) => Ok(list
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" ")),
        _ => Err(format!("{key} is a word or more")),
    }
}

pub(super) fn flag(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(Value::as_bool)
}

/// Where a path a script gives is: whole, as the command line makes it.
pub(super) fn path_arg(args: &Value) -> Result<Option<PathBuf>, String> {
    Ok(text(args, "path").map(|p| crate::files::absolute(PathBuf::from(p))))
}

/// A file a script writes: not there already, unless it says to replace it.
pub(super) fn may_write(path: &Path, args: &Value) -> Result<(), super::Refusal> {
    if path.exists() && flag(args, "replace") != Some(true) {
        return Err(format!(
            "{} is already there: pass replace=true to write over it",
            path.display()
        )
        .into());
    }
    Ok(())
}

impl AppState {
    /// [`Self::script_do`] for the app's own.
    pub(super) fn script_app(
        &mut self,
        id: u64,
        action: &str,
        args: &Value,
    ) -> Result<Did, super::Refusal> {
        match action {
            "doc.new" => {
                let before: Vec<DocId> = self.documents.iter().map(|d| d.id).collect();
                let drawn = self.next_drawing;
                let kind = text(args, "kind").unwrap_or("part");
                // what to call it: a name a script reaches
                // it by, so never one an open document has
                let called = text(args, "name").map(str::trim).filter(|n| !n.is_empty());
                if let Some(n) = called
                    && self.documents.iter().any(|d| d.state.label == n)
                {
                    return Err(format!(
                        "A document called {n} is open already: give another name"
                    )
                    .into());
                }
                let named = called.map_or(Value::Null, |n| json!({ "name": n }));
                match kind {
                    "part" => self.script_run("file.new", named)?,
                    "assembly" => self.script_run("file.new_assembly", named)?,
                    // its starting script, built
                    "algorithmic" => self.script_run("file.new_algo", named)?,
                    k => {
                        return Err(format!(
                            "kind is part, assembly, drawing or algorithmic, not {k}"
                        )
                        .into());
                    }
                }
                self.script_made(before, drawn, flag(args, "show"))
            }
            "doc.open" => {
                let path = path_arg(args)?.ok_or(super::Refusal::from("path is a file"))?;
                if !path.is_file() {
                    return Err(format!("There is no file {}", path.display()).into());
                }
                if let Some(d) = self.documents.iter().find(|d| {
                    d.state
                        .path
                        .as_deref()
                        .is_some_and(|p| crate::files::same_path(p, &path))
                }) {
                    let (doc, said) = (d.id, document_said(self, d));
                    if flag(args, "show") == Some(true) {
                        self.script.show = Some(doc);
                    }
                    return Ok(Did::Done(said));
                }
                let before: Vec<DocId> = self.documents.iter().map(|d| d.id).collect();
                // (before the open: its tab is made as it is asked for,
                // numbered then)
                let drawn = self.next_drawing;
                self.script_run("file.open", json!({ "path": path }))?;
                self.script_made(before, drawn, flag(args, "show"))
            }
            "doc.show" => {
                let d = self
                    .active()
                    .ok_or(super::Refusal::from("Which document?"))?;
                self.script.show = Some(d.id);
                Ok(Did::Done(Value::Null))
            }
            "doc.save" => self.script_save(args),
            "part.mode" => self.script_part_mode(args),
            "doc.close" => {
                let d = self
                    .active()
                    .ok_or(super::Refusal::from("Which document?"))?;
                let doc = d.id;
                if self.has_unsaved_work(d) && flag(args, "discard") != Some(true) {
                    return Err(format!(
                        "{} has unsaved changes: doc.save first, or pass discard=true to lose them",
                        d.state.label
                    )
                    .into());
                }
                // its own terminal, as it may be, among them
                if let Some(what) = self.terminal_running(doc) {
                    return Err(format!(
                        "{} in {}'s terminal, which would close with it: close it in the app",
                        what.said, d.state.label
                    )
                    .into());
                }
                self.script_run("file.close", json!({ "doc": doc.0, "force": true }))?;
                Ok(Did::Done(Value::Null))
            }
            "doc.export" => self.script_export(id, args),
            "material.list" | "finish.list" => {
                let kind = look_kind(action);
                Ok(Did::Done(self.script_looks(kind, text(args, "find"))))
            }
            "material.make" | "finish.make" | "material.change" | "finish.change" => {
                let kind = look_kind(action);
                let mut given = args.as_object().cloned().unwrap_or_default();
                given.insert("kind".into(), json!(kind.arg()));
                given.insert("make".into(), json!(action.ends_with(".make")));
                self.script_run("look.define", Value::Object(given))?;
                let name = text(args, "rename")
                    .or_else(|| text(args, "name"))
                    .unwrap_or_default()
                    .to_owned();
                let doc = self.active().map(|d| d.id);
                Ok(Did::Then(Box::new(move |s, _| {
                    Ok(doc
                        .and_then(|d| s.doc(d))
                        .and_then(|d| look_said(d, kind, &name))
                        .unwrap_or(Value::Null))
                })))
            }
            "material.delete" | "finish.delete" => {
                let kind = look_kind(action);
                let name = need(args, "name")?;
                let d = self
                    .active()
                    .ok_or(super::Refusal::from("Open a part first"))?;
                if !d.library().has(kind, name) {
                    return Err(format!("There is no {} called {name}", kind.noun()).into());
                }
                let users = d.users_of(kind, name).len();
                let back = self.library.has(kind, name);
                if users > 0 && !back && flag(args, "break") != Some(true) {
                    return Err(format!(
                        "{users} {} it: pass break=true to delete it all the same, and they have none",
                        if users == 1 {
                            "body uses"
                        } else {
                            "bodies use"
                        }
                    ).into());
                }
                self.script_run("look.delete", json!({ "kind": kind.arg(), "name": name }))?;
                if self.look_question.is_some() {
                    self.script_run("look.delete_answer", json!({ "answer": "delete" }))?;
                }
                Ok(Did::Done(Value::Null))
            }
            "body.material" | "body.finish" => {
                let (kind, key) = match action {
                    "body.material" => (LookKind::Material, "material"),
                    _ => (LookKind::Finish, "finish"),
                };
                let ids = self.script_bodies(args)?;
                let name = args.get(key).filter(|v| !v.is_null());
                let name = match name {
                    None => None,
                    Some(v) => Some(
                        v.as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .ok_or_else(|| format!("{key} is a name, or null for none"))?,
                    ),
                };
                self.script_run(
                    "look.apply",
                    json!({ "kind": kind.arg(), "name": name, "bodies": ids }),
                )?;
                Ok(self.script_bodies_after())
            }
            "body.show" => {
                let show = flag(args, "show") != Some(false);
                let ids = self.script_shown_others(args, show)?;
                for body in ids {
                    let hidden = self
                        .active()
                        .is_some_and(|d| d.hidden.contains(&crate::part_state::body_key(&body)));
                    if hidden == show {
                        self.script_run("body.toggle_visible", json!({ "body": body }))?;
                    }
                }
                Ok(self.script_bodies_after())
            }
            "display_state.list" => {
                let d = self
                    .active()
                    .ok_or(super::Refusal::from("No part or assembly shows"))?;
                Ok(Did::Done(states_said(d)))
            }
            "display_state.show"
            | "display_state.make"
            | "display_state.update"
            | "display_state.rename"
            | "display_state.default"
            | "display_state.delete" => {
                let d = self
                    .active()
                    .ok_or(super::Refusal::from("No part or assembly shows"))?;
                let mut given = Map::new();
                if let Some(said) = text(args, "state") {
                    given.insert("state".into(), json!(state_named(&d.display, said)?));
                }
                if let Some(name) = text(args, "name") {
                    given.insert("name".into(), json!(name));
                }
                let command = match action {
                    "display_state.make" => "display_state.new",
                    "display_state.default" => "display_state.make_default",
                    a => a,
                };
                let doc = d.id;
                self.script_run(command, Value::Object(given))?;
                Ok(Did::Then(Box::new(move |s, _| {
                    Ok(s.doc(doc).map_or(Value::Null, states_said))
                })))
            }
            "component.display_state" => {
                let d = self
                    .active()
                    .ok_or(super::Refusal::from("Open an assembly first"))?;
                let doc = d.id;
                let ctx = self.script_ctx_of(d);
                let c = ctx.component(need(args, "component")?).map_err(|e| e.why)?;
                let called = assembly::called(c);
                let states = d
                    .linked_of(c)
                    .and_then(|l| l.states.as_ref())
                    .ok_or_else(|| format!("{called} has no display states to show"))?;
                let state = match text(args, "state") {
                    Some(said) => state_named(states, said)?,
                    None => states.default_state().id,
                };
                let name = c.name.clone();
                self.script_run(
                    "assembly.component_state",
                    json!({ "components": [name], "state": state }),
                )?;
                Ok(Did::Then(Box::new(move |s, _| {
                    let state = s.doc(doc).and_then(|d| {
                        let c = d.state.assembly.as_ref()?.component(&name)?;
                        Some(d.part_state_of(c)?.name.clone())
                    });
                    Ok(json!({ "component": called, "state": state }))
                })))
            }
            "component.finish" => {
                let d = self
                    .active()
                    .ok_or(super::Refusal::from("Open an assembly first"))?;
                let ctx = Ctx::new(d.id, d.state.clone(), self.view_mesh());
                let list = names(args.get("components"))?
                    .iter()
                    .map(|n| ctx.component(n).map(|c| c.name.clone()))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| e.why)?;
                if list.is_empty() {
                    return Err(super::Refusal::from("No components were given"));
                }
                let finish = args.get("finish").filter(|v| !v.is_null());
                let mut given = Map::new();
                given.insert("components".into(), json!(list));
                given.insert("finish".into(), json!(finish));
                // as their part has them
                if flag(args, "part") == Some(true) {
                    given.insert("part".into(), json!(true));
                }
                self.script_run("assembly.component_finish", Value::Object(given))?;
                Ok(Did::Done(Value::Null))
            }
            "selection.get" => {
                let d = self
                    .active()
                    .ok_or(super::Refusal::from("No part or assembly shows"))?;
                Ok(Did::Done(selection_said(d, &self.script_ctx_of(d))))
            }
            "selection.set" => self.script_select(id, args),
            "picture" => self.script_picture(id, args),
            "tool.list" => {
                let list: Vec<Value> = change::offered()
                    .map(|(id, t)| {
                        let about = cad_script::tools::about_tool(t.id);
                        json!({
                            "tool": id,
                            "title": t.title.english(),
                            "what": about.map(|a| a.what),
                        })
                    })
                    .collect();
                Ok(Did::Done(Value::Array(list)))
            }
            "tool.get" => {
                // a tool with a panel of its own too, for Show Me How's
                // steps in it (Reference Image)
                let own = |said: &str| {
                    cad_tools::OWN_PANEL.iter().copied().find(|t| {
                        t.id == said.trim() || t.title.english().eq_ignore_ascii_case(said.trim())
                    })
                };
                let mut said = names(args.get("tool"))?
                    .iter()
                    .map(|t| {
                        own(t)
                            .map_or_else(|| change::tool_to_make(t), Ok)
                            .map(tool_said)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Did::Done(match said.len() {
                    0 => return Err(super::Refusal::from("Which tool?")),
                    1 => said.remove(0),
                    _ => Value::Array(said),
                }))
            }
            "find" => Ok(Did::Done(self.script_find(&need_text(args, "words")?))),
            "command.list" => {
                let find = text(args, "find").unwrap_or_default().to_lowercase();
                let all = flag(args, "all") == Some(true);
                let mut list: Vec<Value> = self
                    .commands
                    .iter()
                    .filter(|c| runs(c))
                    .filter(|c| all || listed(c))
                    .filter(|c| {
                        find.is_empty()
                            || c.id.0.contains(&find)
                            || c.english_title().to_lowercase().contains(&find)
                            || c.english_keywords().iter().any(|k| k.contains(&find))
                    })
                    .map(|c| json!({ "command": c.id.0, "title": c.english_title() }))
                    .collect();
                list.sort_by(|a, b| a["command"].as_str().cmp(&b["command"].as_str()));
                Ok(Did::Done(Value::Array(list)))
            }
            "command.run" => {
                let command = need(args, "command")?;
                let spec = self
                    .commands
                    .get(command)
                    .ok_or_else(|| format!("There is no command called {command}"))?;
                if !runs(spec) {
                    return Err(format!("{command} is not run by a script").into());
                }
                let given = args.get("args").cloned().unwrap_or(Value::Null);
                self.script_run(command, given)?;
                Ok(Did::Done(Value::Null))
            }
            _ => Err(format!("{action} is not built yet").into()),
        }
    }

    /// What there is by those words, the best few (`cad_script::search`):
    /// what a script can ask, the tools, what the help says, the materials and
    /// finishes the document sees, and the app's commands.
    fn script_find(&self, said: &str) -> Value {
        use cad_script::search::{self, Entry};
        let mut all = search::catalogue();
        for e in all.iter_mut().filter(|e| e.kind == search::TOOLS) {
            let Ok(t) = change::tool_named(&e.id) else {
                continue;
            };
            // its command's words, and those of the names it starts under
            // (Chamfer is Fillet's)
            let commands = std::iter::once(t.id).chain(
                cad_tools::STARTED_AS
                    .iter()
                    .filter(|(_, of)| of.id == t.id)
                    .map(|(c, _)| *c),
            );
            for c in commands.filter_map(|c| self.commands.get(c)) {
                e.words = format!(
                    "{} {} {}",
                    e.words,
                    c.english_title(),
                    c.english_keywords().join(" ")
                );
            }
            let takes = t.inputs.iter().map(|i| i.label.english());
            let values = t.params.iter().map(|p| p.label.english());
            let choices = t.options.iter().flat_map(|o| {
                let choices: &[cad_tools::Choice] = match &o.kind {
                    OptKind::OneOf { choices, .. } => choices,
                    _ => &[],
                };
                std::iter::once(o.label.english()).chain(
                    choices
                        .iter()
                        .filter(|c| c.built)
                        .map(|c| c.label.english()),
                )
            });
            for word in takes.chain(values).chain(choices) {
                e.body.push(' ');
                e.body.push_str(word);
            }
        }
        let d = self.script.showing.and_then(|d| self.doc(d));
        if let Some(d) = d.filter(|d| d.state.part.is_some()) {
            for (kind, heading) in [
                (LookKind::Material, "materials"),
                (LookKind::Finish, "finishes"),
            ] {
                for name in d.library().names(kind) {
                    all.push(Entry {
                        kind: heading,
                        id: name.clone(),
                        name,
                        ..Entry::default()
                    });
                }
            }
        }
        for c in self.commands.iter().filter(|c| runs(c) && listed(c)) {
            all.push(Entry {
                kind: "commands",
                id: c.id.0.to_owned(),
                name: c.english_title().to_owned(),
                words: c.english_keywords().join(" "),
                text: format!("command.run {}  {}", c.id.0, c.english_title()),
                ..Entry::default()
            });
        }
        let (best, more) = search::best(said, &all, FOUND);
        let found: Vec<Value> = best
            .iter()
            .enumerate()
            .map(|(n, i)| {
                let e = &all[*i];
                let mut o = json!({ "kind": e.kind, "id": e.id });
                let whole = match e.kind {
                    "materials" => d.and_then(|d| look_said(d, LookKind::Material, &e.id)),
                    "finishes" => d.and_then(|d| look_said(d, LookKind::Finish, &e.id)),
                    // the one meant most is said whole, so it need not be
                    // asked for
                    search::TOOLS if n == 0 => change::tool_named(&e.id).ok().map(tool_said),
                    _ => None,
                };
                match whole {
                    Some(whole) => o["whole"] = whole,
                    None => o["text"] = json!(search::shown(said, e)),
                }
                o
            })
            .collect();
        json!({ "found": found, "more": more })
    }

    /// `part.mode`: Convert to Freeform, as the question's Convert does,
    /// or back to Features; answered once the engine has done it.
    fn script_part_mode(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        use cad_core::document::PartMode;
        let d = self
            .active()
            .ok_or(super::Refusal::from("Open a part first"))?;
        if d.state.part.is_none() || d.state.assembly.is_some() {
            return Err(super::Refusal::from("Freeform is a part's: open a part"));
        }
        let doc = d.id;
        let free = match text(args, "mode") {
            Some("free") => true,
            Some("features") => false,
            Some(m) => return Err(format!("mode is free or features, not {m}").into()),
            None => return Err(super::Refusal::from("mode is free or features")),
        };
        if free == d.is_free() {
            return Ok(Did::Done(
                json!({ "mode": text(args, "mode"), "changed": false }),
            ));
        }
        if d.busy_for_convert() {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        if !free {
            if flag(args, "ask") == Some(true) {
                return Ok(Did::Done(json!({ "mode": "features", "gone": {} })));
            }
            self.set_part_mode(doc, PartMode::Features, None);
            return Ok(Did::Then(Box::new(move |s, _| {
                let free = s.doc(doc).is_some_and(OpenDocument::is_free);
                Ok(json!({ "mode": if free { "free" } else { "features" } }))
            })));
        }
        if let Some(why) = d.convert_refusal() {
            return Err(why.sentence().into());
        }
        let shown = match args.get("keep").filter(|v| !v.is_null()) {
            None => d.shown_for_collapse(),
            Some(keep) => {
                let ctx = self.script_ctx_of(d);
                names(Some(keep))?
                    .iter()
                    .map(|n| ctx.sketch(n).map_err(|e| e.why))
                    .collect::<Result<Vec<_>, _>>()?
            }
        };
        let n = d.convert_counts_of(&shown);
        let counts = json!({
            "kept": {
                "bodies": n.bodies,
                "curves": n.curves + n.shown_curves,
                "planes": n.planes,
                "axes": n.axes,
                "points": n.points,
                "display_states": n.display_states,
            },
            "gone": {
                "features": n.features,
                "relations": n.relations,
                "sketches": n.hidden_sketches,
                "variable_links": n.links,
                "sheet_metal": n.sheet_bodies,
            },
        });
        if flag(args, "ask") == Some(true) {
            let mut out = counts;
            out["mode"] = json!("features");
            return Ok(Did::Done(out));
        }
        self.set_part_mode(doc, PartMode::Free, Some(shown));
        Ok(Did::Then(Box::new(move |s, _| {
            let mut out = counts;
            let Some(d) = s.doc(doc) else {
                return Ok(out);
            };
            out["mode"] = json!(if d.is_free() { "free" } else { "features" });
            if let Some(c) = d.free_curves() {
                out["curves"] = json!(
                    d.state
                        .objects
                        .get(c)
                        .map_or(c.as_str(), |o| o.label.as_str())
                );
            }
            Ok(out)
        })))
    }

    fn script_ctx_of(&self, d: &OpenDocument) -> Ctx {
        let mut ctx = Ctx::new(d.id, d.state.clone(), self.view_mesh());
        ctx.looks = d.library().into_owned();
        ctx
    }

    /// A document's tab shows in the window used last.
    pub(super) fn script_show(&mut self) -> bool {
        let Some(doc) = self.script.show.take() else {
            return false;
        };
        match self.documents.iter().position(|d| d.id == doc) {
            Some(i) => {
                self.show_part(i);
                true
            }
            None => self.script_show_drawing(doc),
        }
    }

    /// The document made since `before` (a drawing since `drawn`, the
    /// number the last drawing had before it was asked for), once it is
    /// there; shown where `show` says so.
    fn script_made(
        &mut self,
        before: Vec<DocId>,
        drawn: u32,
        show: Option<bool>,
    ) -> Result<Did, super::Refusal> {
        Ok(Did::Then(Box::new(move |s, _| {
            if let Some(said) = s.script_drawing_made(drawn, show) {
                return Ok(said);
            }
            // (not a tab whose file is still being read)
            let Some(d) = s
                .documents
                .iter()
                .find(|d| !before.contains(&d.id) && d.opening.is_none())
            else {
                return Err(("Nothing was opened".into(), None));
            };
            let (doc, mut said) = (d.id, document_said(s, d));
            if show == Some(true) {
                s.script.show = Some(doc);
                said["showing"] = json!(true);
            }
            Ok(said)
        })))
    }

    fn script_save(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let d = self
            .active()
            .ok_or(super::Refusal::from("Which document?"))?;
        let (doc, label, own) = (d.id, d.state.label.clone(), d.state.path.clone());
        let kind = crate::files::kind_of(&d.state);
        let path = path_arg(args)?;
        let mut given = Map::new();
        given.insert("doc".into(), json!(doc.0));
        // Save a Copy: written there, the document's own
        // file and name as they were
        if flag(args, "copy") == Some(true) {
            let p = crate::files::with_extension(
                &path.ok_or("copy needs path: where to write the copy")?,
                kind,
            );
            if own
                .as_deref()
                .is_some_and(|o| crate::files::same_path(o, &p))
            {
                return Err(
                    format!("That is {label}'s own file: give another path for the copy").into(),
                );
            }
            may_write(&p, args)?;
            if let Some(dir) = p.parent().filter(|d| !d.is_dir()) {
                return Err(format!("There is no folder {}", dir.display()).into());
            }
            given.insert("path".into(), json!(p));
            given.insert("copy".into(), json!(true));
            self.files.copied = None;
            self.script_run("file.save_as", Value::Object(given))?;
            return Ok(Did::Then(Box::new(move |s, _| {
                match s.files.copied.take() {
                    Some((at, None)) => {
                        let mut said = s.doc(doc).map_or(json!({}), |d| document_said(s, d));
                        said["copy"] = json!(at);
                        Ok(said)
                    }
                    Some((_, Some(why))) => Err((format!("The copy was not saved: {why}"), None)),
                    None => Err(("The copy was not saved".into(), None)),
                }
            })));
        }
        let command = match (&path, &own) {
            (None, None) => {
                return Err(format!(
                    "{label} has no file yet: pass path, ending .{}",
                    crate::files::extension_of(kind)
                )
                .into());
            }
            (Some(p), own)
                if own.as_deref().is_none_or(|o| {
                    !crate::files::same_path(o, &crate::files::with_extension(p, kind))
                }) =>
            {
                let p = crate::files::with_extension(p, kind);
                may_write(&p, args)?;
                if let Some(dir) = p.parent().filter(|d| !d.is_dir()) {
                    return Err(format!("There is no folder {}", dir.display()).into());
                }
                given.insert("path".into(), json!(p));
                "file.save_as"
            }
            _ => "file.save",
        };
        // an assembly's changed parts: said, never asked
        given.insert("parts".into(), json!(text(args, "parts").unwrap_or("none")));
        self.script_run(command, Value::Object(given))?;
        if self.files.replace.take().is_some() {
            return Err(
                format!("{label} changed on disk since it was opened: save it in the app").into(),
            );
        }
        Ok(Did::Then(Box::new(move |s, _| {
            Ok(s.doc(doc).map_or(Value::Null, |d| document_said(s, d)))
        })))
    }

    fn script_export(&mut self, id: u64, args: &Value) -> Result<Did, super::Refusal> {
        let d = self
            .active()
            .ok_or(super::Refusal::from("Which document?"))?;
        let path = path_arg(args)?.ok_or(super::Refusal::from("path is the file to write"))?;
        let said = text(args, "format")
            .map(str::to_owned)
            .or_else(|| path.extension().map(|e| e.to_string_lossy().to_lowercase()));
        let format = match said.as_deref() {
            Some("step" | "stp") => ExportFormat::Step,
            Some("stl") => ExportFormat::Stl,
            Some("3mf") => ExportFormat::ThreeMf,
            Some("dxf" | "flat_dxf") => ExportFormat::FlatDxf,
            other => {
                return Err(format!(
                    "format is step, stl, 3mf or dxf{}",
                    other.map(|o| format!(", not {o}")).unwrap_or_default()
                )
                .into());
            }
        };
        if d.state.assembly.is_some() && format != ExportFormat::Step {
            return Err(super::Refusal::from("An assembly is exported as STEP"));
        }
        if self.pdm_owns(&path) {
            return Err(super::Refusal::from(concat!(
                "Unable to export to this folder. Reserved for ",
                pdm!(),
                "."
            )));
        }
        let ctx = self.script_ctx_of(d);
        let bodies = names(args.get("bodies"))?
            .iter()
            .map(|b| ctx.body(b).map(|b| b.name))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.why)?;
        let quality = match text(args, "quality").unwrap_or("standard") {
            "coarse" => crate::export::Quality::Coarse,
            "standard" => crate::export::Quality::Standard,
            "fine" => crate::export::Quality::Fine,
            q => return Err(format!("quality is coarse, standard or fine, not {q}").into()),
        };
        let looks = crate::export::body_looks(d, format);
        let params = ExportParams {
            doc: d.id,
            path,
            format,
            bodies,
            tolerance: format.is_mesh().then(|| quality.tolerance()),
            per_body: flag(args, "per_body") == Some(true) && format == ExportFormat::Stl,
            looks,
            replace: flag(args, "replace") == Some(true),
        };
        self.worker.submit_as(Task::Saving(None), move |k| {
            let outcome = match block(k.part_export(params)) {
                Ok(r) if !r.exists.is_empty() => Err((
                    format!(
                        "{} is already there: pass replace=true to write over it",
                        r.exists[0].display()
                    ),
                    None,
                )),
                Ok(r) => Ok(json!({
                    "files": r.files, "bodies": r.bodies, "skipped": r.skipped,
                })),
                Err(e) => Err((crate::app_state::human_text(&e).english(), e.detail())),
            };
            KernelReply::Script { id, outcome }
        });
        Ok(Did::Asked)
    }

    /// The bodies `bodies` names, by their lasting ids.
    fn script_bodies(&self, args: &Value) -> Result<Vec<ObjectName>, String> {
        let d = self.active().ok_or("Open a part first")?;
        let ctx = self.script_ctx_of(d);
        let ids = names(args.get("bodies"))?
            .iter()
            .map(|n| ctx.body(n).map(|b| b.id))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.why)?;
        if ids.is_empty() {
            return Err("No bodies were given".into());
        }
        Ok(ids)
    }

    /// `body.show`'s names that are not bodies: sketches, planes, axes and
    /// points shown or hidden as the tree's eye does, and the Curves' own
    /// curves (`Curves:Geo3`) as H does in Freeform, one step of the part's
    /// Undo that changes nothing to save; the bodies it names, by their
    /// lasting ids, for the eye.
    fn script_shown_others(&mut self, args: &Value, show: bool) -> Result<Vec<ObjectName>, String> {
        let d = self.active().ok_or("Open a part first")?;
        let ctx = self.script_ctx_of(d);
        let curves = d.free_curves().cloned();
        let curves_label = curves
            .as_ref()
            .and_then(|c| d.state.objects.get(c))
            .map(|o| o.label.clone());
        let (mut bodies, mut objects, mut geos) = (vec![], vec![], vec![]);
        for n in names(args.get("bodies"))? {
            if let (Some(label), Some((of, geo))) = (&curves_label, n.split_once(':'))
                && of.trim().eq_ignore_ascii_case(label)
            {
                let geo = geo
                    .trim()
                    .strip_prefix("Geo")
                    .and_then(|g| g.parse::<i32>().ok())
                    .ok_or_else(|| {
                        format!("{n}: a curve of the Curves is named as {label}:Geo3")
                    })?;
                geos.push(cad_sketch::GeoId(geo));
                continue;
            }
            // a plane, an axis or a point, standard or made, by its name
            let datum = d.state.part.as_ref().and_then(|p| {
                let named = |label: &str| label.eq_ignore_ascii_case(n.trim());
                p.planes
                    .iter()
                    .find(|x| named(&x.kept_label))
                    .map(|x| x.name.clone())
                    .or_else(|| {
                        p.axes
                            .iter()
                            .find(|x| named(&x.kept_label))
                            .map(|x| x.name.clone())
                    })
                    .or_else(|| {
                        p.points
                            .iter()
                            .find(|x| named(&x.kept_label))
                            .map(|x| x.name.clone())
                    })
            });
            if let Some(datum) = datum {
                objects.push(datum);
                continue;
            }
            match ctx.body(&n) {
                Ok(b) => bodies.push(b.id),
                Err(_) => objects.push(
                    ctx.sketch(&n)
                        .or_else(|_| ctx.feature(&n))
                        .map_err(|e| e.why)?,
                ),
            }
        }
        if bodies.is_empty() && objects.is_empty() && geos.is_empty() {
            return Err("No bodies were given".into());
        }
        if !objects.is_empty() || !geos.is_empty() {
            let d = self.active_mut().ok_or("Open a part first")?;
            let before = d.shown_now();
            d.set_visible(&objects, show);
            d.set_curves_visible(&geos, show);
            self.keep_shown(
                before,
                cad_words::StepName::plain(if show { "Show" } else { "Hide" }),
            );
        }
        Ok(bodies)
    }

    /// The bodies as they are once what was asked is done.
    fn script_bodies_after(&self) -> Did {
        let doc = self.active().map(|d| d.id);
        Did::Then(Box::new(move |s, _| {
            Ok(doc.and_then(|d| s.doc(d)).map_or(Value::Null, bodies_said))
        }))
    }

    /// The materials or finishes a document sees.
    fn script_looks(&self, kind: LookKind, find: Option<&str>) -> Value {
        let find = find.unwrap_or_default().to_lowercase();
        let Some(d) = self.active() else {
            return Value::Array(vec![]);
        };
        Value::Array(
            d.library()
                .names(kind)
                .iter()
                .filter(|n| find.is_empty() || n.to_lowercase().contains(&find))
                .filter_map(|n| look_said(d, kind, n))
                .collect(),
        )
    }

    fn script_select(&mut self, id: u64, args: &Value) -> Result<Did, super::Refusal> {
        let d = self
            .active()
            .ok_or(super::Refusal::from("No part or assembly shows"))?;
        let doc = d.id;
        // a click there would go to it
        if let Some(open) = open_said(d) {
            return Err(format!("The user has {open} open: a pick now would go into it").into());
        }
        let list: Vec<Value> = match args.get("items").cloned().unwrap_or(Value::Null) {
            Value::Null => vec![],
            Value::Array(list) => list,
            v => vec![v],
        };
        let ctx = self.script_ctx_of(d);
        if list.iter().any(Value::is_object) && d.state.assembly.is_some() {
            return Err(super::Refusal::from(
                "In an assembly, say what is selected by name: Plate<1>, Plate<1>:Face2",
            ));
        }
        self.worker.submit_as(Task::Background, move |k| {
            let picked = block(async {
                let mut out = vec![];
                for v in &list {
                    match v {
                        Value::String(s) => out.push(ctx.item(s)?),
                        Value::Object(_) => {
                            let find =
                                cad_script::elements::Find::read(v.get("find").unwrap_or(v))?;
                            let part = ctx.part_name()?;
                            for f in ctx.find(k, &find).await? {
                                out.push(json!({ "object": part, "element": f.candidate.element }));
                            }
                        }
                        v => return Err(format!("{v} is not a name, and nothing to find").into()),
                    }
                }
                Ok::<_, change::Refused>(Value::Array(out))
            });
            KernelReply::Script {
                id,
                outcome: picked.map_err(|e| (e.why, e.detail)),
            }
        });
        Ok(Did::AskedThen(Box::new(move |s, items| {
            let (done, _) = s.apart(Some(doc), |s| {
                s.script_run("selection.set", json!({ "items": items }))
            });
            done.map_err(|why| (why.english(), None))?;
            Ok(s.doc(doc)
                .map_or(Value::Null, |d| selection_said(d, &s.script_ctx_of(d))))
        })))
    }

    /// A picture of the document, off the UI thread.
    fn script_picture(&mut self, id: u64, args: &Value) -> Result<Did, super::Refusal> {
        let cap = self.theme.cad.section_cap;
        let d = self
            .active_mut()
            .ok_or(super::Refusal::from("No part or assembly shows"))?;
        // what shows and its looks are the scene's once a frame is drawn,
        // and none may have been since: a document behind another tab
        // (with nothing of Interference Analysis, which shows what is hidden,
        // until the next frame)
        let panel = d.evaluate.panel.take();
        crate::part_state::sync_scene(d);
        crate::assembly_state::sync_scene(d);
        crate::evaluate::sync_scene(d);
        let measuring = panel == Some(crate::evaluate::EvalPanel::Measure);
        crate::section_cut::sync_scene(d, cap, measuring);
        let mut scene = d.scene.picture();
        crate::interference::leave_out(d, &mut scene);
        d.evaluate.panel = panel;
        let d = self
            .active()
            .ok_or(super::Refusal::from("No part or assembly shows"))?;
        let view = match text(args, "view").unwrap_or("isometric") {
            "isometric" => Some(StandardView::Isometric),
            "front" => Some(StandardView::Front),
            "back" => Some(StandardView::Back),
            "left" => Some(StandardView::Left),
            "right" => Some(StandardView::Right),
            "top" => Some(StandardView::Top),
            "bottom" => Some(StandardView::Bottom),
            // as the user looks at it
            "camera" => None,
            v => {
                return Err(format!(
                    "view is isometric, front, back, left, right, top, bottom or camera, not {v}"
                )
                .into());
            }
        };
        let size = match args.get("size").filter(|v| !v.is_null()) {
            None => 1024,
            Some(v) => v
                .as_u64()
                .filter(|n| (64..=4096).contains(n))
                .ok_or(super::Refusal::from("size is 64 to 4096 pixels"))?
                as u32,
        };
        let path = match path_arg(args)? {
            Some(p) => {
                if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
                    return Err(super::Refusal::from("path ends .png"));
                }
                may_write(&p, args)?;
                p
            }
            None => {
                let dir = std::env::temp_dir().join(cad_brand::APP_ID);
                std::fs::create_dir_all(&dir)
                    .map_err(|e| format!("The picture has nowhere to go: {e}"))?;
                dir.join(format!("picture-{}-{id}.png", std::process::id()))
            }
        };
        scene.shading = match text(args, "look").unwrap_or("materials") {
            "materials" => Shading::Materials,
            "plain" => Shading::Plain,
            "zebra" => Shading::Zebra,
            l => return Err(format!("look is materials, plain or zebra, not {l}").into()),
        };
        scene.hide_edges = flag(args, "edges") == Some(false);
        scene.shadows = flag(args, "shadows") == Some(true);
        scene.occlusion = scene.shadows;
        scene.ground = flag(args, "ground") == Some(true);
        scene.section = section_of(d, args)?;
        // the curves as the view draws them, a layout of a part's lines
        // looked at before any surface is made of them
        let sketches = |camera: &cad_render::Camera| {
            crate::viewport_scene::sketch_lines(d, &self.theme, camera, f64::from(size))
        };
        let with_sketches = flag(args, "sketches") == Some(true);
        if with_sketches {
            scene.overlays = sketches(&d.camera);
        }
        let camera = match view {
            Some(v) => cad_render::thumbnail::camera_to(&scene, v),
            None => Some(d.camera_next()),
        }
        .ok_or(super::Refusal::from("There is nothing to draw yet"))?;
        // again for the picture's camera, which is fitted to them: their
        // dashes and points are drawn for the camera that sees them
        if with_sketches {
            scene.overlays = sketches(&camera);
        }
        let theme = self.theme.clone();
        let label = d.state.label.clone();
        // drawing needs the GPU, not the engine, but never the window's
        // thread
        self.worker.submit_as(Task::Background, move |_| {
            let outcome = cad_render::thumbnail::view_png(&scene, &camera, size, &theme)
                .map_err(|e| e.to_string())
                .and_then(|png| {
                    std::fs::write(&path, png)
                        .map_err(|e| format!("The picture could not be written: {e}"))
                })
                .map(|()| json!({ "path": path, "of": label, "size": size }))
                .map_err(|why| (why, None));
            KernelReply::Script { id, outcome }
        });
        Ok(Did::Asked)
    }
}

/// Where a picture is cut (`section`): a plane by name, or one with how far
/// along it and which side.
fn section_of(
    d: &OpenDocument,
    args: &Value,
) -> Result<Option<cad_render::scene::SectionPlane>, String> {
    use crate::evaluate::{Section, SectionRef};
    let Some(said) = args.get("section").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let of = said.as_object();
    let name = match of {
        Some(o) => o.get("plane").and_then(Value::as_str),
        None => said.as_str(),
    }
    .ok_or("section is a plane's name, or {plane, offset, flip}")?;
    let planes = d.all_planes();
    let plane = planes
        .iter()
        .find(|p| p.kept_label == name || p.name.to_string() == name)
        .ok_or_else(|| match planes {
            [] => "section is for a part".to_owned(),
            _ => format!(
                "section: no plane is called {name}: they are {}",
                planes
                    .iter()
                    .map(|p| p.kept_label.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        })?;
    let mut s = Section::at(SectionRef::Plane(plane.name.clone()), d);
    if let Some(o) = of {
        if let Some(k) = o
            .keys()
            .find(|k| !["plane", "offset", "flip"].contains(&k.as_str()))
        {
            return Err(format!("section takes plane, offset and flip, not {k}"));
        }
        if let Some(v) = o.get("offset").filter(|v| !v.is_null()) {
            s.offset = v.as_f64().ok_or("section: offset is a number of mm")?;
        }
        s.flipped = o.get("flip").and_then(Value::as_bool) == Some(true);
    }
    let (origin, normal) = s.plane(d).ok_or("section: that plane is not built")?;
    Ok(Some(cad_render::scene::SectionPlane {
        origin: origin.to_array(),
        normal: normal.to_array(),
    }))
}

/// A document, as a list says it.
pub(super) fn document_said(s: &AppState, d: &OpenDocument) -> Value {
    let mut v = json!({
        "doc": d.id.0,
        "name": d.state.label,
        // an algorithmic part is a part its script makes
        "kind": match () {
            _ if d.state.assembly.is_some() => "assembly",
            _ if d.state.algo.is_some() => "algorithmic",
            _ => "part",
        },
        "path": d.state.path,
        "changed": s.has_unsaved_work(d),
        "showing": s.script.showing == Some(d.id),
    });
    if let Some(open) = open_said(d) {
        v["open"] = json!(open);
    }
    v
}

/// What the user has open in a document, which the next change finishes.
pub(super) fn open_said(d: &OpenDocument) -> Option<String> {
    if let Some(t) = &d.feature_tool {
        return Some(t.kind.title().to_owned());
    }
    if let Some(s) = d.session() {
        return Some(match &s.sketch {
            Some(n) => d.label_of(n),
            None => "a new sketch".into(),
        });
    }
    let v = d.assembly.as_ref()?;
    if v.mate.is_some() {
        Some("Mate".into())
    } else if v.placing.is_some() {
        Some("Insert Components".into())
    } else if v.transform.is_some() {
        Some("Move Component".into())
    } else {
        None
    }
}

pub(super) fn bodies_said(d: &OpenDocument) -> Value {
    Value::Array(
        d.bodies()
            .iter()
            .map(|b| {
                let mut o = json!({
                    "name": b.label,
                    "kind": b.kind,
                    "shows": !d.hidden.contains(&crate::part_state::body_key(&b.id)),
                    // by name, as the Terminal is asked
                    "material": b.material.as_deref().map(|m| d.look_name(LookKind::Material, m)),
                    "finish": d.finish_of(b).map(|f| d.look_name(LookKind::Finish, f)),
                });
                // Freeform's note: feature.get and feature.change reach the
                // tool that made it while it is as that tool left it
                if let Some(made) = &b.made {
                    o["made"] = json!(made);
                }
                o
            })
            .collect(),
    )
}

fn look_kind(action: &str) -> LookKind {
    if action.starts_with("finish") {
        LookKind::Finish
    } else {
        LookKind::Material
    }
}

/// A material or a finish, as a script reads it.
fn look_said(d: &OpenDocument, kind: LookKind, name: &str) -> Option<Value> {
    let lib = d.library();
    let look = lib.look_of(kind, name)?;
    let mut o = Map::new();
    o.insert("name".into(), json!(name));
    if let Some(m) = lib.material(name).filter(|_| kind == LookKind::Material) {
        o.insert("density".into(), json!(m.density));
        // a version: the density is its material's, solid
        if let Some(of) = lib.base_of(&m.id) {
            o.insert("version_of".into(), json!(of.name));
        }
        if let Some(fill) = &m.fill {
            let mm = cad_core::units::Units::default();
            for (key, prop) in crate::part_state::FILL_SAID {
                let said = crate::part_state::fill_text(fill, prop, mm);
                if let Some(v) = said.and_then(|t| t.parse::<f64>().ok()) {
                    o.insert(key.into(), json!(v));
                }
            }
        }
    }
    let two = |x: f32| (f64::from(x) * 1000.0).round() / 1000.0;
    o.insert("color".into(), json!(look.color.hex()));
    o.insert("metal".into(), json!(look.metallic > 0.5));
    o.insert("roughness".into(), json!(two(look.roughness)));
    if look.clear > 0.0 {
        o.insert("clear".into(), json!(two(look.clear)));
    }
    if look.coat > 0.0 {
        o.insert("coat".into(), json!(two(look.coat)));
    }
    if let Some(wood) = look.wood {
        o.insert("wood".into(), json!(wood));
    }
    let paths: Vec<String> = lib
        .categories_of(kind, name)
        .into_iter()
        .flatten()
        .map(|id| lib.category_path(id))
        .collect();
    if !paths.is_empty() {
        o.insert("in".into(), json!(paths));
    }
    if d.owns_look(kind, name) {
        o.insert("this_part".into(), json!(true));
    }
    Some(Value::Object(o))
}

/// The display state a name is.
fn state_named(states: &DisplayStates, said: &str) -> Result<StateId, String> {
    let said = said.trim();
    states
        .states
        .iter()
        .find(|s| s.name == said)
        .or_else(|| {
            states
                .states
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(said))
        })
        .map(|s| s.id)
        .ok_or_else(|| {
            let all: Vec<&str> = states.states.iter().map(|s| s.name.as_str()).collect();
            format!("No display state is called {said}: {}", all.join(", "))
        })
}

/// The display states, as a script reads them.
fn states_said(d: &OpenDocument) -> Value {
    let named = |id: &ObjectName| match d.state.assembly.as_ref() {
        Some(a) => a.component(id).map(assembly::called),
        None => d
            .bodies()
            .iter()
            .find(|b| &b.id == id)
            .map(|b| b.label.clone()),
    };
    let showing = d.state_showing().id;
    Value::Array(
        d.display
            .states
            .iter()
            .map(|s| {
                let mut o = Map::new();
                o.insert("name".into(), json!(s.name));
                if d.display.is_default(s.id) {
                    o.insert("default".into(), json!(true));
                }
                if s.id == showing {
                    o.insert("showing".into(), json!(true));
                    let n = d.state_changes();
                    if n > 0 {
                        o.insert("changes".into(), json!(n));
                    }
                }
                let hidden: Vec<String> = s.hidden.iter().filter_map(named).collect();
                if !hidden.is_empty() {
                    o.insert("hidden".into(), json!(hidden));
                }
                let finishes: Map<String, Value> = s
                    .finishes
                    .iter()
                    .filter_map(|(b, f)| Some((named(b)?, json!(f))))
                    .collect();
                if !finishes.is_empty() {
                    o.insert("finishes".into(), Value::Object(finishes));
                }
                let parts: Map<String, Value> = s
                    .shows
                    .iter()
                    .filter_map(|(c, id)| {
                        let c = d.state.assembly.as_ref()?.component(c)?;
                        let state = d.linked_of(c)?.states.as_ref()?.state(*id)?;
                        Some((assembly::called(c), json!(state.name)))
                    })
                    .collect();
                if !parts.is_empty() {
                    o.insert("parts".into(), Value::Object(parts));
                }
                Value::Object(o)
            })
            .collect(),
    )
}

/// What is selected, by name.
fn selection_said(d: &OpenDocument, ctx: &Ctx) -> Value {
    Value::Array(
        d.selection
            .items
            .iter()
            .map(|i| {
                let owner = match d.state.assembly.as_ref() {
                    Some(a) => a
                        .component(&i.object)
                        .map(assembly::called)
                        .unwrap_or_else(|| i.object.as_str().to_owned()),
                    None => ctx.called(&i.object),
                };
                let whole = ctx.is_part(&i.object);
                json!(match &i.element {
                    Some(e) if whole => e.as_str().to_owned(),
                    Some(e) => format!("{owner}:{}", e.as_str()),
                    None => owner,
                })
            })
            .collect(),
    )
}

/// When an input, a param or an option is asked for.
fn when_said(only: &[When]) -> Option<String> {
    let one = |w: &When| match w {
        When::Is(o, list) => format!("{o} is {}", list.join(" or ")),
        When::IsNot(o, list) => format!("{o} is not {}", list.join(" or ")),
        When::On(o) => format!("{o} is true"),
        When::Off(o) => format!("{o} is false"),
    };
    (!only.is_empty()).then(|| only.iter().map(one).collect::<Vec<_>>().join(", and "))
}

/// A tool, as a script gives it what it takes.
pub(super) fn tool_said(t: &'static Tool) -> Value {
    let start = t.defaults();
    let when = |o: &mut Map<String, Value>, only: &[When]| {
        if let Some(w) = when_said(only) {
            o.insert("when".into(), json!(w));
        }
        // of those, what is not so as the tool starts: what has to be given
        // for it to be asked for
        let given: Vec<When> = only
            .iter()
            .copied()
            .filter(|w| !t.all_hold(&start, &[*w]))
            .collect();
        if !given.is_empty() {
            let with =
                cad_tools::script::only_with(t, &given, cad_tools::script::Spelling::Command);
            o.insert("with".into(), json!(with));
        }
    };
    // a choice not built yet is no choice, nor what waits on it there
    let built = |only: &[When]| {
        only.iter().all(|w| match w {
            When::Is(o, list) => {
                t.options
                    .iter()
                    .find(|x| x.id == *o)
                    .is_none_or(|x| match &x.kind {
                        OptKind::OneOf { choices, .. } => {
                            choices.iter().any(|c| c.built && list.contains(&c.id))
                        }
                        _ => true,
                    })
            }
            _ => true,
        })
    };
    let inputs: Vec<Value> = t
        .inputs
        .iter()
        .filter(|i| i.built && built(i.only))
        .map(|i| {
            let mut o = Map::new();
            o.insert("id".into(), json!(change::input_said(i.id)));
            o.insert("label".into(), json!(i.label.english()));
            let takes: Vec<&str> = [
                (cad_tools::Kind::Sketch, "sketch"),
                (cad_tools::Kind::Region, "region of a sketch"),
                (cad_tools::Kind::Curve, "curve of a sketch"),
                (cad_tools::Kind::Face, "face"),
                (cad_tools::Kind::Edge, "edge"),
                (cad_tools::Kind::Vertex, "vertex"),
                (cad_tools::Kind::Point, "point"),
                (cad_tools::Kind::SketchPoint, "point of a sketch"),
                (cad_tools::Kind::Place, "place"),
                (cad_tools::Kind::Instance, "instance"),
                (cad_tools::Kind::Plane, "plane"),
                (cad_tools::Kind::Axis, "axis"),
                (cad_tools::Kind::Body, "body"),
                (cad_tools::Kind::Feature, "feature"),
            ]
            .into_iter()
            .filter(|(k, _)| i.set.looks_for(*k))
            .map(|(_, w)| w)
            .collect();
            let takes = match (
                change::is_place(i.id),
                i.set.looks_for(cad_tools::Kind::Instance),
            ) {
                (true, _) => vec!["[x, y, z] on it"],
                (_, true) => {
                    vec!["a copy's number (the original is 1), or [n, m] along both directions"]
                }
                _ => takes,
            };
            o.insert("takes".into(), json!(takes));
            o.insert(
                "how_many".into(),
                json!(match (i.count.least(), i.count.most()) {
                    (1, Some(1)) => "1".to_owned(),
                    (n, Some(m)) => format!("{n} to {m}"),
                    (n, None) => format!("{n} or more"),
                }),
            );
            if i.optional {
                o.insert("optional".into(), json!(true));
            }
            if let Some(each) = &i.each {
                o.insert(
                    "each".into(),
                    json!({
                        "id": each.id,
                        "choices": each
                            .choices
                            .iter()
                            .filter(|c| c.built)
                            .map(|c| c.id)
                            .collect::<Vec<_>>(),
                    }),
                );
            }
            if !i.prompt.is_empty() {
                o.insert("prompt".into(), json!(i.prompt.english()));
            }
            when(&mut o, i.only);
            Value::Object(o)
        })
        .collect();
    let params: Vec<Value> = t
        .params
        .iter()
        .filter(|p| built(p.only))
        .map(|p| {
            let mut o = Map::new();
            o.insert("id".into(), json!(p.id));
            o.insert("label".into(), json!(p.label.english()));
            o.insert(
                "unit".into(),
                json!(match p.kind {
                    ParamKind::Length => "mm",
                    ParamKind::Angle => "degrees",
                    ParamKind::Count => "whole number",
                    ParamKind::Factor => "ratio",
                }),
            );
            o.insert("default".into(), json!(p.default));
            if let Some((lo, hi)) = p.range {
                o.insert("range".into(), json!([lo, hi]));
            }
            when(&mut o, p.only);
            Value::Object(o)
        })
        .collect();
    // a switch not built yet is not offered: a script that turned it on
    // got nothing of it
    let mut options: Vec<Value> = t
        .options
        .iter()
        .filter(|x| built(x.only))
        .filter(|x| !matches!(x.kind, OptKind::Switch { built: false, .. }))
        .map(|x| {
            let mut o = Map::new();
            o.insert("id".into(), json!(x.id));
            o.insert("label".into(), json!(x.label.english()));
            match &x.kind {
                OptKind::OneOf {
                    choices, default, ..
                } => {
                    o.insert(
                        "choices".into(),
                        json!(
                            choices
                                .iter()
                                .filter(|c| c.built)
                                .map(|c| c.id)
                                .collect::<Vec<_>>()
                        ),
                    );
                    o.insert("default".into(), json!(default));
                    let tips: Map<String, Value> = choices
                        .iter()
                        .filter(|c| c.built && !c.tip.is_empty())
                        .map(|c| (c.id.to_owned(), json!(c.tip.english())))
                        .collect();
                    if !tips.is_empty() {
                        o.insert("tips".into(), Value::Object(tips));
                    }
                }
                OptKind::Switch { default, tip, .. } => {
                    o.insert("choices".into(), json!([true, false]));
                    o.insert("default".into(), json!(default));
                    if !tip.is_empty() {
                        o.insert("tip".into(), json!(tip.english()));
                    }
                }
                _ => {
                    o.insert("choices".into(), json!("text"));
                }
            }
            when(&mut o, x.only);
            Value::Object(o)
        })
        .collect();
    if change::has_reverse(t) {
        options.push(json!({
            "id": change::REVERSE,
            "label": "Reverse",
            "choices": [true, false],
            "default": false,
            "tip": "Turns it the other way, as a minus on its main value does",
        }));
    }
    let mut o = Map::new();
    o.insert(
        "tool".into(),
        json!(t.id.strip_prefix("feature.").unwrap_or(t.id)),
    );
    o.insert("title".into(), json!(t.title.english()));
    if let Some(a) = cad_script::tools::about_tool(t.id) {
        for (key, said) in [("what", a.what), ("mind", a.mind), ("example", a.example)] {
            if !said.is_empty() {
                o.insert(key.into(), json!(said));
            }
        }
    }
    o.insert("inputs".into(), Value::Array(inputs));
    if !params.is_empty() {
        o.insert("params".into(), Value::Array(params));
    }
    if !options.is_empty() {
        o.insert("options".into(), Value::Array(options));
    }
    Value::Object(o)
}
