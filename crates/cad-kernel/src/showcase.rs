//! The showcase part: one part that uses every modelling feature the app
//! supports, built through the protocol exactly as the app would. The app
//! opens it at start-up (when the kernel builds solids) and on
//! `file.showcase`; the visual test `tests/visual/showcase.json` and the
//! real-kernel test look at it. **Every new feature finds its way in here**,
//! so the part grows, and probably gets odd, with the app.
//!
//! What it shows, in order:
//!
//! 1. Sketch on the Top Plane: lines and a tangent arc, coincident,
//!    horizontal, vertical, parallel, end-to-end tangent, point on the
//!    horizontal axis,
//!    radius, length, horizontal distance from the origin and a driven
//!    (reference) dimension; fully defined. Boss-Extrude, blind.
//! 2. Sketch on the plate's top face with Project Geometry: a rectangle with
//!    perpendicular and parallel relations dimensioned to the projected
//!    edges. Cut-Extrude, blind, by dragging into the material (auto).
//! 3. Sketch on the Top Plane: two circles, a construction line between
//!    their centres with a point at its midpoint, diameter, radius, a
//!    horizontal distance and a distance from the plate's long edge
//!    underneath (the edge linked, as Automode Dimension does);
//!    the big circle's centre snapped to the centre of the plate's round
//!    end underneath (projected and made coincident, as drawing does).
//!    Cut-Extrude, through all, from one picked region.
//! 4. Sketch on the Front Plane: a triangle with an angle dimension.
//!    Boss-Extrude, mid-plane.
//! 5. Fillet on the plate's two right-hand vertical edges.
//! 6. Chamfer on the top edge of the through hole.
//! 7. Sketch on the plate's top face: a rectangle with a square drawn in
//!    its corner, their sides along each other. Boss-Extrude of the L the
//!    square leaves, a region bounded by parts of curves.
//! 8. Sketch on the Front Plane: a stepped half profile against a
//!    centerline, fully defined. Revolve, a whole turn about the
//!    centerline: a knob standing on the plate.
//! 9. Shell, the bottom face opened, 2 mm walls inward: the plate a
//!    moulded cover, its hole a tube and its pocket a boss inside.
//! 10. Sketch on the cover's top: a point dimensioned from its origin.
//!     Hole Wizard: an M3 countersink for a flat head screw at it, through
//!     all.
//! 11. Axis: the hole's, from its chamfer's circle.
//!     Circular Pattern of the countersink about it: five 60° apart round
//!     the cover's round end, the fifth, which would cut into the step
//!     (its draft then fails), left out (Instances to Skip): four over the half turn.
//!     Point: the knob's top's centre.
//! 12. Linear Pattern of the rib along the cover's right-hand edge: three,
//!     9 mm apart; Mirror of the pattern about the Front Plane: five ribs,
//!     the pattern's copies copied.
//! 13. A carrying handle: a circle on the cover's top, Swept along a path
//!     of three lines (up, across, down) on a plane 19 mm behind the Front
//!     Plane, its corners mitred.
//! 14. Draft on the L-shaped step's six sides, 5° about the cover's top
//!     face: a moulded boss.
//! 15. Finger recesses under the handle: a bar on a plane
//!     1 mm under the top, Boss-Extruded with Merge result off (a body of
//!     its own); Cut by a cutting surface in the Right Plane (a line on
//!     the Top Plane, Surface-Extruded up, once Split),
//!     both pieces kept, which a Delete Body then takes
//!     out of the part, its work done (Delete
//!     Body); the bar's right half Moved 4 mm further right,
//!     each way Move/Copy Bodies moves: turned end for end
//!     about Z through its corner on the web (Rotate), brought back
//!     beside the left half by one corner to another (Point to point),
//!     slid 10 mm along the X axis (Along), and 10 mm more by ΔX
//!     (Translate); both halves Subtracted from the cover (Combine): two
//!     recesses 1 mm deep with a web between.
//! 16. A groove along the cover's front, a Cut-Sweep: a circle on a plane
//!     square to a line on the top face.
//! 17. A dimple in the top, a Cut-Loft from a rectangle on the face to a
//!     circle on a plane 1.5 mm under it.
//! 18. A ring groove round the knob's stem, a Cut-Revolve of a small
//!     rectangle about the knob's centerline.
//! 19. A sleeve round the knob's stem, a Surface-Revolve of one line; and
//!     a ramp in the pocket, a Surface-Sweep of a 10 mm line down a
//!     quarter circle: two surface bodies, inside the part's bounds. The
//!     ramp's path is a Projected Curve of the quarter circle and a line
//!     under it on Top, hidden.
//! 20. The sleeve cut open at the front: a Cut by a
//!     sketch, a line through its axis on the Top Plane swept up through
//!     it, its front half deleted by a point on it.
//! 21. A dome in the hollow, seen from below: a band of
//!     a ball from its equator to 45° up, a Surface-Revolve of an arc on
//!     the Right Plane, its top closed by Velar (a fill solved by
//!     Velarium) tangent to it and through a guide point at the ball's
//!     top: the ball's cap again.
//! 22. A post from the cover's top up to the handle's crossbar,
//!     Boss-Extruded Up To Next (its end shaped by the bar's round
//!     underside) and drafted 2° in.
//! 23. A collar on the knob's top, a thin Revolve: one
//!     line on the Front Plane turned about the knob's centerline as a
//!     wall 0.8 mm thick, half each side of it.
//! 24. A 3D Sketch over the cover: a spline starting on the
//!     cover's top, held to it, up over the hole; a 3 Point Arc on from its end,
//!     tangent to it, its plane its own; a dimension read on the Top Plane; a line
//!     apart from them. The app's engine only.
//! 25. A Bridge Curve across the gap from the arc to the line:
//!     tangent to each, a little fuller at the arc's end.
//! 26. A sheet metal enclosure behind the cover, at half size (`showcase_sheet.rs`): Base Flange, Edge Flange on all four sides with their
//!     corners, a Hem, a partial Edge Flange with its reliefs, Normal Cuts on the base and
//!     every wall, Break Corner, Corner Relief and Bend Notch. The app's engine only.
//! 27. A line down the ramp's middle: Split Surface by a line on
//!     the Top Plane that stops short of the ramp's ends, Extend curves on, swept
//!     up through the ramp and carried on straight to both its ends: the ramp's
//!     face in two lanes, the ramp still one surface. The app's engine only.
//! 28. A block in front of the plate, scaled (Scale): a 6 mm cube Boss-Extruded apart, Scaled 1.5 times about its
//!     centroid (a 9 mm cube about the same centre), then twice as tall about
//!     its lower front corner, Uniform off (X 1, Y 1, Z 2). The app's engine
//!     only.
//! 29. A bar in front of the plate, its Cut and its Combine copied: a circle Cut through it, the disc
//!     deleted, Linear Patterned along X and that Mirrored about the Right
//!     Plane (the pattern's copy copied), three holes; a peg Boss-Extruded
//!     apart, Added to it by a Combine, and that Linear Patterned, two pegs.
//!     The app's engine only.
//!
//! Engine-agnostic but for 24 to 29: faces and edges are found from the tessellation by
//! where they are, never by an engine's numbering.

use crate::{KernelClient, KernelError};
use cad_core::document::DocumentState;
use cad_core::ids::{DocId, ElementName, ObjectName};
use cad_protocol::attachments::TessellatedShape;
use cad_protocol::methods::{feature, shape, sketch};
use cad_protocol::sketch::{
    ConstraintKind, GeoId, GeoRef, Geometry, Point2, PointPos, SketchOp, SketchState, SolveStatus,
    pending_external, pending_geo,
};
use std::f64::consts::PI;
use thiserror::Error;

/// The assembly showcase, built on these parts' builder.
#[path = "showcase_assembly.rs"]
pub mod assembly;

/// The sheet metal enclosure, built on these parts' builder.
#[path = "showcase_sheet.rs"]
pub mod sheet;

/// The Velarium showcase, built on these parts' builder.
#[path = "showcase_velarium.rs"]
pub mod velarium;

/// How big the enclosure stands behind the showcase part, and where its low corner is:
/// far enough back that it lying flat clears the cover, and behind it from the side
/// the view starts, so it hides nothing to click.
const ENCLOSURE_SCALE: f64 = 0.5;
const ENCLOSURE_AT: [f64; 2] = [-50.0, 55.0];

/// The document's label, and so its tab's.
pub const LABEL: &str = "Showcase";

#[derive(Debug, Error)]
#[error("showcase stopped at {step}: {message}")]
pub struct ShowcaseError {
    /// The document as far as it got, to show anyway.
    pub doc: Option<DocId>,
    pub step: &'static str,
    pub message: String,
}

/// A reference plane `offset` from `base`, as its call says it.
fn offset_plane_call(base: ObjectName, offset: f64) -> feature::ToolCall {
    feature::ToolCall::of(&cad_tools::REF_PLANE)
        .with_choice("plane_method", "offset")
        .with_picks("refs", [feature::PickRef::whole(base)])
        .with_param("offset", offset)
}

/// A revolve's call: `sketch` whole, turned a whole turn about its curve
/// `axis` (adding or cutting as it builds, unless told).
pub(crate) fn revolve_call(sketch: ObjectName, axis: &str) -> feature::ToolCall {
    feature::ToolCall::of(&cad_tools::REVOLVE)
        .with_picks("profile", [feature::PickRef::whole(sketch.clone())])
        .with_picks("axis", [feature::PickRef::of(sketch, axis)])
        .with_param("angle", 360.0)
}

/// How a surface meets the face beside one of its curves or edges, as a
/// row's choice says it (`contact`, `tangent`, `curvature`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Meets {
    Contact,
    Tangent,
    Curvature,
}

/// A curve row as a call's pick, meeting as `contact` says (Contact said
/// not at all).
pub(crate) fn row(curve: &feature::ElementRef, contact: Meets) -> feature::PickRef {
    feature::PickRef {
        choice: match contact {
            Meets::Contact => None,
            Meets::Tangent => Some("tangent".into()),
            Meets::Curvature => Some("curvature".into()),
        },
        ..feature::PickRef::from(curve)
    }
}

/// A Boundary Surface's call: its curve rows in two directions (Velarium's
/// surface).
pub(crate) fn boundary_call(
    first: &[feature::PickRef],
    second: &[feature::PickRef],
) -> feature::ToolCall {
    feature::ToolCall::of(&cad_tools::BOUNDARY)
        .with_picks("first", first.iter().cloned())
        .with_picks("second", second.iter().cloned())
}

/// A Velar's call: `edges` round the hole, each meeting the face beside it
/// as `contact` says, passing through `guides` (curves and points).
pub(crate) fn velar_call(
    edges: &[feature::ElementRef],
    contact: Meets,
    guides: &[feature::ElementRef],
) -> feature::ToolCall {
    let rows: Vec<(feature::ElementRef, Meets)> =
        edges.iter().map(|e| (e.clone(), contact)).collect();
    velar_rows_call(&rows, guides)
}

/// A Velar's call: each edge meeting the face beside it as its own row
/// says, passing through `guides`.
pub(crate) fn velar_rows_call(
    rows: &[(feature::ElementRef, Meets)],
    guides: &[feature::ElementRef],
) -> feature::ToolCall {
    feature::ToolCall::of(&cad_tools::VELAR)
        .with_picks("edges", rows.iter().map(|(e, contact)| row(e, *contact)))
        .with_picks("guides", guides.iter().map(feature::PickRef::from))
}

/// A loft's call through its sections' picks, in order: a sketch whole, a
/// curve row (a solid, adding or cutting as it builds, unless told).
pub(crate) fn loft_call(profiles: &[feature::PickRef]) -> feature::ToolCall {
    feature::ToolCall::of(&cad_tools::LOFT).with_picks("profiles", profiles.iter().cloned())
}

/// A sweep's call: `profile` whole, swept along `path` (a sketch whole, an
/// edge).
fn sweep_call(profile: ObjectName, path: feature::PickRef) -> feature::ToolCall {
    feature::ToolCall::of(&cad_tools::SWEEP)
        .with_picks("profile", [feature::PickRef::whole(profile)])
        .with_picks("path", [path])
}

/// A fillet's call: `edges` rounded by `radius` mm.
fn fillet_call(edges: Vec<feature::ElementRef>, radius: f64) -> feature::ToolCall {
    feature::ToolCall::of(&cad_tools::FILLET)
        .with_picks("edges", edges.iter().map(feature::PickRef::from))
        .with_choice("type", "fillet")
        .with_param("radius", radius)
}

/// A chamfer's call: `edges` bevelled `size` mm, alike each side.
fn chamfer_call(edges: Vec<feature::ElementRef>, size: f64) -> feature::ToolCall {
    feature::ToolCall::of(&cad_tools::FILLET)
        .with_picks("edges", edges.iter().map(feature::PickRef::from))
        .with_choice("type", "chamfer")
        .with_choice("chamfer_type", "equal")
        .with_param("size", size)
}

/// A Cut's call: `body` cut by `tool` (a sketch, a plane, a surface by its
/// object), the pieces holding `delete` deleted.
fn cut_call(tool: ObjectName, body: &ObjectName, delete: &[[f64; 3]]) -> feature::ToolCall {
    feature::ToolCall::of(&cad_tools::CUT)
        .with_choice("mode", "standard")
        .with_picks("tool", [feature::PickRef::whole(tool)])
        .with_picks("bodies", [feature::PickRef::whole(body.clone())])
        .with_picks(
            "pieces",
            delete.iter().map(|p| feature::PickRef {
                at: Some(*p),
                ..feature::PickRef::of(ObjectName(String::new()), "Piece")
            }),
        )
}

/// Builds the showcase in a new document and returns its tree.
pub async fn build(k: &KernelClient) -> Result<DocumentState, ShowcaseError> {
    build_steps(k, true).await
}

/// The showcase as either engine builds it, without the steps only
/// the app's engine takes (the 3D sketch, the bridge curve, the sheet
/// metal enclosure): the same part on both, for what is recorded on one
/// and played on another (the mock's drawing recording,
/// `examples/drawing_fixture.rs`).
pub async fn build_shared(k: &KernelClient) -> Result<DocumentState, ShowcaseError> {
    build_steps(k, false).await
}

async fn build_steps(k: &KernelClient, all: bool) -> Result<DocumentState, ShowcaseError> {
    let info = k
        .doc_new(LABEL, true)
        .await
        .map_err(|e| fail(None, "New Part", e))?;
    let doc = info.id;
    let mut b = Builder {
        k,
        doc,
        part: ObjectName::from(""),
        step: "New Part",
        all,
    };
    b.run().await.map_err(|message| ShowcaseError {
        doc: Some(doc),
        step: b.step,
        message,
    })?;
    k.doc_tree(doc)
        .await
        .map_err(|e| fail(Some(doc), "the tree", e))
}

/// How coarsely the builder tessellates to find faces and edges by place:
/// an edge's points lie on it, a flat face's centre is its own, however
/// coarse, and a fine tessellation of the flying wing took a second a
/// look.
const LOOKUP_MM: f64 = 2.0;

/// The surface showcase's label.
pub const SURFACES_LABEL: &str = "Surface Showcase";

/// Builds the surface showcase (a flying wing: "make it awesome, it's a
/// showcase"): a V wing on real sections, its winglets and elevons, a
/// pod with a camera under a clear canopy, a pusher motor and propeller;
/// every surface tool, lofts, the sketch tools that work across sketches
/// and the model, and bodies in materials of their own, through the
/// protocol as the app would.
///
/// 1. The wing: a reflexed section, two Beziers, on the Right Plane and
///    on Plane1 and Plane2 at the tips; Loft, ruled, through the three:
///    straight leading and trailing edges swept back into a V.
/// 2. The elevons' bays, Cut-Extruded mid-plane out of the trailing edge
///    from one sketch on the Top Plane; each elevon a ruled Loft between
///    two planes of the section's aft part, a hinge gap ahead of it, its
///    ends on the bay's sides: Merge result off, a body of its own.
/// 3. The winglets: a Loft each from a copy of the tip's section on it,
///    curling up through sections on two planes above; Merge result off.
/// 4. What the pod holds: the pitot tube, Boss-Extruded from the nose's
///    station; the camera, a rounded box and its lens, the lens's cover
///    glass its front face offset (Offset Surface), a millimetre wider
///    (Extend Surface, Linear) and thickened; the GPS puck, its
///    top filleted; the battery, a rounded box under the GPS and over the
///    wing's root, placed along the pod for a 10% static margin; the motor on the tail's station, chamfered; the
///    spinner on the motor's face, apart (Merge result off), its end
///    filleted, and two twisted blades lofted into it, through three
///    sections each (merged into it).
/// 5. The pod: Surface-Loft through six stations of two half ellipses
///    each; its ends flat Surface-Fills; Surface-Knit into a solid; the
///    flat nose taken out and filled again tangent to the skin (Delete
///    Face, Fill); the tail's edge filleted.
/// 6. The canopy: its rim on a plane inside the pod, four arcs of an
///    ellipse; a Bezier spine on the Right Plane, its control points
///    shown, its ends pierced to the rim. Boundary-Surface through the
///    network over the rim: its sides and the spine one way, its front and
///    back across (two arches across it too run away in Velarium, which
///    every Boundary a call makes is), its base filled,
///    knitted into a solid (what it holds is inside it: Flow weighs it
///    only).
/// 7. Each body named and given a material and finish; what a bought
///    part weighs, and a shell modelled solid, typed over its material's: the battery 180 g, the canopy 10 g. Sided bodies
///    are named from the pilot's seat: the nose points
///    -Y, so Elevon R and Winglet R are on -X, L on +X.
///
/// A solid added where it touches another merges into it unless its
/// Merge result is off: the elevons, winglets and spinner
/// stand on what they are built against as bodies of their own. The pod
/// and canopy are knitted, which never merges (built last, they overlap
/// what they hold).
pub async fn build_surfaces(k: &KernelClient) -> Result<DocumentState, ShowcaseError> {
    let info = k
        .doc_new(SURFACES_LABEL, true)
        .await
        .map_err(|e| fail(None, "New Part", e))?;
    let doc = info.id;
    let mut b = Builder {
        k,
        doc,
        part: ObjectName::from(""),
        step: "New Part",
        all: true,
    };
    b.run_surfaces().await.map_err(|message| ShowcaseError {
        doc: Some(doc),
        step: b.step,
        message,
    })?;
    k.doc_tree(doc)
        .await
        .map_err(|e| fail(Some(doc), "the tree", e))
}

fn fail(doc: Option<DocId>, step: &'static str, e: KernelError) -> ShowcaseError {
    ShowcaseError {
        doc,
        step,
        message: e.to_string(),
    }
}

struct Builder<'a> {
    k: &'a KernelClient,
    doc: DocId,
    part: ObjectName,
    step: &'static str,
    /// Every step the engine takes; false: those both engines take.
    all: bool,
}

type Step<T> = Result<T, String>;

fn text(e: KernelError) -> String {
    e.to_string()
}

impl Builder<'_> {
    async fn run(&mut self) -> Step<()> {
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        self.part = tree
            .part
            .as_ref()
            .map(|p| p.name.clone())
            .ok_or("the new document has no part")?;
        self.plate().await?;
        self.pocket().await?;
        self.hole().await?;
        self.rib().await?;
        self.fillet().await?;
        self.chamfer().await?;
        self.ell().await?;
        self.knob().await?;
        self.shell().await?;
        self.screw_holes().await?;
        self.screw_hole_circle().await?;
        self.ribs().await?;
        self.handle().await?;
        self.draft().await?;
        self.recesses().await?;
        self.groove().await?;
        self.dimple().await?;
        self.ring_groove().await?;
        let sleeve = self.sleeve().await?;
        self.ramp().await?;
        self.sleeve_cut(&sleeve).await?;
        self.dome().await?;
        self.post().await?;
        self.collar().await?;
        // what an engine may not have: without them the
        // showcase ends at the collar
        let hello = self.k.hello().await.map_err(text)?;
        if self.all
            && hello
                .capabilities
                .iter()
                .any(|c| c == sketch::SPACE_CAPABILITY)
        {
            let guide = self.guide().await?;
            self.bridge(&guide).await?;
        }
        if self.all
            && hello
                .capabilities
                .iter()
                .any(|c| c == cad_protocol::methods::part::SHEET_METAL_CAPABILITY)
        {
            let body = self.enclosure(ENCLOSURE_SCALE, ENCLOSURE_AT).await?;
            self.enclosure_reliefs(&body, ENCLOSURE_SCALE, ENCLOSURE_AT)
                .await?;
        }
        if hello
            .capabilities
            .iter()
            .any(|c| c == feature::SPLIT_SURFACE_CAPABILITY)
        {
            self.ramp_lanes().await?;
        }
        // the app's engine's, which lists Scale among the tools it builds
        if self.all && hello.tools.iter().any(|t| t.id == cad_tools::SCALE.id) {
            self.scaled_block().await?;
            self.copied_bar().await?;
        }
        Ok(())
    }

    /// 29. The bar whose Cut and Combine are copied: 22
    ///     by 8 from (-11, -40), 4 tall, apart; a circle r 1 at (-8, -36) Cut
    ///     through it and the disc deleted, twice 5 apart along X, that mirrored
    ///     about the Right Plane: holes at x -8, -3 and 3; a peg 2 by 2 from
    ///     (-6.5, -37), 6 tall, Added to it, twice 11 apart: two pegs, 2 above
    ///     the bar. 704 - 12 pi + 16 cubic millimetres.
    async fn copied_bar(&mut self) -> Step<()> {
        let mut known = self.body_ids().await?;
        self.step = "the bar's sketch";
        let (s, _) = self.sketch_on_plane(sketch::BasePlane::Xy).await?;
        let (x, y) = ([-11.0, 11.0], [-40.0, -32.0]);
        self.apply(
            &s,
            "Bar",
            rectangle_ops([[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]]),
        )
        .await?;
        self.step = "the bar";
        self.extrude_apart(&s, blind(4.0)).await?;
        let bar = self.new_body(&mut known).await?;
        self.step = "the bar's hole's sketch";
        let (s, _) = self.sketch_on_plane(sketch::BasePlane::Xy).await?;
        let at = [-8.0, -36.0];
        self.apply(&s, "Hole", circle_ops(at, 1.0)).await?;
        self.step = "the bar's hole";
        let name = self.body(&bar).await?;
        let hole = self
            .call(cut_call(s, &name, &[[at[0], at[1], 2.0]]))
            .await?;
        let x_axis = self.standard_axis("X Axis").await?;
        let along_x = |of: ObjectName, spacing: f64| {
            feature::ToolCall::of(&cad_tools::LINEAR_PATTERN)
                .with_choice("of", "features")
                .with_picks("features", [feature::PickRef::whole(of)])
                .with_picks("direction", [feature::PickRef::whole(x_axis.clone())])
                .with_param("spacing", spacing)
                .with_param("count", 2.0)
        };
        self.step = "the bar's hole's pattern";
        let holes = self.call(along_x(hole.feature, 5.0)).await?;
        self.step = "the bar's holes' mirror";
        let right = self.origin_plane(|o| o.yz_plane.clone()).await?;
        self.call(
            feature::ToolCall::of(&cad_tools::MIRROR)
                .with_choice("of", "features")
                .with_picks("features", [feature::PickRef::whole(holes.feature)])
                .with_picks("plane", [feature::PickRef::whole(right)]),
        )
        .await?;
        self.step = "the bar's peg's sketch";
        let (s, _) = self.sketch_on_plane(sketch::BasePlane::Xy).await?;
        let (x, y) = ([-6.5, -4.5], [-37.0, -35.0]);
        self.apply(
            &s,
            "Peg",
            rectangle_ops([[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]]),
        )
        .await?;
        self.step = "the bar's peg";
        self.extrude_apart(&s, blind(6.0)).await?;
        let peg = self.new_body(&mut known).await?;
        self.step = "the bar's peg's Combine";
        let (main, peg) = (self.body(&bar).await?, self.body(&peg).await?);
        let added = self
            .call(
                feature::ToolCall::of(&cad_tools::COMBINE)
                    .with_choice("combine", "add")
                    .with_picks("main", [feature::PickRef::whole(main)])
                    .with_picks("bodies", [feature::PickRef::whole(peg)]),
            )
            .await?;
        self.step = "the bar's peg's pattern";
        self.call(along_x(added.feature, 11.0)).await?;
        Ok(())
    }

    /// 28. A block in front of the plate, scaled: a 6 mm
    ///     cube from (-20, -40) Boss-Extruded 6 apart; Scale 1.5 about its
    ///     centroid (-17, -37, 3), a 9 mm cube from x -21.5, y -41.5, z -1.5;
    ///     then about its corner there, Uniform off, X 1, Y 1, Z 2: 18 mm tall.
    async fn scaled_block(&mut self) -> Step<()> {
        let mut known = self.body_ids().await?;
        self.step = "the scaled block's sketch";
        let (s, _) = self.sketch_on_plane(sketch::BasePlane::Xy).await?;
        let (x0, y0, a) = (-20.0, -40.0, 6.0);
        self.apply(
            &s,
            "Block",
            rectangle_ops([[x0, y0], [x0 + a, y0], [x0 + a, y0 + a], [x0, y0 + a]]),
        )
        .await?;
        self.step = "the scaled block";
        self.extrude_apart(&s, Ends::Blind(a)).await?;
        let block = self.new_body(&mut known).await?;
        let name = self.body(&block).await?;
        self.step = "the block scaled";
        self.call(
            feature::ToolCall::of(&cad_tools::SCALE)
                .with_picks("bodies", [feature::PickRef::whole(name)])
                .with_choice("scale_about", "centroid")
                .with_switch("uniform", true)
                .with_param("factor", 1.5),
        )
        .await?;
        self.step = "the block stretched";
        let name = self.body(&block).await?;
        let corner = self.vertex_at([-21.5, -41.5, -1.5]).await?;
        self.call(
            feature::ToolCall::of(&cad_tools::SCALE)
                .with_picks("bodies", [feature::PickRef::whole(name)])
                .with_choice("scale_about", "point")
                .with_picks("point", [feature::PickRef::from(&corner)])
                .with_switch("uniform", false)
                .with_param("x", 1.0)
                .with_param("y", 1.0)
                .with_param("z", 2.0),
        )
        .await?;
        Ok(())
    }

    /// 27. The ramp in two lanes: a line on the Top Plane down
    ///     the ramp's middle (y = 0) from x = 15 to 19, short of its ends (x = 12
    ///     and 22); Split Surface of the ramp's face by it, Extend curves on: swept
    ///     up through the ramp and carried on straight to both ends.
    async fn ramp_lanes(&mut self) -> Step<()> {
        self.step = "the ramp's lane line";
        let (s, frame) = self.sketch_on_plane(sketch::BasePlane::Xy).await?;
        let (a, b) = (
            frame.local3([15.0, 0.0, 0.0]),
            frame.local3([19.0, 0.0, 0.0]),
        );
        let mut ops = vec![line(a, b)];
        ops.extend(along(a, b, 0));
        self.apply(&s, "Lane line", ops).await?;
        self.step = "the ramp's lanes";
        // the ramp's face: round, between its ends, across y = 0
        let ramp = self
            .face_in(&self.part.clone(), |c, n| {
                c[1].abs() < 1.0
                    && (12.0..22.0).contains(&c[0])
                    && (7.0..17.0).contains(&c[2])
                    && n[0].abs() > 0.3
                    && n[2].abs() > 0.3
            })
            .await?;
        self.call(
            feature::ToolCall::of(&cad_tools::SPLIT_SURFACE)
                .with_picks("sketch", [feature::PickRef::whole(s)])
                .with_picks("faces", [feature::PickRef::from(&ramp)])
                .with_switch("extend", true),
        )
        .await?;
        Ok(())
    }

    /// 24. A 3D Sketch over the cover: nothing to pick first, its curves where
    ///     they are. A spline leaves the cover's top, held to the face; an arc goes
    ///     on from its end, tangent, in a plane of its own; a horizontal distance
    ///     read on the Top Plane holds how far the spline's end is from the origin;
    ///     a line stands apart, for the Bridge Curve to reach.
    async fn guide(&mut self) -> Step<ObjectName> {
        use cad_protocol::sketch::{SpacePlane, SpaceShape};
        self.step = "the 3D sketch";
        let s = self
            .k
            .sketch_create(sketch::CreateParams {
                doc: self.doc,
                support: sketch::SketchSupport::Space,
                // as the app names one
                label: Some("3D Sketch1".into()),
            })
            .await
            .map_err(text)?
            .sketch;
        let top = self.cover_top().await?;
        let end = [10.0, -14.0, 40.0];
        let held = GeoRef {
            geo: pending_external(0),
            pos: PointPos::None,
        };
        let relation = |kind, first, second, value| SketchOp::AddConstraint {
            kind,
            first,
            second,
            third: None,
            value,
            driving: true,
            picked_first: None,
        };
        let at = |geo: usize, pos| GeoRef {
            geo: pending_geo(geo),
            pos,
        };
        self.apply(
            &s,
            "Draw",
            vec![
                SketchOp::AddSpace {
                    shape: SpaceShape::BSpline {
                        poles: vec![
                            [-20.0, -14.0, 12.0],
                            [-16.0, -14.0, 30.0],
                            [-4.0, -14.0, 44.0],
                            end,
                        ],
                        weights: vec![],
                        knots: vec![0.0, 1.0],
                        multiplicities: vec![4, 4],
                        degree: 3,
                    },
                    construction: false,
                },
                SketchOp::AddSpace {
                    shape: SpaceShape::Arc {
                        start: end,
                        center: [10.0, -2.0, 25.0],
                        end: [24.0, 2.0, 22.0],
                        normal: [0.0, 1.0, 0.0],
                    },
                    construction: false,
                },
                SketchOp::AddSpace {
                    shape: SpaceShape::Line {
                        start: [44.0, 12.0, 34.0],
                        end: [60.0, 18.0, 46.0],
                    },
                    construction: false,
                },
                SketchOp::AddExternal {
                    object: self.part.clone(),
                    element: top,
                },
                relation(
                    ConstraintKind::PointOnCurve,
                    at(0, PointPos::Start),
                    Some(held),
                    None,
                ),
                relation(
                    ConstraintKind::Tangent,
                    at(1, PointPos::Start),
                    Some(at(0, PointPos::End)),
                    None,
                ),
            ],
        )
        .await?;
        self.apply(
            &s,
            "Dimension",
            vec![
                SketchOp::OnPlane {
                    plane: Some(SpacePlane {
                        object: None,
                        label: "Top Plane".into(),
                        frame: [
                            [0.0, 0.0, 0.0],
                            [1.0, 0.0, 0.0],
                            [0.0, 1.0, 0.0],
                            [0.0, 0.0, 1.0],
                        ],
                    }),
                },
                relation(
                    ConstraintKind::DistanceX,
                    GeoRef {
                        geo: GeoId::H_AXIS,
                        pos: PointPos::Start,
                    },
                    Some(GeoRef {
                        geo: GeoId(0),
                        pos: PointPos::End,
                    }),
                    Some(10.0),
                ),
            ],
        )
        .await?;
        Ok(s)
    }

    /// 25. A Bridge Curve from the arc's far end to the line: tangent to each,
    ///     a little fuller where it leaves the arc.
    async fn bridge(&mut self, guide: &ObjectName) -> Step<()> {
        self.step = "the Bridge Curve";
        // each end tangent to its curve
        let on = |geo: &str| feature::PickRef {
            choice: Some("tangent".into()),
            ..feature::PickRef::of(guide.clone(), geo)
        };
        self.call(
            feature::ToolCall::of(&cad_tools::BRIDGE_CURVE)
                .with_picks("start", [on("Geo1")])
                .with_param("start_tension", 1.25)
                .with_picks("end", [on("Geo2")])
                .with_param("end_tension", 1.0),
        )
        .await?;
        Ok(())
    }

    /// 23. A collar on the knob's top: a line on the Front
    ///     Plane 2 mm off the knob's centerline, 3 mm up from its top (z =
    ///     22), Revolved thin a whole turn about the centerline: a wall
    ///     0.8 mm thick, half each side of the line (an open profile's Mid
    ///     Plane), standing on the knob and merged into the cover.
    async fn collar(&mut self) -> Step<()> {
        self.step = "the collar's sketch";
        let x0 = -8.0;
        let (s, frame) = self.sketch_on_plane(sketch::BasePlane::Xz).await?;
        let (foot, top) = (
            frame.local3([x0 + 2.0, 0.0, 22.0]),
            frame.local3([x0 + 2.0, 0.0, 25.0]),
        );
        let axis = (frame.local3([x0, 0.0, 21.0]), frame.local3([x0, 0.0, 26.0]));
        let mut ops = vec![
            line(foot, top),
            SketchOp::AddGeometry {
                geometry: Geometry::Line {
                    start: axis.0,
                    end: axis.1,
                },
                construction: true,
            },
        ];
        ops.extend(along(foot, top, 0));
        ops.extend(along(axis.0, axis.1, 1));
        self.apply(&s, "Collar", ops).await?;
        self.step = "the collar";
        let made = self
            .call(
                revolve_call(s.clone(), "Geo1")
                    .with_choice("operation", "add")
                    .with_choice("result", "thin")
                    .with_choice("thin_side", "mid_plane")
                    .with_param("thickness", 0.8),
            )
            .await?;
        if made.operation != Some(feature::Operation::Add) {
            return Err(format!("the collar made {:?}, not a boss", made.operation));
        }
        Ok(())
    }

    /// 22. A post from the cover's top up to the handle:
    ///     a circle on the top under the handle's crossbar, Boss-Extruded Up
    ///     To Next, which ends where it meets the bar, its end shaped by the
    ///     bar's round underside, its sides drafted 2° in.
    async fn post(&mut self) -> Step<()> {
        self.step = "the post's sketch";
        let top = self.cover_top().await?;
        let (s, frame) = self.sketch_on_face(&top).await?;
        self.apply(&s, "Post", circle_ops(frame.local([2.0, 19.0], 12.0), 1.5))
            .await?;
        self.step = "the post";
        let made = self
            .call(
                extrude_call(
                    &s,
                    &[],
                    feature::Operation::Add,
                    Ends::UpToNext {
                        reversed: frame.toward([0.0, 0.0, 1.0], 1.0) < 0.0,
                    },
                )
                .with_switch("draft", true)
                .with_param("draft", 2.0),
            )
            .await?;
        // up to the bar's underside, 20 mm up at its middle
        if !made.reach.first().is_some_and(|r| (r - 8.0).abs() < 0.01) {
            return Err(format!("the post reaches {:?}, not the handle", made.reach));
        }
        Ok(())
    }

    /// 1. The plate: 70 mm straight, a 25 mm round end, 12 mm thick.
    async fn plate(&mut self) -> Step<()> {
        self.step = "the plate sketch";
        let (s, _) = self.sketch_on_plane(sketch::BasePlane::Xy).await?;
        let r = 25.0;
        let ops = vec![
            line([-30.0, -r], [40.0, -r]),
            line([40.0, -r], [40.0, r]),
            line([40.0, r], [-30.0, r]),
            add(Geometry::Arc {
                center: [-30.0, 0.0],
                radius: r,
                start_angle: PI / 2.0,
                end_angle: 3.0 * PI / 2.0,
            }),
            coincident(new(0, PointPos::End), new(1, PointPos::Start)),
            coincident(new(1, PointPos::End), new(2, PointPos::Start)),
            // tangent at the joins: end to end, which also joins them (an
            // edge tangency on top of a coincidence is redundant)
            relation(
                ConstraintKind::Tangent,
                new(2, PointPos::End),
                Some(new(3, PointPos::Start)),
            ),
            relation(
                ConstraintKind::Tangent,
                new(3, PointPos::End),
                Some(new(0, PointPos::Start)),
            ),
            relation(ConstraintKind::Horizontal, edge_new(0), None),
            relation(ConstraintKind::Vertical, edge_new(1), None),
            relation(ConstraintKind::Parallel, edge_new(2), Some(edge_new(0))),
            relation(
                ConstraintKind::PointOnCurve,
                new(3, PointPos::Mid),
                Some(edge(GeoId::H_AXIS)),
            ),
            dimension(ConstraintKind::Radius, edge_new(3), None, r),
            dimension(ConstraintKind::Distance, edge_new(0), None, 70.0),
            dimension(
                ConstraintKind::DistanceX,
                origin(),
                Some(new(1, PointPos::Start)),
                40.0,
            ),
            // the overall width, for reading only
            driven(dimension(
                ConstraintKind::Distance,
                edge_new(1),
                None,
                2.0 * r,
            )),
        ];
        self.apply(&s, "Plate", ops).await?;
        self.step = "the plate";
        self.extrude(&s, vec![], feature::Operation::Add, blind(12.0))
            .await?;
        Ok(())
    }

    /// 2. A pocket in the top face, placed from its projected edges.
    async fn pocket(&mut self) -> Step<()> {
        self.step = "the pocket sketch";
        let top = self
            .face(|c, n| near(c[2], 12.0) && near(n[2], 1.0))
            .await?;
        let (s, frame) = self.sketch_on_face(&top).await?;
        let state = self.project(&s, &top).await?;
        let right = projected_line(&state, &frame, |a, b| near(a[0], 40.0) && near(b[0], 40.0))?;
        let front = projected_line(&state, &frame, |a, b| {
            near(a[1], -25.0) && near(b[1], -25.0)
        })?;
        let corners = [[5.0, -12.0], [30.0, -12.0], [30.0, 12.0], [5.0, 12.0]];
        let local: Vec<Point2> = corners.iter().map(|p| frame.local(*p, 12.0)).collect();
        let mut ops: Vec<SketchOp> = (0..4).map(|i| line(local[i], local[(i + 1) % 4])).collect();
        for i in 0..4 {
            ops.push(coincident(
                new(i, PointPos::End),
                new((i + 1) % 4, PointPos::Start),
            ));
        }
        ops.extend([
            relation(
                ConstraintKind::Perpendicular,
                edge_new(0),
                Some(edge_new(1)),
            ),
            relation(ConstraintKind::Parallel, edge_new(0), Some(edge_new(2))),
            relation(ConstraintKind::Parallel, edge_new(1), Some(edge_new(3))),
            relation(ConstraintKind::Parallel, edge_new(1), Some(edge(right))),
            dimension(ConstraintKind::Distance, edge_new(0), None, 25.0),
            dimension(ConstraintKind::Distance, edge_new(1), None, 24.0),
            dimension(
                ConstraintKind::Distance,
                new(1, PointPos::Start),
                Some(edge(right)),
                10.0,
            ),
            dimension(
                ConstraintKind::Distance,
                new(0, PointPos::Start),
                Some(edge(front)),
                13.0,
            ),
        ]);
        self.apply(&s, "Pocket", ops).await?;
        self.step = "the pocket";
        let made = self
            .extrude(&s, vec![], feature::Operation::Auto, blind(-5.0))
            .await?;
        if made.operation != Some(feature::Operation::Cut) {
            return Err(format!(
                "dragging into the plate made {:?}, not a cut",
                made.operation
            ));
        }
        Ok(())
    }

    /// 3. A hole through the round end, from one of two circles.
    async fn hole(&mut self) -> Step<()> {
        self.step = "the hole sketch";
        let (s, _) = self.sketch_on_plane(sketch::BasePlane::Xy).await?;
        let round_end = self
            .underneath(&s, |g| {
                matches!(g, Geometry::Arc { center, radius, .. }
                    if near(center[0], -30.0) && near(center[1], 0.0) && near(*radius, 25.0))
            })
            .await?;
        // the plate's long straight edge, along y = 25
        let long_edge = self
            .underneath(&s, |g| {
                matches!(g, Geometry::Line { start, end }
                    if near(start[1], 25.0) && near(end[1], 25.0)
                        && near(start[0].min(end[0]), -30.0) && near(start[0].max(end[0]), 40.0))
            })
            .await?;
        let ops = vec![
            add(Geometry::Circle {
                center: [-30.0, 0.0],
                radius: 10.0,
            }),
            add(Geometry::Circle {
                center: [25.0, 18.0],
                radius: 3.0,
            }),
            SketchOp::AddGeometry {
                geometry: Geometry::Line {
                    start: [-30.0, 0.0],
                    end: [25.0, 18.0],
                },
                construction: true,
            },
            add(Geometry::Point { at: [-2.5, 9.0] }),
            coincident(new(2, PointPos::Start), new(0, PointPos::Mid)),
            coincident(new(2, PointPos::End), new(1, PointPos::Mid)),
            relation(
                ConstraintKind::Midpoint,
                new(3, PointPos::Start),
                Some(edge_new(2)),
            ),
            // drawn with its centre snapped to the round end's, underneath
            SketchOp::AddExternal {
                object: round_end.source.object.clone(),
                element: round_end.source.element.clone(),
            },
            coincident(
                new(0, PointPos::Mid),
                GeoRef {
                    geo: pending_external(0),
                    pos: PointPos::Mid,
                },
            ),
            dimension(ConstraintKind::Diameter, edge_new(0), None, 20.0),
            dimension(ConstraintKind::Radius, edge_new(1), None, 3.0),
            dimension(
                ConstraintKind::DistanceX,
                origin(),
                Some(new(1, PointPos::Mid)),
                25.0,
            ),
            // measured from the plate's long edge, as Automode Dimension
            // makes it with the edge picked behind the sketch: the edge
            // linked, the dimension to it
            SketchOp::AddExternal {
                object: long_edge.source.object.clone(),
                element: long_edge.source.element.clone(),
            },
            dimension(
                ConstraintKind::Distance,
                new(1, PointPos::Mid),
                Some(GeoRef {
                    geo: pending_external(1),
                    pos: PointPos::None,
                }),
                7.0,
            ),
        ];
        self.apply(&s, "Hole", ops).await?;
        self.step = "the hole";
        // The first circle's region, picked by its centre.
        self.extrude(
            &s,
            vec![[-30.0, 0.0]],
            feature::Operation::Cut,
            Ends::ThroughAll { reversed: false },
        )
        .await?;
        Ok(())
    }

    /// 4. A rib standing on the plate, symmetric about the Front Plane.
    async fn rib(&mut self) -> Step<()> {
        self.step = "the rib sketch";
        // Front Plane: sketch x is world x, sketch y is world z.
        let (s, _) = self.sketch_on_plane(sketch::BasePlane::Xz).await?;
        let (a, b, c) = (
            [32.0, 12.0],
            [38.0, 12.0],
            [38.0, 12.0 + 6.0 * 70f64.to_radians().tan()],
        );
        let ops = vec![
            line(a, b),
            line(b, c),
            line(a, c),
            coincident(new(0, PointPos::End), new(1, PointPos::Start)),
            coincident(new(1, PointPos::End), new(2, PointPos::End)),
            coincident(new(2, PointPos::Start), new(0, PointPos::Start)),
            relation(ConstraintKind::Horizontal, edge_new(0), None),
            relation(ConstraintKind::Vertical, edge_new(1), None),
            dimension(ConstraintKind::Distance, edge_new(0), None, 6.0),
            dimension(ConstraintKind::Angle, edge_new(0), Some(edge_new(2)), 70.0),
            dimension(
                ConstraintKind::DistanceX,
                origin(),
                Some(new(0, PointPos::Start)),
                32.0,
            ),
            dimension(
                ConstraintKind::DistanceY,
                origin(),
                Some(new(0, PointPos::Start)),
                12.0,
            ),
        ];
        self.apply(&s, "Rib", ops).await?;
        self.step = "the rib";
        self.extrude(&s, vec![], feature::Operation::Add, Ends::MidPlane(6.0))
            .await?;
        Ok(())
    }

    /// 5. Round the plate's right-hand corners.
    async fn fillet(&mut self) -> Step<()> {
        self.step = "the fillet";
        let mut edges = vec![];
        for y in [-25.0, 25.0] {
            edges.push(
                self.edge(|p| p.iter().all(|q| near(q[0], 40.0) && near(q[1], y)))
                    .await?,
            );
        }
        self.call(fillet_call(edges, 6.0)).await?;
        Ok(())
    }

    /// 6. Break the top edge of the hole.
    async fn chamfer(&mut self) -> Step<()> {
        self.step = "the chamfer";
        let rim = self
            .edge(|p| {
                p.iter().all(|q| {
                    near(q[2], 12.0) && near(((q[0] + 30.0).powi(2) + q[1].powi(2)).sqrt(), 10.0)
                })
            })
            .await?;
        self.call(chamfer_call(vec![rim], 1.5)).await?;
        Ok(())
    }

    /// 7. An L-shaped step on the plate, picked out of two rectangles.
    async fn ell(&mut self) -> Step<()> {
        self.step = "the L sketch";
        let top = self
            .face(|c, n| near(c[2], 12.0) && near(n[2], 1.0))
            .await?;
        let (s, frame) = self.sketch_on_face(&top).await?;
        let state = self.project(&s, &top).await?;
        let right = projected_line(&state, &frame, |a, b| near(a[0], 40.0) && near(b[0], 40.0))?;
        let front = projected_line(&state, &frame, |a, b| {
            near(a[1], -25.0) && near(b[1], -25.0)
        })?;
        // Lines 0-3 the rectangle, 4-7 the square; the square's top-left
        // corner is the rectangle's, two of its sides lie along the
        // rectangle's without a relation (they are there already).
        let mut ops = Vec::new();
        for [x0, y0, x1, y1] in [[-14.0, -20.0, 1.0, -6.0], [-14.0, -11.0, -9.0, -6.0]] {
            let c = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|p| frame.local(p, 12.0));
            ops.extend((0..4).map(|i| line(c[i], c[(i + 1) % 4])));
        }
        for first in [0, 4] {
            for i in 0..4 {
                ops.push(coincident(
                    new(first + i, PointPos::End),
                    new(first + (i + 1) % 4, PointPos::Start),
                ));
            }
            ops.extend([
                relation(
                    ConstraintKind::Perpendicular,
                    edge_new(first),
                    Some(edge_new(first + 1)),
                ),
                relation(
                    ConstraintKind::Parallel,
                    edge_new(first),
                    Some(edge_new(first + 2)),
                ),
                relation(
                    ConstraintKind::Parallel,
                    edge_new(first + 1),
                    Some(edge_new(first + 3)),
                ),
            ]);
        }
        ops.extend([
            relation(ConstraintKind::Parallel, edge_new(1), Some(edge(right))),
            dimension(ConstraintKind::Distance, edge_new(0), None, 15.0),
            dimension(ConstraintKind::Distance, edge_new(1), None, 14.0),
            dimension(
                ConstraintKind::Distance,
                new(1, PointPos::Start),
                Some(edge(right)),
                39.0,
            ),
            dimension(
                ConstraintKind::Distance,
                new(0, PointPos::Start),
                Some(edge(front)),
                5.0,
            ),
            coincident(new(6, PointPos::End), new(2, PointPos::End)),
            relation(ConstraintKind::Parallel, edge_new(4), Some(edge_new(0))),
            dimension(ConstraintKind::Distance, edge_new(4), None, 5.0),
            dimension(ConstraintKind::Distance, edge_new(5), None, 5.0),
        ]);
        self.apply(&s, "L", ops).await?;
        self.step = "the L";
        self.extrude(
            &s,
            vec![frame.local([-4.0, -14.0], 12.0)],
            feature::Operation::Add,
            blind(4.0),
        )
        .await?;
        Ok(())
    }

    /// The knob (8): turned, on the plate between the hole and the
    /// pocket, a stepped half profile on the Front Plane revolved a whole
    /// turn about its centerline.
    async fn knob(&mut self) -> Step<()> {
        self.step = "the knob sketch";
        // Front Plane: sketch x is world x, sketch y is world z. The axis
        // at x = -8; the profile from the plate's top (z = 12) up 10 mm,
        // a 5 mm stem under a 3 mm neck.
        let (s, _) = self.sketch_on_plane(sketch::BasePlane::Xz).await?;
        let x0 = -8.0;
        let p = [
            [x0, 12.0],
            [x0 + 5.0, 12.0],
            [x0 + 5.0, 17.0],
            [x0 + 3.0, 17.0],
            [x0 + 3.0, 22.0],
            [x0, 22.0],
        ];
        let mut ops: Vec<SketchOp> = (0..6).map(|i| line(p[i], p[(i + 1) % 6])).collect();
        ops.push(SketchOp::AddGeometry {
            geometry: Geometry::Line {
                start: [x0, 10.0],
                end: [x0, 24.0],
            },
            construction: true,
        });
        for i in 0..6 {
            ops.push(coincident(
                new(i, PointPos::End),
                new((i + 1) % 6, PointPos::Start),
            ));
        }
        for i in [0, 2, 4] {
            ops.push(relation(ConstraintKind::Horizontal, edge_new(i), None));
        }
        for i in [1, 3, 5, 6] {
            ops.push(relation(ConstraintKind::Vertical, edge_new(i), None));
        }
        ops.extend([
            // the profile's inner side on the centerline
            relation(
                ConstraintKind::PointOnCurve,
                new(0, PointPos::Start),
                Some(edge_new(6)),
            ),
            dimension(
                ConstraintKind::DistanceX,
                origin(),
                Some(new(6, PointPos::Start)),
                x0,
            ),
            dimension(
                ConstraintKind::DistanceY,
                origin(),
                Some(new(6, PointPos::Start)),
                10.0,
            ),
            dimension(ConstraintKind::Distance, edge_new(6), None, 14.0),
            dimension(
                ConstraintKind::DistanceY,
                origin(),
                Some(new(0, PointPos::Start)),
                12.0,
            ),
            dimension(ConstraintKind::Distance, edge_new(0), None, 5.0),
            dimension(ConstraintKind::Distance, edge_new(1), None, 5.0),
            dimension(ConstraintKind::Distance, edge_new(2), None, 2.0),
            dimension(ConstraintKind::Distance, edge_new(3), None, 5.0),
        ]);
        self.apply(&s, "Knob", ops).await?;
        self.step = "the knob";
        let made = self.call(revolve_call(s.clone(), "Geo6")).await?;
        if made.operation != Some(feature::Operation::Add) {
            return Err(format!("the knob made {:?}, not a boss", made.operation));
        }
        Ok(())
    }

    /// The screw holes (10): two M3 countersinks by the round end, at the
    /// points of a sketch on the cover's top.
    async fn screw_holes(&mut self) -> Step<()> {
        self.step = "the screw holes' sketch";
        let top = self
            .face(|c, n| near(c[2], 12.0) && near(n[2], 1.0))
            .await?;
        let (s, frame) = self.sketch_on_face(&top).await?;
        let mut ops = vec![];
        for (i, y) in [18.0].into_iter().enumerate() {
            let at = frame.local([-30.0, y], 12.0);
            ops.push(add(Geometry::Point { at }));
            ops.push(dimension(
                ConstraintKind::DistanceX,
                origin(),
                Some(new(i, PointPos::Start)),
                at[0],
            ));
            ops.push(dimension(
                ConstraintKind::DistanceY,
                origin(),
                Some(new(i, PointPos::Start)),
                at[1],
            ));
        }
        self.apply(&s, "Points", ops).await?;
        self.step = "the screw holes";
        self.call(
            feature::ToolCall::of(&cad_tools::HOLE)
                .with_picks("positions", [feature::PickRef::whole(s)])
                .with_choice("hole", "countersink")
                .with_choice("size", "M3")
                .with_choice("fit", "normal")
                .with_choice("end", "through_all"),
        )
        .await?;
        Ok(())
    }

    /// The countersink round the round end (11): one every 60° about the
    /// hole's chamfer, five, the fifth (in the step) skipped: four over
    /// half a turn, all on the left of it.
    async fn screw_hole_circle(&mut self) -> Step<()> {
        self.step = "the hole's axis";
        let hole = self.feature_labelled("M3 Countersink1").await?;
        let rim = self
            .edge(|p| {
                p.iter().all(|q| {
                    near(q[2], 12.0) && near(((q[0] + 30.0).powi(2) + q[1].powi(2)).sqrt(), 11.5)
                })
            })
            .await?;
        let axis = self
            .call(
                feature::ToolCall::of(&cad_tools::REF_AXIS)
                    .with_choice("axis_method", "cylinder")
                    .with_picks("round", [feature::PickRef::from(&rim)]),
            )
            .await?
            .feature;
        self.step = "the screw holes' circular pattern";
        self.call(
            feature::ToolCall::of(&cad_tools::CIRCULAR_PATTERN)
                .with_choice("of", "features")
                .with_picks("features", [feature::PickRef::whole(hole)])
                .with_picks("axis", [feature::PickRef::whole(axis)])
                .with_param("count", 5.0)
                // the axis from the chamfer's circle points down (26.3):
                // reversed (a negative angle), the holes go round the left,
                // clear of the step
                .with_param("angle", -60.0)
                .with_switch("equal", false)
                .with_picks(
                    "skip",
                    [feature::PickRef::of(ObjectName(String::new()), "4,0")],
                ),
        )
        .await?;
        self.step = "the knob's point";
        let knob_top = self
            .face(|c, n| near(c[0], -8.0) && near(c[1], 0.0) && near(c[2], 22.0) && near(n[2], 1.0))
            .await?;
        self.call(
            feature::ToolCall::of(&cad_tools::REF_POINT)
                .with_choice("point_method", "face_centre")
                .with_picks(
                    "face",
                    [feature::PickRef::of(self.part.clone(), knob_top.as_str())],
                ),
        )
        .await?;
        Ok(())
    }

    /// Ribs (12): the rib three times along the right-hand edge, and that
    /// pattern mirrored about the Front Plane.
    async fn ribs(&mut self) -> Step<()> {
        self.step = "the ribs' linear pattern";
        let rib = self.feature_labelled("Boss-Extrude2").await?;
        let edge = self
            .edge(|p| p.iter().all(|q| near(q[0], 40.0) && near(q[2], 12.0)))
            .await?;
        // along y, whichever way the edge runs: the mirror makes it even
        let made = self
            .call(
                feature::ToolCall::of(&cad_tools::LINEAR_PATTERN)
                    .with_choice("of", "features")
                    .with_picks("features", [feature::PickRef::whole(rib)])
                    .with_picks("direction", [feature::PickRef::from(&edge)])
                    .with_param("spacing", 9.0)
                    .with_param("count", 3.0),
            )
            .await?;
        self.step = "the ribs' mirror";
        let front = self.origin_plane(|o| o.xz_plane.clone()).await?;
        self.call(
            feature::ToolCall::of(&cad_tools::MIRROR)
                .with_choice("of", "features")
                .with_picks("features", [feature::PickRef::whole(made.feature)])
                .with_picks("plane", [feature::PickRef::whole(front)]),
        )
        .await?;
        Ok(())
    }

    /// The handle (13): a circle r 2 on the top at (-18, 19), swept up 10,
    /// across 42 and down again along y = 19.
    async fn handle(&mut self) -> Step<()> {
        self.step = "the handle's plane";
        let (x0, x1, y, z0, z1, r) = (-18.0, 24.0, 19.0, 12.0, 22.0, 2.0);
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        let front = tree
            .part
            .as_ref()
            .and_then(|p| {
                p.planes
                    .iter()
                    .find(|p| p.standard == Some(cad_core::document::OriginPlane::Front))
            })
            .ok_or("the part has no Front Plane")?;
        // along the Front Plane's normal, whichever way it faces, to y = 19
        let offset = y * front.frame[3][1].signum();
        let plane = self.offset_plane(&front.name.clone(), offset).await?;
        self.step = "the handle's path";
        let (path, frame) = self.sketch_on_ref_plane(&plane).await?;
        let at = |x: f64, z: f64| frame.local3([x, y, z]);
        let (a, b, c, d) = (at(x0, z0), at(x0, z1), at(x1, z1), at(x1, z0));
        let ops = vec![
            line(a, b),
            line(b, c),
            line(c, d),
            coincident(new(0, PointPos::End), new(1, PointPos::Start)),
            coincident(new(1, PointPos::End), new(2, PointPos::Start)),
            relation(ConstraintKind::Vertical, edge_new(0), None),
            relation(ConstraintKind::Horizontal, edge_new(1), None),
            relation(ConstraintKind::Vertical, edge_new(2), None),
            dimension(
                ConstraintKind::DistanceX,
                origin(),
                Some(new(0, PointPos::Start)),
                a[0],
            ),
            dimension(
                ConstraintKind::DistanceY,
                origin(),
                Some(new(0, PointPos::Start)),
                a[1],
            ),
            dimension(ConstraintKind::Distance, edge_new(0), None, z1 - z0),
            dimension(ConstraintKind::Distance, edge_new(1), None, x1 - x0),
            dimension(ConstraintKind::Distance, edge_new(2), None, z1 - z0),
        ];
        self.apply(&path, "Handle path", ops).await?;
        self.step = "the handle's profile";
        let top = self
            .face(|c, n| near(c[2], 12.0) && near(n[2], 1.0))
            .await?;
        let (profile, frame) = self.sketch_on_face(&top).await?;
        let centre = frame.local([x0, y], z0);
        let ops = vec![
            add(Geometry::Circle {
                center: centre,
                radius: r,
            }),
            dimension(ConstraintKind::Radius, edge_new(0), None, r),
            dimension(
                ConstraintKind::DistanceX,
                origin(),
                Some(new(0, PointPos::Mid)),
                centre[0],
            ),
            dimension(
                ConstraintKind::DistanceY,
                origin(),
                Some(new(0, PointPos::Mid)),
                centre[1],
            ),
        ];
        self.apply(&profile, "Handle", ops).await?;
        self.step = "the handle";
        let made = self
            .call(sweep_call(profile, feature::PickRef::whole(path)))
            .await?;
        if made.operation != Some(feature::Operation::Add) {
            return Err(format!("the handle made {:?}, not a boss", made.operation));
        }
        Ok(())
    }

    /// The step's sides drafted (14): the L's six faces, 5° in from the
    /// cover's top.
    async fn draft(&mut self) -> Step<()> {
        self.step = "the draft";
        let top = self
            .face(|c, n| near(c[2], 12.0) && near(n[2], 1.0))
            .await?;
        let mut faces = vec![];
        for (cx, cy, nx, ny) in [
            (1.0, -13.0, 1.0, 0.0),
            (-6.5, -20.0, 0.0, -1.0),
            (-14.0, -15.5, -1.0, 0.0),
            (-11.5, -11.0, 0.0, 1.0),
            (-9.0, -8.5, -1.0, 0.0),
            (-4.0, -6.0, 0.0, 1.0),
        ] {
            faces.push(feature::ElementRef {
                object: self.part.clone(),
                element: self
                    .face(|c, n| {
                        near(c[0], cx)
                            && near(c[1], cy)
                            && near(c[2], 14.0)
                            && near(n[0], nx)
                            && near(n[1], ny)
                    })
                    .await?,
            });
        }
        self.call(
            feature::ToolCall::of(&cad_tools::DRAFT)
                .with_picks(
                    "neutral",
                    [feature::PickRef::of(self.part.clone(), top.as_str())],
                )
                .with_picks("faces", faces.iter().map(feature::PickRef::from))
                .with_param("angle", 5.0),
        )
        .await?;
        Ok(())
    }

    /// The recesses (15): the bar, cut in two, moved apart and subtracted.
    async fn recesses(&mut self) -> Step<()> {
        self.step = "the recesses' bar";
        let mut known = self.body_ids().await?;
        let cover = known.first().cloned().ok_or("the cover is no body")?;
        let plane = self.plane(11.0).await?;
        let (s, frame) = self.sketch_on_ref_plane(&plane).await?;
        let (x0, x1, y0, y1) = (-12.0, 16.0, 16.0, 22.0);
        let c = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|p| frame.local(p, 11.0));
        let mut ops: Vec<SketchOp> = (0..4).map(|i| line(c[i], c[(i + 1) % 4])).collect();
        for i in 0..4 {
            ops.push(coincident(
                new(i, PointPos::End),
                new((i + 1) % 4, PointPos::Start),
            ));
        }
        ops.extend([
            relation(ConstraintKind::Horizontal, edge_new(0), None),
            relation(ConstraintKind::Vertical, edge_new(1), None),
            relation(ConstraintKind::Horizontal, edge_new(2), None),
            relation(ConstraintKind::Vertical, edge_new(3), None),
            dimension(
                ConstraintKind::DistanceX,
                origin(),
                Some(new(0, PointPos::Start)),
                c[0][0],
            ),
            dimension(
                ConstraintKind::DistanceY,
                origin(),
                Some(new(0, PointPos::Start)),
                c[0][1],
            ),
            dimension(ConstraintKind::Distance, edge_new(0), None, x1 - x0),
            dimension(ConstraintKind::Distance, edge_new(1), None, y1 - y0),
        ]);
        self.apply(&s, "Bar", ops).await?;
        self.extrude_apart(&s, blind(frame.toward([0.0, 0.0, 1.0], 4.0)))
            .await?;
        let bar = self.new_body(&mut known).await?;
        // the cutting surface: a line along Y on the Top Plane, in the
        // Right Plane, Surface-Extruded up through the bar
        self.step = "the recesses' cutting surface";
        let (s, frame) = self.sketch_on_plane(sketch::BasePlane::Xy).await?;
        let (a, b) = (frame.local([0.0, 10.0], 0.0), frame.local([0.0, 30.0], 0.0));
        self.apply(
            &s,
            "Cutter",
            vec![
                line(a, b),
                relation(ConstraintKind::Vertical, edge_new(0), None),
                relation(
                    ConstraintKind::PointOnCurve,
                    new(0, PointPos::Start),
                    Some(edge(GeoId::V_AXIS)),
                ),
                dimension(
                    ConstraintKind::DistanceY,
                    origin(),
                    Some(new(0, PointPos::Start)),
                    a[1],
                ),
                dimension(ConstraintKind::Distance, edge_new(0), None, b[1] - a[1]),
            ],
        )
        .await?;
        self.call(
            extrude_call(
                &s,
                &[],
                feature::Operation::Add,
                blind(frame.toward([0.0, 0.0, 1.0], 20.0)),
            )
            .with_choice("result", "surface"),
        )
        .await?;
        let cutter = self.new_body(&mut known).await?;
        self.step = "the recesses' cut";
        self.call(cut_call(cutter.clone(), &bar, &[])).await?;
        let other = self.new_body(&mut known).await?;
        // its work done, the cutting surface goes
        self.step = "the cutting surface's Delete Body";
        self.call(
            feature::ToolCall::of(&cad_tools::DELETE_BODY)
                .with_picks("bodies", [feature::PickRef::whole(cutter)]),
        )
        .await?;
        // which half is the right one, by where it is
        let mut halves = vec![];
        for id in [bar, other] {
            let name = self.body(&id).await?;
            let shape = self.tessellate(&name, LOOKUP_MM, 30.0).await?;
            halves.push((shape.result.bbox[0][0] >= -1e-3, id));
        }
        let right = halves
            .iter()
            .find(|(r, _)| *r)
            .map(|(_, id)| id.clone())
            .ok_or("no half right of the Right Plane")?;
        // The right half (x 0..16, y 16..22, z 11..15) to x 4..20, each
        // way Move/Copy Bodies moves; a box turned end for
        // end is the same box, so the part is as one move made it.
        let moved = |how: &str, f: &dyn Fn(&mut MoveFields)| {
            let mut m = MoveFields::default();
            f(&mut m);
            let picked = |r: &Option<feature::ElementRef>| {
                r.iter().map(feature::PickRef::from).collect::<Vec<_>>()
            };
            let c = feature::ToolCall::of(&cad_tools::MOVE_BODIES)
                .with_picks("bodies", [feature::PickRef::whole(right.clone())])
                .with_choice("how", how)
                .with_switch("copy", false);
            match how {
                "rotate" => c
                    .with_choice("about", m.about.unwrap_or("z"))
                    .with_picks("centre", picked(&m.centre))
                    .with_param("angle", m.angle),
                "point_to_point" => c
                    .with_picks("from", picked(&m.from))
                    .with_picks("to", picked(&m.to)),
                "along" => c
                    .with_picks("along", picked(&m.along))
                    .with_param("distance", m.distance),
                _ => c
                    .with_param("dx", m.translate[0])
                    .with_param("dy", m.translate[1])
                    .with_param("dz", m.translate[2]),
            }
        };
        // half a turn about Z through its corner on the web, (0, 16): to
        // x -16..0, y 10..16
        self.step = "the recesses' turn";
        let web = self.vertex_at([0.0, 16.0, 15.0]).await?;
        self.call(moved("rotate", &|m| {
            m.about = Some("z");
            m.centre = Some(web.clone());
            m.angle = 180.0;
        }))
        .await?;
        // its corner at (0, 10) to the left half's at (0, 16): y 16..22
        self.step = "the recesses' point to point";
        let (from, to) = (
            self.vertex_at([0.0, 10.0, 15.0]).await?,
            self.vertex_at([0.0, 16.0, 15.0]).await?,
        );
        self.call(moved("point_to_point", &|m| {
            m.from = Some(from.clone());
            m.to = Some(to.clone());
        }))
        .await?;
        self.step = "the recesses' slide";
        let x_axis = self.standard_axis("X Axis").await?;
        self.call(moved("along", &|m| {
            m.along = Some(feature::ElementRef {
                object: x_axis.clone(),
                element: ElementName(String::new()),
            });
            m.distance = 10.0;
        }))
        .await?;
        self.step = "the recesses' move";
        self.call(moved("translate", &|m| {
            m.translate = [10.0, 0.0, 0.0];
        }))
        .await?;
        self.step = "the recesses";
        self.call(
            feature::ToolCall::of(&cad_tools::COMBINE)
                .with_choice("combine", "subtract")
                .with_picks("main", [feature::PickRef::whole(cover)])
                .with_picks(
                    "bodies",
                    halves
                        .into_iter()
                        .map(|(_, id)| feature::PickRef::whole(id)),
                ),
        )
        .await?;
        Ok(())
    }

    /// The cover's top face, as it is now.
    async fn cover_top(&self) -> Step<ElementName> {
        self.face(|c, n| near(c[2], 12.0) && near(n[2], 1.0)).await
    }

    /// A reference plane `offset` along the Right Plane's normal, which
    /// way it faces: at world x = `x`.
    async fn plane_at_x(&self, x: f64) -> Step<ObjectName> {
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        let right = tree
            .part
            .as_ref()
            .and_then(|p| {
                p.planes
                    .iter()
                    .find(|p| p.standard == Some(cad_core::document::OriginPlane::Right))
            })
            .ok_or("the part has no Right Plane")?;
        let offset = x * right.frame[3][0].signum();
        self.offset_plane(&right.name.clone(), offset).await
    }

    /// Step 16: A groove along the cover's front (Cut-Sweep): a path of one
    /// line on its top, a circle on a plane square to it at its start;
    /// half the circle cuts the 2 mm top, a rounded channel 24 mm long.
    async fn groove(&mut self) -> Step<()> {
        self.step = "the groove's path";
        let (x0, x1, y, z) = (8.0, 32.0, -20.0, 12.0);
        let top = self.cover_top().await?;
        let (path, frame) = self.sketch_on_face(&top).await?;
        let (a, b) = (frame.local3([x0, y, z]), frame.local3([x1, y, z]));
        let mut ops = vec![line(a, b)];
        ops.extend(along(a, b, 0));
        self.apply(&path, "Groove path", ops).await?;
        self.step = "the groove's profile";
        let plane = self.plane_at_x(x0).await?;
        let (profile, frame) = self.sketch_on_ref_plane(&plane).await?;
        let centre = frame.local3([x0, y, z]);
        self.apply(&profile, "Groove", circle_ops(centre, 1.2))
            .await?;
        self.step = "the groove";
        let made = self
            .call(
                sweep_call(profile, feature::PickRef::whole(path)).with_choice("operation", "cut"),
            )
            .await?;
        if made.operation != Some(feature::Operation::Cut) {
            return Err(format!("the groove made {:?}, not a cut", made.operation));
        }
        Ok(())
    }

    /// Step 17: A dimple in the cover's top (Cut-Loft): a 8 x 3 rectangle on
    /// the top face lofted to a 2 mm circle on a plane 1.5 mm under it,
    /// not through the 2 mm wall.
    async fn dimple(&mut self) -> Step<()> {
        self.step = "the dimple's sketches";
        let (cx, cy) = (20.0, -15.5);
        let top = self.cover_top().await?;
        let (wide, frame) = self.sketch_on_face(&top).await?;
        let corners = [
            [cx - 4.0, cy - 1.5],
            [cx + 4.0, cy - 1.5],
            [cx + 4.0, cy + 1.5],
            [cx - 4.0, cy + 1.5],
        ]
        .map(|[x, y]| frame.local3([x, y, 12.0]));
        self.apply(&wide, "Dimple top", rectangle_ops(corners))
            .await?;
        let plane = self.plane(10.5).await?;
        let (narrow, frame) = self.sketch_on_ref_plane(&plane).await?;
        self.apply(
            &narrow,
            "Dimple bottom",
            circle_ops(frame.local3([cx, cy, 10.5]), 1.0),
        )
        .await?;
        self.step = "the dimple";
        let whole = feature::PickRef::whole;
        let made = self
            .call(loft_call(&[whole(wide), whole(narrow)]).with_choice("operation", "cut"))
            .await?;
        if made.operation != Some(feature::Operation::Cut) {
            return Err(format!("the dimple made {:?}, not a cut", made.operation));
        }
        Ok(())
    }

    /// Step 18: A ring groove round the knob's stem (Cut-Revolve): a small
    /// rectangle on the Front Plane, half in the stem, turned once about
    /// the knob's own centerline; 1.2 mm deep into the 2 mm wall.
    async fn ring_groove(&mut self) -> Step<()> {
        self.step = "the ring groove's sketch";
        let x0 = -8.0;
        let (s, frame) = self.sketch_on_plane(sketch::BasePlane::Xz).await?;
        let p = [
            [x0 + 3.8, 13.5],
            [x0 + 5.5, 13.5],
            [x0 + 5.5, 14.5],
            [x0 + 3.8, 14.5],
        ]
        .map(|[x, z]| frame.local3([x, 0.0, z]));
        let axis = (frame.local3([x0, 0.0, 11.0]), frame.local3([x0, 0.0, 23.0]));
        let mut ops = rectangle_ops(p);
        ops.push(SketchOp::AddGeometry {
            geometry: Geometry::Line {
                start: axis.0,
                end: axis.1,
            },
            construction: true,
        });
        ops.extend(along(axis.0, axis.1, 4));
        self.apply(&s, "Ring groove", ops).await?;
        self.step = "the ring groove";
        let made = self
            .call(revolve_call(s.clone(), "Geo4").with_choice("operation", "cut"))
            .await?;
        if made.operation != Some(feature::Operation::Cut) {
            return Err(format!(
                "the ring groove made {:?}, not a cut",
                made.operation
            ));
        }
        Ok(())
    }

    /// Step 19: A sleeve round the knob's stem (Surface-Revolve): one line on
    /// the Front Plane turned about the knob's centerline, a flared
    /// collar of a surface body 0.5 to 1 mm off the stem.
    async fn sleeve(&mut self) -> Step<ObjectName> {
        let mut known = self.body_ids().await?;
        self.step = "the sleeve's sketch";
        let x0 = -8.0;
        let (s, frame) = self.sketch_on_plane(sketch::BasePlane::Xz).await?;
        let (foot, top) = (
            frame.local3([x0 + 6.0, 0.0, 15.0]),
            frame.local3([x0 + 4.5, 0.0, 20.0]),
        );
        let axis = (frame.local3([x0, 0.0, 11.0]), frame.local3([x0, 0.0, 23.0]));
        let mut ops = vec![
            line(foot, top),
            SketchOp::AddGeometry {
                geometry: Geometry::Line {
                    start: axis.0,
                    end: axis.1,
                },
                construction: true,
            },
        ];
        for (end, at) in [(PointPos::Start, foot), (PointPos::End, top)] {
            ops.push(dimension(
                ConstraintKind::DistanceX,
                origin(),
                Some(new(0, end)),
                at[0],
            ));
            ops.push(dimension(
                ConstraintKind::DistanceY,
                origin(),
                Some(new(0, end)),
                at[1],
            ));
        }
        ops.extend(along(axis.0, axis.1, 1));
        self.apply(&s, "Sleeve", ops).await?;
        self.step = "the sleeve";
        self.call(revolve_call(s.clone(), "Geo1").with_choice("result", "surface"))
            .await?;
        self.new_body(&mut known).await
    }

    /// Step 20: A curved ramp in the pocket (Surface-Sweep): a 10 mm line
    /// across the top of a quarter circle on the Front Plane, swept down
    /// it to the pocket's floor: a ribbon rising 10 mm from z = 7, as a
    /// surface body. It sweeps along a Projected Curve
    /// of the quarter circle and its plan on Top, a straight line under
    /// it: where the two cross is the quarter circle itself. The curve is
    /// hidden: shown, it runs down the ribbon's middle.
    async fn ramp(&mut self) -> Step<()> {
        self.step = "the ramp's path";
        let (cx, floor, r) = (22.0, 7.0, 10.0);
        let (path, frame) = self.sketch_on_plane(sketch::BasePlane::Xz).await?;
        let (centre, top, foot) = (
            frame.local3([cx, 0.0, floor]),
            frame.local3([cx, 0.0, floor + r]),
            frame.local3([cx - r, 0.0, floor]),
        );
        let ops = vec![
            add(Geometry::Arc {
                center: centre,
                radius: r,
                start_angle: PI / 2.0,
                end_angle: PI,
            }),
            dimension(
                ConstraintKind::DistanceX,
                origin(),
                Some(new(0, PointPos::Mid)),
                centre[0],
            ),
            dimension(
                ConstraintKind::DistanceY,
                origin(),
                Some(new(0, PointPos::Mid)),
                centre[1],
            ),
            dimension(ConstraintKind::Radius, edge_new(0), None, r),
            dimension(
                ConstraintKind::DistanceX,
                origin(),
                Some(new(0, PointPos::Start)),
                top[0],
            ),
            dimension(
                ConstraintKind::DistanceY,
                origin(),
                Some(new(0, PointPos::End)),
                foot[1],
            ),
        ];
        self.apply(&path, "Ramp path", ops).await?;
        self.step = "the ramp's plan";
        let (plan, frame) = self.sketch_on_plane(sketch::BasePlane::Xy).await?;
        let (a, b) = (
            frame.local3([cx - r - 2.0, 0.0, 0.0]),
            frame.local3([cx + 2.0, 0.0, 0.0]),
        );
        let mut ops = vec![line(a, b)];
        ops.extend(along(a, b, 0));
        self.apply(&plan, "Ramp plan", ops).await?;
        self.step = "the ramp's curve";
        let curve = self
            // the arc first: the curve runs down it, as the path did
            .call(
                feature::ToolCall::of(&cad_tools::PROJECTED_CURVE)
                    .with_picks("sketches", [path, plan].map(feature::PickRef::whole)),
            )
            .await?
            .feature;
        self.k
            .object_set_visible(self.doc, &curve, false)
            .await
            .map_err(text)?;
        self.step = "the ramp's profile";
        let plane = self.plane_at_x(cx).await?;
        let (profile, frame) = self.sketch_on_ref_plane(&plane).await?;
        let (a, b) = (
            frame.local3([cx, -5.0, floor + r]),
            frame.local3([cx, 5.0, floor + r]),
        );
        let mut ops = vec![line(a, b)];
        ops.extend(along(a, b, 0));
        self.apply(&profile, "Ramp", ops).await?;
        self.step = "the ramp";
        self.call(
            sweep_call(profile, feature::PickRef::of(curve, "Edge1"))
                .with_choice("result", "surface"),
        )
        .await?;
        Ok(())
    }

    /// The sleeve cut open at the front (20): a Cut by
    /// a sketch, a line through its axis (x = -8) on the Top Plane, swept
    /// up through it; its front half deleted by a point on its cone
    /// (radius 5.25 half way up, z = 17.5).
    async fn sleeve_cut(&mut self, sleeve: &ObjectName) -> Step<()> {
        self.step = "the sleeve cut's sketch";
        let (s, frame) = self.sketch_on_plane(sketch::BasePlane::Xy).await?;
        let (a, b) = (frame.local([-16.0, 0.0], 0.0), frame.local([0.0, 0.0], 0.0));
        self.apply(
            &s,
            "Sleeve cut",
            vec![
                line(a, b),
                relation(ConstraintKind::Horizontal, edge_new(0), None),
                relation(
                    ConstraintKind::PointOnCurve,
                    new(0, PointPos::Start),
                    Some(edge(GeoId::H_AXIS)),
                ),
                dimension(
                    ConstraintKind::DistanceX,
                    origin(),
                    Some(new(0, PointPos::Start)),
                    a[0],
                ),
                dimension(ConstraintKind::Distance, edge_new(0), None, b[0] - a[0]),
            ],
        )
        .await?;
        self.step = "the sleeve cut";
        self.call(cut_call(s, sleeve, &[[-8.0, -5.25, 17.5]]))
            .await?;
        Ok(())
    }

    /// A dome in the hollow (21), seen from below: a band
    /// of a ball of radius 4 about (0, -14, 1), from its equator up to 45°,
    /// a Surface-Revolve of an arc on the Right Plane; its top closed by
    /// Velar, Velarium's fill, tangent to the band and through a guide
    /// point at the ball's top: the ball's cap again.
    async fn dome(&mut self) -> Step<()> {
        let mut known = self.body_ids().await?;
        self.step = "the dome's sketch";
        let (y, z, r) = (-14.0, 1.0, 4.0);
        let lift = r * std::f64::consts::FRAC_1_SQRT_2;
        let (s, frame) = self.sketch_on_plane(sketch::BasePlane::Yz).await?;
        let centre = frame.local3([0.0, y, z]);
        let (equator, upper) = (
            frame.local3([0.0, y + r, z]),
            frame.local3([0.0, y + lift, z + lift]),
        );
        // counter-clockwise from its start, whichever way the frame turns
        let angle = |p: Point2| (p[1] - centre[1]).atan2(p[0] - centre[0]);
        let (start, end) = if (angle(upper) - angle(equator)).rem_euclid(2.0 * PI) < PI {
            (equator, upper)
        } else {
            (upper, equator)
        };
        let axis = (
            frame.local3([0.0, y, z - 1.0]),
            frame.local3([0.0, y, z + r + 1.0]),
        );
        // an end held by the distance that moves as the arc turns there:
        // where it is level with the centre, across; where above, along
        let end_at = |pos: PointPos, at: Point2| {
            let a = angle(at);
            if a.sin().abs() > a.cos().abs() {
                dimension(
                    ConstraintKind::DistanceX,
                    origin(),
                    Some(new(0, pos)),
                    at[0],
                )
            } else {
                dimension(
                    ConstraintKind::DistanceY,
                    origin(),
                    Some(new(0, pos)),
                    at[1],
                )
            }
        };
        let mut ops = vec![
            add(Geometry::Arc {
                center: centre,
                radius: r,
                start_angle: angle(start),
                end_angle: angle(end),
            }),
            SketchOp::AddGeometry {
                geometry: Geometry::Line {
                    start: axis.0,
                    end: axis.1,
                },
                construction: true,
            },
            dimension(ConstraintKind::Radius, edge_new(0), None, r),
            dimension(
                ConstraintKind::DistanceX,
                origin(),
                Some(new(0, PointPos::Mid)),
                centre[0],
            ),
            dimension(
                ConstraintKind::DistanceY,
                origin(),
                Some(new(0, PointPos::Mid)),
                centre[1],
            ),
            end_at(PointPos::Start, start),
            end_at(PointPos::End, end),
        ];
        ops.extend(along(axis.0, axis.1, 1));
        self.apply(&s, "Dome", ops).await?;
        self.step = "the dome";
        self.call(revolve_call(s.clone(), "Geo1").with_choice("result", "surface"))
            .await?;
        let band = self.new_body(&mut known).await?;
        // a point the cap passes through, at the ball's
        // top, where the cap passes anyway: the ball still
        self.step = "the dome's guide";
        let (g, frame) = self.sketch_on_plane(sketch::BasePlane::Yz).await?;
        let top = frame.local3([0.0, y, z + r]);
        self.apply(
            &g,
            "Dome top",
            vec![
                add(Geometry::Point { at: top }),
                dimension(
                    ConstraintKind::DistanceX,
                    origin(),
                    Some(new(0, PointPos::Start)),
                    top[0],
                ),
                dimension(
                    ConstraintKind::DistanceY,
                    origin(),
                    Some(new(0, PointPos::Start)),
                    top[1],
                ),
            ],
        )
        .await?;
        self.step = "the dome's cap";
        let rim = self
            .edges_in(&self.body(&band).await?, |p| {
                p.iter().all(|q| near(q[2], z + lift))
            })
            .await?;
        self.call(velar_call(
            &rim,
            Meets::Tangent,
            &[feature::ElementRef {
                object: g,
                element: ElementName("Start0".into()),
            }],
        ))
        .await?;
        Ok(())
    }

    /// A feature by its label in the tree.
    async fn feature_labelled(&self, label: &str) -> Step<ObjectName> {
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        tree.part
            .as_ref()
            .and_then(|p| p.features.iter().find(|f| f.label == label))
            .map(|f| f.name.clone())
            .ok_or_else(|| format!("no {label}"))
    }

    /// The shell (9): the whole part hollowed from below, 2 mm walls, as a
    /// moulded cover.
    async fn shell(&mut self) -> Step<()> {
        self.step = "the shell";
        let bottom = self
            .face(|c, n| near(c[2], 0.0) && near(n[2], -1.0))
            .await?;
        self.call(
            feature::ToolCall::of(&cad_tools::SHELL)
                .with_picks(
                    "faces",
                    [feature::PickRef::of(self.part.clone(), bottom.as_str())],
                )
                .with_param("thickness", 2.0)
                .with_choice("walls", "inward"),
        )
        .await?;
        Ok(())
    }

    async fn run_surfaces(&mut self) -> Step<()> {
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        self.part = tree
            .part
            .as_ref()
            .map(|p| p.name.clone())
            .ok_or("the new document has no part")?;
        let right = self.origin_plane(|o| o.yz_plane.clone()).await?;
        let front = self.origin_plane(|o| o.xz_plane.clone()).await?;
        // the bodies made so far, to tell each new one, and what each is
        let (mut known, mut bodies) = (vec![], vec![]);
        // 1. the wing, ruled through the tips and the root
        self.step = "the wing";
        let mut sections = vec![];
        for x in [-WING_SPAN, 0.0, WING_SPAN] {
            let (s, frame) = if x == 0.0 {
                self.sketch_on_plane(sketch::BasePlane::Yz).await?
            } else {
                let plane = self.offset_plane(&right, x).await?;
                self.sketch_on_ref_plane(&plane).await?
            };
            self.apply(&s, "Airfoil", airfoil(&frame, &wing_section(x)))
                .await?;
            sections.push(s);
        }
        self.loft(&sections, true).await?;
        bodies.push((self.new_body(&mut known).await?, "Wing", WING_LOOK));
        // 2. the elevons' bays out of the trailing edge, and the elevons
        // in them, the section's part behind the hinge
        self.step = "the elevon bays";
        let (bays, _) = self.sketch_on_plane(sketch::BasePlane::Xy).await?;
        let mut ops = vec![];
        for side in [1.0, -1.0] {
            let [a, b] = ELEVON.map(|x| {
                let s = wing_section(side * x);
                [side * x, s.le[1] + HINGE * s.chord]
            });
            let c = [a, b, [b[0], b[1] + 200.0], [a[0], a[1] + 200.0]];
            ops.extend((0..4).map(|i| line(c[i], c[(i + 1) % 4])));
        }
        self.apply(&bays, "Elevon Bays", ops).await?;
        self.extrude(
            &bays,
            vec![],
            feature::Operation::Cut,
            Ends::MidPlane(200.0),
        )
        .await?;
        // named from the pilot's seat, the nose at -Y: L on +X, R on -X
        // (built in that order, +X first, as before)
        for (side, label) in [(1.0, "Elevon L"), (-1.0, "Elevon R")] {
            self.step = "the elevons";
            let mut ends = vec![];
            for x in ELEVON {
                let plane = self.offset_plane(&right, side * x).await?;
                let (s, frame) = self.sketch_on_ref_plane(&plane).await?;
                let section = wing_section(side * x);
                let from = HINGE + HINGE_GAP / section.chord;
                self.apply(&s, "Elevon", airfoil_aft(&frame, &section, from))
                    .await?;
                ends.push(s);
            }
            // its ends on the bay's sides: apart, Merge result off
            self.loft_apart(&ends, true).await?;
            bodies.push((self.new_body(&mut known).await?, label, ELEVON_LOOK));
        }
        // 3. the winglets, from the tips, curling up; on them, apart
        self.step = "the winglets";
        let tip = wing_section(WING_SPAN);
        let curl = self.plane(tip.le[2] + WINGLET_CURL).await?;
        let top = self.plane(tip.le[2] + WINGLET_CURL + WINGLET_RISE).await?;
        for (side, label) in [(1.0, "Winglet L"), (-1.0, "Winglet R")] {
            let root = self.offset_plane(&right, side * WING_SPAN).await?;
            let mut sections = vec![];
            for (plane, section) in [&root, &curl, &top].into_iter().zip(winglet_sections(side)) {
                let (s, frame) = self.sketch_on_ref_plane(plane).await?;
                self.apply(&s, "Airfoil", airfoil(&frame, &section)).await?;
                sections.push(s);
            }
            self.loft_apart(&sections, false).await?;
            bodies.push((self.new_body(&mut known).await?, label, WINGLET_LOOK));
        }
        // 4. what the pod holds, before it: the pitot tube, the camera, the
        // GPS, the motor and the propeller
        self.step = "the pitot";
        let [nose, eye, .., tail] = POD.map(|s| s[0]);
        let nose_plane = self.station(&front, nose).await?;
        let (pitot, frame) = self.sketch_on_ref_plane(&nose_plane).await?;
        self.apply(
            &pitot,
            "Circle",
            vec![add(Geometry::Circle {
                center: frame.local3([0.0, nose, POD[0][3]]),
                radius: 2.5,
            })],
        )
        .await?;
        self.extrude(
            &pitot,
            vec![],
            feature::Operation::Add,
            blind(frame.toward([0.0, -1.0, 0.0], 45.0)),
        )
        .await?;
        bodies.push((self.new_body(&mut known).await?, "Pitot", PITOT_LOOK));
        self.step = "the camera";
        let eye_plane = self.station(&front, eye).await?;
        let (camera, frame) = self.sketch_on_ref_plane(&eye_plane).await?;
        let [x, z0, z1] = CAMERA;
        let lens_z = (z0 + z1) / 2.0;
        self.apply(
            &camera,
            "Rounded Rectangle",
            rounded_rectangle(frame.local3([0.0, eye, lens_z]), [x, (z1 - z0) / 2.0], 4.0),
        )
        .await?;
        self.extrude(
            &camera,
            vec![],
            feature::Operation::Add,
            blind(frame.toward([0.0, 1.0, 0.0], 22.0)),
        )
        .await?;
        let camera_id = self.new_body(&mut known).await?;
        bodies.push((camera_id.clone(), "Camera", CAMERA_LOOK));
        // the lens, on the camera's face (it is on the station): added to
        // it, which it touches
        let (lens, frame) = self.sketch_on_ref_plane(&eye_plane).await?;
        self.apply(
            &lens,
            "Circle",
            vec![add(Geometry::Circle {
                center: frame.local3([0.0, eye, lens_z]),
                radius: 7.0,
            })],
        )
        .await?;
        self.extrude(
            &lens,
            vec![],
            feature::Operation::Add,
            blind(frame.toward([0.0, -1.0, 0.0], LENS)),
        )
        .await?;
        // its cover glass: the lens's front copied a
        // little ahead of it (Offset Surface), a millimetre wider all
        // round (Extend Surface, Linear: the disc's edge is trimmed
        // across its plane), thickened into a clear disc of its own
        self.step = "the lens glass";
        let lens_front = self
            .face_in(&self.body(&camera_id).await?, |c, n| {
                near(c[1], eye - LENS) && n[1] < -0.99
            })
            .await?;
        self.call(
            feature::ToolCall::of(&cad_tools::OFFSET_SURFACE)
                .with_picks("faces", [feature::PickRef::from(&lens_front)])
                .with_param("distance", GLASS[0]),
        )
        .await?;
        let sheet = self.new_body(&mut known).await?;
        let rim = self
            .edges_in(&self.body(&sheet).await?, |p| {
                p.iter().all(|q| near(q[1], eye - LENS - GLASS[0]))
            })
            .await?;
        self.call(
            feature::ToolCall::of(&cad_tools::EXTEND_SURFACE)
                .with_picks("edges", rim.iter().map(feature::PickRef::from))
                .with_param("distance", GLASS[1])
                .with_choice("extension", "linear"),
        )
        .await?;
        let glass = self.thicken(&sheet, GLASS[2], |axis| axis[1] < 0.0).await?;
        known.push(glass.clone());
        bodies.push((glass, "Lens Glass", GLASS_LOOK));
        self.step = "the GPS";
        let [y, r, z0, h] = GPS;
        let seat = self.plane(z0).await?;
        let (puck, frame) = self.sketch_on_ref_plane(&seat).await?;
        self.apply(
            &puck,
            "Circle",
            vec![add(Geometry::Circle {
                center: frame.local3([0.0, y, z0]),
                radius: r,
            })],
        )
        .await?;
        self.extrude(
            &puck,
            vec![],
            feature::Operation::Add,
            blind(frame.toward([0.0, 0.0, 1.0], h)),
        )
        .await?;
        let gps = self.new_body(&mut known).await?;
        bodies.push((gps.clone(), "GPS", GPS_LOOK));
        let top = self
            .edges_in(&self.body(&gps).await?, |p| {
                p.iter()
                    .all(|q| near(q[2], z0 + h) && near(q[0].hypot(q[1] - y), r))
            })
            .await?;
        self.call(fillet_call(top, 4.0)).await?;
        // a 3S pack under the GPS and over the wing's root, its edges along
        // the pod rounded; inside the pod, so Flight counts its weight only
        self.step = "the battery";
        let [y, length, half, z0, height, round] = BATTERY;
        let pack_plane = self.station(&front, y).await?;
        let (pack, frame) = self.sketch_on_ref_plane(&pack_plane).await?;
        self.apply(
            &pack,
            "Rounded Rectangle",
            rounded_rectangle(
                frame.local3([0.0, y, z0 + height / 2.0]),
                [half, height / 2.0],
                round,
            ),
        )
        .await?;
        self.extrude(
            &pack,
            vec![],
            feature::Operation::Add,
            blind(frame.toward([0.0, 1.0, 0.0], length)),
        )
        .await?;
        let battery = self.new_body(&mut known).await?;
        bodies.push((battery.clone(), "Battery", BATTERY_LOOK));
        self.step = "the motor";
        let tail_plane = self.station(&front, tail).await?;
        let (motor, frame) = self.sketch_on_ref_plane(&tail_plane).await?;
        self.apply(
            &motor,
            "Circle",
            vec![add(Geometry::Circle {
                center: frame.local3([0.0, tail, AXIS]),
                radius: MOTOR[0],
            })],
        )
        .await?;
        self.extrude(
            &motor,
            vec![],
            feature::Operation::Add,
            blind(frame.toward([0.0, 1.0, 0.0], MOTOR[1])),
        )
        .await?;
        let motor = self.new_body(&mut known).await?;
        bodies.push((motor.clone(), "Motor", MOTOR_LOOK));
        let back = tail + MOTOR[1];
        let ring = |y: f64, r: f64| {
            move |p: &[[f64; 3]]| {
                p.iter()
                    .all(|q| near(q[1], y) && near(q[0].hypot(q[2] - AXIS), r))
            }
        };
        let rim = self
            .edges_in(&self.body(&motor).await?, ring(back, MOTOR[0]))
            .await?;
        self.call(chamfer_call(rim, 2.0)).await?;
        // on the motor's back face, a body of its own (Merge result off)
        self.step = "the spinner";
        let face = self
            .face_in(&self.body(&motor).await?, |c, n| {
                near(c[1], back) && n[1] > 0.99
            })
            .await?;
        let (spinner, frame) = self
            .sketch(sketch::SketchSupport::Face {
                object: face.object,
                element: face.element,
            })
            .await?;
        let start = frame.0.origin[1];
        if !near(start, back) {
            return Err(format!(
                "the spinner's sketch is at y {start}, not on the motor's back"
            ));
        }
        self.apply(
            &spinner,
            "Circle",
            vec![add(Geometry::Circle {
                center: frame.local3([0.0, start, AXIS]),
                radius: SPINNER[0],
            })],
        )
        .await?;
        self.extrude_apart(&spinner, blind(frame.toward([0.0, 1.0, 0.0], SPINNER[1])))
            .await?;
        let propeller = self.new_body(&mut known).await?;
        bodies.push((propeller.clone(), "Propeller", PROPELLER_LOOK));
        let end = self
            .edges_in(
                &self.body(&propeller).await?,
                ring(start + SPINNER[1], SPINNER[0]),
            )
            .await?;
        self.call(fillet_call(end, SPINNER[2])).await?;
        self.step = "the blades";
        let hub = [0.0, start + SPINNER[1] / 2.0 - 2.0, AXIS];
        for side in [1.0, -1.0] {
            let mut sections = vec![];
            for section in blade_sections(side, hub) {
                let plane = self.offset_plane(&right, section.le[0]).await?;
                let (s, frame) = self.sketch_on_ref_plane(&plane).await?;
                self.apply(&s, "Airfoil", airfoil(&frame, &section)).await?;
                sections.push(s);
            }
            self.loft(&sections, false).await?;
        }
        // 5. the pod: a loft of its stations, its ends filled, knitted
        self.step = "the pod";
        let mut stations = vec![];
        for (i, [y, a, b, c]) in POD.into_iter().enumerate() {
            let plane = match i {
                0 => nose_plane.clone(),
                1 => eye_plane.clone(),
                5 => tail_plane.clone(),
                _ => self.station(&front, y).await?,
            };
            let (s, frame) = self.sketch_on_ref_plane(&plane).await?;
            let at = |x: f64, z: f64| frame.local3([x, y, z]);
            self.apply(
                &s,
                "Half Ellipses",
                vec![
                    half_ellipse(vec![
                        at(a, c),
                        at(a, c + b),
                        at(0.0, c + b),
                        at(-a, c + b),
                        at(-a, c),
                    ])
                    .0,
                    half_ellipse(vec![
                        at(-a, c),
                        at(-a, c - b),
                        at(0.0, c - b),
                        at(a, c - b),
                        at(a, c),
                    ])
                    .0,
                ],
            )
            .await?;
            stations.push(feature::PickRef::whole(s));
        }
        self.call(
            loft_call(&stations)
                .with_choice("operation", "add")
                .with_choice("result", "surface"),
        )
        .await?;
        let skin = self.new_body(&mut known).await?;
        // the ends: a station's halves, away from what stands on it
        let ends = |[y, _, _, c]: [f64; 4], past: f64| {
            move |p: &[[f64; 3]]| {
                p.iter()
                    .all(|q| near(q[1], y) && q[0].hypot(q[2] - c) > past)
            }
        };
        // a Velar round a loop of edges (the app's one fill)
        let fill =
            |edges: Vec<feature::ElementRef>, contact: Meets| velar_call(&edges, contact, &[]);
        // the nose flat for now: filled again round once knitted (Delete
        // Face, below)
        self.step = "the nose";
        let skin = self.body(&skin).await?;
        let rim = self.edges_in(&skin, ends(POD[0], 5.0)).await?;
        self.call(fill(rim, Meets::Contact)).await?;
        self.step = "the tail";
        let rim = self.edges_in(&skin, ends(POD[5], MOTOR[0] + 1.0)).await?;
        self.call(fill(rim, Meets::Contact)).await?;
        self.step = "the pod's knit";
        let skins = self.surface_bodies().await?;
        self.call(
            feature::ToolCall::of(&cad_tools::KNIT)
                .with_picks("surfaces", skins.into_iter().map(feature::PickRef::whole))
                .with_choice("knit_result", "solid"),
        )
        .await?;
        let pod = self.new_body(&mut known).await?;
        bodies.push((pod.clone(), "Pod", POD_LOOK));
        // the flat nose taken out and filled again, tangent to the skin
        // round it (Delete Face, Fill)
        self.step = "the nose's fill";
        let nose = self
            .face_in(&self.body(&pod).await?, |c, n| {
                near(c[1], POD[0][0]) && n[1] < -0.99
            })
            .await?;
        self.call(
            feature::ToolCall::of(&cad_tools::DELETE_FACE)
                .with_picks("faces", [feature::PickRef::from(&nose)])
                .with_choice("delete_option", "fill")
                .with_switch("tangent", true),
        )
        .await?;
        let rim = self
            .edges_in(&self.body(&pod).await?, ends(POD[5], MOTOR[0] + 1.0))
            .await?;
        self.call(fillet_call(rim, 3.0)).await?;
        // 6. the canopy: a network over its rim, its base filled, knitted
        self.step = "the canopy's rim";
        let rim_plane = self.plane(CANOPY_RIM).await?;
        let (rim, frame) = self.sketch_on_ref_plane(&rim_plane).await?;
        // right, back, left, front
        let arcs: [[f64; 2]; 4] = [[-50.0, 50.0], [50.0, 130.0], [130.0, 230.0], [230.0, 310.0]];
        self.apply(
            &rim,
            "Ellipse Arcs",
            arcs.iter()
                .map(|[from, to]| {
                    ellipse_arc(
                        |p| frame.local3([p[0], CANOPY[0] + p[1], CANOPY_RIM]),
                        [CANOPY[1], CANOPY[2]],
                        from.to_radians(),
                        to.to_radians(),
                    )
                })
                .collect(),
        )
        .await?;
        let curve = |object: &ObjectName, geo: usize| feature::ElementRef {
            object: object.clone(),
            element: ElementName(format!("Geo{geo}")),
        };
        let pierce = |geo: usize, pos, target: &sketch::UnderlayItem| SketchOp::Pierce {
            point: new(geo, pos),
            object: target.source.object.clone(),
            element: target.source.element.clone(),
        };
        // the rim's curves as a sketch sees them under it (the app pierces
        // what it shows): the back and front cross the Right Plane behind
        // and before the middle
        self.step = "the canopy's spine";
        let (spine, frame) = self.sketch_on_plane(sketch::BasePlane::Yz).await?;
        let under = self.curves_under(&spine, &rim).await?;
        let back = one_curve(&under, &frame, |p| p[1] > CANOPY[0])?;
        let ahead = one_curve(&under, &frame, |p| p[1] < CANOPY[0])?;
        self.apply(
            &spine,
            "Curve (Control Point)",
            vec![
                bezier(
                    CANOPY_SPINE
                        .iter()
                        .map(|[y, z]| frame.local3([0.0, *y, *z]))
                        .collect(),
                ),
                SketchOp::ShowControlPoints {
                    geo: pending_geo(0),
                },
                pierce(0, PointPos::Start, &back),
                pierce(0, PointPos::End, &ahead),
            ],
        )
        .await?;
        self.step = "the canopy";
        let through = |object: &ObjectName, geo: usize| row(&curve(object, geo), Meets::Contact);
        self.call(boundary_call(
            &[through(&rim, 0), through(&spine, 0), through(&rim, 2)],
            &[through(&rim, 1), through(&rim, 3)],
        ))
        .await?;
        let dome = self.new_body(&mut known).await?;
        let base = self
            .edges_in(&self.body(&dome).await?, |p| {
                p.iter().all(|q| {
                    near(q[2], CANOPY_RIM)
                        && q[0].abs() < CANOPY[1] + 1.0
                        && (q[1] - CANOPY[0]).abs() < CANOPY[2] + 1.0
                })
            })
            .await?;
        self.call(fill(base, Meets::Contact)).await?;
        let skins = self.surface_bodies().await?;
        self.call(
            feature::ToolCall::of(&cad_tools::KNIT)
                .with_picks("surfaces", skins.into_iter().map(feature::PickRef::whole))
                .with_choice("knit_result", "solid"),
        )
        .await?;
        let canopy = self.new_body(&mut known).await?;
        bodies.push((canopy.clone(), "Canopy", CANOPY_LOOK));
        // 7. named, in their materials; a bought part's weight and a
        // shell's typed over them
        self.step = "the materials";
        self.dress(&bodies).await?;
        self.step = "the weights";
        self.type_masses(&[(battery, BATTERY_MASS), (canopy, CANOPY_MASS)])
            .await
    }

    /// Types each body's mass over its material's (kg), as Mass
    /// Properties does: one step each.
    async fn type_masses(&self, typed: &[(ObjectName, f64)]) -> Step<()> {
        use cad_core::mass::MassOverride;
        use cad_protocol::methods::part::{BodyChange, SetBodiesParams};
        for (id, kg) in typed {
            let name = self.body(id).await?;
            self.k
                .part_set_bodies(SetBodiesParams {
                    doc: self.doc,
                    bodies: vec![name],
                    change: BodyChange::Mass(Some(MassOverride {
                        mass: Some(*kg),
                        ..Default::default()
                    })),
                    part: false,
                    step: None,
                })
                .await
                .map_err(text)?;
        }
        Ok(())
    }

    /// A ruled or smooth solid Loft through sketches, added: merged into
    /// what it touches, or with `merge` off a body of its own.
    async fn loft(&self, sketches: &[ObjectName], ruled: bool) -> Step<feature::FeatureResult> {
        self.loft_merged(sketches, ruled, true).await
    }

    /// `loft` with Merge result off.
    async fn loft_apart(
        &self,
        sketches: &[ObjectName],
        ruled: bool,
    ) -> Step<feature::FeatureResult> {
        self.loft_merged(sketches, ruled, false).await
    }

    async fn loft_merged(
        &self,
        sketches: &[ObjectName],
        ruled: bool,
        merge: bool,
    ) -> Step<feature::FeatureResult> {
        let profiles: Vec<feature::PickRef> = sketches
            .iter()
            .cloned()
            .map(feature::PickRef::whole)
            .collect();
        self.call(
            loft_call(&profiles)
                .with_choice("operation", "add")
                .with_switch("ruled", ruled)
                .with_switch("merge", merge),
        )
        .await
    }

    /// A plane across the part at `y`, off the Front Plane (whose normal
    /// is -Y).
    async fn station(&self, front: &ObjectName, y: f64) -> Step<ObjectName> {
        self.offset_plane(front, -y).await
    }

    /// The bodies' lasting ids.
    async fn body_ids(&self) -> Step<Vec<ObjectName>> {
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        Ok(tree
            .part
            .map(|p| p.bodies.into_iter().map(|b| b.id).collect())
            .unwrap_or_default())
    }

    /// The one body that is not among `known`, which it joins: the body
    /// a feature has just made.
    async fn new_body(&self, known: &mut Vec<ObjectName>) -> Step<ObjectName> {
        let now = self.body_ids().await?;
        let found: Vec<_> = now.iter().filter(|b| !known.contains(b)).cloned().collect();
        *known = now;
        match <[_; 1]>::try_from(found) {
            Ok([body]) => Ok(body),
            Err(other) => Err(format!("expected one new body, found {}", other.len())),
        }
    }

    /// A body's object at the bar, by its lasting id: what its own
    /// elements are named on.
    async fn body(&self, id: &ObjectName) -> Step<ObjectName> {
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        tree.part
            .and_then(|p| p.bodies.into_iter().find(|b| &b.id == id))
            .map(|b| b.name)
            .ok_or_else(|| format!("{id} is no longer a body"))
    }

    /// The surface bodies, to knit.
    async fn surface_bodies(&self) -> Step<Vec<ObjectName>> {
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        Ok(tree
            .part
            .map(|p| {
                p.bodies
                    .into_iter()
                    .filter(|b| b.kind == cad_core::document::BodyKind::Surface)
                    .map(|b| b.name)
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Names each body and gives it its material and finish, as the
    /// Outliner and the Materials tab do: the bodies that share one, at
    /// once.
    async fn dress(&self, bodies: &[(ObjectName, &str, Dress)]) -> Step<()> {
        use cad_protocol::methods::part::{BodyChange, SetBodiesParams};
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        let now = tree.part.map(|p| p.bodies).unwrap_or_default();
        let name = |id: &ObjectName| {
            now.iter()
                .find(|b| &b.id == id)
                .map(|b| b.name.clone())
                .ok_or_else(|| format!("{id} is no longer a body"))
        };
        let mut changes: Vec<(BodyChange, Vec<ObjectName>)> = vec![];
        for (id, label, (material, finish)) in bodies {
            let name = name(id)?;
            let wanted = [
                Some(BodyChange::Label(Some(label.to_string()))),
                Some(BodyChange::Material(Some(material.to_string()))),
                finish.map(|f| BodyChange::Finish(Some(f.into()))),
            ];
            for change in wanted.into_iter().flatten() {
                match changes.iter_mut().find(|(c, _)| c == &change) {
                    Some((_, names)) => names.push(name.clone()),
                    None => changes.push((change, vec![name.clone()])),
                }
            }
        }
        for (change, names) in changes {
            self.k
                .part_set_bodies(SetBodiesParams {
                    doc: self.doc,
                    bodies: names,
                    change,
                    part: false,
                    step: None,
                })
                .await
                .map_err(text)?;
        }
        Ok(())
    }

    /// A standard plane, from the part's origin.
    async fn origin_plane(
        &self,
        which: impl Fn(&cad_core::document::PartOrigin) -> ObjectName,
    ) -> Step<ObjectName> {
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        tree.part
            .and_then(|p| p.origin)
            .map(|o| which(&o))
            .ok_or_else(|| "the part has no origin".into())
    }

    /// A reference plane `offset` from `base`.
    async fn offset_plane(&self, base: &ObjectName, offset: f64) -> Step<ObjectName> {
        Ok(self
            .call(offset_plane_call(base.clone(), offset))
            .await?
            .feature)
    }

    async fn top_plane(&self) -> Step<ObjectName> {
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        Ok(tree
            .part
            .and_then(|p| p.origin)
            .map(|o| o.xy_plane)
            .ok_or("the part has no Top Plane")?)
    }

    /// A reference plane `offset` above the Top Plane.
    async fn plane(&self, offset: f64) -> Step<ObjectName> {
        let top = self.top_plane().await?;
        Ok(self.call(offset_plane_call(top, offset)).await?.feature)
    }

    async fn sketch_on_ref_plane(&self, plane: &ObjectName) -> Step<(ObjectName, Frame)> {
        self.sketch(sketch::SketchSupport::Face {
            object: plane.clone(),
            element: ElementName(String::new()),
        })
        .await
    }

    // ------------------------------------------------------------- helpers

    async fn sketch_on_plane(&self, plane: sketch::BasePlane) -> Step<(ObjectName, Frame)> {
        self.sketch(sketch::SketchSupport::BasePlane { plane })
            .await
    }

    async fn sketch_on_face(&self, face: &ElementName) -> Step<(ObjectName, Frame)> {
        self.sketch(sketch::SketchSupport::Face {
            object: self.part.clone(),
            element: face.clone(),
        })
        .await
    }

    async fn sketch(&self, support: sketch::SketchSupport) -> Step<(ObjectName, Frame)> {
        let made = self
            .k
            .sketch_create(sketch::CreateParams {
                doc: self.doc,
                support,
                label: None,
            })
            .await
            .map_err(text)?;
        Ok((made.sketch, Frame(made.placement)))
    }

    /// Project Geometry on a face of the body's result: its edges, as
    /// construction geometry held to the model.
    async fn project(&self, s: &ObjectName, face: &ElementName) -> Step<SketchState> {
        let op = SketchOp::Project {
            object: self.part.clone(),
            element: face.clone(),
        };
        Ok(self.apply(s, "Project Geometry", vec![op]).await?.state)
    }

    /// What lies under sketch `s`, projected into it, matching `matches`:
    /// what the app snaps to while drawing.
    async fn underneath(
        &self,
        s: &ObjectName,
        matches: impl Fn(&Geometry) -> bool,
    ) -> Step<sketch::UnderlayItem> {
        let items = self
            .k
            .sketch_underlay(sketch::UnderlayParams {
                doc: self.doc,
                sketch: s.clone(),
                sketches: None,
                hidden: vec![],
                offered: vec![],
            })
            .await
            .map_err(text)?
            .items;
        let found: Vec<_> = items.into_iter().filter(|i| matches(&i.geometry)).collect();
        match <[_; 1]>::try_from(found) {
            Ok([item]) => Ok(item),
            Err(other) => Err(format!(
                "expected one such element underneath, found {}",
                other.len()
            )),
        }
    }

    /// The curves of sketch `of` as sketch `s` sees them under it (its
    /// vertices come too): what the app shows to pierce.
    async fn curves_under(
        &self,
        s: &ObjectName,
        of: &ObjectName,
    ) -> Step<Vec<sketch::UnderlayItem>> {
        let mine: Vec<sketch::UnderlayItem> = self
            .k
            .sketch_underlay(sketch::UnderlayParams {
                doc: self.doc,
                sketch: s.clone(),
                sketches: Some(vec![of.clone()]),
                hidden: vec![],
                offered: vec![],
            })
            .await
            .map_err(text)?
            .items
            .into_iter()
            .filter(|i| &i.source.object == of)
            .collect();
        // a sketch's curves: its shape's `EdgeN` (its
        // construction geometry `GeoN` beside them, an ellipse's axes
        // among it); every curve its geometry's `GeoN` on the app's
        // engine, whose underlay names another sketch's curves by geometry
        let shape = mine.iter().any(|i| i.source.element.0.starts_with("Edge"));
        let prefix = if shape { "Edge" } else { "Geo" };
        Ok(mine
            .into_iter()
            .filter(|i| i.source.element.0.starts_with(prefix))
            .collect())
    }

    async fn apply(
        &self,
        s: &ObjectName,
        name: &str,
        ops: Vec<SketchOp>,
    ) -> Step<sketch::ApplyResult> {
        let applied = self
            .k
            .sketch_apply(sketch::ApplyParams {
                doc: self.doc,
                sketch: s.clone(),
                name: cad_words::StepName::plain(name),
                ops,
                scope: Default::default(),
            })
            .await
            .map_err(text)?;
        let solve = &applied.state.solve;
        if solve.status != SolveStatus::Ok {
            return Err(format!("the solver says {:?}: {solve:?}", solve.status));
        }
        Ok(applied)
    }

    async fn extrude(
        &self,
        s: &ObjectName,
        regions: Vec<Point2>,
        operation: feature::Operation,
        end: Ends,
    ) -> Step<feature::FeatureResult> {
        self.call(extrude_call(s, &regions, operation, end)).await
    }

    /// A Boss-Extrude of a whole sketch with Merge result off: a body of
    /// its own though it touches another.
    async fn extrude_apart(&self, s: &ObjectName, end: Ends) -> Step<feature::FeatureResult> {
        self.call(extrude_call(s, &[], feature::Operation::Add, end).with_switch("merge", false))
            .await
    }

    /// A feature made by its tool's call, as [`Self::feature`].
    async fn call(&self, call: feature::ToolCall) -> Step<feature::FeatureResult> {
        let made = self
            .k
            .feature_create(feature::CreateParams {
                doc: self.doc,
                call,
                label: None,
                scope: feature::Scope::All,
                expressions: Default::default(),
                progress: None,
            })
            .await
            .map_err(text)?;
        if let Some(f) = made.recompute.failures.first() {
            return Err(f.message.english());
        }
        Ok(made)
    }

    /// A surface body made a solid `thickness` thick (Thicken), on the
    /// side `wanted` says of the arrow's way (Side 1's, along the
    /// surface's normal); the solid's body id.
    async fn thicken(
        &self,
        surface: &ObjectName,
        thickness: f64,
        wanted: impl Fn([f64; 3]) -> bool,
    ) -> Step<ObjectName> {
        let before = self.body_ids().await?;
        // a new body of each surface, on the side asked
        let call = |side: &str| {
            feature::ToolCall::of(&cad_tools::THICKEN)
                .with_picks("bodies", [feature::PickRef::whole(surface.clone())])
                .with_param("thickness", thickness)
                .with_choice("side", side)
                .with_choice("thicken_op", "add")
                .with_switch("thicken_merge", false)
        };
        let made = self.call(call("side1")).await?;
        if !made.axis.is_some_and(&wanted) {
            let again = self
                .k
                .feature_update(feature::UpdateParams {
                    doc: self.doc,
                    feature: made.feature.clone(),
                    call: call("side2"),
                    scope: feature::Scope::All,
                    expressions: Default::default(),
                    progress: None,
                })
                .await
                .map_err(text)?;
            if let Some(f) = again.recompute.failures.first() {
                return Err(f.message.english());
            }
        }
        let now = self.body_ids().await?;
        let found: Vec<_> = now.into_iter().filter(|b| !before.contains(b)).collect();
        match <[_; 1]>::try_from(found) {
            Ok([body]) => Ok(body),
            Err(other) => Err(format!("expected one solid, found {}", other.len())),
        }
    }

    async fn tessellate(
        &self,
        object: &ObjectName,
        linear: f64,
        angular: f64,
    ) -> Step<TessellatedShape> {
        self.k
            .shape_tessellate(shape::TessellateParams {
                fineness: None,
                fast: None,
                doc: self.doc,
                object: object.clone(),
                linear_deflection: linear,
                angular_deflection: angular,
                part: Default::default(),
                have: None,
            })
            .await
            .map_err(text)
    }

    /// The one face whose area-weighted centre and mean normal match: of
    /// a flat face, as near from a coarse tessellation as a fine one.
    async fn face(&self, matches: impl Fn([f64; 3], [f64; 3]) -> bool) -> Step<ElementName> {
        Ok(self.face_in(&self.part.clone(), matches).await?.element)
    }

    /// The one face of `object` (the part, or a body's own object, to
    /// tessellate only it) that matches, as `face`.
    async fn face_in(
        &self,
        object: &ObjectName,
        matches: impl Fn([f64; 3], [f64; 3]) -> bool,
    ) -> Step<feature::ElementRef> {
        let shape = self.tessellate(object, LOOKUP_MM, 30.0).await?;
        let found: Vec<_> = shape
            .result
            .faces
            .iter()
            .filter(|f| {
                let (c, n) = face_frame(&shape, f.start as usize, f.count as usize);
                matches(c, n)
            })
            .map(|f| f.element.clone())
            .collect();
        Ok(feature::ElementRef {
            object: object.clone(),
            element: one(found, "face")?,
        })
    }

    /// A vertex of the part at `at` (the first, where bodies meet there).
    async fn vertex_at(&self, at: [f64; 3]) -> Step<feature::ElementRef> {
        let shape = self.tessellate(&self.part.clone(), LOOKUP_MM, 30.0).await?;
        let i = shape
            .vertex_positions
            .iter()
            .position(|p| (0..3).all(|k| near(f64::from(p[k]), at[k])))
            .ok_or_else(|| format!("no vertex at {at:?}"))?;
        Ok(feature::ElementRef {
            object: self.part.clone(),
            element: ElementName(format!("Vertex{}", i + 1)),
        })
    }

    /// One of the origin's axes, by its label ("X Axis").
    async fn standard_axis(&self, label: &str) -> Step<ObjectName> {
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        tree.part
            .as_ref()
            .and_then(|p| p.axes.iter().find(|a| a.standard && a.kept_label == label))
            .map(|a| a.name.clone())
            .ok_or_else(|| format!("no {label}"))
    }

    /// The one edge all of whose polyline points match.
    async fn edge(&self, matches: impl Fn(&[[f64; 3]]) -> bool) -> Step<feature::ElementRef> {
        let mut found = self.edges(matches).await?;
        match found.len() {
            1 => Ok(found.remove(0)),
            n => Err(format!("expected one edge there, found {n}")),
        }
    }

    /// Every edge all of whose polyline points match. An edge's points
    /// lie on it however coarse the tessellation, so a coarse one does:
    /// a fine one of a part of curved faces takes seconds a look.
    async fn edges(&self, matches: impl Fn(&[[f64; 3]]) -> bool) -> Step<Vec<feature::ElementRef>> {
        self.edges_in(&self.part.clone(), matches).await
    }

    /// Every edge of `object` (the part, or a body's own object, to
    /// tessellate only it) that matches, as `edges`.
    async fn edges_in(
        &self,
        object: &ObjectName,
        matches: impl Fn(&[[f64; 3]]) -> bool,
    ) -> Step<Vec<feature::ElementRef>> {
        let shape = self.tessellate(object, LOOKUP_MM, 30.0).await?;
        let found: Vec<_> = shape
            .result
            .edges
            .iter()
            // an edge drawn as nothing (a seam, the engine's) matches no
            // test: all of no points would match any
            .filter(|e| e.count > 0)
            .filter(|e| {
                let points: Vec<[f64; 3]> = shape.edge_positions
                    [e.start as usize..(e.start + e.count) as usize]
                    .iter()
                    .map(|p| p.map(f64::from))
                    .collect();
                matches(&points)
            })
            .map(|e| feature::ElementRef {
                object: object.clone(),
                element: e.element.clone(),
            })
            .collect();
        if found.is_empty() {
            return Err("found no edge there".into());
        }
        Ok(found)
    }
}

fn one(mut found: Vec<ElementName>, what: &str) -> Step<ElementName> {
    match found.len() {
        1 => Ok(found.remove(0)),
        n => Err(format!("expected one {what} there, found {n}")),
    }
}

fn face_frame(shape: &TessellatedShape, start: usize, count: usize) -> ([f64; 3], [f64; 3]) {
    let (mut centre, mut normal, mut area) = ([0.0; 3], [0.0; 3], 0.0);
    for t in shape.indices[start..start + count].chunks(3) {
        let [a, b, c] = [0, 1, 2].map(|i| shape.positions[t[i] as usize].map(f64::from));
        let (u, v) = (sub(b, a), sub(c, a));
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let w = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() / 2.0;
        for i in 0..3 {
            centre[i] += w * (a[i] + b[i] + c[i]) / 3.0;
            normal[i] += n[i] / 2.0;
        }
        area += w;
    }
    let len = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
    (
        centre.map(|x| x / area.max(1e-12)),
        normal.map(|x| x / len.max(1e-12)),
    )
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

/// A Move/Copy's values the showcase sets, the rest none.
#[derive(Default)]
struct MoveFields {
    translate: [f64; 3],
    along: Option<feature::ElementRef>,
    distance: f64,
    from: Option<feature::ElementRef>,
    to: Option<feature::ElementRef>,
    /// The part's axis it turns about: `x`, `y` or `z`.
    about: Option<&'static str>,
    centre: Option<feature::ElementRef>,
    angle: f64,
}

/// A sketch's plane in the world.
struct Frame(sketch::SketchPlacement);

impl Frame {
    /// A world point at height `z` above the XY plane, in sketch
    /// coordinates.
    fn local(&self, p: Point2, z: f64) -> Point2 {
        let o = self.0.origin;
        let d = [p[0] - o[0], p[1] - o[1], z - o[2]];
        let dot = |a: [f64; 3]| a[0] * d[0] + a[1] * d[1] + a[2] * d[2];
        [dot(self.0.x_axis), dot(self.0.y_axis)]
    }

    /// A world point in sketch coordinates.
    fn local3(&self, w: [f64; 3]) -> Point2 {
        let o = self.0.origin;
        let d = [w[0] - o[0], w[1] - o[1], w[2] - o[2]];
        let dot = |a: [f64; 3]| a[0] * d[0] + a[1] * d[1] + a[2] * d[2];
        [dot(self.0.x_axis), dot(self.0.y_axis)]
    }

    /// `length` signed so that a sketch on this plane extrudes toward
    /// `dir`.
    fn toward(&self, dir: [f64; 3], length: f64) -> f64 {
        let n = self.0.normal;
        length * (n[0] * dir[0] + n[1] * dir[1] + n[2] * dir[2]).signum()
    }

    /// A sketch point in the world.
    fn world(&self, p: Point2) -> [f64; 3] {
        let (o, x, y) = (self.0.origin, self.0.x_axis, self.0.y_axis);
        [0, 1, 2].map(|i| o[i] + p[0] * x[i] + p[1] * y[i])
    }
}

/// The one of `items` every point of which (its ends or control points,
/// in the world) matches.
fn one_curve(
    items: &[sketch::UnderlayItem],
    frame: &Frame,
    matches: impl Fn([f64; 3]) -> bool,
) -> Step<sketch::UnderlayItem> {
    let found: Vec<_> = items
        .iter()
        .filter(|i| {
            let points = match &i.geometry {
                Geometry::Line { start, end } => vec![*start, *end],
                Geometry::BSpline { poles, .. } => poles.clone(),
                Geometry::Point { at } => vec![*at],
                Geometry::Arc { center, .. }
                | Geometry::Circle { center, .. }
                | Geometry::Ellipse { center, .. } => vec![*center],
                // its ends, its centre being off it
                g @ Geometry::EllipticalArc { .. } => [PointPos::Start, PointPos::End]
                    .into_iter()
                    .filter_map(|pos| cad_sketch::geometry::point_of(g, pos))
                    .collect(),
            };
            points.into_iter().all(|p| matches(frame.world(p)))
        })
        .cloned()
        .collect();
    match <[_; 1]>::try_from(found) {
        Ok([item]) => Ok(item),
        Err(other) => Err(format!("expected one curve there, found {}", other.len())),
    }
}

/// The projected line (construction geometry held to the model) whose
/// ends, in the world, match.
fn projected_line(
    state: &SketchState,
    frame: &Frame,
    matches: impl Fn([f64; 3], [f64; 3]) -> bool,
) -> Step<GeoId> {
    let found: Vec<GeoId> = state
        .geometry
        .iter()
        .filter(|g| g.construction)
        .filter(|g| match g.geometry {
            Geometry::Line { start, end } => matches(frame.world(start), frame.world(end)),
            _ => false,
        })
        .map(|g| g.id)
        .collect();
    match found.as_slice() {
        [id] => Ok(*id),
        other => Err(format!(
            "expected one projected edge there, found {}",
            other.len()
        )),
    }
}

// ------------------------------------------------------ the flying wing

/// The wing's section, chord 1 from its leading edge (`[u, v]`: along
/// the chord, up): a reflexed 10% section, as flying wings fly on, fitted
/// to NACA's thickness over a camber line that turns up at the back. Its
/// upper and lower surfaces are a Bezier each from the leading edge,
/// leaving it upright with one radius, so it runs round smoothly; the
/// trailing edge is blunt.
const AIRFOIL_UPPER: [Point2; 6] = [
    [0.0, 0.0],
    [0.0, 0.03],
    [0.15, 0.1022],
    [0.4, 0.0814],
    [0.7, 0.0256],
    [1.0, 0.00105],
];
const AIRFOIL_LOWER: [Point2; 6] = [
    [0.0, 0.0],
    [0.0, -0.03],
    [0.15, -0.0501],
    [0.4, -0.0196],
    [0.7, -0.0495],
    [1.0, -0.00105],
];

/// The wing (mm, degrees): the nose points -Y, the span runs along X.
/// Half span; the root's leading edge (y) and chord; the tip's chord; the
/// leading edge's sweep and the dihedral.
const WING_SPAN: f64 = 450.0;
const WING_ROOT: [f64; 2] = [-170.0, 320.0];
const WING_TIP: f64 = 115.0;
const WING_SWEEP: f64 = 35.0;
const WING_DIHEDRAL: f64 = 3.0;

/// The elevons: from and to (x), the hinge (chords) and the gap behind
/// it. They fill their bays end to end, bodies of their own with Merge
/// result off, as the winglets on the tips and the
/// spinner on the motor are.
const ELEVON: [f64; 2] = [110.0, 410.0];
const HINGE: f64 = 0.72;
const HINGE_GAP: f64 = 1.5;

/// How far the winglets curl out and up, and how far they rise after.
const WINGLET_CURL: f64 = 30.0;
const WINGLET_RISE: f64 = 75.0;

/// The pod's stations: y, half width, half height, centre's height.
const POD: [[f64; 4]; 6] = [
    [-300.0, 16.0, 13.0, 8.0],
    [-215.0, 40.0, 33.0, 13.0],
    [-150.0, 52.0, 42.0, 16.0],
    [-40.0, 54.0, 42.0, 16.0],
    [80.0, 42.0, 33.0, 14.0],
    [170.0, 22.0, 20.0, 12.0],
];

/// The camera, on the pod's second station: half width, bottom and top.
const CAMERA: [f64; 3] = [12.0, 38.0, 64.0];

/// The GPS puck on the pod's back, behind the canopy: y, radius, its
/// seat (in the pod) and height.
const GPS: [f64; 4] = [-55.0, 15.0, 54.0, 9.0];

/// The battery: a 3S 2200 mAh LiPo pack, 105 x 34 x
/// 24 mm, its long edges rounded 5 mm, in the pod under the GPS and over
/// the wing's root: its front (y), length, half width, bottom, height and
/// rounding. Along the pod where the whole part balances 10% of the mean
/// chord ahead of the wind tunnel's neutral point (30.5%; the chord 233.6 mm
/// from y = -37.2): its centre y = -10. The room
/// over the wing's root narrows to 28 mm at its back, so it is 1.6 mm
/// over the wing and 2.2 mm under the pod's skin at its back top edges
/// (measured on FreeCAD 26.3).
const BATTERY: [f64; 6] = [-62.5, 105.0, 17.0, 23.0, 24.0, 5.0];

/// What the battery's maker says it weighs, and a vacuum-formed PETG
/// canopy of the canopy's size (the model's is solid acrylic, 262 g, two
/// thirds of it inside the pod); kg, typed over the
/// materials'.
const BATTERY_MASS: f64 = 0.180;
const CANOPY_MASS: f64 = 0.010;

/// The lens's length out of the camera; its cover glass: how far ahead of
/// it, how much wider all round, how thick.
const LENS: f64 = 7.0;
const GLASS: [f64; 3] = [0.5, 1.0, 0.8];

/// The motor and propeller's axis (z), the motor's radius and length,
/// the spinner's radius, length and rounding; the blades' sections:
/// radius, chord, pitch (degrees).
const AXIS: f64 = 12.0;
const MOTOR: [f64; 2] = [17.0, 26.0];
const SPINNER: [f64; 3] = [14.0, 20.0, 10.0];
const BLADE: [[f64; 3]; 3] = [[7.0, 13.0, 58.0], [40.0, 19.0, 32.0], [100.0, 9.0, 16.0]];

/// The canopy: its rim's height, an ellipse's centre (y) and half axes
/// (x, y); its spine on the Right Plane (y, z), leaving the rim upright.
const CANOPY_RIM: f64 = 24.0;
const CANOPY: [f64; 3] = [-190.0, 26.0, 78.0];
const CANOPY_SPINE: [Point2; 5] = [
    [-112.0, 24.0],
    [-112.0, 72.0],
    [-190.0, 100.0],
    [-268.0, 72.0],
    [-268.0, 24.0],
];

/// A body's material and finish, by name in the library.
type Dress = (&'static str, Option<&'static str>);

// The airframe is a model builder's, so Flight
// weighs a foam drone, not 6.2 kg of ABS: the wing a solid EPP core, the
// elevons balsa, the winglets Depron, the pod moulded EPO. The finishes
// keep the look: the wing white, the elevons and winglets red, the pod
// grey. What the pod holds is solid, each a fair weight for its size in
// its own material (the motor 63 g, the camera 39 g). The canopy is solid
// acrylic, clear as before; its weight is typed as a 10 g shell's. The battery's cells are pouches of aluminium
// laminate in red shrink-wrap, its weight typed as its maker's 180 g.
const WING_LOOK: Dress = ("EPP Foam", Some("White Powder Coat"));
const ELEVON_LOOK: Dress = ("Balsa", Some("Gloss Paint"));
const WINGLET_LOOK: Dress = ("XPS Foam (Depron)", Some("Gloss Paint"));
const PITOT_LOOK: Dress = ("Stainless Steel", None);
const CAMERA_LOOK: Dress = ("Aluminium", Some("Black Anodised"));
const GPS_LOOK: Dress = ("ABS", Some("White Powder Coat"));
const MOTOR_LOOK: Dress = ("Aluminium", None);
const PROPELLER_LOOK: Dress = ("Nylon", Some("Black Powder Coat"));
const POD_LOOK: Dress = ("EPO Foam", Some("Matte Paint"));
const CANOPY_LOOK: Dress = ("Acrylic", None);
const GLASS_LOOK: Dress = ("Acrylic", None);
const BATTERY_LOOK: Dress = ("Aluminium", Some("Gloss Paint"));

/// Where a section goes: its leading edge, its chord, the directions
/// along the chord and up through it, and its thickness against the
/// wing's.
#[derive(Clone, Copy, Debug)]
struct Section {
    le: [f64; 3],
    chord: f64,
    along: [f64; 3],
    up: [f64; 3],
    thick: f64,
}

impl Section {
    /// A point of the section, in chords.
    fn at(&self, [u, v]: Point2) -> [f64; 3] {
        [0, 1, 2]
            .map(|i| self.le[i] + self.chord * (u * self.along[i] + v * self.thick * self.up[i]))
    }
}

/// The wing's section at `x`: straight from the root to the tip, so a
/// ruled loft through the root and tips passes through every one.
fn wing_section(x: f64) -> Section {
    let s = x.abs();
    Section {
        le: [
            x,
            WING_ROOT[0] + s * WING_SWEEP.to_radians().tan(),
            s * WING_DIHEDRAL.to_radians().tan(),
        ],
        chord: WING_ROOT[1] + (WING_TIP - WING_ROOT[1]) * s / WING_SPAN,
        along: [0.0, 1.0, 0.0],
        up: [0.0, 0.0, 1.0],
        thick: 1.0,
    }
}

/// The surface showcase's wing as the mock kernel cuts it for
/// `part.sections` (the mock builds no solids): its
/// half span, the elevons' ends along it, and its outline at `x` (mm,
/// the part's frame), the whole section (the elevons' bays not cut out)
/// from the trailing edge over the top and back along the bottom,
/// `points` along each surface; none past the tips.
pub(crate) const MOCK_WING_SPAN: f64 = WING_SPAN;
pub(crate) const MOCK_ELEVON: [f64; 2] = ELEVON;

pub(crate) fn wing_outline(x: f64, points: usize) -> Option<Vec<[f64; 3]>> {
    if x.abs() > WING_SPAN || points < 2 {
        return None;
    }
    let s = wing_section(x);
    // cosine spacing: close at both ends, where the surfaces bend most
    let ts: Vec<f64> = (0..points)
        .map(|i| 0.5 * (1.0 - (std::f64::consts::PI * i as f64 / (points - 1) as f64).cos()))
        .collect();
    let mut out: Vec<[f64; 3]> = ts
        .iter()
        .rev()
        .map(|t| s.at(bezier_at(&AIRFOIL_UPPER, *t)))
        .collect();
    // the leading edge once; the lower surface to the blunt trailing edge
    out.extend(
        ts.iter()
            .skip(1)
            .map(|t| s.at(bezier_at(&AIRFOIL_LOWER, *t))),
    );
    Some(out)
}

/// A winglet's sections (`side` 1 on +X, the pilot's left; -1 on -X,
/// the pilot's right): the tip's, just off it; out and up a quarter
/// turn, upright, its upper surface inboard; higher, smaller and swept
/// back.
fn winglet_sections(side: f64) -> [Section; 3] {
    let tip = wing_section(side * WING_SPAN);
    let x = side * WING_SPAN;
    let inboard = [-side, 0.0, 0.0];
    [
        Section {
            le: [x, tip.le[1], tip.le[2]],
            ..tip
        },
        Section {
            le: [
                x + side * WINGLET_CURL,
                tip.le[1] + 28.0,
                tip.le[2] + WINGLET_CURL,
            ],
            chord: tip.chord * 0.8,
            up: inboard,
            thick: 0.9,
            ..tip
        },
        Section {
            le: [
                x + side * (WINGLET_CURL + 12.0),
                tip.le[1] + 90.0,
                tip.le[2] + WINGLET_CURL + WINGLET_RISE,
            ],
            chord: tip.chord * 0.45,
            up: inboard,
            thick: 0.8,
            ..tip
        },
    ]
}

/// A blade's sections (`side` 1 on +X, -1 on -X, the other turned half
/// round the axis), root to tip, steep to flat, a third of each chord
/// on the blade's axis through `hub`.
fn blade_sections(side: f64, hub: [f64; 3]) -> [Section; 3] {
    BLADE.map(|[r, chord, pitch]| {
        let (s, c) = pitch.to_radians().sin_cos();
        let along = [0.0, s, -side * c];
        let centre = [side * r, hub[1], hub[2]];
        Section {
            le: [0, 1, 2].map(|i| centre[i] - 0.35 * chord * along[i]),
            chord,
            along,
            up: [0.0, -c, -side * s],
            thick: 0.8,
        }
    })
}

/// A section's sketch: its upper and lower surfaces and trailing edge.
fn airfoil(frame: &Frame, s: &Section) -> Vec<SketchOp> {
    let place = |poles: &[Point2]| -> Vec<Point2> {
        poles.iter().map(|p| frame.local3(s.at(*p))).collect()
    };
    let (upper, lower) = (place(&AIRFOIL_UPPER), place(&AIRFOIL_LOWER));
    let trailing = line(upper[5], lower[5]);
    vec![bezier(upper), bezier(lower), trailing]
}

/// The part of a section behind `from` (chords), an elevon's: each
/// surface split there, closed by a line across.
fn airfoil_aft(frame: &Frame, s: &Section, from: f64) -> Vec<SketchOp> {
    let place = |poles: Vec<Point2>| -> Vec<Point2> {
        poles.iter().map(|p| frame.local3(s.at(*p))).collect()
    };
    let upper = place(split_after(&AIRFOIL_UPPER, from));
    let lower = place(split_after(&AIRFOIL_LOWER, from));
    let (trailing, hinge) = (line(upper[5], lower[5]), line(upper[0], lower[0]));
    vec![bezier(upper), bezier(lower), trailing, hinge]
}

/// The poles of a Bezier's part after where its first coordinate
/// (rising) reaches `x`, by de Casteljau: the last of each row.
fn split_after(poles: &[Point2], x: f64) -> Vec<Point2> {
    let t = bezier_t_at(poles, x);
    let mut row = poles.to_vec();
    let mut after = vec![row[row.len() - 1]];
    while row.len() > 1 {
        row = row
            .windows(2)
            .map(|w| [0, 1].map(|i| w[0][i] + t * (w[1][i] - w[0][i])))
            .collect();
        after.push(row[row.len() - 1]);
    }
    after.reverse();
    after
}

/// An arc of the ellipse of half axes `[a, b]` round the origin, from
/// angle `from` to `to` (radians), each point placed by `place`: a
/// partial ellipse, as the Partial Ellipse tool draws.
fn ellipse_arc(place: impl Fn(Point2) -> Point2, [a, b]: [f64; 2], from: f64, to: f64) -> SketchOp {
    let on = |angle: f64| place([a * angle.cos(), b * angle.sin()]);
    let c = place([0.0, 0.0]);
    let axis = |p: Point2| [p[0] - c[0], p[1] - c[1]];
    ellipse_piece(
        c,
        axis(place([a, 0.0])),
        axis(place([0.0, b])),
        on(from),
        on((from + to) / 2.0),
        on(to),
    )
    .0
}

/// The piece of the ellipse round `c` with the half axes `e1` and `e2`
/// (at right angles; the longer is the major) from `from` through `via` to
/// `to`, points on it: a partial ellipse, which runs counter-clockwise, so
/// from `to` to `from` when that is the way round (the `bool`).
fn ellipse_piece(
    c: Point2,
    e1: Point2,
    e2: Point2,
    from: Point2,
    via: Point2,
    to: Point2,
) -> (SketchOp, bool) {
    use cad_sketch::ellipse::Frame;
    use std::f64::consts::TAU;
    let (l1, l2) = (e1[0].hypot(e1[1]), e2[0].hypot(e2[1]));
    let (major, a, b) = if l1 >= l2 { (e1, l1, l2) } else { (e2, l2, l1) };
    let angle = major[1].atan2(major[0]);
    let f = Frame::new(c, a, b, angle);
    let [t0, tv, t1] = [from, via, to].map(|p| f.parameter_towards(p));
    let forward = (tv - t0).rem_euclid(TAU) < (t1 - t0).rem_euclid(TAU);
    let (start, mut end) = if forward { (t0, t1) } else { (t1, t0) };
    while end <= start {
        end += TAU;
    }
    (
        add(Geometry::EllipticalArc {
            center: c,
            major_radius: a,
            minor_radius: b,
            angle,
            start_angle: start,
            end_angle: end,
        }),
        !forward,
    )
}

/// A rectangle round `centre` with half sides `half`, its corners
/// rounded to `r`: four lines and four arcs.
fn rounded_rectangle(centre: Point2, half: [f64; 2], r: f64) -> Vec<SketchOp> {
    let [cx, cy] = centre;
    let [hx, hy] = half;
    let (ix, iy) = (hx - r, hy - r);
    let mut ops = vec![
        line([cx - ix, cy - hy], [cx + ix, cy - hy]),
        line([cx + hx, cy - iy], [cx + hx, cy + iy]),
        line([cx + ix, cy + hy], [cx - ix, cy + hy]),
        line([cx - hx, cy + iy], [cx - hx, cy - iy]),
    ];
    for (k, [sx, sy]) in [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]]
        .into_iter()
        .enumerate()
    {
        let start = k as f64 * PI / 2.0;
        ops.push(add(Geometry::Arc {
            center: [cx + sx * ix, cy + sy * iy],
            radius: r,
            start_angle: start,
            end_angle: start + PI / 2.0,
        }));
    }
    ops
}

/// A half ellipse by the five corners of its box (end, corner, top,
/// corner, end): a partial ellipse from end to end over the top, and
/// whether it runs from the last end to the first.
fn half_ellipse(poles: Vec<Point2>) -> (SketchOp, bool) {
    let [p0, _, top, _, p4] = poles[..] else {
        unreachable!("five corners")
    };
    let c = [(p0[0] + p4[0]) / 2.0, (p0[1] + p4[1]) / 2.0];
    let axis = |p: Point2| [p[0] - c[0], p[1] - c[1]];
    ellipse_piece(c, axis(p0), axis(top), p0, top, p4)
}

/// A planar Bezier's point at parameter `t`.
fn bezier_at(poles: &[Point2], t: f64) -> Point2 {
    let n = poles.len() - 1;
    let mut p = [0.0, 0.0];
    for (i, q) in poles.iter().enumerate() {
        let b = binomial(n, i) * (1.0 - t).powi((n - i) as i32) * t.powi(i as i32);
        p = [p[0] + b * q[0], p[1] + b * q[1]];
    }
    p
}

fn binomial(n: usize, k: usize) -> f64 {
    (0..k).fold(1.0, |acc, i| acc * (n - i) as f64 / (i + 1) as f64)
}

/// Where a Bezier whose first coordinate runs one way only reaches `x`.
fn bezier_t_at(poles: &[Point2], x: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 1.0);
    if bezier_at(poles, lo)[0] > bezier_at(poles, hi)[0] {
        std::mem::swap(&mut lo, &mut hi);
    }
    for _ in 0..100 {
        let m = 0.5 * (lo + hi);
        if bezier_at(poles, m)[0] < x {
            lo = m;
        } else {
            hi = m;
        }
    }
    0.5 * (lo + hi)
}

/// A Bezier by its control points, as the Bezier tool draws one.
fn bezier(poles: Vec<Point2>) -> SketchOp {
    let n = poles.len() as u32;
    add(Geometry::BSpline {
        poles,
        weights: vec![],
        knots: vec![0.0, 1.0],
        multiplicities: vec![n, n],
        degree: n - 1,
        periodic: false,
    })
}

// ----------------------------------------------------------------- ops

fn add(geometry: Geometry) -> SketchOp {
    SketchOp::AddGeometry {
        geometry,
        construction: false,
    }
}

fn line(start: Point2, end: Point2) -> SketchOp {
    add(Geometry::Line { start, end })
}

/// Geometry added earlier in the same batch, by its op index.
fn new(index: usize, pos: PointPos) -> GeoRef {
    GeoRef {
        geo: pending_geo(index),
        pos,
    }
}

fn edge_new(index: usize) -> GeoRef {
    new(index, PointPos::None)
}

fn edge(geo: GeoId) -> GeoRef {
    GeoRef {
        geo,
        pos: PointPos::None,
    }
}

/// The sketch origin: the horizontal axis's start point.
fn origin() -> GeoRef {
    GeoRef {
        geo: GeoId::H_AXIS,
        pos: PointPos::Start,
    }
}

fn coincident(first: GeoRef, second: GeoRef) -> SketchOp {
    relation(ConstraintKind::Coincident, first, Some(second))
}

fn relation(kind: ConstraintKind, first: GeoRef, second: Option<GeoRef>) -> SketchOp {
    SketchOp::AddConstraint {
        kind,
        first,
        second,
        third: None,
        value: None,
        driving: true,
        picked_first: None,
    }
}

fn dimension(kind: ConstraintKind, first: GeoRef, second: Option<GeoRef>, value: f64) -> SketchOp {
    SketchOp::AddConstraint {
        kind,
        first,
        second,
        third: None,
        value: Some(value),
        driving: true,
        picked_first: None,
    }
}

fn driven(op: SketchOp) -> SketchOp {
    match op {
        SketchOp::AddConstraint {
            kind,
            first,
            second,
            third,
            value,
            ..
        } => SketchOp::AddConstraint {
            kind,
            first,
            second,
            third,
            value,
            driving: false,
            picked_first: None,
        },
        other => other,
    }
}

/// The relation and dimensions that fix the line `index` (added earlier
/// in the batch) from `a` to `b`: along an axis, at a place, so long.
fn along(a: Point2, b: Point2, index: usize) -> Vec<SketchOp> {
    let horizontal = (b[1] - a[1]).abs() < 1e-9;
    vec![
        relation(
            if horizontal {
                ConstraintKind::Horizontal
            } else {
                ConstraintKind::Vertical
            },
            edge_new(index),
            None,
        ),
        dimension(
            ConstraintKind::DistanceX,
            origin(),
            Some(new(index, PointPos::Start)),
            a[0],
        ),
        dimension(
            ConstraintKind::DistanceY,
            origin(),
            Some(new(index, PointPos::Start)),
            a[1],
        ),
        dimension(
            ConstraintKind::Distance,
            edge_new(index),
            None,
            (b[0] - a[0]).hypot(b[1] - a[1]),
        ),
    ]
}

/// A circle, fully defined: its radius and where its centre is.
fn circle_ops(centre: Point2, radius: f64) -> Vec<SketchOp> {
    vec![
        add(Geometry::Circle {
            center: centre,
            radius,
        }),
        dimension(ConstraintKind::Radius, edge_new(0), None, radius),
        dimension(
            ConstraintKind::DistanceX,
            origin(),
            Some(new(0, PointPos::Mid)),
            centre[0],
        ),
        dimension(
            ConstraintKind::DistanceY,
            origin(),
            Some(new(0, PointPos::Mid)),
            centre[1],
        ),
    ]
}

/// A rectangle on four corners, in order round, its sides along the
/// sketch's axes, fully defined: where its first corner is and its two
/// sides.
fn rectangle_ops(p: [Point2; 4]) -> Vec<SketchOp> {
    let mut ops: Vec<SketchOp> = (0..4).map(|i| line(p[i], p[(i + 1) % 4])).collect();
    for i in 0..4 {
        ops.push(coincident(
            new(i, PointPos::End),
            new((i + 1) % 4, PointPos::Start),
        ));
    }
    // the first side runs along one axis, the next along the other
    let first_horizontal = (p[1][1] - p[0][1]).abs() < 1e-9;
    for i in 0..4 {
        let horizontal = first_horizontal == (i % 2 == 0);
        ops.push(relation(
            if horizontal {
                ConstraintKind::Horizontal
            } else {
                ConstraintKind::Vertical
            },
            edge_new(i),
            None,
        ));
    }
    ops.extend([
        dimension(
            ConstraintKind::DistanceX,
            origin(),
            Some(new(0, PointPos::Start)),
            p[0][0],
        ),
        dimension(
            ConstraintKind::DistanceY,
            origin(),
            Some(new(0, PointPos::Start)),
            p[0][1],
        ),
        dimension(
            ConstraintKind::Distance,
            edge_new(0),
            None,
            (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]),
        ),
        dimension(
            ConstraintKind::Distance,
            edge_new(1),
            None,
            (p[2][0] - p[1][0]).hypot(p[2][1] - p[1][1]),
        ),
    ]);
    ops
}

/// Where a showcase extrude ends: Blind and Mid Plane at their distance,
/// Through All and Up To Next the way they go (its call's distance's sign).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Ends {
    Blind(f64),
    MidPlane(f64),
    ThroughAll { reversed: bool },
    UpToNext { reversed: bool },
}

fn blind(length: f64) -> Ends {
    Ends::Blind(length)
}

/// An extrude's call: `regions` of sketch `s` by a point inside each (none:
/// the whole sketch) to `end`, adding or cutting as `operation` says (Auto:
/// as it builds).
pub(crate) fn extrude_call(
    s: &ObjectName,
    regions: &[Point2],
    operation: feature::Operation,
    end: Ends,
) -> feature::ToolCall {
    let profile: Vec<feature::PickRef> = if regions.is_empty() {
        vec![feature::PickRef::whole(s.clone())]
    } else {
        regions
            .iter()
            .enumerate()
            .map(|(i, at)| feature::PickRef {
                inside: Some(*at),
                ..feature::PickRef::of(s.clone(), &format!("Region{}", i + 1))
            })
            .collect()
    };
    let way = |reversed: bool| if reversed { -10.0 } else { 10.0 };
    let (word, distance) = match end {
        Ends::Blind(l) => ("blind", l),
        Ends::MidPlane(l) => ("mid_plane", l),
        Ends::ThroughAll { reversed } => ("through_all", way(reversed)),
        Ends::UpToNext { reversed } => ("up_to_next", way(reversed)),
    };
    let c = feature::ToolCall::of(&cad_tools::EXTRUDE)
        .with_picks("profile", profile)
        .with_choice("end", word)
        .with_param("distance", distance);
    match operation {
        feature::Operation::Add => c.with_choice("operation", "add"),
        feature::Operation::Cut => c.with_choice("operation", "cut"),
        feature::Operation::Auto => c,
    }
}
