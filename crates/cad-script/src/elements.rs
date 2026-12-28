//! Which of a model's faces, edges and vertices are meant, by what they are
//! and where: a script says "the edges along Z" or "the face on top", never
//! a number it would have to look up, as a number moves when the model
//! changes.

use cad_core::ids::{ElementName, ObjectName};
use cad_protocol::methods::shape::{ElementInfo, Form};
use serde_json::{Map, Value, json};

/// A face, an edge or a vertex.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Face,
    Edge,
    Vertex,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Face, Kind::Edge, Kind::Vertex];

    /// How the engine's names of it begin.
    pub fn prefix(self) -> &'static str {
        match self {
            Kind::Face => "Face",
            Kind::Edge => "Edge",
            Kind::Vertex => "Vertex",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Kind::Face => "face",
            Kind::Edge => "edge",
            Kind::Vertex => "vertex",
        }
    }

    pub fn read(word: &str) -> Option<Kind> {
        Kind::ALL
            .into_iter()
            .find(|k| k.word() == word.trim().trim_end_matches('s') || word.trim() == k.word())
            .or((word.trim() == "vertices").then_some(Kind::Vertex))
    }

    /// Of an element's name (`Face3`).
    pub fn of(element: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| {
            element
                .strip_prefix(k.prefix())
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
    }
}

/// One of a model's elements, before it is measured.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub element: ElementName,
    pub kind: Kind,
    /// The body it is of, by its engine name.
    pub body: Option<ObjectName>,
    /// The box it is in, as drawn; none where it is not drawn.
    pub bounds: Option<[[f32; 3]; 2]>,
}

/// One of a model's elements, measured.
#[derive(Clone, Debug)]
pub struct Found {
    pub candidate: Candidate,
    pub info: ElementInfo,
}

/// Which elements are meant.
#[derive(Clone, Debug, Default)]
pub struct Find {
    pub kind: Option<Kind>,
    /// A body's name.
    pub body: Option<String>,
    /// The feature that made it.
    pub made_by: Option<String>,
    form: Option<Form>,
    /// A flat face's way out of the material.
    normal: Option<[f64; 3]>,
    /// A straight edge's way, or an axis's, either way round.
    along: Option<[f64; 3]>,
    /// All of it at this place along an axis.
    at: [Option<f64>; 3],
    radius: Option<f64>,
    length: Option<f64>,
    area: Option<f64>,
    near: Option<[f64; 3]>,
    largest: Option<usize>,
    smallest: Option<usize>,
    first: Option<usize>,
}

/// The words a find takes, each with what it means.
pub const WORDS: &[(&str, &str)] = &[
    ("kind", "face, edge or vertex"),
    (
        "body",
        "a body's name, or a curve's: its own edges and vertices, as Curve:Edge1",
    ),
    ("made_by", "the feature that made it, by name"),
    (
        "form",
        "plane, cylinder, cone, sphere, torus, line, arc, circle, ellipse, point or freeform",
    ),
    (
        "normal",
        "a flat face's way out of the material: [x, y, z], or x, -x, y, -y, z, -z",
    ),
    (
        "along",
        "a straight edge's way or a round one's axis, either way round",
    ),
    ("x", "all of it at this X, mm"),
    ("y", "all of it at this Y, mm"),
    ("z", "all of it at this Z, mm"),
    ("radius", "mm"),
    ("length", "an edge's, mm"),
    ("area", "a face's, mm²"),
    ("near", "[x, y, z]: the nearest first"),
    ("largest", "how many, the largest first"),
    ("smallest", "how many, the smallest first"),
    ("first", "how many of those found"),
];

/// How near a length is to the one asked for, mm.
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-4_f64.max(b.abs() * 1e-5)
}

/// A drawn place is to single precision.
fn drawn(a: f32, b: f64) -> bool {
    (f64::from(a) - b).abs() <= 2e-3_f64.max(b.abs() * 1e-5)
}

fn way(v: &Value, what: &str) -> Result<[f64; 3], String> {
    let d = match v {
        Value::String(s) => match s.trim().to_lowercase().trim_start_matches('+') {
            "x" => [1.0, 0.0, 0.0],
            "-x" => [-1.0, 0.0, 0.0],
            "y" => [0.0, 1.0, 0.0],
            "-y" => [0.0, -1.0, 0.0],
            "z" => [0.0, 0.0, 1.0],
            "-z" => [0.0, 0.0, -1.0],
            _ => return Err(format!("{what}: {s} is not x, y or z")),
        },
        v => three(v, what)?,
    };
    let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if n < 1e-9 {
        return Err(format!("{what} has no length"));
    }
    Ok(d.map(|x| x / n))
}

/// A point or a direction in space.
pub fn three(v: &Value, what: &str) -> Result<[f64; 3], String> {
    let list: Option<Vec<f64>> = v
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_f64).collect());
    match list.as_deref() {
        Some([x, y, z]) if v.as_array().is_some_and(|a| a.len() == 3) => Ok([*x, *y, *z]),
        _ => Err(format!("{what}: {v} is not [x, y, z]")),
    }
}

impl Find {
    /// Reads a find; an unknown word is refused, as what it was meant to
    /// leave out would be found.
    pub fn read(v: &Value) -> Result<Find, String> {
        let o = v
            .as_object()
            .ok_or_else(|| format!("{v} is not what to find"))?;
        let mut f = Find::default();
        let number = |v: &Value, k: &str| {
            v.as_f64()
                .ok_or_else(|| format!("{k}: {v} is not a number"))
        };
        let many = |v: &Value, k: &str| {
            v.as_u64()
                .filter(|n| *n > 0)
                .map(|n| n as usize)
                .ok_or_else(|| format!("{k}: {v} is not how many"))
        };
        for (k, v) in o {
            if v.is_null() {
                continue;
            }
            let text = || {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{k}: {v} is not a name"))
            };
            match k.as_str() {
                "kind" => {
                    f.kind = Some(
                        Kind::read(&text()?)
                            .ok_or_else(|| "kind is face, edge or vertex".to_owned())?,
                    );
                }
                "body" => f.body = Some(text()?),
                "made_by" => f.made_by = Some(text()?),
                "form" => {
                    f.form = Some(
                        serde_json::from_value(v.clone())
                            .map_err(|_| format!("there is no form {v}"))?,
                    );
                }
                "normal" => f.normal = Some(way(v, k)?),
                "along" => f.along = Some(way(v, k)?),
                "x" => f.at[0] = Some(number(v, k)?),
                "y" => f.at[1] = Some(number(v, k)?),
                "z" => f.at[2] = Some(number(v, k)?),
                "radius" => f.radius = Some(number(v, k)?),
                "length" => f.length = Some(number(v, k)?),
                "area" => f.area = Some(number(v, k)?),
                "near" => f.near = Some(three(v, k)?),
                "largest" => f.largest = Some(many(v, k)?),
                "smallest" => f.smallest = Some(many(v, k)?),
                "first" => f.first = Some(many(v, k)?),
                _ => {
                    return Err(format!(
                        "there is no {k} to find by: {}",
                        WORDS.iter().map(|(w, _)| *w).collect::<Vec<_>>().join(", ")
                    ));
                }
            }
        }
        Ok(f)
    }

    /// Whether an element not measured yet may be one.
    pub fn may(&self, c: &Candidate, body_is: &dyn Fn(&str, &ObjectName) -> bool) -> bool {
        if self.kind.is_some_and(|k| k != c.kind) {
            return false;
        }
        if let Some(b) = &self.body
            && !c.body.as_ref().is_some_and(|own| body_is(b, own))
        {
            return false;
        }
        if self.normal.is_some() && c.kind != Kind::Face
            || self.length.is_some() && c.kind != Kind::Edge
            || self.area.is_some() && c.kind != Kind::Face
        {
            return false;
        }
        if self.at.iter().any(Option::is_some) {
            let Some([lo, hi]) = c.bounds else {
                return false;
            };
            for i in 0..3 {
                if let Some(at) = self.at[i]
                    && !(drawn(lo[i], at) && drawn(hi[i], at))
                {
                    return false;
                }
            }
        }
        true
    }

    /// Those meant of the elements measured, in order.
    pub fn choose(
        &self,
        mut all: Vec<Found>,
        made_by_is: &dyn Fn(&str, &ObjectName) -> bool,
    ) -> Vec<Found> {
        all.retain(|f| self.is(f, made_by_is));
        if let Some(near) = self.near {
            let far = |f: &Found| {
                let Some([lo, hi]) = f.candidate.bounds else {
                    return f64::INFINITY;
                };
                let c = f.info.position.filter(|_| f.candidate.kind != Kind::Edge);
                let c = c.unwrap_or_else(|| {
                    std::array::from_fn(|i| (f64::from(lo[i]) + f64::from(hi[i])) / 2.0)
                });
                (0..3).map(|i| (c[i] - near[i]).powi(2)).sum::<f64>()
            };
            all.sort_by(|a, b| far(a).total_cmp(&far(b)));
        }
        let size = |f: &Found| f.info.area.or(f.info.length).unwrap_or(0.0);
        if let Some(n) = self.largest {
            all.sort_by(|a, b| size(b).total_cmp(&size(a)));
            all.truncate(n);
        }
        if let Some(n) = self.smallest {
            all.sort_by(|a, b| size(a).total_cmp(&size(b)));
            all.truncate(n);
        }
        if let Some(n) = self.first {
            all.truncate(n);
        }
        all
    }

    fn is(&self, f: &Found, made_by_is: &dyn Fn(&str, &ObjectName) -> bool) -> bool {
        let i = &f.info;
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let unit = |d: [f64; 3]| {
            let n = dot(d, d).sqrt();
            d.map(|x| x / n.max(1e-12))
        };
        const STRAIGHT: f64 = 1.0 - 1e-6;
        if self.form.is_some_and(|want| want != i.form) {
            return false;
        }
        if let Some(n) = self.normal
            && !(i.form == Form::Plane && i.direction.is_some_and(|d| dot(unit(d), n) > STRAIGHT))
        {
            return false;
        }
        if let Some(a) = self.along
            && !(i.form != Form::Plane
                && i.direction
                    .is_some_and(|d| dot(unit(d), a).abs() > STRAIGHT))
        {
            return false;
        }
        for (want, has) in [
            (self.radius, i.radius),
            (self.length, i.length),
            (self.area, i.area),
        ] {
            if let Some(want) = want
                && !has.is_some_and(|h| close(h, want))
            {
                return false;
            }
        }
        if let Some(by) = &self.made_by
            && !i.made_by.as_ref().is_some_and(|m| made_by_is(by, m))
        {
            return false;
        }
        true
    }
}

/// An element, said: what it is and where.
pub fn describe(f: &Found, name: &dyn Fn(&ObjectName) -> String) -> Value {
    let i = &f.info;
    let mut o = Map::new();
    o.insert("element".into(), json!(i.element.as_str()));
    o.insert("form".into(), json!(i.form));
    if let Some(b) = &f.candidate.body {
        o.insert("body".into(), json!(name(b)));
    }
    let mut put = |k: &str, v: Option<f64>| {
        if let Some(v) = v {
            o.insert(k.into(), json!(v));
        }
    };
    put("area", i.area);
    put("length", i.length);
    put("radius", i.radius);
    if let Some(d) = i.direction {
        let word = if i.form == Form::Plane {
            "normal"
        } else {
            "along"
        };
        o.insert(word.into(), json!(d));
    }
    if let Some(p) = i.position {
        o.insert("position".into(), json!(p));
    }
    if let Some(b) = f.candidate.bounds {
        o.insert("box".into(), json!(b));
    }
    if let Some(m) = &i.made_by {
        o.insert("made_by".into(), json!(name(m)));
    }
    Value::Object(o)
}
