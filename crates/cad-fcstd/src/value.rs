//! A property's value, read by the element it is written as. What no part
//! needs, and what holds a program's state (a script's object, pickled or as
//! JSON), is [`Value::Unread`].

use crate::sketch::{self, Curve, Relation};
use roxmltree::Node;
use std::collections::BTreeMap;

/// A link to an object, and the elements of it meant.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    /// The object's name; empty: a link to nothing.
    pub object: String,
    /// Each by its number on the object's shape (`Edge12`), or as the file
    /// writes what is no element of a shape (`YZ_Plane.`); empty: the whole.
    /// A name written longer (with how the element came to be before it) is
    /// kept to its last part.
    pub elements: Vec<String>,
    /// Each as the file writes it: the way down to what is meant through what
    /// holds it, a dot between (`Body.Pad.Face6`).
    pub paths: Vec<String>,
    /// It names an object of another file.
    pub outside: bool,
    /// Which file that is: a path from this one's folder, or a whole one.
    pub file: String,
}

/// A place: a point and a turn, as a unit quaternion (x, y, z, w).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub at: [f64; 3],
    pub turn: [f64; 4],
}

impl Placement {
    pub const NONE: Placement = Placement {
        at: [0.0; 3],
        turn: [0.0, 0.0, 0.0, 1.0],
    };

    /// A direction turned.
    pub fn turned(&self, v: [f64; 3]) -> [f64; 3] {
        let [x, y, z, w] = self.turn;
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let q = [x, y, z];
        let t = cross(q, v).map(|c| 2.0 * c);
        let u = cross(q, t);
        [0, 1, 2].map(|i| v[i] + w * t[i] + u[i])
    }

    /// A point placed.
    pub fn place(&self, p: [f64; 3]) -> [f64; 3] {
        let v = self.turned(p);
        [0, 1, 2].map(|i| v[i] + self.at[i])
    }

    /// `self` after `inner`: what is placed by `inner`, then by `self`.
    pub fn over(&self, inner: &Placement) -> Placement {
        let ([ax, ay, az, aw], [bx, by, bz, bw]) = (self.turn, inner.turn);
        Placement {
            at: self.place(inner.at),
            turn: [
                aw * bx + ax * bw + ay * bz - az * by,
                aw * by - ax * bz + ay * bw + az * bx,
                aw * bz + ax * by - ay * bx + az * bw,
                aw * bw - ax * bx - ay * by - az * bz,
            ],
        }
    }

    pub fn inverse(&self) -> Placement {
        let [x, y, z, w] = self.turn;
        let back = Placement {
            at: [0.0; 3],
            turn: [-x, -y, -z, w],
        };
        Placement {
            at: back.turned(self.at).map(|v| -v),
            ..back
        }
    }

    /// Whether it moves nothing, to a hundredth of a micron and a millionth
    /// of a degree.
    pub fn is_none(&self) -> bool {
        self.at.iter().all(|v| v.abs() < 1e-8) && self.turns_nothing()
    }

    pub fn turns_nothing(&self) -> bool {
        self.turn[..3].iter().all(|v| v.abs() < 1e-8)
    }

    /// Whether it leaves the origin where it is.
    pub fn stays(&self) -> bool {
        self.at.iter().all(|v| v.abs() < 1e-9)
    }
}

/// A cell of a spreadsheet: where it is, what was typed, and its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub address: String,
    pub content: String,
    pub alias: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    Whole(i64),
    /// One of a list, by its place; the list where the file writes it.
    Choice {
        index: i64,
        list: Vec<String>,
    },
    Switch(bool),
    Text(String),
    Links(Vec<Link>),
    Placement(Placement),
    Vector([f64; 3]),
    /// The zip entry a value is kept in (a shape).
    Entry(String),
    Curves(Vec<Curve>),
    Relations(Vec<Relation>),
    /// Each a property's path and the formula it is worked out by.
    Formulas(Vec<(String, String)>),
    Cells(Vec<Cell>),
    Map(BTreeMap<String, String>),
    Unread,
}

/// A number attribute; none where it is not a finite one.
pub(crate) fn number(n: Node<'_, '_>, name: &str) -> Option<f64> {
    n.attribute(name)?
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

pub(crate) fn whole(n: Node<'_, '_>, name: &str) -> Option<i64> {
    n.attribute(name)?.trim().parse::<i64>().ok()
}

fn switch(n: Node<'_, '_>, name: &str) -> bool {
    matches!(n.attribute(name), Some("true" | "1"))
}

/// An element's name as its number on the shape: the last part of it.
fn element(name: &str) -> String {
    let last = name.rsplit('.').next().unwrap_or(name);
    if last.is_empty() { name } else { last }.to_owned()
}

/// The properties of an object's (or the document's) element.
pub(crate) fn properties(object: Node<'_, '_>) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for list in object.children().filter(|n| n.has_tag_name("Properties")) {
        for p in list.children().filter(|n| n.has_tag_name("Property")) {
            let Some(name) = p.attribute("name") else {
                continue;
            };
            let ty = p.attribute("type").unwrap_or_default();
            out.insert(name.to_owned(), read(p, ty));
        }
    }
    out
}

fn read(p: Node<'_, '_>, ty: &str) -> Value {
    // a script's own state: never read
    if ty.contains("Python") {
        return Value::Unread;
    }
    let Some(v) = p.children().find(|n| n.is_element()) else {
        return Value::Unread;
    };
    let children = |name: &'static str| v.children().filter(move |n| n.has_tag_name(name));
    match v.tag_name().name() {
        "Float" => number(v, "value").map_or(Value::Unread, Value::Number),
        "Integer" => {
            let Some(index) = whole(v, "value") else {
                return Value::Unread;
            };
            if ty.ends_with("Enumeration") {
                let list = p
                    .children()
                    .find(|n| n.has_tag_name("CustomEnumList"))
                    .into_iter()
                    .flat_map(|l| l.children())
                    .filter(|n| n.has_tag_name("Enum"))
                    .filter_map(|n| n.attribute("value").map(str::to_owned))
                    .collect();
                Value::Choice { index, list }
            } else {
                Value::Whole(index)
            }
        }
        "Bool" => Value::Switch(switch(v, "value")),
        "String" | "Uuid" => Value::Text(v.attribute("value").unwrap_or_default().to_owned()),
        "Link" => Value::Links(vec![Link {
            object: v.attribute("value").unwrap_or_default().to_owned(),
            ..Link::default()
        }]),
        "LinkList" => Value::Links(
            children("Link")
                .map(|l| Link {
                    object: l.attribute("value").unwrap_or_default().to_owned(),
                    ..Link::default()
                })
                .collect(),
        ),
        "LinkSub" => Value::Links(vec![Link {
            object: v.attribute("value").unwrap_or_default().to_owned(),
            elements: children("Sub")
                .filter_map(|s| s.attribute("value"))
                .filter(|s| !s.is_empty())
                .map(element)
                .collect(),
            paths: children("Sub")
                .filter_map(|s| s.attribute("value"))
                .map(str::to_owned)
                .collect(),
            ..Link::default()
        }]),
        // each row one element: rows of one object after another are one link
        // only where a property means them so, so each stays its own
        "LinkSubList" => Value::Links(
            children("Link")
                .map(|l| Link {
                    object: l.attribute("obj").unwrap_or_default().to_owned(),
                    elements: l
                        .attribute("sub")
                        .filter(|s| !s.is_empty())
                        .map(element)
                        .into_iter()
                        .collect(),
                    paths: l.attribute("sub").map(str::to_owned).into_iter().collect(),
                    ..Link::default()
                })
                .collect(),
        ),
        "XLink" => Value::Links(vec![xlink(v)]),
        "XLinkSubList" | "XLinkList" => Value::Links(
            v.children()
                .filter(|n| n.has_tag_name("XLink") || n.has_tag_name("Link"))
                .map(xlink)
                .collect(),
        ),
        "PropertyPlacement" => placement(v).map_or(Value::Unread, Value::Placement),
        "PropertyVector" => match (
            number(v, "valueX"),
            number(v, "valueY"),
            number(v, "valueZ"),
        ) {
            (Some(x), Some(y), Some(z)) => Value::Vector([x, y, z]),
            _ => Value::Unread,
        },
        "Part" | "FilletEdges" | "FloatList" | "VectorList" | "PlacementList" => {
            Value::Entry(v.attribute("file").unwrap_or_default().to_owned())
        }
        "GeometryList" => Value::Curves(children("Geometry").map(sketch::curve).collect()),
        "ConstraintList" => Value::Relations(children("Constrain").map(sketch::relation).collect()),
        "ExpressionEngine" => Value::Formulas(
            children("Expression")
                .filter_map(|e| {
                    Some((
                        e.attribute("path")?.to_owned(),
                        e.attribute("expression")?.to_owned(),
                    ))
                })
                .collect(),
        ),
        "Cells" => Value::Cells(
            children("Cell")
                .map(|c| {
                    let a = |n: &str| c.attribute(n).unwrap_or_default().to_owned();
                    Cell {
                        address: a("address"),
                        content: a("content"),
                        alias: a("alias"),
                    }
                })
                .collect(),
        ),
        "Map" => Value::Map(
            children("Item")
                .filter_map(|i| {
                    Some((
                        i.attribute("key")?.to_owned(),
                        i.attribute("value")?.to_owned(),
                    ))
                })
                .collect(),
        ),
        _ => Value::Unread,
    }
}

fn xlink(v: Node<'_, '_>) -> Link {
    let paths: Vec<String> = v
        .children()
        .filter(|n| n.has_tag_name("Sub"))
        .filter_map(|s| s.attribute("value"))
        .chain(v.attribute("sub"))
        .map(str::to_owned)
        .collect();
    let mut elements: Vec<String> = paths
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| element(s))
        .collect();
    elements.dedup();
    let file = v.attribute("file").unwrap_or_default().to_owned();
    Link {
        object: v
            .attribute("name")
            .or(v.attribute("obj"))
            .or(v.attribute("value"))
            .unwrap_or_default()
            .to_owned(),
        elements,
        paths,
        outside: !file.is_empty(),
        file,
    }
}

fn placement(v: Node<'_, '_>) -> Option<Placement> {
    let at = [number(v, "Px")?, number(v, "Py")?, number(v, "Pz")?];
    // the axis and the angle where they are written: a turn kept as a
    // quaternion alone loses the last digits
    let turn = match (
        number(v, "A"),
        number(v, "Ox"),
        number(v, "Oy"),
        number(v, "Oz"),
    ) {
        (Some(a), Some(x), Some(y), Some(z)) => {
            let n = (x * x + y * y + z * z).sqrt();
            if n < 1e-12 {
                [0.0, 0.0, 0.0, 1.0]
            } else {
                let (s, c) = (a / 2.0).sin_cos();
                [x / n * s, y / n * s, z / n * s, c]
            }
        }
        _ => {
            let q = [
                number(v, "Q0")?,
                number(v, "Q1")?,
                number(v, "Q2")?,
                number(v, "Q3")?,
            ];
            let n = q.iter().map(|v| v * v).sum::<f64>().sqrt();
            if n < 1e-12 {
                [0.0, 0.0, 0.0, 1.0]
            } else {
                q.map(|v| v / n)
            }
        }
    };
    Some(Placement { at, turn })
}
