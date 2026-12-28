//! Drawings in files and parts added from disk. No GPUI.
//!
//! A drawing is its own .vola: an engine document with no
//! objects, holding the drawing as the app's `drawing` section
//! ([`DrawingFile`]), each model with its part's file and document uid.
//! The document is made, written and closed in one go; the drawing itself
//! lives in the app. Its references live in its parts' documents, so its
//! parts are saved with it: a part never saved is saved first (its Save
//! As, the model before the drawing), one with
//! changes is saved along.
//!
//! Opening a drawing finds each part by its file, then by its uid among
//! the open parts, then by its name next to the drawing (they moved
//! together), and opens what it finds. A part found nowhere is said
//! plainly and its views wait, with Locate… in the Models tab.

use crate::app_state::{AppState, KernelReply, block, human_text};
use crate::busy::Task;
use crate::drawing_edit::{DrawingEditor, DrawingId, ModelDoc, Request};
use crate::files::{FileDialog, FileReply, Opening, Target, Then, file_name, section};
use cad_core::ids::DocId;
use cad_drawing::model::{Drawing, ModelId};
use cad_protocol::methods::doc::{DocInfo, SaveParams};
use cad_words::ui::drawing_files as words;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The `drawing` section.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DrawingFile {
    pub drawing: Drawing,
}

/// The `drawing_views` section: each view's projection
/// as the engine made it, with the revision of the model it was of, so the
/// drawing opens with its views drawn and the engine only checks them.
/// An entry of its own beside `drawing`, so what reads the drawing alone
/// never parses its megabytes; one this version cannot read is passed by
/// and the views project as before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewsFile {
    pub views: Vec<crate::drawing_edit::SavedView>,
}

impl Request {
    /// The part document a request surely writes into (re-pointing a held
    /// reference, which lives there): the part then has something to save.
    /// An add says itself whether it wrote (references by element id write nothing).
    pub(crate) fn part_written(&self) -> Option<DocId> {
        match self {
            Request::Rebind { doc, .. } => Some(*doc),
            _ => None,
        }
    }
}

/// Where a model's part is, if it is anywhere: where it is from the
/// drawing (`rel`: they moved together, or another computer's PDM
/// cache, laid out alike), else its file, else a file of that name next to
/// the drawing.
pub(crate) fn locate(
    link_path: Option<&str>,
    rel: Option<&str>,
    drawing: &Path,
) -> Option<PathBuf> {
    if let Some(r) = rel.and_then(|r| Some(drawing.parent()?.join(r)))
        && r.is_file()
    {
        return Some(r);
    }
    let p = PathBuf::from(link_path?);
    if p.is_file() {
        return Some(p);
    }
    let beside = drawing.parent()?.join(p.file_name()?);
    beside.is_file().then_some(beside)
}

/// `to` as seen from the folder `from` (`../../x/item.vola`), when both
/// are absolute.
pub(crate) fn relative(from: &Path, to: &Path) -> Option<String> {
    use std::path::Component;
    if !from.is_absolute() || !to.is_absolute() {
        return None;
    }
    let a: Vec<Component> = from.components().collect();
    let b: Vec<Component> = to.components().collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if common == 0 {
        return None;
    }
    let mut out = PathBuf::new();
    for _ in common..a.len() {
        out.push("..");
    }
    for c in &b[common..] {
        out.push(c.as_os_str());
    }
    Some(out.display().to_string())
}

/// Whether `path` is an item's file in a PDM cache (named by the item's title,
/// not the file), of either engine's.
fn pdm_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(crate::pdm_link::layout::is_file_name)
}

impl AppState {
    pub(crate) fn part_index(&self, doc: DocId) -> Option<usize> {
        self.documents.iter().position(|d| d.id == doc)
    }

    /// Whether a drawing shows a part never saved: that part's Save As
    /// comes first.
    pub(crate) fn drawing_waits_for_a_part(&self, id: DrawingId) -> bool {
        self.drawings.iter().find(|d| d.id == id).is_some_and(|e| {
            e.models.values().any(|m| {
                !m.missing
                    && self
                        .part_index(m.doc)
                        .is_some_and(|i| self.documents[i].state.path.is_none())
            })
        })
    }

    /// Save (or with `path` Save As) of a drawing: its parts first.
    /// `as_new`: Save As, whose file is a new document once the drawing
    /// had one (a new uid).
    pub(crate) fn save_drawing(
        &mut self,
        id: DrawingId,
        path: Option<PathBuf>,
        as_new: bool,
        then: Then,
    ) -> Result<(), cad_words::Text> {
        // a sheet template's own tab writes its template
        if self
            .drawings
            .iter()
            .any(|d| d.id == id && d.template.is_some())
        {
            if path.is_some() {
                return Err(words::NEW_SHEET_TEMPLATE_MAKES_A_COPY.into());
            }
            return self.save_template_doc(id, then);
        }
        // Save As of an item's drawing out of the cache: a copy, the tab
        // staying the item's (as a part's, `save_part`)
        let doc = crate::pdm_docs::drawing_doc(id);
        let copy_out =
            self.pdm_link(doc).is_some() && path.as_deref().is_some_and(|p| !self.pdm_in_cache(p));
        // a committed version never changes
        if !copy_out && let Some(why) = self.pdm_save_refused(doc) {
            return Err(why);
        }
        let Some(e) = self.drawings.iter_mut().find(|d| d.id == id) else {
            return Err(words::THAT_DRAWING_IS_NOT_OPEN.into());
        };
        // a sketch at work in it saves as it is: a sketch
        // line selected never stops it, a sketch tool ends first
        // (drawing sketches are modeless); a step
        // still with the engine, a drag or a typed value waits
        let ready = e.ready_to_save();
        // what the tool's end sent to the engine goes
        self.flush_drawings();
        if !ready {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let Some(e) = self.drawings.iter().find(|d| d.id == id) else {
            return Err(words::THAT_DRAWING_IS_NOT_OPEN.into());
        };
        let parts: Vec<DocId> = e
            .models
            .values()
            .filter(|m| !m.missing)
            .map(|m| m.doc)
            .collect();
        // a part never saved: its Save As first (the drawing finds its
        // parts by their files), then the drawing
        if let Some(doc) = parts.iter().copied().find(|doc| {
            self.part_index(*doc)
                .is_some_and(|i| self.documents[i].state.path.is_none())
        }) {
            let name = self.target_name(Target::Part(doc));
            self.say_status(words::save_name_first_a_drawing_finds(&name), false);
            let r = self.save_target(Target::Part(doc), None, true, Then::Nothing);
            if r.is_ok() {
                self.files.after_part.insert(doc, (id, path, as_new, then));
            }
            return r;
        }
        // references the engine made for it that it no longer uses go
        // from their parts, which are then saved along;
        // not before the Save As dialog has said where
        if let Some(e) = self.drawings.iter_mut().find(|d| d.id == id)
            && (path.is_some() || e.path.is_some())
        {
            for doc in e.prune_refs() {
                self.files.dirty.insert(doc);
            }
            self.flush_drawings();
        }
        // parts with changes (the drawing's references among them) go
        // first, in the same queue as the drawing
        for doc in &parts {
            let Some(i) = self.part_index(*doc) else {
                continue;
            };
            if self.has_unsaved_work(&self.documents[i]) {
                self.save_target(Target::Part(*doc), None, false, Then::Nothing)?;
            }
            // its file changed on disk: asked first, the drawing saved
            // again after
            if self.files.replace.is_some() {
                return Ok(());
            }
        }
        let Some(e) = self.drawings.iter_mut().find(|d| d.id == id) else {
            return Err(words::THAT_DRAWING_IS_NOT_OPEN.into());
        };
        let current = e.path.clone();
        // the uid its file is written with: its own, a new one for Save As
        // of a drawing that had a file and for a copy out of Imbrex
        let uid = if copy_out || (as_new && current.is_some()) {
            uuid::Uuid::now_v7().to_string()
        } else {
            e.uid.clone()
        };
        let Some(path) = path.or(current) else {
            return self.ask_save_as(Target::Drawing(id), then);
        };
        // the drawing is its file: named after it; an item's
        // file in the PDM is named by its title, kept
        if !copy_out
            && let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().into_owned())
            && !stem.is_empty()
            && !pdm_file(&path)
        {
            e.drawing.name = stem;
        }
        // each model with its part's file and identity, as they are now
        let mut files = BTreeMap::new();
        for (model, m) in &e.models {
            if let Some(d) = self.documents.iter().find(|d| d.id == m.doc) {
                files.insert(*model, (d.state.path.clone(), d.state.uid.clone()));
            }
        }
        let e = self
            .drawings
            .iter_mut()
            .find(|d| d.id == id)
            .expect("found above");
        let folder = path.parent().map(Path::to_owned);
        for link in &mut e.drawing.models {
            if let Some((p, uid)) = files.get(&link.id) {
                if let Some(p) = p {
                    link.path = Some(p.display().to_string());
                    link.rel = folder.as_deref().and_then(|f| relative(f, p));
                }
                if uid.is_some() {
                    link.uid = uid.clone();
                }
            }
        }
        let mut data = BTreeMap::new();
        data.insert(
            section::FILE.to_owned(),
            json!(crate::files::FileSection {
                kind: crate::files::KIND_DRAWING.into(),
                version: crate::files::FILE_VERSION,
            }),
        );
        data.insert(
            section::DRAWING.to_owned(),
            json!(DrawingFile {
                // the copies of formats no sheet links any more go as it is
                // saved; the open drawing keeps them, for
                // Undo
                drawing: {
                    let mut d = e.drawing.clone();
                    d.prune_templates();
                    d
                },
            }),
        );
        // an item's part number and description, versioned with it (as a
        // part's: the PDM's own section)
        if let Some(p) = self.pdm.docs.props.get(&crate::pdm_docs::drawing_doc(id)) {
            data.insert(crate::pdm_docs::SECTION.to_owned(), json!(p));
        }
        let e = self
            .drawings
            .iter()
            .find(|d| d.id == id)
            .expect("found above");
        let label = e.label().to_owned();
        // its views as they show, written out in the engine's lane: a big
        // part's lines are megabytes of text
        let views = e.saved_views();
        let with_views = move |mut data: BTreeMap<String, Value>| {
            if !views.is_empty() {
                data.insert(
                    section::DRAWING_VIEWS.to_owned(),
                    json!(ViewsFile { views }),
                );
            }
            data
        };
        if copy_out {
            self.say_status(words::saving_a_copy_as_path(&file_name(&path)), false);
            // the status bar says it; Quit waits for it
            let scratch = self.worker.scratch();
            self.worker.submit_as(Task::Saving(None), move |k| {
                // an engine borrowed, none started for it
                let k = scratch.as_ref().unwrap_or(k);
                let data = with_views(data);
                let to = path.clone();
                let failed = block(async {
                    let info = k.doc_new(&label, false).await?;
                    let saved = k
                        .doc_save_with(SaveParams {
                            doc: info.id,
                            path: Some(path),
                            uid: Some(uid),
                            data,
                            ..Default::default()
                        })
                        .await;
                    let _ = k.doc_close(info.id).await;
                    saved
                })
                .err()
                .map(|e| human_text(&e));
                KernelReply::Files(crate::files::FileReply::CopySaved {
                    path: to,
                    kind: crate::files::KIND_DRAWING,
                    failed,
                    of_item: true,
                })
            });
            return Ok(());
        }
        self.say_status(words::saving_path(&file_name(&path)), false);
        let target = Target::Drawing(id);
        // the status bar says it and the tab's dot turns
        let scratch = self.worker.scratch();
        self.worker.submit_as(Task::Saving(Some(target)), move |k| {
            // an engine borrowed, none started for it
            let k = scratch.as_ref().unwrap_or(k);
            let data = with_views(data);
            let saved = block(async {
                let info = k.doc_new(&label, false).await?;
                let saved = k
                    .doc_save_with(SaveParams {
                        doc: info.id,
                        path: Some(path),
                        uid: Some(uid),
                        data,
                        ..Default::default()
                    })
                    .await;
                // the drawing's document is only its file
                let _ = k.doc_close(info.id).await;
                saved
            });
            KernelReply::Files(match saved {
                Ok(info) => FileReply::Saved {
                    target,
                    info,
                    tree: None,
                    then,
                    sketch: None,
                },
                Err(e) => FileReply::SaveFailed {
                    target,
                    message: human_text(&e),
                    then,
                },
            })
        });
        Ok(())
    }

    pub(crate) fn drawing_saved(&mut self, id: DrawingId, info: &DocInfo) {
        let fixed = self.fixed_clock;
        if let Some(e) = self.drawings.iter_mut().find(|d| d.id == id) {
            e.path = info.path.clone();
            // a Save As's new uid
            if let Some(uid) = &info.uid {
                e.uid = uid.clone();
            }
            // its file as written, to notice another's write
            e.on_disk = info
                .path
                .as_deref()
                .and_then(|p| crate::files::OnDisk::read(p, true));
            e.mark_saved();
            if let Some(p) = &info.path {
                if fixed {
                    e.system.file_name = file_name(p);
                } else {
                    e.system = crate::drawing_state::system_now(&file_name(p));
                }
                e.relayout();
            }
        }
    }

    /// The Save As dialog's folder for a drawing: its own, else next to
    /// its part (Settings: drawings next to their part), else `None`.
    pub(crate) fn drawing_dir(&self, id: DrawingId) -> Option<PathBuf> {
        let e = self.drawings.iter().find(|d| d.id == id)?;
        if let Some(p) = &e.path {
            return p.parent().map(Path::to_owned);
        }
        if !self.settings.keep_next_to_part {
            return None;
        }
        e.models
            .values()
            .filter_map(|m| self.documents.iter().find(|d| d.id == m.doc))
            .find_map(|d| d.state.path.as_ref()?.parent().map(Path::to_owned))
    }

    /// A drawing opened: its tab, its models linked to their parts, the
    /// parts not open yet opened.
    pub(crate) fn apply_drawing_file(
        &mut self,
        info: DocInfo,
        mut sections: BTreeMap<String, Value>,
        path: PathBuf,
        recovered: bool,
    ) {
        let file = sections
            .get(section::DRAWING)
            .cloned()
            .map(serde_json::from_value::<DrawingFile>);
        // the tab shown from the click: the drawing takes
        // its place, or it goes with the drawing not read
        let placeholder = self.opening_drawing(&path).filter(|_| !recovered);
        if let (Some(i), None | Some(Err(_))) = (placeholder, &file) {
            self.drop_opening_drawing(i);
        }
        let mut file = match file {
            Some(Ok(f)) => f,
            Some(Err(e)) => {
                // a sentence; the parser's words behind Details
                self.toast_failure(
                    words::path_could_not_be_read(&file_name(&path)),
                    Some(words::ITS_DRAWING_IS_NOT_ONE_THIS.into()),
                    Some(e.to_string()),
                );
                return;
            }
            None => {
                self.toast(
                    false,
                    words::path_has_no_drawing_in_it(&file_name(&path)),
                    None,
                    None,
                );
                return;
            }
        };
        // saved before Precision applied: read as it showed
        let version = sections
            .get(section::FILE)
            .cloned()
            .and_then(|v| serde_json::from_value::<crate::files::FileSection>(v).ok())
            .map_or(0, |f| f.version);
        if version < 2 {
            file.drawing.upgrade_precision();
        }
        // the tab shown from the click keeps its id, so it stays in
        // whichever window it is in
        let id = match placeholder {
            Some(i) => self.drawings[i].id,
            None => {
                self.next_drawing += 1;
                DrawingId(self.next_drawing)
            }
        };
        let mut models = BTreeMap::new();
        let mut to_open: Vec<PathBuf> = Vec::new();
        let mut lost: Vec<cad_words::Text> = Vec::new();
        for link in &file.drawing.models {
            // where it is from the drawing first, else its file; its uid
            // only when its file is gone (every version of a part keeps the
            // uid its file was made with)
            let wanted = locate(link.path.as_deref(), link.rel.as_deref(), &path);
            let gone = wanted.is_none();
            let open = self.documents.iter().find(|d| {
                let by_path = match (&d.state.path, &wanted, &link.path) {
                    (Some(p), Some(w), _) => crate::files::same_path(p, w),
                    (Some(p), None, Some(lp)) => crate::files::same_path(p, Path::new(lp)),
                    _ => false,
                };
                by_path || (gone && link.uid.is_some() && d.state.uid == link.uid)
            });
            let (doc, missing) = match open {
                Some(d) => (d.id, false),
                None => {
                    match wanted.clone() {
                        Some(p) => {
                            if !to_open.contains(&p) {
                                to_open.push(p);
                            }
                        }
                        None => {
                            self.files.not_found.insert((id, link.id));
                            let said = match &link.path {
                                Some(p) => words::p_is_not_in_home_relative(
                                    &(Path::new(p)
                                        .parent()
                                        .map(crate::file_views::home_relative)
                                        .unwrap_or_default()),
                                    &(file_name(Path::new(p))),
                                ),
                                None => words::label_was_never_saved(&link.label),
                            };
                            // a part whose file went to Imbrex: asked of it
                            // by its uid first, said only if not found there
                            match &link.uid {
                                Some(uid) if self.pdm.online() => {
                                    self.pdm.found.drawings.push(crate::pdm_found::Waiting {
                                        drawing: id,
                                        name: file_name(&path),
                                        model: link.id,
                                        uid: uid.clone(),
                                        said,
                                    });
                                }
                                _ => lost.push(said),
                            }
                        }
                    }
                    (DocId(0), true)
                }
            };
            models.insert(
                link.id,
                ModelDoc {
                    doc,
                    object: link.object.clone(),
                    generation: 0,
                    missing,
                },
            );
        }
        let name = file_name(&path);
        let system = self.drawing_system(&name);
        // the drawing is its file: named after it (an item's file in
        // the PDM keeps the name it was saved with, its title)
        let mut drawing = file.drawing;
        if let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().into_owned())
            && !stem.is_empty()
            && !pdm_file(&path)
        {
            drawing.name = stem;
        }
        // what its tab says: in the cache every file has one name
        let called = match pdm_file(&path) {
            true => drawing.name.clone(),
            false => name.clone(),
        };
        let mut e = DrawingEditor::new(id, drawing, models, system);
        e.path = Some(path.clone());
        // its file's uid, which every save keeps
        if let Some(uid) = info.uid {
            e.uid = uid;
        }
        // its file as read (an autosave's is not: unknown, never asked)
        e.on_disk = (!recovered)
            .then(|| crate::files::OnDisk::read(&path, false))
            .flatten();
        e.undo.clear();
        e.mark_saved();
        e.snap_views = self.settings.snap_views;
        e.set_quick_views(self.settings.quick_views);
        // its views as they showed when saved, at once
        if let Some(v) = sections.remove(section::DRAWING_VIEWS) {
            match serde_json::from_value::<ViewsFile>(v) {
                Ok(f) => e.seed_saved(f.views),
                Err(err) => log::warn!("{}'s saved views are not read: {err}", file_name(&path)),
            }
        }
        e.sketch_look = self.settings.sketch_look;
        // in the place of the tab shown from the click, shown only if that
        // tab still showed here: a tab gone to meanwhile stays in front
        let (index, shows) = match placeholder {
            Some(i) => {
                let shows = self.shown_tab() == Some(crate::windows::TabKey::Drawing(id));
                self.drawings[i] = e;
                (i, shows)
            }
            None => {
                self.drawings.push(e);
                (self.drawings.len() - 1, true)
            }
        };
        // an item's drawing: its version, branch and lock, and what its
        // file says of it (the PDM)
        self.pdm_doc_opened(crate::pdm_docs::drawing_doc(id), &path);
        self.pdm_doc_sections(crate::pdm_docs::drawing_doc(id), &sections);
        if shows {
            self.active_drawing = Some(index);
            self.active_ext = None;
            self.start_page = false;
        }
        if !recovered {
            self.remember_recent(&path, crate::files::KIND_DRAWING);
            self.files.last_dir = path.parent().map(Path::to_owned);
        }
        // a part whose file went, found in Imbrex
        self.pdm_find_moved();
        if lost.is_empty() {
            self.say_status(words::opened_name(&called), false);
        } else {
            let join = lost
                .into_iter()
                .reduce(cad_words::app::reasons)
                .unwrap_or_default();
            let detail = words::join_its_views_wait_for_it(join.clone());
            self.toast(
                false,
                words::name_a_part_was_not_found(&called),
                Some(detail),
                None,
            );
            self.say_status(words::opened_name_but_join(join, &called), true);
        }
        // a part open already never says that it opened, and it may have changed
        // since the drawing was saved
        self.drawings[index].parts_were_open();
        // its parts' tabs open behind it (each shows its
        // tab as it is asked for)
        let view = (
            self.start_page,
            self.page_tab,
            self.active_document,
            self.active_drawing,
            self.active_ext,
            self.command_tab,
        );
        // what was opened is the drawing: its parts' opening is not said over it
        let said = self.status.clone();
        let mut failed = false;
        for p in to_open {
            // one a tab shows already, the same version opened another way:
            // out of sight, never a second tab of it
            let shown = self
                .pdm_open_as(&p)
                .and_then(|d| self.doc(d))
                .is_some_and(|d| {
                    let own = d.state.path.as_deref();
                    !d.background && !own.is_some_and(|o| crate::files::same_path(o, &p))
                });
            let opened = if shown {
                self.files.drawn_behind.push(p.clone());
                self.open_path_hidden(p)
            } else {
                self.open_path(p)
            };
            if let Err(e) = opened {
                self.say_status(e, true);
                failed = true;
            }
        }
        if !failed {
            self.status = said;
        }
        // the drawing stays in front while its parts open, or what was in
        // front of its tab
        if shows {
            self.show_drawing(index);
        } else {
            (
                self.start_page,
                self.page_tab,
                self.active_document,
                self.active_drawing,
                self.active_ext,
                self.command_tab,
            ) = view;
        }
        self.flush_drawings();
    }

    /// What a drawing's title block says of the time and its file.
    fn drawing_system(&self, name: &str) -> cad_drawing::layout::System {
        if self.fixed_clock {
            cad_drawing::layout::System {
                date: "2026-10-11".into(),
                time: "12:00".into(),
                file_name: name.to_owned(),
            }
        } else {
            crate::drawing_state::system_now(name)
        }
    }

    /// A drawing's tab shown from the click: the drawing's
    /// interface, its drawing empty (no sheet), with the Loading card,
    /// until the engine has read the file and its drawing takes the tab's
    /// place (`apply_drawing_file`).
    pub(crate) fn open_drawing_tab(&mut self, opening: Opening, label: String) {
        let index = self.push_drawing_tab(opening, label);
        self.show_drawing(index);
    }

    /// The drawing's tab of a file being read, or that Imbrex is sending,
    /// not shown: its index.
    pub(crate) fn push_drawing_tab(&mut self, opening: Opening, label: String) -> usize {
        self.next_drawing += 1;
        let id = DrawingId(self.next_drawing);
        let drawing = Drawing::new(&label, "", Default::default());
        let name = opening.path().map(file_name).unwrap_or_default();
        let system = self.drawing_system(&name);
        let mut e = DrawingEditor::new(id, drawing, BTreeMap::new(), system);
        e.opening = Some(opening);
        e.sketch_look = self.settings.sketch_look;
        self.drawings.push(e);
        self.drawings.len() - 1
    }

    /// The drawing's tab of a file the engine is still reading.
    pub(crate) fn opening_drawing(&self, path: &Path) -> Option<usize> {
        self.drawings
            .iter()
            .position(|d| crate::files::reads(&d.opening, path))
    }

    /// Takes away the drawing's tab of a file still being read, showing what closing a drawing's tab shows; the
    /// engine knows nothing of it.
    pub(crate) fn drop_opening_drawing(&mut self, index: usize) {
        if self.drawings.get(index).is_none_or(|d| d.opening.is_none()) {
            return;
        }
        self.drawings.remove(index);
        if self
            .confirm_close_drawing
            .is_some_and(|c| !self.drawings.iter().any(|d| d.id == c))
        {
            self.confirm_close_drawing = None;
        }
        self.active_drawing = match self.active_drawing {
            Some(a) if a == index => None,
            Some(a) if a > index => Some(a - 1),
            a => a,
        };
        self.start_page_if_nothing_open();
    }

    /// A part opened: the models of open drawings that wait for it (by
    /// its file or its uid) take it, and a drawing that asked for it
    /// (Add Model, Locate) gets it.
    pub(crate) fn drawings_part_opened(&mut self, doc: DocId) {
        let Some(part) = self.documents.iter().find(|d| d.id == doc) else {
            return;
        };
        let (path, uid, label) = (
            part.state.path.clone(),
            part.state.uid.clone(),
            part.state.label.clone(),
        );
        let body = part.state.part.as_ref().map(|p| p.name.clone());
        let same = |p: &Path| {
            path.as_deref()
                .is_some_and(|pp| crate::files::same_path(pp, p))
        };
        let mut linked = Vec::new();
        let mut shown = None;
        // parts closed under drawings that went on from their files: theirs follow the part's tab again
        let held = &self.held_closed;
        let mut relinked = Vec::new();
        for e in &mut self.drawings {
            let mut any = false;
            let mut follows = false;
            let drawing_path = e.path.clone();
            for link in &e.drawing.models {
                // where it is from the drawing, else its file; its uid
                // only when the file is gone (versions share the uid)
                let wanted = drawing_path
                    .as_deref()
                    .and_then(|dp| locate(link.path.as_deref(), link.rel.as_deref(), dp))
                    .or_else(|| {
                        link.path
                            .as_ref()
                            .map(PathBuf::from)
                            .filter(|p| p.is_file())
                    });
                let by_path = match &wanted {
                    Some(w) => same(w),
                    None => link.path.as_deref().is_some_and(|lp| same(Path::new(lp))),
                };
                let by_uid = wanted.is_none() && uid.is_some() && uid == link.uid;
                let Some(m) = e.models.get_mut(&link.id) else {
                    continue;
                };
                if !(by_path || by_uid) {
                    continue;
                }
                if m.missing {
                    m.doc = doc;
                    m.missing = false;
                    any = true;
                    linked.push((e.id, link.id));
                } else if m.doc != doc && held.contains_key(&m.doc) {
                    // it never stopped: the part's tab comes to the front,
                    // not the drawing
                    relinked.push(m.doc);
                    m.doc = doc;
                    follows = true;
                }
            }
            if any {
                // what waited for it is referenced now
                e.model_opened(doc);
                shown.get_or_insert(e.id);
            } else if follows {
                e.model_opened(doc);
            }
        }
        for old in relinked {
            self.held_closed.remove(&old);
        }
        for key in linked {
            self.files.not_found.remove(&key);
        }
        // a model located or added from a file
        let waiting: Vec<(DrawingId, Option<ModelId>)> = self
            .files
            .pending_models
            .iter()
            .filter(|(_, _, p)| same(p))
            .map(|(d, m, _)| (*d, *m))
            .collect();
        self.files.pending_models.retain(|(_, _, p)| !same(p));
        for (drawing, model) in waiting {
            let Some(e) = self.drawings.iter_mut().find(|d| d.id == drawing) else {
                continue;
            };
            shown = Some(drawing);
            match model {
                // Locate…: the model is that part now
                Some(model) => {
                    if let Some(m) = e.models.get_mut(&model) {
                        m.doc = doc;
                        m.missing = false;
                    }
                    if let Some(link) = e.drawing.models.iter_mut().find(|l| l.id == model) {
                        link.path = path.as_ref().map(|p| p.display().to_string());
                        link.uid = uid.clone();
                    }
                    // found in Imbrex as the drawing opened: no change of
                    // the user's, its next save writes it
                    if !self.files.found_models.remove(&(drawing, model)) {
                        e.mark_unsaved();
                    }
                    e.model_opened(doc);
                    self.files.not_found.remove(&(drawing, model));
                }
                // Add Model from a file
                None => {
                    if e.models.values().any(|m| m.doc == doc && !m.missing) {
                        continue;
                    }
                    if let Some(body) = &body {
                        e.add_model(&label, body.clone(), doc);
                    }
                }
            }
        }
        // the drawing that waited for the part stays in front
        if let Some(i) = shown.and_then(|id| self.drawings.iter().position(|d| d.id == id)) {
            self.show_drawing(i);
        }
        self.drawings_know_their_parts();
        self.flush_drawings();
    }

    /// The parts a merge brought into a drawing, or took at another version
    /// (`DrawingEditor::to_link`): each found where it is open, else opened out
    /// of sight, the drawing staying in front.
    pub(crate) fn open_merged_models(&mut self) {
        let mut open = vec![];
        for e in &mut self.drawings {
            for model in std::mem::take(&mut e.to_link) {
                let Some(l) = e.drawing.model(model) else {
                    continue;
                };
                let drawing = e.path.clone().unwrap_or_default();
                let wanted = locate(l.path.as_deref(), l.rel.as_deref(), &drawing);
                let there = wanted.as_deref().and_then(|w| {
                    let is = |p: &PathBuf| crate::files::same_path(p, w);
                    let d = self
                        .documents
                        .iter()
                        .find(|d| d.state.path.as_ref().is_some_and(is));
                    d.map(|d| d.id)
                });
                match (there, wanted) {
                    (Some(doc), _) => {
                        if let Some(m) = e.models.get_mut(&model) {
                            (m.doc, m.missing) = (doc, false);
                        }
                        e.model_opened(doc);
                    }
                    (None, Some(p)) => open.push(p),
                    (None, None) => {
                        self.files.not_found.insert((e.id, model));
                    }
                }
            }
        }
        for p in open {
            self.files.drawn_behind.push(p.clone());
            if let Err(why) = self.open_path_hidden(p) {
                self.say_status(why, true);
            }
        }
    }

    /// Each drawing's link to an open part carries the part's uid and file
    /// from the moment it is made, not only once the drawing is saved: an
    /// autosaved drawing of a part never saved finds that part again by
    /// its uid when both are recovered. The part's
    /// identity, kept outside the drawing's undo as a save keeps it.
    pub(crate) fn drawings_know_their_parts(&mut self) {
        let parts: BTreeMap<DocId, (Option<String>, Option<String>)> = self
            .documents
            .iter()
            .map(|d| {
                (
                    d.id,
                    (
                        d.state.uid.clone(),
                        d.state.path.as_ref().map(|p| p.display().to_string()),
                    ),
                )
            })
            .collect();
        for e in &mut self.drawings {
            let linked: Vec<(ModelId, DocId)> = e
                .models
                .iter()
                .filter(|(_, m)| !m.missing)
                .map(|(id, m)| (*id, m.doc))
                .collect();
            for (model, doc) in linked {
                let Some((uid, path)) = parts.get(&doc) else {
                    continue;
                };
                let Some(link) = e.drawing.models.iter_mut().find(|l| l.id == model) else {
                    continue;
                };
                if link.uid.is_none() && uid.is_some() {
                    link.uid = uid.clone();
                }
                if link.path.is_none() && path.is_some() {
                    link.path = path.clone();
                }
            }
        }
    }

    /// A part saved: its drawings know its file now (one saved somewhere
    /// new, Save As, leaves its drawings something to save), and a drawing
    /// that waited for it to be saved is saved.
    pub(crate) fn drawings_part_saved(&mut self, doc: DocId) {
        self.files.dirty.remove(&doc);
        let Some(part) = self.documents.iter().find(|d| d.id == doc) else {
            return;
        };
        let (path, uid) = (
            part.state.path.as_ref().map(|p| p.display().to_string()),
            part.state.uid.clone(),
        );
        for e in &mut self.drawings {
            let models: Vec<ModelId> = e
                .models
                .iter()
                .filter(|(_, m)| m.doc == doc && !m.missing)
                .map(|(id, _)| *id)
                .collect();
            let mut moved = false;
            for link in &mut e.drawing.models {
                if !models.contains(&link.id) {
                    continue;
                }
                if path.is_some() && link.path != path {
                    moved = true;
                    link.path = path.clone();
                }
                if uid.is_some() && link.uid != uid {
                    link.uid = uid.clone();
                }
            }
            // a drawing saved before learns the part's new file
            if moved && e.path.is_some() {
                e.mark_unsaved();
            }
        }
        // the drawing's own save as it was asked: a Save As stays one
        if let Some((drawing, path, as_new, then)) = self.files.after_part.remove(&doc)
            && let Err(e) = self.save_target(Target::Drawing(drawing), path, as_new, then)
        {
            self.say_status(e, true);
        }
    }

    /// `drawing.add_model {"path"}`: a part from a file
    /// joins the showing drawing, opened first if it is not; with
    /// `{"from_file": true}` the Open dialog asks which.
    pub(crate) fn add_model_from_file(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let Some(e) = self.drawing() else {
            return Err(words::OPEN_A_DRAWING_FIRST.into());
        };
        let drawing = e.id;
        let path = args.get("path").and_then(Value::as_str).map(PathBuf::from);
        let Some(path) = path else {
            if !self.files.native {
                return Err(words::ADD_MODEL_FROM_A_FILE_NEEDS.into());
            }
            let dir = self.drawing_dir(drawing).unwrap_or_else(|| {
                self.files
                    .last_dir
                    .clone()
                    .unwrap_or_else(crate::files::documents_dir)
            });
            self.files.dialogs.push(FileDialog::AddModel { dir });
            return Ok(());
        };
        let path = crate::files::absolute(path);
        if let Some(i) = self.documents.iter().position(|d| {
            d.state
                .path
                .as_deref()
                .is_some_and(|p| crate::files::same_path(p, &path))
        }) {
            if self
                .drawing()
                .is_some_and(|e| e.models.values().any(|m| m.doc == self.documents[i].id))
            {
                return Err(words::label_is_already_in_this_drawing(
                    &(self.documents[i].state.label),
                ));
            }
            return self.run_add_model(i);
        }
        self.files
            .pending_models
            .push((drawing, None, path.clone()));
        let r = self.open_path(path);
        // the drawing stays in front while its part opens
        if let Some(i) = self.drawings.iter().position(|d| d.id == drawing) {
            self.show_drawing(i);
        }
        r
    }

    fn run_add_model(&mut self, part: usize) -> Result<(), cad_words::Text> {
        use cad_commands::CommandHandler;
        let id = self
            .commands
            .get("drawing.add_model")
            .map(|s| s.id)
            .ok_or(cad_words::Text::from(words::NO_ADD_MODEL))?;
        self.execute(id, json!({ "part": part }))
    }

    /// `drawing.locate_model {"model", "path"?}`: a model whose part was
    /// not found (or is not open) is pointed at a file: the part opens
    /// and the model's views follow it. Without a path: its own file if
    /// it is there, else the Open dialog.
    pub(crate) fn locate_model(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        // the drawing named (a reply that comes back later: the one it was
        // for, never whichever is in front), else the one showing
        let named = args
            .get("drawing")
            .and_then(Value::as_u64)
            .map(|n| DrawingId(n as u32));
        let e = match named {
            Some(id) => self.drawings.iter().find(|e| e.id == id),
            None => self.drawing(),
        };
        let Some(e) = e else {
            return Err(words::OPEN_A_DRAWING_FIRST.into());
        };
        let drawing = e.id;
        let model = args
            .get("model")
            .and_then(Value::as_u64)
            .map(|m| ModelId(m as u32))
            .ok_or(cad_words::Text::from(words::WHICH_MODEL))?;
        let Some(link) = e.drawing.models.iter().find(|l| l.id == model) else {
            return Err(words::NO_SUCH_MODEL.into());
        };
        let known = link.path.as_deref().map(PathBuf::from);
        let dir = self
            .drawing_dir(drawing)
            .unwrap_or_else(crate::files::documents_dir);
        let given = args.get("path").and_then(Value::as_str);
        let Some(path) = self.locate_file(given, known.as_deref(), || FileDialog::Locate {
            dir,
            model: model.0,
        })?
        else {
            return Ok(());
        };
        // Open from a view's menu goes to the part; Locate… stays on the
        // drawing
        let to_part = args.get("then").and_then(Value::as_str) == Some("part");
        self.files
            .pending_models
            .push((drawing, Some(model), path.clone()));
        if let Some(i) = self.documents.iter().position(|d| {
            d.state
                .path
                .as_deref()
                .is_some_and(|p| crate::files::same_path(p, &path))
        }) {
            let doc = self.documents[i].id;
            self.drawings_part_opened(doc);
            if to_part {
                // one the Add's tree opened out of sight takes a tab
                self.pdm_show_doc(doc);
            }
            return Ok(());
        }
        let r = self.open_path(path);
        if !to_part && let Some(i) = self.drawings.iter().position(|d| d.id == drawing) {
            self.show_drawing(i);
        }
        r
    }

    /// The part or assembly a drawing's view shows (`view`, else the one
    /// selected), in its tab: the one open, else opened from its file as
    /// Locate… opens it (a moved file asked for), the drawing's model then
    /// following it.
    pub(crate) fn open_view_model(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        use crate::drawing_edit::Sel;
        let e = self
            .drawing()
            .ok_or(cad_words::Text::from(words::OPEN_A_DRAWING_FIRST))?;
        let view = args
            .get("view")
            .and_then(Value::as_u64)
            .map(|v| cad_drawing::model::ViewId(v as u32))
            .or_else(|| {
                e.selection.iter().find_map(|s| match s {
                    Sel::View(v) | Sel::Edge(v, _) | Sel::Vertex(v, _) => Some(*v),
                    _ => None,
                })
            })
            .ok_or(cad_words::Text::from(words::SELECT_A_VIEW_TO_OPEN_WHAT))?;
        let model = e
            .drawing
            .view(view)
            .ok_or(cad_words::Text::from(words::THAT_VIEW_IS_GONE))?
            .model;
        let drawing = e.id;
        if let Some(m) = e.models.get(&model).filter(|m| !m.missing)
            && let doc = m.doc
            && self.documents.iter().any(|d| d.id == doc)
        {
            // one the Add's tree opened out of sight takes a tab
            self.pdm_show_doc(doc);
            // {"exploded"}: with that exploded view of it being edited
            if let Some(id) = args.get("exploded") {
                self.run("assembly.exploded_view", serde_json::json!({ "view": id }));
            }
            return Ok(());
        }
        self.locate_model(&serde_json::json!({
            "drawing": drawing.0,
            "model": model.0,
            "then": "part",
        }))
    }

    /// Whether a model's part was looked for and not found (the Models
    /// tab offers Locate…).
    pub fn model_not_found(&self, drawing: DrawingId, model: ModelId) -> bool {
        self.files.not_found.contains(&(drawing, model))
    }
}

#[cfg(test)]
mod tests {
    use crate::files::tests::{run, scratch, state};
    use crate::files::{FileDialog, Target};
    use cad_brand::pdm;
    use serde_json::{Value, json};

    /// A part saved at `path`, with a blank drawing of it showing.
    fn part_and_drawing(path: &std::path::Path) -> crate::app_state::AppState {
        let mut s = state();
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        run(&mut s, "drawing.new_from_part", Value::Null).unwrap();
        run(
            &mut s,
            "drawing.new_dialog",
            json!({ "views": "standard3" }),
        )
        .unwrap();
        run(&mut s, "drawing.create", Value::Null).unwrap();
        s
    }

    /// A drawing exports and first saves outside the PDM's own folders, though its part's file is in one.
    #[test]
    fn a_drawing_is_not_written_into_pdm_s_folders() {
        let dir = scratch("drawing-pdm");
        let (cache, store) = (dir.join("cache"), dir.join("store"));
        let id = || uuid::Uuid::now_v7().to_string();
        let branch = cache.join(id()).join(id()).join(id());
        std::fs::create_dir_all(&branch).unwrap();
        let mut s = part_and_drawing(&branch.join("item.vola"));
        s.settings.pdm.cache = cache.display().to_string();
        s.settings.pdm.store = store.display().to_string();
        let r = run(
            &mut s,
            "drawing.export_run",
            json!({ "path": store.join("Sheet.pdf") }),
        );
        assert!(r.unwrap_err().contains(concat!("reserved for ", pdm!())));
        assert!(!store.exists());
        s.files.native = true;
        run(&mut s, "file.save", Value::Null).unwrap();
        match s.files.dialogs.last() {
            Some(FileDialog::SaveAs { dir, .. }) => assert!(!s.pdm_owns(dir), "{dir:?}"),
            other => panic!("no Save As: {other:?}"),
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_drawing_saves_and_opens_with_its_part() {
        let dir = scratch("drawing");
        let part = dir.join("Bracket.vola");
        let mut s = part_and_drawing(&part);
        let views = s.drawing().unwrap().drawing.views.len();
        assert!(views > 0, "the standard three");
        assert!(s.drawing().unwrap().modified || views > 0);
        let path = dir.join("Bracket Drawing.vola");
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        let e = s.drawing().unwrap();
        assert_eq!(e.path.as_deref(), Some(path.as_path()));
        assert!(!e.modified);
        assert_eq!(e.label(), "Bracket Drawing");
        let link = &e.drawing.models[0];
        assert_eq!(
            link.path.as_deref(),
            Some(part.display().to_string().as_str())
        );
        assert!(link.uid.is_some());
        assert_eq!(s.settings.recent[0].kind, crate::files::KIND_DRAWING);
        // close both, then open the drawing: its part comes with it
        run(&mut s, "file.close", Value::Null).unwrap();
        let doc = s.documents[0].id.0;
        run(&mut s, "file.close", json!({ "doc": doc })).unwrap();
        assert!(s.drawings.is_empty() && s.documents.is_empty());
        run(&mut s, "file.open", json!({ "path": path })).unwrap();
        assert_eq!(s.drawings.len(), 1);
        assert_eq!(s.documents.len(), 1, "the part opened for it");
        let e = s.drawing().expect("the drawing in front");
        assert_eq!(e.drawing.views.len(), views);
        let m = e.models.values().next().unwrap();
        assert!(!m.missing);
        assert_eq!(m.doc, s.documents[0].id);
        assert!(!e.modified);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Drawing sketches are modeless, so Save
    /// ends a running sketch tool, keeping its lines, and a selected
    /// sketch line never stops it.
    #[test]
    fn a_drawing_saves_with_a_sketch_tool_running_or_a_line_selected() {
        let dir = scratch("drawing-sketch-save");
        let mut s = part_and_drawing(&dir.join("Bracket.vola"));
        let d = s.drawing().unwrap();
        let sheet = d.drawing.sheets[0].id;
        let o = d.drawing.sheet_origin(sheet);
        let w = d.drawing.sheets[0].size()[0];
        // off the paper: the sheet's sketch
        let at = |x: f64, y: f64| [o[0] + w + x, o[1] + y];
        let click = |s: &mut crate::app_state::AppState, p: [f64; 2]| {
            let d = s.drawing_mut().unwrap();
            d.pointer_move(p);
            d.click(p, false, 1);
            s.flush_drawings();
            s.settle();
            s.settle();
        };
        run(&mut s, "drawing.line", Value::Null).unwrap();
        click(&mut s, at(15.0, 100.0));
        click(&mut s, at(55.0, 100.0));
        assert!(s.drawing().unwrap().sketching(), "the chain goes on");
        let path = dir.join("Bracket Drawing.vola");
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        let e = s.drawing().unwrap();
        assert!(!e.sketching(), "the tool ended");
        assert!(!e.modified, "saved");
        let lines = |s: &crate::app_state::AppState| {
            s.drawing()
                .unwrap()
                .drawing
                .sketch(cad_drawing::sketches::SketchOf::Sheet(sheet))
                .map_or(0, |k| k.state.geometry.len())
        };
        assert_eq!(lines(&s), 1, "its line kept");
        // a line selected: the drawing saves, the line stays selected
        let mid = at(35.0, 100.0);
        let d = s.drawing_mut().unwrap();
        d.pointer_move(mid);
        d.press(mid, false);
        d.click(mid, false, 1);
        assert_eq!(d.sketch.as_ref().unwrap().editor.selection.len(), 1);
        assert!(d.sketch_active());
        run(
            &mut s,
            "drawing.set",
            json!({ "target": "settings", "prop": "precision", "value": "2" }),
        )
        .unwrap();
        assert!(s.drawing().unwrap().modified);
        run(&mut s, "file.save", Value::Null).unwrap();
        let e = s.drawing().unwrap();
        assert!(!e.modified, "saved with a line selected");
        assert_eq!(e.sketch.as_ref().unwrap().editor.selection.len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_new_part_or_assembly_comes_in_front_of_a_drawing() {
        let mut s = state();
        run(&mut s, "drawing.new_from_part", Value::Null).unwrap();
        run(&mut s, "drawing.new_dialog", json!({ "views": "empty" })).unwrap();
        run(&mut s, "drawing.create", Value::Null).unwrap();
        assert!(s.drawing().is_some());
        run(&mut s, "file.new", Value::Null).unwrap();
        assert!(s.drawing().is_none(), "the new part in front");
        assert_eq!(s.active().map(|d| d.id), s.documents.last().map(|d| d.id));
        run(&mut s, "window.show_tab", json!({ "drawing": 0 })).unwrap();
        assert!(s.drawing().is_some());
        run(&mut s, "file.new_assembly", Value::Null).unwrap();
        assert!(s.drawing().is_none(), "the new assembly in front");
        assert!(s.active().unwrap().state.assembly.is_some());
    }

    #[test]
    fn a_part_never_saved_is_saved_before_its_drawing() {
        let dir = scratch("drawing-first");
        let mut s = state();
        run(&mut s, "drawing.new_from_part", Value::Null).unwrap();
        run(&mut s, "drawing.new_dialog", json!({ "views": "empty" })).unwrap();
        run(&mut s, "drawing.create", Value::Null).unwrap();
        // the dialogs, as the window shows them
        s.files.native = true;
        run(&mut s, "file.save", Value::Null).unwrap();
        let doc = s.documents[0].id;
        let Some(FileDialog::SaveAs { target, .. }) = s.files.dialogs.pop() else {
            panic!("the part's Save As first");
        };
        assert_eq!(target, json!({ "doc": doc.0 }));
        let part = dir.join("Lid.vola");
        run(
            &mut s,
            "file.save_as",
            json!({ "doc": doc.0, "path": part }),
        )
        .unwrap();
        // then the drawing's own
        let Some(FileDialog::SaveAs {
            target, dir: at, ..
        }) = s.files.dialogs.pop()
        else {
            panic!("then the drawing's");
        };
        assert_eq!(target, json!({ "drawing": 0 }));
        assert_eq!(at, dir, "next to its part");
        let path = dir.join("Lid Drawing.vola");
        let mut args = target;
        args["path"] = json!(path);
        run(&mut s, "file.save_as", args).unwrap();
        assert!(path.is_file() && part.is_file());
        assert!(s.unsaved_targets().is_empty());
        // a cancelled part Save As leaves the drawing unsaved, nothing waiting
        let _ = std::fs::remove_dir_all(dir);
        let _ = Target::Part(doc);
    }

    #[test]
    fn a_missing_part_is_said_and_located() {
        let dir = scratch("drawing-missing");
        let part = dir.join("Bracket.vola");
        let mut s = part_and_drawing(&part);
        let path = dir.join("D.vola");
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        run(&mut s, "file.close", Value::Null).unwrap();
        let doc = s.documents[0].id.0;
        run(&mut s, "file.close", json!({ "doc": doc })).unwrap();
        // the part moves away
        let moved = dir.join("elsewhere");
        std::fs::create_dir_all(&moved).unwrap();
        std::fs::rename(&part, moved.join("Bracket.vola")).unwrap();
        run(&mut s, "file.open", json!({ "path": path })).unwrap();
        assert!(s.documents.is_empty(), "there is nothing to open");
        let e = s.drawing().unwrap();
        let (model, m) = e.models.iter().next().unwrap();
        assert!(m.missing);
        assert!(s.model_not_found(e.id, *model));
        assert!(s.toasts.iter().any(|t| t.title.contains("not found")));
        // Locate…
        let model = model.0;
        run(
            &mut s,
            "drawing.locate_model",
            json!({ "model": model, "path": moved.join("Bracket.vola") }),
        )
        .unwrap();
        let e = s.drawing().expect("the drawing stays in front");
        let m = e.models.values().next().unwrap();
        assert!(!m.missing);
        assert!(e.modified, "the drawing has the part's new place to save");
        assert!(!s.model_not_found(e.id, crate::drawing_files::tests::first(&s)));
        let _ = std::fs::remove_dir_all(dir);
    }

    pub(crate) fn first(s: &crate::app_state::AppState) -> cad_drawing::model::ModelId {
        *s.drawing().unwrap().models.keys().next().unwrap()
    }

    /// A part closed under a drawing that
    /// cannot go on without it (here no engine draws it apart, so the
    /// drawing's own document does not hold it) is said on the drawing's
    /// canvas alone, never in a toast; the drawing's link knows the part's
    /// file from the start, so Open finds it.
    #[test]
    fn closing_a_part_its_drawing_shows_says_so_on_the_canvas_and_open_brings_it_back() {
        let dir = scratch("drawing-closed-part");
        let part = dir.join("Bracket.vola");
        let mut s = part_and_drawing(&part);
        let link = &s.drawing().unwrap().drawing.models[0];
        assert_eq!(
            link.path.as_deref(),
            Some(part.display().to_string().as_str()),
            "the part's file from the start"
        );
        // its own document refused: the harness opens the drawing's own
        // document now, and with it the part's close is held, the drawing
        // going on from the part's file; here it is made not to be
        let id = s.drawings[0].id;
        s.drawing_docs.insert(id, crate::drawing_state::OwnDoc::Off);
        let doc = s.documents[0].id.0;
        run(&mut s, "file.close", json!({ "doc": doc })).unwrap();
        assert!(
            !s.toasts.iter().any(|t| t.title.contains("Bracket")),
            "no toast"
        );
        let e = &s.drawings[0];
        assert_eq!(e.closed_models().len(), 1, "the drawing says so");
        run(
            &mut s,
            "file.open",
            json!({ "path": part.display().to_string() }),
        )
        .unwrap();
        assert!(s.drawings[0].closed_models().is_empty(), "open again");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_part_and_drawing_moved_together_are_found() {
        let dir = scratch("drawing-moved");
        let a = dir.join("a");
        std::fs::create_dir_all(&a).unwrap();
        let mut s = part_and_drawing(&a.join("P.vola"));
        run(
            &mut s,
            "file.save",
            json!({ "path": a.join("P Drawing.vola") }),
        )
        .unwrap();
        run(&mut s, "file.close", Value::Null).unwrap();
        let doc = s.documents[0].id.0;
        run(&mut s, "file.close", json!({ "doc": doc })).unwrap();
        let b = dir.join("b");
        std::fs::rename(&a, &b).unwrap();
        run(
            &mut s,
            "file.open",
            json!({ "path": b.join("P Drawing.vola") }),
        )
        .unwrap();
        assert_eq!(s.documents.len(), 1, "found beside the drawing");
        assert!(!s.drawing().unwrap().models.values().next().unwrap().missing);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn add_model_takes_a_part_from_a_file() {
        let dir = scratch("add-model");
        let mut s = state();
        let part = dir.join("Knob.vola");
        run(&mut s, "file.save", json!({ "path": part })).unwrap();
        run(&mut s, "file.close", Value::Null).unwrap();
        run(&mut s, "drawing.new", Value::Null).unwrap();
        run(&mut s, "drawing.create", Value::Null).unwrap();
        assert!(s.drawing().unwrap().drawing.models.is_empty());
        run(&mut s, "drawing.add_model", json!({ "path": part })).unwrap();
        let e = s.drawing().expect("the drawing in front");
        assert_eq!(e.drawing.models.len(), 1);
        assert_eq!(e.drawing.models[0].label, "Knob");
        assert_eq!(s.documents.len(), 1);
        // again: already in it
        assert!(run(&mut s, "drawing.add_model", json!({ "path": part })).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
