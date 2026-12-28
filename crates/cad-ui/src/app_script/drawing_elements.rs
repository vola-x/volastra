//! What a view shows of the model, as a script finds and names it: the edges, corners and outlines a dimension, a
//! leader or a centre mark goes on, by name, or by what they are and where.

use super::drawing::{listed, or_list, point_of, view_arg};
use super::drawing_read::{near, place};
use super::*;
use crate::drawing_edit::DrawingEditor;
use cad_core::ids::{ElementKind, ElementName};
use cad_drawing::geom::{self, P2};
use cad_drawing::model::{AnchorAt, HiddenLines, TangentEdges, ViewId, ViewKind};
use cad_drawing::pick::{self, ModelPick, PickKind};
use cad_protocol::methods::drawing::{Curve2, EdgeClass, ElementGeometry};

/// How many elements are said at once, where no other number is asked.
const MOST: usize = 200;

/// What is taken for level, upright or of one size.
const CLOSE: f64 = 1e-4;

/// An element of the model as a view shows it, its pieces (a line seen in
/// part, hidden in part) made one.
#[derive(Clone)]
pub(super) struct Shown {
    /// As a script names it: `Edge12`, `Pin<1>:Edge12`.
    pub name: String,
    element: ElementName,
    component: Option<ObjectName>,
    kind: Kind,
    /// In the view frame; none for a corner.
    pub curve: Option<Curve2>,
    /// Where it is in the view frame: a corner's point, a round one's
    /// centre, the middle of any other.
    pub at: P2,
    /// Which of the view's curves, points or bends to pick for it.
    index: u32,
    hidden: bool,
    partly: bool,
    /// A line drawn of a round edge seen edge-on: its ends are where the
    /// edge turns, no corners (`ProjectedCurve::edge_on`).
    edge_on: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Edge,
    /// The outline of a curved face.
    Outline,
    Vertex,
    /// A bend line of a flat pattern.
    Bend,
}

fn middle(c: &Curve2) -> P2 {
    match c {
        Curve2::Circle { center, .. }
        | Curve2::Arc { center, .. }
        | Curve2::Ellipse { center, .. }
        | Curve2::EllipticArc { center, .. } => *center,
        c => {
            let pts = geom::flatten(c, 0.05);
            let whole = geom::polyline_length(&pts) / 2.0;
            let mut gone = 0.0;
            for w in pts.windows(2) {
                let d = geom::dist(w[0], w[1]);
                if gone + d >= whole && d > 0.0 {
                    return geom::lerp(w[0], w[1], (whole - gone) / d);
                }
                gone += d;
            }
            pts.first().copied().unwrap_or([0.0, 0.0])
        }
    }
}

fn length(c: &Curve2) -> f64 {
    match c {
        Curve2::Line { start, end } => geom::dist(*start, *end),
        Curve2::Circle { radius, .. } => std::f64::consts::TAU * radius,
        Curve2::Arc {
            radius, start, end, ..
        } => radius * geom::sweep(*start, *end),
        c => geom::polyline_length(&geom::flatten(c, 0.01)),
    }
}

/// Two pieces of one element as one, where they are of one line or circle.
/// A curved outline's extreme in its view: its
/// farthest point right (0), up (1), left (2) or down (3).
fn outline_extreme(c: &Curve2, k: u8) -> P2 {
    cad_drawing::layout::extremes_of(&geom::flatten(c, 0.01))[usize::from(k % 4)]
}

fn joined(a: &Curve2, b: &Curve2) -> Option<Curve2> {
    match (a, b) {
        (Curve2::Line { start, end }, Curve2::Line { start: s2, end: e2 }) => {
            let u = geom::norm(geom::sub(*end, *start));
            let t = |p: P2| geom::dot(geom::sub(p, *start), u);
            let off = |p: P2| geom::cross(u, geom::sub(p, *start)).abs();
            if off(*s2) > 1e-3 || off(*e2) > 1e-3 {
                return None;
            }
            let all = [*start, *end, *s2, *e2];
            let lo = all.iter().copied().min_by(|p, q| t(*p).total_cmp(&t(*q)))?;
            let hi = all.iter().copied().max_by(|p, q| t(*p).total_cmp(&t(*q)))?;
            Some(Curve2::Line { start: lo, end: hi })
        }
        (
            Curve2::Circle { center, radius } | Curve2::Arc { center, radius, .. },
            Curve2::Circle {
                center: c2,
                radius: r2,
            }
            | Curve2::Arc {
                center: c2,
                radius: r2,
                ..
            },
        ) => {
            if geom::dist(*center, *c2) > 1e-3 || (radius - r2).abs() > 1e-3 {
                return None;
            }
            match (a, b) {
                (
                    Curve2::Arc { start, end, .. },
                    Curve2::Arc {
                        start: s, end: e, ..
                    },
                ) => {
                    let whole = geom::sweep(*start, *end) + geom::sweep(*s, *e);
                    if whole > std::f64::consts::TAU - 1e-3 {
                        return Some(Curve2::Circle {
                            center: *center,
                            radius: *radius,
                        });
                    }
                    let touch = |x: f64, y: f64| geom::wrap_pi(x - y).abs() < 1e-3;
                    let (from, to) = match (touch(*end, *s), touch(*e, *start)) {
                        (true, _) => (*start, *e),
                        (_, true) => (*s, *end),
                        _ => return None,
                    };
                    Some(Curve2::Arc {
                        center: *center,
                        radius: *radius,
                        start: from,
                        end: to,
                    })
                }
                (Curve2::Circle { .. }, _) => Some(a.clone()),
                _ => Some(b.clone()),
            }
        }
        _ => None,
    }
}

/// What a view shows of the model, `hidden` too.
pub(super) fn shown(e: &DrawingEditor, view: ViewId, hidden: bool) -> Result<Vec<Shown>, String> {
    let d = &e.drawing;
    let v = d.view(view).ok_or("That view no longer exists")?;
    let Some(proj) = e.lines(view) else {
        return Err(super::drawing_read::view_wrong(e, v)
            .map(|why| format!("{}: {why}", v.name))
            .unwrap_or_else(|| format!("{} is not drawn yet", v.name)));
    };
    let inside = |p: P2| match &v.kind {
        ViewKind::Detail { center, radius, .. } => geom::dist(p, *center) <= radius + 1e-9,
        _ => true,
    };
    let draws = hidden || v.hidden_lines != HiddenLines::Removed;
    let called = |c: &Option<ObjectName>| c.as_ref().map(|c| e.component_display(view, c));
    let mut out: Vec<Shown> = vec![];
    let mut at: std::collections::HashMap<(Option<ObjectName>, ElementName, bool), Vec<usize>> =
        Default::default();
    for (i, c) in proj.curves.iter().enumerate() {
        let Some(source) = &c.source else { continue };
        let outline = c.class == EdgeClass::Silhouette;
        // a curved face's outline is listed after, as its runs
        if (outline && !matches!(c.curve, Curve2::Line { .. }))
            || (!outline && !source.as_str().starts_with("Edge"))
            || (!c.visible && !draws)
            || (c.class == EdgeClass::Tangent && v.tangent == TangentEdges::Removed)
            || !inside(middle(&c.curve)) && !geom::flatten(&c.curve, 0.05).into_iter().any(inside)
        {
            continue;
        }
        let key = (c.component.clone(), source.clone(), outline);
        // a piece of one there already
        let known = at.entry(key).or_default();
        let with = known
            .iter()
            .copied()
            .find_map(|k| {
                let whole = joined(out[k].curve.as_ref()?, &c.curve)?;
                Some((k, whole))
            })
            // pieces of one ellipse or curve are one, the longest said
            .or_else(|| {
                let k = *known.first()?;
                let own = out[k].curve.as_ref()?;
                let line = |c: &Curve2| matches!(c, Curve2::Line { .. });
                (!line(own) && !line(&c.curve)).then(|| {
                    let longer = match length(&c.curve) > length(own) {
                        true => c.curve.clone(),
                        false => own.clone(),
                    };
                    (k, longer)
                })
            });
        if let Some((k, whole)) = with {
            let s = &mut out[k];
            let own = &proj.curves[s.index as usize];
            // the piece picked: one seen before one hidden, the longer first
            if (c.visible, length(&c.curve)) > (own.visible, length(&own.curve)) {
                s.index = i as u32;
            }
            s.partly |= s.hidden == c.visible;
            s.hidden &= !c.visible;
            s.at = middle(&whole);
            s.curve = Some(whole);
            continue;
        }
        // an outline of one face on two sides is two
        known.push(out.len());
        out.push(Shown {
            name: match called(&c.component) {
                Some(of) => format!("{of}:{}", source.as_str()),
                None => source.as_str().to_owned(),
            },
            element: source.clone(),
            component: c.component.clone(),
            kind: if outline { Kind::Outline } else { Kind::Edge },
            at: middle(&c.curve),
            curve: Some(c.curve.clone()),
            index: i as u32,
            hidden: !c.visible,
            partly: false,
            edge_on: c.edge_on,
        });
    }
    // a curved face's outline, each run of it one, its pieces joined
    // (a loft's side seen from the side was left out)
    let mut faces: Vec<&ElementName> = vec![];
    for c in &proj.curves {
        if let Some(source) = &c.source
            && c.class == EdgeClass::Silhouette
            && !matches!(c.curve, Curve2::Line { .. })
            && !faces.contains(&source)
        {
            faces.push(source);
        }
    }
    for face in faces {
        for run in cad_drawing::layout::outline_runs(&proj.curves, face, 0.01) {
            let listed: Vec<usize> = run
                .pieces
                .iter()
                .copied()
                .filter(|&i| {
                    let c = &proj.curves[i];
                    (c.visible || draws)
                        && (inside(middle(&c.curve))
                            || geom::flatten(&c.curve, 0.05).into_iter().any(inside))
                })
                .collect();
            let Some(&first) = listed.iter().max_by(|&&a, &&b| {
                let key = |i: usize| (proj.curves[i].visible, length(&proj.curves[i].curve));
                key(a).0.cmp(&key(b).0).then(key(a).1.total_cmp(&key(b).1))
            }) else {
                continue;
            };
            let seen = listed.iter().filter(|&&i| proj.curves[i].visible).count();
            let curve = Curve2::Polyline { points: run.points };
            out.push(Shown {
                name: match called(&run.component) {
                    Some(of) => format!("{of}:{}", face.as_str()),
                    None => face.as_str().to_owned(),
                },
                element: face.clone(),
                component: run.component,
                kind: Kind::Outline,
                at: middle(&curve),
                curve: Some(curve),
                index: first as u32,
                hidden: seen == 0,
                partly: seen > 0 && seen < listed.len(),
                edge_on: false,
            });
        }
    }
    // a vertex only a closed circle passes through is its seam, no corner
    let mut ends: Vec<P2> = proj
        .curves
        .iter()
        .filter(|c| !matches!(c.curve, Curve2::Circle { .. } | Curve2::Ellipse { .. }))
        .flat_map(|c| <[P2; 2]>::from(geom::curve_ends(&c.curve)))
        .collect();
    ends.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let corner = |p: P2| {
        let from = ends.partition_point(|q| q[0] < p[0] - CLOSE);
        ends[from..]
            .iter()
            .take_while(|q| q[0] <= p[0] + CLOSE)
            .any(|q| geom::dist(*q, p) < CLOSE)
    };
    for (i, p) in proj.points.iter().enumerate() {
        if (!p.visible && !draws) || !inside(p.at) || !corner(p.at) {
            continue;
        }
        out.push(Shown {
            name: match called(&p.component) {
                Some(of) => format!("{of}:{}", p.source.as_str()),
                None => p.source.as_str().to_owned(),
            },
            element: p.source.clone(),
            component: p.component.clone(),
            kind: Kind::Vertex,
            at: p.at,
            curve: None,
            index: i as u32,
            hidden: !p.visible,
            partly: false,
            edge_on: false,
        });
    }
    if matches!(v.kind, ViewKind::Flat { .. }) {
        for (k, b) in proj.bends.iter().enumerate() {
            let element = ElementName::new(ElementKind::Edge, (proj.curves.len() + k) as u32 + 1);
            out.push(Shown {
                name: element.as_str().to_owned(),
                element,
                component: None,
                kind: Kind::Bend,
                at: geom::mid(b.from, b.to),
                curve: Some(Curve2::Line {
                    start: b.from,
                    end: b.to,
                }),
                index: k as u32,
                hidden: false,
                partly: false,
                edge_on: false,
            });
        }
    }
    Ok(out)
}

impl Shown {
    pub(super) fn component_is(&self, c: &ObjectName) -> bool {
        self.component.as_ref() == Some(c)
    }

    /// An edge or a straight outline: what a balloon's leader or an edge's
    /// style goes on. A curved outline is a run of pieces the view joined,
    /// no curve of the projection's.
    pub(super) fn is_edge(&self) -> bool {
        matches!(self.kind, Kind::Edge | Kind::Outline) && !self.curved_outline()
    }

    /// A curved face's outline: its extremes are points
    /// a dimension takes, the outline whole is nothing a pick takes.
    fn curved_outline(&self) -> bool {
        self.kind == Kind::Outline
            && self
                .curve
                .as_ref()
                .is_some_and(|c| !matches!(c, Curve2::Line { .. }))
    }

    pub(super) fn element_is(&self, said: &str) -> bool {
        self.element.as_str().eq_ignore_ascii_case(said)
    }

    pub(super) fn element(&self) -> ElementName {
        self.element.clone()
    }

    /// Halfway along it, in the view frame: where a leader on it ends.
    pub(super) fn halfway(&self) -> P2 {
        match &self.curve {
            Some(c) => {
                let pts = geom::flatten(c, 0.05);
                pts.get(pts.len() / 2).copied().unwrap_or(self.at)
            }
            None => self.at,
        }
    }
}

fn form(s: &Shown) -> &'static str {
    match &s.curve {
        None => "point",
        Some(Curve2::Line { .. }) => "line",
        Some(Curve2::Circle { .. }) => "circle",
        Some(Curve2::Arc { .. }) => "arc",
        Some(Curve2::Ellipse { .. } | Curve2::EllipticArc { .. }) => "ellipse",
        Some(Curve2::Polyline { .. }) => "curve",
    }
}

/// What is looked for in a view.
#[derive(Debug, Default)]
pub(super) struct Find {
    kind: Option<&'static str>,
    form: Option<String>,
    component: Option<String>,
    along: Option<P2>,
    x: Option<f64>,
    y: Option<f64>,
    radius: Option<f64>,
    length: Option<f64>,
    /// On the sheet.
    near: Option<P2>,
    within: Option<[f64; 4]>,
    hidden: bool,
    largest: Option<usize>,
    smallest: Option<usize>,
    first: Option<usize>,
    /// Curved outlines found too: listed by
    /// view.elements, and picked by a find only for an extreme of an
    /// outline (kind outline and a point right, top, left or bottom), so a
    /// find that took an edge before takes it still.
    curved: bool,
}

/// The words a find in a view takes, and what each says.
pub(super) const WORDS: &[&str] = &[
    "kind",
    "form",
    "component",
    "along",
    "x",
    "y",
    "radius",
    "length",
    "near",
    "within",
    "hidden",
    "largest",
    "smallest",
    "first",
];

impl Find {
    pub(super) fn read(v: &Value) -> Result<Find, String> {
        let Some(o) = v.as_object() else {
            return match v {
                Value::Null => Ok(Find::default()),
                _ => Err("what to find is an object".into()),
            };
        };
        if let Some(k) = o
            .keys()
            .find(|k| !WORDS.contains(&k.as_str()) && k.as_str() != "view")
        {
            return Err(format!(
                "A find in a view takes {}, not {k}",
                or_list(WORDS)
            ));
        }
        let given = |k: &str| o.get(k).filter(|v| !v.is_null());
        let number = |k: &str| {
            given(k)
                .map(|v| v.as_f64().ok_or_else(|| format!("{k} is a number")))
                .transpose()
        };
        let count = |k: &str| {
            given(k)
                .map(|v| {
                    v.as_u64()
                        .filter(|n| *n > 0)
                        .map(|n| n as usize)
                        .ok_or_else(|| format!("{k} is how many"))
                })
                .transpose()
        };
        let word = |k: &str| {
            given(k)
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| format!("{k} is a word"))
                })
                .transpose()
        };
        Ok(Find {
            kind: super::drawing::choice_arg(v, "kind", &["edge", "vertex", "outline", "bend"])?,
            form: match word("form")? {
                Some(f)
                    if !["line", "circle", "arc", "ellipse", "curve", "point"]
                        .contains(&f.as_str()) =>
                {
                    return Err(format!(
                        "form is line, circle, arc, ellipse, curve or point, not {f}"
                    ));
                }
                f => f,
            },
            component: word("component")?,
            along: match given("along") {
                None => None,
                Some(Value::String(s)) if s == "x" => Some([1.0, 0.0]),
                Some(Value::String(s)) if s == "y" => Some([0.0, 1.0]),
                Some(v @ Value::Array(_)) => Some(geom::norm(point_of(v, "along")?)),
                Some(_) => return Err("along is x, y or [x, y], a way in the view".into()),
            },
            x: number("x")?,
            y: number("y")?,
            radius: number("radius")?,
            length: number("length")?,
            near: given("near").map(|v| point_of(v, "near")).transpose()?,
            within: match given("within") {
                None => None,
                Some(v) => {
                    let n: Vec<f64> = v
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_f64)
                        .collect();
                    let [a, b, c, d] = n[..] else {
                        return Err("within is [x0, y0, x1, y1] on the sheet".into());
                    };
                    Some([a.min(c), b.min(d), a.max(c), b.max(d)])
                }
            },
            hidden: given("hidden").and_then(Value::as_bool) == Some(true),
            largest: count("largest")?,
            smallest: count("smallest")?,
            first: count("first")?,
            curved: false,
        })
    }

    /// With curved outlines found too.
    fn with_curved(mut self, curved: bool) -> Self {
        self.curved = curved;
        self
    }

    /// Those of `view` it finds, and how many it left out.
    pub(super) fn find(
        &self,
        e: &DrawingEditor,
        view: ViewId,
    ) -> Result<(Vec<Shown>, usize), String> {
        let x = e
            .layout()
            .views
            .get(&view)
            .map(|i| i.xform)
            .ok_or("That view is not laid out yet: is its sheet hidden?")?;
        let mut list = shown(e, view, self.hidden)?;
        if !self.curved {
            list.retain(|s| !s.curved_outline());
        }
        if let Some(c) = &self.component {
            let has = |s: &Shown| {
                s.component
                    .as_ref()
                    .is_some_and(|o| o.as_str() == c || e.component_display(view, o) == *c)
            };
            if !list.iter().any(has) {
                return Err(component_missing(e, view, c));
            }
            list.retain(has);
        }
        list.retain(|s| {
            self.kind.is_none_or(|k| {
                k == match s.kind {
                    Kind::Edge => "edge",
                    Kind::Outline => "outline",
                    Kind::Vertex => "vertex",
                    Kind::Bend => "bend",
                }
            }) && self.form.as_ref().is_none_or(|f| f == form(s))
        });
        let close = |a: f64, b: f64| (a - b).abs() < 1e-3;
        let ends = |s: &Shown| -> Vec<P2> {
            match &s.curve {
                None => vec![s.at],
                Some(c) => geom::flatten(c, 0.01),
            }
        };
        list.retain(|s| {
            let round = |r: f64| {
                matches!(&s.curve, Some(Curve2::Circle { radius, .. } | Curve2::Arc { radius, .. }) if close(*radius, r))
            };
            let line = |u: P2| {
                matches!(&s.curve, Some(Curve2::Line { start, end })
                    if geom::cross(geom::norm(geom::sub(*end, *start)), u).abs() < 1e-4)
            };
            self.radius.is_none_or(round)
                && self.along.is_none_or(line)
                && self.length.is_none_or(|n| s.curve.as_ref().is_some_and(|c| close(length(c), n)))
                && self.x.is_none_or(|n| ends(s).iter().all(|p| close(p[0], n)))
                && self.y.is_none_or(|n| ends(s).iter().all(|p| close(p[1], n)))
                && self.within.is_none_or(|[a, b, c, d]| {
                    ends(s).iter().all(|p| {
                        let q = x.to_sheet(*p);
                        q[0] >= a && q[0] <= c && q[1] >= b && q[1] <= d
                    })
                })
        });
        if let Some(p) = self.near {
            let q = x.to_view(p);
            let far = |s: &Shown| match &s.curve {
                None => geom::dist(s.at, q),
                Some(c) => geom::dist_to_polyline(q, &geom::flatten(c, 0.02)),
            };
            list.sort_by(|a, b| far(a).total_cmp(&far(b)));
        }
        let size = |s: &Shown| s.curve.as_ref().map_or(0.0, length);
        if let Some(n) = self.largest {
            list.sort_by(|a, b| size(b).total_cmp(&size(a)));
            list.truncate(n);
        }
        if let Some(n) = self.smallest {
            list.retain(|s| s.curve.is_some());
            list.sort_by(|a, b| size(a).total_cmp(&size(b)));
            list.truncate(n);
        }
        let most = match (self.first, self.near) {
            (Some(n), _) => n,
            (None, _) => MOST,
        };
        let more = match self.first {
            Some(_) => 0,
            None => list.len().saturating_sub(most),
        };
        list.truncate(most);
        Ok((list, more))
    }
}

/// What a script is told of a component a view does not show.
pub(super) fn component_missing(e: &DrawingEditor, view: ViewId, said: &str) -> String {
    let d = &e.drawing;
    let name = d.view(view).map_or("", |v| v.name.as_str());
    let Some(m) = d.view(view).and_then(|v| d.model(v.model)) else {
        return "That view no longer exists".into();
    };
    if !m.assembly {
        return format!("{name} is of a part, {}: it has no components", m.label);
    }
    if let Some(c) = m
        .components
        .iter()
        .find(|c| c.display == said || c.name.as_str() == said)
    {
        let hides = e.view_hidden_parts(view).contains(&c.name);
        return match hides {
            true => format!("{name} hides {said}: view.change show={said}"),
            false => format!(
                "{name} draws nothing of {said}: it is hidden in {}, or not in sight here",
                m.label
            ),
        };
    }
    format!(
        "{} has no component called {said}: {}",
        m.label,
        listed(m.components.iter().map(|c| c.display.clone()))
    )
}

/// An element as a list says it: in the view's own mm (x right, y up, from
/// the model's origin), and where it is on the sheet.
pub(super) fn said(e: &DrawingEditor, view: ViewId, s: &Shown) -> Value {
    let mut o = json!({ "element": s.name, "form": form(s) });
    match s.kind {
        Kind::Outline => o["outline"] = json!(true),
        Kind::Bend => o["bend"] = json!(true),
        _ => {}
    }
    // its ends are where it turns, not corners
    if s.edge_on {
        o["edge_on"] = json!(true);
    }
    match &s.curve {
        None => o["position"] = place(s.at),
        Some(Curve2::Line { start, end }) => {
            o["from"] = place(*start);
            o["to"] = place(*end);
        }
        Some(Curve2::Circle { center, radius }) => {
            o["centre"] = place(*center);
            o["radius"] = json!(near(*radius));
        }
        Some(c @ Curve2::Arc { center, radius, .. }) => {
            o["centre"] = place(*center);
            o["radius"] = json!(near(*radius));
            let (a, b) = geom::curve_ends(c);
            o["from"] = place(a);
            o["to"] = place(b);
        }
        Some(
            Curve2::Ellipse {
                center,
                major,
                minor,
                ..
            }
            | Curve2::EllipticArc {
                center,
                major,
                minor,
                ..
            },
        ) => {
            o["centre"] = place(*center);
            o["radii"] = json!([near(*major), near(*minor)]);
        }
        Some(c @ Curve2::Polyline { .. }) => {
            let (a, b) = geom::curve_ends(c);
            o["from"] = place(a);
            o["to"] = place(b);
        }
    }
    // a curved outline's extremes, the points a dimension takes: Face3.top and so on
    if s.kind == Kind::Outline
        && let Some(c) = s
            .curve
            .as_ref()
            .filter(|c| !matches!(c, Curve2::Line { .. }))
    {
        for (k, word) in ["right", "top", "left", "bottom"].into_iter().enumerate() {
            o[word] = place(outline_extreme(c, k as u8));
        }
    }
    if let Some(c) = &s.curve
        && !matches!(c, Curve2::Circle { .. })
    {
        o["length"] = json!(near(length(c)));
    }
    if let Some(i) = e.layout().views.get(&view) {
        o["at"] = place(i.xform.to_sheet(s.at));
    }
    if s.hidden {
        o["hidden"] = json!(true);
    } else if s.partly {
        o["hidden"] = json!("partly");
    }
    o
}

/// `view.elements`.
pub(super) fn elements(e: &DrawingEditor, args: &Value) -> Result<Value, String> {
    let view = view_arg(e, args, "view")?;
    let (list, more) = Find::read(args)?.with_curved(true).find(e, view)?;
    let mut o = json!({
        "view": e.drawing.view(view).map(|v| v.name.as_str()),
        "elements": list.iter().map(|s| said(e, view, s)).collect::<Vec<_>>(),
    });
    if more > 0 {
        o["more"] = json!(more);
    }
    Ok(o)
}

/// `view.components`.
pub(super) fn components(e: &DrawingEditor, args: &Value) -> Result<Value, String> {
    let id = view_arg(e, args, "view")?;
    let d = &e.drawing;
    let v = d.view(id).ok_or("That view no longer exists")?;
    let m = d.model(v.model).ok_or("Its model is gone")?;
    if !m.assembly {
        return Err(format!(
            "{} is of a part, {}: it has no components",
            v.name, m.label
        ));
    }
    let hides = e.view_hidden_parts(id);
    let mut boxes: std::collections::HashMap<&ObjectName, geom::Bounds> = Default::default();
    let x = e.layout().views.get(&id).map(|i| i.xform);
    if let (Some(x), Some(p)) = (x, e.lines(id)) {
        for c in p.curves.iter().filter(|c| c.visible) {
            let Some(of) = &c.component else { continue };
            let b = boxes.entry(of).or_insert(geom::Bounds::EMPTY);
            *b = b.union(&x.bounds_to_sheet(&geom::curve_bounds(&c.curve)));
        }
        // where a section cuts one, no edge of it is drawn
        for r in &p.regions {
            let Some(of) = &r.body else { continue };
            let b = boxes.entry(of).or_insert(geom::Bounds::EMPTY);
            for c in r.loops.iter().flatten() {
                *b = b.union(&x.bounds_to_sheet(&geom::curve_bounds(c)));
            }
        }
    }
    let cut = e.section_parts(id);
    Ok(Value::Array(
        m.components
            .iter()
            .map(|c| {
                let mut o = json!({ "component": c.display });
                if hides.contains(&c.name) {
                    o["hidden"] = json!(true);
                }
                if let Some(b) = boxes.get(&c.name) {
                    o["box"] = super::drawing_read::boxed(b);
                }
                if let Some(p) = cut.iter().find(|p| p.name == c.name) {
                    o["cut"] = json!(p.cut);
                    if let Some(h) = &p.hatch {
                        o["hatch"] = json!(h);
                    }
                }
                o
            })
            .collect(),
    ))
}

/// A point of an element a pick may mean, by the word after its name.
const PLACES: &[(&str, AnchorAt)] = &[
    ("centre", AnchorAt::Centre),
    ("start", AnchorAt::Start),
    ("end", AnchorAt::End),
    ("right", AnchorAt::Quadrant(0)),
    ("top", AnchorAt::Quadrant(1)),
    ("left", AnchorAt::Quadrant(2)),
    ("bottom", AnchorAt::Quadrant(3)),
];

/// What a script picks in a view: an element by name (`Edge12`,
/// `Edge12.centre`, `Pin<1>:Edge12`), what to find, or the id of an
/// intersection.
pub(super) fn picked(e: &DrawingEditor, view: ViewId, v: &Value) -> Result<ModelPick, String> {
    match v {
        Value::String(s) => named(e, view, s.trim()),
        Value::Number(_) => intersection(e, view, v),
        Value::Object(o) => {
            let find = o.get("find").unwrap_or(v);
            if o.contains_key("find")
                && let Some(k) = o.keys().find(|k| !["find", "point"].contains(&k.as_str()))
            {
                return Err(format!("A pick takes find and point, not {k}"));
            }
            let at = match o.get("point") {
                None => None,
                Some(p) => {
                    let p = p.as_str().unwrap_or_default();
                    Some(place_named(p)?)
                }
            };
            let read = Find::read(find)?;
            let extreme = read.kind == Some("outline") && matches!(at, Some(AnchorAt::Quadrant(_)));
            let (list, more) = read.with_curved(extreme).find(e, view)?;
            let one = match list.as_slice() {
                [one] => one,
                [] => {
                    return Err(format!(
                        "Nothing in {} is that: view.elements lists what it shows",
                        e.drawing.view(view).map_or("it", |v| v.name.as_str())
                    ));
                }
                many => {
                    return Err(format!(
                        "{} in {} are that: {}. Say more of the one you mean, or first=1",
                        many.len() + more,
                        e.drawing.view(view).map_or("it", |v| v.name.as_str()),
                        listed(many.iter().map(|s| s.name.clone()))
                    ));
                }
            };
            pick_of(e, view, one, at)
        }
        _ => Err("A pick is an element's name, as view.elements lists them, or {find: {…}}".into()),
    }
}

/// Every element `v` names in `view`: a name, a list, or a find that
/// may match any number of them.
pub(super) fn all_picked(
    e: &DrawingEditor,
    view: ViewId,
    v: &Value,
) -> Result<Vec<ModelPick>, String> {
    match v {
        Value::Array(list) if !list.is_empty() => list.iter().map(|x| picked(e, view, x)).collect(),
        Value::Object(o) if o.contains_key("find") && !o.contains_key("point") => {
            let (list, _) = Find::read(&o["find"])?.find(e, view)?;
            if list.is_empty() {
                return Err(format!(
                    "Nothing in {} is that: view.elements lists what it shows",
                    e.drawing.view(view).map_or("it", |v| v.name.as_str())
                ));
            }
            list.iter().map(|s| pick_of(e, view, s, None)).collect()
        }
        v => Ok(vec![picked(e, view, v)?]),
    }
}

fn place_named(word: &str) -> Result<AnchorAt, String> {
    PLACES
        .iter()
        .find(|(w, _)| *w == word)
        .map(|(_, a)| *a)
        .ok_or_else(|| {
            let all: Vec<&str> = PLACES.iter().map(|(w, _)| *w).collect();
            format!("A point of an element is {}, not {word}", or_list(&all))
        })
}

fn named(e: &DrawingEditor, view: ViewId, s: &str) -> Result<ModelPick, String> {
    if s.parse::<u32>().is_ok() {
        return intersection(e, view, &json!(s));
    }
    // a name may have a dot of its own: what is after the last is a point
    // only where it is one
    let (name, at) = match s.rsplit_once('.') {
        Some((n, p)) if PLACES.iter().any(|(w, _)| *w == p) => (n, Some(place_named(p)?)),
        Some((n, p)) if n.ends_with(|c: char| c.is_ascii_digit()) && !p.is_empty() => {
            place_named(p)?;
            (s, None)
        }
        _ => (s, None),
    };
    let all = shown(e, view, true)?;
    let mut found: Vec<&Shown> = all
        .iter()
        .filter(|x| x.name.eq_ignore_ascii_case(name))
        .collect();
    // an extreme is a curved outline's, anything else a straight one's,
    // where the face has both
    let extreme = matches!(at, Some(AnchorAt::Quadrant(_)));
    if found.iter().any(|x| x.curved_outline() == extreme) {
        found.retain(|x| x.curved_outline() == extreme || x.kind != Kind::Outline);
    }
    let here = e.drawing.view(view).map_or("it", |v| v.name.as_str());
    // a curved face drawn in several outlines: its right is the rightmost of
    // them, and so on, the face's extreme in the view
    let curved = |x: &Shown| {
        x.kind == Kind::Outline
            && x.curve
                .as_ref()
                .is_some_and(|c| !matches!(c, Curve2::Line { .. }))
    };
    if let (Some(AnchorAt::Quadrant(k)), [_, _, ..]) = (at, found.as_slice())
        && found.iter().all(|x| curved(x))
    {
        let dir = AnchorAt::quadrant_dir(k);
        let reach = |x: &Shown| {
            x.curve
                .as_ref()
                .map_or(f64::MIN, |c| geom::dot(outline_extreme(c, k), dir))
        };
        if let Some(far) = found.iter().max_by(|a, b| reach(a).total_cmp(&reach(b))) {
            return pick_of(e, view, far, at);
        }
    }
    match found.as_slice() {
        [one] => pick_of(e, view, one, at),
        [] => {
            // the same element elsewhere, by its views
            let others: Vec<String> = e
                .drawing
                .views
                .iter()
                .filter(|o| {
                    o.id != view
                        && shown(e, o.id, false)
                            .is_ok_and(|l| l.iter().any(|x| x.name.eq_ignore_ascii_case(name)))
                })
                .map(|o| o.name.clone())
                .collect();
            Err(match others.as_slice() {
                [] => format!(
                    "{here} shows no {name}: view.elements lists what it shows, and what each is"
                ),
                some => format!(
                    "{here} shows no {name}; {} does",
                    listed(some.iter().cloned())
                ),
            })
        }
        many if many.iter().all(|x| x.curved_outline()) => Err(format!(
            "{name} is a curved face's outline, drawn in {} places in {here}: name one of its extremes, {name}.top, {name}.bottom, {name}.left or {name}.right, the farthest of them all that way",
            many.len()
        )),
        many => Err(format!(
            "{here} shows {name} in {} places (a curved face's outlines): say which with {{\"find\": {{\"kind\": \"outline\", \"near\": [x, y], \"first\": 1}}}}",
            many.len()
        )),
    }
}

/// An intersection placed on the view, by its id.
fn intersection(e: &DrawingEditor, view: ViewId, v: &Value) -> Result<ModelPick, String> {
    use cad_drawing::model::{AnnKind, Placement, v3};
    let id = super::drawing::ann_named(e, v, "a pick")?;
    let a = e.drawing.annotation(id).ok_or("That is gone")?;
    if a.placement != Placement::View(view) || !matches!(a.kind, AnnKind::Intersection { .. }) {
        return Err(format!(
            "{} is no intersection of that view: a pick is an element's name, or an intersection's id",
            id.0
        ));
    }
    let i = e
        .layout()
        .views
        .get(&view)
        .ok_or("That view no longer exists")?;
    let at = e
        .layout()
        .annotations
        .get(&id)
        .and_then(|x| x.point)
        .ok_or("That intersection has lost what it is of")?;
    let p = i.xform.to_view(at);
    let up = i.frame.up();
    Ok(ModelPick {
        component: None,
        view,
        kind: PickKind::Vertex,
        element: cad_drawing::sketch_geo::element(id, false, 0),
        at: AnchorAt::Whole,
        point: at,
        curve: None,
        provisional: ElementGeometry::Point {
            at: v3::add(v3::mul(i.frame.right, p[0]), v3::mul(up, p[1])),
        },
    })
}

/// An element as the tools pick it.
fn pick_of(
    e: &DrawingEditor,
    view: ViewId,
    s: &Shown,
    at: Option<AnchorAt>,
) -> Result<ModelPick, String> {
    let d = &e.drawing;
    let projections = e.projections();
    let gone = || format!("{} is not drawn in that view any more", s.name);
    if s.kind == Kind::Vertex {
        if at.is_some() {
            return Err(format!(
                "{} is a corner: it has no points of its own",
                s.name
            ));
        }
        return pick::point_pick(d, e.layout(), &projections, view, s.index).ok_or_else(gone);
    }
    let x = e
        .layout()
        .views
        .get(&view)
        .map(|i| i.xform)
        .ok_or_else(gone)?;
    // a curved outline: a dimension takes one of its extremes in the view, the outline as last seen saying which when its
    // face shows several
    if s.kind == Kind::Outline
        && let Some(c) = s
            .curve
            .as_ref()
            .filter(|c| !matches!(c, Curve2::Line { .. }))
    {
        let k = match at {
            Some(AnchorAt::Quadrant(k)) => k,
            _ => {
                return Err(format!(
                    "{} is a curved outline: name one of its extremes, {}.top, {}.bottom, {}.left or {}.right",
                    s.name, s.name, s.name, s.name, s.name
                ));
            }
        };
        let frame = e.layout().views.get(&view).ok_or_else(gone)?.frame;
        let p = outline_extreme(c, k);
        let m = ModelPick {
            component: s.component.clone(),
            view,
            kind: PickKind::Vertex,
            element: s.element.clone(),
            at: AnchorAt::Outline(k),
            point: x.to_sheet(p),
            curve: Some(c.clone()),
            provisional: ElementGeometry::Point {
                at: cad_drawing::model::v3::add(
                    cad_drawing::model::v3::mul(frame.right, p[0]),
                    cad_drawing::model::v3::mul(frame.up(), p[1]),
                ),
            },
        };
        return Ok(pick::as_assembled(d, m));
    }
    let mut m = match s.kind {
        // a flat's bend, numbered on after its outline's curves
        Kind::Bend => {
            let curve = s.curve.clone().ok_or_else(gone)?;
            let i = e.layout().views.get(&view).ok_or_else(gone)?;
            ModelPick {
                component: None,
                view,
                kind: PickKind::Edge,
                element: s.element.clone(),
                at: AnchorAt::Whole,
                point: x.to_sheet(s.at),
                provisional: pick::provisional(&i.frame, &curve),
                curve: Some(curve),
            }
        }
        _ => pick::curve_pick(d, e.layout(), &projections, view, s.index).ok_or_else(gone)?,
    };
    let Some(at) = at else {
        return Ok(m);
    };
    let round = match &s.curve {
        Some(Curve2::Circle { center, radius } | Curve2::Arc { center, radius, .. }) => {
            Some((*center, *radius))
        }
        _ => None,
    };
    let curve = s.curve.clone().ok_or_else(gone)?;
    if s.edge_on
        && let Curve2::Line { start, end } = curve
    {
        return edge_on_point(e, view, s, m, x, at, [start, end]);
    }
    let point = match (at, round) {
        (AnchorAt::Centre, Some((c, _))) => c,
        (AnchorAt::Quadrant(k), Some((c, r))) => {
            let p = geom::add(c, geom::mul(AnchorAt::quadrant_dir(k), r));
            let a = f64::from(k) * std::f64::consts::FRAC_PI_2;
            if let Some(Curve2::Arc { start, end, .. }) = &s.curve
                && !geom::angle_on_arc(a, *start, *end)
            {
                return Err(format!(
                    "{} is an arc, and does not reach its {}",
                    s.name,
                    word_of(at)
                ));
            }
            p
        }
        (AnchorAt::Start | AnchorAt::End, _)
            if matches!(s.curve, Some(Curve2::Line { .. } | Curve2::Arc { .. })) =>
        {
            let (a, b) = geom::curve_ends(&curve);
            if at == AnchorAt::Start { a } else { b }
        }
        _ => {
            return Err(format!(
                "{} is a {}: it has no {}",
                s.name,
                form(s),
                word_of(at)
            ));
        }
    };
    // a straight edge's end is the corner there, where there is one
    if matches!(s.curve, Some(Curve2::Line { .. }))
        && let Some(c) = shown(e, view, true)?.iter().find(|v| {
            v.kind == Kind::Vertex && v.component == s.component && geom::dist(v.at, point) < CLOSE
        })
    {
        return pick_of(e, view, c, None);
    }
    m.kind = match at {
        AnchorAt::Centre => PickKind::Centre,
        _ => PickKind::Vertex,
    };
    m.at = at;
    m.point = x.to_sheet(point);
    Ok(m)
}

/// A point of a round edge seen edge-on, drawn as the line `ends` (a
/// cylinder's rim from the side): its ends are where it turns, so they and
/// its left, right, top or bottom along it are its extremes in the view, a
/// corner where there is one there, and its centre the line's middle. Its own start and end in the model would be its seam,
/// and its centre for a whole circle.
#[allow(clippy::too_many_arguments)]
fn edge_on_point(
    e: &DrawingEditor,
    view: ViewId,
    s: &Shown,
    mut m: ModelPick,
    x: cad_drawing::geom::ViewXform,
    at: AnchorAt,
    [a, b]: [P2; 2],
) -> Result<ModelPick, String> {
    let point = match at {
        AnchorAt::Start => a,
        AnchorAt::End => b,
        AnchorAt::Centre => {
            m.kind = PickKind::Centre;
            m.at = at;
            m.point = x.to_sheet(geom::mid(a, b));
            return Ok(m);
        }
        AnchorAt::Quadrant(k) => {
            let d = AnchorAt::quadrant_dir(k);
            let (da, db) = (geom::dot(a, d), geom::dot(b, d));
            if (da - db).abs() < CLOSE {
                return Err(format!(
                    "{} is a round edge seen edge-on, drawn {} here: it has no {}",
                    s.name,
                    if d[0] != 0.0 { "up and down" } else { "across" },
                    word_of(at)
                ));
            }
            if da > db { a } else { b }
        }
        _ => return Ok(m),
    };
    if let Some(c) = shown(e, view, true)?.iter().find(|v| {
        v.kind == Kind::Vertex && v.component == s.component && geom::dist(v.at, point) < CLOSE
    }) {
        return pick_of(e, view, c, None);
    }
    // no corner there: the extreme it turns at, which way from its middle
    let way = geom::sub(point, geom::mid(a, b));
    let k = if way[1].abs() <= 1e-9 * way[0].abs() {
        if way[0] > 0.0 { 0 } else { 2 }
    } else if way[0].abs() <= 1e-9 * way[1].abs() {
        if way[1] > 0.0 { 1 } else { 3 }
    } else {
        return Err(format!(
            "{} is a round edge seen edge-on at an angle: its ends are no corners, so only its centre is taken here, or its ends in a view where it lies level or upright",
            s.name
        ));
    };
    m.kind = PickKind::Vertex;
    m.at = AnchorAt::Quadrant(k);
    m.point = x.to_sheet(point);
    Ok(m)
}

fn word_of(at: AnchorAt) -> &'static str {
    PLACES
        .iter()
        .find(|(_, a)| *a == at)
        .map_or("point", |(w, _)| w)
}

/// A point of a view in its own mm: [x, y], or an element's point.
pub(super) fn point_in(e: &DrawingEditor, view: ViewId, v: &Value) -> Result<P2, String> {
    if let Value::Array(_) = v {
        return point_of(v, "a point");
    }
    let m = picked(e, view, v)?;
    let x = e
        .layout()
        .views
        .get(&view)
        .map(|i| i.xform)
        .ok_or("That view is not ready yet")?;
    // a round one's is its centre
    Ok(match &m.curve {
        Some(Curve2::Circle { center, .. } | Curve2::Arc { center, .. })
            if m.kind == PickKind::Edge =>
        {
            *center
        }
        _ => x.to_view(m.point),
    })
}
