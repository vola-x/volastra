//! Drawings, the engine's side: views projected with exact hidden lines,
//! sections, and references from a drawing to model elements.
//!
//! - `drawing.project`: the part's bodies at the bar (or an assembly's
//!   placed components) through OCCT's hidden-line removal
//!   (`cad_occt::hlr`), each curve named by the element it draws as
//!   the part names its elements (`Edge12` of all its bodies as one); kept
//!   by what was projected (its `revision`, a fingerprint of the shapes),
//!   the frame and the cut, every class and visibility, and filtered for
//!   each request.
//! - `drawing.reference.*`: a reference is the element's lasting id
//!   (`id:<hex>`), nothing written into the part. Resolved by id; an id
//!   gone is followed through the splits and merges the part recorded,
//!   and, for one taken in this engine's life, found by where it was
//!   (cad-topo's resolution, as features find their picks): never
//!   re-pointed silently, a split element `ambiguous` with its pieces.

use crate::doc::{Doc, PART};
use crate::part::Upto;
use crate::published::Published;
use crate::{Answer, Engine, fail, plain, refuse};
use cad_core::ids::{DocId, ElementKind, ElementName, ObjectName};
use cad_occt::Shape;
use cad_occt::hlr;
use cad_protocol::RpcError;
use cad_protocol::assembly as pa;
use cad_protocol::envelope::ErrorCode;
use cad_protocol::methods::drawing as pd;
use cad_topo::{ElementId, Kind, NamedShape, Reference, Verdict};
use cad_words::engine::drawings as words;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::f64::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;
use std::sync::Arc;

/// How many projections are kept (a drawing's views, sections and
/// details, each frame and cut its own), the oldest going first.
const KEPT: usize = 64;

/// What the engine keeps for drawings between requests.
#[derive(Default)]
pub struct Store {
    /// Projections by what was projected, its revision, frame and cut.
    projections: HashMap<String, Arc<Full>>,
    order: VecDeque<String>,
    /// Each projected shape's revision by the builds it came from, so a
    /// view asked again does not fingerprint the shapes again.
    revisions: HashMap<(DocId, String), (u64, String)>,
    /// The references drawings took in this engine's life, by id: the
    /// element as it was, so one whose id is gone is found where it was.
    held: HashMap<(DocId, ElementId), Held>,
    /// Assemblies open here as another of their configurations, for views
    /// of them showing it: each a copy, by the assembly
    /// and the configuration, with the assembly's version and what it held
    /// when made.
    pub(crate) assemblies:
        BTreeMap<(DocId, cad_core::ids::ConfigurationId), ((u64, u64), Box<Doc>)>,
    /// What each document's views were drawn with, for its next view.
    meshes: HashMap<DocId, hlr::KeptMeshes>,
}

/// A reference's element as it was when taken: its body and cad-topo's record.
struct Held {
    body: cad_model::ObjectId,
    reference: Reference,
}

impl Store {
    /// A closed document's views and references are not kept.
    pub fn forget(&mut self, doc: DocId) {
        let prefix = format!("{}/", doc.0);
        self.projections.retain(|k, _| !k.starts_with(&prefix));
        self.order.retain(|k| !k.starts_with(&prefix));
        self.revisions.retain(|(d, _), _| *d != doc);
        self.held.retain(|(d, _), _| *d != doc);
        self.assemblies.retain(|(d, _), _| *d != doc);
        self.meshes.remove(&doc);
    }

    fn put(&mut self, key: String, full: Arc<Full>) {
        if self.projections.insert(key.clone(), full).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > KEPT {
            if let Some(old) = self.order.pop_front() {
                self.projections.remove(&old);
            }
        }
    }
}

/// A whole projection, every class and visibility.
struct Full {
    /// Short of the lines of the bodies wholly behind others, more than a
    /// view that shows no hidden lines takes.
    hidden_left_out: bool,
    revision: String,
    curves: Vec<pd::ProjectedCurve>,
    points: Vec<pd::ProjectedPoint>,
    regions: Vec<pd::SectionRegion>,
}

// -- the parts a drawing's document holds -------------------------------------------

/// A use's configuration as a request names it (none: the part's default).
type Used = Option<cad_core::ids::ConfigurationId>;

/// Where a drawing's document keeps a part as one of its configurations:
/// its file, else its uid, and the configuration where one is named (as an
/// assembly keys what it holds, `PartLink::key`).
fn held_key(path: &Option<PathBuf>, uid: &Option<String>, used: Used) -> Option<String> {
    let part = path
        .as_ref()
        .map(|p| p.display().to_string())
        .or_else(|| uid.clone())?;
    Some(match used {
        Some(c) => format!("{part}#{}", c.0),
        None => part,
    })
}

/// What a drawing's document holds of a part as configuration `used`: by
/// its file, else its uid.
fn held_part<'d>(
    parts: &'d BTreeMap<String, Arc<Published>>,
    path: &Option<PathBuf>,
    uid: &Option<String>,
    used: Used,
) -> Option<&'d Arc<Published>> {
    if let Some(key) = held_key(path, &None, used)
        && let Some(h) = parts.get(&key)
    {
        return Some(h);
    }
    let uid = uid.as_ref()?;
    parts
        .values()
        .find(|h| h.uid.as_ref() == Some(uid) && h.configuration == used)
}

/// [`held_part`] as a request names the part.
fn held_as<'d>(
    parts: &'d BTreeMap<String, Arc<Published>>,
    part: &pd::HeldPart,
) -> Option<&'d Arc<Published>> {
    held_part(parts, &part.path, &part.uid, part.configuration)
}

fn not_held(part: &pd::HeldPart) -> RpcError {
    let what = part.path.as_ref().and_then(|p| p.file_stem()).map_or_else(
        || cad_words::Text::from(words::THAT_PART),
        |s| cad_words::Text::verbatim(s.to_string_lossy().into_owned()),
    );
    fail(
        ErrorCode::ObjectNotFound,
        words::what_has_not_reached_the_drawing(what),
    )
}

fn holder(e: &mut Engine, doc: DocId) -> Result<&mut Doc, RpcError> {
    let d = e.doc_mut(doc)?;
    if d.assembly.is_some() {
        return Err(refuse(words::AN_ASSEMBLY_HOLDS_ITS_PARTS_AS));
    }
    Ok(d)
}

/// Keeps `got` as the part it is, under its file else its uid; a copy kept
/// under another key (the part saved since) goes.
fn keep(d: &mut Doc, got: Published) {
    let Some(key) = held_key(&got.path, &got.uid, got.configuration) else {
        return;
    };
    let (uid, used) = (got.uid.clone(), got.configuration);
    // its other configurations stay: each is held under its own key
    d.drawing_parts
        .retain(|k, h| *k == key || uid.is_none() || h.uid != uid || h.configuration != used);
    d.drawing_parts.insert(key, Arc::new(got));
}

/// `drawing.part_held`: the versions of a part's bodies the drawing holds,
/// and its sheet metal bodies, those that came with a flat.
pub fn part_held(e: &mut Engine, p: pa::PartHeldParams) -> Answer {
    let d = holder(e, p.doc)?;
    let held = held_part(&d.drawing_parts, &p.path, &p.uid, p.configuration);
    let sheets = held
        .map(|h| {
            h.bodies
                .iter()
                .filter(|b| b.flat.is_some())
                .map(|b| pa::HeldSheet {
                    body: b.name.clone(),
                    label: b.label.clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    plain(pa::PartHeldResult {
        versions: held.map(|h| h.versions()).unwrap_or_default(),
        uses: vec![],
        sheets,
        sets: vec![],
        flexible: false,
    })
}

/// `drawing.part_result`: a part's result from its own engine, the bodies
/// the drawing held already kept as they were.
pub fn part_result(e: &mut Engine, p: pa::PartResultParams, attachments: Vec<Vec<u8>>) -> Answer {
    let d = holder(e, p.doc)?;
    let held = held_part(
        &d.drawing_parts,
        &p.result.path,
        &p.result.uid,
        p.result.configuration,
    )
    .cloned();
    let got = crate::published::from_wire(p.result, attachments, held.as_deref())?;
    keep(d, got);
    plain(serde_json::Value::Null)
}

/// `drawing.part_closed`: the part as its file has it (its published
/// result, no model, no rebuild), every configuration of it the drawing
/// holds and the one `configuration` names (a view switched to it while
/// the tab is closed), bodies the drawing held already
/// not read again; a part with no file (never saved) is no longer held.
pub fn part_closed(e: &mut Engine, p: pa::PartHeldParams) -> Answer {
    let d = holder(e, p.doc)?;
    // every configuration of it the drawing holds
    let same = |h: &Published| match (&p.path, &h.path) {
        (Some(a), Some(b)) if a == b => true,
        _ => p.uid.is_some() && h.uid == p.uid,
    };
    let mut uses: Vec<Used> = d
        .drawing_parts
        .values()
        .filter(|h| same(h))
        .map(|h| h.configuration)
        .collect();
    if !uses.contains(&p.configuration) {
        uses.push(p.configuration);
    }
    let Some(path) = p.path.as_ref().filter(|p| p.is_file()) else {
        d.drawing_parts.retain(|_, h| !same(h));
        return plain(serde_json::Value::Null);
    };
    for used in uses {
        let held = held_part(&d.drawing_parts, &p.path, &p.uid, used).cloned();
        let read = crate::published::of_file_as(path, used, held.as_deref(), true).map_err(
            |why| match why {
                crate::published::Unread::Assembly => {
                    refuse(words::DRAWINGS_OF_ASSEMBLIES_TAKE_THE_ASSEMBLY)
                }
                crate::published::Unread::Why(w) => fail(ErrorCode::KernelError, w),
            },
        )?;
        keep(d, crate::published::with_holes(read, path));
    }
    plain(serde_json::Value::Null)
}

// -- what is projected ----------------------------------------------------------

/// One body of what a view projects, and how its elements are named.
struct Piece {
    shape: Shape,
    /// Its elements as its body holds them (where it is in its part, for
    /// an assembly's), and where it is put: what its revision is of.
    topology: Arc<cad_occt::Topology>,
    at: Option<cad_occt::Matrix>,
    /// The component it is of (an assembly's view); none: the part's.
    component: Option<ObjectName>,
    /// The part's body it is, and which of them (a part's view): what its
    /// regions hatch by. None in an assembly, where its component is.
    body: Option<(ObjectName, u32)>,
    /// How many of each kind come before it among the bodies its names
    /// count over (the part's, or its component's part's): vertices,
    /// edges, faces.
    before: [u32; 3],
}

/// What a request projects: its bodies, its fingerprint's inputs.
struct Subject {
    pieces: Vec<Piece>,
    /// What its revision is fingerprinted from, cheaply: each body's
    /// build (a part's) or version and placement (an assembly's).
    builds: u64,
}

impl Subject {
    /// What its curves and regions are named by, hashed: what a revision
    /// does not say.
    fn named(&self) -> u64 {
        let mut bytes = vec![];
        for p in &self.pieces {
            for n in p.before {
                bytes.extend(n.to_le_bytes());
            }
            if let Some((body, nth)) = &p.body {
                bytes.extend(body.as_str().as_bytes());
                bytes.extend(nth.to_le_bytes());
            }
        }
        hash_of(&bytes)
    }
}

fn kind_at(k: Kind) -> usize {
    k as usize
}

fn hash_of(bytes: &[u8]) -> u64 {
    xxhash_rust::xxh3::xxh3_64(bytes)
}

/// The part's bodies at the bar (or through one of its features), each
/// numbered as all of them as one.
fn part_subject(
    d: &Doc,
    object: &ObjectName,
    state: Option<&pd::StateHides>,
) -> Result<Subject, RpcError> {
    let bodies = if object.as_str() == PART {
        d.bodies(Upto::Bar)
    } else {
        d.bodies(Upto::Through(d.object_id(object)?))
    };
    let mut before = [0u32; 3];
    let mut pieces = vec![];
    let mut builds = vec![];
    for (nth, b) in (0..).zip(bodies.iter()) {
        // hidden in the state the view shows; the elements after it keep
        // their numbers
        let name = crate::part::body_id_name(&d.model.doc, b.id);
        if !state.is_some_and(|s| s.hides(None, &name)) {
            pieces.push(Piece {
                shape: b.shape.shape.clone(),
                topology: b.shape.topology.clone(),
                at: None,
                component: None,
                body: Some((name, nth)),
                before,
            });
            builds.extend(b.id.0.to_le_bytes());
            builds.extend(d.built_as(b.changed_by).to_le_bytes());
        }
        for k in Kind::ALL {
            before[kind_at(k)] += b.shape.elements(k).len() as u32;
        }
    }
    let faces: usize = pieces.iter().map(|p| p.topology.faces.len()).sum();
    if faces == 0 {
        return Err(nothing_to_draw(d));
    }
    builds.extend(object.as_str().as_bytes());
    Ok(Subject {
        pieces,
        builds: hash_of(&builds),
    })
}

/// A part the drawing's document holds, every body as its published
/// result has them (the part's at its bar), numbered as the part numbers
/// them.
fn held_subject(
    d: &Doc,
    part: &pd::HeldPart,
    object: &ObjectName,
    state: Option<&pd::StateHides>,
) -> Result<Subject, RpcError> {
    let held = held_as(&d.drawing_parts, part).ok_or_else(|| not_held(part))?;
    let mut before = [0u32; 3];
    let mut pieces = vec![];
    let mut builds = vec![];
    for (nth, b) in (0..).zip(&held.bodies) {
        if !state.is_some_and(|s| s.hides(None, &b.name)) {
            pieces.push(Piece {
                shape: b.shape.shape.clone(),
                topology: b.shape.topology.clone(),
                at: None,
                component: None,
                body: Some((b.name.clone(), nth)),
                before,
            });
            builds.extend(b.id.to_le_bytes());
            builds.extend(b.version.as_bytes());
        }
        for k in Kind::ALL {
            before[kind_at(k)] += b.shape.elements(k).len() as u32;
        }
    }
    if pieces.iter().all(|p| p.topology.faces.is_empty()) {
        return Err(fail(
            ErrorCode::KernelError,
            words::label_has_nothing_to_draw(&held.label),
        ));
    }
    builds.extend(object.as_str().as_bytes());
    Ok(Subject {
        pieces,
        builds: hash_of(&builds),
    })
}

fn nothing_to_draw(d: &Doc) -> RpcError {
    fail(
        ErrorCode::KernelError,
        words::label_has_nothing_to_draw(&d.label),
    )
}

/// An assembly's shown components placed: each body of each
/// component's part moved where the component is, named as that part names
/// its elements. `hide` leaves components out; `only` takes just those
/// (a view's ghosts), hidden or not. `state`: what the view's display state
/// hides, in place of what the assembly hides now. `moves`: how far an
/// exploded view draws each from there.
fn assembly_subject(
    d: &Doc,
    hide: &[ObjectName],
    only: &[ObjectName],
    state: Option<&pd::StateHides>,
    moves: &[pd::ExplodedMove],
) -> Result<Subject, RpcError> {
    let view = crate::assembly::view(d);
    let mut pieces = vec![];
    let mut builds = vec![];
    for c in &view.components {
        if hide.contains(&c.name) || (!only.is_empty() && !only.contains(&c.name)) {
            continue;
        }
        // hidden, left out of the configuration it is drawn as, or
        // suppressed
        let shown = state.map_or(c.visible, |s| !s.components.contains(&c.name));
        if c.out() || (only.is_empty() && !shown) {
            continue;
        }
        let Some(part) = crate::assembly::result_of(d, &c.name)? else {
            continue;
        };
        let placed = crate::assembly::matrix_of(&c.placement);
        let mut before = [0u32; 3];
        for b in &part.bodies {
            // a body hidden in this use of it, as its mesh leaves it out; the
            // others of its part, where it is one body of it, whatever the
            // state hides (a state never names them)
            let mesh = crate::assembly::mesh_body(b);
            let hidden = c.body.as_ref().is_some_and(|own| &b.name != own)
                || match state {
                    Some(s) => s.hides(Some(&c.name), &mesh),
                    None => c.hidden_bodies.contains(&mesh),
                };
            if !hidden && !b.shape.topology.faces.is_empty() {
                let mut at = placed;
                let by = pd::moved_by(moves, &c.name, Some(&mesh));
                for (k, by) in by.into_iter().enumerate() {
                    at[4 * k + 3] += by;
                }
                let shape = cad_occt::solids::moved(&b.shape.shape, at)
                    .map_err(|e| fail(ErrorCode::KernelError, e.text()))?;
                pieces.push(Piece {
                    shape,
                    topology: b.shape.topology.clone(),
                    at: Some(at),
                    component: Some(c.name.clone()),
                    body: None,
                    before,
                });
                builds.extend(c.name.as_str().as_bytes());
                builds.extend(b.version.as_bytes());
                for x in at {
                    builds.extend(x.to_bits().to_le_bytes());
                }
            }
            for k in Kind::ALL {
                before[kind_at(k)] += b.shape.elements(k).len() as u32;
            }
        }
    }
    if pieces.is_empty() && only.is_empty() {
        return Err(nothing_to_draw(d));
    }
    Ok(Subject {
        pieces,
        builds: hash_of(&builds),
    })
}

/// What makes projections besides the shapes: the OCCT and hidden-line
/// code (`hlr::PROJECTOR`) and this file, which types and names what they
/// give. In every revision, so a projection kept by its revision (a
/// drawing's, saved in its file) is never one another
/// engine made.
fn projector() -> u64 {
    static P: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *P.get_or_init(|| {
        let mut bytes = vec![];
        for part in hlr::PROJECTOR {
            bytes.extend(part);
        }
        bytes.extend(include_bytes!("drawings.rs"));
        hash_of(&bytes)
    })
}

/// A fingerprint of the shapes' geometry and numbering, as FreeCAD's
/// kernel took one (projection.revision): every vertex, each edge's curve
/// and its ends and middle, each face's surface, box and middle (a face
/// reshaped inside edges and a box that stay, as a fill's tension
/// changed, draws another outline), in element order, and the engine that
/// projects ([`projector`]). It changes when the shapes or their element
/// names would; a rebuild that makes the same shapes keeps it.
fn fingerprint(pieces: &[Piece]) -> String {
    let mut bytes = projector().to_le_bytes().to_vec();
    let push = |bytes: &mut Vec<u8>, p: [f64; 3]| {
        for c in p {
            // to a millionth, as FreeCAD's kernel printed them
            bytes.extend(((c * 1e6).round() as i64).to_le_bytes());
        }
    };
    for p in pieces {
        let t = &p.topology;
        bytes.extend(p.component.as_ref().map_or("", |c| c.as_str()).as_bytes());
        for x in p.at.iter().flatten() {
            bytes.extend(((x * 1e9).round() as i64).to_le_bytes());
        }
        for n in [t.faces.len(), t.edges.len(), t.vertices.len()] {
            bytes.extend((n as u64).to_le_bytes());
        }
        for v in &t.vertices {
            push(&mut bytes, *v);
        }
        for e in &t.edges {
            bytes.push(e.curve);
            push(&mut bytes, e.start);
            push(&mut bytes, e.middle);
            push(&mut bytes, e.end);
        }
        for f in &t.faces {
            bytes.push(f.surface);
            push(&mut bytes, f.low);
            push(&mut bytes, f.high);
            push(&mut bytes, f.centre);
        }
    }
    format!("{:016x}", hash_of(&bytes))
}

// -- the request ---------------------------------------------------------------

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (n > 1e-9 && n.is_finite()).then(|| [v[0] / n, v[1] / n, v[2] / n])
}

/// The view's frame made unit, refused unless its directions are
/// perpendicular.
fn frame_of(f: &pd::ViewFrame) -> Result<pd::ViewFrame, RpcError> {
    let bad = || refuse(words::A_VIEW_FRAME_NEEDS_TWO_PERPENDICULAR);
    let toward = unit(f.toward_viewer).ok_or_else(bad)?;
    let right = unit(f.right).ok_or_else(bad)?;
    let dot: f64 = (0..3).map(|i| toward[i] * right[i]).sum();
    if dot.abs() > 1e-6 {
        return Err(bad());
    }
    Ok(pd::ViewFrame {
        toward_viewer: toward,
        right,
    })
}

/// A section's planes in the order they cut: its parents', outermost
/// first, then its own.
fn planes_of(s: Option<&pd::SectionCut>) -> Result<Vec<hlr::Plane>, RpcError> {
    let Some(s) = s else { return Ok(vec![]) };
    let mut out = vec![];
    for p in &s.parents {
        let normal =
            unit(p.normal).ok_or_else(|| refuse(words::A_SECTION_PARENT_NEEDS_A_NORMAL))?;
        out.push(hlr::Plane {
            origin: p.origin,
            normal,
        });
    }
    let normal = unit(s.normal).ok_or_else(|| refuse(words::A_SECTION_NEEDS_A_NORMAL))?;
    out.push(hlr::Plane {
        origin: s.origin,
        normal,
    });
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn key_of(
    doc: DocId,
    object: &ObjectName,
    revision: &str,
    frame: &pd::ViewFrame,
    planes: &[hlr::Plane],
    hide: &[ObjectName],
    only: &[ObjectName],
    uncut: &[ObjectName],
) -> String {
    let round = |v: f64| (v * 1e9).round() as i64;
    let frame: Vec<i64> = frame
        .toward_viewer
        .iter()
        .chain(&frame.right)
        .map(|&v| round(v))
        .collect();
    let cut: Vec<i64> = planes
        .iter()
        .flat_map(|p| p.origin.into_iter().chain(p.normal))
        .map(round)
        .collect();
    let sorted = |names: &[ObjectName]| {
        let mut v: Vec<&str> = names.iter().map(|n| n.as_str()).collect();
        v.sort_unstable();
        v.dedup();
        format!("{v:?}")
    };
    // a section leaving nothing whole is keyed as it always was
    let uncut = if uncut.is_empty() || planes.is_empty() {
        String::new()
    } else {
        format!("/whole{}", sorted(uncut))
    };
    format!(
        "{}/{}/{revision}/{frame:?}/{cut:?}/{}/{}{uncut}",
        doc.0,
        object.as_str(),
        sorted(hide),
        sorted(only),
    )
}

/// A sheet body of the part laid flat as a drawing draws it, and which body it is: from
/// the part's own document (worked out first where it is not yet) or from the part a
/// drawing's document holds, as it came. Refused as a flat pattern view says why.
fn flat_body(
    e: &mut Engine,
    doc: DocId,
    part: Option<&pd::HeldPart>,
    body: &ObjectName,
) -> Result<(Arc<pd::PublishedFlat>, cad_model::ObjectId), RpcError> {
    let found = match part {
        Some(part) => {
            let d = e.doc(doc)?;
            let held = held_as(&d.drawing_parts, part).ok_or_else(|| not_held(part))?;
            let b = held
                .bodies
                .iter()
                .find(|b| &b.name == body)
                .ok_or_else(|| {
                    fail(
                        ErrorCode::ObjectNotFound,
                        words::label_has_no_body_body_now(body, &held.label),
                    )
                })?;
            let flat = b
                .flat
                .clone()
                .ok_or_else(|| refuse(words::no_flat_of_label_came_with(&b.label, &held.label)))?;
            (flat, cad_model::ObjectId(b.id))
        }
        None => {
            if e.doc(doc)?.assembly.is_some() {
                return Err(refuse(words::AN_ASSEMBLY_LAYS_NOTHING_FLAT_DRAW));
            }
            crate::sheets::flats_ready(e, doc)?;
            let d = e.doc(doc)?;
            let bodies = d.bodies(Upto::Bar);
            let b = bodies
                .iter()
                .find(|b| &crate::part::body_id_name(&d.model.doc, b.id) == body)
                .ok_or_else(|| {
                    fail(
                        ErrorCode::ObjectNotFound,
                        words::label_has_no_body_body_now(body, &d.label),
                    )
                })?;
            let flat = crate::sheets::published_flat(e, d, b).ok_or_else(|| {
                refuse(words::b_is_not_sheet_metal_so(crate::bodies::label(d, b)))
            })?;
            (Arc::new(flat), b.id)
        }
    };
    if let Some(why) = &found.0.refused {
        return Err(refuse(words::it_does_not_lie_flat_why(why.clone())));
    }
    Ok(found)
}

/// Every sheet body's flat a resolve may land on: the part's own (`flats_ready` run
/// first) or those a drawing's document holds.
fn flats_of(
    e: &Engine,
    d: &Doc,
    part: Option<&pd::HeldPart>,
) -> Vec<(cad_model::ObjectId, Arc<pd::PublishedFlat>)> {
    let flats: Vec<(cad_model::ObjectId, Arc<pd::PublishedFlat>)> = match part {
        Some(part) => held_as(&d.drawing_parts, part)
            .map(|h| {
                h.bodies
                    .iter()
                    .filter_map(|b| Some((cad_model::ObjectId(b.id), b.flat.clone()?)))
                    .collect()
            })
            .unwrap_or_default(),
        None => d
            .bodies(Upto::Bar)
            .iter()
            .filter(|b| b.sheet.is_some())
            .filter_map(|b| Some((b.id, Arc::new(crate::sheets::published_flat(e, d, b)?))))
            .collect(),
    };
    flats
        .into_iter()
        .filter(|(_, f)| f.refused.is_none())
        .collect()
}

/// One of a flat pattern view's elements, as `drawing.project` names them: its outline's curves `Edge1` on, its bend lines numbered on after
/// them, its corners `Vertex1` on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum FlatElement {
    Curve(usize),
    Bend(usize),
    Corner(usize),
}

fn flat_element(flat: &pd::PublishedFlat, el: &ElementName) -> Option<FlatElement> {
    let (kind, i) = kind_of(el)?;
    let i = (i as usize).checked_sub(1)?;
    let n = flat.outline.len();
    match kind {
        Kind::Edge if i < n => Some(FlatElement::Curve(i)),
        Kind::Edge if i < n + flat.bends.len() => Some(FlatElement::Bend(i - n)),
        Kind::Vertex if i < flat.corners.len() => Some(FlatElement::Corner(i)),
        _ => None,
    }
}

fn flat_name(flat: &pd::PublishedFlat, el: FlatElement) -> ElementName {
    match el {
        FlatElement::Curve(i) => element_name(Kind::Edge, i as u32 + 1),
        FlatElement::Bend(j) => element_name(Kind::Edge, (flat.outline.len() + j) as u32 + 1),
        FlatElement::Corner(i) => element_name(Kind::Vertex, i as u32 + 1),
    }
}

/// Where one of a flat's elements is, in the flat view's frame lifted to 3D (z 0): what a
/// dimension on the flat measures.
fn flat_geometry(flat: &pd::PublishedFlat, el: FlatElement) -> Option<pd::ElementGeometry> {
    let at = |p: [f64; 2]| [p[0], p[1], 0.0];
    let axis = [0.0, 0.0, 1.0];
    Some(match el {
        FlatElement::Curve(i) => match flat.outline.get(i)? {
            pd::Curve2::Line { start, end } => pd::ElementGeometry::Line {
                start: at(*start),
                end: at(*end),
            },
            pd::Curve2::Circle { center, radius } => pd::ElementGeometry::Circle {
                center: at(*center),
                axis,
                radius: *radius,
                start: None,
                end: None,
            },
            pd::Curve2::Arc {
                center,
                radius,
                start,
                end,
            } => {
                let on = |a: f64| at([center[0] + radius * a.cos(), center[1] + radius * a.sin()]);
                pd::ElementGeometry::Circle {
                    center: at(*center),
                    axis,
                    radius: *radius,
                    start: Some(on(*start)),
                    end: Some(on(*end)),
                }
            }
            _ => return None,
        },
        FlatElement::Bend(j) => {
            let b = flat.bends.get(j)?;
            pd::ElementGeometry::Line {
                start: at(b.from),
                end: at(b.to),
            }
        }
        FlatElement::Corner(i) => pd::ElementGeometry::Point {
            at: at(flat.corners.get(i)?.at),
        },
    })
}

/// The lines of bend `bend` in a flat, in order along it: a cut across a bend leaves it in
/// pieces, and a reference to one keeps to its place among them.
fn bend_pieces(flat: &pd::PublishedFlat, bend: u64) -> Vec<usize> {
    let mut pieces: Vec<usize> = (0..flat.bends.len())
        .filter(|i| flat.bends[*i].bend == bend)
        .collect();
    if let Some(&first) = pieces.first() {
        let b = &flat.bends[first];
        let mut d = [b.to[0] - b.from[0], b.to[1] - b.from[1]];
        // the same way along however the first piece runs
        if d[0] < -1e-9 || (d[0].abs() <= 1e-9 && d[1] < 0.0) {
            d = [-d[0], -d[1]];
        }
        let along = |i: &usize| {
            let l = &flat.bends[*i];
            (l.from[0] + l.to[0]) * d[0] + (l.from[1] + l.to[1]) * d[1]
        };
        pieces.sort_by(|a, b| along(a).total_cmp(&along(b)));
    }
    pieces
}

/// A reference to a flat's line or corner: the lasting id of the
/// folded element it was laid out from (`flat:id:<hex>`), or one piece of a bend
/// (`flat:bend:<bend id, hex>/<piece>/<pieces>`), the bend's id lasting as its own rule
/// does.
const FLAT: &str = "flat:";

/// What a flat reference finds: one element of a flat, several (ambiguous), or none.
fn flat_found(r: &str, found: Vec<(&pd::PublishedFlat, FlatElement)>) -> pd::Resolved {
    let mut names: Vec<ElementName> = vec![];
    let mut one = None;
    for (f, el) in &found {
        let n = flat_name(f, *el);
        if !names.contains(&n) {
            names.push(n);
            one = Some((*f, *el));
        }
    }
    let mut out = pd::Resolved {
        reference: r.to_owned(),
        state: pd::RefState::Lost,
        element: None,
        geometry: None,
        candidates: vec![],
        body: None,
        hole: None,
    };
    match (names.len(), one) {
        (1, Some((f, el))) => {
            out.geometry = flat_geometry(f, el);
            if out.geometry.is_some() {
                out.state = pd::RefState::Ok;
                out.element = names.pop();
            }
        }
        (0, _) => {}
        _ => {
            out.state = pd::RefState::Ambiguous;
            out.candidates = names;
        }
    }
    out
}

/// `flat:…` resolved on the flats a resolve lands on: an id by the folded element it
/// names now (kept, else what it was split or merged into, else where it was), on the
/// flat line or corner laid out from it; a bend's piece by its place among the bend's
/// pieces, while there are as many (or one).
fn flat_resolved<'h>(
    r: &str,
    rest: &str,
    bodies: &Named,
    flats: &[(cad_model::ObjectId, Arc<pd::PublishedFlat>)],
    held: impl Fn(ElementId) -> Option<&'h Held>,
    hole: impl Fn(cad_model::ObjectId, &NamedShape, Kind, u32) -> Option<pd::HoleCallout>,
) -> pd::Resolved {
    let flat_of = |b: cad_model::ObjectId| flats.iter().find(|(id, _)| *id == b).map(|(_, f)| &**f);
    if let Some(id) = rest.strip_prefix("id:").and_then(ElementId::from_hex) {
        let laid = |b: cad_model::ObjectId, kind: Kind, local: u32| {
            let f = flat_of(b)?;
            let el = match kind {
                Kind::Edge => FlatElement::Curve(f.edges.iter().position(|v| v.contains(&local))?),
                Kind::Vertex => {
                    FlatElement::Corner(f.corners.iter().position(|c| c.vertices.contains(&local))?)
                }
                Kind::Face => return None,
            };
            Some((f, el))
        };
        let mut on = None;
        let found = match find(bodies, id, held(id)) {
            Found::One(b, shape, kind, local) => {
                on = hole(b, shape, kind, local);
                laid(b, kind, local).into_iter().collect()
            }
            Found::Several(all) => all
                .into_iter()
                .filter_map(|(b, k, i)| laid(b, k, i))
                .collect(),
            Found::Lost => vec![],
        };
        return pd::Resolved {
            hole: on,
            ..flat_found(r, found)
        };
    }
    let bend = rest.strip_prefix("bend:").and_then(|b| {
        let mut it = b.split('/');
        let id = u64::from_str_radix(it.next()?, 16).ok()?;
        let at: usize = it.next()?.parse().ok()?;
        let of: usize = it.next()?.parse().ok()?;
        Some((id, at, of))
    });
    let Some((bend, at, of)) = bend else {
        return flat_found(r, vec![]);
    };
    for (_, f) in flats {
        let pieces = bend_pieces(f, bend);
        if pieces.is_empty() {
            continue;
        }
        // as many pieces as when it was taken: its own; else one, or which is for the
        // user to say
        let chosen: Vec<usize> = if pieces.len() == of && at < of {
            vec![pieces[at]]
        } else {
            pieces
        };
        return flat_found(
            r,
            chosen
                .into_iter()
                .map(|j| (&**f, FlatElement::Bend(j)))
                .collect(),
        );
    }
    flat_found(r, vec![])
}

/// `drawing.reference.add` on a flat pattern view's elements (`flat`): each the lasting
/// id of the folded element it was laid out from (the longest folded edge along a line),
/// a bend line its bend and its place among the bend's pieces.
fn flat_reference_add(e: &mut Engine, p: &pd::ReferenceAddParams, body: &ObjectName) -> Answer {
    let (flat, on) = flat_body(e, p.doc, p.part.as_ref(), body)?;
    let shape = {
        let d = e.doc(p.doc)?;
        Named::of(d, &ObjectName(PART.into()), p.part.as_ref())?
            .get(on)
            .cloned()
    }
    .ok_or_else(|| {
        fail(
            ErrorCode::ObjectNotFound,
            words::the_part_has_no_body_body(body),
        )
    })?;
    let unnamed = || refuse(words::NOTHING_OF_THE_FOLDED_PART_IS);
    let mut refs = vec![];
    for el in &p.elements {
        let gone = || refuse(words::el_is_not_on_the_flat(el.as_str()));
        let laid_from = |kind: Kind, local: Option<u32>, e: &mut Engine| {
            let local = local.ok_or_else(unnamed)?;
            remember(e, p.doc, on, &shape, kind, local)
                .map(|id| format!("{FLAT}id:{}", id.hex()))
                .ok_or_else(|| refuse(words::THAT_ELEMENT_HAS_NO_LASTING_ID))
        };
        refs.push(match flat_element(&flat, el).ok_or_else(gone)? {
            FlatElement::Curve(i) => laid_from(
                Kind::Edge,
                flat.edges.get(i).and_then(|v| v.first()).copied(),
                e,
            )?,
            FlatElement::Corner(i) => laid_from(
                Kind::Vertex,
                flat.corners
                    .get(i)
                    .and_then(|c| c.vertices.first())
                    .copied(),
                e,
            )?,
            FlatElement::Bend(j) => {
                let bend = flat.bends[j].bend;
                let pieces = bend_pieces(&flat, bend);
                let at = pieces.iter().position(|k| *k == j).unwrap_or(0);
                format!("{FLAT}bend:{bend:x}/{at}/{}", pieces.len())
            }
        });
    }
    plain(pd::ReferenceAddResult {
        refs,
        written: false,
    })
}

/// A sheet metal body laid flat: from the part's own
/// document, or from what a drawing's document holds of it (its published
/// result, sent with flats or read from its file). Its outline and holes
/// visible and sharp, its corners as points, each named as references to
/// them are taken; its bends as they are; nothing
/// projected, since a flat is already 2D.
fn flat_view(e: &mut Engine, p: &pd::ProjectParams, body: &ObjectName) -> Answer {
    let (flat, _) = flat_body(e, p.doc, p.part.as_ref(), body)?;
    let mut what = serde_json::to_vec(&*flat).unwrap_or_default();
    what.extend(projector().to_le_bytes());
    let revision = format!("flat-{:016x}", hash_of(&what));
    if p.check.is_some() {
        return checked(revision);
    }
    // named as references to them are taken (`flat_element`)
    let curves: Vec<pd::ProjectedCurve> = flat
        .outline
        .iter()
        .enumerate()
        .map(|(i, c)| pd::ProjectedCurve {
            curve: c.clone(),
            visible: true,
            class: pd::EdgeClass::Sharp,
            source: Some(flat_name(&flat, FlatElement::Curve(i))),
            component: None,
            edge_on: false,
        })
        .collect();
    let points: Vec<pd::ProjectedPoint> = flat
        .corners
        .iter()
        .enumerate()
        .map(|(i, c)| pd::ProjectedPoint {
            at: c.at,
            visible: true,
            source: flat_name(&flat, FlatElement::Corner(i)),
            component: None,
        })
        .collect();
    let bend_lines: Vec<pd::Curve2> = flat
        .bends
        .iter()
        .map(|b| pd::Curve2::Line {
            start: b.from,
            end: b.to,
        })
        .collect();
    let bounds = bounds(
        curves.iter().map(|c| &c.curve).chain(bend_lines.iter()),
        std::iter::empty(),
    );
    plain(pd::ProjectResult {
        hidden_left_out: false,
        revision,
        curves,
        points,
        regions: vec![],
        bends: flat.bends.clone(),
        bounds,
    })
}

/// The answer to a check (`ProjectParams::check`): the
/// revision what would be projected has, nothing projected. The app
/// compares it with the one it holds.
/// A revision as finely drawn as `curves` asks: none, the revision as it
/// always was.
fn with_curves(revision: String, curves: Option<pd::CurveFineness>) -> String {
    match curves {
        None => revision,
        Some(c) => {
            let mut bytes = c.tolerance.to_bits().to_le_bytes().to_vec();
            bytes.extend(c.per_size.to_bits().to_le_bytes());
            format!("{revision}-c{:08x}", hash_of(&bytes) as u32)
        }
    }
}

/// How far a projected curve drawn as a polyline may lie from it (mm):
/// `curves`' tolerance, doubled while it stays within the model's box's
/// diagonal over `per_size` (0: as asked), as the view meshes a big body
/// coarser; none, `hlr::DEFLECTION`.
fn curve_deflection(subject: &Subject, curves: Option<pd::CurveFineness>) -> f64 {
    let Some(c) = curves else {
        return hlr::DEFLECTION;
    };
    let mut d = if c.tolerance.is_finite() && c.tolerance > 0.0 {
        c.tolerance
    } else {
        hlr::DEFLECTION
    };
    if !(c.per_size.is_finite() && c.per_size > 0.0) {
        return d;
    }
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for piece in &subject.pieces {
        if let Ok(Some((a, b))) = cad_occt::rematch::bound_box(&piece.shape) {
            for k in 0..3 {
                lo[k] = lo[k].min(a[k]);
                hi[k] = hi[k].max(b[k]);
            }
        }
    }
    let diagonal = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt();
    while diagonal.is_finite() && d * 2.0 <= diagonal / c.per_size {
        d *= 2.0;
    }
    d
}

fn checked(revision: String) -> Answer {
    plain(pd::ProjectResult {
        revision,
        ..Default::default()
    })
}

/// `drawing.project`.
pub fn project(e: &mut Engine, p: pd::ProjectParams) -> Answer {
    if let Some(body) = &p.flat {
        return flat_view(e, &p, body);
    }
    let cancel = e.cancel.clone();
    let frame = frame_of(&p.frame)?;
    let planes = planes_of(p.section.as_ref())?;
    // an assembly as another of its configurations: a copy shown as it
    let shown_as = match &p.part {
        None => crate::assembly::drawn_as(
            &e.docs,
            &crate::algo::Reads::of(e),
            p.doc,
            p.configuration,
            &mut e.drawings.assemblies,
        ),
        Some(_) => None,
    };
    let d = e.doc(p.doc)?;
    let subject = match &p.part {
        Some(part) => held_subject(d, part, &p.object, p.state.as_ref())?,
        None if d.assembly.is_some() => {
            let copy = shown_as
                .and_then(|c| e.drawings.assemblies.get(&(p.doc, c)))
                .map(|(_, copy)| &**copy);
            assembly_subject(
                copy.unwrap_or(d),
                &p.hide,
                &p.only,
                p.state.as_ref(),
                &p.moves,
            )?
        }
        None => part_subject(d, &p.object, p.state.as_ref())?,
    };
    let full = if subject.pieces.is_empty() {
        if p.check.is_some() {
            return checked("empty".into());
        }
        // an assembly's ghosts when none of them has a shape
        Arc::new(Full {
            hidden_left_out: false,
            revision: "empty".into(),
            curves: vec![],
            points: vec![],
            regions: vec![],
        })
    } else {
        let which = format!(
            "{}/{:?}/{:?}/{:?}/{:?}/{:?}/{:?}",
            p.object.as_str(),
            p.moves,
            p.hide,
            p.only,
            p.state,
            p.part
                .as_ref()
                .and_then(|h| held_key(&h.path, &h.uid, h.configuration)),
            shown_as.map(|c| c.0)
        );
        let revision = match e.drawings.revisions.get(&(p.doc, which.clone())) {
            Some((builds, rev)) if *builds == subject.builds => rev.clone(),
            _ => {
                let rev = fingerprint(&subject.pieces);
                e.drawings
                    .revisions
                    .insert((p.doc, which.clone()), (subject.builds, rev.clone()));
                rev
            }
        };
        // drawn as finely as asked (Settings' Curve quality):
        // other lines, another revision
        let revision = with_curves(revision, p.curves);
        if p.check.is_some() {
            return checked(revision);
        }
        let uncut = p.section.as_ref().map_or(&[][..], |c| c.uncut.as_slice());
        // by what is drawn and how it is named, never how it was asked for:
        // a state hiding nothing is the model as it shows
        let key = format!(
            "{}/{:016x}{}",
            key_of(
                p.doc, &p.object, &revision, &frame, &planes, &p.hide, &p.only, uncut,
            ),
            subject.named(),
            match p.trails.is_empty() {
                true => String::new(),
                false => format!("/{:016x}", hash_of(format!("{:?}", p.trails).as_bytes())),
            }
        );
        // one made short of its hidden lines answers who asks for few alone
        let short = format!("{key}/short");
        let most = if p.hidden { p.hidden_at_most } else { Some(0) };
        let kept = e
            .drawings
            .projections
            .get(&key)
            .or_else(|| most.and_then(|_| e.drawings.projections.get(&short)));
        match kept {
            Some(full) => full.clone(),
            None => {
                // the pieces of the components the section leaves whole
                let whole: Vec<usize> = subject
                    .pieces
                    .iter()
                    .enumerate()
                    .filter(|(_, piece)| {
                        piece.component.as_ref().is_some_and(|c| uncut.contains(c))
                    })
                    .map(|(i, _)| i)
                    .collect();
                let deflection = curve_deflection(&subject, p.curves);
                let meshes = e.drawings.meshes.entry(p.doc).or_default();
                let mut full = projected(
                    &subject, &frame, &planes, &whole, revision, deflection, most, meshes, &cancel,
                )?;
                full.curves
                    .extend(trails(&subject, &frame, &planes, &p.trails)?);
                let full = Arc::new(full);
                let key = if full.hidden_left_out { short } else { key };
                e.drawings.put(key, full.clone());
                full
            }
        }
    };
    // most of a big assembly is behind something: its hidden lines are a
    // thousand times what shows, and only a view that draws them asks for all
    let hidden_left_out = p.hidden
        && p.hidden_at_most.is_some_and(|most| {
            full.hidden_left_out || full.curves.iter().filter(|c| !c.visible).count() > most
        });
    let hidden = p.hidden && !hidden_left_out;
    let curves: Vec<pd::ProjectedCurve> = full
        .curves
        .iter()
        .filter(|c| (hidden || c.visible) && (p.tangent || c.class != pd::EdgeClass::Tangent))
        .cloned()
        .collect();
    let points: Vec<pd::ProjectedPoint> = full
        .points
        .iter()
        .filter(|q| hidden || q.visible)
        .cloned()
        .collect();
    let bounds = bounds(
        curves
            .iter()
            .map(|c| &c.curve)
            .chain(full.regions.iter().flat_map(|r| r.loops.iter().flatten())),
        points.iter().map(|q| q.at),
    );
    plain(pd::ProjectResult {
        revision: full.revision.clone(),
        curves,
        points,
        regions: full.regions.clone(),
        bends: vec![],
        bounds,
        hidden_left_out,
    })
}

fn curve2(c: &hlr::Curve2) -> pd::Curve2 {
    match c.clone() {
        hlr::Curve2::Line { start, end } => pd::Curve2::Line { start, end },
        hlr::Curve2::Circle { center, radius } => pd::Curve2::Circle { center, radius },
        hlr::Curve2::Arc {
            center,
            radius,
            start,
            end,
        } => pd::Curve2::Arc {
            center,
            radius,
            start,
            end,
        },
        hlr::Curve2::Ellipse {
            center,
            major,
            minor,
            rotation,
        } => pd::Curve2::Ellipse {
            center,
            major,
            minor,
            rotation,
        },
        hlr::Curve2::EllipticArc {
            center,
            major,
            minor,
            rotation,
            start,
            end,
        } => pd::Curve2::EllipticArc {
            center,
            major,
            minor,
            rotation,
            start,
            end,
        },
        hlr::Curve2::Polyline { points } => pd::Curve2::Polyline { points },
    }
}

fn element_name(kind: Kind, index: u32) -> ElementName {
    ElementName::new(
        match kind {
            Kind::Face => ElementKind::Face,
            Kind::Edge => ElementKind::Edge,
            Kind::Vertex => ElementKind::Vertex,
        },
        index,
    )
}

/// How many places along each piece of an explode line are looked at for a part
/// in front of it, and how often each end of what shows is then halved.
const TRAIL_LOOKS: usize = 64;
const TRAIL_HALVINGS: usize = 9;

/// The pieces of an exploded view's lines that show: where no
/// part drawn is in front of them, a section's planes taking what they take of
/// the parts from the lines too. A component not drawn has none.
fn trails(
    subject: &Subject,
    frame: &pd::ViewFrame,
    planes: &[hlr::Plane],
    trails: &[pd::ExplodeTrail],
) -> Result<Vec<pd::ProjectedCurve>, RpcError> {
    type P3 = [f64; 3];
    let dot = |a: P3, b: P3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let on = |a: P3, b: P3, s: f64| -> P3 { std::array::from_fn(|k| a[k] + (b[k] - a[k]) * s) };
    let toward = frame.toward_viewer;
    let up = frame.up();
    let flat = |p: P3| [dot(p, frame.right), dot(p, up)];
    let failed = |e: cad_occt::OcctError| fail(ErrorCode::KernelError, e.text());
    let legs: Vec<(&ObjectName, P3, P3)> = trails
        .iter()
        .filter(|t| {
            subject
                .pieces
                .iter()
                .any(|p| p.component.as_ref() == Some(&t.component))
        })
        .flat_map(|t| t.points.windows(2).map(|w| (&t.component, w[0], w[1])))
        // one straight at the viewer is a point
        .filter(|(_, a, b)| {
            let (a, b) = (flat(*a), flat(*b));
            (a[0] - b[0]).hypot(a[1] - b[1]) > 1e-6
        })
        .collect();
    if legs.is_empty() {
        return Ok(vec![]);
    }
    // each piece with its box as the view has it: across, up, and nearest
    let mut boxed = vec![];
    for p in &subject.pieces {
        let Some((lo, hi)) = cad_occt::rematch::bound_box(&p.shape).map_err(failed)? else {
            continue;
        };
        let (mut a, mut b) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        let mut near = f64::NEG_INFINITY;
        for k in 0..8 {
            let c: P3 = std::array::from_fn(|i| if k >> i & 1 == 0 { lo[i] } else { hi[i] });
            let q = flat(c);
            for i in 0..2 {
                a[i] = a[i].min(q[i]);
                b[i] = b[i].max(q[i]);
            }
            near = near.max(dot(c, toward));
        }
        boxed.push((&p.shape, a, b, near));
    }
    // what a section takes away has no line, and hides nothing: there a line
    // stops where it goes into a part, one with faces before and behind it
    let cut = |p: P3| {
        planes
            .iter()
            .any(|c| dot(std::array::from_fn(|k| p[k] - c.origin[k]), c.normal) > 1e-6)
    };
    let shows = |points: &[P3]| -> Result<Vec<bool>, RpcError> {
        let mut shown: Vec<bool> = points.iter().map(|p| !cut(*p)).collect();
        let sectioned = !planes.is_empty();
        for (shape, a, b, near) in &boxed {
            let behind: Vec<usize> = (0..points.len())
                .filter(|i| {
                    let q = flat(points[*i]);
                    shown[*i]
                        && (0..2).all(|k| q[k] >= a[k] && q[k] <= b[k])
                        && (sectioned || dot(points[*i], toward) < *near)
                })
                .collect();
            if behind.is_empty() {
                continue;
            }
            let asked: Vec<P3> = behind.iter().map(|i| points[*i]).collect();
            let mut hidden = shape.hides_points(&asked, toward).map_err(failed)?;
            if sectioned {
                let back = shape
                    .hides_points(&asked, toward.map(|x| -x))
                    .map_err(failed)?;
                hidden.iter_mut().zip(back).for_each(|(h, b)| *h &= b);
            }
            for (i, h) in behind.into_iter().zip(hidden) {
                shown[i] &= !h;
            }
        }
        Ok(shown)
    };
    let step = 1.0 / TRAIL_LOOKS as f64;
    let looks: Vec<P3> = legs
        .iter()
        .flat_map(|(_, a, b)| (0..=TRAIL_LOOKS).map(|k| on(*a, *b, k as f64 * step)))
        .collect();
    let shown = shows(&looks)?;
    // where what shows starts and stops: between a place that does and the
    // next that does not, halved down
    let mut turns: Vec<(usize, f64, f64)> = vec![];
    for (l, s) in shown.chunks(TRAIL_LOOKS + 1).enumerate() {
        for k in 0..TRAIL_LOOKS {
            if s[k] != s[k + 1] {
                let (a, b) = (k as f64 * step, (k + 1) as f64 * step);
                turns.push(if s[k] { (l, a, b) } else { (l, b, a) });
            }
        }
    }
    for _ in 0..TRAIL_HALVINGS {
        let mids: Vec<P3> = turns
            .iter()
            .map(|(l, seen, gone)| on(legs[*l].1, legs[*l].2, (seen + gone) / 2.0))
            .collect();
        for (t, seen) in turns.iter_mut().zip(shows(&mids)?) {
            let mid = (t.1 + t.2) / 2.0;
            if seen {
                t.1 = mid;
            } else {
                t.2 = mid;
            }
        }
    }
    let mut out = vec![];
    for (l, s) in shown.chunks(TRAIL_LOOKS + 1).enumerate() {
        let (component, a, b) = legs[l];
        let mut ends: Vec<f64> = turns.iter().filter(|t| t.0 == l).map(|t| t.1).collect();
        if s[0] {
            ends.insert(0, 0.0);
        }
        if s[TRAIL_LOOKS] {
            ends.push(1.0);
        }
        for w in ends.chunks_exact(2) {
            out.push(pd::ProjectedCurve {
                curve: pd::Curve2::Line {
                    start: flat(on(a, b, w[0])),
                    end: flat(on(a, b, w[1])),
                },
                visible: true,
                class: pd::EdgeClass::Trail,
                source: None,
                component: Some(component.clone()),
                edge_on: false,
            });
        }
    }
    Ok(out)
}

/// The projection run, its sources named as the part names its elements;
/// the pieces `whole` (an assembly's components a section leaves whole)
/// not cut.
#[allow(clippy::too_many_arguments)]
fn projected(
    subject: &Subject,
    frame: &pd::ViewFrame,
    planes: &[hlr::Plane],
    whole: &[usize],
    revision: String,
    deflection: f64,
    hidden_at_most: Option<usize>,
    meshes: &hlr::KeptMeshes,
    cancel: &cad_occt::Cancel,
) -> Result<Full, RpcError> {
    let shapes: Vec<&Shape> = subject.pieces.iter().map(|p| &p.shape).collect();
    let t0 = std::time::Instant::now();
    let made = hlr::project_with(
        &shapes,
        frame.toward_viewer,
        frame.right,
        planes,
        whole,
        0,
        deflection,
        hidden_at_most,
        meshes,
        cancel,
    )
    .map_err(|e| match e {
        cad_occt::OcctError::Cancelled => fail(ErrorCode::Stopped, cad_words::engine::lib::STOPPED),
        e => fail(
            ErrorCode::KernelError,
            words::the_view_could_not_be_projected(&e),
        ),
    })?;
    let named = |el: hlr::Element| -> (Option<ElementName>, Option<ObjectName>) {
        let Some(piece) = subject.pieces.get(el.body) else {
            return (None, None);
        };
        let index = piece.before[kind_at(el.kind)] + el.index;
        (Some(element_name(el.kind, index)), piece.component.clone())
    };
    // a line drawn of a round edge: one seen edge-on, its ends no corners
    let round = |el: hlr::Element| {
        el.kind == Kind::Edge
            && subject
                .pieces
                .get(el.body)
                .and_then(|p| p.topology.edges.get((el.index as usize).checked_sub(1)?))
                .is_some_and(|e| e.curve == 1)
    };
    let curves = made
        .curves
        .iter()
        .map(|c| {
            let (source, component) = c.source.map(named).unwrap_or((None, None));
            pd::ProjectedCurve {
                curve: curve2(&c.curve),
                visible: c.visible,
                class: match c.class {
                    hlr::Class::Sharp => pd::EdgeClass::Sharp,
                    hlr::Class::Tangent => pd::EdgeClass::Tangent,
                    hlr::Class::Silhouette => pd::EdgeClass::Silhouette,
                },
                edge_on: matches!(c.curve, hlr::Curve2::Line { .. }) && c.source.is_some_and(round),
                source,
                component,
            }
        })
        .collect::<Vec<_>>();
    let points = made
        .points
        .iter()
        .filter_map(|q| {
            let (source, component) = named(q.vertex);
            Some(pd::ProjectedPoint {
                at: q.at,
                visible: q.visible,
                source: source?,
                component,
            })
        })
        .collect();
    let regions = made
        .regions
        .iter()
        .map(|r| {
            let of = subject.pieces.get(r.body);
            let body = of.and_then(|p| p.body.as_ref());
            pd::SectionRegion {
                loops: r
                    .loops
                    .iter()
                    .map(|l| l.iter().map(curve2).collect())
                    .collect(),
                body: body
                    .map(|(name, _)| name.clone())
                    .or_else(|| of?.component.clone()),
                nth: body.map(|(_, nth)| *nth),
            }
        })
        .collect();
    log::debug!(
        "drawing.project: cut {:.1} ms, hlr {:.1} ms, pieces {:.1} ms, points {:.1} ms, total {:.1} ms; {} curves",
        made.timing.cut,
        made.timing.hlr,
        made.timing.walk,
        made.timing.points,
        t0.elapsed().as_secs_f64() * 1e3,
        curves.len()
    );
    Ok(Full {
        hidden_left_out: made.hidden_left_out,
        revision,
        curves,
        points,
        regions,
    })
}

fn r7(x: f64) -> f64 {
    let v = (x * 1e7).round() / 1e7;
    if v == 0.0 { 0.0 } else { v }
}

/// Points whose box is the curve's box.
fn bound_points(c: &pd::Curve2, out: &mut Vec<[f64; 2]>) {
    match c {
        pd::Curve2::Line { start, end } => out.extend([*start, *end]),
        pd::Curve2::Polyline { points } => out.extend(points.iter().copied()),
        pd::Curve2::Circle { center, radius } => {
            let [x, y] = *center;
            out.extend([[x - radius, y - radius], [x + radius, y + radius]]);
        }
        pd::Curve2::Arc {
            center,
            radius,
            start,
            end,
        } => {
            let at = |t: f64| [center[0] + radius * t.cos(), center[1] + radius * t.sin()];
            out.extend([at(*start), at(*end)]);
            let mut q = (start / FRAC_PI_2).ceil();
            while q * FRAC_PI_2 <= *end {
                out.push(at(q * FRAC_PI_2));
                q += 1.0;
            }
        }
        pd::Curve2::Ellipse {
            center,
            major,
            minor,
            rotation,
        }
        | pd::Curve2::EllipticArc {
            center,
            major,
            minor,
            rotation,
            ..
        } => {
            let (t0, t1) = match c {
                pd::Curve2::EllipticArc { start, end, .. } => (*start, *end),
                _ => (0.0, TAU),
            };
            let (s, k) = rotation.sin_cos();
            let n = 64;
            for i in 0..=n {
                let t = t0 + (t1 - t0) * i as f64 / n as f64;
                let (a, b) = (major * t.cos(), minor * t.sin());
                out.push([center[0] + a * k - b * s, center[1] + a * s + b * k]);
            }
        }
    }
}

/// `[min, max]` of everything sent.
fn bounds<'a>(
    curves: impl Iterator<Item = &'a pd::Curve2>,
    points: impl Iterator<Item = [f64; 2]>,
) -> [[f64; 2]; 2] {
    let mut all = vec![];
    for c in curves {
        bound_points(c, &mut all);
    }
    all.extend(points);
    if all.is_empty() {
        return [[0.0; 2]; 2];
    }
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in all {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    [[r7(lo[0]), r7(lo[1])], [r7(hi[0]), r7(hi[1])]]
}

// -- references -----------------------------------------------------------------

fn kind_of(el: &ElementName) -> Option<(Kind, u32)> {
    let (k, i) = el.parse()?;
    Some((
        match k {
            ElementKind::Face => Kind::Face,
            ElementKind::Edge => Kind::Edge,
            ElementKind::Vertex => Kind::Vertex,
        },
        i,
    ))
}

fn not_on_assembly() -> RpcError {
    refuse(words::DIMENSIONS_DO_NOT_ATTACH_TO_AN)
}

/// The bodies references name elements of, in the order the part numbers
/// their elements (all of them as one): each body's id and named shape.
#[derive(Clone)]
struct Named<'a>(Vec<(cad_model::ObjectId, &'a NamedShape)>);

impl<'a> Named<'a> {
    /// The part's own at the bar (or through a feature, as
    /// `drawing.project` drew it), or the part a drawing's document holds.
    fn of(
        d: &'a Doc,
        object: &ObjectName,
        part: Option<&pd::HeldPart>,
    ) -> Result<Named<'a>, RpcError> {
        if let Some(part) = part {
            let held = held_as(&d.drawing_parts, part).ok_or_else(|| not_held(part))?;
            return Ok(Named(
                held.bodies
                    .iter()
                    .map(|b| (cad_model::ObjectId(b.id), &b.shape))
                    .collect(),
            ));
        }
        if d.assembly.is_some() {
            return Err(not_on_assembly());
        }
        let bodies = if object.as_str() == PART {
            d.bodies(Upto::Bar)
        } else {
            d.bodies(Upto::Through(d.object_id(object)?))
        };
        Ok(Named(bodies.iter().map(|b| (b.id, &b.shape)).collect()))
    }

    fn get(&self, id: cad_model::ObjectId) -> Option<&'a NamedShape> {
        self.0.iter().find(|(b, _)| *b == id).map(|(_, s)| *s)
    }

    /// Which body element `index` of `kind` of all of them is on, and its
    /// index there.
    fn locate(&self, kind: Kind, index: u32) -> Option<(cad_model::ObjectId, &'a NamedShape, u32)> {
        let mut at = index;
        for (id, shape) in &self.0 {
            let n = shape.elements(kind).len() as u32;
            if at >= 1 && at <= n {
                return Some((*id, *shape, at));
            }
            at = at.checked_sub(n)?;
        }
        None
    }

    fn index_in_all(&self, body: cad_model::ObjectId, kind: Kind, local: u32) -> Option<u32> {
        let mut before = 0;
        for (id, shape) in &self.0 {
            if *id == body {
                return Some(before + local);
            }
            before += shape.elements(kind).len() as u32;
        }
        None
    }
}

/// Keeps what a reference to element `local` of `kind` of `shape` (body
/// `body`) was, so it can be found again by where it was once its id is
/// gone; its id.
pub(crate) fn remember(
    e: &mut Engine,
    doc: DocId,
    body: cad_model::ObjectId,
    shape: &NamedShape,
    kind: Kind,
    local: u32,
) -> Option<ElementId> {
    let reference = Reference::to(shape, kind, local)?;
    let id = reference.id;
    e.drawings.held.insert((doc, id), Held { body, reference });
    Some(id)
}

/// `drawing.reference.add`: each element's lasting id; nothing is written
/// into the part.
pub fn reference_add(e: &mut Engine, p: pd::ReferenceAddParams) -> Answer {
    if let Some(body) = &p.flat {
        return flat_reference_add(e, &p, body);
    }
    let picked: Vec<(cad_model::ObjectId, NamedShape, Kind, u32)> = {
        let d = e.doc(p.doc)?;
        let bodies = Named::of(d, &p.object, p.part.as_ref())?;
        p.elements
            .iter()
            .map(|el| {
                let gone = || refuse(words::el_is_not_on_the_part(el.as_str()));
                let (kind, index) = kind_of(el).ok_or_else(gone)?;
                let (body, shape, local) = bodies.locate(kind, index).ok_or_else(gone)?;
                Ok((body, shape.clone(), kind, local))
            })
            .collect::<Result<_, RpcError>>()?
    };
    let refs = picked
        .iter()
        .map(|(body, shape, kind, local)| {
            remember(e, p.doc, *body, shape, *kind, *local)
                .map(|id| format!("id:{}", id.hex()))
                .ok_or_else(|| refuse(words::THAT_ELEMENT_HAS_NO_LASTING_ID))
        })
        .collect::<Result<Vec<_>, RpcError>>()?;
    plain(pd::ReferenceAddResult {
        refs,
        written: false,
    })
}

/// `drawing.reference.rebind`: an id names one element, so re-attaching
/// one adds a new reference.
pub fn reference_rebind(e: &mut Engine, p: pd::RebindParams) -> Answer {
    e.doc(p.doc)?;
    if p.reference.starts_with("id:") || p.reference.starts_with(FLAT) {
        return Err(refuse(words::AN_ID_NAMES_ONE_ELEMENT_RE));
    }
    Err(refuse(words::THAT_REFERENCE_IS_GONE_ATTACH_IT))
}

/// `drawing.reference.remove`: ids are the part's and stay; nothing to do
/// but forget what was kept of them.
pub fn reference_remove(e: &mut Engine, p: pd::ReferencesParams) -> Answer {
    e.doc(p.doc)?;
    for r in &p.refs {
        let r = r.strip_prefix(FLAT).unwrap_or(r);
        if let Some(id) = r.strip_prefix("id:").and_then(ElementId::from_hex) {
            e.drawings.held.remove(&(p.doc, id));
        }
    }
    plain(serde_json::Value::Null)
}

/// What one reference finds: a body's element, several, or nothing.
enum Found<'a> {
    One(cad_model::ObjectId, &'a NamedShape, Kind, u32),
    Several(Vec<(cad_model::ObjectId, Kind, u32)>),
    Lost,
}

/// The verdict on one body, as features judge their picks
/// (`cad_features::Target::pick`): one element, else its pieces or
/// candidates, else nothing.
fn judged<'a>(id: cad_model::ObjectId, shape: &'a NamedShape, kind: Kind, v: Verdict) -> Found<'a> {
    match v {
        Verdict::Kept(i) | Verdict::Found(i) | Verdict::Changed(i) => {
            Found::One(id, shape, kind, i)
        }
        Verdict::Followed(v) | Verdict::Ambiguous(v) if v.len() == 1 => {
            Found::One(id, shape, kind, v[0])
        }
        Verdict::Followed(v) | Verdict::Ambiguous(v) if !v.is_empty() => {
            Found::Several(v.into_iter().map(|i| (id, kind, i)).collect())
        }
        _ => Found::Lost,
    }
}

/// Every piece descended from `id` in every body, the one keeping it too
/// (`ReferencesParams::pieces`): a face split in two, in
/// one body or into two, is both.
fn find_pieces<'a>(bodies: &Named<'a>, id: ElementId) -> Found<'a> {
    let mut pieces = vec![];
    for (b, shape) in &bodies.0 {
        if let Some((kind, v)) = cad_topo::pieces_of(id, shape) {
            pieces.extend(v.into_iter().map(|i| (*b, kind, i)));
        }
    }
    match pieces.as_slice() {
        [] => Found::Lost,
        [(b, k, i)] => match bodies.get(*b) {
            Some(shape) => Found::One(*b, shape, *k, *i),
            None => Found::Lost,
        },
        _ => Found::Several(pieces),
    }
}

fn find<'a>(bodies: &Named<'a>, id: ElementId, held: Option<&Held>) -> Found<'a> {
    let Some(held) = held else {
        // only its id: kept, or what it was split or merged into
        let mut pieces = vec![];
        for (b, shape) in &bodies.0 {
            match cad_topo::resolve_id(id, shape) {
                Some((kind, Verdict::Kept(i))) => return Found::One(*b, shape, kind, i),
                Some((kind, v)) => pieces.extend(v.all().into_iter().map(|i| (*b, kind, i))),
                None => {}
            }
        }
        return match pieces.as_slice() {
            [] => Found::Lost,
            [(b, k, i)] => match bodies.get(*b) {
                Some(shape) => Found::One(*b, shape, *k, *i),
                None => Found::Lost,
            },
            _ => Found::Several(pieces),
        };
    };
    let kind = held.reference.kind;
    // its own body first, then any other (merged into it by a combine)
    if let Some(shape) = bodies.get(held.body) {
        match judged(
            held.body,
            shape,
            kind,
            cad_topo::resolve(&held.reference, shape),
        ) {
            Found::Lost => {}
            found => return found,
        }
    }
    for (b, shape) in bodies.0.iter().filter(|(b, _)| *b != held.body) {
        if let Some((k, v)) = cad_topo::resolve_id(id, shape)
            && let found @ (Found::One(..) | Found::Several(_)) = judged(*b, shape, k, v)
        {
            return found;
        }
    }
    Found::Lost
}

fn geometry(g: hlr::Geometry) -> pd::ElementGeometry {
    match g {
        hlr::Geometry::Point { at } => pd::ElementGeometry::Point { at },
        hlr::Geometry::Line { start, end } => pd::ElementGeometry::Line { start, end },
        hlr::Geometry::Circle {
            center,
            axis,
            radius,
            ends,
        } => pd::ElementGeometry::Circle {
            center,
            axis,
            radius,
            start: ends.map(|e| e.0),
            end: ends.map(|e| e.1),
        },
        hlr::Geometry::Curve { points } => pd::ElementGeometry::Curve { points },
        hlr::Geometry::Plane { origin, normal } => pd::ElementGeometry::Plane { origin, normal },
        hlr::Geometry::Cylinder {
            origin,
            axis,
            radius,
        } => pd::ElementGeometry::Cylinder {
            origin,
            axis,
            radius,
        },
        hlr::Geometry::Surface { center } => pd::ElementGeometry::Surface { center },
    }
}

/// The elements of one body whose geometry a resolve asks for.
type Asked<'a> = (cad_model::ObjectId, &'a NamedShape, Vec<(Kind, u32)>);

/// `drawing.reference.resolve`: each reference's element at the bar now
/// (or in the part a drawing's document holds), with its geometry; `lost`
/// or `ambiguous` (with its candidates) where there is not one.
pub fn reference_resolve(e: &mut Engine, p: pd::ReferencesParams) -> Answer {
    // references on a flat pattern view land on the flats, worked out first where
    // they are not yet for this state of the part
    let on_flats = p.refs.iter().any(|r| r.starts_with(FLAT));
    if on_flats && p.part.is_none() && e.doc(p.doc)?.assembly.is_none() {
        crate::sheets::flats_ready(e, p.doc)?;
    }
    let d = e.doc(p.doc)?;
    let lost = |reference: &str| pd::Resolved {
        reference: reference.to_owned(),
        state: pd::RefState::Lost,
        element: None,
        geometry: None,
        candidates: vec![],
        body: None,
        hole: None,
    };
    if d.assembly.is_some() && p.part.is_none() {
        return plain(pd::ResolveResult {
            results: p.refs.iter().map(|r| lost(r)).collect(),
        });
    }
    let bodies = Named::of(d, &ObjectName(PART.into()), p.part.as_ref())?;
    let name = |b: cad_model::ObjectId, kind: Kind, local: u32| {
        bodies
            .index_in_all(b, kind, local)
            .map(|i| element_name(kind, i))
    };
    // its holes, worked out once something is found
    let own = std::cell::OnceCell::new();
    let holes = || -> &[pd::PublishedHole] {
        match &p.part {
            Some(part) => held_as(&d.drawing_parts, part)
                .and_then(|h| h.holes.as_deref())
                .unwrap_or_default(),
            None => {
                own.get_or_init(|| crate::hole_callouts::holes_as(&d.model.doc, &d.results.built))
            }
        }
    };
    // what each finds, and the geometry of each one found, asked of each
    // body once
    let mut answers: Vec<(pd::Resolved, Option<(usize, usize)>)> = vec![];
    let mut asks: Vec<Asked> = vec![];
    let flats = if on_flats {
        flats_of(e, d, p.part.as_ref())
    } else {
        vec![]
    };
    for r in &p.refs {
        if let Some(rest) = r.strip_prefix(FLAT) {
            let held = |id: ElementId| e.drawings.held.get(&(p.doc, id));
            let on = |b: cad_model::ObjectId, shape: &NamedShape, kind, local| {
                crate::hole_callouts::on(holes(), b.0, shape, kind, local)
            };
            answers.push((flat_resolved(r, rest, &bodies, &flats, held, on), None));
            continue;
        }
        let Some(id) = r.strip_prefix("id:").and_then(ElementId::from_hex) else {
            answers.push((lost(r), None));
            continue;
        };
        let found = if p.pieces {
            find_pieces(&bodies, id)
        } else {
            find(&bodies, id, e.drawings.held.get(&(p.doc, id)))
        };
        match found {
            Found::One(b, shape, kind, local) => {
                let Some(element) = name(b, kind, local) else {
                    answers.push((lost(r), None));
                    continue;
                };
                let at = match asks.iter().position(|(id, _, _)| *id == b) {
                    Some(k) => k,
                    None => {
                        asks.push((b, shape, vec![]));
                        asks.len() - 1
                    }
                };
                asks[at].2.push((kind, local));
                let slot = asks[at].2.len() - 1;
                answers.push((
                    pd::Resolved {
                        reference: r.clone(),
                        state: pd::RefState::Ok,
                        element: Some(element),
                        geometry: None,
                        candidates: vec![],
                        body: Some(match &p.part {
                            Some(part) => held_as(&d.drawing_parts, part)
                                .and_then(|h| h.bodies.iter().find(|x| x.id == b.0))
                                .map_or_else(ObjectName::default, |x| x.name.clone()),
                            None => crate::part::body_id_name(&d.model.doc, b),
                        }),
                        hole: crate::hole_callouts::on(holes(), b.0, shape, kind, local),
                    },
                    Some((at, slot)),
                ));
            }
            Found::Several(all) => answers.push((
                pd::Resolved {
                    reference: r.clone(),
                    state: pd::RefState::Ambiguous,
                    element: None,
                    geometry: None,
                    candidates: all
                        .into_iter()
                        .filter_map(|(b, k, i)| name(b, k, i))
                        .collect(),
                    body: None,
                    hole: None,
                },
                None,
            )),
            Found::Lost => answers.push((lost(r), None)),
        }
    }
    let geometries = asks
        .iter()
        .map(|(_, shape, elements)| {
            hlr::geometry(&shape.shape, elements)
                .map_err(|e| fail(ErrorCode::KernelError, e.text()))
        })
        .collect::<Result<Vec<_>, RpcError>>()?;
    let results = answers
        .into_iter()
        .map(|(mut r, at)| {
            if let Some((b, k)) = at {
                r.geometry = geometries[b][k].clone().map(geometry);
            }
            r
        })
        .collect();
    plain(pd::ResolveResult { results })
}
