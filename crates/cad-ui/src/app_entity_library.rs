//! The organisation's sketch entity templates in the app: read from Imbrex with each version kept
//! there, listed in Insert Sketch Entity and in the Library over the user's own, and a copy put
//! down keeping the version it came from, which its pane's Version select changes.
//!
//! A version's file is written once into this computer's cache
//! (`<cache>/<store>/entity-templates/<id>/<version>.volaset`) and read by
//! the engine there, as a file of the user's is, so every template is read
//! one way. The app then says whose it is (`TemplateCopy::shared`).

use crate::app_state::{AppState, KernelReply};
use cad_protocol::sketch::{SharedTemplate, TemplateCopy};
use cad_words::ui::app_entity_library as words;
use pdm_protocol::{
    EntityTemplateBody, EntityTemplateId, OnEntityTemplate, OnEntityTemplateVersion,
    SaveEntityTemplate, SharedEntityTemplate,
};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// What a template read is for.
#[derive(Clone, Debug, PartialEq)]
pub enum TemplateFor {
    /// Insert Sketch Entity's tool, to put down.
    Insert,
    /// Another version for the entity `entity` of the sketch open.
    Version { entity: u32 },
    /// The part's own copy of its template, for the entity `entity` of the
    /// sketch open (Make Local Copy).
    Local { entity: u32 },
    /// The newest, for every copy of it in the sketch open.
    Update,
}

/// A template on its way to Imbrex: its file's bytes, as
/// the engine wrote them, what the version changed, and what is done here
/// once it is there.
#[derive(Clone, Debug)]
pub struct ToImbrex {
    pub doc: cad_core::ids::DocId,
    pub name: String,
    pub bytes: Vec<u8>,
    pub changed: String,
    pub variables: Vec<String>,
    /// The curves it was made of, replaced by a copy of it.
    pub replace: Option<Replaces>,
}

/// Curves, the point the template of them is placed by, and the copy put in
/// their place, or why it could not be read.
pub type Replaces = (
    Vec<cad_sketch::GeoId>,
    cad_protocol::sketch::GeoRef,
    Result<TemplateCopy, cad_words::Text>,
);

/// Where a template is read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplateSource {
    /// A file: the user's, or one of Imbrex's in this computer's cache.
    File(PathBuf),
    /// One the part `doc` keeps itself.
    Part {
        doc: cad_core::ids::DocId,
        uid: String,
    },
}

/// The organisation's templates `sketches` keep copies of: each template at each of its versions, with how many
/// entities are copies of it, in the order first met.
pub(crate) fn template_uses<'a>(
    sketches: impl IntoIterator<Item = &'a cad_protocol::sketch::SketchState>,
) -> Vec<pdm_protocol::EntityTemplateUse> {
    let mut uses: Vec<pdm_protocol::EntityTemplateUse> = vec![];
    for s in sketches {
        for e in &s.entities {
            let cad_protocol::sketch::EntitySource::Template { key, .. } = &e.source else {
                continue;
            };
            let Some(shared) = s.templates.get(key).and_then(|t| t.shared.as_ref()) else {
                continue;
            };
            let Ok(id) = uuid::Uuid::parse_str(&shared.entry) else {
                continue;
            };
            let entry = EntityTemplateId(id);
            match uses
                .iter_mut()
                .find(|u| u.entry == entry && u.revision == shared.revision)
            {
                Some(u) => u.count += 1,
                None => uses.push(pdm_protocol::EntityTemplateUse {
                    entry,
                    revision: shared.revision,
                    count: 1,
                }),
            }
        }
    }
    uses
}

/// Which template a picture is of: a file of this
/// computer's, or one of the organisation's at a version.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PictureOf {
    File(PathBuf),
    Shared(EntityTemplateId, u32),
    /// One a part keeps itself, by its identity and which change of it.
    Part(String, String),
}

/// A template's curves drawn small: none while they are read, or where
/// they could not be (its icon stands in); a file's as it was when read.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub changed: Option<std::time::SystemTime>,
    pub outline: Option<Vec<Vec<[f64; 2]>>>,
    /// Which file it is and which save of it was read:
    /// a copy of an earlier save is offered this one.
    pub save: Option<(String, String)>,
}

/// Whose sketch a template read goes to: a part's, or a drawing's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TemplateTarget {
    Part(cad_core::ids::DocId),
    Drawing(crate::drawing_edit::DrawingId),
}

/// A template asked read: where, the organisation's name and version
/// for one from Imbrex, what for and whose sketch. A reply for any other is
/// dropped.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateAsk {
    pub source: TemplateSource,
    pub shared: Option<(String, SharedTemplate)>,
    pub purpose: TemplateFor,
    pub target: TemplateTarget,
}

/// The organisation's template `entry` named as a copy keeps it.
pub fn shared_of(entry: &SharedEntityTemplate) -> (String, SharedTemplate) {
    (
        entry.body.name.clone(),
        SharedTemplate {
            entry: entry.id.0.to_string(),
            revision: entry.revision,
        },
    )
}

/// A file written whole or not at all: beside its place, then renamed.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), cad_words::Text> {
    let dir = path
        .parent()
        .ok_or(cad_words::Text::from(words::THAT_FILE_HAS_NO_FOLDER))?;
    std::fs::create_dir_all(dir).map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
    let part = path.with_extension("part");
    std::fs::write(&part, bytes).map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
    std::fs::rename(&part, path).map_err(|e| cad_words::Text::verbatim(e.to_string()))
}

/// A file of this computer's for a template passing through to Imbrex, gone
/// once it is read.
fn passing_file() -> PathBuf {
    std::env::temp_dir().join(format!(
        "{}.{}",
        uuid::Uuid::now_v7(),
        cad_brand::ENTITY_TEMPLATE_EXT
    ))
}

/// The template `source` is, as the engine reads it.
fn read_from(
    k: &cad_kernel::KernelClient,
    source: &TemplateSource,
) -> Result<TemplateCopy, cad_words::Text> {
    crate::app_state::block(async {
        match source {
            TemplateSource::File(path) => k.sketch_read_template(path).await,
            TemplateSource::Part { doc, uid } => k.sketch_part_template(*doc, uid.clone()).await,
        }
    })
    .map_err(|e| crate::app_state::human_text(&e))
}

impl AppState {
    /// What the organisation's templates are now.
    pub(crate) fn pdm_load_entity_templates(&mut self) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::ListEntityTemplates>(
                            &pdm_protocol::methods::NoParams {},
                        )
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(list) => {
                            s.pdm.entity_templates = list;
                            s.ask_template_pictures();
                            // a version's dates are read again when shown
                            s.pdm.entity_versions.clear();
                            s.entity_versions_shown();
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |_| {},
        );
    }

    /// Every version of the organisation's template `entry`, with who saved
    /// it and when, for the Library's Versions; once until the list changes.
    pub(crate) fn pdm_load_entity_versions(&mut self, entry: EntityTemplateId) {
        if self.pdm.entity_versions.contains_key(&entry) {
            return;
        }
        self.pdm.entity_versions.insert(entry, vec![]);
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::EntityTemplateVersions>(&OnEntityTemplate {
                            entry,
                        })
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(list) => {
                            s.pdm.entity_versions.insert(entry, list);
                        }
                        Err(e) => {
                            s.pdm.entity_versions.remove(&entry);
                            s.pdm_failed(e);
                        }
                    }) as crate::pdm_worker::Apply
                })
            },
            |_| {},
        );
    }

    /// Where the organisation's template `entry` is used,
    /// for the Library's page: asked each time it shows, as a commit
    /// anywhere changes it.
    pub(crate) fn pdm_load_entity_used(&mut self, entry: EntityTemplateId) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::EntityTemplateUsedIn>(&OnEntityTemplate {
                            entry,
                        })
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(list) => {
                            s.pdm.entity_used.insert(entry, list);
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |_| {},
        );
    }

    /// The pictures of the templates the lists show: the
    /// files in the templates folder and the organisation's, each read by
    /// the engine in the background once, a file again when it changed.
    pub(crate) fn ask_template_pictures(&mut self) {
        // a template of the organisation's is written to the cache in the
        // background job too: it may be megabytes
        let mut asks: Vec<(
            PictureOf,
            TemplateSource,
            Option<std::time::SystemTime>,
            Option<EntityTemplateBody>,
        )> = vec![];
        if let Some(d) = self.active() {
            for t in d.part_templates() {
                let of = PictureOf::Part(t.uid.clone(), t.stamp.clone());
                if !self.template_pictures.contains_key(&of) {
                    let source = TemplateSource::Part {
                        doc: d.id,
                        uid: t.uid.clone(),
                    };
                    asks.push((of, source, None, None));
                }
            }
        }
        for path in &self.insert_files {
            let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok();
            let of = PictureOf::File(path.clone());
            if self
                .template_pictures
                .get(&of)
                .is_some_and(|p| p.changed == changed)
            {
                continue;
            }
            asks.push((of, TemplateSource::File(path.clone()), changed, None));
        }
        let shared: Vec<_> = self
            .pdm
            .entity_templates
            .iter()
            .filter(|t| {
                !self
                    .template_pictures
                    .contains_key(&PictureOf::Shared(t.id, t.revision))
            })
            .cloned()
            .collect();
        for t in shared {
            if let Ok(path) = self.org_template_path(t.id, t.revision) {
                asks.push((
                    PictureOf::Shared(t.id, t.revision),
                    TemplateSource::File(path),
                    None,
                    Some(t.body),
                ));
            }
        }
        for (of, source, changed, body) in asks {
            self.template_pictures.insert(
                of.clone(),
                Picture {
                    changed,
                    ..Default::default()
                },
            );
            self.worker
                .submit_as(crate::busy::Task::Background, move |k| {
                    let written = match (&source, body) {
                        (TemplateSource::File(path), Some(b)) if !path.exists() => b
                            .file()
                            .map_err(cad_words::Text::verbatim)
                            .and_then(|f| write_whole(path, &f)),
                        _ => Ok(()),
                    };
                    let read = written
                        .and_then(|()| {
                            read_from(k, &source).map(|copy| {
                                let outline = cad_sketch::template::outline(&copy.state);
                                (outline, (copy.uid, copy.stamp))
                            })
                        })
                        .map_err(|e| e.render().into_owned());
                    KernelReply::TemplatePictured { of, read }
                });
        }
    }

    /// The file of the organisation's template `entry` at `revision`, in
    /// this computer's cache: written once, as a version never changes.
    pub(crate) fn org_template_file(
        &self,
        entry: EntityTemplateId,
        revision: u32,
        body: &EntityTemplateBody,
    ) -> Result<PathBuf, cad_words::Text> {
        let path = self.org_template_path(entry, revision)?;
        if !path.exists() {
            write_whole(&path, &body.file().map_err(crate::pdm_state::imbrex_said)?)?;
        }
        Ok(path)
    }

    /// Where the organisation's template `entry` at `revision` is kept in
    /// this computer's cache, written there or not.
    fn org_template_path(
        &self,
        entry: EntityTemplateId,
        revision: u32,
    ) -> Result<PathBuf, cad_words::Text> {
        let root = self
            .pdm_cache_root()
            .ok_or(words::SIGN_IN_TO_IMBREX_FIRST)?;
        Ok(root
            .join("entity-templates")
            .join(entry.0.to_string())
            .join(format!("{revision}.{}", cad_brand::ENTITY_TEMPLATE_EXT)))
    }

    /// The template `source` read by the engine, for `purpose`; the
    /// organisation's name and version said once it is read.
    pub(crate) fn ask_template_read(
        &mut self,
        source: TemplateSource,
        shared: Option<(String, SharedTemplate)>,
        purpose: TemplateFor,
    ) -> Result<(), cad_words::Text> {
        let target = self
            .template_target()
            .ok_or(cad_words::Text::from(words::OPEN_A_SKETCH_FIRST))?;
        self.ask_template_read_for(target, source, shared, purpose)
    }

    /// Whose sketch is at work: the drawing's showing, else the part's.
    pub(crate) fn template_target(&self) -> Option<TemplateTarget> {
        match self.drawing() {
            Some(d) => Some(TemplateTarget::Drawing(d.id)),
            None => self.active().map(|d| TemplateTarget::Part(d.id)),
        }
    }

    /// As [`Self::ask_template_read`], for the sketch `target` the ask was
    /// made in (a fetch from Imbrex answers after a tab may have changed).
    pub(crate) fn ask_template_read_for(
        &mut self,
        target: TemplateTarget,
        source: TemplateSource,
        shared: Option<(String, SharedTemplate)>,
        purpose: TemplateFor,
    ) -> Result<(), cad_words::Text> {
        self.template_asked = Some(TemplateAsk {
            source: source.clone(),
            shared,
            purpose,
            target,
        });
        self.worker
            .submit_as(crate::busy::Task::Background, move |k| {
                let result = read_from(k, &source);
                KernelReply::TemplateRead { source, result }
            });
        Ok(())
    }

    /// Insert Sketch Entity's pick of the organisation's template `entry`,
    /// at its latest version (the list holds its file).
    pub(crate) fn insert_pick_shared(&mut self, entry: &str) -> Result<(), cad_words::Text> {
        let t = self
            .pdm
            .entity_templates
            .iter()
            .find(|t| t.id.0.to_string() == entry)
            .cloned()
            .ok_or_else(|| cad_words::Text::from(words::IMBREX_HAS_NO_SUCH_TEMPLATE_NOW))?;
        let path = self.org_template_file(t.id, t.revision, &t.body)?;
        self.ask_template_read(
            TemplateSource::File(path),
            Some(shared_of(&t)),
            TemplateFor::Insert,
        )
    }

    /// `sketch.template_version {"revision"}`: the selected copy of one of
    /// the organisation's templates changed to that version, keeping its
    /// values where the version has their variables, one undo step. The
    /// version's file is read from Imbrex unless the list has it.
    pub(crate) fn template_version(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let revision = args
            .get("revision")
            .and_then(Value::as_u64)
            .ok_or(cad_words::Text::from(words::WHICH_VERSION))? as u32;
        let e = self
            .pane_sketch_editor()
            .ok_or(cad_words::Text::from(words::OPEN_A_SKETCH_FIRST))?;
        let entity = e
            .selected_entity()
            .ok_or(cad_words::Text::from(words::SELECT_A_COPY_OF_A_TEMPLATE))?;
        let shared = match &entity.source {
            cad_protocol::sketch::EntitySource::Template { key, .. } => e
                .model
                .state
                .templates
                .get(key)
                .and_then(|c| c.shared.clone()),
            _ => None,
        }
        .ok_or_else(|| cad_words::Text::from(words::ONLY_A_TEMPLATE_FROM_IMBREX_HAS))?;
        let id = entity.id;
        if shared.revision == revision {
            return Ok(());
        }
        let target = self
            .template_target()
            .ok_or(cad_words::Text::from(words::OPEN_A_SKETCH_FIRST))?;
        let entry = EntityTemplateId(
            uuid::Uuid::parse_str(&shared.entry)
                .map_err(|e| cad_words::Text::verbatim(e.to_string()))?,
        );
        let purpose = TemplateFor::Version { entity: id };
        // the latest is in the list, file and all
        if let Some(t) = self
            .pdm
            .entity_templates
            .iter()
            .find(|t| t.id == entry && t.revision == revision)
            .cloned()
        {
            let path = self.org_template_file(t.id, t.revision, &t.body)?;
            return self.ask_template_read(
                TemplateSource::File(path),
                Some(shared_of(&t)),
                purpose,
            );
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(cad_words::Text::from(words::SIGN_IN_TO_IMBREX_TO_PICK));
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r =
                        c.call::<pdm_protocol::methods::EntityTemplateAt>(
                            &OnEntityTemplateVersion { entry, revision },
                        )
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(t) => {
                            let asked =
                                s.org_template_file(t.id, t.revision, &t.body)
                                    .and_then(|path| {
                                        s.ask_template_read_for(
                                            target,
                                            TemplateSource::File(path),
                                            Some(shared_of(&t)),
                                            purpose,
                                        )
                                    });
                            if let Err(why) = asked {
                                s.say(why, true);
                            }
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |s| s.say_status(s.pdm.away(), true),
        );
        Ok(())
    }

    /// A template read: given to Insert Sketch Entity, or made the version of
    /// the copy asked for, if it is the one last asked; said where it could
    /// not be read.
    pub(crate) fn template_read(
        &mut self,
        source: TemplateSource,
        result: Result<TemplateCopy, cad_words::Text>,
    ) {
        let Some(ask) = self.template_asked.take_if(|a| a.source == source) else {
            return;
        };
        let mut copy = match result {
            Ok(copy) => copy,
            Err(why) => {
                self.say(why, true);
                return;
            }
        };
        if let Some((name, shared)) = ask.shared {
            copy.name = name;
            copy.shared = Some(shared);
        }
        let e = match ask.target {
            TemplateTarget::Part(doc) => self.doc_mut(doc).and_then(|d| d.editor.as_mut()),
            TemplateTarget::Drawing(id) => self
                .drawing_by_id(id)
                .and_then(|d| d.sketch.as_mut())
                .map(|h| &mut h.editor),
        };
        let Some(e) = e else { return };
        let done = match ask.purpose {
            TemplateFor::Insert => {
                e.give_template(copy);
                Ok(())
            }
            TemplateFor::Version { entity } => e.set_template_version(entity, copy),
            TemplateFor::Local { entity } => e.set_local_copy(entity, copy),
            TemplateFor::Update => e.update_copies(&copy),
        };
        // what the editor asks of the engine goes out
        match ask.target {
            TemplateTarget::Part(doc) => {
                if let Some(d) = self.doc_mut(doc) {
                    d.sync_session();
                }
            }
            TemplateTarget::Drawing(id) => {
                if let Some(d) = self.drawing_by_id(id) {
                    d.flush_sketch_requests();
                }
            }
        }
        if let Err(why) = done {
            self.say(why, true);
        }
    }

    /// Why a template cannot be saved to Imbrex now; none where it can.
    pub(crate) fn imbrex_template_waits(&self) -> Option<cad_words::Text> {
        use crate::pdm_state::Link;
        if matches!(self.pdm.link, Link::Off | Link::SignedOut) {
            return Some(words::SIGN_IN_TO_IMBREX_TO_SAVE.into());
        }
        if !self.pdm.online() {
            return Some(self.pdm.away().into());
        }
        (!self.pdm.org_admin()).then(|| words::ONLY_AN_ADMIN_CAN_SAVE.into())
    }

    /// The organisation's template called `name`: saving one of that name
    /// makes its next version.
    pub(crate) fn imbrex_template(&self, name: &str) -> Option<&SharedEntityTemplate> {
        let name = name.trim();
        let mut all = self.pdm.entity_templates.iter();
        all.find(|t| t.body.name.eq_ignore_ascii_case(name))
    }

    /// Save as a New Template Instead: the first name after the one typed
    /// that Imbrex has no template of.
    pub(crate) fn new_template_name(&mut self) -> Result<(), cad_words::Text> {
        let e = self
            .pane_sketch_editor()
            .ok_or(cad_words::Text::from(words::OPEN_A_SKETCH_FIRST))?;
        let typed = e.pane().and_then(|p| p.text).map(|t| t.value);
        let base = typed.unwrap_or_default().trim().to_owned();
        let name = (2..)
            .map(|k| format!("{base} {k}"))
            .find(|n| self.imbrex_template(n).is_none())
            .unwrap_or(base);
        match self.sketch_editor_mut() {
            Some(e) => e.name_template(&name),
            None => Ok(()),
        }
    }

    /// Save as Template to Imbrex: the engine writes it as a file of this
    /// computer's, which is then sent.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn save_to_imbrex(
        &mut self,
        doc: cad_core::ids::DocId,
        sketch: cad_core::ids::ObjectName,
        curves: Vec<cad_sketch::GeoId>,
        origin: cad_protocol::sketch::GeoRef,
        name: String,
        changed: String,
        replace: bool,
    ) {
        if let Some(why) = self.imbrex_template_waits() {
            self.template_refused(doc, why);
            return;
        }
        self.worker
            .submit_as(crate::busy::Task::Background, move |k| {
                let path = passing_file();
                let params = cad_protocol::methods::sketch::SaveTemplateParams {
                    doc,
                    sketch,
                    curves: curves.clone(),
                    origin,
                    name: name.clone(),
                    path: Some(path.clone()),
                };
                let saved = crate::app_state::block(k.sketch_save_template(params));
                let made = saved.map_err(|e| crate::app_state::human_text(&e));
                let made = made.and_then(|r| {
                    let bytes = std::fs::read(&path)
                        .map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
                    let copy = || read_from(k, &TemplateSource::File(path.clone()));
                    Ok(ToImbrex {
                        doc,
                        name,
                        bytes,
                        changed,
                        variables: r.variables,
                        replace: replace.then(|| (curves, origin, copy())),
                    })
                });
                let _ = std::fs::remove_file(&path);
                match made {
                    Ok(t) => KernelReply::TemplateToImbrex(Box::new(t)),
                    Err(message) => KernelReply::TemplateRefused { doc, message },
                }
            });
    }

    /// Save to Imbrex… on a copy of a template the part keeps.
    pub(crate) fn share_part_template(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let says = |k: &str| args.get(k).and_then(Value::as_bool) == Some(true);
        if says("cancel") {
            if let Some(e) = self.sketch_editor_mut() {
                e.end_sharing();
            }
            return Ok(());
        }
        if let Some(why) = self.imbrex_template_waits() {
            return Err(why);
        }
        let doc = self.active().map(|d| d.id);
        let e = self
            .sketch_editor_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_SKETCH_FIRST))?;
        if !says("now") {
            return e.begin_sharing();
        }
        let changed = e.sharing.as_ref().map(|(_, t)| t.trim().to_owned());
        let copy = e.selected_entity().and_then(|x| match &x.source {
            cad_protocol::sketch::EntitySource::Template { key, .. } => {
                e.model.state.templates.get(key)
            }
            cad_protocol::sketch::EntitySource::Text { .. } => None,
        });
        let (Some(changed), Some(copy), Some(doc)) = (changed, copy.cloned(), doc) else {
            return Err(words::SELECT_A_COPY_OF_A_TEMPLATE.into());
        };
        e.end_sharing();
        self.worker
            .submit_as(crate::busy::Task::Background, move |k| {
                let path = passing_file();
                let params = cad_protocol::methods::sketch::WriteTemplateParams {
                    doc,
                    uid: copy.uid,
                    path: path.clone(),
                };
                let written = crate::app_state::block(k.sketch_write_template(params));
                let made = written
                    .map_err(|e| crate::app_state::human_text(&e))
                    .and_then(|()| {
                        std::fs::read(&path).map_err(|e| cad_words::Text::verbatim(e.to_string()))
                    });
                let _ = std::fs::remove_file(&path);
                match made {
                    Ok(bytes) => KernelReply::TemplateToImbrex(Box::new(ToImbrex {
                        doc,
                        name: copy.name,
                        bytes,
                        changed,
                        variables: copy.variables.into_iter().map(|v| v.name).collect(),
                        replace: None,
                    })),
                    Err(message) => KernelReply::TemplateRefused { doc, message },
                }
            });
        Ok(())
    }

    /// The part a version is saved from, as its list of versions names it.
    fn template_made_in(
        &self,
        doc: cad_core::ids::DocId,
    ) -> Option<pdm_protocol::EntityTemplateMadeIn> {
        let title = self
            .pdm_title(doc)
            .or_else(|| self.doc(doc).map(|d| d.state.label.clone()))?;
        let version = self.pdm_link(doc).and_then(|l| {
            let d = self.pdm.details.get(&l.item)?;
            Some(d.version(l.version)?.number)
        });
        Some(pdm_protocol::EntityTemplateMadeIn { title, version })
    }

    /// A template written, sent to Imbrex: the next version of the
    /// organisation's of its name, else a new one.
    pub(crate) fn send_to_imbrex(&mut self, t: ToImbrex) {
        let doc = t.doc;
        let same = self
            .imbrex_template(&t.name)
            .map(|x| (x.id, x.revision, x.body.name.clone()));
        let name = same.as_ref().map_or(t.name.as_str(), |(_, _, n)| n);
        let mut body = EntityTemplateBody::of_file(name, &t.bytes);
        body.changed = t.changed.clone();
        body.made_in = self.template_made_in(doc);
        if let Err(why) = body.check() {
            self.template_refused(doc, crate::pdm_state::imbrex_said(why));
            return;
        }
        let save = SaveEntityTemplate {
            id: same
                .as_ref()
                .map_or_else(EntityTemplateId::new, |(id, ..)| *id),
            based_on: same.map(|(_, revision, _)| revision),
            body,
        };
        let Some(w) = self.pdm.worker.as_mut() else {
            self.template_refused(doc, words::SIGN_IN_TO_IMBREX_TO_SAVE.into());
            return;
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::SaveEntityTemplateMethod>(&save)
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(there) => s.template_in_imbrex(t, there),
                        Err(e) => s.template_refused(doc, crate::pdm_state::say(&e)),
                    }) as crate::pdm_worker::Apply
                })
            },
            move |s| {
                let why = s.pdm.away();
                s.template_refused(doc, why.into());
            },
        );
    }

    /// It is in Imbrex as `there`: listed, and put in its curves' place
    /// where that was asked.
    fn template_in_imbrex(&mut self, t: ToImbrex, there: SharedEntityTemplate) {
        let (name, shared) = shared_of(&there);
        let revision = there.revision;
        self.entity_template_came(there);
        let replace = t.replace.map(|(curves, origin, copy)| {
            let copy = copy.map(|c| TemplateCopy {
                name: name.clone(),
                shared: Some(shared),
                ..c
            });
            (curves, origin, copy)
        });
        self.apply_reply(KernelReply::TemplateSaved {
            doc: t.doc,
            name,
            path: None,
            imbrex: Some(revision),
            variables: t.variables,
            replace,
        });
    }

    /// A version just saved, in the list at its place and its versions read
    /// again.
    fn entity_template_came(&mut self, t: SharedEntityTemplate) {
        let id = t.id;
        let list = &mut self.pdm.entity_templates;
        list.retain(|x| x.id != id);
        list.push(t);
        list.sort_by_key(|t| t.body.name.to_lowercase());
        self.pdm.entity_versions.remove(&id);
        self.pdm_load_entity_versions(id);
        self.ask_template_pictures();
    }

    /// The selected copy's template in Imbrex: its latest version, where the
    /// organisation has it still, and the version the copy is.
    pub(crate) fn selected_shared(&self) -> Option<(&SharedEntityTemplate, u32)> {
        let e = self.pane_sketch_editor()?;
        let cad_protocol::sketch::EntitySource::Template { key, .. } = &e.selected_entity()?.source
        else {
            return None;
        };
        let shared = e.model.state.templates.get(key)?.shared.as_ref()?;
        let id = uuid::Uuid::parse_str(&shared.entry).ok()?;
        let mut all = self.pdm.entity_templates.iter();
        Some((all.find(|t| t.id.0 == id)?, shared.revision))
    }

    /// The versions of the selected copy's template, read once.
    pub(crate) fn selected_versions(&mut self) {
        if !self.pdm.online() {
            return;
        }
        if let Some(id) = self.selected_shared().map(|(t, _)| t.id) {
            self.pdm_load_entity_versions(id);
        }
    }

    /// How many copies the part has of the organisation's template `t` at
    /// another version than its latest, and how many of them are in the
    /// sketch open.
    pub(crate) fn copies_behind(&self, t: &SharedEntityTemplate) -> (u32, u32) {
        let entry = t.id.0.to_string();
        let newest = TemplateCopy {
            shared: Some(shared_of(t).1),
            ..Default::default()
        };
        let here = self
            .pane_sketch_editor()
            .map_or(0, |e| e.older_copies(&newest).len() as u32);
        let part = self.active().filter(|_| self.drawing().is_none());
        let all = part.and_then(|d| d.state.part.as_ref()).map_or(0, |p| {
            p.template_copies
                .iter()
                .filter(|c| {
                    c.shared
                        .as_ref()
                        .is_some_and(|(e, n)| *e == entry && *n != t.revision)
                })
                .map(|c| c.uses)
                .sum()
        });
        (here.max(all), here)
    }

    /// The selected copy, where it is of a file's template.
    fn selected_file_copy(&self) -> Option<&TemplateCopy> {
        let e = self.pane_sketch_editor()?;
        let cad_protocol::sketch::EntitySource::Template { key, .. } = &e.selected_entity()?.source
        else {
            return None;
        };
        let copy = e.model.state.templates.get(key)?;
        (copy.shared.is_none() && !copy.in_part && !copy.uid.is_empty()).then_some(copy)
    }

    /// The templates folder looked at once as a copy of a file's template is
    /// selected, and again on the way back from another tab.
    pub(crate) fn look_at_file_copy(&mut self) {
        let now = self.selected_file_copy().map(TemplateCopy::key);
        if self.template_looked != now {
            let look = now.is_some();
            self.template_looked = now;
            if look {
                self.list_templates();
            }
        }
    }

    /// The selected copy's file where it has been saved again since: the
    /// file, which save it is now, and how many copies the part has of an
    /// earlier one, with how many of them are in the sketch open.
    pub(crate) fn file_saved_again(&self) -> Option<(PathBuf, u32, u32)> {
        let copy = self.selected_file_copy()?;
        let (path, stamp) = self.insert_files.iter().find_map(|p| {
            let picture = self.template_pictures.get(&PictureOf::File(p.clone()))?;
            let (uid, stamp) = picture.save.as_ref()?;
            (*uid == copy.uid).then(|| (p.clone(), stamp.clone()))
        })?;
        if stamp == copy.stamp {
            return None;
        }
        let newest = TemplateCopy {
            uid: copy.uid.clone(),
            stamp: stamp.clone(),
            ..Default::default()
        };
        let here = self
            .pane_sketch_editor()
            .map_or(0, |e| e.older_copies(&newest).len() as u32);
        let part = self.active().filter(|_| self.drawing().is_none());
        let all = part.and_then(|d| d.state.part.as_ref()).map_or(0, |p| {
            p.template_copies
                .iter()
                .filter(|c| c.shared.is_none() && c.uid == copy.uid && c.stamp != stamp)
                .map(|c| c.uses)
                .sum()
        });
        Some((path, here.max(all), here))
    }

    /// Every copy of the template in the file `path` made what it holds now.
    fn update_file_copies(
        &mut self,
        path: PathBuf,
        apart: bool,
        args: &Value,
    ) -> Result<(), cad_words::Text> {
        let source = TemplateSource::File(path.clone());
        if !apart {
            return self.ask_template_read(source, None, TemplateFor::Update);
        }
        let path = serde_json::json!({ "path": path });
        if self.sketch_finished_for("part_template.update", path)? {
            return Ok(());
        }
        let resume = args.get("resume").and_then(Value::as_str);
        self.update_part_copies(source, None, resume.map(Into::into));
        Ok(())
    }

    /// `part_template.update`: every copy in the part made the newest. All in
    /// the sketch open, a step of it; else a step of the part, the sketch
    /// finished first and opened again.
    pub(crate) fn update_template_copies(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        // a file's, {"path"} once the sketch is finished
        if let Some(path) = args.get("path").and_then(Value::as_str) {
            return self.update_file_copies(path.into(), true, args);
        }
        if let Some((path, all, here)) = self.file_saved_again() {
            return self.update_file_copies(path, all > here, args);
        }
        let asked = args.get("entry").and_then(Value::as_str);
        let t = match asked {
            Some(id) => {
                let mut all = self.pdm.entity_templates.iter();
                all.find(|t| t.id.0.to_string() == id)
            }
            None => self.selected_shared().map(|(t, _)| t),
        };
        let t = t.cloned().ok_or(cad_words::Text::from(
            words::IMBREX_HAS_NO_SUCH_TEMPLATE_NOW,
        ))?;
        let (all, here) = self.copies_behind(&t);
        let path = self.org_template_file(t.id, t.revision, &t.body)?;
        let (source, named) = (TemplateSource::File(path), shared_of(&t));
        if all == here && self.pane_sketch_editor().is_some() {
            return self.ask_template_read(source, Some(named), TemplateFor::Update);
        }
        let entry = serde_json::json!({ "entry": t.id.0.to_string() });
        if self.sketch_finished_for("part_template.update", entry)? {
            return Ok(());
        }
        let resume = args.get("resume").and_then(Value::as_str);
        self.update_part_copies(source, Some(named), resume.map(Into::into));
        Ok(())
    }

    /// The template `source` read and every copy of it in the part made it.
    pub(crate) fn update_part_copies(
        &mut self,
        source: TemplateSource,
        shared: Option<(String, SharedTemplate)>,
        resume: Option<cad_core::ids::ObjectName>,
    ) {
        let Some(doc) = self.active().map(|d| d.id) else {
            return;
        };
        let task = crate::busy::Task::named(words::UPDATING_COPIES.text().to_owned());
        self.worker.submit_as(task, move |k| {
            let done = read_from(k, &source).and_then(|mut copy| {
                if let Some((name, shared)) = shared {
                    copy.name = name;
                    copy.shared = Some(shared);
                }
                let name = copy.name.clone();
                crate::app_state::block(k.sketch_update_copies(doc, copy))
                    .map(|tree| (tree, name))
                    .map_err(|e| crate::app_state::human_text(&e))
            });
            match done {
                Ok((tree, name)) => KernelReply::CopiesUpdated {
                    doc,
                    tree,
                    name,
                    resume,
                },
                Err(message) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::UPDATE.into(),
                    message,
                    leave_sketch: false,
                },
            }
        });
    }

    pub(crate) fn copies_updated(
        &mut self,
        doc: cad_core::ids::DocId,
        tree: cad_core::document::DocumentState,
        name: &str,
        resume: Option<cad_core::ids::ObjectName>,
    ) {
        let said = words::every_copy_is_updated(&name);
        self.apply_reply(KernelReply::TreeSaid { doc, tree, said });
        if self.active().is_some_and(|d| d.id == doc) {
            self.resume_sketch(resume);
        }
    }

    /// A file of the user's shared with the organisation (an admin's): the
    /// next version of the organisation's template of its name, else a new
    /// one. Changing one of the organisation's is saving a copy to yours,
    /// changing that, and sharing it again.
    pub(crate) fn share_entity_template(&mut self, path: &Path) -> Result<(), cad_words::Text> {
        if !self.pdm.org_admin() {
            return Err(cad_words::Text::from(
                words::ONLY_AN_ADMIN_SHARES_TEMPLATES_WITH,
            ));
        }
        let name = path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or(cad_words::Text::from(words::THAT_FILE_HAS_NO_NAME))?;
        let bytes = std::fs::read(path).map_err(|e| words::name_could_not_be_read_e(&e, &name))?;
        // the template it was saved from, else the one of its name
        let origin = self.library.template_origins.get(&name).cloned();
        let same = self
            .pdm
            .entity_templates
            .iter()
            .find(|t| origin.as_deref() == Some(t.id.0.to_string().as_str()))
            .or_else(|| {
                self.pdm
                    .entity_templates
                    .iter()
                    .find(|t| t.body.name.eq_ignore_ascii_case(name.trim()))
            });
        // a next version keeps the template's name
        let body = EntityTemplateBody::of_file(same.map_or(&name, |t| &t.body.name), &bytes);
        body.check().map_err(crate::pdm_state::imbrex_said)?;
        let file = name.clone();
        let save = SaveEntityTemplate {
            id: same.map_or_else(EntityTemplateId::new, |t| t.id),
            based_on: same.map(|t| t.revision),
            body,
        };
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(cad_words::Text::from(words::SIGN_IN_TO_IMBREX_FIRST));
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::SaveEntityTemplateMethod>(&save)
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(t) => {
                            s.note_template_origin(&file, t.id);
                            let said = words::name_is_version_revision_in_imbrex(
                                &t.body.name,
                                &t.revision,
                            );
                            s.library_view.picked.insert(
                                crate::app_state::library::LibraryKind::Entity,
                                format!("shared:{}", t.id.0),
                            );
                            s.entity_template_came(t);
                            s.say_status(said, false);
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |s| s.say_status(s.pdm.away(), true),
        );
        Ok(())
    }

    /// One of the organisation's templates, its latest version, saved as a
    /// file of the user's in the templates folder, under a name none there
    /// has.
    pub(crate) fn keep_entity_template(&mut self, entry: &str) -> Result<(), cad_words::Text> {
        let t = self
            .pdm
            .entity_templates
            .iter()
            .find(|t| t.id.0.to_string() == entry)
            .cloned()
            .ok_or_else(|| cad_words::Text::from(words::IMBREX_HAS_NO_SUCH_TEMPLATE_NOW))?;
        let dir = PathBuf::from(&self.settings.templates_dir);
        let ext = cad_brand::ENTITY_TEMPLATE_EXT;
        let base = t.body.name.trim().to_owned();
        let path = (1..)
            .map(|k| match k {
                1 => dir.join(format!("{base}.{ext}")),
                k => dir.join(format!("{base} {k}.{ext}")),
            })
            .find(|p| !p.exists())
            .expect("a name is free");
        write_whole(
            &path,
            &t.body.file().map_err(crate::pdm_state::imbrex_said)?,
        )?;
        let name = path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(base);
        self.note_template_origin(&name, t.id);
        self.library_view.picked.insert(
            crate::app_state::library::LibraryKind::Entity,
            format!("file:{}", path.display()),
        );
        self.say_status(words::name_is_in_your_templates_folder(&name), false);
        Ok(())
    }

    /// The file `name` in the templates folder is of the organisation's
    /// template `entry`: sharing it again makes its next version.
    fn note_template_origin(&mut self, name: &str, entry: EntityTemplateId) {
        let id = entry.0.to_string();
        if self.library.template_origins.get(name) == Some(&id) {
            return;
        }
        let mut lib = (*self.library).clone();
        lib.template_origins.insert(name.to_owned(), id);
        self.set_library(lib);
    }

    /// The versions of the organisation's template the Library's page shows
    /// (its row picked, else its first), read if they are not.
    pub(crate) fn entity_versions_shown(&mut self) {
        let Some(row) = self.library_picked(crate::app_state::library::LibraryKind::Entity) else {
            return;
        };
        if let Some(id) = row.key.strip_prefix("shared:")
            && let Ok(id) = uuid::Uuid::parse_str(id)
        {
            self.pdm_load_entity_versions(EntityTemplateId(id));
            self.pdm_load_entity_used(EntityTemplateId(id));
        }
    }

    /// The organisation's template `entry` off its list, for everyone (an
    /// admin's, once asked): its versions are kept, and every sketch keeps
    /// the copy it put down.
    pub(crate) fn delete_entity_template_now(
        &mut self,
        entry: &str,
    ) -> Result<(), cad_words::Text> {
        let entry = EntityTemplateId(
            uuid::Uuid::parse_str(entry).map_err(|e| cad_words::Text::verbatim(e.to_string()))?,
        );
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(cad_words::Text::from(words::SIGN_IN_TO_IMBREX_FIRST));
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::DeleteEntityTemplate>(&OnEntityTemplate {
                            entry,
                        })
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(_) => s.pdm.entity_templates.retain(|t| t.id != entry),
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |s| s.say_status(s.pdm.away(), true),
        );
        Ok(())
    }
}
