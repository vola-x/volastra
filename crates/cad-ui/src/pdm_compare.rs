//! Comparing two versions of an item: which two, the
//! view's Simple or Detailed, and each version described by the engine
//! from its file (`pdm_diff`). The item page shows it in place of
//! the version's details; the version selected in the graph is the newer
//! side, the one compared with is picked beside it (or ⌥-clicked).
//! A version is read from what its commit kept beside its file
//! (`features.json`, `pdm_diff::Facts`), a small file; one committed
//! before that has its file opened in the engine off the UI thread and
//! closed again, unless it was open already. Versions never change, so
//! what was read is kept for the session. No GPUI.

use crate::app_state::{AppState, KernelReply, block, human_text};
use crate::busy::Task;
use crate::pdm_diff::{Description, Diff, Facts, diff};
use crate::pdm_diff_assembly::Used;
use crate::pdm_script_diff::{ScriptDiff, script_diff};
use crate::pdm_view::Page;
use crate::pdm_worker::Apply;
use cad_core::document::FeatureKind;
use cad_core::ids::{DocId, ObjectName};
use cad_core::materials::Library;
use cad_core::units::Units;
use cad_words::ui::pdm_compare as words;
use futures::FutureExt as _;
use pdm_protocol::{ItemId, ItemKind, ReleaseId, VersionId};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

/// Two versions being compared, on their item's page.
#[derive(Clone, Debug)]
pub struct Compare {
    pub item: ItemId,
    /// The version compared with (the older, usually); the newer side is
    /// the one selected on the page.
    pub from: VersionId,
    pub detailed: bool,
    /// What changed between the two, once both are read.
    pub diff: Option<((VersionId, VersionId), Rc<Diff>)>,
}

/// What is known of a version's features.
#[derive(Clone, Debug)]
pub enum Described {
    Reading,
    Read(Rc<Description>),
    /// A drawing: its properties compare, what is on its sheets not (yet).
    NotAPart,
    /// An algorithmic part's script: its versions
    /// compare as text.
    Script(Rc<str>),
    Failed(cad_words::Text),
}

/// The versions read this session.
#[derive(Default)]
pub struct Compared {
    pub versions: HashMap<VersionId, Described>,
    /// Features added, changed and removed from one version to another,
    /// once both are read: each release against the one before, for the
    /// Releases view's rows.
    pub counts: HashMap<(VersionId, VersionId), (usize, usize, usize)>,
    /// What changed from one version to another, for Review's pane and the
    /// Release dialog's rows, once both are
    /// read; worked out once.
    pub changes: HashMap<(VersionId, VersionId), Rc<Diff>>,
    /// Pairs asked for whose versions are still being read.
    wanted: Vec<(VersionId, VersionId)>,
    /// Working copies read as they stand now, for their Commit dialog: one
    /// opened with work saved since its version, whose undo history here
    /// does not reach back to it (`pdm_want_working`).
    pub working: HashMap<DocId, Described>,
    /// What changed from such a working copy's version to it, once both
    /// are read; worked out once each time its dialog opens.
    pub working_changes: HashMap<DocId, Rc<Diff>>,
    /// What changed from one version of an algorithmic part's script to
    /// another, line by line, once both are read.
    pub scripts: HashMap<(VersionId, VersionId), Rc<ScriptDiff>>,
    /// Those being worked out, off the UI thread.
    scripts_asked: Vec<(VersionId, VersionId)>,
}

impl AppState {
    /// `pdm.compare_versions {item?, versions?: [from, to] or [to],
    /// open?}`: the two side by side on the item's page (ids, or numbers
    /// from a script); one named, or none (the version selected there, else
    /// the open document's), with the one before it: the release before,
    /// when a release of it was picked in the Releases view, else the version it came from. `open`: both
    /// opened in tabs instead.
    pub(crate) fn pdm_compare_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        if id != "pdm.compare_versions" {
            return None;
        }
        Some(self.pdm_compare_versions(args))
    }

    fn pdm_compare_versions(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let link = self.pdm_active_link();
        let on_page = match &self.pdm.view.page {
            Page::Item { item } if self.pdm.view.tab_open => Some(*item),
            _ => None,
        };
        let item = self
            .pdm_item_arg(args)
            .or(on_page)
            .or(link.as_ref().map(|l| l.item))
            .ok_or(cad_words::Text::from(words::WHICH_ITEM))?;
        let versions = args.get("versions").and_then(Value::as_array);
        let asked = versions.map_or(0, Vec::len);
        let named: Vec<VersionId> = versions
            .map(|vs| {
                vs.iter()
                    .filter_map(|v| self.version_arg(item, v))
                    .collect()
            })
            .unwrap_or_default();
        if args.get("open").and_then(Value::as_bool) == Some(true) {
            if named.len() != 2 {
                return Err(words::COMPARE_TAKES_TWO_VERSIONS.into());
            }
            for v in named {
                self.run(
                    "pdm.open_version",
                    serde_json::json!({ "item": item, "version": v }),
                );
            }
            return Ok(());
        }
        let (from, to) = match named.as_slice() {
            [a, b] => (*a, *b),
            // (one of two not found is not one named)
            [] | [_] if named.len() == asked => {
                let to = (named.first().copied())
                    .or_else(|| (self.pdm.view.version).filter(|_| on_page == Some(item)))
                    .or_else(|| link.filter(|l| l.item == item).map(|l| l.version))
                    .ok_or(cad_words::Text::from(words::PICK_A_VERSION_TO_COMPARE))?;
                // a release picked: with the release before it
                let release = self.pdm.view.release.filter(|_| on_page == Some(item));
                let before = release.and_then(|r| self.release_before(item, to, r));
                // the first version: with the one after it
                match before.or_else(|| self.version_before(item, to)) {
                    Some(from) => (from, to),
                    None => (
                        to,
                        self.version_after(item, to)
                            .ok_or(cad_words::Text::from(words::IT_IS_THE_ONLY_VERSION))?,
                    ),
                }
            }
            _ => return Err(words::COMPARE_TAKES_TWO_VERSIONS.into()),
        };
        let detailed = match args.get("detailed").and_then(Value::as_bool) {
            Some(d) => d,
            None => self.pdm.view.compare.as_ref().is_some_and(|c| c.detailed),
        };
        self.pdm_show_tab(Some(Page::Item { item }));
        let v = &mut self.pdm.view;
        v.version = Some(to);
        v.compare = Some(Compare {
            item,
            from,
            detailed,
            diff: None,
        });
        self.pdm_compare_read();
        Ok(())
    }

    /// A version named in a command: its id, or its number.
    fn version_arg(&self, item: ItemId, v: &Value) -> Option<VersionId> {
        match v {
            Value::Number(n) => {
                let n = n.as_u64()? as u32;
                self.pdm
                    .details
                    .get(&item)?
                    .versions
                    .iter()
                    .find(|x| x.number == n)
                    .map(|x| x.id)
            }
            Value::String(s) => uuid::Uuid::parse_str(s).ok().map(VersionId),
            _ => None,
        }
    }

    /// The version `v` came from, else the one numbered just before it.
    fn version_before(&self, item: ItemId, v: VersionId) -> Option<VersionId> {
        let d = self.pdm.details.get(&item)?;
        let me = d.version(v)?;
        me.parent.or_else(|| {
            d.versions
                .iter()
                .filter(|x| x.number < me.number)
                .max_by_key(|x| x.number)
                .map(|x| x.id)
        })
    }

    /// The version of the release made before `release`, a release of
    /// version `v`.
    fn release_before(&self, item: ItemId, v: VersionId, release: ReleaseId) -> Option<VersionId> {
        let d = self.pdm.details.get(&item)?;
        d.version(v)?
            .revisions
            .iter()
            .any(|r| r.release == release)
            .then(|| crate::pdm_releases::before(&d.versions, release))
            .flatten()
            .map(|r| r.version.id)
    }

    /// A release picked in the Releases view: it and the release before
    /// are read, so its row can say what changed between them.
    pub(crate) fn pdm_read_release(&mut self, release: ReleaseId) {
        let found = self.pdm.details.iter().find_map(|(item, d)| {
            let all = crate::pdm_releases::releases(&d.versions);
            let at = all.iter().position(|r| r.revision.release == release)?;
            let before = all.get(at + 1)?;
            Some((*item, all[at].version.id, before.version.id))
        });
        // an assembly's is read when it is compared: its files may be many
        let assembly = |item| {
            self.pdm
                .summary(item)
                .is_some_and(|s| s.kind == ItemKind::Assembly)
        };
        if let Some((item, v, before)) = found.filter(|f| !assembly(f.0)) {
            self.pdm_describe(item, before);
            self.pdm_describe(item, v);
            self.pdm_count_releases(v);
            // an algorithmic part's: its scripts' lines
            let algo = self
                .pdm
                .details
                .get(&item)
                .and_then(|d| d.version(v))
                .is_some_and(|x| x.manifest.algo.is_some());
            if algo {
                self.pdm_want_changes(item, before, v);
            }
        }
    }

    /// Each release of `version`'s item against the one before, counted
    /// where both are read and it is not counted yet.
    fn pdm_count_releases(&mut self, version: VersionId) {
        let Some(d) = self
            .pdm
            .details
            .values()
            .find(|d| d.version(version).is_some())
        else {
            return;
        };
        let known = |v: VersionId| match self.pdm.compared.versions.get(&v) {
            Some(Described::Read(d)) => Some(d.clone()),
            _ => None,
        };
        let all = crate::pdm_releases::releases(&d.versions);
        let mut found = Vec::new();
        for pair in all.windows(2) {
            let key = (pair[1].version.id, pair[0].version.id);
            if self.pdm.compared.counts.contains_key(&key) {
                continue;
            }
            if let (Some(a), Some(b)) = (known(key.0), known(key.1)) {
                found.push((key, diff(&a, &b).counts()));
            }
        }
        self.pdm.compared.counts.extend(found);
    }

    /// What changed in `item` from `from` to `to`, read (from what the
    /// versions' commits kept, so at once) and worked out once, into
    /// `Compared::changes`: Review's pane and the Release dialog's rows.
    pub(crate) fn pdm_want_changes(&mut self, item: ItemId, from: VersionId, to: VersionId) {
        if from == to || self.pdm.compared.changes.contains_key(&(from, to)) {
            return;
        }
        let c = &mut self.pdm.compared;
        if !c.wanted.contains(&(from, to)) {
            c.wanted.push((from, to));
        }
        self.pdm_describe(item, from);
        self.pdm_describe(item, to);
        self.pdm_fill_changes();
    }

    /// Works out what changed for each pair asked for whose versions are
    /// both read now.
    fn pdm_fill_changes(&mut self) {
        // an algorithmic part's: its scripts, line by line
        let scripts: Vec<(VersionId, VersionId)> = {
            let c = &self.pdm.compared;
            let script = |v: &VersionId| matches!(c.versions.get(v), Some(Described::Script(_)));
            c.wanted
                .iter()
                .filter(|(a, b)| script(a) && script(b))
                .copied()
                .collect()
        };
        for (a, b) in scripts {
            self.pdm.compared.wanted.retain(|w| *w != (a, b));
            self.pdm_want_script_diff(a, b);
        }
        let c = &mut self.pdm.compared;
        let read = |v: &VersionId| match c.versions.get(v) {
            Some(Described::Read(d)) => Some(d.clone()),
            _ => None,
        };
        let done: Vec<_> = c
            .wanted
            .iter()
            .filter_map(|(a, b)| {
                let (x, y) = (read(a)?, read(b)?);
                Some(((*a, *b), Rc::new(diff(&x, &y))))
            })
            .collect();
        for (k, d) in done {
            c.wanted.retain(|w| *w != k);
            c.changes.insert(k, d);
        }
    }

    /// The version numbered just after `v`.
    fn version_after(&self, item: ItemId, v: VersionId) -> Option<VersionId> {
        let d = self.pdm.details.get(&item)?;
        let n = d.version(v)?.number;
        d.versions
            .iter()
            .filter(|x| x.number > n)
            .min_by_key(|x| x.number)
            .map(|x| x.id)
    }

    /// The compare's own small changes (`pdm.ui` `compare_*`): the
    /// version compared with, Simple or Detailed, swapping the two, done.
    pub(crate) fn pdm_compare_ui(
        &mut self,
        what: &str,
        args: &Value,
    ) -> Result<(), cad_words::Text> {
        let version = args
            .get("version")
            .and_then(Value::as_str)
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .map(VersionId);
        let v = &mut self.pdm.view;
        match what {
            "compare_close" => {
                v.compare = None;
                return Ok(());
            }
            "compare_from" => {
                let (Some(c), Some(id)) = (v.compare.as_mut(), version) else {
                    return Err(words::NOTHING_IS_BEING_COMPARED.into());
                };
                c.from = id;
            }
            "compare_view" => {
                let c = v
                    .compare
                    .as_mut()
                    .ok_or(cad_words::Text::from(words::NOTHING_IS_BEING_COMPARED))?;
                c.detailed = args.get("value").and_then(Value::as_str) == Some("detailed");
            }
            "compare_swap" => {
                let c = v
                    .compare
                    .as_mut()
                    .ok_or(cad_words::Text::from(words::NOTHING_IS_BEING_COMPARED))?;
                if let Some(to) = v.version {
                    v.version = Some(c.from);
                    c.from = to;
                }
            }
            _ => return Err(words::what_is_not_built_yet(&what)),
        }
        self.pdm_compare_read();
        Ok(())
    }

    /// The two versions compared, when the page shows a compare: the one
    /// compared with, then the selected one.
    pub fn pdm_compared(&self) -> Option<(ItemId, VersionId, VersionId)> {
        let v = &self.pdm.view;
        let c = v.compare.as_ref()?;
        match &v.page {
            Page::Item { item } if *item == c.item => Some((c.item, c.from, v.version?)),
            _ => None,
        }
    }

    /// Reads whichever of the two is not read yet, and what changed once
    /// both are.
    pub(crate) fn pdm_compare_read(&mut self) {
        let Some((item, from, to)) = self.pdm_compared() else {
            return;
        };
        for v in [from, to] {
            self.pdm_describe(item, v);
        }
        let script = |v: VersionId| {
            matches!(
                self.pdm.compared.versions.get(&v),
                Some(Described::Script(_))
            )
        };
        if script(from) && script(to) {
            self.pdm_want_script_diff(from, to);
        }
        let known = |v: VersionId| match self.pdm.compared.versions.get(&v) {
            Some(Described::Read(d)) => Some(d.clone()),
            _ => None,
        };
        let pair = (from, to);
        let fresh = match (known(from), known(to)) {
            (Some(a), Some(b)) => Some((pair, Rc::new(diff(&a, &b)))),
            _ => None,
        };
        if let Some(c) = self.pdm.view.compare.as_mut()
            && c.diff.as_ref().map(|d| d.0) != Some(pair)
        {
            c.diff = fresh;
        }
    }

    /// What a version holds, once a session: what its commit kept beside
    /// it, else its file from the cache (fetched if need be), opened, read
    /// and closed by the engine off the UI thread.
    pub(crate) fn pdm_describe(&mut self, item: ItemId, version: VersionId) {
        if self.pdm.compared.versions.contains_key(&version) {
            return;
        }
        let kind = self.pdm.summary(item).map(|s| s.kind);
        if kind == Some(ItemKind::Drawing) {
            self.pdm
                .compared
                .versions
                .insert(version, Described::NotAPart);
            return;
        }
        let units = self.units_of_item(item);
        // what its bodies' materials and finishes are called
        let lib = (*self.library).clone();
        // an assembly's: which version of each part it used
        let used = (kind == Some(ItemKind::Assembly))
            .then(|| self.pdm_cache_root())
            .flatten();
        // what its manifest says: features kept beside it, an algorithmic
        // part's script; asked for when its item's
        // history is not here (a component in the Release dialog)
        let known = self
            .pdm
            .details
            .get(&item)
            .and_then(|d| d.version(version))
            .map(|v| (v.manifest.features.clone(), v.manifest.algo.is_some()));
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        self.pdm
            .compared
            .versions
            .insert(version, Described::Reading);
        w.with_client(
            move |c| {
                async move {
                    let (kept, algo) = match known {
                        Some(k) => k,
                        None => c
                            .call::<pdm_protocol::methods::GetVersion>(
                                &pdm_protocol::methods::OnVersion { version },
                            )
                            .await
                            .map(|v| (v.manifest.features, v.manifest.algo.is_some()))
                            .unwrap_or((None, false)),
                    };
                    // an algorithmic part's script: read as text
                    if algo {
                        let r = match c.open(item, version).await {
                            Ok(path) => script_of(&path),
                            Err(e) => Err(crate::pdm_state::say(&e)),
                        };
                        return Box::new(move |s: &mut AppState| s.pdm_script_read(version, r))
                            as Apply;
                    }
                    // kept at its commit: read and described here, off the
                    // UI thread; anything amiss reads the file instead
                    if let Some(f) = kept {
                        let read = c
                            .read_beside(item, version, crate::pdm_link::layout::FEATURES, &f)
                            .await
                            .map_err(|e| crate::pdm_state::say(&e))
                            .and_then(|b| Facts::from_json(&b));
                        match read {
                            Ok(facts) => {
                                let d = facts.describe(units, &lib);
                                return Box::new(move |s: &mut AppState| {
                                    s.pdm_described(version, Ok(d))
                                }) as Apply;
                            }
                            Err(e) => log::warn!("features of {version} not read: {e}"),
                        }
                    }
                    let used = match used {
                        Some(root) => used_by(&c, version, root).await,
                        None => Ok(Used::default()),
                    };
                    let r = match used {
                        Ok(u) => c.open(item, version).await.map(|p| (p, u)),
                        Err(e) => Err(e),
                    };
                    Box::new(move |s: &mut AppState| match r {
                        Ok((path, used)) => s.pdm_describe_file(version, path, used),
                        Err(e) => s.pdm_described(version, Err(crate::pdm_state::say(&e))),
                    }) as Apply
                }
                .boxed()
            },
            move |s| s.pdm_described(version, Err(s.pdm.away().into())),
        );
    }

    /// The version's file is here: the engine reads it. A document open
    /// already (the version in a tab) is read as it is and stays open.
    fn pdm_describe_file(&mut self, version: VersionId, path: PathBuf, used: Used) {
        // open here: read as it is, in its own engine
        let open = self
            .documents
            .iter()
            .find(|d| {
                d.state
                    .path
                    .as_deref()
                    .is_some_and(|p| crate::files::same_path(p, &path))
            })
            .map(|d| d.id);
        let units = open.map_or_else(|| self.default_units(), |doc| self.units_of(doc));
        let lib = open
            .and_then(|doc| self.doc(doc))
            .map_or_else(|| (*self.library).clone(), |d| d.library().into_owned());
        // else the spare borrowed, or an engine of its own
        let spare = self.worker.spare();
        self.worker.submit_as(Task::Background, move |k| {
            let k = spare.as_ref().filter(|_| open.is_none()).unwrap_or(k);
            let result = block(async {
                let before: Vec<_> = match open {
                    Some(doc) => vec![doc],
                    None => k.doc_list().await?.into_iter().map(|d| d.id).collect(),
                };
                let doc = match open {
                    Some(doc) => doc,
                    None => k.doc_open(&path).await?.id,
                };
                let ours = !before.contains(&doc);
                let read = read_described(k, doc, units, &lib, &used).await;
                if ours {
                    let _ = k.doc_close(doc).await;
                }
                read
            })
            .map_err(|e| human_text(&e));
            KernelReply::PdmDescribed { version, result }
        });
    }

    /// A working copy's Commit dialog opening: one opened with work saved
    /// since its version (`saved_work`) lists what changed as worked out,
    /// its version against the part as it stands, since its undo history
    /// holds only what was done since it opened, often nothing, and the
    /// dialog said only "Saved changes since its version". Read off the UI thread, each time the dialog opens.
    pub(crate) fn pdm_want_working(&mut self, doc: DocId) {
        let c = &mut self.pdm.compared;
        c.working.remove(&doc);
        c.working_changes.remove(&doc);
        if self.pdm.docs.saved_work.get(&doc) != Some(&true) || self.doc(doc).is_none() {
            return;
        }
        let Some((item, version)) = self.pdm_link(doc).map(|l| (l.item, l.version)) else {
            return;
        };
        self.pdm.compared.working.insert(doc, Described::Reading);
        self.pdm_describe(item, version);
        let units = self.units_of(doc);
        let lib = self
            .doc(doc)
            .map_or_else(|| (*self.library).clone(), |d| d.library().into_owned());
        let used = self.pdm_used_now(doc);
        self.worker.submit_as(Task::Background, move |k| {
            let result =
                block(read_described(k, doc, units, &lib, &used)).map_err(|e| human_text(&e));
            KernelReply::PdmWorkingDescribed { doc, result }
        });
    }

    /// Which version of each part the assembly open as `doc` uses now.
    fn pdm_used_now(&self, doc: DocId) -> Used {
        let (Some(root), Some(d)) = (self.pdm_cache_root(), self.doc(doc)) else {
            return Used::default();
        };
        let versions = crate::pdm_refs::components(self, d)
            .into_iter()
            .map(|r| {
                let known = self.pdm.details.get(&r.link.item);
                let name = known
                    .and_then(|d| d.version(r.link.version))
                    .map_or_else(|| words::ANOTHER_VERSION.text().to_owned(), version_name);
                (r.link.item, (r.link.version, name))
            })
            .collect();
        Used { root, versions }
    }

    /// What the engine read of a working copy came back.
    pub(crate) fn pdm_working_described(
        &mut self,
        doc: DocId,
        result: Result<Option<Description>, cad_words::Text>,
    ) {
        // its dialog closed, or opened again, meanwhile
        if !self.pdm.compared.working.contains_key(&doc) {
            return;
        }
        let d = match result {
            Ok(Some(d)) => Described::Read(Rc::new(d)),
            Ok(None) => Described::NotAPart,
            Err(e) => Described::Failed(e),
        };
        self.pdm.compared.working.insert(doc, d);
        self.pdm_fill_working();
    }

    /// Works out what changed for each working copy read whose version is
    /// read too.
    fn pdm_fill_working(&mut self) {
        let docs: Vec<(DocId, VersionId)> = self
            .pdm
            .compared
            .working
            .keys()
            .filter_map(|d| Some((*d, self.pdm_link(*d)?.version)))
            .collect();
        let c = &mut self.pdm.compared;
        for (doc, version) in docs {
            if c.working_changes.contains_key(&doc) {
                continue;
            }
            if let (Some(Described::Read(a)), Some(Described::Read(b))) =
                (c.versions.get(&version), c.working.get(&doc))
            {
                let d = Rc::new(diff(a, b));
                c.working_changes.insert(doc, d);
            }
        }
    }

    /// An algorithmic part's version's script, read.
    fn pdm_script_read(&mut self, version: VersionId, read: Result<String, cad_words::Text>) {
        let d = match read {
            Ok(text) => Described::Script(Rc::from(text)),
            Err(e) => Described::Failed(e),
        };
        self.pdm.compared.versions.insert(version, d);
        self.pdm_fill_changes();
        self.pdm_compare_read();
    }

    /// What changed from script `from` to script `to`, both read, worked out
    /// off the UI thread, once, in the editor's colours.
    fn pdm_want_script_diff(&mut self, from: VersionId, to: VersionId) {
        let pair = (from, to);
        let c = &self.pdm.compared;
        if c.scripts.contains_key(&pair) || c.scripts_asked.contains(&pair) {
            return;
        }
        let text = |v: VersionId| match c.versions.get(&v) {
            Some(Described::Script(s)) => Some(s.to_string()),
            _ => None,
        };
        let (Some(a), Some(b)) = (text(from), text(to)) else {
            return;
        };
        let theme = crate::script_editor::highlight_theme(&self.theme);
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        self.pdm.compared.scripts_asked.push(pair);
        w.with_client(
            move |_| {
                async move {
                    let d = script_diff(&a, &b, theme.as_ref());
                    Box::new(move |s: &mut AppState| {
                        let c = &mut s.pdm.compared;
                        c.scripts_asked.retain(|p| *p != pair);
                        c.scripts.insert(pair, Rc::new(d));
                    }) as Apply
                }
                .boxed()
            },
            move |s| s.pdm.compared.scripts_asked.retain(|p| *p != pair),
        );
    }

    /// What the engine read of a version came back.
    pub(crate) fn pdm_described(
        &mut self,
        version: VersionId,
        result: Result<Option<Description>, cad_words::Text>,
    ) {
        let d = match result {
            Ok(Some(d)) => Described::Read(Rc::new(d)),
            Ok(None) => Described::NotAPart,
            Err(e) => Described::Failed(e),
        };
        self.pdm.compared.versions.insert(version, d);
        self.pdm_count_releases(version);
        self.pdm_fill_changes();
        self.pdm_fill_working();
        self.pdm_compare_read();
    }
}

/// The script an algorithmic part's file is: plain text now, a byte order mark left out. One saved before, a
/// package, is opened to be read.
fn script_of(path: &std::path::Path) -> Result<String, cad_words::Text> {
    let bytes = std::fs::read(path).map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
    if bytes.starts_with(b"PK\x03\x04") {
        return Err(words::IT_WAS_SAVED_BEFORE_SCRIPTS_WERE.into());
    }
    let text = String::from_utf8(bytes).map_err(|_| words::ITS_SCRIPT_IS_NOT_TEXT)?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
}

/// A version as a menu or a heading names it: its number and newest
/// revision ("v5 · B").
pub fn version_name(v: &pdm_protocol::Version) -> String {
    match v.revisions.iter().max_by_key(|r| r.at) {
        Some(r) => words::v_number_label(&r.label, &v.number).to_string(),
        None => format!("v{}", v.number),
    }
}

/// Which version of each part assembly version `version` was committed with,
/// and what each is called; the items lie in `root`.
async fn used_by(
    c: &crate::pdm_link::Link,
    version: VersionId,
    root: PathBuf,
) -> Result<Used, crate::pdm_link::Error> {
    use pdm_protocol::methods::{GetVersion, OnVersion};
    let v = c.call::<GetVersion>(&OnVersion { version }).await?;
    let asked = v.manifest.references.iter().map(|r| {
        let on = OnVersion { version: r.version };
        async move { c.call::<GetVersion>(&on).await.map(|v| (r.item, v)) }
    });
    let versions = futures::future::try_join_all(asked).await?;
    let versions = versions
        .into_iter()
        .map(|(item, v)| (item, (v.id, version_name(&v))))
        .collect();
    Ok(Used { root, versions })
}

/// What the document `doc` is, described: a part's features, an assembly's
/// components and mates; `None`: neither.
async fn read_described(
    k: &cad_kernel::KernelClient,
    doc: DocId,
    units: Units,
    lib: &Library,
    used: &Used,
) -> Result<Option<Description>, cad_kernel::KernelError> {
    if let Some(a) = &k.doc_tree(doc).await?.assembly {
        return Ok(Some(crate::pdm_diff_assembly::describe(a, units, used)));
    }
    Ok(read_facts(k, doc)
        .await?
        .and_then(|f| f.describe(units, lib)))
}

/// A part's tree, every feature's spec and every sketch, from the engine;
/// `None`: not a part. A feature the engine cannot say the spec of (one
/// read from an older file) shows with no settings. Read at a commit to
/// keep beside the version, and from an older version's file to compare.
pub(crate) async fn read_facts(
    k: &cad_kernel::KernelClient,
    doc: cad_core::ids::DocId,
) -> Result<Option<Facts>, cad_kernel::KernelError> {
    use cad_protocol::methods::feature::GetParams;
    let tree = k.doc_tree(doc).await?;
    let names: Vec<(ObjectName, bool)> = match &tree.part {
        Some(p) => p
            .features
            .iter()
            .flat_map(|f| {
                crate::pdm_diff::absorbed_sketches(&tree, f)
                    .map(|c| (c.clone(), true))
                    .chain(std::iter::once((
                        f.name.clone(),
                        f.kind == FeatureKind::Sketch,
                    )))
            })
            .collect(),
        None => return Ok(None),
    };
    let mut calls = HashMap::new();
    let mut sketches = HashMap::new();
    for (name, sketch) in names {
        if sketch {
            if let Ok(r) = k.sketch_get(doc, &name).await {
                sketches.insert(name, (r.state, r.placement));
            }
        } else if let Ok(r) = k
            .feature_get(GetParams {
                doc,
                feature: name.clone(),
            })
            .await
            && let Some(call) = r.call
        {
            calls.insert(name, call);
        }
    }
    Ok(Some(Facts::new(tree, calls, sketches)))
}
