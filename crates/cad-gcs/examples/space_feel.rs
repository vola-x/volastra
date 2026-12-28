//! How a drag feels in a sketch in space, and what a step costs: the lag
//! behind the pointer where the same step again would get nearer, the
//! furthest any curve jumps in one step, and the time (on a
//! plane, `drag_feel`).
//!
//!     cargo run --release -p cad-gcs --example space_feel [lines in the chain]

use cad_gcs::{NoFaces, Solver, drag_space, point_now, solve_space};
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind as K, GeoId, GeoRef, GeometryItem, PointPos as Pos,
    SketchState, Space, SpaceShape,
};
use std::time::Instant;

type V3 = [f64; 3];

fn at(geo: usize, pos: Pos) -> GeoRef {
    GeoRef {
        geo: GeoId(geo as i32),
        pos,
    }
}

#[derive(Default)]
struct Scene {
    shapes: Vec<SpaceShape>,
    relations: Vec<Constraint>,
}

impl Scene {
    fn put(&mut self, s: SpaceShape) -> usize {
        self.shapes.push(s);
        self.shapes.len() - 1
    }

    fn relate(&mut self, kind: K, first: GeoRef, second: Option<GeoRef>, value: Option<f64>) {
        let mut c: Constraint = serde_json::from_value(serde_json::json!({
            "id": self.relations.len(), "kind": kind, "first": first, "second": second,
        }))
        .expect("a relation");
        c.id = ConstraintId(self.relations.len() as u32);
        c.value = value;
        self.relations.push(c);
    }

    /// A spline through its control points with their handles shown.
    fn spline(&mut self, poles: &[V3]) -> (usize, Vec<usize>) {
        let n = poles.len();
        let mut multiplicities = vec![1; n - 2];
        multiplicities[0] = 4;
        multiplicities[n - 3] = 4;
        let c = self.put(SpaceShape::BSpline {
            poles: poles.to_vec(),
            weights: vec![],
            knots: (0..n - 2).map(|k| k as f64).collect(),
            multiplicities,
            degree: 3,
        });
        let handles = poles
            .iter()
            .map(|p| {
                let h = self.put(SpaceShape::Circle {
                    center: *p,
                    radius: 1.0,
                });
                self.relate(
                    K::InternalAlignment,
                    at(h, Pos::Mid),
                    Some(at(c, Pos::None)),
                    None,
                );
                h
            })
            .collect();
        (c, handles)
    }

    fn state(&self) -> SketchState {
        SketchState {
            geometry: self
                .shapes
                .iter()
                .enumerate()
                .map(|(i, s)| GeometryItem {
                    id: GeoId(i as i32),
                    geometry: s.top(),
                    construction: false,
                })
                .collect(),
            constraints: self.relations.clone(),
            space: Some(Box::new(Space {
                geometry: self.shapes.clone(),
                ..Default::default()
            })),
            ..Default::default()
        }
    }
}

fn dist(a: V3, b: V3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn moved(a: &SketchState, b: &SketchState) -> f64 {
    let points = |s: &SketchState| -> Vec<V3> {
        s.space
            .iter()
            .flat_map(|s| s.geometry.iter().flat_map(|g| g.points()))
            .collect()
    };
    points(a)
        .into_iter()
        .zip(points(b))
        .map(|(p, q)| dist(p, q))
        .fold(0.0, f64::max)
}

fn feel(name: &str, scene: &Scene, held: GeoRef) {
    let mut start = scene.state();
    solve_space(&mut start, &NoFaces);
    let Some(from) = point_now(&start, held) else {
        println!("{name}: nothing there");
        return;
    };
    for (path, by) in [("near", [6.0, 4.0, 9.0]), ("far", [70.0, -30.0, 60.0])] {
        let mut s = start.clone();
        let mut solver = Solver::new();
        let (mut lag, mut jump, mut times) = (0.0f64, 0.0f64, vec![]);
        let mut last = from;
        for k in (1..=20).chain((0..20).rev()) {
            let t = f64::from(k) / 20.0;
            let to = [
                from[0] + by[0] * t,
                from[1] + by[1] * t,
                from[2] + by[2] * t,
            ];
            let before = s.clone();
            let t = Instant::now();
            drag_space(&mut solver, &mut s, &NoFaces, held.geo, held.pos, to, &[]);
            times.push(t.elapsed().as_secs_f64() * 1e3);
            let mut more = s.clone();
            let mut again = solver.clone();
            for _ in 0..4 {
                drag_space(&mut again, &mut more, &NoFaces, held.geo, held.pos, to, &[]);
            }
            let here = |s: &SketchState| point_now(s, held).unwrap_or(from);
            lag = lag.max(dist(here(&s), to) - dist(here(&more), to));
            jump = jump.max(moved(&before, &s) / dist(last, to).max(1e-9));
            last = to;
        }
        times.sort_by(f64::total_cmp);
        println!(
            "{name:<46} {path:<5} lag {lag:>8.4} jump {jump:>8.2} home {:>8.4}  {:>8.3} ms, longest {:>8.3}  ({:?} dof {})",
            moved(&start, &s),
            times[times.len() / 2],
            times[times.len() - 1],
            start.solve.status,
            start.solve.dof
        );
    }
}

fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(60);
    let zig: [V3; 6] = [
        [0.0, 0.0, 0.0],
        [10.0, 18.0, 4.0],
        [25.0, 22.0, -8.0],
        [40.0, -6.0, 6.0],
        [55.0, 4.0, 12.0],
        [70.0, 20.0, 0.0],
    ];
    let mut s = Scene::default();
    let (c, h) = s.spline(&zig);
    feel("a spline: a pole", &s, at(h[2], Pos::Mid));
    feel("a spline: its end", &s, at(c, Pos::End));
    s.relate(K::Fix, at(c, Pos::Start), None, None);
    let q = s.put(SpaceShape::Point {
        at: [32.0, 7.0, 0.0],
    });
    s.relate(
        K::PointOnCurve,
        at(q, Pos::Start),
        Some(at(c, Pos::None)),
        None,
    );
    feel("a point on a spline", &s, at(q, Pos::Start));
    s.relate(K::Fix, at(q, Pos::Start), None, None);
    feel(
        "a spline through a fixed point: a pole",
        &s,
        at(h[2], Pos::Mid),
    );
    feel(
        "a spline through a fixed point: next pole",
        &s,
        at(h[1], Pos::Mid),
    );
    feel(
        "a spline through a fixed point: its end",
        &s,
        at(c, Pos::End),
    );

    let mut s = Scene::default();
    let mut last = None;
    for i in 0..n {
        let x = i as f64 * 10.0;
        let up = |k: usize| if k.is_multiple_of(2) { 0.0 } else { 6.0 };
        let l = s.put(SpaceShape::Line {
            start: [x, up(i), 0.0],
            end: [x + 10.0, up(i + 1), 0.0],
        });
        s.relate(K::Distance, at(l, Pos::None), None, Some(136f64.sqrt()));
        match last {
            Some(p) => s.relate(
                K::Coincident,
                at(p, Pos::End),
                Some(at(l, Pos::Start)),
                None,
            ),
            None => s.relate(K::Fix, at(l, Pos::Start), None, None),
        }
        last = Some(l);
    }
    feel(
        &format!("a chain of {n} set lengths: its end"),
        &s,
        at(n - 1, Pos::End),
    );
    feel(
        &format!("a chain of {n} set lengths: a joint"),
        &s,
        at(n / 2, Pos::End),
    );
}
