//! A drawing's dimensions, as a script puts them on what a view shows: picked by name or by what to find, placed clear of
//! the rest where no place is said, held by the engine as the tools' are.

use super::drawing::{choice_arg, listed, or_list, point_arg, switch_arg, view_arg};
use super::drawing_annotations::{anns_after, anns_arg};
use super::drawing_elements::picked;
use super::drawing_places::{Space, first_clear, round};
use super::*;
use crate::drawing_edit::{DimMode, DrawingEditor, Field, apply_field};
use cad_drawing::geom::{self, P2};
use cad_drawing::model::{
    Anchor, AnchorAt, AnnId, AnnKind, DimKind, Dimension, Measure, Placement, TextAlign, TextPlace,
    Tolerance, ViewId,
};
use cad_drawing::pick::{ModelPick, PickKind};
use cad_drawing::style::StyleKind;
use cad_protocol::methods::drawing::Curve2;

/// What a dimension can be made as.
const KINDS: &[&str] = &[
    "horizontal",
    "vertical",
    "aligned",
    "radius",
    "diameter",
    "angle",
];

/// The picks `v` names in `view`: one, or a list.
pub(super) fn picks_of(
    e: &DrawingEditor,
    view: ViewId,
    v: Option<&Value>,
    key: &str,
) -> Result<Vec<ModelPick>, String> {
    match v.filter(|v| !v.is_null()) {
        None => Err(format!(
            "{key} is what it is on: an element of the view as view.elements names it, or a list"
        )),
        Some(Value::Array(list)) if list.is_empty() => Err(format!("{key} names nothing")),
        Some(Value::Array(list)) if list.len() == 2 && list.iter().all(Value::is_number) => {
            Err(format!(
                "{key} is an element's name, not a place: view.elements near=[x, y] finds what is there"
            ))
        }
        Some(Value::Array(list)) => list.iter().map(|x| picked(e, view, x)).collect(),
        Some(v) => Ok(vec![picked(e, view, v)?]),
    }
}

/// What a dimension says and how, as given.
#[derive(Default)]
pub(super) struct DimArgs {
    text: Option<String>,
    before: Option<String>,
    after: Option<String>,
    tolerance: Option<String>,
    value: Option<String>,
    decimals: Option<Option<u8>>,
    text_align: Option<&'static str>,
    text_place: Option<&'static str>,
    arrows: Option<&'static str>,
    far_side: Option<bool>,
    style: Option<Option<String>>,
    kind: Option<&'static str>,
    reflex: Option<bool>,
}

/// A text, or a number as text; null is "".
fn texty(args: &Value, key: &str) -> Result<Option<String>, String> {
    Ok(match args.get(key) {
        None => None,
        Some(Value::Null) => Some(String::new()),
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(_) => return Err(format!("{key} is a text")),
    })
}

impl DimArgs {
    pub(super) fn read(args: &Value) -> Result<DimArgs, String> {
        Ok(DimArgs {
            text: texty(args, "text")?,
            before: texty(args, "before")?,
            after: texty(args, "after")?,
            tolerance: match texty(args, "tolerance")? {
                Some(t) if t == "none" => Some(String::new()),
                t => t,
            },
            value: texty(args, "override")?,
            decimals: match args.get("decimals") {
                None => None,
                Some(Value::Null) => Some(None),
                Some(v) => Some(Some(
                    v.as_u64()
                        .filter(|n| *n <= 6)
                        .map(|n| n as u8)
                        .ok_or("decimals is 0 to 6, or null for its style's")?,
                )),
            },
            text_align: choice_arg(
                args,
                "text_align",
                &["parallel", "perpendicular", "horizontal"],
            )?,
            text_place: choice_arg(args, "text_place", &["inline", "offset"])?,
            arrows: choice_arg(args, "arrows", &["in", "out"])?,
            far_side: switch_arg(args, "far_side")?,
            style: match args.get("style") {
                None => None,
                Some(Value::Null) => Some(None),
                Some(Value::String(s)) => Some(Some(s.trim().to_owned())),
                Some(_) => return Err("style is a dimension style's name (style.list)".into()),
            },
            kind: choice_arg(args, "kind", KINDS)?,
            reflex: switch_arg(args, "reflex")?,
        })
    }

    /// Changes dimension `a` as said; `kind` and `reflex` too where `own`.
    pub(super) fn apply(
        &self,
        e: &mut DrawingEditor,
        a: AnnId,
        kind_too: bool,
    ) -> Result<(), super::Refusal> {
        let Some(AnnKind::Dimension(dim)) = e.drawing.annotation(a).map(|x| &x.kind) else {
            return Err(format!("{} is no dimension", a.0).into());
        };
        let was = dim.kind;
        let radial = matches!(was, DimKind::Radius | DimKind::Diameter);
        if self.far_side.is_some() && !radial {
            return Err(super::Refusal::from(
                "far_side is a radius's or a diameter's",
            ));
        }
        if let Some(Some(s)) = &self.style
            && !e.drawing.styles.has(StyleKind::Dimension, s)
        {
            return Err(format!(
                "There is no dimension style called {s}: {}",
                listed(
                    e.drawing
                        .styles
                        .entries(StyleKind::Dimension)
                        .into_iter()
                        .map(|x| x.0)
                )
            )
            .into());
        }
        let kind = match (self.kind.filter(|_| kind_too), was) {
            (None, k) => match (self.reflex, k) {
                (Some(r), DimKind::Angle { sides, .. }) => DimKind::Angle { reflex: r, sides },
                (Some(_), _) => return Err(super::Refusal::from("reflex is an angle's")),
                (None, k) => k,
            },
            (Some(w @ ("horizontal" | "vertical" | "aligned")), DimKind::Linear { .. }) => {
                DimKind::Linear {
                    measure: match w {
                        "horizontal" => Measure::Horizontal,
                        "vertical" => Measure::Vertical,
                        _ => Measure::Aligned,
                    },
                }
            }
            (Some("radius"), DimKind::Radius | DimKind::Diameter) => DimKind::Radius,
            (Some("diameter"), DimKind::Radius | DimKind::Diameter) => DimKind::Diameter,
            (Some("angle"), k @ DimKind::Angle { .. }) => k,
            (Some(w), k) => {
                return Err(format!(
                    "It measures {}: kind is {}, not {w}",
                    super::drawing_read::dim_word(k),
                    match k {
                        DimKind::Linear { .. } => "horizontal, vertical or aligned",
                        DimKind::Radius | DimKind::Diameter => "radius or diameter",
                        DimKind::Angle { .. } => "angle, with reflex",
                    }
                )
                .into());
            }
        };
        let mut wrong = None;
        e.change("Dimension Properties", |d| {
            for (f, t) in [
                (Field::DimText(a), &self.text),
                (Field::DimBefore(a), &self.before),
                (Field::DimAfter(a), &self.after),
                (Field::DimOverride(a), &self.value),
                (Field::DimTolerance(a), &self.tolerance),
            ] {
                if let Some(t) = t
                    && wrong.is_none()
                {
                    wrong = apply_field(d, &f, t);
                }
            }
            let Some(AnnKind::Dimension(dim)) = d.annotation_mut(a).map(|x| &mut x.kind) else {
                return;
            };
            dim.kind = kind;
            if let Some(x) = self.text_align {
                dim.align = match x {
                    "perpendicular" => TextAlign::Perpendicular,
                    "horizontal" => TextAlign::Horizontal,
                    _ => TextAlign::Parallel,
                };
            }
            if let Some(x) = self.text_place {
                dim.place = match x {
                    "offset" => TextPlace::Offset,
                    _ => TextPlace::Inline,
                };
            }
            if let Some(x) = self.arrows {
                dim.arrows_out = x == "out";
            }
            if let Some(on) = self.far_side {
                dim.far_side = on;
            }
            if let Some(p) = self.decimals {
                dim.precision = p;
            }
            if let Some(s) = &self.style {
                dim.style = s.clone();
            }
        });
        match wrong {
            Some(why) => Err(why.into()),
            None => Ok(()),
        }
    }
}

/// Where a pick is on the sheet, and which way it runs: a line's two
/// ends, a circle's centre and radius, a point.
enum Seen {
    Point(P2),
    Line(P2, P2),
    /// Its middle, its radius on the sheet, and, an arc's, the ways from
    /// its middle that meet it (none for a whole circle).
    Round(P2, f64, Vec<P2>),
}

fn seen(e: &DrawingEditor, m: &ModelPick) -> Option<Seen> {
    let x = e.layout().views.get(&m.view)?.xform;
    Some(match (&m.curve, m.kind) {
        (Some(Curve2::Line { start, end }), PickKind::Edge) => {
            Seen::Line(x.to_sheet(*start), x.to_sheet(*end))
        }
        (Some(Curve2::Circle { center, radius }), PickKind::Edge) => {
            Seen::Round(x.to_sheet(*center), radius * x.scale, vec![])
        }
        (Some(c @ Curve2::Arc { center, radius, .. }), PickKind::Edge) => {
            let middle = x.to_sheet(*center);
            let ways = geom::flatten(c, 0.05)
                .into_iter()
                .map(|q| geom::norm(geom::sub(x.to_sheet(q), middle)))
                .collect();
            Seen::Round(middle, radius * x.scale, ways)
        }
        _ => Seen::Point(m.point),
    })
}

/// Where a new dimension's text goes: outside its view, clear of the rest,
/// on the side nearest what it measures, stacked out from dimensions there
/// already.
fn place_dimension(
    e: &DrawingEditor,
    view: ViewId,
    picks: &[ModelPick],
    kind: DimKind,
    side: Option<&str>,
    make: impl Fn(P2) -> AnnKind,
) -> Result<P2, String> {
    let info = e
        .layout()
        .views
        .get(&view)
        .cloned()
        .ok_or("That view is not laid out yet: is its sheet hidden?")?;
    let vb = info.bounds;
    let mid = vb.center();
    let space = Space::of(e, info.sheet);
    let seen: Vec<Seen> = picks.iter().filter_map(|m| seen(e, m)).collect();
    let points: Vec<P2> = seen
        .iter()
        .flat_map(|s| match s {
            Seen::Line(a, b) if seen.len() == 1 => vec![*a, *b],
            Seen::Line(a, b) => vec![geom::mid(*a, *b)],
            Seen::Round(c, _, _) | Seen::Point(c) => vec![*c],
        })
        .collect();
    let steps = |from: f64| (0..10).map(move |k| from + 8.0 * f64::from(k));
    let places: Vec<P2> = match (kind, seen.as_slice()) {
        (DimKind::Radius | DimKind::Diameter, [Seen::Round(c, r, ways), ..]) => {
            // an arc's text goes the way it is, so its arrow meets it
            let meets = |p: &P2| {
                let w = geom::norm(geom::sub(*p, *c));
                ways.is_empty() || ways.iter().any(|x| geom::dist(*x, w) < 0.2)
            };
            let out = match ways.get(ways.len() / 2) {
                Some(w) => *w,
                None => geom::sub(*c, mid),
            };
            let all = round(*c, r + 8.0, 7.0, 6, out);
            let mut places: Vec<P2> = all.iter().copied().filter(meets).collect();
            if places.is_empty() {
                // an arc too short for any of the ways tried
                places = all;
            }
            // outside the view first, as a draughtsman puts it
            let (outside, inside): (Vec<P2>, Vec<P2>) = places
                .into_iter()
                .partition(|p| !vb.inflate(4.0).contains(*p));
            outside.into_iter().chain(inside).collect()
        }
        (DimKind::Angle { reflex, .. }, [Seen::Line(a1, b1), Seen::Line(a2, b2)]) => {
            let v =
                geom::line_intersection(*a1, *b1, *a2, *b2).ok_or("Those edges are parallel")?;
            let (m1, m2) = (geom::mid(*a1, *b1), geom::mid(*a2, *b2));
            let b = geom::norm(geom::add(
                geom::norm(geom::sub(m1, v)),
                geom::norm(geom::sub(m2, v)),
            ));
            let b = if reflex { geom::mul(b, -1.0) } else { b };
            let r = (0.6 * geom::dist(v, m1).min(geom::dist(v, m2))).clamp(8.0, 30.0);
            [1.0, 1.4, 1.8, 2.4, 3.0]
                .iter()
                .map(|k| geom::add(v, geom::mul(b, r * k)))
                .collect()
        }
        _ => {
            let (lo, hi) = (
                [
                    points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min),
                    points.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min),
                ],
                [
                    points
                        .iter()
                        .map(|p| p[0])
                        .fold(f64::NEG_INFINITY, f64::max),
                    points
                        .iter()
                        .map(|p| p[1])
                        .fold(f64::NEG_INFINITY, f64::max),
                ],
            );
            let centre = geom::mid(lo, hi);
            let (dx, dy) = (hi[0] - lo[0], hi[1] - lo[1]);
            let measure = match kind {
                DimKind::Linear { measure } => measure,
                _ => Measure::Auto,
            };
            let way = match (measure, side) {
                (Measure::Horizontal, _) | (Measure::Auto, Some("top" | "bottom")) => "h",
                (Measure::Vertical, _) | (Measure::Auto, Some("left" | "right")) => "v",
                (Measure::Aligned, _) => "a",
                (Measure::Auto, _) if dy < 1e-6 => "h",
                (Measure::Auto, _) if dx < 1e-6 => "v",
                // one slanting edge: along it
                (Measure::Auto, _) if seen.len() == 1 => "a",
                (Measure::Auto, _) if dx >= dy => "h",
                (Measure::Auto, _) => "v",
            };
            match way {
                "h" => {
                    let top = match side {
                        Some("top") => true,
                        Some("bottom") => false,
                        _ => centre[1] <= mid[1],
                    };
                    let one = |top: bool| {
                        steps(10.0).map(move |d| {
                            [centre[0], if top { vb.min[1] - d } else { vb.max[1] + d }]
                        })
                    };
                    one(top).chain(one(!top)).collect()
                }
                "v" => {
                    let left = match side {
                        Some("left") => true,
                        Some("right") => false,
                        _ => centre[0] <= mid[0],
                    };
                    let one = |left: bool| {
                        steps(10.0).map(move |d| {
                            [if left { vb.min[0] - d } else { vb.max[0] + d }, centre[1]]
                        })
                    };
                    one(left).chain(one(!left)).collect()
                }
                _ => {
                    let (a, b) = (points[0], points[points.len() - 1]);
                    let mut n = geom::perp(geom::norm(geom::sub(b, a)));
                    if geom::dot(n, geom::sub(geom::mid(a, b), mid)) < 0.0 {
                        n = geom::mul(n, -1.0);
                    }
                    let m = geom::mid(a, b);
                    steps(10.0).map(|d| geom::add(m, geom::mul(n, d))).collect()
                }
            }
        }
    };
    first_clear(e, &space, Placement::View(view), &places, make)
        .ok_or_else(|| "There is nowhere to put it: pass at".into())
}

fn anchor_of(m: &ModelPick) -> Anchor {
    Anchor {
        reference: String::new(),
        element: m.element.clone(),
        at: m.at,
        last: Some(m.provisional.clone()),
        component: m.component.clone(),
        hole: None,
    }
}

/// Why `picks` are no dimension of the kind asked.
fn not_that(kind: Option<&str>, picks: &[ModelPick]) -> String {
    let round = |m: &ModelPick| {
        m.kind == PickKind::Edge
            && matches!(m.curve, Some(Curve2::Circle { .. } | Curve2::Arc { .. }))
    };
    match (kind, picks) {
        (Some("radius" | "diameter"), _) => "A radius or diameter is on one circle or arc".into(),
        (Some("angle"), _) => "An angle is between two straight edges that are not parallel".into(),
        (_, [a, b]) if round(a) && round(b) => {
            "Between two circles is between their centres: name them as Edge12.centre".into()
        }
        (_, [_, _]) => {
            "Those two are parallel: kind=angle measures between edges that are not".into()
        }
        _ => format!(
            "A dimension is on an edge, a circle, or two of the edges, corners and centres view.elements lists; kind is {}",
            or_list(KINDS)
        ),
    }
}

impl AppState {
    pub(super) fn drawing_dims(
        &mut self,
        action: &str,
        args: &Value,
    ) -> Result<Did, super::Refusal> {
        match action {
            "dimension.make" => self.dimension_make(args),
            "dimension.change" => {
                let given = DimArgs::read(args)?;
                let e = self
                    .drawing()
                    .ok_or(super::Refusal::from("Open a drawing first"))?;
                let ids = anns_arg(e, args, "dimensions")?;
                let (drawing, ()) = self.drawing_step("Dimension Properties", |e| {
                    ids.iter().try_for_each(|a| given.apply(e, *a, true)).en()
                })?;
                Ok(anns_after(drawing, ids, None))
            }
            _ => Err(format!("{action} is not built yet").into()),
        }
    }

    fn dimension_make(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let given = DimArgs::read(args)?;
        let e = self
            .drawing()
            .ok_or(super::Refusal::from("Open a drawing first"))?;
        let view = view_arg(e, args, "view")?;
        let mut picks = picks_of(e, view, args.get("on"), "on")?;
        if picks.len() > 2 {
            return Err(super::Refusal::from("A dimension is on one element or two"));
        }
        let at = point_arg(args, "at")?;
        let side = choice_arg(args, "side", &["top", "bottom", "left", "right"])?;
        let mode = match given.kind {
            None => DimMode::Smart,
            Some("horizontal") => DimMode::Horizontal,
            Some("vertical") => DimMode::Vertical,
            Some("aligned") => DimMode::Aligned,
            Some("radius") => DimMode::Radius,
            Some("diameter") => DimMode::Diameter,
            Some(_) => DimMode::Angle,
        };
        // a round one's extreme alone is the round one, as by hand
        if let [m] = picks.as_mut_slice()
            && matches!(m.at, AnchorAt::Quadrant(_))
            && matches!(mode, DimMode::Smart | DimMode::Radius | DimMode::Diameter)
        {
            m.kind = PickKind::Edge;
            m.at = AnchorAt::Whole;
        }
        let (_, kind) = e
            .dimension_from(
                mode,
                &picks,
                given.kind != Some("radius"),
                given.reflex == Some(true),
            )
            .ok_or_else(|| not_that(given.kind, &picks))?;
        let name = super::change::text(args, "name").map(str::to_owned);
        let align = match e.drawing.settings.standard {
            cad_drawing::standard::Standard::Iso => TextAlign::Parallel,
            cad_drawing::standard::Standard::Ansi => TextAlign::Horizontal,
        };
        let anchors: Vec<Anchor> = picks.iter().map(anchor_of).collect();
        let dim = move |text_at: P2| Dimension {
            kind,
            anchors: anchors.clone(),
            text_at,
            centred: false,
            beyond: None,
            text: String::new(),
            tolerance: Tolerance::None,
            align,
            place: TextPlace::Inline,
            arrows_out: false,
            value_override: None,
            far_side: false,
            precision: None,
            style: None,
        };
        let (drawing, a) = self.drawing_step("Dimension", |e| {
            let info = e
                .layout()
                .views
                .get(&view)
                .cloned()
                .ok_or("That view is not ready yet")?;
            let x = info.xform;
            // made hidden at first, its text and tolerance as asked, so it is
            // placed as it will read and clear of nothing but itself
            let mut made = None;
            e.change("Dimension", |d| {
                let a = d.add_annotation(
                    Placement::View(view),
                    AnnKind::Dimension(dim(x.to_view(at.unwrap_or(info.bounds.center())))),
                );
                if let Some(x) = d.annotation_mut(a) {
                    x.name = name.clone();
                    x.hidden = true;
                }
                made = Some(a);
            });
            let a = made.ok_or("No dimension was made")?;
            given.apply(e, a, false).en()?;
            e.relayout();
            let own = match e.drawing.annotation(a).map(|x| &x.kind) {
                Some(AnnKind::Dimension(d)) => d.clone(),
                _ => return Err("No dimension was made".into()),
            };
            let sheet_at = match at {
                Some(p) => p,
                None => place_dimension(e, view, &picks, kind, side, |t| {
                    AnnKind::Dimension(Dimension {
                        text_at: t,
                        ..own.clone()
                    })
                })?,
            };
            if let Some(x2) = e.drawing.annotation_mut(a) {
                x2.hidden = false;
                if let AnnKind::Dimension(d) = &mut x2.kind {
                    d.text_at = x.to_view(sheet_at);
                }
            }
            e.relayout();
            // put on its middle, it stays there, as one the tool centred
            // and outside its view, as far outside it
            let laid = e.layout().annotations.get(&a).cloned();
            let centre = laid.as_ref().and_then(|i| i.centre);
            let on = at.is_none() && centre.is_some_and(|c| c.snap(sheet_at, 0.1).is_some());
            let beyond = laid.and_then(|i| i.beyond(sheet_at, &info));
            if let Some(AnnKind::Dimension(d)) = e.drawing.annotation_mut(a).map(|x| &mut x.kind) {
                d.centred = on;
                d.beyond = beyond;
            }
            // what Smart chose and an angle's sector are kept from here, as
            // the tool keeps them
            if let Some(k) = e.layout().annotations.get(&a).and_then(|i| i.resolved)
                && let Some(AnnKind::Dimension(dim)) =
                    e.drawing.annotation_mut(a).map(|x| &mut x.kind)
                && dim.kind != k
            {
                dim.kind = k;
                e.relayout();
            }
            e.queue_refs(a);
            Ok(a)
        })?;
        Ok(anns_after(drawing, vec![a], Some("Dimension")))
    }
}
