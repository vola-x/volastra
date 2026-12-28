//! Cut and the surface tools on bodies (`cpp/surfaces.cpp`): FreeCAD's slice of a shape by tools (the kernel's
//! Cut), Part::Offset with and without its fill (Thicken, Offset
//! Surface), Delete Face's delete, patch and fill, and Extend Surface; each
//! OCCT's call sequence as FreeCAD and the kernel make it, returning its
//! history as an [`Operation`] for naming.
//!
//! A failure the kernel words for the user comes back as
//! [`OcctError::Failed`] with `cad: <message>` in it, a message of the
//! catalogue by its id ([`said`] reads it).

use crate::ops::{decode, stopped};
use crate::surfaces_ffi::ffi as sys;
use crate::{Cancel, Kind, OcctError, Operation, Result, Shape, failed};

/// The words a failure gives the user (`cad: <message>`), if it is one.
pub fn said(e: &OcctError) -> Option<cad_words::Text> {
    match e {
        OcctError::Failed(raw) => raw.split_once("cad: ").map(|(_, m)| message(m)),
        OcctError::Cancelled => None,
    }
}

/// The message after `cad: ` in a failure: by its id and arguments as
/// the bridge sends it (`words` in surfaces.cpp, cad-words'
/// `occt/surfaces.ftl`), so it is shown in the user's language; anything
/// else as it is.
pub fn message(sent: &str) -> cad_words::Text {
    serde_json::from_str(sent.trim()).unwrap_or_else(|_| cad_words::Text::verbatim(sent.to_owned()))
}

/// While it lives, the polyhedron OCCT meshes a freeform face into to
/// intersect a straight edge with it is made once for every edge through the
/// face, in every boolean on every thread (OCCT's patch 0027):
/// a Cut slices each body it cuts in a boolean of its own, and each made the
/// tool's faces' polyhedra anew for every edge, most of its time where many
/// bodies meet a freeform surface. The same polyhedra, so the same pieces. Hold one only
/// around booleans of shapes nothing changes meanwhile (a face is known by
/// its shape); it lets them go when the last is dropped.
pub struct KeptPolyhedra(#[allow(dead_code)] cxx::UniquePtr<sys::KeptPolyhedra>);

/// Keeps the polyhedra of freeform faces until it is dropped.
pub fn keep_polyhedra() -> KeptPolyhedra {
    KeptPolyhedra(sys::keep_polyhedra())
}

/// Lets go of what is kept from one boolean to the next: where faces and edges
/// were found to meet (OCCT's patch 0077) and what faces weigh. A body cut again after an edit is most of its faces as
/// they were, and so is its tool. Known by every number they are made of and all
/// that was asked of them, to the last bit, so taking it from there changes no
/// result; some 34 MB at most.
///
/// Asked for where a build is to be whole (a Rebuild, a rebuild that is timed),
/// and once no document is open.
pub fn forget_kept() {
    sys::forget_kept();
}

/// How many bytes of where faces and edges meet are kept, about.
pub fn kept_meetings() -> usize {
    sys::kept_meetings()
}

/// While it lives, what a freeform face is meshed into to say whether a point is
/// inside a solid is worked out once (OCCT's patch 0071). Every
/// boolean asks both of its solids, and the next feature the faces the last one
/// left alone. Held through a rebuild; the last dropped lets them go. The same
/// answers: known by the geometry as it is now, not by its solid, so nothing
/// goes stale.
pub struct KeptChecks(#[allow(dead_code)] cxx::UniquePtr<sys::KeptChecks>);

// (counts under locks; nothing in it is read)
unsafe impl Send for sys::KeptChecks {}
unsafe impl Sync for sys::KeptChecks {}

impl Default for KeptChecks {
    fn default() -> Self {
        KeptChecks(sys::keep_checks())
    }
}

/// `base` sliced by `tools` as FreeCAD's `BOPTools.SplitAPI.slice(base,
/// tools, "Split")` and the kernel's Cut take its pieces: a compound of the
/// pieces in the slice's order (its solids when it has any, else its
/// shells, a shell split where a tool meets it, and faces), none when the
/// tools miss it. Inputs: `base`, then each tool.
///
/// `apart`: each face of a tool cuts as a tool of its own, so faces of one
/// tool that cross (a sketch's curves swept) cut each other too; the
/// general fuse never intersects one argument with itself.
///
/// `reach`: a surface tool whose crossing with `base` stops
/// short, on its open edge inside `base`, cuts as if carried on past that
/// edge in its own surface, as Extend Surface's Same Surface carries it on,
/// just far enough to reach `base`'s open edges (out through a solid); as
/// it is where it cannot be carried on so far. The history is still the
/// tools' own.
pub fn slice(
    base: &Shape,
    tools: &[&Shape],
    apart: bool,
    reach: bool,
    cancel: &Cancel,
) -> Result<Operation> {
    let t = Shape::compound(tools.iter().copied())?;
    sys::slice_shape(base.raw(), t.raw(), apart, reach, cancel.raw())
        .map(decode)
        .map_err(stopped(cancel))
}

/// What is wrong with `pieces` as the pieces `base` was cut into: none where
/// each closes (each edge used as often one way as the other) and together
/// they make it up, weighed about one point, give or take what their faces
/// leave open. The check a slice holds its own pieces to before it answers
/// (`sound.cpp`).
pub fn pieces_fault(base: &Shape, pieces: &[&Shape]) -> Result<Option<String>> {
    let p = Shape::compound(pieces.iter().copied())?;
    let why = sys::pieces_fault(base.raw(), p.raw());
    Ok((!why.is_empty()).then_some(why))
}

/// Each child of a compound by its faces, edges and vertices as 1-based
/// indices of the compound's own maps, each in the child's map order:
/// what names a piece by the names of the whole it was made in.
pub fn child_elements(whole: &Shape) -> Result<Vec<[Vec<u32>; 3]>> {
    let flat = sys::child_elements(whole.raw()).map_err(failed)?;
    let flat = flat.as_slice();
    let mut out = vec![];
    let mut at = 0;
    while at < flat.len() {
        let mut lists: [Vec<u32>; 3] = [vec![], vec![], vec![]];
        for list in &mut lists {
            let n = flat[at] as usize;
            list.extend_from_slice(&flat[at + 1..at + 1 + n]);
            at += 1 + n;
        }
        out.push(lists);
    }
    Ok(out)
}

/// Part::Offset of `shape` as the kernel's Thicken (`fill`: the free bounds
/// lofted to their offsets and sewn into a solid) and Offset Surface make
/// it: a skin `offset` mm along its normals, joined by intersection. Input
/// 0 is `shape`.
pub fn offset(shape: &Shape, offset: f64, fill: bool, cancel: &Cancel) -> Result<Operation> {
    sys::offset_shape(shape.raw(), offset, fill, cancel.raw())
        .map(decode)
        .map_err(stopped(cancel))
}

/// Whether OCCT's offset refuses `shape` for a surface with a corner in it
/// somewhere ([`offsettable`]).
pub fn has_c0(shape: &Shape) -> bool {
    sys::has_c0(shape.raw())
}

/// `shape` copied and made fit for OCCT's offset, which refuses a surface
/// with a corner in it, or with one its parameters alone have (a skin of arcs
/// joined smoothly): each such face on a surface made smooth, or in pieces.
/// Input 0 is `shape`.
pub fn offsettable(shape: &Shape) -> Result<Operation> {
    sys::offsettable_copy(shape.raw())
        .map(decode)
        .map_err(failed)
}

/// Whether `made`, `source` offset `distance`, is where it should be (the
/// kernel's `lands`): OCCT turns an offset past a curve's centre inside out
/// rather than failing.
pub fn lands(source: &Shape, made: &Shape, distance: f64, solid: bool) -> bool {
    sys::offset_lands(source.raw(), made.raw(), distance, solid)
}

/// Where a face of `shape` curves more tightly than `distance` on the side it
/// is offset to (signed, along its normals), so that its offset folds over
/// itself: the tightest radius there, mm. None where none does.
/// OCCT makes such an offset without a word where only a narrow strip of a
/// face folds, and [`lands`], which tries a few points of each, does not see it.
pub fn folds(shape: &Shape, distance: f64) -> Option<f64> {
    /// Less than this folded over, mm²: a seam's own noise, nothing to say.
    const LEAST: f64 = 1e-2;
    let [radius, area] = sys::offset_folds(shape.raw(), distance);
    (area > LEAST).then_some(radius)
}

/// Offset Surface (the kernel's `OffsetFaces`): `faces` ((body, face):
/// 0-based body of `bodies`, 1-based face) in a shell a connected set,
/// each `distance` mm along its normals (0: as it is). A compound, a child
/// a set; input k is `bodies[k]`.
pub fn offset_faces(
    bodies: &[&Shape],
    faces: &[(u32, u32)],
    distance: f64,
    cancel: &Cancel,
) -> Result<Operation> {
    let b = Shape::compound(bodies.iter().copied())?;
    let flat: Vec<u32> = faces.iter().flat_map(|(a, f)| [*a, *f]).collect();
    sys::offset_faces(b.raw(), &flat, distance, cancel.raw())
        .map(decode)
        .map_err(stopped(cancel))
}

/// Whether OCCT's offset loses the line two of `solid`'s faces but those
/// `opened` (1-based) meet along ([`mitred_skin`]): their crease fades (it
/// turns by 3 degrees or more at one place and by next to nothing at another)
/// or closes to a knife's edge (it turns by 150 degrees or more somewhere).
pub fn crease_lost(solid: &Shape, opened: &[u32]) -> bool {
    sys::crease_lost(solid.raw(), opened).unwrap_or(false)
}

/// The faces of `solid` but those `opened` (1-based), each `distance` mm
/// along its normal, as one sheet, sharp where two meet, that runs on `reach`
/// mm or more past the faces opened (`cpp/skin.cpp`). Unlike
/// [`offset_faces`] it joins two faces along a line walked from the edge they
/// share, never by intersecting their surfaces, so a crease that fades to
/// nothing, or closes to a knife's edge, joins as any other. Sewn within `tolerance`. It fails where a face
/// comes to a point or closes on itself, and where the offset leaves nothing
/// of an edge. Input 0 is `solid`.
pub fn mitred_skin(
    solid: &Shape,
    opened: &[u32],
    distance: f64,
    reach: f64,
    tolerance: f64,
    cancel: &Cancel,
) -> Result<Operation> {
    sys::mitred_skin(
        solid.raw(),
        opened,
        distance,
        reach,
        tolerance,
        cancel.raw(),
    )
    .map(decode)
    .map_err(stopped(cancel))
}

/// Delete Face's delete: `shape` without `faces` (1-based), open. Input 0
/// is `shape`.
pub fn delete_faces(shape: &Shape, faces: &[u32]) -> Result<Operation> {
    sys::delete_faces(shape.raw(), faces)
        .map(decode)
        .map_err(failed)
}

/// Repair Surface: each cut an edge of `edges`
/// (1-based) bounds put back, its faces as their surfaces were before it: a
/// hole inside a face goes, a notch or a corner cut off an edge is closed
/// along the curves either side of it, a hole across where faces meet in
/// each face it ran through; refused in words where an edge is not a cut's
/// in a surface. Input 0 is `shape`.
pub fn remove_holes(shape: &Shape, edges: &[u32]) -> Result<Operation> {
    sys::remove_holes(shape.raw(), edges)
        .map(decode)
        .map_err(failed)
}

/// Delete Face's patch: the faces round `faces` grown to close the gap
/// (OCCT's defeaturing). Input 0 is `shape`.
pub fn patch_faces(shape: &Shape, faces: &[u32], cancel: &Cancel) -> Result<Operation> {
    sys::patch_faces(shape.raw(), faces, cancel.raw())
        .map(decode)
        .map_err(stopped(cancel))
}

/// Delete Face's fill: the gap `faces` leave filled. Input 0 is `shape`.
pub fn fill_faces(shape: &Shape, faces: &[u32], tangent: bool) -> Result<Operation> {
    sys::fill_faces(shape.raw(), faces, tangent)
        .map(decode)
        .map_err(failed)
}

/// Extend Surface: `shape` grown `distance` mm past the open edges `picks`
/// name (an edge, or a face: all its open edges; 1-based), Linear or Same
/// Surface, sewn into one shell (not refined). Input 0 is `shape`.
pub fn extend(
    shape: &Shape,
    picks: &[(Kind, u32)],
    distance: f64,
    linear: bool,
) -> Result<Operation> {
    let flat: Vec<u32> = picks
        .iter()
        .flat_map(|(k, i)| [if *k == Kind::Face { 2 } else { 1 }, *i])
        .collect();
    sys::extend_edges(shape.raw(), &flat, distance, linear)
        .map(decode)
        .map_err(failed)
}

/// A face's middle (of its parameters, else its centre brought onto it)
/// and its normal there: a Thicken's, an Offset's or a Delete Face's
/// handle.
pub fn face_arrow(shape: &Shape, face: u32) -> Result<([f64; 3], [f64; 3])> {
    let a = sys::face_arrow(shape.raw(), face).map_err(failed)?;
    Ok(([a[0], a[1], a[2]], [a[3], a[4], a[5]]))
}

/// Where face `face` (1-based) is, as one polyline round its outer wire in
/// order, `per_edge` steps along each edge from its start to its end: its
/// edges one after another, not each where the face lists it, so the line
/// drawn through them does not cut across the face, and every corner one of
/// its points (FreeCAD's `Face.OuterWire.discretize(Number=)`, points evenly
/// along the whole wire, cut across a corner between two of them).
pub fn face_outline(shape: &Shape, face: u32, per_edge: u32) -> Result<Vec<[f64; 3]>> {
    let flat = sys::face_outline(shape.raw(), face, per_edge).map_err(failed)?;
    Ok(flat
        .as_slice()
        .chunks_exact(3)
        .map(|p| [p[0], p[1], p[2]])
        .collect())
}

/// An open edge's middle and the way out of its face there: an Extend's
/// handle.
pub fn edge_handle(shape: &Shape, edge: u32) -> Result<([f64; 3], [f64; 3])> {
    let a = sys::edge_handle(shape.raw(), edge).map_err(failed)?;
    Ok(([a[0], a[1], a[2]], [a[3], a[4], a[5]]))
}

/// Which side of face `tool_face` of `tool` a piece it cut lies on, asked where
/// the piece's own face (`Kind::Face`) or open edge `index` was made by it:
/// true in front of the tool's face (the way its normal points), false behind;
/// none where the two only touch or it cannot be told.
pub fn in_front(
    piece: &Shape,
    kind: Kind,
    index: u32,
    tool: &Shape,
    tool_face: u32,
) -> Option<bool> {
    let face = kind == Kind::Face;
    match sys::side_of(piece.raw(), face, index, tool.raw(), tool_face) {
        Ok(1) => Some(true),
        Ok(-1) => Some(false),
        _ => None,
    }
}

/// A shape's open edges (one face bounds each), 1-based.
pub fn open_edges(shape: &Shape) -> Result<Vec<u32>> {
    sys::open_edges(shape.raw())
        .map(|v| v.as_slice().to_vec())
        .map_err(failed)
}

/// Split Surface: faces `faces` (1-based) of `shape` split
/// where `curves` (a sketch's, on a plane square to `normal`), swept square
/// to their plane through the faces and past them, cross them; the shape
/// stays one (a solid one solid, a shell one shell) with more faces.
/// Refused in words: curves that miss the faces, a face picked that no
/// curve splits, a curve that stops inside a face; `extend` carries such
/// an end straight on along its curve to where it leaves the faces picked,
/// refused where it would run into a curve first. Inputs: `shape`, then
/// `curves`; each new edge generated by the curve it lies under and the
/// face it lies on.
pub fn split_faces(
    shape: &Shape,
    faces: &[u32],
    curves: &Shape,
    normal: [f64; 3],
    extend: bool,
    cancel: &Cancel,
) -> Result<Operation> {
    sys::split_faces(
        shape.raw(),
        faces,
        curves.raw(),
        normal,
        extend,
        cancel.raw(),
    )
    .map(decode)
    .map_err(stopped(cancel))
}

/// Move Face (face modelling): faces and
/// edges `picks` (1-based) of `shape` moved, turned or scaled by `matrix`
/// (3x4, row by row, any affine map), their edges and vertices with them,
/// the faces round them following: a face keeps its surface where its new
/// edges lie on it, a flat face is made flat again through them, a straight
/// edge from them to a vertex that stays runs straight between its ends.
/// The topology is kept, every element `Same` or `Modified`. Refused in
/// words where a face would have to bend, a curved edge would have to
/// stretch, something would be squashed to nothing, a curved face closed on
/// itself is scaled by X, Y and Z apart, or the body would not be valid.
/// It writes into `shape` (its new edges' parameters): give it a copy.
pub fn move_faces(
    shape: &Shape,
    picks: &[(Kind, u32)],
    matrix: crate::Matrix,
) -> Result<Operation> {
    let flat: Vec<u32> = picks
        .iter()
        .flat_map(|(k, i)| [if *k == Kind::Face { 2 } else { 1 }, *i])
        .collect();
    sys::move_faces(shape.raw(), &flat, matrix)
        .map(decode)
        .map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every message the bridge throws by id is in the catalogue: one that is
    /// not would reach the user as an empty sentence.
    #[test]
    fn every_message_the_bridge_says_is_in_the_catalogue() {
        for (file, cpp, least) in [
            ("surfaces", include_str!("../cpp/surfaces.cpp"), 60),
            ("fills", include_str!("../cpp/fills.cpp"), 20),
            ("sweeps", include_str!("../cpp/sweeps.cpp"), 6),
        ] {
            let ids: Vec<&str> = cpp
                .match_indices(&format!("\"occt-{file}-"))
                .map(|(at, _)| {
                    let rest = &cpp[at + 1..];
                    &rest[..rest.find('"').unwrap()]
                })
                .collect();
            assert!(ids.len() >= least, "{file}: {} ids", ids.len());
            for id in ids {
                assert!(
                    cad_words::english_of(id, &[("distance", "2")]).is_some(),
                    "{id} is not in occt/{file}.ftl"
                );
            }
            // a sentence for the user is thrown by its id, never in English
            // (said.h); what is left raw is a diagnostic, lower case
            for (at, _) in cpp.match_indices("\"cad-occt: ") {
                let first = cpp[at + 16..].chars().next().unwrap();
                assert!(
                    !first.is_uppercase(),
                    "{file}.cpp throws a sentence in English: {}",
                    &cpp[at..at + 60.min(cpp.len() - at)]
                );
            }
        }
    }

    /// A count and coordinates the bridge sends read back as the sentence
    /// was before it was sent by id.
    #[test]
    fn a_sentence_with_a_count_reads_as_it_did() {
        let raw = r#"Standard_Failure: cad: {"id":"occt-fills-these-surfaces-do-not-close-open","args":{"open":6,"x":"0.0","y":"0.0","z":"5.0"}}"#;
        assert_eq!(
            said(&OcctError::Failed(raw.into())).unwrap().english(),
            "These surfaces do not enclose a volume. 6 edges are open, the first near (0.0, 0.0, 5.0) mm. Close the gap, or set Result to Surface."
        );
        let raw = r#"Standard_Failure: cad: {"id":"occt-sweeps-guide-does-not-touch-profile","args":{"guide":2,"profile":1}}"#;
        assert_eq!(
            said(&OcctError::Failed(raw.into())).unwrap().english(),
            "Guide 2 does not touch profile 1. Use Pierce to join them."
        );
    }

    #[test]
    fn a_failure_in_the_users_words_reads_by_its_id() {
        let raw = r#"Standard_Failure: cad: {"id":"occt-surfaces-at-distance-mm-the-offsets-of","args":{"distance":"2"}}"#;
        let text = said(&OcctError::Failed(raw.into())).unwrap();
        assert_eq!(
            text.id(),
            Some("occt-surfaces-at-distance-mm-the-offsets-of")
        );
        assert_eq!(
            text.english(),
            "At 2 mm these faces would overlap where they meet. Offset fewer faces, or use a smaller distance."
        );
        assert_eq!(said(&OcctError::Failed("StdFail_NotDone: no".into())), None);
    }
}
