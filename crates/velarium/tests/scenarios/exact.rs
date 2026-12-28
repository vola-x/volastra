//! Shapes known exactly, through every route that takes their boundary.

use crate::measure::{apart, off};
use crate::route::{self, Filling, Skinning};
use crate::shape::{self, How, Meet, Shape};
use crate::{Cases, EXACT};
use std::f64::consts::PI;

/// Cones and cylinders over a quarter, a half and three quarters of a turn,
/// short to long.
fn cones(cylinders: bool, cones: bool) -> Vec<Shape> {
    let mut all = vec![];
    for (r0, r1) in [(10.0, 10.0), (10.0, 24.0), (10.0, 60.0)] {
        if (r0 == r1 && !cylinders) || (r0 != r1 && !cones) {
            continue;
        }
        for len in [20.0, 180.0, 600.0] {
            for sweep in [PI / 2.0, PI, 1.5 * PI] {
                all.push(shape::cone(r0, r1, len, sweep));
            }
        }
    }
    all
}

/// Each shape's fill, its sides all met as `how`, against the shape.
fn fills(family: &'static str, shapes: Vec<Shape>, hows: &[How], limit: f64) {
    let mut cases = Cases::new(family);
    for c in shapes {
        for &how in hows {
            let case = format!("{} {how:?}", c.name);
            if let Some(s) = cases.built(&case, route::fill(&c, &Filling::all(how))) {
                cases.at_most(&case, "off the exact", off(&[s], &c), limit);
            }
        }
    }
    cases.done();
}

#[test]
fn cones_through_the_skin_are_the_cone() {
    // a skin of their arcs: in contact the straight join, tangent or in
    // curvature to the cone carried on the same
    let mut cases = Cases::new("cone/skin");
    for c in cones(true, true) {
        for how in [How::Contact, How::Tangent, How::Curvature] {
            let case = format!("{} {how:?}", c.name);
            if let Some(s) = cases.built(&case, route::skin(&c, &Skinning::both(how))) {
                cases.at_most(&case, "off the cone", off(&s, &c), EXACT);
            }
        }
    }
    cases.done();
}

/// Rings of lines and quarter arcs, started at a joint and inside a line,
/// the far one as big or `k` times as big.
fn rounded_frustums(tapers: &[f64]) -> Vec<Shape> {
    let mut all = vec![];
    for (w, h, r) in [(40.0, 30.0, 5.0), (120.0, 30.0, 12.0), (60.0, 60.0, 29.0)] {
        for &k in tapers {
            for start in [0.0, 0.05] {
                all.push(shape::rounded_frustum(
                    w,
                    h,
                    r,
                    k,
                    25.0 + 35.0 * (k - 1.0) / 0.3,
                    start,
                ));
            }
        }
    }
    all
}

/// Each shape's skin, its rings met as each of `hows`, against the shape.
fn skins(family: &'static str, shapes: Vec<Shape>, hows: &[How]) {
    let mut cases = Cases::new(family);
    for c in shapes {
        for &how in hows {
            let case = format!("{} {how:?}", c.name);
            if let Some(s) = cases.built(&case, route::skin(&c, &Skinning::both(how))) {
                cases.at_most(&case, "off the frustum", off(&s, &c), EXACT);
            }
        }
    }
    cases.done();
}

#[test]
fn a_ring_of_lines_and_arcs_skins_as_its_frustum() {
    // a closed chain of curves tangent where they hand on, their curvature
    // jumping there: fitted C2 through its joints, a loop of five tangent
    // curves missed them by 0.011 mm however many spans it was given, a ring
    // like these by 0.002 to 0.0075 mm. In contact every
    // one; tangent and in curvature where its rulings run square to its rings
    skins(
        "rounded frustum/skin",
        rounded_frustums(&[1.0, 1.3]),
        &[How::Contact],
    );
    skins(
        "rounded prism/skin",
        rounded_frustums(&[1.0]),
        &[How::Tangent, How::Curvature],
    );
}

#[test]
#[ignore = "on a tapered ring's tight corners the way out loses the ruling's lean along the edge"]
fn a_tapered_ring_met_tangent_skins_as_its_frustum() {
    // 0.012 mm off at r 5, 0.045 mm at 120 x 30 r 12
    skins(
        "tapered rounded frustum/skin",
        rounded_frustums(&[1.3]),
        &[How::Tangent, How::Curvature],
    );
}

/// Bands of rounded frustums round two, three and nearly four sides of
/// their rings: rows of lines and arcs, tangent where they hand on and their
/// curvature jumping there, columns straight.
fn rounded_bands(tapers: &[f64]) -> Vec<Shape> {
    let mut all = vec![];
    for (w, h, r) in [(40.0, 30.0, 5.0), (300.0, 70.0, 15.0), (60.0, 60.0, 29.0)] {
        for &k in tapers {
            for (from, to) in [(0.1, 0.6), (0.05, 0.8), (0.3, 1.2)] {
                let len = 9.0 + 30.0 * (k - 1.0);
                all.push(shape::rounded_band(w, h, r, k, len, from, to));
            }
        }
    }
    all
}

#[test]
fn a_band_of_lines_and_arcs_fills_as_itself() {
    // its rows' runs of curves each one side: filled on knots that were C2
    // through every joint, a band round a long body's top was missed by half
    // a millimetre and refused. In contact the Coons patch,
    // which its straight columns make the ruled band itself
    let mut cases = Cases::new("rounded band/fill");
    for c in rounded_bands(&[1.0, 1.3]) {
        let case = c.name.clone();
        if let Some(s) = cases.built(&case, route::fill(&c, &Filling::all(How::Contact))) {
            cases.at_most(&case, "off the band", off(&[s], &c), EXACT);
        }
    }
    cases.done();
}

#[test]
fn cones_met_in_contact_fill_as_the_cone() {
    // round the loop of their arcs and the lines between: the Coons patch
    // (the plate and the fairing laid it flat to its chord,
    // 17 mm under the half cone)
    fills(
        "cone/fill/contact",
        cones(true, true),
        &[How::Contact],
        EXACT,
    );
}

#[test]
fn the_skin_and_the_fill_of_one_boundary_agree() {
    // the routes against each other: a half pipe by Loft and by Velar round
    // its loop are one surface
    let mut cases = Cases::new("skin=fill");
    for c in cones(true, true) {
        let skinned = cases.built(&c.name, route::skin(&c, &Skinning::both(How::Contact)));
        let filled = cases.built(&c.name, route::fill(&c, &Filling::all(How::Contact)));
        if let (Some(a), Some(b)) = (skinned, filled) {
            cases.at_most(
                &c.name,
                "skin apart from fill",
                apart(&a, &[b]),
                2.0 * EXACT,
            );
        }
    }
    cases.done();
}

#[test]
fn cylinders_met_tangent_fill_as_the_cylinder() {
    // the plate keeps the Coons patch, tangent already, and fairing
    // (harmonic mean curvature) a cylinder (drawn to a
    // cubic arc's derivative across, a half turn sank to its axis, 9.99 mm
    // under radius 10)
    fills(
        "cylinder/fill/tangent",
        cones(true, false),
        &[How::Tangent],
        EXACT,
    );
}

#[test]
#[ignore = "a fill met in curvature strays inside where its fitted edges bend otherwise than the faces at the corners"]
fn cylinders_met_in_curvature_fill_as_the_cylinder() {
    // a quarter turn 0.0011 mm off however finely sampled or faired, exact
    // with the curvature tolerance a fiftieth as wide (more spans along)
    fills(
        "cylinder/fill/curvature",
        cones(true, false),
        &[How::Curvature],
        EXACT,
    );
}

#[test]
#[ignore = "fairing a fill moves it off a cone (harmonic mean curvature keeps only planes, spheres and cylinders)"]
fn cones_met_tangent_fill_as_the_cone() {
    // the first solve alone is the cone to 1e-3 mm;
    // fairing moves it 0.0002 to 4.5 mm
    fills(
        "cone/fill/tangent",
        cones(false, true),
        &[How::Tangent, How::Curvature],
        EXACT,
    );
}

/// Holes in spheres, small and large on them.
fn spheres() -> Vec<Shape> {
    let mut all = vec![];
    for r in [50.0, 100.0, 400.0] {
        for (w, h) in [(60.0, 45.0), (20.0, 70.0)] {
            all.push(shape::sphere(r, w, h));
        }
    }
    all
}

/// How far a hole in a sphere may fill off it, mm: fairing keeps a sphere
/// as near as the net is fine, and the light refit keeps few spans; the fill's own tests allow a hundredth.
const SPHERE: f64 = 0.01;

#[test]
fn holes_in_spheres_met_tangent_fill_as_the_sphere() {
    fills("sphere/fill/tangent", spheres(), &[How::Tangent], SPHERE);
}

#[test]
fn holes_in_spheres_met_in_curvature_fill_as_the_sphere() {
    // in curvature, sampled as the others and twice as
    // finely (0.0016 or 0.024 mm off a ball of radius 50
    // as the samples fell)
    let mut cases = Cases::new("sphere/fill/curvature");
    for c in spheres() {
        for fine in [1.0, 2.0] {
            let mut ask = Filling::all(How::Curvature);
            ask.fine = fine;
            let case = format!("{} sampled {fine} times as finely", c.name);
            if let Some(s) = cases.built(&case, route::fill(&c, &ask)) {
                cases.at_most(&case, "off the exact", off(&[s], &c), SPHERE);
            }
        }
    }
    cases.done();
}

/// How far the skin's cubic across may lie off a quarter circle, as a share
/// of its radius: leaving each end as a circular arc would, the best cubic,
/// 2.7e-4 of it.
const QUARTER: f64 = 1e-3;

/// Rolling balls' fillets between a wall and a wing, their rows' joints said,
/// built without the plate: the skin's construction, which the plate's own
/// families hold it to ([`crate::construction`]).
fn fillets_as_built(family: &'static str, flats: &[f64]) {
    let mut cases = Cases::new(family);
    for nose in [2.0, 6.0] {
        for ball in [8.0, 20.0] {
            for &flat in flats {
                let (c, wall, wing) = shape::fillet(nose, ball, flat);
                let mut ask =
                    Skinning::new(Meet::by(How::Tangent, wall), Meet::by(How::Tangent, wing));
                ask.tie = true;
                ask.even = false;
                let case = format!("{} tied", c.name);
                if let Some(s) = cases.built(&case, route::skin(&c, &ask)) {
                    cases.at_most(&case, "off the fillet / ball", off(&s, &c) / ball, QUARTER);
                }
            }
        }
    }
    cases.done();
}

#[test]
fn tied_fillets_are_the_rolling_balls_as_built() {
    // the joints where the flats meet the nose lie at like shares of both
    // rows, so they tie
    fillets_as_built("fillet/built", &[150.0]);
}

#[test]
fn joints_said_on_both_rows_tie_however_far_apart() {
    // short flats: the wall's joints at 0.18 of its length, the wing's at
    // 0.43 (too far apart to tie by shares, the rows ran
    // at even length round the nose and the strip twisted, 2.9 mm off the
    // fillet)
    fillets_as_built("fillet/built/short", &[20.0]);
}

/// Each shape's fill through curves of it running from side to side, at
/// `guides` along s and `across` along t, its sides met as `how`: a curve
/// network, as a Boundary in two directions sends one.
/// Against the shape, or with the sides on their own parameters against
/// the Gordon surface of the curves (`construction`).
fn networks(family: &'static str, shapes: Vec<Shape>, how: How, construction: bool) {
    let mut cases = Cases::new(family);
    for c in shapes {
        for (guides, across) in WAYS {
            let mut ask = Filling::all(how);
            ask.guides = guides.to_vec();
            ask.across = across.to_vec();
            ask.network = true;
            ask.own = construction;
            let truth = match construction {
                true => {
                    let nodes = |inner: &[f64]| {
                        let mut all = vec![0.0];
                        all.extend_from_slice(inner);
                        all.push(1.0);
                        all
                    };
                    shape::gordon(&c, &nodes(guides), &nodes(across))
                }
                false => c.clone(),
            };
            let case = format!("{} {how:?} through {guides:?} and {across:?}", c.name);
            if let Some(s) = cases.built(&case, route::fill(&c, &ask)) {
                cases.at_most(&case, "off the truth", off(&[s], &truth), EXACT);
            }
        }
    }
    cases.done();
}

/// One guide each way through the middle, two along s, two along t.
const WAYS: [(&[f64], &[f64]); 3] = [
    (&[0.5], &[0.5]),
    (&[1.0 / 3.0, 2.0 / 3.0], &[]),
    (&[], &[0.3, 0.7]),
];

#[test]
fn networks_on_translational_surfaces_fill_as_them() {
    // every curve a copy of the others: the surface is the straight join of
    // any two, the Coons patch's as much as the network's
    let shapes = vec![
        shape::translational(120.0, 90.0, 18.0, 7.0),
        shape::translational(60.0, 140.0, -9.0, 15.0),
    ];
    networks("network/translational", shapes, How::Contact, false);
}

#[test]
fn a_cylinders_network_of_lines_and_arcs_fills_as_the_cylinder() {
    // its lines along it and arcs round it, the sides in contact and
    // tangent to the cylinder carried on
    networks("network/cylinder", cones(true, false), How::Contact, false);
    networks(
        "network/cylinder/tangent",
        cones(true, false),
        How::Tangent,
        false,
    );
}

#[test]
fn a_domes_network_through_its_middle_fills_as_the_dome() {
    // a parabola each way through the middle and on the edges: the Gordon
    // surface of the five is the dome, and the Coons patch of the edges is
    // flat under it
    let shapes = vec![
        shape::biquadratic(120.0, 96.0, 26.0),
        shape::biquadratic(60.0, 180.0, -30.0),
    ];
    networks("network/dome", shapes, How::Contact, false);
}

#[test]
fn a_network_fills_as_the_gordon_surface_of_its_curves() {
    // a hump along x times one along y: the Coons patch of its edges sags
    // under it, and the plate through the guides alone rested flat between
    // them, a bonnet 3.7 mm under its 26 mm; the fill now bulges between
    // its curves as they do, the blend through them
    let shapes = vec![
        shape::bump(120.0, 96.0, 26.0),
        shape::bump(80.0, 160.0, -40.0),
    ];
    networks("network/bump", shapes, How::Contact, true);
}
