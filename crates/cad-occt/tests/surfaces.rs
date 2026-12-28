//! The bridge's Cut and surface tools against OCCT on
//! generated shapes: a slice's pieces and their order, Part::Offset with
//! and without its fill, Delete Face's three ways, Extend Surface's two;
//! each result valid, measured, with its history.

use cad_occt::surfaces::{
    child_elements, delete_faces, extend, face_arrow, fill_faces, folds, lands, offset,
    offset_faces, open_edges, patch_faces, said, slice,
};
use cad_occt::{
    Boolean, Cancel, Curve3, Kind, Shape, boolean, fillet, make_faces, prism, revolve, sketch_wires,
};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

fn line(a: [f64; 2], b: [f64; 2]) -> Curve3 {
    Curve3 {
        kind: 0,
        start: [a[0], a[1], 0.0],
        end: [b[0], b[1], 0.0],
        ..Default::default()
    }
}

fn block(w: f64, h: f64, d: f64) -> Shape {
    let (wires, _) = sketch_wires(&[
        line([0.0, 0.0], [w, 0.0]),
        line([w, 0.0], [w, h]),
        line([w, h], [0.0, h]),
        line([0.0, h], [0.0, 0.0]),
    ])
    .unwrap();
    let faces = make_faces(&wires).unwrap();
    prism(&faces.shape, [0.0, 0.0, d], &Cancel::new())
        .unwrap()
        .shape
}

fn volume(s: &Shape) -> f64 {
    s.mass_properties().unwrap().volume
}

fn area(s: &Shape) -> f64 {
    let t = s.describe().unwrap();
    (1..=t.faces.len() as u32)
        .map(|i| s.face_props(i).unwrap().0)
        .sum()
}

fn face_at(s: &Shape, p: [f64; 3]) -> u32 {
    (1..=s.count(Kind::Face))
        .find(|i| {
            s.sub_shape(Kind::Face, *i)
                .unwrap()
                .distances_of(&[p])
                .unwrap()[0]
                < 1e-6
        })
        .expect("a face there")
}

fn edge_at(s: &Shape, p: [f64; 3]) -> u32 {
    (1..=s.count(Kind::Edge))
        .find(|i| {
            s.sub_shape(Kind::Edge, *i)
                .unwrap()
                .distances_of(&[p])
                .unwrap()[0]
                < 1e-6
        })
        .expect("an edge there")
}

#[test]
fn a_block_sliced_by_a_plane_is_two_solids_whose_volumes_add_up() {
    let b = block(20.0, 10.0, 5.0);
    let plane = Shape::plane_face([6.0, 0.0, 0.0], [1.0, 0.0, 0.0], 100.0).unwrap();
    let cut = slice(&b, &[&plane], false, false, &Cancel::new()).unwrap();
    let pieces = cut.shape.children().unwrap();
    assert_eq!(pieces.len(), 2);
    let v: Vec<f64> = pieces.iter().map(volume).collect();
    assert!((v.iter().sum::<f64>() - 1000.0).abs() < 1e-6, "{v:?}");
    assert!(v.iter().any(|x| (x - 300.0).abs() < 1e-6), "{v:?}");
    // every piece's elements are the whole's
    let kids = child_elements(&cut.shape).unwrap();
    assert_eq!(kids.len(), 2);
    for (k, [faces, edges, vertices]) in kids.iter().enumerate() {
        let t = pieces[k].describe().unwrap();
        assert_eq!(faces.len(), t.faces.len());
        assert_eq!(edges.len(), t.edges.len());
        assert_eq!(vertices.len(), t.vertices.len());
    }
    // history: the base's faces reach the pieces; the cut faces come of
    // the plane (input 1)
    assert!(cut.links.iter().any(|l| l.input == 0));
    assert!(cut.links.iter().any(|l| l.input == 1));
}

#[test]
fn a_plane_that_misses_makes_no_piece_and_a_slit_one() {
    let b = block(20.0, 10.0, 5.0);
    let far = Shape::plane_face([60.0, 0.0, 0.0], [1.0, 0.0, 0.0], 3.0).unwrap();
    let cut = slice(&b, &[&far], false, false, &Cancel::new()).unwrap();
    assert_eq!(cut.shape.children().unwrap().len(), 0);
    let sheet = Shape::plane_face([6.0, 5.0, 2.5], [1.0, 0.0, 0.0], 2.0).unwrap();
    let cut = slice(&b, &[&sheet], false, false, &Cancel::new()).unwrap();
    assert_eq!(
        cut.shape.children().unwrap().len(),
        1,
        "a slit is one piece"
    );
}

/// Two crossing lines swept as one shape: as one argument the general fuse
/// never intersects the two sheets with each other, and the block comes out
/// in two; each face a tool of its own, in four (the kernel's defect).
#[test]
fn crossing_sheets_of_one_tool_cut_a_block_in_four_when_apart() {
    let b = block(20.0, 10.0, 5.0);
    let (wires, _) = sketch_wires(&[
        line([8.0, -5.0], [8.0, 15.0]),
        line([-5.0, 4.0], [25.0, 4.0]),
    ])
    .unwrap();
    let sweep = prism(&wires, [0.0, 0.0, 10.0], &Cancel::new())
        .unwrap()
        .shape;
    let moved = cad_occt::transform(&sweep, cad_occt::translation([0.0, 0.0, -2.0]), false)
        .unwrap()
        .shape;
    let together = slice(&b, &[&moved], false, false, &Cancel::new()).unwrap();
    assert_eq!(together.shape.children().unwrap().len(), 2);
    let apart = slice(&b, &[&moved], true, false, &Cancel::new()).unwrap();
    let pieces = apart.shape.children().unwrap();
    assert_eq!(pieces.len(), 4);
    let mut v: Vec<f64> = pieces.iter().map(volume).collect();
    v.sort_by(f64::total_cmp);
    for (got, want) in v.iter().zip([160.0, 240.0, 240.0, 360.0]) {
        assert!((got - want).abs() < 1e-6, "{v:?}");
    }
    // the history is the whole tool's: input 1
    assert!(apart.links.iter().any(|l| l.input == 1));
    assert!(apart.links.iter().all(|l| l.input <= 1));
}

#[test]
fn an_open_box_sliced_is_two_shells() {
    let b = block(20.0, 10.0, 5.0);
    let top = face_at(&b, [5.0, 5.0, 5.0]);
    let open = delete_faces(&b, &[top]).unwrap().shape;
    assert_eq!(open.solids(), 0);
    let plane = Shape::plane_face([6.0, 0.0, 0.0], [1.0, 0.0, 0.0], 100.0).unwrap();
    let cut = slice(&open, &[&plane], false, false, &Cancel::new()).unwrap();
    let pieces = cut.shape.children().unwrap();
    assert_eq!(pieces.len(), 2);
    let a: f64 = pieces.iter().map(area).sum();
    assert!(
        (a - (2.0 * (20.0 * 5.0 + 10.0 * 5.0) + 200.0)).abs() < 1e-6,
        "{a}"
    );
}

#[test]
fn offsets_of_a_face_and_a_thickened_one() {
    let b = block(20.0, 10.0, 5.0);
    let top = face_at(&b, [5.0, 5.0, 5.0]);
    let sheet = offset_faces(&[&b], &[(0, top)], 3.0, &Cancel::new()).unwrap();
    let s = sheet.shape.children().unwrap();
    assert_eq!(s.len(), 1);
    assert!((area(&s[0]) - 200.0).abs() < 1e-6);
    let at = s[0].mass_properties().unwrap();
    assert!(
        (at.low[2] - 8.0).abs() < 1e-6 && (at.high[2] - 8.0).abs() < 1e-6,
        "{at:?}"
    );
    // a copy at 0
    let copy = offset_faces(&[&b], &[(0, top)], 0.0, &Cancel::new()).unwrap();
    assert!((area(&copy.shape) - 200.0).abs() < 1e-6);
    // thickened 2 up: a block of 400
    let thick = offset(&s[0], 2.0, true, &Cancel::new()).unwrap();
    assert_eq!(thick.shape.solids(), 1);
    assert!((volume(&thick.shape) - 400.0).abs() < 1e-6);
    assert!(lands(&s[0], &thick.shape, 2.0, true));
    assert!(thick.shape.is_valid().unwrap());
    let (p, n) = face_arrow(&s[0], 1).unwrap();
    assert!(
        (p[2] - 8.0).abs() < 1e-9 && (n[2].abs() - 1.0).abs() < 1e-9,
        "{p:?} {n:?}"
    );
}

/// A surface folds over where it is offset past the centre of its tightest
/// curve, on the side it bends to alone, a narrow crease in it
/// as the whole of it.
#[test]
fn a_surface_folds_over_past_its_tightest_curve() {
    let c = Cancel::new();
    let up = |curve: &Shape| prism(curve, [0.0, 0.0, 40.0], &c).unwrap().shape;
    let of = |curve: Curve3| up(&sketch_wires(&[curve]).unwrap().0);
    let pipe = of(circle([0.0; 3], 10.0));
    let (p, n) = face_arrow(&pipe, 1).unwrap();
    // which way along its normals its middle is
    let to = -(p[0] * n[0] + p[1] * n[1]).signum();
    assert_eq!(folds(&pipe, 9.9 * to), None);
    assert_eq!(folds(&pipe, -30.0 * to), None);
    assert!((folds(&pipe, 12.0 * to).unwrap() - 10.0).abs() < 1e-9);
    let flat = of(line([0.0, 0.0], [30.0, 0.0]));
    assert_eq!(folds(&flat, 50.0), None);
    // a parabola from -20 to 20 whose tip has a radius of 0.1, bent so over
    // some tenths of a millimetre
    let poles = [-20.0, 2000.0, 0.0, 0.0, -2000.0, 0.0, 20.0, 2000.0, 0.0];
    let sharp = up(&cad_occt::fills::bezier_edge(&poles).unwrap().shape);
    let found: Vec<f64> = [1.0, -1.0]
        .iter()
        .filter_map(|d| folds(&sharp, *d))
        .collect();
    assert!(
        matches!(found[..], [r] if (r - 0.1).abs() < 0.02),
        "{found:?}"
    );
}

fn circle(centre: [f64; 3], radius: f64) -> Curve3 {
    Curve3 {
        kind: 1,
        centre,
        normal: [0.0, 0.0, 1.0],
        x_axis: [1.0, 0.0, 0.0],
        radius,
        ..Default::default()
    }
}

/// A cylinder 30 round and 60 high, its seam a quarter turn from a
/// spherical pocket 10 round whose centre is on its side at half height,
/// the pocket's rim filleted 2 round: a fillet along a closed edge, whose
/// B-spline OCCT leaves C0 where its walk closed.
fn pocket_with_a_rounded_rim() -> Shape {
    let c = Cancel::new();
    let (w, _) = sketch_wires(&[Curve3 {
        x_axis: [0.0, 1.0, 0.0],
        ..circle([0.0; 3], 30.0)
    }])
    .unwrap();
    let cylinder = prism(&make_faces(&w).unwrap().shape, [0.0, 0.0, 60.0], &c)
        .unwrap()
        .shape;
    let half = Curve3 {
        kind: 2,
        centre: [30.0, 0.0, 30.0],
        normal: [0.0, -1.0, 0.0],
        x_axis: [1.0, 0.0, 0.0],
        radius: 10.0,
        first: -FRAC_PI_2,
        last: FRAC_PI_2,
        start: [30.0, 0.0, 20.0],
        end: [30.0, 0.0, 40.0],
    };
    let axis = Curve3 {
        kind: 0,
        start: [30.0, 0.0, 40.0],
        end: [30.0, 0.0, 20.0],
        ..Default::default()
    };
    let (w, _) = sketch_wires(&[half, axis]).unwrap();
    let ball = revolve(
        &make_faces(&w).unwrap().shape,
        [30.0, 0.0, 30.0],
        [0.0, 0.0, 1.0],
        TAU,
        &c,
    )
    .unwrap()
    .shape;
    let cut = boolean(Boolean::Cut, &[&cylinder], &[&ball], &c)
        .unwrap()
        .shape;
    // the rims: edges between the cylinder (1) and the sphere (3)
    let t = cut.describe().unwrap();
    let kind = |f: u32| t.faces[f as usize - 1].surface;
    let rims: Vec<u32> = (1..=t.edges.len() as u32)
        .filter(|&e| {
            let fs = t.faces_of_edge(e);
            fs.len() == 2 && fs.iter().any(|&f| kind(f) == 1) && fs.iter().any(|&f| kind(f) == 3)
        })
        .collect();
    assert!(!rims.is_empty());
    fillet(&cut, &rims, &vec![2.0; rims.len()], &c)
        .unwrap()
        .shape
}

/// Offset Surface of a fillet along a closed edge, whose B-spline is C0
/// where OCCT's walk closed (OCCT's offset refuses a C0 surface outright,
/// and FreeCAD's did), and of the whole body round it: out and in up to
/// the fillet's radius, the fillet one face still, as far as asked from
/// where it was; past the radius refused in words.
#[test]
fn a_closed_fillet_offsets_up_to_its_radius_and_no_further() {
    let b = pocket_with_a_rounded_rim();
    let t = b.describe().unwrap();
    let round = (1..=t.faces.len() as u32)
        .find(|&f| t.faces[f as usize - 1].surface == 6)
        .expect("the fillet, a B-spline");
    let fillet_face = b.sub_shape(Kind::Face, round).unwrap();
    let every: Vec<(u32, u32)> = (1..=t.faces.len() as u32).map(|f| (0, f)).collect();
    for d in [1.0, -1.0, 3.0, -1.9, 6.0] {
        let made = offset_faces(&[&b], &[(0, round)], d, &Cancel::new())
            .unwrap_or_else(|e| panic!("the fillet at {d}: {e}"));
        assert!(made.shape.is_valid().unwrap(), "{d}");
        assert_eq!(made.shape.describe().unwrap().faces.len(), 1, "{d}");
        let (p, _) = face_arrow(&made.shape, 1).unwrap();
        let away = fillet_face.distances_of(&[p]).unwrap()[0];
        assert!((away - d.abs()).abs() < 1e-3, "{d}: {away}");
        let whole = offset_faces(&[&b], &every, d, &Cancel::new())
            .unwrap_or_else(|e| panic!("the body at {d}: {e}"));
        assert!(whole.shape.is_valid().unwrap(), "{d}");
    }
    for d in [-2.1, -3.0] {
        let e = offset_faces(&[&b], &[(0, round)], d, &Cancel::new()).unwrap_err();
        assert!(
            said(&e).is_some_and(|w| w.contains("tightest curve")),
            "{d}: {e}"
        );
    }
}

/// The top of a tube 100 across whose wall is half a millimetre thick: a
/// ring whose middle is its hole and narrower than a grid over it is
/// fine. The kernel's check carried the middle and refused its offset,
/// and its arrow stood in the hole.
#[test]
fn a_thin_ring_offsets_and_its_arrow_is_on_it() {
    let (w, _) = sketch_wires(&[circle([0.0; 3], 50.0), circle([0.0; 3], 49.5)]).unwrap();
    let tube = prism(
        &make_faces(&w).unwrap().shape,
        [0.0, 0.0, 10.0],
        &Cancel::new(),
    )
    .unwrap()
    .shape;
    let top = face_at(&tube, [49.75, 0.0, 10.0]);
    let (p, n) = face_arrow(&tube, top).unwrap();
    assert!(
        (p[0].hypot(p[1]) - 49.75).abs() <= 0.25 + 1e-9 && (p[2] - 10.0).abs() < 1e-9,
        "{p:?}"
    );
    assert!((n[2] - 1.0).abs() < 1e-9, "{n:?}");
    for d in [3.0, -3.0] {
        let made = offset_faces(&[&tube], &[(0, top)], d, &Cancel::new())
            .unwrap_or_else(|e| panic!("{d}: {e}"));
        let ring = made.shape.children().unwrap().remove(0);
        let want = PI * (50.0f64.powi(2) - 49.5f64.powi(2));
        assert!((area(&ring) - want).abs() < 1e-6, "{d}: {}", area(&ring));
        let at = ring.mass_properties().unwrap();
        assert!(
            (at.low[2] - (10.0 + d)).abs() < 1e-6 && (at.high[2] - (10.0 + d)).abs() < 1e-6,
            "{d}: {at:?}"
        );
    }
}

/// A boss 40 round and 5 high on a disk 60 round, the boss's side, its
/// top and the disk's ring round it offset 3 out together: the ring's
/// offset rises to 13, past where the side's middle lands at 12.5, so the
/// side's offset runs from 13 to the top's at 18. The kernel's check,
/// carrying each face's middle, refused it.
#[test]
fn a_step_offsets_cut_back_where_it_is_hollow_and_grown_where_it_is_not() {
    let c = Cancel::new();
    let (w, _) = sketch_wires(&[circle([0.0; 3], 60.0)]).unwrap();
    let disk = prism(&make_faces(&w).unwrap().shape, [0.0, 0.0, 10.0], &c)
        .unwrap()
        .shape;
    let (w, _) = sketch_wires(&[circle([0.0, 0.0, 10.0], 40.0)]).unwrap();
    let boss = prism(&make_faces(&w).unwrap().shape, [0.0, 0.0, 5.0], &c)
        .unwrap()
        .shape;
    let step = boolean(Boolean::Fuse, &[&disk], &[&boss], &c)
        .unwrap()
        .shape;
    let side = face_at(&step, [40.0, 0.0, 12.5]);
    let top = face_at(&step, [0.0, 0.0, 15.0]);
    let ring = face_at(&step, [50.0, 0.0, 10.0]);
    let made = offset_faces(&[&step], &[(0, side), (0, top), (0, ring)], 3.0, &c)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(made.shape.is_valid().unwrap());
    let sheet = made.shape.children().unwrap().remove(0);
    let at = sheet.mass_properties().unwrap();
    assert!(
        (at.low[2] - 13.0).abs() < 1e-6 && (at.high[2] - 18.0).abs() < 1e-6,
        "{at:?}"
    );
    // the side's offset, 43 round, from 13 to 18
    let wall = face_at(&sheet, [43.0, 0.0, 15.5]);
    let w = sheet
        .sub_shape(Kind::Face, wall)
        .unwrap()
        .mass_properties()
        .unwrap();
    assert!((w.area - 2.0 * PI * 43.0 * 5.0).abs() < 1e-3, "{}", w.area);
}

#[test]
fn delete_patch_and_fill_a_blocks_top() {
    let b = block(20.0, 10.0, 5.0);
    let top = face_at(&b, [5.0, 5.0, 5.0]);
    let open = delete_faces(&b, &[top]).unwrap();
    assert_eq!(open.shape.solids(), 0);
    // the sides and the bottom: 2 (20 x 5) + 2 (10 x 5) + 20 x 10
    assert!(
        (area(&open.shape) - 500.0).abs() < 1e-6,
        "{}",
        area(&open.shape)
    );
    let filled = fill_faces(&b, &[top], false).unwrap();
    assert_eq!(filled.shape.solids(), 1);
    assert!((volume(&filled.shape) - 1000.0).abs() < 1e-6);
    // the top alone cannot be patched (nothing round it grows to close it
    // but the top itself): refused in words
    let e = patch_faces(&b, &[top], &Cancel::new()).unwrap_err();
    assert!(said(&e).is_some(), "{e}");
}

#[test]
fn a_flat_sheet_extended_linear_and_same_surface() {
    let b = block(20.0, 10.0, 5.0);
    let top = face_at(&b, [5.0, 5.0, 5.0]);
    let sheet = offset_faces(&[&b], &[(0, top)], 0.0, &Cancel::new())
        .unwrap()
        .shape
        .children()
        .unwrap()
        .remove(0);
    assert_eq!(open_edges(&sheet).unwrap().len(), 4);
    let right = edge_at(&sheet, [20.0, 5.0, 5.0]);
    for linear in [true, false] {
        let grown = extend(&sheet, &[(Kind::Edge, right)], 4.0, linear).unwrap();
        assert!(
            (area(&grown.shape) - 240.0).abs() < 1e-6,
            "{linear}: {}",
            area(&grown.shape)
        );
    }
    // an edge that is no open one is refused in words
    let inner = edge_at(&b, [20.0, 5.0, 5.0]);
    let e = extend(&b, &[(Kind::Edge, inner)], 4.0, true).unwrap_err();
    assert!(said(&e).is_some(), "{e}");
}

/// How often OCCT asks the slice's, the offsets' and the patch's progress
/// whether to stop (each operation's polling is measured as its section ports
/// it). OCCT 8.0.1 asks in each (measured on
/// these: the slice 446 times, an offset 43, a thickened one 43, the
/// patch 649), so a stop answers from inside the slice and the patch; one
/// that stops asking fails this. OCCT 8.0.1's offsets ask only between
/// their phases, never while they intersect faces or trim each offset edge
/// (`TrimEdges`), which on freeform faces ran on for minutes; the app's
/// OCCT asks there too (patch 0052), but one pair of faces
/// can still run a second without asking: Offset Surface and Thicken run
/// them apart as the fillet and the loft.
#[test]
fn how_often_the_slice_offsets_and_patch_ask_to_stop() {
    let b = block(20.0, 10.0, 5.0);
    let plane = Shape::plane_face([6.0, 0.0, 0.0], [1.0, 0.0, 0.0], 100.0).unwrap();
    let cancel = Cancel::new();
    slice(&b, &[&plane], false, false, &cancel).unwrap();
    let slices = cancel.checks();
    let top = face_at(&b, [5.0, 5.0, 5.0]);
    let cancel = Cancel::new();
    let sheet = offset_faces(&[&b], &[(0, top)], 3.0, &cancel).unwrap();
    let offsets = cancel.checks();
    let s = sheet.shape.children().unwrap().remove(0);
    let cancel = Cancel::new();
    offset(&s, 2.0, true, &cancel).unwrap();
    let thickens = cancel.checks();
    // a boss on the block, patched away
    let boss = Shape::plane_face([10.0, 5.0, 5.0], [0.0, 0.0, 1.0], 2.0).unwrap();
    let raised = prism(&boss, [0.0, 0.0, 2.0], &Cancel::new()).unwrap();
    let both = cad_occt::boolean(
        cad_occt::Boolean::Fuse,
        &[&b],
        &[&raised.shape],
        &Cancel::new(),
    )
    .unwrap()
    .shape;
    // the boss's top and sides taken away: the block's top grows over it
    let boss: Vec<u32> = [
        [10.0, 5.0, 7.0],
        [12.0, 5.0, 6.0],
        [8.0, 5.0, 6.0],
        [10.0, 7.0, 6.0],
        [10.0, 3.0, 6.0],
    ]
    .iter()
    .map(|p| face_at(&both, *p))
    .collect();
    let cancel = Cancel::new();
    let patched = patch_faces(&both, &boss, &cancel).unwrap();
    let patches = cancel.checks();
    assert!((volume(&patched.shape) - 1000.0).abs() < 1e-6);
    assert!(
        slices > 0 && offsets > 0 && thickens > 0 && patches > 0,
        "slice asks {slices}, offset faces {offsets}, thicken {thickens}, patch {patches}"
    );
}

/// Split Surface: a line across a block's top, swept square
/// to its plane (z = 0, below the block), splits the top in two; the block
/// one solid of seven faces, its volume as it was, its tolerances exact; a
/// line that stops inside the top refused, and carried on straight to the
/// far edge with Extend; each new edge generated by the curve and the face.
#[test]
fn split_faces_splits_a_blocks_top_and_extends_a_short_line() {
    let b = block(45.0, 27.0, 10.0);
    let top = face_at(&b, [10.0, 10.0, 10.0]);
    let (across, _) = sketch_wires(&[line([22.0, -13.0], [22.0, 40.0])]).unwrap();
    let made = cad_occt::surfaces::split_faces(
        &b,
        &[top],
        &across,
        [0.0, 0.0, 1.0],
        false,
        &Cancel::new(),
    )
    .unwrap();
    let s = &made.shape;
    assert!(s.is_valid().unwrap());
    assert_eq!(s.count(Kind::Face), 7);
    assert!((volume(s) - 45.0 * 27.0 * 10.0).abs() < 1e-6);
    let tol = cad_occt::solids::max_tolerance(s);
    assert!(tol < 1e-6, "tolerance {tol}");
    // the left piece's outline: its corners where the line meets the top's
    // edges, never short of them
    let left = face_at(s, [10.0, 10.0, 10.0]);
    let outline = cad_occt::surfaces::face_outline(s, left, 12).unwrap();
    for corner in [[22.0, 0.0, 10.0], [22.0, 27.0, 10.0]] {
        let nearest = outline
            .iter()
            .map(|p| ((p[0] - corner[0]).powi(2) + (p[1] - corner[1]).powi(2)).sqrt())
            .fold(f64::INFINITY, f64::min);
        assert!(nearest < 1e-6, "{corner:?}: {nearest} off, {outline:?}");
    }
    // the new edge: generated by the curve (input 1) and by the top
    // (kinds: 0 a vertex, 1 an edge, 2 a face; relation 2 generated)
    assert!(
        made.links
            .iter()
            .any(|l| l.input == 1 && l.from_kind == 1 && l.relation == 2 && l.to_kind == 1)
    );
    assert!(made.links.iter().any(|l| l.input == 0
        && l.from_kind == 2
        && l.from == top
        && l.relation == 2
        && l.to_kind == 1));

    let (short, _) = sketch_wires(&[line([22.0, -13.0], [22.0, 9.0])]).unwrap();
    let refused =
        cad_occt::surfaces::split_faces(&b, &[top], &short, [0.0, 0.0, 1.0], false, &Cancel::new())
            .unwrap_err();
    assert!(
        said(&refused).is_some_and(|w| w.contains("stops inside a face")),
        "{refused:?}"
    );
    let extended =
        cad_occt::surfaces::split_faces(&b, &[top], &short, [0.0, 0.0, 1.0], true, &Cancel::new())
            .unwrap()
            .shape;
    assert!(extended.is_valid().unwrap());
    assert_eq!(extended.count(Kind::Face), 7);
    let tol = cad_occt::solids::max_tolerance(&extended);
    assert!(tol < 1e-6, "tolerance {tol}");
    let right = face_at(&extended, [30.0, 20.0, 10.0]);
    assert!((extended.face_props(right).unwrap().0 - 23.0 * 27.0).abs() < 1e-6);
}
