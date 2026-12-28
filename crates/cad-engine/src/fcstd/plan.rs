//! What one of FreeCAD's assemblies is made of, read before anything is built.
//!
//! A file there holds bodies, containers that place what is in them, and links
//! that place an object again, of the same file or another. Here an assembly
//! holds components, each a part or an assembly of its own. So each object that
//! is placed is a [`Def`], once however often it is used, in its own frame, and
//! each place it is used at is a [`Use`] of it in the assembly that holds it.
//!
//! Another file is looked for where the link says it is from the file the link
//! is in, and beside the assembly, and nowhere else ([`Files::find`]).

use super::*;
use crate::assembly::joined::{Ends, Within};
use cad_fcstd::Value;
use serde::{Deserialize, Serialize};
use std::path::{Component as Step, Path, PathBuf};

/// The most of each there may be: a file asking for more is not a real
/// assembly, or not one that could be worked with.
const MOST_FILES: usize = 500;
const MOST_BYTES: u64 = 4 << 30;
const MOST_DEFS: usize = 5_000;
const MOST_USES: usize = 20_000;
/// How deep assemblies may be in one another.
const DEEPEST_NESTED: usize = 32;

/// A file read, and where it is.
pub(super) struct Source {
    pub path: PathBuf,
    pub file: File,
    /// The solids a step of another uses up, or draws from.
    used_up: HashSet<String>,
    /// Those of them that show all the same: a body and its mirror image.
    still_shown: HashSet<String>,
}

impl Source {
    fn new(path: PathBuf, file: File) -> Source {
        let mut used_up: HashSet<String> = HashSet::new();
        let mut in_bodies: HashSet<&str> = HashSet::new();
        for o in file.objects() {
            used_up.extend(inputs(&file, o));
            used_up.extend(drawn_from(o).map(str::to_owned));
            // what is in a body is a step of it
            if o.kind == Kind::Body {
                in_bodies.extend(o.links("Group").iter().map(|l| l.object.as_str()));
            }
        }
        let still_shown = used_up
            .iter()
            .filter(|n| !in_bodies.contains(n.as_str()))
            .filter(|n| file.object(n).is_some_and(|o| o.shown == Some(true)))
            .cloned()
            .collect();
        used_up.extend(in_bodies.into_iter().map(str::to_owned));
        Source {
            path,
            file,
            used_up,
            still_shown,
        }
    }

    /// Whether `o` is a solid that stands by itself.
    fn is_result(&self, o: &Object) -> bool {
        (o.kind == Kind::Body || o.kind.is_step() || is_solid(o.kind))
            && (!self.used_up.contains(&o.name) || self.still_shown.contains(&o.name))
    }
}

/// The files an assembly is made of.
pub(super) struct Files {
    pub list: Vec<Source>,
    /// Each file asked for, and which of `list` it is, if it was read.
    known: HashMap<PathBuf, Option<usize>>,
    bytes: u64,
}

/// `path` with its `.` and `..` worked out, nothing asked of the disk.
fn plain_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for step in path.components() {
        match step {
            Step::CurDir => {}
            Step::ParentDir => {
                out.pop();
            }
            s => out.push(s),
        }
    }
    out
}

impl Files {
    /// Where the file a link in file `from` calls `name` may be: where it says
    /// from that file's folder, then beside that file and beside the assembly
    /// by its name. A whole path only where it is in the assembly's own folder:
    /// another computer's, or anywhere else on this one, is not the
    /// assembly's to open.
    fn places(&self, from: usize, name: &str) -> Vec<PathBuf> {
        let name = name.replace('\\', "/");
        let folder = |k: usize| {
            self.list[k]
                .path
                .parent()
                .unwrap_or(Path::new(""))
                .to_owned()
        };
        let (here, top) = (folder(from), folder(0));
        let drive = name.as_bytes().get(1) == Some(&b':');
        let mut out = vec![];
        if name.starts_with('/') || drive || name.contains("://") {
            let whole = plain_path(Path::new(&name));
            if whole.starts_with(&top) && !top.as_os_str().is_empty() {
                out.push(whole);
            }
        } else {
            out.push(plain_path(&here.join(&name)));
        }
        if let Some(last) = name.rsplit('/').next().filter(|l| !l.is_empty()) {
            out.push(here.join(last));
            out.push(top.join(last));
        }
        out.retain(|p| {
            p.extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| x.eq_ignore_ascii_case(cad_fcstd::EXTENSION))
        });
        out
    }

    /// The file a link in file `from` calls `name`, read; or where it was
    /// looked for first.
    fn find(&mut self, from: usize, name: &str) -> Result<usize, PathBuf> {
        let places = self.places(from, name);
        let first = places.first().cloned();
        for path in places {
            if let Some(k) = self.open(&path) {
                return Ok(k);
            }
        }
        Err(first.unwrap_or_else(|| {
            let name = name.replace('\\', "/");
            PathBuf::from(name.rsplit('/').next().unwrap_or_default())
        }))
    }

    fn open(&mut self, path: &Path) -> Option<usize> {
        if let Some(known) = self.known.get(path) {
            return *known;
        }
        let read = self.read(path);
        self.known.insert(path.to_owned(), read);
        read
    }

    fn read(&mut self, path: &Path) -> Option<usize> {
        // the same file by another way to it
        let whole = std::fs::canonicalize(path).ok()?;
        if let Some(Some(k)) = self.known.get(&whole) {
            return Some(*k);
        }
        let meta = std::fs::metadata(&whole).ok().filter(|m| m.is_file())?;
        let bytes = self.bytes + meta.len();
        if self.list.len() >= MOST_FILES || meta.len() > FILE_LIMIT || bytes > MOST_BYTES {
            log::warn!("a linked file is not read: there are too many, or it is too large");
            return None;
        }
        self.bytes = bytes;
        let file = match File::read(std::fs::read(&whole).ok()?) {
            Ok(f) => f,
            Err(why) => {
                log::warn!("a linked file does not read: {why}");
                return None;
            }
        };
        self.list.push(Source::new(path.to_owned(), file));
        let k = self.list.len() - 1;
        self.known.insert(whole, Some(k));
        Some(k)
    }
}

/// What something placed is, once however often it is placed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    /// An object of a file, in its own frame.
    Object(usize, String),
    /// All a file holds, as it opens as a part.
    Whole(usize),
    /// The shape an object keeps of a file that is not there.
    Kept(usize, String),
    /// A file that is not there.
    Lost(PathBuf),
}

pub(super) enum What {
    /// A part: all of file `.0`, or one object of it.
    Part(usize, Option<String>),
    /// The same, brought in by an add-on, which kept its shape in object `like`
    /// of file `.0`: that shape where the part is another by now.
    Brought {
        part: (usize, Option<String>),
        like: (usize, String),
    },
    /// The shape an object keeps, as geometry.
    Kept(usize, String),
    Assembly(Holds),
    /// A file that was not found where the link says.
    Lost(PathBuf),
}

/// What an assembly holds.
#[derive(Default)]
pub(super) struct Holds {
    /// The file and the object it is of.
    pub of: (usize, String),
    pub uses: Vec<Use>,
    /// Its joints' objects, and what is grounded, in the file it is of.
    pub joints: Vec<String>,
    pub grounded: HashSet<String>,
}

pub(super) struct Def {
    pub label: String,
    pub what: What,
}

/// One place something is used at.
#[derive(Clone, Debug)]
pub(super) struct Use {
    pub def: usize,
    /// The object that places it, and which of a row it is.
    pub name: String,
    pub nth: Option<usize>,
    /// What the user called it there, where they did.
    pub label: Option<String>,
    pub at: Placement,
    pub shown: bool,
    /// Fixed there.
    pub grounded: bool,
    /// Of a file that was not found, the object of it this is.
    pub of: Option<Of>,
}

/// An object of a file that was not found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Of {
    pub object: String,
    /// It is put over its own place in that file, not instead of it.
    pub over: bool,
}

/// Something of the file that no component was made of, and why.
#[derive(Clone, Debug)]
pub struct LeftOut {
    pub label: String,
    pub why: Text,
}

pub(super) struct Plan {
    pub files: Files,
    pub defs: Vec<Def>,
    by_key: HashMap<Key, usize>,
    /// What is being read, to stop at one inside itself.
    within: Vec<Key>,
    pub left_out: Vec<LeftOut>,
    said: HashSet<(usize, String)>,
    uses: usize,
    /// How many parts each def comes to, through every level.
    size: Vec<usize>,
}

/// Whether `o` is an assembly in one of the ways a file may have one: the
/// program's own, or an add-on's container.
fn is_assembly(o: &Object) -> bool {
    match o.kind {
        Kind::Assembly => true,
        Kind::Group => {
            o.has("AssemblyType") || o.text("Type").is_some_and(|t| t.starts_with("Assembly"))
        }
        _ => is_scripted_assembly(o),
    }
}

fn is_scripted_assembly(o: &Object) -> bool {
    o.is_script() && o.has("SolverType") && o.has("BuildShape")
}

/// The file an add-on's part was brought in from, where it says one.
fn brought_from(o: &Object) -> Option<&str> {
    o.is_script()
        .then(|| o.text("sourceFile"))
        .flatten()
        .filter(|s| !s.is_empty())
}

/// Whether `o` is an add-on's row of links to one object, with no shape of its
/// own.
fn is_linked_row(o: &Object) -> bool {
    o.kind == Kind::Scripted
        && o.has("PlacementList")
        && o.link("Base").is_some()
        && o.shape_entry().is_none()
}

fn is_link(o: &Object) -> bool {
    o.is_link() || is_linked_row(o)
}

/// What link `o` shows; none for a group of links.
fn linked(o: &Object) -> Option<&Link> {
    let row = || is_linked_row(o).then(|| o.link("Base")).flatten();
    o.link("LinkedObject").or_else(row)
}

/// How many a link is a row of; 0 for one that is no row.
fn row_count(o: &Object) -> usize {
    let name = if is_linked_row(o) {
        "Count"
    } else {
        "ElementCount"
    };
    usize::try_from(o.whole(name).unwrap_or(0)).unwrap_or(0)
}

/// Whether `o` is several solids as one whose shape the file does not keep: it
/// is what they are.
fn is_bare_compound(o: &Object) -> bool {
    o.kind == Kind::Compound && o.shape_entry().is_none() && !o.links("Links").is_empty()
}

/// What a container has in it.
fn children(o: &Object) -> &[Link] {
    if is_link(o) {
        o.links("ElementList")
    } else {
        o.links("Group")
    }
}

/// Whether a file is an assembly, not a part: it says so, or it has more of
/// others' than of its own.
pub(super) fn holds_an_assembly(file: &File) -> bool {
    let objects = file.objects();
    let away = objects
        .iter()
        .filter(|o| {
            (is_link(o) || o.kind == Kind::AssemblyLink) && linked(o).is_some_and(|l| l.outside)
                || brought_from(o).is_some()
        })
        .count();
    let own = objects
        .iter()
        .filter(|o| o.kind.is_step() || (is_solid(o.kind) && o.kind != Kind::Scripted))
        .count();
    2 * away > own
        || objects
            .iter()
            .any(|o| is_assembly(o) && holds_something(file, o, 0))
}

/// Whether an add-on's relations hold the parts of `file`: constraints between
/// them, or places on each other's frames.
pub(super) fn has_add_ons_relations(file: &File) -> bool {
    let pair = |o: &Object, a: &str, b: &str| o.is_script() && o.has(a) && o.has(b);
    file.objects().iter().any(|o| {
        pair(o, "Object1", "SubElement1")
            || pair(o, "object1", "subelement1")
            || o.text("AttachedTo").is_some_and(|t| !t.is_empty())
            || (is_scripted_assembly(o)
                && children(o).iter().any(|l| {
                    file.object(&l.object)
                        .is_some_and(|g| g.kind == Kind::Other && !children(g).is_empty())
                }))
    })
}

/// Whether anything in container `o` could be a component.
fn holds_something(file: &File, o: &Object, depth: usize) -> bool {
    depth < DEEPEST_NESTED
        && children(o).iter().any(|l| {
            file.object(&l.object).is_some_and(|c| {
                c.kind == Kind::Body
                    || (is_solid(c.kind) && children(c).is_empty())
                    || is_link(c)
                    || matches!(c.kind, Kind::Group | Kind::Assembly | Kind::AssemblyLink)
                    || (matches!(c.kind, Kind::Folder | Kind::Scripted)
                        && holds_something(file, c, depth + 1))
            })
        })
}

/// Each object once: a container lists what is in its folders both there and
/// itself.
fn once_each(uses: &mut Vec<Use>) {
    let mut seen: HashSet<(String, Option<usize>)> = HashSet::new();
    uses.retain(|u| seen.insert((u.name.clone(), u.nth)));
}

fn own_place(o: &Object) -> Placement {
    o.placement("Placement").unwrap_or(Placement::NONE)
}

/// A name FreeCAD or an add-on gave, which says nothing of what the thing is.
fn is_given(o: &Object, label: &str) -> bool {
    let stem = label
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .trim_end_matches('_');
    let kind = o.type_name.rsplit("::").next().unwrap_or_default();
    stem.is_empty()
        || stem == kind
        || GIVEN.contains(&stem)
        || matches!(stem, "Body" | "Link" | "Model" | "Assembly" | "Part")
}

impl Plan {
    /// What `file`, at `path`, holds; the def that is the assembly itself is the
    /// last one.
    pub fn read(path: &Path, file: File, label: &str) -> Result<Plan, Text> {
        let mut plan = Plan {
            files: Files {
                list: vec![Source::new(path.to_owned(), file)],
                known: HashMap::from([(path.to_owned(), Some(0))]),
                bytes: 0,
            },
            defs: vec![],
            by_key: HashMap::new(),
            within: vec![],
            left_out: vec![],
            said: HashSet::new(),
            uses: 0,
            size: vec![],
        };
        if let Ok(whole) = std::fs::canonicalize(path) {
            plan.files.known.insert(whole, Some(0));
        }
        plan.top(label)?;
        if plan.uses > MOST_USES || plan.size.iter().any(|n| *n > MOST_USES) {
            return Err(words::TOO_MANY_COMPONENTS.into());
        }
        Ok(plan)
    }

    fn object(&self, file: usize, name: &str) -> Option<&Object> {
        self.files.list[file].file.object(name)
    }

    /// The assembly a file opens as: the one it has, or all it shows.
    fn top(&mut self, label: &str) -> Result<(), Text> {
        let file = &self.files.list[0].file;
        let assemblies: Vec<&Object> = file
            .objects()
            .iter()
            .filter(|o| is_assembly(o) && holds_something(file, o, 0))
            .collect();
        // those in another, or that another links
        let mut inner: HashSet<&str> = HashSet::new();
        let mut held: HashSet<&str> = HashSet::new();
        for o in file.objects() {
            for l in children(o).iter().chain(o.links("ElementList")) {
                held.insert(&l.object);
            }
            if let Some(l) = linked(o).filter(|l| !l.outside) {
                inner.insert(&l.object);
            }
        }
        for a in &assemblies {
            let mut next: Vec<&str> = children(a).iter().map(|l| l.object.as_str()).collect();
            let mut seen: HashSet<&str> = HashSet::new();
            while let Some(o) = next.pop().and_then(|n| file.object(n)) {
                if seen.insert(&o.name) {
                    next.extend(children(o).iter().map(|l| l.object.as_str()));
                }
            }
            inner.extend(seen.into_iter().filter(|n| *n != a.name));
        }
        let mut roots: Vec<String> = assemblies
            .iter()
            .filter(|o| !inner.contains(o.name.as_str()))
            .map(|o| o.name.clone())
            .collect();
        if roots.is_empty() {
            // what nothing holds; what only links show is not a component
            // itself where it is hidden
            roots = file
                .objects()
                .iter()
                .filter(|o| !held.contains(o.name.as_str()))
                .filter(|o| !(o.shown == Some(false) && inner.contains(o.name.as_str())))
                .map(|o| o.name.clone())
                .collect();
        }
        let of = |plan: &Plan, name: &str| -> Option<Key> {
            let o = plan.object(0, name)?;
            (is_assembly(o) || o.kind == Kind::Group).then(|| Key::Object(0, name.to_owned()))
        };
        let placed: Vec<&String> = roots
            .iter()
            .filter(|n| {
                self.object(0, n)
                    .is_some_and(|o| self.could_be_placed(0, o))
            })
            .collect();
        let top = match placed.as_slice() {
            [one] => of(self, one).map(|k| (k, (*one).clone())),
            _ => None,
        };
        if let Some((key, name)) = top {
            self.within.push(key);
            let holds = self.holds(0, &name, 0);
            self.within.pop();
            self.add(label.to_owned(), What::Assembly(holds));
            return Ok(());
        }
        let mut holds = Holds::default();
        for name in &roots {
            self.place(0, name, &Placement::NONE, true, 0, &mut holds.uses);
        }
        once_each(&mut holds.uses);
        self.add(label.to_owned(), What::Assembly(holds));
        Ok(())
    }

    /// Whether `o` places anything.
    fn could_be_placed(&self, file: usize, o: &Object) -> bool {
        let source = &self.files.list[file];
        source.is_result(o)
            || is_link(o)
            || matches!(o.kind, Kind::Assembly | Kind::AssemblyLink)
            || (matches!(o.kind, Kind::Group | Kind::Folder) && holds_something(&source.file, o, 0))
    }

    fn add(&mut self, label: String, what: What) -> usize {
        let size = match &what {
            What::Assembly(h) => h
                .uses
                .iter()
                .fold(0usize, |n, u| n.saturating_add(self.size[u.def])),
            _ => 1,
        };
        self.size.push(size);
        self.defs.push(Def { label, what });
        self.defs.len() - 1
    }

    /// Says once of object `o`, however often it is used, why it is left out.
    fn leave_out(&mut self, file: usize, o: &Object, why: impl Into<Text>) {
        if self.said.insert((file, o.name.clone())) {
            self.left_out.push(LeftOut {
                label: o.label.clone(),
                why: why.into(),
            });
        }
    }

    /// Says of each mesh in `o`, or `o` itself, that it is left out.
    fn leave_meshes_out(&mut self, file: usize, o: &Object, depth: usize) {
        if o.kind == Kind::Mesh {
            self.leave_out(file, o, words::IS_A_MESH);
        } else if matches!(o.kind, Kind::Group | Kind::Folder) && depth < DEEPEST_NESTED {
            for l in children(o) {
                if let Some(c) = self.object(file, &l.object).cloned() {
                    self.leave_meshes_out(file, &c, depth + 1);
                }
            }
        }
    }

    /// What container `name` holds, each in the container's own frame.
    fn holds(&mut self, file: usize, name: &str, depth: usize) -> Holds {
        let mut out = Holds {
            of: (file, name.to_owned()),
            ..Default::default()
        };
        let Some(o) = self.object(file, name).cloned() else {
            return out;
        };
        (out.joints, out.grounded) = self.joints_in(file, &o);
        for l in children(&o).to_vec() {
            self.place(
                file,
                &l.object,
                &Placement::NONE,
                true,
                depth,
                &mut out.uses,
            );
        }
        once_each(&mut out.uses);
        for u in &mut out.uses {
            u.grounded = out.grounded.contains(&u.name)
                // an add-on's own word for it
                || self.object(file, &u.name).is_some_and(|o| o.is_on("fixedPosition"));
        }
        out
    }

    /// The joints of assembly `o`, and what it grounds: in it or in the group
    /// it keeps them in, not an assembly's inside it.
    fn joints_in(&self, file: usize, o: &Object) -> (Vec<String>, HashSet<String>) {
        let (mut joints, mut grounded) = (vec![], HashSet::new());
        let mut seen: HashSet<&str> = HashSet::new();
        let mut next: Vec<&Link> = o.links("Group").iter().rev().collect();
        while let Some(l) = next.pop() {
            let Some(c) = self.object(file, &l.object) else {
                continue;
            };
            if !seen.insert(&c.name) {
                continue;
            }
            if c.has("JointType") {
                joints.push(c.name.clone());
            } else if let Some(l) = c.link("ObjectToGround") {
                grounded.insert(l.object.clone());
            } else if matches!(c.kind, Kind::Folder | Kind::Other) {
                next.extend(c.links("Group").iter().rev());
            }
        }
        (joints, grounded)
    }

    /// Object `name` put where it is in what holds it, `at` where that puts what
    /// is in it: as a component, or several.
    fn place(
        &mut self,
        file: usize,
        name: &str,
        at: &Placement,
        shown: bool,
        depth: usize,
        out: &mut Vec<Use>,
    ) {
        let Some(o) = self.object(file, name).cloned() else {
            return;
        };
        if depth > DEEPEST || self.uses > MOST_USES || self.defs.len() > MOST_DEFS {
            self.uses = self.uses.max(MOST_USES + 1);
            return;
        }
        let shown_here = shown && o.shown != Some(false);
        let here = at.over(&own_place(&o));
        match o.kind {
            // hiding a folder there hides nothing by itself
            Kind::Folder => {
                for l in children(&o).to_vec() {
                    self.place(file, &l.object, at, shown, depth + 1, out);
                }
                return;
            }
            _ if is_link(&o) && linked(&o).is_none() => {
                for l in o.links("ElementList").to_vec() {
                    self.place(file, &l.object, &here, shown_here, depth + 1, out);
                }
                return;
            }
            // an add-on's own holder of parts: what holds its relations is no
            // shape's kind
            Kind::Scripted if !o.links("Group").is_empty() && !is_assembly(&o) => {
                for l in children(&o).to_vec() {
                    self.place(file, &l.object, &here, shown_here, depth + 1, out);
                }
                return;
            }
            _ => {}
        }
        if !self.could_be_placed(file, &o) && brought_from(&o).is_none() && !is_assembly(&o) {
            self.leave_meshes_out(file, &o, 0);
            return;
        }
        // of an element an add-on names for its joints, not a part
        let whole = |o: &Object| linked(o).is_none_or(|l| l.elements.is_empty());
        if !whole(&o) {
            return;
        }
        let places = self.row(file, &o);
        let Some((def, inside)) = self.what(file, &o, depth) else {
            return;
        };
        let of = match self.defs[def].what {
            What::Lost(_) => self.of_lost(file, &o),
            _ => None,
        };
        let label = (!is_given(&o, &o.label)).then(|| o.label.clone());
        let mut put = |nth: Option<usize>, p: Placement, shown: bool| {
            self.uses += 1;
            out.push(Use {
                def,
                name: o.name.clone(),
                nth,
                label: label.clone(),
                at: p.over(&inside),
                shown,
                grounded: false,
                of: of.clone(),
            });
        };
        match places {
            None => put(None, here, shown_here),
            Some(row) => {
                for (i, (p, shown)) in row.iter().enumerate() {
                    put(Some(i), here.over(p), shown_here && *shown);
                }
            }
        }
    }

    /// Where a link that is a row of its object puts each, and whether it
    /// shows; none for one that is no row.
    fn row(&self, file: usize, o: &Object) -> Option<Vec<(Placement, bool)>> {
        let count = row_count(o);
        if count == 0 {
            return None;
        }
        // an object for each, or a list of places
        let each: Vec<(Placement, bool)> = o
            .links("ElementList")
            .iter()
            .filter_map(|l| self.object(file, &l.object))
            .map(|e| (own_place(e), e.shown != Some(false)))
            .collect();
        if !each.is_empty() {
            return Some(each);
        }
        let list = o
            .shape_of("PlacementList")
            .and_then(|e| self.files.list[file].file.entry(e).ok()?)
            .and_then(|b| cad_fcstd::places(&b))
            .unwrap_or_default();
        Some(
            (0..count.min(MOST_USES + 1))
                .map(|i| (list.get(i).copied().unwrap_or(Placement::NONE), true))
                .collect(),
        )
    }

    /// What `o` shows, its own place apart: the def, and where that is in it.
    fn what(&mut self, file: usize, o: &Object, depth: usize) -> Option<(usize, Placement)> {
        if let Some(name) = brought_from(o) {
            let name = name.to_owned();
            return self.brought(file, o, &name).map(|d| (d, Placement::NONE));
        }
        let Some(link) = linked(o).cloned() else {
            let key = Key::Object(file, o.name.clone());
            return self.def(key, o, depth).map(|d| (d, Placement::NONE));
        };
        if larger(o) {
            self.leave_out(file, o, words::IS_SCALED);
            return None;
        }
        // one that moves what is in it itself has it at places of its own
        if o.kind == Kind::AssemblyLink
            && !o.links("Group").is_empty()
            && (!o.is_on("Rigid") && o.has("Rigid"))
        {
            let key = Key::Object(file, o.name.clone());
            return self.def(key, o, depth).map(|d| (d, Placement::NONE));
        }
        let to = if link.outside {
            match self.files.find(file, &link.file) {
                Ok(k) => k,
                Err(at) => {
                    // an assembly keeps its own list of what was in it
                    if o.kind == Kind::AssemblyLink && !o.links("Group").is_empty() {
                        let key = Key::Object(file, o.name.clone());
                        return self.def(key, o, depth).map(|d| (d, Placement::NONE));
                    }
                    let label = file_label(&at);
                    let known = self.by_key.get(&Key::Lost(at.clone())).copied();
                    let def = known.unwrap_or_else(|| {
                        let d = self.add(label, What::Lost(at.clone()));
                        self.by_key.insert(Key::Lost(at), d);
                        d
                    });
                    return Some((def, Placement::NONE));
                }
            }
        } else {
            file
        };
        let Some(target) = self.object(to, &link.object).cloned() else {
            self.leave_out(file, o, words::LINKS_TO_NOTHING);
            return None;
        };
        if depth > DEEPEST {
            return None;
        }
        // over the linked object's own place, or instead of it
        let own = if o.is_on("LinkTransform") {
            own_place(&target)
        } else {
            Placement::NONE
        };
        let row = row_count(&target) > 0;
        if linked(&target).is_some() && !row {
            let (def, inside) = self.what(to, &target, depth + 1)?;
            return Some((def, own.over(&inside)));
        }
        let key = Key::Object(to, target.name.clone());
        self.def(key, &target, depth + 1).map(|d| (d, own))
    }

    /// Which object of a file that was not found `o` is a use of.
    fn of_lost(&mut self, mut file: usize, o: &Object) -> Option<Of> {
        let mut o = o.clone();
        for _ in 0..=DEEPEST {
            let link = linked(&o)?.clone();
            if link.outside {
                match self.files.find(file, &link.file) {
                    Ok(k) => file = k,
                    Err(_) => {
                        return Some(Of {
                            object: link.object,
                            over: o.is_on("LinkTransform"),
                        });
                    }
                }
            }
            o = self.object(file, &link.object)?.clone();
        }
        None
    }

    /// The def of `o`, an object of the file `key` says, in its own frame.
    fn def(&mut self, key: Key, o: &Object, depth: usize) -> Option<usize> {
        if let Some(d) = self.by_key.get(&key) {
            return Some(*d);
        }
        let Key::Object(file, name) = &key else {
            return None;
        };
        let (file, name) = (*file, name.clone());
        // one inside itself
        if self.within.contains(&key) || self.within.len() > DEEPEST_NESTED {
            self.leave_out(file, o, words::IS_INSIDE_ITSELF);
            return None;
        }
        let what = if self.is_part(file, o) {
            self.leave_meshes_out(file, o, 0);
            if !self.has_a_shape(file, o) {
                // (an empty body or container is nothing to miss)
                let source = &self.files.list[file].file;
                let made = |l: &Link| {
                    (source.object(&l.object)).is_some_and(|c| c.kind.is_step() || is_solid(c.kind))
                };
                let holds = matches!(o.kind, Kind::Body | Kind::Group);
                if !holds || children(o).iter().any(made) {
                    self.leave_out(file, o, words::GEOMETRY_NOT_IN_FILE);
                }
                return None;
            }
            What::Part(file, Some(name.clone()))
        } else if is_bare_compound(o) {
            self.within.push(key.clone());
            let mut holds = Holds {
                of: (file, name.clone()),
                ..Default::default()
            };
            for l in o.links("Links") {
                let Some(m) = self.object(file, &l.object).cloned() else {
                    continue;
                };
                if let Some((def, inside)) = self.what(file, &m, depth + 1) {
                    self.uses += 1;
                    holds.uses.push(Use {
                        def,
                        name: m.name.clone(),
                        nth: None,
                        label: None,
                        at: own_place(&m).over(&inside),
                        // it shows as they do, though each is hidden for it
                        shown: true,
                        grounded: false,
                        of: None,
                    });
                }
            }
            self.within.pop();
            What::Assembly(holds)
        } else if is_link(o) && row_count(o) > 0 {
            // a row used as one thing
            self.within.push(key.clone());
            let mut holds = Holds {
                of: (file, name.clone()),
                ..Default::default()
            };
            let places = self.row(file, o).unwrap_or_default();
            if let Some((def, inside)) = self.what(file, o, depth + 1) {
                for (i, (p, shown)) in places.iter().enumerate() {
                    self.uses += 1;
                    holds.uses.push(Use {
                        def,
                        name: name.clone(),
                        nth: Some(i),
                        label: None,
                        at: p.over(&inside),
                        shown: *shown,
                        grounded: false,
                        of: None,
                    });
                }
            }
            self.within.pop();
            What::Assembly(holds)
        } else {
            self.within.push(key.clone());
            let holds = self.holds(file, &name, depth + 1);
            self.within.pop();
            What::Assembly(holds)
        };
        if let What::Assembly(h) = &what
            && h.uses.is_empty()
        {
            return None;
        }
        let label = self.label_of(file, o);
        let d = self.add(label, what);
        self.by_key.insert(key, d);
        Some(d)
    }

    /// Whether `o` is a part: a solid, or a container of nothing but solids.
    fn is_part(&self, file: usize, o: &Object) -> bool {
        let source = &self.files.list[file];
        if is_scripted_assembly(o) || is_bare_compound(o) {
            return false;
        }
        if source.is_result(o) || o.kind == Kind::Body || is_solid(o.kind) || o.kind.is_step() {
            return true;
        }
        if o.kind != Kind::Group || o.has("AssemblyType") && holds_links(&source.file, o, 0) {
            return false;
        }
        only_solids(&source.file, o, 0)
    }

    /// Whether the file keeps a shape for anything `o` is made of: an add-on's
    /// helper has none, and is no part.
    fn has_a_shape(&self, file: usize, o: &Object) -> bool {
        let file = &self.files.list[file].file;
        let kept = |o: &Object| {
            o.shape_entry()
                .is_some_and(|e| matches!(file.entry(e), Ok(Some(_))))
        };
        if o.kind == Kind::Body || o.kind == Kind::Group {
            return made_of(file, o)
                .into_iter()
                .filter_map(|n| file.object(n))
                .any(|o| {
                    (o.kind == Kind::Body || o.kind.is_step() || is_solid(o.kind)) && kept(o)
                });
        }
        kept(o)
    }

    /// What an add-on brought in from the file `name`: that file as a part, or
    /// the one object of it named, or the shape the assembly keeps of it.
    fn brought(&mut self, file: usize, o: &Object, name: &str) -> Option<usize> {
        let found = self.files.find(file, name);
        let some = o.text("sourcePart").filter(|s| !s.is_empty());
        let one = |k: usize| {
            let named = |x: &&Object| Some(x.label.as_str()) == some;
            self.files.list[k].file.objects().iter().find(named)
        };
        let key = match &found {
            // (one it cannot make a part of alone is there as its shape)
            Ok(k) if some.is_some() => match one(*k).filter(|x| self.is_part(*k, x)) {
                Some(x) => Key::Object(*k, x.name.clone()),
                None => Key::Kept(file, o.name.clone()),
            },
            Ok(k) if !holds_an_assembly(&self.files.list[*k].file) => Key::Whole(*k),
            _ => Key::Kept(file, o.name.clone()),
        };
        if let Some(d) = self.by_key.get(&key) {
            return Some(*d);
        }
        let shaped = self.has_a_shape(file, o);
        let like = (file, o.name.clone());
        let what = match (&key, &found) {
            (Key::Object(k, name), _) if shaped => What::Brought {
                part: (*k, Some(name.clone())),
                like,
            },
            (Key::Whole(k), _) if shaped => What::Brought {
                part: (*k, None),
                like,
            },
            (Key::Whole(k), _) => What::Part(*k, None),
            (Key::Object(k, name), _) => What::Part(*k, Some(name.clone())),
            _ if shaped => What::Kept(file, o.name.clone()),
            (_, Err(at)) => What::Lost(at.clone()),
            _ => return None,
        };
        let label = match some {
            Some(part) => part.to_owned(),
            None => file_label(Path::new(&name.replace('\\', "/"))),
        };
        let d = self.add(label, what);
        self.by_key.insert(key, d);
        Some(d)
    }

    /// What `o` is called: as the user calls it, or, where only FreeCAD did, as
    /// its file is.
    fn label_of(&self, file: usize, o: &Object) -> String {
        if !is_given(o, &o.label) {
            return o.label.clone();
        }
        // what holds it says more than "Body"
        let source = &self.files.list[file];
        let holder =
            source.file.objects().iter().find(|g| {
                g.kind == Kind::Group && g.links("Group").iter().any(|l| l.object == o.name)
            });
        if let Some(h) = holder.filter(|h| !is_given(h, &h.label) && !is_assembly(h)) {
            return h.label.clone();
        }
        if file > 0 {
            return file_label(&source.path);
        }
        o.label.clone()
    }
}

/// Whether a link shows its object at another size.
fn larger(o: &Object) -> bool {
    let off = |v: f64| (v - 1.0).abs() > 1e-9;
    o.number("Scale").is_some_and(off)
        || o.vector("ScaleVector")
            .is_some_and(|v| v.into_iter().any(off))
}

fn file_label(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Whether container `o` holds a link, however deep in folders.
fn holds_links(file: &File, o: &Object, depth: usize) -> bool {
    depth < DEEPEST_NESTED
        && children(o).iter().any(|l| {
            file.object(&l.object).is_some_and(|c| {
                is_link(c) || (c.kind == Kind::Folder && holds_links(file, c, depth + 1))
            })
        })
}

/// Whether all container `o` places is its own solids.
fn only_solids(file: &File, o: &Object, depth: usize) -> bool {
    depth < DEEPEST_NESTED
        && children(o).iter().all(|l| {
            file.object(&l.object).is_none_or(|c| match c.kind {
                Kind::Folder => only_solids(file, c, depth + 1),
                // an empty one is nothing
                Kind::Group => !holds_something(file, c, 0),
                Kind::Assembly | Kind::AssemblyLink => false,
                _ => !is_link(c) && brought_from(c).is_none(),
            })
        })
}

/// A joint of the file, as it says itself.
pub(super) struct Said {
    pub label: String,
    pub kind: String,
    /// Each side: what it is on, by the way down to it from the assembly, the
    /// element, and its frame in that object.
    pub sides: [Option<SaidSide>; 2],
    pub distance: f64,
    pub angle: f64,
    /// Kept in the file but holding nothing.
    pub off: bool,
    /// How far the second side may go, seen from the first.
    pub within: Within,
}

pub(super) struct SaidSide {
    pub way: Vec<String>,
    /// `Face6`; empty: the object itself.
    pub element: String,
    pub at: Placement,
    pub offset: Placement,
}

/// What joint `o` says, as each version writes it.
pub(super) fn said_joint(o: &Object) -> Said {
    // before they had names of their own in the file, by their place
    const KINDS: [&str; 13] = [
        "Fixed",
        "Revolute",
        "Cylindrical",
        "Slider",
        "Ball",
        "Distance",
        "Parallel",
        "Perpendicular",
        "Angle",
        "RackPinion",
        "Screw",
        "Gears",
        "Belt",
    ];
    let kind = o
        .choice("JointType")
        .or_else(|| {
            let at = usize::try_from(o.whole("JointType")?).ok()?;
            KINDS.get(at).copied()
        })
        .unwrap_or_default()
        .to_owned();
    let side = |n: usize| -> Option<SaidSide> {
        let numbered = |p: &str| format!("{p}{n}");
        let at = o.placement(&numbered("Placement"))?;
        let offset = o.placement(&numbered("Offset")).unwrap_or(Placement::NONE);
        let link = o
            .link(&numbered("Reference"))
            .or_else(|| o.link(&numbered("Object")))?;
        if link.outside {
            return None;
        }
        let mut way = vec![];
        // the part it moves, where that is said apart
        if let Some(part) = o
            .link(&numbered("Part"))
            .filter(|p| p.object != link.object)
        {
            way.push(part.object.clone());
        }
        way.push(link.object.clone());
        let path = link.paths.first().map(String::as_str).unwrap_or("");
        // one whose element is gone there
        if path.contains('?') {
            return None;
        }
        let mut steps: Vec<&str> = path.split('.').collect();
        let element = steps.pop().unwrap_or_default().to_owned();
        // (how an element came to be is written between, after a `;`)
        way.extend(
            steps
                .into_iter()
                .filter(|s| !s.is_empty() && !s.starts_with(';'))
                .map(str::to_owned),
        );
        Some(SaidSide {
            way,
            element,
            at,
            offset,
        })
    };
    // each end by a switch of its own, and the two swapped where they cross
    let ends = |of: &str| -> Ends {
        let end = |which: &str| {
            o.is_on(&format!("Enable{of}{which}"))
                .then(|| o.number(&format!("{of}{which}")).unwrap_or(0.0))
        };
        match [end("Min"), end("Max")] {
            [Some(a), Some(b)] if a > b => [Some(b), Some(a)],
            ends => ends,
        }
    };
    let (mut slide, mut turn) = ([None; 2], [None; 2]);
    if matches!(kind.as_str(), "Slider" | "Cylindrical") {
        slide = ends("Length");
    }
    if matches!(kind.as_str(), "Revolute" | "Cylindrical") {
        turn = ends("Angle");
    }
    Said {
        label: o.label.clone(),
        sides: [side(1), side(2)],
        distance: o.number("Distance").unwrap_or(0.0),
        // an angle was a distance once
        angle: o
            .number("Angle")
            .or_else(|| o.number("Distance"))
            .unwrap_or(0.0),
        off: o.is_on("Suppressed") || matches!(o.get("Activated"), Some(Value::Switch(false))),
        within: Within { slide, turn },
        kind,
    }
}

impl Plan {
    /// Which use of assembly `holds` a joint's side is on, and where the object
    /// it is said on is in that use's def; no use where it is on what is drawn
    /// in the assembly itself, which stands still there: its planes, a sketch.
    pub fn side_on(&self, holds: &Holds, side: &SaidSide) -> Option<(Option<usize>, Placement)> {
        let mut file = holds.of.0;
        if let Some(at) = self.on_itself(holds, side) {
            return Some((None, at));
        }
        let mut way = side.way.iter().map(String::as_str).peekable();
        // down to the component, past what holds the assembly and its folders
        let at = loop {
            let name = way.next()?;
            let mut mine = (0..holds.uses.len()).filter(|i| holds.uses[*i].name == name);
            let Some(first) = mine.next() else {
                // one of a row, by an object of its own
                let row = self.files.list[file].file.objects().iter().find_map(|o| {
                    let nth = o
                        .links("ElementList")
                        .iter()
                        .position(|l| l.object == name)?;
                    (0..holds.uses.len())
                        .find(|i| holds.uses[*i].name == o.name && holds.uses[*i].nth == Some(nth))
                });
                match row {
                    Some(i) => break i,
                    None => continue,
                }
            };
            if holds.uses[first].nth.is_none() {
                break first;
            }
            let nth = way.next()?;
            let named = self
                .object(file, name)
                .and_then(|o| o.links("ElementList").iter().position(|l| l.object == nth));
            let nth = named.or_else(|| nth.parse().ok())?;
            break (first..holds.uses.len())
                .find(|i| holds.uses[*i].name == name && holds.uses[*i].nth == Some(nth))?;
        };
        let used = &holds.uses[at];
        let mut o = self.object(file, &used.name)?;
        let mut place = Placement::NONE;
        // in the component's own frame until the first name inside it
        let mut inside = false;
        for _ in 0..DEEPEST_NESTED {
            // through a link to what it shows, which the component is of
            let mut undone = Placement::NONE;
            let mut over = Placement::NONE;
            for _ in 0..DEEPEST_NESTED {
                // an assembly linked whole has its own objects for what is in it
                let listed = o.kind == Kind::AssemblyLink
                    && way
                        .peek()
                        .is_some_and(|n| children(o).iter().any(|l| l.object == *n));
                let Some(l) = linked(o).filter(|_| !listed) else {
                    break;
                };
                let to = match l.outside {
                    true => self.files.known_from(file, &l.file)?,
                    false => file,
                };
                let target = self.object(to, &l.object)?;
                if o.is_on("LinkTransform") {
                    undone = own_place(target).inverse().over(&undone);
                    over = over.over(&own_place(target));
                }
                (file, o) = (to, target);
            }
            // a body's steps are where it is, and a solid is the last there is
            let next = match o.kind {
                k if k.is_step() || is_solid(k) => None,
                k => way
                    .by_ref()
                    .filter_map(|n| self.object(file, n))
                    .find(|x| k != Kind::Body || !x.kind.is_step()),
            };
            let Some(next) = next else {
                // the frame is said in the link's, not in what it shows
                if !inside {
                    place = undone;
                }
                break;
            };
            if inside {
                place = place.over(&over);
            }
            place = place.over(&own_place(next));
            inside = true;
            o = next;
        }
        Some((Some(at), place))
    }

    /// Where a joint's side is that is on nothing the assembly holds but on its
    /// own planes, or a sketch, a plane or a frame drawn in it.
    fn on_itself(&self, holds: &Holds, side: &SaidSide) -> Option<Placement> {
        let file = holds.of.0;
        let me = self.object(file, &holds.of.1)?;
        let mut way = side.way.iter().filter_map(|n| self.object(file, n));
        let first = way.find(|o| o.name != me.name && o.kind != Kind::Folder)?;
        let drawn = first.kind == Kind::Sketch
            || first.kind.is_datum()
            || matches!(
                first.kind,
                Kind::Origin | Kind::OriginPlane | Kind::OriginAxis | Kind::OriginPoint
            );
        let mine = holds.uses.iter().any(|u| u.name == first.name);
        (drawn && !mine).then(|| way.fold(own_place(first), |place, o| place.over(&own_place(o))))
    }
}

impl Files {
    /// The file a link in `from` names, where it was read.
    fn known_from(&self, from: usize, name: &str) -> Option<usize> {
        self.places(from, name)
            .iter()
            .find_map(|p| self.known.get(p).copied().flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Where a link in the assembly at `/a/b/Top.FCStd` looks for `name`.
    fn looked(name: &str) -> Vec<PathBuf> {
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let options = zip::write::SimpleFileOptions::default();
        out.start_file("Document.xml", options).unwrap();
        let xml = include_str!("../../tests/files/fcstd-box.xml");
        out.write_all(xml.as_bytes()).unwrap();
        let file = File::read(out.finish().unwrap().into_inner()).unwrap();
        let files = Files {
            list: vec![Source::new("/a/b/Top.FCStd".into(), file)],
            known: HashMap::new(),
            bytes: 0,
        };
        let mut at = files.places(0, name);
        at.dedup();
        at
    }

    #[test]
    fn a_linked_file_is_looked_for_where_it_is_said_and_beside_and_nowhere_else() {
        // (compared as paths: each system writes its own separators)
        let at = |all: &[&str]| all.iter().map(PathBuf::from).collect::<Vec<_>>();
        let beside = "/a/b/Lever.FCStd";
        assert_eq!(
            looked("parts/Lever.FCStd"),
            at(&["/a/b/parts/Lever.FCStd", beside])
        );
        assert_eq!(
            looked("..\\common\\Lever.FCStd"),
            at(&["/a/common/Lever.FCStd", beside])
        );
        // a whole path only in the assembly's own folder
        assert_eq!(
            looked("/a/b/c/Lever.FCStd"),
            at(&["/a/b/c/Lever.FCStd", beside])
        );
        for away in [
            "/a/Lever.FCStd",
            "/a/b/../../etc/Lever.FCStd",
            "C:\\work\\Lever.FCStd",
            "\\\\server\\work\\Lever.FCStd",
            "https://example.com/Lever.FCStd",
        ] {
            assert_eq!(looked(away), at(&[beside]), "{away}");
        }
        assert!(looked("../secret.txt").is_empty());
    }
}
