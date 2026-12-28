//! Import in the app: its commands (Import from the command
//! bar or the palette, a body ticked or unticked here or by a pick, All,
//! what it makes a body of, its options, Update from File), what the
//! engine reports as it reads (`feature.progress`: the panel's "Loading
//! bodies… 12 of 40" and each body drawn as it comes) and stopping it (Esc
//! sends `kernel.stop`).
//! A child module of `app_state`, so it uses the feature session's own
//! plumbing as the modelling tools do: one session, one preview path, one
//! Enter and Esc. The state is `import_edit`, the panel `import_panel`.

use super::*;
use crate::feature_ops::{Op, OpKind};
use crate::import_edit::ImportOp;
use crate::part_state::PartField;
use crate::tool_words::ImportMake;
use cad_protocol::methods::events::{FeatureProgress, ProgressPhase};
use cad_words::ui::app_import as words;
use serde_json::json;
use std::path::PathBuf;

/// Why an argument of the Import cannot be changed: none of an algorithmic
/// part runs.
const NO_SET: cad_words::Msg = words::NO_IMPORT_OF_AN_ALGORITHMIC_PART;

/// The scene objects of bodies shown as they come in, before the build's
/// answer replaces them with the part as the Import makes it.
pub(crate) const STREAMED: &str = "__cad_import_";

/// What an Import of a CAD part brings of that part's materials and
/// finishes as it is kept: the file it reads, the bodies it
/// makes, what the part sees and its own entries before, and the number its
/// step keeps for them.
pub(crate) struct ImportLooks {
    path: PathBuf,
    bodies: std::collections::BTreeSet<ObjectName>,
    sees: cad_core::materials::Library,
    own: cad_core::materials::Library,
    step: u64,
}

impl ImportLooks {
    /// Inside the Import's transaction, before its commit: the entries its
    /// file keeps that the bodies it makes use and the part has none of go
    /// into the part's own as imported, the engine's step keeping their
    /// number, so Undo takes them out with the Import; one the part has by
    /// id with other values comes in under an id of its own, the bodies
    /// pointed at it. The reply that puts them in the app; none where there
    /// are none, or where the engine refuses (the Import is kept without
    /// them, and the log says so).
    pub(crate) async fn bring(self, k: &KernelClient, doc: DocId) -> Option<KernelReply> {
        use cad_core::materials::LookKind;
        use cad_protocol::methods::part::{BodyChange, LibraryStepParams, SetBodiesParams};
        let state = k.doc_tree(doc).await.ok()?;
        // its bodies, and the pieces of them a build made bodies apart
        let bodies: Vec<_> = state
            .part
            .as_ref()?
            .bodies
            .iter()
            .filter(|b| {
                self.bodies.contains(&b.id)
                    || b.from.as_ref().is_some_and(|f| self.bodies.contains(f))
            })
            .collect();
        let from = crate::files::looks_in_file(&self.path);
        let mut after = self.own.clone();
        let mut points = vec![];
        for kind in [LookKind::Material, LookKind::Finish] {
            let refs = |b: &cad_core::document::Body| match kind {
                LookKind::Material => b.material.clone(),
                LookKind::Finish => b.finish.clone(),
            };
            let named: Vec<String> = bodies.iter().filter_map(|b| refs(b)).collect();
            for (there, here) in after.take_imported(&from, &self.sees, kind, &named) {
                let to: Vec<ObjectName> = bodies
                    .iter()
                    .filter(|b| {
                        refs(b).is_some_and(|r| from.id_of(kind, &r) == Some(there.as_str()))
                    })
                    .map(|b| b.id.clone())
                    .collect();
                let change = match kind {
                    LookKind::Material => BodyChange::Material(Some(here)),
                    LookKind::Finish => BodyChange::Finish(Some(here)),
                };
                points.push((to, change));
            }
        }
        // the bodies are pointed at an entry imported before, though
        // nothing new comes
        let adds = after != self.own;
        if !adds && points.is_empty() {
            return None;
        }
        let kept = async {
            for (bodies, change) in points {
                k.part_set_bodies(SetBodiesParams {
                    doc,
                    bodies,
                    change,
                    part: false,
                    step: None,
                })
                .await?;
            }
            if !adds {
                return Ok(());
            }
            // its name is the Import's, whose step it joins
            k.part_library_step(LibraryStepParams {
                doc,
                name: cad_words::StepName::plain(""),
                step: self.step,
                renames: vec![],
            })
            .await
            .map(|_| ())
        }
        .await;
        if let Err(e) = kept {
            log::warn!("import: its materials and finishes were not kept: {e}");
            return None;
        }
        if !adds {
            return None;
        }
        Some(KernelReply::ImportedLooks {
            doc,
            before: Box::new(self.own),
            after: Box::new(after),
            step: self.step,
        })
    }
}

impl AppState {
    /// An Import of a CAD part being kept (its tool's last request a
    /// commit): what it brings of that part's materials and finishes, its step's number taken. None for anything else.
    pub(crate) fn import_looks(&mut self) -> Option<ImportLooks> {
        let d = self.active()?;
        let t = d.feature_tool.as_ref()?;
        let i = t.op.as_ref().and_then(Op::import)?;
        // an algorithmic part's set keeps none; nor does a script's own
        // document, its file being its script alone
        if !t.finishing_with_commit() || !i.of_part() || i.of_script() || d.state.algo.is_some() {
            return None;
        }
        let looks = ImportLooks {
            path: i.path.clone(),
            bodies: i
                .found
                .iter()
                .filter(|b| !i.skip.contains(&b.name))
                .map(|b| b.object.clone())
                .collect(),
            sees: d.library().into_owned(),
            own: d.own_looks.clone(),
            step: self.next_library_step,
        };
        self.next_library_step += 1;
        Some(looks)
    }

    /// Import's commands; `None` for anything else.
    pub(super) fn import_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        match id {
            "feature.import" => Some(self.import_start_command(args)),
            "import.update_from_file" => Some(self.update_from_file_command(args)),
            "import.edit_argument" => Some(self.edit_import_argument(args)),
            "import.set_argument" => Some(self.set_import_argument(args)),
            "import.toggle" => {
                let Some(body) = args.get("body").and_then(Value::as_str) else {
                    return Some(Err(words::WHICH_BODY.into()));
                };
                let body = body.to_owned();
                Some(self.with_import(|op| op.toggle(&body)))
            }
            "import.all" => {
                let on = args.get("on").and_then(Value::as_bool).unwrap_or(true);
                Some(self.with_import(|op| op.set_all(on)))
            }
            "import.make" => {
                let make = match args.get("make").and_then(Value::as_str) {
                    Some("part") => ImportMake::Part,
                    Some("solid") => ImportMake::Solid,
                    _ => return Some(Err(words::MAKE_A_BODY_OF_EACH_SOLID.into())),
                };
                Some(self.with_import(|op| op.set_make(make)))
            }
            "import.option" => {
                let hidden = args.get("hidden").and_then(Value::as_bool);
                let sew = args.get("sew").and_then(Value::as_bool);
                Some(self.with_import(|op| {
                    let mut changed = false;
                    if let Some(on) = hidden {
                        changed |= op.set_hidden(on);
                    }
                    if let Some(on) = sew {
                        changed |= op.set_sew(on);
                    }
                    changed
                }))
            }
            _ => None,
        }
    }

    /// Import, from the command bar or the palette: where its bodies come from asked (a STEP file,
    /// a CAD part, a PDM part), on an engine whose Import takes parts; else, or with `{"from":
    /// "step"}`, the file browser. `{"from": "cad"}` the browser for a part, `{"from": "pdm"}` the
    /// PDM's library for one, `{"cancel": true}` the question dropped. `{"path"}` imports that file
    /// (as scripts and the harness name it), STEP or `.vola` alike: the engine tells them apart.
    fn import_start_command(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        if args.get("cancel").and_then(Value::as_bool) == Some(true) {
            self.files.import_from = false;
            return Ok(());
        }
        if let Some(path) = args.get("path").and_then(Value::as_str) {
            self.files.import_from = false;
            return self.start_import(crate::files::absolute(PathBuf::from(path)), false);
        }
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.feature_tool.is_some() {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        if d.state.part.is_none() {
            return Err(words::IMPORT_MAKES_BODIES_IN_A_PART.into());
        }
        let doc = d.id;
        let from = args.get("from").and_then(Value::as_str);
        if from.is_some_and(|f| f != "step") && !self.kernel_imports_parts {
            return Err(words::THIS_ENGINE_IMPORTS_STEP_FILES_ONLY.into());
        }
        let prompt = match from {
            None if self.kernel_imports_parts => {
                self.files.import_from = true;
                return Ok(());
            }
            None | Some("step") => words::IMPORT.text(),
            Some("cad") => words::IMPORT_PART.text(),
            Some("algo") => words::IMPORT_ALGORITHMIC_PART.text(),
            Some("pdm") => {
                if let Some(why) = self.import_from_pdm_not() {
                    return Err(why);
                }
                self.files.import_from = false;
                self.pdm_open_import(doc);
                return Ok(());
            }
            Some(other) => {
                return Err(words::import_from_other_it_takes_step(&other));
            }
        };
        self.files.import_from = false;
        if !self.files.native {
            return Err(words::IMPORT_NEEDS_A_FILE_HERE.into());
        }
        let dir = self
            .files
            .last_dir
            .clone()
            .unwrap_or_else(crate::files::documents_dir);
        self.files
            .dialogs
            .push(crate::files::FileDialog::Import { dir, prompt });
        Ok(())
    }

    /// Why Import cannot take a part from the PDM now, if it cannot: the
    /// question's greyed row says it.
    pub(crate) fn import_from_pdm_not(&self) -> Option<cad_words::Text> {
        if !self.pdm.on() {
            return Some(crate::pdm_state::TURN_ON.into());
        }
        if matches!(
            self.pdm.link,
            crate::pdm_state::Link::SignedOut | crate::pdm_state::Link::Mismatch { .. }
        ) {
            return Some(words::SIGN_IN_TO_IMBREX_FIRST.into());
        }
        None
    }

    /// Keys while Import asks where from: Esc drops the question, and no
    /// other reaches the document under it.
    pub(crate) fn import_question_key(&mut self, key: &str) -> Option<bool> {
        if !self.files.import_from {
            return None;
        }
        if key == "escape" {
            self.files.import_from = false;
        }
        Some(true)
    }

    /// Update from File: on the Import running (its panel's
    /// button), else on the Import named (`{"feature"}`: the tree's menu),
    /// the one selected or the part's only one (the palette), which opens,
    /// reads anew and is kept once read, one undo step. `{"path"}`: the
    /// file found elsewhere, remembered there. A file no longer where it
    /// was is asked for, the browser at its old folder.
    fn update_from_file_command(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let path = args
            .get("path")
            .and_then(Value::as_str)
            .map(|p| crate::files::absolute(PathBuf::from(p)));
        let named = args
            .get("feature")
            .and_then(Value::as_str)
            .map(ObjectName::from);
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if let Some(t) = d.feature_tool.as_ref() {
            let Some(op) = t.op.as_ref().and_then(Op::import) else {
                return Err(crate::app_state::FINISH_FIRST.into());
            };
            let feature = t.feature.clone().filter(|_| !t.busy() && !op.loading());
            let Some(feature) = feature else {
                return Err(words::WAIT_FOR_THE_READ_TO_FINISH.into());
            };
            if named.as_ref().is_some_and(|n| n != &feature) {
                return Err(crate::app_state::FINISH_FIRST.into());
            }
            let file = path.unwrap_or_else(|| op.path.clone());
            if !file.is_file() {
                return self.ask_for_file(feature, &file);
            }
            self.with_import(|op| {
                op.ask_update(Some(file));
                true
            })?;
            // sent: a tick after it reads nothing anew
            if let Some(op) = self
                .active_mut()
                .and_then(|d| d.feature_tool.as_mut())
                .and_then(|t| t.op.as_mut())
                .and_then(Op::import_mut)
            {
                op.update_from_file = false;
            }
            return Ok(());
        }
        let feature = match named {
            Some(f) => f,
            None => import_to_update(d)?,
        };
        let is_import = d
            .state
            .objects
            .get(&feature)
            .is_some_and(|o| o.kind == cad_core::document::FeatureKind::Import);
        if !is_import {
            return Err(words::UPDATE_FROM_FILE_UPDATES_AN_IMPORT.into());
        }
        if let Some(d) = self.active_mut() {
            d.pending_update = Some((feature.clone(), path));
        }
        let opened = self.edit_feature(feature);
        if opened.is_err()
            && let Some(d) = self.active_mut()
        {
            d.pending_update = None;
        }
        opened
    }

    /// The file an Update from File reads is not there: asked for with
    /// the file browser, its answer run as `import.update_from_file
    /// {"feature", "path"}`. Under the harness and in tests (no browser)
    /// the command says to name it.
    fn ask_for_file(
        &mut self,
        feature: ObjectName,
        file: &std::path::Path,
    ) -> Result<(), cad_words::Text> {
        let name = crate::import_edit::file_name(file);
        let was = file.parent().map(std::path::Path::to_owned);
        let place = was
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        if !self.files.native {
            return Err(words::name_is_not_in_place_any(&name, &place));
        }
        // the old folder, or the nearest one still there
        let mut dir = was.clone();
        while let Some(d) = &dir {
            if d.is_dir() {
                break;
            }
            dir = d.parent().map(std::path::Path::to_owned);
        }
        let dir = dir.unwrap_or_else(crate::files::documents_dir);
        self.files
            .dialogs
            .push(crate::files::FileDialog::UpdateFrom {
                dir,
                feature,
                name: name.clone(),
            });
        self.say_status(words::name_is_not_in_place_any_2(&name, &place), false);
        Ok(())
    }

    /// An Update from File asked of the Import `got` describes, from the
    /// tree's menu or the palette: whether its file is missing, so it was
    /// asked for and the edit does not open.
    pub(super) fn update_wants_file(&mut self, doc: DocId, got: &pfeature::GetResult) -> bool {
        let Some(d) = self.doc_mut(doc) else {
            return false;
        };
        let Some((feature, path)) = d.pending_update.clone().filter(|(f, _)| f == &got.feature)
        else {
            return false;
        };
        // where it was read from, as its call says
        let was = got
            .call
            .as_ref()
            .and_then(|c| c.text("file"))
            .map(std::path::PathBuf::from);
        let Some(was) = was else {
            d.pending_update = None;
            return false;
        };
        let file = path.unwrap_or(was);
        if file.is_file() {
            d.pending_update = Some((feature, Some(file)));
            return false;
        }
        d.pending_update = None;
        if let Err(why) = self.ask_for_file(feature, &file) {
            self.say_status(why, true);
        }
        true
    }

    /// The Import just opened for an Update from File reads its file anew
    /// and is kept once read.
    pub(super) fn start_pending_update(&mut self, doc: DocId, feature: &ObjectName) {
        let Some(d) = self.doc_mut(doc) else { return };
        let Some((_, path)) = d.pending_update.take().filter(|(f, _)| f == feature) else {
            return;
        };
        let Some(t) = d.feature_tool.as_mut() else {
            return;
        };
        let Some(op) = t.op.as_mut().and_then(Op::import_mut) else {
            return;
        };
        op.ask_update(path);
        op.keep_when_read = true;
        t.rebuild();
        self.flush_feature();
        if let Some(op) = self
            .doc_mut(doc)
            .and_then(|d| d.feature_tool.as_mut())
            .and_then(|t| t.op.as_mut())
            .and_then(Op::import_mut)
        {
            op.update_from_file = false;
        }
    }

    /// Starts an Import of the file at `path` in the showing part, at the
    /// bar; `opening`: File > Open's, which finishes by itself once read.
    pub(crate) fn start_import(
        &mut self,
        path: PathBuf,
        opening: bool,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.feature_tool.is_some() {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let part = d
            .state
            .part
            .as_ref()
            .ok_or(cad_words::Text::from(words::THIS_DOCUMENT_HAS_NO_PART))?;
        // a part with nothing in it yet: the view follows the bodies in
        let fit = part.bodies.is_empty();
        let part = part.name.clone();
        let size = std::fs::metadata(&path)
            .map_err(|_| words::path_could_not_be_found(&path.display()))?
            .len();
        self.files.last_dir = path.parent().map(std::path::Path::to_owned);
        // Pending builds nothing: its file goes in first.
        let mut tool = FeatureTool::start(
            ToolKind::Op(OpKind::Import),
            part,
            feature_edit::Target::Pending,
            0.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        let mut op = ImportOp::new(path, size, opening);
        op.fit = fit;
        tool.op = Some(Op::Import(op));
        // on its contract: its box the bodies it keeps, none until the
        // file's read answers
        crate::tool_bind::import_ticked(&mut tool);
        tool.target = feature_edit::Target::Op;
        tool.rebuild();
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        let doc = d.id;
        self.name_import(doc);
        // its button is the Solids tab's, lit while it runs
        self.command_tab = CommandTab::Solids;
        self.flush_feature();
        Ok(())
    }

    /// The Import running in `doc`, when its file is a PDM part's in
    /// the cache, goes by the part's title and version ("Bracket v3"), not
    /// the cache's name for the file.
    pub(super) fn name_import(&mut self, doc: DocId) {
        let Some(root) = self.pdm_cache_root() else {
            return;
        };
        let Some(path) = self
            .doc(doc)
            .and_then(|d| d.feature_tool.as_ref())
            .and_then(|t| t.op.as_ref())
            .and_then(Op::import)
            .map(|op| op.path.clone())
        else {
            return;
        };
        let Some(link) = crate::pdm_docs::link_of(&root, &path) else {
            return;
        };
        let Some(title) = self.pdm.summary(link.item).map(|s| s.title.clone()) else {
            return;
        };
        let number = self
            .pdm
            .details
            .get(&link.item)
            .and_then(|d| d.version(link.version))
            .map(|v| v.number);
        let shown = match number {
            Some(n) => words::title_v_n(&n, &title).to_string(),
            None => title,
        };
        if let Some(op) = self
            .doc_mut(doc)
            .and_then(|d| d.feature_tool.as_mut())
            .and_then(|t| t.op.as_mut())
            .and_then(Op::import_mut)
        {
            op.shown = Some(shown);
        }
    }

    /// Changes the running Import (`f` says whether anything changed) and
    /// builds it again.
    fn with_import(
        &mut self,
        f: impl FnOnce(&mut ImportOp) -> bool,
    ) -> Result<(), cad_words::Text> {
        let Some(t) = self.active_mut().and_then(|d| d.feature_tool.as_mut()) else {
            return Err(words::NO_IMPORT_IS_RUNNING.into());
        };
        let Some(op) = t.op.as_mut().and_then(Op::import_mut) else {
            return Err(words::NO_IMPORT_IS_RUNNING.into());
        };
        if f(op) {
            // its box on its contract holds what it keeps
            crate::tool_bind::import_ticked(t);
            t.error = None;
            t.rebuild();
            self.flush_feature();
        }
        Ok(())
    }

    /// The running Import's set of an algorithmic part's arguments, as the
    /// engine said it.
    fn import_set(&self) -> Option<cad_core::algo::SetUse> {
        self.active()?
            .feature_tool
            .as_ref()?
            .op
            .as_ref()
            .and_then(Op::import)?
            .file
            .algo
            .clone()
    }

    /// `import.edit_argument` `{name}`: the running Import's argument's field
    /// opened.
    fn edit_import_argument(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        use crate::app_algo_args::{Control, field_text, rows_of};
        self.commit_part_typing();
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .ok_or(cad_words::Text::from(words::WHICH_ARGUMENT))?
            .to_owned();
        let set = self.import_set().ok_or(NO_SET)?;
        let units = self.active().map(|d| d.units).unwrap_or_default();
        let row = rows_of(&set.declared, &set.values, units)
            .into_iter()
            .find(|r| r.name == name)
            .ok_or_else(|| words::its_part_has_no_argument_name(&name))?;
        if row.control != Control::Field {
            return Err(words::label_is_picked_not_typed(&row.label));
        }
        let decl = set.declared.iter().find(|d| d.name == name);
        let number = decl.is_some_and(|d| d.kind.numeric());
        let text = decl
            .map(|d| field_text(d, &row.value, units))
            .unwrap_or_default();
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.pane.argument_error = None;
        d.begin_typing_as(PartField::ImportArgument(name), text, number);
        Ok(())
    }

    /// What was typed into the running Import's argument: refused, the field
    /// stays open saying why; the value it has, nothing read; else read again
    /// with the new set.
    pub(crate) fn commit_import_argument(
        &mut self,
        name: String,
        text: String,
    ) -> Result<(), cad_words::Text> {
        use crate::app_algo_args::{read, values_of};
        let set = self.import_set().ok_or(NO_SET)?;
        let units = self.active().map(|d| d.units).unwrap_or_default();
        let Some(decl) = set.declared.iter().find(|d| d.name == name).cloned() else {
            return Ok(());
        };
        let now = set
            .values
            .get(&name)
            .cloned()
            .unwrap_or(decl.default.clone());
        match read(&decl, &text, units) {
            Err(why) => {
                let d = self
                    .active_mut()
                    .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
                let target = PartField::ImportArgument(name);
                d.begin_typing_as(target, text, decl.kind.numeric());
                if let Some(t) = d.pane.typing.as_mut() {
                    t.buf.click(t.buf.text.len(), 1, false);
                }
                d.pane.argument_error = Some(why.clone().into());
                Err(why.into())
            }
            Ok(v) if cad_core::algo::same(&now, &v) => Ok(()),
            Ok(v) => {
                let values = values_of(&set.declared, &set.values, Some(&name), Some(&v));
                if let Some(d) = self.active_mut() {
                    d.pane.argument_error = None;
                }
                self.with_import(|op| op.set_arguments(values))
            }
        }
    }

    /// `import.set_argument` `{name, value}`: a switch, a segment or a menu's
    /// choice of the running Import's arguments.
    fn set_import_argument(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        use crate::app_algo_args::values_of;
        self.commit_part_typing();
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .ok_or(cad_words::Text::from(words::WHICH_ARGUMENT))?;
        let value = args.get("value").ok_or(cad_words::Text::from(
            words::IMPORT_SET_ARGUMENT_NEEDS_A_VALUE,
        ))?;
        let set = self.import_set().ok_or(NO_SET)?;
        let decl = set
            .declared
            .iter()
            .find(|d| d.name == name)
            .ok_or_else(|| words::its_part_has_no_argument_name(&name))?;
        let v = decl.regular(value)?;
        let values = values_of(&set.declared, &set.values, Some(name), Some(&v));
        self.with_import(|op| op.set_arguments(values))
    }

    /// A specified argument of many choices clicked in the Import's panel: its
    /// menu under the pointer, the one in the set ticked.
    pub fn open_import_choices(&mut self, name: &str, at: (f32, f32)) {
        let Some(set) = self.import_set() else {
            return;
        };
        let units = self.active().map(|d| d.units).unwrap_or_default();
        let Some(row) = crate::app_algo_args::rows_of(&set.declared, &set.values, units)
            .into_iter()
            .find(|r| r.name == name)
        else {
            return;
        };
        let entries: Vec<crate::menus::MenuEntry> = row
            .choices
            .iter()
            .map(|(v, label)| {
                crate::menus::MenuItem::new(
                    label,
                    "circle",
                    "import.set_argument",
                    json!({ "name": name, "value": v }),
                )
                .no_keys()
                .checked(cad_core::algo::same(v, &row.value))
                .into()
            })
            .collect();
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// Esc while an Import reads: the engine stops it (it answers the
    /// build `stopped`, then the abort runs).
    pub(super) fn import_stop_if_loading(&mut self) {
        let loading = self
            .active()
            .and_then(|d| d.feature_tool.as_ref())
            .filter(|t| t.busy())
            .and_then(|t| t.op.as_ref())
            .and_then(Op::import)
            .is_some_and(ImportOp::loading);
        if loading {
            self.worker.stop(self.hold_lane());
        }
    }

    /// What the engine reported of a build (`feature.progress`): the
    /// running Import of `doc` hears how far it is, and each body it made
    /// shows at once.
    pub(super) fn import_heard(
        &mut self,
        params: Value,
        metas: Vec<cad_protocol::envelope::AttachmentMeta>,
        blobs: Vec<Vec<u8>>,
    ) {
        let Ok(p) = serde_json::from_value::<FeatureProgress>(params) else {
            return;
        };
        let Some(d) = self.doc_mut(p.doc) else {
            return;
        };
        let Some(op) = d
            .feature_tool
            .as_mut()
            .and_then(|t| t.op.as_mut())
            .and_then(Op::import_mut)
        else {
            return;
        };
        // after the build's answer: what it said then is old
        if !op.loading() {
            return;
        }
        let reading_anew = p.phase == ProgressPhase::Reading
            && !matches!(op.progress, crate::import_edit::Progress::Reading(_));
        op.heard(&p);
        let fit = op.fit;
        // its box keeps every body as it comes, ticked
        if let Some(t) = d.feature_tool.as_mut() {
            crate::tool_bind::import_ticked(t);
        }
        if reading_anew || (p.phase == ProgressPhase::Bodies && p.done == Some(0)) {
            d.clear_streamed();
        }
        let (Some(body), Some(mut mesh)) = (p.body, p.mesh) else {
            return;
        };
        if mesh.attachments.is_empty() {
            mesh.attachments = metas;
        }
        let Ok(shape) = TessellatedShape::decode(mesh, &blobs) else {
            return;
        };
        let name = ObjectName(format!("{STREAMED}{}", body.object));
        d.show_shape(&name, &shape);
        if !body.ticked
            && let Some(o) = d.scene.get_mut(&name)
        {
            o.highlight = cad_render::scene::Highlight::Ghost;
        }
        if fit {
            d.fit_content();
        }
    }

    /// An Import reopened: what it reads and leaves out, tessellated to
    /// show faint over the part rolled back to it.
    pub(super) fn import_ghost(&mut self, doc: DocId, feature: ObjectName) {
        let mesh = self.view_mesh();
        self.worker.submit(move |k| {
            let ghost = block(tessellate_part(k, mesh, doc, &feature, ShapePart::Tool))
                .filter(|g| !g.result.faces.is_empty());
            KernelReply::ImportGhost {
                doc,
                feature,
                ghost,
            }
        });
    }

    /// Holds an Import's reports back after `n` bodies, and the replies
    /// with them (the harness's `hold_import`: a capture of it loading);
    /// `None` lets them in, in order.
    pub fn hold_import(&mut self, n: Option<u32>) {
        match n {
            Some(n) => {
                self.held_import = Some((n, vec![]));
                self.held_busy.get_or_insert_with(Vec::new);
            }
            None => {
                if let Some((_, held)) = self.held_import.take() {
                    for message in held {
                        self.kernel_event(message);
                    }
                }
                for (lane, reply) in self.held_busy.take().unwrap_or_default() {
                    self.take_reply_in(lane, reply);
                }
            }
        }
    }
}

impl OpenDocument {
    /// The bodies shown as they came in go (the build's answer shows the
    /// part as the Import makes it, or the tool was left).
    pub(crate) fn clear_streamed(&mut self) {
        let gone: Vec<ObjectName> = self
            .scene
            .objects
            .iter()
            .filter(|o| o.name.as_str().starts_with(STREAMED))
            .map(|o| o.name.clone())
            .collect();
        for name in gone {
            self.scene.remove(&name);
        }
        // what they said of their faces too, shown or not: a body's row
        // counted the faces of a streamed body gone from the view
        let streamed = |o: &ObjectName| o.as_str().starts_with(STREAMED);
        self.face_bodies.retain(|(o, _), _| !streamed(o));
        self.body_elements.retain(|o, _| !streamed(o));
    }

    /// What an Import reads and leaves out, faint over the part, there to
    /// see and to tick by a pick (Highlight::Ghost).
    pub(crate) fn show_ghost(&mut self, ghost: Option<&TessellatedShape>) {
        let name = ObjectName::from(PREVIEW_OBJECT);
        match ghost {
            Some(shape) if !shape.result.faces.is_empty() => {
                self.show_shape(&name, shape);
                if let Some(o) = self.scene.get_mut(&name) {
                    o.highlight = cad_render::scene::Highlight::Ghost;
                    o.color = None;
                }
            }
            _ => {
                self.scene.remove(&name);
                self.face_bodies.retain(|(o, _), _| o != &name);
            }
        }
    }

    /// The view fitted to what it shows (an Import into an empty part,
    /// as its bodies come in).
    pub(crate) fn fit_content(&mut self) {
        if let Some((min, max)) = self.content_bounds() {
            self.camera.fit(min, max);
        }
    }

    /// Whether the running tool is an Import that fits the view to it.
    pub(crate) fn import_fits(&self) -> bool {
        self.feature_tool
            .as_ref()
            .and_then(|t| t.op.as_ref())
            .and_then(Op::import)
            .is_some_and(|i| i.fit)
    }

    /// Whether the running tool is an Import.
    pub(crate) fn importing(&self) -> bool {
        self.feature_tool
            .as_ref()
            .and_then(|t| t.op.as_ref())
            .and_then(Op::import)
            .is_some()
    }
}

/// The Import Update from File updates when none is named: the one
/// selected (its row, or a body it made), else the part's only one.
fn import_to_update(d: &OpenDocument) -> Result<ObjectName, cad_words::Text> {
    let part = d
        .state
        .part
        .as_ref()
        .ok_or(words::THIS_DOCUMENT_HAS_NO_PART)?;
    let imports: Vec<&cad_core::document::Feature> = part
        .features
        .iter()
        .filter(|f| f.kind == cad_core::document::FeatureKind::Import)
        .collect();
    let selected = d.selection.items.iter().find_map(|i| {
        imports
            .iter()
            .find(|f| f.name == i.object || f.bodies.iter().any(|b| b.id == i.object))
    });
    if let Some(f) = selected {
        return Ok(f.name.clone());
    }
    match imports.as_slice() {
        [one] => Ok(one.name.clone()),
        [] => Err(words::THIS_PART_HAS_NO_IMPORT_TO.into()),
        _ => Err(words::SELECT_THE_IMPORT_TO_UPDATE.into()),
    }
}

/// "A, B and C".
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => {
            words::join_and_last(&rest.join(cad_words::app::LIST_SEPARATOR.text()), &last)
                .to_string()
        }
    }
}

/// The status bar with one body selected that an Import made (its row
/// in the tree clicked): which Import, and which of its bodies a later
/// Delete Body takes out (struck through in its row).
pub(super) fn made_by_line(d: &OpenDocument) -> Option<String> {
    let part = d.state.part.as_ref()?;
    let selected = d.selected_body_rows();
    let [body] = selected.as_slice() else {
        return None;
    };
    let import = part.features.iter().find(|f| {
        f.kind == cad_core::document::FeatureKind::Import
            && f.bodies.iter().any(|b| b.id == body.id)
    })?;
    let mut line = words::label_made_by_label2_shift_click(&body.label, &import.label).to_string();
    let struck: Vec<(&str, String)> = import
        .bodies
        .iter()
        .filter_map(|b| {
            let by = part.removed_by(&b.id)?;
            Some((b.label.as_str(), d.label_of(by)))
        })
        .collect();
    if let Some((label, by)) = struck.first() {
        if struck.len() == 1 {
            line.push_str(&words::label_is_struck_through_by_removes(&by, &label).to_string());
        } else {
            let names: Vec<&str> = struck.iter().map(|(l, _)| *l).collect();
            line.push_str(
                &words::names_are_struck_through_later_features(&listed(&names)).to_string(),
            );
        }
    }
    Some(line)
}

/// The status bar with nothing selected: what failed (the rest built, a
/// failed feature skipped), else what the rollback bar leaves out.
pub(super) fn part_line(d: &OpenDocument) -> Option<String> {
    let part = d.state.part.as_ref()?;
    let failed: Vec<String> = d.failures().iter().map(|f| d.label_of(f)).collect();
    let failed: Vec<&str> = failed.iter().map(String::as_str).collect();
    if !failed.is_empty() {
        return Some(words::failed_failed_the_rest_built(&listed(&failed)).to_string());
    }
    let at = part.rollback_index();
    if at >= part.features.len() {
        return None;
    }
    let left: Vec<&str> = part.features[at..]
        .iter()
        .map(|f| f.label.as_str())
        .collect();
    let tip = part
        .tip
        .as_ref()
        .map(|t| d.label_of(t))
        .unwrap_or_else(|| words::THE_START.text().into());
    Some(words::rolled_back_to_tip_left_verb(&listed(&left), left.len(), &tip).to_string())
}

/// What an Import's build shows: the part as it makes it (rolled back to
/// it, or the final part when asked) and, faint, the bodies it leaves out.
pub(super) async fn import_preview(
    k: &cad_kernel::KernelClient,
    mesh: super::ViewMesh,
    doc: DocId,
    body: &ObjectName,
    result: &pfeature::FeatureResult,
    scope: pfeature::Scope,
) -> (Option<TessellatedShape>, Option<TessellatedShape>) {
    let shown = match scope {
        pfeature::Scope::Feature => {
            tessellate_part(k, mesh, doc, &result.feature, ShapePart::Result).await
        }
        pfeature::Scope::All => tessellate_body(k, mesh, doc, body).await,
    };
    let left_out = if result.found.iter().any(|b| !b.ticked) {
        tessellate_part(k, mesh, doc, &result.feature, ShapePart::Tool).await
    } else {
        None
    };
    (shown, left_out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::{run, scratch, state};
    use crate::import_edit::Progress;
    use serde_json::json;

    /// A STEP file of three parts the mock makes boxes of.
    fn three_parts(dir: &std::path::Path) -> PathBuf {
        let path = dir.join("kit.step");
        std::fs::write(
            &path,
            "ISO-10303-21;\nDATA;\n#1 = PRODUCT('Kit','Kit','',(#9));\n\
             #2 = PRODUCT_DEFINITION_FORMATION('','',#1);\n#3 = PRODUCT_DEFINITION('design','',#2,#8);\n\
             #4 = PRODUCT('Wing','Wing','',(#9));\n#5 = PRODUCT_DEFINITION_FORMATION('','',#4);\n\
             #6 = PRODUCT_DEFINITION('design','',#5,#8);\n#7 = PRODUCT('Fin','Fin','',(#9));\n\
             #10 = PRODUCT_DEFINITION_FORMATION('','',#7);\n#11 = PRODUCT_DEFINITION('design','',#10,#8);\n\
             #12 = PRODUCT('Tail','Tail','',(#9));\n#13 = PRODUCT_DEFINITION_FORMATION('','',#12);\n\
             #14 = PRODUCT_DEFINITION('design','',#13,#8);\n\
             #20 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','Wing','',#3,#6,$);\n\
             #21 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','Fin','',#3,#11,$);\n\
             #22 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('3','Tail','',#3,#14,$);\nENDSEC;\n",
        )
        .unwrap();
        path
    }

    fn op(s: &AppState) -> Option<&ImportOp> {
        s.active()?.feature_tool.as_ref()?.op.as_ref()?.import()
    }

    /// Import from the command: the panel's bodies as the engine reports
    /// them, each drawn as it comes, then the part as it makes it; a body
    /// unticked here or by a pick on its face; OK keeps Import1, its row
    /// listing them, the unticked one faint.
    #[test]
    fn an_import_runs_ticks_and_is_kept() {
        let mut s = state();
        let dir = scratch("import");
        let path = three_parts(&dir);
        run(&mut s, "feature.import", json!({ "path": path })).unwrap();
        let o = op(&s).expect("the Import runs");
        assert_eq!(o.progress, Progress::Done);
        let names: Vec<&str> = o.found.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["Wing", "Fin", "Tail"]);
        assert_eq!(o.file.name, "kit.step");
        assert!(o.fit, "an empty part: the view follows the bodies");
        let d = s.active().unwrap();
        assert!(
            d.scene
                .source(&d.state.part.as_ref().unwrap().name)
                .is_some(),
            "the part as it makes it shows"
        );
        assert!(
            !d.scene
                .objects
                .iter()
                .any(|o| o.name.as_str().starts_with(STREAMED)),
            "the bodies shown as they came went with the answer"
        );
        // unticked in the panel, then Fin by a pick on its face
        run(&mut s, "import.toggle", json!({ "body": "Tail" })).unwrap();
        let fin = op(&s)
            .unwrap()
            .found
            .iter()
            .find(|b| b.name == "Fin")
            .unwrap()
            .object
            .clone();
        let d = s.active().unwrap();
        let part = d.state.part.as_ref().unwrap().name.clone();
        let face = d
            .face_bodies
            .iter()
            .find(|((o, _), b)| o == &part && **b == fin)
            .map(|((_, e), _)| e.clone())
            .expect("Fin's faces in the part shown");
        run(
            &mut s,
            "selection.set",
            json!({ "object": part.to_string(), "element": face.to_string() }),
        )
        .unwrap();
        let o = op(&s).unwrap();
        assert_eq!(o.ticked(), 1, "{:?}", o.skip);
        assert!(
            s.active()
                .unwrap()
                .scene
                .objects
                .iter()
                .any(|o| o.name.as_str() == PREVIEW_OBJECT
                    && o.highlight == cad_render::scene::Highlight::Ghost),
            "what it leaves out, faint"
        );
        assert!(s.hint().contains("Fin and Tail unticked"), "{}", s.hint());
        // ticked again by a pick on its faint face
        run(&mut s, "import.toggle", json!({ "body": "Fin" })).unwrap();
        run(&mut s, "feature.accept", Value::Null).unwrap();
        let d = s.active().unwrap();
        assert!(d.feature_tool.is_none());
        let part = d.state.part.as_ref().unwrap();
        let import = &part.features[0];
        assert_eq!(
            (import.label.as_str(), &import.kind),
            ("Import1", &cad_core::document::FeatureKind::Import)
        );
        assert_eq!(part.bodies.len(), 2);
        assert!(d.scene.source(&ObjectName::from(PREVIEW_OBJECT)).is_none());
        // its row opens out to the bodies, the unticked one faint
        let name = import.name.clone();
        run(&mut s, "tree.toggle", json!({ "object": name.to_string() })).unwrap();
        let rows = crate::feature_tree::rows(&s);
        let made: Vec<(&str, bool, Option<&str>)> = rows
            .iter()
            .filter(|r| r.depth == 2)
            .map(|r| (r.label.as_str(), r.hidden, r.note))
            .collect();
        assert_eq!(
            made,
            [
                ("Wing", false, None),
                ("Fin", false, None),
                ("Tail", true, Some("unticked"))
            ]
        );
        let row = rows.iter().find(|r| r.label == "Import1").unwrap();
        assert_eq!(row.badge.as_deref(), Some("2"));
        // a click on a body's row selects it, and says which Import made it
        let wing = rows.iter().find(|r| r.label == "Wing").unwrap();
        assert!(wing.body);
        let body = wing.object.clone().unwrap();
        run(
            &mut s,
            "selection.body",
            json!({ "body": body.to_string() }),
        )
        .unwrap();
        assert!(
            s.hint()
                .starts_with("Wing, made by Import1 · Shift-click to add"),
            "{}",
            s.hint()
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Reopened: as it was built, its options and its ticks, the features
    /// after it waiting; a changed option reads the file again.
    #[test]
    fn an_import_reopens_and_reads_again_on_an_option() {
        let mut s = state();
        let dir = scratch("import-edit");
        let path = three_parts(&dir);
        run(&mut s, "feature.import", json!({ "path": path })).unwrap();
        run(&mut s, "import.toggle", json!({ "body": "Fin" })).unwrap();
        run(&mut s, "feature.accept", Value::Null).unwrap();
        let name = s.active().unwrap().state.part.as_ref().unwrap().features[0]
            .name
            .clone();
        // as a double-click on its row edits it
        run(
            &mut s,
            "selection.set",
            json!({ "object": name.to_string() }),
        )
        .unwrap();
        run(
            &mut s,
            "feature.edit",
            json!({ "feature": name.to_string() }),
        )
        .unwrap();
        let t = s.active().unwrap().feature_tool.as_ref().expect("editing");
        assert_eq!(t.editing.as_deref(), Some("Import1"));
        let o = t.op.as_ref().and_then(Op::import).unwrap();
        assert_eq!(o.ticked(), 2);
        assert!(o.skip.contains("Fin"));
        assert!(
            s.active()
                .unwrap()
                .scene
                .source(&ObjectName::from(PREVIEW_OBJECT))
                .is_some(),
            "Fin, faint"
        );
        run(&mut s, "import.make", json!({ "make": "part" })).unwrap();
        let o = op(&s).unwrap();
        assert_eq!(o.progress, Progress::Done, "read again and made");
        assert!(o.skip.contains("Fin"), "still unticked");
        run(&mut s, "feature.cancel", Value::Null).unwrap();
        assert!(s.active().unwrap().feature_tool.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The harness's hold: the reports after so many bodies wait, so the
    /// panel says "Loading bodies… 1 of 3" with one body drawn.
    #[test]
    fn a_held_import_shows_it_loading() {
        let mut s = state();
        let dir = scratch("import-held");
        let path = three_parts(&dir);
        s.hold_import(Some(1));
        run(&mut s, "feature.import", json!({ "path": path })).unwrap();
        let o = op(&s).unwrap();
        assert_eq!(o.progress, Progress::Bodies { done: 1, total: 3 });
        assert_eq!(
            o.progress_line().unwrap().0,
            "Loading bodies… 1 of 3",
            "{:?}",
            o.progress
        );
        assert_eq!(o.more_line().as_deref(), Some("2 more to read"));
        assert_eq!(
            s.active()
                .unwrap()
                .scene
                .objects
                .iter()
                .filter(|o| o.name.as_str().starts_with(STREAMED))
                .count(),
            1
        );
        // Enter waits while it loads
        run(&mut s, "feature.accept", Value::Null).unwrap();
        assert!(s.active().unwrap().feature_tool.is_some());
        s.hold_import(None);
        s.settle();
        assert_eq!(op(&s).unwrap().progress, Progress::Done);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// File > Open of a STEP file: a new part named after it with Import1
    /// in it, kept by itself; opening it is no change to save.
    #[test]
    fn a_step_file_opens_as_a_part_with_import1() {
        let mut s = state();
        let dir = scratch("import-open");
        let path = three_parts(&dir);
        run(&mut s, "file.open", json!({ "path": path })).unwrap();
        s.settle();
        let d = s.active().unwrap();
        assert_eq!(d.state.label, "kit");
        assert!(d.feature_tool.is_none(), "kept by itself");
        let part = d.state.part.as_ref().unwrap();
        assert_eq!(part.features[0].label, "Import1");
        assert_eq!(part.bodies.len(), 3);
        assert!(!s.has_unsaved_work(d), "opening a file is no change");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A STEP file of the parts named (a product each under one
    /// assembly), as the mock reads one, written over `path`.
    fn parts(path: &std::path::Path, names: &[&str]) {
        let mut text = String::from(
            "ISO-10303-21;\nDATA;\n#1 = PRODUCT('Kit','Kit','',(#9));\n\
             #2 = PRODUCT_DEFINITION_FORMATION('','',#1);\n#3 = PRODUCT_DEFINITION('design','',#2,#8);\n",
        );
        for (i, name) in names.iter().enumerate() {
            let n = 10 + i * 10;
            text.push_str(&format!(
                "#{n} = PRODUCT('{name}','{name}','',(#9));\n#{} = PRODUCT_DEFINITION_FORMATION('','',#{n});\n\
                 #{} = PRODUCT_DEFINITION('design','',#{},#8);\n\
                 #{} = NEXT_ASSEMBLY_USAGE_OCCURRENCE('{i}','{name}','',#3,#{},$);\n",
                n + 1,
                n + 2,
                n + 1,
                n + 3,
                n + 2
            ));
        }
        text.push_str("ENDSEC;\n");
        std::fs::write(path, text).unwrap();
    }

    fn import_name(s: &AppState) -> ObjectName {
        s.active().unwrap().state.part.as_ref().unwrap().features[0]
            .name
            .clone()
    }

    fn labels(s: &AppState) -> Vec<String> {
        s.active()
            .unwrap()
            .state
            .part
            .as_ref()
            .unwrap()
            .bodies
            .iter()
            .map(|b| b.label.clone())
            .collect()
    }

    /// From the tree's menu: Import1 opens, reads its file anew (Tail gone,
    /// Rudder new, Fin's tick kept) and is kept by itself, one undo step;
    /// the status bar says what happened.
    #[test]
    fn update_from_file_from_the_menu_reads_anew_and_is_kept() {
        let mut s = state();
        // what the status bar says stays to be read (as under the harness)
        s.sticky_status = true;
        let dir = scratch("import-update");
        let path = three_parts(&dir);
        run(&mut s, "feature.import", json!({ "path": path })).unwrap();
        run(&mut s, "import.toggle", json!({ "body": "Fin" })).unwrap();
        run(&mut s, "feature.accept", Value::Null).unwrap();
        let name = import_name(&s);
        let menu = crate::menus::tree_row(s.active().unwrap(), &name);
        let item = menu
            .iter()
            .find_map(|e| match e {
                crate::menus::MenuEntry::Item(i) if i.label == "Update from File" => Some(i),
                _ => None,
            })
            .expect("on the Import's menu");
        assert_eq!(
            item.command,
            Some((
                "import.update_from_file",
                json!({ "feature": name.to_string() })
            ))
        );
        let undo = s.active().unwrap().state.undo.len();
        parts(&path, &["Wing", "Fin", "Rudder"]);
        run(
            &mut s,
            "import.update_from_file",
            json!({ "feature": name.to_string() }),
        )
        .unwrap();
        s.settle();
        let d = s.active().unwrap();
        assert!(d.feature_tool.is_none(), "kept by itself once read");
        assert_eq!(labels(&s), ["Wing", "Rudder"], "Fin still unticked");
        let d = s.active().unwrap();
        assert_eq!(d.state.undo.len(), undo + 1, "one undo step");
        assert_eq!(
            d.state.undo.first().map(String::as_str),
            Some("Update Import1 from File")
        );
        assert_eq!(
            s.status_text()
                .as_ref()
                .map(|(m, care)| (m.as_str(), *care)),
            Some(("Updated from file: 3 bodies, 1 new, 1 missing", true)),
            "said, and a body gone asks for care"
        );
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert_eq!(labels(&s), ["Wing", "Tail"], "undone, all of it");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A body from before Import was a feature has no file kept: Edit says
    /// so and what to do instead, and opens nothing.
    #[test]
    fn a_legacy_imported_body_says_why_it_cannot_be_edited() {
        let mut s = state();
        let dir = scratch("import-legacy-edit");
        let path = three_parts(&dir);
        run(&mut s, "feature.import", json!({ "path": path })).unwrap();
        run(&mut s, "feature.accept", Value::Null).unwrap();
        let name = import_name(&s);
        s.active_mut()
            .unwrap()
            .state
            .objects
            .get_mut(&name)
            .unwrap()
            .kind = cad_core::document::FeatureKind::Imported;
        run(
            &mut s,
            "selection.set",
            json!({ "object": name.to_string() }),
        )
        .unwrap();
        let err = run(
            &mut s,
            "feature.edit",
            json!({ "feature": name.to_string() }),
        )
        .unwrap_err();
        assert!(err.contains("its file was not stored"), "{err}");
        assert!(err.contains("import the file again"), "{err}");
        assert!(s.active().unwrap().feature_tool.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// From the Import's panel: read anew in the session, what happened
    /// said in the panel and the status bar; OK keeps it.
    #[test]
    fn update_from_file_in_the_panel() {
        let mut s = state();
        // what the status bar says stays to be read (as under the harness)
        s.sticky_status = true;
        let dir = scratch("import-update-panel");
        let path = three_parts(&dir);
        run(&mut s, "feature.import", json!({ "path": path })).unwrap();
        run(&mut s, "feature.accept", Value::Null).unwrap();
        let name = import_name(&s);
        run(
            &mut s,
            "selection.set",
            json!({ "object": name.to_string() }),
        )
        .unwrap();
        run(
            &mut s,
            "feature.edit",
            json!({ "feature": name.to_string() }),
        )
        .unwrap();
        parts(&path, &["Wing", "Fin", "Tail", "Rudder"]);
        run(&mut s, "import.update_from_file", json!({})).unwrap();
        let o = op(&s).expect("still open");
        assert_eq!(o.progress, Progress::Done);
        assert_eq!(
            o.update_line().map(|l| l.english()).as_deref(),
            Some("Updated from file: 4 bodies, 1 new")
        );
        assert_eq!(o.ticked(), 4, "Rudder comes in ticked");
        assert!(!o.update_from_file, "read once");
        assert!(
            s.hint().starts_with("Editing Import1: Updated from file"),
            "{}",
            s.hint()
        );
        run(&mut s, "feature.accept", Value::Null).unwrap();
        assert!(s.active().unwrap().feature_tool.is_none());
        assert_eq!(labels(&s), ["Wing", "Fin", "Tail", "Rudder"]);
        assert_eq!(
            s.status_text()
                .as_ref()
                .map(|(m, care)| (m.as_str(), *care)),
            Some(("Updated from file: 4 bodies, 1 new", false))
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The file gone from where it was read: asked for (the browser at
    /// its old folder; under tests, the command says to name it), then
    /// read from where it was found and remembered there. The palette's
    /// Update from File takes the part's only Import.
    #[test]
    fn a_missing_file_is_asked_for_and_remembered_where_found() {
        let mut s = state();
        // what the status bar says stays to be read (as under the harness)
        s.sticky_status = true;
        let dir = scratch("import-update-missing");
        let path = three_parts(&dir);
        run(&mut s, "feature.import", json!({ "path": path })).unwrap();
        run(&mut s, "feature.accept", Value::Null).unwrap();
        let name = import_name(&s);
        std::fs::remove_file(&path).unwrap();
        run(&mut s, "import.update_from_file", Value::Null).unwrap();
        let (said, _) = s.status.clone().unwrap();
        assert!(said.starts_with("kit.step is no longer in "), "{said}");
        assert!(
            said.ends_with("Give its new path: {\"path\": \"…\"}"),
            "{said}"
        );
        assert!(s.active().unwrap().feature_tool.is_none(), "nothing opened");
        // with a browser: asked for at the old folder
        s.files.native = true;
        run(&mut s, "import.update_from_file", Value::Null).unwrap();
        assert_eq!(
            s.files.dialogs.pop(),
            Some(crate::files::FileDialog::UpdateFrom {
                dir: dir.clone(),
                feature: name.clone(),
                name: "kit.step".into(),
            })
        );
        assert!(
            s.status
                .as_ref()
                .unwrap()
                .0
                .starts_with("kit.step is no longer in "),
            "{:?}",
            s.status
        );
        s.files.native = false;
        // found elsewhere: read from there, remembered there
        let moved = dir.join("moved");
        std::fs::create_dir_all(&moved).unwrap();
        let found = moved.join("kit v2.step");
        parts(&found, &["Wing", "Fin"]);
        run(
            &mut s,
            "import.update_from_file",
            json!({ "feature": name.to_string(), "path": found }),
        )
        .unwrap();
        s.settle();
        assert_eq!(labels(&s), ["Wing", "Fin"]);
        run(
            &mut s,
            "selection.set",
            json!({ "object": name.to_string() }),
        )
        .unwrap();
        run(
            &mut s,
            "feature.edit",
            json!({ "feature": name.to_string() }),
        )
        .unwrap();
        let o = op(&s).unwrap();
        assert_eq!(
            (o.path.as_path(), o.file.name.as_str()),
            (found.as_path(), "kit v2.step")
        );
        run(&mut s, "feature.cancel", Value::Null).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
