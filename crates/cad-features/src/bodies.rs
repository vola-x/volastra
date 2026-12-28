//! A part's bodies after a feature, and what a feature's solid does to
//! them: merged into the solids it touches, cut from the ones it cuts into
//! (the app's kernel's `builders._combine`, over FreeCAD's `Part::
//! MultiFuse` and `Part::Cut` with their refine and their check of the
//! result), each step named.

use crate::pieces::{Piece, Sources};
use cad_model::{BuildError, ObjectId};
use cad_occt::{
    Boolean, Cancel, Kind, OcctError, Operation, Shape, State, boolean, compound_of, mend_paces,
    refine, refine_direct,
};
use cad_topo::{NamedShape, NamingError, name};
use cad_words::Text;
use cad_words::features::bodies as words;

/// A body: its id (the feature that first made it), the last feature that
/// changed it, and its shape.
#[derive(Clone, Debug)]
pub struct Body {
    pub id: ObjectId,
    pub changed_by: ObjectId,
    pub shape: NamedShape,
    /// What makes it a sheet. A sheet body is a solid to
    /// everything else.
    pub sheet: Option<std::sync::Arc<crate::sheet::Sheet>>,
    /// The body it was made from, where a feature made it new out of
    /// another: a piece taken off it (a Cut's, `each_solid_a_body`'s), a
    /// copy (Move/Copy Bodies', a pattern's), a Mirror's image, a surface
    /// thickened, a knit (its first surface's, as Free mode's row). It looks as that body, the material and finish it has and
    /// a display state's finish of it, until given its own.
    /// Set where the body is made and kept through every later change of it
    /// (`Library::build` carries it), so no feature changing a body minds it.
    pub from: Option<ObjectId>,
}

/// The top bit of a body id that is not a feature's own: a body a feature
/// makes beside the one it may make of its own ([`made_body`]).
pub const MADE: u64 = 1 << 63;

/// The id of a body feature `feature` makes from body `source` (a
/// mirror's image that stays apart, a pattern's or Move/Copy's copy, the
/// `copy`-th of them): from the feature, the source and which copy, never
/// a place in a list, so taking another body out of the feature's list
/// leaves it its id. Its feature is in bits 32 to 62 ([`maker_of`]).
pub fn made_body(feature: u64, source: ObjectId, copy: u32) -> ObjectId {
    let h = cad_topo::IdHasher::new("made body")
        .number(source.0)
        .number(copy as u64)
        .finish()
        .0 as u64;
    ObjectId(MADE | ((feature & 0x7fff_ffff) << 32) | (h & 0xffff_ffff))
}

/// The id of a piece feature `feature` left of body `source`, beside the one
/// that keeps the body's, by what the piece was made from (`key`,
/// `pieces.rs`), never by its place among them: a made body of the
/// feature, its own hash apart from [`made_body`]'s, so a pattern's or a
/// mirror's copy and a piece of one never share an id.
pub fn piece_body(feature: u64, source: ObjectId, key: cad_topo::ElementId) -> ObjectId {
    let h = cad_topo::IdHasher::new("piece of a body")
        .number(source.0)
        .id(key)
        .finish()
        .0 as u64;
    ObjectId(MADE | ((feature & 0x7fff_ffff) << 32) | (h & 0xffff_ffff))
}

/// The id that stands for every body pattern `feature` made, as one entry
/// of a box that takes bodies (the pattern picked in the tree): read as
/// the bodies it made at each build, so a count that changes is followed.
/// No body has it: a made body's low half is a hash, and this one is all
/// ones.
pub fn made_by(feature: ObjectId) -> ObjectId {
    ObjectId(MADE | ((feature.0 & 0x7fff_ffff) << 32) | 0xffff_ffff)
}

/// The feature an id from [`made_by`] stands for the bodies of.
pub fn made_by_of(id: ObjectId) -> Option<ObjectId> {
    (id.0 & MADE != 0 && id.0 & 0xffff_ffff == 0xffff_ffff).then(|| maker_of(id))
}

/// The feature that made a body: its own id's, or a made body's maker.
pub fn maker_of(body: ObjectId) -> ObjectId {
    if body.0 & MADE != 0 {
        ObjectId((body.0 >> 32) & 0x7fff_ffff)
    } else {
        body
    }
}

/// The part's bodies after a feature, in the order they were made.
#[derive(Clone, Debug, Default)]
pub struct Bodies(pub Vec<Body>);

impl Bodies {
    pub fn get(&self, id: ObjectId) -> Option<&Body> {
        self.0.iter().find(|b| b.id == id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Body> {
        self.0.iter()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The bodies with a solid in them.
    pub fn solids(&self) -> impl Iterator<Item = &Body> {
        self.0.iter().filter(|b| b.shape.shape.solids() > 0)
    }

    /// Which body element `index` of `kind` of all of them as one (a
    /// compound of them in order) is on, and its index on that body.
    pub fn locate(&self, kind: Kind, index: u32) -> Option<(&Body, u32)> {
        let mut at = index;
        for b in &self.0 {
            let n = b.shape.elements(kind).len() as u32;
            if at >= 1 && at <= n {
                return Some((b, at));
            }
            at = at.checked_sub(n)?;
        }
        None
    }

    /// Where element `index` of `kind` of `body` is among all of them.
    pub fn index_in_all(&self, body: ObjectId, kind: Kind, index: u32) -> Option<u32> {
        let mut before = 0;
        for b in &self.0 {
            if b.id == body {
                return Some(before + index);
            }
            before += b.shape.elements(kind).len() as u32;
        }
        None
    }

    /// The body's sheet moved with it, where it has one.
    pub(crate) fn sheet_moved(mut self, body: ObjectId, m: &cad_occt::Matrix) -> Bodies {
        for b in &mut self.0 {
            if b.id == body
                && let Some(s) = &b.sheet
            {
                b.sheet = Some(std::sync::Arc::new(s.moved(m)));
            }
        }
        self
    }

    /// The bodies but those `apart` names: what a feature leaving them
    /// alone builds on (`Extrude::apart`).
    pub fn without(mut self, apart: &[ObjectId]) -> Bodies {
        if !apart.is_empty() {
            self.0.retain(|b| !apart.contains(&b.id));
        }
        self
    }

    /// These bodies with those of `all` that `apart` names put back as they
    /// were, each where it stood among `all` (the undoing of [`without`]).
    pub fn with_apart(mut self, all: &Bodies, apart: &[ObjectId]) -> Bodies {
        for (at, b) in all.0.iter().enumerate() {
            if apart.contains(&b.id) && self.get(b.id).is_none() {
                let at = at.min(self.0.len());
                self.0.insert(at, b.clone());
            }
        }
        self
    }

    /// Those of them a feature limited to `only` may reach (`Extrude::only`): all of them where it is limited to none. A body
    /// named that is not here is passed over, as one suppressed is; refused
    /// where none of those named is here.
    pub fn reached(&self, only: &[ObjectId]) -> Result<Bodies, BuildError> {
        if only.is_empty() {
            return Ok(self.clone());
        }
        let some: Vec<Body> = self
            .iter()
            .filter(|b| only.contains(&b.id))
            .cloned()
            .collect();
        if some.is_empty() {
            return Err(BuildError::new(
                words::MISSING_GEOMETRY,
                words::THE_BODIES_IT_IS_LIMITED_TO,
            ));
        }
        Ok(Bodies(some))
    }

    /// The bodies with `body` given its new shape by `feature`.
    pub fn with(&self, body: ObjectId, feature: u64, shape: NamedShape) -> Bodies {
        let mut out = self.clone();
        for b in &mut out.0 {
            if b.id == body {
                b.shape = shape.clone();
                b.changed_by = ObjectId(feature);
            }
        }
        out
    }
}

/// The bodies after feature `feature`, each it made or changed that holds several solids taken
/// apart, a body a solid, and a surface body of faces in several sets that touch nowhere along an
/// edge taken apart the same way, a surface body a connected set (a Delete Face that leaves a
/// surface in two, the rule): the first piece keeps the body's id, so what the body was given (its
/// name, material) and what follows it stay with that piece; each other is a body of its own made
/// by the feature ([`piece_body`]), right after it. Which is first, and each other's id, is told by
/// what the piece was made from (`sources`, `pieces.rs`), so no change of a size or a place makes
/// two pieces take each other's. A body the feature left as it was is not looked at: its own
/// feature took it apart already. A body holding loose faces or edges beside its solids, or a
/// compsolid, stays whole (nothing to tell its pieces by).
pub fn each_solid_a_body(
    feature: u64,
    bodies: Bodies,
    sources: &Sources,
) -> Result<Bodies, BuildError> {
    let ours = |b: &Body| b.changed_by.0 == feature || maker_of(b.id).0 == feature;
    // one under the feature's id not from the first of what it made: the
    // first went into another body, and this one has the id it has beside it
    let beside = |b: &Body, shape: &NamedShape| b.id.0 == feature && !sources.is_first(shape);
    let mut out = Vec::with_capacity(bodies.len() + 2);
    for mut b in bodies.0 {
        if !ours(&b) {
            out.push(b);
            continue;
        }
        if !may_come_apart(&b.shape) {
            if beside(&b, &b.shape) {
                b.from = b.from.or(Some(b.id));
                b.id = sources.apart(feature, b.id, &b.shape);
            }
            out.push(b);
            continue;
        }
        let pieces = if b.shape.shape.solids() > 1 {
            solids_apart(&b.shape)?
        } else {
            surfaces_apart(&b.shape)?
        };
        let Some(pieces) = pieces else {
            out.push(b);
            continue;
        };
        let own = maker_of(b.id).0 == feature;
        let pieces = crate::pieces::told(feature, own, pieces, sources, None);
        for (k, Piece { shape, key, .. }) in pieces.into_iter().enumerate() {
            let is_body = k == 0 && !beside(&b, &shape);
            out.push(Body {
                id: if is_body {
                    b.id
                } else {
                    piece_body(feature, b.id, key)
                },
                changed_by: ObjectId(feature),
                // the first piece is the body; every other was taken off it
                from: if is_body { b.from } else { Some(b.id) },
                shape,
                // every piece of a sheet is a sheet, as a Cut's
                sheet: b.sheet.clone(),
            });
        }
    }
    Ok(Bodies(out))
}

/// How many bodies `s` is once each connected set of its faces is one
/// ([`each_solid_a_body`]).
pub(crate) fn surfaces_in(s: &NamedShape) -> Result<usize, BuildError> {
    Ok(surfaces_apart(s)?.map_or(1, |sets| sets.len()))
}

/// Whether a body's shape may hold several bodies: several solids, or a
/// compound of faces and no solid.
fn may_come_apart(s: &NamedShape) -> bool {
    const COMPOUND: u8 = 0;
    match s.shape.solids() {
        0 => s.shape.shape_type() == COMPOUND && s.faces.len() > 1,
        n => n > 1,
    }
}

/// A compound of faces and no solid (shells, faces) in its sets that share
/// an edge, each set named as the whole names it, a set of several of the
/// compound's shapes a compound of them; `None` when it is no compound,
/// all one set, or holds what has no face (a loose edge or point).
fn surfaces_apart(s: &NamedShape) -> Result<Option<Vec<NamedShape>>, BuildError> {
    const COMPOUND: u8 = 0;
    if s.shape.shape_type() != COMPOUND || s.shape.solids() > 0 {
        return Ok(None);
    }
    let failed = |e| {
        occt_failure(
            e,
            words::DOES_NOT_BUILD,
            words::ITS_SURFACES_COULD_NOT_BE_TOLD,
        )
    };
    let children = s.shape.children().map_err(failed)?;
    let lists = cad_occt::surfaces::child_elements(&s.shape).map_err(failed)?;
    if children.len() != lists.len() || children.len() < 2 {
        return Ok(None);
    }
    if lists.iter().any(|[f, ..]| f.is_empty()) {
        return Ok(None);
    }
    // the shapes that share an edge in one set (union and find), each set
    // in the compound's order, the sets by their first shape
    let mut root: Vec<usize> = (0..children.len()).collect();
    fn find(root: &mut [usize], mut i: usize) -> usize {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    }
    let mut owner: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
    for (k, [_, edges, _]) in lists.iter().enumerate() {
        for e in edges {
            match owner.get(e) {
                Some(&o) => {
                    let (a, b) = (find(&mut root, o), find(&mut root, k));
                    root[a.max(b)] = a.min(b);
                }
                None => {
                    owner.insert(*e, k);
                }
            }
        }
    }
    let mut sets: Vec<Vec<usize>> = vec![];
    let mut at: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    for k in 0..children.len() {
        let r = find(&mut root, k);
        let i = *at.entry(r).or_insert_with(|| {
            sets.push(vec![]);
            sets.len() - 1
        });
        sets[i].push(k);
    }
    if sets.len() < 2 {
        return Ok(None);
    }
    let mut out = vec![];
    for set in sets {
        let piece = if let [k] = set[..] {
            let [f, e, v] = &lists[k];
            s.piece(children[k].clone(), f, e, v)
        } else {
            // a compound of them: its elements are theirs in order, each
            // once, as OCCT maps a compound's
            let shape = Shape::compound(set.iter().map(|k| &children[*k])).map_err(failed)?;
            let mut l: [Vec<u32>; 3] = Default::default();
            for k in &set {
                for (to, from) in l.iter_mut().zip(&lists[*k]) {
                    for i in from {
                        if !to.contains(i) {
                            to.push(*i);
                        }
                    }
                }
            }
            s.piece(shape, &l[0], &l[1], &l[2])
        };
        out.push(piece.map_err(naming_failure)?);
    }
    Ok(Some(out))
}

/// A compound's solids, each named as the whole names it
/// (`NamedShape::piece`), through compounds inside it; `None` when it is
/// no compound, holds one solid only, or holds something that is no solid
/// (a loose face or edge beside them).
pub(crate) fn solids_apart(s: &NamedShape) -> Result<Option<Vec<NamedShape>>, BuildError> {
    const COMPOUND: u8 = 0;
    if s.shape.shape_type() != COMPOUND {
        return Ok(None);
    }
    let failed = |e| {
        occt_failure(
            e,
            words::DOES_NOT_BUILD,
            words::ITS_SOLIDS_COULD_NOT_BE_TOLD,
        )
    };
    let children = s.shape.children().map_err(failed)?;
    let lists = cad_occt::surfaces::child_elements(&s.shape).map_err(failed)?;
    if children.len() != lists.len() {
        return Ok(None);
    }
    let mut out = vec![];
    for (c, [f, e, v]) in children.into_iter().zip(lists) {
        let piece = s.piece(c, &f, &e, &v).map_err(naming_failure)?;
        // an empty compound inside it: nothing
        if piece.faces.is_empty() && piece.edges.is_empty() && piece.vertices.is_empty() {
            continue;
        }
        match (piece.shape.shape_type(), piece.shape.solids()) {
            (_, 0) => return Ok(None),
            (COMPOUND, n) if n > 1 => match solids_apart(&piece)? {
                Some(inner) => out.extend(inner),
                None => return Ok(None),
            },
            _ => out.push(piece),
        }
    }
    Ok((out.len() > 1).then_some(out))
}

/// Refuses a tool that would change a sheet metal body's thickness,
/// so a body never quietly stops being one.
pub(crate) fn not_on_sheet(
    body: &Body,
    tool: impl Into<cad_words::Text>,
) -> Result<(), BuildError> {
    if body.sheet.is_some() {
        return Err(BuildError::new(
            words::SHEET_METAL,
            words::tool_would_change_a_sheet_metal(tool.into()),
        ));
    }
    Ok(())
}

/// A failure of OCCT's in the app's words, OCCT's kept for the details.
pub(crate) fn occt_failure(
    e: OcctError,
    summary: impl Into<Text>,
    message: impl Into<Text>,
) -> BuildError {
    let lost = cad_occt::unsound(&e);
    match e {
        OcctError::Cancelled => BuildError::cancelled(),
        OcctError::Failed(raw) if lost => {
            BuildError::new(summary, lost_part(&message.into().english())).detail(raw)
        }
        OcctError::Failed(raw) => BuildError::new(summary, message).detail(raw),
    }
}

/// `message` with why a boolean was refused for what it lost
/// (`cad_occt::unsound`): OCCT's result passes its own checker, so the
/// user is told what to change rather than handed a body with part of it
/// gone.
pub(crate) fn lost_part(message: &str) -> cad_words::Text {
    words::trim_end_matches_the_result_had(message.trim_end_matches('.'))
}

pub(crate) fn naming_failure(e: NamingError) -> BuildError {
    match e {
        NamingError::Occt(OcctError::Cancelled) => BuildError::cancelled(),
        other => BuildError::new(words::DOES_NOT_BUILD, words::ITS_RESULT_COULD_NOT_BE_NAMED)
            .detail(other.to_string()),
    }
}

/// Closer than this, two shapes touch (mm; the kernel's `TOUCH`).
pub const TOUCH: f64 = 1e-6;

/// A box sure to hold a shape: OCCT's exact one grown by a millimetre or
/// a hundredth of its size (the kernel's `_box`).
fn grown(m: &cad_occt::MassProps) -> ([f64; 3], [f64; 3]) {
    let d = ((m.high[0] - m.low[0]).powi(2)
        + (m.high[1] - m.low[1]).powi(2)
        + (m.high[2] - m.low[2]).powi(2))
    .sqrt();
    let g = (0.01 * d).max(1.0);
    (
        [m.low[0] - g, m.low[1] - g, m.low[2] - g],
        [m.high[0] + g, m.high[1] + g, m.high[2] + g],
    )
}

pub(crate) fn boxes_meet(a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3])) -> bool {
    (0..3).all(|k| a.0[k] <= b.1[k] && b.0[k] <= a.1[k])
}

/// A shape's box, from its topology (exact, never its triangles).
pub fn box_of(s: &NamedShape) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for f in &s.topology.faces {
        for k in 0..3 {
            lo[k] = lo[k].min(f.low[k]);
            hi[k] = hi[k].max(f.high[k]);
        }
    }
    for e in &s.topology.edges {
        for k in 0..3 {
            lo[k] = lo[k].min(e.low[k]);
            hi[k] = hi[k].max(e.high[k]);
        }
    }
    (lo, hi)
}

pub(crate) fn grown_box(s: &NamedShape) -> ([f64; 3], [f64; 3]) {
    let (lo, hi) = box_of(s);
    let m = cad_occt::MassProps {
        low: lo,
        high: hi,
        ..Default::default()
    };
    grown(&m)
}

/// Whether two shapes touch or overlap: their boxes first, then OCCT's
/// exact distance under [`TOUCH`] (the kernel's `_touches`), asked as
/// [`cad_occt::Shape::within`]: the same answer, without classifying
/// every vertex of a solid against the other first (most of a pattern's
/// time where its copies sit on a big body).
pub fn touches(a: &NamedShape, b: &NamedShape) -> bool {
    if !boxes_meet(grown_box(a), grown_box(b)) {
        return false;
    }
    a.shape.within(&b.shape, TOUCH).unwrap_or(false)
}

/// Whether a fuse of `a` and `b` that merged no solid made them share an
/// element: an edge or a vertex of one coinciding with one of the other
/// comes out of the fuse as one element merged from both (its derivation
/// names a source of each). Two solids touching along an edge, at a
/// vertex or on a face do; the exact distance is measured only when this
/// says nothing (a vertex of one touching inside a face of the other
/// shares nothing), a distance being as long as the fuse itself.
pub(crate) fn fuse_shares(fused: &NamedShape, a: &NamedShape, b: &NamedShape) -> bool {
    let of = |s: &NamedShape, id| Kind::ALL.iter().any(|&k| s.index_of(k, id).is_some());
    fused.derivation.values().any(|d| {
        d.role == cad_topo::Role::Merged
            && d.sources.iter().any(|x| of(a, *x))
            && d.sources.iter().any(|x| of(b, *x))
    })
}

/// Whether `tool` takes any volume from `shape` (the kernel's
/// `_cuts_into`: their boxes, then the volume they share).
pub fn cuts_into(tool: &NamedShape, shape: &NamedShape, cancel: &Cancel) -> bool {
    shares(tool, shape, cancel).unwrap_or(false)
}

/// Whether two shapes share a volume; none where that cannot be worked out.
fn shares(tool: &NamedShape, shape: &NamedShape, cancel: &Cancel) -> Option<bool> {
    if !boxes_meet(box_of(tool), box_of(shape)) {
        return Some(false);
    }
    let common = boolean(Boolean::Common, &[&tool.shape], &[&shape.shape], cancel).ok()?;
    common.shape.volume().ok().map(|v| v > 1e-9)
}

/// Whether `body` cut by `tool` into `cut` lost anything: its volume says,
/// where that is exact. OCCT's of a freeform face was a thousandth off, and
/// off by something else with a hole in it, so a small pocket in a big
/// freeform body made it bigger, and the cut was said to touch nothing: there, a difference that small is what the two share,
/// or the difference itself where that cannot be worked out. The app's own
/// weighing (props.cpp) is exact to a part in a million and what its faces
/// leave open (`Shape::weighed`), so a cut that took more than that took it,
/// without the second boolean (on the boat's Hull every one
/// asked said the same as the volumes, by seventeen times the doubt).
pub(crate) fn took(
    tool: &NamedShape,
    body: &NamedShape,
    cut: &NamedShape,
    cancel: &Cancel,
) -> bool {
    if surely_took(&body.shape, &cut.shape) {
        return true;
    }
    // side by side: a freeform body's takes a tenth of a second, most of it on
    // the one thread its biggest face is weighed on
    let ([was, was_doubt], [now, now_doubt]) = rayon::join(
        || body.shape.weighed().unwrap_or([0.0, 0.0]),
        || cut.shape.weighed().unwrap_or([0.0, 0.0]),
    );
    let less = was - now;
    // freeform, or on a curve swept or turned (`FaceInfo::surface`)
    let freeform = body.topology.faces.iter().any(|f| f.surface >= 5);
    if !freeform || less.abs() > 0.01 * was {
        return less > 1e-9;
    }
    // untouched, it is as it was, element for element
    let same = Kind::ALL
        .iter()
        .all(|&k| cut.elements(k).len() == body.elements(k).len())
        && cut
            .faces
            .iter()
            .all(|f| body.index_of(Kind::Face, f.id).is_some());
    if same && less.abs() <= 1e-9 {
        return false;
    }
    // more taken than the two weighings can be off by, and than the part in
    // a million `Sound` holds a boolean's volumes to
    if less > 1e-6 * was + was_doubt + now_doubt {
        return true;
    }
    shares(tool, body, cancel).unwrap_or(less > 1e-9)
}

/// Whether what the cut itself weighed (`Shape::roughly`) says it took so much
/// from `body` that weighing the two again could not say otherwise: four times
/// all that either weighing may be off by, and past what [`took`] asks of each
/// kind of body. Two of the four weighings of a cut, a fifth of its time on a
/// freeform body.
fn surely_took(body: &Shape, cut: &Shape) -> bool {
    let (Some([was, was_doubt]), Some([now, now_doubt])) = (body.roughly(), cut.roughly()) else {
        return false;
    };
    was - now > 4.0 * (1e-6 * was.abs() + was_doubt + now_doubt) + 1e-6
}

/// What a cut takes away, for its preview (`shape.tessellate`'s
/// `removed`): its `tool` where it meets the solid bodies
/// the part had before it, as the kernel's `removed_shape` makes it (the
/// common of the tool with the bodies, not each body less its result:
/// OCCT cuts a shape from a near copy of itself slowly and badly). None
/// where it meets none.
pub fn removed<'a>(
    feature: u64,
    tool: &NamedShape,
    before: impl IntoIterator<Item = &'a Body>,
    cancel: &Cancel,
) -> Result<Option<NamedShape>, BuildError> {
    let reach = box_of(tool);
    let hit: Vec<&NamedShape> = before
        .into_iter()
        .map(|b| &b.shape)
        .filter(|s| s.shape.solids() > 0 && boxes_meet(reach, box_of(s)))
        .collect();
    if hit.is_empty() {
        return Ok(None);
    }
    let made = boolean_unchecked(
        feature,
        Boolean::Common,
        "Removed",
        words::MATERIAL_IT_TAKES_AWAY,
        &[tool],
        &hit,
        cancel,
    )?;
    let volume = made.volume().unwrap_or(0.0);
    Ok((volume > 1e-9).then_some(made))
}

/// Whether `point` is inside any of the solid bodies (their boxes first:
/// the kernel's `_inside_any`).
pub fn inside_any(bodies: &Bodies, point: [f64; 3]) -> bool {
    bodies.solids().any(|b| {
        let (lo, hi) = grown_box(&b.shape);
        (0..3).all(|k| lo[k] <= point[k] && point[k] <= hi[k])
            && b.shape.shape.classify(point, 1e-7) == Ok(State::In)
    })
}

/// How far along `d` (unit) from `from` a box reaches: its farthest corner.
pub(crate) fn box_reach(b: ([f64; 3], [f64; 3]), from: [f64; 3], d: [f64; 3]) -> f64 {
    let reach: f64 = (d.iter().zip(b.0.iter().zip(b.1.iter())))
        .map(|(d, (lo, hi))| (d * lo).max(d * hi))
        .sum();
    reach - (from[0] * d[0] + from[1] * d[1] + from[2] * d[2])
}

/// How far an added extrude through all goes: to the farthest point of the
/// solid bodies along `d` from `from` (their vertices, and points along
/// their curves); at least 1 mm. A body whose box does not reach past the
/// farthest found yet is not measured (the kernel's `through_length`).
pub fn through_length(bodies: &Bodies, from: [f64; 3], d: [f64; 3]) -> f64 {
    let mut order: Vec<(f64, &Body)> = bodies
        .solids()
        .map(|b| (box_reach(box_of(&b.shape), from, d), b))
        .collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    let along =
        |p: [f64; 3]| (p[0] - from[0]) * d[0] + (p[1] - from[1]) * d[1] + (p[2] - from[2]) * d[2];
    let mut far = 0.0f64;
    for (reach, b) in order {
        if reach + 0.01 <= far {
            break;
        }
        for p in &b.shape.topology.vertices {
            far = far.max(along(*p));
        }
        for (i, e) in b.shape.topology.edges.iter().enumerate() {
            // a straight edge's ends are its vertices; a curve may bulge
            if e.curve == 0 || e.degenerated {
                continue;
            }
            if let Ok(points) = b.shape.shape.edge_points(i as u32 + 1, 13) {
                for p in points {
                    far = far.max(along(p));
                }
            }
        }
    }
    far.max(1.0)
}

/// How far a cut through all must reach: past every solid body's box; at
/// least 1 mm (the kernel's `cut_reach`).
pub fn cut_reach(bodies: &Bodies, from: [f64; 3], d: [f64; 3]) -> f64 {
    bodies
        .solids()
        .map(|b| box_reach(box_of(&b.shape), from, d))
        .fold(0.0f64, f64::max)
        .max(1.0)
}

/// The boolean of `arguments` with `tools` ([`cad_occt::boolean`]), a
/// stop answered at once ([`crate::apart::stoppable`]).
pub(crate) fn met(
    op: Boolean,
    arguments: &[&NamedShape],
    tools: &[&NamedShape],
    cancel: &Cancel,
) -> cad_occt::Result<Operation> {
    let taking_part: Vec<&NamedShape> = arguments.iter().chain(tools).copied().collect();
    let count = arguments.len();
    let asks = cancel.clone();
    crate::apart::stoppable(cancel, "OCCT's boolean", &taking_part, move |shapes| {
        let (a, t) = shapes.split_at(count);
        boolean(op, a, t, &asks)
    })
}

/// A boolean's result named, not checked: what [`refined`] refines and
/// checks, or a test whose result may be thrown away.
pub(crate) fn boolean_unchecked(
    feature: u64,
    op: Boolean,
    label: &str,
    what: impl Into<cad_words::Text>,
    arguments: &[&NamedShape],
    tools: &[&NamedShape],
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let made = met(op, arguments, tools, cancel).map_err(|e| {
        occt_failure(
            e,
            words::DOES_NOT_BUILD,
            words::the_words_could_not_be_made(what.into()),
        )
    })?;
    let inputs: Vec<&NamedShape> = arguments.iter().chain(tools).copied().collect();
    name(feature, label, &inputs, made).map_err(naming_failure)
}

/// Whether OCCT's checker passes a result (FreeCAD's CheckModel, in
/// OCCT's parallel mode on a big shape).
pub(crate) fn valid(named: &NamedShape) -> bool {
    named.shape.is_valid_parallel().unwrap_or(false)
}

fn not_valid(what: cad_words::Text) -> BuildError {
    BuildError::new(words::DOES_NOT_BUILD, words::the_words_is_not_a_valid(what))
}

fn op_word(op: Boolean) -> &'static str {
    match op {
        Boolean::Fuse => "fuse",
        Boolean::Cut => "cut",
        Boolean::Common => "common",
    }
}

/// `broken`, which OCCT's checker refuses, with its edges made to run at one
/// pace in space and on their faces (`cad_occt::mend_paces`), where that
/// was all that was wrong with it and it is valid now.
pub(crate) fn paced(feature: u64, op: &str, broken: &NamedShape) -> Option<NamedShape> {
    let made = mend_paces(&broken.shape).ok()?;
    let mended = name(feature, op, &[broken], made).ok()?;
    valid(&mended).then_some(mended)
}

/// FreeCAD's refine of a boolean's result, named as `feature`'s `op`, and
/// the check FreeCAD makes of a boolean (CheckModel), made once, on what
/// is kept: the refine when it is valid; else the refine with every face
/// on a right-handed surface (OCCT's UnifySameDomain leaves a body's
/// faces and its mirror image's apart and the solid broken); else the result unrefined, when that is valid;
/// else refused.
pub(crate) fn refined(
    feature: u64,
    op: &str,
    shape: &NamedShape,
    what: impl Into<cad_words::Text>,
) -> Result<NamedShape, BuildError> {
    let what: cad_words::Text = what.into();
    let made = refine(&shape.shape).map_err(|e| {
        occt_failure(
            e,
            words::DOES_NOT_BUILD,
            words::the_words_could_not_be_made(what.clone()),
        )
    })?;
    let plain = name(feature, op, &[shape], made).map_err(naming_failure)?;
    if valid(&plain) {
        return Ok(plain);
    }
    if let Ok(made) = refine_direct(&shape.shape) {
        let direct = name(feature, op, &[shape], made).map_err(naming_failure)?;
        if valid(&direct) {
            return Ok(direct);
        }
    }
    if valid(shape) {
        return Ok(shape.clone());
    }
    // refused only for how an edge runs, the shape itself right
    if let Some(mended) = [&plain, shape]
        .into_iter()
        .find_map(|b| paced(feature, op, b))
    {
        return Ok(mended);
    }
    Err(not_valid(what))
}

/// A boolean's result named, refined (FreeCAD's Refine on, as the
/// kernel's booleans have it) and checked (FreeCAD's CheckModel), each
/// step named as `feature`'s.
pub(crate) fn boolean_named(
    feature: u64,
    op: Boolean,
    what: impl Into<cad_words::Text>,
    arguments: &[&NamedShape],
    tools: &[&NamedShape],
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let what: cad_words::Text = what.into();
    let named = boolean_unchecked(
        feature,
        op,
        op_word(op),
        what.clone(),
        arguments,
        tools,
        cancel,
    )?;
    refined(feature, &format!("{}.refine", op_word(op)), &named, what)
}

/// Whether two shapes' boxes (grown, the kernel's `_box`) meet.
fn grown_boxes_meet(a: &NamedShape, b: &NamedShape) -> bool {
    boxes_meet(grown_box(a), grown_box(b))
}

/// The fuse of `arguments` and `tools`, named as `feature`'s: when every
/// one's box is apart from every other's, their compound (what the fuse
/// makes of solids that cannot meet, without intersecting them: valid
/// bodies stay valid, refined ones refined); else the
/// fuse, refined and checked ([`boolean_named`]).
pub(crate) fn fuse_named(
    feature: u64,
    what: impl Into<cad_words::Text>,
    arguments: &[&NamedShape],
    tools: &[&NamedShape],
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let what: cad_words::Text = what.into();
    let all: Vec<&NamedShape> = arguments.iter().chain(tools).copied().collect();
    let boxes: Vec<_> = all.iter().map(|s| grown_box(s)).collect();
    let apart = boxes
        .iter()
        .enumerate()
        .all(|(i, a)| boxes[i + 1..].iter().all(|b| !boxes_meet(*a, *b)));
    if !apart {
        return boolean_named(feature, Boolean::Fuse, what, arguments, tools, cancel);
    }
    let a: Vec<&Shape> = arguments.iter().map(|s| &s.shape).collect();
    let t: Vec<&Shape> = tools.iter().map(|s| &s.shape).collect();
    let made = compound_of(&a, &t).map_err(|e| {
        occt_failure(
            e,
            words::DOES_NOT_BUILD,
            words::the_words_could_not_be_made(what),
        )
    })?;
    name(feature, "fuse", &all, made).map_err(naming_failure)
}

/// The bodies a feature is limited to as its build reads them: none where it
/// makes a body of its own whatever it meets (`apart`: a surface, Merge result
/// off), which reaches none.
pub(crate) fn limit(only: &[ObjectId], apart: bool) -> &[ObjectId] {
    if apart { &[] } else { only }
}

/// What `build` makes of the bodies `only` names, the rest as they were and
/// where they stood ([`Bodies::reached`]).
pub(crate) fn reaching(
    only: &[ObjectId],
    before: &Bodies,
    build: impl FnOnce(&Bodies) -> Result<Bodies, BuildError>,
) -> Result<Bodies, BuildError> {
    if only.is_empty() {
        return build(before);
    }
    let reached = before.reached(only)?;
    let rest: Vec<ObjectId> = before
        .iter()
        .map(|b| b.id)
        .filter(|id| reached.get(*id).is_none())
        .collect();
    // by the summary's id, never by its words: a new wording must not change
    // what is said
    let misses = [
        words::DOES_NOT_TOUCH,
        cad_words::features::hole::DOES_NOT_TOUCH,
        cad_words::features::sheet_normal_cut::DOES_NOT_TOUCH,
        cad_words::features::surfaceops::DOES_NOT_TOUCH,
    ];
    let made = build(&reached).map_err(|e| {
        if misses.into_iter().any(|m| e.summary.is(m)) {
            BuildError::new(words::DOES_NOT_TOUCH, words::THE_CUT_DOES_NOT_TOUCH_THE)
        } else {
            e
        }
    })?;
    Ok(made.with_apart(before, &rest))
}

/// How what a feature adds takes in the solid bodies it touches (its Merge
/// result).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Merge {
    /// Into none: a body of its own (Merge result off, a surface).
    Off,
    /// Into every one it touches: the bodies it joins together are one body, the
    /// first's; where what it makes is several solids (a cap on each of
    /// eight knobs), each solid is the body it holds, its id, name, material
    /// and place in the part kept ([`kept_apart`]); a solid holding none is a
    /// body of the feature's own.
    On,
    /// Into every one it touches, as a feature saved before that changed
    /// built it, so its file keeps every body it names: one body of them all
    /// under the first's id, the others gone, each solid after the first a
    /// piece of that body ([`each_solid_a_body`]).
    AsSaved,
}

impl Merge {
    /// Merge result `on` for a feature that keeps each body a merge takes in
    /// (`keeps`, [`crate::keeps_bodies`]), or builds as it was saved.
    pub fn of(on: bool, keeps: bool) -> Merge {
        match (on, keeps) {
            (false, _) => Merge::Off,
            (true, true) => Merge::On,
            (true, false) => Merge::AsSaved,
        }
    }
}

/// What becomes of a solid of a merge's result that holds none of the bodies
/// the merge took in ([`kept_apart`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Loose {
    /// A body of the feature's own, under its id where that is free: what it
    /// added where it touched nothing (an extrude's region apart).
    Own,
    /// A piece of the first body it took in, as a pattern's copies touching
    /// nothing always were: it looks as that body (`Body::from`).
    Lead,
}

/// How close a vertex of a body taken into a merge is to the solid that holds
/// it, at most (mm): far looser than a boolean leaves it, far tighter than two
/// solids of the result stand apart.
const HOLDS: f64 = 1e-3;

/// Which of `solids` (a merge's result taken apart) holds the whole of body
/// `b`, which the merge took in: the one whose box holds its box, or of
/// several such (or none), the one no vertex of the body lies outside of. A
/// merge only adds, so every point of the body is in the solid that holds it;
/// one that only touches it holds at most the points they share. None where
/// no solid holds it (it could not be told).
fn holder(b: &Body, solids: &[NamedShape]) -> Option<usize> {
    let (lo, hi) = box_of(&b.shape);
    let mut fits: Vec<usize> = solids
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            let (slo, shi) = grown_box(s);
            (0..3).all(|k| slo[k] <= lo[k] && hi[k] <= shi[k])
        })
        .map(|(k, _)| k)
        .collect();
    if fits.is_empty() {
        fits = (0..solids.len()).collect();
    }
    if let [one] = fits[..] {
        return Some(one);
    }
    // a few of its vertices, spread over them, are enough: a solid it is not
    // in has most of them outside
    let points = &b.shape.topology.vertices;
    let step = (points.len() / 16).max(1);
    fits.into_iter().find(|&k| {
        points.iter().step_by(step).all(|p| {
            solids[k]
                .shape
                .classify(*p, HOLDS)
                .is_ok_and(|s| s != State::Out)
        })
    })
}

/// The bodies after a merge whose result `fused` is several solids (a tool's
/// regions apart, each on a body of its own), `took` the bodies it took in in
/// the part's order, the first the one `fused` was made under: each solid the
/// body of the first of them it holds, in its place in `bodies`, with its id,
/// so its name, material, finish and what names it stay with it
/// (as a cut through several bodies
/// keeps each); a body it took into another's solid goes, as one fuse makes
/// one body of the bodies it joins; a solid holding none is as `loose` says.
/// The shapes are the fuse's own, so only which body each solid is changes.
/// None where `fused` is one solid, or a body is held by no solid (it could
/// not be told): the merge as it was, one body under the first's id.
pub(crate) fn kept_apart(
    feature: u64,
    bodies: &Bodies,
    took: &[&Body],
    fused: &NamedShape,
    loose: Loose,
) -> Result<Option<Bodies>, BuildError> {
    let Some(lead) = took.first() else {
        return Ok(None);
    };
    if fused.shape.solids() < 2 {
        return Ok(None);
    }
    let Some(solids) = solids_apart(fused)? else {
        return Ok(None);
    };
    let mut held: Vec<Option<ObjectId>> = vec![None; solids.len()];
    for b in took {
        let Some(k) = holder(b, &solids) else {
            return Ok(None);
        };
        if held[k].is_none() {
            held[k] = Some(b.id);
        }
    }
    let own = ObjectId(feature);
    // the feature's own id taken already (a mirror's second image): with the
    // first body, as before
    let loose = match loose {
        Loose::Own if bodies.get(own).is_some() => Loose::Lead,
        l => l,
    };
    let mut out = bodies.clone();
    out.0
        .retain(|b| !took.iter().any(|t| t.id == b.id) || held.contains(&Some(b.id)));
    let mut lead_solid = None;
    let mut strays: Vec<NamedShape> = vec![];
    for (s, h) in solids.into_iter().zip(held) {
        match h {
            Some(id) if id == lead.id => lead_solid = Some(s),
            Some(id) => out = out.with(id, feature, s),
            None => strays.push(s),
        }
    }
    let lead_solid = lead_solid.expect("the first body taken in is held");
    let whole = |first: Option<&NamedShape>, rest: &[NamedShape]| {
        let parts: Vec<&NamedShape> = first.into_iter().chain(rest).collect();
        match parts[..] {
            [one] => Ok(one.clone()),
            _ => crate::pattern::compound(feature, "merge.apart", &parts),
        }
    };
    match loose {
        _ if strays.is_empty() => out = out.with(lead.id, feature, lead_solid),
        Loose::Own => {
            out = out.with(lead.id, feature, lead_solid);
            out.0.push(Body {
                id: own,
                changed_by: own,
                from: None,
                shape: whole(None, &strays)?,
                sheet: None,
            });
        }
        // after the body's own solid, so the body keeps its id and they are
        // its pieces ([`each_solid_a_body`])
        Loose::Lead => out = out.with(lead.id, feature, whole(Some(&lead_solid), &strays)?),
    }
    Ok(Some(out))
}

/// What an added solid does: merged into the solid bodies it touches (the
/// first of them its new state, the others consumed, or with `merge` On each
/// solid of the result the body it holds, [`kept_apart`]), or, touching none
/// or with `merge` off, a body of its own under the feature's id.
///
/// The kernel tests every body for touching (an exact distance between
/// the two, as long as the fuse itself on detailed bodies) and then fuses;
/// here the fuse is the test: a body whose box meets the tool's is fused
/// with it, and when that merges no solid the distance decides (a tool
/// touching along an edge or at a point still merges, as the kernel's
/// MultiFuse makes one body of two solids that touch).
pub fn add_tool(
    feature: u64,
    tool: &NamedShape,
    before: &Bodies,
    merge: Merge,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    let near: Vec<&Body> = if merge != Merge::Off {
        before
            .solids()
            .filter(|b| grown_boxes_meet(tool, &b.shape))
            .collect()
    } else {
        vec![]
    };
    // the bodies it touches, the first fused with it as it goes
    let mut touched: Vec<&Body> = vec![];
    let mut first: Option<NamedShape> = None;
    for b in &near {
        if touched.is_empty() {
            let fused = boolean_unchecked(
                feature,
                Boolean::Fuse,
                "fuse",
                words::MERGE,
                &[&b.shape],
                &[tool],
                cancel,
            )?;
            let merged = fused.shape.solids() < b.shape.shape.solids() + tool.shape.solids();
            if merged || fuse_shares(&fused, &b.shape, tool) || touches(tool, &b.shape) {
                touched.push(b);
                first = Some(fused);
            }
        } else if touches(tool, &b.shape) {
            touched.push(b);
        }
    }
    let Some(head) = touched.first() else {
        let mut out = before.clone();
        out.0.push(Body {
            id: ObjectId(feature),
            changed_by: ObjectId(feature),
            from: None,
            shape: tool.clone(),
            sheet: None,
        });
        return Ok(out);
    };
    if touched.iter().any(|b| b.sheet.is_some()) {
        return Err(BuildError::new(
            words::SHEET_METAL,
            words::IT_WOULD_ADD_TO_A_SHEET,
        ));
    }
    let fused = if touched.len() == 1 {
        let named = first.expect("fused with the first it touched");
        refined(feature, "fuse.refine", &named, words::MERGE)?
    } else {
        // several: one fuse of them all, as the kernel's MultiFuse
        let mut tools: Vec<&NamedShape> = touched[1..].iter().map(|b| &b.shape).collect();
        tools.push(tool);
        boolean_named(
            feature,
            Boolean::Fuse,
            words::MERGE,
            &[&head.shape],
            &tools,
            cancel,
        )?
    };
    if merge == Merge::On
        && let Some(out) = kept_apart(feature, before, &touched, &fused, Loose::Own)?
    {
        return Ok(out);
    }
    let consumed: Vec<ObjectId> = touched[1..].iter().map(|b| b.id).collect();
    let mut out = before.with(head.id, feature, fused);
    out.0.retain(|b| !consumed.contains(&b.id));
    Ok(out)
}

/// What a cutting solid does: cut from every solid body it takes volume
/// from, each its own cut; refused when it touches none ("does not
/// intersect"). The kernel tests each body first (the volume
/// of a common, a boolean as long as the cut); here the cut is the test:
/// tried on each body whose box meets the tool's, kept where it took volume.
pub fn cut_tool(
    feature: u64,
    tool: &NamedShape,
    before: &Bodies,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    cut_again(feature, tool, before, None, cancel)
}

/// The same, `again` what the feature's last build made of each body: taken
/// where that was by this very tool and the body is the one it was.
pub(crate) fn cut_again(
    feature: u64,
    tool: &NamedShape,
    before: &Bodies,
    again: Option<&crate::kept::Again>,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    cut_with(feature, tool, before, false, again, cancel)
}

/// As [`cut_tool`], for a tool of several solids that may overlap one
/// another (a mirror's images of a hole's bores, one of them on a bore
/// already cut): its solids fused first and the bodies cut by what that
/// makes, as FreeCAD's Part::Cut cuts by a compound
/// (`cad_occt::solids::part_cut`). OCCT's boolean takes a compound
/// that overlaps itself, given as one tool, for no solid: the cut took
/// nothing and was refused as not touching the model.
pub fn cut_parts(
    feature: u64,
    tool: &NamedShape,
    before: &Bodies,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    let parts = tool.shape.solids() > 1;
    cut_with(feature, tool, before, parts, None, cancel)
}

/// Whether nothing is left of a body after a cut: no solid, or none with
/// volume (a cut that takes a whole body).
pub(crate) fn gone(cut: &NamedShape) -> bool {
    cut.shape.solids() == 0
        || (!cut.shape.surely_something() && cut.shape.volume().unwrap_or(0.0) <= 1e-9)
}

/// What a cut did to one body, when bodies are cut side by side and taken in
/// order after.
pub(crate) enum CutBody {
    /// The cut took nothing from it: it stays as it was.
    Untouched,
    /// The cut took the whole of it: it goes ([`gone`]).
    Gone,
    /// What the cut left of it, refined.
    Left(NamedShape),
}

fn cut_with(
    feature: u64,
    tool: &NamedShape,
    before: &Bodies,
    parts: bool,
    again: Option<&crate::kept::Again>,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    let again = again.filter(|a| a.is_by(tool));
    let tb = box_of(tool);
    let met: Vec<&Body> = before
        .solids()
        .filter(|b| boxes_meet(tb, box_of(&b.shape)))
        .collect();
    // each body the tool's box meets cut side by side (one after another,
    // each boolean's stages that OCCT runs on one thread left most cores
    // idle), then taken in order below, so the bodies and the first failure
    // are as one after another
    let cuts: Vec<Result<CutBody, BuildError>> = {
        use rayon::prelude::*;
        met.par_iter()
            .map(|b| {
                if let Some(cut) = again.and_then(|a| a.body(b)) {
                    return Ok(cut);
                }
                let cut = if parts {
                    let made = cad_occt::solids::part_cut(&b.shape.shape, &tool.shape, cancel)
                        .map_err(|e| {
                            occt_failure(e, words::DOES_NOT_BUILD, words::THE_CUT_COULD_NOT_BE_MADE)
                        })?;
                    name(feature, "cut", &[&b.shape, tool], made).map_err(naming_failure)?
                } else {
                    boolean_unchecked(
                        feature,
                        Boolean::Cut,
                        "cut",
                        words::CUT,
                        &[&b.shape],
                        &[tool],
                        cancel,
                    )?
                };
                if !took(tool, &b.shape, &cut, cancel) {
                    return Ok(CutBody::Untouched);
                }
                // nothing left of the body: the body goes, never an empty body
                // handed to every feature after. A cut that
                // takes a whole body is no failure:
                // what reads the body after it loses it, as after Delete Body.
                if gone(&cut) {
                    return Ok(CutBody::Gone);
                }
                refined(feature, "cut.refine", &cut, words::CUT).map(CutBody::Left)
            })
            .collect()
    };
    let mut out = before.clone();
    let mut any = false;
    for (b, cut) in met.iter().zip(cuts) {
        match cut? {
            CutBody::Untouched => {}
            CutBody::Gone => {
                any = true;
                out = out.without(&[b.id]);
            }
            CutBody::Left(cut) => {
                any = true;
                out = out.with(b.id, feature, cut);
            }
        }
    }
    if cancel.is_cancelled() {
        return Err(BuildError::cancelled());
    }
    if !any {
        return Err(BuildError::new(
            words::DOES_NOT_TOUCH,
            words::THE_CUT_DOES_NOT_TOUCH_THE_2,
        ));
    }
    Ok(out)
}
