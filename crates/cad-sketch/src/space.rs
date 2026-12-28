//! A 3D sketch seen along the view (not so much ceremony).
//!
//! The engine keeps where a 3D sketch's curves are ([`Space`]). Everything that
//! draws, picks, snaps, relates and dimensions in a sketch works in two
//! dimensions, and it does here too: on a [`Lens`], a plane square to the view,
//! the sketch is what the view sees, each point at the very pixel it is drawn.
//! Turn the view and the lens turns with it. So the sketcher's own tools,
//! snapping, relations and Automode Dimension work on it unchanged, and what they
//! make is brought back into space by [`Lens::lifted`]:
//!
//! - **Normal to a plane**, the lens is that plane: what is drawn lands on it,
//!   and Horizontal, Vertical and dimensions are read on it, which is how a
//!   point is pinned, a dimension from each of three planes.
//! - **Otherwise**, what is drawn lands on what the pointer is over, or as deep
//!   as what is nearby, which the app works out where it can see the model
//!   ([`Click`]). A level or a plumb means nothing there, so none is inferred.

use crate::dimension::{self, DimLayout, DimSpec};
use crate::spline::interpolate_space;
use cad_protocol::methods::feature::ElementRef;
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Point2, Point3, PointPos, SketchOp,
    SketchState, SpacePlane, SpaceShape, UnderlayItem, pending_external, pending_geo,
};

fn sub(a: Point3, b: Point3) -> Point3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Point3, b: Point3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn along(a: Point3, d: Point3, t: f64) -> Point3 {
    [a[0] + d[0] * t, a[1] + d[1] * t, a[2] + d[2] * t]
}

fn unit(a: Point3) -> Point3 {
    let l = dot(a, a).sqrt().max(1e-300);
    [a[0] / l, a[1] / l, a[2] / l]
}

fn cross(a: Point3, b: Point3) -> Point3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The circle from `a` through `b` to `c`: its centre, and the way it runs round.
/// None for three points in line.
fn circle_through(a: Point3, b: Point3, c: Point3) -> Option<(Point3, Point3)> {
    let (u, w) = (sub(b, a), sub(c, a));
    let n = cross(u, w);
    let nn = dot(n, n);
    if nn < 1e-18 {
        return None;
    }
    let (uu, ww) = (dot(u, u), dot(w, w));
    let to = cross(
        n,
        [
            u[0] * ww - w[0] * uu,
            u[1] * ww - w[1] * uu,
            u[2] * ww - w[2] * uu,
        ],
    );
    let center = along(a, to, 0.5 / nn);
    Some((center, unit(n)))
}

/// Where what is out of reach is put: selected and named, never under a pointer.
const OUT_OF_REACH: Point2 = [1e12, 1e12];

/// A plane square to the view that a 3D sketch is seen on.
#[derive(Clone, Debug, PartialEq)]
pub struct Lens {
    /// `[origin, x, y, normal]`, the normal toward the viewer's side.
    pub frame: [Point3; 4],
    /// What it is seen from, in perspective.
    pub eye: Option<Point3>,
    /// The plane the view is normal to, which it then is.
    pub plane: Option<SpacePlane>,
}

impl Lens {
    /// Where a point of space is seen.
    pub fn to_sketch(&self, p: Point3) -> Point2 {
        let [o, x, y, n] = self.frame;
        let q = match self.eye {
            Some(e) => {
                let d = sub(p, e);
                let across = dot(d, n);
                if across.abs() < 1e-12 {
                    p
                } else {
                    along(e, d, dot(sub(o, e), n) / across)
                }
            }
            None => p,
        };
        let r = sub(q, o);
        [dot(r, x), dot(r, y)]
    }

    /// The point of the lens at sketch coordinates `q`.
    pub fn on_lens(&self, q: Point2) -> Point3 {
        let [o, x, y, _] = self.frame;
        along(along(o, x, q[0]), y, q[1])
    }

    /// The point seen at `q` as deep as `like`, along the view.
    pub fn as_deep_as(&self, q: Point2, like: Point3) -> Point3 {
        let n = self.frame[3];
        let at = self.on_lens(q);
        match self.eye {
            None => along(at, n, dot(sub(like, at), n)),
            Some(e) => {
                let d = unit(sub(at, e));
                let across = dot(d, n);
                if across.abs() < 1e-12 {
                    at
                } else {
                    along(e, d, dot(sub(like, e), n) / across)
                }
            }
        }
    }

    /// Which plane relation `id` is read on, of those of `state`, when this view
    /// is not normal to it (the plane it is drawn on, seen from here:
    /// [`Self::dim_elsewhere`]). None for one in space, or one read on this view's
    /// own plane.
    pub fn elsewhere(&self, state: &SketchState, id: ConstraintId) -> Option<usize> {
        let space = state.space.as_deref()?;
        let every = if space.relations.is_empty() {
            &state.constraints
        } else {
            &space.relations
        };
        let c = every.iter().find(|c| c.id == id)?;
        let k = c.third.and_then(|r| r.geo.as_plane())?;
        match (&self.plane, space.planes.get(k)) {
            (Some(p), Some(q)) if p.same(q) => None,
            (_, Some(_)) => Some(k),
            _ => None,
        }
    }

    /// A radius or diameter of an arc or a whole circle this view does not see
    /// square on, where a sketch's own layout finds no circle: from its centre
    /// to the middle of an arc, or where a whole circle looks widest, its value
    /// beyond.
    pub fn radius_seen(&self, truth: &SketchState, geo: GeoId, px: f64) -> Option<DimLayout> {
        let shape = shape_of(truth, geo)?;
        let (center, rim) = match shape {
            SpaceShape::Arc { center, .. } => (*center, shape.arc_middle()?),
            SpaceShape::WholeCircle { start, center, .. } => {
                let r = sub(*start, *center);
                let quarter = sub(shape.circle_quarter()?, *center);
                let c = self.to_sketch(*center);
                let widest = (0..32)
                    .map(|k| {
                        let a = std::f64::consts::TAU * k as f64 / 32.0;
                        along(along(*center, r, a.cos()), quarter, a.sin())
                    })
                    .max_by(|p, q| {
                        let (s, t) = (self.to_sketch(*p), self.to_sketch(*q));
                        (s[0] - c[0])
                            .hypot(s[1] - c[1])
                            .total_cmp(&(t[0] - c[0]).hypot(t[1] - c[1]))
                    })?;
                (*center, widest)
            }
            _ => return None,
        };
        let rim = self.to_sketch(rim);
        let c = self.to_sketch(center);
        let d = [rim[0] - c[0], rim[1] - c[1]];
        let l = d[0].hypot(d[1]);
        if l < 1e-9 {
            return None;
        }
        let way = [d[0] / l, d[1] / l];
        Some(DimLayout {
            lines: vec![[c, rim]],
            arrows: vec![(rim, way)],
            arcs: vec![],
            text_at: [rim[0] + way[0] * 28.0 * px, rim[1] + way[1] * 28.0 * px],
        })
    }

    /// The lens square on to `plane`: what a dimension read on it is laid out on.
    pub fn square_on(plane: &SpacePlane) -> Lens {
        Lens {
            frame: plane.frame,
            eye: None,
            plane: Some(plane.clone()),
        }
    }

    /// A dimension read on another plane as this view sees it: laid out as it is
    /// from square on to that plane (`on_plane`, the sketch seen from there), at the
    /// height of the sketch's own point it measures, so it stands by what it
    /// measures, then seen from here. A point it measures at another height gets a
    /// line up to where it is read.
    pub fn dim_elsewhere(
        &self,
        on_plane: &crate::SketchModel,
        truth: &SketchState,
        plane: &SpacePlane,
        id: ConstraintId,
        px: f64,
    ) -> Option<DimLayout> {
        let c = on_plane.state.constraints.iter().find(|c| c.id == id)?;
        let spec = DimSpec::from_constraint(c)?;
        let at = dimension::placed(on_plane, &spec, c.label, px)?;
        let flat = dimension::layout(on_plane, &spec, at, px)?;
        let [o, x, y, n] = plane.frame;
        let points: Vec<Vec<Point3>> = spec.refs.iter().map(|r| ref_points(truth, r)).collect();
        // the sketch's own point first: what the dimension is about
        let by = spec
            .refs
            .iter()
            .zip(&points)
            .find(|(r, p)| r.geo.0 >= 0 && !p.is_empty())
            .or_else(|| {
                points
                    .iter()
                    .find(|p| !p.is_empty())
                    .map(|p| (&spec.refs[0], p))
            })
            .and_then(|(_, p)| p.first().copied())
            .unwrap_or(o);
        let height = dot(sub(by, o), n);
        let on = |q: Point2| -> Point3 { along(along(along(o, x, q[0]), y, q[1]), n, height) };
        let seen = |q: Point2| self.to_sketch(on(q));
        let mut lines: Vec<[Point2; 2]> = flat
            .lines
            .iter()
            .map(|l| [seen(l[0]), seen(l[1])])
            .collect();
        // an arc is an ellipse from here: in short lines
        for (centre, radius, start, sweep) in &flat.arcs {
            const STEPS: usize = 32;
            let at = |k: usize| {
                let a = start + sweep * k as f64 / STEPS as f64;
                seen([centre[0] + radius * a.cos(), centre[1] + radius * a.sin()])
            };
            lines.extend((0..STEPS).map(|k| [at(k), at(k + 1)]));
        }
        for p in points.iter().flatten() {
            let off = dot(sub(*p, o), n) - height;
            if off.abs() > px {
                lines.push([self.to_sketch(along(*p, n, -off)), self.to_sketch(*p)]);
            }
        }
        let arrows = flat
            .arrows
            .iter()
            .map(|(tip, way)| {
                let a = seen(*tip);
                let b = seen([tip[0] - way[0] * px, tip[1] - way[1] * px]);
                let d = [a[0] - b[0], a[1] - b[1]];
                let l = d[0].hypot(d[1]).max(1e-12);
                (a, [d[0] / l, d[1] / l])
            })
            .collect();
        Some(DimLayout {
            lines,
            arrows,
            arcs: vec![],
            text_at: seen(flat.text_at),
        })
    }

    /// The sketch as seen on this lens, what the sketcher works on. `space`
    /// goes with it, so it can be seen again, on another, and sent back.
    pub fn seen(&self, truth: &SketchState) -> SketchState {
        let mut out = truth.clone();
        let Some(space) = out.space.as_deref_mut() else {
            return out;
        };
        if space.relations.is_empty() {
            space.relations = truth.constraints.clone();
        }
        let every = space.relations.clone();
        let to = |p: Point3| self.to_sketch(p);
        for (item, shape) in out.geometry.iter_mut().zip(&space.geometry) {
            item.geometry = shape.seen(to);
        }
        for (item, shape) in out.external.iter_mut().zip(&space.external) {
            item.geometry = match shape {
                SpaceShape::Face => cad_protocol::sketch::Geometry::Point { at: OUT_OF_REACH },
                shape => shape.seen(to),
            };
        }
        // all of them, from any view: to the sketcher a plane is nothing to read,
        // one read on another plane drawn on it (`dim_elsewhere`)
        out.constraints = every
            .into_iter()
            .map(|mut c| {
                if c.third.is_some_and(|r| r.geo.as_plane().is_some()) {
                    c.third = None;
                }
                c
            })
            .collect();
        out
    }

    /// What the model under the sketch comes to on this lens.
    pub fn underlay(&self, items: &[UnderlayItem]) -> Vec<UnderlayItem> {
        items
            .iter()
            .map(|item| {
                let mut out = item.clone();
                match &item.space {
                    Some(SpaceShape::Face) | None => {
                        out.geometry = cad_protocol::sketch::Geometry::Point { at: OUT_OF_REACH };
                    }
                    Some(shape) => out.geometry = shape.seen(|p| self.to_sketch(p)),
                }
                out
            })
            .collect()
    }

    /// A batch made on this lens, in space: each new curve's points where they
    /// were clicked, or as deep as what they were placed by. `fit`, a curve
    /// through the clicks made since the last batch (the Spline tool's).
    pub fn lifted(
        &self,
        ops: Vec<SketchOp>,
        clicks: &[Click],
        fit: Option<&[Click]>,
    ) -> Vec<SketchOp> {
        const SAME: f64 = 1e-6;
        let free = self.plane.is_none();
        let deep = clicks.last().map_or(self.frame[0], |c| c.place);
        let place = |q: Point2| -> Point3 {
            clicks
                .iter()
                .rev()
                .find(|c| (c.at[0] - q[0]).abs() < SAME && (c.at[1] - q[1]).abs() < SAME)
                .map_or_else(|| self.as_deep_as(q, deep), |c| c.place)
        };
        let face_at = |q: Point2| -> Option<ElementRef> {
            clicks
                .iter()
                .rev()
                .find(|c| (c.at[0] - q[0]).abs() < SAME && (c.at[1] - q[1]).abs() < SAME)
                .and_then(|c| c.face.clone())
        };
        let mut out: Vec<SketchOp> = vec![SketchOp::OnPlane {
            plane: self.plane.clone(),
        }];
        let mut added = 0usize;
        let mut linked = ops
            .iter()
            .filter(|o| matches!(o, SketchOp::AddExternal { .. }))
            .count();
        let mut on_faces: Vec<SketchOp> = vec![];
        let mut drawn: Vec<GeoId> = vec![];
        for op in ops {
            match op {
                SketchOp::AddGeometry {
                    geometry,
                    construction,
                } => {
                    let flat = SpaceShape::of_top(&geometry, 0.0);
                    let Some(flat) = flat else {
                        out.push(SketchOp::AddGeometry {
                            geometry,
                            construction,
                        });
                        added += 1;
                        continue;
                    };
                    let seen: Vec<Point2> = flat.points().iter().map(|p| [p[0], p[1]]).collect();
                    let shape = match (&flat, fit) {
                        (SpaceShape::Arc { .. }, _) => self.arc_lifted(&seen, clicks),
                        // a circle a tool drew is a whole circle
                        (SpaceShape::Circle { radius, .. }, _) => {
                            self.circle_lifted(seen[0], *radius, clicks)
                        }
                        (SpaceShape::BSpline { .. }, Some(through)) => {
                            let places: Vec<Point3> = through.iter().map(|c| c.place).collect();
                            interpolate_space(&places).unwrap_or_else(|| {
                                flat.with_points(
                                    &seen.iter().map(|q| place(*q)).collect::<Vec<_>>(),
                                )
                            })
                        }
                        _ => flat.with_points(&seen.iter().map(|q| place(*q)).collect::<Vec<_>>()),
                    };
                    // an end that came down on a face stays on it, and a whole
                    // circle's centre
                    let ends: Vec<(PointPos, Point2)> = match &shape {
                        SpaceShape::Point { .. } => vec![(PointPos::Start, seen[0])],
                        SpaceShape::Line { .. }
                        | SpaceShape::BSpline { .. }
                        | SpaceShape::Arc { .. } => vec![
                            (PointPos::Start, seen[0]),
                            (PointPos::End, seen[seen.len() - 1]),
                        ],
                        SpaceShape::WholeCircle { .. } => vec![(PointPos::Mid, seen[0])],
                        _ => vec![],
                    };
                    for (pos, q) in ends {
                        if let Some(face) = face_at(q) {
                            on_faces.push(SketchOp::AddExternal {
                                object: face.object,
                                element: face.element,
                            });
                            on_faces.push(SketchOp::AddConstraint {
                                kind: ConstraintKind::PointOnCurve,
                                first: GeoRef {
                                    geo: pending_geo(added),
                                    pos,
                                },
                                second: Some(GeoRef {
                                    geo: pending_external(linked),
                                    pos: PointPos::None,
                                }),
                                third: None,
                                value: None,
                                driving: true,
                                picked_first: None,
                            });
                            linked += 1;
                        }
                    }
                    // the plane it was drawn on: what an extrude of a line
                    // goes along unasked
                    if !matches!(shape, SpaceShape::Point { .. }) {
                        drawn.push(pending_geo(added));
                    }
                    out.push(SketchOp::AddSpace {
                        shape,
                        construction,
                    });
                    added += 1;
                }
                // level and plumb mean nothing but on a plane
                SketchOp::AddConstraint {
                    kind: ConstraintKind::Horizontal | ConstraintKind::Vertical,
                    ..
                } if free => {}
                // nor does a horizontal or vertical distance: a length
                SketchOp::AddConstraint {
                    kind: ConstraintKind::DistanceX | ConstraintKind::DistanceY,
                    first,
                    second,
                    third,
                    value,
                    driving,
                    picked_first,
                } if free => out.push(SketchOp::AddConstraint {
                    kind: ConstraintKind::Distance,
                    first,
                    second,
                    third,
                    value,
                    driving,
                    picked_first,
                }),
                SketchOp::Restore { .. } => out.push(op),
                other => out.push(other),
            }
        }
        out.extend(on_faces);
        if !drawn.is_empty() {
            out.push(SketchOp::Drawn {
                geos: drawn,
                normal: Some(self.frame[3]),
            });
        }
        out
    }

    /// An arc a tool made on this lens (`seen`, its start, centre and end there),
    /// in space: on the lens where its clicks are, else through where they came
    /// down. A Centrepoint Arc's centre and its ends set its plane, and its radius
    /// is as far as its start; a 3 Point Arc's plane and size are its three clicks'.
    fn arc_lifted(&self, seen: &[Point2], clicks: &[Click]) -> SpaceShape {
        const SAME: f64 = 1e-6;
        let [o, _, _, facing] = self.frame;
        let click = |q: Point2| {
            clicks
                .iter()
                .rev()
                .find(|c| (c.at[0] - q[0]).abs() < SAME && (c.at[1] - q[1]).abs() < SAME)
        };
        let deep = clicks.last().map_or(o, |c| c.place);
        let place = |q: Point2| click(q).map_or_else(|| self.as_deep_as(q, deep), |c| c.place);
        let (start, end) = (place(seen[0]), place(seen[2]));
        let flat = SpaceShape::Arc {
            start,
            center: self.as_deep_as(seen[1], deep),
            end,
            normal: facing,
        };
        let on_lens = |p: Point3| dot(sub(p, o), facing).abs() < SAME;
        if self.plane.is_some() && on_lens(start) && on_lens(end) {
            return flat;
        }
        // its centre clicked: its plane is the centre's and the ends'
        if let Some(centre) = click(seen[1]) {
            let center = centre.place;
            let from = sub(start, center);
            let to = sub(end, center);
            let across = cross(from, to);
            if dot(across, across).sqrt() > 1e-9 {
                let n = unit(across);
                // as the tool saw it run round, seen from this side
                let (a, b, c) = (seen[0], seen[1], seen[2]);
                let long = (a[0] - b[0]) * (c[1] - b[1]) - (a[1] - b[1]) * (c[0] - b[0]) < 0.0;
                let way = if long { -1.0 } else { 1.0 };
                let r = dot(from, from).sqrt();
                return SpaceShape::Arc {
                    start,
                    center,
                    end: along(center, unit(to), r),
                    normal: n.map(|x| x * way),
                };
            }
            return flat;
        }
        // through the third click, whichever way it was clicked round
        let through = clicks.iter().rev().find(|c| {
            let is = |q: Point2| (c.at[0] - q[0]).abs() < SAME && (c.at[1] - q[1]).abs() < SAME;
            !is(seen[0]) && !is(seen[2])
        });
        match through.and_then(|t| circle_through(start, t.place, end)) {
            Some((center, normal)) => SpaceShape::Arc {
                start,
                center,
                end,
                normal,
            },
            None => flat,
        }
    }

    /// A circle a tool made on this lens (`center` and `radius` there), in
    /// space: square to the view, its centre where it was
    /// clicked, else as deep as the last click; as big as it was drawn there,
    /// where its rim's click is seen on its plane (true in perspective too),
    /// else the radius typed. Normal to a plane and clicked on it, on it.
    fn circle_lifted(&self, center: Point2, radius: f64, clicks: &[Click]) -> SpaceShape {
        const SAME: f64 = 1e-6;
        let [o, _, _, facing] = self.frame;
        let is =
            |c: &Click, q: Point2| (c.at[0] - q[0]).abs() < SAME && (c.at[1] - q[1]).abs() < SAME;
        let deep = clicks.last().map_or(o, |c| c.place);
        let middle = clicks
            .iter()
            .rev()
            .find(|c| is(c, center))
            .map_or_else(|| self.as_deep_as(center, deep), |c| c.place);
        // the rim's click: the last, where it is as far out as the radius
        let rim = clicks.last().filter(|c| {
            let d = (c.at[0] - center[0]).hypot(c.at[1] - center[1]);
            !is(c, center) && (d - radius).abs() <= SAME * radius.max(1.0)
        });
        let radius = match rim {
            Some(c) => {
                let on = self.as_deep_as(c.at, middle);
                let d = sub(on, middle);
                dot(d, d).sqrt()
            }
            None => radius,
        };
        SpaceShape::whole_circle(middle, facing, radius)
    }

    /// Tells a tool's points as this lens sees them, from `before`'s.
    pub fn from_lens(&self, before: &Lens, clicks: &[Click]) -> impl Fn(Point2) -> Point2 + use<> {
        let known: Vec<(Point2, Point2)> = clicks
            .iter()
            .map(|c| (c.at, self.to_sketch(c.place)))
            .collect();
        let (before, after) = (before.clone(), self.clone());
        move |q: Point2| {
            known
                .iter()
                .find(|(a, _)| (a[0] - q[0]).abs() < 1e-6 && (a[1] - q[1]).abs() < 1e-6)
                .map_or_else(|| after.to_sketch(before.on_lens(q)), |(_, b)| *b)
        }
    }
}

/// Where a click of a tool came down: what the tool saw, and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Click {
    pub at: Point2,
    pub place: Point3,
    /// The face it came down on, which it then stays on.
    pub face: Option<ElementRef>,
}

/// Duplicate of the model's edges and vertices into a 3D sketch: each where it is, the sketch's own and free of the model. The
/// engine sends every edge as a B-spline: one that is an arc of a circle comes
/// as an arc, a whole circle as one whole circle, its seam at the edge's vertex, anything else as it is; ends that meet are held coincident,
/// and an end at a whole circle's seam on the circle, so what was joined stays
/// joined as it is moved. `first` is how many curves the batch adds before
/// these (pending ids count from it). No `OnPlane`: the caller's batch has it.
pub fn copied_edges_ops(shapes: &[SpaceShape], first: usize) -> Vec<SketchOp> {
    use crate::autoconstrain::{at, constraint};
    let mut ops = vec![];
    let mut added = first;
    let mut ends: Vec<(Point3, GeoRef)> = vec![];
    let mut add = |ops: &mut Vec<SketchOp>, shape: SpaceShape| {
        ops.push(SketchOp::AddSpace {
            shape,
            construction: false,
        });
        added += 1;
        pending_geo(added - 1)
    };
    let end = |geo: GeoId, pos: PointPos| GeoRef { geo, pos };
    let mut holds = vec![];
    // each whole circle's seam, where an edge that met its vertex is held
    let mut rims: Vec<(Point3, GeoId)> = vec![];
    for shape in shapes {
        if let Some(r) = round_of(shape) {
            if !r.closed {
                let g = add(
                    &mut ops,
                    SpaceShape::Arc {
                        start: r.start,
                        center: r.center,
                        end: r.end,
                        normal: r.normal,
                    },
                );
                ends.push((r.start, end(g, PointPos::Start)));
                ends.push((r.end, end(g, PointPos::End)));
                continue;
            }
            // one whole circle, its seam where the edge's vertex is
            let g = add(
                &mut ops,
                SpaceShape::WholeCircle {
                    start: r.start,
                    center: r.center,
                    normal: r.normal,
                },
            );
            rims.push((r.start, g));
            continue;
        }
        match shape {
            SpaceShape::Point { at: p } => {
                let g = add(&mut ops, shape.clone());
                ends.push((*p, end(g, PointPos::Start)));
            }
            SpaceShape::Line { start, end: e } => {
                let g = add(&mut ops, shape.clone());
                ends.push((*start, end(g, PointPos::Start)));
                ends.push((*e, end(g, PointPos::End)));
            }
            SpaceShape::BSpline { poles, .. } => {
                let (Some(&s), Some(&e)) = (poles.first(), poles.last()) else {
                    continue;
                };
                let g = add(&mut ops, shape.clone());
                // a clamped curve ends at its end poles; a closed one's end
                // is held on its start below
                ends.push((s, end(g, PointPos::Start)));
                ends.push((e, end(g, PointPos::End)));
            }
            SpaceShape::Arc { .. }
            | SpaceShape::WholeCircle { .. }
            | SpaceShape::Circle { .. }
            | SpaceShape::Face => {}
        }
    }
    // the first copy's end at each place holds the others there
    const MEET: f64 = 1e-6;
    let mut placed: Vec<(Point3, GeoRef)> = vec![];
    for (p, r) in ends {
        match placed.iter().find(|(q, _)| {
            let d = sub(p, *q);
            dot(d, d) <= MEET * MEET
        }) {
            Some((_, held)) => holds.push(constraint(
                ConstraintKind::Coincident,
                &[at(held.geo, held.pos), at(r.geo, r.pos)],
                None,
            )),
            None => placed.push((p, r)),
        }
    }
    // and one at a whole circle's seam is held on the circle, which has no end
    // there to meet
    for (p, r) in &placed {
        for (q, circle) in &rims {
            let d = sub(*p, *q);
            if dot(d, d) <= MEET * MEET {
                holds.push(constraint(
                    ConstraintKind::PointOnCurve,
                    &[at(r.geo, r.pos), at(*circle, PointPos::None)],
                    None,
                ));
            }
        }
    }
    ops.extend(holds);
    ops
}

/// An edge sent as a B-spline that is an arc of a circle, or the whole circle.
struct Round {
    start: Point3,
    center: Point3,
    end: Point3,
    /// The way it runs round, from `start` to `end`.
    normal: Point3,
    closed: bool,
}

/// [`Round`] of `shape`: a rational B-spline every point of which is on one
/// circle (sampled), as the engine sends a circle's edge.
fn round_of(shape: &SpaceShape) -> Option<Round> {
    let SpaceShape::BSpline {
        poles,
        weights,
        knots,
        multiplicities,
        degree,
    } = shape
    else {
        return None;
    };
    if weights.is_empty() || *degree < 2 {
        return None;
    }
    let curve = crate::spline::Nurbs3::new(poles, weights, knots, multiplicities, *degree)?;
    let (lo, hi) = curve.range();
    let at = |t: f64| curve.at(lo + (hi - lo) * t);
    let (start, end) = (at(0.0), at(1.0));
    let gap = sub(end, start);
    let size = poles
        .iter()
        .map(|p| {
            let d = sub(*p, start);
            dot(d, d).sqrt()
        })
        .fold(0.0, f64::max);
    if size <= 0.0 {
        return None;
    }
    let closed = dot(gap, gap).sqrt() <= 1e-9 * size;
    let (b, c) = if closed {
        (at(1.0 / 3.0), at(2.0 / 3.0))
    } else {
        (at(0.5), end)
    };
    let (center, normal) = circle_through(start, b, c)?;
    let r = sub(start, center);
    let radius = dot(r, r).sqrt();
    const SAMPLES: usize = 64;
    let near = 1e-6 * radius;
    let on = (0..=SAMPLES).all(|i| {
        let d = sub(at(i as f64 / SAMPLES as f64), center);
        (dot(d, d).sqrt() - radius).abs() <= near && dot(d, normal).abs() <= near
    });
    on.then_some(Round {
        start,
        center,
        end,
        normal,
        closed,
    })
}

/// A view's sketch back as the engine holds it: to restore it (an undo inside
/// it).
pub fn restore_of(seen: &SketchState) -> Option<SketchOp> {
    let space = seen.space.as_deref()?;
    let mut truth = space.clone();
    let constraints = std::mem::take(&mut truth.relations);
    let geometry = seen
        .geometry
        .iter()
        .zip(&space.geometry)
        .map(|(item, shape)| {
            let mut item = item.clone();
            item.geometry = shape.top();
            item
        })
        .collect();
    Some(SketchOp::Restore {
        geometry,
        constraints,
        external: Some(seen.external_links.clone()),
        space: Some(Box::new(truth)),
        entities: Some(seen.entities.clone()),
        templates: Some(seen.templates.clone()),
    })
}

/// A curve's place at `q` as it is seen on `lens`: the point of it nearest there
/// on the lens, found along it.
pub fn on_shape_at(shape: &SpaceShape, lens: &Lens, q: Point2) -> Option<Point3> {
    let near = |p: Point3| {
        let s = lens.to_sketch(p);
        (s[0] - q[0]).hypot(s[1] - q[1])
    };
    match shape {
        SpaceShape::Point { at } => Some(*at),
        SpaceShape::Circle { center, .. } => Some(*center),
        SpaceShape::Arc { .. } | SpaceShape::WholeCircle { .. } => {
            on_shape_at(&shape.as_spline(), lens, q)
        }
        SpaceShape::Line { start, end } => {
            let (a, b) = (lens.to_sketch(*start), lens.to_sketch(*end));
            let d = [b[0] - a[0], b[1] - a[1]];
            let t = ((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1])
                / (d[0] * d[0] + d[1] * d[1]).max(1e-300);
            Some(along(*start, sub(*end, *start), t.clamp(0.0, 1.0)))
        }
        SpaceShape::BSpline {
            poles,
            weights,
            knots,
            multiplicities,
            degree,
        } => {
            let curve = crate::spline::Nurbs3::new(poles, weights, knots, multiplicities, *degree)?;
            let (lo, hi) = curve.range();
            const SAMPLES: usize = 256;
            let mut best = (lo, f64::INFINITY);
            for i in 0..=SAMPLES {
                let u = lo + (hi - lo) * i as f64 / SAMPLES as f64;
                let d = near(curve.at(u));
                if d < best.1 {
                    best = (u, d);
                }
            }
            // closer along it, between the samples
            let step = (hi - lo) / SAMPLES as f64;
            let (mut a, mut b) = ((best.0 - step).max(lo), (best.0 + step).min(hi));
            for _ in 0..40 {
                let (l, r) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
                if near(curve.at(l)) < near(curve.at(r)) {
                    b = r;
                } else {
                    a = l;
                }
            }
            Some(curve.at((a + b) / 2.0))
        }
        SpaceShape::Face => None,
    }
}

/// Where what a reference names is: a point, or a curve's ends; the origin at
/// the origin; nothing for an axis or a face.
fn ref_points(state: &SketchState, r: &GeoRef) -> Vec<Point3> {
    if r.geo.0 == -1 {
        return vec![[0.0; 3]];
    }
    let Some(shape) = shape_of(state, r.geo) else {
        return vec![];
    };
    let points = shape.points();
    let (first, last) = (points.first().copied(), points.last().copied());
    match r.pos {
        PointPos::Start => first.into_iter().collect(),
        PointPos::End => last.into_iter().collect(),
        _ => first.into_iter().chain(last).collect(),
    }
}

/// Every relation of a 3D sketch with the plane it is read on: what a view of
/// it shows (`constraints`) names none ([`Lens::seen`]).
fn every_relation(state: &SketchState) -> &[Constraint] {
    match state.space.as_deref() {
        Some(space) if !space.relations.is_empty() => &space.relations,
        _ => &state.constraints,
    }
}

/// The plane relation `id` of a 3D sketch is read on.
pub fn plane_read_on(state: &SketchState, id: ConstraintId) -> Option<&SpacePlane> {
    let c = every_relation(state).iter().find(|c| c.id == id)?;
    plane_of(state, c)
}

fn plane_of<'a>(state: &'a SketchState, c: &Constraint) -> Option<&'a SpacePlane> {
    let k = c.third.and_then(|r| r.geo.as_plane())?;
    state.space.as_deref()?.planes.get(k)
}

/// One of the part's own axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    /// The axis `d` runs along, either way; none where it is at an angle to
    /// all three.
    fn of(d: Point3) -> Option<Axis> {
        let d = unit(d);
        [Axis::X, Axis::Y, Axis::Z]
            .into_iter()
            .zip(d)
            .find(|(_, x)| x.abs() > 1.0 - 1e-9)
            .map(|(a, _)| a)
    }
}

/// The axis a Horizontal or a Vertical read on `plane` runs along there: X for
/// a Horizontal on the Top Plane, Z for a Vertical on the Front.
pub fn runs_along(plane: &SpacePlane, kind: ConstraintKind) -> Option<Axis> {
    match kind {
        ConstraintKind::Horizontal => Axis::of(plane.frame[1]),
        ConstraintKind::Vertical => Axis::of(plane.frame[2]),
        _ => None,
    }
}

/// The axis a Horizontal or a Vertical read on `plane` makes its two points
/// the same in: Y for a Horizontal on the Top Plane.
pub fn same_in(plane: &SpacePlane, kind: ConstraintKind) -> Option<Axis> {
    Axis::of(evened(plane, kind)?)
}

/// The way a Horizontal or a Vertical read on `plane` leaves no distance
/// between its points: all it holds, so one from each of two planes makes a
/// line run along an axis.
fn evened(plane: &SpacePlane, kind: ConstraintKind) -> Option<Point3> {
    match kind {
        ConstraintKind::Horizontal => Some(plane.frame[2]),
        ConstraintKind::Vertical => Some(plane.frame[1]),
        _ => None,
    }
}

/// What a Horizontal or a Vertical would add to those its line or two points
/// have already, on whichever planes ([`adds`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Adds {
    Something,
    /// Those on other planes hold it already.
    Nothing,
    /// The two points could only come to one.
    OnePoint,
}

/// What `kind` read on `plane` adds to a line (`first` alone) or two points.
pub(crate) fn adds(
    state: &SketchState,
    plane: &SpacePlane,
    kind: ConstraintKind,
    first: GeoRef,
    second: Option<GeoRef>,
) -> Adds {
    const NONE: f64 = 1e-9;
    let Some(way) = evened(plane, kind).map(unit) else {
        return Adds::Something;
    };
    let same = |c: &Constraint| {
        (c.first == first && c.second == second)
            || (second == Some(c.first) && c.second == Some(first))
    };
    // the ways held already, square to each other
    let mut held: Vec<Point3> = vec![];
    let beyond = |d: Point3, held: &[Point3]| -> Option<Point3> {
        let left = held.iter().fold(d, |d, h| along(d, *h, -dot(d, *h)));
        (dot(left, left).sqrt() > NONE).then(|| unit(left))
    };
    for c in every_relation(state).iter().filter(|c| same(c)) {
        if let Some(d) = plane_of(state, c).and_then(|p| evened(p, c.kind))
            && let Some(d) = beyond(unit(d), &held)
        {
            held.push(d);
        }
    }
    let Some(new) = beyond(way, &held) else {
        return Adds::Nothing;
    };
    match held[..] {
        [] => Adds::Something,
        // one way left for them to be apart: they must be apart along it now,
        // or the solver could only bring them together
        [one] => {
            let left = cross(one, new);
            let ends: Vec<Point3> = match second {
                Some(s) => [first, s]
                    .iter()
                    .filter_map(|r| ref_points(state, r).first().copied())
                    .collect(),
                None => ref_points(state, &first),
            };
            match ends[..] {
                [a, b] if dot(sub(b, a), left).abs() < 1e-6 => Adds::OnePoint,
                _ => Adds::Something,
            }
        }
        _ => Adds::OnePoint,
    }
}

/// A reference's shape, of the sketch's own curves or its externals.
pub fn shape_of(state: &SketchState, geo: GeoId) -> Option<&SpaceShape> {
    let space = state.space.as_deref()?;
    if geo.0 >= 0 {
        space.geometry.get(geo.0 as usize)
    } else if geo.is_external() {
        space.external.get((-3 - geo.0) as usize)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{Constraint, Geometry, GeometryItem, Space};

    fn top_plane() -> SpacePlane {
        SpacePlane {
            object: None,
            label: "Top Plane".into(),
            frame: [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        }
    }

    fn top() -> Lens {
        let plane = top_plane();
        Lens {
            frame: plane.frame,
            eye: None,
            plane: Some(plane),
        }
    }

    /// Looking along +y from the front: no plane of the part.
    fn aslant() -> Lens {
        let s = std::f64::consts::FRAC_1_SQRT_2;
        Lens {
            frame: [[0.0; 3], [s, s, 0.0], [0.0, 0.0, 1.0], [s, -s, 0.0]],
            eye: None,
            plane: None,
        }
    }

    fn state() -> SketchState {
        let shapes = vec![SpaceShape::Line {
            start: [0.0, 0.0, 10.0],
            end: [10.0, 0.0, 30.0],
        }];
        SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: shapes[0].top(),
                construction: false,
            }],
            constraints: vec![
                Constraint {
                    id: ConstraintId(0),
                    kind: ConstraintKind::DistanceX,
                    first: GeoRef {
                        geo: GeoId(0),
                        pos: PointPos::None,
                    },
                    second: None,
                    third: Some(GeoRef {
                        geo: GeoId::plane(0),
                        pos: PointPos::None,
                    }),
                    value: Some(10.0),
                    name: None,
                    driving: true,
                    active: true,
                    label: None,
                    expression: None,
                },
                Constraint {
                    id: ConstraintId(1),
                    kind: ConstraintKind::Fix,
                    first: GeoRef {
                        geo: GeoId(0),
                        pos: PointPos::Start,
                    },
                    second: None,
                    third: None,
                    value: None,
                    name: None,
                    driving: true,
                    active: true,
                    label: None,
                    expression: None,
                },
            ],
            space: Some(Box::new(Space {
                geometry: shapes,
                planes: vec![top_plane()],
                ..Default::default()
            })),
            ..Default::default()
        }
    }

    #[test]
    fn a_view_sees_each_point_where_it_is_drawn() {
        let s = aslant().seen(&state());
        let Geometry::Line { start, end } = s.geometry[0].geometry else {
            panic!();
        };
        assert!((start[0] - 0.0).abs() < 1e-9 && (start[1] - 10.0).abs() < 1e-9);
        assert!((end[0] - 10.0 * std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-9);
        assert!((end[1] - 30.0).abs() < 1e-9);
    }

    #[test]
    fn a_relation_on_a_plane_shows_from_any_view_and_is_kept_with_its_plane() {
        let from_above = top().seen(&state());
        assert_eq!(from_above.constraints.len(), 2);
        assert_eq!(
            from_above.constraints[0].third, None,
            "the lens is its plane"
        );
        assert_eq!(top().elsewhere(&from_above, ConstraintId(0)), None);
        let aside = aslant().seen(&state());
        assert_eq!(aside.constraints.len(), 2);
        assert_eq!(aside.constraints[0].third, None);
        assert_eq!(aslant().elsewhere(&aside, ConstraintId(0)), Some(0));
        assert_eq!(aslant().elsewhere(&aside, ConstraintId(1)), None);
        // seen again, and sent back, it is all there
        let again = top().seen(&aside);
        assert_eq!(again.constraints.len(), 2);
        let Some(SketchOp::Restore { constraints, .. }) = restore_of(&aside) else {
            panic!();
        };
        assert_eq!(constraints.len(), 2);
        assert_eq!(
            constraints[0].third.and_then(|r| r.geo.as_plane()),
            Some(0),
            "with its plane"
        );
    }

    #[test]
    fn a_dimension_on_another_plane_is_drawn_on_it_at_its_points_height() {
        // the line's start to its end, read across the Top Plane: 10
        let truth = state();
        let plane = top_plane();
        let on_top = crate::SketchModel::new(Lens::square_on(&plane).seen(&truth));
        let view = aslant();
        let got = view
            .dim_elsewhere(&on_top, &truth, &plane, ConstraintId(0), 0.1)
            .unwrap();
        // seen from here, what it measures runs across x, foreshortened, level
        let flat = crate::dimension::layout(
            &on_top,
            &DimSpec::from_constraint(&on_top.state.constraints[0]).unwrap(),
            [5.0, -5.0],
            0.1,
        )
        .unwrap();
        assert!(!flat.lines.is_empty());
        assert!(!got.lines.is_empty());
        // its value at the height of the line's start, not on the plane below
        assert!(
            (got.text_at[1] - 10.0).abs() < 1e-9,
            "at its height: {:?}",
            got.text_at
        );
        // the line's end is higher: a line up to it, ending where it is drawn
        let end = view.to_sketch([10.0, 0.0, 30.0]);
        assert!(
            got.lines
                .iter()
                .any(|l| (l[1][0] - end[0]).abs() < 1e-9 && (l[1][1] - end[1]).abs() < 1e-9),
            "{:?}",
            got.lines
        );
    }

    #[test]
    fn what_is_made_goes_where_it_was_clicked() {
        let clicks = [
            Click {
                at: [1.0, 2.0],
                place: [1.0, 2.0, 50.0],
                face: None,
            },
            Click {
                at: [3.0, 4.0],
                place: [3.0, 4.0, 60.0],
                face: None,
            },
        ];
        let out = top().lifted(
            vec![SketchOp::AddGeometry {
                geometry: Geometry::Line {
                    start: [1.0, 2.0],
                    end: [3.0, 4.0],
                },
                construction: false,
            }],
            &clicks,
            None,
        );
        let SketchOp::OnPlane { plane: Some(_) } = &out[0] else {
            panic!("{out:?}");
        };
        let SketchOp::AddSpace { shape, .. } = &out[1] else {
            panic!("{out:?}");
        };
        assert_eq!(shape.points(), vec![[1.0, 2.0, 50.0], [3.0, 4.0, 60.0]]);
    }

    #[test]
    fn an_end_on_a_face_stays_on_it_and_a_level_needs_a_plane() {
        let face = ElementRef {
            object: cad_core::ids::ObjectName("Part".into()),
            element: cad_core::ids::ElementName("Face3".into()),
        };
        let clicks = [Click {
            at: [1.0, 2.0],
            place: [1.0, 2.0, 50.0],
            face: Some(face),
        }];
        let out = aslant().lifted(
            vec![
                SketchOp::AddGeometry {
                    geometry: Geometry::Point { at: [1.0, 2.0] },
                    construction: false,
                },
                SketchOp::AddConstraint {
                    kind: ConstraintKind::Horizontal,
                    first: GeoRef {
                        geo: pending_geo(0),
                        pos: PointPos::Start,
                    },
                    second: None,
                    third: None,
                    value: None,
                    driving: true,
                    picked_first: None,
                },
            ],
            &clicks,
            None,
        );
        assert!(
            !out.iter().any(|o| matches!(
                o,
                SketchOp::AddConstraint {
                    kind: ConstraintKind::Horizontal,
                    ..
                }
            )),
            "{out:?}"
        );
        assert!(out.iter().any(|o| matches!(
            o,
            SketchOp::AddConstraint {
                kind: ConstraintKind::PointOnCurve,
                ..
            }
        )));
        assert!(matches!(out[1], SketchOp::AddSpace { .. }));
        assert!(matches!(out[2], SketchOp::AddExternal { .. }));
    }

    #[test]
    fn a_curve_through_clicks_passes_through_them_in_space() {
        let clicks: Vec<Click> = [
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 20.0],
            [20.0, 5.0, 0.0],
            [30.0, 5.0, 40.0],
        ]
        .iter()
        .map(|p| Click {
            at: [p[0], p[1]],
            place: *p,
            face: None,
        })
        .collect();
        let out = top().lifted(
            vec![SketchOp::AddGeometry {
                geometry: crate::spline::interpolate(
                    &clicks.iter().map(|c| c.at).collect::<Vec<_>>(),
                )
                .unwrap(),
                construction: false,
            }],
            &clicks,
            Some(&clicks),
        );
        let SketchOp::AddSpace {
            shape:
                SpaceShape::BSpline {
                    poles,
                    weights,
                    knots,
                    multiplicities,
                    degree,
                },
            ..
        } = &out[1]
        else {
            panic!("{out:?}");
        };
        let c = crate::spline::Nurbs3::new(poles, weights, knots, multiplicities, *degree).unwrap();
        let on = |p: [f64; 3]| {
            (0..=2000).any(|i| {
                let q = c.at(i as f64 / 2000.0);
                dot(sub(q, p), sub(q, p)).sqrt() < 0.05
            })
        };
        for k in &clicks {
            assert!(on(k.place), "{:?}", k.place);
        }
    }

    #[test]
    fn perspective_sees_a_point_through_the_eye() {
        let mut lens = top();
        lens.eye = Some([0.0, 0.0, 100.0]);
        // twice as far from the eye as the lens: half as far off the axis
        let q = lens.to_sketch([10.0, 0.0, -100.0]);
        assert!((q[0] - 5.0).abs() < 1e-9, "{q:?}");
        let back = lens.as_deep_as(q, [0.0, 0.0, -100.0]);
        assert!((back[0] - 10.0).abs() < 1e-9 && (back[2] + 100.0).abs() < 1e-9);
    }

    #[test]
    fn a_curve_is_found_where_it_is_seen() {
        let shape = SpaceShape::Line {
            start: [0.0, 0.0, 0.0],
            end: [10.0, 0.0, 100.0],
        };
        let p = on_shape_at(&shape, &top(), [5.0, 1.0]).unwrap();
        assert!((p[2] - 50.0).abs() < 1e-9, "{p:?}");
        let curve = crate::spline::interpolate_space(&[
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 30.0],
            [20.0, 0.0, 0.0],
        ])
        .unwrap();
        let p = on_shape_at(&curve, &top(), [10.0, 1.0]).unwrap();
        assert!((p[2] - 30.0).abs() < 0.5, "{p:?}");
    }

    fn click(at: Point2, place: Point3) -> Click {
        Click {
            at,
            place,
            face: None,
        }
    }

    fn made_arc(lens: &Lens, g: Geometry, clicks: &[Click]) -> (Point3, Point3, Point3, Point3) {
        let out = lens.lifted(
            vec![SketchOp::AddGeometry {
                geometry: g,
                construction: false,
            }],
            clicks,
            None,
        );
        let SketchOp::AddSpace {
            shape:
                SpaceShape::Arc {
                    start,
                    center,
                    end,
                    normal,
                },
            ..
        } = &out[1]
        else {
            panic!("{out:?}");
        };
        (*start, *center, *end, *normal)
    }

    #[test]
    fn an_arc_on_a_plane_is_on_it_and_seen_from_above_it_is_a_sketchs_arc() {
        let g = Geometry::Arc {
            center: [0.0, 0.0],
            radius: 10.0,
            start_angle: 0.0,
            end_angle: std::f64::consts::FRAC_PI_2,
        };
        let clicks = [
            click([10.0, 0.0], [10.0, 0.0, 0.0]),
            click([0.0, 10.0], [0.0, 10.0, 0.0]),
        ];
        let (start, center, end, normal) = made_arc(&top(), g.clone(), &clicks);
        assert_eq!(center, [0.0; 3]);
        assert_eq!(normal, [0.0, 0.0, 1.0]);
        let shape = SpaceShape::Arc {
            start,
            center,
            end,
            normal,
        };
        let lens = top();
        let Geometry::Arc { radius, .. } = shape.seen(|p| lens.to_sketch(p)) else {
            panic!("square on, a sketch's arc");
        };
        assert!((radius - 10.0).abs() < 1e-9);
        // from aside it is what it looks like, its ends where they are
        let lens = aslant();
        let Geometry::BSpline { poles, .. } = shape.seen(|p| lens.to_sketch(p)) else {
            panic!("aside, no circle");
        };
        assert_eq!(poles[0], lens.to_sketch(start));
        assert_eq!(*poles.last().unwrap(), lens.to_sketch(end));
    }

    #[test]
    fn an_arc_in_a_turned_view_goes_through_where_its_clicks_came_down() {
        let lens = aslant();
        // its three clicks at three depths: start, end, then the point it passes
        let places = [[10.0, 0.0, 0.0], [-5.0, 8.0, 0.0], [6.0, 6.0, 2.0]];
        let seen: Vec<Point2> = places.iter().map(|p| lens.to_sketch(*p)).collect();
        let clicks: Vec<Click> = seen
            .iter()
            .zip(&places)
            .map(|(q, p)| click(*q, *p))
            .collect();
        let g = crate::geometry::arc_through(seen[0], seen[1], seen[2])
            .unwrap()
            .0;
        let Geometry::Arc {
            center: c,
            radius: r,
            start_angle,
            end_angle,
        } = g
        else {
            panic!();
        };
        let round = |a: f64| [c[0] + r * a.cos(), c[1] + r * a.sin()];
        let (s, e) = (round(start_angle), round(end_angle));
        // the tool's own ends are the clicks
        let near = |a: Point2, b: Point2| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6;
        assert!(near(s, seen[0]) || near(s, seen[1]));
        assert!(near(e, seen[0]) || near(e, seen[1]));
        let (start, center, end, normal) = made_arc(&lens, g, &clicks);
        let dist = |a: Point3, b: Point3| dot(sub(a, b), sub(a, b)).sqrt();
        let radius = dist(start, center);
        assert!((dist(end, center) - radius).abs() < 1e-6);
        assert!(
            (dist(places[2], center) - radius).abs() < 1e-6,
            "through it"
        );
        assert!(
            dot(sub(places[2], center), normal).abs() < 1e-6,
            "in its plane"
        );
        // it runs round through the third click: the point is on the arc's way
        let shape = SpaceShape::Arc {
            start,
            center,
            end,
            normal,
        };
        let Some(hit) = on_shape_at(&shape, &lens, seen[2]) else {
            panic!();
        };
        assert!(dist(hit, places[2]) < 1e-3, "{hit:?}");
    }
}
