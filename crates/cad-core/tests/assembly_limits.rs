//! Mates with limits: a lid on a hinge and a block that slides, pulled and
//! solved to where their limits let them go and no further.

use cad_core::assembly::{
    Constraint, Dir, End, Entity, Equation, Limit, MateKind, MateParams, Placement, Pt, Reach,
    Side, analyse, equations, followed, place, pull, solve, stands, turning_between,
};
use glam::{DQuat, DVec3, EulerRot};

fn plane(origin: DVec3, normal: DVec3) -> Entity {
    Entity::Plane { origin, normal }
}

fn line(origin: DVec3, direction: DVec3) -> Entity {
    Entity::Line { origin, direction }
}

fn mate(kind: MateKind, a: &Entity, b: &Entity) -> Constraint {
    Constraint {
        first: 0,
        second: 1,
        equations: equations(kind, a, b, &MateParams::default()).unwrap(),
        ..Default::default()
    }
}

/// Where the hinge is on the box; the lid's origin is on it.
const HINGE: DVec3 = DVec3::new(0.0, 170.0, 80.0);

/// A lid 170 deep on a box, shut: its hinge, then its angle between two limits.
fn lid(least: Option<f64>, most: Option<f64>) -> (Vec<Placement>, Vec<Constraint>) {
    let mut c = vec![
        mate(
            MateKind::Coincident,
            &line(HINGE, DVec3::X),
            &line(DVec3::ZERO, DVec3::X),
        ),
        mate(
            MateKind::Coincident,
            &plane(HINGE, DVec3::X),
            &plane(DVec3::ZERO, DVec3::X),
        ),
    ];
    let shut = vec![Placement::IDENTITY, Placement::translated(HINGE)];
    let own = Constraint {
        first: 0,
        second: 1,
        ..Default::default()
    };
    let about = turning_between(&shut, &[true, false], &c, &own, (DVec3::Z, DVec3::Z))
        .expect("a hinge turns about one axis");
    let direction = DVec3::from_array(about.direction);
    assert!(direction.cross(DVec3::X).length() < 1e-9, "{direction}");
    let off = DVec3::from_array(about.point) - HINGE;
    assert!(off.cross(DVec3::X).length() < 1e-9, "{off}");
    c.push(Constraint {
        limit: Some(Limit {
            least,
            most,
            what: Reach::Turn {
                a: Dir::new(Side::First, DVec3::Z),
                b: Dir::new(Side::Second, DVec3::Z),
                axis: Dir::new(Side::First, -DVec3::X),
                sign: 1.0,
                crossed: false,
            },
        }),
        ..own
    });
    (shut, c)
}

/// The lid pulled by its front edge to where that is with it open `degrees`.
fn pulled(p: &[Placement], c: &[Constraint], degrees: f64) -> Vec<Placement> {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let to = HINGE + DVec3::new(50.0, -170.0 * cos, 170.0 * sin);
    let edge = DVec3::new(50.0, -170.0, 0.0);
    pull(p, &[true, false], c, 1, edge, to, DVec3::X)
}

/// Where the lid is, open `degrees`.
fn open(degrees: f64) -> Placement {
    Placement::new(
        DQuat::from_axis_angle(-DVec3::X, degrees.to_radians()),
        HINGE,
    )
}

/// Pulled to each angle in turn from the first, how far open the lid ends each
/// time.
fn opens(least: Option<f64>, most: Option<f64>, path: &[(f64, f64)]) {
    let (shut, c) = lid(least, most);
    let start = path.first().map_or(0.0, |(_, want)| *want);
    let mut p = vec![shut[0], open(start)];
    for &(to, want) in path {
        p = pulled(&p, &c, to);
        let at = c[2].value(&p).unwrap();
        // at a lone limit met from behind it is there from both sides
        let off = (at - want).rem_euclid(360.0);
        assert!(
            off.min(360.0 - off) < 0.5,
            "{least:?} to {most:?}, pulled to {to}: {at}, not {want}"
        );
        assert!(c.iter().all(|c| c.met(&p, 1e-6)), "pulled to {to}");
    }
}

#[test]
fn a_lid_stops_at_both_its_limits_and_comes_back() {
    let path = [
        (10.0, 10.0),
        (80.0, 80.0),
        (100.0, 90.0),
        (140.0, 90.0),
        (60.0, 60.0),
        (-20.0, 0.0),
        (-60.0, 0.0),
        (45.0, 45.0),
    ];
    opens(Some(0.0), Some(90.0), &path);
}

#[test]
fn limits_past_a_half_turn_are_followed_round() {
    let path = [
        (100.0, 100.0),
        (170.0, 170.0),
        (190.0, 190.0),
        (215.0, 200.0),
        (150.0, 150.0),
        (20.0, 20.0),
        (-50.0, -30.0),
    ];
    opens(Some(-30.0), Some(200.0), &path);
}

/// With one end it turns the other way as far as that end again.
#[test]
fn one_limit_is_met_from_either_side() {
    let path = [
        (35.0, 35.0),
        (10.0, 20.0),
        (120.0, 120.0),
        (200.0, 200.0),
        (300.0, 300.0),
        (370.0, 370.0),
        (390.0, 380.0),
    ];
    opens(Some(20.0), None, &path);
}

#[test]
fn a_limit_takes_no_freedom_even_when_it_is_reached() {
    let (p, c) = lid(Some(0.0), Some(90.0));
    for to in [30.0, 120.0] {
        let p = pulled(&p, &c, to);
        let a = analyse(&p, &[true, false], &c);
        assert_eq!((a.free, a.dof[1]), (1, 1), "pulled to {to}");
        assert!(a.redundant.is_empty() && a.conflicting.is_empty());
    }
}

/// Asked for by where it is to be, it goes there past the half turn that a pull
/// is followed by.
#[test]
fn a_place_within_the_limits_is_taken_as_it_is() {
    let (p, c) = lid(Some(0.0), Some(200.0));
    assert!(stands(&p, &[true, false], &c, 1, open(195.0)).is_some());
    assert!(stands(&p, &[true, false], &c, 1, open(230.0)).is_none());
}

/// A ring dragged round and round while a limit holds the lid leaves it there,
/// and turned back as far picks it up again.
#[test]
fn a_held_lid_stays_at_its_limit_however_far_it_is_asked_round() {
    let (shut, c) = lid(Some(0.0), Some(90.0));
    let start = open(35.0);
    let mut p = vec![shut[0], start];
    let mut turned = DVec3::ZERO;
    let mut to = |by: f64| {
        let asked = Placement::new(
            DQuat::from_axis_angle(-DVec3::X, by.to_radians()) * start.rotation(),
            HINGE,
        );
        let asked = followed(&p[1], &asked, &mut turned);
        p = place(&p, &[true, false], &c, 1, asked);
        c[2].value(&p).unwrap()
    };
    let steps = |from: i32, to: i32| {
        (0..=(to - from).abs() / 7).map(move |k| f64::from(from + 7 * k * (to - from).signum()))
    };
    for by in steps(0, -900).chain(steps(-900, 0)).chain(steps(0, 900)) {
        let (at, want) = (to(by), (35.0 + by).clamp(0.0, 90.0));
        assert!((at - want).abs() < 1e-4, "turned by {by}: {at}, not {want}");
    }
}

#[test]
fn a_block_slides_between_its_limits_and_freely_across() {
    let up = plane(DVec3::ZERO, DVec3::Z);
    let origin = |side| Pt {
        side,
        local: DVec3::ZERO,
    };
    let mut c = mate(MateKind::Parallel, &up, &up);
    c.limit = Some(Limit {
        least: Some(10.0),
        most: Some(120.0),
        what: Reach::Off {
            p: origin(Side::Second),
            origin: origin(Side::First),
            normal: Dir::new(Side::First, DVec3::Z),
            sign: 1.0,
            less: 0.0,
        },
    });
    let (c, fixed) = ([c], [true, false]);
    let at = |z: f64| {
        vec![
            Placement::IDENTITY,
            Placement::translated(DVec3::new(0.0, 0.0, z)),
        ]
    };
    let mut p = at(25.0);
    for (x, z, want) in [
        (5.0, 60.0, 60.0),
        (30.0, 200.0, 120.0),
        (80.0, 90.0, 90.0),
        (80.0, -50.0, 10.0),
    ] {
        p = pull(
            &p,
            &fixed,
            &c,
            1,
            DVec3::ZERO,
            DVec3::new(x, 0.0, z),
            DVec3::Y,
        );
        let now = p[1].translation();
        assert!((now - DVec3::new(x, 0.0, want)).length() < 1e-5, "{now}");
    }
    let end = c[0].limit.unwrap().end_at(c[0].value(&p).unwrap());
    assert_eq!(end, Some(End::Least));
    // left past its limit, a solve brings it to the nearer end
    let s = solve(&at(500.0), &fixed, &c);
    assert!(s.converged && (s.placements[1].translation().z - 120.0).abs() < 1e-6);
}

/// A signed angle solved from many starts, both components free to turn: it
/// gets there only with its slopes right.
#[test]
fn a_signed_angle_is_met_from_anywhere() {
    for k in 0..40 {
        let k = f64::from(k);
        let c = Constraint {
            first: 0,
            second: 1,
            equations: vec![Equation::Turned {
                a: Dir::new(Side::First, DVec3::new(0.2, 0.3, 1.0)),
                b: Dir::new(Side::Second, DVec3::new(0.1, 1.0, 0.3)),
                axis: Dir::new(Side::First, DVec3::new(1.0, 0.1, 0.05)),
                angle: k * 0.15 - 3.0,
            }],
            ..Default::default()
        };
        let turned = |s: f64| DQuat::from_euler(EulerRot::XYZ, s * 1.3, s * 0.7 + 0.2, s * 2.1);
        let p = [
            Placement::new(turned(k * 0.31), DVec3::X),
            Placement::new(turned(k * 0.77 + 1.0), DVec3::Y),
        ];
        assert!(solve(&p, &[false, false], &[c]).converged, "start {k}");
    }
}
