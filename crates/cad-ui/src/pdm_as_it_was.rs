//! An older version opened with what it was committed with, or released with.
//!
//! An assembly or a drawing follows its models' branches: its file names each
//! by the branch's folder in the cache, whose file the
//! branch's next commit replaces. That is right for the branch being worked
//! on, and wrong for a version of it, which showed its models as they are
//! today. A version says which version each was at: its manifest at its commit
//! (`Manifest::followed`, to any depth), its release what the release froze
//! (`Release::uses`). [`settle`] writes that beside the version's file in the
//! cache (`cad_files::as_it_was`), before the engine reads it: for the
//! version opened, and for each one something opened is pinned to. A branch's
//! head has no such record.
//!
//! Main is a release, so what follows main reads that release as it was
//! released too (a released assembly's components are what they were at its
//! release, whatever it is used in): the version's record goes beside main's
//! copy of its file as well.
//!
//! A sub-assembly followed is laid out again for the version that uses it, in
//! a folder of its own (`layout::AS_IT_WAS`), since its own commit had its
//! parts at other versions than its user's did: the part moved on, and only
//! the user was committed after.
//!
//! Files alone, and no GPUI; [`crate::pdm_link::Link`] asks for what
//! [`settle`] lacks.

use crate::pdm_link::cache::{HEAD, HELD, Head, Held};
use crate::pdm_link::layout::{AS_IT_WAS, FILE, Layout, link, link_head};
use cad_files::as_it_was::{self, AsItWas};
use cad_files::paths::relative;
use pdm_protocol::methods::LineHead;
use pdm_protocol::{Follow, ItemId, Reference, Release, VersionId};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// How deep assemblies nest at most: past it is a loop, and the rest stays as
/// its file has it.
const DEPTH: usize = 32;

/// What is opened: a version, or what a line is at now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Opened {
    Version(VersionId),
    Line(Follow),
}

/// What [`settle`] cannot go on without.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Want {
    /// This version in the cache.
    Version(ItemId, VersionId),
    /// What this version was released with, if it was.
    Release(VersionId),
}

/// What was answered so far.
#[derive(Default)]
pub(crate) struct Known {
    /// A version's release; none: not released, or it cannot be asked now.
    pub releases: HashMap<VersionId, Option<Release>>,
    /// The versions that could not be fetched.
    pub away: HashSet<VersionId>,
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn held(layout: &Layout, item: ItemId, version: VersionId) -> Option<Held> {
    let file = layout.file(item, version);
    read(&file.with_file_name(HELD)).filter(|_| file.is_file())
}

/// The version a line is at here: a working copy's is the one it stands on.
fn head(layout: &Layout, item: ItemId, line: Follow) -> Option<VersionId> {
    read::<Head>(&layout.head(item, line).join(HEAD)).map(|h| h.version)
}

/// The version a line is at here that opens otherwise as a version than as the
/// line: what it uses follows anything, and it is not being worked on here.
/// With whether its record says it was released.
pub(crate) fn as_a_version(
    layout: &Layout,
    item: ItemId,
    line: Follow,
) -> Option<(VersionId, bool)> {
    let at: Head = read(&layout.head(item, line).join(HEAD))?;
    let h = held(layout, item, at.version).filter(|_| !at.editing)?;
    let mut uses = h.manifest.references.iter();
    uses.any(|r| r.follows.is_some()).then(|| {
        let record = AsItWas::of(&layout.version(item, at.version));
        (at.version, record.is_some_and(|r| r.release.is_some()))
    })
}

/// Every line followed by what uses `references`, to any depth, and the
/// version each is at here now: what a commit keeps
/// (`Manifest::followed`). What is pinned has its own.
pub(crate) fn followed(layout: &Layout, references: &[Reference]) -> Vec<LineHead> {
    let mut out: Vec<LineHead> = vec![];
    let mut seen = HashSet::new();
    let mut todo = references.to_vec();
    while let Some(r) = todo.pop() {
        let Some(line) = r.follows.filter(|l| seen.insert((r.item, *l))) else {
            continue;
        };
        let at = head(layout, r.item, line).unwrap_or(r.version);
        out.push(LineHead {
            item: r.item,
            line,
            version: Some(at),
        });
        todo.extend(held(layout, r.item, at).map_or(vec![], |h| h.manifest.references));
    }
    out
}

/// Writes the record of each version reached from `item`, as it is opened,
/// that a file reads: what it was committed or released with. What it lacks
/// to do so is answered, asked for and told it (`known`) the next time;
/// nothing: all is written.
pub(crate) fn settle(layout: &Layout, item: ItemId, opened: Opened, known: &Known) -> Vec<Want> {
    let mut wants = vec![];
    let mut seen = HashSet::new();
    // main's folders read here, each with the version it is at
    let mut mains = vec![];
    // each with whether it is read as it was, or follows
    let mut todo = match opened {
        Opened::Version(v) => vec![(item, v, true)],
        Opened::Line(l) => (head(layout, item, l).map(|v| (item, v, l == Follow::Main)))
            .into_iter()
            .collect(),
    };
    if opened == Opened::Line(Follow::Main) {
        mains.extend(todo.iter().map(|(i, v, _)| (*i, *v)));
    }
    while let Some((item, version, kept)) = todo.pop() {
        if !seen.insert((item, version, kept)) || known.away.contains(&version) {
            continue;
        }
        let Some(h) = held(layout, item, version) else {
            wants.push(Want::Version(item, version));
            continue;
        };
        for r in &h.manifest.references {
            match r.follows {
                None => todo.push((r.item, r.version, true)),
                Some(line) if !kept => {
                    let at = head(layout, r.item, line);
                    todo.extend(at.map(|v| (r.item, v, line == Follow::Main)));
                    if line == Follow::Main {
                        mains.extend(at.map(|v| (r.item, v)));
                    }
                }
                Some(_) => {}
            }
        }
        if kept && h.manifest.references.iter().any(|r| r.follows.is_some()) {
            keep(layout, &h, known, &mut wants, &mut todo);
        }
    }
    if wants.is_empty() {
        for (item, version) in mains {
            beside_main(layout, item, version);
        }
    }
    wants
}

/// The record of `version`, main now, beside main's copy of its file too: the
/// two folders lie side by side, so it names the same files from either.
fn beside_main(layout: &Layout, item: ItemId, version: VersionId) {
    let folder = layout.head(item, Follow::Main);
    let was = AsItWas::of(&folder);
    let is = AsItWas::of(&layout.version(item, version));
    if was == is {
        return;
    }
    let done = match is {
        Some(is) => is.write(&folder),
        None => std::fs::remove_file(folder.join(as_it_was::BESIDE)),
    };
    if let Err(e) = done {
        log::warn!("what main of {item} was released with was not kept: {e}");
    }
}

/// What a version had its lines at.
struct Then<'a> {
    layout: &'a Layout,
    known: &'a Known,
    lines: HashMap<(ItemId, Follow), VersionId>,
    release: Option<&'a Release>,
    /// Where the sub-assemblies it follows are laid out.
    out: PathBuf,
    /// Something it had could not be fetched, and is as its own user's commit
    /// had it.
    partly: bool,
    wants: Vec<Want>,
    /// What it is pinned to further down, each with a record of its own.
    pinned: Vec<(ItemId, VersionId, bool)>,
}

/// Writes the record beside `h`'s file, unless it is there already.
fn keep(
    layout: &Layout,
    h: &Held,
    known: &Known,
    wants: &mut Vec<Want>,
    todo: &mut Vec<(ItemId, VersionId, bool)>,
) {
    let folder = layout.version(h.item, h.version);
    let there = AsItWas::of(&folder).filter(|r| !r.partly);
    // a release is for good: asked for until there is one
    if there.as_ref().is_some_and(|r| r.release.is_some()) {
        return;
    }
    let Some(release) = known.releases.get(&h.version) else {
        wants.push(Want::Release(h.version));
        return;
    };
    let release = release.as_ref();
    if there.is_some() && release.is_none() {
        return;
    }
    let id = release.map(|r| r.id.0.to_string());
    let name = match &id {
        Some(r) => format!("{}-{r}", h.version.0),
        None => h.version.0.to_string(),
    };
    let lines = h.manifest.followed.iter();
    let mut then = Then {
        layout,
        known,
        lines: lines
            .filter_map(|l| Some(((l.item, l.line), l.version?)))
            .collect(),
        release,
        out: layout.root().join(AS_IT_WAS).join(name),
        partly: false,
        wants: vec![],
        pinned: vec![],
    };
    let mut record = then.record(h, &folder, 0);
    todo.append(&mut then.pinned);
    if !then.wants.is_empty() {
        wants.append(&mut then.wants);
        return;
    }
    (record.release, record.partly) = (id, then.partly);
    if let Err(e) = record.write(&folder) {
        log::warn!("what {} was committed with was not kept: {e}", h.version);
    }
}

impl Then<'_> {
    /// The version `user` had what `r` follows at.
    fn at(&self, user: ItemId, r: &Reference, line: Follow) -> VersionId {
        let frozen = self.release.and_then(|x| {
            let mut uses = x.uses.iter();
            uses.find(|u| (u.item, u.uses) == (user, r.item))
                .map(|u| u.version)
        });
        frozen
            .or_else(|| self.lines.get(&(r.item, line)).copied())
            .unwrap_or(r.version)
    }

    /// The record of `h`'s file in `folder`. Its links are the same wherever
    /// it lies ([`link_head`]), so in a folder of its own they name nothing,
    /// what it is pinned to neither.
    fn record(&mut self, h: &Held, folder: &Path, depth: usize) -> AsItWas {
        let mut record = AsItWas::default();
        let mut is = |was: PathBuf, is: &Path| {
            if let Some(is) = relative(folder, is) {
                let was = was.to_string_lossy().into_owned();
                record.moved.push((was, is));
            }
        };
        for r in &h.manifest.references {
            let Some(line) = r.follows else {
                self.pinned.push((r.item, r.version, true));
                if depth > 0 {
                    is(
                        link(r.item, r.version),
                        &self.layout.file(r.item, r.version),
                    );
                }
                continue;
            };
            let mut version = self.at(h.item, r, line);
            if self.known.away.contains(&version) {
                version = r.version;
                self.partly = true;
            }
            let Some(there) = held(self.layout, r.item, version) else {
                if !self.known.away.contains(&version) {
                    self.wants.push(Want::Version(r.item, version));
                }
                continue;
            };
            // released, and this is no release that says otherwise: it reads
            // what it was released with, by a record of its own
            if line == Follow::Main && self.release.is_none() {
                self.pinned.push((r.item, version, true));
                is(link_head(r.item, line), &self.layout.file(r.item, version));
                continue;
            }
            let follows = there
                .manifest
                .references
                .iter()
                .any(|r| r.follows.is_some());
            let there = match follows && depth < DEPTH {
                true => self.lay_out(&there, depth + 1),
                false => self.layout.file(r.item, version),
            };
            if !follows {
                self.pinned.push((r.item, version, true));
            }
            is(link_head(r.item, line), &there);
        }
        record
    }

    /// The sub-assembly `h` in a folder of its own, with a record of its own:
    /// its file there.
    fn lay_out(&mut self, h: &Held, depth: usize) -> PathBuf {
        let folder = (self.out.join(h.item.0.to_string())).join(h.version.0.to_string());
        let mut record = self.record(h, &folder, depth);
        let real = self.layout.file(h.item, h.version);
        let file = folder.join(real.file_name().unwrap_or(FILE.as_ref()));
        if !self.wants.is_empty() {
            return file;
        }
        record.real = relative(&folder, &real);
        let made = copy_folder(&self.layout.version(h.item, h.version), &folder)
            .and_then(|()| record.write(&folder));
        if let Err(e) = made {
            log::warn!("{} was not laid out as it was: {e}", h.version);
            self.partly = true;
            return real;
        }
        file
    }
}

/// The files of the version's folder `from` in `to` too: the same ones where
/// the system links files, for they never change.
fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let at = to.join(e.file_name());
        if e.file_name() == as_it_was::BESIDE || at.is_file() || !e.path().is_file() {
            continue;
        }
        #[cfg(unix)]
        if std::fs::hard_link(e.path(), &at).is_ok() {
            continue;
        }
        std::fs::copy(e.path(), &at)?;
    }
    Ok(())
}

/// The cache a file laid out by [`Then::lay_out`] is in, by its item's folder.
pub(crate) fn cache_of(item_dir: &Path) -> Option<&Path> {
    let all = item_dir.parent()?.parent()?;
    (all.file_name()? == AS_IT_WAS).then(|| all.parent())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdm_protocol::{BranchId, FileRef, Manifest, RefKind};

    /// A cache of its own, gone with it.
    struct Cache(PathBuf, Layout);

    impl Cache {
        fn new(name: &str) -> Cache {
            let root = std::env::temp_dir().join(format!("{name}-{}", uuid::Uuid::now_v7()));
            Cache(root.clone(), Layout::new(root))
        }

        /// A version taken in, `text` its file.
        fn commit(&self, item: ItemId, text: &str, manifest: Manifest) -> VersionId {
            let version = VersionId::new();
            let file = FileRef {
                sha256: String::new(),
                size: text.len() as u64,
            };
            let held = Held {
                item,
                version,
                file,
                manifest,
            };
            let folder = self.1.version(item, version);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(FILE), text).unwrap();
            std::fs::write(folder.join(HELD), serde_json::to_vec(&held).unwrap()).unwrap();
            version
        }

        /// A branch brought to `version`.
        fn moves(&self, item: ItemId, line: Follow, version: VersionId) {
            let held = held(&self.1, item, version).unwrap();
            let folder = self.1.head(item, line);
            std::fs::create_dir_all(&folder).unwrap();
            let head = Head {
                item,
                line,
                version,
                file: held.file,
                editing: false,
            };
            std::fs::write(folder.join(HEAD), serde_json::to_vec(&head).unwrap()).unwrap();
        }

        /// What the file of `item` at `version` names by `line` of `of`, read
        /// through the records from `folder`.
        fn reads(&self, folder: &Path, of: ItemId, line: Follow) -> PathBuf {
            let names = link_head(of, line).to_string_lossy().into_owned();
            let named = cad_files::paths::resolve(folder, &names);
            as_it_was::moved(folder)
                .get(&named)
                .cloned()
                .unwrap_or(named)
        }
    }

    impl Drop for Cache {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn follows(item: ItemId, version: VersionId, line: Follow) -> Reference {
        Reference {
            item,
            version,
            follows: Some(line),
            kind: RefKind::Component,
            count: 1,
            in_default: None,
            configurations: vec![],
            sets: vec![],
        }
    }

    /// A drawing of an assembly, committed after a part in it moved on and the
    /// assembly did not: opened once the part has moved on again, it reads the
    /// assembly with the part it was committed with, which neither the
    /// assembly's own commit nor its branch has.
    #[test]
    fn an_older_version_reads_what_it_was_committed_with_to_any_depth() {
        let c = Cache::new("as-it-was");
        let line = || Follow::Branch(BranchId::new());
        let (part, on) = (ItemId::new(), line());
        let (assembly, with) = (ItemId::new(), line());
        let first = c.commit(part, "18 mm", Manifest::default());
        c.moves(part, on, first);
        let uses = |r: Reference| Manifest {
            followed: followed(&c.1, std::slice::from_ref(&r)),
            references: vec![r],
            ..Default::default()
        };
        let a1 = c.commit(assembly, "shelf", uses(follows(part, first, on)));
        c.moves(assembly, with, a1);
        let second = c.commit(part, "40 mm", Manifest::default());
        c.moves(part, on, second);
        let drawing = ItemId::new();
        let d1 = c.commit(drawing, "drawing", uses(follows(assembly, a1, with)));
        let third = c.commit(part, "60 mm", Manifest::default());
        c.moves(part, on, third);

        let mut known = Known::default();
        let opened = Opened::Version(d1);
        assert_eq!(settle(&c.1, drawing, opened, &known), [Want::Release(d1)]);
        known.releases.insert(d1, None);
        assert_eq!(settle(&c.1, drawing, opened, &known), []);

        let shelf = c.reads(&c.1.version(drawing, d1), assembly, with);
        assert_eq!(std::fs::read_to_string(&shelf).unwrap(), "shelf");
        assert_eq!(as_it_was::real(&shelf), c.1.file(assembly, a1));
        let board = c.reads(shelf.parent().unwrap(), part, on);
        assert_eq!(std::fs::read_to_string(&board).unwrap(), "40 mm");
        // the branch itself goes on following
        let head = c.1.head(assembly, with);
        assert_eq!(c.reads(&head, part, on), c.1.head(part, on).join(FILE));
    }

    /// A released assembly that something being worked on follows by main reads
    /// what it was released with, whatever its parts' branches did since.
    #[test]
    fn what_follows_a_released_assembly_reads_it_as_it_was_released() {
        assert_eq!(crate::pdm_link::layout::BESIDE, as_it_was::BESIDE);
        let c = Cache::new("as-released");
        let on = Follow::Branch(BranchId::new());
        let (part, assembly, outer) = (ItemId::new(), ItemId::new(), ItemId::new());
        let first = c.commit(part, "released", Manifest::default());
        c.moves(part, on, first);
        let uses = |r: Reference| Manifest {
            followed: followed(&c.1, std::slice::from_ref(&r)),
            references: vec![r],
            ..Default::default()
        };
        let a1 = c.commit(assembly, "assembly", uses(follows(part, first, on)));
        c.moves(assembly, Follow::Main, a1);
        let draft = Follow::Branch(BranchId::new());
        let o1 = c.commit(outer, "outer", uses(follows(assembly, a1, Follow::Main)));
        c.moves(outer, draft, o1);
        let second = c.commit(part, "a later draft", Manifest::default());
        c.moves(part, on, second);

        let mut known = Known::default();
        known.releases.insert(a1, None);
        settle(&c.1, outer, Opened::Line(draft), &known);
        let inner = c.reads(&c.1.head(outer, draft), assembly, Follow::Main);
        let at = c.reads(inner.parent().unwrap(), part, on);
        assert_eq!(std::fs::read_to_string(&at).unwrap(), "released");
        // committed so, it reads the same as an older version of itself
        known.releases.insert(o1, None);
        assert_eq!(settle(&c.1, outer, Opened::Version(o1), &known), []);
        let inner = c.reads(&c.1.version(outer, o1), assembly, Follow::Main);
        assert_eq!(inner, c.1.file(assembly, a1));
        let at = c.reads(inner.parent().unwrap(), part, on);
        assert_eq!(std::fs::read_to_string(&at).unwrap(), "released");
        // released again with the newer part, it reads that
        let a2 = c.commit(assembly, "assembly", uses(follows(part, second, on)));
        c.moves(assembly, Follow::Main, a2);
        known.releases.insert(a2, None);
        settle(&c.1, outer, Opened::Line(draft), &known);
        let inner = c.reads(&c.1.head(outer, draft), assembly, Follow::Main);
        let at = c.reads(inner.parent().unwrap(), part, on);
        assert_eq!(std::fs::read_to_string(&at).unwrap(), "a later draft");
    }
}
