//! What the assembly solver must do on OndselSolver's example assemblies,
//! whatever was kept: every joint met, the freedom counted right, the poses each
//! file keeps reached one from the next, and a drag that stays on its joints.

use cad_baselines::joints::{Problem, assemble, drag, examples, follow, met_at, whole};
use cad_core::assembly::{self as asm, Placement};
use glam::{DQuat, DVec3};

/// How far a joint may miss after a solve: as far as the solver's analysis lets
/// it before it calls a mate unmet.
fn allowed(size: f64) -> f64 {
    met_at(size) * 10.0
}

#[test]
fn every_joint_is_held_but_the_kinds_not_built_yet() {
    let examples = examples();
    assert_eq!(examples.len(), 52, "every example");
    let waiting: Vec<&str> = (examples.iter())
        .filter(|c| !whole(c))
        .map(|c| c.name.as_str())
        .collect();
    // gears, racks, screws, constant velocity and cams
    assert_eq!(
        waiting,
        [
            "00camrocker",
            "Gears",
            "camfollower",
            "constvel",
            "rackPinion",
            "rackPinion3",
            "rackscrew"
        ]
    );
}

/// How free some of them are, known by hand: a four-bar and a crank and slider
/// move one way though their joints over-count them (a plane's mechanisms);
/// `robot` is 11 free parts of 6, ten hinges of 5.
#[test]
fn the_freedom_of_mechanisms_whose_mobility_is_known() {
    let examples = examples();
    let free = |file: &str| {
        let c = examples.iter().find(|c| c.name == file).expect(file);
        assemble(c).free
    };
    for (file, known) in [
        ("fourbar", 1),
        ("crank_slider", 1),
        ("piston", 1),
        ("robot", 16),
        ("fixplnplnpln", 0),
        ("RevRevJt", 2),
        ("RevCylJt", 3),
        ("SphSphJt", 5),
        ("CylSphJt", 5),
    ] {
        assert_eq!(free(file), known, "{file}");
    }
}

/// The rank of a matrix by plain elimination, the largest entry left the pivot
/// each time: slow and sure, on assemblies this small.
fn dense_rank(mut m: Vec<Vec<f64>>) -> usize {
    let largest = m.iter().flatten().fold(0.0f64, |w, x| w.max(x.abs()));
    let tol = largest * 1e-6;
    let mut rank = 0;
    while rank < m.len() {
        let mut best = (0.0, 0, 0);
        for (r, row) in m.iter().enumerate().skip(rank) {
            for (c, x) in row.iter().enumerate() {
                if x.abs() > best.0 {
                    best = (x.abs(), r, c);
                }
            }
        }
        if best.0 <= tol {
            break;
        }
        m.swap(rank, best.1);
        let top = m[rank].clone();
        for row in m.iter_mut().skip(rank + 1) {
            let f = row[best.2] / top[best.2];
            if f != 0.0 {
                for (x, y) in row.iter_mut().zip(&top) {
                    *x -= f * y;
                }
            }
        }
        rank += 1;
    }
    rank
}

/// Held against an independent count: the joints' rows differenced numerically
/// at the solved placements, the rank taken by plain elimination, and each
/// part's freedom as what its columns add to that rank.
#[test]
fn the_count_of_freedoms_is_the_one_plain_elimination_gives() {
    let examples = examples();
    let mut checked = 0;
    for c in examples.iter().filter(|c| whole(c)) {
        let problem = Problem::of(c);
        let (s, a) =
            asm::solve_and_analyse(&problem.placements, &problem.fixed, &problem.constraints);
        // an Angle of 0 has no slope where it is met, so a count by first
        // derivatives says nothing of it, this one or that
        if !a.conflicting.is_empty() || c.name == "anglejoint" {
            continue;
        }
        let at = &s.placements;
        let size = problem.size(at, c).max(1.0);
        let free: Vec<usize> = (0..problem.ground).collect();
        let residual = |p: &[Placement]| -> Vec<f64> {
            problem
                .constraints
                .iter()
                .flat_map(|c| c.residual(p))
                .collect()
        };
        let h = 1e-5;
        // each part's six twists, moves in the assembly's size, as columns
        let columns: Vec<[Vec<f64>; 6]> = free
            .iter()
            .map(|&i| {
                std::array::from_fn(|q| {
                    let moved = |sign: f64| {
                        let mut p = at.clone();
                        let d = sign * h;
                        let (r, t) = (p[i].rotation(), p[i].translation());
                        let e = DVec3::new(
                            f64::from(q % 3 == 0),
                            f64::from(q % 3 == 1),
                            f64::from(q % 3 == 2),
                        );
                        p[i] = if q < 3 {
                            Placement::new(DQuat::from_scaled_axis(e * d) * r, t)
                        } else {
                            Placement::new(r, t + e * d * size)
                        };
                        residual(&p)
                    };
                    moved(1.0)
                        .iter()
                        .zip(moved(-1.0))
                        .map(|(a, b)| (a - b) / (2.0 * h))
                        .collect()
                })
            })
            .collect();
        let rows = residual(at).len();
        // rows of the matrix without one part's columns, if any
        let matrix = |without: Option<usize>| -> Vec<Vec<f64>> {
            (0..rows)
                .map(|r| {
                    columns
                        .iter()
                        .enumerate()
                        .filter(|(k, _)| Some(*k) != without)
                        .flat_map(|(_, col)| col.iter().map(move |x| x[r]))
                        .collect()
                })
                .collect()
        };
        let whole = dense_rank(matrix(None));
        assert_eq!(
            a.free as usize,
            free.len() * 6 - whole,
            "{}: the assembly's freedom",
            c.name
        );
        for (k, &i) in free.iter().enumerate() {
            let known = 6 + dense_rank(matrix(Some(k))) as i64 - whole as i64;
            assert_eq!(
                i64::from(a.dof[i]),
                known,
                "{}: {}'s freedom",
                c.name,
                problem.names[i]
            );
        }
        checked += 1;
    }
    assert!(checked >= 40, "{checked} checked");
}

/// Every joint the solver does not call a conflict is met.
#[test]
fn every_joint_is_met_or_said_to_conflict() {
    let mut conflicts = 0;
    for c in examples().iter().filter(|c| whole(c)) {
        let a = assemble(c);
        if !a.conflicting.is_empty() {
            conflicts += 1;
            continue;
        }
        assert!(
            a.worst <= allowed(a.size),
            "{}: a joint {:.3e} out, size {:.3}",
            c.name,
            a.worst,
            a.size
        );
    }
    assert!(conflicts <= 5, "{conflicts} conflict");
}

/// Files whose own poses leave a joint unmet, so they are no reference for it:
/// `constvel`'s cylinder is 14 degrees off its axis in every frame.
const POSES_MISS_A_JOINT: [&str; 3] = ["anglejoint", "constvel", "mateproblembobcat"];

#[test]
fn the_poses_each_file_keeps_meet_their_joints_and_the_solver_reaches_them() {
    let examples = examples();
    let mut frames = 0;
    let mut steps = 0;
    for c in &examples {
        for f in follow(c) {
            frames += 1;
            // a simulation's error tolerance, not a solve's
            if !POSES_MISS_A_JOINT.contains(&c.name.as_str()) {
                assert!(
                    f.worst <= 1e-4 * f.size.max(1.0),
                    "{} frame {}: a joint {:.3e} out, size {:.3}",
                    c.name,
                    f.index,
                    f.worst,
                    f.size
                );
            }
            if let Some((moved, turned)) = f.from_next {
                steps += 1;
                assert!(
                    moved <= 1e-5 * f.size.max(1.0) && turned <= 1e-5,
                    "{} from frame {} held at the next ({} held): {moved:.3e} and {turned:.3e} rad off it",
                    c.name,
                    f.index,
                    f.held
                );
            }
        }
    }
    assert!(frames >= 300, "{frames} frames");
    assert!(steps >= 150, "{steps} steps");
}

/// No step of a drag comes off its joints (a conflict is off them from the start).
#[test]
fn a_drag_stays_on_its_joints() {
    let mut dragged = 0;
    for c in examples().iter().filter(|c| whole(c)) {
        let Some(d) = drag(c) else { continue };
        dragged += 1;
        if assemble(c).conflicting.is_empty() {
            assert!(
                d.worst <= allowed(d.size),
                "{}: a joint {:.3e} out after a step",
                c.name,
                d.worst
            );
        }
    }
    assert!(dragged >= 30, "{dragged} dragged");
}
