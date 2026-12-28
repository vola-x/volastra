//! The surface tools from curves: Boundary, Fill, Knit and Projected
//! Curve, as the app's kernel builds them (`builders.build_boundary`,
//! `build_fill`, `build_knit`, `curves.build_projected`) over FreeCAD's
//! Surface::Sections, Surface::GeomFillSurface, Surface::Filling and
//! Surface::Sewing; Velar, a fill Velarium solves, is [`crate::velar`]'s.
//!
//! A Boundary or a Fill makes a surface body of its own from the curves and
//! edges it is given (a body's edges, a sketch's curves, a Projected
//! Curve's edges); a Knit sews surface bodies into one, a solid when they
//! close and it is asked; a Projected Curve makes no body: a curve in 3D,
//! its own shape (its tool), which the others take edges of. Each result is
//! named through cad-topo's wrapper from the ids of what it was made of,
//! where FreeCAD stored them with no names (FeatureFilling.cpp,
//! FeatureSections.cpp, FeatureGeomFillSurface.cpp).

use crate::bodies::{Bodies, Body, Merge, add_tool, naming_failure, occt_failure};
use crate::resolve::{Cx, Pick, Refusal, refusal, refusals};
use crate::sketch::Plane;
use crate::skinned::SkinOpts;
use cad_model::{BuildError, ObjectId};
use cad_occt::fills::{self, Constraint, FillStyle};
use cad_occt::sweeps::{LoftOptions, sub_shapes};
use cad_occt::{Cancel, Kind, OcctError, Shape};
use cad_topo::{NamedShape, name};
use cad_words::features::surface as words;
use serde::{Deserialize, Serialize};

/// How a surface meets the face beside one of its curves (the protocol's
/// `Contact`, a curvature control).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Contact {
    /// Touches it (G0).
    #[default]
    Contact,
    /// Meets it smoothly (G1).
    Tangent,
    /// Meets it with matching curvature (G2).
    Curvature,
}

impl Contact {
    /// FreeCAD's order for it (BoundaryOrder: 0 C0, 1 G1, 2 G2).
    pub fn order(self) -> u8 {
        match self {
            Contact::Contact => 0,
            Contact::Tangent => 1,
            Contact::Curvature => 2,
        }
    }
}

/// How a patch of 2 to 4 curves round its edge fills (FreeCAD's
/// GeomFillSurface's FillType).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoundaryFill {
    Stretched,
    Coons,
    #[default]
    Curved,
}

/// A curve of a boundary or an edge of a fill, and how the surface meets
/// the face beside it there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Meeting {
    /// A body's edge, a sketch's curve or a Projected Curve's edge.
    pub curve: Pick,
    #[serde(default)]
    pub contact: Contact,
    /// Said of it and the one before it in its list: one curve (`Some(true)`),
    /// two (`Some(false)`), or as they meet (`None`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joined: Option<bool>,
    /// A solid's edge has two faces beside it: the one the surface would not
    /// take of itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub other_face: bool,
}

impl Meeting {
    /// Met as `contact` says, as they meet, the face it would take of itself.
    pub fn new(curve: Pick, contact: Contact) -> Self {
        Self {
            curve,
            contact,
            joined: None,
            other_face: false,
        }
    }
}

/// Boundary-Surface (`feature.boundary`'s call): a new
/// surface body through curves in two directions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Boundary {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub first: Vec<Meeting>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub second: Vec<Meeting>,
    #[serde(default)]
    pub fill: BoundaryFill,
    /// What it builds on when it reads the part (a body's edge picked):
    /// the whole part at its place, as a join's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<ObjectId>,
    /// Velarium solves it: a new Boundary, its curves met
    /// as asked in every case; none, one saved before, as it was built.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<SkinOpts>,
    /// As a fill's ([`Fill::settled`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settled: bool,
}

/// The nearest Relax may keep to its guides, mm (`Fill::relax`).
pub const LEAST_RELAX: f64 = 1e-3;

/// Surface-Fill (`feature.velar`'s call): a patch inside a loop of edges,
/// through its guides; solved by Velarium (the Velar tool,
/// [`crate::velar`]), or, built before a call asked for it, by FreeCAD's
/// Filling, kept until edited.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fill {
    pub edges: Vec<Meeting>,
    /// Velarium solves it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub velar: bool,
    /// Curves and points inside its edges it passes through, in the order
    /// picked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<Pick>,
    /// Said of each guide and the one before it: one guide
    /// (`Some(true)`), two (`Some(false)`), or as they meet (`None`), as its
    /// edges' rows are ([`Meeting::joined`]). Empty where nothing was said, as
    /// a fill saved before. A Velar's alone: FreeCAD's Filling takes each guide
    /// as it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guide_joins: Vec<Option<bool>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<ObjectId>,
    /// A Velar built for a tool's preview (the app's transaction open,
    /// the request's scope its own): solved on at most
    /// [`crate::velar::PREVIEW_SPANS`] spans and not refitted lighter, as
    /// the kernel's `velarium.coarse` solves one, unless an edge is met in
    /// curvature; solved in full when the transaction is committed. A field of its own, so a preview's result is
    /// never taken for the full one's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preview: bool,
    /// A join across two chains' tension.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<SkinOpts>,
    /// Relax: the guides pull the fill near them rather than hold it to them,
    /// each within this many mm where they allow, its edges met exactly as
    /// ever (Velarium's `relax_within`). None, held to
    /// them. A join across two chains holds its guides as it always does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relax: Option<f64>,
    /// Which side is its front is settled where it stands square to a face
    /// beside it: that face faces neither way of the fill's,
    /// and the last digits of the sketch under it turned the fill over, a
    /// Thicken or an Offset Surface of it with it. The next edge's face says,
    /// else it faces as it was built. Every new one; one saved before keeps
    /// the front it has until it is edited.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settled: bool,
}

/// Surface-Knit (`feature.knit`'s call): surface bodies
/// joined along the edges they share into one body (they are consumed); a
/// solid when they close and `solid` asks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Knit {
    /// The bodies it knits, by their ids.
    pub bodies: Vec<ObjectId>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub solid: bool,
    /// The whole part at its place: a knit reads it always (a join).
    #[serde(default)]
    pub bases: Vec<ObjectId>,
}

/// Projected Curve, Sketch on Sketch: where the
/// curves of two sketches on planes that are not parallel, each swept
/// square to its own plane, cross. No body: a curve of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectedCurve {
    pub sketches: Vec<ObjectId>,
}

fn add_unique(v: &mut Vec<ObjectId>, id: ObjectId) {
    if !v.contains(&id) {
        v.push(id);
    }
}

fn picks_links(v: &mut Vec<ObjectId>, picks: impl IntoIterator<Item = Pick>) {
    for p in picks {
        if let Some(s) = p.links() {
            add_unique(v, s);
        }
    }
}

fn sketches_of<'a>(picks: impl IntoIterator<Item = &'a Pick>) -> Vec<ObjectId> {
    let mut v = vec![];
    for p in picks {
        if let Pick::Sketch { sketch }
        | Pick::Curve { sketch, .. }
        | Pick::SketchPoint { sketch, .. } = p
        {
            add_unique(&mut v, *sketch);
        }
    }
    v
}

impl Boundary {
    pub fn curves(&self) -> impl Iterator<Item = &Meeting> {
        self.first.iter().chain(&self.second)
    }

    /// Whether it reads the part: a body's edge picked.
    pub fn needs_part(&self) -> bool {
        self.curves()
            .any(|c| matches!(c.curve, Pick::Element { .. }))
    }

    pub fn links(&self) -> Vec<ObjectId> {
        let mut v = self.bases.clone();
        picks_links(&mut v, self.curves().map(|c| c.curve.clone()));
        v
    }

    /// The sketches it is made of (absorbed under it in the tree).
    pub fn sketches(&self) -> Vec<ObjectId> {
        sketches_of(self.curves().map(|c| &c.curve))
    }
}

impl Fill {
    pub fn needs_part(&self) -> bool {
        self.edges
            .iter()
            .map(|e| &e.curve)
            .chain(&self.guides)
            .any(|p| matches!(p, Pick::Element { .. }))
    }

    pub fn links(&self) -> Vec<ObjectId> {
        let mut v = self.bases.clone();
        picks_links(
            &mut v,
            self.edges
                .iter()
                .map(|e| e.curve.clone())
                .chain(self.guides.iter().cloned()),
        );
        v
    }

    pub fn sketches(&self) -> Vec<ObjectId> {
        sketches_of(self.edges.iter().map(|e| &e.curve).chain(&self.guides))
    }
}

impl ProjectedCurve {
    pub fn links(&self) -> Vec<ObjectId> {
        let mut v = vec![];
        for s in &self.sketches {
            add_unique(&mut v, *s);
        }
        v
    }
}

/// A curve or an edge a surface tool was given: the edge (its ids kept),
/// whether it closes on itself, and the one face beside it on its body
/// (an open surface's edge; a solid's edges have two: none).
pub(crate) struct Given {
    pub edge: NamedShape,
    pub closed: bool,
    pub face: Option<Shape>,
    /// The two faces beside a solid's edge, for a tool that takes one
    /// (`skinned::choose_faces`); it sets `face`.
    pub two: Option<(Shape, Shape)>,
}

/// A box's picks as the rows a build reads: a rim a seam splits is several
/// edges and one pick (`with_rims`).
pub(crate) struct Rows {
    pub rows: Vec<Meeting>,
    /// The pick each row came from, rising, every pick there: a refusal and what
    /// each came to go back to the panel, which knows only picks, by it.
    pub pick: Vec<usize>,
}

/// `edges` with the rest of each rim a seam splits: one of a rim's edges is
/// picked for all of it (`cad_occt::sketch::rim_of`), as the view draws it,
/// and what builds from them takes each edge of it as one of its own, one curve,
/// meeting as that pick was set. Every tool reading a box of edges reads it
/// through this, or it builds on the half the pick names while the whole is lit.
/// A piece picked as well (a feature from when the view showed them apart) stays
/// the one row it is. A curve of a 3D sketch joined to others (Freeform's Join) is read the same way: picked by any of them, all of them.
pub(crate) fn with_rims(cx: &Cx<'_>, edges: &[Meeting]) -> Rows {
    // quietly: reading the pick itself logs its verdict, once, later
    let edge_of = |m: &Meeting| {
        let Pick::Element { target } = &m.curve else {
            return None;
        };
        if target.kind() != Kind::Edge {
            return None;
        }
        let (_, at) = cx
            .as_last(target)
            .pick(cx.bodies, "pick", 0, words::THAT_EDGE, false);
        let (body, found) = at?;
        let [i] = found[..] else {
            return None;
        };
        Some((body.id, body, i))
    };
    let picked: Vec<_> = edges.iter().map(edge_of).collect();
    let mut held: Vec<_> = picked.iter().flatten().map(|(b, _, i)| (*b, *i)).collect();
    let mut rows = Vec::with_capacity(edges.len());
    let mut pick = Vec::with_capacity(edges.len());
    // a curve joined to others (Freeform's Join) is picked
    // whole by any of them, each a row of the one pick, one curve with it; a
    // curve picked apart as well stays the one row it is
    let curves: Vec<&Pick> = edges.iter().map(|m| &m.curve).collect();
    for (k, (m, at)) in edges.iter().zip(&picked).enumerate() {
        rows.push(m.clone());
        pick.push(k);
        for other in crate::resolve::joined_picks(cx, &m.curve)
            .into_iter()
            .skip(1)
        {
            if curves.contains(&&other) || rows.iter().any(|r| r.curve == other) {
                continue;
            }
            rows.push(Meeting {
                curve: other,
                contact: m.contact,
                joined: Some(true),
                other_face: m.other_face,
            });
            pick.push(k);
        }
        let Some((id, body, i)) = at else {
            continue;
        };
        for j in cad_occt::sketch::rim_of(&body.shape.shape, *i)
            .into_iter()
            .skip(1)
        {
            if held.contains(&(*id, j)) {
                continue;
            }
            held.push((*id, j));
            if let Some(reference) = cad_topo::Reference::to(&body.shape, Kind::Edge, j) {
                rows.push(Meeting {
                    curve: Pick::Element {
                        target: crate::target::Target {
                            body: *id,
                            reference,
                        },
                    },
                    contact: m.contact,
                    // one edge, cut by a seam: one curve with the piece before
                    joined: Some(true),
                    other_face: m.other_face,
                });
                pick.push(k);
            }
        }
    }
    Rows { rows, pick }
}

/// The edge a pick of a curve means (`builders._edge_refs`): a body's
/// edge as it is now, a sketch's curve as its wires hold it, a Projected
/// Curve's edge; named as `feature`'s `role` with the ids it has there.
/// Refused where it is no edge, in words true of every tool that reads one
/// (a Loft's, a Boundary's, a Velar's): its box says what to click
/// (Loft said Velar's "pick the edges around the hole").
pub(crate) fn given_edge(
    feature: u64,
    role: &str,
    cx: &Cx<'_>,
    pick: &Pick,
) -> Result<Given, Refusal> {
    let not_edge = || refusal(pick, words::THAT_IS_NOT_A_CURVE_OR);
    let named = |shape: &NamedShape, i: u32| -> Result<NamedShape, Refusal> {
        let made = sub_shapes(&shape.shape, Kind::Edge, &[i])
            .map_err(|_| refusal(pick, words::THAT_EDGE_CANNOT_BE_USED))?;
        name(feature, role, &[shape], made)
            .map_err(|_| refusal(pick, words::THAT_EDGE_CANNOT_BE_USED))
    };
    let closed = |s: &NamedShape| {
        s.topology
            .edges
            .first()
            .is_some_and(|e| e.first_vertex != 0 && e.first_vertex == e.last_vertex)
    };
    match pick {
        Pick::Element { target } if target.kind() == Kind::Edge => {
            let (body, i) = crate::resolve::element_of(cx, pick, target, words::THAT_EDGE)?;
            let edge = named(&body.shape, i)?;
            let faces = body.shape.topology.faces_of_edge(i);
            let face = match faces {
                [f] => body.shape.shape.sub_shape(Kind::Face, *f).ok(),
                _ => None,
            };
            let two = match faces {
                [a, b] => body
                    .shape
                    .shape
                    .sub_shape(Kind::Face, *a)
                    .ok()
                    .zip(body.shape.shape.sub_shape(Kind::Face, *b).ok()),
                _ => None,
            };
            Ok(Given {
                closed: closed(&edge),
                edge,
                face,
                two,
            })
        }
        Pick::Curve { sketch, tag } => {
            let Some(wires) = (cx.wires)(*sketch) else {
                return Err(refusal(pick, words::THAT_SKETCH_IS_GONE_PICK_IT));
            };
            let Some(s) = (cx.sketch)(*sketch) else {
                return Err(refusal(pick, words::THAT_SKETCH_IS_GONE_PICK_IT));
            };
            let Some(g) = s.tags.iter().position(|t| t == tag) else {
                return Err(refusal(pick, words::THAT_CURVE_IS_NO_LONGER_IN));
            };
            if s.state.geometry[g].construction {
                return Err(refusal(pick, words::A_CONSTRUCTION_CURVE_IS_FOR_REFERENCE));
            }
            // absorbed into a corner
            if s.state.geometry[g].geometry.is_dot() {
                return Err(refusal(pick, words::THAT_CURVE_IS_NO_LONGER_IN));
            }
            let id = crate::sketch::curve_edge_id(sketch.0, *tag);
            let Some(i) = wires.index_of(Kind::Edge, id) else {
                return Err(not_edge());
            };
            let edge = named(&wires, i)?;
            Ok(Given {
                closed: closed(&edge),
                edge,
                face: None,
                two: None,
            })
        }
        Pick::Curve3d {
            curve,
            edge: Some(r),
        } => {
            let Some(shape) = (cx.curves)(*curve) else {
                return Err(refusal(pick, words::THAT_CURVE_DID_NOT_BUILD_OR));
            };
            let Some(i) = cad_topo::resolve(r, &shape).one() else {
                return Err(refusal(pick, words::THAT_EDGE_IS_NO_LONGER_ON));
            };
            let edge = named(&shape, i)?;
            Ok(Given {
                closed: closed(&edge),
                edge,
                face: None,
                two: None,
            })
        }
        _ => Err(not_edge()),
    }
}

/// An edge's two ends, where its parameter starts and where it ends.
pub(crate) type Ends = ([f64; 3], [f64; 3]);

/// Edges' ends, as their parameters run.
fn ends_of(edges: &[&NamedShape]) -> Result<Vec<Ends>, BuildError> {
    let shapes: Vec<&Shape> = edges.iter().map(|e| &e.shape).collect();
    let facts = fills::edge_facts(&shapes)
        .map_err(|e| occt_failure(e, words::DOES_NOT_BUILD, words::ITS_CURVES_CANNOT_BE_READ))?;
    Ok(facts.into_iter().map(|f| (f.start, f.end)).collect())
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The kernel's `builders.chain`: edges ordered into a loop end to end
/// (order, each one's reversed flag), each running from where the one
/// before it ends; `Err` with which of its two refusals it is: the edges
/// do not meet in one loop (false), or meet but do not close (true).
pub(crate) fn chain(ends: &[Ends]) -> Result<(Vec<usize>, Vec<bool>), bool> {
    const TOLERANCE: f64 = 1e-6;
    let n = ends.len();
    if n == 0 {
        return Err(false);
    }
    let mut order = vec![0usize];
    let mut flips = vec![false];
    let mut used = vec![false; n];
    used[0] = true;
    let mut at = ends[0].1;
    while order.len() < n {
        let mut next = None;
        for j in 0..n {
            if used[j] {
                continue;
            }
            let (a, b) = ends[j];
            if dist(a, at) < TOLERANCE {
                next = Some((j, false));
                break;
            }
            if dist(b, at) < TOLERANCE {
                next = Some((j, true));
                break;
            }
        }
        let Some((j, flip)) = next else {
            return Err(false);
        };
        order.push(j);
        flips.push(flip);
        used[j] = true;
        at = if flip { ends[j].0 } else { ends[j].1 };
    }
    if dist(at, ends[0].0) > TOLERANCE {
        return Err(true);
    }
    Ok((order, flips))
}

/// Picks read, every refused one said (as `input`'s).
fn read_all<T>(
    input: &'static str,
    picks: &[&Pick],
    read: impl Fn(&Pick) -> Result<T, Refusal>,
) -> Result<Vec<T>, BuildError> {
    let mut out = vec![];
    let mut refused = vec![];
    for (k, p) in picks.iter().enumerate() {
        match read(p) {
            Ok(x) => out.push(x),
            Err(r) => refused.push((input, k, r)),
        }
    }
    if refused.is_empty() {
        Ok(out)
    } else {
        Err(refusals(&refused))
    }
}

/// Which guide does not touch which profile, where the bridge said so
/// (`occt-sweeps-guide-does-not-touch-profile`, its numbers counted from 1).
fn guide_off_profile(raw: &str) -> Option<(usize, usize)> {
    let (_, sent) = raw.split_once("cad: ")?;
    let sent: serde_json::Value = serde_json::from_str(sent.trim()).ok()?;
    if sent["id"] != "occt-sweeps-guide-does-not-touch-profile" {
        return None;
    }
    let n = |name: &str| sent["args"][name].as_u64().map(|n| n as usize);
    Some((n("guide")?, n("profile")?))
}

/// A failure of OCCT's under the kernel's sentence for it: the bridge's own
/// where it says one (by its id, `cad_occt::surfaces::said`), else
/// `fallback`. OCCT's words and the bridge's diagnostics (`cad-occt: ...`),
/// which are for a developer, are behind Details.
pub(crate) fn failure(e: OcctError, fallback: impl Into<cad_words::Text>) -> BuildError {
    let said = cad_occt::surfaces::said(&e);
    match e {
        OcctError::Cancelled => BuildError::cancelled(),
        OcctError::Failed(raw) => BuildError::new(
            words::DOES_NOT_BUILD,
            said.unwrap_or_else(|| fallback.into()),
        )
        .detail(raw),
    }
}

/// OCCT work that never asks to stop (GeomFill, the filling), run apart so
/// a stop answers at once (`crate::apart`).
fn run_apart<T: Send + 'static>(
    cancel: &Cancel,
    name: &'static str,
    work: impl FnOnce() -> cad_occt::Result<T> + Send + 'static,
) -> cad_occt::Result<T> {
    match crate::apart(cancel, name, work) {
        Some(r) => r,
        None if cancel.is_cancelled() => Err(OcctError::Cancelled),
        None => Err(OcctError::Failed(
            words::CAD_FEATURES_THE_SURFACES_THREAD_DID
                .text()
                .to_owned(),
        )),
    }
}

/// Builds a Boundary as feature `feature` (`builders.build_boundary`): one
/// direction alone, a surface through its curves (Surface::Sections); a
/// patch of 2 to 4 curves round its edge every one met by contact,
/// GeomFill's (Surface::GeomFillSurface, its fill style); two or more
/// closed curves one way and open ones across them, a basket (the
/// kernel's `features.GuidedBoundary`: a loft through the closed curves
/// along the open ones); else a Filling, the outer curves its boundary
/// (tangent or curvature where asked, to the face beside), the curves
/// between them ones it passes through. A surface body of its own.
pub fn boundary(
    feature: u64,
    b: &Boundary,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<
    (
        Bodies,
        NamedShape,
        crate::Resolved,
        Vec<crate::skinned::Met>,
    ),
    BuildError,
> {
    if let Some(opts) = b.skin {
        return crate::skinned::boundary(feature, b, opts, cx, cancel);
    }
    let before = cx.bodies;
    let curves: Vec<&Meeting> = b.curves().collect();
    if curves.len() < 2 {
        return Err(BuildError::new(
            words::TOO_FEW_CURVES,
            words::A_BOUNDARY_SURFACE_TAKES_TWO_OR,
        ));
    }
    let n1 = b.first.len();
    let picks: Vec<&Pick> = curves.iter().map(|c| &c.curve).collect();
    let found = read_all("curves", &picks, |p| {
        given_edge(feature, "boundary.curve", cx, p)
    })?;
    let verdicts = cx.take_verdicts();
    let contact: Vec<Contact> = curves.iter().map(|c| c.contact).collect();
    let shut: Vec<bool> = found.iter().map(|g| g.closed).collect();
    let one: Vec<usize> = (0..n1).collect();
    let two: Vec<usize> = (n1..curves.len()).collect();
    // closed curves one way, open ones the other: a basket (a
    // boundary of hoops and ribs)
    let hoops = [&one, &two]
        .into_iter()
        .find(|h| h.len() >= 2 && h.iter().all(|&i| shut[i]));
    // the hoops' direction first: (hoops, ribs, which way each is)
    let woven = hoops.and_then(|h| {
        let (ribs, ways) = if std::ptr::eq(h, &one) {
            (&two, (1, 2))
        } else {
            (&one, (2, 1))
        };
        (!ribs.is_empty() && !ribs.iter().any(|&i| shut[i])).then_some((h, ribs, ways))
    });
    let tool = if let Some((hoops, ribs, (hoop_way, rib_way))) = woven {
        basket(feature, &found, hoops, ribs, (hoop_way, rib_way), cancel)?
    } else if shut.iter().any(|s| *s) && !b.first.is_empty() && !b.second.is_empty() {
        return Err(BuildError::new(
            words::CLOSED_CURVES,
            words::A_CLOSED_CURVE_GOES_WITH_CLOSED,
        ));
    } else if b.first.is_empty() || b.second.is_empty() {
        // one direction: Surface::Sections through its curves in order
        let inputs: Vec<&NamedShape> = found.iter().map(|g| &g.edge).collect();
        let shapes: Vec<Shape> = inputs.iter().map(|e| e.shape.clone()).collect();
        let made = run_apart(cancel, "OCCT's loft through sections", move || {
            let s: Vec<&Shape> = shapes.iter().collect();
            fills::sections(&s)
        })
        .map_err(|e| failure(e, words::THESE_CURVES_MAKE_NO_SURFACE))?;
        name(feature, "boundary.sections", &inputs, made).map_err(naming_failure)?
    } else {
        let mut ends_at: Vec<usize> = vec![];
        for i in [0, n1 - 1, n1, curves.len() - 1] {
            if !ends_at.contains(&i) {
                ends_at.push(i);
            }
        }
        let inner: Vec<usize> = (0..curves.len()).filter(|i| !ends_at.contains(i)).collect();
        let outer: Vec<&NamedShape> = ends_at.iter().map(|&i| &found[i].edge).collect();
        let (order, flips) = chain(&ends_of(&outer)?).map_err(|_| {
            BuildError::new(words::DO_NOT_MEET, words::THE_FIRST_AND_LAST_CURVES_OF)
        })?;
        let ring: Vec<usize> = order.iter().map(|&k| ends_at[k]).collect();
        let plain = inner.is_empty() && ring.iter().all(|&i| contact[i] == Contact::Contact);
        if plain {
            let inputs: Vec<&NamedShape> = ring.iter().map(|&i| &found[i].edge).collect();
            let shapes: Vec<Shape> = inputs.iter().map(|e| e.shape.clone()).collect();
            let style = match b.fill {
                BoundaryFill::Stretched => FillStyle::Stretched,
                BoundaryFill::Coons => FillStyle::Coons,
                BoundaryFill::Curved => FillStyle::Curved,
            };
            let made = run_apart(cancel, "OCCT's boundary fill", move || {
                let s: Vec<&Shape> = shapes.iter().collect();
                fills::geomfill(&s, &flips, style)
            })
            .map_err(|e| failure(e, words::THESE_CURVES_MAKE_NO_SURFACE))?;
            name(feature, "boundary.patch", &inputs, made).map_err(naming_failure)?
        } else {
            // the outer curves the boundary, met as asked where they have
            // a face beside them; the curves between passed through
            let mut faces: Vec<Shape> = vec![];
            let mut bound = vec![];
            for &i in &ring {
                let face = if contact[i] != Contact::Contact {
                    found[i].face.clone()
                } else {
                    None
                };
                let order = if face.is_some() {
                    contact[i].order()
                } else {
                    0
                };
                let at = face.map(|f| {
                    faces.push(f);
                    (faces.len() - 1) as u32
                });
                bound.push(Constraint { face: at, order });
            }
            let loose: Vec<Constraint> = inner.iter().map(|_| Constraint::default()).collect();
            let inputs: Vec<&NamedShape> =
                ring.iter().chain(&inner).map(|&i| &found[i].edge).collect();
            let ring_shapes: Vec<Shape> =
                ring.iter().map(|&i| found[i].edge.shape.clone()).collect();
            let inner_shapes: Vec<Shape> =
                inner.iter().map(|&i| found[i].edge.shape.clone()).collect();
            let made = run_apart(cancel, "OCCT's filling", move || {
                let r: Vec<&Shape> = ring_shapes.iter().collect();
                let n: Vec<&Shape> = inner_shapes.iter().collect();
                let f: Vec<&Shape> = faces.iter().collect();
                fills::filling(&r, &bound, &n, &loose, &f, &[])
            })
            .map_err(|e| failure(e, words::THESE_CURVES_MAKE_NO_SURFACE))?;
            name(feature, "boundary.network", &inputs, made).map_err(naming_failure)?
        }
    };
    if tool.faces.is_empty() {
        return Err(BuildError::new(
            words::DOES_NOT_BUILD,
            words::THESE_CURVES_MAKE_NO_SURFACE,
        ));
    }
    let bodies = add_tool(feature, &tool, before, Merge::Off, cancel)?;
    Ok((bodies, tool, verdicts, vec![]))
}

/// A boundary of closed curves one way and open ones across them (the
/// kernel's `features.GuidedBoundary`): the plain loft's sections moved
/// onto the open curves (`loftguides.through`, the bridge's guided loft),
/// lofted as a surface. A guide that misses a hoop is refused in the
/// boundary's words.
fn basket(
    feature: u64,
    found: &[Given],
    hoops: &[usize],
    ribs: &[usize],
    (hoop_way, rib_way): (u32, u32),
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    // each closed curve a wire of its own (`Part.Wire([edge])`), as the
    // loft takes its sections
    let mut profiles: Vec<NamedShape> = vec![];
    for &i in hoops {
        let made = cad_occt::sweeps::wires(&found[i].edge.shape)
            .map_err(|e| failure(e, words::THESE_CURVES_MAKE_NO_SURFACE))?;
        profiles
            .push(name(feature, "boundary.hoop", &[&found[i].edge], made).map_err(naming_failure)?);
    }
    let profiles: Vec<&NamedShape> = profiles.iter().collect();
    let p_shapes: Vec<Shape> = profiles.iter().map(|e| e.shape.clone()).collect();
    let g_shapes: Vec<Shape> = ribs.iter().map(|&i| found[i].edge.shape.clone()).collect();
    let run = cancel.clone();
    let made = run_apart(cancel, "OCCT's loft", move || {
        let p: Vec<&Shape> = p_shapes.iter().collect();
        let g: Vec<&Shape> = g_shapes.iter().collect();
        cad_occt::sweeps::loft(
            &p,
            &g,
            LoftOptions {
                solid: false,
                ruled: false,
                closed: false,
                max_degree: 5,
            },
            None,
            &run,
        )
    })
    .map_err(|e| match e {
        OcctError::Cancelled => BuildError::cancelled(),
        OcctError::Failed(raw) => {
            // "Guide j does not touch profile i" (the bridge's, by its id and
            // numbers), in the boundary's words
            let words = guide_off_profile(&raw)
                .map(|(j, i)| words::direction_rib_way_s_curve_j(hoop_way, i, j, rib_way))
                .unwrap_or_else(|| words::THESE_CURVES_MAKE_NO_SURFACE.into());
            BuildError::new(words::DOES_NOT_BUILD, words).detail(raw)
        }
    })?;
    name(feature, "boundary.basket", &profiles, made).map_err(naming_failure)
}

/// Builds a Fill as feature `feature` with FreeCAD's Filling
/// (`builders.build_fill`): its edges in a loop end to end, each met as
/// asked where it has a face beside it (an open surface's edge; elsewhere
/// it touches), one closed curve filled by its two halves (Filling
/// cannot fill inside one closed edge); through its guide curves (met by
/// position) and points. A surface body of its own.
pub fn fill(
    feature: u64,
    f: &Fill,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, NamedShape, crate::Resolved), BuildError> {
    let before = cx.bodies;
    if f.edges.is_empty() {
        return Err(BuildError::new(
            words::NO_EDGES,
            words::PICK_THE_EDGES_AROUND_THE_HOLE,
        ));
    }
    let whole = with_rims(cx, &f.edges);
    let found = crate::skinned::read_rows(feature, "fill.edge", "edges", cx, &whole)?;
    let whole = whole.rows;
    let guides = read_guides(feature, f, cx)?;
    let verdicts = cx.take_verdicts();
    let edges: Vec<&NamedShape> = found.iter().map(|g| &g.edge).collect();
    let (order, _) = chain(&ends_of(&edges)?).map_err(|closes| {
        BuildError::new(
            words::DO_NOT_MEET,
            if closes {
                words::THE_EDGES_DO_NOT_CLOSE_PICK
            } else {
                words::THE_EDGES_MUST_MEET_END_TO
            },
        )
    })?;
    let mut faces: Vec<Shape> = vec![];
    let (bound_inputs, bound): (Vec<NamedShape>, Vec<Constraint>) = if found.len() == 1 {
        // one closed curve: FreeCAD fills its two halves, not it
        let made = fills::halves(&found[0].edge.shape)
            .map_err(|e| failure(e, words::THE_HOLE_DOES_NOT_FILL))?;
        let halves =
            name(feature, "fill.halves", &[&found[0].edge], made).map_err(naming_failure)?;
        (vec![halves], vec![Constraint::default(); 2])
    } else {
        let mut cons = vec![];
        let mut inputs = vec![];
        for &i in &order {
            let contact = whole[i].contact;
            let face = if contact != Contact::Contact {
                found[i].face.clone()
            } else {
                None
            };
            let order = if face.is_some() { contact.order() } else { 0 };
            let at = face.map(|x| {
                faces.push(x);
                (faces.len() - 1) as u32
            });
            cons.push(Constraint { face: at, order });
            inputs.push(found[i].edge.clone());
        }
        (inputs, cons)
    };
    let curves: Vec<&Guide> = guides.iter().filter(|g| g.point.is_none()).collect();
    let points: Vec<[f64; 3]> = guides.iter().filter_map(|g| g.point).collect();
    let loose: Vec<Constraint> = curves.iter().map(|_| Constraint::default()).collect();
    let loose_inputs: Vec<NamedShape> = curves.iter().filter_map(|g| g.edge.clone()).collect();
    let b_shapes: Vec<Shape> = bound_inputs.iter().map(|e| e.shape.clone()).collect();
    let l_shapes: Vec<Shape> = loose_inputs.iter().map(|e| e.shape.clone()).collect();
    let made = run_apart(cancel, "OCCT's filling", move || {
        let b: Vec<&Shape> = b_shapes.iter().collect();
        let l: Vec<&Shape> = l_shapes.iter().collect();
        let fs: Vec<&Shape> = faces.iter().collect();
        fills::filling(&b, &bound, &l, &loose, &fs, &points)
    })
    .map_err(|e| failure(e, words::THE_HOLE_DOES_NOT_FILL))?;
    let inputs: Vec<&NamedShape> = bound_inputs.iter().chain(&loose_inputs).collect();
    let tool = name(feature, "fill", &inputs, made).map_err(naming_failure)?;
    if tool.faces.is_empty() {
        return Err(BuildError::new(
            words::DOES_NOT_BUILD,
            words::THE_HOLE_DOES_NOT_FILL,
        ));
    }
    let bodies = add_tool(feature, &tool, before, Merge::Off, cancel)?;
    Ok((bodies, tool, verdicts))
}

/// A fill's guide as read (`builders._guide_refs`): a curve (its edge,
/// named) or a point (where it is).
pub(crate) struct Guide {
    pub edge: Option<NamedShape>,
    pub point: Option<[f64; 3]>,
    /// A guide of several rows run on as one (`skinned::guide_runs`): each row's curve, in order along it, and whether
    /// it runs against its own way; `edge` all of them. Empty for one row.
    pub run: Vec<(Shape, bool)>,
}

/// A fill's guides, in the order given, each a curve
/// (an edge, a sketch's curve, a Projected Curve's edge) or a point (a
/// vertex, a sketch's point); refused where neither, or one of its edges.
pub(crate) fn read_guides(feature: u64, f: &Fill, cx: &Cx<'_>) -> Result<Vec<Guide>, BuildError> {
    let picks: Vec<&Pick> = f.guides.iter().collect();
    read_all("guides", &picks, |p| {
        if f.edges.iter().any(|e| &e.curve == p) {
            return Err(refusal(p, words::A_GUIDE_CANNOT_BE_ONE_OF));
        }
        match p {
            Pick::Element { target } if target.kind() == Kind::Vertex => Ok(Guide {
                edge: None,
                point: Some(crate::resolve::point_of(cx, p)?),
                run: vec![],
            }),
            Pick::SketchPoint { .. } => Ok(Guide {
                edge: None,
                point: Some(crate::resolve::point_of(cx, p)?),
                run: vec![],
            }),
            Pick::Element { target } if target.kind() == Kind::Edge => Ok(Guide {
                edge: Some(given_edge(feature, "fill.guide", cx, p)?.edge),
                point: None,
                run: vec![],
            }),
            Pick::Curve { .. } => Ok(Guide {
                edge: Some(guide_curve(feature, cx, p)?),
                point: None,
                run: vec![],
            }),
            Pick::Curve3d { edge: Some(_), .. } => Ok(Guide {
                edge: Some(given_edge(feature, "fill.guide", cx, p)?.edge),
                point: None,
                run: vec![],
            }),
            _ => Err(refusal(p, words::A_GUIDE_IS_A_CURVE_OR)),
        }
    })
}

/// A sketch's curve as a guide: one curve joined to others (Freeform's Join) all of them, their edges end to end as one guide, refused
/// where they no longer run end to end; any other as [`given_edge`] reads it.
fn guide_curve(feature: u64, cx: &Cx<'_>, pick: &Pick) -> Result<NamedShape, Refusal> {
    if let Pick::Curve { sketch, tag } = pick
        && let Some(s) = (cx.sketch)(*sketch)
        && crate::resolve::joined_tags_of(&s, *tag).len() > 1
    {
        let Some(wires) = (cx.wires)(*sketch) else {
            return Err(refusal(pick, words::THAT_SKETCH_IS_GONE_PICK_IT));
        };
        let edges = crate::resolve::joined_edges(&s, *sketch, *tag, &wires);
        let cannot = |_: OcctError| refusal(pick, words::THAT_CURVE_CANNOT_BE_USED);
        let made = sub_shapes(&wires.shape, Kind::Edge, &edges).map_err(cannot)?;
        let named = name(feature, "fill.guide", &[&wires], made)
            .map_err(|_| refusal(pick, words::THAT_CURVE_CANNOT_BE_USED))?;
        if !crate::skinned::one_chain(&named.shape) {
            return Err(refusal(pick, JOINED_APART));
        }
        return Ok(named);
    }
    Ok(given_edge(feature, "fill.guide", cx, pick)?.edge)
}

/// A joined curve whose curves were moved apart since.
pub(crate) const JOINED_APART: cad_words::Msg = words::ITS_JOINED_CURVES_NO_LONGER_MEET;

/// Builds a Knit as feature `feature` (`builders.build_knit`): its bodies
/// sewn (Surface::Sewing at FreeCAD's tolerance) into one body of its own,
/// the bodies it knits consumed; with `solid`, a solid of each closed
/// shell (the kernel's `features.Solid`, refined), refused where none
/// closes. With `sets`, each set of them is sewn by itself, and stays apart from
/// the others ([`crate::saved_ids::SEWN_APART`]).
pub fn knit(
    feature: u64,
    k: &Knit,
    before: &Bodies,
    sets: Option<&[Vec<usize>]>,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    let mut picked: Vec<&Body> = vec![];
    for b in &k.bodies {
        let Some(body) = before.get(*b) else {
            return Err(BuildError::new(
                words::MISSING_GEOMETRY,
                words::SOMETHING_IT_WAS_GIVEN_IS_GONE,
            ));
        };
        if !picked.iter().any(|p| p.id == body.id) {
            picked.push(body);
        }
    }
    if picked.is_empty() {
        return Err(BuildError::new(
            words::NO_SURFACES,
            words::PICK_THE_SURFACES_TO_KNIT,
        ));
    }
    let sewn = |inputs: &[&NamedShape]| -> Result<NamedShape, BuildError> {
        let shapes: Vec<&Shape> = inputs.iter().map(|s| &s.shape).collect();
        let made = fills::sew(&shapes, SEWN, cancel)
            .map_err(|e| failure(e, words::THESE_SURFACES_DO_NOT_KNIT))?;
        let made = sewn_within(&shapes, made, cancel)?;
        name(feature, "knit", inputs, made).map_err(naming_failure)
    };
    let inputs: Vec<&NamedShape> = picked.iter().map(|b| &b.shape).collect();
    // only sets that hold each of them once: what it knits is what it was
    let sets = sets.filter(|sets| {
        let mut all: Vec<usize> = sets.concat();
        all.sort_unstable();
        all.into_iter().eq(0..inputs.len())
    });
    let mut tool = match sets {
        Some(sets) => {
            let each = (sets.iter())
                .map(|set| sewn(&set.iter().map(|i| inputs[*i]).collect::<Vec<_>>()))
                .collect::<Result<Vec<_>, _>>()?;
            let each: Vec<&NamedShape> = each.iter().collect();
            crate::pattern::compound(feature, "knit.apart", &each)?
        }
        None => sewn(&inputs)?,
    };
    if k.solid {
        // refined as the kernel's removeSplitter refines its solid
        // (FreeCAD's FaceUniter: faces on one surface merged, no conic
        // edge or seam fused), and not checked after, as features.Solid
        // does not check it; the shell refined before it is made a solid,
        // so the solid is oriented once and made forward (a solid left
        // reversed fillets inside out), where refining the
        // solid would orient it again
        let made = fills::knit_refine(&tool.shape)
            .map_err(|e| failure(e, words::THESE_SURFACES_DO_NOT_KNIT))?;
        // nothing merged: the sewn shape itself, named already
        let refined = if made.shape.is_same(&tool.shape) {
            tool
        } else {
            name(feature, "knit.refine", &[&tool], made).map_err(naming_failure)?
        };
        let made = fills::closed_solids(&refined.shape)
            .map_err(|e| failure(e, words::THESE_SURFACES_DO_NOT_CLOSE_A))?;
        tool = name(feature, "knit.solid", &[&refined], made).map_err(naming_failure)?;
    }
    let consumed: Vec<ObjectId> = picked.iter().map(|b| b.id).collect();
    let mut out = before.clone();
    out.0.retain(|b| !consumed.contains(&b.id));
    out.0.push(Body {
        id: ObjectId(feature),
        changed_by: ObjectId(feature),
        // it looks as the first surface it knitted, as in Free mode, where
        // it takes over that one's row
        from: Some(picked[0].id),
        shape: tool,
        sheet: None,
    });
    Ok(out)
}

/// How close edges sewn into one are (mm; OCCT's confusion, the kernel's).
const SEWN: f64 = 1e-7;

/// The furthest apart edges are sewn for the surfaces' own tolerances (mm).
const SEWN_AT_MOST: f64 = 1e-4;

/// `made`, `shapes` sewn, or what they come to sewn within their own
/// tolerances where that closes more of it: a surface fitted to the
/// edge of another (a Velar's, a Boundary's) has an edge of its own along it,
/// within its tolerance of it, a hundred times [`SEWN`], and two such on one
/// edge stayed apart.
fn sewn_within(
    shapes: &[&Shape],
    made: cad_occt::Operation,
    cancel: &Cancel,
) -> Result<cad_occt::Operation, BuildError> {
    let open = |s: &Shape| fills::knit_open_edges(s).map_or(usize::MAX, |e| e.len());
    let before = open(&made.shape);
    let within = shapes
        .iter()
        .map(|s| cad_occt::solids::max_tolerance(s))
        .fold(0.0, f64::max)
        .min(SEWN_AT_MOST);
    if before == 0 || within <= SEWN {
        return Ok(made);
    }
    let Ok(again) = fills::sew(shapes, within, cancel) else {
        if cancel.is_cancelled() {
            return Err(BuildError::cancelled());
        }
        return Ok(made);
    };
    let faces = |s: &Shape| s.count(Kind::Face);
    let closes = open(&again.shape) < before
        && faces(&again.shape) == faces(&made.shape)
        && again.shape.is_valid().unwrap_or(false);
    Ok(if closes { again } else { made })
}

/// A knit's open edges, where its surfaces do not meet (each edge of the
/// sewn shape with one face beside it, not a seam): what the app draws
/// while it runs, and how it says whether it can be a solid
/// (`builders.knit_open_edges`). 1-based edges of `shape`.
pub fn open_edges(shape: &NamedShape) -> Vec<u32> {
    fills::knit_open_edges(&shape.shape).unwrap_or_default()
}

/// How sharp a corner a run along a sheet's open edges goes round where it is not
/// closing a loop, degrees: a wall's rim bends, its end is another side of it.
const RUN_TURN: f64 = 45.0;

/// The run of edges edge `start` (1-based) of `shape` stands for, in order along
/// it (`shape.edge_run`), from each end on while exactly one edge carries on. A
/// solid's edge along the one tangent to it. An open edge along the open edges
/// meeting it: all the way round where that closes a loop the sheet has another
/// of (a tube's rim, a hole), for that is one thing whatever its corners; else
/// round corners up to [`RUN_TURN`], for the one loop of a sheet is all its sides.
/// A fork, a choice of none or of several, ends it.
pub fn edge_run(shape: &NamedShape, start: u32) -> Vec<u32> {
    edge_run_as(shape, start, Run::Usual)
}

/// Which run of edges a click stands for (`shape.edge_run`'s `mode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Run {
    /// [`edge_run`]'s: a solid's edge along the tangent ones, an open edge
    /// along the open ones (Alt and a click in a box of curves).
    #[default]
    Usual,
    /// Freeform's ⌘ and a click:
    /// along the edges tangent to it, open or not, from each end on while
    /// exactly one carries on smoothly.
    Tangent,
    /// ⌘ and a click again: that, and every open edge joined to it through
    /// open edges, whatever corners they turn (a hole's or a sheet's whole
    /// rim); a solid's edge, the tangent run alone.
    Open,
}

/// The run of edges edge `start` of `shape` stands for, as `mode` says.
pub fn edge_run_as(shape: &NamedShape, start: u32, mode: Run) -> Vec<u32> {
    use glam::DVec3;
    let t = &shape.topology;
    if start == 0 || start as usize > t.edges.len() {
        return vec![];
    }
    let seams: std::collections::HashSet<u32> = if t.faces.iter().all(|f| f.surface == 0) {
        Default::default()
    } else {
        cad_occt::sketch::seam_edges(&shape.shape)
            .unwrap_or_default()
            .into_iter()
            .collect()
    };
    let open = |e: u32| t.faces_of_edge(e).len() <= 1 && !seams.contains(&e);
    // the way it leaves vertex `v`
    let way_from = |e: u32, v: u32| -> Option<DVec3> {
        // the new runs read the way out close to the vertex, so a tightly
        // curved edge's chord does not read as a corner
        let samples = if mode == Run::Usual { 24 } else { 400 };
        let points = cad_occt::sweeps::edge_discretized(&shape.shape, e, samples).ok()?;
        let (first, last) = (points.first()?, points.last()?);
        let at = DVec3::from_array(*t.vertices.get((v as usize).checked_sub(1)?)?);
        let near_first =
            at.distance(DVec3::from_array(*first)) <= at.distance(DVec3::from_array(*last));
        let n = points.len();
        let (a, b) = if near_first {
            (points[0], *points.get(1)?)
        } else {
            (points[n - 1], points[n - 2])
        };
        Some((DVec3::from_array(b) - DVec3::from_array(a)).normalize_or_zero())
    };
    let turn = |e: u32, o: u32, v: u32| -> Option<f64> {
        Some(way_from(o, v)?.angle_between(-way_from(e, v)?).to_degrees())
    };
    // the one edge carrying on from `e` at `v`, if there is exactly one
    let next = |e: u32, v: u32, limit: f64| -> Option<u32> {
        let mut others: Vec<u32> = t
            .edges_of_vertex(v)
            .iter()
            .copied()
            .filter(|o| *o != e && !seams.contains(o))
            .collect();
        others.sort_unstable();
        others.dedup();
        let of_kind: Vec<u32> = if open(e) && mode == Run::Usual {
            others.into_iter().filter(|o| open(*o)).collect()
        } else {
            others
                .into_iter()
                .filter(|o| turn(e, *o, v).is_some_and(|d| d <= crate::skinned::CORNER))
                .collect()
        };
        match of_kind.as_slice() {
            [one] if turn(e, *one, v).is_some_and(|d| d <= limit) => Some(*one),
            _ => None,
        }
    };
    let far_end = |e: u32, v: u32| {
        let info = &t.edges[e as usize - 1];
        if info.first_vertex == v {
            info.last_vertex
        } else {
            info.first_vertex
        }
    };
    let info = &t.edges[start as usize - 1];
    if info.first_vertex == 0 || info.first_vertex == info.last_vertex {
        return vec![start];
    }
    // on from `start` to its end, then back from its start; whether it came round
    let walk = |limit: f64| -> (Vec<u32>, bool) {
        let mut run = vec![start];
        let (mut e, mut v) = (start, info.last_vertex);
        while let Some(n) = next(e, v, limit) {
            if run.contains(&n) {
                return (run, true);
            }
            run.push(n);
            v = far_end(n, v);
            e = n;
        }
        let (mut e, mut v) = (start, info.first_vertex);
        while let Some(n) = next(e, v, limit) {
            if run.contains(&n) {
                break;
            }
            run.insert(0, n);
            v = far_end(n, v);
            e = n;
        }
        (run, false)
    };
    match mode {
        Run::Usual => {}
        Run::Tangent => return walk(180.0).0,
        Run::Open => {
            // the tangent run, then every open edge reached through open
            // edges from an open one of it
            let mut run = walk(180.0).0;
            let mut todo: Vec<u32> = run.iter().copied().filter(|e| open(*e)).collect();
            while let Some(e) = todo.pop() {
                let info = &t.edges[e as usize - 1];
                for v in [info.first_vertex, info.last_vertex] {
                    if v == 0 {
                        continue;
                    }
                    for o in t.edges_of_vertex(v).iter().copied() {
                        if open(o) && !run.contains(&o) {
                            run.push(o);
                            todo.push(o);
                        }
                    }
                }
            }
            return run;
        }
    }
    if open(start) {
        let (all, closed) = walk(180.0);
        let another_loop = (1..=t.edges.len() as u32).any(|e| open(e) && !all.contains(&e));
        if closed && another_loop {
            return all;
        }
        return walk(RUN_TURN).0;
    }
    walk(180.0).0
}

/// Builds a Projected Curve as feature `feature` (`curves.build_projected`,
/// `features.projected`): the two sketches' curves, each swept square to
/// its plane (`planes`), crossed; refused in the kernel's words where the
/// planes are parallel or the curves do not cross.
pub fn projected(
    feature: u64,
    p: &ProjectedCurve,
    sketches: &[(Plane, Option<NamedShape>)],
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    if p.sketches.len() != 2 || sketches.len() != 2 {
        return Err(BuildError::new(
            words::TWO_SKETCHES,
            words::A_PROJECTED_CURVE_TAKES_TWO_SKETCHES,
        ));
    }
    if p.sketches[0] == p.sketches[1] {
        return Err(BuildError::new(
            words::TWO_SKETCHES,
            words::A_PROJECTED_CURVE_TAKES_TWO_DIFFERENT,
        ));
    }
    let mut wires = vec![];
    for (k, (_, w)) in sketches.iter().enumerate() {
        match w {
            Some(w) if !w.edges.is_empty() => wires.push(w),
            _ => {
                return Err(BuildError::new(
                    words::NO_CURVES,
                    if k == 0 {
                        words::ITS_FIRST_SKETCH_HAS_NO_CURVES
                    } else {
                        words::ITS_SECOND_SKETCH_HAS_NO_CURVES
                    },
                ));
            }
        }
    }
    let made = fills::projected(
        &wires[0].shape,
        sketches[0].0.normal,
        &wires[1].shape,
        sketches[1].0.normal,
        cancel,
    )
    .map_err(|e| failure(e, words::THE_TWO_SKETCHES_CURVES_DO_NOT))?;
    let curve = name(feature, "projected", &[wires[0], wires[1]], made).map_err(naming_failure)?;
    if curve.edges.is_empty() {
        return Err(BuildError::new(
            words::DOES_NOT_BUILD,
            words::THE_SKETCHES_CURVES_DO_NOT_CROSS,
        ));
    }
    Ok(curve)
}
