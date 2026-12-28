//! A sketch entity template's tab: File › Open of a template file opens a
//! tab holding its sketch alone, open at once and kept open while the tab
//! is, so there is no Exit Sketch or Discard. Its origin is the point it is
//! placed by; its variables are made in the Variables panel, each value the
//! default a placed copy starts from; ⌘S saves the file. What finishes the
//! sketch, builds a feature or belongs to a part's model (drawings, exports,
//! configurations, display states, properties, materials, Imbrex) does not
//! apply there: it is not offered, and run anyway it says why.

use crate::app_state::{AppState, Mode, OpenDocument};
use cad_commands::Category;
use cad_core::ids::{DocId, ObjectName};
use cad_words::ui::app_entity_template as words;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// What a command run in a template's tab that does not apply there says.
pub const NOT_HERE: cad_words::Msg = words::A_SKETCH_ENTITY_TEMPLATE_HOLDS_ONE;

/// What Text and Insert Sketch Entity say there: a
/// template is curves alone, as Save as Template takes no entity.
pub const CURVES_ONLY: cad_words::Msg = words::A_SKETCH_ENTITY_TEMPLATE_HOLDS_PLAIN;

/// Whether `id` (of `category`) does not apply in a template's tab.
pub fn refuses(id: &str, category: Category) -> bool {
    // its sketch stays open: nothing finishes it or opens another
    if matches!(
        id,
        "sketch.exit" | "sketch.discard" | "sketch.new" | "sketch.new_3d"
    ) {
        return true;
    }
    // it holds curves alone
    if matches!(id, "sketch.text" | "sketch.insert_entity") {
        return true;
    }
    // its variables are made here
    if matches!(id, "variable.show" | "variable.new") {
        return false;
    }
    if matches!(
        category,
        Category::Feature
            | Category::Drawing
            | Category::Annotate
            | Category::Assembly
            | Category::Extension
    ) {
        return true;
    }
    const PART_ONLY: [&str; 9] = [
        "configuration.",
        "display_state.",
        "property.",
        "look.",
        "body.",
        "evaluate.",
        "import.",
        "part.export_",
        "part.convert",
    ];
    if PART_ONLY.iter().any(|p| id.starts_with(p)) {
        return true;
    }
    matches!(
        id,
        "file.export_part"
            | "file.export_drawing"
            | "file.export_assembly"
            | "file.print"
            | "file.print_sheet"
            | "pdm.commit"
            | "pdm.ask_commit"
            | "pdm.release"
            | "pdm.lock"
            | "pdm.unlock"
            | "pdm.branch"
            | "pdm.copy_as_new"
    )
}

impl OpenDocument {
    /// Its one sketch, a template's.
    pub fn template_sketch(&self) -> Option<ObjectName> {
        self.state
            .objects
            .iter()
            .find(|(_, o)| o.kind.is_sketch())
            .map(|(name, _)| name.clone())
    }
}

impl AppState {
    /// Whether the tab showing is a sketch entity template's.
    pub fn template_showing(&self) -> bool {
        self.drawing().is_none()
            && self.ext_tab().is_none()
            && self.active().is_some_and(|d| d.state.template)
    }

    /// Whether `id` applies in the tab showing: everything does but, in a
    /// template's, what [`refuses`] names.
    pub fn fits_tab(&self, id: &str) -> bool {
        if !self.template_showing() {
            return true;
        }
        self.commands
            .get(id)
            .is_none_or(|spec| !refuses(id, spec.category))
    }

    /// Why `id` is refused in the tab showing, if it is.
    pub(crate) fn tab_refuses(&self, id: &str) -> Option<cad_words::Text> {
        let spec = self.commands.get(id)?;
        (!self.fits_tab(id)).then(|| match id {
            "sketch.text" | "sketch.insert_entity" => CURVES_ONLY.into(),
            _ => words::not_here_title_is_for_parts(NOT_HERE, spec.title().trim_end_matches('…')),
        })
    }

    /// Why Save as Template's file was not written, said in its pane, where
    /// the user is looking, its picks kept; the status bar too when the
    /// pane has gone.
    pub(crate) fn template_refused(&mut self, doc: DocId, message: cad_words::Text) {
        let pane = self
            .doc_mut(doc)
            .and_then(|d| d.editor.as_mut())
            .filter(|e| {
                e.tool
                    .as_ref()
                    .is_some_and(|t| t.kind == crate::app_state::SketchTool::SaveTemplate)
            })
            .is_some_and(|e| e.tool_refused(message.clone()));
        if !pane {
            self.say(message, true);
        }
    }

    /// A template opened (from its file, or recovered): its sketch open at
    /// once if its tab shows, else when it does.
    pub(crate) fn template_opened(&mut self, doc: DocId) {
        if let Some(d) = self.doc_mut(doc) {
            d.template_tried = false;
        }
        self.keep_template_sketch_open(std::time::Instant::now());
    }

    /// A template's tab showing without its sketch open (opened in the
    /// background, or a failure that left the sketch) opens it, once until
    /// it has opened; the status bar then says what the tab is
    /// (`sketch_hint`). Whether it asked.
    pub(crate) fn keep_template_sketch_open(&mut self, now: std::time::Instant) -> bool {
        if !self.template_showing() {
            return false;
        }
        let Some(d) = self.active() else { return false };
        // one opening again after the engine stopped is not the engine's yet,
        // and one still building what its file did not keep takes no sketch
        // until it has
        if d.template_tried
            || d.rebuild
                .as_ref()
                .is_some_and(crate::open_rebuild::Rebuild::opening_running)
            || crate::recovery::reopening(d.id)
            || !matches!(d.mode, Mode::Model)
            || d.feature_tool.is_some()
        {
            return false;
        }
        let Some(sketch) = d.template_sketch() else {
            let label = d.state.label.clone();
            if let Some(d) = self.active_mut() {
                d.template_tried = true;
            }
            self.say(words::label_holds_no_sketch_draw_one(&label), true);
            return true;
        };
        if let Some(d) = self.active_mut() {
            d.template_tried = true;
        }
        self.edit_sketch(sketch, now);
        true
    }
}

/// The templates in `dir`, by name: Insert Sketch Entity's list. Only the names are read; the one picked is read by
/// the engine.
pub fn templates_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut out: Vec<PathBuf> = read
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| x.eq_ignore_ascii_case(cad_brand::ENTITY_TEMPLATE_EXT))
        })
        .collect();
    out.sort_by_key(|p| p.file_stem().map(|n| n.to_string_lossy().to_lowercase()));
    out
}

/// Whether a template's file name holds `query` (any case, trimmed): the
/// list narrows as the search is typed.
pub fn template_listed(path: &Path, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || path
            .file_stem()
            .is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&query))
}

/// The first file `base` free in `dir`: `base`, else `base 2`, `base 3`.
pub fn free_template_path(dir: &Path, base: &str) -> PathBuf {
    let ext = cad_brand::ENTITY_TEMPLATE_EXT;
    (1..)
        .map(|k| match k {
            1 => dir.join(format!("{base}.{ext}")),
            k => dir.join(format!("{base} {k}.{ext}")),
        })
        .find(|p| !p.exists())
        .expect("a name is free")
}

impl AppState {
    /// New Template…: a template's tab with its one
    /// sketch empty and open, named as the first file free in the templates
    /// folder, where its first ⌘S writes it.
    pub(crate) fn new_entity_template(&mut self) -> Result<(), cad_words::Text> {
        if !self.kernel_solids {
            return Err(words::A_SKETCH_ENTITY_TEMPLATE_NEEDS_A.into());
        }
        let dir = PathBuf::from(&self.settings.templates_dir);
        // a name the app gives is English in every language, as Sketch1
        let label = free_template_path(&dir, words::TEMPLATE.english())
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| words::TEMPLATE.english().into());
        let task = crate::busy::Task::named(words::creating_label(&label).to_string());
        self.worker.submit_as(task, move |k| {
            let made = crate::app_state::block(async {
                let info = k.doc_new_template(&label, None).await?;
                k.doc_tree(info.id).await
            });
            match made {
                Ok(tree) => crate::app_state::KernelReply::DocCreated { tree },
                Err(e) => crate::app_state::KernelReply::Failed {
                    doc: None,
                    what: words::NEW_TEMPLATE.into(),
                    message: crate::app_state::human_text(&e),
                    leave_sketch: false,
                },
            }
        });
        Ok(())
    }

    /// Where a template never saved goes at its first ⌘S: the templates
    /// folder, by its name, else the first name free there.
    pub(crate) fn new_template_path(&self, doc: DocId) -> Option<PathBuf> {
        let d = self.doc(doc)?;
        if !d.state.template || d.state.path.is_some() {
            return None;
        }
        Some(free_template_path(
            Path::new(&self.settings.templates_dir),
            &d.state.label,
        ))
    }

    /// Insert Sketch Entity's list read again from the templates folder.
    pub(crate) fn list_templates(&mut self) {
        self.insert_files = templates_in(Path::new(&self.settings.templates_dir));
        // each drawn small beside its name
        self.ask_template_pictures();
    }

    /// Insert Sketch Entity's commands: `sketch.insert_pick` (`{"path"}`, or
    /// `{"browse": true}` to ask for a file first) has the engine read that
    /// template for it; `sketch.entity_search` (`{"text"?}`: set, else typed
    /// in) narrows the list. None for any other command.
    pub(crate) fn insert_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        match id {
            "sketch.insert_pick" if args.get("browse").and_then(Value::as_bool) == Some(true) => {
                self.files.dialogs.push(crate::files::FileDialog::Pick {
                    prompt: words::INSERT.text(),
                    command: "sketch.insert_pick",
                    args: serde_json::json!({}),
                });
                Some(Ok(()))
            }
            // one the part keeps itself
            "sketch.insert_pick" if args.get("part").is_some() => {
                let uid = args.get("part").and_then(Value::as_str)?.to_owned();
                let doc = self.active()?.id;
                Some(self.ask_template_read(
                    crate::app_entity_library::TemplateSource::Part { doc, uid },
                    None,
                    crate::app_entity_library::TemplateFor::Insert,
                ))
            }
            // the organisation's, by its entry
            "sketch.insert_pick" if args.get("entry").is_some() => {
                let entry = args
                    .get("entry")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                Some(self.insert_pick_shared(entry))
            }
            "sketch.insert_pick" => {
                let Some(path) = args.get("path").and_then(Value::as_str).map(PathBuf::from) else {
                    return Some(Err(words::WHICH_TEMPLATE.into()));
                };
                Some(self.ask_template_read(
                    crate::app_entity_library::TemplateSource::File(path),
                    None,
                    crate::app_entity_library::TemplateFor::Insert,
                ))
            }
            // another version of the selected copy
            "sketch.template_version" => Some(self.template_version(args)),
            // the search is the sketch editor's, a part's or a drawing's
            "sketch.entity_search" => {
                let e = self.sketch_editor_mut()?;
                match args.get("text").and_then(Value::as_str) {
                    Some(text) => {
                        e.search = None;
                        e.entity_search = text.to_owned();
                    }
                    None => e.begin_search(crate::sketch_edit::SearchOf::Entity),
                }
                Some(Ok(()))
            }
            _ => None,
        }
    }
}
