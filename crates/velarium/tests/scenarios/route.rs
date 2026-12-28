//! A shape's boundary through Velarium: the skin of its first and last rows
//! (Loft, Boundary through one direction, Velar between two chains) or the
//! fill of its four edges (Velar round a loop, Boundary in two directions),
//! met, ordered, cut and moved as a scenario says, every scenario through
//! this one code.

use crate::shape::{self, How, Map, Meet, Shape};
use glam::{DQuat, DVec3};
use velarium::{Error, Guide, Options, Section, Side, SkinOptions, Surface};

/// A rigid motion, applied to everything given: points, the faces' normals
/// and ways in, and their forms.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub turn: DQuat,
    pub by: DVec3,
}

impl Motion {
    pub const NONE: Motion = Motion {
        turn: DQuat::IDENTITY,
        by: DVec3::ZERO,
    };

    /// One turned about no axis of the model's and moved off its origin.
    pub fn askew() -> Motion {
        Motion {
            turn: DQuat::from_axis_angle(DVec3::new(0.3, -0.8, 0.5).normalize(), 1.1),
            by: DVec3::new(140.0, -75.0, 260.0),
        }
    }

    pub fn point(&self, p: DVec3) -> DVec3 {
        self.turn * p + self.by
    }

    fn form(&self, f: [f64; 6]) -> [f64; 6] {
        let m = glam::DMat3::from_quat(self.turn);
        let a = glam::DMat3::from_cols(
            DVec3::new(f[0], f[1], f[2]),
            DVec3::new(f[1], f[3], f[4]),
            DVec3::new(f[2], f[4], f[5]),
        );
        let b = m * a * m.transpose();
        [
            b.x_axis.x, b.y_axis.x, b.z_axis.x, b.y_axis.y, b.z_axis.y, b.z_axis.z,
        ]
    }

    pub fn side(&self, s: Side) -> Side {
        let turn = |v: Vec<DVec3>| v.into_iter().map(|d| self.turn * d).collect();
        Side {
            points: s.points.into_iter().map(|p| self.point(p)).collect(),
            normals: s.normals.map(turn),
            beside: s.beside.map(turn),
            curvature: s
                .curvature
                .map(|v| v.into_iter().map(|f| self.form(f)).collect()),
            ..s
        }
    }
}

/// A skin of a shape's first row (t = 0) to its last (t = 1).
#[derive(Clone)]
pub struct Skinning {
    pub first: Meet,
    pub last: Meet,
    /// The rows' joints said to be corners, tying them across.
    pub tie: bool,
    /// The plate evening the inside (else the construction alone).
    pub even: bool,
    /// Each row given the other way round.
    pub reversed: bool,
    /// The last row first.
    pub swapped: bool,
    /// Rows met in contact between, at these t.
    pub middle: Vec<f64>,
    /// Guides along the shape at these s, first row to last.
    pub guides: Vec<f64>,
    pub motion: Motion,
    /// How many times as finely the edges are sampled.
    pub fine: f64,
}

impl Skinning {
    pub fn new(first: Meet, last: Meet) -> Skinning {
        Skinning {
            first,
            last,
            tie: false,
            even: true,
            reversed: false,
            swapped: false,
            middle: vec![],
            guides: vec![],
            motion: Motion::NONE,
            fine: 1.0,
        }
    }

    pub fn both(how: How) -> Skinning {
        Skinning::new(Meet::on(how), Meet::on(how))
    }
}

/// The section of `shape`'s row at `t`, a part per stretch between its joints.
fn section(shape: &Shape, t: f64, meet: &Meet, ask: &Skinning) -> Section {
    let mut ends = vec![0.0];
    ends.extend(&shape.joints);
    ends.push(1.0);
    let face: Map = meet
        .face
        .clone()
        .unwrap_or_else(|| shape::continuing(shape, true, t.round()));
    let at = shape.at.clone();
    let edge = move |s: f64| at(s, t);
    let up = |s: f64| shape::normal(shape, s, t);
    let mut parts: Vec<Side> = ends
        .windows(2)
        .map(|w| {
            let (a, b) = if ask.reversed {
                (w[1], w[0])
            } else {
                (w[0], w[1])
            };
            ask.motion
                .side(shape::side(&edge, a, b, meet.how, &face, &up, ask.fine))
        })
        .collect();
    if ask.reversed {
        parts.reverse();
    }
    let joints = vec![ask.tie.then_some(true); parts.len() - 1];
    Section { parts, joints }
}

/// The skin's patches.
pub fn skin(shape: &Shape, ask: &Skinning) -> Result<Vec<Surface>, Error> {
    Ok(skinned(shape, ask)?
        .patches
        .into_iter()
        .map(|p| p.surface)
        .collect())
}

/// The skin, its report with it.
pub fn skinned(shape: &Shape, ask: &Skinning) -> Result<velarium::Skin, Error> {
    let mut sections = vec![section(shape, 0.0, &ask.first, ask)];
    for t in &ask.middle {
        sections.push(section(shape, *t, &Meet::on(How::Contact), ask));
    }
    sections.push(section(shape, 1.0, &ask.last, ask));
    if ask.swapped {
        sections.reverse();
    }
    let guides: Vec<Guide> = ask
        .guides
        .iter()
        .map(|s| Guide {
            points: (0..=32)
                .map(|k| ask.motion.point((shape.at)(*s, k as f64 / 32.0)))
                .collect(),
        })
        .collect();
    let opts = SkinOptions {
        even: ask.even,
        ..SkinOptions::default()
    };
    velarium::skin(&sections, &guides, &opts)
}

/// A fill of a shape's four edges.
#[derive(Clone)]
pub struct Filling {
    /// The first row (t = 0), the end column (s = 1), the last row, the start
    /// column: the loop's order.
    pub meets: [Meet; 4],
    /// The loop started at this side.
    pub start: usize,
    /// The loop run the other way.
    pub backwards: bool,
    /// The first row cut in two at its middle: five sides.
    pub cut: bool,
    /// Guides along the shape at these s, first row to last.
    pub guides: Vec<f64>,
    /// Guides across the shape at these t, the start column to the end one.
    pub across: Vec<f64>,
    /// The guides run all the way, ending on the sides: a curve network.
    pub network: bool,
    /// The sides given with their own parameters, the shape's s or t.
    pub own: bool,
    pub motion: Motion,
    pub opts: Options,
    /// How many times as finely the edges are sampled.
    pub fine: f64,
}

impl Filling {
    pub fn new(meets: [Meet; 4]) -> Filling {
        Filling {
            meets,
            start: 0,
            backwards: false,
            cut: false,
            guides: vec![],
            across: vec![],
            network: false,
            own: false,
            motion: Motion::NONE,
            opts: Options::default(),
            fine: 1.0,
        }
    }

    pub fn all(how: How) -> Filling {
        Filling::new([Meet::on(how), Meet::on(how), Meet::on(how), Meet::on(how)])
    }
}

/// The fill's surface.
pub fn fill(shape: &Shape, ask: &Filling) -> Result<Surface, Error> {
    Ok(filled(shape, ask)?.surface)
}

/// The fill, its report with it.
pub fn filled(shape: &Shape, ask: &Filling) -> Result<velarium::Fill, Error> {
    let at = shape.at.clone();
    // each edge as (point at x, from, to, along a row, its end of the other)
    let edges: [(bool, f64, f64, f64); 4] = [
        (true, 0.0, 0.0, 1.0),
        (false, 1.0, 0.0, 1.0),
        (true, 1.0, 1.0, 0.0),
        (false, 0.0, 1.0, 0.0),
    ];
    let mut sides: Vec<Side> = vec![];
    for (k, &(row, end, from, to)) in edges.iter().enumerate() {
        let meet = &ask.meets[k];
        let face = meet
            .face
            .clone()
            .unwrap_or_else(|| shape::continuing(shape, row, end));
        let at = at.clone();
        let edge = move |x: f64| if row { at(x, end) } else { at(end, x) };
        let up = |x: f64| {
            if row {
                shape::normal(shape, x, end)
            } else {
                shape::normal(shape, end, x)
            }
        };
        let (from, to) = if ask.backwards {
            (to, from)
        } else {
            (from, to)
        };
        if k == 0 && ask.cut {
            // the halves in the loop's order once it is turned round below
            let mid = (from + to) / 2.0;
            let mut halves = vec![
                shape::side(&edge, from, mid, meet.how, &face, &up, ask.fine),
                shape::side(&edge, mid, to, meet.how, &face, &up, ask.fine),
            ];
            if ask.backwards {
                halves.reverse();
            }
            sides.extend(halves);
        } else {
            let mut side = shape::side(&edge, from, to, meet.how, &face, &up, ask.fine);
            if ask.own {
                let xs = shape::stations(&edge, from, to, ask.fine);
                side.params = Some(xs.iter().map(|x| (x - from).abs()).collect());
            } else if row && !shape.joints.is_empty() {
                // a run of curves, as Velar sends the edges of one side: its
                // own parameter s, where they hand on a knot given twice
                let xs = shape::stations(&edge, from, to, ask.fine);
                side.params = Some(xs.iter().map(|x| (x - from).abs()).collect());
                side.knots = Some(
                    (shape.joints.iter())
                        .flat_map(|j| [(j - from).abs(); 2])
                        .collect(),
                );
            }
            sides.push(side);
        }
    }
    if ask.backwards {
        sides.reverse();
    }
    let n = sides.len();
    sides.rotate_left(ask.start % n);
    let sides: Vec<Side> = sides.into_iter().map(|s| ask.motion.side(s)).collect();
    // inside the sides, or reaching them
    let ks = if ask.network { 0..=32 } else { 1..=31 };
    let along = |at: &dyn Fn(f64) -> DVec3| Guide {
        points: ks
            .clone()
            .map(|k| ask.motion.point(at(k as f64 / 32.0)))
            .collect(),
    };
    let guides: Vec<Guide> = (ask.guides.iter())
        .map(|&s| along(&|t| (shape.at)(s, t)))
        .chain(ask.across.iter().map(|&t| along(&|s| (shape.at)(s, t))))
        .collect();
    velarium::fill_through(&sides, &guides, &ask.opts)
}
