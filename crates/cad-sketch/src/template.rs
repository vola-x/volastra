//! A sketch entity template's sketch, made from curves picked in another: the curves, the points
//! and the handles that go with them, moved so the point picked as the template's origin is at 0, 0
//! and held there, so the shape solves in the same place whatever values a placed copy takes. The
//! relations and dimensions wholly among what is picked are kept, with the expressions they follow,
//! and, where the origin is the sketch's own, those to its axes and origin, which are then the
//! template's; those to anything else (another curve, the model, the axes of an origin moved) are
//! dropped. A text or template among them is refused: it goes whole or not at all, and a template
//! inside a template is for later.

use crate::autoconstrain::{at, constraint, origin};
use crate::model::SketchModel;
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, EntitySource, GeoId, GeoRef, Geometry, GeometryItem,
    Point2, PointPos, SketchEntity, SketchOp, SketchState, SolveStatus, TemplateCopy,
};
use cad_words::sketch::template as words;
use std::collections::BTreeMap;

/// The template's sketch from `picked` of `state`, its origin `origin` (a
/// point of the picked, or the sketch's own origin). An error says why not.
pub fn extract(
    state: &SketchState,
    picked: &[GeoId],
    origin_at: GeoRef,
) -> Result<SketchState, cad_words::Text> {
    let mut set: Vec<GeoId> = picked
        .iter()
        .copied()
        .filter(|g| g.0 >= 0 && (g.0 as usize) < state.geometry.len())
        .collect();
    if set.is_empty() {
        return Err(words::PICK_THE_CURVES_THE_TEMPLATE_HOLDS.into());
    }
    if let Some(e) = state
        .entities
        .iter()
        .find(|e| set.iter().any(|g| e.owns(*g)))
    {
        return Err(words::name_goes_into_a_template_only(e.name()));
    }
    // what is held to a picked curve goes with it: a spline's control
    // points, an ellipse's axes
    loop {
        let more: Vec<GeoId> = state
            .constraints
            .iter()
            .filter(|c| c.kind == ConstraintKind::InternalAlignment)
            .filter_map(|c| Some((c.first.geo, c.second?.geo)))
            .filter(|(child, parent)| set.contains(parent) && !set.contains(child) && child.0 >= 0)
            .map(|(child, _)| child)
            .collect();
        if more.is_empty() {
            break;
        }
        set.extend(more);
    }
    set.sort();
    set.dedup();
    let here = point_at(state, origin_at).ok_or(words::PICK_THE_POINT_THE_TEMPLATE_IS)?;
    let moved = |p: Point2| [p[0] - here[0], p[1] - here[1]];
    let mut now: BTreeMap<GeoId, GeoId> = BTreeMap::new();
    let mut geometry = vec![];
    for (k, g) in set.iter().enumerate() {
        let item = &state.geometry[g.0 as usize];
        let id = GeoId(k as i32);
        now.insert(*g, id);
        geometry.push(GeometryItem {
            id,
            geometry: item.geometry.placed(moved, 0.0, 1.0),
            construction: item.construction,
        });
    }
    // the sketch's origin the template's: its axes stay where they are
    let axes = origin_at.geo == GeoId::H_AXIS && origin_at.pos == PointPos::Start;
    let kept = |r: &GeoRef| match now.get(&r.geo) {
        Some(g) => Some(GeoRef {
            geo: *g,
            pos: r.pos,
        }),
        None if axes && r.geo.is_axis() => Some(*r),
        None => None,
    };
    let mut constraints = vec![];
    for c in &state.constraints {
        let refs = [Some(c.first), c.second, c.third];
        if refs.iter().flatten().any(|r| kept(r).is_none()) {
            continue;
        }
        let Some(first) = kept(&c.first) else {
            continue;
        };
        constraints.push(Constraint {
            id: ConstraintId(constraints.len() as u32),
            first,
            second: c.second.as_ref().and_then(kept),
            third: c.third.as_ref().and_then(kept),
            ..c.clone()
        });
    }
    // its origin held where the template's is: one of its own points made
    // coincident with it, the sketch's own origin needing nothing
    if let Some(g) = now.get(&origin_at.geo)
        && let SketchOp::AddConstraint {
            kind,
            first,
            second,
            third,
            value,
            ..
        } = constraint(
            ConstraintKind::Coincident,
            &[at(*g, origin_at.pos), origin()],
            None,
        )
    {
        constraints.push(Constraint {
            id: ConstraintId(constraints.len() as u32),
            kind,
            first,
            second,
            third,
            value,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        });
    }
    Ok(SketchState {
        geometry,
        constraints,
        ..Default::default()
    })
}

/// Where `r` is in `state`: a curve's point, or the sketch's origin.
fn point_at(state: &SketchState, r: GeoRef) -> Option<Point2> {
    if r.geo == GeoId::H_AXIS && r.pos == PointPos::Start {
        return Some([0.0, 0.0]);
    }
    let item = state.geometry.get(usize::try_from(r.geo.0).ok()?)?;
    match (&item.geometry, r.pos) {
        (Geometry::Point { at }, _) => Some(*at),
        (g, pos) => crate::geometry::point_of(g, pos),
    }
}

/// The names `state`'s dimensions follow: the variables a
/// template carries.
pub fn names_used(state: &SketchState, names_in: impl Fn(&str) -> Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = state
        .constraints
        .iter()
        .filter_map(|c| c.expression.as_deref())
        .flat_map(names_in)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// A copy of a template put down, as its values make it:
/// its curves in its own frame, the template's origin at 0, 0, and their box.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub local: Vec<Geometry>,
    /// Which of `local` are construction, by their places in it.
    pub construction: Vec<u32>,
    pub bounds: [Point2; 2],
    /// Each of `local`'s place in the template's own geometry.
    pub from: Vec<u32>,
}

/// What a template looks like small: each of its curves, construction
/// left out, as points along it, enough for a thumbnail a few dozen
/// pixels across.
pub fn outline(state: &SketchState) -> Vec<Vec<Point2>> {
    use std::f64::consts::TAU;
    let around = |n: usize, f: &dyn Fn(f64) -> Point2, a0: f64, a1: f64| -> Vec<Point2> {
        (0..=n)
            .map(|k| f(a0 + (a1 - a0) * k as f64 / n as f64))
            .collect()
    };
    // an arc runs from its start the positive way round to its end
    let span = |a0: f64, a1: f64| {
        let mut a1 = a1;
        while a1 <= a0 {
            a1 += TAU;
        }
        (a0, a1)
    };
    let ellipse = |c: Point2, ma: f64, mi: f64, ang: f64| {
        move |t: f64| {
            let (x, y) = (ma * t.cos(), mi * t.sin());
            [
                c[0] + x * ang.cos() - y * ang.sin(),
                c[1] + x * ang.sin() + y * ang.cos(),
            ]
        }
    };
    state
        .geometry
        .iter()
        .filter(|g| !g.construction)
        .filter_map(|g| match &g.geometry {
            Geometry::Point { .. } => None,
            Geometry::Line { start, end } => Some(vec![*start, *end]),
            Geometry::Circle { center, radius } => {
                let (c, r) = (*center, *radius);
                Some(around(
                    48,
                    &|a| [c[0] + r * a.cos(), c[1] + r * a.sin()],
                    0.0,
                    TAU,
                ))
            }
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => {
                let (c, r) = (*center, *radius);
                let (a0, a1) = span(*start_angle, *end_angle);
                let n = ((a1 - a0) / TAU * 48.0).ceil().max(4.0) as usize;
                Some(around(
                    n,
                    &|a| [c[0] + r * a.cos(), c[1] + r * a.sin()],
                    a0,
                    a1,
                ))
            }
            Geometry::Ellipse {
                center,
                major_radius,
                minor_radius,
                angle,
                ..
            } => {
                let f = ellipse(*center, *major_radius, *minor_radius, *angle);
                Some(around(48, &f, 0.0, TAU))
            }
            Geometry::EllipticalArc {
                center,
                major_radius,
                minor_radius,
                angle,
                start_angle,
                end_angle,
                ..
            } => {
                let f = ellipse(*center, *major_radius, *minor_radius, *angle);
                let (a0, a1) = span(*start_angle, *end_angle);
                let n = ((a1 - a0) / TAU * 48.0).ceil().max(4.0) as usize;
                Some(around(n, &f, a0, a1))
            }
            Geometry::BSpline { poles, .. } => {
                crate::spline::sample(&g.geometry, 12).or_else(|| Some(poles.clone()))
            }
        })
        .filter(|pts| pts.len() > 1)
        .collect()
}

/// `copy`'s curves with `values` (texts by variable name) over its own
/// variables: each dimension that follows a variable takes what its
/// expression comes to, as the engine binds a sketch's dimensions (an
/// offset keeping its side), and the sketch is solved from the copy's own
/// saved state, never from the last result, so the same values always come
/// to the same curves. What does not solve says so and leaves nothing. What
/// is held to a curve (a spline's control points) is left out.
pub fn place(
    copy: &TemplateCopy,
    values: &BTreeMap<String, String>,
) -> Result<Placed, cad_words::Text> {
    let model = crate::model::SketchModel::new(solved(copy, values)?);
    let kept: Vec<&GeometryItem> = model
        .state
        .geometry
        .iter()
        .filter(|g| !model.is_internal(g.id))
        .collect();
    let drawn = kept.iter().copied().filter(|g| !g.construction);
    let bounds =
        crate::model::bounds_of(drawn).ok_or_else(|| words::name_holds_no_curves(&copy.name))?;
    Ok(Placed {
        construction: (0u32..)
            .zip(&kept)
            .filter(|(_, g)| g.construction)
            .map(|(k, _)| k)
            .collect(),
        local: kept.iter().map(|g| g.geometry.clone()).collect(),
        from: kept.iter().map(|g| g.id.0 as u32).collect(),
        bounds,
    })
}

/// Per curve of `placed` (worked out from `new`), the curve of entity `e`, a
/// copy of `old`, that it takes the place of, whose relations it keeps: the
/// one the same curve of the template made, told by its tag, which stays a
/// curve's own however the template is edited. None where the two share no
/// tag (another template altogether), and each goes by its place.
pub fn takes_place(
    e: &SketchEntity,
    old: &TemplateCopy,
    new: &TemplateCopy,
    placed: &Placed,
) -> Option<Vec<Option<u32>>> {
    let tag = |c: &TemplateCopy, g: u32| c.tags.get(g as usize).copied();
    // what `e`'s curves were worked out from, in their order
    let made = |all: bool| -> Vec<u32> {
        let m = SketchModel::new(old.state.clone());
        (0u32..)
            .zip(&old.state.geometry)
            .filter(|(_, g)| !m.is_internal(g.id) && (all || !g.construction))
            .map(|(k, _)| k)
            .collect()
    };
    // an older copy has none of the construction
    let from = [made(true), made(false)]
        .into_iter()
        .find(|f| f.len() + e.lost.len() == e.local.len())?;
    let was: BTreeMap<u64, u32> = from
        .iter()
        .zip(0u32..)
        .filter_map(|(g, k)| Some((tag(old, *g)?, k)))
        .collect();
    let out: Vec<Option<u32>> = placed
        .from
        .iter()
        .zip(&placed.local)
        .map(|(g, l)| {
            let k = *was.get(&tag(new, *g)?)?;
            let kind = std::mem::discriminant(e.local.get(k as usize)?);
            (kind == std::mem::discriminant(l)).then_some(k)
        })
        .collect();
    out.iter().any(Option::is_some).then_some(out)
}

/// Entity `e`, a copy of `old`, made a copy of `new`: its values kept where
/// `new` has their variables, its curves worked out again and what is
/// related to them kept ([`takes_place`]).
pub fn update_op(
    e: &SketchEntity,
    old: &TemplateCopy,
    new: &TemplateCopy,
) -> Result<SketchOp, cad_words::Text> {
    let values: BTreeMap<String, String> = match &e.source {
        EntitySource::Template { values, .. } => values
            .iter()
            .filter(|(n, _)| new.variables.iter().any(|v| v.name == **n))
            .map(|(n, v)| (n.clone(), v.clone()))
            .collect(),
        EntitySource::Text { .. } => BTreeMap::new(),
    };
    let placed = place(new, &values)?;
    let was = takes_place(e, old, new, &placed);
    Ok(SketchOp::SetEntity {
        id: e.id,
        source: Some(EntitySource::Template {
            name: new.name.clone(),
            key: new.key(),
            values,
        }),
        local: Some(placed.local),
        bounds: Some(placed.bounds),
        rotation: None,
        scale: None,
        free_scale: None,
        copy: Some(Box::new(new.clone())),
        construction: placed.construction,
        was,
    })
}

/// `copy`'s whole sketch with `values`, solved as [`place`] solves it, in
/// the template's own frame: what Explode Entities takes its construction
/// from.
pub fn solved(
    copy: &TemplateCopy,
    values: &BTreeMap<String, String>,
) -> Result<SketchState, cad_words::Text> {
    let text_of = |n: &str| -> Option<String> {
        values.get(n).cloned().or_else(|| {
            copy.variables
                .iter()
                .find(|v| v.name == n)
                .map(|v| v.text.clone())
        })
    };
    let mut state = copy.state.clone();
    for c in &mut state.constraints {
        let Some(text) = c.expression.clone() else {
            continue;
        };
        let e = cad_core::expr::parse(&text).map_err(|e| e.text())?;
        let failed = std::cell::RefCell::new(None);
        let v = e.eval(&|n| match cad_core::expr::eval_variable(n, &text_of) {
            Ok(v) => Some(v),
            Err(x) => {
                failed.borrow_mut().get_or_insert(x);
                None
            }
        });
        let v = match (v, failed.into_inner()) {
            (_, Some(x)) | (Err(x), None) => return Err(x.text()),
            (Ok(v), None) => v,
        };
        c.value = Some(match c.kind {
            ConstraintKind::Offset => c.value.unwrap_or(1.0).signum() * v.abs(),
            _ => v,
        });
    }
    cad_gcs::solve(&mut state);
    if !matches!(
        state.solve.status,
        SolveStatus::Ok | SolveStatus::PartiallyRedundant
    ) {
        return Err(words::name_cannot_be_drawn_with_these(&copy.name));
    }
    Ok(state)
}
