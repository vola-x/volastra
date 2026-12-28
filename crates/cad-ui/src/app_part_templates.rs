//! The sketch entity templates a part keeps itself, in the app: the
//! Features tree's Templates folder and its menu, Make Local Copy on a
//! copy of a file's or Imbrex's, and Save to My Templates…. The engine
//! keeps them (`Part::templates`), so Undo, Discard and a save need
//! nothing here.
//!
//! The list follows the engine's tree. While a sketch is open no tree comes,
//! so [`AppState::ask_part_templates`] asks for the list alone when a copy
//! was put down, deleted or changed.

use crate::app_entity_library::{TemplateAsk, TemplateFor, TemplateSource};
use crate::app_state::{AppState, KernelReply, OpenDocument, block, human_text};
use crate::busy::Task;
use crate::part_state::PartField;
use cad_core::document::PartTemplate;
use cad_core::ids::{DocId, ObjectName};
use cad_protocol::methods::sketch as psketch;
use cad_protocol::sketch::{EntitySource, SketchState, TemplateCopy};
use cad_words::ui::app_part_templates as words;
use serde_json::{Value, json};
use std::path::PathBuf;

/// The Templates folder's key in `OpenDocument::expanded`.
pub const FOLDER: &str = "__templates";

/// A template's row in the Features tree goes by this and its identity.
const ROW: &str = "__template:";

/// The key of the row of the part's template `uid`.
pub fn row_key(uid: &str) -> ObjectName {
    ObjectName::from(format!("{ROW}{uid}").as_str())
}

/// The template a row's key names, if it is one's.
pub fn of_row(key: &ObjectName) -> Option<&str> {
    key.as_str().strip_prefix(ROW)
}

/// How many copies the part has of one: "used twice".
pub fn uses(n: u32) -> String {
    words::used_n_times(&n).to_string()
}

/// The copies of templates `state` has, by the change or version each is of: another list, and the part's is asked for again.
fn copies(state: &SketchState) -> Vec<String> {
    let mut out: Vec<String> = state
        .entities
        .iter()
        .filter_map(|e| match &e.source {
            EntitySource::Template { key, .. } => state.templates.get(key),
            EntitySource::Text { .. } => None,
        })
        .map(TemplateCopy::key)
        .collect();
    out.sort();
    out
}

/// Which part's template a tab edits, and what to go
/// back to.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateOf {
    pub doc: DocId,
    pub uid: String,
    /// The sketch that was open, opened again after.
    pub resume: Option<ObjectName>,
}

/// What OK in a template's tab changes: "both copies in Part1".
pub fn changes(n: u32, name: &str, part: &str) -> String {
    match n {
        0 => words::editing_name_no_copies(&name, &part).to_string(),
        n => words::editing_name_ok_changes(&n, &name, &part).to_string(),
    }
}

/// The part's templates and copies in `tree`, taken alone.
fn listed(doc: DocId, tree: cad_core::document::DocumentState) -> KernelReply {
    let p = tree.part.unwrap_or_default();
    KernelReply::PartTemplates {
        doc,
        templates: p.templates,
        copies: p.template_copies,
    }
}

impl OpenDocument {
    /// The templates the part keeps itself.
    pub fn part_templates(&self) -> &[PartTemplate] {
        self.state.part.as_ref().map_or(&[], |p| &p.templates)
    }

    pub fn part_template(&self, uid: &str) -> Option<&PartTemplate> {
        self.part_templates().iter().find(|t| t.uid == uid)
    }

    /// The template's row clicked last, while nothing else is selected:
    /// what F2 renames.
    pub fn template_selected(&self) -> Option<&str> {
        let uid = self.template_row.as_deref()?;
        (self.selection.is_empty() && self.part_template(uid).is_some()).then_some(uid)
    }
}

impl AppState {
    /// The part's templates' commands; none for any other.
    pub(crate) fn part_template_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let uid = || -> Result<String, cad_words::Text> {
            args.get("uid")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| words::WHICH_TEMPLATE.into())
        };
        Some(match id {
            "part_template.select" => uid().map(|uid| {
                self.run("selection.set", json!({}));
                if let Some(d) = self.active_mut() {
                    d.template_row = Some(uid);
                }
            }),
            "part_template.insert" => uid().and_then(|uid| self.insert_part_template(uid)),
            // {"uid"?, "resume"?}: else the selected copy's; `resume` the
            // sketch that was closed for it
            "part_template.edit" => self.edit_part_template(args),
            "part_template.ok" => match self.active().map(|d| d.id) {
                Some(doc) => self.keep_part_template(doc),
                None => Ok(()),
            },
            // closes its tab, asking first where it changed
            // the sketch's own Discard, which closes the tab here
            "part_template.discard" => self.discard_sketch(args),
            "part_template.rename" => uid().and_then(|uid| {
                let d = self.active_mut().ok_or(words::OPEN_A_PART_FIRST)?;
                let name = d
                    .part_template(&uid)
                    .map(|t| t.name.clone())
                    .ok_or(words::WHICH_TEMPLATE)?;
                d.begin_typing(PartField::TemplateName(uid), name);
                Ok(())
            }),
            "part_template.delete" => uid().and_then(|uid| {
                let doc = self
                    .active()
                    .map(|d| d.id)
                    .ok_or(words::OPEN_A_PART_FIRST)?;
                self.change_part_templates(doc, words::DELETE_TEMPLATE, move |k| {
                    block(k.sketch_delete_template(doc, uid.clone()))
                });
                Ok(())
            }),
            // {"uid", "path"?}: asks where without a path
            "part_template.write" => uid().and_then(|uid| self.write_part_template(uid, args)),
            "part_template.local" => self.make_local_copy(),
            // the selected copy's template and every copy of it in the part
            // made its newest
            "part_template.update" => self.update_template_copies(args),
            // Save to Imbrex… on a copy of the part's own: asks what changed;
            // {"now": true} saves it, {"cancel": true} drops the question
            "part_template.share" => self.share_part_template(args),
            // Save as Template: a name Imbrex has no template of
            "part_template.new_name" => self.new_template_name(),
            _ => return None,
        })
    }

    /// Insert in This Sketch: Insert Sketch Entity started with it.
    fn insert_part_template(&mut self, uid: String) -> Result<(), cad_words::Text> {
        let doc = self
            .active()
            .filter(|d| d.editor.is_some())
            .map(|d| d.id)
            .ok_or(words::OPEN_A_SKETCH_FIRST)?;
        self.run("sketch.insert_entity", Value::Null);
        self.ask_template_read(TemplateSource::Part { doc, uid }, None, TemplateFor::Insert)
    }

    /// `command` changes the part's sketches, so one open is finished first,
    /// that it is a step of the part's: asked again once it has closed, with
    /// `resume` the sketch to open again. Whether it waits for that.
    pub(crate) fn sketch_finished_for(
        &mut self,
        command: &str,
        mut args: Value,
    ) -> Result<bool, cad_words::Text> {
        use crate::app_state::make_way::Exit;
        let open = self.active().and_then(|d| d.session());
        let Some(sketch) = open.map(|s| s.sketch.clone()) else {
            return Ok(false);
        };
        // Exit Sketch stops once for a profile that is not right; that is for
        // its user to see on the way back, not here
        let closed = match self.close_sketch_as(true)? {
            Exit::Stopped => self.close_sketch_as(true)?,
            done => done,
        };
        match closed {
            Exit::Stopped => return Ok(true),
            // what its tool held goes in first
            Exit::Waits => {}
            Exit::Closing => {
                if let Some(sketch) = sketch {
                    args["resume"] = json!(sketch.to_string());
                }
            }
        }
        self.wait_then(command, args);
        Ok(true)
    }

    /// Edit Template: the part's own opened in a tab of its own. A sketch
    /// open is finished first, so the edit is a step of the part, and opened
    /// again after.
    fn edit_part_template(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self.active().ok_or(words::OPEN_A_PART_FIRST)?;
        let doc = d.id;
        let selected = || {
            let e = d.editor.as_ref()?;
            let EntitySource::Template { key, .. } = &e.selected_entity()?.source else {
                return None;
            };
            Some(e.model.state.templates.get(key)?.uid.clone())
        };
        let uid = args.get("uid").and_then(Value::as_str).map(str::to_owned);
        let uid = uid.or_else(selected).ok_or(words::WHICH_TEMPLATE)?;
        let name = d
            .part_template(&uid)
            .map(|t| t.name.clone())
            .ok_or(words::WHICH_TEMPLATE)?;
        // open already: its tab
        let open = self.documents.iter().position(|o| {
            o.template_of
                .as_ref()
                .is_some_and(|of| of.doc == doc && of.uid == uid)
        });
        if let Some(i) = open {
            self.active_document = Some(i);
            return Ok(());
        }
        if self.sketch_finished_for("part_template.edit", json!({ "uid": uid }))? {
            return Ok(());
        }
        let resume = args.get("resume").and_then(Value::as_str);
        let of = TemplateOf {
            doc,
            uid: uid.clone(),
            resume: resume.map(ObjectName::from),
        };
        self.worker.submit_as(Task::Background, move |k| {
            let opened = block(async {
                let copy = k.sketch_part_template(doc, uid).await?;
                let info = k.doc_new_template(&name, Some(copy)).await?;
                k.doc_tree(info.id).await
            });
            match opened {
                Ok(tree) => KernelReply::PartTemplateOpened { tree, of },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::THE_TEMPLATE.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            }
        });
        Ok(())
    }

    /// OK in a template's tab: the part's template made what the tab holds,
    /// and every copy of it in the part, one step of the part's Undo.
    pub(crate) fn keep_part_template(&mut self, from: DocId) -> Result<(), cad_words::Text> {
        let Some(of) = self.doc(from).and_then(|d| d.template_of.clone()) else {
            return Ok(());
        };
        let label = self.doc(from).map(|d| d.state.label.clone());
        let label = label.unwrap_or_default();
        if self.doc(of.doc).is_none() {
            return Err(words::its_part_is_closed(&label));
        }
        // a curve half drawn is kept first, as every OK keeps it
        if self.active().is_some_and(|d| d.id == from) && self.sketch_makes_way() {
            self.wait_then("part_template.ok", Value::Null);
            return Ok(());
        }
        let task = Task::named(words::updating_name(&label).to_string());
        self.worker.submit_as(task, move |k| {
            let taken = block(async {
                let copy = k.sketch_held_template(from).await?;
                k.sketch_take_template(psketch::TakeTemplateParams {
                    doc: of.doc,
                    uid: of.uid.clone(),
                    copy,
                })
                .await
            });
            match taken {
                Ok(tree) => KernelReply::PartTemplateTaken { from, of, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(from),
                    what: words::THE_TEMPLATE.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            }
        });
        Ok(())
    }

    /// The edit is in the part: its tab goes, and the part shows it.
    pub(crate) fn part_template_taken(
        &mut self,
        from: DocId,
        of: TemplateOf,
        tree: cad_core::document::DocumentState,
    ) {
        let name = self.doc(from).map(|d| d.state.label.clone());
        let said = words::name_is_changed(&name.unwrap_or_default());
        let doc = of.doc;
        self.apply_reply(KernelReply::TreeSaid { doc, tree, said });
        self.run("file.close", json!({ "doc": from.0, "force": true }));
        self.ask_template_pictures();
    }

    /// What a part's tab is called: its name, a template of a part's own with
    /// whose it is ("Bracket in Part1").
    pub fn tab_label(&self, d: &OpenDocument) -> String {
        let part = d.template_of.as_ref().and_then(|of| self.doc(of.doc));
        match part {
            Some(p) => words::name_in_part(&d.state.label, &p.state.label).to_string(),
            // a virtual part's says whose it is
            None => match self.virtual_label(d) {
                Some(said) => said.to_string(),
                None => d.state.label.clone(),
            },
        }
    }

    /// Back in the part a template was edited from, the sketch that was open
    /// open again.
    pub(crate) fn back_to_part(&mut self, of: &TemplateOf) {
        let Some(i) = self.documents.iter().position(|d| d.id == of.doc) else {
            return;
        };
        self.active_document = Some(i);
        self.resume_sketch(of.resume.clone());
    }

    /// The sketch that was finished for a change to a template, open again.
    pub(crate) fn resume_sketch(&mut self, sketch: Option<ObjectName>) {
        let there = |d: &&OpenDocument, s: &ObjectName| {
            d.session().is_none() && d.state.objects.contains_key(s)
        };
        if let Some(sketch) = sketch
            && self.active().filter(|d| there(d, &sketch)).is_some()
        {
            self.edit_sketch(sketch, std::time::Instant::now());
            // seen as it was left, never turned or zoomed again
            if let Some(d) = self.active_mut() {
                d.stay_put();
            }
        }
    }

    /// Save to My Templates…: the part's own written as a file any part can
    /// use, the part unchanged.
    fn write_part_template(&mut self, uid: String, args: &Value) -> Result<(), cad_words::Text> {
        let d = self.active().ok_or(words::OPEN_A_PART_FIRST)?;
        let doc = d.id;
        let name = d
            .part_template(&uid)
            .map(|t| t.name.clone())
            .ok_or(words::WHICH_TEMPLATE)?;
        let Some(path) = args.get("path").and_then(Value::as_str).map(PathBuf::from) else {
            let dir = PathBuf::from(&self.settings.templates_dir);
            let free = crate::app_entity_template::free_template_path(&dir, &name);
            let _ = std::fs::create_dir_all(&dir);
            self.files
                .dialogs
                .push(crate::files::FileDialog::SaveTemplate {
                    dir,
                    name: free
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    uid,
                });
            return Ok(());
        };
        // whatever was typed, a template's file ends in its extension
        let path = match path.extension().and_then(|x| x.to_str()) {
            Some(x) if x.eq_ignore_ascii_case(cad_brand::ENTITY_TEMPLATE_EXT) => path,
            _ => PathBuf::from(format!(
                "{}.{}",
                path.display(),
                cad_brand::ENTITY_TEMPLATE_EXT
            )),
        };
        self.worker.submit_as(Task::Background, move |k| {
            let params = psketch::WriteTemplateParams {
                doc,
                uid,
                path: path.clone(),
            };
            match block(k.sketch_write_template(params)) {
                Ok(()) => KernelReply::TemplateWritten { path },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::THE_TEMPLATE.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            }
        });
        Ok(())
    }

    /// Make Local Copy: the selected copy's template kept in the part under
    /// its own name, and the copy made one of that, which can be edited.
    fn make_local_copy(&mut self) -> Result<(), cad_words::Text> {
        let (doc, entity, copy) = self
            .active()
            .and_then(|d| {
                let e = d.editor.as_ref()?;
                let entity = e.selected_entity()?;
                let EntitySource::Template { key, .. } = &entity.source else {
                    return None;
                };
                Some((d.id, entity.id, e.model.state.templates.get(key)?.clone()))
            })
            .ok_or(words::SELECT_A_COPY_OF_A_TEMPLATE)?;
        if copy.in_part {
            return Ok(());
        }
        let source = TemplateSource::Part {
            doc,
            uid: copy.uid.clone(),
        };
        self.template_asked = Some(TemplateAsk {
            source: source.clone(),
            shared: None,
            purpose: TemplateFor::Local { entity },
            target: crate::app_entity_library::TemplateTarget::Part(doc),
        });
        self.worker.submit_as(Task::Background, move |k| {
            let result = block(k.sketch_keep_template(doc, copy)).map_err(|e| human_text(&e));
            KernelReply::TemplateRead { source, result }
        });
        Ok(())
    }

    /// A template's name typed in its row, kept: one step.
    pub(crate) fn commit_template_name(
        &mut self,
        uid: String,
        name: String,
    ) -> Result<(), cad_words::Text> {
        let d = self.active_mut().ok_or(words::OPEN_A_PART_FIRST)?;
        let doc = d.id;
        if name.is_empty() || d.part_template(&uid).is_none_or(|t| t.name == name) {
            return Ok(());
        }
        self.change_part_templates(doc, words::RENAME_TEMPLATE, move |k| {
            block(k.sketch_rename_template(psketch::RenameTemplateParams {
                doc,
                uid: uid.clone(),
                name: name.clone(),
            }))
        });
        Ok(())
    }

    /// A change to the part's templates, its tree taken with it; beside a
    /// sketch open, whose step it joins, the list alone.
    fn change_part_templates(
        &mut self,
        doc: DocId,
        what: cad_words::Msg,
        run: impl FnOnce(
            &cad_kernel::KernelClient,
        ) -> Result<cad_core::document::DocumentState, cad_kernel::KernelError>
        + Send
        + 'static,
    ) {
        let sketching = self.doc(doc).is_some_and(|d| d.session().is_some());
        self.worker
            .submit_as(Task::Background, move |k| match run(k) {
                Ok(tree) if sketching => listed(doc, tree),
                Ok(tree) => KernelReply::Tree { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: what.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            });
    }

    /// The part's templates asked for again.
    pub(crate) fn ask_part_templates(&mut self, doc: DocId) {
        self.worker
            .submit_as(Task::Background, move |k| match block(k.doc_tree(doc)) {
                Ok(tree) => listed(doc, tree),
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::THE_TEMPLATE.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            });
    }

    /// A step of the sketch open was kept: the list asked for again where
    /// the copies it has of the part's templates are others now.
    pub(crate) fn part_templates_follow(&mut self, doc: DocId) {
        let Some(d) = self.doc_mut(doc) else { return };
        let Some(e) = &d.editor else { return };
        let now = copies(&e.model.state);
        if d.template_copies != now {
            d.template_copies = now;
            self.ask_part_templates(doc);
        }
    }

    /// The part's templates as they are now.
    pub(crate) fn part_templates_came(
        &mut self,
        doc: DocId,
        list: Vec<PartTemplate>,
        copies: Vec<cad_core::document::TemplateCopies>,
    ) {
        let Some(d) = self.doc_mut(doc) else { return };
        // a copy in the sketch open says its template's new name
        if let Some(e) = &mut d.editor {
            for t in &list {
                e.template_named(&t.uid, &t.name);
            }
        }
        if let Some(p) = &mut d.state.part {
            p.templates = list;
            p.template_copies = copies;
        }
        self.ask_template_pictures();
    }

    /// A template's row right-clicked.
    pub fn open_part_template_menu(&mut self, uid: String, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        if d.feature_tool.is_some() || d.part_template(&uid).is_none() {
            return;
        }
        let sketching = d.editor.is_some();
        self.run("part_template.select", json!({ "uid": uid }));
        self.menu = Some(crate::menus::OpenMenu::new(
            at,
            crate::menus::template_menu(&uid, sketching),
        ));
    }
}
