//! How far a mate with limits may go, drawn in the view while it is edited and
//! while a component it holds is dragged: for an Angle an arc about what it
//! turns on, for a Distance a line, from one end to the other, with where the
//! component is now. The end it is at takes the warning colour. GPUI-free.

use crate::app_state::OpenDocument;
use cad_core::assembly::{
    Bodies, Constraint, End, Entity, Mate, MateKind, Placement, Reach as Measure, Side,
};
use cad_core::units::Quantity;
use cad_render::{FillSet, LineSet};
use cad_theme::Theme;
use glam::{DQuat, DVec3};

/// One end of a reach as it is drawn.
#[derive(Clone, Debug)]
pub struct Stop {
    pub at: DVec3,
    pub label: String,
    /// The component is there.
    pub reached: bool,
}

/// A limited mate's reach in the assembly.
#[derive(Clone, Debug)]
pub struct Reach {
    /// What it turns about, for an angle.
    centre: Option<DVec3>,
    /// From the least to the most; an end left open goes only as far as the
    /// component is.
    path: Vec<DVec3>,
    pub stops: Vec<Stop>,
    pub now: DVec3,
    pub now_label: String,
}

impl Reach {
    /// It is at one of its ends.
    pub fn stopped(&self) -> bool {
        self.stops.iter().any(|s| s.reached)
    }
}

/// Those to draw now.
pub fn of(d: &OpenDocument) -> Vec<Reach> {
    let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_ref()) else {
        return vec![];
    };
    let edited = (v.mate.as_ref())
        .filter(|t| t.is_limited())
        .and_then(|t| t.mate.as_ref());
    if edited.is_none() && v.drag.is_none() {
        return vec![];
    }
    let bodies = a.bodies();
    let dragged = v.drag.as_ref().and_then(|g| {
        let k = a.components.iter().position(|c| c.name == g.component)?;
        match g.within.as_slice() {
            [] => Some(k),
            path => bodies.rider(k, path),
        }
    });
    let mut out: Vec<Reach> = (a.mates.iter())
        .filter(|m| m.limits.is_some() && !m.suppressed)
        .filter_map(|m| {
            let (ea, eb) = (v.entity_of(&m.first)??, v.entity_of(&m.second)??);
            let sides = ((&ea, v.within(&m.first)), (&eb, v.within(&m.second)));
            let c = bodies
                .constraint_of(a, m, sides.0, sides.1, Placement::IDENTITY)
                .ok()?;
            // a use dragged whole takes what is in it along
            let on = |k: usize| dragged.is_some_and(|x| x == k || x == bodies.whole(k));
            (edited == Some(&m.name) || on(c.first) || on(c.second))
                .then(|| reach(d, &bodies, (m, &c, [&ea, &eb]), dragged))?
        })
        .collect();
    // those inside a flexible sub-assembly, as something in it is dragged
    out.extend(
        (bodies.joints.iter())
            .filter(|j| j.mate.limits.is_some())
            .filter(|j| dragged == Some(j.constraint.first) || dragged == Some(j.constraint.second))
            .filter_map(|j| {
                let of = (&j.mate, &j.constraint, [&j.first, &j.second]);
                reach(d, &bodies, of, dragged)
            }),
    );
    out
}

/// The middle of a body of the assembly's solver, a component or something
/// moving inside one, and the corners of its box, in the assembly.
fn extent(d: &OpenDocument, bodies: &Bodies, body: usize) -> [DVec3; 9] {
    let at = bodies.placements[body];
    let c = (d.state.assembly.as_ref()).and_then(|a| a.components.get(bodies.whole(body)));
    let of = || match bodies.rider_at(body) {
        // where its mesh has it, its component's insides having moved since
        Some(r) => {
            let (around, there) = crate::flexible::box_within(d.assembly.as_ref()?, c?, &r.path)?;
            Some((around, at.then(&there.inverse())))
        }
        None => {
            let o = d
                .scene
                .objects
                .iter()
                .find(|o| Some(&o.name) == c.map(|c| &c.name))?;
            let around = o.mesh.bbox.map(|p| DVec3::from_array(p.map(f64::from)));
            Some((around, at))
        }
    };
    let ([lo, hi], at) = of().unwrap_or(([DVec3::ZERO; 2], at));
    std::array::from_fn(|i| {
        let pick = |bit: usize, lo: f64, hi: f64| if i >> bit & 1 == 0 { lo } else { hi };
        at.point(match i {
            8 => (lo + hi) / 2.0,
            _ => DVec3::new(
                pick(0, lo.x, hi.x),
                pick(1, lo.y, hi.y),
                pick(2, lo.z, hi.z),
            ),
        })
    })
}

/// A mate, its equations on the assembly's bodies, and its two sides.
type Limited<'a> = (&'a Mate, &'a Constraint, [&'a Entity; 2]);

fn reach(
    d: &OpenDocument,
    bodies: &Bodies,
    (m, c, [ea, eb]): Limited,
    dragged: Option<usize>,
) -> Option<Reach> {
    let limit = c.limit?;
    let now = c.value(&bodies.placements)?;
    // which of its two is drawn as moving: the one dragged, or in it, else the
    // one free
    let moving = match dragged {
        Some(k) if k == c.first || k == bodies.whole(c.first) => Side::First,
        Some(k) if k == c.second || k == bodies.whole(c.second) => Side::Second,
        _ if bodies.fixed.get(c.first) == Some(&true) => Side::Second,
        _ => Side::First,
    };
    let body = match moving {
        Side::First => extent(d, bodies, c.first),
        Side::Second => extent(d, bodies, c.second),
    };
    let q = match m.kind {
        MateKind::Angle => Quantity::Angle,
        _ => Quantity::Length,
    };
    let shown = |v: f64| d.units.show(v, q).to_string();
    // a flat face's direction is square to it, and the arc goes from the face
    let own = if moving == Side::First { ea } else { eb };
    let flat = matches!(own, Entity::Plane { .. });
    let at = path_of(c, &bodies.placements, m, (moving, flat), &body, now)?;
    let (from, to) = (limit.least.unwrap_or(now), limit.most.unwrap_or(now));
    let steps = match at.centre {
        Some(_) => ((to - from).abs() / 3.0).ceil().clamp(1.0, 240.0) as usize,
        None => 1,
    };
    let path = (0..=steps)
        .map(|k| (at.point)(from + (to - from) * k as f64 / steps as f64))
        .collect();
    let reached = limit.end_at(now);
    let stops = [(End::Least, limit.least), (End::Most, limit.most)]
        .into_iter()
        .filter_map(|(end, v)| {
            Some(Stop {
                at: (at.point)(v?),
                label: shown(v?),
                reached: reached == Some(end),
            })
        })
        .collect();
    Some(Reach {
        centre: at.centre,
        path,
        stops,
        now: (at.point)(now),
        now_label: shown(now),
    })
}

/// Where the mark is at each value, and what an angle's turns about.
struct Track<'a> {
    centre: Option<DVec3>,
    point: Box<dyn Fn(f64) -> DVec3 + 'a>,
}

fn path_of(
    c: &Constraint,
    placements: &[Placement],
    m: &Mate,
    (moving, flat): (Side, bool),
    body: &[DVec3; 9],
    now: f64,
) -> Option<Track<'static>> {
    let (first, second) = c.sides(placements);
    let of = |side: Side| if side == Side::First { &first } else { &second };
    let middle = body[8];
    let line = |start: DVec3, way: DVec3| Track {
        centre: None,
        point: Box::new(move |v| start + way * (v - now)),
    };
    match c.limit?.what {
        Measure::Off {
            p,
            origin,
            normal,
            sign,
            ..
        } => {
            // the point goes along the normal, the plane against it
            let along = of(normal.side).vector(normal.local);
            let (mark, way) = if p.side == moving {
                (of(p.side).point(p.local), along * sign)
            } else {
                (of(origin.side).point(origin.local), along * -sign)
            };
            // through the middle of what moves
            Some(line(middle + along * (mark - middle).dot(along), way))
        }
        Measure::FromLine {
            p,
            origin,
            direction,
            ..
        } => {
            let along = of(direction.side).vector(direction.local);
            let (p, o) = (
                of(p.side).point(p.local),
                of(origin.side).point(origin.local),
            );
            let across = (p - o) - along * (p - o).dot(along);
            let way = across.try_normalize()?;
            let (start, way) = if p_moves(c, moving) {
                (p, way)
            } else {
                (p - across, -way)
            };
            Some(line(start, way))
        }
        Measure::Apart { a, b, .. } => {
            let (a_at, b_at) = (of(a.side).point(a.local), of(b.side).point(b.local));
            let (mark, still) = if a.side == moving {
                (a_at, b_at)
            } else {
                (b_at, a_at)
            };
            Some(line(mark, (mark - still).try_normalize()?))
        }
        Measure::Turn {
            axis,
            sign,
            crossed,
            b,
            a,
        } => {
            let n = first.vector(axis.local);
            let on = m
                .limits
                .as_ref()?
                .about
                .map_or(middle, |t| first.point(DVec3::from_array(t.point)));
            // the value grows as the second turns about the axis, or shrinks;
            // the first turning does the opposite
            let grows = if crossed { -sign } else { sign };
            let grows = if moving == Side::Second {
                grows
            } else {
                -grows
            };
            let facing = match moving {
                Side::First => (first.vector(a.local), flat),
                Side::Second => (second.vector(b.local), flat),
            };
            Some(turn(n * grows, on, facing, body, now))
        }
        Measure::Between { a, b, crossed } => {
            let (x, y) = (first.vector(a.local), second.vector(b.local));
            let n = x.cross(y).try_normalize()?;
            let grows = if crossed == (moving == Side::Second) {
                -1.0
            } else {
                1.0
            };
            let own = if moving == Side::First { x } else { y };
            Some(turn(n * grows, middle, (own, flat), body, now))
        }
    }
}

fn p_moves(c: &Constraint, moving: Side) -> bool {
    matches!(c.limit.map(|l| l.what), Some(Measure::FromLine { p, .. }) if p.side == moving)
}

/// An arc about the line through `on` along `axis`, reading `now` along the
/// component's own way out from it, as long as the component reaches.
fn turn(
    axis: DVec3,
    on: DVec3,
    (direction, flat): (DVec3, bool),
    body: &[DVec3; 9],
    now: f64,
) -> Track<'static> {
    let middle = body[8];
    let centre = on + axis * (middle - on).dot(axis);
    let out = middle - centre;
    let own = if flat {
        axis.cross(direction)
    } else {
        direction
    };
    let own = own - axis * own.dot(axis);
    let way = own
        .try_normalize()
        .or(out.try_normalize())
        .unwrap_or_else(|| axis.any_orthonormal_vector());
    let way = if way.dot(out) < 0.0 { -way } else { way };
    let long = (body[..8].iter())
        .map(|p| (*p - centre).dot(way))
        .fold(out.length(), f64::max);
    Track {
        centre: Some(centre),
        point: Box::new(move |v| {
            centre + DQuat::from_axis_angle(axis, (v - now).to_radians()) * way * long
        }),
    }
}

/// Its lines and its faint fill; `upp` the model's length of a pixel, `toward`
/// the way the camera looks.
pub fn draw(r: &Reach, t: &Theme, upp: f64, toward: DVec3) -> (Vec<LineSet>, Option<FillSet>) {
    // not the handles' colour, which most themes give a warning too
    let (plain, warn) = (t.ui.accent, t.ui.warning);
    let mut line = LineSet::new(2.0);
    line.on_top = true;
    let mut thin = LineSet::new(1.5);
    thin.on_top = true;
    let f = |p: DVec3| p.as_vec3().to_array();
    for w in r.path.windows(2) {
        line.push(f(w[0]), f(w[1]), plain);
    }
    let dashed = |set: &mut LineSet, a: DVec3, b: DVec3, color| {
        let (step, long) = (9.0 * upp, a.distance(b));
        let way = (b - a).normalize_or_zero();
        // at most as many as fit a view: one zoomed far into is not all dashes
        let step = step.max(long / 400.0);
        let mut at = 0.0;
        while at < long {
            let end = (at + step * 0.6).min(long);
            set.push(f(a + way * at), f(a + way * end), color);
            at += step;
        }
    };
    let color = |s: &Stop| if s.reached { warn } else { plain };
    let fill = match r.centre {
        Some(centre) => {
            for s in &r.stops {
                thin.push(f(centre), f(s.at), color(s));
            }
            if !r.stopped() {
                dashed(&mut thin, centre, r.now, plain);
            }
            Some(FillSet {
                triangles: (r.path.windows(2))
                    .map(|w| [f(centre), f(w[0]), f(w[1])])
                    .collect(),
                color: plain.with_alpha(0.14),
                on_top: true,
            })
        }
        None => {
            let way = match r.path.as_slice() {
                [a, .., b] => (*b - *a).normalize_or_zero(),
                _ => DVec3::ZERO,
            };
            let across = way.cross(toward).normalize_or_zero() * 8.0 * upp;
            for s in &r.stops {
                line.push(f(s.at - across), f(s.at + across), color(s));
            }
            None
        }
    };
    (vec![line, thin], fill)
}
