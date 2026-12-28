//! Every kind of surface and of curve OCCT has, as faces and edges (`surf_*`,
//! `curve_*`) meshed at a coarse, the app's and a fine tolerance (a micron only on
//! a small round, never on a torus or a sphere: millions of triangles), and held to
//! what a mesh of that surface is (`mesh_checks`): its area, its volume, the
//! distance of its triangles from the surface.

use cad_baselines::mesh::{MeshCase, cases};
use cad_baselines::mesh_checks::*;
use std::collections::BTreeSet;

/// How far OCCT's mesher keeps these from the surface, in tolerances, where
/// that is more than the rest (the offset of a cone's and a ruled surface's
/// meshes are 5.1 and 2.3 tolerances out at their finest).
fn checks(c: &MeshCase) -> Checks {
    let mut k = Checks::default();
    match c.name.as_str() {
        "surf_offset_cone" => k.deviation = 6.0,
        "surf_ruled" => k.deviation = 3.0,
        _ => {}
    }
    k
}

const ANALYTIC: &[&str] = &[
    "surf_cyl_patch",
    "surf_cyl_shifted_u",
    "surf_cyl_across_seam",
    "surf_cyl_thin",
    "surf_cyl_wide",
    "surf_cyl_slanted",
    "surf_cone_frustum",
    "surf_cone_flat",
    "surf_cone_thin",
    "surf_cone_patch",
    "surf_sphere_cap",
    "surf_sphere_octant",
    "surf_sphere_band",
    "surf_hemisphere",
    "surf_torus_quarter",
    "surf_torus_half_tube",
    "surf_torus_patch",
    "surf_plane_curved",
];
const SPLINES: &[&str] = &[
    "surf_bezier_bicubic",
    "surf_bezier_rational",
    "surf_bezier_bilinear",
    "surf_bezier_deg5x3",
    "surf_bspline_periodic",
    "surf_bspline_deg7",
    "surf_bspline_of_sphere",
    "surf_bspline_of_cylinder",
    "surf_bspline_of_cone",
    "surf_bspline_of_torus",
    "surf_bspline_crease",
    "surf_bspline_bump",
    "surf_bspline_many_spans",
];
const SWEPT: &[&str] = &[
    "surf_rev_line",
    "surf_rev_circle",
    "surf_rev_ellipse",
    "surf_rev_ellipsoid",
    "surf_rev_bezier_partial",
    "surf_ext_circle",
    "surf_ext_ellipse",
    "surf_ext_line",
    "surf_ext_parabola",
    "surf_ext_bezier",
];
const OFFSET_AND_TRIMMED: &[&str] = &[
    "surf_offset_cylinder",
    "surf_offset_cone",
    "surf_offset_sphere",
    "surf_offset_torus",
    "surf_offset_plane",
    "surf_offset_revolution",
    "surf_offset_extrusion",
    "surf_trimmed_sphere",
    "surf_trimmed_cone",
    "surf_trimmed_torus",
    "surf_trimmed_cylinder",
    "surf_trimmed_plane",
];
const MODELLED_AND_CURVES: &[&str] = &[
    "surf_loft_circle_square",
    "surf_ruled",
    "surf_filled",
    "surf_pipe_helix",
    "curve_each_kind_free",
    "curve_offset_free",
    "curve_polyline_wire",
    "curve_closed_circle_free",
    "curve_helix_wire",
    "curve_conic_face",
];

fn run(names: &[&str]) {
    let problems = check_named("surf", names, checks);
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// Every surface of each group, face by face: one thread and
/// sixteen, meshed after other tolerances, normals, counts, area, volume and
/// the distance from the surface. The planes, cylinders, cones, spheres and
/// tori, whole and in patches, with the seam crossed and parameters out past
/// a turn.
#[test]
fn analytic_surfaces_mesh_the_same_on_any_thread_count() {
    run(ANALYTIC);
}

/// Bezier and B-spline surfaces: rational, periodic, of high degree, with a
/// crease, with one bump, of many spans, and the analytic ones as B-splines.
#[test]
fn bezier_and_bspline_surfaces_mesh_the_same_on_any_thread_count() {
    run(SPLINES);
}

/// Surfaces of revolution and of extrusion: of a line, a circle, an ellipse,
/// a Bezier curve and a parabola.
#[test]
fn surfaces_of_revolution_and_extrusion_mesh_the_same_on_any_thread_count() {
    run(SWEPT);
}

/// Offsets of every analytic and swept surface, and rectangular trimmed ones.
#[test]
fn offset_and_trimmed_surfaces_mesh_the_same_on_any_thread_count() {
    run(OFFSET_AND_TRIMMED);
}

/// Lofts, ruled and plate surfaces, a pipe along a helix, and every kind of
/// curve as a free edge or the edge of a face.
#[test]
fn lofts_pipes_and_every_kind_of_curve_mesh_the_same_on_any_thread_count() {
    run(MODELLED_AND_CURVES);
}

/// No recorded surface case is left out of the groups above.
#[test]
fn every_recorded_surface_case_is_in_a_group() {
    let mut named: Vec<&str> = [
        ANALYTIC,
        SPLINES,
        SWEPT,
        OFFSET_AND_TRIMMED,
        MODELLED_AND_CURVES,
    ]
    .concat();
    named.sort();
    let mut recorded: Vec<&str> = family("surf").iter().map(|c| c.name.as_str()).collect();
    recorded.sort();
    assert_eq!(named, recorded);
}

/// The cases have every kind of surface and of curve OCCT has (the
/// kinds `describe` numbers, `FaceInfo::surface` and `EdgeInfo::curve`), so
/// a kind lost from it, or one that OCCT turns into another when the case is
/// built (an offset of a plane is a plane, a trimmed sphere is a sphere to
/// its adaptor), cannot pass unseen.
#[test]
fn the_cases_faces_and_edges_are_of_every_kind_occt_has() {
    let mut surfaces = BTreeSet::new();
    let mut curves = BTreeSet::new();
    for c in cases() {
        let t = c.shape().describe().unwrap();
        surfaces.extend(t.faces.iter().map(|f| f.surface));
        curves.extend(t.edges.iter().map(|e| e.curve));
    }
    // plane, cylinder, cone, sphere, torus, Bezier, B-spline, revolution,
    // extrusion, offset (10, "other", is what no OCCT constructor makes)
    for kind in 0..=9u8 {
        assert!(
            surfaces.contains(&kind),
            "no face of surface kind {kind}: {surfaces:?}"
        );
    }
    // line, circle, ellipse, hyperbola, parabola, Bezier, B-spline, offset
    for kind in 0..=7u8 {
        assert!(
            curves.contains(&kind),
            "no edge of curve kind {kind}: {curves:?}"
        );
    }
}

/// An analytic surface (a plane, a cylinder, a cone, a sphere, a torus)
/// meshes finer as the tolerance falls, never coarser. (The free-form and
/// swept ones need not: OCCT meshes an extrusion of an ellipse with ten times
/// the triangles at 1 mm than at 0.05.)
#[test]
fn an_analytic_face_gets_no_coarser_as_the_tolerance_gets_finer() {
    let mut checked = 0;
    for c in family("surf") {
        let t = c.shape().describe().unwrap();
        if t.faces.iter().any(|f| f.surface > 4) {
            continue;
        }
        let shape = c.shape();
        let mut counts: Vec<(f64, usize)> = (c.deflections.iter())
            .map(|&d| (d, triangles(&shape, d)))
            .collect();
        counts.sort_by(|a, b| b.0.total_cmp(&a.0));
        for w in counts.windows(2) {
            assert!(w[1].1 >= w[0].1, "{}: {counts:?}", c.name);
        }
        checked += 1;
    }
    assert!(checked >= 20, "only {checked} analytic cases");
    // and the free ones are what they are
    let bumpy: Vec<&str> = family("surf")
        .into_iter()
        .filter(|c| {
            let shape = c.shape();
            let counts: Vec<usize> = c
                .deflections
                .iter()
                .map(|&d| triangles(&shape, d))
                .collect();
            counts.windows(2).any(|w| w[1] < w[0])
        })
        .map(|c| c.name.as_str())
        .collect();
    assert!(
        !bumpy.is_empty(),
        "the non-monotonic cases the doc above says exist"
    );
    for name in &bumpy {
        let c = case(name);
        let t = c.shape().describe().unwrap();
        assert!(
            t.faces.iter().any(|f| f.surface > 4),
            "{name}: an analytic face meshed coarser at a finer tolerance"
        );
    }
}

/// A closed free edge: its polyline closes on itself, has more points as the
/// tolerance falls, and lies on the circle (r = 7); the box is the polygon's.
#[test]
fn a_circle_alone_is_a_closed_polyline_and_a_box() {
    let c = case("curve_closed_circle_free");
    let shape = c.shape();
    let mut last = 0;
    for d in [1.0, 0.05, 0.001] {
        let t = mesh_on(8, &shape, d).unwrap();
        assert_eq!(t.edge_points.len(), 1, "{d}");
        let n = t.edge_points[0] as usize;
        assert!(n > last, "{d}: {n} points after {last}");
        last = n;
        let p = |k: usize| {
            [
                t.edge_positions[3 * k] as f64,
                t.edge_positions[3 * k + 1] as f64,
                t.edge_positions[3 * k + 2] as f64,
            ]
        };
        let apart = ((p(0)[0] - p(n - 1)[0]).powi(2) + (p(0)[1] - p(n - 1)[1]).powi(2)).sqrt();
        assert!(
            apart < 1e-6,
            "{d}: the polyline closes on itself (ends {apart} apart)"
        );
        for k in 0..n {
            let r = (p(k)[0].powi(2) + p(k)[1].powi(2)).sqrt();
            assert!((r - 7.0).abs() < 1e-5, "{d}: point {k} at radius {r}");
            assert_eq!(p(k)[2], 0.0);
        }
        // no face: the box is the polygon's, inside the circle's own
        let [lo, hi] = t.bbox.expect("a box");
        assert!(
            lo[0] >= -7.0 && hi[0] <= 7.0 && lo[0] < -6.9 && hi[0] > 6.9,
            "{d}: {lo:?} {hi:?}"
        );
        assert!(
            t.positions.is_empty() && t.vertex_positions.len() == 3,
            "{d}: one vertex, no triangle"
        );
    }
}

/// What the app wants of an edge drawn as a polyline: no chord's middle
/// further from the curve than one and a half times the tolerance asked.
/// OCCT alone (`GCPnts_UniformDeflection`) leaves a B-spline seam of a stretched
/// sphere as three chords four millimetres off at a tolerance of 0.01, and a long
/// spline as chords fifteen tolerances off; the engine halves each that strays.
#[test]
fn an_edges_polyline_keeps_to_the_deflection_asked() {
    use cad_occt::Kind;
    use rayon::prelude::*;
    let rows: Vec<String> = cases()
        .par_iter()
        .filter(|c| c.name != "place_far")
        .flat_map(|c| {
            let shape = c.shape();
            let mut out = vec![];
            for &d in c.deflections.iter().filter(|&&d| d >= 1e-4) {
                let t = mesh_on(8, &shape, d).unwrap();
                let mut at = 0usize;
                for (i, &n) in t.edge_points.iter().enumerate() {
                    let p = |k: usize| {
                        let j = at + k;
                        [
                            t.edge_positions[3 * j] as f64,
                            t.edge_positions[3 * j + 1] as f64,
                            t.edge_positions[3 * j + 2] as f64,
                        ]
                    };
                    let points: Vec<[f64; 3]> = (0..n as usize).map(p).collect();
                    at += n as usize;
                    if points.len() < 2 {
                        continue;
                    }
                    let middles: Vec<[f64; 3]> = points
                        .windows(2)
                        .map(|w| {
                            [
                                (w[0][0] + w[1][0]) / 2.0,
                                (w[0][1] + w[1][1]) / 2.0,
                                (w[0][2] + w[1][2]) / 2.0,
                            ]
                        })
                        .step_by((points.len() / 30).max(1))
                        .collect();
                    let edge = shape.sub_shape(Kind::Edge, i as u32 + 1).unwrap();
                    let worst = edge
                        .distances_of(&middles)
                        .unwrap()
                        .into_iter()
                        .fold(0.0, f64::max);
                    if worst > 1.5 * d + 1e-6 {
                        out.push(format!(
                            "{} edge {} at {}: {:.1} tolerances",
                            c.name,
                            i + 1,
                            d,
                            worst / d
                        ));
                    }
                }
            }
            out
        })
        .collect();
    assert!(
        rows.is_empty(),
        "{} polylines stray:\n{}",
        rows.len(),
        rows.join("\n")
    );
}
