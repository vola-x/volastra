//! The assembly solver: OndselSolver's example assemblies (`cases/joints.json`),
//! each joint read as the equations it stands for, held by
//! `cad_core::assembly`.
//!
//! - [`assemble`]: from the file's placements, every joint met, and where the
//!   parts come to;
//! - [`follow`]: the poses each file keeps from its simulation. Each meets the
//!   equations, and from one frame, with what is free held at the next, the
//!   solver lands on the next;
//! - [`drag`]: a drag step by step: joints met after each step, and how near the
//!   part gets to where it was pulled.

use crate::{Baseline, Time, cases};
use cad_core::assembly::{self as asm, Constraint, Dir, Equation as E, MET, Placement, Pt, Side};
use glam::{DMat3, DQuat, DVec3};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize)]
pub struct Cases {
    pub cases: Vec<Case>,
}

/// The example assemblies.
pub fn examples() -> Vec<Case> {
    cases::<Cases>("joints").cases
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Case {
    pub name: String,
    pub position: [f64; 3],
    pub rotation: Vec<f64>,
    pub parts: Vec<Body>,
    pub joints: Vec<Joint>,
    /// Joints not held yet: couplers and cams.
    pub skipped: Vec<String>,
    /// Limits, not held.
    pub limits: Vec<String>,
    pub series: Vec<Frame>,
    pub drag: Option<Drag>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Body {
    pub name: String,
    pub position: [f64; 3],
    pub rotation: Vec<f64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct End {
    /// Which part, or -1 for the assembly's own markers.
    pub part: i32,
    pub position: [f64; 3],
    pub rotation: Vec<f64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Joint {
    pub kind: String,
    pub name: String,
    pub i: End,
    pub j: End,
    pub distance: Option<f64>,
    pub offset: Option<f64>,
    pub angle: Option<f64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Frame {
    pub index: usize,
    pub poses: Vec<Body>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Drag {
    pub steps: Vec<Vec<Target>>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Target {
    pub name: String,
    pub position: [f64; 3],
    pub rotation: Vec<f64>,
}

/// A matrix by rows as a rotation; a file's digits round it, so it is made a
/// rotation again.
fn quat(m: &[f64]) -> DQuat {
    let m = DMat3::from_cols(
        DVec3::new(m[0], m[3], m[6]),
        DVec3::new(m[1], m[4], m[7]),
        DVec3::new(m[2], m[5], m[8]),
    );
    DQuat::from_mat3(&m).normalize()
}

fn placement(position: &[f64; 3], rotation: &[f64]) -> Placement {
    Placement::new(quat(rotation), DVec3::from_array(*position))
}

/// A marker's axis in its body's frame.
fn axis(e: &End, side: Side, column: usize) -> Dir {
    let r = &e.rotation;
    Dir::new(side, DVec3::new(r[column], r[3 + column], r[6 + column]))
}

fn origin(e: &End, side: Side) -> Pt {
    Pt {
        side,
        local: DVec3::from_array(e.position),
    }
}

/// A joint's equations, as Ondsel's own `initializeGlobally` builds them.
fn equations(joint: &Joint) -> Vec<E> {
    let (i, j) = (&joint.i, &joint.j);
    let (oi, oj) = (origin(i, Side::First), origin(j, Side::Second));
    let (yi, zi) = (axis(i, Side::First, 1), axis(i, Side::First, 2));
    let (xj, zj) = (axis(j, Side::Second, 0), axis(j, Side::Second, 2));
    // createAtPointConstraints
    let at_point = E::Coincide { a: oi, b: oj };
    // createInLineConstraints: J on I's z
    let in_line = E::OnLine {
        p: oj,
        origin: oi,
        direction: zi,
    };
    // createInPlaneConstraint
    let in_plane = E::OnPlane {
        p: oj,
        origin: oi,
        normal: zi,
        offset: joint.offset.unwrap_or(0.0),
    };
    // zI·xJ and zI·yJ
    let parallel = E::Parallel { a: zi, b: zj };
    // yI·xJ, with those two
    let no_turn = E::Square { a: yi, b: xj };
    // zI·zJ
    let square = E::Square { a: zi, b: zj };
    let distance = joint.distance.unwrap_or(0.0);
    // DistancexyConstraintIJ; at no distance it is J on the line
    let from_line = if distance.abs() > 0.0 {
        E::FromLine {
            p: oj,
            origin: oi,
            direction: zi,
            distance: distance.abs(),
        }
    } else {
        in_line
    };
    match joint.kind.as_str() {
        "FixedJoint" => vec![at_point, parallel, no_turn],
        "RevoluteJoint" => vec![at_point, parallel],
        "SphericalJoint" => vec![at_point],
        "CylindricalJoint" => vec![in_line, parallel],
        "TranslationalJoint" => vec![in_line, parallel, no_turn],
        "PlanarJoint" => vec![in_plane, parallel],
        "UniversalJoint" => vec![at_point, square],
        "PointInPlaneJoint" => vec![in_plane],
        "PointInLineJoint" => vec![in_line],
        "LineInPlaneJoint" => vec![in_plane, square],
        "ParallelAxesJoint" => vec![parallel],
        "PerpendicularJoint" => vec![square],
        "NoRotationJoint" => vec![parallel, no_turn],
        "AngleJoint" => vec![E::Cosine {
            a: zi,
            b: zj,
            cos: joint.angle.unwrap_or(0.0).cos(),
        }],
        "SphSphJoint" => vec![E::Apart {
            a: oi,
            b: oj,
            distance: distance.abs(),
        }],
        "CylSphJoint" => vec![from_line],
        "RevCylJoint" => vec![from_line, parallel],
        "RevRevJoint" => vec![
            from_line,
            E::OnPlane {
                p: oj,
                origin: oi,
                normal: zi,
                offset: 0.0,
            },
            parallel,
        ],
        other => panic!("a joint not built yet, and not left out: {other}"),
    }
}

/// The assembly as the solver takes it: its parts and, one past them, the
/// assembly's own markers, fixed where the assembly is.
pub struct Problem {
    pub placements: Vec<Placement>,
    pub fixed: Vec<bool>,
    pub constraints: Vec<Constraint>,
    /// The assembly's own place in `placements`.
    pub ground: usize,
    pub names: Vec<String>,
}

impl Problem {
    pub fn of(case: &Case) -> Self {
        let n = case.parts.len();
        let mut placements: Vec<Placement> = case
            .parts
            .iter()
            .map(|p| placement(&p.position, &p.rotation))
            .collect();
        placements.push(placement(&case.position, &case.rotation));
        let mut fixed = vec![false; n];
        fixed.push(true);
        let index = |part: i32| if part < 0 { n } else { part as usize };
        let constraints = case
            .joints
            .iter()
            .map(|j| Constraint {
                first: index(j.i.part),
                second: index(j.j.part),
                equations: equations(j),
                ..Default::default()
            })
            .collect();
        Self {
            placements,
            fixed,
            constraints,
            ground: n,
            names: case.parts.iter().map(|p| p.name.clone()).collect(),
        }
    }

    /// These poses, with the assembly's own where it is. By name: Ondsel's
    /// answer lists its parts in an order of its own.
    pub fn at(&self, poses: &[Body]) -> Vec<Placement> {
        let mut p = self.placements.clone();
        for b in poses {
            let i = self.names.iter().position(|n| *n == b.name);
            p[i.unwrap_or_else(|| panic!("a pose of no part: {}", b.name))] =
                placement(&b.position, &b.rotation);
        }
        p
    }

    /// How large the assembly is: how far apart its parts' origins and its
    /// joints' markers are, the unit a difference is judged in.
    pub fn size(&self, poses: &[Placement], case: &Case) -> f64 {
        let mut lo = DVec3::splat(f64::INFINITY);
        let mut hi = DVec3::splat(f64::NEG_INFINITY);
        let mut see = |v: DVec3| {
            lo = lo.min(v);
            hi = hi.max(v);
        };
        for (i, p) in poses.iter().enumerate() {
            if i != self.ground {
                see(p.point(DVec3::ZERO));
            }
        }
        for j in &case.joints {
            for e in [&j.i, &j.j] {
                let at = if e.part < 0 {
                    self.ground
                } else {
                    e.part as usize
                };
                see(poses[at].point(DVec3::from_array(e.position)));
            }
        }
        (hi - lo).max_element().max(1e-9)
    }

    /// The worst row of any joint, in the assembly's own lengths, its lengths
    /// judged against its size and the sines of its angles as they are.
    pub fn worst(&self, poses: &[Placement]) -> f64 {
        self.constraints
            .iter()
            .flat_map(|c| c.residual(poses))
            .fold(0.0, |w, r| w.max(r.abs()))
    }
}

/// How far apart two sets of poses are: the largest move, and the largest
/// turn in radians.
pub fn apart(a: &[Placement], b: &[Placement]) -> (f64, f64) {
    let mut moved: f64 = 0.0;
    let mut turned: f64 = 0.0;
    for (p, q) in a.iter().zip(b) {
        moved = moved.max((p.translation() - q.translation()).length());
        turned = turned.max(p.rotation().angle_between(q.rotation()));
    }
    (moved, turned)
}

/// The sum of how far each part moved, turns weighed by the assembly's size:
/// what least change means.
pub fn moved(from: &[Placement], to: &[Placement], size: f64) -> f64 {
    from.iter()
        .zip(to)
        .map(|(p, q)| {
            (p.translation() - q.translation()).length()
                + p.rotation().angle_between(q.rotation()) * size
        })
        .sum()
}

/// What a solve of the file's placements came to.
#[derive(Clone, Debug)]
pub struct Assembled {
    pub name: String,
    pub parts: usize,
    pub joints: usize,
    /// As the solver counts it.
    pub free: u32,
    pub converged: bool,
    /// Its own worst joint, within what the solver calls met.
    pub met: bool,
    pub worst: f64,
    pub conflicting: Vec<String>,
    pub size: f64,
    /// How far it moved things.
    pub moved: f64,
    pub solved: Vec<Placement>,
}

pub fn assemble(case: &Case) -> Assembled {
    let problem = Problem::of(case);
    let (s, a) = asm::solve_and_analyse(&problem.placements, &problem.fixed, &problem.constraints);
    let worst = if a.conflicting.is_empty() {
        problem.worst(&s.placements)
    } else {
        f64::INFINITY
    };
    let size = problem.size(&s.placements, case);
    Assembled {
        name: case.name.clone(),
        parts: case.parts.len(),
        joints: case.joints.len(),
        free: a.free,
        converged: s.converged,
        met: worst <= met_at(size),
        worst,
        conflicting: a
            .conflicting
            .iter()
            .map(|&i| case.joints[i].name.clone())
            .collect(),
        size,
        moved: moved(&problem.placements, &s.placements, size),
        solved: s.placements,
    }
}

/// What the solver calls met, at an assembly of this size: its own `MET` where
/// it does not scale; it solves far larger and far smaller ones in lengths of
/// their own.
pub fn met_at(size: f64) -> f64 {
    let (lo, hi) = (10.0, 1000.0);
    if size < lo {
        MET * (size / lo).max(1e-3)
    } else if size > hi {
        MET * size / hi
    } else {
        MET
    }
}

/// One frame of the file's own results followed.
#[derive(Clone, Debug)]
pub struct Followed {
    pub name: String,
    pub index: usize,
    /// The frame's worst joint.
    pub worst: f64,
    /// How far the solve landed from the next frame, moved and turned.
    pub from_next: Option<(f64, f64)>,
    pub size: f64,
    /// How many parts were held at the next frame to leave nothing free.
    pub held: usize,
}

/// The parts to hold so nothing is left free: in file order, each only if it
/// takes freedom away.
fn holds(problem: &Problem, at: &[Placement]) -> Vec<bool> {
    let mut fixed = problem.fixed.clone();
    let mut free = asm::analyse(at, &fixed, &problem.constraints).free;
    for i in 0..problem.ground {
        if free == 0 {
            break;
        }
        fixed[i] = true;
        let now = asm::analyse(at, &fixed, &problem.constraints).free;
        if now < free {
            free = now;
        } else {
            fixed[i] = false;
        }
    }
    fixed
}

/// A frame's poses, listed as the file's parts are.
fn in_order(problem: &Problem, poses: &[Body]) -> Vec<Placement> {
    let mut p: Vec<Placement> = poses
        .iter()
        .map(|b| placement(&b.position, &b.rotation))
        .collect();
    p.push(problem.placements[problem.ground]);
    p
}

/// The frames the file keeps, each next one reached from the one before.
pub fn follow(case: &Case) -> Vec<Followed> {
    let problem = Problem::of(case);
    let mut out = vec![];
    for (k, frame) in case.series.iter().enumerate() {
        let here = in_order(&problem, &frame.poses);
        let size = problem.size(&here, case);
        let worst = problem.worst(&here);
        let mut followed = Followed {
            name: case.name.clone(),
            index: frame.index,
            worst,
            from_next: None,
            size,
            held: 0,
        };
        if let Some(next) = case
            .series
            .get(k + 1)
            .filter(|n| n.index == frame.index + 1)
        {
            let there = in_order(&problem, &next.poses);
            let fixed = holds(&problem, &there);
            followed.held = fixed.iter().filter(|f| **f).count() - 1;
            let mut start = here.clone();
            for i in 0..problem.ground {
                if fixed[i] {
                    start[i] = there[i];
                }
            }
            let s = asm::solve(&start, &fixed, &problem.constraints);
            followed.from_next = Some(apart(&s.placements, &there));
        }
        out.push(followed);
    }
    out
}

/// A drag played: after each step, how far off the part is and the worst joint.
#[derive(Clone, Debug)]
pub struct Dragged {
    pub name: String,
    pub steps: usize,
    /// The worst joint after any step.
    pub worst: f64,
    pub size: f64,
    /// How far the dragged part ended off the ray it was pulled to.
    pub miss: f64,
}

/// A direction square to `v`, so a ray along it does not ask a part to go
/// where it is already: the screen's plane holds the move.
fn square_to(v: DVec3) -> DVec3 {
    if v.length() < 1e-12 {
        return DVec3::Z;
    }
    v.normalize().any_orthonormal_vector()
}

/// One step: the part's origin pulled onto a ray through where the step wants
/// it, as a pointer's move pulls the point grabbed.
pub fn step(
    problem: &Problem,
    placements: &[Placement],
    which: usize,
    target: DVec3,
) -> Vec<Placement> {
    let at = placements[which].point(DVec3::ZERO);
    asm::pull(
        placements,
        &problem.fixed,
        &problem.constraints,
        which,
        DVec3::ZERO,
        target,
        square_to(target - at),
    )
}

/// Assembled from the file's placements, then its drag played.
pub fn drag(case: &Case) -> Option<Dragged> {
    let plan = case.drag.as_ref()?;
    let problem = Problem::of(case);
    let s = asm::solve(&problem.placements, &problem.fixed, &problem.constraints);
    let mut p = s.placements;
    let size = problem.size(&p, case);
    let mut worst: f64 = 0.0;
    let mut miss = 0.0;
    for targets in &plan.steps {
        for t in targets {
            let which = problem.names.iter().position(|x| *x == t.name)?;
            let target = DVec3::from_array(t.position);
            let before = p[which].point(DVec3::ZERO);
            p = step(&problem, &p, which, target);
            let ray = square_to(target - before);
            miss = asm::pull_miss(&p, which, DVec3::ZERO, target, ray).length();
        }
        worst = worst.max(problem.worst(&p));
    }
    Some(Dragged {
        name: case.name.clone(),
        steps: plan.steps.len(),
        worst,
        size,
        miss,
    })
}

/// Whether every joint of it is held: none waits for couplers or cams.
pub fn whole(case: &Case) -> bool {
    case.skipped.is_empty()
}

/// Where an assembly's parts come to, and a drag of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JointsRec {
    pub name: String,
    pub free: u32,
    pub conflicting: Vec<String>,
    /// Each part's place: its origin, and the ends of its x and y axes one
    /// assembly's size long.
    pub places: Vec<[[f64; 3]; 3]>,
    /// How far a drag ends off where it was pulled, of the assembly's size.
    pub miss: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Joints {
    pub cases: Vec<JointsRec>,
}

impl Baseline for Joints {
    const NAME: &'static str = "joints";
    const TOLERANCE: f64 = 1e-6;

    fn now() -> Joints {
        let rec = |c: &Case| {
            let a = assemble(c);
            let place = |p: &Placement| {
                [DVec3::ZERO, DVec3::X * a.size, DVec3::Y * a.size].map(|x| p.point(x).to_array())
            };
            JointsRec {
                name: c.name.clone(),
                free: a.free,
                places: a.solved.iter().map(place).collect(),
                miss: drag(c).map(|d| d.miss / d.size),
                conflicting: a.conflicting,
            }
        };
        let examples = examples();
        Joints {
            cases: (examples.par_iter())
                .filter(|c| whole(c))
                .map(rec)
                .collect(),
        }
    }
}

/// The solve from the file's placements: the problem built from what was read,
/// solved, and how defined it is counted. Then a drag's median step, its steps
/// replayed: a warm-up and 7 more.
fn timings(case: &Case) -> (Time, Option<Time>) {
    let solve = crate::timed(
        || {},
        || {
            let problem = Problem::of(case);
            std::hint::black_box(asm::solve_and_analyse(
                &problem.placements,
                &problem.fixed,
                &problem.constraints,
            ));
        },
    );
    let drag = case.drag.as_ref().and_then(|plan| {
        let problem = Problem::of(case);
        let start =
            asm::solve(&problem.placements, &problem.fixed, &problem.constraints).placements;
        let mut times: Vec<Vec<u64>> = vec![vec![]; plan.steps.len()];
        for round in 0..8 {
            let mut p = start.clone();
            for (k, targets) in plan.steps.iter().enumerate() {
                let t0 = std::time::Instant::now();
                for t in targets {
                    let which = problem.names.iter().position(|x| *x == t.name)?;
                    p = step(&problem, &p, which, DVec3::from_array(t.position));
                }
                if round > 0 {
                    times[k].push(t0.elapsed().as_nanos() as u64);
                }
            }
        }
        let medians: Vec<u64> = (times.into_iter())
            .filter(|t| !t.is_empty())
            .map(|t| Time::of(t).median_ns)
            .collect();
        (!medians.is_empty()).then(|| Time::of(medians))
    });
    (solve, drag)
}

/// Each assembly solved, and a step of its drag.
pub fn speeds() -> Vec<(String, Time)> {
    let mut out = vec![];
    for c in examples().iter().filter(|c| whole(c)) {
        let (solve, drag) = timings(c);
        out.push((format!("joints/{} solve", c.name), solve));
        out.extend(drag.map(|t| (format!("joints/{} drag step", c.name), t)));
    }
    out
}
