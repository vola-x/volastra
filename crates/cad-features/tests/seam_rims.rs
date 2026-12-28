//! A rim a seam splits is drawn as one edge (the mesh's
//! `hide_seams`), on generated shapes: the view lights and picks it whole, as
//! it does the same rim away from the seam.

use cad_features::mesh;
use cad_occt::{Boolean, Cancel, Shape, boolean, refine, rotation_matrix, solids::moved};
use cad_topo::NamedShape;

/// A revolve of a shallow arc, a cylinder, both with their seams on +X, and a
/// capsule sunk into their sides there (`cad-occt/tests/booleans.rs`).
const GROOVE_ACROSS_SEAM: &str =
    include_str!("../../cad-occt/tests/fixtures/groove-across-seam.brep");

fn cut_at(solid: &Shape, tool: &Shape, degrees: f64) -> NamedShape {
    let turn = rotation_matrix([0.0; 3], [0.0, 0.0, 1.0], degrees.to_radians()).unwrap();
    let tool = moved(tool, turn).unwrap();
    let cut = boolean(Boolean::Cut, &[solid], &[&tool], &Cancel::new())
        .unwrap()
        .shape;
    NamedShape::roots(1, refine(&cut).unwrap().shape).unwrap()
}

/// Each edge drawn, as its points.
fn drawn(m: &cad_features::BodyMesh) -> Vec<Vec<[f32; 3]>> {
    let mut at = 0;
    let mut out = vec![];
    for &count in &m.edge_points {
        let n = count as usize;
        if n > 0 {
            out.push(
                m.edge_positions[at * 3..(at + n) * 3]
                    .chunks_exact(3)
                    .map(|p| [p[0], p[1], p[2]])
                    .collect(),
            );
        }
        at += n;
    }
    out
}

fn length(line: &[[f32; 3]]) -> f64 {
    line.windows(2)
        .map(|w| {
            (0..3)
                .map(|k| f64::from(w[0][k] - w[1][k]).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .sum()
}

#[test]
fn a_rim_a_seam_splits_is_drawn_as_it_is_elsewhere() {
    let parts = Shape::from_brep_text(GROOVE_ACROSS_SEAM)
        .unwrap()
        .children()
        .unwrap();
    let tool = &parts[2];
    for solid in [&parts[0], &parts[1]] {
        let far = mesh(&cut_at(solid, tool, 40.0), 0.05, &Cancel::new()).unwrap();
        let far = drawn(&far);
        let mut far_lengths: Vec<f64> = far.iter().map(|l| length(l)).collect();
        far_lengths.sort_by(f64::total_cmp);
        for degrees in [0.0, 2.0, -5.0] {
            let m = mesh(&cut_at(solid, tool, degrees), 0.05, &Cancel::new()).unwrap();
            assert_eq!(
                m.edge_positions.len(),
                m.edge_points.iter().map(|&c| c as usize * 3).sum::<usize>(),
                "{degrees}: the counts say where the points are"
            );
            let lines = drawn(&m);
            assert_eq!(lines.len(), far.len(), "{degrees}: as many edges drawn");
            let mut lengths: Vec<f64> = lines.iter().map(|l| length(l)).collect();
            lengths.sort_by(f64::total_cmp);
            for (got, want) in lengths.iter().zip(&far_lengths) {
                assert!(
                    (got - want).abs() < 0.01 * want,
                    "{degrees}: an edge {got} long where it is {want} elsewhere"
                );
            }
        }
    }
}

/// A vertex there only because a seam must end somewhere is no
/// point to pick: it has no place in the mesh, where a corner of the groove
/// keeps its own.
#[test]
fn a_vertex_there_for_a_seam_has_no_point_to_pick() {
    let parts = Shape::from_brep_text(GROOVE_ACROSS_SEAM)
        .unwrap()
        .children()
        .unwrap();
    let (cylinder, capsule) = (&parts[1], &parts[2]);
    // the seam's own ends on the cylinder's rims, clear of the groove
    let clear = cut_at(cylinder, capsule, 90.0);
    let m = mesh(&clear, 0.05, &Cancel::new()).unwrap();
    let hidden = m
        .vertex_positions
        .chunks_exact(3)
        .filter(|p| p[0].is_nan())
        .count();
    let kept = m.vertex_positions.chunks_exact(3).count() - hidden;
    assert!(hidden >= 2, "the seam's ends on two rims: {hidden}");
    assert!(
        kept > 0,
        "the groove's own vertices stay: {kept} of {hidden}"
    );
    // those with no point are exactly those the rule says
    let seams = cad_occt::sketch::seam_edges(&clear.shape).unwrap();
    let reads_as = cad_occt::sketch::seam_split_edges(&clear.shape).unwrap();
    let said = cad_features::seam_vertices(&clear.topology, &seams, &reads_as);
    assert_eq!(said.len(), hidden);
}
