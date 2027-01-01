//! # cad-features
//!
//! The app's feature library: what a part's objects are, as typed fields
//! the document model ([`cad_model`]) holds ([`Feature`]), and how each
//! builds ([`Library`]): a sketch's wires from its solved curves
//! (cad-occt's geometry), extrudes with every end and thin walls, fillets
//! and chamfers, revolves, combines and mirrors, shells, drafts, holes,
//! linear and circular patterns, Delete Body and Move/Copy Bodies; each
//! OCCT call sequence as FreeCAD makes it (`cad-occt`), fixed where
//! FreeCAD is wrong, and every result named (`cad-topo`). And meshing for
//! drawing ([`mesh`]), as `Part.meshFaces` gives it, and for manufacturing
//! ([`export`]: STL and 3MF, as the kernel writes them).
//!
//! One feature library, no Body concept: a feature's result is the part's
//! bodies after it ([`Bodies`]), each a named shape under the id of the
//! feature that first made it.
//!
//! ## Licence
//!
//! LGPL-2.1-or-later. Copyright (C) 2026 The Volastra authors.
//!
//! Parts are ported from FreeCAD (its `src/Mod`) and changed since. FreeCAD's code in them is
//! copyright (c) Juergen Riegel, Werner Mayer, Victor Titov (DeepSOIC), Nathan Miller,
//! Jan Rheinländer, Zheng Lei (realthunder), Uwe Stöhr, Eivind Kvedalen, the FreeCAD
//! Project Association and FreeCAD's other authors.

use cad_words::features::lib as words;
mod ahead;
mod apart;
pub mod assembly;
pub mod attach;
pub mod base;
mod bodies;
mod bodyops;
mod bridge;
mod combine;
#[cfg(test)]
mod conformance_tests;
mod curves_profile;
mod cut;
pub mod datum;
mod dressup;
pub mod export;
mod extrude;
mod hole;
pub mod import;
mod kept;
mod loft;
mod mesh;
mod mirror;
pub mod named_io;
mod numbers;
mod pattern;
mod pieces;
pub mod placed;
mod profile;
mod python_word;
pub mod related;
pub mod rematch;
pub mod resolve;
mod revolve;
pub mod saved_ids;
pub mod sheet;
mod shell;
mod sketch;
pub mod skinned;
mod solved;
pub mod step;
mod surface;
mod surfaceops;
mod sweep;
mod target;
pub mod velar;

pub use apart::{Overdue, apart, overdue, settle};

/// Where a Velarium request is written (`CAD_VELAR_REQUEST`,
/// `CAD_SKIN_REQUEST`): the file named or, where the name is a folder,
/// a file of its own there for each request, numbered as they come and
/// named by `kind`, so every surface a whole part asks for can be tried
/// apart from the engine.
pub(crate) fn request_file(path: std::ffi::OsString, kind: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::path::PathBuf::from(path);
    if path.is_dir() {
        // (named by the process too: several engines may write into one folder)
        path.join(format!(
            "{}-{:04}-{kind}.json",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    } else {
        path
    }
}
pub use attach::Frame;
pub use attach::{AxisMethod, PlaneMethod, PointMethod};
pub use bodies::box_of as box_of_shape;
pub use bodies::{
    Bodies, Body, MADE, Merge, TOUCH, add_tool, cut_parts, cut_reach, cut_tool, cuts_into,
    each_solid_a_body, inside_any, made_body, made_by, made_by_of, maker_of, piece_body, removed,
    through_length, touches,
};
pub use bodyops::{
    BodyMotion, DeleteBody, MoveBodies, Pivot, ScaleAbout, ScaleBodies, Turning, World, axes_along,
    axes_of, delete_body, line_between, motion, move_bodies, pivot_of, rotate_line, scale_bodies,
};
pub use bridge::{Bridge, BridgeEnd, bridge};
pub use combine::{Combine, CombineOp, combine};
pub use curves_profile::{extrude_frame as curves_extrude_frame, plane_through as curves_plane};
pub use cut::{Cut, CutMode, CutPiece, PieceMark, Pieces, body_mark, cut, nearest};
pub use datum::{Datum, DatumKind, DatumRef, Standard};
pub use dressup::{Chamfer, Fillet, chamfer, fillet};
pub use extrude::{End, Extrude, Operation, Profile, Start, Taper, decide, extrude};
pub use hole::{
    CLEARANCE, Hole, HoleAt, HoleEnd, HoleFit, HoleKind, THREADS, Thread, body_of_places,
    body_under, drill_direction, flat_face_frame, hole, hole_places, in_frame, on_frame,
    sizes as hole_sizes, thread,
};
pub use import::{FileRef, Import, ImportBody, ImportMake, Imports, LostRef, Unmade, import_body};
pub use loft::{Loft, loft, loft_guides_read};
pub use mesh::{
    BodyMesh, Fineness, as_kernel, drawing_params, drawn_edge, mesh, mesh_bodies,
    mesh_shape_for_drawing, seam_vertices, velarium_face,
};
pub use mirror::{Mirror, MirrorOf, Source, Sources, mirror};
pub use pattern::{
    CircularPattern, Direction, LinearPattern, MOST, PatternOf, circular_places, circular_step,
    linear_places, pattern,
};
pub use pieces::Sources as PieceSources;
pub use placed::{LinkSource, ModelLink, OnFace, Placed};
pub use profile::{
    Bounds, Thin, ThinSide, faces_of, inside_points, region_anchor, region_bounds, regions_now,
    thin_band,
};
pub use resolve::{Cx, Pick, Refusal, Resolved};
pub use revolve::{Revolve, RevolveEnd, decide_revolve, revolve};
pub use sheet::{
    BaseFlange, BendNotch, BendRelief, BendRules, BreakCorner, Checked, ClosedCorner, CornerKind,
    CornerMeet, CornerRelief, EdgeFlange, Finding, FindingKind, FlangeFrom, FlangePosition, Flat,
    FlatBend, FlatEntity, FlatLayout, FlatOutline, Hem, HemKind, Jog, LaidBend, LaidCorner,
    LaidEdge, LimitsUsed, LinePosition, NOTCH_DEPTH, NormalCut, NotchShape, ReliefKind,
    ReliefShape, Sheet, SheetBend, SheetSide, SketchedBend, Tab, Unfold, arrange, base_flange,
    bend_faces, bend_notch, break_corner, closed_corner, corner_relief, edge_flange, flange_handle,
    flat_entities, flat_layout, flat_outline, flats_dxf, hem, jog, normal_cut, sheet_checks,
    sketched_bend, tab, unfold,
};
pub use shell::{Draft, Shell, draft, shell};
pub use sketch::{Plane, Sketch, curve_edge_id, placed_curve, sketch_curve, sketch_wires};
pub use skinned::{End as SkinEnd, Met, Pull, SkinOpts};
pub use surface::{
    Boundary, BoundaryFill, Contact, Fill, Knit, LEAST_RELAX, Meeting, ProjectedCurve, boundary,
    edge_run, fill, knit, open_edges, projected,
};
pub use surface::{Run as EdgeRunMode, edge_run_as};
pub use surfaceops::{
    DeleteFace, DeleteFaceOption, ExtendSurface, Joined, OffsetSurface, RepairSurface,
    SplitSurface, SurfaceExtension, Thicken, ThickenResult, ThickenSide, centre_of, delete_face,
    edge_handle, extend_surface, face_arrow, offset_surface, repair_surface, split_surface,
    thicken,
};
pub use sweep::{Sweep, sweep};
pub use target::{EdgeRef, PickVerdict, Target, refused};

use cad_model::{BuildError, Builder, Data, Document, Inputs, Object, ObjectId};
use cad_occt::Cancel;
use cad_topo::NamedShape;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::hash::BuildHasherDefault;
use std::sync::Arc;

/// What a part's object is. A sketch is the big one; the model holds
/// every object behind an `Arc`, so none is moved about by value.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Feature {
    Sketch(Sketch),
    Extrude(Extrude),
    Fillet(Fillet),
    Chamfer(Chamfer),
    Revolve(Revolve),
    Combine(Combine),
    Mirror(Mirror),
    Shell(Shell),
    Draft(Draft),
    Hole(Hole),
    LinearPattern(LinearPattern),
    CircularPattern(CircularPattern),
    DeleteBody(DeleteBody),
    MoveBodies(MoveBodies),
    /// Bodies scaled about a point.
    Scale(ScaleBodies),
    /// A reference plane, axis or point.
    Datum(Datum),
    /// A loft through profiles in order.
    Loft(Loft),
    /// A profile swept along a path.
    Sweep(Sweep),
    /// A STEP file's bodies.
    Import(Import),
    /// Boundary-Surface.
    Boundary(Boundary),
    /// Surface-Fill, or Velar.
    Fill(Fill),
    /// Surface-Knit.
    Knit(Knit),
    /// A curve where two sketches cross: no body.
    ProjectedCurve(ProjectedCurve),
    /// A curve between two places on the model, met as asked: no body.
    Bridge(Bridge),
    /// What starts a sheet metal body.
    BaseFlange(BaseFlange),
    EdgeFlange(EdgeFlange),
    /// An edge folded back on itself.
    Hem(Hem),
    NormalCut(NormalCut),
    BreakCorner(BreakCorner),
    CornerRelief(CornerRelief),
    BendNotch(BendNotch),
    /// A panel bent along a sketched line, and stepped by two bends.
    SketchedBend(SketchedBend),
    Jog(Jog),
    /// An outline added to a panel, and flanges made to meet.
    Tab(Tab),
    ClosedCorner(ClosedCorner),
    /// Cut and the surface tools on bodies.
    Cut(Cut),
    Thicken(Thicken),
    OffsetSurface(OffsetSurface),
    DeleteFace(DeleteFace),
    ExtendSurface(ExtendSurface),
    /// A surface's holes filled back.
    RepairSurface(RepairSurface),
    /// Faces split by a sketch's curves, the body one.
    SplitSurface(SplitSurface),
    /// The bodies a part keeps with no history: always first in the timeline.
    Base(base::Base),
    /// An assembly's component and mate: they build nothing.
    Component(assembly::Component),
    Mate(assembly::Mate),
    /// An assembly's component pattern: builds nothing.
    ComponentPattern(assembly::ComponentPattern),
}

/// The rules the app's features build by (`Data::RULES`): raise it, with a
/// line here, whenever features of every kind saved before would now build
/// to something else (what they share: booleans, naming, a body one solid),
/// so a file's kept results are built again as it opens instead of showing
/// as they were until a rebuild. A change to one kind alone
/// raises that kind's number in [`kind_rules`] instead: a
/// raise here rebuilds every feature and sketch of every part as it opens.
/// 1: a body is one solid (`each_solid_a_body`).
/// 2: Loft, Boundary and Velar leave a face's edge that is its surface's
/// own bound away from the face, not back over it.
/// 3: a surface body is one connected set of faces (`each_solid_a_body`:
/// a Delete Face leaving a surface in two makes two bodies).
/// 4: a Fillet OCCT cannot build, or builds wrong, is built by the app's own
/// blend (`cad_occt`'s `blend_edges`), and one OCCT builds loose, wrapped
/// or not tangent is refused or built near: a fillet saved
/// failed may now build, and one saved built wrong no longer shows as it was.
/// 5: a Loft, a Boundary through one direction and a Velar between two chains
/// keep the straight join between their two ends' edges, the plate evening only
/// what the ends add to it, read in a frame turning with the join; a four-sided
/// fill bends only what it adds to its edges' Coons patch, unfaired when every
/// side is in contact: between round sections both sank.
/// 6: a four-sided Velar met tangent or in curvature no longer draws the
/// derivative across each such side to a cubic arc's, which moved cones and
/// cylinders and sank half turns to their axis; and a
/// join whose two edges meet at an end reads its frame there from its
/// neighbours, not from rounding.
/// 7: a four-sided Velar faired keeps the row beside a side met in contact as
/// its first solve left it, so it no longer flattens across that side where
/// the others are tangent.
/// 8: a Velar side met in contact on a body gives its face as a hint only: a
/// four-sided fill no longer holds it tangent to that face, nor is sent the
/// trimmed way where two such faces disagree at a corner.
/// 9: a Velar whose loop turns at four corners only, sides it runs straight on
/// through between them (an edge split in two), is a four-sided fill, those
/// sides one edge, not a trimmed one.
/// 10: a Loft, Boundary or Velar between chains whose joints are said to be
/// corners on both, as many on each, ties them in order however far apart
/// their shares of length lie.
/// 11: a Loft, Boundary or Velar between chains with guides reads a guide's
/// station on its sections' curves, not their chords, shares a way out only
/// at a corner, and moves the surface to a guide only across itself.
/// 12: the same skins find where a guide crosses a section exactly, read the
/// guide between its points on its curve, start each of its points where the
/// row already passes it, and turn the way out round a guide's station from
/// what it is there; the move is carried whole again.
/// 13: a Loft, Boundary or Velar between chains met tangent or in curvature
/// reads the other end's way out at each place between its samples, not at
/// the first sample at or after it.
/// 14: a Fillet or Chamfer that OCCT builds nothing of with faces within a
/// hundredth of a radian taken for tangent is tried again with its own tenth,
/// where that changes the contours or their corners: one
/// saved failed since rule 4 may now build.
/// 15: a four-sided Velar, or a Boundary in two directions, whose guides run
/// from one side to the opposite one bulges between them as they do (the
/// Gordon surface of the network they and the sides make), where the plate
/// rested flat between them; and every four-sided fill solves for what it
/// adds to its reference, not its own coordinates.
/// 16: a trimmed Velar takes up to twice the spans and holds its faces'
/// tangency a tenth as hard, and any Velar keeps its fairing only where that
/// left it fairer.
/// 17: a Plane, Axis or Point placed by a 3D sketch's point or line reads it
/// where the sketch keeps it in space, not where its plane has it under it, and
/// by a curve joined to others reads the piece of it its point is on, straight
/// only where they all lie on one line.
/// 18: every body a feature makes out of another (a piece, a copy, a Mirror
/// image, a surface thickened, a knit of surfaces: its first) says which
/// (`Body::from`), so it looks as that one; kept results from before say none.
/// 19: a face says the feature that made it, where it said another's: a face
/// extruded, lofted or swept from a face, or up to one, a Shell's rim, a side
/// of a Thicken, an Offset Surface at 0; and a Cut keeps what
/// it took away, which a pattern or a mirror of it copies.
/// 20: a piece of a split edge or face told from its twins by place alone is
/// found where its body only moved: a chamfer on a slotted
/// rim, saved failed as its body moved, may now build.
/// 21: a Chamfer round a run of edges that closes at a corner between freeform
/// walls carries the run's two ends on past the corner by their own angle
/// (OCCT's patch 0025): one saved failed may build, and one
/// saved wrong at the corner comes out right.
/// 23: a Shell or a Thicken of freeform faces with corners in them, or in their
/// parameters alone, builds, and a Shell OCCT's thick solid does not make is
/// made of the body's own skin; an Extend Surface that ran a
/// freeform rim inward runs it out; a Knit joins edges that
/// meet within their surfaces' own tolerances; a cut into a
/// freeform body says it took something by what it shares with it, so one
/// saved failed may build; a Move/Copy its variables bring to
/// nothing builds; a thin wall of a sketch in separate pieces,
/// and a sweep or a loft of one with holes, build.
/// 24: a twin (a slot's upright edge on a round head) is found by which way
/// round it sits, its body moved or of another size: a feature
/// saved failed may now build.
/// 25: a boolean whose result lost part of what it was made of (a body gone
/// where two only just touch, a solid whose faces do not close, pieces of a
/// cut that do not make up the body) is tried at other fuzzy values and the
/// other way round, and refused where none comes right: one
/// saved built wrong fails and says why, and one saved failed may build.
/// 26: a Mirror of features whose images stay apart gives each image after the
/// first an id of its own: two had one id, and one name.
/// 27: a boolean's or a cut's result closes where each edge is used as often
/// one way as the other, and its pieces are weighed about one point, each
/// volume with what its faces leave open: a solid sewn from
/// faces a tolerance apart was refused as having lost part of a body, so one
/// saved failed now builds.
/// 28: a Split Surface names a closed curve's own vertex, where it lands inside
/// a face, from that vertex: the pieces a face breaks the
/// curve's image into are told apart by which way round they run from it, and
/// a reference to one is kept as the face changes shape.
/// 29: a pattern of features cutting cuts every solid body its copies take
/// from, as what it copies would cut there: a copy over a
/// body the seed did not change cut nothing; one of a boss merges into every
/// solid body its copies touch, where one was a body of its own over another;
/// a hole cuts every solid body its bores take from, and through all goes
/// through each of them on its line.
/// 30: a hole whose places are in a sketch on a face is on that face's body
/// where its first place is over it: of two bodies
/// stacked, it was the one made first, so a hole saved on the upper one was
/// worked out on the one under it, or failed.
/// 31: a cut (an extrude's, a revolve's, a sweep's, a loft's, a mirror's, a
/// pattern's copies', a hole's) that takes the whole of a body deletes it: it failed saying it took the whole body, so
/// one saved failed now builds.
/// 32: a boolean's check asks again either side of a point on a face before
/// it holds the face against the result: OCCT's classifier
/// called a point lying on a face inside, so a Normal Cut's piece flush with
/// the wall its bend piece left was refused as having lost part of a body,
/// and another may have built at another fuzzy value. One saved failed now
/// builds, and one may build its first try.
/// 33: an edge whose id is gone is followed into the edges that run end to end
/// where it ran, where there is one such way: the surface
/// beside it made again had split it, with nothing to say so, and what was
/// built on it failed. One saved failed now builds.
/// 34: where a feature leaves several bodies of one, which keeps the body's id
/// and what id each other has are told by what each was made from, not by the
/// order OCCT lists them in, which followed their sizes. A
/// file from before keeps the ids it was saved with ([`saved_ids`]).
/// 35: two freeform faces that share an edge and cross again beside it are cut
/// where they cross: 34 looked for it too far from the edge, and
/// left a sliver on the wrong side of a cut. And pieces of a body told by a face
/// they share, a side of both, have an id each.
/// 36: the pieces of a body cut apart are told by the side of the cut each is
/// on, not by the body's own faces: a cut moved past a hole or a notch gave its
/// faces to the piece beside, and the two took each other's id.
pub const RULES: u32 = 36;

/// The geometry engine's version, as a part rebuilding as it opens names it
/// ("Upgrading from geometry engine v33 to v34"): raised by one with every
/// raise of [`RULES`] or of any kind's number in [`kind_rules`], so it is
/// `RULES` and every kind's raise added up. A file keeps the version its
/// results were built by.
pub const GEOMETRY_ENGINE: u32 = 74;

/// The attribute every feature made now carries (`true`): a
/// merge of it keeps each body it takes in, where what it makes is several
/// solids (`bodies::Merge::On`: a cap on each of eight knobs leaves eight
/// bodies, each the knob it went on, its name, material and finish kept). A
/// feature saved before has none and builds as it was saved (`AsSaved`: one
/// body under the first knob's id, the others pieces of it with new ids), so a
/// file keeps every body's id, and with it each name, material, finish,
/// display state, body number and every reference to a body, here and in the
/// assemblies, drawings and releases that name them: nothing it builds
/// changes, so neither [`RULES`] nor any kind's rules are raised. An attribute,
/// not a field of the feature: edits keep it (`feature.update` sets the data
/// alone), Free mode's note keeps the whole object, and the feature's hash,
/// what its kept results are found by, is as it was.
pub const KEEPS_BODIES: &str = "keeps_bodies";

/// Whether a merge of `object` keeps each body it takes in ([`KEEPS_BODIES`]).
pub fn keeps_bodies(object: &Object<Feature>) -> bool {
    object
        .attrs
        .get(KEEPS_BODIES)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

/// Marks a feature as made now, so a merge of it keeps each body it takes in
/// ([`KEEPS_BODIES`]): what makes a feature calls it as the feature goes
/// into the document, never on one read from a file.
pub fn made_now(object: &mut Object<Feature>) {
    object
        .attrs
        .insert(KEEPS_BODIES.into(), serde_json::Value::Bool(true));
}

/// The rules each kind of feature builds by beside [`RULES`]. A change that makes one kind alone build to
/// something else raises that kind's number here, with a line why; one that
/// changes what every kind shares (a boolean, naming, a body one solid)
/// raises [`RULES`]. A part saved before a raise here builds again, as it
/// opens, only that kind's features and what is built from them; a raise of
/// `RULES` builds every feature and sketch again. 0, a kind never raised,
/// adds nothing to the fingerprint: its results stand as `RULES` alone left
/// them. Every kind has its row, so a new kind does not compile without one.
pub fn kind_rules(f: &Feature) -> u32 {
    match f {
        Feature::Sketch(_) => 0,
        // 1: a 2D sketch's curve picked alone in a surface's profile keeps the
        // sketch's ids on its edge and its ends, as the whole sketch's profile
        // does: they were named as the extrude's own, so a
        // link to the surface's edges was lost when the profile went from the
        // sketch to its curve and the curve then moved
        // 2: drafted, a free-form profile edge's offset is one edge, so one
        // side face: the offset came in pieces where the
        // profile's medial axis branches, a face each
        Feature::Extrude(_) => 2,
        // 1: a round on an edge whose faces meet at an acute angle may reach
        // as far along them as its ball touches: under some
        // 37° it was refused at every radius as changing the part far from it
        // 2: OCCT's result with an edge of its own not same-parameter is
        // mended, where it was refused and the next way tried
        // 3: a round whose crease fades into a smooth join runs out at the
        // vertex where its faces are tangent, where its tip stopped short of
        // it and the round was refused
        Feature::Fillet(_) => 3,
        Feature::Chamfer(_) => 0,
        Feature::Revolve(_) => 0,
        // 1: copies picked that their pattern no longer makes are left out
        // where every other is combined: one saved failed now builds
        Feature::Combine(_) => 1,
        // 1: an image of features added with Merge result off (a body of its
        // own, a surface) merges into none of the other bodies it touches, as a
        // pattern's copies of it do not: it was fused into
        // them, its own body and name lost
        Feature::Mirror(_) => 1,
        // 1: rounds tighter than the walls are thick are taken off a copy the
        // walls are made in, and what of them is inside the body kept: OCCT turned their offsets inside out, the floor
        // running out through the wall, and merging near them failed
        // 2: walls OCCT cannot offset in one go made set by set, each set
        // of faces joined smoothly offset apart, the body sliced by them: a freeform body whose Shell failed builds
        // 3: walls under faces kept solid made on the body itself, only the
        // faces the walls follow offset, the gaps the others leave in them
        // filled: under an appendage the skin did not heal
        // over, the Shell failed. A skin's rim is carried on joined where
        // knits meet it, too
        // 4: where the skin flares up into what stays solid, the walls run
        // straight on under it, not up the flare: the gap
        // under it did not fill, and the Shell failed
        // 5: where the crease between two faces fades, their offsets are
        // joined along a line walked from the edge they share, not by
        // intersecting them: a freeform body whose Shell
        // failed, or built walls that are not valid, builds
        // 6: where two faces close to a knife's edge (a keel at its forefoot)
        // their offsets are joined so too: one saved failed
        // now builds, and one saved with two slivers at its bow, which put its
        // volume 4% out, has none
        // 7: walls a hair thicker than half of a plate are refused: the engine's own ways of making them left a slit
        // inside where their offsets had passed each other
        // 8: walls carried on past a rim that closes on itself go all the way
        // round it: a sixth of the rim could be left short, as rounding had
        // it, and a hull's Shell failed on Windows that built on a Mac
        Feature::Shell(_) => 8,
        Feature::Draft(_) => 0,
        Feature::Hole(_) => 0,
        Feature::LinearPattern(_) => 0,
        Feature::CircularPattern(_) => 0,
        Feature::DeleteBody(_) => 0,
        Feature::MoveBodies(_) => 0,
        Feature::Scale(_) => 0,
        Feature::Datum(_) => 0,
        // 1: a guide that is one curve of a 3D sketch is read where it is in
        // space: it was read on the Top Plane, and refused as
        // not reaching the sections
        // 2: a solid with an open profile is refused, to be a surface: one open chain built an open sheet kept as a solid
        // body
        // 3: a closed chain of several curves is fitted C1 where they hand
        // on and at its seam, as an open one is: fitted
        // smooth to the second derivative through joints where the curvature
        // jumps, it missed its curves by hundredths of a millimetre and was
        // refused. A join between two
        // edges keeps its free ends as built, two columns in, and the plate
        // reads its rows on the surface along them: two
        // strips ending where they meet creased across it. Open sections are
        // spaced across by how far apart their ends are:
        // two lofts through the halves of an outline did not meet
        // 4: guides that run on smoothly from one another, or were said to, are
        // one guide: each was a guide of its own, so a guide in
        // pieces was refused as not reaching the profiles
        // 5: a surface across two ends that meet faces tangent nowhere folds
        // where the ways out of an end run together: round a
        // hole's tight nose and through a wing's leading edge the row of
        // control points beside the end ran back along it, a knot of stripes
        // there. A guide along an end is fitted at the guide's own pace, so
        // two surfaces that share it lie together along it; each row between
        // two stations leaves them as its own points do, so the surface
        // moves by microns beside a corner or a guide. One that stands
        // square to every face beside it faces as it was built: it faced
        // either way by rounding, so one saved may face the other way now,
        // and a Thicken or an Offset Surface of it go to the other side. A
        // side that runs along a guide is the guide's own curve (its curves
        // joined into one where it is several), so two surfaces made each
        // side of one guide have one edge along it and knit
        Feature::Loft(_) => 5,
        // 1: along a path that closes smoothly and is not planar, the profile
        // comes back as it left and the sweep closes on itself (OCCT patch 0039): it was refused as passing through itself, and a
        // surface's end did not meet its start
        // 2: along a flat path that does not build turning as little as it
        // can, the profile is held square to the path's plane:
        // a C whose legs point exactly opposite ways failed with Profile twist
        // None, so one saved failed now builds
        Feature::Sweep(_) => 2,
        Feature::Import(_) => 0,
        // 1: a closed chain of several curves is fitted C1 where they hand
        // on and at its seam, as an open one is: fitted
        // smooth to the second derivative through joints where the curvature
        // jumps, it missed its curves by hundredths of a millimetre and was
        // refused. A fill round one loop is C1 where a side's edges hand on,
        // and halves no span past its side's points: a run
        // of lines and rounds as one side was missed by half a millimetre. A join between two
        // edges keeps its free ends as built, two columns in, and the plate
        // reads its rows on the surface along them: two
        // strips ending where they meet creased across it. Open sections are
        // spaced across by how far apart their ends are:
        // two lofts through the halves of an outline did not meet
        // 2: a surface across two ends that meet faces tangent nowhere folds
        // where the ways out of an end run together: round a
        // hole's tight nose and through a wing's leading edge the row of
        // control points beside the end ran back along it, a knot of stripes
        // there. A guide along an end is fitted at the guide's own pace, so
        // two surfaces that share it lie together along it; each row between
        // two stations leaves them as its own points do, so the surface
        // moves by microns beside a corner or a guide. One that stands
        // square to every face beside it faces as it was built: it faced
        // either way by rounding, so one saved may face the other way now,
        // and a Thicken or an Offset Surface of it go to the other side. A
        // side that runs along a guide is the guide's own curve (its curves
        // joined into one where it is several), so two surfaces made each
        // side of one guide have one edge along it and knit
        Feature::Boundary(_) => 2,
        // 1: three or more open curves side by side are a loft's sections, the
        // surface through them in the order they lie: one
        // round ran along each and back along the next, a sheet folded on itself
        // 2: a closed chain of several curves is fitted C1 where they hand
        // on and at its seam, as an open one is: fitted
        // smooth to the second derivative through joints where the curvature
        // jumps, it missed its curves by hundredths of a millimetre and was
        // refused. A fill round one loop is C1 where a side's edges hand on,
        // and halves no span past its side's points: a run
        // of lines and rounds as one side was missed by half a millimetre. A join between two
        // edges keeps its free ends as built, two columns in, and the plate
        // reads its rows on the surface along them: two
        // strips ending where they meet creased across it. Open sections are
        // spaced across by how far apart their ends are:
        // two lofts through the halves of an outline did not meet
        // 3: a Velar's guide curves that run on smoothly from one another, or
        // were said to, are one guide: each was a guide of its
        // own, so a join's guide in pieces was refused as not reaching across
        // 4: a surface across two ends that meet faces tangent nowhere folds
        // where the ways out of an end run together: round a
        // hole's tight nose and through a wing's leading edge the row of
        // control points beside the end ran back along it, a knot of stripes
        // there. A guide along an end is fitted at the guide's own pace, so
        // two surfaces that share it lie together along it; each row between
        // two stations leaves them as its own points do, so the surface
        // moves by microns beside a corner or a guide. One that stands
        // square to every face beside it faces as it was built: it faced
        // either way by rounding, so one saved may face the other way now,
        // and a Thicken or an Offset Surface of it go to the other side. A
        // side that runs along a guide is the guide's own curve (its curves
        // joined into one where it is several), so two surfaces made each
        // side of one guide have one edge along it and knit
        Feature::Fill(_) => 4,
        Feature::Knit(_) => 0,
        // 1: pieces that close in a loop smooth all round are one smooth
        // closed edge: a circle crossed with a wave came in
        // two pieces meeting a tenth of a degree off tangent
        Feature::ProjectedCurve(_) => 1,
        Feature::Bridge(_) => 0,
        // 1: a sheet's flat lies on the Top plane: it stood in
        // the plane of the profile's first panel, and a flat kept in a file
        // for a configuration not showing would lie as it did
        // 2: a flat that crosses itself is refused, where one could be kept with
        // the overlap cut out of it
        Feature::BaseFlange(_) => 2,
        Feature::EdgeFlange(_) => 0,
        Feature::Hem(_) => 0,
        // 1: it keeps what it took away, which a pattern or a mirror of it copies
        Feature::NormalCut(_) => 1,
        // 1: two corners a side is too short for both of are refused, where they
        // were cut over one another to a point
        Feature::BreakCorner(_) => 1,
        Feature::CornerRelief(_) => 0,
        // 1: notches clear of each other are one cut, so
        // the walls they leave are named by it, no longer each by its own
        Feature::BendNotch(_) => 1,
        Feature::SketchedBend(_) => 0,
        Feature::Jog(_) => 0,
        Feature::Tab(_) => 0,
        Feature::ClosedCorner(_) => 0,
        // 1: a surface whose crossing with a body stops short of the body's
        // edges cuts it as if carried on past its own, in
        // Mutual and by a surface body cutting the bodies picked: such a
        // body was left whole, or the Cut failed
        Feature::Cut(_) => 1,
        Feature::Thicken(_) => 0,
        Feature::OffsetSurface(_) => 0,
        Feature::DeleteFace(_) => 0,
        // 1: Same Surface grows the face in its own surface past any open
        // edge, carried on where it must be, the face rebuilt with its other
        // edges kept: a trimmed edge failed, and a face alone
        // that does not fill its surface lost every trim but the edge picked.
        // 2: two faces knitted along an edge, both extended where it ends, are
        // carried on along it together, sharing one edge past it, Same Surface
        // and Linear: each grew on its own, and the two parted
        // 3: an edge that ran out to the end of an extended edge is one edge
        // with what was grown of it, where it runs on smoothly: it stayed two
        // 4: a rim that closes on itself is extended all the way round: a
        // sixth of it could be left out, as rounding had it
        Feature::ExtendSurface(_) => 4,
        // 1: where nothing either side of a cut carries on across it, the
        // face is carried on across the picked edges in its own surface: it failed, as on every trim of an offset of a
        // trimmed face, so one saved failed now builds
        Feature::RepairSurface(_) => 1,
        Feature::SplitSurface(_) => 0,
        Feature::Base(_) => 0,
        Feature::Component(_) => 0,
        Feature::Mate(_) => 0,
        Feature::ComponentPattern(_) => 0,
    }
}

impl Data for Feature {
    const RULES: u32 = RULES;

    fn kind_rules(&self) -> u32 {
        kind_rules(self)
    }

    fn links(&self) -> Vec<ObjectId> {
        match self {
            // what it reads of the model: its face's body, its links'
            // sources
            Feature::Sketch(s) => s.model_links(),
            Feature::Extrude(e) => e.links(),
            Feature::Fillet(f) => f.builds_on(),
            Feature::Chamfer(c) => c.builds_on(),
            Feature::Revolve(r) => r.links(),
            Feature::Combine(c) => c.bases.clone(),
            Feature::Mirror(m) => m.links(),
            Feature::Shell(s) => vec![s.base],
            Feature::Draft(d) => d.links(),
            Feature::Hole(h) => h.links(),
            Feature::LinearPattern(p) => p.links(),
            Feature::CircularPattern(p) => p.links(),
            Feature::DeleteBody(d) => d.bases.clone(),
            Feature::MoveBodies(m) => m.links(),
            Feature::Scale(s) => s.links(),
            Feature::Datum(d) => d.links(),
            Feature::Loft(l) => l.links(),
            Feature::Sweep(s) => s.links(),
            // it reads its file alone, the Base its table
            Feature::Import(_) | Feature::Base(_) => vec![],
            Feature::Boundary(b) => b.links(),
            Feature::Fill(f) => f.links(),
            Feature::Knit(k) => k.bases.clone(),
            Feature::ProjectedCurve(p) => p.links(),
            Feature::Bridge(b) => b.links(),
            Feature::BaseFlange(x) => x.profile.sketch().into_iter().collect(),
            Feature::Cut(c) => c.links(),
            Feature::Thicken(t) => t.bases.clone(),
            Feature::NormalCut(x) => {
                let mut links = x.bases.clone();
                links.extend(x.profile.sketch());
                links
            }
            Feature::SketchedBend(x) => {
                let mut links = x.bases.clone();
                links.extend(x.profile.sketch());
                links
            }
            Feature::Jog(x) => {
                let mut links = x.bases.clone();
                links.extend(x.profile.sketch());
                links
            }
            Feature::Tab(x) => {
                let mut links = x.bases.clone();
                links.extend(x.profile.sketch());
                links
            }
            Feature::OffsetSurface(o) => o.bases.clone(),
            Feature::DeleteFace(d) => vec![d.base],
            Feature::ExtendSurface(x) => x.builds_on(),
            Feature::RepairSurface(x) => x.builds_on(),
            Feature::SplitSurface(x) => vec![x.base, x.sketch],
            Feature::EdgeFlange(x) => vec![x.base],
            Feature::Hem(x) => vec![x.base],
            Feature::BreakCorner(x) => vec![x.base],
            Feature::CornerRelief(x) => vec![x.base],
            Feature::BendNotch(x) => vec![x.base],
            Feature::ClosedCorner(x) => vec![x.base],
            // what a component shows is its part's, what a mate holds the
            // solver's: neither is built from another object
            Feature::Component(_) | Feature::Mate(_) | Feature::ComponentPattern(_) => vec![],
        }
    }

    fn weight(&self) -> usize {
        match self {
            Feature::Sketch(s) => 256 + 160 * (s.state.geometry.len() + s.state.constraints.len()),
            Feature::Extrude(_) | Feature::Revolve(_) => 512,
            Feature::Fillet(f) => 256 + 512 * f.edges.len(),
            Feature::Chamfer(c) => 256 + 512 * c.edges.len(),
            Feature::Combine(c) => 256 + 16 * c.bodies.len(),
            Feature::Mirror(_) => 512,
            Feature::Shell(s) => 256 + 512 * (s.faces.len() + s.solid.len() + s.follow.len()),
            Feature::Draft(d) => 768 + 512 * d.faces.len(),
            Feature::Hole(_) => 1024,
            Feature::LinearPattern(_) | Feature::CircularPattern(_) => 1024,
            Feature::DeleteBody(_) => 64,
            Feature::MoveBodies(_) => 512,
            Feature::Scale(s) => 512 + 256 * s.bodies.len(),
            Feature::Datum(d) => 128 + 64 * d.refs.len(),
            Feature::Loft(l) => 512 + 256 * (l.profiles.len() + l.guides.len()),
            Feature::Sweep(s) => 512 + 256 * s.path.len(),
            Feature::Import(x) => 512 + 64 * x.bodies.len() + 256 * x.lost.len(),
            // its rows, the blobs this version added, and its notes' features
            Feature::Base(x) => {
                512 + 160 * x.rows.len()
                    + x.added as usize
                    + x.rows
                        .iter()
                        .filter_map(|r| r.note.as_ref())
                        .map(|n| 256 + n.feature.data.weight())
                        .sum::<usize>()
            }
            Feature::Boundary(b) => 512 + 256 * (b.first.len() + b.second.len()),
            Feature::Fill(f) => 512 + 256 * (f.edges.len() + f.guides.len()),
            Feature::Knit(k) => 256 + 16 * k.bodies.len(),
            Feature::ProjectedCurve(_) | Feature::Bridge(_) => 256,
            Feature::BaseFlange(_) => 512,
            Feature::Cut(c) => 512 + 16 * c.bodies.len() + 24 * c.delete.len(),
            Feature::Thicken(t) => 256 + 16 * t.bodies.len(),
            Feature::OffsetSurface(o) => 256 + 512 * o.faces.len(),
            Feature::DeleteFace(d) => 256 + 512 * d.faces.len(),
            Feature::ExtendSurface(x) => 256 + 512 * x.edges.len(),
            Feature::RepairSurface(x) => 256 + 512 * x.edges.len(),
            Feature::SplitSurface(x) => 512 + 512 * x.faces.len(),
            Feature::EdgeFlange(x) => 256 + 512 * x.edges.len(),
            Feature::Hem(x) => 256 + 512 * x.edges.len(),
            Feature::BreakCorner(x) => 256 + 256 * x.edges.len(),
            Feature::CornerRelief(x) => 256 + 512 * x.corners.len(),
            Feature::BendNotch(x) => 512 + 256 * x.bends.len(),
            Feature::NormalCut(_) => 2048,
            Feature::SketchedBend(_) | Feature::Jog(_) | Feature::Tab(_) => 1024,
            Feature::ClosedCorner(x) => 512 + 256 * x.faces.len(),
            Feature::Component(_) => 256,
            Feature::Mate(_) | Feature::ComponentPattern(_) => 1024,
        }
    }

    // The model's side of skipping, deleting and variables: what a failed feature passes on, where
    // a delete moves what used one, and the numbers a variable can drive.

    /// A failed solid feature passes the bodies it built on: a dress-up its
    /// body's state before it; a join (which built on several) the last of
    /// them, the link the model knows it by (what it leaves in its place is
    /// the whole part before it: `Library::without`).
    fn passes(&self) -> Option<ObjectId> {
        match self {
            Feature::Sketch(_) => None,
            Feature::Fillet(f) => Some(f.base),
            Feature::Chamfer(c) => Some(c.base),
            Feature::Shell(s) => Some(s.base),
            Feature::Draft(d) => Some(d.base),
            Feature::DeleteFace(d) => Some(d.base),
            Feature::ExtendSurface(x) => Some(x.base),
            Feature::RepairSurface(x) => Some(x.base),
            Feature::SplitSurface(x) => Some(x.base),
            Feature::EdgeFlange(x) => Some(x.base),
            Feature::Hem(x) => Some(x.base),
            Feature::BreakCorner(x) => Some(x.base),
            Feature::CornerRelief(x) => Some(x.base),
            Feature::BendNotch(x) => Some(x.base),
            Feature::ClosedCorner(x) => Some(x.base),
            other => other.bases().last().copied(),
        }
    }

    /// A feature deleted: what built on it builds on what it built on
    /// (an extrude's sketch is no body: an extrude without it fails).
    fn relink(&mut self, old: ObjectId, new: Option<ObjectId>) -> bool {
        let swap = |bases: &mut Vec<ObjectId>| {
            let Some(i) = bases.iter().position(|b| *b == old) else {
                return false;
            };
            match new {
                Some(n) if !bases.contains(&n) => bases[i] = n,
                _ => {
                    bases.remove(i);
                }
            }
            true
        };
        match self {
            Feature::Sketch(s) => s.relink_model(old, new),
            Feature::Extrude(e) => swap(&mut e.bases),
            Feature::Revolve(r) => swap(&mut r.bases),
            Feature::Combine(c) => swap(&mut c.bases),
            Feature::Mirror(m) => swap(&mut m.bases),
            Feature::Hole(h) => swap(&mut h.bases),
            Feature::LinearPattern(p) => swap(&mut p.bases),
            Feature::CircularPattern(p) => swap(&mut p.bases),
            Feature::DeleteBody(x) => swap(&mut x.bases),
            Feature::MoveBodies(x) => swap(&mut x.bases),
            Feature::Scale(x) => swap(&mut x.bases),
            Feature::Cut(x) => swap(&mut x.bases),
            Feature::Thicken(x) => swap(&mut x.bases),
            Feature::NormalCut(x) => swap(&mut x.bases),
            Feature::SketchedBend(x) => swap(&mut x.bases),
            Feature::Jog(x) => swap(&mut x.bases),
            Feature::Tab(x) => swap(&mut x.bases),
            Feature::OffsetSurface(x) => swap(&mut x.bases),
            Feature::Loft(x) => swap(&mut x.bases),
            Feature::Sweep(x) => swap(&mut x.bases),
            Feature::Boundary(x) => swap(&mut x.bases),
            Feature::Fill(x) => swap(&mut x.bases),
            Feature::Knit(x) => swap(&mut x.bases),
            Feature::Datum(d) => d.relink(old, new),
            Feature::Fillet(f) if !f.bases.is_empty() => {
                let moved = swap(&mut f.bases);
                if let Some(&last) = f.bases.last() {
                    f.base = last;
                }
                moved
            }
            Feature::Chamfer(c) if !c.bases.is_empty() => {
                let moved = swap(&mut c.bases);
                if let Some(&last) = c.bases.last() {
                    c.base = last;
                }
                moved
            }
            Feature::Fillet(f) if f.base == old => match new {
                Some(n) => {
                    f.base = n;
                    true
                }
                None => false,
            },
            Feature::Chamfer(c) if c.base == old => match new {
                Some(n) => {
                    c.base = n;
                    true
                }
                None => false,
            },
            Feature::Shell(x) if x.base == old => match new {
                Some(n) => {
                    x.base = n;
                    true
                }
                None => false,
            },
            Feature::Draft(x) if x.base == old => match new {
                Some(n) => {
                    x.base = n;
                    true
                }
                None => false,
            },
            Feature::DeleteFace(x) if x.base == old => match new {
                Some(n) => {
                    x.base = n;
                    true
                }
                None => false,
            },
            Feature::ExtendSurface(x) if !x.bases.is_empty() => {
                let moved = swap(&mut x.bases);
                if let Some(&last) = x.bases.last() {
                    x.base = last;
                }
                moved
            }
            Feature::ExtendSurface(x) if x.base == old => match new {
                Some(n) => {
                    x.base = n;
                    true
                }
                None => false,
            },
            Feature::RepairSurface(x) if !x.bases.is_empty() => {
                let moved = swap(&mut x.bases);
                if let Some(&last) = x.bases.last() {
                    x.base = last;
                }
                moved
            }
            Feature::RepairSurface(x) if x.base == old => match new {
                Some(n) => {
                    x.base = n;
                    true
                }
                None => false,
            },
            // its sketch is no body: without it, it fails
            Feature::SplitSurface(x) if x.base == old => match new {
                Some(n) => {
                    x.base = n;
                    true
                }
                None => false,
            },
            Feature::EdgeFlange(x) if x.base == old => match new {
                Some(n) => {
                    x.base = n;
                    true
                }
                None => false,
            },
            Feature::Hem(x) if x.base == old => match new {
                Some(n) => {
                    x.base = n;
                    true
                }
                None => false,
            },
            Feature::BreakCorner(x) if x.base == old => match new {
                Some(n) => {
                    x.base = n;
                    true
                }
                None => false,
            },
            Feature::CornerRelief(x) if x.base == old => match new {
                Some(n) => {
                    x.base = n;
                    true
                }
                None => false,
            },
            Feature::BendNotch(x) if x.base == old => match new {
                Some(n) => {
                    x.base = n;
                    true
                }
                None => false,
            },
            Feature::ClosedCorner(x) if x.base == old => match new {
                Some(n) => {
                    x.base = n;
                    true
                }
                None => false,
            },
            // the other body's feature deleted: what built on it, or none
            // (the neutral face then fails as gone)
            Feature::Draft(x) if x.neutral_base == Some(old) => {
                x.neutral_base = new;
                true
            }
            _ => false,
        }
    }

    fn number(&self, path: &str) -> Option<f64> {
        match (self, path) {
            (Feature::Sketch(s), p) => {
                let i: usize = p.strip_prefix("constraints.")?.parse().ok()?;
                s.state.constraints.get(i)?.value
            }
            (Feature::Mate(m), assembly::VALUE) => m.value,
            (Feature::Mate(m), assembly::LEAST) => m.limits.as_ref()?.least,
            (Feature::Mate(m), assembly::MOST) => m.limits.as_ref()?.most,
            // a component's argument: its own value; one
            // at its script's default is not kept, and has none here
            (Feature::Component(c), p) if p.starts_with(assembly::ARGUMENT) => c
                .part
                .arguments
                .get(&p[assembly::ARGUMENT.len()..])
                .and_then(serde_json::Value::as_f64),
            // a component pattern's values, each able to follow a variable
            (Feature::ComponentPattern(p), assembly::COUNT) => Some(f64::from(p.how.count())),
            (Feature::ComponentPattern(p), assembly::SPACING) => match p.how {
                cad_core::assembly::PatternHow::Linear { spacing, .. } => Some(spacing),
                _ => None,
            },
            (Feature::ComponentPattern(p), assembly::ANGLE) => match p.how {
                cad_core::assembly::PatternHow::Circular { angle, .. } => Some(angle),
                _ => None,
            },
            (Feature::ComponentPattern(p), assembly::COUNT_ACROSS) => {
                p.how.rows().map(|r| f64::from(r.count))
            }
            (Feature::ComponentPattern(p), assembly::SPACING_ACROSS) => {
                p.how.rows().map(|r| r.spacing)
            }
            // a feature tool's (`numbers.rs`)
            _ => self.tool_number(path),
        }
    }

    /// A sketch's dimensions keep their expressions as typed beside the
    /// model's bindings (`Constraint::expression`, what `sketch.get` gives
    /// and a later edit binds from): a variable renamed is renamed there
    /// too.
    fn rename_variable(&mut self, from: &str, to: &str) -> bool {
        let Feature::Sketch(s) = self else {
            return false;
        };
        let mut changed = false;
        for c in &mut s.state.constraints {
            if let Some(t) = c.expression.as_mut() {
                let renamed = cad_core::expr::rename(t, from, to);
                if renamed != *t {
                    *t = renamed;
                    changed = true;
                }
            }
        }
        changed
    }

    /// A value as the app takes the same value typed (the protocol's
    /// variables): an extrude's length keeps the side its sign says; a
    /// radius or a size is more than 0; a revolve's angle within a turn; a
    /// sketch's dimension is set and the sketch solved again, unless that
    /// leaves a solved sketch unsolved.
    fn set_number(&mut self, path: &str, value: f64) -> Result<bool, cad_words::Text> {
        match (self, path) {
            (Feature::Sketch(s), p) if p.starts_with("constraints.") => {
                let i: usize = p["constraints.".len()..]
                    .parse()
                    .map_err(|_| words::p_is_not_a_dimension(p))?;
                let c = s
                    .state
                    .constraints
                    .get(i)
                    .ok_or_else(|| words::p_is_not_a_dimension(p))?;
                // an offset's tie keeps its side, the sign it has
                let value = match c.kind {
                    cad_protocol::sketch::ConstraintKind::Offset => {
                        c.value.unwrap_or(1.0).signum() * value.abs()
                    }
                    _ => value,
                };
                if c.value == Some(value) {
                    return Ok(false);
                }
                let unit = match c.kind {
                    cad_protocol::sketch::ConstraintKind::Angle => "°",
                    _ => " mm",
                };
                // A solve that leaves a solved sketch conflicting, redundant
                // or failed is not kept (FreeCAD writes no geometry then
                // either): the solver can come to rest on a curve collapsed
                // exactly (a width of 0: a line of no length), and from there
                // no later value solves it again. The value does not fit; the
                // sketch keeps its last solution until a later value or an
                // undo mends it.
                let mut state = s.state.clone();
                // an offset is one distance: every tie of it bound as this one
                // is goes with it, before the solve. One at a
                // time, the chain was solved with two distances in it, which
                // a round used up by one of them cannot be
                let ties: Vec<usize> = cad_sketch::offset::offset_of(&state, c)
                    .map(|key| {
                        cad_sketch::offset::ties_of(&state, key)
                            .into_iter()
                            .filter(|t| t.expression == c.expression)
                            .map(|t| t.id.0 as usize)
                            .collect()
                    })
                    .unwrap_or_default();
                for k in ties {
                    if let Some(t) = state.constraints.get_mut(k) {
                        t.value = Some(t.value.unwrap_or(1.0).signum() * value.abs());
                    }
                }
                state.constraints[i].value = Some(value);
                // a fillet's radius: its rounds placed for it first, so the
                // curves they join stay where they are
                cad_sketch::ops::place_rounds(&mut state, i);
                cad_gcs::solve(&mut state);
                if solved(&s.state) && !solved(&state) {
                    return Err(words::the_sketch_cannot_be_solved_with(unit, value));
                }
                s.state = state;
                Ok(true)
            }
            (Feature::Mate(m), assembly::VALUE) if m.value.is_some() => {
                set(&mut m.value, Some(value))
            }
            (Feature::Mate(m), assembly::LEAST | assembly::MOST) if m.limits.is_some() => {
                // the two may cross for a moment as one variable moves both:
                // the solve says so if they stay so
                let limits = m.limits.get_or_insert_default();
                set(
                    match path {
                        assembly::LEAST => &mut limits.least,
                        _ => &mut limits.most,
                    },
                    Some(value),
                )
            }
            // a component's argument: the engine makes it
            // regular against its script's declaration as it loads the set
            (Feature::Component(c), p) if p.starts_with(assembly::ARGUMENT) => {
                if !value.is_finite() {
                    return Err(words::AN_ARGUMENT_MUST_BE_A_NUMBER.into());
                }
                let name = p[assembly::ARGUMENT.len()..].to_owned();
                let now = c
                    .part
                    .arguments
                    .get(&name)
                    .and_then(serde_json::Value::as_f64);
                if now == Some(value) {
                    return Ok(false);
                }
                c.part
                    .arguments
                    .insert(name, serde_json::Value::from(value));
                Ok(true)
            }
            (Feature::ComponentPattern(p), assembly::COUNT) => {
                let n = whole(value, 2)?;
                copied(p, u64::from(n) * u64::from(p.how.row_count()))?;
                match &mut p.how {
                    cad_core::assembly::PatternHow::Linear { count, .. }
                    | cad_core::assembly::PatternHow::Circular { count, .. } => set(count, n),
                }
            }
            (Feature::ComponentPattern(p), assembly::SPACING) => match &mut p.how {
                cad_core::assembly::PatternHow::Linear { spacing, .. } => {
                    if !(value.is_finite() && value.abs() > 1e-9) {
                        return Err(words::ITS_SPACING_MUST_BE_MORE_THAN.into());
                    }
                    set(spacing, value)
                }
                _ => Err(words::A_PATTERN_ROUND_AN_AXIS_HAS.into()),
            },
            (
                Feature::ComponentPattern(p),
                path @ (assembly::COUNT_ACROSS | assembly::SPACING_ACROSS),
            ) => {
                let count = u64::from(p.how.count());
                if path == assembly::COUNT_ACROSS {
                    copied(p, count * u64::from(whole(value, 2)?))?;
                } else if !(value.is_finite() && value.abs() > 1e-9) {
                    return Err(words::ITS_SPACING_MUST_BE_MORE_THAN.into());
                }
                match &mut p.how {
                    cad_core::assembly::PatternHow::Linear {
                        rows: Some(rows), ..
                    } if path == assembly::COUNT_ACROSS => set(&mut rows.count, whole(value, 2)?),
                    cad_core::assembly::PatternHow::Linear {
                        rows: Some(rows), ..
                    } => set(&mut rows.spacing, value),
                    _ => Err(words::A_PATTERN_OF_ONE_DIRECTION_HAS.into()),
                }
            }
            (Feature::ComponentPattern(p), assembly::ANGLE) => match &mut p.how {
                cad_core::assembly::PatternHow::Circular { angle, .. } => {
                    if !(value.is_finite() && value.abs() > 1e-9 && value.abs() <= 360.0) {
                        return Err(words::ITS_ANGLE_MUST_BE_MORE_THAN.into());
                    }
                    set(angle, value)
                }
                _ => Err(words::A_PATTERN_ALONG_A_DIRECTION_HAS.into()),
            },
            // a feature tool's (`numbers.rs`)
            (f, path) => f.set_tool_number(path, value),
        }
    }
}

/// Refuses more than a component pattern makes: `each` instances of every
/// one of its seeds.
fn copied(p: &assembly::ComponentPattern, each: u64) -> Result<(), cad_words::Text> {
    if each * (p.seeds.len().max(1) as u64) > u64::from(assembly::MOST_COPIED) {
        return Err(words::a_pattern_can_make_at_most(assembly::MOST_COPIED));
    }
    Ok(())
}

/// Sets `field` to `value`; whether it changed.
fn set<T: PartialEq>(field: &mut T, value: T) -> Result<bool, cad_words::Text> {
    let changed = *field != value;
    *field = value;
    Ok(changed)
}

/// A count bound to a variable as the kernel takes one (`_whole`): the
/// value rounded half away from zero, as the app rounds one typed, and at
/// least `least`; refused when it is no number.
fn whole(value: f64, least: u32) -> Result<u32, cad_words::Text> {
    if !value.is_finite() {
        return Err(words::value_instances_is_no_count(value));
    }
    let r = value.round().max(f64::from(least));
    Ok(if r >= f64::from(u32::MAX) {
        u32::MAX
    } else {
        r as u32
    })
}

/// Whether a sketch's last solve came out as FreeCAD writes its geometry:
/// nothing conflicting, redundant, malformed or failed (a partial
/// redundancy is only said).
fn solved(state: &cad_protocol::sketch::SketchState) -> bool {
    use cad_protocol::sketch::SolveStatus;
    matches!(
        state.solve.status,
        SolveStatus::Ok | SolveStatus::PartiallyRedundant
    )
}

impl Feature {
    pub fn is_sketch(&self) -> bool {
        matches!(self, Feature::Sketch(_))
    }

    /// The profiles it sweeps, lofts through or cuts by.
    pub fn profiles(&self) -> Vec<&Profile> {
        match self {
            Feature::Extrude(x) => vec![&x.profile],
            Feature::Revolve(x) => vec![&x.profile],
            Feature::Sweep(x) => vec![&x.profile],
            Feature::Loft(x) => x.profiles.iter().collect(),
            Feature::BaseFlange(x) => vec![&x.profile],
            Feature::NormalCut(x) => vec![&x.profile],
            Feature::SketchedBend(x) => vec![&x.profile],
            Feature::Jog(x) => vec![&x.profile],
            Feature::Tab(x) => vec![&x.profile],
            _ => vec![],
        }
    }

    /// [`Feature::profiles`], to change in place.
    pub fn profiles_mut(&mut self) -> Vec<&mut Profile> {
        match self {
            Feature::Extrude(x) => vec![&mut x.profile],
            Feature::Revolve(x) => vec![&mut x.profile],
            Feature::Sweep(x) => vec![&mut x.profile],
            Feature::Loft(x) => x.profiles.iter_mut().collect(),
            Feature::BaseFlange(x) => vec![&mut x.profile],
            Feature::NormalCut(x) => vec![&mut x.profile],
            Feature::SketchedBend(x) => vec![&mut x.profile],
            Feature::Jog(x) => vec![&mut x.profile],
            Feature::Tab(x) => vec![&mut x.profile],
            _ => vec![],
        }
    }

    /// A reference plane, axis or point: no body, placed by its
    /// references.
    pub fn is_datum(&self) -> bool {
        matches!(self, Feature::Datum(_))
    }

    /// Whether its number at `path` goes the other way than its sign says: a
    /// spacing and an angle whose way is kept apart from their size.
    pub fn reversed(&self, path: &str) -> Option<bool> {
        match (self, path) {
            (Feature::LinearPattern(p), "first.spacing") => Some(p.first.reversed),
            (Feature::LinearPattern(p), "second.spacing") => Some(p.second.as_ref()?.reversed),
            (Feature::CircularPattern(p), "angle") => Some(p.reversed),
            (Feature::Draft(x), "angle") => Some(x.reversed),
            _ => None,
        }
    }

    /// [`Feature::reversed`], to turn it round.
    pub fn reversed_mut(&mut self, path: &str) -> Option<&mut bool> {
        match (self, path) {
            (Feature::LinearPattern(p), "first.spacing") => Some(&mut p.first.reversed),
            (Feature::LinearPattern(p), "second.spacing") => Some(&mut p.second.as_mut()?.reversed),
            (Feature::CircularPattern(p), "angle") => Some(&mut p.reversed),
            (Feature::Draft(x), "angle") => Some(&mut x.reversed),
            _ => None,
        }
    }

    /// The bodies it leaves as they are (`Extrude::apart`): none but for
    /// the tools that add to or cut bodies by what they meet.
    pub fn apart(&self) -> &[ObjectId] {
        match self {
            Feature::Extrude(x) => &x.apart,
            Feature::Revolve(r) => &r.apart,
            Feature::Loft(l) => &l.apart,
            Feature::Sweep(s) => &s.apart,
            _ => &[],
        }
    }

    /// The bodies it is limited to (`Extrude::only`): none where it may
    /// reach every one, as a feature that reaches none by itself does.
    pub fn only(&self) -> &[ObjectId] {
        match self {
            Feature::Extrude(x) => &x.only,
            Feature::Revolve(r) => &r.only,
            Feature::Loft(l) => &l.only,
            Feature::Sweep(s) => &s.only,
            Feature::Thicken(t) => &t.only,
            Feature::LinearPattern(p) => &p.only,
            Feature::CircularPattern(p) => &p.only,
            Feature::Mirror(m) => &m.only,
            Feature::Hole(h) => &h.only,
            _ => &[],
        }
    }

    /// The features whose bodies it builds on: a dress-up its body's state
    /// before it; a join every body at its place (`bases`); none for a
    /// sketch or a feature that makes a body of its own.
    pub fn bases(&self) -> Vec<ObjectId> {
        match self {
            Feature::Sketch(_) => vec![],
            Feature::Extrude(e) => e.bases.clone(),
            Feature::Revolve(r) => r.bases.clone(),
            Feature::Fillet(f) => f.builds_on(),
            Feature::Chamfer(c) => c.builds_on(),
            Feature::Combine(c) => c.bases.clone(),
            Feature::Mirror(m) => m.bases.clone(),
            Feature::Shell(s) => vec![s.base],
            Feature::Draft(d) => vec![d.base],
            Feature::Hole(h) => h.bases.clone(),
            Feature::LinearPattern(p) => p.bases.clone(),
            Feature::CircularPattern(p) => p.bases.clone(),
            Feature::DeleteBody(x) => x.bases.clone(),
            Feature::MoveBodies(x) => x.bases.clone(),
            Feature::Scale(x) => x.bases.clone(),
            Feature::Loft(l) => l.bases.clone(),
            Feature::Sweep(s) => s.bases.clone(),
            Feature::Datum(_) => vec![],
            Feature::Import(_) | Feature::Base(_) => vec![],
            Feature::Boundary(b) => b.bases.clone(),
            Feature::Fill(f) => f.bases.clone(),
            Feature::Knit(k) => k.bases.clone(),
            Feature::ProjectedCurve(_) => vec![],
            // a body of its own, built on nothing but its sketch
            Feature::BaseFlange(_) => vec![],
            Feature::Bridge(b) => b.bases.clone(),
            Feature::Cut(x) => x.bases.clone(),
            Feature::Thicken(x) => x.bases.clone(),
            Feature::NormalCut(x) => x.bases.clone(),
            Feature::SketchedBend(x) => x.bases.clone(),
            Feature::Jog(x) => x.bases.clone(),
            Feature::Tab(x) => x.bases.clone(),
            Feature::OffsetSurface(x) => x.bases.clone(),
            Feature::DeleteFace(x) => vec![x.base],
            Feature::ExtendSurface(x) => x.builds_on(),
            Feature::RepairSurface(x) => x.builds_on(),
            Feature::SplitSurface(x) => vec![x.base],
            Feature::EdgeFlange(x) => vec![x.base],
            Feature::Hem(x) => vec![x.base],
            Feature::BreakCorner(x) => vec![x.base],
            Feature::CornerRelief(x) => vec![x.base],
            Feature::BendNotch(x) => vec![x.base],
            Feature::ClosedCorner(x) => vec![x.base],
            Feature::Component(_) | Feature::Mate(_) | Feature::ComponentPattern(_) => vec![],
        }
    }

    /// The last of them: what it builds on, for a tree's row.
    pub fn base(&self) -> Option<ObjectId> {
        self.bases().last().copied()
    }

    /// A join: a feature that reads every body at its place (an extrude or
    /// a revolve that merges into or cuts what it meets, a combine, a
    /// mirror, a hole: the body under it), and whose result is the whole part after it. Every other
    /// solid feature makes or changes one body and builds on it alone, so
    /// bodies rebuild apart.
    pub fn is_join(&self) -> bool {
        match self {
            Feature::Extrude(e) => !e.bases.is_empty(),
            Feature::Revolve(r) => !r.bases.is_empty(),
            Feature::Loft(l) => !l.bases.is_empty(),
            Feature::Sweep(s) => !s.bases.is_empty(),
            Feature::Boundary(b) => !b.bases.is_empty(),
            Feature::Fill(f) => !f.bases.is_empty(),
            // it consumes the bodies it knits: the whole part after it
            Feature::Knit(_) => true,
            // edges on several bodies: it changes each of them
            Feature::Fillet(f) => !f.bases.is_empty(),
            Feature::Chamfer(c) => !c.bases.is_empty(),
            // cuts in several surfaces: it changes each of them
            Feature::RepairSurface(x) => !x.bases.is_empty(),
            // edges on several surfaces: it grows each of them
            Feature::ExtendSurface(x) => !x.bases.is_empty(),
            Feature::Combine(_)
            | Feature::Mirror(_)
            | Feature::Hole(_)
            | Feature::LinearPattern(_)
            | Feature::CircularPattern(_)
            | Feature::DeleteBody(_)
            | Feature::MoveBodies(_)
            | Feature::Scale(_)
            | Feature::Cut(_)
            | Feature::Thicken(_)
            | Feature::NormalCut(_)
            | Feature::SketchedBend(_)
            | Feature::Jog(_)
            | Feature::Tab(_)
            | Feature::OffsetSurface(_) => true,
            _ => false,
        }
    }

    /// The body it makes or changes, by its data alone, when it is one: a
    /// new-body extrude or revolve its own, a dress-up its edges'. A new kind
    /// that makes or changes one body goes in here, which the compiler does not
    /// ask for: a sketch on its face finds the feature it follows by this.
    pub fn body_of(&self, id: ObjectId) -> Option<ObjectId> {
        match self {
            Feature::Extrude(_)
            | Feature::Revolve(_)
            | Feature::Loft(_)
            | Feature::Sweep(_)
            | Feature::Boundary(_)
            | Feature::Fill(_)
                if !self.is_join() =>
            {
                Some(id)
            }
            // always one of its own: without it a sketch or a plane on a sheet's face
            // had no body to follow, and said its face was gone
            Feature::BaseFlange(_) => Some(id),
            Feature::Fillet(f) => f.edges.first().map(|e| e.body),
            Feature::Chamfer(c) => c.edges.first().map(|e| e.body),
            Feature::Shell(s) => s.faces.first().map(|e| e.body),
            Feature::Draft(d) => d.faces.first().map(|e| e.body),
            Feature::DeleteFace(d) => d.faces.first().map(|e| e.body),
            Feature::ExtendSurface(x) => x.edges.first().map(|e| e.body),
            Feature::RepairSurface(x) => x.edges.first().map(|e| e.body),
            Feature::SplitSurface(x) => x.faces.first().map(|e| e.body),
            Feature::EdgeFlange(x) => x.edges.first().map(|e| e.body),
            Feature::Hem(x) => x.edges.first().map(|e| e.body),
            Feature::BreakCorner(x) => x.edges.first().map(|e| e.body),
            Feature::CornerRelief(x) => x.corners.first().map(|e| e.body),
            Feature::BendNotch(x) => x.bends.first().map(|e| e.body),
            Feature::ClosedCorner(x) => x.faces.first().map(|e| e.body),
            _ => None,
        }
    }

    /// Whether it changes one body's faces or edges, built on that body's
    /// state before it (a fillet, a chamfer, a shell).
    pub fn is_dressup(&self) -> bool {
        matches!(
            self,
            Feature::Fillet(_)
                | Feature::Chamfer(_)
                | Feature::Shell(_)
                | Feature::Draft(_)
                | Feature::DeleteFace(_)
                | Feature::ExtendSurface(_)
                | Feature::RepairSurface(_)
                | Feature::SplitSurface(_)
                | Feature::EdgeFlange(_)
                | Feature::Hem(_)
                | Feature::BreakCorner(_)
                | Feature::CornerRelief(_)
                | Feature::BendNotch(_)
                | Feature::ClosedCorner(_)
        )
    }

    /// A dress-up's base set to `base`.
    pub fn set_base(&mut self, base: ObjectId) {
        match self {
            Feature::Fillet(f) => f.base = base,
            Feature::Chamfer(c) => c.base = base,
            Feature::Shell(s) => s.base = base,
            Feature::Draft(d) => d.base = base,
            Feature::DeleteFace(d) => d.base = base,
            Feature::ExtendSurface(x) => x.base = base,
            Feature::RepairSurface(x) => x.base = base,
            Feature::SplitSurface(x) => x.base = base,
            Feature::EdgeFlange(x) => x.base = base,
            Feature::Hem(x) => x.base = base,
            Feature::BreakCorner(x) => x.base = base,
            Feature::CornerRelief(x) => x.base = base,
            Feature::BendNotch(x) => x.base = base,
            Feature::ClosedCorner(x) => x.base = base,
            _ => {}
        }
    }
}

/// The bodies at a place of the timeline, folded from the features before
/// it (`line`, built in order): a feature that makes or changes one body
/// sets that body's state; a join's result is the whole part after it. A
/// feature `result` has not built adds nothing (skipped, never stale).
pub fn fold<'a>(
    doc: &Document<Feature>,
    line: &[ObjectId],
    result: &dyn Fn(ObjectId) -> Option<&'a Built>,
) -> Vec<&'a Body> {
    // the bodies in order, and where each is among them: looked through
    // while they are few, indexed once they are many (a fold of a hundred
    // new bodies' features, by a map of every id, was most of a Delete
    // Body's time)
    let mut out: Vec<&'a Body> = vec![];
    let mut at: Option<HashMap<ObjectId, usize, BuildHasherDefault<IdHash>>> = None;
    for &f in line {
        let Some(Built::Solid { bodies, .. }) = result(f) else {
            continue;
        };
        if doc.get(f).is_some_and(|o| o.data.is_join()) {
            out = bodies.iter().collect();
            at = None;
            continue;
        }
        for b in bodies.iter().filter(|b| b.changed_by == f) {
            let found = match &mut at {
                Some(map) => map.get(&b.id).copied(),
                None if out.len() <= 16 => out.iter().position(|x| x.id == b.id),
                None => at
                    .insert(out.iter().enumerate().map(|(i, x)| (x.id, i)).collect())
                    .get(&b.id)
                    .copied(),
            };
            match found {
                Some(i) => out[i] = b,
                None => {
                    if let Some(map) = &mut at {
                        map.insert(b.id, out.len());
                    }
                    out.push(b);
                }
            }
        }
    }
    out
}

/// A hasher of ids alone: an id is a number already (a feature's, or a
/// made body's hashed bits), so a multiply spreads it (SipHash cost more
/// than the rest of a fold).
#[derive(Default)]
struct IdHash(u64);

impl std::hash::Hasher for IdHash {
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = (self.0.rotate_left(8) ^ u64::from(*b)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0 ^ n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// What a join reads of its bases: each base's result as `Inputs::of`
/// gives it, by the base's place among the links (a join's links start
/// with its bases, in order), so a fold of a hundred bases reads each
/// once, not by a search of the links each time (ten thousand comparisons
/// for a Delete Body of half a hundred bodies); none
/// where a base did not build. A base suppressed that leaves nothing in
/// its place (a body's first feature) is left out: the part has nothing
/// of it, and the join builds on the rest.
/// Gives each of `bodies` with no `from` the one it had going in, from
/// the results the feature built on: a body a feature changed is made from
/// what it was made from before (`Body::from`).
fn carry_from(bases: &[ObjectId], inputs: &Inputs<'_, Built>, bodies: &mut Bodies) {
    if bodies.iter().all(|b| b.from.is_some()) {
        return;
    }
    let Some(results) = base_results(bases, inputs) else {
        return;
    };
    let mut was: HashMap<ObjectId, ObjectId> = HashMap::new();
    for (_, r) in results {
        for b in r.bodies().into_iter().flat_map(|x| x.iter()) {
            if let Some(from) = b.from {
                was.entry(b.id).or_insert(from);
            }
        }
    }
    if was.is_empty() {
        return;
    }
    for b in bodies.0.iter_mut().filter(|b| b.from.is_none()) {
        b.from = was.get(&b.id).copied();
    }
}

fn base_results<'a>(
    bases: &[ObjectId],
    inputs: &'a Inputs<'_, Built>,
) -> Option<Vec<(ObjectId, &'a Built)>> {
    let mut out = Vec::with_capacity(bases.len());
    for (k, b) in bases.iter().enumerate() {
        let built = match inputs.links.get(k) {
            Some((id, built)) if id == b => *built,
            _ => None,
        };
        let (at, suppressed) = match built {
            Some(x) => (x.effective(), x.suppressed().is_some()),
            None => (inputs.of(*b), inputs.suppressed(*b).is_some()),
        };
        match at {
            Some(r) => out.push((*b, &**r)),
            None if suppressed => {}
            None => return None,
        }
    }
    Some(out)
}

/// A fold's reader over `base_results`: the next base is the one asked
/// for (a fold reads its line in order), else a search.
fn reader<'a>(results: &'a [(ObjectId, &'a Built)]) -> impl Fn(ObjectId) -> Option<&'a Built> + 'a {
    let next = std::cell::Cell::new(0usize);
    move |f: ObjectId| {
        let k = next.get();
        if let Some((id, b)) = results.get(k)
            && *id == f
        {
            next.set(k + 1);
            return Some(*b);
        }
        results.iter().find(|(id, _)| *id == f).map(|(_, b)| *b)
    }
}

/// What a join at `at` (a position in `order`) builds on: the last join
/// before it and every solid feature after that one, in order (folded,
/// they are the whole part there). A plane, an axis or a point makes no
/// body, so it is none of them: one put in among a part's first features, as
/// a copy of another part's is, builds nothing after it again.
pub fn join_bases(doc: &Document<Feature>, order: &[ObjectId], at: usize) -> Vec<ObjectId> {
    let mut out: Vec<ObjectId> = vec![];
    for &id in &order[..at.min(order.len())] {
        let Some(o) = doc.get(id) else {
            continue;
        };
        if o.data.is_sketch() || o.data.is_datum() {
            continue;
        }
        if o.data.is_join() {
            out.clear();
        }
        out.push(id);
    }
    out
}

/// What an object built into.
#[derive(Clone, Debug)]
pub enum Built {
    /// A sketch's wires (none for a sketch with no curves), and, for one
    /// that reads the model (on a face, or linked to it), what it found
    /// there ([`Placed`]).
    Sketch {
        wires: Option<NamedShape>,
        placed: Option<std::sync::Arc<Placed>>,
    },
    /// A solid feature: the part's bodies after it, what it added or cut
    /// of its own (an extrude's prism), what each of its references found,
    /// and each reference as it found it (as the model keeps it, as found:
    /// what its next build reads it as).
    Solid {
        bodies: Bodies,
        tool: Option<NamedShape>,
        verdicts: crate::Resolved,
        refs: Vec<(Target, Target)>,
        /// Some of a sketch's regions as this build made them, for the
        /// next build of the feature while the sketch is as it was (a
        /// cache: FreeCAD's sketch keeps its regions, `InternalShape`,
        /// made when the sketch is).
        regions: Option<Arc<Regions>>,
        /// A Velar's guides: how near its fill came to each, in its call's
        /// order (mm; none where a guide lies out of its reach), what the
        /// app says of each. Empty for any other.
        gaps: Vec<Option<f64>>,
        /// A Cut's pieces, kept and deleted.
        pieces: Option<Arc<Pieces>>,
        /// What each curve it was given came to, in its call's order, for
        /// its row in the panel: a Loft's one a profile, a
        /// Velar's one an edge, then each guide row's, which guide it is part
        /// of. Empty for anything else, and for one opened from
        /// a file until it builds again.
        met: Vec<skinned::Met>,
    },
    /// A reference plane, axis or point: where it is, and its references
    /// as it found them.
    Datum(Arc<datum::Placed>),
}

/// A profile's regions as a build made them: the sketch's wires they were
/// made from, the points that picked them, and their faces.
#[derive(Clone, Debug)]
pub struct Regions {
    pub wires: NamedShape,
    pub points: Vec<[f64; 2]>,
    pub faces: NamedShape,
}

impl Built {
    pub fn bodies(&self) -> Option<&Bodies> {
        match self {
            Built::Solid { bodies, .. } => Some(bodies),
            Built::Sketch { .. } | Built::Datum(_) => None,
        }
    }

    /// A sketch's wires.
    pub fn wires(&self) -> Option<&NamedShape> {
        match self {
            Built::Sketch { wires, .. } => wires.as_ref(),
            Built::Solid { .. } | Built::Datum(_) => None,
        }
    }

    /// What a sketch that reads the model found there.
    pub fn placed(&self) -> Option<&Placed> {
        match self {
            Built::Sketch { placed, .. } => placed.as_deref(),
            Built::Solid { .. } | Built::Datum(_) => None,
        }
    }

    /// Where a reference plane, axis or point is.
    pub fn datum(&self) -> Option<&datum::Placed> {
        match self {
            Built::Datum(p) => Some(p),
            _ => None,
        }
    }

    /// Its references as it found them (none for a sketch).
    pub fn refs(&self) -> &[(Target, Target)] {
        match self {
            Built::Solid { refs, .. } => refs,
            Built::Datum(p) => &p.refs,
            Built::Sketch { .. } => &[],
        }
    }

    /// The references this build found changed, as the model keeps them:
    /// their id there, but another kind of thing now (a plane become a
    /// cylinder, `Verdict::Changed`), the build going on with it.
    pub fn changed(&self) -> Vec<&Target> {
        match self {
            Built::Solid { verdicts, .. } => verdicts
                .iter()
                .filter(|(_, v)| matches!(v, cad_topo::Verdict::Changed(_)))
                .map(|(t, _)| t)
                .collect(),
            Built::Datum(_) | Built::Sketch { .. } => vec![],
        }
    }

    /// A Cut's pieces as its build made them.
    pub fn pieces(&self) -> Option<&Arc<Pieces>> {
        match self {
            Built::Solid { pieces, .. } => pieces.as_ref(),
            Built::Sketch { .. } | Built::Datum(_) => None,
        }
    }

    /// The regions its profile was made of, when they were some of a
    /// sketch's.
    pub fn regions(&self) -> Option<&Arc<Regions>> {
        match self {
            Built::Solid { regions, .. } => regions.as_ref(),
            Built::Sketch { .. } | Built::Datum(_) => None,
        }
    }

    /// `target` (as the model keeps it) as this build found it: where it
    /// is now; itself when the build did not read it.
    pub fn found<'t>(&'t self, target: &'t Target) -> &'t Target {
        self.refs()
            .iter()
            .find(|(made, _)| made == target)
            .map_or(target, |(_, found)| found)
    }
}

/// Builds a part's objects: what [`cad_model::rebuild`] calls. Its
/// cancel token stops the build in flight (`kernel.stop`).
#[derive(Clone, Default)]
pub struct Library {
    pub cancel: Cancel,
    /// What each sketch that reads the model found at its build before
    /// this rebuild: its last good, where it now loses its face or a link
    /// (`placed::build`).
    pub last: std::sync::Arc<std::collections::HashMap<ObjectId, std::sync::Arc<Placed>>>,
    /// The document's copies of its Imports' files and their last
    /// reads.
    pub imports: Imports,
    /// The slices of Cuts to come, made while features before them build.
    ahead: std::sync::Arc<ahead::Ahead>,
    /// Set while a file from an older geometry engine is built again whole.
    pub upgrade: Option<std::sync::Arc<saved_ids::Upgrade>>,
    /// What solids are checked by, kept from feature to feature.
    _checks: std::sync::Arc<cad_occt::surfaces::KeptChecks>,
}

impl Library {
    /// A library whose sketches keep what `results` found last.
    pub fn after(cancel: Cancel, results: &cad_model::Results<Built>) -> Library {
        let last = results
            .built
            .iter()
            .filter_map(|(id, b)| match b.result.as_ref().ok().map(|r| &**r) {
                Some(Built::Sketch {
                    placed: Some(p), ..
                }) => Some((*id, p.clone())),
                _ => None,
            })
            .collect();
        Library {
            cancel,
            last: std::sync::Arc::new(last),
            imports: Imports::default(),
            ahead: std::sync::Arc::new(ahead::Ahead::after(results)),
            upgrade: None,
            _checks: Default::default(),
        }
    }
}

/// The bodies as feature `base` left them (none before the first).
fn base_bodies(base: Option<ObjectId>, inputs: &Inputs<'_, Built>) -> Result<Bodies, BuildError> {
    let Some(base) = base else {
        return Ok(Bodies::default());
    };
    match inputs.of(base).map(|b| &**b) {
        Some(Built::Solid { bodies, .. }) => Ok(bodies.clone()),
        _ => Err(BuildError::new(
            words::SOMETHING_IT_USES_FAILED,
            words::WHAT_IT_BUILDS_ON_DID_NOT,
        )),
    }
}

/// The whole part a join builds on: its bases folded in order.
fn joined_bodies(
    doc: &Document<Feature>,
    bases: &[ObjectId],
    inputs: &Inputs<'_, Built>,
) -> Result<Bodies, BuildError> {
    let Some(results) = base_results(bases, inputs) else {
        return Err(BuildError::new(
            words::SOMETHING_IT_USES_FAILED,
            words::WHAT_IT_BUILDS_ON_DID_NOT,
        ));
    };
    let got = reader(&results);
    Ok(Bodies(
        fold(doc, bases, &got).into_iter().cloned().collect(),
    ))
}

impl Builder<Feature> for Library {
    type Output = Built;

    fn kept(
        &self,
        doc: &Document<Feature>,
        object: &Object<Feature>,
        inputs: &Inputs<'_, Built>,
        was: &cad_model::Was<'_, Feature, Built>,
    ) -> Option<Arc<Built>> {
        match kept::kept(doc, object, inputs, was) {
            kept::Kept::Whole(kept) => {
                if let Some(bodies) = kept.bodies() {
                    self.ahead.look(doc, object.id, bodies);
                }
                Some(kept)
            }
            kept::Kept::Parts(again) => {
                self.ahead.keep(object.id, again);
                None
            }
            kept::Kept::None => None,
        }
    }

    fn settled(
        &self,
        doc: &Document<Feature>,
        object: &Object<Feature>,
        inputs: &Inputs<'_, Built>,
        was: &cad_model::Was<'_, Feature, Built>,
        new: Built,
    ) -> Arc<Built> {
        kept::settled(doc, object, inputs, was, new)
    }

    fn planned(&self, ids: Vec<ObjectId>) {
        self.ahead.planned(ids);
    }

    fn earlier<'w>(
        &self,
        ids: &[ObjectId],
        was: &dyn Fn(ObjectId) -> Option<cad_model::Was<'w, Feature, Built>>,
    ) where
        Built: 'w,
    {
        for id in ids {
            if let Some(was) = was(*id) {
                kept::slices(*id, &was, &self.ahead);
            }
        }
    }

    fn took(&self, id: ObjectId, own: std::time::Duration) -> std::time::Duration {
        self.ahead.took(id, own)
    }

    fn worth_trying(
        &self,
        doc: &Document<Feature>,
        _id: ObjectId,
        ready: &dyn Fn(ObjectId) -> bool,
    ) -> Vec<ObjectId> {
        self.ahead.worth_trying(doc, ready)
    }

    /// Builds a Velar, a Loft or a Boundary on the bodies it takes edges of
    /// as they will be at its turn, for the surface Velarium solves for it,
    /// which is kept for the feature itself (`solved.rs`); the rest of what
    /// it makes is let go.
    fn try_ahead<'r>(
        &self,
        doc: &Document<Feature>,
        object: &Object<Feature>,
        got: &dyn Fn(ObjectId) -> Option<&'r cad_model::Built<Built>>,
        last: Option<&'r Arc<Built>>,
    ) {
        let started = std::time::Instant::now();
        let Some(bodies) = self.ahead.bodies_for(object.id, &|id| {
            got(id).and_then(|b| b.result.as_ref().ok()).map(|b| &**b)
        }) else {
            return;
        };
        // it stands on itself: what it builds on is these bodies, given as
        // its own result, as a join's whole part is (`fold`)
        let mut alone = object.clone();
        match &mut alone.data {
            Feature::Fill(f) => f.bases = vec![object.id],
            Feature::Boundary(b) => b.bases = vec![object.id],
            Feature::Loft(l) => l.bases = vec![object.id],
            _ => return,
        }
        let part = cad_model::Built {
            fingerprint: 0,
            result: Ok(Arc::new(Built::Solid {
                bodies,
                tool: None,
                verdicts: vec![],
                refs: vec![],
                regions: None,
                gaps: vec![],
                met: vec![],
                pieces: None,
            })),
            passed: None,
        };
        let links = alone.data.links().into_iter().map(|l| {
            let of = if l == object.id { Some(&part) } else { got(l) };
            (l, of)
        });
        let inputs = Inputs {
            links: links.collect(),
            others: vec![],
            last,
        };
        let library = Library {
            cancel: self.ahead.stop(),
            last: self.last.clone(),
            imports: self.imports.clone(),
            ahead: Default::default(),
            upgrade: None,
            _checks: self._checks.clone(),
        };
        if library.build_feature(doc, &alone, &inputs).is_ok() {
            self.ahead.tried(object.id, started.elapsed());
        }
    }

    fn decided(&self) {
        self.ahead.decided();
    }

    /// A join failed or suppressed leaves the whole part before it, its
    /// bases folded (a suppressed one that left nothing left out), not its
    /// last base's bodies alone, which lost every other body for the joins
    /// after it; anything else what its `passes` link
    /// gives: a dress-up its body as it was before it, a body's first
    /// feature nothing.
    fn without(
        &self,
        doc: &Document<Feature>,
        object: &Object<Feature>,
        inputs: &Inputs<'_, Built>,
    ) -> Option<Arc<Built>> {
        if !object.data.is_join() {
            return cad_model::passed_on(object, inputs);
        }
        let bodies = joined_bodies(doc, &object.data.bases(), inputs).ok()?;
        Some(Arc::new(Built::Solid {
            bodies,
            tool: None,
            verdicts: vec![],
            refs: vec![],
            regions: None,
            gaps: vec![],
            met: vec![],
            pieces: None,
        }))
    }

    /// Every feature's build, then each body of several solids it left
    /// taken apart, a body a solid (`bodies::each_solid_a_body`): a
    /// cut that splits a body, regions extruded or revolved apart, a
    /// pattern's copies that touch nothing are each a body,
    /// never one body of loose solids that Shell, Delete Body
    /// and every tool taking a body read as one.
    fn build(
        &self,
        doc: &Document<Feature>,
        object: &Object<Feature>,
        inputs: &Inputs<'_, Built>,
    ) -> Result<Built, BuildError> {
        let mut built = self.build_feature(doc, object, inputs)?;
        // an Import's bodies are the file's, each as the file has it; the
        // Base's each as its row keeps it
        if matches!(object.data, Feature::Import(_) | Feature::Base(_)) {
            return Ok(built);
        }
        // what each body was made from, kept through whatever changes it
        // later: a feature sets it on what it makes and
        // never minds it on what it changes
        if let Built::Solid { bodies, .. } = &mut built {
            carry_from(&object.data.bases(), inputs, bodies);
        }
        // the bodies it left alone, back where they were
        let apart = object.data.apart();
        if !apart.is_empty()
            && let Built::Solid { bodies, .. } = &mut built
        {
            let all = joined_bodies(doc, &object.data.bases(), inputs)?;
            *bodies = std::mem::take(bodies).with_apart(&all, apart);
        }
        match built {
            Built::Solid {
                bodies,
                tool,
                verdicts,
                refs,
                regions,
                gaps,
                mut pieces,
                met,
            } => {
                let sources = PieceSources::new(drawn(doc, &object.data), &refs, tool.as_ref());
                let mut bodies = bodies::each_solid_a_body(object.id.0, bodies, &sources)?;
                let last = inputs.last.map(|l| &**l);
                let upgrade = self.upgrade.as_deref();
                saved_ids::as_saved(object, &mut bodies, &mut pieces, last, upgrade);
                self.ahead.look(doc, object.id, &bodies);
                Ok(Built::Solid {
                    bodies,
                    tool,
                    verdicts,
                    refs,
                    regions,
                    gaps,
                    pieces,
                    met,
                })
            }
            other => Ok(other),
        }
    }
}

/// The curves of the sketches `feature` reads, each sketch's as they were
/// drawn: what its regions are told apart by (`pieces.rs`).
fn drawn<'a>(
    doc: &'a Document<Feature>,
    feature: &Feature,
) -> impl Iterator<Item = cad_topo::ElementId> + 'a {
    feature.links().into_iter().flat_map(|id| {
        let tags: &[u64] = match doc.get(id).map(|o| &o.data) {
            Some(Feature::Sketch(s)) => &s.tags,
            _ => &[],
        };
        tags.iter()
            .map(move |tag| sketch::curve_edge_id(id.0, *tag))
    })
}

impl Library {
    fn build_feature(
        &self,
        doc: &Document<Feature>,
        object: &Object<Feature>,
        inputs: &Inputs<'_, Built>,
    ) -> Result<Built, BuildError> {
        if self.cancel.is_cancelled() {
            return Err(BuildError::cancelled());
        }
        let id = object.id.0;
        let cancel = &self.cancel;
        // what its last build made of each of its bodies (`Kept::Parts`)
        let again = self.ahead.kept(object.id);
        let again = again.as_deref();
        // a merge of it keeps each body it takes in, where it is newly made
        let keeps = keeps_bodies(object);
        // its references as its last build found them
        let last: &[(Target, Target)] = inputs.last.map_or(&[], |b| b.refs());
        // the regions it was made of last, while its sketch is as it was
        let cached = inputs.last.and_then(|b| b.regions()).cloned();
        let solid = |bodies: Bodies,
                     tool: Option<NamedShape>,
                     verdicts: crate::Resolved,
                     refs: Vec<(Target, Target)>,
                     regions: Option<Arc<Regions>>| Built::Solid {
            bodies,
            tool,
            verdicts,
            refs,
            regions,
            gaps: vec![],
            pieces: None,
            met: vec![],
        };
        // what a pick of a sketch reads: the sketch as built (on its face
        // and with the model's geometry where they are now), its wires as
        // built (only those the feature is built from)
        let sketch_of = |s: ObjectId| match doc.get(s).map(|o| &o.data) {
            Some(Feature::Sketch(sk)) => Some(placed::as_built(sk, inputs.of(s).map(|b| &**b))),
            _ => None,
        };
        let wires_of = |s: ObjectId| inputs.of(s).and_then(|b| b.wires().cloned());
        // a reference plane, axis or point a pick names, where it is now
        let datum_of = |d: ObjectId| inputs.of(d).and_then(|b| b.datum().cloned());
        // a Projected Curve a pick names, its own shape as built
        let curve_of = |c: ObjectId| match doc.get(c).map(|o| &o.data) {
            Some(Feature::ProjectedCurve(_) | Feature::Bridge(_)) => {
                inputs.of(c).and_then(|b| match &**b {
                    Built::Solid { tool, .. } => tool.clone(),
                    _ => None,
                })
            }
            _ => None,
        };
        match &object.data {
            Feature::Sketch(s) if s.reads_model() => {
                let read = |o: ObjectId| inputs.of(o).cloned();
                let last = self.last.get(&object.id).map(|p| &**p);
                let built = placed::build(id, s, &read, &sketch_of, last)?;
                // a sketch keeps where it was when it loses its plane, face
                // or a link; lost because what it reads is suppressed, it
                // does not build, and so is suppressed with it, as
                // a sketch on a suppressed feature's face is
                let lost = built
                    .placed()
                    .is_some_and(|p| p.face_lost || p.missing.iter().any(|m| *m));
                if lost
                    && s.model_links()
                        .into_iter()
                        .any(|l| inputs.suppressed(l).is_some())
                {
                    return Err(BuildError::new(
                        words::SUPPRESSED_WITH_WHAT_IT_READS,
                        words::WHAT_IT_IS_ON_OR_TAKES,
                    ));
                }
                Ok(built)
            }
            Feature::Sketch(s) => Ok(Built::Sketch {
                wires: sketch_wires(id, s)?,
                placed: None,
            }),
            Feature::Extrude(x) => {
                sketch_failed(inputs, &x.profile)?;
                let before = joined_bodies(doc, &x.bases, inputs)?.without(&x.apart);
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .keeping(keeps)
                    .with_again(again)
                    .with_datums(&datum_of)
                    .with_curves(&curve_of);
                // curves picked, read as chains
                if let Profile::Curves { rows, along } = &x.profile {
                    let (x, plane, shape) =
                        curves_profile::for_extrude(id, x, rows, along.as_ref(), &cx, cancel)?;
                    let (bodies, tool, verdicts) = extrude(id, &x, &plane, &shape, &cx, cancel)?;
                    return Ok(solid(bodies, Some(tool), verdicts, cx.take_found(), None));
                }
                let (plane, wires, regions) = if x.surface {
                    let (plane, shape) = resolve::one(
                        "profile",
                        resolve::surface_profile_shape(
                            &cx,
                            &x.profile,
                            id,
                            words::A_SURFACE_EXTRUDE_TAKES_THE_WHOLE,
                        ),
                    )?;
                    (plane, shape, None)
                } else {
                    profile(&cx, &x.profile, id, cached, cancel)?
                };
                let (bodies, tool, verdicts) = extrude(id, x, &plane, &wires, &cx, cancel)?;
                Ok(solid(
                    bodies,
                    Some(tool),
                    verdicts,
                    cx.take_found(),
                    regions,
                ))
            }
            Feature::Revolve(r) => {
                sketch_failed(inputs, &r.profile)?;
                let before = joined_bodies(doc, &r.bases, inputs)?.without(&r.apart);
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .keeping(keeps)
                    .with_again(again)
                    .with_datums(&datum_of)
                    .with_curves(&curve_of);
                if let Profile::Curves { rows, .. } = &r.profile {
                    let (r, plane, shape) = curves_profile::for_revolve(id, r, rows, &cx)?;
                    let (bodies, tool, verdicts) = revolve(id, &r, &plane, &shape, &cx, cancel)?;
                    return Ok(solid(bodies, Some(tool), verdicts, cx.take_found(), None));
                }
                let (plane, wires, regions) = if r.surface {
                    let (plane, shape) = resolve::one(
                        "profile",
                        resolve::surface_profile_shape(
                            &cx,
                            &r.profile,
                            id,
                            words::A_SURFACE_REVOLVE_TAKES_THE_WHOLE,
                        ),
                    )?;
                    (plane, shape, None)
                } else {
                    profile(&cx, &r.profile, id, cached, cancel)?
                };
                let (bodies, tool, verdicts) = revolve(id, r, &plane, &wires, &cx, cancel)?;
                Ok(solid(
                    bodies,
                    Some(tool),
                    verdicts,
                    cx.take_found(),
                    regions,
                ))
            }
            Feature::Loft(l) => {
                for p in &l.profiles {
                    sketch_failed(inputs, p)?;
                }
                uses_failed(inputs, &l.sketches())?;
                let before = joined_bodies(doc, &l.bases, inputs)?.without(&l.apart);
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .keeping(keeps)
                    .with_again(again)
                    .with_datums(&datum_of)
                    .with_curves(&curve_of);
                let mut sections = Vec::with_capacity(l.profiles.len());
                for (k, p) in l.profiles.iter().enumerate() {
                    // a curve's row is read with its chain, by the tool
                    if matches!(p, Profile::Curve(_)) {
                        continue;
                    }
                    let (plane, shape, _) = resolve::profile_shape(&cx, p, id, None, cancel)
                        .map_err(|r| {
                            resolve::refusals(&[("profiles", Profile::place(&l.profiles, k), r)])
                        })?;
                    sections.push((plane, shape));
                }
                let (bodies, tool, verdicts, met) = loft(id, l, &sections, &cx, cancel)?;
                Ok(Built::Solid {
                    bodies,
                    tool: Some(tool),
                    verdicts,
                    refs: cx.take_found(),
                    regions: None,
                    gaps: vec![],
                    pieces: None,
                    met,
                })
            }
            Feature::Sweep(x) => {
                sketch_failed(inputs, &x.profile)?;
                uses_failed(inputs, &x.sketches())?;
                let before = joined_bodies(doc, &x.bases, inputs)?.without(&x.apart);
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .keeping(keeps)
                    .with_again(again)
                    .with_datums(&datum_of)
                    .with_curves(&curve_of);
                if let Profile::Curves { rows, .. } = &x.profile {
                    let (x, plane, shape) = curves_profile::for_sweep(id, x, rows, &cx)?;
                    let (bodies, tool, verdicts) = sweep(id, &x, &plane, &shape, &cx, cancel)?;
                    return Ok(solid(bodies, Some(tool), verdicts, cx.take_found(), None));
                }
                let (plane, profile, regions) = if x.surface {
                    let (plane, shape) = resolve::one(
                        "profile",
                        resolve::surface_profile_shape(
                            &cx,
                            &x.profile,
                            id,
                            words::A_SURFACE_SWEEP_TAKES_THE_WHOLE,
                        ),
                    )?;
                    (plane, shape, None)
                } else {
                    profile(&cx, &x.profile, id, cached, cancel)?
                };
                let (bodies, tool, verdicts) = sweep(id, x, &plane, &profile, &cx, cancel)?;
                Ok(solid(
                    bodies,
                    Some(tool),
                    verdicts,
                    cx.take_found(),
                    regions,
                ))
            }
            Feature::Fillet(f) => {
                let before = match f.bases.is_empty() {
                    true => base_bodies(Some(f.base), inputs)?,
                    false => joined_bodies(doc, &f.bases, inputs)?,
                };
                let cx = Cx::of(&before).with_last(last);
                let (bodies, verdicts) = fillet(id, f, &cx, cancel)?;
                Ok(solid(bodies, None, verdicts, cx.take_found(), None))
            }
            Feature::Chamfer(c) => {
                let before = match c.bases.is_empty() {
                    true => base_bodies(Some(c.base), inputs)?,
                    false => joined_bodies(doc, &c.bases, inputs)?,
                };
                let cx = Cx::of(&before).with_last(last);
                let (bodies, verdicts) = chamfer(id, c, &cx, cancel)?;
                Ok(solid(bodies, None, verdicts, cx.take_found(), None))
            }
            Feature::Shell(x) => {
                let before = base_bodies(Some(x.base), inputs)?;
                let cx = Cx::of(&before).with_last(last);
                let (bodies, verdicts) = shell(id, x, &cx, cancel)?;
                Ok(solid(bodies, None, verdicts, cx.take_found(), None))
            }
            Feature::Draft(x) => {
                let before = base_bodies(Some(x.base), inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .with_datums(&datum_of);
                // a neutral face of another body, read as that body is at
                // the draft's place
                let other = match x.neutral_base {
                    Some(b) if b != x.base => Some(base_bodies(Some(b), inputs)?),
                    _ => None,
                };
                let ncx = other.as_ref().map(|o| {
                    Cx::new(o, &sketch_of, &wires_of)
                        .with_last(last)
                        .with_datums(&datum_of)
                });
                let (bodies, verdicts) = draft(id, x, &cx, ncx.as_ref(), cancel)?;
                let mut found = cx.take_found();
                if let Some(n) = &ncx {
                    found.extend(n.take_found());
                }
                Ok(solid(bodies, None, verdicts, found, None))
            }
            Feature::Hole(h) => {
                if let Some(sketch) = h.at.sketch()
                    && let Some(e) = inputs.failure(sketch)
                {
                    return Err(BuildError::new(
                        words::SOMETHING_IT_USES_FAILED,
                        words::its_sketch_did_not_build_message(e.message.clone()),
                    )
                    .detail(e.detail.clone()));
                }
                let before = joined_bodies(doc, &h.bases, inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .with_datums(&datum_of);
                let (bodies, tool, verdicts) = hole(id, h, &cx, cancel)?;
                Ok(solid(bodies, Some(tool), verdicts, cx.take_found(), None))
            }
            Feature::Combine(c) => {
                let before = joined_bodies(doc, &c.bases, inputs)?;
                let cx = Cx::of(&before).with_last(last);
                let is_pattern = |f: ObjectId| {
                    matches!(
                        doc.get(f).map(|o| &o.data),
                        Some(Feature::LinearPattern(_) | Feature::CircularPattern(_))
                    )
                };
                let (bodies, copied) = combine(id, c, &cx, &is_pattern, cancel)?;
                Ok(solid(
                    bodies,
                    copied,
                    cx.take_verdicts(),
                    cx.take_found(),
                    None,
                ))
            }
            Feature::Mirror(m) => {
                copies_gone(doc, &m.of)?;
                let before = joined_bodies(doc, &m.bases, inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .keeping(keeps)
                    .with_again(again)
                    .with_datums(&datum_of);
                let sources = |f: ObjectId| source_of(doc, inputs, f, "mirror");
                let (bodies, tool, verdicts) = mirror(id, m, &cx, &sources, cancel)?;
                Ok(solid(bodies, Some(tool), verdicts, cx.take_found(), None))
            }
            Feature::LinearPattern(p) => {
                copies_gone(doc, &p.of)?;
                let before = joined_bodies(doc, &p.bases, inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .keeping(keeps)
                    .with_again(again)
                    .with_datums(&datum_of);
                let places = linear_places(&cx, p)?;
                let sources = |f: ObjectId| source_of(doc, inputs, f, "pattern");
                let (bodies, tool, verdicts) =
                    pattern(id, &p.of, &p.only, &places, &cx, &sources, cancel)?;
                Ok(solid(bodies, tool, verdicts, cx.take_found(), None))
            }
            Feature::DeleteBody(x) => {
                // the part before it borrowed, not copied: only what it
                // keeps is
                let Some(results) = base_results(&x.bases, inputs) else {
                    return Err(BuildError::new(
                        words::SOMETHING_IT_USES_FAILED,
                        words::WHAT_IT_BUILDS_ON_DID_NOT,
                    ));
                };
                let got = reader(&results);
                let before = fold(doc, &x.bases, &got);
                let bodies = delete_body(x, &before)?;
                Ok(solid(bodies, None, vec![], vec![], None))
            }
            Feature::MoveBodies(x) => {
                let before = joined_bodies(doc, &x.bases, inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .with_datums(&datum_of);
                let (bodies, verdicts) = move_bodies(id, x, &cx, cancel)?;
                Ok(solid(bodies, None, verdicts, cx.take_found(), None))
            }
            Feature::Scale(x) => {
                let before = joined_bodies(doc, &x.bases, inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .with_datums(&datum_of);
                let (bodies, verdicts) = scale_bodies(id, x, &cx, cancel)?;
                Ok(solid(bodies, None, verdicts, cx.take_found(), None))
            }
            Feature::CircularPattern(p) => {
                copies_gone(doc, &p.of)?;
                let before = joined_bodies(doc, &p.bases, inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .keeping(keeps)
                    .with_again(again)
                    .with_datums(&datum_of);
                let places = circular_places(&cx, p)?;
                let sources = |f: ObjectId| source_of(doc, inputs, f, "pattern");
                let (bodies, tool, verdicts) =
                    pattern(id, &p.of, &p.only, &places, &cx, &sources, cancel)?;
                Ok(solid(bodies, tool, verdicts, cx.take_found(), None))
            }
            Feature::Datum(d) => {
                let read = |o: ObjectId| inputs.of(o).cloned();
                let failed = |o: ObjectId| inputs.failure(o).map(|e| e.message.clone());
                datum::build(
                    d,
                    &datum::Reads {
                        read: &read,
                        failed: &failed,
                        sketch: &sketch_of,
                        last,
                    },
                )
            }
            Feature::Import(x) => import::build(id, x, &self.imports, cancel),
            Feature::Base(x) => base::build(id, x, &self.imports, cancel),
            Feature::Boundary(b) => {
                curves_gone(doc, b.curves().map(|c| &c.curve), false)?;
                uses_failed(inputs, &b.sketches())?;
                let before = joined_bodies(doc, &b.bases, inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .with_datums(&datum_of)
                    .with_curves(&curve_of);
                let (bodies, tool, verdicts, met) = boundary(id, b, &cx, cancel)?;
                Ok(Built::Solid {
                    bodies,
                    tool: Some(tool),
                    verdicts,
                    refs: cx.take_found(),
                    regions: None,
                    gaps: vec![],
                    pieces: None,
                    met,
                })
            }
            Feature::Fill(f) => {
                curves_gone(
                    doc,
                    f.edges.iter().map(|e| &e.curve).chain(&f.guides),
                    !f.guides.is_empty(),
                )?;
                uses_failed(inputs, &f.sketches())?;
                let before = joined_bodies(doc, &f.bases, inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .with_datums(&datum_of)
                    .with_curves(&curve_of);
                if f.velar {
                    let (bodies, tool, verdicts, gaps, met) = velar::velar(id, f, &cx, cancel)?;
                    return Ok(Built::Solid {
                        bodies,
                        tool: Some(tool),
                        verdicts,
                        refs: cx.take_found(),
                        regions: None,
                        gaps,
                        pieces: None,
                        met,
                    });
                }
                let (bodies, tool, verdicts) = fill(id, f, &cx, cancel)?;
                Ok(solid(bodies, Some(tool), verdicts, cx.take_found(), None))
            }
            Feature::Knit(k) => {
                let before = joined_bodies(doc, &k.bases, inputs)?;
                let sets = saved_ids::sewn_apart(object).filter(|_| !k.solid);
                let mut bodies = knit(id, k, &before, sets.as_deref(), cancel)?;
                // an older file that has more bodies of it than that: each sewn
                // alone, as the file has them
                if let Some(upgrade) = self.upgrade.as_deref()
                    && sets.is_none()
                    && !k.solid
                {
                    let left = |b: &Bodies| match b.get(object.id) {
                        Some(b) => bodies::surfaces_in(&b.shape),
                        None => Ok(0),
                    };
                    let of: Vec<_> = (k.bodies.iter())
                        .filter_map(|b| Some(&before.get(*b)?.shape))
                        .collect();
                    let last = inputs.last.map(|l| &**l);
                    let saved = saved_ids::sets_saved(object.id, &of, last, left(&bodies)?);
                    if let Some(sets) = saved {
                        let apart = knit(id, k, &before, Some(&sets), cancel)?;
                        if left(&apart)? == sets.len() {
                            upgrade.keep_apart(object.id, &sets);
                            bodies = apart;
                        }
                    }
                }
                let tool = bodies.get(object.id).map(|b| b.shape.clone());
                Ok(solid(bodies, tool, vec![], vec![], None))
            }
            Feature::ProjectedCurve(p) => {
                // a sketch deleted from under it: what it was given is gone
                // (`curves.sketch_went`, health.GONE)
                if p.sketches.iter().any(|s| doc.get(*s).is_none()) {
                    return Err(BuildError::new(
                        words::MISSING_GEOMETRY,
                        words::SOMETHING_IT_WAS_GIVEN_IS_GONE,
                    ));
                }
                uses_failed(inputs, &p.sketches)?;
                let sketches: Vec<(Plane, Option<NamedShape>)> = p
                    .sketches
                    .iter()
                    .map(|s| {
                        let plane = sketch_of(*s).map_or(
                            Plane {
                                origin: [0.0; 3],
                                x_axis: [1.0, 0.0, 0.0],
                                y_axis: [0.0, 1.0, 0.0],
                                normal: [0.0, 0.0, 1.0],
                            },
                            |k| k.plane,
                        );
                        (plane, wires_of(*s))
                    })
                    .collect();
                let curve = projected(id, p, &sketches, cancel)?;
                Ok(solid(Bodies::default(), Some(curve), vec![], vec![], None))
            }
            Feature::Bridge(b) => {
                uses_failed(inputs, &b.sketches())?;
                let before = joined_bodies(doc, &b.bases, inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .with_datums(&datum_of)
                    .with_curves(&curve_of);
                let curve = bridge(id, b, &cx, cancel)?;
                let found = cx.take_found();
                Ok(solid(Bodies::default(), Some(curve), vec![], found, None))
            }
            Feature::BaseFlange(x) => {
                sketch_failed(inputs, &x.profile)?;
                let before = Bodies::default();
                let cx = Cx::new(&before, &sketch_of, &wires_of).with_datums(&datum_of);
                // an open chain has no regions: some of a sketch's are a plate
                let (plane, wires, regions) = if matches!(x.profile, Profile::Regions { .. }) {
                    profile(&cx, &x.profile, id, cached, cancel)?
                } else {
                    let (plane, shape) = resolve::one(
                        "profile",
                        resolve::surface_profile_shape(
                            &cx,
                            &x.profile,
                            id,
                            words::A_SURFACE_BASE_FLANGE_TAKES_THE,
                        ),
                    )?;
                    (plane, shape, None)
                };
                let bodies = base_flange(id, x, &plane, &wires, cancel)?;
                let tool = bodies.iter().next().map(|b| b.shape.clone());
                Ok(solid(bodies, tool, vec![], vec![], regions))
            }
            Feature::Cut(c) => {
                let before = joined_bodies(doc, &c.bases, inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .with_datums(&datum_of);
                let (bodies, pieces) = cut::cut_after(id, c, &cx, Some(&self.ahead), cancel)?;
                Ok(Built::Solid {
                    bodies,
                    tool: pieces.taken(id)?,
                    verdicts: cx.take_verdicts(),
                    refs: cx.take_found(),
                    regions: None,
                    gaps: vec![],
                    pieces: Some(pieces),
                    met: vec![],
                })
            }
            Feature::Thicken(t) => {
                let before = joined_bodies(doc, &t.bases, inputs)?;
                let cx = Cx::of(&before).with_last(last).keeping(keeps);
                let (bodies, own, _) = thicken(id, t, &cx, cancel)?;
                Ok(solid(
                    bodies,
                    Some(own),
                    cx.take_verdicts(),
                    cx.take_found(),
                    None,
                ))
            }
            Feature::OffsetSurface(o) => {
                let before = joined_bodies(doc, &o.bases, inputs)?;
                let cx = Cx::of(&before).with_last(last);
                let (bodies, own) = offset_surface(id, o, &cx, cancel)?;
                Ok(solid(
                    bodies,
                    Some(own),
                    cx.take_verdicts(),
                    cx.take_found(),
                    None,
                ))
            }
            Feature::DeleteFace(x) => {
                let before = base_bodies(Some(x.base), inputs)?;
                let cx = Cx::of(&before).with_last(last);
                let bodies = delete_face(id, x, &cx, cancel)?;
                Ok(solid(
                    bodies,
                    None,
                    cx.take_verdicts(),
                    cx.take_found(),
                    None,
                ))
            }
            Feature::ExtendSurface(x) => {
                let before = match x.bases.is_empty() {
                    true => base_bodies(Some(x.base), inputs)?,
                    false => joined_bodies(doc, &x.bases, inputs)?,
                };
                let cx = Cx::of(&before).with_last(last);
                let bodies = extend_surface(id, x, &cx, cancel)?;
                Ok(solid(
                    bodies,
                    None,
                    cx.take_verdicts(),
                    cx.take_found(),
                    None,
                ))
            }
            Feature::RepairSurface(x) => {
                let before = match x.bases.is_empty() {
                    true => base_bodies(Some(x.base), inputs)?,
                    false => joined_bodies(doc, &x.bases, inputs)?,
                };
                let cx = Cx::of(&before).with_last(last);
                let bodies = repair_surface(id, x, &cx)?;
                Ok(solid(
                    bodies,
                    None,
                    cx.take_verdicts(),
                    cx.take_found(),
                    None,
                ))
            }
            Feature::SplitSurface(x) => {
                sketch_failed(inputs, &Profile::Sketch(x.sketch))?;
                let before = base_bodies(Some(x.base), inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of).with_last(last);
                let bodies = split_surface(id, x, &cx, cancel)?;
                Ok(solid(
                    bodies,
                    None,
                    cx.take_verdicts(),
                    cx.take_found(),
                    None,
                ))
            }
            Feature::BreakCorner(x) => {
                let before = base_bodies(Some(x.base), inputs)?;
                let cx = Cx::of(&before).with_last(last);
                let bodies = break_corner(id, x, &cx, cancel)?;
                Ok(solid(
                    bodies,
                    None,
                    cx.take_verdicts(),
                    cx.take_found(),
                    None,
                ))
            }
            Feature::CornerRelief(x) => {
                let before = base_bodies(Some(x.base), inputs)?;
                let cx = Cx::of(&before).with_last(last);
                let bodies = corner_relief(id, x, &cx, cancel)?;
                Ok(solid(
                    bodies,
                    None,
                    cx.take_verdicts(),
                    cx.take_found(),
                    None,
                ))
            }
            Feature::BendNotch(x) => {
                let before = base_bodies(Some(x.base), inputs)?;
                let cx = Cx::of(&before).with_last(last);
                let bodies = bend_notch(id, x, &cx, cancel)?;
                Ok(solid(
                    bodies,
                    None,
                    cx.take_verdicts(),
                    cx.take_found(),
                    None,
                ))
            }
            Feature::NormalCut(x) => {
                sketch_failed(inputs, &x.profile)?;
                let before = joined_bodies(doc, &x.bases, inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .with_datums(&datum_of);
                let (plane, wires, regions) = profile(&cx, &x.profile, id, cached, cancel)?;
                let (bodies, tool) = normal_cut(id, &plane, &wires, &before, &x.own, cancel)?;
                Ok(solid(bodies, tool, vec![], cx.take_found(), regions))
            }
            Feature::SketchedBend(x) => {
                sketch_failed(inputs, &x.profile)?;
                let before = joined_bodies(doc, &x.bases, inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .with_datums(&datum_of);
                let (plane, wires, regions) = profile(&cx, &x.profile, id, cached, cancel)?;
                let bodies = sketched_bend(id, x, &plane, &wires, &before, cancel)?;
                Ok(solid(bodies, None, vec![], cx.take_found(), regions))
            }
            Feature::Jog(x) => {
                sketch_failed(inputs, &x.profile)?;
                let before = joined_bodies(doc, &x.bases, inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .with_datums(&datum_of);
                let (plane, wires, regions) = profile(&cx, &x.profile, id, cached, cancel)?;
                let bodies = jog(id, x, &plane, &wires, &before, cancel)?;
                Ok(solid(bodies, None, vec![], cx.take_found(), regions))
            }
            Feature::Tab(x) => {
                sketch_failed(inputs, &x.profile)?;
                let before = joined_bodies(doc, &x.bases, inputs)?;
                let cx = Cx::new(&before, &sketch_of, &wires_of)
                    .with_last(last)
                    .with_datums(&datum_of);
                let (plane, wires, regions) = profile(&cx, &x.profile, id, cached, cancel)?;
                let bodies = tab(id, &plane, &wires, &before, cancel)?;
                Ok(solid(bodies, None, vec![], cx.take_found(), regions))
            }
            Feature::ClosedCorner(x) => {
                let before = base_bodies(Some(x.base), inputs)?;
                let cx = Cx::of(&before).with_last(last);
                let bodies = closed_corner(id, x, &cx, cancel)?;
                Ok(solid(
                    bodies,
                    None,
                    cx.take_verdicts(),
                    cx.take_found(),
                    None,
                ))
            }
            Feature::EdgeFlange(x) => {
                let before = base_bodies(Some(x.base), inputs)?;
                let cx = Cx::of(&before).with_last(last);
                let bodies = edge_flange(id, x, &cx, cancel)?;
                Ok(solid(
                    bodies,
                    None,
                    cx.take_verdicts(),
                    cx.take_found(),
                    None,
                ))
            }
            Feature::Hem(x) => {
                let before = base_bodies(Some(x.base), inputs)?;
                let cx = Cx::of(&before).with_last(last);
                let bodies = hem(id, x, &cx, cancel)?;
                Ok(solid(
                    bodies,
                    None,
                    cx.take_verdicts(),
                    cx.take_found(),
                    None,
                ))
            }
            // an assembly's: nothing to build
            Feature::Component(_) | Feature::Mate(_) | Feature::ComponentPattern(_) => {
                Ok(solid(Bodies::default(), None, vec![], vec![], None))
            }
        }
    }
}

/// A mirror or a pattern of features one of which was deleted fails as what
/// was given it gone (`patterns.link_went`, `health.GONE`), never as a
/// feature that did not build: Delete Only This leaves it so.
fn copies_gone(doc: &Document<Feature>, of: &MirrorOf) -> Result<(), BuildError> {
    if let MirrorOf::Features { features } = of
        && features.iter().any(|f| doc.get(*f).is_none())
    {
        return Err(BuildError::new(
            words::MISSING_GEOMETRY,
            words::SOMETHING_IT_WAS_GIVEN_IS_GONE,
        ));
    }
    Ok(())
}

/// What a feature added or cut as it built, the solids a mirror or a pattern
/// of it copies: none where it has nothing to copy. The one answer to it, for
/// the build that copies them ([`source_of`]) and for what a copy's face opens
/// (`cad-engine`'s `opens`).
pub fn copied_of(built: &Built) -> Option<&NamedShape> {
    match built {
        Built::Solid { tool, .. } => tool.as_ref(),
        _ => None,
    }
}

/// A feature named in a build's message, as [`cut::body_mark`] names a body:
/// the engine says it by its label (`{feature:N}`).
pub fn feature_mark(id: ObjectId) -> String {
    format!("{{feature:{}}}", id.0)
}

impl Feature {
    /// The features it copies, where it is a mirror or a pattern of features.
    pub fn copies_features(&self) -> &[ObjectId] {
        match self {
            Feature::Mirror(Mirror { of, .. })
            | Feature::LinearPattern(LinearPattern { of, .. })
            | Feature::CircularPattern(CircularPattern { of, .. }) => match of {
                MirrorOf::Features { features } => features,
                MirrorOf::Bodies { .. } => &[],
            },
            _ => &[],
        }
    }
}

/// What feature `f` added or cut, for a mirror or a pattern of it (`to`, as a
/// sentence says it): its tool and the bodies after it, and whether it added
/// when its kind says. A pattern or a mirror of bodies adds and cuts nothing
/// (its copies are bodies of their own): none, as the kernel's `_what` refuses
/// it. A Cut or a Combine that took nothing away is refused, saying so.
fn source_of(
    doc: &Document<Feature>,
    inputs: &Inputs<'_, Built>,
    f: ObjectId,
    to: &str,
) -> Result<Option<Source>, BuildError> {
    if let Some(
        Feature::Mirror(Mirror {
            of: MirrorOf::Bodies { .. },
            ..
        })
        | Feature::LinearPattern(LinearPattern {
            of: MirrorOf::Bodies { .. },
            ..
        })
        | Feature::CircularPattern(CircularPattern {
            of: MirrorOf::Bodies { .. },
            ..
        }),
    ) = doc.get(f).map(|o| &o.data)
    {
        return Ok(None);
    }
    let Some(built) = inputs.of(f) else {
        return Ok(None);
    };
    let Built::Solid { bodies, pieces, .. } = &**built else {
        return Ok(None);
    };
    let data = doc.get(f).map(|o| &o.data);
    let Some(tool) = copied_of(built) else {
        let name = feature_mark(f);
        // a Cut takes away the pieces it deleted, a Common what was not in
        // common
        let message = match (data, pieces) {
            (Some(Feature::Cut(_)), Some(p)) if p.list.iter().any(|x| x.body.is_none()) => {
                words::name_only_deletes_surfaces_delete_a(&name, to)
            }
            (Some(Feature::Cut(_)), _) => words::name_only_splits_the_body_delete(&name, to),
            (Some(Feature::Combine(_)), _) => words::name_takes_nothing_off_the_main(&name, to),
            _ => return Ok(None),
        };
        return Err(BuildError::new(words::TAKES_NOTHING_AWAY, message));
    };
    Ok(Some(Source {
        tool: tool.clone(),
        after: bodies.clone(),
        adds: what_of(doc, f, 0),
        // what was limited to some bodies is copied onto those alone
        scoped: matches!(data, Some(Feature::Cut(_) | Feature::Combine(_)))
            || data.is_some_and(|f| !f.only().is_empty()),
        merges: match data {
            Some(Feature::Extrude(x)) => x.merge && !x.surface,
            Some(Feature::Revolve(r)) => r.merge && !r.surface,
            Some(Feature::Loft(l)) => l.merge && !l.surface,
            Some(Feature::Sweep(x)) => x.merge && !x.surface,
            Some(Feature::Mirror(m)) => m.merge,
            _ => true,
        },
    }))
}

/// Whether feature `f` adds what it makes (`Some(true)`) or cuts it, when
/// its kind says: a hole or a Cut cuts; a Combine adds, or takes off its main
/// body; an extrude or a revolve as it was told; a
/// pattern or a mirror of features as what it copies does. None where the
/// feature decided (an extrude's Auto) or copies bodies.
pub fn what_of(doc: &Document<Feature>, f: ObjectId, depth: u32) -> Option<bool> {
    if depth > 64 {
        return None;
    }
    match doc.get(f).map(|o| &o.data)? {
        Feature::Hole(_) | Feature::Cut(_) | Feature::NormalCut(_) => Some(false),
        Feature::Combine(c) => Some(c.operation == CombineOp::Add),
        Feature::Loft(Loft {
            operation,
            surface: false,
            ..
        })
        | Feature::Sweep(Sweep {
            operation,
            surface: false,
            ..
        }) => Some(*operation != Operation::Cut),
        Feature::Extrude(Extrude { operation, .. })
        | Feature::Revolve(Revolve { operation, .. }) => match operation {
            Operation::Add => Some(true),
            Operation::Cut => Some(false),
            Operation::Auto => None,
        },
        Feature::LinearPattern(LinearPattern { of, .. })
        | Feature::CircularPattern(CircularPattern { of, .. })
        | Feature::Mirror(Mirror { of, .. }) => match of {
            MirrorOf::Features { features } => what_of(doc, *features.first()?, depth + 1),
            MirrorOf::Bodies { .. } => None,
        },
        _ => None,
    }
}

/// A Boundary's or a Fill's curve whose object is gone (its sketch or
/// curve deleted, the feature that made its body's edge): the kernel's
/// `curves_gone`, in its words, the guides named where it has some.
fn curves_gone<'p>(
    doc: &Document<Feature>,
    picks: impl IntoIterator<Item = &'p Pick>,
    guides: bool,
) -> Result<(), BuildError> {
    let gone = picks.into_iter().any(|p| match p {
        Pick::Element { target } => !base::body_known(doc, target.body),
        p => p.links().is_some_and(|o| doc.get(o).is_none()),
    });
    if gone {
        return Err(BuildError::new(
            words::MISSING_GEOMETRY,
            if guides {
                words::A_CURVE_EDGE_OR_POINT_IT
            } else {
                words::A_CURVE_OR_EDGE_IT_WAS
            },
        ));
    }
    Ok(())
}

/// A sketch a feature is made of (a loft's guide, a sweep's path) that
/// failed, passed on as the feature's failure, saying why.
fn uses_failed(inputs: &Inputs<'_, Built>, sketches: &[ObjectId]) -> Result<(), BuildError> {
    for s in sketches {
        if let Some(e) = inputs.failure(*s) {
            return Err(BuildError::new(
                words::SOMETHING_IT_USES_FAILED,
                words::a_sketch_it_uses_did_not(e.message.clone()),
            )
            .detail(e.detail.clone()));
        }
    }
    Ok(())
}

/// A feature's profile read through `resolve::profile_of`: a sketch's
/// plane and wires; an empty sketch said so.
/// A profile's sketch that failed, passed on as the feature's failure,
/// saying why (the model's rule: a failure is passed on, never read as an
/// empty sketch).
fn sketch_failed(inputs: &Inputs<'_, Built>, profile: &Profile) -> Result<(), BuildError> {
    // every sketch its curves are of
    let Some(sketch) = profile
        .sketches()
        .into_iter()
        .find(|s| inputs.failure(*s).is_some())
    else {
        return Ok(());
    };
    match inputs.failure(sketch) {
        Some(e) => Err(BuildError::new(
            words::SOMETHING_IT_USES_FAILED,
            words::its_sketch_did_not_build_message(e.message.clone()),
        )
        .detail(e.detail.clone())),
        None => Ok(()),
    }
}

fn profile(
    cx: &Cx<'_>,
    profile: &Profile,
    feature: u64,
    cached: Option<Arc<Regions>>,
    cancel: &Cancel,
) -> Result<(Plane, NamedShape, Option<Arc<Regions>>), BuildError> {
    resolve::one(
        "profile",
        resolve::profile_shape(cx, profile, feature, cached, cancel),
    )
    .map_err(|e| {
        if e.message.contains("nothing to sweep") {
            BuildError::new(
                words::EMPTY_SKETCH,
                words::ITS_SKETCH_HAS_NOTHING_TO_EXTRUDE,
            )
        } else {
            e
        }
    })
}
