//! The assembly solver on generated assemblies: chains up to 200 parts, redundant loops, conflicts,
//! near-singular configurations, far from the origin and very small, held
//! to what is exactly known of each: where it lands, how free it is,
//! which mates conflict. Generated, so no fixture of anyone's.

use cad_core::assembly::{
    Constraint, Entity, Equation, MateKind, MateParams, Placement, Pt, Side, analyse, equations,
    solve, solve_and_analyse,
};
use glam::{DQuat, DVec3};
use std::time::Instant;

fn z() -> DVec3 {
    DVec3::Z
}

/// What the tree counts for `n` hinged links in a chain, the first fixed:
/// what each component can do, down the chain: a turn, then a turn and a
/// slide, then all a plane allows.
fn counted(n: usize) -> u32 {
    (1..n).map(|i| i.min(3) as u32).sum()
}

/// A pin joint between neighbours: i's axis at (`pitch`, 0) meets i+1's at
/// the origin, faces flush: one freedom each (a turn about z).
fn hinge(first: usize, second: usize, pitch: f64) -> Vec<Constraint> {
    let axis = |x: f64| Entity::Cylinder {
        origin: DVec3::new(x, 0.0, 0.0),
        axis: z(),
        radius: 1.0,
    };
    let face = |x: f64| Entity::Plane {
        origin: DVec3::new(x, 0.0, 0.0),
        normal: z(),
    };
    let p = MateParams::default();
    vec![
        Constraint {
            first,
            second,
            equations: equations(MateKind::Concentric, &axis(pitch), &axis(0.0), &p).unwrap(),
            ..Default::default()
        },
        Constraint {
            first,
            second,
            equations: equations(MateKind::Coincident, &face(pitch), &face(0.0), &p).unwrap(),
            ..Default::default()
        },
    ]
}

/// `n` links in a chain, the first fixed, each off where it belongs.
fn chain(n: usize, pitch: f64, shift: DVec3) -> (Vec<Placement>, Vec<bool>, Vec<Constraint>) {
    let mut placements = vec![];
    let mut fixed = vec![];
    let mut constraints = vec![];
    for i in 0..n {
        let f = i as f64;
        let off = if i == 0 {
            DVec3::ZERO
        } else {
            DVec3::new(0.3 * f.sin(), 0.2 * f.cos(), 0.1)
        };
        placements.push(Placement::new(
            DQuat::from_rotation_z(if i == 0 { 0.0 } else { 0.01 }),
            shift + DVec3::new(pitch * f, 0.0, 0.0) + off,
        ));
        fixed.push(i == 0);
        if i > 0 {
            constraints.extend(hinge(i - 1, i, pitch));
        }
    }
    (placements, fixed, constraints)
}

#[test]
fn chains_of_up_to_100_parts_land_met_and_count_their_freedoms() {
    for n in [8usize, 20, 40, 100] {
        let (p, f, c) = chain(n, 50.0, DVec3::ZERO);
        let t = Instant::now();
        let (s, a) = solve_and_analyse(&p, &f, &c);
        eprintln!("chain {n}: {:?}, total freedom {}", t.elapsed(), a.total());
        assert!(s.converged, "chain {n} did not converge");
        for x in &c {
            assert!(
                x.met(&s.placements, cad_core::assembly::MET),
                "chain {n}: a mate not met"
            );
        }
        assert_eq!(a.total(), counted(n), "chain {n}: each link's motions");
        assert_eq!(
            a.free as usize,
            n - 1,
            "chain {n}: as a whole, a turn a link"
        );
        assert!(a.conflicting.is_empty(), "chain {n}: {:?}", a.conflicting);
    }
}

/// Far from the origin (metres out) and very small (a watch's parts): the
/// same answer: nothing about it is absolute.
#[test]
fn far_off_and_very_small_assemblies_answer_the_same() {
    for (pitch, shift) in [
        (50.0, DVec3::new(1.0e6, -2.0e6, 3.0e5)),
        (0.05, DVec3::ZERO),
        (5000.0, DVec3::ZERO),
    ] {
        let (p, f, c) = chain(12, pitch, shift);
        let (s, a) = solve_and_analyse(&p, &f, &c);
        assert!(s.converged, "pitch {pitch} at {shift}: no");
        assert_eq!(a.total(), counted(12), "pitch {pitch} at {shift}");
    }
}

/// A loop closed by a redundant mate: found redundant, and nothing moves for
/// it; the same mate again a value off: found conflicting, that one named.
#[test]
fn a_redundant_mate_and_a_conflicting_one_are_told_apart() {
    let (p, f, mut c) = chain(3, 50.0, DVec3::ZERO);
    let (s0, a0) = solve_and_analyse(&p, &f, &c);
    assert_eq!(a0.total(), counted(3));
    // the same hinge twice: holds nothing new
    c.extend(hinge(1, 2, 50.0));
    let (s1, a1) = solve_and_analyse(&p, &f, &c);
    assert!(a1.conflicting.is_empty(), "{:?}", a1.conflicting);
    assert_eq!(a1.total(), counted(3), "no freedom taken");
    assert!(!a1.redundant.is_empty(), "the second holds nothing new");
    for (a, b) in s0.placements.iter().zip(&s1.placements) {
        assert!(a.near(b, 1e-6), "a redundant mate moves nothing");
    }
    // the second link's faces 7 apart as well as flush: cannot hold
    let plane = |h: f64| Entity::Plane {
        origin: DVec3::new(0.0, 0.0, h),
        normal: z(),
    };
    let params = MateParams {
        value: 7.0,
        ..Default::default()
    };
    let mut bad = c.clone();
    let at = bad.len();
    bad.push(Constraint {
        first: 1,
        second: 2,
        equations: equations(MateKind::Distance, &plane(0.0), &plane(0.0), &params).unwrap(),
        ..Default::default()
    });
    let (s2, a2) = solve_and_analyse(&p, &f, &bad);
    assert!(a2.conflicting.contains(&at), "{:?} of {at}", a2.conflicting);
    // and what does hold still holds
    for x in &c {
        assert!(x.met(&s2.placements, 1e-6), "the others stay met");
    }
}

/// At parallel faces an Angle's slope is nought: it must still solve, from
/// the place where the differences say nothing.
#[test]
fn near_singular_starts_still_solve() {
    let plane = |n: DVec3| Entity::Plane {
        origin: DVec3::ZERO,
        normal: n,
    };
    for angle in [30.0f64, 90.0, 179.0] {
        let params = MateParams {
            value: angle,
            ..Default::default()
        };
        let c = vec![Constraint {
            first: 0,
            second: 1,
            equations: equations(MateKind::Angle, &plane(z()), &plane(z()), &params).unwrap(),
            ..Default::default()
        }];
        let p = vec![Placement::default(), Placement::default()];
        let s = solve(&p, &[true, false], &c);
        assert!(s.converged, "angle {angle} from parallel");
        assert!(c[0].met(&s.placements, 1e-7));
    }
}

/// 200 links solve and land met, within a click, as fast as analysed.
#[test]
fn a_200_link_chain_solves_met_within_a_click() {
    let (p, f, c) = chain(200, 50.0, DVec3::ZERO);
    let t = Instant::now();
    let s = solve(&p, &f, &c);
    let solving = t.elapsed();
    assert!(s.converged);
    for x in &c {
        assert!(x.met(&s.placements, cad_core::assembly::MET));
    }
    let t = Instant::now();
    let a = analyse(&s.placements, &f, &c);
    let analysing = t.elapsed();
    eprintln!("200 links: solved in {solving:?}, analysed in {analysing:?}");
    assert!(a.conflicting.is_empty());
    assert!(solving.as_millis() < 1000, "{solving:?}");
    assert!(analysing.as_millis() < 500, "{analysing:?}");
}

/// The count holds along the chain, 500 links too, and is quick: rounding does
/// not pile up down it, as it did when rows were eliminated.
#[test]
fn long_chains_count_their_freedoms() {
    for n in [200usize, 500] {
        let (p, f, c) = chain(n, 50.0, DVec3::ZERO);
        let s = solve(&p, &f, &c);
        let t = Instant::now();
        let a = analyse(&s.placements, &f, &c);
        eprintln!("{n} links: analysed in {:?}", t.elapsed());
        assert_eq!(a.free as usize, n - 1, "{n} links: a turn a link");
        assert_eq!(a.total(), counted(n), "{n} links: each link's motions");
    }
}

/// The count at the sizes the solver scales for, a long chain each.
#[test]
fn a_long_chain_counts_right_at_any_size() {
    for pitch in [0.05, 5.0, 5000.0] {
        let (p, f, c) = chain(200, pitch, DVec3::ZERO);
        let s = solve(&p, &f, &c);
        let a = analyse(&s.placements, &f, &c);
        assert_eq!(a.free, 199, "pitch {pitch}");
    }
}

/// A chain curled round and closed on itself: the point that closes the loop
/// takes the two conditions the plane leaves it, the third being one the hinges
/// already hold, and the count at the far end of a long one is the loop's, not
/// noise.
#[test]
fn a_closed_chain_counts_what_is_left() {
    for n in [6usize, 40, 150] {
        let pitch = 50.0;
        let (_, f, mut c) = chain(n, pitch, DVec3::ZERO);
        // curled so the tip's two slopes are apart: a straight chain's tip
        // cannot go along its own length, and takes one less
        let bend = 4.0 / n as f64;
        let mut p = vec![Placement::new(DQuat::IDENTITY, DVec3::ZERO)];
        for i in 1..n {
            let at = p[i - 1].point(DVec3::new(pitch, 0.0, 0.0));
            p.push(Placement::new(DQuat::from_rotation_z(i as f64 * bend), at));
        }
        let tip = p[n - 1].point(DVec3::new(pitch, 0.0, 0.0));
        c.push(Constraint {
            first: n - 1,
            second: 0,
            equations: vec![Equation::Coincide {
                a: Pt {
                    side: Side::First,
                    local: DVec3::new(pitch, 0.0, 0.0),
                },
                b: Pt {
                    side: Side::Second,
                    local: tip,
                },
            }],
            ..Default::default()
        });
        let a = analyse(&p, &f, &c);
        assert_eq!(a.free as usize, n - 1 - 2, "{n} links");
        assert_eq!(a.holds.last(), Some(&2), "{n} links: redundant in part");
        assert!(a.conflicting.is_empty(), "{n} links: {:?}", a.conflicting);
    }
}

/// Islands: a mate that cannot hold in one group leaves another's alone.
#[test]
fn a_conflict_in_one_group_leaves_another_alone() {
    let (mut p, mut f, mut c) = chain(3, 50.0, DVec3::ZERO);
    let (q, g, d) = chain(3, 50.0, DVec3::new(0.0, 500.0, 0.0));
    let shift = p.len();
    p.extend(q);
    f.extend(g);
    for x in d {
        c.push(Constraint {
            first: x.first + shift,
            second: x.second + shift,
            equations: x.equations,
            ..Default::default()
        });
    }
    let plane = |h: f64| Entity::Plane {
        origin: DVec3::new(0.0, 0.0, h),
        normal: z(),
    };
    let params = MateParams {
        value: 7.0,
        ..Default::default()
    };
    let at = c.len();
    c.push(Constraint {
        first: 1,
        second: 2,
        equations: equations(MateKind::Distance, &plane(0.0), &plane(0.0), &params).unwrap(),
        ..Default::default()
    });
    let (s, a) = solve_and_analyse(&p, &f, &c);
    assert_eq!(a.conflicting, vec![at], "the one that cannot hold, alone");
    for x in &c[..at] {
        assert!(x.met(&s.placements, cad_core::assembly::MET));
    }
}

// What FreeCAD's engine's solver is held to (kernel/tests/test_mates.py and
// FreeCAD's AssemblyTests) that the tests beside the solver do not cover.

fn plane(o: [f64; 3], n: [f64; 3]) -> Entity {
    Entity::Plane {
        origin: DVec3::from_array(o),
        normal: DVec3::from_array(n),
    }
}

fn cyl(o: [f64; 3], a: [f64; 3], radius: f64) -> Entity {
    Entity::Cylinder {
        origin: DVec3::from_array(o),
        axis: DVec3::from_array(a),
        radius,
    }
}

fn mate(first: usize, second: usize, kind: MateKind, a: &Entity, b: &Entity) -> Constraint {
    Constraint {
        first,
        second,
        equations: equations(kind, a, b, &MateParams::default()).unwrap(),
        ..Default::default()
    }
}

/// A pin whose axis is a third of a degree off its hole's and a millimetre
/// aside goes in, turned square, nothing else turned.
#[test]
fn near_parallel_axes() {
    let hole = cyl([20.0, 30.0, 0.0], [0.0, 0.0, 1.0], 5.0);
    let pin = cyl([0.0; 3], [0.0, 0.0, 1.0], 5.0);
    let c = [mate(0, 1, MateKind::Concentric, &hole, &pin)];
    let tilt = DQuat::from_axis_angle(DVec3::new(1.0, 0.4, 0.0).normalize(), 0.3f64.to_radians());
    let start = Placement::new(tilt, DVec3::new(21.0, 30.0, 15.0));
    let fixed = [true, false];
    let s = solve(&[Placement::translated(DVec3::ZERO), start], &fixed, &c);
    assert!(s.converged);
    let axis = s.placements[1].vector(DVec3::Z);
    assert!((axis - DVec3::Z).length() < 1e-9, "{axis:?}");
    let foot = s.placements[1].point(DVec3::ZERO);
    assert!((foot.x - 20.0).hypot(foot.y - 30.0) < 1e-6, "{foot:?}");
    let a = analyse(&s.placements, &fixed, &c);
    assert_eq!(a.dof, vec![0, 2]);
    assert_eq!(a.free, 2);
    assert!(a.conflicting.is_empty());
}

/// Six links pinned each to the next and the last to the first, the first fixed:
/// the solve closes the loop from links each a little off; its last mates repeat
/// what the rest hold, none conflicts; a link is as free as the fewer links
/// between it and the fixed one let it be.
#[test]
fn a_ring_of_links_closes() {
    let n = 6;
    let pitch = 50.0;
    let r = pitch / (2.0 * (std::f64::consts::PI / n as f64).sin());
    let turned = |k: usize| 2.0 * std::f64::consts::PI * k as f64 / n as f64;
    let ring: Vec<Placement> = (0..n)
        .map(|k| {
            let a = turned(k);
            Placement::new(
                DQuat::from_rotation_z(
                    a + std::f64::consts::FRAC_PI_2 + std::f64::consts::PI / n as f64,
                ),
                DVec3::new(r * a.cos(), r * a.sin(), 0.0),
            )
        })
        .collect();
    let pin_end = cyl([pitch, 0.0, 0.0], [0.0, 0.0, 1.0], 5.0);
    let pin_start = cyl([0.0; 3], [0.0, 0.0, 1.0], 5.0);
    let up = plane([0.0; 3], [0.0, 0.0, 1.0]);
    let down = plane([0.0; 3], [0.0, 0.0, -1.0]);
    let mut c = vec![];
    for k in 0..n {
        let j = (k + 1) % n;
        c.push(mate(k, j, MateKind::Concentric, &pin_end, &pin_start));
        c.push(mate(k, j, MateKind::Coincident, &up, &down));
    }
    let mut fixed = vec![false; n];
    fixed[0] = true;
    assert!(
        c.iter().all(|x| x.met(&ring, 1e-6)),
        "a closed ring to start from"
    );
    // each a little off, by a fixed recipe
    let off: Vec<Placement> = ring
        .iter()
        .enumerate()
        .map(|(k, p)| {
            if k == 0 {
                return *p;
            }
            let f = k as f64;
            let aside = DVec3::new((f * 1.7).sin(), (f * 2.3).cos(), (f * 3.1).sin()) * 1.5;
            let axis = DVec3::new((f * 0.9).sin(), (f * 1.3).cos(), 1.0).normalize();
            Placement::new(
                DQuat::from_axis_angle(axis, 2f64.to_radians()) * p.rotation(),
                p.translation() + aside,
            )
        })
        .collect();
    let (s, a) = solve_and_analyse(&off, &fixed, &c);
    assert!(s.converged);
    assert!(
        c.iter()
            .all(|x| x.met(&s.placements, cad_core::assembly::MET))
    );
    assert!(a.conflicting.is_empty());
    assert!(
        !a.redundant.is_empty(),
        "the loop's last mates repeat the rest"
    );
    assert_eq!(a.dof, vec![0, 1, 2, 3, 2, 1]);
    // a planar loop of six pins, one fixed: three ways it can flex
    assert_eq!(a.free, 3);
}

/// A pin in a hole, sitting on the plate: an arm on it dragged a quarter turn
/// round, the pointer straight down over where it goes, turns and does not move.
#[test]
fn a_drag_turns_what_can_only_turn() {
    let hole = cyl([20.0, 30.0, 0.0], [0.0, 0.0, 1.0], 5.0);
    let pin = cyl([0.0; 3], [0.0, 0.0, 1.0], 5.0);
    let top = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
    let bottom = plane([0.0; 3], [0.0, 0.0, -1.0]);
    let c = [
        mate(0, 1, MateKind::Concentric, &hole, &pin),
        mate(0, 1, MateKind::Coincident, &top, &bottom),
    ];
    let fixed = [true, false];
    let mut p = vec![
        Placement::translated(DVec3::ZERO),
        Placement::translated(DVec3::new(20.0, 30.0, 10.0)),
    ];
    let arm = DVec3::new(20.0, 0.0, 5.0);
    let (origin, down) = (DVec3::new(20.0, 50.0, 100.0), DVec3::NEG_Z);
    for _ in 0..8 {
        p = cad_core::assembly::pull(&p, &fixed, &c, 1, arm, origin, down);
    }
    let miss = cad_core::assembly::pull_miss(&p, 1, arm, origin, down).length();
    assert!(miss < 1e-3, "{miss}");
    assert!(c.iter().all(|x| x.met(&p, 1e-5)));
    assert!(
        (p[1].translation() - DVec3::new(20.0, 30.0, 10.0)).length() < 1e-6,
        "turned, not moved"
    );
}

/// Dragged with nothing holding it, a part goes where the pointer is and does
/// not spin.
#[test]
fn a_free_component_dragged_moves_without_turning() {
    let tilt = DQuat::from_axis_angle(DVec3::new(1.0, 1.0, 0.0).normalize(), 30f64.to_radians());
    let p = [Placement::new(tilt, DVec3::ZERO)];
    let grab = DVec3::new(100.0, 40.0, 0.0);
    let (origin, d) = (
        DVec3::new(0.0, 0.0, 500.0),
        DVec3::new(0.2, 0.1, -1.0).normalize(),
    );
    let moved = cad_core::assembly::pull(&p, &[false], &[], 0, grab, origin, d);
    assert!(cad_core::assembly::pull_miss(&moved, 0, grab, origin, d).length() < 1e-4);
    assert!(moved[0].rotation().angle_between(tilt) < 1e-5);
}

/// The least change weighs a turn of a radian as a move of 100 mm (Ondsel weighed
/// every part alike, so turned them rather than moving them): a vertex 100 from
/// its part's origin, a hair above a plane, goes half by moving and half by
/// turning; one at the origin only moves.
#[test]
fn turning_weighs_against_moving() {
    let floor = plane([0.0; 3], [0.0, 0.0, 1.0]);
    for (lever, moved) in [(100.0, 0.5), (0.0, 1.0)] {
        let vertex = Entity::Point {
            at: DVec3::new(lever, 0.0, 0.0),
        };
        let c = [mate(0, 1, MateKind::Coincident, &floor, &vertex)];
        let start = [
            Placement::translated(DVec3::ZERO),
            Placement::translated(DVec3::new(0.0, 0.0, 1e-3)),
        ];
        let s = solve(&start, &[true, false], &c);
        assert!(s.converged);
        let p = s.placements[1];
        assert!(
            (1e-3 - p.translation().z - moved * 1e-3).abs() < 1e-8,
            "lever {lever}: moved {}",
            1e-3 - p.translation().z
        );
        assert!(p.point(DVec3::new(lever, 0.0, 0.0)).z.abs() < 1e-9);
    }
}

/// FreeCAD's `test_solve_assembly`, `test_joint_solves`: a part anywhere, turned
/// any way, a Lock on one fixed where they are meant to meet lands exactly on it.
#[test]
fn a_lock_from_anywhere_lands_where_it_holds() {
    let ground = Placement::new(
        DQuat::from_euler(glam::EulerRot::ZYX, 0.26, 0.44, 0.61),
        DVec3::new(10.0, 20.0, 30.0),
    );
    let moving = Placement::new(
        DQuat::from_euler(glam::EulerRot::ZYX, 0.79, 0.96, 1.13),
        DVec3::new(40.0, 50.0, 60.0),
    );
    let c = [Constraint {
        first: 0,
        second: 1,
        equations: vec![Equation::Lock {
            relative: Placement::translated(DVec3::ZERO),
        }],
        ..Default::default()
    }];
    let (s, a) = solve_and_analyse(&[ground, moving], &[true, false], &c);
    assert!(s.converged);
    assert!(s.placements[1].near(&ground, 1e-6), "{:?}", s.placements[1]);
    assert_eq!(a.free, 0);
}
