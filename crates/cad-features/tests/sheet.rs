//! Sheet metal, held to closed forms: FreeCAD's core
//! has no sheet metal to record results from, and the maths is the stricter
//! judge. 1e-6 mm on straight geometry is no need
//! of metal's: anything larger there is a bug.

mod common;
use cad_core::sheet_metal::BendRule;
use cad_features::{
    BaseFlange, Bodies, Body, Chamfer, Combine, CombineOp, Cut, CutMode, Cx, Draft, Extrude,
    Fillet, Flat, Merge, Mirror, MirrorOf, Operation, Pick, Profile, SheetSide, Shell, Unfold,
    add_tool, base_flange, chamfer, combine, cut, draft, fillet, mirror, shell, unfold,
};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, Kind};
use common::*;
use std::f64::consts::{FRAC_PI_2, PI};

const EXACT: f64 = 1e-6;

type Geo = (cad_protocol::sketch::Geometry, bool);

struct Spec {
    side: SheetSide,
    t: f64,
    r: f64,
    k: f64,
    depth: f64,
}

const SPEC: Spec = Spec {
    side: SheetSide::One,
    t: 2.0,
    r: 3.0,
    k: 0.4,
    depth: 30.0,
};

fn flange(geos: Vec<Geo>, s: &Spec) -> Result<Bodies, BuildError> {
    let sk = sketch_on(XY, geos);
    let w = wires(1000, &sk);
    base_flange(
        1,
        &BaseFlange {
            profile: Profile::Sketch(ObjectId(1000)),
            thickness: s.t,
            radius: s.r,
            rule: BendRule::K(s.k),
            side: s.side,
            depth: s.depth,
            mid_depth: false,
        },
        &XY,
        &w,
        &Cancel::new(),
    )
}

fn chain(points: &[[f64; 2]]) -> Vec<Geo> {
    points.windows(2).map(|w| line(w[0], w[1])).collect()
}

fn body(b: &Bodies) -> &Body {
    b.iter().next().expect("a body")
}

fn flat_of(b: &Body) -> Flat {
    match unfold(b, &|_| None, &Cancel::new()) {
        Ok(f) => f,
        Err(e) => panic!("it should unfold: {e}"),
    }
}

fn refused(b: &Body) -> String {
    match unfold(b, &|_| None, &Cancel::new()) {
        Ok(_) => panic!("it should not unfold"),
        Err(Unfold::Refused { message, .. }) => message.english(),
        Err(Unfold::Cancelled) => panic!("cancelled"),
    }
}

fn extent(f: &Flat) -> ([f64; 3], [f64; 3]) {
    let m = f.shape.shape.mass_properties().expect("mass");
    (m.low, m.high)
}

/// How long the flat is along x, how thick and how deep, when the root panel lies
/// along x: the flat lies level with the Top plane, so it is thick
/// along z and deep along y.
fn size(f: &Flat) -> [f64; 3] {
    let (lo, hi) = extent(f);
    [hi[0] - lo[0], hi[2] - lo[2], hi[1] - lo[1]]
}

fn assert_close(what: &str, got: f64, want: f64, tol: f64) {
    assert!(
        (got - want).abs() <= tol,
        "{what}: got {got}, want {want} (off by {})",
        got - want
    );
}

fn cylinders(s: &cad_topo::NamedShape) -> Vec<f64> {
    s.topology
        .faces
        .iter()
        .filter(|f| f.surface == 1)
        .map(|f| f.radius)
        .collect()
}

/// An L turning left by `deg`: legs `a` then `b` from its corner.
fn bent_left(a: f64, b: f64, deg: f64) -> Vec<Geo> {
    let th = deg.to_radians();
    chain(&[[0.0, 0.0], [a, 0.0], [a + b * th.cos(), b * th.sin()]])
}

fn bent_right(a: f64, b: f64, deg: f64) -> Vec<Geo> {
    let th = deg.to_radians();
    chain(&[[0.0, 0.0], [a, 0.0], [a + b * th.cos(), -b * th.sin()]])
}

fn ba(deg: f64, r: f64, k: f64, t: f64) -> f64 {
    deg.to_radians() * (r + k * t)
}

// ---- Base Flange ----

#[test]
fn a_closed_profile_is_a_plate() {
    let b = flange(rect(0.0, 0.0, 100.0, 50.0), &SPEC).unwrap();
    let body = body(&b);
    assert_close("volume", volume_of(body), 100.0 * 50.0 * 2.0, EXACT);
    let sheet = body.sheet.as_ref().expect("a sheet");
    assert_eq!(sheet.thickness, 2.0);
    assert!(sheet.bends.is_empty());
    assert!(valid(&b));
}

#[test]
fn a_plate_takes_its_thickness_either_way_and_half_each() {
    for (side, low, high) in [
        (SheetSide::One, 0.0, 2.0),
        (SheetSide::Two, -2.0, 0.0),
        (SheetSide::Mid, -1.0, 1.0),
    ] {
        let s = Spec { side, ..SPEC };
        let b = flange(rect(0.0, 0.0, 10.0, 10.0), &s).unwrap();
        let (lo, hi) = bounds(&b);
        assert_close("low", lo[2], low, EXACT);
        assert_close("high", hi[2], high, EXACT);
    }
}

#[test]
fn a_plate_with_a_hole_keeps_it() {
    let mut g = rect(0.0, 0.0, 40.0, 40.0);
    g.push(circle([20.0, 20.0], 5.0));
    let b = flange(g, &SPEC).unwrap();
    assert_close(
        "volume",
        volume_of(body(&b)),
        (1600.0 - PI * 25.0) * 2.0,
        1e-5,
    );
}

#[test]
fn an_open_profile_is_panels_and_true_cylinders() {
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    let body = body(&b);
    assert!(valid(&b));
    // the bend's two faces, each truly a cylinder at its radius
    let mut radii = cylinders(&body.shape);
    radii.sort_by(f64::total_cmp);
    assert_eq!(radii.len(), 2);
    assert_close("inner", radii[0], 3.0, EXACT);
    assert_close("outer", radii[1], 5.0, EXACT);
    // legs less their setbacks, and the bend zone
    let legs = (60.0 - 5.0) + (40.0 - 5.0);
    let zone = FRAC_PI_2 / 2.0 * (25.0 - 9.0);
    assert_close("volume", volume_of(body), (legs * 2.0 + zone) * 30.0, 1e-5);
    let sheet = body.sheet.as_ref().expect("a sheet");
    assert_eq!(sheet.bends.len(), 1);
    assert_close("radius", sheet.bends[0].radius, 3.0, EXACT);
    assert_close("angle", sheet.bends[0].angle, 90.0, 1e-9);
    // its axis is at the centre: 5 back from the corner, 5 up from the outer
    let o = sheet.bends[0].origin;
    assert_close("x", o[0], 55.0, EXACT);
    assert_close("y", o[1], 5.0, EXACT);
}

#[test]
fn a_rebuild_makes_the_same_bends() {
    let a = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    assert_eq!(body(&a).sheet, body(&b).sheet);
}

#[test]
fn collinear_lines_are_one_panel() {
    let b = flange(
        chain(&[[0.0, 0.0], [30.0, 0.0], [60.0, 0.0], [60.0, 40.0]]),
        &SPEC,
    )
    .unwrap();
    assert_eq!(body(&b).sheet.as_ref().unwrap().bends.len(), 1);
}

#[test]
fn what_it_cannot_build_it_says() {
    let cases: Vec<(Vec<Geo>, Spec, &str)> = vec![
        (
            rect(0.0, 0.0, 10.0, 10.0),
            Spec { t: 0.0, ..SPEC },
            "thickness",
        ),
        (
            rect(0.0, 0.0, 10.0, 10.0),
            Spec { r: 0.0, ..SPEC },
            "radius",
        ),
        (
            rect(0.0, 0.0, 10.0, 10.0),
            Spec { k: 1.5, ..SPEC },
            "K-factor",
        ),
        (
            chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]),
            Spec { depth: 0.0, ..SPEC },
            "depth",
        ),
        // a leg shorter than the setbacks at its ends
        (
            chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 4.0], [0.0, 4.0]]),
            SPEC,
            "too short",
        ),
        // it turns back on itself
        (
            chain(&[[0.0, 0.0], [60.0, 0.0], [10.0, 0.0]]),
            SPEC,
            "folds back",
        ),
    ];
    for (geos, spec, word) in cases {
        let e = flange(geos, &spec).expect_err(word);
        assert!(
            e.message.contains(word),
            "wanted {word:?} in {:?}",
            e.message
        );
    }
}

#[test]
fn a_branched_or_split_profile_is_refused() {
    let mut y = chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]);
    y.push(line([60.0, 0.0], [90.0, 0.0]));
    assert!(flange(y, &SPEC).unwrap_err().message.contains("branches"));
    let mut two = chain(&[[0.0, 0.0], [60.0, 0.0]]);
    two.push(line([0.0, 20.0], [60.0, 20.0]));
    assert!(flange(two, &SPEC).unwrap_err().message.contains("several"));
}

#[test]
fn an_arc_must_meet_tangent_and_leave_room() {
    // an arc meeting a line at a corner
    let mut g = chain(&[[0.0, 0.0], [40.0, 0.0]]);
    g.push(arc([40.0, 20.0], 20.0, 0.0, FRAC_PI_2));
    g.push(line([40.0, 40.0], [40.0, 0.0]));
    assert!(flange(g, &SPEC).is_err());
    // tighter than the thickness allows
    let mut tight = chain(&[[0.0, 0.0], [40.0, 0.0]]);
    tight.push(arc([40.0, 1.0], 1.0, -FRAC_PI_2, 0.0));
    tight.push(line([41.0, 1.0], [41.0, 40.0]));
    assert!(
        flange(tight, &SPEC)
            .unwrap_err()
            .message
            .contains("too small for the thickness")
    );
}

// ---- The flat: lengths ----

#[test]
fn a_right_angle_lies_flat_at_its_closed_form() {
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    let f = flat_of(body(&b));
    let want = 55.0 + ba(90.0, 3.0, 0.4, 2.0) + 35.0;
    let [x, y, z] = size(&f);
    assert_close("length", x, want, EXACT);
    assert_close("thickness", y, 2.0, EXACT);
    assert_close("depth", z, 30.0, EXACT);
    assert_close(
        "volume",
        f.shape.shape.volume().unwrap(),
        want * 2.0 * 30.0,
        1e-4,
    );
    // a box split only where the bend meets its panels, so each face
    // can name its feature: each long side three faces, panel, bend and panel, and its ends
    assert_eq!(
        f.shape.faces.len(),
        4 * 3 + 2,
        "a box split at the bend's lines"
    );
    assert!(
        f.shape.topology.faces.iter().all(|x| x.surface == 0),
        "all flat"
    );
    assert!(f.shape.shape.is_valid().unwrap());
}

/// No panel of an L standing on the Top plane lies level: its flat turns about the
/// root panel's centre until it does, and goes down onto the Top plane.
#[test]
fn a_flat_with_no_level_panel_turns_level_onto_the_top_plane() {
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    let f = flat_of(body(&b));
    let (lo, hi) = extent(&f);
    assert_close("starts where it was", lo[0], 0.0, EXACT);
    assert_close("level: thick along z", hi[2] - lo[2], 2.0, EXACT);
    assert_close("deep along y", hi[1] - lo[1], 30.0, EXACT);
    assert_close("on the Top plane", lo[2], 0.0, EXACT);
}

/// A sweep of angle, r/t, K and thickness.
#[test]
fn every_angle_radius_k_and_thickness_comes_to_its_closed_form() {
    let mut checked = 0;
    for deg in [
        15.0f64, 30.0, 45.0, 60.0, 89.0, 90.0, 91.0, 120.0, 135.0, 150.0, 175.0,
    ] {
        for t in [0.5, 1.0, 2.0, 6.0] {
            for r_over_t in [0.25, 1.0, 3.0, 10.0] {
                for k in [0.25, 0.4, 0.5] {
                    let r = r_over_t * t;
                    let tan = (deg.to_radians() / 2.0).tan();
                    // legs longer than the largest setback, however sharp
                    let leg = 2.0 * (r + t) * tan + 100.0;
                    for (side, geos, setback) in [
                        // the sketch on the outer face
                        (SheetSide::One, bent_left(leg, leg, deg), (r + t) * tan),
                        // the sketch on the inner face
                        (SheetSide::Two, bent_left(leg, leg, deg), r * tan),
                        // the sketch on the inner face, turning the other way
                        (SheetSide::One, bent_right(leg, leg, deg), r * tan),
                        // the sketch on the middle
                        (
                            SheetSide::Mid,
                            bent_right(leg, leg, deg),
                            (r + t / 2.0) * tan,
                        ),
                    ] {
                        let b = flange(
                            geos,
                            &Spec {
                                side,
                                t,
                                r,
                                k,
                                depth: 25.0,
                            },
                        )
                        .unwrap_or_else(|e| panic!("{deg} {t} {r} {k}: {}", e.message));
                        let f = flat_of(body(&b));
                        let want = 2.0 * leg - 2.0 * setback + ba(deg, r, k, t);
                        let [x, y, z] = size(&f);
                        let what = format!("{deg} deg, t {t}, r {r}, K {k}, {side:?}");
                        assert_close(&what, x, want, EXACT);
                        assert_close(&what, y, t, EXACT);
                        assert_close(&what, z, 25.0, EXACT);
                        checked += 1;
                    }
                }
            }
        }
    }
    assert_eq!(checked, 11 * 4 * 4 * 3 * 4);
}

#[test]
fn up_and_down_bends_alternate() {
    // a Z: left then right
    let b = flange(
        chain(&[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [90.0, 30.0]]),
        &SPEC,
    )
    .unwrap();
    let f = flat_of(body(&b));
    // the sketch on the right-hand face: outer at the first, inner at the second
    let want = (40.0 - 5.0)
        + ba(90.0, 3.0, 0.4, 2.0)
        + (30.0 - 5.0 - 3.0)
        + ba(90.0, 3.0, 0.4, 2.0)
        + (50.0 - 3.0);
    assert_close("length", size(&f)[0], want, EXACT);
    assert_eq!(f.bends.len(), 2);
    assert_ne!(f.bends[0].up, f.bends[1].up, "one up, one down");
}

#[test]
fn a_hat_section_lies_flat() {
    // up, over, down, out: four bends alternating
    let b = flange(
        chain(&[
            [0.0, 0.0],
            [30.0, 0.0],
            [30.0, 40.0],
            [80.0, 40.0],
            [80.0, 0.0],
            [110.0, 0.0],
        ]),
        &Spec {
            side: SheetSide::Mid,
            ..SPEC
        },
    )
    .unwrap();
    let f = flat_of(body(&b));
    // the sketch on the middle: every setback (r + t/2) = 4
    let want = 30.0 + 40.0 + 50.0 + 40.0 + 30.0 - 4.0 * 8.0 + 4.0 * ba(90.0, 3.0, 0.4, 2.0);
    assert_close("length", size(&f)[0], want, EXACT);
    assert_eq!(f.bends.len(), 4);
    // split at each bend's two lines: each long side nine faces, and its two ends
    assert_eq!(f.shape.faces.len(), 4 * 9 + 2);
}

#[test]
fn a_channel_folded_nearly_shut_lies_flat() {
    let b = flange(
        chain(&[[0.0, 0.0], [50.0, 0.0], [50.0, 40.0], [10.0, 40.0]]),
        &SPEC,
    )
    .unwrap();
    let want = 45.0 + ba(90.0, 3.0, 0.4, 2.0) + 30.0 + ba(90.0, 3.0, 0.4, 2.0) + 35.0;
    assert_close("length", size(&flat_of(body(&b)))[0], want, EXACT);
}

#[test]
fn a_long_chain_does_not_drift() {
    // a staircase of 50 bends: any error in the motion would add up along it
    let mut p = vec![[0.0, 0.0]];
    for i in 0..50 {
        let [x, y] = p[p.len() - 1];
        p.push(if i % 2 == 0 {
            [x + 40.0, y]
        } else {
            [x, y + 40.0]
        });
    }
    p.push([p[p.len() - 1][0] + 40.0, p[p.len() - 1][1]]);
    let b = flange(
        chain(&p),
        &Spec {
            side: SheetSide::Mid,
            ..SPEC
        },
    )
    .unwrap();
    let f = flat_of(body(&b));
    assert_eq!(f.bends.len(), 50);
    let want = 51.0 * 40.0 - 100.0 * 4.0 + 50.0 * ba(90.0, 3.0, 0.4, 2.0);
    assert_close("length", size(&f)[0], want, EXACT);
    // and it still lies dead flat
    assert_close("thickness", size(&f)[1], 2.0, EXACT);
}

/// A big sheet lies flat in a time that grows with it, not faster: worked out off the
/// UI thread, it still has to come back while the user is looking. The bound is loose
/// on purpose (a loaded machine), its growth is what it holds.
#[test]
fn a_big_sheet_lies_flat_in_time() {
    let stairs = |bends: usize| {
        let mut p = vec![[0.0, 0.0]];
        for i in 0..bends {
            let [x, y] = p[p.len() - 1];
            p.push(if i % 2 == 0 {
                [x + 40.0, y]
            } else {
                [x, y + 40.0]
            });
        }
        p.push([p[p.len() - 1][0] + 40.0, p[p.len() - 1][1]]);
        flange(
            chain(&p),
            &Spec {
                side: SheetSide::Mid,
                ..SPEC
            },
        )
        .unwrap()
    };
    let timed = |b: &Bodies| {
        let at = std::time::Instant::now();
        let f = flat_of(body(b));
        (at.elapsed().as_secs_f64(), f.bends.len())
    };
    let (small, big) = (stairs(50), stairs(200));
    let (t_small, n_small) = timed(&small);
    let (t_big, n_big) = timed(&big);
    assert_eq!((n_small, n_big), (50, 200));
    eprintln!("50 bends {t_small:.3} s, 200 bends {t_big:.3} s");
    assert!(t_big < 60.0, "200 bends took {t_big:.1} s");
    // about four times the bends takes about sixteen times as long today: joining
    // the outline and comparing its two sides. More than that is a new cost
    assert!(
        t_big < 40.0 * t_small.max(0.02),
        "it grows too fast: {t_small:.3} s for 50 bends, {t_big:.3} s for 200"
    );
}

#[test]
fn a_rolled_arc_is_a_bend_at_its_own_radius() {
    // a line, a quarter arc of radius 20, a line: the sheet inside it
    let mut g = chain(&[[0.0, 0.0], [40.0, 0.0]]);
    g.push(arc([40.0, 20.0], 20.0, -FRAC_PI_2, 0.0));
    g.push(line([60.0, 20.0], [60.0, 60.0]));
    let b = flange(g, &SPEC).unwrap();
    let s = body(&b).sheet.as_ref().unwrap();
    assert_eq!(s.bends.len(), 1);
    assert_close("radius", s.bends[0].radius, 18.0, EXACT);
    let want = 40.0 + ba(90.0, 18.0, 0.4, 2.0) + 40.0;
    assert_close("length", size(&flat_of(body(&b)))[0], want, EXACT);
}

#[test]
fn a_rule_of_its_own_moves_only_that_bend() {
    let b = flange(
        chain(&[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [90.0, 30.0]]),
        &SPEC,
    )
    .unwrap();
    let body = body(&b);
    let first = body.sheet.as_ref().unwrap().bends[0].id;
    let plain = size(&flat_of(body))[0];
    let f = unfold(
        body,
        &|b| (b == first).then_some(BendRule::Allowance(10.0)),
        &Cancel::new(),
    )
    .unwrap();
    assert_close(
        "only the first bend's length moves",
        size(&f)[0] - plain,
        10.0 - ba(90.0, 3.0, 0.4, 2.0),
        EXACT,
    );
}

#[test]
fn a_typed_deduction_lays_out_as_its_allowance() {
    // BD = 2 (r + t) tan(45) - BA
    let want_ba = ba(90.0, 3.0, 0.4, 2.0);
    let bd = 10.0 - want_ba;
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    let body = body(&b);
    let f = unfold(body, &|_| Some(BendRule::Deduction(bd)), &Cancel::new()).unwrap();
    assert_close("length", size(&f)[0], 55.0 + want_ba + 35.0, EXACT);
    assert_close("K it comes to", f.bends[0].k, 0.4, 1e-9);
}

// ---- The flat: what the maths says of volume ----

#[test]
fn volume_only_matches_at_half_k() {
    for k in [0.25, 0.4, 0.5, 0.6] {
        let b = flange(
            chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]),
            &Spec { k, ..SPEC },
        )
        .unwrap();
        let body = body(&b);
        let flat = flat_of(body).shape.shape.volume().unwrap();
        let folded = volume_of(body);
        let th = FRAC_PI_2;
        let want = th * 2.0 * 2.0 * 30.0 * (k - 0.5);
        assert_close(&format!("K {k}"), flat - folded, want, 1e-5);
    }
}

// ---- The flat: bend lines ----

#[test]
fn a_bend_line_lies_in_the_middle_of_its_length() {
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    let f = flat_of(body(&b));
    assert_eq!(f.bends.len(), 1);
    let l = &f.bends[0];
    let allowance = ba(90.0, 3.0, 0.4, 2.0);
    assert_close("from x", l.from[0], 55.0 + allowance / 2.0, EXACT);
    assert_close("to x", l.to[0], 55.0 + allowance / 2.0, EXACT);
    // the flat level with the Top plane: its depth along y
    assert_close("length", (l.to[1] - l.from[1]).abs(), 30.0, EXACT);
    assert_close("allowance", l.allowance, allowance, 1e-9);
    assert_close("K", l.k, 0.4, 1e-9);
    assert_close("radius", l.radius, 3.0, 1e-9);
    assert_close("angle", l.angle, 90.0, 1e-9);
    // laid out from the inner face: the bend comes up towards it
    assert!(l.up);
}

#[test]
fn laying_a_sheet_out_leaves_the_body_as_it_was() {
    let b = flange(
        chain(&[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [90.0, 30.0]]),
        &SPEC,
    )
    .unwrap();
    let was = format!("{:?}", body(&b).shape.shape.describe().unwrap());
    flat_of(body(&b));
    assert_eq!(
        format!("{:?}", body(&b).shape.shape.describe().unwrap()),
        was
    );
}

// ---- Things done to a sheet ----

/// A round hole of radius `r` through the panel lying at `y` range, cut along y.
fn hole_across_y(before: &Bodies, feature: u64, at: [f64; 2], r: f64) -> Bodies {
    let plane = plane_through([0.0, -50.0, 0.0], [0.0, 1.0, 0.0]);
    let (x, z) = (at[0], at[1]);
    // in the plane's own axes: find which way they run
    let c = [
        (x - plane.origin[0]) * plane.x_axis[0] + z * plane.x_axis[2],
        (x - plane.origin[0]) * plane.y_axis[0] + z * plane.y_axis[2],
    ];
    let mut e = Extrude::blind(ObjectId(feature), 100.0);
    e.operation = Operation::Cut;
    extrude_on(before, feature, &e, plane, vec![circle(c, r)])
        .expect("a hole")
        .0
}

#[test]
fn a_hole_in_a_panel_stays_a_circle_where_it_should_be() {
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    let b = hole_across_y(&b, 5, [20.0, 15.0], 4.0);
    let body = body(&b);
    assert!(body.sheet.is_some(), "a hole leaves it a sheet");
    let f = flat_of(body);
    let holes: Vec<_> = f
        .shape
        .topology
        .faces
        .iter()
        .filter(|x| x.surface == 1)
        .collect();
    assert_eq!(holes.len(), 1, "one round wall, true to its circle");
    assert_close("radius", holes[0].radius, 4.0, EXACT);
    // the flat level with the Top plane and face up, the folded depth
    // running back along y from its far edge, wherever the layout puts it
    let edge = extent(&f).1[1];
    assert_close("x", holes[0].location[0], 20.0, EXACT);
    assert_close("y", edge - holes[0].location[1], 15.0, EXACT);
}

#[test]
fn a_hole_past_a_bend_lands_where_the_allowance_puts_it() {
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    // through the second leg, along x: 15 up it from the outer sharp
    let plane = plane_through([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let p = [0.0, 15.0, 12.0];
    let c = [
        p[0] * plane.x_axis[0] + p[1] * plane.x_axis[1] + p[2] * plane.x_axis[2],
        p[0] * plane.y_axis[0] + p[1] * plane.y_axis[1] + p[2] * plane.y_axis[2],
    ];
    let mut e = Extrude::blind(ObjectId(5), 100.0);
    e.operation = Operation::Cut;
    let b = extrude_on(&b, 5, &e, plane, vec![circle(c, 3.0)])
        .unwrap()
        .0;
    let f = flat_of(body(&b));
    let holes: Vec<_> = f
        .shape
        .topology
        .faces
        .iter()
        .filter(|x| x.surface == 1)
        .collect();
    assert_eq!(holes.len(), 1);
    assert_close("radius", holes[0].radius, 3.0, EXACT);
    // 55 of the first leg, the bend's length, then 10 past the tangent at y = 5
    let want = 55.0 + ba(90.0, 3.0, 0.4, 2.0) + 10.0;
    let edge = extent(&f).1[1];
    assert_close("x", holes[0].location[0], want, EXACT);
    assert_close("y", edge - holes[0].location[1], 12.0, EXACT);
}

#[test]
fn a_cut_along_the_depth_leaves_two_sheets() {
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    let c = Cut {
        bases: vec![],
        mode: CutMode::Standard,
        tool: Some(Pick::Plane {
            origin: [0.0, 0.0, 12.0],
            normal: [0.0, 0.0, 1.0],
        }),
        bodies: vec![],
        delete: vec![],
        deleted: vec![],
        along: None,
    };
    let (after, _) = cut(9, &c, &Cx::of(&b), &Cancel::new()).unwrap();
    assert_eq!(after.len(), 2);
    let want = 55.0 + ba(90.0, 3.0, 0.4, 2.0) + 35.0;
    let mut depths = vec![];
    for piece in after.iter() {
        assert!(piece.sheet.is_some(), "every piece stays a sheet");
        let [x, _, z] = size(&flat_of(piece));
        assert_close("length", x, want, EXACT);
        depths.push(z);
    }
    depths.sort_by(f64::total_cmp);
    assert_close("short piece", depths[0], 12.0, EXACT);
    assert_close("long piece", depths[1], 18.0, EXACT);
}

#[test]
fn a_cut_across_a_panel_leaves_a_plate_and_an_l() {
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    let c = Cut {
        bases: vec![],
        mode: CutMode::Standard,
        tool: Some(Pick::Plane {
            origin: [20.0, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        }),
        bodies: vec![],
        delete: vec![],
        deleted: vec![],
        along: None,
    };
    let (after, _) = cut(9, &c, &Cx::of(&b), &Cancel::new()).unwrap();
    assert_eq!(after.len(), 2);
    let mut lengths: Vec<f64> = after.iter().map(|p| size(&flat_of(p))[0]).collect();
    lengths.sort_by(f64::total_cmp);
    assert_close("the plate", lengths[0], 20.0, EXACT);
    assert_close(
        "the L",
        lengths[1],
        35.0 + ba(90.0, 3.0, 0.4, 2.0) + 35.0,
        EXACT,
    );
}

#[test]
fn a_cut_through_a_bend_along_its_axis_shares_the_bend_out() {
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    // the plane through the axis (55, 5) at 45 degrees: half the bend each side
    let c = Cut {
        bases: vec![],
        mode: CutMode::Standard,
        tool: Some(Pick::Plane {
            origin: [55.0, 5.0, 0.0],
            normal: [1.0, 1.0, 0.0],
        }),
        bodies: vec![],
        delete: vec![],
        deleted: vec![],
        along: None,
    };
    let (after, _) = cut(9, &c, &Cx::of(&b), &Cancel::new()).unwrap();
    assert_eq!(after.len(), 2);
    let allowance = ba(90.0, 3.0, 0.4, 2.0);
    // each lies flat from its own panel, so along whichever way that runs
    let mut lengths: Vec<f64> = after
        .iter()
        .map(|p| size(&flat_of(p)).into_iter().fold(0.0, f64::max))
        .collect();
    lengths.sort_by(f64::total_cmp);
    assert_close(
        "the short leg's piece",
        lengths[0],
        35.0 + allowance / 2.0,
        EXACT,
    );
    assert_close(
        "the long leg's piece",
        lengths[1],
        55.0 + allowance / 2.0,
        EXACT,
    );
}

#[test]
fn a_mirrored_sheet_lies_flat_as_the_mirror_of_its_flat() {
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    let m = Mirror {
        bases: vec![],
        plane: Pick::Plane {
            origin: [-10.0, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        },
        of: MirrorOf::Bodies {
            bodies: vec![Pick::Body { body: ObjectId(1) }],
        },
        merge: true,
        only: vec![],
    };
    let (after, _, _) = mirror(9, &m, &Cx::of(&b), &|_| Ok(None), &Cancel::new()).unwrap();
    assert_eq!(after.len(), 2, "a sheet's image stays apart");
    let source = after.get(ObjectId(1)).unwrap();
    let image = after.iter().find(|x| x.id != ObjectId(1)).unwrap();
    let image_sheet = image.sheet.as_ref().expect("an image is a sheet");
    assert_ne!(
        image_sheet.bends[0].id,
        source.sheet.as_ref().unwrap().bends[0].id,
        "its bends can be told apart"
    );
    let (a, b2) = (flat_of(source), flat_of(image));
    assert_close("same length", size(&a)[0], size(&b2)[0], EXACT);
    let (alo, ahi) = extent(&a);
    let (blo, bhi) = extent(&b2);
    assert_close("mirrored about x = -10", blo[0], -20.0 - ahi[0], EXACT);
    assert_close("mirrored about x = -10", bhi[0], -20.0 - alo[0], EXACT);
}

/// Copies one above another each lie on the Top plane, and `arrange` lays them side
/// by side.
#[test]
fn sheets_one_above_another_lie_flat_side_by_side() {
    use cad_features::{BodyMotion, MoveBodies, move_bodies};
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    let m = MoveBodies {
        bases: vec![],
        bodies: vec![Pick::Body { body: ObjectId(1) }],
        faces: vec![],
        copy: true,
        count: 2,
        motion: BodyMotion::Translate {
            by: [0.0, 0.0, 100.0],
            axis: None,
            angle: 0.0,
            frame: None,
        },
    };
    let (after, _) = move_bodies(9, &m, &Cx::of(&b), &Cancel::new()).unwrap();
    assert_eq!(after.len(), 3);
    let want = 55.0 + ba(90.0, 3.0, 0.4, 2.0) + 35.0;
    let mut boxes = vec![];
    for piece in after.iter() {
        let f = flat_of(piece);
        assert_close("length", size(&f)[0], want, EXACT);
        assert_close("on the Top plane", extent(&f).0[2], 0.0, EXACT);
        boxes.push(extent(&f));
    }
    let shifts = cad_features::arrange(&boxes);
    assert_eq!(shifts[0], [0.0; 3], "the first stays where it is");
    let moved: Vec<([f64; 3], [f64; 3])> = boxes
        .iter()
        .zip(&shifts)
        .map(|((lo, hi), by)| {
            (
                [lo[0] + by[0], lo[1] + by[1], lo[2]],
                [hi[0] + by[0], hi[1] + by[1], hi[2]],
            )
        })
        .collect();
    for (i, a) in moved.iter().enumerate() {
        for b in &moved[i + 1..] {
            let clear =
                a.1[0] <= b.0[0] || b.1[0] <= a.0[0] || a.1[1] <= b.0[1] || b.1[1] <= a.0[1];
            assert!(clear, "side by side: {a:?} {b:?}");
        }
    }
}

// ---- What it refuses ----

#[test]
fn a_wall_not_square_to_the_sheet_is_named() {
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    // a slanted cut across the first panel
    let plane = plane_through([20.0, 10.0, 0.0], [0.3, 1.0, 0.0]);
    let mut e = Extrude::blind(ObjectId(5), -20.0);
    e.operation = Operation::Cut;
    let b = extrude_on(&b, 5, &e, plane, vec![circle([0.0, 0.0], 4.0)])
        .expect("a slanted hole")
        .0;
    let why = refused(body(&b));
    assert!(why.contains("not at right angles"), "{why}");
}

#[test]
fn a_straight_cut_across_a_bend_is_named() {
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    // a round hole through the bend itself, along the bend's bisector
    let plane = plane_through([70.0, -10.0, 15.0], [-1.0, 1.0, 0.0]);
    let mut e = Extrude::blind(ObjectId(5), 40.0);
    e.operation = Operation::Cut;
    let b = extrude_on(&b, 5, &e, plane, vec![circle([0.0, 0.0], 3.0)])
        .expect("a hole across the bend")
        .0;
    let why = refused(body(&b));
    assert!(
        why.contains("right angles") || why.contains("Normal Cut"),
        "{why}"
    );
}

#[test]
fn what_is_no_sheet_does_not_unfold() {
    let b = block(10.0, 10.0, 10.0);
    assert!(refused(body(&b)).contains("not a sheet"));
}

#[test]
fn tools_that_change_its_thickness_refuse_by_name() {
    let b = flange(chain(&[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0]]), &SPEC).unwrap();
    let cx = Cx::of(&b);
    // along the sheet's face, its end's edge: no corner a laser cuts through the sheet,
    // which Fillet and Chamfer take
    let edge = target_at(&b, 1, Kind::Edge, [0.0, 0.0, 15.0]);
    let face = target_at(&b, 1, Kind::Face, [30.0, 0.0, 15.0]);
    let says = |r: Result<(), BuildError>, tool: &str| {
        let e = r.expect_err(tool);
        assert!(
            e.summary == "sheet metal" && e.message.contains("sheet metal"),
            "{tool}: {} / {}",
            e.summary,
            e.message
        );
    };
    says(
        fillet(
            9,
            &Fillet {
                base: ObjectId(1),
                bases: vec![],
                edges: vec![edge.clone()],
                radius: 0.5,
                radii: vec![],
            },
            &cx,
            &Cancel::new(),
        )
        .map(|_| ()),
        "fillet",
    );
    says(
        chamfer(
            9,
            &Chamfer {
                base: ObjectId(1),
                bases: vec![],
                edges: vec![edge],
                size: 0.5,
                second: None,
                angle: false,
            },
            &cx,
            &Cancel::new(),
        )
        .map(|_| ()),
        "chamfer",
    );
    says(
        shell(
            9,
            &Shell {
                base: ObjectId(1),
                faces: vec![face.clone()],
                thickness: 0.5,
                outward: false,
                solid: vec![],
                follow: vec![],
            },
            &cx,
            &Cancel::new(),
        )
        .map(|_| ()),
        "shell",
    );
    says(
        draft(
            9,
            &Draft {
                base: ObjectId(1),
                faces: vec![face],
                neutral: Pick::Plane {
                    origin: [0.0; 3],
                    normal: [0.0, 0.0, 1.0],
                },
                angle: 5.0,
                reversed: false,
                neutral_base: None,
            },
            &cx,
            None,
            &Cancel::new(),
        )
        .map(|_| ()),
        "draft",
    );
    // another solid, combined with it
    let mut both = b.clone();
    both.0.extend(
        extrude_on(
            &Bodies::default(),
            7,
            &Extrude::blind(ObjectId(7), 5.0),
            plane_through([0.0, 0.0, 100.0], [0.0, 0.0, 1.0]),
            rect(0.0, 0.0, 10.0, 10.0),
        )
        .unwrap()
        .0
        .0,
    );
    says(
        combine(
            9,
            &Combine {
                bases: vec![],
                operation: CombineOp::Add,
                main: Pick::Body { body: ObjectId(1) },
                bodies: vec![Pick::Body { body: ObjectId(7) }],
            },
            &Cx::of(&both),
            &|_| false,
            &Cancel::new(),
        )
        .map(|_| ()),
        "combine",
    );
    // a boss onto it
    let tool = extrude_on(
        &Bodies::default(),
        8,
        &Extrude::blind(ObjectId(8), 5.0),
        plane_through([0.0, 0.0, 30.0], [0.0, 0.0, 1.0]),
        rect(0.0, 0.0, 10.0, 10.0),
    )
    .unwrap()
    .1;
    says(
        add_tool(8, &tool, &b, Merge::On, &Cancel::new()).map(|_| ()),
        "boss",
    );
    // with Merge off it is a body of its own
    assert!(add_tool(8, &tool, &b, Merge::Off, &Cancel::new()).is_ok());
}
