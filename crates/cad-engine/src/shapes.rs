//! `shape.tessellate`, `shape.measure`, `part.element_ids`: the part's
//! bodies meshed (each body a piece, kept by a key that names one mesh for
//! the engine's life), what picked elements are, and their lasting ids
//! (weighed and measured between: `measuring`).

use crate::doc::{Doc, PART};
use crate::part::{PartBodies, Upto};
use crate::shared_mesh::SharedMesh;
use crate::{Answer, Engine, plain, refuse};
use cad_core::ids::{DocId, ElementKind, ElementName, ObjectName};
use cad_features::{Built, Feature, Fineness, maker_of, mesh_bodies};
use cad_model::ObjectId;
use cad_protocol::RpcError;
use cad_protocol::envelope::{AttachmentMeta, DType};
use cad_protocol::methods::feature as pf;
use cad_protocol::methods::part as pp;
use cad_protocol::methods::shape as psh;
use cad_topo::{Kind, NamedShape};
use cad_words::engine::shapes as words;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;

/// The meshes made, by key, the newest kept (a part's every body several
/// times over). A key names the build its shape came from (its result's
/// fingerprint, and the document's Rebuilds: [`crate::doc::Doc::built_as`]),
/// so a feature built again, at every step of a preview's drag or by a
/// Rebuild, is meshed again.
///
/// What an undo may ask for again stays. What nothing can is let go of, or it
/// would push the rest out and, a mesh being as big as its body, fill the
/// engine: a preview's, once its edit is at another value
/// ([`MeshStore::pass`]), what a Rebuild replaced ([`MeshStore::rebuilt`]),
/// and a closed document's, in the engine that outlives it
/// ([`MeshStore::forget`]).
#[derive(Default)]
pub struct MeshStore {
    meshes: HashMap<String, KeptMesh>,
    clock: u64,
    /// What each cut took away as last built, worked out when a preview
    /// first asks (`removed_of`).
    removed: HashMap<(DocId, ObjectId), Removed>,
    /// Each sheet body's flat as last worked out (`sheets::flats_ready`).
    pub(crate) flats: HashMap<(DocId, ObjectId), crate::sheets::KeptFlat>,
    /// How many meshes it has made: what a test reads to know a body was
    /// not meshed again.
    made: u64,
    /// The assemblies and finenesses whose components were meshed together
    /// on the first request ([`alike`]), so it is done once each.
    together: std::collections::HashSet<(DocId, String)>,
}

/// What a mesh is kept by: a name for one mesh for the engine's life, the
/// document it is made for, and what there it is named by.
#[derive(Clone)]
pub(crate) struct MeshKey {
    pub(crate) name: String,
    doc: DocId,
    by: NamedBy,
}

/// What names a mesh, which says when nothing can ask for it again. Said where
/// the key is made and never read out of its text: a Base body's key reads as
/// a build's does, and a Rebuild changes only the latter.
#[derive(Clone, Copy)]
enum NamedBy {
    /// The shape of a body the document's features left (`NamedShape::mark`):
    /// the feature that changed it last, the body, and which shape.
    Shape(ObjectId, ObjectId, u128),
    /// A build of the document's: the feature, and how it was built
    /// ([`Doc::built_as`]).
    Build(ObjectId, u128),
    /// A build of one of its configurations, its Rebuilds counted in.
    Configuration,
    /// What the document's Rebuilds do not change: the read of a file, a body
    /// the Base keeps, a component's body (its Rebuilds are its part's).
    Lasting,
}

impl MeshKey {
    /// This shape's, laid flat.
    pub(crate) fn flat(mut self, flat: u64) -> Self {
        self.name = format!("{}-flat-{flat:x}", self.name);
        self
    }
}

struct KeptMesh {
    mesh: Arc<SharedMesh>,
    used: u64,
    doc: DocId,
    by: NamedBy,
    /// Made while an edit that had changed the document was open: of a state
    /// no undo goes back to unless the edit ends at it.
    passing: bool,
}

impl KeptMesh {
    /// Whether `d` still holds the build it is of.
    fn current(&self, d: &Doc) -> bool {
        match self.by {
            NamedBy::Shape(of, body, mark) => d
                .results
                .ok(of)
                .and_then(|r| r.bodies()?.get(body))
                .is_some_and(|b| b.shape.mark() == mark),
            NamedBy::Build(of, as_built) => d.built_as(of) == as_built,
            NamedBy::Configuration | NamedBy::Lasting => true,
        }
    }
}

/// A cut's removed material as built with the fingerprint given; none:
/// it took nothing away.
type Removed = (u128, Option<Arc<NamedShape>>);

/// How many meshes are kept: more than the bodies of the biggest assembly
/// seen, or its first request pushes out what the next ones ask for
/// (4096 were fewer than one real assembly's bodies).
const KEPT: usize = 1 << 15;
/// And how many bytes of them.
const KEPT_BYTES: usize = 1 << 30;

impl MeshStore {
    fn get(&mut self, key: &str) -> Option<Arc<SharedMesh>> {
        self.clock += 1;
        let clock = self.clock;
        self.meshes.get_mut(key).map(|m| {
            m.used = clock;
            m.mesh.clone()
        })
    }

    pub(crate) fn made(&self) -> u64 {
        self.made
    }

    pub(crate) fn kept(&self) -> usize {
        self.meshes.len()
    }

    /// Lets go of what `d`'s open edit showed at values it has since passed: a
    /// drag makes a mesh a step, and one is asked for again only at exactly
    /// the same value. Between requests, never in one, which counts on what
    /// it made.
    fn pass(&mut self, d: &Doc) {
        self.meshes
            .retain(|_, m| !m.passing || m.doc != d.id || m.current(d));
    }

    /// `d`'s edit ended: what it ended at stays, as OK shows its last step.
    pub(crate) fn settle(&mut self, d: &Doc) {
        self.pass(d);
        for m in self.meshes.values_mut().filter(|m| m.doc == d.id) {
            m.passing = false;
        }
    }

    /// `doc` was built again whole (Rebuild): what its builds before named has
    /// other names now.
    pub(crate) fn rebuilt(&mut self, doc: DocId) {
        self.meshes
            .retain(|_, m| m.doc != doc || matches!(m.by, NamedBy::Lasting));
        self.removed.retain(|(d, _), _| *d != doc);
    }

    /// `doc` closed.
    pub(crate) fn forget(&mut self, doc: DocId) {
        self.together.retain(|(d, _)| *d != doc);
        self.meshes.retain(|_, m| m.doc != doc);
        self.removed.retain(|(d, _), _| *d != doc);
        self.flats.retain(|(d, _), _| *d != doc);
    }

    fn put(&mut self, key: &MeshKey, mesh: Arc<SharedMesh>, passing: bool) {
        self.clock += 1;
        self.made += 1;
        self.meshes.insert(
            key.name.clone(),
            KeptMesh {
                mesh,
                used: self.clock,
                doc: key.doc,
                by: key.by,
                passing,
            },
        );
    }

    /// Lets go of the meshes used longest ago where there are more than are
    /// kept, an eighth over so that not every request does; never one used
    /// after `since`, where the request that asks started.
    fn trim(&mut self, since: u64, most: usize, most_bytes: usize) {
        let mut bytes: usize = self.meshes.values().map(|m| m.mesh.bytes()).sum();
        let mut count = self.meshes.len();
        if count <= most && bytes <= most_bytes {
            return;
        }
        let mut old: Vec<(u64, usize)> = self
            .meshes
            .values()
            .filter(|m| m.used <= since)
            .map(|m| (m.used, m.mesh.bytes()))
            .collect();
        old.sort_unstable();
        let mut last = 0;
        for (used, size) in old {
            if count <= most - most / 8 && bytes <= most_bytes - most_bytes / 8 {
                break;
            }
            last = used;
            count -= 1;
            bytes -= size;
        }
        self.meshes.retain(|_, m| m.used > last);
    }
}

/// One shape to mesh: its key, the body it is (none for a shape no body
/// holds), the feature that last changed it. Borrowed from the results,
/// or made for the asking (an Import's unticked bodies).
struct Piece<'a> {
    key: MeshKey,
    body: Option<ObjectName>,
    shape: std::borrow::Cow<'a, NamedShape>,
    /// A sheet laid flat: the folded body, and which of its faces each face of
    /// the flat was laid from.
    folded: Option<(&'a NamedShape, &'a [Option<u32>])>,
    /// A sub-assembly's body sent once for all its uses:
    /// where this use of it is. `key` is then the mesh of the body in its own
    /// part, and `shape` still this use of it.
    at: Option<cad_occt::Matrix>,
    /// Meshed at `TessellateParams::fast`.
    fast: bool,
    /// As a save of its part holds it: its mesh is kept for the next open
    /// (`mesh_cache`).
    saved: bool,
}

impl Piece<'_> {
    /// Its key as the client is sent it and lists it in `have`: its mesh's, and
    /// the body's name, which its faces say. That changes with no change to the
    /// body, as the last other body of its feature is changed by another
    /// (`part::body_name`), and the client's mesh would say the old one.
    fn sent_key(&self) -> String {
        // (`MeshPiece::body` says whose, for one placed)
        match self.body.as_ref().filter(|_| self.at.is_none()) {
            Some(b) => format!("{}-{b}", self.key.name),
            None => self.key.name.clone(),
        }
    }
}

/// A body's mesh's key in the store, as a tessellation of the part names
/// it: the engine's start, the body, which shape it is, the deflection. By the
/// shape and not by its feature's build: an edit builds every feature after it
/// again, and most come to the very shapes they had, which are then neither
/// meshed nor sent again.
/// An Import's body no feature after it changed is keyed by the read it
/// comes from instead (`import::read_mesh_key`): ticking bodies meshes
/// nothing anew.
pub(crate) fn body_key(
    e: &Engine,
    d: &Doc,
    b: &cad_features::Body,
    fineness: impl Into<Fineness>,
) -> MeshKey {
    let bits = fineness.into().key();
    if let Some(read) = crate::import::read_mesh_key(d, b.id, b.changed_by) {
        return MeshKey {
            name: format!("{:x}-i{}-{read:x}-{bits}", e.nonce, maker_of(b.id).0),
            doc: d.id,
            by: NamedBy::Lasting,
        };
    }
    // a body the Base keeps by its blob: a fold meshes only what it changed
    let mark = b.shape.mark();
    let f = crate::base::built_key(&d.model.doc, b, mark);
    MeshKey {
        name: format!("{:x}-{}-{f:x}-{bits}", e.nonce, b.id.0),
        doc: d.id,
        by: match crate::base::kept_row(&d.model.doc, b) {
            Some(_) => NamedBy::Lasting,
            None => NamedBy::Shape(b.changed_by, b.id, mark),
        },
    }
}

/// An Import's unticked body's mesh's key (shown faint while it is
/// edited): the one it has ticked, the same shape.
pub(crate) fn ghost_key(
    e: &Engine,
    d: &Doc,
    body: ObjectId,
    fineness: impl Into<Fineness>,
) -> MeshKey {
    let bits = fineness.into().key();
    let maker = maker_of(body);
    if let Some(read) = crate::import::read_mesh_key(d, body, maker) {
        return MeshKey {
            name: format!("{:x}-i{}-{read:x}-{bits}", e.nonce, maker.0),
            doc: d.id,
            by: NamedBy::Lasting,
        };
    }
    let f = d.built_as(maker);
    MeshKey {
        name: format!("{:x}-g{}-{f:x}-{bits}", e.nonce, body.0),
        doc: d.id,
        by: NamedBy::Build(maker, f),
    }
}

/// What a component's body's mesh is kept by: its state, in its part's frame,
/// however many components use it. `d`: the assembly, or the part whose
/// configuration it is.
pub(crate) fn published_key(
    e: &Engine,
    d: &Doc,
    b: &crate::published::PublishedBody,
    fineness: impl Into<Fineness>,
) -> MeshKey {
    MeshKey {
        name: format!("{:x}-p{}-{}", e.nonce, b.version, fineness.into().key()),
        doc: d.id,
        by: match d.assembly {
            Some(_) => NamedBy::Lasting,
            None => NamedBy::Configuration,
        },
    }
}

/// What a sub-assembly's body is a use of, where the asker takes it once for
/// all its uses (`TessellateParams::fast`).
fn once<'a>(
    b: &'a crate::published::PublishedBody,
    p: &psh::TessellateParams,
) -> Option<&'a cad_protocol::methods::part::MeshOf> {
    b.mesh_of
        .as_ref()
        .filter(|_| p.fast.is_some() && p.have.is_some())
}

/// A component's body's mesh's key: its own, or for a sub-assembly's, that of
/// the part's body it is a use of, at the level it is drawn at there.
fn component_key(
    e: &Engine,
    d: &Doc,
    b: &crate::published::PublishedBody,
    p: &psh::TessellateParams,
) -> MeshKey {
    let Some(m) = once(b, p) else {
        return published_key(e, d, b, fineness_of(p.linear_deflection, p.fineness));
    };
    MeshKey {
        name: format!("{:x}-p{}-{}", e.nonce, m.version, level(p, m.fast).key()),
        doc: d.id,
        by: NamedBy::Lasting,
    }
}

/// The fineness of a request's meshes, or of what is drawn Fast in it.
fn level(p: &psh::TessellateParams, fast: bool) -> Fineness {
    match p.fast.filter(|_| fast) {
        Some(f) => fineness_of(f.linear_deflection, f.fineness),
        None => fineness_of(p.linear_deflection, p.fineness),
    }
}

/// A mesh to make: what it is kept by, the shape, whether at the request's
/// Fast, and whether it is as a save holds it (`Piece::saved`).
struct Wanted {
    key: MeshKey,
    shape: NamedShape,
    fast: bool,
    saved: bool,
}

/// A component's body as it is meshed: in its own part's frame.
fn unplaced(shape: &NamedShape, at: Option<cad_occt::Matrix>) -> Result<NamedShape, RpcError> {
    match at {
        Some(at) => cad_topo::moved(0, "", shape, crate::assembly::back(&at), false)
            .map_err(|e| refuse(e.text())),
        None => Ok(shape.clone()),
    }
}

/// How finely a request's meshes are made: its deflection, and past it what
/// Settings' Mesh quality says; none, as always.
pub(crate) fn fineness_of(linear: f64, asked: Option<psh::Fineness>) -> Fineness {
    match asked {
        None => linear.into(),
        Some(f) => Fineness {
            deflection: linear,
            angle: f
                .max_angle
                .filter(|a| a.is_finite() && *a > 0.0)
                .map(f64::to_radians),
            per_size: if f.per_size.is_finite() {
                f.per_size.max(0.0)
            } else {
                0.0
            },
        },
    }
}

/// The meshes of `shapes` (by their keys): those kept, the rest made at
/// once, on the pool, and kept.
pub(crate) fn meshes_for<'s>(
    e: &mut Engine,
    shapes: impl Iterator<Item = (MeshKey, &'s NamedShape)>,
    deflection: impl Into<Fineness>,
    cancel: &cad_occt::Cancel,
) -> Result<Vec<Arc<SharedMesh>>, RpcError> {
    let since = e.meshes.clock;
    let all: Vec<(MeshKey, &NamedShape)> = shapes.collect();
    let wanted: Vec<&(MeshKey, &NamedShape)> = all
        .iter()
        .filter(|(k, _)| !e.meshes.meshes.contains_key(&k.name))
        .collect();
    let made = mesh_bodies(
        &wanted.iter().map(|(_, s)| *s).collect::<Vec<_>>(),
        deflection,
        cancel,
    );
    for ((key, _), m) in wanted.iter().zip(made) {
        let m = m.map_err(|err| match err {
            cad_occt::OcctError::Cancelled => crate::fail(
                cad_protocol::envelope::ErrorCode::Stopped,
                cad_words::engine::lib::STOPPED,
            ),
            cad_occt::OcctError::Failed(raw) => RpcError {
                data: Some(json!({ "raw": raw })),
                ..RpcError::new(
                    cad_protocol::envelope::ErrorCode::KernelError,
                    words::THE_PART_COULD_NOT_BE_MESHED,
                )
            },
        })?;
        let passing = e.docs.get(&key.doc).is_some_and(Doc::passing);
        e.meshes.put(key, Arc::new(SharedMesh::of(m)), passing);
    }
    let meshes = all
        .iter()
        .map(|(k, _)| e.meshes.get(&k.name).expect("made above"))
        .collect();
    if !wanted.is_empty() {
        e.meshes.trim(since, KEPT, KEPT_BYTES);
    }
    Ok(meshes)
}

/// What `object` (and `part`) means as shapes: the bodies at the bar, a
/// feature's bodies after it or before it, what it added, a sketch's
/// wires. `true`: bodies, sent as pieces when asked.
fn pieces<'a>(
    e: &'a Engine,
    d: &'a Doc,
    p: &psh::TessellateParams,
) -> Result<(Vec<Piece<'a>>, bool), RpcError> {
    let fine = fineness_of(p.linear_deflection, p.fineness);
    let bits = fine.key();
    // a component: its part's bodies, each kept by its version
    if d.assembly.is_some() {
        let held = crate::assembly::result_of(d, &p.object)?;
        return Ok((
            held.map(|h| {
                h.bodies
                    .iter()
                    .map(|b| Piece {
                        saved: h.stamp.is_some(),
                        key: component_key(e, d, b, p),
                        at: once(b, p).map(|m| m.at),
                        fast: once(b, p).is_some_and(|m| m.fast),
                        // unique in it, a sub-assembly's parts having alike
                        // names: what a component's `hidden_bodies` says
                        body: Some(crate::assembly::mesh_body(b)),
                        shape: std::borrow::Cow::Borrowed(&b.shape),
                        folded: None,
                    })
                    .collect()
            })
            .unwrap_or_default(),
            true,
        ));
    }
    let fingerprint = |id: ObjectId| d.built_as(id);
    let saved = d.as_saved();
    let of_bodies = |bodies: PartBodies<'a>| -> Vec<Piece<'a>> {
        bodies
            .iter()
            .map(|b| Piece {
                saved,
                key: body_key(e, d, b, fine),
                body: Some(crate::part::body_name(&d.model.doc, bodies.iter(), b)),
                shape: std::borrow::Cow::Borrowed(&b.shape),
                folded: None,
                at: None,
                fast: false,
            })
            .collect()
    };
    if p.object.as_str() == PART {
        // laid flat where it can be, by `sheets::flats_ready` before this is
        // asked; a sheet that cannot, and anything else, as it is
        if p.part == psh::ShapePart::Flat {
            let bodies = d.bodies(Upto::Bar);
            return Ok((
                bodies
                    .iter()
                    .map(|b| {
                        let name = crate::part::body_name(&d.model.doc, bodies.iter(), b);
                        match crate::sheets::flat_of(e, d, b).map(|k| &*k.result) {
                            Some(Ok(flat)) => Piece {
                                saved: false,
                                key: body_key(e, d, b, fine).flat(crate::sheets::flat_mesh_key(
                                    d,
                                    b,
                                    crate::sheets::flat_of(e, d, b).map_or([0.0; 3], |k| k.shift),
                                )),
                                body: Some(name),
                                shape: std::borrow::Cow::Borrowed(&flat.shape),
                                folded: Some((&b.shape, &flat.faces)),
                                at: None,
                                fast: false,
                            },
                            _ => Piece {
                                saved: false,
                                key: body_key(e, d, b, fine),
                                body: Some(name),
                                shape: std::borrow::Cow::Borrowed(&b.shape),
                                folded: None,
                                at: None,
                                fast: false,
                            },
                        }
                    })
                    .collect(),
                true,
            ));
        }
        return Ok((of_bodies(d.bodies(Upto::Bar)), true));
    }
    if p.part == psh::ShapePart::Flat {
        return Err(refuse(words::ONLY_THE_PART_LIES_FLAT));
    }
    // a body by its name at the bar where no object is so named (a
    // feature's bodies when it made several, `<state>:<id>`: a Cut's
    // pieces): that body alone, as the kernel meshes a body's own object
    // (the showcase's recesses)
    if d.model.doc.by_name(p.object.as_str()).is_none() {
        let one: Vec<Piece<'a>> = of_bodies(d.bodies(Upto::Bar))
            .into_iter()
            .filter(|x| x.body.as_ref() == Some(&p.object))
            .collect();
        if one.len() == 1 {
            return Ok((one, true));
        }
    }
    let id = d.object_id(&p.object)?;
    let o = d.model.doc.get(id).expect("found above");
    // what a Delete Body takes out: each body it deletes that the part
    // before it has, as itself (a pick on its ghost keeps it), built or
    // not, as the kernel's `_removed` answers it
    if p.part == psh::ShapePart::Removed
        && let Feature::DeleteBody(x) = &o.data
    {
        let before = d.bodies(Upto::Before(id));
        let gone: Vec<Piece<'a>> = x
            .bodies
            .iter()
            .filter_map(|b| before.get(*b))
            .map(|b| Piece {
                saved: false,
                key: body_key(e, d, b, fine),
                body: Some(crate::part::body_name(&d.model.doc, before.iter(), b)),
                shape: std::borrow::Cow::Borrowed(&b.shape),
                folded: None,
                at: None,
                fast: false,
            })
            .collect();
        if gone.is_empty() {
            return Err(refuse(words::label_takes_no_body_away(&o.label)));
        }
        return Ok((gone, true));
    }
    let built = d.results.ok(id).map(|b| &**b);
    // a sketch's wires and a feature's own shapes are named by the build
    // they come from, as the bodies are
    let f = fingerprint(id);
    let of_build = |what: String| MeshKey {
        name: format!("{:x}-{what}-{f:x}-{bits}", e.nonce),
        doc: d.id,
        by: NamedBy::Build(id, f),
    };
    // what a Cut takes away: its deleted pieces, each named as the app is
    // told it, a click on one bringing it back
    if p.part == psh::ShapePart::Removed
        && let Some(gone) = crate::surfaceops::deleted_pieces(d, id)
    {
        if gone.is_empty() {
            return Err(refuse(words::label_deletes_no_piece(&o.label)));
        }
        return Ok((
            gone.into_iter()
                .map(|(name, piece, shape)| Piece {
                    saved: false,
                    key: of_build(format!("c{}-{}", id.0, piece.0)),
                    body: Some(name),
                    shape: std::borrow::Cow::Borrowed(shape),
                    folded: None,
                    at: None,
                    fast: false,
                })
                .collect(),
            true,
        ));
    }
    match (&o.data, built) {
        (Feature::Sketch(_), Some(Built::Sketch { wires: w, .. })) => Ok((
            w.iter()
                .map(|w| Piece {
                    saved: false,
                    key: of_build(format!("s{}", id.0)),
                    body: None,
                    shape: std::borrow::Cow::Borrowed(w),
                    folded: None,
                    at: None,
                    fast: false,
                })
                .collect(),
            false,
        )),
        (_, Some(Built::Solid { tool, .. })) => match p.part {
            // the part as the timeline leaves it after the feature, or
            // before it
            psh::ShapePart::Result => Ok((of_bodies(d.bodies(Upto::Through(id))), true)),
            psh::ShapePart::Before => Ok((of_bodies(d.bodies(Upto::Before(id))), true)),
            // what an Import reads and does not make: its unticked bodies,
            // each its own, a pick on one ticking it
            psh::ShapePart::Tool if crate::import::is_import(d, id) => Ok((
                crate::import::ghosts(d, id)
                    .into_iter()
                    .map(|(at, body, named)| Piece {
                        saved: false,
                        key: ghost_key(e, d, at, fine),
                        body: Some(body),
                        shape: std::borrow::Cow::Owned(named),
                        folded: None,
                        at: None,
                        fast: false,
                    })
                    .collect(),
                true,
            )),
            // what a Cut or a Combine took away or added is for copies of it,
            // and no shape of its own
            psh::ShapePart::Tool if matches!(o.data, Feature::Cut(_) | Feature::Combine(_)) => {
                Err(refuse(words::IT_ADDS_NO_SHAPE_IT_CHANGES))
            }
            psh::ShapePart::Tool => match tool {
                Some(t) => Ok((
                    vec![Piece {
                        saved: false,
                        key: of_build(format!("t{}", id.0)),
                        body: None,
                        shape: std::borrow::Cow::Borrowed(t),
                        folded: None,
                        at: None,
                        fast: false,
                    }],
                    false,
                )),
                None => Err(refuse(words::IT_ADDS_NO_SHAPE_IT_CHANGES)),
            },
            // worked out for this build by `removed_of` before this is asked
            psh::ShapePart::Removed => match e.meshes.removed.get(&(d.id, id)) {
                Some((at, Some(r))) if *at == f => Ok((
                    vec![Piece {
                        saved: false,
                        key: of_build(format!("r{}", id.0)),
                        body: None,
                        shape: std::borrow::Cow::Borrowed(&**r),
                        folded: None,
                        at: None,
                        fast: false,
                    }],
                    false,
                )),
                _ => Err(refuse(words::IT_TAKES_NOTHING_AWAY)),
            },
            psh::ShapePart::Flat => Err(refuse(words::ONLY_THE_PART_LIES_FLAT)),
        },
        // a reference plane, axis or point changes no body and has no
        // shape of its own: the part through it is the part before it
        (Feature::Datum(_), _) => match p.part {
            psh::ShapePart::Result | psh::ShapePart::Before => {
                Ok((of_bodies(d.bodies(Upto::Before(id))), true))
            }
            psh::ShapePart::Tool | psh::ShapePart::Removed | psh::ShapePart::Flat => {
                Err(refuse(words::A_REFERENCE_PLANE_AXIS_OR_POINT))
            }
        },
        // a feature that did not build is skipped: the part after it is
        // the part before it
        (data, None) if !data.is_sketch() => match p.part {
            psh::ShapePart::Result => Ok((of_bodies(d.bodies(Upto::Through(id))), true)),
            psh::ShapePart::Before => Ok((of_bodies(d.bodies(Upto::Before(id))), true)),
            psh::ShapePart::Tool => Err(refuse(words::IT_ADDS_NOTHING_IT_DID_NOT)),
            psh::ShapePart::Removed => Err(refuse(words::IT_TAKES_NOTHING_AWAY_IT_DID)),
            psh::ShapePart::Flat => Err(refuse(words::ONLY_THE_PART_LIES_FLAT)),
        },
        // a sketch not built (rolled back, or failed): nothing to show
        _ => Ok((vec![], true)),
    }
}

pub(crate) fn f32s(name: &str, v: &[f32], width: u64) -> (AttachmentMeta, Vec<u8>) {
    let bytes: Vec<u8> = bytemuck::cast_slice(v).to_vec();
    (
        AttachmentMeta {
            name: name.into(),
            dtype: DType::F32,
            shape: if width > 1 {
                vec![v.len() as u64 / width, width]
            } else {
                vec![v.len() as u64]
            },
            len: bytes.len() as u64,
        },
        bytes,
    )
}

pub(crate) fn u32s(name: &str, v: &[u32]) -> (AttachmentMeta, Vec<u8>) {
    let bytes: Vec<u8> = bytemuck::cast_slice(v).to_vec();
    (
        AttachmentMeta {
            name: name.into(),
            dtype: DType::U32,
            shape: vec![v.len() as u64],
            len: bytes.len() as u64,
        },
        bytes,
    )
}

/// A mesh's faces and edges as ranges, numbered from `Face1` with starts
/// from `corner` and `point`; `opens` what a double-click opens on each face
/// (empty for a shape no body of the part is).
#[allow(clippy::too_many_arguments)]
fn ranges(
    d: &Doc,
    m: &cad_features::BodyMesh,
    body: &Option<ObjectName>,
    opens: &[Option<psh::Opens>],
    corner: u32,
    point: u32,
    faces_before: usize,
    edges_before: usize,
) -> (Vec<psh::FaceRange>, Vec<psh::EdgeRange>) {
    let mut faces = vec![];
    let mut at = corner;
    for (i, &count) in m.face_corners.iter().enumerate() {
        let made_by = m
            .face_made_by
            .get(i)
            .map(|f| d.name_of(cad_model::ObjectId(*f)))
            // (a component's are its part's ids, not this document's)
            .filter(|n| !n.as_str().is_empty() && body.is_some() && d.assembly.is_none());
        faces.push(psh::FaceRange {
            element: ElementName::new(ElementKind::Face, (faces_before + i + 1) as u32),
            start: at,
            count,
            made_by,
            opens: opens.get(i).cloned().flatten(),
            body: body.clone(),
            kind: m.face_kinds.get(i).copied(),
        });
        at += count;
    }
    let mut edges = vec![];
    let mut at = point;
    for (i, &count) in m.edge_points.iter().enumerate() {
        let made_by = m
            .edge_made_by
            .get(i)
            .map(|f| d.name_of(cad_model::ObjectId(*f)))
            .filter(|n| !n.as_str().is_empty() && body.is_some() && d.assembly.is_none());
        edges.push(psh::EdgeRange {
            element: ElementName::new(ElementKind::Edge, (edges_before + i + 1) as u32),
            start: at,
            count,
            made_by,
            kind: m.edge_kinds.get(i).copied(),
        });
        at += count;
    }
    (faces, edges)
}

/// The box round `b` moved by `at`.
fn round_box(b: [[f64; 3]; 2], at: &cad_occt::Matrix) -> [[f64; 3]; 2] {
    let corners = (0..8).map(|i| {
        let p: [f64; 3] = std::array::from_fn(|k| b[(i >> k) & 1][k]);
        let q: [f64; 3] = std::array::from_fn(|r| {
            (0..3).map(|k| at[4 * r + k] * p[k]).sum::<f64>() + at[4 * r + 3]
        });
        Some([q, q])
    });
    union(corners)
}

fn union(boxes: impl Iterator<Item = Option<[[f64; 3]; 2]>>) -> [[f64; 3]; 2] {
    let mut out: Option<[[f64; 3]; 2]> = None;
    for b in boxes.flatten() {
        out = Some(match out {
            None => b,
            Some(o) => [
                [
                    o[0][0].min(b[0][0]),
                    o[0][1].min(b[0][1]),
                    o[0][2].min(b[0][2]),
                ],
                [
                    o[1][0].max(b[1][0]),
                    o[1][1].max(b[1][1]),
                    o[1][2].max(b[1][2]),
                ],
            ],
        });
    }
    out.unwrap_or([[0.0; 3]; 2])
}

/// A cut's removed material not worked out: a stop (the build's own word
/// for it, or the token stopped under it) is answered `stopped`, as every
/// other cancellable request answers it (the
/// app takes that as its own stop and shows nothing, where a refusal is
/// shown), anything else refused in its words.
fn unmade(err: cad_model::BuildError, cancel: &cad_occt::Cancel) -> RpcError {
    if err.cancelled || cancel.is_cancelled() {
        crate::fail(
            cad_protocol::envelope::ErrorCode::Stopped,
            cad_words::engine::lib::STOPPED,
        )
    } else {
        refuse(err.message)
    }
}

/// What the cut `p.object` takes away as built now, worked out once per
/// build of it (a preview asks at every drag step, and twice a request):
/// its tool where it meets the bodies before it.
fn removed_of(e: &mut Engine, p: &psh::TessellateParams) -> Result<(), RpcError> {
    let cancel = e.cancel.clone();
    let d = e.doc(p.doc)?;
    let id = d.object_id(&p.object)?;
    let f = d.built_as(id);
    if e.meshes
        .removed
        .get(&(p.doc, id))
        .is_some_and(|(at, _)| *at == f)
    {
        return Ok(());
    }
    let cuts = crate::features::chosen(d, id) == Some(pf::Operation::Cut);
    let hole = matches!(
        d.model.doc.get(id).map(|o| &o.data),
        Some(cad_features::Feature::Hole(_))
    );
    let deletes = match d.model.doc.get(id).map(|o| &o.data) {
        Some(cad_features::Feature::DeleteBody(x)) => Some(x.bodies.clone()),
        _ => None,
    };
    let made = match d.results.ok(id).map(|b| &**b) {
        // a Delete Body's bodies as the part before it has them
        Some(Built::Solid { .. }) if deletes.is_some() => {
            let before = d.bodies(Upto::Before(id));
            let gone: Vec<&cad_topo::NamedShape> = deletes
                .iter()
                .flatten()
                .filter_map(|b| before.get(*b).map(|x| &x.shape))
                .collect();
            if gone.is_empty() {
                None
            } else {
                let shapes: Vec<&cad_occt::Shape> = gone.iter().map(|x| &x.shape).collect();
                let made = cad_occt::compound_of(&shapes, &[]).map_err(|e| refuse(e.text()))?;
                Some(cad_topo::name(id.0, "deleted", &gone, made).map_err(|e| refuse(e.text()))?)
            }
        }
        // a hole's bores where they meet the body it drills, as it was
        // (the kernel's: its AddSubShape common its BaseFeature)
        Some(Built::Solid {
            tool: Some(t),
            bodies,
            ..
        }) if hole => {
            let before = d.bodies(Upto::Before(id));
            let drilled = bodies
                .iter()
                .filter(|b| b.changed_by == id)
                .filter_map(|b| before.get(b.id));
            cad_features::removed(id.0, t, drilled, &cancel).map_err(|err| unmade(err, &cancel))?
        }
        Some(Built::Solid { tool: Some(t), .. }) if cuts => {
            let before = d.bodies(Upto::Before(id));
            // of those it is limited to, where it is
            let only = d.model.doc.get(id).map_or(&[][..], |o| o.data.only());
            let cut = before
                .iter()
                .filter(|b| only.is_empty() || only.contains(&b.id));
            cad_features::removed(id.0, t, cut, &cancel).map_err(|err| unmade(err, &cancel))?
        }
        _ => None,
    };
    e.meshes
        .removed
        .insert((p.doc, id), (f, made.map(Arc::new)));
    Ok(())
}

/// An assembly's first meshes at a fineness: the app asks
/// for each part's in turn and draws them once all have come, and a part
/// meshed alone left most cores waiting behind its slowest faces. The first
/// request that meshes anything also meshes every other component drawn at
/// the same level ([`crate::assembly::drawn_alike`]), its bodies in the same
/// spread, and those asked after it find theirs made; each mesh is the one
/// it would be alone. Once per assembly and fineness, so a part changed
/// later, or a component inserted, is meshed by itself.
fn alike(e: &mut Engine, p: &psh::TessellateParams, wanted: &[Wanted]) -> Vec<Wanted> {
    if p.part != psh::ShapePart::Result {
        return vec![];
    }
    let fine = fineness_of(p.linear_deflection, p.fineness);
    let Some(d) = e.docs.get(&p.doc).filter(|d| d.assembly.is_some()) else {
        return vec![];
    };
    if !e.meshes.together.insert((p.doc, fine.key())) {
        return vec![];
    }
    let mut seen: std::collections::HashSet<String> =
        wanted.iter().map(|w| w.key.name.clone()).collect();
    let mut out = vec![];
    for held in crate::assembly::drawn_alike(d, &p.object) {
        let saved = held.stamp.is_some();
        for b in &held.bodies {
            let key = component_key(e, d, b, p);
            if e.meshes.meshes.contains_key(&key.name) || !seen.insert(key.name.clone()) {
                continue;
            }
            let from = once(b, p);
            if let Ok(shape) = unplaced(&b.shape, from.map(|m| m.at)) {
                out.push(Wanted {
                    key,
                    shape,
                    fast: from.is_some_and(|m| m.fast),
                    saved,
                });
            }
        }
    }
    out
}

pub fn tessellate(e: &mut Engine, p: psh::TessellateParams) -> Answer {
    if p.linear_deflection <= 0.0 || !p.linear_deflection.is_finite() {
        return Err(refuse(words::A_MESH_NEEDS_A_DEFLECTION_OVER));
    }
    let cancel = e.cancel.clone();
    let since = e.meshes.clock;
    if p.part == psh::ShapePart::Removed {
        removed_of(e, &p)?;
    }
    if p.part == psh::ShapePart::Flat {
        crate::sheets::flats_ready(e, p.doc)?;
    }
    // an edit's preview asks at every step: what the step before showed goes
    if let Some(d) = e.docs.get(&p.doc).filter(|d| d.passing()) {
        e.meshes.pass(d);
    }
    // the meshes this request needs and has not made yet
    let (keys, wanted): (Vec<String>, Vec<Wanted>) = {
        let d = e.doc(p.doc)?;
        let (pieces, _) = pieces(e, d, &p)?;
        let keys: Vec<String> = pieces.iter().map(|x| x.key.name.clone()).collect();
        // (a sub-assembly uses the same body many times)
        let mut asked = std::collections::HashSet::new();
        let wanted = pieces
            .iter()
            .filter(|x| {
                !e.meshes.meshes.contains_key(&x.key.name) && asked.insert(x.key.name.as_str())
            })
            .map(|x| {
                Ok(Wanted {
                    key: x.key.clone(),
                    shape: unplaced(&x.shape, x.at)?,
                    fast: x.fast,
                    saved: x.saved,
                })
            })
            .collect::<Result<_, RpcError>>()?;
        (keys, wanted)
    };
    // those it has are the newest, so the meshes made below never push
    // them out
    for k in &keys {
        e.meshes.get(k);
    }
    let mut wanted = wanted;
    // its own, then other components' (none failing this request: one
    // that cannot be meshed is left to its own request to say so)
    let own = wanted.len();
    if own > 0 {
        // never more than the store keeps beside this request's own
        let room = KEPT.saturating_sub(keys.len());
        let mut others = alike(e, &p, &wanted);
        others.truncate(room);
        wanted.extend(others);
    }
    // the other components' first, then its own, so that its own are the
    // newest and none of the others pushes one out before it is read below
    let mut made: Vec<Option<_>> = wanted.iter().map(|_| None).collect();
    for fast in [false, true] {
        let (at, shapes): (Vec<usize>, Vec<(&NamedShape, bool)>) = wanted
            .iter()
            .enumerate()
            .filter(|(_, w)| w.fast == fast)
            .map(|(i, w)| (i, (&w.shape, w.saved)))
            .unzip();
        let folder = crate::mesh_cache::Folder::of(e);
        let meshes = crate::mesh_cache::meshes(folder.as_ref(), &shapes, level(&p, fast), &cancel);
        for (i, m) in at.into_iter().zip(meshes) {
            made[i] = Some(m);
        }
    }
    for i in (own..wanted.len()).chain(0..own) {
        let key = &wanted[i].key;
        let Some(m) = made[i].take() else { continue };
        if i >= own && m.is_err() {
            continue;
        }
        let m = m.map_err(|err| match err {
            cad_occt::OcctError::Cancelled => crate::fail(
                cad_protocol::envelope::ErrorCode::Stopped,
                cad_words::engine::lib::STOPPED,
            ),
            cad_occt::OcctError::Failed(raw) => RpcError {
                data: Some(json!({ "raw": raw })),
                ..RpcError::new(
                    cad_protocol::envelope::ErrorCode::KernelError,
                    words::THE_PART_COULD_NOT_BE_MESHED,
                )
            },
        })?;
        let passing = e.docs.get(&p.doc).is_some_and(Doc::passing);
        e.meshes.put(key, Arc::new(m), passing);
    }
    let meshes: Vec<Arc<SharedMesh>> = keys
        .iter()
        .map(|k| e.meshes.get(k).expect("made above"))
        .collect();
    if !wanted.is_empty() {
        e.meshes.trim(since, KEPT, KEPT_BYTES);
    }
    let d = e.doc(p.doc)?;
    let (pieces, as_bodies) = pieces(e, d, &p)?;
    let bodies: Vec<psh::BodyElements> = if as_bodies {
        pieces
            .iter()
            .map(|x| psh::BodyElements {
                body: x.body.clone(),
                faces: x.shape.faces.len() as u32,
                edges: x.shape.edges.len() as u32,
                vertices: x.shape.vertices.len() as u32,
            })
            .collect()
    } else {
        vec![]
    };
    let bbox = union(pieces.iter().zip(&meshes).map(|(x, m)| match &x.at {
        // the box round its box where it is (the client, placing the points,
        // has it exactly)
        Some(at) => m.mesh.bbox.map(|b| round_box(b, at)),
        None => m.mesh.bbox,
    }));

    if let (Some(have), true) = (&p.have, as_bodies && !pieces.is_empty()) {
        // pieces: a body each, only those the client lacks with their data
        let mut out_pieces = vec![];
        let (mut positions, mut normals, mut edge_positions, mut vertex_positions) =
            (vec![], vec![], vec![], vec![]);
        let mut indices: Vec<u32> = vec![];
        let mut opening = crate::opens::Opening::new(d);
        // a mesh several uses share comes with the first of them
        let mut sent = std::collections::HashSet::new();
        for (x, shared) in pieces.iter().zip(&meshes) {
            let m = &shared.mesh;
            let counts = [
                m.face_corners.len() as u32,
                m.edge_points.len() as u32,
                (m.vertex_positions.len() / 3) as u32,
            ];
            let key = x.sent_key();
            let body = x.at.and(x.body.clone());
            if have.contains(&key) || !sent.insert(key.clone()) {
                out_pieces.push(psh::MeshPiece {
                    key,
                    counts,
                    points: 0,
                    faces: None,
                    edges: None,
                    bbox: None,
                    at: x.at,
                    body,
                });
                continue;
            }
            let named = x.body.clone().filter(|_| x.at.is_none());
            let (faces, edges) = ranges(d, m, &named, &opens_of(&mut opening, d, x), 0, 0, 0, 0);
            positions.extend_from_slice(&m.positions);
            normals.extend_from_slice(&m.normals);
            indices.extend_from_slice(&shared.indices);
            edge_positions.extend_from_slice(&m.edge_positions);
            vertex_positions.extend_from_slice(&m.vertex_positions);
            out_pieces.push(psh::MeshPiece {
                key,
                counts,
                points: shared.points() as u32,
                faces: Some(faces),
                edges: Some(edges),
                bbox: m.bbox,
                at: x.at,
                body,
            });
        }
        let attachments = vec![
            f32s("positions", &positions, 3),
            f32s("normals", &normals, 3),
            u32s("indices", &indices),
            f32s("edge_positions", &edge_positions, 3),
            f32s("vertex_positions", &vertex_positions, 3),
        ];
        let result = psh::TessellateResult {
            faces: vec![],
            edges: vec![],
            vertex_count: 0,
            bbox,
            shape_hash: None,
            bodies,
            attachments: attachments.iter().map(|(m, _)| m.clone()).collect(),
            pieces: out_pieces,
        };
        return Ok((json!(result), attachments));
    }

    // whole
    let mut opening = crate::opens::Opening::new(d);
    let whole: Vec<WholeMesh<'_>> = pieces
        .iter()
        .zip(&meshes)
        .map(|(x, m)| WholeMesh {
            body: x.body.clone(),
            mesh: m,
            opens: opens_of(&mut opening, d, x),
        })
        .collect();
    let (mut result, attachments) = whole_answer(d, &whole);
    result.bodies = bodies;
    Ok((json!(result), attachments))
}

/// What a double-click opens on each face of a body of this part. Nothing is
/// said of an assembly's components, whose features are their parts', nor of
/// what no body is.
fn opens_of<'a>(
    opening: &mut crate::opens::Opening<'a>,
    d: &Doc,
    x: &'a Piece<'_>,
) -> Vec<Option<psh::Opens>> {
    if x.body.is_none() || d.assembly.is_some() {
        return vec![];
    }
    let Some((folded, from)) = x.folded else {
        return opening.of(&x.shape);
    };
    // what the folded face it was laid from opens
    let opens = opening.of(folded);
    from.iter()
        .map(|f| {
            opens
                .get(f.and_then(|f| f.checked_sub(1))? as usize)?
                .clone()
        })
        .collect()
}

/// One mesh of [`whole_answer`]'s.
pub(crate) struct WholeMesh<'m> {
    /// The body it is, after which its faces are named.
    pub body: Option<ObjectName>,
    pub mesh: &'m SharedMesh,
    /// What a double-click opens on each face, where that is not its maker.
    pub opens: Vec<Option<psh::Opens>>,
}

impl WholeMesh<'_> {
    /// Its body with how many faces, edges and vertices are its, for the
    /// answer's `bodies`: what leaves a body out leaves its edges out by it.
    pub(crate) fn elements(&self) -> psh::BodyElements {
        let m = &self.mesh.mesh;
        psh::BodyElements {
            body: self.body.clone(),
            faces: m.face_corners.len() as u32,
            edges: m.edge_points.len() as u32,
            vertices: (m.vertex_positions.len() / 3) as u32,
        }
    }
}

/// Meshes laid out as one `shape.tessellate` answers them, whole, each
/// mesh's faces named after its body.
pub(crate) fn whole_answer(
    d: &Doc,
    meshes: &[WholeMesh<'_>],
) -> (psh::TessellateResult, Vec<(AttachmentMeta, Vec<u8>)>) {
    let (mut positions, mut normals, mut edge_positions, mut vertex_positions) =
        (vec![], vec![], vec![], vec![]);
    let (mut faces, mut edges) = (vec![], vec![]);
    let mut indices: Vec<u32> = vec![];
    for WholeMesh {
        body,
        mesh: shared,
        opens,
    } in meshes
    {
        let m = &shared.mesh;
        let (f, ed) = ranges(
            d,
            m,
            body,
            opens,
            indices.len() as u32,
            (edge_positions.len() / 3) as u32,
            faces.len(),
            edges.len(),
        );
        faces.extend(f);
        edges.extend(ed);
        let first = (positions.len() / 3) as u32;
        indices.extend(shared.indices.iter().map(|i| i + first));
        positions.extend_from_slice(&m.positions);
        normals.extend_from_slice(&m.normals);
        edge_positions.extend_from_slice(&m.edge_positions);
        vertex_positions.extend_from_slice(&m.vertex_positions);
    }
    let attachments = vec![
        f32s("positions", &positions, 3),
        f32s("normals", &normals, 3),
        u32s("indices", &indices),
        f32s("edge_positions", &edge_positions, 3),
        f32s("vertex_positions", &vertex_positions, 3),
    ];
    let bbox = union(meshes.iter().map(|w| w.mesh.mesh.bbox));
    let result = psh::TessellateResult {
        faces,
        edges,
        vertex_count: (vertex_positions.len() / 3) as u32,
        bbox,
        shape_hash: None,
        bodies: vec![],
        attachments: attachments.iter().map(|(m, _)| m.clone()).collect(),
        pieces: vec![],
    };
    (result, attachments)
}

/// `shape.edge_run`: the run of edges one of the part (or of a feature's
/// result) stands for, named as it names them; what is no edge of it, itself.
pub fn edge_run(e: &mut Engine, p: psh::EdgeRunParams) -> Answer {
    let d = e.doc(p.doc)?;
    let alone = |element: &ElementName| {
        plain(psh::EdgeRunResult {
            edges: vec![element.clone()],
        })
    };
    let index = match p.element.parse() {
        Some((ElementKind::Edge, index)) => index,
        _ => return alone(&p.element),
    };
    let bodies = if p.object.as_str() == PART {
        d.bodies(Upto::Bar)
    } else {
        let Ok(id) = d.object_id(&p.object) else {
            return alone(&p.element);
        };
        d.bodies(Upto::Through(id))
    };
    let Some((body, local)) = bodies.locate(Kind::Edge, index) else {
        return alone(&p.element);
    };
    let mode = match p.mode {
        psh::RunMode::Usual => cad_features::EdgeRunMode::Usual,
        psh::RunMode::Tangent => cad_features::EdgeRunMode::Tangent,
        psh::RunMode::Open => cad_features::EdgeRunMode::Open,
    };
    let edges = cad_features::edge_run_as(&body.shape, local, mode)
        .into_iter()
        .filter_map(|l| bodies.index_in_all(body.id, Kind::Edge, l))
        .map(|n| ElementName::new(ElementKind::Edge, n))
        .collect();
    plain(psh::EdgeRunResult { edges })
}

/// `shape.related`: what a selection gesture takes of the
/// part (or of a feature's result), named as it names them; in an assembly,
/// of a component, its elements its part's result's as `shape.measure` reads
/// them. A run, a rim, a loop, smooth faces or those
/// alike start from the first element, on its body alone; a change of kind
/// takes every element's. An element of a kind the relation does not start
/// from, or not found, is answered with itself; a rim of an edge that is not
/// open with nothing.
pub fn related(e: &mut Engine, p: psh::RelatedParams) -> Answer {
    use cad_features::related as rel;
    let d = e.doc(p.doc)?;
    let first_alone = |p: psh::RelatedParams| {
        plain(psh::RelatedResult {
            elements: p.elements.into_iter().take(1).collect(),
        })
    };
    // each body's shape, in the order its elements are numbered across them
    let held;
    let bodies;
    let shapes: Vec<&NamedShape> = if d.assembly.is_some() {
        held = match crate::assembly::result_of(d, &p.object) {
            Ok(Some(h)) => h.clone(),
            _ => return first_alone(p),
        };
        held.bodies.iter().map(|b| &b.shape).collect()
    } else {
        bodies = if p.object.as_str() == PART {
            d.bodies(Upto::Bar)
        } else {
            let Ok(id) = d.object_id(&p.object) else {
                return first_alone(p);
            };
            d.bodies(Upto::Through(id))
        };
        bodies.iter().map(|b| &b.shape).collect()
    };
    let kind_of = |k: ElementKind| match k {
        ElementKind::Face => Kind::Face,
        ElementKind::Edge => Kind::Edge,
        ElementKind::Vertex => Kind::Vertex,
    };
    let element_kind = |k: Kind| match k {
        Kind::Face => ElementKind::Face,
        Kind::Edge => ElementKind::Edge,
        Kind::Vertex => ElementKind::Vertex,
    };
    // each element on its body: (the body's place, its kind, its index there)
    let located = |el: &ElementName| {
        let (k, index) = el.parse()?;
        let kind = kind_of(k);
        let mut at = index;
        for (i, s) in shapes.iter().enumerate() {
            let n = s.elements(kind).len() as u32;
            if at >= 1 && at <= n {
                return Some((i, kind, at));
            }
            at = at.checked_sub(n)?;
        }
        None
    };
    let named = |body: usize, kind: Kind, locals: Vec<u32>| {
        let before: u32 = shapes[..body]
            .iter()
            .map(|s| s.elements(kind).len() as u32)
            .sum();
        locals
            .into_iter()
            .map(|l| ElementName::new(element_kind(kind), before + l))
            .collect::<Vec<_>>()
    };
    let to = match p.relation {
        psh::Relation::Vertices => Some(Kind::Vertex),
        psh::Relation::Edges => Some(Kind::Edge),
        psh::Relation::Faces => Some(Kind::Face),
        _ => None,
    };
    if let Some(to) = to {
        let mut out: Vec<ElementName> = vec![];
        let mut seen = std::collections::HashSet::new();
        for el in &p.elements {
            let Some((body, kind, local)) = located(el) else {
                continue;
            };
            for n in named(body, to, rel::of_kind(shapes[body], kind, local, to)) {
                if seen.insert(n.clone()) {
                    out.push(n);
                }
            }
        }
        return plain(psh::RelatedResult { elements: out });
    }
    let Some(first) = p.elements.first() else {
        return plain(psh::RelatedResult::default());
    };
    let itself = || {
        plain(psh::RelatedResult {
            elements: vec![first.clone()],
        })
    };
    let Some((body, kind, local)) = located(first) else {
        return itself();
    };
    let shape = shapes[body];
    let locals = match (p.relation, kind) {
        (psh::Relation::Run, Kind::Edge) => cad_features::edge_run(shape, local),
        (psh::Relation::Rim, Kind::Edge) => rel::rim(shape, local),
        (psh::Relation::Loop, Kind::Edge) => {
            let beside = p
                .beside
                .as_ref()
                .and_then(located)
                .filter(|(b, k, _)| *b == body && *k == Kind::Face)
                .map(|(_, _, f)| f);
            rel::face_loop(shape, local, beside)
        }
        (psh::Relation::Smooth, Kind::Face) => rel::smooth_faces(shape, local),
        (psh::Relation::Alike, Kind::Edge) => rel::alike_edges(shape, local),
        (psh::Relation::Alike, Kind::Face) => rel::alike_faces(shape, local),
        _ => return itself(),
    };
    plain(psh::RelatedResult {
        elements: named(body, kind, locals),
    })
}

/// `shape.measure`: what picked faces, edges and vertices of the part (or
/// a feature's result) are, for the property panel.
pub fn measure(e: &mut Engine, p: psh::MeasureParams) -> Answer {
    if p.flat {
        crate::sheets::flats_ready(e, p.doc)?;
    }
    let d = e.doc(p.doc)?;
    // a section's cut, cut again where it was drawn
    if crate::section_faces::is_cut(&p.object) {
        let at = p
            .section
            .as_ref()
            .ok_or_else(|| refuse(cad_words::engine::section_faces::A_SECTION_NEEDS_A_PLANE))?;
        let cut = crate::section_faces::cut(e, d, at)?;
        let mut read_as = vec![];
        let mut out = vec![];
        for el in &p.elements {
            let (kind, index) = el
                .parse()
                .ok_or_else(|| refuse(words::el_is_not_a_face_edge(el.as_str())))?;
            let kind = match kind {
                ElementKind::Face => Kind::Face,
                ElementKind::Edge => Kind::Edge,
                ElementKind::Vertex => Kind::Vertex,
            };
            let (shape, local) = cut
                .locate(kind, index)
                .ok_or_else(|| refuse(cad_words::engine::section_faces::THAT_IS_NOT_ON_THE_CUT))?;
            out.push(element_info(d, shape, kind, local, el, &mut read_as));
        }
        return plain(psh::MeasureResult { elements: out });
    }
    // a component's elements are its part's result's
    let held = match &d.assembly {
        Some(_) => crate::assembly::result_of(d, &p.object)?.cloned(),
        None => None,
    };
    // a curve in space's edges are its own, no body's
    let curve = match &d.assembly {
        None if p.object.as_str() != PART => d
            .object_id(&p.object)
            .ok()
            .and_then(|id| Some((id, crate::surfaces::curve_shape(d, id)?.clone())))
            .map(|(id, shape)| cad_features::Body {
                id,
                changed_by: id,
                from: None,
                shape,
                sheet: None,
            }),
        _ => None,
    };
    let bodies = if d.assembly.is_some() {
        PartBodies::default()
    } else if let Some(c) = &curve {
        PartBodies(vec![c])
    } else if p.object.as_str() == PART {
        d.bodies(Upto::Bar)
    } else {
        d.bodies(Upto::Through(crate::features::of_bodies(d, &p.object)?))
    };
    if bodies.is_empty() && held.is_none() {
        return Err(refuse(words::THE_PART_HAS_NOTHING_BUILT_YET));
    }
    let mut out = vec![];
    // what each body's edges read as, asked once a body: a script's `find`
    // measures every edge of the part
    let mut read_as: Vec<(*const NamedShape, Vec<u32>)> = vec![];
    for el in &p.elements {
        let (kind, index) = el
            .parse()
            .ok_or_else(|| refuse(words::el_is_not_a_face_edge(el.as_str())))?;
        let kind = match kind {
            ElementKind::Face => Kind::Face,
            ElementKind::Edge => Kind::Edge,
            ElementKind::Vertex => Kind::Vertex,
        };
        let again = || refuse(words::THAT_IS_NOT_ON_THE_PART);
        let (shape, local): (&NamedShape, u32) = match &held {
            _ if p.flat => crate::sheets::flat_element(e, d, kind, index),
            Some(h) => h.locate(kind, index).map(|(b, l)| (&b.shape, l)),
            None => bodies.locate(kind, index).map(|(b, l)| (&b.shape, l)),
        }
        .ok_or_else(again)?;
        out.push(element_info(d, shape, kind, local, el, &mut read_as));
    }
    plain(psh::MeasureResult { elements: out })
}

pub fn element_ids(e: &mut Engine, p: pp::ElementIdsParams) -> Answer {
    // each pick's element as it is now, kept: what a change to the tree
    // loses of its id is found where it was (`drawing.reference.resolve`)
    let picked: Vec<Option<(cad_features::Body, Kind, u32)>> = {
        let d = e.doc(p.doc)?;
        let bodies = if p.object.as_str() == PART {
            d.bodies(Upto::Bar)
        } else {
            let id = d.object_id(&p.object)?;
            d.bodies(Upto::Through(id))
        };
        p.elements
            .iter()
            .map(|el| {
                let (kind, index) = el.parse()?;
                let kind = match kind {
                    ElementKind::Face => Kind::Face,
                    ElementKind::Edge => Kind::Edge,
                    ElementKind::Vertex => Kind::Vertex,
                };
                let (body, local) = bodies.locate(kind, index)?;
                Some((body.clone(), kind, local))
            })
            .collect()
    };
    let ids = picked
        .into_iter()
        .map(|x| {
            let (body, kind, local) = x?;
            crate::drawings::remember(e, p.doc, body.id, &body.shape, kind, local)
                .map(|id| format!("id:{}", id.hex()))
        })
        .collect();
    plain(pp::ElementIdsResult { ids })
}

/// What element `local` (of `kind`, in `shape`) is, measured, as
/// `shape.measure` says it: `el` its name in the part, `read_as` what each
/// body's edges read as, asked once a body. A script's queries ask it too.
pub(crate) fn element_info(
    d: &Doc,
    shape: &NamedShape,
    kind: Kind,
    local: u32,
    el: &ElementName,
    read_as: &mut Vec<(*const NamedShape, Vec<u32>)>,
) -> psh::ElementInfo {
    let t = &shape.topology;
    let i = local as usize - 1;
    // (a component's are its part's ids, not this document's)
    let made_by = shape
        .element(kind, local)
        .filter(|_| d.assembly.is_none())
        .map(|x| d.name_of(cad_model::ObjectId(x.made_by)))
        .filter(|n| !n.as_str().is_empty());
    match kind {
        Kind::Face => {
            let f = &t.faces[i];
            // the exact area and centre of area, measured for the panel
            let (area, centre) = shape
                .shape
                .face_measure(local)
                .unwrap_or((f.area, f.centre));
            let form = match f.surface {
                0 => psh::Form::Plane,
                1 => psh::Form::Cylinder,
                2 => psh::Form::Cone,
                3 => psh::Form::Sphere,
                4 => psh::Form::Torus,
                _ => psh::Form::Freeform,
            };
            // a cylinder's position: its axis level with its centre
            let position = if f.surface == 1 {
                let a = f.direction;
                let rel = [
                    centre[0] - f.location[0],
                    centre[1] - f.location[1],
                    centre[2] - f.location[2],
                ];
                let k = rel[0] * a[0] + rel[1] * a[1] + rel[2] * a[2];
                [
                    f.location[0] + k * a[0],
                    f.location[1] + k * a[1],
                    f.location[2] + k * a[2],
                ]
            } else {
                centre
            };
            // how far a hole runs, for Measure's longest
            let extent = (f.surface == 1)
                .then(|| shape.shape.cylinder_extent(local).ok())
                .flatten();
            psh::ElementInfo {
                element: el.clone(),
                form,
                area: Some(area),
                length: None,
                radius: matches!(f.surface, 1 | 3).then_some(f.radius),
                direction: matches!(f.surface, 0 | 1 | 2 | 4).then_some(f.direction),
                position: Some(position),
                made_by,
                arc: extent
                    .filter(|e| e.sweep < std::f64::consts::TAU - 1e-9)
                    .map(|e| e.sides),
                axis_ends: extent.map(|e| e.axis),
            }
        }
        Kind::Edge => {
            let x = &t.edges[i];
            // a rim a seam splits reads as one edge: all of it measured
            let of = std::ptr::from_ref(shape);
            let at = match read_as.iter().rposition(|(b, _)| *b == of) {
                Some(at) => at,
                None => {
                    let reads = cad_occt::sketch::seam_split_edges(&shape.shape);
                    read_as.push((of, reads.unwrap_or_default()));
                    read_as.len() - 1
                }
            };
            let rim = cad_occt::sketch::rim_in(&read_as[at].1, local);
            let length: f64 = rim.iter().map(|&e| t.edges[e as usize - 1].length).sum();
            // one edge closing on itself, or a circle's pieces going all the way round
            let closed = (0..3).all(|k| (x.start[k] - x.end[k]).abs() < 1e-9)
                || (rim.len() > 1
                    && rim.iter().all(|&e| t.edges[e as usize - 1].curve == 1)
                    && (length - std::f64::consts::TAU * x.radius).abs() < 1e-6);
            let form = match x.curve {
                0 => psh::Form::Line,
                1 if closed => psh::Form::Circle,
                1 => psh::Form::Arc,
                2 => psh::Form::Ellipse,
                _ => psh::Form::Freeform,
            };
            psh::ElementInfo {
                element: el.clone(),
                form,
                area: None,
                length: Some(length),
                radius: (x.curve == 1).then_some(x.radius),
                direction: matches!(x.curve, 0 | 1).then_some(x.direction),
                position: Some(if x.curve == 1 { x.location } else { x.middle }),
                made_by,
                // where an arc runs, for Measure's longest;
                // a rim read whole has none
                arc: (x.curve == 1 && rim.len() <= 1 && !closed)
                    .then_some([x.start, x.middle, x.end]),
                axis_ends: None,
            }
        }
        Kind::Vertex => psh::ElementInfo {
            element: el.clone(),
            form: psh::Form::Point,
            area: None,
            length: None,
            radius: None,
            direction: None,
            position: Some(t.vertices[i]),
            made_by,
            arc: None,
            axis_ends: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(meshes: usize) -> MeshStore {
        let mut s = MeshStore::default();
        for i in 0..meshes {
            let key = MeshKey {
                name: format!("m{i}"),
                doc: DocId(1),
                by: NamedBy::Lasting,
            };
            s.put(&key, Arc::new(SharedMesh::default()), false);
        }
        s
    }

    /// The meshes used longest ago go, by how many there are and by how much
    /// they hold, and never one the request itself used.
    #[test]
    fn the_meshes_used_longest_ago_go() {
        let mut s = store(20);
        s.trim(s.clock, 20, usize::MAX);
        assert_eq!(s.kept(), 20);
        assert!(s.get("m0").is_some(), "used again");
        s.trim(s.clock, 16, usize::MAX);
        assert_eq!(s.kept(), 14);
        assert!(s.get("m0").is_some() && s.get("m1").is_none());
        let mut s = store(20);
        let one = SharedMesh::default().bytes();
        s.trim(s.clock, usize::MAX, 8 * one);
        assert_eq!(s.kept(), 7);
        let mut s = store(20);
        s.trim(0, 4, usize::MAX);
        assert_eq!(s.kept(), 20, "all of this request's");
    }
}
