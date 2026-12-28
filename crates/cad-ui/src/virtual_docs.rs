//! Virtual parts and sub-assemblies: those an assembly keeps
//! in its own file. Each opens in a tab as any other; its file lies in the
//! assembly's folder while that is open (`Assembly::inside`), and nothing of it
//! is anywhere else until the user gives it a file (Save to Its Own File). No
//! GPUI.
//!
//! What a tab of one does differently, all of it here or asked here:
//! - Save puts its changes in its assembly and saves that. An assembly's own
//!   save takes the changes of its open virtual ones first, the innermost
//!   first ([`AppState::keep_first`]).
//! - Closing one asks nothing: its changes go into the assembly, which is then
//!   unsaved. The assembly closed, its virtual ones' tabs close with it, and
//!   its question covers them.
//! - One no longer used by its assembly (its making undone, its component
//!   deleted) closes its tab, its changes kept for a Redo.
//! - One inside a sub-assembly opens after that sub-assembly's tab, which its
//!   changes go into ([`Way`]).
//!
//! The engine's side is `cad-engine/src/inside.rs` and
//! `assembly/own.rs`.

use crate::app_state::{AppState, KernelReply, OpenDocument, block};
use crate::files::{FILE_VERSION, FileSection, OnDisk, Target, Then, section};
use cad_core::assembly::{Assembly, InnerComponent, PartLink, kept_inside};
use cad_core::ids::{DocId, ObjectName};
use cad_protocol::assembly as pa;
use cad_words::Text;
use cad_words::ui::virtual_docs as words;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long one inside a sub-assembly may take to open, its sub-assembly
/// first, before it is dropped.
const OPENING: Duration = Duration::from_secs(120);

/// What goes on once an assembly's virtual ones with changes are in it.
#[derive(Clone, Debug)]
pub(crate) enum Next {
    /// The assembly's own save.
    Save {
        path: Option<PathBuf>,
        as_new: bool,
        then: Then,
        replace: bool,
    },
    /// A command, as it was run.
    Run(&'static str, Value),
    /// It is virtual itself: into the assembly it is in.
    Keep,
    /// This one's tab closes.
    Close(DocId),
    /// Dissolve Sub-assembly asks what it would do.
    AskSub,
}

/// An assembly waiting for saves of its virtual ones.
#[derive(Clone, Debug)]
struct Waiting {
    assembly: DocId,
    on: BTreeSet<DocId>,
    next: Next,
}

/// One inside a sub-assembly being opened: from the assembly it was asked in,
/// each sub-assembly down to it, itself last.
#[derive(Clone, Debug)]
struct Way {
    from: DocId,
    links: Vec<PartLink>,
    asked: Instant,
}

/// What a job on an assembly does in the app once it is done.
#[derive(Clone, Debug)]
enum After {
    /// New Part: its tab opens, the assembly round it.
    Edit,
    /// It has a file of its own now.
    SavedOut(PathBuf, &'static str),
}

#[derive(Debug, Default)]
pub struct Virtuals {
    waiting: Vec<Waiting>,
    /// Assemblies whose file lacks something saved into them since.
    pub(crate) changed: BTreeSet<DocId>,
    /// Tabs being saved to a file of their own: the assembly each is in, and
    /// where it lies there.
    leaving: BTreeMap<DocId, (DocId, PathBuf)>,
    way: Option<Way>,
    after: Option<(DocId, After)>,
    /// How many saves into each assembly so far: its autosave takes them.
    kept: BTreeMap<DocId, u32>,
    /// What was saved into each assembly since the version it is at in Imbrex,
    /// by name, and which save of `kept` had each last. Its own undo history
    /// has none of it: an assembly with nothing else changed said Nothing to
    /// Commit.
    work: BTreeMap<DocId, BTreeMap<String, u32>>,
}

impl Virtuals {
    /// What `assembly`'s autosave has of its virtual ones, to tell whether it
    /// is still what they are.
    pub(crate) fn marked(&self, assembly: DocId) -> u32 {
        self.kept.get(&assembly).copied().unwrap_or(0)
    }
}

/// Where engines put them: beside the autosaves, as the system empties its
/// temporary folder under an app left open for days.
pub(crate) fn folders() -> Option<PathBuf> {
    crate::settings::support_dir().map(|d| d.join("Virtual"))
}

/// Whether `d` is one an assembly keeps in its file.
pub fn is_virtual(d: &OpenDocument) -> bool {
    d.state.path.as_deref().is_some_and(kept_inside)
}

/// The `file` section of a part or an assembly.
pub(crate) fn file_section(assembly: bool) -> BTreeMap<String, Value> {
    let kind = match assembly {
        true => crate::files::KIND_ASSEMBLY,
        false => crate::files::KIND_PART,
    };
    let own = FileSection {
        kind: kind.into(),
        version: FILE_VERSION,
    };
    BTreeMap::from([(section::FILE.to_owned(), json!(own))])
}

/// The links down to the one at `path`, the component's first.
fn way_to(a: &Assembly, path: &Path) -> Option<Vec<PartLink>> {
    fn down(list: &[InnerComponent], path: &Path, way: &mut Vec<PartLink>) -> bool {
        list.iter().any(|c| {
            way.push(c.part.clone());
            let found = c.part.path.as_deref() == Some(path)
                || c.sub.as_deref().is_some_and(|sub| down(sub, path, way));
            if !found {
                way.pop();
            }
            found
        })
    }
    a.components.iter().find_map(|c| {
        let mut way = vec![c.part.clone()];
        down(c.sub.as_deref()?, path, &mut way).then_some(way)
    })
}

impl AppState {
    // -------------------------------------------------------- which are they

    /// The assembly open whose virtual one `d` is; none for any other
    /// document, and for one whose assembly is not open.
    pub fn virtual_in(&self, d: &OpenDocument) -> Option<&OpenDocument> {
        let folder = d.state.path.as_deref().filter(|p| kept_inside(p))?.parent();
        self.documents.iter().find(|a| {
            let own = a.state.assembly.as_ref().and_then(|a| a.inside.as_deref());
            own.is_some() && own == folder
        })
    }

    /// The virtual ones of assembly `d` open in tabs.
    fn virtual_open<'a>(
        &'a self,
        d: &'a OpenDocument,
    ) -> impl Iterator<Item = &'a OpenDocument> + 'a {
        let own = d.state.assembly.as_ref().and_then(|a| a.inside.as_deref());
        self.documents
            .iter()
            .filter(move |o| own.is_some() && o.state.path.as_deref().and_then(Path::parent) == own)
    }

    /// Whether assembly `d`'s file lacks something of its virtual ones: a
    /// change saved into it since, or one still in a tab.
    pub(crate) fn virtual_unsaved(&self, d: &OpenDocument) -> bool {
        self.files.virtuals.changed.contains(&d.id)
            || self.virtual_open(d).any(|o| self.has_unsaved_work(o))
    }

    /// Where virtual `d` is saved, for its This Part pane; none for any other
    /// document.
    pub(crate) fn virtual_saved_in(&self, d: &OpenDocument) -> Option<Text> {
        is_virtual(d).then(|| match self.virtual_in(d) {
            Some(a) => words::saved_in_the_file_of(&a.state.label),
            None => words::SAVED_IN_THE_FILE_OF_ITS_SUB_ASSEMBLY.into(),
        })
    }

    /// The virtual ones of assembly `doc` changed since the version it is at
    /// in Imbrex, by name: those saved into it, then those with changes in
    /// their tabs.
    pub(crate) fn virtual_work(&self, doc: DocId) -> Vec<String> {
        let saved = self.files.virtuals.work.get(&doc);
        let mut out: Vec<String> = saved.into_iter().flat_map(|w| w.keys().cloned()).collect();
        let open = self.doc(doc).into_iter().flat_map(|d| self.virtual_open(d));
        for o in open.filter(|o| self.has_unsaved_work(o)) {
            if !out.contains(&o.state.label) {
                out.push(o.state.label.clone());
            }
        }
        out
    }

    /// Whether [`Self::virtual_work`] has any.
    pub(crate) fn virtual_changed(&self, doc: DocId) -> bool {
        self.files
            .virtuals
            .work
            .get(&doc)
            .is_some_and(|w| !w.is_empty())
            || self.doc(doc).is_some_and(|d| self.virtual_unsaved(d))
    }

    /// Assembly `doc` is at a new version, which has every save into it up to
    /// `upto` ([`Virtuals::marked`] as it was sent).
    pub(crate) fn virtual_committed(&mut self, doc: DocId, upto: u32) {
        if let Some(w) = self.files.virtuals.work.get_mut(&doc) {
            w.retain(|_, at| *at > upto);
        }
    }

    /// `Bracket in Gearbox`: what a virtual one's tab is called.
    pub(crate) fn virtual_label(&self, d: &OpenDocument) -> Option<Text> {
        let a = self.virtual_in(d)?;
        Some(words::name_in_assembly(&a.state.label, &d.state.label))
    }

    /// Why `d` cannot be drawn, added to Imbrex or used by another document:
    /// it has no file of its own.
    pub(crate) fn virtual_refused(&self, d: &OpenDocument) -> Option<Text> {
        is_virtual(d).then(|| words::save_it_to_its_own_file_first(&d.state.label))
    }

    // --------------------------------------------------------------- saving

    /// Before `next` is done to `assembly`: the changes in its virtual ones'
    /// tabs saved into it. Gives `next` back where there are none; else it
    /// goes on by itself once they are in.
    pub(crate) fn keep_first(&mut self, assembly: DocId, next: Next) -> Result<Option<Next>, Text> {
        let Some(d) = self.doc(assembly) else {
            return Ok(Some(next));
        };
        let on: BTreeSet<DocId> = self
            .virtual_open(d)
            .filter(|o| self.has_unsaved_work(o))
            .map(|o| o.id)
            .collect();
        if on.is_empty() {
            return Ok(Some(next));
        }
        if self
            .documents
            .iter()
            .any(|o| on.contains(&o.id) && Self::tool_open(o))
        {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        self.files.virtuals.waiting.push(Waiting {
            assembly,
            on: on.clone(),
            next,
        });
        for id in on {
            if let Err(why) = self.keep(id) {
                self.files.virtuals.waiting.retain(|w| !w.on.contains(&id));
                return Err(why);
            }
        }
        Ok(None)
    }

    /// Saves `id`'s tab into its assembly, its own virtual ones first.
    fn keep(&mut self, id: DocId) -> Result<(), Text> {
        match self.keep_first(id, Next::Keep)? {
            Some(_) => self.save_part(id, None, false, Then::Nothing),
            None => Ok(()),
        }
    }

    /// A save of virtual `id`, as ⌘S asks it, is its assembly's save, which
    /// takes its changes first; none: `id` saves as any document.
    pub(crate) fn save_virtual(&mut self, id: DocId) -> Option<Result<(), Text>> {
        let assembly = self.virtual_in(self.doc(id)?)?.id;
        Some(self.save_target(Target::Part(assembly), None, false, Then::Nothing))
    }

    /// A save of virtual `id` to a file of its own begins: once written, its
    /// assembly uses that file.
    pub(crate) fn virtual_leaves(&mut self, id: DocId) {
        let Some(d) = self.doc(id) else { return };
        let (Some(a), Some(path)) = (self.virtual_in(d), d.state.path.clone()) else {
            return;
        };
        let was = (a.id, path);
        self.files.virtuals.leaving.insert(id, was);
    }

    /// `id` has been saved: what waited for it goes on.
    pub(crate) fn virtual_saved(&mut self, id: DocId) {
        self.files.virtuals.changed.remove(&id);
        if let Some((assembly, path)) = self.files.virtuals.leaving.remove(&id) {
            let Some(d) = self.doc(id) else { return };
            if let (Some(to), Some(uid)) = (d.state.path.clone(), d.state.uid.clone()) {
                self.point_at_file(assembly, path, to, uid, BTreeMap::new());
            }
            return;
        }
        let within = self.doc(id).and_then(|d| self.virtual_in(d)).map(|a| a.id);
        if let Some(assembly) = within {
            let name = self.doc(id).map(|d| d.state.label.clone());
            let v = &mut self.files.virtuals;
            v.changed.insert(assembly);
            let at = v.kept.entry(assembly).or_default();
            *at += 1;
            if let Some(name) = name {
                v.work.entry(assembly).or_default().insert(name, *at);
            }
        }
        let mut ready = vec![];
        self.files.virtuals.waiting.retain_mut(|w| {
            w.on.remove(&id);
            if w.on.is_empty() {
                ready.push((w.assembly, w.next.clone()));
            }
            !w.on.is_empty()
        });
        for (assembly, next) in ready {
            let target = Target::Part(assembly);
            let went = match next {
                Next::Save {
                    path,
                    as_new,
                    then,
                    replace,
                } => {
                    let r = self.save_target_over(target, path, as_new, then, replace);
                    if r.is_err() {
                        self.save_cancelled(target, then);
                    }
                    r
                }
                Next::Run(command, args) => self.run_result(command, args),
                Next::Keep => self.keep(assembly),
                Next::Close(id) => self.run_close(json!({ "doc": id.0, "force": true })),
                Next::AskSub => {
                    self.sub_ask();
                    Ok(())
                }
            };
            if let Err(why) = went {
                self.say_status(why, true);
            }
        }
    }

    /// `id`'s save failed or was cancelled: nothing waits for it.
    pub(crate) fn virtual_not_saved(&mut self, id: DocId) {
        self.files.virtuals.leaving.remove(&id);
        let (off, on): (Vec<_>, Vec<_>) = std::mem::take(&mut self.files.virtuals.waiting)
            .into_iter()
            .partition(|w| w.on.contains(&id));
        self.files.virtuals.waiting = on;
        for w in off {
            match w.next {
                Next::Save { then, .. } => self.save_cancelled(Target::Part(w.assembly), then),
                Next::Keep => self.virtual_not_saved(w.assembly),
                _ => {}
            }
        }
    }

    // -------------------------------------------------------------- closing

    /// Closes virtual `id`'s tab, its changes kept in its assembly; false:
    /// it closes as any document, with nothing to keep or nowhere to.
    pub(crate) fn close_virtual(&mut self, id: DocId) -> Result<bool, Text> {
        let Some(d) = self.doc(id) else {
            return Ok(false);
        };
        let Some(assembly) = self.virtual_in(d).map(|a| a.id) else {
            return Ok(false);
        };
        if !self.has_unsaved_work(d) {
            return Ok(false);
        }
        if self
            .files
            .virtuals
            .waiting
            .iter()
            .any(|w| w.on.contains(&id))
        {
            return Ok(true);
        }
        self.end_tool_to_leave(Target::Part(id));
        self.files.virtuals.waiting.push(Waiting {
            assembly,
            on: BTreeSet::from([id]),
            next: Next::Close(id),
        });
        if let Err(why) = self.keep(id) {
            self.virtual_not_saved(id);
            return Err(why);
        }
        Ok(true)
    }

    /// Assembly `id`'s tab closes: its virtual ones' with it.
    pub(crate) fn close_its_virtuals(&mut self, id: DocId) {
        let Some(d) = self.doc(id) else { return };
        let theirs: Vec<DocId> = self.virtual_open(d).map(|o| o.id).collect();
        for t in theirs {
            let _ = self.run_close(json!({ "doc": t.0, "force": true }));
        }
        let v = &mut self.files.virtuals;
        v.changed.remove(&id);
        v.work.remove(&id);
        v.waiting.retain(|w| w.assembly != id);
        v.leaving.retain(|_, (a, _)| *a != id);
    }

    /// On every tick: one asked for inside a sub-assembly opens as its
    /// sub-assembly comes, and the tab of one its assembly uses no more
    /// closes. Whether anything changed.
    pub(crate) fn virtual_tick(&mut self) -> bool {
        let mut changed = self.files.virtuals.way.is_some() && self.open_on();
        let unused: Vec<DocId> = self
            .documents
            .iter()
            .filter(|d| is_virtual(d) && d.opening.is_none())
            .filter(|d| {
                self.virtual_in(d).is_some_and(|a| {
                    !crate::recovery::reopening(a.id)
                        && a.state.assembly.as_ref().is_some_and(|a| {
                            a.components.iter().all(|c| c.part.path != d.state.path)
                        })
                })
            })
            .map(|d| d.id)
            .filter(|id| {
                let v = &self.files.virtuals;
                !v.leaving.contains_key(id) && !v.waiting.iter().any(|w| w.on.contains(id))
            })
            .collect();
        // its tab is called what its assembly calls it: a rename, or an Undo of
        // one, wrote it in the file
        let renamed: Vec<(DocId, String)> = self
            .documents
            .iter()
            .filter(|d| is_virtual(d) && d.opening.is_none())
            .filter_map(|d| {
                let a = self.virtual_in(d)?.state.assembly.as_ref()?;
                let c = a.components.iter().find(|c| c.part.path == d.state.path)?;
                (c.part.label != d.state.label).then(|| (d.id, c.part.label.clone()))
            })
            .collect();
        for (id, label) in renamed {
            changed = true;
            if let Some(d) = self.doc_mut(id) {
                d.on_disk = d.state.path.as_deref().and_then(|p| OnDisk::read(p, true));
                d.state.label.clone_from(&label);
            }
            self.worker
                .submit_as(crate::busy::Task::Background, move |k| {
                    match block(async {
                        k.doc_rename(id, &label).await?;
                        k.doc_tree(id).await
                    }) {
                        Ok(tree) => KernelReply::PartChanged { doc: id, tree },
                        Err(e) => KernelReply::Failed {
                            doc: Some(id),
                            what: words::RENAME.into(),
                            message: crate::app_state::human_text(&e),
                            leave_sketch: false,
                        },
                    }
                });
        }
        for id in unused {
            changed = true;
            // kept for a Redo, then closed
            if !matches!(self.close_virtual(id), Ok(true)) {
                let _ = self.run_close(json!({ "doc": id.0, "force": true }));
            }
        }
        changed
    }

    // -------------------------------------------------------------- opening

    /// Opens `link`, one a sub-assembly of the assembly showing keeps in its
    /// file: that sub-assembly's tab first, as its changes go there. None:
    /// it opens by its file.
    pub(crate) fn open_virtual(&mut self, link: &PartLink) -> Option<Result<(), Text>> {
        let path = link.path.as_deref().filter(|p| kept_inside(p))?;
        let d = self.active()?;
        let a = d.state.assembly.as_ref()?;
        if a.inside.as_deref() == path.parent() {
            return None;
        }
        let links = way_to(a, path)?;
        self.files.virtuals.way = Some(Way {
            from: d.id,
            links,
            asked: Instant::now(),
        });
        self.open_on();
        Some(Ok(()))
    }

    /// The next step of [`Way`]. Whether anything changed.
    fn open_on(&mut self) -> bool {
        let Some(w) = self.files.virtuals.way.clone() else {
            return false;
        };
        let mut within = w.from;
        for (i, link) in w.links.iter().enumerate() {
            // where it lies for the one it is in, which is open here
            let own = |s: &AppState| {
                let folder = s.doc(within)?.state.assembly.as_ref()?.inside.clone()?;
                Some(folder.join(link.path.as_deref()?.file_name()?))
            };
            let path = match link.path.as_deref().is_some_and(kept_inside) {
                true => own(self),
                false => link.path.clone(),
            };
            let Some(path) = path.filter(|_| w.asked.elapsed() < OPENING) else {
                self.files.virtuals.way = None;
                self.context_pending = None;
                self.say_status(words::it_could_not_be_opened(&link.label), true);
                return true;
            };
            let last = i + 1 == w.links.len();
            if self.opening_tab(&path).is_some() {
                return false;
            }
            let open = self
                .documents
                .iter()
                .find(|d| d.state.path.as_ref() == Some(&path))
                .map(|d| d.id);
            if let Some(id) = open.filter(|_| !last) {
                within = id;
                continue;
            }
            let opened = if last {
                self.files.virtuals.way = None;
                // Edit in Context waits for it by its file, which is this one
                self.context_opens(&path);
                match open {
                    Some(id) => {
                        self.pdm_show_doc(id);
                        Ok(())
                    }
                    None => self.open_path(path),
                }
            } else {
                self.open_path_behind(path)
            };
            if let Err(why) = opened {
                self.files.virtuals.way = None;
                self.context_pending = None;
                self.say_status(why, true);
            }
            return true;
        }
        false
    }

    // ------------------------------------------------------------- commands

    pub(crate) fn virtual_command(&mut self, id: &str, args: &Value) -> Option<Result<(), Text>> {
        Some(match id {
            "assembly.new_part" => self.new_virtual_part(),
            // {"component"?, "path"?}
            "assembly.save_out" => self.save_out(args),
            // {"component"?}
            "assembly.make_virtual" => self.make_virtual(args),
            _ => return None,
        })
    }

    /// New Part in the assembly showing, and its tab.
    fn new_virtual_part(&mut self) -> Result<(), Text> {
        let doc = self.assembly_doc()?;
        if self.assembly_tool_open() {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let a = self
            .active_assembly()
            .and_then(|d| d.state.assembly.as_ref());
        let name = (1..)
            .map(|n| format!("{}{n}", words::PART.text()))
            .find(|l| a.is_none_or(|a| a.components.iter().all(|c| c.label != *l)))
            .expect("a number not used");
        let p = pa::NewInsideParams {
            doc,
            name,
            data: file_section(false),
            library_step: None,
        };
        self.files.virtuals.after = Some((doc, After::Edit));
        self.assembly_job(
            doc,
            words::NEW_PART,
            words::MAKING_A_PART.text(),
            move |k| block(k.assembly_new_inside(p)),
        );
        Ok(())
    }

    /// The component `args` names, else the one selected.
    fn component_asked(&self, args: &Value) -> Result<(DocId, ObjectName, PartLink), Text> {
        let d = self
            .active_assembly()
            .ok_or(Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let a = d.state.assembly.as_ref();
        let name = args
            .get("component")
            .and_then(Value::as_str)
            .map(ObjectName::from)
            .or_else(|| {
                let one = crate::assembly_state::selected_components(d);
                (one.len() == 1).then(|| one.into_iter().next())?
            })
            .ok_or(Text::from(words::SELECT_ONE_COMPONENT))?;
        let c = a
            .and_then(|a| a.component(&name))
            .ok_or(Text::from(words::SELECT_ONE_COMPONENT))?;
        Ok((d.id, name, c.part.clone()))
    }

    /// Save to Its Own File…: the panel asking where, then `path`.
    fn save_out(&mut self, args: &Value) -> Result<(), Text> {
        // from its own tab it is Save As
        if self.active().is_some_and(is_virtual) && args.get("component").is_none() {
            return self.run_result("file.save_as", args.clone());
        }
        let (doc, component, link) = self.component_asked(args)?;
        if !link.inside {
            return Err(words::it_has_a_file_already(&link.label));
        }
        let Some(from) = link.path.clone() else {
            return Err(words::SELECT_ONE_COMPONENT.into());
        };
        let kind = match from
            .extension()
            .is_some_and(|x| x == cad_brand::ASSEMBLY_EXT)
        {
            true => crate::files::KIND_ASSEMBLY,
            false => crate::files::KIND_PART,
        };
        let Some(to) = args.get("path").and_then(Value::as_str) else {
            if !self.files.native {
                return Err(words::NAME_THE_FILE_WITH_PATH.into());
            }
            let near = self.doc(doc).and_then(|d| d.state.path.clone());
            let dir = self.writable_dir(near.and_then(|p| p.parent().map(Path::to_owned)));
            self.files.dialogs.push(crate::files::FileDialog::SaveAs {
                target: json!({ "virtual": component.as_str() }),
                dir,
                name: crate::files::document_name(&link.label, kind),
                then: Then::Nothing,
            });
            return Ok(());
        };
        let to = crate::files::with_extension(&crate::files::absolute(to.into()), kind);
        // open in a tab: that tab's save, its assembly following
        let open = self
            .documents
            .iter()
            .find(|d| d.state.path.as_ref() == Some(&from))
            .map(|d| d.id);
        if let Some(id) = open {
            return self.run_result("file.save_as", json!({ "doc": id.0, "path": to }));
        }
        if self.pdm_owns(&to) {
            return Err(cad_words::ui::files::ONLY_IMBREX_WRITES_IN_THAT_FOLDER.into());
        }
        // (no target is that file's: every tab counts)
        if let Some(why) = self.save_onto_open_refused(Target::Part(DocId(u32::MAX)), &to) {
            return Err(why);
        }
        let uid = uuid::Uuid::now_v7().to_string();
        let assembly = kind == crate::files::KIND_ASSEMBLY;
        self.point_at_file(doc, from, to, uid, file_section(assembly));
        Ok(())
    }

    /// Every use in `assembly` of its virtual one at `path` is of the file
    /// `to` from now on, written from it unless it is there with `uid`.
    fn point_at_file(
        &mut self,
        assembly: DocId,
        path: PathBuf,
        to: PathBuf,
        uid: String,
        data: BTreeMap<String, Value>,
    ) {
        let kind = match path
            .extension()
            .is_some_and(|x| x == cad_brand::ASSEMBLY_EXT)
        {
            true => crate::files::KIND_ASSEMBLY,
            false => crate::files::KIND_PART,
        };
        self.files.virtuals.after = Some((assembly, After::SavedOut(to.clone(), kind)));
        let p = pa::SaveOutParams {
            doc: assembly,
            path,
            to,
            uid,
            data,
        };
        self.assembly_job(
            assembly,
            words::SAVE_TO_ITS_OWN_FILE,
            words::SAVING_IT_TO_ITS_OWN_FILE.text(),
            move |k| block(k.assembly_save_out(p)),
        );
    }

    /// Make Virtual: a copy of the component's file kept in the assembly's.
    fn make_virtual(&mut self, args: &Value) -> Result<(), Text> {
        if self.assembly_tool_open() {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let (doc, component, link) = self.component_asked(args)?;
        if link.inside {
            return Err(words::it_is_virtual_already(&link.label));
        }
        let changed = self
            .documents
            .iter()
            .filter(|o| crate::assembly_state::is_linked(&o.state.path, &o.state.uid, &link))
            .any(|o| self.has_unsaved_work(o));
        if changed {
            return Err(words::save_it_first(&link.label));
        }
        let assembly = self
            .doc(doc)
            .and_then(|d| d.state.assembly.as_ref()?.component(&component))
            .is_some_and(|c| c.sub.is_some());
        let mut data = file_section(assembly);
        // no item of Imbrex's any more
        data.insert(crate::pdm_docs::SECTION.to_owned(), Value::Null);
        let p = pa::TakeInParams {
            doc,
            component,
            data,
        };
        self.assembly_job(
            doc,
            words::MAKE_VIRTUAL,
            words::MAKING_IT_VIRTUAL.text(),
            move |k| block(k.assembly_take_in(p)),
        );
        Ok(())
    }

    /// A component renamed that is virtual: what it is takes the name, in its
    /// file and every use of it. False: no virtual one's.
    pub(crate) fn rename_virtual(&mut self, object: &ObjectName, name: &str) -> bool {
        let Some(d) = self.active_assembly() else {
            return false;
        };
        let doc = d.id;
        let Some(path) = d
            .state
            .assembly
            .as_ref()
            .and_then(|a| a.component(object))
            .filter(|c| c.part.inside)
            .and_then(|c| c.part.path.clone())
        else {
            return false;
        };
        // the file is written: what its tab has goes in it first
        let again = json!({ "object": object.as_str(), "label": name });
        match self.keep_first(doc, Next::Run("assembly.rename", again)) {
            Ok(Some(_)) => {}
            Ok(None) => return true,
            Err(why) => {
                self.say_status(why, true);
                return true;
            }
        }
        // (its tab takes the name as the assembly has it: `virtual_tick`)
        let p = pa::RenameInsideParams {
            doc,
            path,
            name: name.to_owned(),
        };
        self.assembly_job(doc, words::RENAME, words::RENAMING.text(), move |k| {
            block(k.assembly_rename_inside(p))
        });
        true
    }

    /// A job on assembly `doc` is done (`made`: what it put in), or failed.
    pub(crate) fn virtual_job_done(&mut self, doc: DocId, made: Option<&ObjectName>, failed: bool) {
        let Some((_, after)) = self.files.virtuals.after.take_if(|(d, _)| *d == doc) else {
            return;
        };
        if failed {
            return;
        }
        match after {
            After::Edit => {
                let Some(component) = made else { return };
                let args = json!({ "component": component.as_str() });
                if let Err(why) = self.run_result("assembly.edit_in_context", args) {
                    self.say_status(why, true);
                }
            }
            After::SavedOut(path, kind) => {
                self.files.last_dir = path.parent().map(Path::to_owned);
                self.remember_recent(&path, kind);
                self.toast(
                    true,
                    words::saved_as_its_own_file(&crate::files::file_name(&path)),
                    None,
                    Some(path),
                );
            }
        }
    }

    /// Ids changed (`remap_documents`).
    pub(crate) fn remap_virtuals(&mut self, to: &impl Fn(DocId) -> DocId) {
        let v = &mut self.files.virtuals;
        v.changed = v.changed.iter().map(|d| to(*d)).collect();
        v.kept = v.kept.iter().map(|(d, n)| (to(*d), *n)).collect();
        v.work = std::mem::take(&mut v.work)
            .into_iter()
            .map(|(d, w)| (to(d), w))
            .collect();
        for w in &mut v.waiting {
            w.assembly = to(w.assembly);
            w.on = w.on.iter().map(|d| to(*d)).collect();
        }
        v.leaving = std::mem::take(&mut v.leaving)
            .into_iter()
            .map(|(d, (a, p))| (to(d), (to(a), p)))
            .collect();
        if let Some(w) = &mut v.way {
            w.from = to(w.from);
        }
    }

    // ------------------------------------------------------------- recovery

    /// Folders of assemblies' virtual ones that an engine killed left behind:
    /// not in use (their lock is free) and in no session still to recover.
    pub(crate) fn clear_virtual_folders(&self) {
        let (Some(root), Some(sessions)) = (folders(), self.files.recovery.root.clone()) else {
            return;
        };
        let Ok(list) = std::fs::read_dir(root) else {
            return;
        };
        let kept = crate::recovery::virtual_folders_kept(&sessions);
        // one made this minute may be another copy of the app's, not locked yet
        let old = |p: &Path| {
            std::fs::metadata(p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|t| t > Duration::from_secs(24 * 3600))
        };
        for folder in list.filter_map(Result::ok).map(|e| e.path()) {
            let theirs = folder
                .extension()
                .is_some_and(|x| x == cad_core::assembly::INSIDE_FOLDER);
            let free =
                std::fs::File::open(folder.join(".lock")).map_or(true, |f| f.try_lock().is_ok());
            if theirs && free && old(&folder) && !kept.contains(&folder) {
                let _ = std::fs::remove_dir_all(&folder);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::{run, scratch, state};
    use cad_core::assembly::INSIDE_FOLDER;

    /// A virtual part's change saved into its assembly is one to commit, though
    /// the assembly's own history has none; a commit takes those in the file as
    /// it went, not one saved since.
    #[test]
    fn a_virtual_parts_change_is_its_assemblys_to_commit() {
        let mut s = state();
        let part = s.active().unwrap().id;
        run(&mut s, "file.new_assembly", Value::Null).unwrap();
        let asm = s.active().unwrap().id;
        assert_ne!(part, asm);
        let folder = scratch("virtual").join(format!("one.{INSIDE_FOLDER}"));
        // as the engine says of an assembly with one inside: the mock has none
        for d in &mut s.documents {
            if d.id == asm {
                d.state.assembly.as_mut().unwrap().inside = Some(folder.clone());
            } else if d.id == part {
                d.state.path = Some(folder.join("part"));
                d.state.label = "Brace".into();
            }
        }
        let base = s.pdm_undo_base(asm);
        s.pdm.docs.undo_base.insert(asm, base);
        assert!(!s.pdm_has_changes(asm));

        s.virtual_saved(part);
        assert!(s.pdm_has_changes(asm));
        assert_eq!(s.pdm_changes(asm), ["Edit Brace"]);
        // the assembly saved too: its file has it, its version not
        s.virtual_saved(asm);
        assert!(!s.virtual_unsaved(s.doc(asm).unwrap()));
        assert!(s.pdm_has_changes(asm));
        assert_eq!(s.pdm_commit_state(asm).label(), "Commit 1 Change");

        // sent, and the part saved again before the server answers
        let sent = s.files.virtuals.marked(asm);
        s.virtual_saved(part);
        s.virtual_saved(asm);
        s.virtual_committed(asm, sent);
        assert_eq!(s.pdm_changes(asm), ["Edit Brace"], "saved since");
        s.virtual_committed(asm, s.files.virtuals.marked(asm));
        assert!(!s.pdm_has_changes(asm));
        assert_eq!(s.pdm_commit_state(asm).label(), "Nothing to Commit");
    }
}
