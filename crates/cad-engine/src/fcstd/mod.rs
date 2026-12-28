//! Opens FreeCAD's part files as parts: each of the file's steps made again by
//! the tool a user would make it with, so that it edits as any other.
//!
//! The file keeps the shape its part had after each step, and that decides:
//! a step made here must come out as that shape ([`saved::Saved::matches`]) or
//! it is not kept. One that does not, that there is no tool for, or whose faces
//! and edges cannot be found for certain, comes in as the shape the file has
//! for it ([`How::Fixed`]) and the next step goes on from there. So the part is
//! never something else than the file's; at worst some of it does not edit.
//!
//! - [`sketch`]: a sketch, its relations, and the plane it is on.
//! - [`steps`]: what each kind of step is here.
//! - [`saved`]: the file's shapes, compared, and elements found by them.
//!
//! The steps go in the timeline in the order they build on each other, one
//! body after another. What a body stands in (a group with a place of its own)
//! is a Move after its last step, since its sketches and steps are all said
//! where the body itself is.

mod assembly;
mod numbers;
mod plan;
mod saved;
mod sketch;
mod steps;

pub use crate::doc::Doc;
use crate::doc::{AXES, ORIGIN, PART, PLANES};
use crate::part::{Upto, body_id_name};
pub use assembly::{AssemblyReport, JointCame, NoJoint, leaves, open_assembly, outline};
use cad_core::ids::{ElementName, ObjectName};
use cad_fcstd::{File, Kind, Link, Object, Placement};
use cad_features::rematch::BodyIndex;
use cad_features::{Datum, Feature, Plane, Unmade, maker_of};
use cad_model::ObjectId;
use cad_occt::{Cancel, Shape};
use cad_protocol::methods::feature::{PickRef, ToolCall};
use cad_protocol::methods::sketch::BasePlane;
use cad_words::Text;
use cad_words::engine::fcstd as words;
pub use plan::LeftOut;
use saved::Saved;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Why a step was not made with a tool here.
#[derive(Clone, Debug)]
pub struct Why {
    /// What an Import that stands for the step keeps of it.
    kind: Option<Unmade>,
    /// In the user's words, after the step's name.
    pub text: Text,
    /// More of it, for the log and for whoever works on this.
    pub detail: String,
}

impl Why {
    fn new(text: impl Into<Text>, detail: impl Into<String>) -> Why {
        Why {
            kind: None,
            text: text.into(),
            detail: detail.into(),
        }
    }

    fn of(kind: Unmade, detail: impl Into<String>) -> Why {
        Why {
            kind: Some(kind),
            ..Why::new(said(kind), detail)
        }
    }

    /// Whether an add-on's script made the step.
    pub fn is_an_add_ons(&self) -> bool {
        self.kind == Some(Unmade::AddOn)
    }

    /// There is no tool for that kind of step.
    fn kind(what: &str) -> Why {
        Why::of(Unmade::NoTool, what)
    }

    /// It is set in a way its tool here has nothing for.
    fn setting(what: &str) -> Why {
        Why::of(Unmade::Setting, what)
    }

    /// A face, an edge or another step it uses is not there, or not for certain.
    fn reference(what: impl Into<String>) -> Why {
        Why::of(Unmade::Reference, what)
    }

    /// Its tool made something else of it.
    fn different(what: String) -> Why {
        Why::of(Unmade::Different, what)
    }

    fn refused(e: cad_protocol::RpcError) -> Why {
        // what is not the catalogue's is the engine's own English
        Why::not_built(e.text.unwrap_or_else(|| Text::verbatim(e.message)))
    }

    /// Its tool refused it.
    fn not_built(why: Text) -> Why {
        Why::of(Unmade::NotBuilt, why.english())
    }
}

/// Why a step is a fixed shape, in the user's words, after its name.
pub(crate) fn said(why: Unmade) -> Text {
    match why {
        Unmade::NoTool => words::NO_TOOL,
        Unmade::Setting => words::NO_SETTING,
        Unmade::Reference => words::NOT_FOUND,
        Unmade::Different => words::CAME_OUT_DIFFERENT,
        Unmade::NotBuilt => words::DID_NOT_BUILD,
        Unmade::AddOn => words::MADE_BY_AN_ADD_ON,
        Unmade::NoSteps => words::NO_STEPS,
    }
    .into()
}

/// What a step of the file came in as.
#[derive(Clone, Debug)]
pub enum How {
    /// Made with its tool, and edits with it.
    Editable,
    /// What it adds or takes away is a fixed shape, put to the body with
    /// Combine: the steps before it still edit.
    Tool(Why),
    /// The body as it leaves it is a fixed shape.
    Fixed(Why),
    /// A shape with no steps in the file either.
    Shape,
    /// Nothing of it: the file has no shape for it.
    Nothing(Why),
}

/// One of the file's steps, and what became of it.
#[derive(Clone, Debug)]
pub struct Step {
    /// Its name in the file and its type there.
    pub name: String,
    pub what: String,
    /// As the file's user reads it.
    pub label: String,
    /// The Import that stands for it, where it is a fixed shape.
    pub import: Option<ObjectId>,
    /// The feature it is here, the last of them where it is several.
    pub feature: Option<ObjectId>,
    pub how: How,
    /// Whether the part follows it: false for one under a fixed shape, which
    /// took the place of all it built.
    pub live: bool,
}

/// What opening a file came to.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub steps: Vec<Step>,
    /// Each result of the file and whether the part has it as it is there.
    pub results: Vec<(String, Result<(), String>)>,
    /// The results that are not, as the file's user reads them: none, unless a
    /// shape as the file has it does not measure as itself once it is a body.
    pub unlike: Vec<String>,
    /// The relations and dimensions of its sketches, and those left out.
    pub relations: usize,
    pub left_out: usize,
    /// The copies it places of its bodies by links: made, and left out (another
    /// file's among them).
    pub copies: usize,
    pub copies_left_out: usize,
}

/// The bodies one of the file's results is here.
type Solid = Vec<ObjectId>;

pub(super) struct Run<'a> {
    file: &'a File,
    /// The one object the part is made of, as it is where nothing has put it;
    /// none: all the file has.
    home: Option<&'a Object>,
    d: &'a mut Doc,
    cancel: Cancel,
    sketches: HashMap<String, Result<ObjectId, Why>>,
    /// What was read of the numbers it names.
    numbers: numbers::Numbers,
    /// The sketches drawn over a flat shape, by the object and its element.
    traced: HashMap<String, Result<(ObjectId, Placement), Why>>,
    /// The planes made to draw on, by where they are.
    planes: Vec<(Plane, ObjectName)>,
    datums: HashMap<String, Result<ObjectName, Why>>,
    /// What each step left, once it is made.
    solids: HashMap<String, Solid>,
    /// The features each step is.
    features: HashMap<String, Vec<ObjectId>>,
    shapes: HashMap<String, Option<Arc<Saved>>>,
    indexes: HashMap<u64, Arc<BodyIndex>>,
    /// The bodies being worked on.
    now: Solid,
    /// Whether a face a step sweeps is drawn over, not picked: the file's, where
    /// ours is another (two of its faces are one here).
    tracing: bool,
    /// Copies of bodies as a step left them, for the bodies that start from
    /// there.
    copies: HashMap<String, Vec<Solid>>,
    /// How many bodies start from each step.
    starts: HashMap<String, usize>,
    /// How many of the file's steps still to come use each result up.
    uses: HashMap<String, usize>,
    making: HashSet<String>,
    steps: Vec<Step>,
    relations: usize,
    left_out: usize,
}

/// A standard plane by its name in the part.
pub(super) fn standard(which: BasePlane) -> ObjectName {
    ObjectName(
        match which {
            BasePlane::Xy => PLANES[0],
            BasePlane::Xz => PLANES[1],
            BasePlane::Yz => PLANES[2],
        }
        .into(),
    )
}

/// What FreeCAD calls its objects itself, before their number, besides their
/// type's own name.
const GIVEN: [&str; 24] = [
    "Additive",
    "Boolean",
    "Common",
    "Cone",
    "Cube",
    "Cut",
    "Cylinder",
    "DatumLine",
    "DatumPlane",
    "DatumPoint",
    "Extrude",
    "Fuse",
    "Fusion",
    "Local_CS",
    "Mirror",
    "Part",
    "Part__Feature",
    "Part__Mirroring",
    "Revolve",
    "Shape",
    "Solid",
    "Sphere",
    "Subtractive",
    "Unnamed",
];

/// How deep a result may be made of others before the rest comes in fixed.
const DEEPEST: usize = 200;

/// The objects of the file whose shapes `o` is made from and uses up.
fn inputs(file: &File, o: &Object) -> Vec<String> {
    let of = |name: &str| -> Vec<String> {
        let solid = |n: &str| {
            file.object(n)
                .is_some_and(|x| x.kind == Kind::Body || x.kind.is_step() || is_solid(x.kind))
        };
        o.links(name)
            .iter()
            .filter(|l| !l.outside && solid(&l.object))
            .map(|l| l.object.clone())
            .collect()
    };
    match o.kind {
        Kind::Body => of("BaseFeature"),
        Kind::BodyBoolean => {
            let mut v = of("Group");
            v.extend(of("Bodies"));
            v.retain(|n| file.object(n).is_some_and(|o| o.kind == Kind::Body));
            v
        }
        Kind::BaseFeature => of("BaseFeature"),
        Kind::Cut | Kind::Fuse | Kind::Common => [of("Base"), of("Tool")].concat(),
        Kind::MultiFuse | Kind::MultiCommon => of("Shapes"),
        Kind::Compound => of("Links"),
        Kind::PartFillet | Kind::PartChamfer => of("Base"),
        Kind::PartMirroring | Kind::Refine | Kind::PartOffset => of("Source"),
        Kind::PartThickness => of("Faces"),
        k if k.is_step() => base_of(file, o).into_iter().collect(),
        _ => vec![],
    }
}

/// The objects a copy or an array of others is made from, which are results of
/// their own too; none for any other object. Known by the properties they have:
/// what makes them there is a script, which is not looked at.
fn copied(o: &Object) -> &[Link] {
    if !o.scripted_alone() {
        &[]
    } else if o.has("Objects") && o.has("Scale") {
        o.links("Objects")
    } else if o.has("ArrayType") && o.has("NumberX") {
        o.links("Base")
    } else {
        &[]
    }
}

/// The objects a step only draws from, which are no result of their own: what an
/// extrude, a revolve, a loft or a sweep goes through and along.
fn drawn_from(o: &Object) -> impl Iterator<Item = &str> {
    let names: &[&str] = match o.kind {
        Kind::Extrusion => &["Base"],
        Kind::Revolve => &["Source"],
        Kind::PartLoft | Kind::PartSweep => &["Sections", "Spine"],
        _ => &[],
    };
    names
        .iter()
        .flat_map(|n| o.links(n))
        .map(|l| l.object.as_str())
}

/// The step a body's step builds on, as each version says it.
fn base_of(file: &File, o: &Object) -> Option<String> {
    // before bodies, a step built on any solid
    let old = !o.has("BaseFeature");
    let solid = |n: &str| {
        file.object(n)
            .is_some_and(|x| x.kind.is_step() || (old && is_solid(x.kind)))
    };
    let one = |name: &str| {
        o.links(name)
            .iter()
            .map(|l| l.object.clone())
            .find(|n| solid(n))
    };
    if o.kind == Kind::BaseFeature {
        return None;
    }
    if let Some(b) = one("BaseFeature") {
        return Some(b);
    }
    // from before bodies: a dress-up's base, a pattern's originals, and a
    // sketch's support
    if !old {
        return None;
    }
    one("Base").or_else(|| one("Originals")).or_else(|| {
        let sketch = o.link("Profile").or_else(|| o.link("Sketch"))?;
        let sketch = file.object(&sketch.object)?;
        ["Support", "AttachmentSupport"]
            .iter()
            .flat_map(|p| sketch.links(p))
            .map(|l| l.object.clone())
            .find(|n| solid(n))
    })
}

/// The part in a file, new and unsaved, called `label`; and what became of each
/// of its steps.
pub fn open(
    id: cad_core::ids::DocId,
    bytes: Vec<u8>,
    label: &str,
    cancel: &Cancel,
) -> Result<(Doc, Report), Text> {
    open_part(id, &read(bytes, label)?, label, cancel)
}

/// Whether a file opens as an assembly rather than a part. For the measuring
/// program.
pub fn opens_as_assembly(bytes: Vec<u8>) -> bool {
    File::read(bytes).is_ok_and(|f| plan::holds_an_assembly(&f))
}

fn read(bytes: Vec<u8>, label: &str) -> Result<File, Text> {
    File::read(bytes).map_err(|e| {
        log::warn!("{label} does not open: {e}");
        words::NOT_READ.into()
    })
}

fn open_part(
    id: cad_core::ids::DocId,
    file: &File,
    label: &str,
    cancel: &Cancel,
) -> Result<(Doc, Report), Text> {
    if !holds_a_part(file) {
        return Err(words::HOLDS_NO_PART.into());
    }
    let mut d = Doc::new(id, label);
    let mark = d.model.begin_outside();
    let report = make(&mut d, file, None, cancel);
    d.model.end_outside(mark);
    d.modified = false;
    Ok((d, report?))
}

/// The largest file read: larger is no part.
const FILE_LIMIT: u64 = 1 << 30;

/// `doc.open` of a file of FreeCAD's: a new part or assembly made of it, in no
/// file of its own and with nothing to undo, unsaved only once it is changed.
pub(crate) fn open_file(e: &mut crate::Engine, path: &std::path::Path) -> crate::Answer {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let refuse = |why: Text| {
        let text = cad_words::engine::files::name_could_not_be_read_why(&*name, why);
        crate::refuse(text)
    };
    if std::fs::metadata(path).is_ok_and(|m| m.len() > FILE_LIMIT) {
        return Err(refuse(words::NOT_READ.into()));
    }
    let bytes = std::fs::read(path).map_err(|e| refuse(Text::verbatim(e.to_string())))?;
    let label = path.file_stem().unwrap_or_default().to_string_lossy();
    let id = e.new_id();
    let cancel = e.cancel.clone();
    let file = read(bytes, &label).map_err(refuse)?;
    let (mut d, made_in) = if plan::holds_an_assembly(&file) {
        let reads = crate::algo::Reads::of(e);
        let (d, report) =
            assembly::open_read(id, path, file, &label, &reads, &cancel).map_err(refuse)?;
        let told = report.told();
        (d, told)
    } else {
        let (d, report) = open_part(id, &file, &label, &cancel).map_err(refuse)?;
        let told = told(&d, &report);
        (d, told)
    };
    if cancel.is_cancelled() {
        return Err(refuse(words::STOPPED.into()));
    }
    log::info!(
        "{label}: {} steps, {} of them fixed",
        made_in.steps,
        made_in.fixed.len()
    );
    let base = crate::algo::base_of(e, &d);
    e.adopt(&mut d, base);
    crate::files::describe_bar(&d);
    let mut info = d.info();
    info.made_in = Some(made_in);
    e.docs.insert(id, d);
    crate::plain(info)
}

/// Whether a file has anything a part is made of, and is not mostly made of
/// other files.
fn holds_a_part(file: &File) -> bool {
    let count = |f: &dyn Fn(&Object) -> bool| file.objects().iter().filter(|o| f(o)).count();
    let away = count(&|o| o.is_link() && o.link("LinkedObject").is_some_and(|l| l.outside));
    let own = count(&|o| o.kind.is_step() || (is_solid(o.kind) && o.kind != Kind::Scripted));
    // an assembly has more of others' than of its own
    let assembly = count(&|o| o.kind == Kind::Assembly) > 0;
    let any = own + count(&|o| matches!(o.kind, Kind::Sketch | Kind::Scripted));
    any > 0 && 2 * away <= own && !(assembly && own == 0)
}

/// What `doc.open` says of a file opened as `d`.
pub(crate) fn told(d: &Doc, report: &Report) -> cad_protocol::methods::doc::MadeIn {
    use cad_protocol::methods::doc::{FixedStep, MadeIn};
    let fixed = report.steps.iter().filter_map(|s| {
        let (why, row) = match &s.how {
            How::Tool(w) | How::Fixed(w) => (w, s.import),
            How::Nothing(w) => (w, None),
            How::Editable | How::Shape => return None,
        };
        Some(FixedStep {
            part: None,
            step: s.label.clone(),
            row: row.map(|id| d.label_of(id).to_string()),
            why: why.text.clone(),
        })
    });
    MadeIn {
        program: "FreeCAD".into(),
        steps: report
            .steps
            .iter()
            .filter(|s| !matches!(s.how, How::Shape))
            .count() as u32,
        fixed: fixed.collect(),
        unlike: (report.unlike.iter())
            .map(|b| cad_protocol::methods::doc::UnlikeBody {
                part: None,
                body: b.clone(),
            })
            .collect(),
        relations_left_out: report.left_out as u32,
        copies_left_out: report.copies_left_out as u32,
        assembly: None,
    }
}

/// The objects `home` is made of, and itself: what holds a part's steps in the
/// file, of all that is there.
fn made_of<'a>(file: &'a File, home: &'a Object) -> HashSet<&'a str> {
    let mut out = HashSet::new();
    let mut next = vec![home.name.as_str()];
    while let Some(o) = next.pop().and_then(|n| file.object(n)) {
        if !out.insert(o.name.as_str()) {
            continue;
        }
        let from = inputs(file, o)
            .into_iter()
            .chain(copied(o).iter().map(|l| l.object.clone()));
        next.extend(from.filter_map(|n| Some(file.object(&n)?.name.as_str())));
        if matches!(o.kind, Kind::Group | Kind::Folder | Kind::Body) {
            next.extend(o.links("Group").iter().map(|l| l.object.as_str()));
        }
    }
    out
}

/// Makes the part `file` holds in `d`, an empty document: all of it, or `home`
/// alone, in its own frame.
fn make(d: &mut Doc, file: &File, home: Option<&Object>, cancel: &Cancel) -> Result<Report, Text> {
    let of = home.map(|h| made_of(file, h));
    let taken = |o: &Object| of.as_ref().is_none_or(|of| of.contains(o.name.as_str()));
    let parents: HashMap<&str, &Object> = file
        .objects()
        .iter()
        .filter(|o| matches!(o.kind, Kind::Group | Kind::Body) && taken(o))
        // where what is made is put is for who asks
        .filter(|o| home.is_none_or(|h| h.name != o.name || h.kind == Kind::Body))
        .flat_map(|g| g.links("Group").iter().map(move |l| (l.object.as_str(), g)))
        .collect();
    // a pattern's own transformations are no steps
    let within: HashSet<&str> = file
        .objects()
        .iter()
        .flat_map(|o| {
            o.links("Transformations")
                .iter()
                .map(|l| l.object.as_str())
                .chain(drawn_from(o))
        })
        .collect();
    // what makes a shape, and is no step inside a body
    let makes = |o: &&Object| {
        let k = o.kind;
        let in_body = || {
            parents
                .get(o.name.as_str())
                .is_some_and(|p| p.kind == Kind::Body)
        };
        match k {
            Kind::Body => true,
            k if k.is_step() => !in_body() && !within.contains(o.name.as_str()),
            _ => is_solid(k) && !in_body() && !within.contains(o.name.as_str()),
        }
    };
    let results: Vec<&Object> = match home.filter(|h| h.kind != Kind::Group) {
        Some(h) => vec![h],
        None => file
            .objects()
            .iter()
            .filter(|o| taken(o))
            .filter(makes)
            .collect(),
    };
    let mut uses: HashMap<String, usize> = HashMap::new();
    for o in file.objects().iter().filter(|o| taken(o)) {
        // a body names what its first step starts from too
        let in_it = |l: &Link| file.object(&l.object).map(|s| s.kind);
        if o.kind == Kind::Body
            && (o.links("Group").iter()).any(|l| in_it(l) == Some(Kind::BaseFeature))
        {
            continue;
        }
        for i in inputs(file, o) {
            *uses.entry(i).or_default() += 1;
        }
    }
    // a body may start from a step of another, as that step left it
    let mut starts: HashMap<String, usize> = HashMap::new();
    for l in file
        .objects()
        .iter()
        .filter(|o| o.kind == Kind::BaseFeature && taken(o))
        .flat_map(|o| o.links("BaseFeature"))
    {
        if file.object(&l.object).is_some_and(|x| x.kind.is_step()) {
            *starts.entry(l.object.clone()).or_default() += 1;
            uses.remove(&l.object);
        }
    }
    for l in file.objects().iter().filter(|o| taken(o)).flat_map(copied) {
        *starts.entry(l.object.clone()).or_default() += 1;
    }
    let mut run = Run {
        file,
        home,
        d,
        cancel: cancel.clone(),
        sketches: HashMap::new(),
        numbers: Default::default(),
        traced: HashMap::new(),
        planes: vec![],
        datums: HashMap::new(),
        solids: HashMap::new(),
        features: HashMap::new(),
        shapes: HashMap::new(),
        indexes: HashMap::new(),
        now: vec![],
        tracing: false,
        copies: HashMap::new(),
        starts,
        uses,
        making: HashSet::new(),
        steps: vec![],
        relations: 0,
        left_out: 0,
    };
    // of one object, those its steps name
    if home.is_none() {
        run.variables();
    }
    let mut report = Report::default();
    // each result's bodies and whether the file shows them, and where it is
    let mut looks: Vec<(bool, Solid)> = vec![];
    let mut placed: HashMap<&str, Placement> = HashMap::new();
    let mut bodies_of: BTreeMap<&str, Vec<ObjectId>> = BTreeMap::new();
    // what opens hidden, by name
    let mut hidden: Vec<String> = vec![];
    for o in results {
        if run.uses.contains_key(&o.name) || cancel.is_cancelled() {
            continue;
        }
        // lines alone are no body, and what an add-on keeps beside its shapes
        // is nothing of the part
        let bare = match run.saved(&o.name) {
            Some(s) => s.shape.count(cad_occt::Kind::Face) == 0,
            None => o.kind == Kind::Scripted && copied(o).is_empty(),
        };
        if bare {
            continue;
        }
        // a flat drawing an add-on made is a sketch here, where it can be
        if o.kind == Kind::Scripted
            && o.drawn_flat()
            && let Ok((id, _)) = run.trace(o, &[])
        {
            if o.shown == Some(false) {
                hidden.push(run.d.name_of(id).to_string());
            }
            continue;
        }
        let made = run.solid(&o.name, 0);
        // where the groups it is in put it
        let place = held(&parents, o)
            .filter_map(|g| g.placement("Placement"))
            .fold(Placement::NONE, |place, p| p.over(&place));
        // one the file has no shape of has nothing to be held to: its parts,
        // where it has any, were each held to theirs
        if let Some(s) = run.saved(&o.name) {
            let fits = s.matches(&run.shapes_of(&made));
            if let Err(why) = &fits {
                log::warn!("{} is not the file's shape: {why}", o.name);
                report.unlike.push(o.label.clone());
            }
            report.results.push((o.name.clone(), fits));
        }
        run.place(&made, &place);
        run.called(&made, o);
        bodies_of.insert(&o.name, made.clone());
        let shown = o.shown != Some(false) && held(&parents, o).all(|g| g.shown != Some(false));
        placed.insert(
            &o.name,
            place.over(&o.placement("Placement").unwrap_or(Placement::NONE)),
        );
        looks.push((shown, made));
    }
    // the copies placed of them
    for o in file.objects() {
        if !o.is_link() || home.is_some() || cancel.is_cancelled() {
            continue;
        }
        let Some(link) = o.link("LinkedObject") else {
            continue;
        };
        let at = held(&parents, o).fold(
            o.placement("Placement").unwrap_or(Placement::NONE),
            |p, g| g.placement("Placement").unwrap_or(Placement::NONE).over(&p),
        );
        let source = file.object(&link.object).filter(|_| !link.outside);
        let was = source.and_then(|s| placed.get(&s.name.as_str()));
        let bodies = source.and_then(|s| run.solids.get(&s.name)).cloned();
        let (Some(source), Some(was), Some(bodies)) = (source, was, bodies) else {
            report.copies_left_out += 1;
            continue;
        };
        // a row of them, or a part of one, is not read
        let plain = o.whole("ElementCount").unwrap_or(0) == 0 && link.elements.is_empty();
        if !plain || bodies.is_empty() || report.copies >= MOST_COPIES {
            report.copies_left_out += 1;
            continue;
        }
        // its own place instead of the body's, or over it
        let own = source.placement("Placement").unwrap_or(Placement::NONE);
        let to = if o.is_on("LinkTransform") {
            at.over(&own)
        } else {
            at
        };
        let copies = run.copied_to(&bodies, &to.over(&was.inverse()));
        if copies.is_empty() {
            report.copies_left_out += 1;
            continue;
        }
        report.copies += 1;
        run.called(&copies, o);
        let shown = o.shown != Some(false) && held(&parents, o).all(|g| g.shown != Some(false));
        looks.push((shown, copies));
    }
    // the sketches nothing uses, drawn all the same
    for o in file.objects() {
        if o.kind == Kind::Sketch
            && taken(o)
            && !run.sketches.contains_key(&o.name)
            && !cancel.is_cancelled()
            && let Ok(id) = run.sketch(o)
            && o.shown == Some(false)
        {
            hidden.push(run.d.name_of(id).to_string());
        }
    }
    // what the file hides opens hidden; one that hides it all, shown
    if looks.iter().any(|(shown, _)| *shown) {
        let doc = &run.d.model.doc;
        hidden.extend(
            looks
                .iter()
                .filter(|(shown, _)| !shown)
                .flat_map(|(_, bodies)| bodies)
                .map(|b| format!("body:{}", crate::part::body_id_name(doc, *b))),
        );
    }
    for o in file.objects().iter().filter(|o| o.kind.is_datum()) {
        if o.shown == Some(false)
            && let Some(Ok(name)) = run.datums.get(&o.name)
        {
            hidden.push(name.to_string());
        }
    }
    // the app's section for how a part is shown, as it reads one: the planes
    // off, those of the file being off there and those a sketch stands on here
    // being no part of it
    let view = serde_json::json!({ "hidden": hidden, "planes": false });
    run.d.data.insert("view".into(), view);
    if home.is_none() {
        let doc = &run.d.model.doc;
        let own_place = |o: &Object| o.placement("Placement").unwrap_or(Placement::NONE);
        let groups = file.objects().iter().filter(|o| o.kind == Kind::Group);
        // each group too, with all that is in it at any depth
        let groups = groups.map(|g| {
            let place = held(&parents, g)
                .filter_map(|p| p.placement("Placement"))
                .fold(own_place(g), |place, p| p.over(&place));
            let within = |b: &&str| {
                let o = file.object(b);
                o.is_some_and(|o| held(&parents, o).any(|p| p.name == g.name))
            };
            let inside = bodies_of.iter().filter(|(b, _)| within(b));
            let bodies: Vec<ObjectId> = inside.flat_map(|(_, all)| all.clone()).collect();
            (g.name.as_str(), place, bodies)
        });
        let alone = (bodies_of.iter())
            .filter_map(|(name, bodies)| Some((*name, *placed.get(name)?, bodies.clone())));
        let own: BTreeMap<&str, Own> = groups
            .chain(alone)
            .take(MOST_COPIES)
            .map(|(name, place, bodies)| {
                let bodies = bodies.iter().map(|b| body_id_name(doc, *b)).collect();
                let at = assembly::place_of(&place);
                (name, Own { at, bodies })
            })
            .collect();
        run.d.data.insert(OWN.into(), serde_json::json!(own));
    }
    report.steps = run.steps;
    report.relations = run.relations;
    report.left_out = run.left_out;
    Ok(report)
}

/// The section of a part made of a whole file: where each object of the file is in
/// it, and which bodies it is ([`Own`]). An assembly whose link is to one of them
/// finds it by this when the part is located ([`located`]).
const OWN: &str = "objects";

/// The section of an assembly: which object of a file that was not found each
/// component is ([`plan::Of`]), by the component's name.
const LOST: &str = "objects_lost";

/// An object of a file, in the part made of all of it.
#[derive(serde::Serialize, serde::Deserialize)]
struct Own {
    at: cad_core::assembly::Placement,
    bodies: Vec<ObjectName>,
}

/// What a component whose file was not found becomes once `part` is what it is:
/// how much further on it is to be put, and the one body of the part it is, where
/// it is one of several. The link was to one object, in a frame of that
/// object's own; the part is all of its file. None where nothing says so:
/// `assembly` holds none, or `part` was not made of such a file.
pub(crate) fn located(
    assembly: &Doc,
    component: &ObjectName,
    part: &Value,
) -> Option<(cad_core::assembly::Placement, Option<ObjectName>)> {
    let lost = assembly.data.get(LOST)?.get(component.as_str())?;
    let of: plan::Of = serde_json::from_value(lost.clone()).ok()?;
    let objects = part.as_object()?;
    let own: Own = serde_json::from_value(objects.get(&of.object)?.clone()).ok()?;
    let all: HashSet<&str> = objects
        .values()
        .filter_map(|o| o["bodies"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let body = match &own.bodies[..] {
        [one] if all.len() > 1 => Some(one.clone()),
        _ => None,
    };
    let on = if of.over {
        Default::default()
    } else {
        own.at.inverse()
    };
    Some((on, body))
}

/// What the part at `path` says of the objects it was made of ([`located`]).
pub(crate) fn objects_of(e: &crate::Engine, path: &std::path::Path) -> Option<Value> {
    let open = e.docs.values().find(|d| d.path.as_deref() == Some(path));
    match open {
        Some(d) => d.data.get(OWN).cloned(),
        None => cad_files::bodies_and_section(&std::fs::read(path).ok()?, OWN)?.1,
    }
}

/// Whether `d` is an assembly some of whose components' files were not found.
pub(crate) fn has_lost(d: &Doc) -> bool {
    d.data.contains_key(LOST)
}

/// The most copies made of bodies that links place: more is a file of
/// fasteners or of a board's components, and takes minutes.
const MOST_COPIES: usize = 300;

/// The groups `o` is in, the nearest first.
fn held<'a>(
    parents: &'a HashMap<&'a str, &'a Object>,
    o: &'a Object,
) -> impl Iterator<Item = &'a Object> {
    let first = parents.get(o.name.as_str()).copied();
    std::iter::successors(first, |g| parents.get(g.name.as_str()).copied()).take(DEEPEST)
}

/// Whether an object has a solid of its own, outside a body.
fn is_solid(k: Kind) -> bool {
    matches!(
        k,
        Kind::Solid(_)
            | Kind::Extrusion
            | Kind::Revolve
            | Kind::Cut
            | Kind::Fuse
            | Kind::Common
            | Kind::MultiFuse
            | Kind::MultiCommon
            | Kind::PartFillet
            | Kind::PartChamfer
            | Kind::PartMirroring
            | Kind::PartOffset
            | Kind::PartThickness
            | Kind::PartLoft
            | Kind::PartSweep
            | Kind::Compound
            | Kind::Refine
            | Kind::Shape
            | Kind::Scripted
    )
}

impl Run<'_> {
    // ------------------------------------------------- the document

    /// `feature` put in at the end of the timeline, called `label`, or as its
    /// tool would call it.
    fn put(&mut self, label: Option<&str>, feature: Feature) -> ObjectId {
        let hide = crate::features::used_up(self.d, &feature);
        let (name, given) = match &feature {
            Feature::Sketch(_) => {
                let label = crate::features::label_for(self.d, "Sketch");
                (label.clone(), label)
            }
            f => crate::features::names_for(self.d, f),
        };
        let name = crate::base::free_name(&self.d.model.doc, &name);
        let at = self.d.at_bar();
        let m = &mut self.d.model;
        let id = m.add(&name, label.unwrap_or(&given), feature, Some(at));
        let _ = m.set(id, cad_features::made_now);
        m.set_tip(Some(id));
        for sketch in hide {
            let _ = m.set(sketch, |o| o.visible = false);
        }
        crate::part::rechain(m);
        id
    }

    /// Builds as far as `id`; why it did not.
    fn build(&mut self, id: ObjectId) -> Result<(), Why> {
        let report = self.d.rebuild_upto(&self.cancel, id);
        if report.cancelled || self.cancel.is_cancelled() {
            return Err(Why::not_built(words::STOPPED.into()));
        }
        match self.d.results.get(id).map(|b| &b.result) {
            Some(Err(e)) => Err(Why::not_built(e.message.clone())),
            _ => Ok(()),
        }
    }

    /// A tool's call made and built: the bodies being worked on are then those
    /// it left of them, and what it made beside them.
    fn call(&mut self, label: Option<&str>, call: ToolCall) -> Result<ObjectId, Why> {
        let feature =
            crate::features::feature_of_call(self.d, &call, None).map_err(Why::refused)?;
        self.apply(label, feature)
    }

    fn apply(&mut self, label: Option<&str>, feature: Feature) -> Result<ObjectId, Why> {
        let id = self.put(label, feature);
        self.build(id)?;
        let bodies = self.d.bodies(Upto::Bar);
        self.now = bodies
            .iter()
            .filter(|b| self.now.contains(&b.id) || b.changed_by == id || maker_of(b.id) == id)
            .map(|b| b.id)
            .collect();
        Ok(id)
    }

    /// Picks naming `bodies` whole.
    fn whole(&self, bodies: &[ObjectId]) -> Vec<PickRef> {
        bodies
            .iter()
            .map(|b| PickRef::whole(body_id_name(&self.d.model.doc, *b)))
            .collect()
    }

    fn shapes_of(&self, bodies: &[ObjectId]) -> Vec<Shape> {
        let all = self.d.bodies(Upto::Bar);
        bodies
            .iter()
            .filter_map(|b| all.get(*b).map(|b| b.shape.shape.clone()))
            .collect()
    }

    /// `f` done whole, or nothing of it: what it put in is taken back where it
    /// refuses.
    fn all_or_nothing<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, Why>) -> Result<T, Why> {
        let mark = self.d.model.savepoint();
        let (now, planes) = (self.now.clone(), self.planes.len());
        // what a file holds may be nothing a tool ever met: one that stops
        // there refuses this step, not the file
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)))
            .unwrap_or_else(|_| Err(Why::of(Unmade::NotBuilt, "it stopped")));
        if out.is_err() {
            self.d.model.rollback(mark);
            // what was drawn meanwhile went with it
            let doc = &self.d.model.doc;
            self.traced
                .retain(|_, t| !t.as_ref().is_ok_and(|(id, _)| doc.get(*id).is_none()));
            self.sketches
                .retain(|_, t| !t.as_ref().is_ok_and(|id| doc.get(*id).is_none()));
            self.datums
                .retain(|_, t| !t.as_ref().is_ok_and(|n| doc.by_name(n.as_str()).is_none()));
            self.now = now;
            self.planes.truncate(planes);
        }
        out
    }

    // ---------------------------------------------------- the file

    /// Where `o` puts what it is made of.
    fn own(&self, o: &Object) -> Placement {
        if self.home.is_some_and(|h| h.name == o.name) {
            return Placement::NONE;
        }
        o.placement("Placement").unwrap_or(Placement::NONE)
    }

    /// The shape the file keeps of object `name`.
    fn saved(&mut self, name: &str) -> Option<Arc<Saved>> {
        self.shape_of(name, "Shape")
    }

    fn shape_of(&mut self, name: &str, property: &str) -> Option<Arc<Saved>> {
        let key = format!("{name}\0{property}");
        if let Some(s) = self.shapes.get(&key) {
            return s.clone();
        }
        let read = || {
            let o = self.file.object(name)?;
            let entry = o.shape_of(property)?;
            let bytes = self.file.entry(entry).ok()??;
            let mut shape = saved::read(&bytes);
            // the file has it where it puts it
            let put = o.placement("Placement").unwrap_or(Placement::NONE);
            if self.home.is_some_and(|h| h.name == name) && !put.is_none() {
                shape = shape.and_then(|s| saved::moved(&s, &put.inverse()));
            }
            match shape {
                Ok(s) if !s.is_null() => Some(Arc::new(Saved::new(s))),
                Ok(_) => None,
                Err(why) => {
                    log::warn!("{entry} does not read: {why}");
                    None
                }
            }
        };
        let s = read();
        self.shapes.insert(key, s.clone());
        s
    }

    /// What the user called `o`, where they did: a name FreeCAD gave (what
    /// kind it is, and a number) says nothing here.
    fn label(&self, o: &Object) -> Option<String> {
        let label = o.label.trim();
        let stem = label.trim_end_matches(|c: char| c.is_ascii_digit());
        let kind = o.type_name.rsplit("::").next().unwrap_or_default();
        let given = stem == kind || GIVEN.contains(&stem);
        (!given && !label.is_empty()).then(|| label.to_owned())
    }

    /// What `link` names, as a click here would pick it.
    fn pick(&mut self, link: &Link) -> Result<PickRef, Why> {
        let file = self.file;
        let gone = || Why::reference(format!("{} {:?}", link.object, link.elements));
        if link.outside {
            return Err(gone());
        }
        let mut o = file.object(&link.object).ok_or_else(gone)?;
        let element = link
            .elements
            .first()
            .map(|e| e.trim_end_matches('.'))
            .unwrap_or_default();
        // a holder's own element: what it names in it
        if o.kind == Kind::Origin {
            o = file.object(element).ok_or_else(gone)?;
        }
        if o.kind == Kind::Body && !element.is_empty() {
            o = file
                .object(&o.link("Tip").ok_or_else(gone)?.object)
                .ok_or_else(gone)?;
        }
        match o.kind {
            Kind::OriginPlane | Kind::OriginAxis | Kind::OriginPoint => {
                let role = o.text("Role").unwrap_or(&o.name).to_owned();
                let stem = role.trim_end_matches(|c: char| c.is_ascii_digit());
                PLANES
                    .iter()
                    .chain(&AXES)
                    .find(|n| **n == stem)
                    .copied()
                    .or((o.kind == Kind::OriginPoint).then_some(ORIGIN))
                    .map(|n| PickRef::whole(ObjectName(n.into())))
                    .ok_or_else(gone)
            }
            k if k.is_datum() => self.datum(o).map(PickRef::whole),
            Kind::Sketch => self.of_sketch(o, element),
            _ => self.element(&o.name, element),
        }
    }

    /// An element of a sketch: one of its curves, or one of its axes.
    fn of_sketch(&mut self, o: &Object, element: &str) -> Result<PickRef, Why> {
        let id = self.sketch(o)?;
        let name = self.d.name_of(id);
        if element.is_empty() {
            return Ok(PickRef::whole(name));
        }
        let gone = || Why::reference(format!("{} {element}", o.name));
        let p = self.own(o);
        let axis = match element {
            "H_Axis" => Some([1.0, 0.0, 0.0]),
            "V_Axis" => Some([0.0, 1.0, 0.0]),
            "N_Axis" => Some([0.0, 0.0, 1.0]),
            _ => None,
        };
        if let Some(a) = axis {
            return self.axis(p.at, p.turned(a));
        }
        let number = |prefix: &str| {
            element
                .strip_prefix(prefix)
                .and_then(|n| n.parse::<usize>().ok())
        };
        let curves = o.curves("Geometry");
        let nth = |n: usize, construction: bool| {
            curves
                .iter()
                .enumerate()
                .filter(|(_, c)| {
                    c.construction == construction
                        && !matches!(c.shape, cad_fcstd::sketch::Shape::Point(_))
                        && (!construction || matches!(c.shape, cad_fcstd::sketch::Shape::Line(..)))
                })
                .nth(n)
                .map(|(i, _)| i)
        };
        // its edges are its curves in order; an "axis" one of its
        // construction lines, from 0
        let at = match (number("Edge"), number("Axis")) {
            (Some(n), _) => nth(n.checked_sub(1).ok_or_else(gone)?, false),
            (_, Some(n)) => nth(n, true),
            _ => None,
        }
        .ok_or_else(gone)?;
        Ok(PickRef::of(name, &format!("Geo{at}")))
    }

    /// An element of step `name`'s shape, found on the part as it is: on the
    /// bodies being worked on, else on any other.
    fn element(&mut self, name: &str, element: &str) -> Result<PickRef, Why> {
        let gone = || Why::reference(format!("{name} {element}"));
        let (kind, index) = ElementName(element.to_owned()).parse().ok_or_else(gone)?;
        let kind = match kind {
            cad_core::ids::ElementKind::Face => cad_occt::Kind::Face,
            cad_core::ids::ElementKind::Edge => cad_occt::Kind::Edge,
            cad_core::ids::ElementKind::Vertex => cad_occt::Kind::Vertex,
        };
        let saved = self.saved(name).ok_or_else(gone)?;
        if index == 0 || index > saved.shape.count(kind) {
            return Err(gone());
        }
        let bodies: Vec<(ObjectId, u64, Shape)> = self
            .d
            .bodies(Upto::Bar)
            .iter()
            .map(|b| (b.id, b.shape.shape.serial(), b.shape.shape.clone()))
            .collect();
        for mine in [true, false] {
            let some: Vec<_> = bodies
                .iter()
                .filter(|(id, ..)| self.now.contains(id) == mine)
                .collect();
            let indexes: Vec<Arc<BodyIndex>> = some
                .iter()
                .map(|(_, serial, shape)| {
                    self.indexes
                        .entry(*serial)
                        .or_insert_with(|| Arc::new(BodyIndex::new("", shape)))
                        .clone()
                })
                .collect();
            let refs: Vec<&BodyIndex> = indexes.iter().map(|b| &**b).collect();
            if let Some((at, local)) = saved.find(kind, index, &refs) {
                let all = self
                    .d
                    .bodies(Upto::Bar)
                    .index_in_all(some[at].0, kind, local)
                    .ok_or_else(gone)?;
                return Ok(PickRef::of(
                    ObjectName(PART.into()),
                    &format!("{}{all}", kind.word()),
                ));
            }
        }
        Err(gone())
    }

    // ---------------------------------------- planes, axes and points

    fn datum_put(&mut self, label: Option<&str>, x: Datum, visible: bool) -> Option<ObjectName> {
        let id = self.put(label, Feature::Datum(x));
        let _ = self.d.model.set(id, |o| o.visible = visible);
        self.build(id).ok()?;
        Some(self.d.name_of(id))
    }

    /// A plane where `want` is, `from` (`pick`) moved along its normal; none
    /// where that is not how the two lie. One there already is used again.
    fn offset_plane(&mut self, from: &Plane, want: &Plane, pick: PickRef) -> Option<ObjectName> {
        let off: f64 = (0..3)
            .map(|i| (want.origin[i] - from.origin[i]) * from.normal[i])
            .sum();
        let moved = Plane {
            origin: [0, 1, 2].map(|i| from.origin[i] + off * from.normal[i]),
            ..*from
        };
        if !sketch::same_plane(&moved, want) {
            return None;
        }
        if let Some((_, name)) = self
            .planes
            .iter()
            .find(|(p, _)| sketch::same_plane(p, want))
        {
            return Some(name.clone());
        }
        let call = ToolCall::of(&cad_tools::REF_PLANE)
            .with_picks("refs", [pick])
            .with_choice("plane_method", "offset")
            .with_param("offset", off);
        self.plane_put(None, call, want, false)
    }

    /// A plane its tool makes, where it comes out at `want`.
    fn plane_put(
        &mut self,
        label: Option<&str>,
        call: ToolCall,
        want: &Plane,
        visible: bool,
    ) -> Option<ObjectName> {
        let made = self.all_or_nothing(|run| {
            let feature =
                crate::features::feature_of_call(run.d, &call, None).map_err(Why::refused)?;
            let id = run.put(label, feature);
            let _ = run.d.model.set(id, |o| o.visible = visible);
            run.build(id)?;
            let placed = crate::refgeom::sketch_plane(run.d, id, None).map_err(Why::refused)?;
            if !sketch::same_plane(&placed.plane(), want) {
                return Err(Why::different("the plane lies elsewhere".into()));
            }
            Ok(run.d.name_of(id))
        });
        let name = made.ok()?;
        self.planes.push((*want, name.clone()));
        Some(name)
    }

    /// A plane that stays where it is put.
    fn fixed_plane(&mut self, want: &Plane) -> ObjectName {
        if let Some((_, name)) = self
            .planes
            .iter()
            .find(|(p, _)| sketch::same_plane(p, want))
        {
            return name.clone();
        }
        let x = fixed_datum(
            cad_features::attach::Method::Plane(cad_features::PlaneMethod::Offset),
            want,
        );
        let name = self
            .datum_put(None, x, false)
            .unwrap_or_else(|| standard(BasePlane::Xy));
        self.planes.push((*want, name.clone()));
        name
    }

    /// The line through `at` along `way`, as an axis: a standard one, else one
    /// put there.
    fn axis(&mut self, at: [f64; 3], way: [f64; 3]) -> Result<PickRef, Why> {
        let long = way.iter().map(|x| x * x).sum::<f64>().sqrt();
        if !long.is_finite() || long <= 1e-12 {
            return Err(Why::reference("the way of an axis"));
        }
        let way = way.map(|x| x / long);
        for name in AXES {
            if let Some((_, d)) = crate::features::standard_axis(name) {
                let along: f64 = (0..3).map(|i| d[i] * way[i]).sum();
                let on = (0..3).all(|i| d[i] != 0.0 || at[i].abs() < 1e-7);
                if along.abs() > 1.0 - 1e-12 && on {
                    return Ok(PickRef::whole(ObjectName(name.into())));
                }
            }
        }
        let side = if way[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let unit = |v: [f64; 3]| {
            let l = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            v.map(|x| x / l)
        };
        let z = unit(way);
        let y = unit(cross(z, side));
        let frame = Plane {
            origin: at,
            x_axis: cross(y, z),
            y_axis: y,
            normal: z,
        };
        if z.iter().any(|x| !x.is_finite()) {
            return Err(Why::reference("an axis along nothing"));
        }
        let x = fixed_datum(
            cad_features::attach::Method::Axis(Default::default()),
            &frame,
        );
        self.datum_put(None, x, false)
            .map(PickRef::whole)
            .ok_or_else(|| Why::reference("an axis"))
    }

    /// One of the file's own planes, axes or points, made once.
    fn datum(&mut self, o: &Object) -> Result<ObjectName, Why> {
        if let Some(n) = self.datums.get(&o.name) {
            return n.clone();
        }
        let made = self.datum_anew(o);
        self.datums.insert(o.name.clone(), made.clone());
        made
    }

    fn datum_anew(&mut self, o: &Object) -> Result<ObjectName, Why> {
        use cad_features::attach::Method;
        let place = self.own(o);
        let at = sketch::plane_of(&place);
        let label = self.label(o);
        let visible = self.shows(o);
        let method = match o.kind {
            Kind::DatumLine => Method::Axis(Default::default()),
            Kind::DatumPoint => Method::Point(Default::default()),
            _ => Method::Plane(cad_features::PlaneMethod::Offset),
        };
        if matches!(method, Method::Plane(_)) {
            let supports = [o.links("AttachmentSupport"), o.links("Support")].concat();
            let mut bases: Vec<PickRef> =
                supports.iter().filter_map(|l| self.pick(l).ok()).collect();
            bases.extend(
                [BasePlane::Xy, BasePlane::Xz, BasePlane::Yz].map(|w| PickRef::whole(standard(w))),
            );
            for pick in bases {
                let on = cad_protocol::methods::sketch::SketchSupport::Face {
                    object: pick.object.clone(),
                    element: pick.element.clone(),
                };
                let Ok((from, ..)) = crate::sketch_model::support(self.d, &on, None) else {
                    continue;
                };
                let off: f64 = (0..3)
                    .map(|i| (at.origin[i] - from.origin[i]) * from.normal[i])
                    .sum();
                let call = ToolCall::of(&cad_tools::REF_PLANE)
                    .with_picks("refs", [pick])
                    .with_choice("plane_method", "offset")
                    .with_param("offset", off);
                if let Some(n) = self.plane_put(label.as_deref(), call, &at, visible) {
                    return Ok(n);
                }
            }
        }
        self.datum_put(label.as_deref(), fixed_datum(method, &at), visible)
            .ok_or_else(|| Why::reference(o.name.clone()))
    }

    // ------------------------------------------------------ results

    /// The bodies object `name` of the file is, made if they are not yet.
    fn solid(&mut self, name: &str, depth: usize) -> Solid {
        if let Some(s) = self.solids.get(name) {
            return s.clone();
        }
        let file = self.file;
        let Some(o) = file.object(name) else {
            return vec![];
        };
        if depth > DEEPEST || !self.making.insert(name.to_owned()) {
            return vec![];
        }
        let was = std::mem::take(&mut self.now);
        match o.kind {
            Kind::Body => self.body(o, depth),
            k if k.is_step() => self.chain(o, depth),
            _ => {
                let mut parts: Vec<Solid> = inputs(file, o)
                    .iter()
                    .map(|i| self.take(i, depth + 1))
                    .collect();
                for l in copied(o).iter().filter(|l| !l.outside) {
                    parts.push(self.as_left(&l.object, depth + 1));
                }
                self.now = parts.concat();
                self.step(o, &parts);
            }
        }
        self.making.remove(name);
        let made = std::mem::replace(&mut self.now, was);
        // (a step's are made as it is, before the next)
        if !o.kind.is_step() {
            self.spare(name, &made);
        }
        self.solids.insert(name.to_owned(), made.clone());
        made
    }

    /// The bodies of `name` for a step to use up: copies where another step
    /// still wants them.
    fn take(&mut self, name: &str, depth: usize) -> Solid {
        let made = self.solid(name, depth);
        let left = self.uses.entry(name.to_owned()).or_insert(1);
        *left = left.saturating_sub(1);
        if *left == 0 || made.is_empty() {
            return made;
        }
        let copies = self.copy(&made);
        if copies.is_empty() { made } else { copies }
    }

    /// Bodies the same as `bodies`, where they are.
    fn copy(&mut self, bodies: &[ObjectId]) -> Solid {
        self.copied_to(bodies, &Placement::NONE)
    }

    /// Copies of `bodies`, moved from them as `p` says.
    fn copied_to(&mut self, bodies: &[ObjectId], p: &Placement) -> Solid {
        if bodies.is_empty() {
            return vec![];
        }
        let was = std::mem::take(&mut self.now);
        let copied = self.all_or_nothing(|run| {
            let first = if p.turns_nothing() {
                slid(p)
            } else {
                turned(p)
            };
            let call = first
                .with_picks("bodies", run.whole(bodies))
                .with_switch("copy", true)
                .with_param("count", 1.0);
            let id = run.call(None, call)?;
            run.now.retain(|b| maker_of(*b) == id);
            if !p.turns_nothing() && !p.stays() {
                let picks = run.whole(&run.now);
                run.call(None, slid(p).with_picks("bodies", picks))?;
            }
            Ok(())
        });
        let now = std::mem::replace(&mut self.now, was);
        match copied {
            Ok(()) => now,
            Err(why) => {
                log::warn!("a body is not copied: {}", why.detail);
                vec![]
            }
        }
    }

    /// A body: its steps, as far as the one it shows, then where it is put.
    fn body(&mut self, o: &Object, depth: usize) {
        let file = self.file;
        let step = |l: &Link| file.object(&l.object).filter(|x| x.kind.is_step());
        let tip = o
            .link("Tip")
            .and_then(step)
            .or_else(|| o.links("Group").iter().rev().find_map(step));
        let Some(tip) = tip else {
            // a body with nothing in it but what it starts from, if that
            if let Some(b) = o.link("BaseFeature") {
                self.now = self.take(&b.object.clone(), depth + 1);
            }
            return;
        };
        self.now = self.solid(&tip.name, depth + 1);
        let bodies = self.now.clone();
        self.place(&bodies, &self.own(o));
    }

    /// The steps up to `o`, in the order they build on each other.
    fn chain(&mut self, o: &Object, depth: usize) {
        let file = self.file;
        let mut steps = vec![o];
        let mut seen: HashSet<&str> = [o.name.as_str()].into();
        let mut at = o;
        while let Some(b) = base_of(file, at).and_then(|n| file.object(&n)) {
            if !b.kind.is_step() {
                self.now = self.take(&b.name, depth + 1);
                break;
            }
            if self.solids.contains_key(&b.name) || !seen.insert(&b.name) {
                self.now = self.solids.get(&b.name).cloned().unwrap_or_default();
                break;
            }
            steps.push(b);
            at = b;
        }
        for s in steps.into_iter().rev() {
            if self.cancel.is_cancelled() {
                return;
            }
            // other bodies it uses up
            let more: Vec<Solid> = if let Some(l) = (s.kind == Kind::BaseFeature)
                .then(|| s.link("BaseFeature"))
                .flatten()
                .filter(|l| file.object(&l.object).is_some_and(|x| x.kind.is_step()))
            {
                vec![self.as_left(&l.object, depth + 1)]
            } else if base_of(file, s).is_none() || s.kind == Kind::BodyBoolean {
                inputs(file, s)
                    .iter()
                    .filter(|i| file.object(i).is_some_and(|x| !x.kind.is_step()))
                    .map(|i| {
                        let now = std::mem::take(&mut self.now);
                        let s = self.take(i, depth + 1);
                        self.now = now;
                        s
                    })
                    .collect()
            } else {
                vec![]
            };
            self.step(s, &more);
            let now = self.now.clone();
            self.solids.insert(s.name.clone(), now.clone());
            self.spare(&s.name, &now);
        }
    }

    /// Copies of what `name` came to, one for each that starts from it, made
    /// before anything changes it.
    fn spare(&mut self, name: &str, made: &[ObjectId]) {
        for _ in 0..self.starts.get(name).copied().unwrap_or(0) {
            let copy = self.copy(made);
            self.copies.entry(name.to_owned()).or_default().push(copy);
        }
    }

    /// The bodies as `name` left them, a step of another body or any solid,
    /// copied for what starts there.
    fn as_left(&mut self, name: &str, depth: usize) -> Solid {
        let file = self.file;
        let holder = file
            .objects()
            .iter()
            .find(|b| b.kind == Kind::Body && b.links("Group").iter().any(|l| l.object == name));
        let was = std::mem::take(&mut self.now);
        self.solid(holder.map_or(name, |b| &b.name), depth);
        // one after the step its body shows
        if !self.copies.contains_key(name) {
            self.solid(name, depth);
        }
        self.now = was;
        self.copies
            .get_mut(name)
            .and_then(Vec::pop)
            .unwrap_or_default()
    }

    /// One step: made with its tool, or as the file's shape of it.
    fn step(&mut self, o: &Object, parts: &[Solid]) {
        let saved = self.saved(&o.name);
        // drawn first, so that they stay whatever comes of the step
        let file = self.file;
        let sketches: Vec<&Object> = o
            .properties()
            .filter_map(|(_, v)| match v {
                cad_fcstd::Value::Links(l) => Some(l),
                _ => None,
            })
            .flatten()
            .filter_map(|l| file.object(&l.object))
            .filter(|x| Self::is_flat(x) || x.kind.is_datum())
            .collect();
        for s in sketches {
            if s.kind == Kind::Sketch {
                let _ = self.sketch(s);
            } else {
                let _ = self.datum(s);
            }
        }
        // and those over a flat shape
        for name in ["Profile", "Base", "Source", "Sections"] {
            for l in o.links(name).to_vec() {
                let flat = file.object(&l.object).is_some_and(|x| {
                    x.kind != Kind::Sketch
                        && !matches!(x.kind, Kind::Body)
                        && !x.kind.is_step()
                        && !x.kind.is_datum()
                });
                let draws = matches!(
                    o.kind,
                    Kind::Pad
                        | Kind::Pocket
                        | Kind::Revolution
                        | Kind::Groove
                        | Kind::Hole
                        | Kind::Loft { .. }
                        | Kind::Pipe { .. }
                        | Kind::Extrusion
                        | Kind::Revolve
                        | Kind::PartLoft
                        | Kind::PartSweep
                );
                if flat && draws {
                    let _ = self.section(&l);
                }
            }
        }
        let first = self.d.model.doc.order().len();
        let before = self.now.clone();
        // some versions keep no shape of a compound, which is what it holds
        if saved.is_none() && o.kind == Kind::Compound && !self.now.is_empty() {
            return;
        }
        let how = match &saved {
            None => How::Nothing(Why::new(words::NO_SHAPE, "")),
            Some(saved) => match self
                .all_or_nothing(|run| run.convert(o, parts, saved))
                .or_else(|why| self.over_its_face(o, parts, saved).map_err(|()| why))
            {
                Ok(()) => {
                    let made = self.d.model.doc.order()[first..].to_vec();
                    self.follow(o, &made);
                    How::Editable
                }
                Err(why) => self.keep_shape(o, saved, why, &before, parts),
            },
        };
        let made: Vec<ObjectId> = self
            .d
            .model
            .doc
            .order()
            .get(first..)
            .unwrap_or_default()
            .to_vec();
        self.steps.push(Step {
            name: o.name.clone(),
            what: o.type_name.clone(),
            label: o.label.clone(),
            import: made.iter().copied().find(|id| {
                let x = self.d.model.doc.get(*id).map(|x| &x.data);
                matches!(x, Some(Feature::Import(_)))
            }),
            feature: made.last().copied(),
            how,
            live: true,
        });
        if matches!(
            self.steps.last(),
            Some(Step {
                how: How::Fixed(_),
                ..
            })
        ) {
            self.cut_off(o);
        }
        self.features.insert(o.name.clone(), made);
    }

    /// A step that sweeps a face, made again with a sketch drawn over the face
    /// as the file has it.
    fn over_its_face(&mut self, o: &Object, parts: &[Solid], saved: &Saved) -> Result<(), ()> {
        let file = self.file;
        let sweeps = matches!(
            o.kind,
            Kind::Pad | Kind::Pocket | Kind::Revolution | Kind::Groove
        );
        let face = o.link("Profile").filter(|l| {
            let faces = l.elements.iter().any(|e| e.starts_with("Face"));
            faces
                && file
                    .object(&l.object)
                    .is_some_and(|x| x.kind != Kind::Sketch)
        });
        if !sweeps || face.is_none() {
            return Err(());
        }
        self.tracing = true;
        let out = self.all_or_nothing(|run| run.convert(o, parts, saved));
        self.tracing = false;
        out.map_err(|_| ())
    }

    /// The steps under `o`, which a fixed shape stands in for now.
    fn cut_off(&mut self, o: &Object) {
        let file = self.file;
        let mut under = vec![o.name.clone()];
        let mut seen = HashSet::new();
        while let Some(name) = under.pop() {
            let Some(x) = file.object(&name).filter(|_| seen.insert(name.clone())) else {
                continue;
            };
            under.extend(inputs(file, x));
            under.extend(base_of(file, x));
            under.extend(x.link("Tip").map(|l| l.object.clone()));
        }
        for s in &mut self.steps {
            s.live &= s.name == o.name || !seen.contains(&s.name);
        }
    }

    /// The step as a shape of the file's: what it adds or takes away, where
    /// the file has that and it comes to the same, else the whole body as the
    /// step leaves it.
    fn keep_shape(
        &mut self,
        o: &Object,
        saved: &Saved,
        why: Why,
        before: &[ObjectId],
        parts: &[Solid],
    ) -> How {
        if matches!(o.kind, Kind::Shape | Kind::Scripted) && parts.iter().all(Vec::is_empty) {
            let _ = self.bring_in(o, &saved.shape, &why);
            return if o.kind == Kind::Shape {
                How::Shape
            } else {
                How::Fixed(why)
            };
        }
        let cut = match o.kind {
            Kind::Pocket | Kind::Groove | Kind::Hole => Some(true),
            Kind::Pad | Kind::Revolution => Some(false),
            Kind::Loft { cut }
            | Kind::Pipe { cut }
            | Kind::Helix { cut }
            | Kind::Primitive { cut, .. } => Some(cut),
            _ => None,
        };
        // a cut that misses, a merge of what is there already: the bodies are
        // the file's as they stand, and no tool here makes nothing
        if self.now == before && !before.is_empty() && parts.is_empty() && self.fits(saved).is_ok()
        {
            return How::Nothing(Why::new(words::NO_CHANGE, why.detail));
        }
        if let (Some(cut), [main]) = (cut, before)
            && let Some(tool) = self.shape_of(&o.name, "AddSubShape")
        {
            let main = *main;
            let kept = self.all_or_nothing(|run| {
                run.now = vec![];
                run.bring_in(o, &tool.shape, &why)?;
                let bodies = run.whole(&run.now);
                run.now = vec![main];
                let call = ToolCall::of(&cad_tools::COMBINE)
                    .with_picks("main", run.whole(&[main]))
                    .with_picks("bodies", bodies)
                    .with_choice("combine", if cut { "subtract" } else { "add" });
                run.call(None, call)?;
                saved
                    .matches(&run.shapes_of(&run.now))
                    .map_err(Why::different)
            });
            if kept.is_ok() {
                return How::Tool(why);
            }
        }
        let gone: Vec<ObjectId> =
            before
                .iter()
                .copied()
                .chain(parts.concat())
                .fold(vec![], |mut v, b| {
                    if !v.contains(&b) {
                        v.push(b);
                    }
                    v
                });
        if !gone.is_empty() {
            let call =
                ToolCall::of(&cad_tools::DELETE_BODY).with_picks("bodies", self.whole(&gone));
            if let Err(e) = self.call(None, call) {
                log::warn!("{}: {}", o.name, e.detail);
            }
        }
        self.now = vec![];
        match self.bring_in(o, &saved.shape, &why) {
            Ok(()) => How::Fixed(why),
            Err(e) => How::Nothing(e),
        }
    }

    /// `shape` as bodies of the part, an Import of it.
    fn bring_in(&mut self, o: &Object, shape: &Shape, why: &Why) -> Result<(), Why> {
        let label = self.label(o);
        let mut x = crate::import::kept(self.d, label.as_deref().unwrap_or(&o.name), shape)
            .map_err(Why::not_built)?;
        x.fixed = why.kind;
        self.apply(label.as_deref(), Feature::Import(x))?;
        Ok(())
    }

    /// `bodies` moved to where `p` puts them.
    fn place(&mut self, bodies: &[ObjectId], p: &Placement) {
        if let Err(why) = self.moved(bodies, p) {
            log::warn!("a body is not moved: {}", why.detail);
        }
    }

    fn moved(&mut self, bodies: &[ObjectId], p: &Placement) -> Result<(), Why> {
        if bodies.is_empty() || p.is_none() {
            return Ok(());
        }
        let was = std::mem::replace(&mut self.now, bodies.to_vec());
        let picks = self.whole(bodies);
        let moved = self.all_or_nothing(|run| {
            if !p.turns_nothing() {
                run.call(None, turned(p).with_picks("bodies", picks.clone()))?;
            }
            if !p.stays() {
                run.call(None, slid(p).with_picks("bodies", picks))?;
            }
            Ok(())
        });
        self.now = was;
        moved
    }

    /// Bodies called as the file calls them, where the user named them there.
    fn called(&mut self, bodies: &[ObjectId], o: &Object) {
        let Some(label) = self.label(o) else {
            return;
        };
        for (i, b) in bodies.iter().enumerate() {
            let label = match i {
                0 => label.clone(),
                i => format!("{label} {}", i + 1),
            };
            crate::bodies::change(&mut self.d.model, *b, |r| r.label = Some(label));
        }
    }
}

/// A Move of bodies by where `p` puts the origin, and one turning them about
/// it as `p` does: together, the one that turns first.
fn slid(p: &Placement) -> ToolCall {
    ToolCall::of(&cad_tools::MOVE_BODIES)
        .with_choice("how", "translate")
        .with_param("dx", p.at[0])
        .with_param("dy", p.at[1])
        .with_param("dz", p.at[2])
}

fn turned(p: &Placement) -> ToolCall {
    let [x, y, z, w] = p.turn;
    let turn = 2.0 * (x * x + y * y + z * z).sqrt().atan2(w);
    ToolCall::of(&cad_tools::MOVE_BODIES)
        .with_choice("how", "rotate")
        .with_choice("about", "line")
        .with_param("to_x", x)
        .with_param("to_y", y)
        .with_param("to_z", z)
        .with_param("angle", turn.to_degrees())
}

/// A plane, an axis or a point that stays at `at`, by nothing.
fn fixed_datum(method: cad_features::attach::Method, at: &Plane) -> Datum {
    Datum {
        method,
        refs: vec![],
        value: 0.0,
        fixed: Some(cad_features::attach::Frame {
            origin: at.origin,
            x: at.x_axis,
            y: at.y_axis,
            z: at.normal,
        }),
        axes: None,
    }
}

#[cfg(test)]
mod tests {
    use super::saved::Saved;
    use super::*;
    use cad_occt::Shape;
    use std::io::Write;

    /// A block 4 by 4 by `high` standing on the XY plane, its middle at `at`.
    fn block(at: [f64; 2], high: f64) -> Shape {
        let base = Shape::plane_face([at[0], at[1], 0.0], [0.0, 0.0, 1.0], 2.0).unwrap();
        let stop = cad_occt::Cancel::new();
        cad_occt::prism(&base, [0.0, 0.0, high], &stop)
            .unwrap()
            .shape
    }

    /// A file of one box 4 by 4 by 10, whose shape there is `shape`.
    fn boxed(shape: &Shape) -> Vec<u8> {
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let options = zip::write::SimpleFileOptions::default();
        out.start_file("Document.xml", options).unwrap();
        let xml = include_str!("../../tests/files/fcstd-box.xml");
        out.write_all(xml.as_bytes()).unwrap();
        out.start_file("Box.brp", options).unwrap();
        out.write_all(shape.to_brep_text().unwrap().as_bytes())
            .unwrap();
        out.finish().unwrap().into_inner()
    }

    fn opened(shape: &Shape) -> (Doc, Report) {
        let id = cad_core::ids::DocId(1);
        open(id, boxed(shape), "Box", &Cancel::default()).unwrap()
    }

    #[test]
    fn a_step_that_comes_out_as_the_file_has_it_edits() {
        let (d, report) = opened(&block([0.0; 2], 10.0));
        assert!(matches!(
            report.steps[..],
            [Step {
                how: How::Editable,
                ..
            }]
        ));
        assert_eq!(report.results, [("Box".to_string(), Ok(()))]);
        assert!(!d.modified);
    }

    /// Never silently wrong: the numbers say 10 high, the file's shape 11.
    #[test]
    fn a_step_that_comes_out_different_is_the_files_shape() {
        let theirs = block([0.0; 2], 11.0);
        let (d, report) = opened(&theirs);
        let [step] = &report.steps[..] else {
            panic!("{:?}", report.steps)
        };
        assert!(
            matches!(&step.how, How::Fixed(why) if why.kind == Some(Unmade::Different)),
            "{step:?}"
        );
        let bodies = d.bodies_at_bar().unwrap().0;
        assert_eq!(bodies.len(), 1);
        let ours = &bodies[0].shape.shape;
        assert_eq!(
            Saved::new(theirs).matches(std::slice::from_ref(ours)),
            Ok(())
        );
    }

    /// Two pairs of blocks that weigh the same about the same middle, in the
    /// same box and on the same planes, are not one shape.
    #[test]
    fn shapes_alike_in_every_total_are_told_apart() {
        let pair = |a, b| Shape::compound(&[block(a, 3.0), block(b, 3.0)]).unwrap();
        let theirs = Saved::new(pair([0.0, 0.0], [20.0, 9.0]));
        assert_eq!(theirs.matches(&[pair([20.0, 9.0], [0.0, 0.0])]), Ok(()));
        assert!(theirs.matches(&[pair([0.0, 9.0], [20.0, 0.0])]).is_err());
        // a corner a hundredth of a millimetre out
        assert!(theirs.matches(&[pair([0.0, 0.0], [20.01, 9.0])]).is_err());
    }

    /// A face by itself holds nothing, and is the same face whichever way it
    /// looks.
    #[test]
    fn a_face_alone_is_told_by_where_it_lies() {
        let face = |z, up| Shape::plane_face([3.0, 0.0, z], [0.0, 0.0, up], 2.0).unwrap();
        let theirs = Saved::new(face(5.0, 1.0));
        assert_eq!(theirs.matches(&[face(5.0, -1.0)]), Ok(()));
        assert!(theirs.matches(&[face(5.1, 1.0)]).is_err());
        assert!(theirs.matches(&[block([3.0, 0.0], 5.0)]).is_err());
    }
}
