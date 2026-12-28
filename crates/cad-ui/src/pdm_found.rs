//! Parts whose files went to Imbrex, found there by their documents' uids.
//! A file added to Imbrex leaves its folder, so an assembly or a drawing on
//! disk that used it misses the part: each part missing with a uid, at any
//! depth, is asked of Imbrex (`items.by_uid`), the version its file became
//! fetched into the cache, and the assembly's engine told where it is
//! (`assembly.found_parts`), or the drawing's model located there. Opening
//! never makes a document unsaved: the new link is written at its next
//! save. Asked as an assembly or a drawing opens and when Imbrex is online
//! again.
//!
//! A part Imbrex holds no item for (a server cleared, its
//! cache copy cleared too) is looked for by uid where the Adds moved files
//! (`pdm_moved`), its file used from there and said so.
//!
//! The Add's tree asks the same of its new rows' files as it opens: a file Imbrex holds already (one whose Add did not
//! move it, or put back) is that item, and what uses it is pointed at the
//! version its file became, never adding it twice.

use crate::app_state::AppState;
use crate::drawing_edit::DrawingId;
use crate::pdm_worker::Apply;
use cad_brand::PDM;
use cad_core::assembly::InnerComponent;
use cad_core::ids::DocId;
use cad_drawing::model::ModelId;
use cad_words::few_names_text;
use cad_words::ui::pdm_found as words;
use futures::FutureExt as _;
use pdm_protocol::ItemId;
use pdm_protocol::methods::{ItemsByUid, LIST_PAGE, Uids};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// What was asked of Imbrex by uid, and what it said.
#[derive(Default)]
pub struct Found {
    /// Each uid found: the file in the cache of the version its file
    /// became.
    pub files: BTreeMap<String, PathBuf>,
    /// Asked, and no item the user may see: not asked again until Imbrex
    /// is online again.
    pub none: BTreeSet<String>,
    /// Asked, the answer not back yet.
    pub asking: BTreeSet<String>,
    /// A drawing's models not found whose uid is asked: said once the
    /// answer is back, if still not found. The drawing, its name, the
    /// model, its part's uid, and what is said of it.
    pub drawings: Vec<Waiting>,
    /// Assemblies just opened missing parts whose uids are asked: their
    /// toast names what Imbrex did not find, once it answers.
    pub assemblies: Vec<DocId>,
    /// Files on this computer Imbrex holds already, as it said by their
    /// uids for an Add's tree.
    pub went: Vec<Went>,
    /// The files whose uids a tree asked, each once.
    pub files_asked: BTreeSet<PathBuf>,
}

/// A file on this computer that is an item in Imbrex already.
#[derive(Clone, Debug)]
pub struct Went {
    pub file: PathBuf,
    pub item: ItemId,
    /// The version its file became, in the cache.
    pub copy: PathBuf,
    pub number: Option<String>,
}

/// A drawing's model not found, waiting for Imbrex's answer.
pub struct Waiting {
    pub drawing: DrawingId,
    pub name: String,
    pub model: ModelId,
    pub uid: String,
    pub said: cad_words::Text,
}

/// The uids of the parts missing inside `inner`, a sub-assembly's.
fn inner_missing(inner: &[InnerComponent], out: &mut BTreeSet<String>) {
    for c in inner {
        if c.part.missing
            && let Some(u) = &c.part.uid
        {
            out.insert(u.clone());
        }
        if let Some(sub) = &c.sub {
            inner_missing(sub, out);
        }
    }
}

/// The uids of the parts the assembly `d` misses, at any depth.
fn missing_of(d: &crate::app_state::OpenDocument) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Some(a) = &d.state.assembly else {
        return out;
    };
    for c in &a.components {
        if c.part.missing
            && let Some(u) = &c.part.uid
        {
            out.insert(u.clone());
        }
        if let Some(sub) = &c.sub {
            inner_missing(sub, &mut out);
        }
    }
    out
}

/// The files the Adds moved (`pdm_moved`) that are documents of `uids`,
/// by uid: what is used of a part Imbrex holds no item
/// for. Of two of one uid, the one moved last. Off the UI thread: each file's
/// manifest is read.
fn kept_by_uid(root: &std::path::Path, uids: &BTreeSet<String>) -> BTreeMap<String, PathBuf> {
    let mut out: BTreeMap<String, (std::time::SystemTime, PathBuf)> = BTreeMap::new();
    let Ok(dirs) = std::fs::read_dir(root) else {
        return BTreeMap::new();
    };
    for dir in dirs.flatten() {
        let Ok(files) = std::fs::read_dir(dir.path()) else {
            continue;
        };
        for f in files.flatten() {
            let path = f.path();
            if !path.is_file() {
                continue;
            }
            let Some(uid) = crate::pdm_docs::document_uid(&path).filter(|u| uids.contains(u))
            else {
                continue;
            };
            let when = f
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            if out.get(&uid).is_none_or(|(w, _)| *w < when) {
                out.insert(uid, (when, path));
            }
        }
    }
    out.into_iter().map(|(u, (_, p))| (u, p)).collect()
}

/// Which items hold these documents' `uids`, asked a page of [`LIST_PAGE`]
/// at a time: the server answers no more in one call, and a big assembly's
/// parts or a tree's files can be more.
async fn items_by_uid(
    c: &crate::pdm_link::Link,
    uids: Vec<String>,
) -> crate::pdm_link::Result<Vec<pdm_protocol::ByUid>> {
    let mut out = Vec::new();
    for page in uids.chunks(LIST_PAGE) {
        let uids = page.to_vec();
        out.extend(c.call::<ItemsByUid>(&Uids { uids }).await?);
    }
    Ok(out)
}

impl AppState {
    /// Asks Imbrex where the parts the open assemblies and drawings miss
    /// are, those not asked yet; those found before are told at once.
    pub(crate) fn pdm_find_moved(&mut self) {
        let mut missing: BTreeSet<String> = self.documents.iter().flat_map(missing_of).collect();
        missing.extend(self.pdm.found.drawings.iter().map(|w| w.uid.clone()));
        if missing.is_empty() {
            return;
        }
        let known: BTreeMap<String, PathBuf> = missing
            .iter()
            .filter_map(|u| Some((u.clone(), self.pdm.found.files.get(u)?.clone())))
            .collect();
        if !known.is_empty() {
            self.pdm_tell_found(&known);
        }
        let f = &self.pdm.found;
        // a drawing's model whose uid Imbrex said already it does not
        // hold: said now, never left waiting for an answer that will not
        // come
        let none: Vec<String> = f
            .drawings
            .iter()
            .map(|w| w.uid.clone())
            .filter(|u| f.none.contains(u))
            .collect();
        let ask: Vec<String> = missing
            .into_iter()
            .filter(|u| !known.contains_key(u) && !f.none.contains(u) && !f.asking.contains(u))
            .collect();
        if !none.is_empty() {
            self.pdm_say_lost(&none);
        }
        if ask.is_empty() {
            return;
        }
        if !self.pdm.online() {
            // said now: nothing is asked until Imbrex is online
            self.pdm_say_lost(&ask);
            return;
        }
        self.pdm.found.asking.extend(ask.iter().cloned());
        let asked = ask.clone();
        let away = ask.clone();
        let moved_root = self.pdm_moved_root();
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client_kept(
            move |c| {
                async move {
                    let mut got: Vec<(String, PathBuf, String)> = vec![];
                    let mut failed: Option<String> = None;
                    // those Imbrex holds no item for: their files as the
                    // Adds moved them, by uid
                    let mut kept = BTreeMap::new();
                    match items_by_uid(&c, ask.clone()).await {
                        Ok(found) => {
                            let held: BTreeSet<String> =
                                found.iter().map(|b| b.uid.clone()).collect();
                            for b in found {
                                match c.open(b.item.id, b.version).await {
                                    Ok(path) => got.push((b.uid, path, b.item.title)),
                                    Err(e) => failed = Some(e.to_string()),
                                }
                            }
                            let none: BTreeSet<String> =
                                ask.into_iter().filter(|u| !held.contains(u)).collect();
                            if !none.is_empty() {
                                kept = tokio::task::spawn_blocking(move || {
                                    kept_by_uid(&moved_root, &none)
                                })
                                .await
                                .unwrap_or_default();
                            }
                        }
                        Err(e) => failed = Some(e.to_string()),
                    }
                    Box::new(move |s: &mut AppState| s.pdm_moved_found(asked, got, failed, kept))
                        as Apply
                }
                .boxed()
            },
            move |s| {
                for u in &away {
                    s.pdm.found.asking.remove(u);
                }
                s.pdm_say_lost(&away);
                s.pdm_say_assemblies();
            },
        );
    }

    /// The assemblies whose toast waited for Imbrex's answer: said now,
    /// those whose parts are all answered.
    fn pdm_say_assemblies(&mut self) {
        let asking = &self.pdm.found.asking;
        let (now, still): (Vec<DocId>, Vec<DocId>) =
            self.pdm.found.assemblies.iter().partition(|doc| {
                self.documents
                    .iter()
                    .find(|d| d.id == **doc)
                    .is_none_or(|d| missing_of(d).is_disjoint(asking))
            });
        self.pdm.found.assemblies = still;
        for doc in now {
            self.missing_parts_said(doc, false);
        }
    }

    /// Imbrex's answer: what it found is told where it is missing; what it
    /// is not is missing for good (until Imbrex is online again), and a
    /// drawing's model waiting for it said not found.
    fn pdm_moved_found(
        &mut self,
        asked: Vec<String>,
        got: Vec<(String, PathBuf, String)>,
        failed: Option<String>,
        kept: BTreeMap<String, PathBuf>,
    ) {
        for u in &asked {
            self.pdm.found.asking.remove(u);
        }
        if let Some(why) = &failed {
            log::warn!("{PDM}: parts whose files moved were not all found: {why}");
        }
        let mut found = BTreeMap::new();
        let mut titles = vec![];
        for (uid, path, title) in got {
            self.pdm.found.files.insert(uid.clone(), path.clone());
            found.insert(uid, path);
            titles.push(title);
        }
        if failed.is_none() {
            for u in asked.iter().filter(|u| !found.contains_key(*u)) {
                self.pdm.found.none.insert(u.clone());
            }
        }
        if !found.is_empty() {
            self.pdm_tell_found(&found);
            self.say_status(words::names_found_in_imbrex(few_names_text(&titles)), false);
        }
        // what Imbrex holds no item for, used from where its Add moved its
        // file, and said where the user looks
        let kept: BTreeMap<String, PathBuf> = kept
            .into_iter()
            .filter(|(u, _)| !found.contains_key(u))
            .collect();
        if !kept.is_empty() {
            for (uid, path) in &kept {
                self.pdm.found.files.insert(uid.clone(), path.clone());
                found.insert(uid.clone(), path.clone());
            }
            self.pdm_tell_found(&kept);
            let names: Vec<String> = kept
                .values()
                .map(|p| {
                    p.file_stem()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                })
                .collect();
            let place = crate::pdm_moved::place();
            let (title, said) = match names.as_slice() {
                [one] => (
                    words::imbrex_no_longer_has_name(one),
                    words::its_file_is_used_instead_from(&place),
                ),
                many => (
                    words::imbrex_no_longer_has_count_parts(many.len()),
                    words::names_their_files_are_used_instead(few_names_text(many), &place),
                ),
            };
            // found and used: said as done, with what to do
            self.toast(true, title, Some(said), None);
        }
        let lost: Vec<String> = asked
            .into_iter()
            .filter(|u| !found.contains_key(u))
            .collect();
        self.pdm_say_lost(&lost);
        self.pdm_say_assemblies();
    }

    /// Tells each open assembly missing one of `found` where it is, and
    /// locates each drawing's model waiting for one there.
    fn pdm_tell_found(&mut self, found: &BTreeMap<String, PathBuf>) {
        let users: Vec<DocId> = self
            .documents
            .iter()
            .filter(|d| missing_of(d).iter().any(|u| found.contains_key(u)))
            .map(|d| d.id)
            .collect();
        for asm in users {
            // a sub-assembly's mesh is drawn again with the part found
            // inside it: its own file did not change, so its mesh would
            // be taken as up to date, drawn without the part
            if let Some(d) = self.documents.iter_mut().find(|d| d.id == asm)
                && let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_mut())
            {
                for c in &a.components {
                    let mut has = c.part.uid.as_ref().is_some_and(|u| found.contains_key(u));
                    if let Some(sub) = &c.sub {
                        cad_core::assembly::visit_inner(sub, &mut |i| {
                            has |= i.part.uid.as_ref().is_some_and(|u| found.contains_key(u));
                        });
                    }
                    if has {
                        v.stale.insert(crate::assembly_edit::mesh_key(c));
                    }
                }
            }
            let found = found.clone();
            let was = self.worker.lane;
            self.worker.lane = crate::engines::engine_of(asm);
            self.assembly_job(
                asm,
                cad_words::ui::assembly_state::UPDATE_THE_ASSEMBLY,
                cad_words::ui::assembly_state::UPDATING_THE_ASSEMBLY.text(),
                move |k| {
                    crate::app_state::block(async {
                        k.assembly_found_parts(asm, found).await?;
                        k.assembly_update(asm).await
                    })
                },
            );
            self.worker.lane = was;
        }
        let (now, still): (Vec<Waiting>, Vec<Waiting>) =
            std::mem::take(&mut self.pdm.found.drawings)
                .into_iter()
                .partition(|w| found.contains_key(&w.uid));
        self.pdm.found.drawings = still;
        for w in now {
            let path = found[&w.uid].display().to_string();
            self.files.found_models.insert((w.drawing, w.model));
            let r = self.locate_model(&json!({
                "drawing": w.drawing.0,
                "model": w.model.0,
                "path": path,
            }));
            if let Err(e) = r {
                self.files.found_models.remove(&(w.drawing, w.model));
                self.say_status(e, true);
            }
        }
    }

    /// The drawings' models waiting for these uids, not found: said as a
    /// drawing's open says a part it did not find.
    fn pdm_say_lost(&mut self, uids: &[String]) {
        let (lost, still): (Vec<Waiting>, Vec<Waiting>) =
            std::mem::take(&mut self.pdm.found.drawings)
                .into_iter()
                .partition(|w| uids.contains(&w.uid));
        self.pdm.found.drawings = still;
        let mut by: BTreeMap<(u32, String), Vec<cad_words::Text>> = BTreeMap::new();
        for w in lost {
            by.entry((w.drawing.0, w.name)).or_default().push(w.said);
        }
        for ((_, name), said) in by {
            let said = said
                .into_iter()
                .reduce(cad_words::app::reasons)
                .unwrap_or_default();
            self.toast(
                false,
                words::name_a_part_was_not_found(&name),
                Some(words::said_its_views_wait_for_it(said)),
                None,
            );
        }
    }
}

impl AppState {
    /// What Imbrex says `file` is already, if it holds it.
    pub(crate) fn pdm_went(&self, file: &std::path::Path) -> Option<&Went> {
        self.pdm
            .found
            .went
            .iter()
            .find(|w| crate::files::same_path(&w.file, file))
    }

    /// The tree's new rows' files asked of Imbrex by their uids, each once
    /// (read off the UI thread); the tree read again with what it holds.
    pub(crate) fn pdm_tree_check_uids(&mut self) {
        use crate::pdm_tree::{Goes, State};
        let Some(t) = self.pdm.tree.as_ref() else {
            return;
        };
        let asked = &self.pdm.found.files_asked;
        let files: Vec<PathBuf> = t
            .items
            .iter()
            .filter(|it| matches!(it.goes, Goes::New) && it.state == State::Pending)
            .filter_map(|it| it.file.clone())
            .filter(|f| !asked.contains(f))
            .collect();
        if files.is_empty() || !self.pdm.online() {
            return;
        }
        self.pdm.found.files_asked.extend(files.iter().cloned());
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let uids: Vec<(PathBuf, String)> = files
                        .iter()
                        .filter_map(|f| Some((f.clone(), crate::pdm_docs::document_uid(f)?)))
                        .collect();
                    let mut went: Vec<Went> = vec![];
                    let mut failed: Option<String> = None;
                    if !uids.is_empty() {
                        let ask: Vec<String> = uids.iter().map(|(_, u)| u.clone()).collect();
                        match items_by_uid(&c, ask).await {
                            Ok(found) => {
                                for b in found {
                                    let copy = match c.open(b.item.id, b.version).await {
                                        Ok(copy) => copy,
                                        Err(e) => {
                                            failed = Some(e.to_string());
                                            continue;
                                        }
                                    };
                                    for (f, _) in uids.iter().filter(|(_, u)| *u == b.uid) {
                                        went.push(Went {
                                            file: f.clone(),
                                            item: b.item.id,
                                            copy: copy.clone(),
                                            number: b.item.part_number.clone(),
                                        });
                                    }
                                }
                            }
                            Err(e) => failed = Some(e.to_string()),
                        }
                    }
                    Box::new(move |s: &mut AppState| s.pdm_tree_went(files, went, failed)) as Apply
                })
            },
            |_| {},
        );
    }

    /// Imbrex's answer for the tree: what it holds kept, and the tree read
    /// again with it; a failed ask asked again at the next read.
    fn pdm_tree_went(&mut self, files: Vec<PathBuf>, went: Vec<Went>, failed: Option<String>) {
        if let Some(why) = failed {
            log::warn!("{PDM}: which of the tree's files are items already was not read: {why}");
            for f in &files {
                self.pdm.found.files_asked.remove(f);
            }
        }
        if went.is_empty() {
            return;
        }
        for w in went {
            if self.pdm_went(&w.file).is_none() {
                self.pdm.found.went.push(w);
            }
        }
        // read again, though what it is read from did not change
        if let Some(t) = self.pdm.tree.as_mut() {
            t.read_from.clear();
        }
        self.pdm_tree_reread();
    }
}
