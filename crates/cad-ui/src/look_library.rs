//! A part's own materials and finishes saved to a library: the
//! user's, on this computer, or their organisation's, in Imbrex, whose admins
//! change it, each save a revision. What a save writes and what a part keeps
//! as a library changes are `cad_core::materials`' (`Library::saving`,
//! `moved_on`); here, what is offered for an entry, the commands, and the
//! organisation's entries kept with the user's in `AppState::library`. Each of
//! the organisation's says its revision there, and stays in the library's file
//! for when Imbrex is away, until the user signs out.
//!
//! Saving never changes the part, so it is done
//! from one committed or released as from any other: an entry keeps its id in
//! the library, and what uses it in the part is as it was. One updated is
//! changed in the library alone, the part keeping its copy. Taking the
//! library's into a part (Apply, Use the Library's) does change it.

use crate::app_state::{AppState, OpenDocument};
use cad_core::ids::DocId;
use cad_core::materials::{Entry, Finish, Library, LookKind, Material, Saving, Shelf};
use cad_words::ui::look_library as words;
use pdm_protocol::methods::{DeleteMaterial, ListMaterials, NoParams, SaveMaterialMethod};
use pdm_protocol::{
    MaterialBody, MaterialId, MaterialKind, OnMaterial, SaveMaterial, SharedMaterial,
};
use serde_json::{Value, json};
use std::rc::Rc;

/// One library an entry can be saved to now.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub to: Shelf,
    /// It changes the entry there it was copied from.
    pub update: bool,
    /// What its menu row and button say.
    pub label: String,
}

impl Choice {
    pub fn args(&self, kind: LookKind, id: &str) -> Value {
        json!({ "kind": kind.arg(), "name": id, "to": shelf_word(self.to) })
    }
}

fn shelf_word(to: Shelf) -> &'static str {
    match to {
        Shelf::Mine => "mine",
        Shelf::Organisation => "organisation",
    }
}

/// The library has other figures than the part was saved with, which the part
/// keeps: the revisions, the organisation's, the part has and there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Behind {
    pub has: Option<u32>,
    pub latest: Option<u32>,
}

pub fn behind(app: &Library, own: &Library, kind: LookKind, id: &str) -> Option<Behind> {
    (own.holds(kind, id) && app.holds(kind, id) && app.moved_on(own, kind, id)).then(|| Behind {
        has: own.revision_of(kind, id),
        latest: app.revision_of(kind, id),
    })
}

/// The part changed its copy of the organisation's entry, and a newer revision
/// of that was saved since: the save over it is refused.
pub fn both_changed(app: &Library, own: &Library, kind: LookKind, id: &str) -> bool {
    let from = own.reverts_to(app, kind, id);
    let latest = from.and_then(|f| app.revision_of(kind, &f));
    let has = own.revision_of(kind, id);
    has.is_some() && latest.is_some() && latest != has
}

fn protocol_kind(kind: LookKind) -> MaterialKind {
    match kind {
        LookKind::Material => MaterialKind::Material,
        LookKind::Finish => MaterialKind::Finish,
    }
}

/// What the server keeps itself, or is only a part's.
const NOT_SENT: [&str; 6] = ["id", "name", "from", "imported", "revision", "folder"];

fn to_send(s: &Saving) -> Result<SaveMaterial, cad_words::Text> {
    let said = |e: String| cad_words::Text::verbatim(e);
    let mut entry = match &s.entry {
        Entry::Material(m) => serde_json::to_value(m),
        Entry::Finish(f) => serde_json::to_value(f),
    }
    .map_err(|e| said(e.to_string()))?;
    if let Some(o) = entry.as_object_mut() {
        o.retain(|k, _| !NOT_SENT.contains(&k.as_str()));
    }
    let params = SaveMaterial {
        id: MaterialId(uuid::Uuid::parse_str(s.entry.id()).map_err(|e| said(e.to_string()))?),
        based_on: s.based_on,
        body: MaterialBody {
            kind: protocol_kind(s.entry.kind()),
            name: s.entry.name().to_owned(),
            entry,
        },
    };
    params.body.check().map_err(crate::pdm_state::imbrex_said)?;
    Ok(params)
}

/// One of the organisation's as the library has it; none where this app cannot
/// read it.
pub fn entry_of(t: &SharedMaterial) -> Option<Entry> {
    let mut v = t.body.entry.clone();
    let o = v.as_object_mut()?;
    o.insert("id".into(), json!(t.id.0.to_string()));
    o.insert("name".into(), json!(t.body.name));
    o.insert("revision".into(), json!(t.revision));
    let read = match t.body.kind {
        MaterialKind::Material => serde_json::from_value::<Material>(v).map(Entry::Material),
        MaterialKind::Finish => serde_json::from_value::<Finish>(v).map(Entry::Finish),
    };
    read.map_err(|e| log::warn!("the organisation's {} was not read: {e}", t.body.name))
        .ok()
}

impl OpenDocument {
    /// The materials and finishes the document refers to: its bodies', its
    /// own, in every configuration, and those its display states set.
    pub fn looks_used(&self) -> Vec<(LookKind, String)> {
        let part = self.state.part.as_ref();
        let bodies = self.bodies().iter();
        let mut out: Vec<(LookKind, String)> = bodies
            .clone()
            .filter_map(|b| b.material.clone())
            .chain(part.and_then(|p| p.material.clone()))
            // the configurations not showing too
            .chain(
                part.into_iter()
                    .flat_map(|p| p.configuration_materials.iter().cloned()),
            )
            .map(|m| (LookKind::Material, m))
            .collect();
        out.extend(
            bodies
                .filter_map(|b| b.finish.clone())
                .chain(self.display.finishes_set().map(str::to_owned))
                .map(|f| (LookKind::Finish, f)),
        );
        out.sort();
        out.dedup();
        out
    }

    /// The app's own entries the lists leave out, as the library has one of
    /// that name in their place: all but those the document
    /// uses, and a material with a version still listed.
    pub fn stood_in(&self, kind: LookKind) -> std::collections::BTreeSet<String> {
        let mut out = self.app_library.stood_in(kind);
        if out.is_empty() {
            return out;
        }
        let lib = self.library();
        for (k, r) in self.looks_used() {
            if k == kind
                && let Some(id) = lib.id_of(k, &r)
            {
                out.remove(id);
            }
        }
        if kind == LookKind::Material {
            let listed = |id: &String| {
                let mut versions = self.app_library.versions_of(id).into_iter();
                versions.any(|v| Library::is_builtin(kind, &v.id) && !out.contains(&v.id))
            };
            let kept: Vec<String> = out.iter().filter(|id| listed(id)).cloned().collect();
            out.retain(|id| !kept.contains(id));
        }
        out
    }

    /// The app's library was `was` and is `app` now. What the document uses
    /// that is not there as it was stays its own, so it looks and weighs as it
    /// did.
    pub fn library_moved(&mut self, was: &Library, app: &Rc<Library>) {
        for (kind, r) in self.looks_used() {
            if let Some(id) = was.id_of(kind, &r)
                && !self.own_looks.holds(kind, id)
                && app.moved_on(was, kind, id)
            {
                self.own_looks.take_copy(was, kind, id);
            }
        }
        self.take_library(app);
    }
}

impl AppState {
    /// The organisation's name while Imbrex is on and someone is signed in.
    pub fn library_org(&self) -> Option<&str> {
        self.library_shows_org()
            .then(|| self.pdm.org_name())
            .flatten()
    }

    /// The entry the part's `id` is in the library, by its id there: itself, or
    /// the one it was copied from; none, only the part has it.
    pub fn look_in_library(&self, own: &Library, kind: LookKind, id: &str) -> Option<String> {
        match own.holds(kind, id) {
            true => own.reverts_to(&self.library, kind, id),
            false => self.library.holds(kind, id).then(|| id.to_owned()),
        }
    }

    /// Where the entry `id` can be saved: one of the part's own, or of
    /// the app's, to the user's library, and by an admin to the
    /// organisation's; one of the user's library to the organisation's.
    pub fn look_choices_to_save(&self, own: &Library, kind: LookKind, id: &str) -> Vec<Choice> {
        let app = &self.library;
        let org = self.library_org().filter(|_| self.pdm.org_admin());
        // one of the app's own, unless the library has one of its name
        let cads = !own.holds(kind, id) && Library::is_builtin(kind, id);
        if cads && app.stood_in(kind).contains(id) {
            return vec![];
        }
        if !own.holds(kind, id) && !cads {
            let mine = app.shelf_of(kind, id) == Some(Shelf::Mine);
            return org
                .filter(|_| mine)
                .map(|org| Choice {
                    to: Shelf::Organisation,
                    update: false,
                    label: words::move_to_org(&org).to_string(),
                })
                .into_iter()
                .collect();
        }
        // an older one of the library's, or its copy that was saved there
        if !cads && (app.holds(kind, id) || own.as_copied(app, kind, id)) {
            return vec![];
        }
        let update = |to| app.updates(own, kind, id, to).is_some();
        let mine = update(Shelf::Mine);
        let label = match (self.library_org().is_some(), mine) {
            (false, false) => words::SAVE_TO_LIBRARY,
            (false, true) => words::UPDATE_IN_LIBRARY,
            (true, false) => words::SAVE_TO_MY_LIBRARY,
            (true, true) => words::UPDATE_IN_MY_LIBRARY,
        };
        let mut out = vec![Choice {
            to: Shelf::Mine,
            update: mine,
            label: label.text().to_owned(),
        }];
        if let Some(org) = org {
            let update = update(Shelf::Organisation);
            out.push(Choice {
                to: Shelf::Organisation,
                update,
                label: match update {
                    true => words::update_in_org(&org).to_string(),
                    false => words::save_to_org(&org).to_string(),
                },
            });
        }
        out
    }

    /// `look.save_to_library {"kind", "name", "to"?: "mine" |
    /// "organisation"}`: the entry, else the one selected, into a library.
    pub(crate) fn look_save(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let to = match args.get("to").and_then(Value::as_str) {
            Some("organisation") => Shelf::Organisation,
            _ => Shelf::Mine,
        };
        let d = self.active().ok_or(words::OPEN_A_PART_FIRST)?;
        let doc = d.id;
        let named = args.get("name").and_then(Value::as_str);
        let kind = args
            .get("kind")
            .and_then(Value::as_str)
            .and_then(LookKind::parse);
        let (kind, id) = match (kind, named) {
            (Some(k), Some(n)) => (k, d.look_typed(k, n)?),
            _ => d
                .pane
                .look_selected
                .clone()
                .ok_or(words::SELECT_ONE_TO_SAVE)?,
        };
        if !d.library().holds(kind, &id) {
            return Err(cad_words::ui::part_state::no_noun_called_name(
                &id,
                &kind.noun(),
            ));
        }
        let own = d.own_looks.clone();
        if !self
            .look_choices_to_save(&own, kind, &id)
            .iter()
            .any(|c| c.to == to)
        {
            return Err(match to {
                Shelf::Organisation if self.library_org().is_none() => {
                    words::SIGN_IN_TO_IMBREX_FIRST.into()
                }
                Shelf::Organisation if !self.pdm.org_admin() => {
                    words::ONLY_AN_ADMIN_SAVES_TO_THE.into()
                }
                _ => words::IT_IS_IN_THE_LIBRARY_ALREADY.into(),
            });
        }
        self.save_looks(Some(doc), &own, kind, &id, to)
    }

    /// The entry `id` of `own`, or of the user's library, saved to `to`.
    /// `doc`: the document it is saved from.
    pub(crate) fn save_looks(
        &mut self,
        doc: Option<DocId>,
        own: &Library,
        kind: LookKind,
        id: &str,
        to: Shelf,
    ) -> Result<(), cad_words::Text> {
        let saving = self
            .library
            .saving(own, kind, id, to)
            .map_err(|e| e.text())?;
        let saved = saving.iter().find(|s| s.was == id).map(|s| &s.entry);
        let name = saved.map(|e| e.name().to_owned()).unwrap_or_default();
        // one of the app's own is another there: that one is shown
        let there = saved
            .filter(|_| Library::is_builtin(kind, id) && !own.holds(kind, id))
            .map(|e| e.id().to_owned());
        if to == Shelf::Mine {
            let mut lib = (*self.library).clone();
            for s in &saving {
                lib.put(s.entry.clone());
            }
            self.set_library(lib);
            self.show_saved(doc, kind, id, there.as_deref());
            self.say_status(words::name_is_in_your_library(&name), false);
            return Ok(());
        }
        let params = saving.iter().map(to_send).collect::<Result<Vec<_>, _>>()?;
        let (id, asked) = (id.to_owned(), id.to_owned());
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(words::SIGN_IN_TO_IMBREX_FIRST.into());
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    // a material before its versions: what was saved before one
                    // is refused stays saved
                    let (mut done, mut failed) = (vec![], None);
                    for p in &params {
                        match c.call::<SaveMaterialMethod>(p).await {
                            Ok(s) => done.push(s),
                            Err(e) => {
                                failed = Some(e);
                                break;
                            }
                        }
                    }
                    Box::new(move |s: &mut AppState| {
                        // the entry's own, not its versions' saved after it
                        let revision = done
                            .iter()
                            .find(|t| t.body.name == name)
                            .or(done.last())
                            .map(|t| t.revision);
                        for t in done {
                            let list = &mut s.pdm.materials;
                            match list.iter_mut().find(|x| x.id == t.id) {
                                Some(x) => *x = t,
                                None => list.push(t),
                            }
                        }
                        s.take_shared_materials();
                        s.show_saved(doc, kind, &id, there.as_deref());
                        s.look_edit_saved(&id, failed.is_none());
                        match (failed, revision) {
                            (Some(e), _) => {
                                let what = match kind {
                                    LookKind::Material => words::THE_MATERIAL_COULD_NOT_BE_SAVED,
                                    LookKind::Finish => words::THE_FINISH_COULD_NOT_BE_SAVED,
                                };
                                s.pdm_action_failed(what, e)
                            }
                            (None, Some(n)) => {
                                let org = s.library_org().unwrap_or_default().to_owned();
                                s.say_status(words::name_is_revision_in_org(&name, &org, &n), false)
                            }
                            (None, None) => {}
                        }
                    }) as crate::pdm_worker::Apply
                })
            },
            move |s| {
                s.look_edit_saved(&asked, false);
                s.say_status(s.pdm.away(), true)
            },
        );
        Ok(())
    }

    /// The entry `id`, saved from the document `doc`, shown where it is now,
    /// if it is the one selected there. `there`: its id in the library, where
    /// that is another.
    fn show_saved(&mut self, doc: Option<DocId>, kind: LookKind, id: &str, there: Option<&str>) {
        let selected = self
            .active()
            .filter(|d| Some(d.id) == doc)
            .and_then(|d| d.pane.look_selected.as_ref());
        if selected.is_some_and(|s| s.0 == kind && s.1 == id) {
            let there = there.filter(|t| self.library.holds(kind, t));
            self.show_look(kind, there.unwrap_or(id));
        }
    }

    /// The organisation's list as last read, in the library.
    pub(crate) fn take_shared_materials(&mut self) {
        let shared = match self.library_org() {
            Some(_) => self.pdm.materials.iter().filter_map(entry_of).collect(),
            None => vec![],
        };
        let lib = self.library.with_shared(shared);
        if lib != *self.library {
            self.set_library(lib);
        }
    }

    /// Signed out, or Imbrex off: the organisation's leave the library. A part
    /// keeps those it uses.
    pub(crate) fn pdm_materials_off(&mut self) {
        self.pdm.materials.clear();
        let lib = self.library.with_shared(vec![]);
        if lib != *self.library {
            self.set_library(lib);
        }
    }

    /// What the organisation's materials and finishes are now.
    pub(crate) fn pdm_load_materials(&mut self) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            |c| {
                Box::pin(async move {
                    let r = c.call::<ListMaterials>(&NoParams {}).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(list) => {
                            s.pdm.materials = list;
                            s.take_shared_materials();
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |_| {},
        );
    }

    /// The Library's Move to the organisation, of the entry `id` of the
    /// user's.
    pub(crate) fn share_look(&mut self, kind: LookKind, id: &str) -> Result<(), cad_words::Text> {
        let own = Library::default();
        if self.look_choices_to_save(&own, kind, id).is_empty() {
            return Err(words::ONLY_AN_ADMIN_SAVES_TO_THE.into());
        }
        self.save_looks(None, &own, kind, id, Shelf::Organisation)
    }

    /// A copy of one of the organisation's in the user's library, under a name
    /// none there has.
    pub(crate) fn copy_look_to_mine(
        &mut self,
        kind: LookKind,
        id: &str,
    ) -> Result<(), cad_words::Text> {
        let mut lib = (*self.library).clone();
        let mut own = Library::default();
        if !own.take_copy(&lib, kind, id) {
            return Err(words::IT_IS_NO_LONGER_IN_THE.into());
        }
        let placed = lib.categories_of(kind, id).unwrap_or_default().to_vec();
        let made = own.fork(kind, id).unwrap_or_default();
        let name = lib.free_name(kind, own.name_of(kind, &made).unwrap_or_default());
        let Some(mut entry) = own.entry(kind, &made) else {
            return Err(words::IT_IS_NO_LONGER_IN_THE.into());
        };
        match &mut entry {
            Entry::Material(m) => {
                (m.name, m.from, m.revision, m.categories) = (name.clone(), None, None, placed)
            }
            Entry::Finish(f) => {
                (f.name, f.from, f.revision, f.categories) = (name.clone(), None, None, placed)
            }
        }
        lib.put(entry);
        self.set_library(lib);
        self.say_status(words::name_is_in_your_library(&name), false);
        Ok(())
    }

    /// One of the user's out of their library. Parts keep the copies they
    /// have.
    pub(crate) fn forget_look(&mut self, kind: LookKind, id: &str) -> Result<(), cad_words::Text> {
        let mut lib = (*self.library).clone();
        if lib.shelf_of(kind, id) != Some(Shelf::Mine) || !lib.take_out(kind, id) {
            return Err(words::IT_IS_NO_LONGER_IN_THE.into());
        }
        self.set_library(lib);
        Ok(())
    }

    /// One of the organisation's deleted, once asked.
    pub(crate) fn delete_shared_look_now(&mut self, id: &str) -> Result<(), cad_words::Text> {
        let material = MaterialId(
            uuid::Uuid::parse_str(id).map_err(|e| cad_words::Text::verbatim(e.to_string()))?,
        );
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(words::SIGN_IN_TO_IMBREX_FIRST.into());
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r = c.call::<DeleteMaterial>(&OnMaterial { material }).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(_) => {
                            s.pdm.materials.retain(|t| t.id != material);
                            s.take_shared_materials();
                        }
                        Err(e) => {
                            let of = s.pdm.materials.iter().find(|t| t.id == material);
                            let what = match of.map(|t| t.body.kind) {
                                Some(MaterialKind::Finish) => {
                                    words::THE_FINISH_COULD_NOT_BE_DELETED
                                }
                                _ => words::THE_MATERIAL_COULD_NOT_BE_DELETED,
                            };
                            s.pdm_action_failed(what, e)
                        }
                    }) as crate::pdm_worker::Apply
                })
            },
            |s| s.say_status(s.pdm.away(), true),
        );
        Ok(())
    }
}
