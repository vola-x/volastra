//! A sketch drawn by shapes, relations and dimensions, as a person would say
//! it: shapes with names, relations between the names, dimensions with
//! values or expressions. Made into the engine's operations
//! ([`cad_protocol::sketch::SketchOp`]), and an engine's sketch said
//! back the same way ([`describe`]).
//!
//! Lengths are millimetres and angles degrees, as every value a user types;
//! the protocol's radians are kept inside.

use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, GeometryItem, Point2,
    Point3, PointPos, SketchOp, SketchState, SolveStatus, Space, SpaceShape, pending_geo,
};
use cad_sketch::spline::{interpolate, interpolate_space};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// How near two ends are to be one point, mm.
const SAME: f64 = 1e-6;

/// What a name stands for: a curve, and the points of it that have names of
/// their own.
#[derive(Clone, Debug)]
struct Named {
    geo: GeoId,
    /// A point on its own: its name alone is the point.
    point: bool,
    /// A spline's control points, in order: the circles on them.
    poles: Vec<GeoId>,
    /// Drawn from its end to its start (an arc through three points,
    /// clockwise): its start and end are as they were said.
    turned: bool,
}

impl Named {
    fn of(item: &GeometryItem, poles: Vec<GeoId>) -> Named {
        Named {
            geo: item.id,
            point: matches!(item.geometry, Geometry::Point { .. }),
            poles,
            turned: false,
        }
    }
}

/// What stands for a control point of a spline drawn by the batch until it is
/// in: the sketch makes its circle then ([`Drawing::controls`]). Clear of the
/// protocol's own pending ids, and of a sketch's many externals.
pub fn pending_control(i: usize) -> GeoId {
    GeoId(-900_000 - i as i32)
}

/// A spline's control points' circles, in order.
pub fn poles_of(state: &SketchState, curve: GeoId) -> Vec<GeoId> {
    state
        .constraints
        .iter()
        .filter(|c| {
            c.kind == ConstraintKind::InternalAlignment
                && c.first.pos == PointPos::Mid
                && c.second.map(|s| s.geo) == Some(curve)
        })
        .map(|c| c.first.geo)
        .collect()
}

/// Every control point's circle in a sketch, by the name it is asked by.
fn poles_said(state: &SketchState) -> BTreeMap<GeoId, String> {
    state
        .geometry
        .iter()
        .filter(|g| matches!(g.geometry, Geometry::BSpline { .. }))
        .flat_map(|g| {
            poles_of(state, g.id)
                .into_iter()
                .enumerate()
                .map(|(k, pole)| (pole, format!("Geo{}.{}", g.id.0, k + 1)))
        })
        .collect()
}

/// Where a curve added by the batch has its ends, as drawn, in space: a
/// sketch on a plane's at z 0, so that a 3D sketch's curves drawn on
/// different planes are joined only where they really meet.
#[derive(Clone, Copy, Debug)]
struct Ends {
    geo: GeoId,
    start: Point3,
    end: Point3,
    /// A spline, whose own two ends may meet.
    spline: bool,
    /// Held where it is by the model (a projected curve's): never joined to
    /// another so held, nor to the origin.
    held: bool,
}

/// What was asked of a sketch, as the engine's operations.
#[derive(Debug, Default)]
pub struct Drawing {
    /// Shapes, one batch.
    pub ops: Vec<SketchOp>,
    /// Relations, a batch after them: of a spline's control points too, which
    /// are there once it is.
    pub related: Vec<SketchOp>,
    /// The control points [`pending_control`] stands for: the spline, as the
    /// batch numbers it, and which of its points.
    pub controls: Vec<(GeoId, usize)>,
    /// The dimensions, a batch after them: each the operation and the
    /// expression it follows.
    pub dimensions: Vec<(SketchOp, Option<String>)>,
    names: BTreeMap<String, Named>,
    /// The names the batch gave, in the order of its shapes.
    pub made: Vec<String>,
    added: usize,
    ends: Vec<Ends>,
    centres: Vec<(GeoId, Point2)>,
    /// A 3D sketch (the Curves too): it has no origin to join to, and its
    /// curves' ends are where they are in space.
    space: bool,
    /// In a 3D sketch, the plane the batch's flat shapes are drawn on
    /// (origin, x, y); none, its shapes are given in space, `[x, y, z]`.
    frame: Option<[Point3; 3]>,
    /// The ends a relation joins already.
    joined: Vec<(GeoRef, GeoRef)>,
    /// Where the curves a sketch had have theirs: related as the batch's
    /// own are, and joined to nothing.
    had: Vec<Ends>,
    /// The joins it had, each by its relation.
    held: Vec<(ConstraintId, GeoRef, GeoRef)>,
    /// Of those, what a relation asked for holds already: taken out, or the
    /// sketch would say one thing twice.
    pub gone: Vec<ConstraintId>,
}

/// What a value may be: a number, or an expression of the document's
/// variables ("=width/2").
pub type Values<'a> = &'a dyn Fn(&str, bool) -> Result<f64, String>;

/// Reads `value` (an angle's where `angle`): what it comes to, and the
/// expression it follows.
pub fn value(v: &Value, angle: bool, values: Values) -> Result<(f64, Option<String>), String> {
    match v {
        Value::Number(n) => n
            .as_f64()
            .filter(|n| n.is_finite())
            .map(|n| (n, None))
            .ok_or_else(|| "not a number".into()),
        Value::String(s) => {
            let text = s.trim();
            let n = values(text, angle)?;
            // a plain number with its unit ("12 mm") follows nothing
            Ok((n, text.starts_with('=').then(|| text.to_owned())))
        }
        _ => Err(format!("{v} is not a number or an expression")),
    }
}

/// Every shape there is.
pub const SHAPES: &[&str] = &[
    "point",
    "line",
    "polyline",
    "rectangle",
    "circle",
    "arc",
    "ellipse",
    "spline",
    "slot",
    "polygon",
    "text",
];

/// A list, or the one thing of it given alone.
fn listed<'a>(v: &'a Value, what: &str) -> Result<&'a [Value], String> {
    match v {
        Value::Array(list) => Ok(list),
        Value::Object(_) => Ok(std::slice::from_ref(v)),
        _ => Err(format!("{what} is a list")),
    }
}

/// `center` as `centre`.
fn spelt(v: Value) -> Value {
    match v {
        Value::Object(mut m) => {
            if let Some(c) = m.remove("center") {
                m.insert("centre".into(), c);
            }
            Value::Object(m)
        }
        v => v,
    }
}

fn number(v: &Value, what: &str) -> Result<f64, String> {
    v.as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| format!("{what}: {v} is not a number"))
}

fn point(v: &Value, what: &str) -> Result<Point2, String> {
    match v.as_array().map(Vec::as_slice) {
        Some([x, y]) => Ok([number(x, what)?, number(y, what)?]),
        _ => Err(format!("{what}: {v} is not a point [x, y]")),
    }
}

fn same(a: Point2, b: Point2) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < SAME
}

fn same3(a: Point3, b: Point3) -> bool {
    far(a, b) < SAME
}

fn far(a: Point3, b: Point3) -> f64 {
    let d = minus(a, b);
    dot(d, d).sqrt()
}

fn minus(a: Point3, b: Point3) -> Point3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Point3, b: Point3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point3, b: Point3) -> Point3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: Point3) -> Option<Point3> {
    let l = dot(a, a).sqrt();
    (l > 1e-12).then(|| [a[0] / l, a[1] / l, a[2] / l])
}

impl Drawing {
    /// A sketch being changed: what it has already is named by its numbers
    /// (`Geo0`).
    pub fn of(state: &SketchState) -> Drawing {
        let mut d = Drawing::default();
        for g in &state.geometry {
            let poles = match g.geometry {
                Geometry::BSpline { .. } => poles_of(state, g.id),
                _ => vec![],
            };
            d.names
                .insert(format!("Geo{}", g.id.0), Named::of(g, poles));
            d.had.extend(d.ends_at(g.id, &g.geometry));
        }
        for c in &state.constraints {
            let Some(second) = c.second.filter(|_| c.active) else {
                continue;
            };
            if c.kind == ConstraintKind::Coincident {
                d.held.push((c.id, c.first, second));
            }
            if joins(c.kind) {
                d.joined.push((c.first, second));
            }
        }
        d
    }

    /// A 3D sketch being changed (the Curves too): what it has is named by
    /// its numbers, its curves' ends where they are in space. `frame`, the
    /// plane its flat shapes are drawn on; none, its shapes are given in space.
    pub fn of_space(state: &SketchState, frame: Option<[Point3; 3]>) -> Drawing {
        let mut d = Drawing::of(state);
        d.space = true;
        d.frame = frame;
        d.had = match state.space.as_deref() {
            Some(space) => state
                .geometry
                .iter()
                .zip(&space.geometry)
                .filter_map(|(g, shape)| space_ends(g.id, shape))
                .collect(),
            None => vec![],
        };
        d
    }

    /// Whether its shapes are given in space, `[x, y, z]`: a 3D sketch drawn
    /// on no plane.
    pub fn in_space(&self) -> bool {
        self.space && self.frame.is_none()
    }

    /// Where a point drawn flat is in space.
    fn up(&self, p: Point2) -> Point3 {
        match self.frame {
            None => [p[0], p[1], 0.0],
            Some([o, x, y]) => [
                o[0] + p[0] * x[0] + p[1] * y[0],
                o[1] + p[0] * x[1] + p[1] * y[1],
                o[2] + p[0] * x[2] + p[1] * y[2],
            ],
        }
    }

    /// A flat curve's ends, where they are in space.
    fn ends_at(&self, geo: GeoId, geometry: &Geometry) -> Option<Ends> {
        let (a, b, spline) = ends_of(geometry)?;
        Some(Ends {
            geo,
            start: self.up(a),
            end: self.up(b),
            spline,
            held: false,
        })
    }

    /// A curve the sketch has, under a name of its own (what Project
    /// brought in).
    pub fn name(&mut self, name: &str, item: &GeometryItem) {
        self.names.insert(name.to_owned(), Named::of(item, vec![]));
        // its ends are where ends drawn there are joined
        let ends = self.ends_at(item.id, &item.geometry);
        self.ends.extend(ends.map(|e| Ends { held: true, ..e }));
    }

    /// A model element linked into the sketch (an external: a face, an edge,
    /// a vertex), under the text a relation names it by (`Block:Face3`), so
    /// relations hold to it as the app's do to a face clicked. A vertex is a point.
    pub fn name_external(&mut self, name: &str, geo: GeoId, point: bool) {
        self.names.insert(
            name.to_owned(),
            Named {
                geo,
                point,
                poles: vec![],
                turned: false,
            },
        );
    }

    /// A curve of a 3D sketch, under a name of its own (a model edge
    /// duplicated into it): free, so ends drawn at its ends are joined to it.
    pub fn name_space(&mut self, name: &str, geo: GeoId, shape: &SpaceShape) {
        self.names.insert(
            name.to_owned(),
            Named {
                geo,
                point: matches!(shape, SpaceShape::Point { .. }),
                poles: vec![],
                turned: false,
            },
        );
        self.ends.extend(space_ends(geo, shape));
    }

    /// The curve `name` is.
    pub fn curve(&self, name: &str) -> Result<GeoId, String> {
        self.names
            .get(name.trim())
            .map(|n| n.geo)
            .ok_or_else(|| format!("There is no shape called {name}"))
    }

    fn add(&mut self, name: &str, geometry: Geometry, construction: bool) -> GeoId {
        let geo = pending_geo(self.added);
        self.added += 1;
        let ends = self.ends_at(geo, &geometry);
        self.ends.extend(ends);
        if let Geometry::Arc { center, .. }
        | Geometry::Circle { center, .. }
        | Geometry::Ellipse { center, .. } = &geometry
            && !self.space
        {
            self.centres.push((geo, *center));
        }
        let mut poles = vec![];
        if let Geometry::BSpline { poles: at, .. } = &geometry {
            for k in 0..at.len() {
                poles.push(pending_control(self.controls.len()));
                self.controls.push((geo, k));
            }
        }
        self.names.insert(
            name.to_owned(),
            Named {
                geo,
                point: matches!(geometry, Geometry::Point { .. }),
                poles,
                turned: false,
            },
        );
        self.made.push(name.to_owned());
        self.ops.push(SketchOp::AddGeometry {
            geometry,
            construction,
        });
        geo
    }

    fn relate(&mut self, kind: ConstraintKind, refs: &[GeoRef]) {
        if let [a, b, ..] = refs
            && joins(kind)
        {
            self.joined.push((*a, *b));
        }
        self.related.push(SketchOp::AddConstraint {
            kind,
            first: refs[0],
            second: refs.get(1).copied(),
            third: refs.get(2).copied(),
            value: None,
            driving: true,
            picked_first: None,
        });
    }

    /// Two curves tangent or alike in curvature: at their ends where they
    /// share one, as the app relates them, which holds the ends together too.
    /// Of the whole curves it would be held to the join and to the touch
    /// both, which says one thing twice.
    fn smooth(&mut self, kind: ConstraintKind, refs: &[GeoRef]) {
        let [a, b] = refs else {
            return self.relate(kind, refs);
        };
        let of = |r: &GeoRef| -> Vec<(GeoRef, Point3)> {
            self.had
                .iter()
                .chain(&self.ends)
                .filter(|e| e.geo == r.geo)
                .flat_map(|e| [(start(e.geo), e.start), (end(e.geo), e.end)])
                .filter(|(at, _)| r.pos == PointPos::None || r.pos == at.pos)
                .collect()
        };
        let mut meet = None;
        for (ra, pa) in of(a) {
            for (rb, pb) in of(b) {
                let together = same3(pa, pb) || self.same_point(ra, rb);
                // of two meetings, the one no such relation has yet
                let taken = self.related.iter().any(|o| {
                    matches!(o, SketchOp::AddConstraint { kind: k, first, second: Some(s), .. }
                        if smooths(*k) && (*first, *s) == (ra, rb))
                });
                if meet.is_none() && together && !taken {
                    meet = Some([ra, rb]);
                }
            }
        }
        let Some([ra, rb]) = meet else {
            return self.relate(kind, refs);
        };
        let pair = |x: GeoRef, y: GeoRef| (x, y) == (ra, rb) || (y, x) == (ra, rb);
        self.related.retain(|o| {
            !matches!(o, SketchOp::AddConstraint { kind: ConstraintKind::Coincident, first, second: Some(s), .. }
                if pair(*first, *s))
        });
        self.gone.extend(
            self.held
                .iter()
                .filter(|(_, x, y)| pair(*x, *y))
                .map(|(c, ..)| *c),
        );
        self.relate(kind, &[ra, rb]);
    }

    fn line(&mut self, name: &str, start: Point2, end: Point2, construction: bool) -> GeoId {
        self.add(name, Geometry::Line { start, end }, construction)
    }

    /// Adds the shapes of a list, each an object of one shape, its name and
    /// whether it is construction.
    pub fn shapes(&mut self, list: &Value) -> Result<(), String> {
        let list = listed(list, "shapes")?;
        for (i, v) in list.iter().enumerate() {
            let Some(o) = v.as_object() else {
                return Err(format!("shape {}: {v} is not an object", i + 1));
            };
            self.shape(i, o)
                .map_err(|e| format!("shape {}: {e}", i + 1))?;
        }
        Ok(())
    }

    fn shape(&mut self, i: usize, o: &Map<String, Value>) -> Result<(), String> {
        let construction = match o.get("construction") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(v) => return Err(format!("construction: {v} is not true or false")),
        };
        let mut kinds = o.keys().filter(|k| SHAPES.contains(&k.as_str()));
        let kind = kinds.next().ok_or_else(|| {
            match o
                .keys()
                .find(|k| !matches!(k.as_str(), "name" | "construction" | "closed"))
            {
                Some(k) => format!("there is no shape {k}: {}", SHAPES.join(", ")),
                None => "it has no shape".into(),
            }
        })?;
        if let Some(more) = kinds.next() {
            return Err(format!("it is a {kind} and a {more}: one shape each"));
        }
        // written flat, what it is given is beside it: {"circle": [x, y],
        // "radius": 6}
        let beside: Vec<&String> = o
            .keys()
            .filter(|k| {
                *k != kind
                    && !matches!(k.as_str(), "name" | "construction")
                    && !(k.as_str() == "closed" && kind == "polyline")
            })
            .collect();
        let whole = beside.is_empty().then(|| o[kind].clone());
        let given = match whole {
            Some(v) => v,
            None => {
                let mut m = match &o[kind] {
                    Value::Object(m) => m.clone(),
                    v if v.as_array().is_some_and(|a| {
                        (a.len() == 2 || a.len() == 3 && self.in_space())
                            && a.iter().all(Value::is_number)
                    }) =>
                    {
                        Map::from_iter([("centre".to_owned(), v.clone())])
                    }
                    v if beside.iter().any(|k| k.as_str() == "to") && kind == "slot" => {
                        Map::from_iter([("from".to_owned(), v.clone())])
                    }
                    // {"text": "ABC", "at": [x, y], "height": 8}
                    v @ Value::String(_) if kind == "text" => {
                        Map::from_iter([("text".to_owned(), v.clone())])
                    }
                    _ => return Err(format!("{} goes inside {kind}", beside[0])),
                };
                for k in beside {
                    m.insert(k.clone(), o[k].clone());
                }
                Value::Object(m)
            }
        };
        let given = spelt(given);

        let name = match o.get("name") {
            Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_owned(),
            None => format!("{kind}{}", i + 1),
            Some(v) => return Err(format!("name: {v} is not a name")),
        };
        if name.contains('.') || matches!(name.as_str(), "origin" | "x_axis" | "y_axis") {
            return Err(format!("{name} cannot be a name"));
        }
        if self.names.contains_key(&name) {
            return Err(format!("there is a {name} already"));
        }
        let v = &given;
        if self.in_space() {
            return self.space_shape(kind, &name, v, o, construction);
        }
        let get = |k: &str| -> Result<&Value, String> {
            v.get(k).ok_or_else(|| format!("{kind} needs {k}"))
        };
        let only = |keys: &[&str]| -> Result<(), String> {
            match v
                .as_object()
                .and_then(|m| m.keys().find(|k| !keys.contains(&k.as_str())))
            {
                Some(k) => Err(format!("{kind} takes {}, not {k}", keys.join(", "))),
                None => Ok(()),
            }
        };
        match kind.as_str() {
            "point" => {
                let at = point(v, "point")?;
                self.add(&name, Geometry::Point { at }, construction);
            }
            "line" => {
                let [a, b] = two(v, "line")?;
                if same(a, b) {
                    return Err("the line has no length".into());
                }
                self.line(&name, a, b, construction);
            }
            "polyline" => {
                // its points alone, or with closed beside them
                let pts = match v {
                    Value::Object(_) => {
                        only(&["points", "closed"])?;
                        points(get("points")?, "points")?
                    }
                    v => points(v, "polyline")?,
                };
                let closed = o
                    .get("closed")
                    .or_else(|| v.get("closed"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                self.polyline(&name, &pts, closed, construction)?;
            }
            "rectangle" => {
                let (a, b, centre) = if v.is_array() {
                    let [a, b] = two(v, "rectangle")?;
                    (a, b, None)
                } else if v.get("from").is_some() {
                    only(&["from", "to"])?;
                    (point(get("from")?, "from")?, point(get("to")?, "to")?, None)
                } else if v.get("corner").is_some() {
                    only(&["corner", "size"])?;
                    let a = point(get("corner")?, "corner")?;
                    let s = point(get("size")?, "size")?;
                    (a, [a[0] + s[0], a[1] + s[1]], None)
                } else {
                    only(&["centre", "size"])?;
                    let c = point(get("centre")?, "centre")?;
                    let s = point(get("size")?, "size")?;
                    let h = [s[0] / 2.0, s[1] / 2.0];
                    (
                        [c[0] - h[0], c[1] - h[1]],
                        [c[0] + h[0], c[1] + h[1]],
                        Some(c),
                    )
                };
                self.rectangle(&name, a, b, centre, construction)?;
            }
            "circle" => {
                only(&["centre", "radius", "diameter"])?;
                let center = point(get("centre")?, "centre")?;
                let radius = radius_of(v)?;
                self.add(&name, Geometry::Circle { center, radius }, construction);
            }
            "arc" => {
                let (geometry, turned) = arc(v)?;
                self.add(&name, geometry, construction);
                if let Some(n) = self.names.get_mut(&name) {
                    n.turned = turned;
                }
            }
            "ellipse" => {
                only(&["centre", "major", "minor", "angle"])?;
                let major = number(get("major")?, "major")?;
                let minor = number(get("minor")?, "minor")?;
                if !(minor > 0.0 && major >= minor) {
                    return Err("an ellipse's radii are major and minor, major the larger".into());
                }
                let angle = v
                    .get("angle")
                    .map(|a| number(a, "angle"))
                    .transpose()?
                    .unwrap_or(0.0);
                self.add(
                    &name,
                    Geometry::Ellipse {
                        center: point(get("centre")?, "centre")?,
                        major_radius: major,
                        minor_radius: minor,
                        angle: angle.to_radians(),
                    },
                    construction,
                );
            }
            "spline" => {
                if let Some(through) = v.get("through") {
                    only(&["through"])?;
                    let at = points(through, "through").map_err(|e| {
                        let deep = through.as_array().is_some_and(|l| {
                            l.iter().any(|p| p.as_array().is_some_and(|p| p.len() == 3))
                        });
                        match deep {
                            true => format!("{e}: for a curve through points in space, on=space"),
                            false => e,
                        }
                    })?;
                    let geometry = interpolate(&at)
                        .ok_or("a spline goes through two points or more, each its own")?;
                    self.add(&name, geometry, construction);
                    return Ok(());
                }
                let (poles, degree) = if v.is_array() {
                    (points(v, "spline")?, 3)
                } else {
                    only(&["points", "degree"])?;
                    (points(get("points")?, "points")?, degree_of(v)?)
                };
                let geometry = control_points(poles, degree)?;
                let geo = self.add(&name, geometry, construction);
                self.ops.push(SketchOp::ShowControlPoints { geo });
            }
            "slot" => {
                only(&["from", "to", "radius", "diameter"])?;
                let a = point(get("from")?, "from")?;
                let b = point(get("to")?, "to")?;
                let r = radius_of(v)?;
                self.slot(&name, a, b, r, construction)?;
            }
            "polygon" => {
                only(&["centre", "radius", "diameter", "sides", "angle"])?;
                let c = point(get("centre")?, "centre")?;
                let r = radius_of(v)?;
                let n = get("sides")?
                    .as_u64()
                    .filter(|n| (3..=100).contains(n))
                    .ok_or("sides is 3 to 100")? as usize;
                let turn = v
                    .get("angle")
                    .map(|a| number(a, "angle"))
                    .transpose()?
                    .unwrap_or(0.0)
                    .to_radians();
                self.polygon(&name, c, r, n, turn, construction)?;
            }
            "text" => {
                only(&["text", "at", "height", "angle"])?;
                let words = match v {
                    Value::String(s) => s.as_str(),
                    _ => get("text")?.as_str().unwrap_or_default(),
                };
                if words.trim().is_empty() {
                    return Err("text is the letters to draw".into());
                }
                let at = v
                    .get("at")
                    .map(|a| point(a, "at"))
                    .transpose()?
                    .unwrap_or([0.0, 0.0]);
                let height = v
                    .get("height")
                    .map(|h| number(h, "height"))
                    .transpose()?
                    .unwrap_or(10.0);
                // not above nothing, or not a number
                if height.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                    return Err("height is more than 0".into());
                }
                let turn = v
                    .get("angle")
                    .map(|a| number(a, "angle"))
                    .transpose()?
                    .unwrap_or(0.0)
                    .to_radians();
                self.lettering(&name, words, at, height, turn, construction)?;
            }
            other => {
                return Err(format!(
                    "there is no shape {other}: point, line, polyline, rectangle, circle, arc, ellipse, spline, slot, polygon, text"
                ));
            }
        }
        Ok(())
    }

    /// `words` lettered in the drawings' font: each
    /// letter's outlines as the font has them, lines and Bézier splines end
    /// to end, closed, so Extrude takes each letter as regions; capitals
    /// `height` tall, the baseline from `at` turned `turn`. Its curves are
    /// name.1.1, name.1.2 and on, outline by outline.
    fn lettering(
        &mut self,
        name: &str,
        words: &str,
        at: Point2,
        height: f64,
        turn: f64,
        construction: bool,
    ) -> Result<(), String> {
        use cad_drawing::text::Piece;
        let outlines = cad_drawing::text::font().lettering(words, height);
        if outlines.is_empty() {
            return Err(format!("{words} has nothing to draw"));
        }
        let (s, c) = turn.sin_cos();
        let place =
            |p: [f64; 2]| -> Point2 { [at[0] + c * p[0] - s * p[1], at[1] + s * p[0] + c * p[1]] };
        for (k, outline) in outlines.iter().enumerate() {
            for (j, piece) in outline.iter().enumerate() {
                let piece_name = format!("{name}.{}.{}", k + 1, j + 1);
                match *piece {
                    Piece::Line([a, b]) => {
                        self.line(&piece_name, place(a), place(b), construction);
                    }
                    Piece::Quad(p) => {
                        let geometry = control_points(p.iter().map(|q| place(*q)).collect(), 2)?;
                        self.add(&piece_name, geometry, construction);
                    }
                    Piece::Cubic(p) => {
                        let geometry = control_points(p.iter().map(|q| place(*q)).collect(), 3)?;
                        self.add(&piece_name, geometry, construction);
                    }
                }
            }
        }
        Ok(())
    }

    fn polyline(
        &mut self,
        name: &str,
        pts: &[Point2],
        closed: bool,
        construction: bool,
    ) -> Result<(), String> {
        let n = pts.len();
        if n < 2 || closed && n < 3 {
            return Err("a polyline needs more points".into());
        }
        let legs = if closed { n } else { n - 1 };
        let mut geos = vec![];
        for i in 0..legs {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            if same(a, b) {
                return Err(format!("points {} and {} are one", i + 1, (i + 1) % n + 1));
            }
            geos.push(self.line(&format!("{name}.{}", i + 1), a, b, construction));
        }
        let joins = if closed { legs } else { legs - 1 };
        for i in 0..joins {
            self.relate(
                ConstraintKind::Coincident,
                &[end(geos[i]), start(geos[(i + 1) % legs])],
            );
        }
        Ok(())
    }

    fn rectangle(
        &mut self,
        name: &str,
        a: Point2,
        b: Point2,
        centre: Option<Point2>,
        construction: bool,
    ) -> Result<(), String> {
        let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
        let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
        if x1 - x0 < SAME || y1 - y0 < SAME {
            return Err("the rectangle has no size".into());
        }
        let c = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        let sides = ["bottom", "right", "top", "left"];
        let geos: Vec<GeoId> = (0..4)
            .map(|i| {
                self.line(
                    &format!("{name}.{}", sides[i]),
                    c[i],
                    c[(i + 1) % 4],
                    construction,
                )
            })
            .collect();
        for i in 0..4 {
            self.relate(
                ConstraintKind::Coincident,
                &[end(geos[i]), start(geos[(i + 1) % 4])],
            );
        }
        for (i, kind) in [
            (0, ConstraintKind::Horizontal),
            (1, ConstraintKind::Vertical),
            (2, ConstraintKind::Horizontal),
            (3, ConstraintKind::Vertical),
        ] {
            self.relate(kind, &[whole(geos[i])]);
        }
        if let Some(at) = centre {
            let p = self.add(&format!("{name}.centre"), Geometry::Point { at }, true);
            self.relate(
                ConstraintKind::Symmetric,
                &[start(geos[0]), start(geos[2]), start(p)],
            );
            if same(at, [0.0, 0.0]) && !self.space {
                self.relate(ConstraintKind::Coincident, &[start(p), origin()]);
            }
        }
        Ok(())
    }

    fn slot(
        &mut self,
        name: &str,
        a: Point2,
        b: Point2,
        r: f64,
        construction: bool,
    ) -> Result<(), String> {
        if same(a, b) {
            return Err("the slot has no length".into());
        }
        let dir = (b[1] - a[1]).atan2(b[0] - a[0]);
        let quarter = std::f64::consts::FRAC_PI_2;
        let off = |p: Point2, t: f64| [p[0] + r * t.cos(), p[1] + r * t.sin()];
        // round it counter-clockwise: below, the far end, above, the near end
        let below = self.line(
            &format!("{name}.1"),
            off(a, dir - quarter),
            off(b, dir - quarter),
            construction,
        );
        let far = self.add(
            &format!("{name}.end"),
            Geometry::Arc {
                center: b,
                radius: r,
                start_angle: dir - quarter,
                end_angle: dir + quarter,
            },
            construction,
        );
        let above = self.line(
            &format!("{name}.2"),
            off(b, dir + quarter),
            off(a, dir + quarter),
            construction,
        );
        let near = self.add(
            &format!("{name}.start"),
            Geometry::Arc {
                center: a,
                radius: r,
                start_angle: dir + quarter,
                end_angle: dir + 3.0 * quarter,
            },
            construction,
        );
        for (p, q) in [(below, far), (far, above), (above, near), (near, below)] {
            self.relate(ConstraintKind::Tangent, &[end(p), start(q)]);
        }
        self.relate(ConstraintKind::Equal, &[whole(far), whole(near)]);
        Ok(())
    }

    fn polygon(
        &mut self,
        name: &str,
        c: Point2,
        r: f64,
        n: usize,
        turn: f64,
        construction: bool,
    ) -> Result<(), String> {
        let at = |i: usize| {
            let t = turn + std::f64::consts::TAU * i as f64 / n as f64;
            [c[0] + r * t.cos(), c[1] + r * t.sin()]
        };
        let geos: Vec<GeoId> = (0..n)
            .map(|i| {
                self.line(
                    &format!("{name}.{}", i + 1),
                    at(i),
                    at((i + 1) % n),
                    construction,
                )
            })
            .collect();
        let round = self.add(
            &format!("{name}.circle"),
            Geometry::Circle {
                center: c,
                radius: r,
            },
            true,
        );
        for i in 0..n {
            self.relate(
                ConstraintKind::Coincident,
                &[end(geos[i]), start(geos[(i + 1) % n])],
            );
            self.relate(
                ConstraintKind::PointOnCurve,
                &[start(geos[i]), whole(round)],
            );
            // the last is as long as the rest are
            if i > 0 && i < n - 1 {
                self.relate(ConstraintKind::Equal, &[whole(geos[0]), whole(geos[i])]);
            }
        }
        Ok(())
    }

    /// What a reference names: `a` (a curve, or a point), `a.start`,
    /// `a.end`, `a.centre`, `origin`, `x_axis`, `y_axis`.
    pub fn reference(&self, text: &str) -> Result<GeoRef, String> {
        let text = text.trim();
        match text {
            "origin" => return Ok(origin()),
            "x_axis" => return Ok(whole(GeoId::H_AXIS)),
            "y_axis" => return Ok(whole(GeoId::V_AXIS)),
            _ => {}
        }
        if let Some(n) = self.names.get(text) {
            return Ok(if n.point { start(n.geo) } else { whole(n.geo) });
        }
        if let Some((name, at)) = text.rsplit_once('.')
            && let Some(n) = self.names.get(name)
        {
            if let Ok(k) = at.parse::<usize>()
                && !n.poles.is_empty()
            {
                return k
                    .checked_sub(1)
                    .and_then(|k| n.poles.get(k))
                    .map(|geo| GeoRef {
                        geo: *geo,
                        pos: PointPos::Mid,
                    })
                    .ok_or_else(|| {
                        format!("{name} has control points 1 to {}, not {k}", n.poles.len())
                    });
            }
            let pos = match (at, n.turned) {
                ("start", false) | ("end", true) => PointPos::Start,
                ("end", false) | ("start", true) => PointPos::End,
                ("centre" | "center" | "mid", _) => PointPos::Mid,
                _ if !n.poles.is_empty() => {
                    return Err(format!(
                        "{name} has start, end and its control points 1 to {}, not {at}",
                        n.poles.len()
                    ));
                }
                _ => return Err(format!("{name} has start, end and centre, not {at}")),
            };
            return Ok(GeoRef { geo: n.geo, pos });
        }
        Err(format!(
            "There is no shape called {text} (there is {})",
            self.names
                .keys()
                .take(12)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }

    fn references(&self, v: &Value) -> Result<Vec<GeoRef>, String> {
        match v {
            Value::String(s) => Ok(vec![self.reference(s)?]),
            Value::Array(list) => list
                .iter()
                .map(|r| match r {
                    Value::String(s) => self.reference(s),
                    r => Err(format!("{r} is not a shape's name")),
                })
                .collect(),
            v => Err(format!("{v} is not a shape's name, or a list of them")),
        }
    }

    /// Adds the relations of a list, each an object of one:
    /// `{"parallel": ["a", "b"]}`.
    pub fn relations(&mut self, list: &Value) -> Result<(), String> {
        let list = listed(list, "relations")?;
        for (i, v) in list.iter().enumerate() {
            self.relation(v)
                .map_err(|e| format!("relation {}: {e}", i + 1))?;
        }
        Ok(())
    }

    fn relation(&mut self, v: &Value) -> Result<(), String> {
        // several said in one object, each its own
        if let Some(o) = v.as_object()
            && o.len() > 1
            && o.keys().all(|k| relation_of(k).is_some())
        {
            for (word, of) in o {
                self.relation(&Value::Object(Map::from_iter([(word.clone(), of.clone())])))?;
            }
            return Ok(());
        }
        let Some((word, what)) = v
            .as_object()
            .filter(|o| o.len() == 1)
            .and_then(|o| o.iter().next())
        else {
            return Err(format!(
                "{v} is not one relation, {{\"parallel\": [\"a\", \"b\"]}}"
            ));
        };
        let refs = self.references(what)?;
        let (kind, least) = relation_of(word).ok_or_else(|| {
            format!(
                "there is no relation {word}: {}",
                RELATIONS
                    .iter()
                    .map(|(w, ..)| *w)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;
        if refs.len() < least {
            return Err(format!("{word} is of {least}"));
        }
        self.read_here(word, kind)?;
        match kind {
            // of each
            ConstraintKind::Fix | ConstraintKind::OnPlane => {
                for r in refs {
                    self.relate(kind, &[r]);
                }
            }
            // of each line, or of two points
            ConstraintKind::Horizontal | ConstraintKind::Vertical => {
                if refs.iter().all(|r| r.pos == PointPos::None) {
                    for r in refs {
                        self.relate(kind, &[r]);
                    }
                } else if let [a, b] = refs[..] {
                    self.relate(kind, &[a, b]);
                } else {
                    return Err(format!("{word} is of lines, or of two points"));
                }
            }
            ConstraintKind::Symmetric => {
                let [a, b, c] = refs[..] else {
                    return Err("symmetric is of two points and what they mirror about".into());
                };
                self.relate(kind, &[a, b, c]);
            }
            // of the first and each of the rest
            ConstraintKind::Parallel
            | ConstraintKind::Collinear
            | ConstraintKind::Concentric
            | ConstraintKind::Equal
            | ConstraintKind::Coincident => {
                for r in &refs[1..] {
                    // held together already (two ends made tangent)
                    let held = kind == ConstraintKind::Coincident
                        && refs[0].pos != PointPos::None
                        && r.pos != PointPos::None
                        && self.same_point(refs[0], *r);
                    if !held {
                        self.relate(kind, &[refs[0], *r]);
                    }
                }
            }
            ConstraintKind::Tangent | ConstraintKind::Curvature | ConstraintKind::Flow
                if refs.len() == 2 =>
            {
                self.smooth(kind, &refs);
            }
            _ => {
                if refs.len() != 2 {
                    return Err(format!("{word} is of two"));
                }
                self.relate(kind, &refs);
            }
        }
        Ok(())
    }

    /// Adds the dimensions of a list: `{"distance": ["a"], "value": 20}`.
    pub fn dimensions_of(&mut self, list: &Value, values: Values) -> Result<(), String> {
        let list = listed(list, "dimensions")?;
        for (i, v) in list.iter().enumerate() {
            self.dimension(v, values)
                .map_err(|e| format!("dimension {}: {e}", i + 1))?;
        }
        Ok(())
    }

    fn dimension(&mut self, v: &Value, values: Values) -> Result<(), String> {
        let o = v
            .as_object()
            .ok_or_else(|| format!("{v} is not an object"))?;
        let mut words = o
            .keys()
            .filter(|k| !matches!(k.as_str(), "value" | "driving"));
        let word = words.next().ok_or("it has no dimension")?;
        if let Some(more) = words.next() {
            return Err(format!("it is a {word} and a {more}: one dimension each"));
        }
        let kind = dimension_of(word).ok_or_else(|| {
            format!(
                "there is no dimension {word}: {}",
                DIMENSIONS
                    .iter()
                    .map(|(w, _)| *w)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;
        let refs = self.references(&o[word])?;
        if refs.is_empty() || refs.len() > 2 {
            return Err(format!("{word} is of one or two"));
        }
        self.read_here(word, kind)?;
        // across a line alone, or between two points: from a point to a
        // line is a distance
        if matches!(kind, ConstraintKind::DistanceX | ConstraintKind::DistanceY)
            && refs.len() == 2
            && refs.iter().any(|r| r.pos == PointPos::None)
        {
            return Err(format!(
                "{word} is between two points, or across one line: from a point to a line, or between two lines, use distance"
            ));
        }
        let driving = match o.get("driving") {
            None => true,
            Some(Value::Bool(b)) => *b,
            Some(v) => return Err(format!("driving: {v} is not true or false")),
        };
        let angle = kind == ConstraintKind::Angle;
        let (value, expression) = match o.get("value") {
            Some(v) => {
                let (n, e) = value(v, angle, values)?;
                (Some(n), e)
            }
            None if !driving => (None, None),
            None => return Err(format!("{word} needs a value")),
        };
        self.dimensions.push((
            SketchOp::AddConstraint {
                kind,
                first: refs[0],
                second: refs.get(1).copied(),
                third: None,
                value,
                driving,
                picked_first: None,
            },
            expression,
        ));
        Ok(())
    }

    /// Refuses what means nothing where the batch is drawn: a level, a plumb
    /// or a distance along x or y in space, which a plane is needed to read
    /// on; a 3D sketch's own relations on a plane.
    fn read_here(&self, word: &str, kind: ConstraintKind) -> Result<(), String> {
        use ConstraintKind as K;
        let planar = matches!(
            kind,
            K::Horizontal | K::Vertical | K::DistanceX | K::DistanceY
        );
        if planar && self.in_space() {
            return Err(format!(
                "{word} is read on a plane: give on, the plane to read it on (in space a length is distance)"
            ));
        }
        if kind == K::OnPlane && self.frame.is_none() {
            return Err(if self.space {
                "on_plane holds to the plane the request draws on: give on".into()
            } else {
                "on_plane is a 3D sketch's: a sketch on a plane is on it".into()
            });
        }
        if kind == K::Flow && !self.space {
            return Err("flow is a 3D sketch's: on a plane, use curvature".into());
        }
        Ok(())
    }

    /// A curve of a 3D sketch, where it is, under `name`.
    fn add_space(&mut self, name: &str, shape: SpaceShape, construction: bool) -> GeoId {
        let geo = pending_geo(self.added);
        self.added += 1;
        self.ends.extend(space_ends(geo, &shape));
        let mut poles = vec![];
        if let SpaceShape::BSpline { poles: at, .. } = &shape {
            for k in 0..at.len() {
                poles.push(pending_control(self.controls.len()));
                self.controls.push((geo, k));
            }
        }
        self.names.insert(
            name.to_owned(),
            Named {
                geo,
                point: matches!(shape, SpaceShape::Point { .. }),
                poles,
                turned: false,
            },
        );
        self.made.push(name.to_owned());
        self.ops.push(SketchOp::AddSpace {
            shape,
            construction,
        });
        geo
    }

    /// A shape of a 3D sketch given in space: its points `[x, y, z]`.
    fn space_shape(
        &mut self,
        kind: &str,
        name: &str,
        v: &Value,
        o: &Map<String, Value>,
        construction: bool,
    ) -> Result<(), String> {
        let get = |k: &str| -> Result<&Value, String> {
            v.get(k).ok_or_else(|| format!("{kind} needs {k}"))
        };
        let only = |keys: &[&str]| -> Result<(), String> {
            match v
                .as_object()
                .and_then(|m| m.keys().find(|k| !keys.contains(&k.as_str())))
            {
                Some(k) => Err(format!("{kind} takes {}, not {k}", keys.join(", "))),
                None => Ok(()),
            }
        };
        match kind {
            "point" => {
                let at = point3(v, "point")?;
                self.add_space(name, SpaceShape::Point { at }, construction);
            }
            "line" => {
                let [a, b] = two3(v, "line")?;
                if same3(a, b) {
                    return Err("the line has no length".into());
                }
                self.add_space(name, SpaceShape::Line { start: a, end: b }, construction);
            }
            "polyline" => {
                let pts = points3(v, "polyline")?;
                let closed = o.get("closed").and_then(Value::as_bool).unwrap_or(false);
                let n = pts.len();
                if n < 2 || closed && n < 3 {
                    return Err("a polyline needs more points".into());
                }
                let legs = if closed { n } else { n - 1 };
                let mut geos = vec![];
                for i in 0..legs {
                    let (a, b) = (pts[i], pts[(i + 1) % n]);
                    if same3(a, b) {
                        return Err(format!("points {} and {} are one", i + 1, (i + 1) % n + 1));
                    }
                    let shape = SpaceShape::Line { start: a, end: b };
                    geos.push(self.add_space(&format!("{name}.{}", i + 1), shape, construction));
                }
                let joins = if closed { legs } else { legs - 1 };
                for i in 0..joins {
                    self.relate(
                        ConstraintKind::Coincident,
                        &[end(geos[i]), start(geos[(i + 1) % legs])],
                    );
                }
            }
            "spline" => {
                let through = v.get("through");
                let shape = if let Some(through) = through {
                    only(&["through"])?;
                    let pts = points3(through, "through")?;
                    if pts.len() < 2 {
                        return Err("a spline goes through two points or more".into());
                    }
                    interpolate_space(&pts).ok_or("the spline cannot go through those points")?
                } else {
                    let (poles, degree) = if v.is_array() {
                        (points3(v, "spline")?, 3)
                    } else {
                        only(&["points", "degree", "through"])?;
                        (points3(get("points")?, "points")?, degree_of(v)?)
                    };
                    space_spline(poles, degree)?
                };
                let geo = self.add_space(name, shape, construction);
                if through.is_none() {
                    self.ops.push(SketchOp::ShowControlPoints { geo });
                }
            }
            "arc" => {
                let shape = if v.get("through").is_some() {
                    only(&["start", "through", "end"])?;
                    let a = point3(get("start")?, "start")?;
                    let m = point3(get("through")?, "through")?;
                    let b = point3(get("end")?, "end")?;
                    let (center, normal) =
                        circle_through(a, m, b).ok_or("its three points are in line")?;
                    SpaceShape::Arc {
                        start: a,
                        center,
                        end: b,
                        normal,
                    }
                } else {
                    only(&["centre", "start", "end", "normal"])?;
                    let c = point3(get("centre")?, "centre")?;
                    let a = point3(get("start")?, "start")?;
                    let b = point3(get("end")?, "end")?;
                    let (from, to) = (minus(a, c), minus(b, c));
                    let r = dot(from, from).sqrt();
                    if r < SAME {
                        return Err("its start is at its centre".into());
                    }
                    let normal = match v.get("normal") {
                        Some(n) => unit(point3(n, "normal")?).ok_or("normal has no length")?,
                        None => unit(cross(from, to))
                            .ok_or("its ends are in line with its centre: give normal")?,
                    };
                    let along = unit(to).ok_or("its end is at its centre")?;
                    SpaceShape::Arc {
                        start: a,
                        center: c,
                        end: [
                            c[0] + along[0] * r,
                            c[1] + along[1] * r,
                            c[2] + along[2] * r,
                        ],
                        normal,
                    }
                };
                self.add_space(name, shape, construction);
            }
            "circle" => {
                only(&["centre", "radius", "diameter", "normal"])?;
                let c = point3(get("centre")?, "centre")?;
                let n = unit(point3(get("normal")?, "normal")?).ok_or("normal has no length")?;
                let r = radius_of(v)?;
                self.add_space(name, SpaceShape::whole_circle(c, n, r), construction);
            }
            k => {
                return Err(format!(
                    "a {k} is drawn on a plane: give on, the plane to draw it on (in space: point, line, polyline, spline, arc, circle)"
                ));
            }
        }
        Ok(())
    }

    /// Ends drawn at one place become one point (a spline's own two too), and
    /// a centre drawn on the origin is held there, as the tools' snapping
    /// does; what a relation joined already is left.
    pub fn join(&mut self) {
        let joined = |list: &[(GeoRef, GeoRef)], a: GeoRef, b: GeoRef| {
            list.iter()
                .any(|(x, y)| (*x, *y) == (a, b) || (*x, *y) == (b, a))
        };
        // what the model holds first, so a place's chain starts there
        let mut pts: Vec<(GeoRef, Point3, bool)> = self
            .ends
            .iter()
            .flat_map(|e| [(start(e.geo), e.start, e.held), (end(e.geo), e.end, e.held)])
            .collect();
        pts.sort_by_key(|(_, _, held)| !*held);
        // one place's points in a chain, each held to the one before it
        for (i, (b, at, held)) in pts.iter().enumerate() {
            let before = pts[..i].iter().rev().find(|(a, p, _)| {
                same3(*p, *at)
                    && (a.geo != b.geo || self.ends.iter().any(|e| e.geo == b.geo && e.spline))
            });
            // two the model holds are where it holds them
            if *held && before.is_some_and(|(_, _, h)| *h) {
                continue;
            }
            if let Some((a, _, _)) = before
                && !self.same_point(*a, *b)
                && !joined(&self.joined, *a, *b)
            {
                let (a, b) = (*a, *b);
                self.relate(ConstraintKind::Coincident, &[a, b]);
            } else if before.is_none() && !*held && !self.space && same3(*at, [0.0; 3]) {
                let b = *b;
                if !joined(&self.joined, b, origin()) && !self.same_point(b, origin()) {
                    self.relate(ConstraintKind::Coincident, &[b, origin()]);
                }
            }
        }
        let centres = std::mem::take(&mut self.centres);
        for (geo, at) in &centres {
            let c = GeoRef {
                geo: *geo,
                pos: PointPos::Mid,
            };
            if same(*at, [0.0, 0.0]) && !self.same_point(c, origin()) {
                self.relate(ConstraintKind::Coincident, &[c, origin()]);
            }
        }
        self.centres = centres;
    }

    /// Whether the relations make two points one already, through others.
    fn same_point(&self, a: GeoRef, b: GeoRef) -> bool {
        let mut seen = vec![a];
        let mut i = 0;
        while i < seen.len() {
            let p = seen[i];
            if p == b {
                return true;
            }
            for (x, y) in &self.joined {
                if x.pos == PointPos::None || y.pos == PointPos::None {
                    continue;
                }
                let other = if *x == p {
                    *y
                } else if *y == p {
                    *x
                } else {
                    continue;
                };
                if !seen.contains(&other) {
                    seen.push(other);
                }
            }
            i += 1;
        }
        false
    }
}

/// Where a flat curve has its ends, if it has any, and whether it is a
/// spline, whose own two ends may meet.
fn ends_of(geometry: &Geometry) -> Option<(Point2, Point2, bool)> {
    match geometry {
        Geometry::Line { start, end } => Some((*start, *end, false)),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let at = |a: f64| [center[0] + radius * a.cos(), center[1] + radius * a.sin()];
            Some((at(*start_angle), at(*end_angle), false))
        }
        Geometry::BSpline {
            poles,
            periodic: false,
            ..
        } => Some((*poles.first()?, *poles.last()?, true)),
        _ => None,
    }
}

/// Where a curve of a 3D sketch has its ends, if it has any.
fn space_ends(geo: GeoId, shape: &SpaceShape) -> Option<Ends> {
    let (start, end, spline) = match shape {
        SpaceShape::Line { start, end } | SpaceShape::Arc { start, end, .. } => {
            (*start, *end, false)
        }
        SpaceShape::BSpline { poles, .. } => (*poles.first()?, *poles.last()?, true),
        _ => return None,
    };
    Some(Ends {
        geo,
        start,
        end,
        spline,
        held: false,
    })
}

/// Whether a relation of two ends holds them together.
fn joins(kind: ConstraintKind) -> bool {
    kind == ConstraintKind::Coincident || smooths(kind)
}

fn smooths(kind: ConstraintKind) -> bool {
    matches!(
        kind,
        ConstraintKind::Tangent | ConstraintKind::Curvature | ConstraintKind::Flow
    )
}

fn whole(geo: GeoId) -> GeoRef {
    GeoRef {
        geo,
        pos: PointPos::None,
    }
}

fn start(geo: GeoId) -> GeoRef {
    GeoRef {
        geo,
        pos: PointPos::Start,
    }
}

fn end(geo: GeoId) -> GeoRef {
    GeoRef {
        geo,
        pos: PointPos::End,
    }
}

fn origin() -> GeoRef {
    start(GeoId::H_AXIS)
}

fn points(v: &Value, what: &str) -> Result<Vec<Point2>, String> {
    v.as_array()
        .ok_or_else(|| format!("{what}: {v} is not a list of points"))?
        .iter()
        .map(|p| point(p, what))
        .collect()
}

fn two(v: &Value, what: &str) -> Result<[Point2; 2], String> {
    let pts = points(v, what)?;
    <[Point2; 2]>::try_from(pts).map_err(|_| format!("{what} is of two points"))
}

fn point3(v: &Value, what: &str) -> Result<Point3, String> {
    match v.as_array().map(Vec::as_slice) {
        Some([x, y, z]) => Ok([number(x, what)?, number(y, what)?, number(z, what)?]),
        _ => Err(format!("{what}: {v} is not a point in space [x, y, z]")),
    }
}

fn points3(v: &Value, what: &str) -> Result<Vec<Point3>, String> {
    v.as_array()
        .ok_or_else(|| format!("{what}: {v} is not a list of points"))?
        .iter()
        .map(|p| point3(p, what))
        .collect()
}

fn two3(v: &Value, what: &str) -> Result<[Point3; 2], String> {
    let pts = points3(v, what)?;
    <[Point3; 2]>::try_from(pts).map_err(|_| format!("{what} is of two points"))
}

fn degree_of(v: &Value) -> Result<u32, String> {
    match v.get("degree") {
        Some(d) => Ok(d
            .as_u64()
            .filter(|d| (1..=7).contains(d))
            .ok_or("degree is 1 to 7")? as u32),
        None => Ok(3),
    }
}

/// The circle from `a` through `b` to `c`: its centre, and the normal it runs
/// counter-clockwise about from `a` to `c`. None for three points in line.
fn circle_through(a: Point3, b: Point3, c: Point3) -> Option<(Point3, Point3)> {
    let (u, w) = (minus(b, a), minus(c, a));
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
    let k = 0.5 / nn;
    Some((
        [a[0] + to[0] * k, a[1] + to[1] * k, a[2] + to[2] * k],
        unit(n)?,
    ))
}

/// A control point curve in space, clamped at its ends as a sketch's is.
fn space_spline(poles: Vec<Point3>, degree: u32) -> Result<SpaceShape, String> {
    let flat: Vec<Point2> = poles.iter().map(|p| [p[0], p[1]]).collect();
    let Geometry::BSpline {
        weights,
        knots,
        multiplicities,
        degree,
        ..
    } = control_points(flat, degree)?
    else {
        unreachable!("control_points makes a B-spline");
    };
    Ok(SpaceShape::BSpline {
        poles,
        weights,
        knots,
        multiplicities,
        degree,
    })
}

/// An ellipse or an arc of one, as the exact rational B-spline it is (a
/// circle's quarters, stretched and turned): what a 3D sketch, which has no
/// ellipse, holds of one drawn on a plane. None for any other curve.
pub fn ellipse_spline(g: &Geometry) -> Option<Geometry> {
    use std::f64::consts::{FRAC_PI_2, TAU};
    let (center, a, b, turn, from, to) = match *g {
        Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        } => (center, major_radius, minor_radius, angle, 0.0, TAU),
        Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            start_angle,
            end_angle,
        } => {
            let mut to = end_angle;
            while to <= start_angle {
                to += TAU;
            }
            (center, major_radius, minor_radius, angle, start_angle, to)
        }
        _ => return None,
    };
    let sweep = to - from;
    let n = ((sweep / FRAC_PI_2) - 1e-9).ceil().max(1.0) as usize;
    let step = sweep / n as f64;
    let w = (step / 2.0).cos();
    let (c, s) = (turn.cos(), turn.sin());
    let place = |x: f64, y: f64| -> Point2 {
        let (x, y) = (x * a, y * b);
        [center[0] + x * c - y * s, center[1] + x * s + y * c]
    };
    let mut poles = vec![place(from.cos(), from.sin())];
    let mut weights = vec![1.0];
    for i in 0..n {
        let (t0, t1) = (from + step * i as f64, from + step * (i + 1) as f64);
        let m = (t0 + t1) / 2.0;
        poles.push(place(m.cos() / w, m.sin() / w));
        weights.push(w);
        poles.push(place(t1.cos(), t1.sin()));
        weights.push(1.0);
    }
    let mut multiplicities = vec![3];
    multiplicities.extend(std::iter::repeat_n(2, n - 1));
    multiplicities.push(3);
    Some(Geometry::BSpline {
        poles,
        weights,
        knots: (0..=n).map(|i| i as f64 / n as f64).collect(),
        multiplicities,
        degree: 2,
        periodic: false,
    })
}

fn radius_of(v: &Value) -> Result<f64, String> {
    let r = match (v.get("radius"), v.get("diameter")) {
        (Some(r), None) => number(r, "radius")?,
        (None, Some(d)) => number(d, "diameter")? / 2.0,
        _ => return Err("it needs a radius or a diameter".into()),
    };
    if r > SAME {
        Ok(r)
    } else {
        Err("its radius is more than 0".into())
    }
}

/// An arc: by its centre and angles, counter-clockwise, or through three
/// points; whether those were said clockwise, as an arc always runs the other
/// way.
fn arc(v: &Value) -> Result<(Geometry, bool), String> {
    if let Some(through) = v.get("through") {
        let a = point(v.get("start").ok_or("arc needs start")?, "start")?;
        let m = point(through, "through")?;
        let b = point(v.get("end").ok_or("arc needs end")?, "end")?;
        let d = 2.0 * (a[0] * (m[1] - b[1]) + m[0] * (b[1] - a[1]) + b[0] * (a[1] - m[1]));
        if d.abs() < SAME {
            return Err("its three points are in a line".into());
        }
        let sq = |p: Point2| p[0] * p[0] + p[1] * p[1];
        let c = [
            (sq(a) * (m[1] - b[1]) + sq(m) * (b[1] - a[1]) + sq(b) * (a[1] - m[1])) / d,
            (sq(a) * (b[0] - m[0]) + sq(m) * (a[0] - b[0]) + sq(b) * (m[0] - a[0])) / d,
        ];
        let at = |p: Point2| (p[1] - c[1]).atan2(p[0] - c[0]);
        // counter-clockwise from a through m to b, or the other way round
        let (s, e) = if d > 0.0 {
            (at(a), at(b))
        } else {
            (at(b), at(a))
        };
        let made = Geometry::Arc {
            center: c,
            radius: (a[0] - c[0]).hypot(a[1] - c[1]),
            start_angle: s,
            end_angle: if e > s { e } else { e + std::f64::consts::TAU },
        };
        return Ok((made, d <= 0.0));
    }
    // about its centre from one end to the other, counter-clockwise
    if let (Some(c), Some(a), Some(b)) = (v.get("centre"), v.get("start"), v.get("end")) {
        let (c, a, b) = (point(c, "centre")?, point(a, "start")?, point(b, "end")?);
        let far = |p: Point2| (p[0] - c[0]).hypot(p[1] - c[1]);
        if (far(a) - far(b)).abs() > 1e-3_f64.max(far(a) * 1e-5) {
            return Err(format!(
                "its start is {} mm from its centre and its end {}: they are ends of no one arc about it",
                (far(a) * 1e3).round() / 1e3,
                (far(b) * 1e3).round() / 1e3
            ));
        }
        let at = |p: Point2| (p[1] - c[1]).atan2(p[0] - c[0]);
        let (s, e) = (at(a), at(b));
        return Ok((
            Geometry::Arc {
                center: c,
                radius: far(a),
                start_angle: s,
                end_angle: if e > s { e } else { e + std::f64::consts::TAU },
            },
            false,
        ));
    }
    let keys = ["centre", "radius", "diameter", "from", "to"];
    if let Some(k) = v
        .as_object()
        .and_then(|m| m.keys().find(|k| !keys.contains(&k.as_str())))
    {
        return Err(format!(
            "arc takes centre, radius, from and to (degrees), or centre, start and end, or start, through and end, not {k}"
        ));
    }
    let center = point(v.get("centre").ok_or("arc needs centre")?, "centre")?;
    let radius = radius_of(v)?;
    let s = number(v.get("from").ok_or("arc needs from")?, "from")?.to_radians();
    let e = number(v.get("to").ok_or("arc needs to")?, "to")?.to_radians();
    let mut end_angle = e;
    while end_angle <= s {
        end_angle += std::f64::consts::TAU;
    }
    let made = Geometry::Arc {
        center,
        radius,
        start_angle: s,
        end_angle,
    };
    Ok((made, false))
}

/// A curve by control points, clamped at its ends, its knots even.
fn control_points(poles: Vec<Point2>, degree: u32) -> Result<Geometry, String> {
    let n = poles.len() as u32;
    if n < 2 {
        return Err("a spline needs two points or more".into());
    }
    let degree = degree.min(n - 1);
    let spans = n - degree;
    let mut multiplicities = vec![degree + 1];
    multiplicities.extend(std::iter::repeat_n(1, spans as usize - 1));
    multiplicities.push(degree + 1);
    Ok(Geometry::BSpline {
        weights: vec![1.0; poles.len()],
        poles,
        knots: (0..=spans)
            .map(|i| f64::from(i) / f64::from(spans))
            .collect(),
        multiplicities,
        degree,
        periodic: false,
    })
}

/// The relations, by the words asked by; each with how many it is of at
/// least, and what it is of.
pub const RELATIONS: &[(&str, ConstraintKind, usize, &str)] = &[
    ("coincident", ConstraintKind::Coincident, 2, "points"),
    (
        "horizontal",
        ConstraintKind::Horizontal,
        1,
        "lines, or two points",
    ),
    (
        "vertical",
        ConstraintKind::Vertical,
        1,
        "lines, or two points",
    ),
    ("parallel", ConstraintKind::Parallel, 2, "lines"),
    (
        "perpendicular",
        ConstraintKind::Perpendicular,
        2,
        "two lines",
    ),
    (
        "tangent",
        ConstraintKind::Tangent,
        2,
        "two curves, or two ends",
    ),
    ("collinear", ConstraintKind::Collinear, 2, "lines"),
    (
        "concentric",
        ConstraintKind::Concentric,
        2,
        "circles and arcs",
    ),
    (
        "equal",
        ConstraintKind::Equal,
        2,
        "lines, or circles and arcs",
    ),
    ("curvature", ConstraintKind::Curvature, 2, "two ends"),
    (
        "midpoint",
        ConstraintKind::Midpoint,
        2,
        "a point and a line",
    ),
    ("on", ConstraintKind::PointOnCurve, 2, "a point and a curve"),
    (
        "flow",
        ConstraintKind::Flow,
        2,
        "two ends, or an end and a curve, in a 3D sketch",
    ),
    (
        "on_plane",
        ConstraintKind::OnPlane,
        1,
        "points and curves of a 3D sketch, on the plane it is drawn on",
    ),
    (
        "symmetric",
        ConstraintKind::Symmetric,
        3,
        "two points, then a line or a point",
    ),
    ("fix", ConstraintKind::Fix, 1, "anything"),
];

/// The dimensions, by the words asked by.
pub const DIMENSIONS: &[(&str, ConstraintKind)] = &[
    ("distance", ConstraintKind::Distance),
    ("distance_x", ConstraintKind::DistanceX),
    ("distance_y", ConstraintKind::DistanceY),
    ("radius", ConstraintKind::Radius),
    ("diameter", ConstraintKind::Diameter),
    ("angle", ConstraintKind::Angle),
];

fn relation_of(word: &str) -> Option<(ConstraintKind, usize)> {
    RELATIONS
        .iter()
        .find(|(w, ..)| *w == word)
        .map(|(_, k, n, _)| (*k, *n))
}

fn dimension_of(word: &str) -> Option<ConstraintKind> {
    DIMENSIONS.iter().find(|(w, _)| *w == word).map(|(_, k)| *k)
}

/// The word a relation or dimension is asked by; the engine's own for what
/// is not asked for.
fn word_of(kind: ConstraintKind) -> String {
    RELATIONS
        .iter()
        .find(|(_, k, ..)| *k == kind)
        .map(|(w, ..)| *w)
        .or_else(|| DIMENSIONS.iter().find(|(_, k)| *k == kind).map(|(w, _)| *w))
        .map(str::to_owned)
        .or_else(|| {
            serde_json::to_value(kind)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
        })
        .unwrap_or_else(|| "other".into())
}

/// What a reference is called, as it is asked by.
fn said(r: GeoRef) -> String {
    if r == origin() {
        return "origin".into();
    }
    let name = match r.geo {
        GeoId::H_AXIS => "x_axis".to_owned(),
        GeoId::V_AXIS => "y_axis".to_owned(),
        g if g.0 < 0 => format!("External{}", -g.0 - 2),
        g => format!("Geo{}", g.0),
    };
    match r.pos {
        PointPos::None => name,
        PointPos::Start => format!("{name}.start"),
        PointPos::End => format!("{name}.end"),
        PointPos::Mid => format!("{name}.centre"),
    }
}

/// A curve, said as it is asked for.
fn shape_of(g: &Geometry) -> (&'static str, Value) {
    match g {
        Geometry::Point { at } => ("point", json!(at)),
        Geometry::Line { start, end } => ("line", json!([start, end])),
        Geometry::Circle { center, radius } => {
            ("circle", json!({ "centre": center, "radius": radius }))
        }
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => (
            "arc",
            json!({
                "centre": center, "radius": radius,
                "from": start_angle.to_degrees(), "to": end_angle.to_degrees(),
            }),
        ),
        Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        } => (
            "ellipse",
            json!({
                "centre": center, "major": major_radius, "minor": minor_radius,
                "angle": angle.to_degrees(),
            }),
        ),
        Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            start_angle,
            end_angle,
        } => (
            "elliptical_arc",
            json!({
                "centre": center, "major": major_radius, "minor": minor_radius,
                "angle": angle.to_degrees(),
                "from": start_angle.to_degrees(), "to": end_angle.to_degrees(),
            }),
        ),
        Geometry::BSpline { poles, degree, .. } => {
            ("spline", json!({ "points": poles, "degree": degree }))
        }
    }
}

fn relation_said(c: &Constraint, poles: &BTreeMap<GeoId, String>) -> Value {
    let refs: Vec<String> = [Some(c.first), c.second, c.third]
        .into_iter()
        .flatten()
        .map(|r| match poles.get(&r.geo) {
            Some(name) if r.pos == PointPos::Mid => name.clone(),
            _ => said(r),
        })
        .collect();
    let mut o = Map::new();
    o.insert("id".into(), json!(c.id.0));
    o.insert(word_of(c.kind), json!(refs));
    if c.kind.is_dimensional() {
        o.insert("value".into(), json!(c.value));
        if let Some(e) = &c.expression {
            o.insert("expression".into(), json!(e));
        }
        if !c.driving {
            o.insert("driving".into(), json!(false));
        }
    }
    Value::Object(o)
}

/// A curve of a 3D sketch, said where it is; none for a face only relations
/// hold to.
fn space_shape_of(shape: &SpaceShape) -> Option<(&'static str, Value)> {
    Some(match shape {
        SpaceShape::Point { at } => ("point", json!(at)),
        SpaceShape::Line { start, end } => ("line", json!([start, end])),
        SpaceShape::BSpline {
            poles,
            weights,
            degree,
            ..
        } => {
            let mut v = json!({ "points": poles, "degree": degree });
            if weights.iter().any(|w| (w - 1.0).abs() > 1e-12) {
                v["weights"] = json!(weights);
            }
            ("spline", v)
        }
        // a control point's handle
        SpaceShape::Circle { center, radius } => {
            ("circle", json!({ "centre": center, "radius": radius }))
        }
        SpaceShape::Arc {
            start,
            center,
            end,
            normal,
        } => (
            "arc",
            json!({ "start": start, "centre": center, "end": end, "normal": normal }),
        ),
        SpaceShape::WholeCircle {
            start,
            center,
            normal,
        } => (
            "circle",
            json!({ "centre": center, "radius": far(*start, *center), "normal": normal }),
        ),
        SpaceShape::Face => return None,
    })
}

/// A 3D sketch (the Curves too), said where its curves are: its `geometry`
/// is only what the Top Plane sees of them. A relation read on a plane says
/// which, as `on`; the curves joined into one say which join, as `joined`.
fn describe_space(state: &SketchState, space: &Space) -> Value {
    let poles = poles_said(state);
    let mut shapes = vec![];
    for (i, (g, shape)) in state.geometry.iter().zip(&space.geometry).enumerate() {
        let Some((word, v)) = space_shape_of(shape) else {
            continue;
        };
        let mut o = Map::new();
        o.insert("name".into(), json!(format!("Geo{}", g.id.0)));
        o.insert(word.into(), v);
        if g.construction {
            o.insert("construction".into(), json!(true));
        }
        if let Some(name) = poles.get(&g.id) {
            o.insert("control_point".into(), json!(name));
        }
        if let Some(j) = space.joined.get(i).filter(|j| **j != 0) {
            o.insert("joined".into(), json!(j));
        }
        shapes.push(Value::Object(o));
    }
    let said_on = |c: &Constraint| {
        let plane = c
            .third
            .and_then(|r| r.geo.as_plane())
            .and_then(|i| space.planes.get(i));
        let mut c = c.clone();
        if plane.is_some() {
            c.third = None;
        }
        let mut v = relation_said(&c, &poles);
        if let Some(p) = plane {
            v["on"] = json!(p.label);
        }
        v
    };
    let mine = |c: &&Constraint| c.kind != ConstraintKind::InternalAlignment;
    let relations: Vec<Value> = state
        .constraints
        .iter()
        .filter(mine)
        .filter(|c| !c.kind.is_dimensional())
        .map(said_on)
        .collect();
    let dimensions: Vec<Value> = state
        .constraints
        .iter()
        .filter(|c| c.is_dimension())
        .map(said_on)
        .collect();
    let mut out = json!({
        "space": true,
        "shapes": shapes,
        "relations": relations,
        "dimensions": dimensions,
        "defined": defined(state),
    });
    let external: Vec<Value> = state
        .external
        .iter()
        .zip(&space.external)
        .map(|(g, shape)| match space_shape_of(shape) {
            Some((word, v)) => json!({ "name": said(whole(g.id)), word: v }),
            None => json!({ "name": said(whole(g.id)), "face": true }),
        })
        .collect();
    if !external.is_empty() {
        out["external"] = Value::Array(external);
    }
    out
}

/// A 3D sketch's own curves, each by its number and kind (`spline`, `line`,
/// `arc`, `circle`, `point`): construction and a control point's handle left
/// out, as the Features panel lists the Curves.
pub fn curves_listed(state: &SketchState) -> Vec<(i32, &'static str)> {
    let Some(space) = state.space.as_deref() else {
        return vec![];
    };
    state
        .geometry
        .iter()
        .zip(&space.geometry)
        .filter(|(g, s)| !g.construction && !matches!(s, SpaceShape::Circle { .. }))
        .filter_map(|(g, s)| space_shape_of(s).map(|(word, _)| (g.id.0, word)))
        .collect()
}

/// A sketch, said as it is asked for: a 3D sketch where its curves are in
/// space.
pub fn describe(state: &SketchState) -> Value {
    if let Some(space) = state.space.as_deref() {
        return describe_space(state, space);
    }
    let poles = poles_said(state);
    let item = |g: &GeometryItem, name: String| {
        let (word, v) = shape_of(&g.geometry);
        let mut o = Map::new();
        o.insert("name".into(), json!(name));
        o.insert(word.into(), v);
        if g.construction {
            o.insert("construction".into(), json!(true));
        }
        Value::Object(o)
    };
    let shapes: Vec<Value> = state
        .geometry
        .iter()
        .map(|g| {
            let mut v = item(g, format!("Geo{}", g.id.0));
            // what it is there for: a circle nobody drew
            if let Some(name) = poles.get(&g.id) {
                v["control_point"] = json!(name);
            }
            // an offset's round its distance has used up: a corner for now
            if g.geometry.is_dot() {
                v["absorbed"] = json!(true);
            }
            v
        })
        .collect();
    // what the engine keeps for a curve is no relation anybody made
    let mine = |c: &&Constraint| c.kind != ConstraintKind::InternalAlignment;
    let relations: Vec<Value> = state
        .constraints
        .iter()
        .filter(mine)
        .filter(|c| !c.kind.is_dimensional())
        .map(|c| relation_said(c, &poles))
        .collect();
    let dimensions: Vec<Value> = state
        .constraints
        .iter()
        .filter(|c| c.is_dimension())
        .map(|c| relation_said(c, &poles))
        .collect();
    let mut out = json!({
        "shapes": shapes,
        "relations": relations,
        "dimensions": dimensions,
        "defined": defined(state),
    });
    if !state.external.is_empty() {
        out["external"] = Value::Array(
            state
                .external
                .iter()
                .map(|g| item(g, said(whole(g.id))))
                .collect(),
        );
    }
    out
}

/// How defined a sketch is, and what is wrong with it.
pub fn defined(state: &SketchState) -> Value {
    let s = &state.solve;
    match s.status {
        SolveStatus::Ok if s.dof == 0 => json!({ "state": "fully" }),
        SolveStatus::Ok => json!({ "state": "under", "free": s.dof }),
        status => {
            let ids: Vec<u32> = s
                .conflicting
                .iter()
                .chain(&s.redundant)
                .chain(&s.partially_redundant)
                .chain(&s.malformed)
                .map(|c| c.0)
                .collect();
            let over = matches!(
                status,
                SolveStatus::Redundant | SolveStatus::PartiallyRedundant
            );
            let said = over.then(|| {
                // each by its number, what it is and what it holds: the
                // numbers alone said nothing of which
                let numbers: Vec<String> = ids
                    .iter()
                    .map(
                        |id| match state.constraints.iter().find(|c| c.id.0 == *id) {
                            Some(c) => {
                                let refs: Vec<String> = [Some(c.first), c.second, c.third]
                                    .into_iter()
                                    .flatten()
                                    .map(said)
                                    .collect();
                                format!("{id} ({} of {})", word_of(c.kind), refs.join(" and "))
                            }
                            None => id.to_string(),
                        },
                    )
                    .collect();
                format!(
                    "It is over-defined: {} {} what the others hold already. Take out one \
                     (sketch.change remove), or give a dimension \"driving\": false",
                    numbers.join(", "),
                    if ids.len() == 1 { "holds" } else { "hold" }
                )
            });
            json!({
                "state": match status {
                    _ if over => "over",
                    SolveStatus::Conflicting => "conflicting",
                    _ => "unsolved",
                },
                "because": ids,
                "message": s.message.as_ref().map(|m| m.english()).or(said),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two projected lines meeting, the first from the origin, and a line
    /// drawn from where they meet: the drawn end is joined to a projected
    /// end there, and nothing else is related, the two projected ends being
    /// where the model holds them, the one at the origin too.
    #[test]
    fn a_drawn_end_is_joined_to_a_projected_end_and_projected_ends_are_left() {
        let mut d = Drawing::default();
        let item = |id: i32, start: Point2, end: Point2| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: true,
        };
        d.name("p", &item(0, [0.0, 0.0], [10.0, 0.0]));
        d.name("q", &item(1, [10.0, 0.0], [10.0, 10.0]));
        d.shapes(&json!([{"line": [[10, 0], [20, 5]], "name": "a"}]))
            .unwrap();
        d.join();
        let pairs: Vec<(GeoRef, GeoRef)> = d
            .related
            .iter()
            .filter_map(|op| match op {
                SketchOp::AddConstraint {
                    kind: ConstraintKind::Coincident,
                    first,
                    second: Some(second),
                    ..
                } => Some((*first, *second)),
                _ => None,
            })
            .collect();
        let drawn = start(d.curve("a").unwrap());
        assert_eq!(pairs.len(), 1, "{pairs:?}");
        let (x, y) = pairs[0];
        let other = if x == drawn { y } else { x };
        assert!(x == drawn || y == drawn, "{pairs:?}");
        assert!(
            other == end(GeoId(0)) || other == start(GeoId(1)),
            "{pairs:?}"
        );
    }

    /// Lettering: "O8" is an O of two outlines and an 8
    /// of three, each closed and joined end to end, capitals as tall as
    /// asked from where the baseline starts, turned with it; nothing to
    /// draw is refused.
    #[test]
    fn text_is_drawn_as_its_letters_closed_outlines() {
        let mut d = Drawing::default();
        d.shapes(&json!([{"text": "O8", "at": [5, 2], "height": 10, "name": "t"}]))
            .unwrap();
        d.join();
        let outlines: std::collections::BTreeSet<&str> = d
            .names
            .keys()
            .filter_map(|n| n.strip_prefix("t.")?.split('.').next())
            .collect();
        assert_eq!(outlines.len(), 5, "{outlines:?}");
        // every end of every piece is joined to another's: closed outlines
        let pieces = d.names.keys().filter(|n| n.starts_with("t.")).count();
        let joins = d
            .related
            .iter()
            .filter(|op| {
                matches!(
                    op,
                    SketchOp::AddConstraint {
                        kind: ConstraintKind::Coincident,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(joins, pieces, "one join for each piece's end");
        // the O's capital height, from the baseline at y 2 (its overshoot a
        // little past 10)
        let geometry = |d: &Drawing| -> Vec<Geometry> {
            d.ops
                .iter()
                .filter_map(|op| match op {
                    SketchOp::AddGeometry { geometry, .. } => Some(geometry.clone()),
                    _ => None,
                })
                .collect()
        };
        let ys: Vec<f64> = geometry(&d)
            .into_iter()
            .flat_map(|g| match g {
                Geometry::Line { start, end } => vec![start[1], end[1]],
                Geometry::BSpline { poles, .. } => poles.iter().map(|p| p[1]).collect(),
                _ => vec![],
            })
            .collect();
        let (lo, hi) = ys
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(*y), b.max(*y)));
        assert!(
            (lo - 2.0).abs() < 0.5 && (hi - 12.0).abs() < 0.5,
            "{lo} to {hi}"
        );
        // turned a quarter: the letters go up from where they start
        let mut up = Drawing::default();
        up.shapes(&json!([{"text": "I", "at": [0, 0], "height": 10, "angle": 90, "name": "t"}]))
            .unwrap();
        let xs: Vec<f64> = geometry(&up)
            .into_iter()
            .flat_map(|g| match g {
                Geometry::Line { start, end } => vec![start[0], end[0]],
                _ => vec![],
            })
            .collect();
        assert!(xs.iter().all(|x| *x <= 1e-9), "{xs:?}");
        let mut none = Drawing::default();
        assert!(none.shapes(&json!([{"text": "  "}])).is_err());
    }

    /// distance_x and distance_y from a point to a line are refused naming
    /// distance, which is the dimension for that; across a line, or between
    /// two points, they are taken.
    #[test]
    fn a_horizontal_distance_from_a_point_to_a_line_says_to_use_distance() {
        let values: Values = &|_, _| Err("no variables".into());
        for word in ["distance_x", "distance_y"] {
            let mut d = Drawing::default();
            d.shapes(&json!([{"line": [[30, 0], [30, 20]], "name": "l"}, {"point": [10, 5], "name": "q"}]))
                .unwrap();
            let why = d
                .dimensions_of(&json!([{word: ["q", "l"], "value": 25}]), values)
                .unwrap_err();
            assert!(why.contains("use distance"), "{word}: {why}");
            let mut d = Drawing::default();
            d.shapes(&json!([{"line": [[30, 0], [30, 20]], "name": "l"}, {"point": [10, 5], "name": "q"}]))
                .unwrap();
            d.dimensions_of(
                &json!([{word: ["q", "l.start"], "value": 25}, {word: ["l"], "value": 20}]),
                values,
            )
            .unwrap();
        }
    }
}
