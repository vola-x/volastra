//! A body meshed with its other faces' triangles taken from the mesh before
//! is the body meshed whole, to the last bit, and a mesh
//! stopped part way leaves nothing behind for the next. One test: what is kept
//! is the process's.

use cad_occt::{
    Boolean, Cancel, Curve3, Kind, OcctError, Shape, Tessellation, boolean, fillet_radii,
    forget_faces, freecad_angular, keep_faces, kept_faces, make_faces, prism, sketch_wires,
    tessellate,
};

fn extruded(curves: &[Curve3], by: f64) -> Shape {
    let (wires, _) = sketch_wires(curves).unwrap();
    prism(
        &make_faces(&wires).unwrap().shape,
        [0.0, 0.0, by],
        &Cancel::new(),
    )
    .unwrap()
    .shape
}

/// A plate with so many of a grid's holes through it, its corners round.
fn plate(holes: usize) -> Shape {
    let c = [[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [0.0, 30.0]];
    let sides: Vec<Curve3> = (0..4)
        .map(|i| Curve3 {
            kind: 0,
            start: [c[i][0], c[i][1], 0.0],
            end: [c[(i + 1) % 4][0], c[(i + 1) % 4][1], 0.0],
            ..Default::default()
        })
        .collect();
    let tools: Vec<Shape> = (0..holes)
        .map(|k| {
            let round = Curve3 {
                kind: 1,
                centre: [5.0 + 5.0 * (k % 5) as f64, 5.0 + 5.0 * (k / 5) as f64, -1.0],
                normal: [0.0, 0.0, 1.0],
                x_axis: [1.0, 0.0, 0.0],
                radius: 1.2,
                ..Default::default()
            };
            extruded(&[round], 6.0)
        })
        .collect();
    let refs: Vec<&Shape> = tools.iter().collect();
    let cut = boolean(
        Boolean::Cut,
        &[&extruded(&sides, 3.0)],
        &refs,
        &Cancel::new(),
    )
    .unwrap()
    .shape;
    let edges: Vec<u32> = (1..=4).collect();
    fillet_radii(&cut, &edges, &[0.5; 4], &[0.5; 4], &Cancel::new())
        .unwrap()
        .shape
}

/// The shape's mesh, and how often the meshing asked whether to stop.
fn meshed(shape: &Shape, stop: &Cancel) -> Result<(Tessellation, i64), OcctError> {
    let made = tessellate(shape, 0.02, freecad_angular(0.02), true, stop)?;
    Ok((made, stop.checks()))
}

#[test]
fn a_mesh_with_faces_kept_is_the_mesh_with_none_and_a_stop_leaves_none_half_made() {
    let plates: Vec<Shape> = [7, 8, 12].map(plate).into();
    keep_faces(false);
    let whole: Vec<Tessellation> = plates
        .iter()
        .map(|p| meshed(p, &Cancel::new()).unwrap().0)
        .collect();
    assert_eq!(kept_faces(), 0, "none kept while it is off");

    keep_faces(true);
    forget_faces();
    let (first, asked) = meshed(&plates[0], &Cancel::new()).unwrap();
    assert_eq!(first, whole[0]);
    assert!(kept_faces() > 0);
    let (again, asked_again) = meshed(&plates[0], &Cancel::new()).unwrap();
    assert_eq!(again, whole[0]);
    assert!(
        asked_again < asked,
        "its {} faces were made again: {asked_again} checks, {asked} at first",
        plates[0].count(Kind::Face)
    );
    // a hole more, four more, and back
    for k in [1, 2, 1, 0] {
        assert_eq!(meshed(&plates[k], &Cancel::new()).unwrap().0, whole[k]);
    }

    let mut stopped = 0;
    for at in 1..=asked {
        forget_faces();
        let stop = Cancel::new();
        stop.cancel_after(at);
        match meshed(&plates[0], &stop) {
            Ok((made, _)) => assert_eq!(made, whole[0], "a stop at check {at} of {asked}"),
            Err(e) => {
                assert_eq!(e, OcctError::Cancelled);
                stopped += 1;
            }
        }
        let (after, _) = meshed(&plates[0], &Cancel::new()).unwrap();
        assert_eq!(after, whole[0], "after a stop at check {at} of {asked}");
    }
    assert!(stopped > 0);
    forget_faces();
    assert_eq!(kept_faces(), 0);
}
