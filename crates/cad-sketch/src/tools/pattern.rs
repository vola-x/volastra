//! Linear and Circular Sketch Pattern: a tool with a pane, bottom left as a part tool's. The
//! entities to pattern go in one box; the centre (Circular: a point, or a
//! circle or an arc for its centre, the sketch's, another sketch's or the
//! model's; the origin to begin with) or the direction (Linear: a line or
//! an axis, the horizontal axis to begin with) in the other; Instances and
//! the Spacing or the Angle are typed (360° all the way round, spaced
//! evenly; less, the last copy at it); Reverse turns it the other way. A
//! click in the view goes into the box that is ringed, the copies show
//! where they will be, and Enter or a right-click is OK, Esc Cancel. Each
//! box names its set (`ENTITIES`, `CENTRE`, `LINE`), and the editor's one
//! picker lights and takes what it takes, where the view draws it;
//! a centre or a direction of the model's or another sketch's
//! is linked when the pattern is made ([`crate::underlay::resolve`]).
//!
//! The copies are clones: each held to its original by a `pattern` tie
//! through one step, construction geometry dimensioned once (a line from
//! the original to the first copy, its length the spacing, horizontal,
//! vertical or parallel to the line picked; an arc about the centre from
//! the original to the first copy, its sweep the angle between them), so
//! any change to the original or the step moves and reshapes every copy.
//! A pattern made shows its glyph by its step, and a double-click there
//! opens it in the pane again ([`PatternTool::editing`]): OK makes it as
//! the pane then says, the copies it still has kept and moved where they
//! go, the rest deleted, its step made again with its ties. Break
//! Pattern Link makes copies of their own ([`break_ops`]); Move, Rotate
//! and Scale Entities on an original take its pattern along
//! ([`followers`]).

use super::{
    Field, FieldKind, Pane, PaneBox, PaneSwitch, Preview, SketchTool, ToolContext, ToolEvent,
    ToolOutput,
};
use crate::autoconstrain::{at, constraint, edge, origin};
use crate::clipboard::Clip;
use crate::edit::Transform;
use crate::geometry as g;
use crate::items::SketchItem;
use crate::model::SketchModel;
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, Point2, PointPos, SketchOp,
    pending_geo,
};
use cad_tools::Picks;
use cad_words::sketch::tools_pattern as words;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::PI;

/// Linear or Circular.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Linear,
    Circular,
}

impl Kind {
    /// Its name, as its command's (the pane's title).
    pub fn title(self) -> &'static str {
        match self {
            Kind::Linear => words::LINEAR_SKETCH_PATTERN.text(),
            Kind::Circular => words::CIRCULAR_SKETCH_PATTERN.text(),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Kind::Linear => "linear-pattern",
            Kind::Circular => "circular-pattern",
        }
    }
}

/// A pattern as its pane holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub kind: Kind,
    /// The curves patterned, the sketch's own.
    pub originals: Vec<GeoId>,
    /// What holds it: Circular the point its centre is on (the origin to
    /// begin with), Linear the line its copies go along (the horizontal
    /// axis to begin with). None: a centre or a way of its own (`free`),
    /// as a pattern read back with nothing holding it has.
    pub axis: Option<GeoRef>,
    /// The centre, or the way the copies go (a unit), where nothing holds
    /// it.
    pub free: Point2,
    /// Instances, the original's among them.
    pub count: usize,
    /// Linear: the spacing, mm. Circular: the angle the copies span,
    /// degrees: 360 all the way round, spaced evenly; less, the last copy
    /// at it.
    pub extent: f64,
    /// The other way along the line, or clockwise.
    pub reverse: bool,
}

/// A pattern made: its step, and its copies by original and place.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub step: GeoId,
    pub copies: BTreeMap<(GeoId, usize), GeoId>,
}

/// The most instances a pattern makes.
const MOST: usize = 1000;

impl Spec {
    /// A new pattern: six all the way round the origin, or three along
    /// the horizontal axis, spaced by their size and a quarter more.
    pub fn new(kind: Kind) -> Spec {
        Spec {
            kind,
            originals: vec![],
            axis: Some(Self::first_axis(kind)),
            free: [0.0, 0.0],
            count: match kind {
                Kind::Linear => 3,
                Kind::Circular => 6,
            },
            extent: match kind {
                Kind::Linear => 10.0,
                Kind::Circular => 360.0,
            },
            reverse: false,
        }
    }

    /// What holds a new pattern: the origin, or the horizontal axis.
    fn first_axis(kind: Kind) -> GeoRef {
        match kind {
            Kind::Circular => origin(),
            Kind::Linear => edge(GeoId::H_AXIS),
        }
    }

    /// The way the copies go, a unit (Linear), Reverse taken.
    pub fn way(&self, model: &SketchModel) -> Option<Point2> {
        let base = match self.axis {
            None => self.free,
            Some(r) => line_way(model, r.geo)?,
        };
        Some(if self.reverse {
            g::scale(base, -1.0)
        } else {
            base
        })
    }

    /// The centre (Circular).
    pub fn centre(&self, model: &SketchModel) -> Option<Point2> {
        match self.axis {
            None => Some(self.free),
            Some(r) if r.geo == GeoId::H_AXIS => Some([0.0, 0.0]),
            Some(r) => model.point(r.geo, r.pos),
        }
    }

    /// The angle from one copy to the next, radians (Circular), clockwise
    /// negative.
    pub fn turn(&self) -> f64 {
        let n = self.count.max(2) as f64;
        let each = if (self.extent.abs() - 360.0).abs() < 1e-9 {
            self.extent / n
        } else {
            self.extent / (n - 1.0)
        };
        let each = each.to_radians();
        if self.reverse { -each } else { each }
    }

    /// From the original to the first copy.
    pub fn step(&self, model: &SketchModel) -> Option<Transform> {
        Some(match self.kind {
            Kind::Linear => Transform::Move(g::scale(self.way(model)?, self.extent)),
            Kind::Circular => Transform::Rotate {
                about: self.centre(model)?,
                angle: self.turn(),
            },
        })
    }

    /// The spacing a linear pattern of what it holds starts with: their
    /// size along the way and a quarter more (10 mm for nothing yet).
    fn spacing_for(&self, model: &SketchModel) -> f64 {
        let way = self.way(model).unwrap_or([1.0, 0.0]);
        let items = self.originals.iter().filter_map(|g| model.geometry(*g));
        let Some([lo, hi]) = crate::model::bounds_of(items) else {
            return 10.0;
        };
        let across = [
            [lo[0], lo[1]],
            [hi[0], lo[1]],
            [hi[0], hi[1]],
            [lo[0], hi[1]],
        ]
        .map(|p| g::dot(p, way));
        let size = across.iter().fold(f64::MIN, |a, b| a.max(*b))
            - across.iter().fold(f64::MAX, |a, b| a.min(*b));
        if size > 1e-6 { nice(size * 1.25) } else { 10.0 }
    }
}

/// A length rounded up to a whole millimetre, or to a tenth below 10.
fn nice(v: f64) -> f64 {
    if v >= 10.0 {
        v.ceil()
    } else {
        (v * 10.0).ceil() / 10.0
    }
}

/// The way a line goes, a unit: the sketch's axes, or a line of it.
fn line_way(model: &SketchModel, geo: GeoId) -> Option<Point2> {
    match geo {
        GeoId::H_AXIS => Some([1.0, 0.0]),
        GeoId::V_AXIS => Some([0.0, 1.0]),
        _ => match model.geometry(geo)?.geometry {
            Geometry::Line { start, end } => g::normalize(g::sub(end, start)),
            _ => None,
        },
    }
}

/// `step` taken `k` times.
fn nth(step: Transform, k: usize) -> Transform {
    let k = k as f64;
    match step {
        Transform::Move(d) => Transform::Move([d[0] * k, d[1] * k]),
        Transform::Rotate { about, angle } => Transform::Rotate {
            about,
            angle: angle * k,
        },
        Transform::Scale { about, factor } => Transform::Scale {
            about,
            factor: factor.powf(k),
        },
    }
}

/// Every reference of a relation.
fn refs(c: &Constraint) -> Vec<GeoRef> {
    [Some(c.first), c.second, c.third]
        .into_iter()
        .flatten()
        .collect()
}

/// The points of a curve a step can start from.
fn points_of(model: &SketchModel, geo: GeoId) -> Vec<(GeoRef, Point2)> {
    let positions: &[PointPos] = match model.geometry(geo).map(|g| &g.geometry) {
        Some(Geometry::Point { .. }) => &[PointPos::Start],
        Some(Geometry::Line { .. }) => &[PointPos::Start, PointPos::End],
        Some(Geometry::Circle { .. } | Geometry::Ellipse { .. }) => &[PointPos::Mid],
        Some(Geometry::Arc { .. } | Geometry::EllipticalArc { .. }) => {
            &[PointPos::Mid, PointPos::Start, PointPos::End]
        }
        Some(Geometry::BSpline { .. }) => &[PointPos::Start, PointPos::End],
        None => &[],
    };
    positions
        .iter()
        .filter_map(|pos| Some((at(geo, *pos), model.point(geo, *pos)?)))
        .collect()
}

/// The batch that makes the pattern `spec` says, or makes
/// `made` so: the copies it still has kept, each moved where it goes, the
/// new ones added, the rest deleted, and its step made again (its old
/// one, its ties and relations with it, deleted last, as deleting a curve
/// renumbers those after it). The copies take nothing of their own but
/// what holds an ellipse's axes to it and a spline's control points; a
/// `pattern` tie from each original to each copy holds every freedom of
/// the copy; the step is dimensioned once: a line from a point of the
/// originals to its place in the first copy, its length the spacing and
/// its way held as the pane's axis says; or an arc about the centre, held
/// on the pane's point, from the point of the originals farthest from it
/// to its place in the first copy, its sweep the angle between copies.
pub fn ops(model: &SketchModel, spec: &Spec, made: Option<&Made>) -> Vec<SketchOp> {
    let Some(t) = spec.step(model) else {
        return vec![];
    };
    let Some(clip) = Clip::of(model, &spec.originals) else {
        return vec![];
    };
    let count = spec.count.clamp(2, MOST);
    let m = clip.geometry.len();
    let part = |i: usize| clip.parts.contains(&i);
    let originals = (0..m).filter(|i| !part(*i));
    let from = match t {
        Transform::Rotate { about, .. } => originals
            .clone()
            .flat_map(|i| points_of(model, clip.from[i]))
            .max_by(|a, b| g::distance(a.1, about).total_cmp(&g::distance(b.1, about))),
        _ => originals
            .clone()
            .next()
            .and_then(|i| points_of(model, clip.from[i]).into_iter().next()),
    };
    let Some((from, start)) = from else {
        return vec![];
    };
    let kept = |orig: GeoId, k: usize| made.and_then(|md| md.copies.get(&(orig, k)).copied());
    let mut ops: Vec<SketchOp> = vec![];
    let mut added = 0usize;
    // each copy, by its place and its entry: a kept one's id, a new one's
    // pending id
    let mut copy_of: HashMap<(usize, usize), GeoId> = HashMap::new();
    let mut fresh: BTreeSet<(usize, usize)> = BTreeSet::new();
    for k in 1..count {
        let tk = nth(t, k);
        for i in originals.clone() {
            if let Some(copy) = kept(clip.from[i], k) {
                ops.push(SketchOp::SetGeometry {
                    geo: copy,
                    geometry: tk.apply(&clip.geometry[i].geometry),
                });
                copy_of.insert((k, i), copy);
                continue;
            }
            // the curve, and an ellipse's axes and foci after it
            let parts = (i + 1..m).take_while(|j| part(*j));
            for j in std::iter::once(i).chain(parts) {
                ops.push(SketchOp::AddGeometry {
                    geometry: tk.apply(&clip.geometry[j].geometry),
                    construction: clip.geometry[j].construction,
                });
                copy_of.insert((k, j), pending_geo(added));
                fresh.insert((k, j));
                added += 1;
            }
        }
    }
    let step = pending_geo(added);
    let Some((geometry, relations, sign)) = step_of(spec, t, from, start, step) else {
        return vec![];
    };
    ops.push(SketchOp::AddGeometry {
        geometry,
        construction: true,
    });
    // what holds a new copy's ellipse axes and foci to it
    for &(k, _) in fresh.iter().filter(|(_, j)| !part(*j)) {
        for c in &clip.constraints {
            if c.kind != ConstraintKind::InternalAlignment {
                continue;
            }
            let on = |r: GeoRef| {
                let j = r.geo.0 as usize;
                fresh.contains(&(k, j)).then(|| GeoRef {
                    geo: copy_of[&(k, j)],
                    pos: r.pos,
                })
            };
            let Some(first) = on(c.first) else { continue };
            let second = match c.second.map(on) {
                Some(None) => continue,
                r => r.flatten(),
            };
            ops.push(SketchOp::AddConstraint {
                kind: c.kind,
                first,
                second,
                third: None,
                value: c.value,
                driving: c.driving,
                picked_first: None,
            });
        }
    }
    ops.extend(relations);
    for k in 1..count {
        for i in originals.clone() {
            ops.push(constraint(
                ConstraintKind::Pattern,
                &[edge(clip.from[i]), edge(copy_of[&(k, i)]), edge(step)],
                Some(sign * k as f64),
            ));
        }
    }
    for &(k, i) in &fresh {
        if clip.control_points.contains(&i) {
            ops.push(SketchOp::ShowControlPoints {
                geo: copy_of[&(k, i)],
            });
        }
    }
    // what the pane no longer has, and the old step, last and highest
    // first
    if let Some(md) = made {
        let mut gone: Vec<GeoId> = md
            .copies
            .iter()
            .filter(|((orig, k), _)| !spec.originals.contains(orig) || *k >= count)
            .map(|(_, c)| *c)
            .collect();
        gone.push(md.step);
        gone.sort_by(|a, b| b.cmp(a));
        gone.dedup();
        ops.extend(gone.into_iter().map(|geo| SketchOp::DeleteGeometry { geo }));
    }
    ops
}

/// The step from `from` (at `start`) to its place in the first copy, the
/// relations that hold it, and the sign of the copies' places (an arc
/// runs counter-clockwise: a pattern turned the other way runs it from
/// the first copy back to the original, its places negative).
fn step_of(
    spec: &Spec,
    t: Transform,
    from: GeoRef,
    start: Point2,
    step: GeoId,
) -> Option<(Geometry, Vec<SketchOp>, f64)> {
    match t {
        Transform::Move(d) => {
            let end = g::add(start, d);
            let mut rel = vec![
                constraint(
                    ConstraintKind::Coincident,
                    &[at(step, PointPos::Start), from],
                    None,
                ),
                constraint(ConstraintKind::Distance, &[edge(step)], Some(g::length(d))),
            ];
            rel.push(match spec.axis {
                Some(r) if r.geo == GeoId::H_AXIS => {
                    constraint(ConstraintKind::Horizontal, &[edge(step)], None)
                }
                Some(r) if r.geo == GeoId::V_AXIS => {
                    constraint(ConstraintKind::Vertical, &[edge(step)], None)
                }
                Some(r) => constraint(ConstraintKind::Parallel, &[edge(step), edge(r.geo)], None),
                None => constraint(
                    ConstraintKind::Angle,
                    &[edge(step)],
                    Some(d[1].atan2(d[0]).to_degrees()),
                ),
            });
            Some((Geometry::Line { start, end }, rel, 1.0))
        }
        Transform::Rotate { about, angle } => {
            let v = g::sub(start, about);
            let a0 = v[1].atan2(v[0]);
            let (start_angle, end_angle, at_original, sign) = if angle >= 0.0 {
                (a0, a0 + angle, PointPos::Start, 1.0)
            } else {
                (a0 + angle, a0, PointPos::End, -1.0)
            };
            let mut rel = vec![
                constraint(
                    ConstraintKind::Coincident,
                    &[at(step, at_original), from],
                    None,
                ),
                constraint(
                    ConstraintKind::Angle,
                    &[edge(step)],
                    Some(angle.abs().to_degrees()),
                ),
            ];
            if let Some(r) = spec.axis {
                let on = if r.geo == GeoId::H_AXIS { origin() } else { r };
                rel.push(constraint(
                    ConstraintKind::Coincident,
                    &[at(step, PointPos::Mid), on],
                    None,
                ));
            }
            Some((
                Geometry::Arc {
                    center: about,
                    radius: g::length(v),
                    start_angle,
                    end_angle,
                },
                rel,
                sign,
            ))
        }
        Transform::Scale { .. } => None,
    }
}

/// The pattern whose step is `step`, as its pane shows it, and what it
/// made: what each tie says (the originals, each copy's place, the
/// count, the way round), and what holds the step (its way along an
/// axis or a line, or its centre on a point; else its own).
pub fn read(model: &SketchModel, step: GeoId) -> Option<(Spec, Made)> {
    let ties: Vec<&Constraint> = model
        .state
        .constraints
        .iter()
        .filter(|c| c.kind == ConstraintKind::Pattern && c.third.map(|t| t.geo) == Some(step))
        .collect();
    let mut originals: Vec<GeoId> = vec![];
    let mut copies = BTreeMap::new();
    let mut count = 1usize;
    let mut back = false;
    for c in &ties {
        let (Some(copy), Some(v)) = (c.second, c.value) else {
            continue;
        };
        let k = v.abs().round() as usize;
        if k == 0 {
            continue;
        }
        back |= v < 0.0;
        count = count.max(k + 1);
        copies.insert((c.first.geo, k), copy.geo);
        if !originals.contains(&c.first.geo) {
            originals.push(c.first.geo);
        }
    }
    if copies.is_empty() {
        return None;
    }
    originals.sort();
    let on_step = |c: &&Constraint| refs(c).iter().any(|r| r.geo == step);
    let spec = match model.geometry(step)?.geometry {
        Geometry::Line { start, end } => {
            let d = g::sub(end, start);
            let way = g::normalize(d)?;
            let mut axis = None;
            for c in model.state.constraints.iter().filter(on_step) {
                match (c.kind, c.second) {
                    (ConstraintKind::Horizontal, None) => axis = Some(edge(GeoId::H_AXIS)),
                    (ConstraintKind::Vertical, None) => axis = Some(edge(GeoId::V_AXIS)),
                    (ConstraintKind::Parallel, Some(s)) => {
                        let other = if c.first.geo == step {
                            s.geo
                        } else {
                            c.first.geo
                        };
                        axis = Some(edge(other));
                    }
                    _ => {}
                }
            }
            let base = axis.and_then(|r| line_way(model, r.geo)).unwrap_or(way);
            Spec {
                kind: Kind::Linear,
                originals,
                axis,
                free: way,
                count,
                extent: g::length(d),
                reverse: g::dot(base, way) < 0.0,
            }
        }
        Geometry::Arc {
            center,
            start_angle,
            end_angle,
            ..
        } => {
            let mut axis = None;
            for c in model.state.constraints.iter().filter(on_step) {
                let Some(s) = c.second else { continue };
                let mid = |r: GeoRef| r.geo == step && r.pos == PointPos::Mid;
                match c.kind {
                    ConstraintKind::Coincident if mid(c.first) => axis = Some(s),
                    ConstraintKind::Coincident if mid(s) => axis = Some(c.first),
                    ConstraintKind::Concentric if c.first.geo == step => {
                        axis = Some(at(s.geo, PointPos::Mid))
                    }
                    ConstraintKind::Concentric if s.geo == step => {
                        axis = Some(at(c.first.geo, PointPos::Mid))
                    }
                    _ => {}
                }
            }
            let each = (end_angle - start_angle).to_degrees().rem_euclid(360.0);
            let n = count as f64;
            let extent = if (each * n - 360.0).abs() < 1e-6 {
                360.0
            } else {
                each * (n - 1.0)
            };
            Spec {
                kind: Kind::Circular,
                originals,
                axis,
                free: center,
                count,
                extent,
                reverse: back,
            }
        }
        _ => return None,
    };
    Some((spec, Made { step, copies }))
}

/// The steps of the sketch's patterns, each with its lowest tie (the
/// glyph that stands for the pattern).
pub fn steps(model: &SketchModel) -> Vec<(GeoId, ConstraintId)> {
    let mut out: BTreeMap<GeoId, ConstraintId> = BTreeMap::new();
    for c in &model.state.constraints {
        if c.kind == ConstraintKind::Pattern
            && let Some(t) = c.third
        {
            let id = out.entry(t.geo).or_insert(c.id);
            if c.id < *id {
                *id = c.id;
            }
        }
    }
    out.into_iter().collect()
}

/// The step of the pattern a tie is of.
pub fn step_of_tie(model: &SketchModel, id: ConstraintId) -> Option<GeoId> {
    let c = model.constraint(id)?;
    (c.kind == ConstraintKind::Pattern).then_some(c.third?.geo)
}

/// Linear or Circular Sketch Pattern, run from its pane.
#[derive(Debug)]
pub struct PatternTool {
    spec: Spec,
    /// The pattern opened again, which OK makes as the pane says.
    made: Option<Made>,
    /// The pane as it opened: what a field cleared goes back to.
    first: Spec,
    /// The box clicks go into: 0 the entities, 1 the centre or the
    /// direction.
    active: usize,
    /// The spacing was typed; else it follows what is picked.
    spaced: bool,
    /// What the last click or OK could not take, said in the hint.
    refused: Option<cad_words::Msg>,
    /// Why it was refused, naming what (a text).
    said: Option<cad_words::Text>,
}

impl PatternTool {
    pub fn new(kind: Kind) -> Self {
        let spec = Spec::new(kind);
        Self {
            first: spec.clone(),
            spec,
            made: None,
            active: 0,
            spaced: false,
            refused: None,
            said: None,
        }
    }

    /// A pattern made, opened in its pane again (its glyph
    /// double-clicked), as [`read`] finds it.
    pub fn editing(model: &SketchModel, step: GeoId) -> Option<Self> {
        let (spec, made) = read(model, step)?;
        Some(Self {
            first: spec.clone(),
            spec,
            made: Some(made),
            active: 0,
            spaced: true,
            refused: None,
            said: None,
        })
    }

    pub fn kind(&self) -> Kind {
        self.spec.kind
    }

    /// A copy or the step of the pattern opened again: no original.
    fn its_own(&self, geo: GeoId) -> bool {
        self.made
            .as_ref()
            .is_some_and(|m| m.step == geo || m.copies.values().any(|c| *c == geo))
    }

    /// A click into the box that takes clicks: what the editor's picker
    /// took there for it (its set, [`PaneBox::picks`]), or nothing. An
    /// entity goes in, or out again; a centre or a direction taken, clicks
    /// go back to the entities. A circle or an arc stands for its centre.
    fn click(&mut self, taken: Option<SketchItem>) {
        self.refused = None;
        self.said = None;
        let Some(item) = taken else {
            self.refused = Some(match (self.active, self.spec.kind) {
                (0, _) => words::CLICK_A_CURVE_OF_THE_SKETCH,
                (_, Kind::Circular) => words::CLICK_A_POINT_A_CIRCLE_OR,
                (_, Kind::Linear) => words::CLICK_A_LINE_OR_AN_AXIS,
            });
            return;
        };
        match (self.active, item) {
            (0, SketchItem::Edge { geo } | SketchItem::Point { geo, .. }) => {
                match self.spec.originals.iter().position(|g| *g == geo) {
                    Some(i) => {
                        self.spec.originals.remove(i);
                    }
                    None => self.spec.originals.push(geo),
                }
            }
            (_, SketchItem::Edge { geo }) => {
                self.spec.axis = Some(match self.spec.kind {
                    Kind::Circular => at(geo, PointPos::Mid),
                    Kind::Linear => edge(geo),
                });
                self.active = 0;
            }
            (_, SketchItem::Point { geo, pos }) => {
                self.spec.axis = Some(at(geo, pos));
                self.active = 0;
            }
            (_, SketchItem::Constraint { .. }) => {}
        }
    }

    /// A field typed (`value`), or cleared (back to what it was when the
    /// pane opened): Instances, then the Spacing or the Angle.
    fn set_field(&mut self, index: usize, value: Option<f64>) {
        match (index, value) {
            (0, Some(v)) => self.spec.count = v.round().clamp(2.0, MOST as f64) as usize,
            (0, None) => self.spec.count = self.first.count,
            (_, Some(v)) => {
                self.spec.extent = v;
                self.spaced = true;
            }
            (_, None) => {
                self.spec.extent = self.first.extent;
                self.spaced = self.made.is_some();
            }
        }
    }

    /// The centre or the way, where something holds it, kept as the
    /// pattern's own too (`Spec::free`): taken out of its box, the pattern
    /// stays where it was, held by nothing.
    fn track(&mut self, model: &SketchModel) {
        let Some(r) = self.spec.axis else { return };
        let here = match self.spec.kind {
            Kind::Circular => self.spec.centre(model),
            Kind::Linear => line_way(model, r.geo),
        };
        if let Some(p) = here {
            self.spec.free = p;
        }
    }

    /// A linear pattern's spacing follows what is picked until typed.
    fn respace(&mut self, model: &SketchModel) {
        if self.spec.kind == Kind::Linear && !self.spaced {
            self.spec.extent = self.spec.spacing_for(model);
        }
    }

    fn hint(&self) -> cad_words::Text {
        if let Some(why) = &self.said {
            return why.clone();
        }
        if let Some(why) = self.refused {
            return why.into();
        }
        match (self.active, self.spec.kind) {
            (0, kind) if self.spec.originals.is_empty() => {
                words::title_click_the_curves_to_pattern(kind.title())
            }
            (0, _) => words::count_picked_click_more_or_enter(self.spec.originals.len()),
            (_, Kind::Circular) => words::CLICK_THE_CENTRE_A_POINT_A.into(),
            (_, Kind::Linear) => words::CLICK_THE_LINE_THE_COPIES_GO.into(),
        }
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let model = ctx.model;
        let mut preview = vec![];
        for geo in &self.spec.originals {
            if let Some(item) = model.geometry(*geo) {
                preview.push(Preview::Lit {
                    geometry: item.geometry.clone(),
                    picked: true,
                });
            }
        }
        match (self.spec.kind, self.spec.axis) {
            (Kind::Circular, _) => preview.extend(self.spec.centre(model).map(Preview::Vertex)),
            (Kind::Linear, Some(r)) if r.geo.0 >= 0 => {
                preview.extend(model.geometry(r.geo).map(|item| Preview::Lit {
                    geometry: item.geometry.clone(),
                    picked: true,
                }))
            }
            _ => {}
        }
        if let Some(t) = self.spec.step(model) {
            for k in 1..self.spec.count.clamp(2, MOST) {
                let tk = nth(t, k);
                for geo in &self.spec.originals {
                    if let Some(item) = model.geometry(*geo) {
                        preview.push(Preview::Geometry {
                            geometry: tk.apply(&item.geometry),
                            construction: item.construction,
                        });
                    }
                }
            }
        }
        let at = self
            .spec
            .originals
            .first()
            .and_then(|g| points_of(model, *g).first().map(|p| p.1))
            .unwrap_or([0.0, 0.0]);
        let fields = vec![
            Field {
                label: words::INSTANCES,
                kind: FieldKind::Count,
                value: self.spec.count as f64,
                locked: true,
                at,
            },
            match self.spec.kind {
                Kind::Linear => Field {
                    label: words::SPACING,
                    kind: FieldKind::Length,
                    value: self.spec.extent,
                    locked: self.spaced,
                    at,
                },
                Kind::Circular => Field {
                    label: words::ANGLE,
                    kind: FieldKind::Angle,
                    value: self.spec.extent,
                    locked: true,
                    at,
                },
            },
        ];
        ToolOutput {
            preview,
            fields,
            hint: self.hint(),
            ..Default::default()
        }
    }

    fn commit(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        if self.spec.originals.is_empty() {
            self.refused = Some(words::PICK_WHAT_TO_PATTERN_FIRST);
            return self.output(ctx);
        }
        // a text or a copy of a template is patterned once exploded
        if let Some(why) = super::whole_only(ctx.model, &self.spec.originals, words::PATTERN) {
            self.said = Some(why);
            return self.output(ctx);
        }
        let commit = ops(ctx.model, &self.spec, self.made.as_ref());
        if commit.is_empty() {
            self.refused = Some(words::ITS_CENTRE_OR_ITS_DIRECTION_IS);
            return self.output(ctx);
        }
        let mut out = self.output(ctx);
        out.commit = commit;
        out.commit_name = match (self.spec.kind, self.made.is_some()) {
            (Kind::Linear, false) => words::LINEAR_PATTERN,
            (Kind::Circular, false) => words::CIRCULAR_PATTERN,
            (Kind::Linear, true) => words::EDIT_LINEAR_PATTERN,
            (Kind::Circular, true) => words::EDIT_CIRCULAR_PATTERN,
        };
        out.done = true;
        out
    }
}

impl SketchTool for PatternTool {
    fn id(&self) -> &'static str {
        match self.spec.kind {
            Kind::Linear => "sketch.linear_pattern",
            Kind::Circular => "sketch.circular_pattern",
        }
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        self.respace(ctx.model);
        self.track(ctx.model);
        match event {
            ToolEvent::Move(_) => {}
            ToolEvent::Click(_) => {
                self.click(ctx.taken);
                self.respace(ctx.model);
                self.track(ctx.model);
            }
            ToolEvent::SetField { index, value } => {
                self.set_field(index, value);
                self.respace(ctx.model);
            }
            ToolEvent::Confirm | ToolEvent::Finish => return self.commit(ctx),
            ToolEvent::Cancel => {
                return ToolOutput {
                    done: true,
                    ..Default::default()
                };
            }
        }
        self.output(ctx)
    }

    /// Its pane is open: Enter is OK, Esc Cancel.
    fn busy(&self) -> bool {
        true
    }

    /// None of the copies or the step of the pattern opened again; among
    /// the entities, of the sketch's points only one of its own (a Point,
    /// not a curve's end, which stands for nothing to copy).
    fn admits(&self, item: SketchItem, ctx: &ToolContext<'_>) -> bool {
        let Some(geo) = item.geo() else { return false };
        if self.its_own(geo) {
            return false;
        }
        match item {
            SketchItem::Point { pos, .. } if self.active == 0 => {
                pos == PointPos::Start
                    && matches!(
                        ctx.model.geometry(geo).map(|g| &g.geometry),
                        Some(Geometry::Point { .. })
                    )
            }
            _ => true,
        }
    }

    fn takes_selection(&self) -> bool {
        true
    }

    /// The curves selected are what it patterns; a point selected, a
    /// circular pattern's centre.
    fn begin_with(&mut self, selection: &[SketchItem]) {
        for item in selection {
            match *item {
                SketchItem::Edge { geo } if geo.0 >= 0 && !self.spec.originals.contains(&geo) => {
                    self.spec.originals.push(geo)
                }
                SketchItem::Point { geo, pos } if self.spec.kind == Kind::Circular => {
                    self.spec.axis = Some(at(geo, pos))
                }
                _ => {}
            }
        }
    }

    /// The pane's: `box` (`entities`, `axis`) where clicks go, `remove`
    /// (`entities:<index>`; `axis`: nothing holds it then, the box empty
    /// and taking clicks, the pattern turning about its centre or going
    /// its way where it was, as one read back with nothing holding it
    /// does), `reverse` (`on`, `off`, `toggle`).
    fn option(&mut self, name: &str, value: &str) -> bool {
        self.refused = None;
        self.said = None;
        match name {
            "box" => self.active = usize::from(value == "axis"),
            "remove" => match value.split_once(':') {
                Some(("entities", i)) => match i.parse::<usize>() {
                    Ok(i) if i < self.spec.originals.len() => {
                        self.spec.originals.remove(i);
                    }
                    _ => return false,
                },
                _ if value.starts_with("axis") => {
                    self.spec.axis = None;
                    self.active = 1;
                }
                _ => return false,
            },
            "reverse" => {
                self.spec.reverse = match value {
                    "on" => true,
                    "off" => false,
                    _ => !self.spec.reverse,
                }
            }
            _ => return false,
        }
        true
    }

    fn pane(&self) -> Option<Pane> {
        let kind = self.spec.kind;
        let axis = self.spec.axis.map(|r| match kind {
            Kind::Circular => SketchItem::Point {
                geo: r.geo,
                pos: r.pos,
            },
            Kind::Linear => SketchItem::Edge { geo: r.geo },
        });
        Some(Pane {
            changed: None,
            choices: vec![],
            warning: None,
            note: None,
            list: None,
            groups: vec![],
            click: None,
            tab: None,
            title: kind.title(),
            icon: kind.icon(),
            editing: self.made.is_some(),
            boxes: vec![
                PaneBox {
                    id: "entities",
                    title: words::ENTITIES_TO_PATTERN,
                    picks: Picks::ENTITIES,
                    items: self
                        .spec
                        .originals
                        .iter()
                        .map(|geo| SketchItem::Edge { geo: *geo })
                        .collect(),
                    active: self.active == 0,
                    waiting: words::CLICK_THE_CURVES_TO_PATTERN.text(),
                    fallback: None,
                },
                PaneBox {
                    id: "axis",
                    title: match kind {
                        Kind::Circular => words::CENTRE,
                        Kind::Linear => words::DIRECTION,
                    },
                    items: axis.into_iter().collect(),
                    picks: match kind {
                        Kind::Circular => Picks::CENTRE,
                        Kind::Linear => Picks::LINE,
                    },
                    active: self.active == 1,
                    waiting: match kind {
                        Kind::Circular => words::CLICK_A_POINT_A_CIRCLE_OR_2.text(),
                        Kind::Linear => words::CLICK_A_LINE_OR_AN_AXIS.text(),
                    },
                    fallback: Some(match kind {
                        Kind::Circular => words::A_FREE_CENTRE.text(),
                        Kind::Linear => words::A_FREE_DIRECTION.text(),
                    }),
                },
            ],
            switches: vec![PaneSwitch {
                id: "reverse",
                label: words::REVERSE_DIRECTION.text(),
                on: self.spec.reverse,
            }],
            text: None,
        })
    }

    fn fields_idle(&self) -> bool {
        true
    }
}

/// Break Pattern Link: the copies picked (each whole,
/// whichever of its curves is picked), and every copy of a pattern whose
/// original or step is picked, let go of their originals, each then a
/// copy of its own as Copy Entities makes one: the relations and
/// dimensions among its originals given to it. A step that then holds
/// nothing goes. None where nothing picked is a pattern's.
pub fn break_ops(model: &SketchModel, picked: &[GeoId]) -> Vec<SketchOp> {
    let place = |c: &Constraint| c.value.unwrap_or(0.0).round() as i64;
    let all: Vec<&Constraint> = model
        .state
        .constraints
        .iter()
        .filter(|c| c.kind == ConstraintKind::Pattern && c.second.is_some() && c.third.is_some())
        .collect();
    // a copy goes whole, whichever of its curves is picked; an original
    // or a step picked frees every copy of its pattern
    let mut copies_picked: BTreeSet<(GeoId, i64)> = BTreeSet::new();
    let mut steps_picked: BTreeSet<GeoId> = BTreeSet::new();
    for c in &all {
        let (Some(copy), Some(step)) = (c.second, c.third) else {
            continue;
        };
        if picked.contains(&copy.geo) {
            copies_picked.insert((step.geo, place(c)));
        }
        if picked.contains(&c.first.geo) || picked.contains(&step.geo) {
            steps_picked.insert(step.geo);
        }
    }
    let ties: Vec<&Constraint> = all
        .into_iter()
        .filter(|c| {
            let step = c.third.map(|t| t.geo).unwrap_or(GeoId(-1));
            steps_picked.contains(&step) || copies_picked.contains(&(step, place(c)))
        })
        .collect();
    if ties.is_empty() {
        return vec![];
    }
    // each copy of the pattern, (step, place): original to copy
    let mut copies: BTreeMap<(GeoId, i64), HashMap<GeoId, GeoId>> = BTreeMap::new();
    for c in &ties {
        let (Some(copy), Some(step)) = (c.second, c.third) else {
            continue;
        };
        copies
            .entry((step.geo, place(c)))
            .or_default()
            .insert(c.first.geo, copy.geo);
    }
    let mut gone: Vec<ConstraintId> = ties.iter().map(|c| c.id).collect();
    gone.sort_by(|a, b| b.cmp(a));
    let mut ops: Vec<SketchOp> = gone
        .iter()
        .map(|id| SketchOp::DeleteConstraint { constraint: *id })
        .collect();
    for ((step, place), map) in &copies {
        // how far this copy is turned: none along a line
        let turn = match model.geometry(*step).map(|g| &g.geometry) {
            Some(Geometry::Arc {
                start_angle,
                end_angle,
                ..
            }) => *place as f64 * (end_angle - start_angle),
            _ => 0.0,
        };
        let originals: Vec<GeoId> = map.keys().copied().collect();
        let Some(clip) = Clip::of(model, &originals) else {
            continue;
        };
        let to = |r: GeoRef| {
            map.get(&clip.from[r.geo.0 as usize]).map(|g| GeoRef {
                geo: *g,
                pos: r.pos,
            })
        };
        for c in &clip.constraints {
            if matches!(
                c.kind,
                ConstraintKind::InternalAlignment | ConstraintKind::Pattern
            ) {
                continue;
            }
            let Some(kind) = on_turned(model, c, clip.from[c.first.geo.0 as usize], turn) else {
                continue;
            };
            let Some(first) = to(c.first) else { continue };
            let second = match c.second.map(to) {
                Some(None) => continue,
                r => r.flatten(),
            };
            let third = match c.third.map(to) {
                Some(None) => continue,
                r => r.flatten(),
            };
            ops.push(SketchOp::AddConstraint {
                kind,
                first,
                second,
                third,
                value: c.value,
                driving: c.driving,
                picked_first: None,
            });
        }
    }
    // a step left holding nothing goes, last and highest first (deleting
    // a curve renumbers those after it)
    let mut steps: Vec<GeoId> = ties.iter().filter_map(|c| c.third.map(|t| t.geo)).collect();
    steps.sort_by(|a, b| b.cmp(a));
    steps.dedup();
    for step in steps {
        let holds = model.state.constraints.iter().any(|c| {
            c.kind == ConstraintKind::Pattern
                && c.third.map(|t| t.geo) == Some(step)
                && !gone.contains(&c.id)
        });
        if !holds && step.0 >= 0 {
            ops.push(SketchOp::DeleteGeometry { geo: step });
        }
    }
    ops
}

/// What relation `c` among a pattern's originals is on a copy turned by
/// `turn` (radians), as Rotate Entities keeps them: as it was where the
/// copy is not turned or turned a whole turn; horizontal and vertical
/// kept a half turn round and swapped a quarter; none where it holds to
/// the sketch's axes otherwise (a distance across or up, a line's angle
/// to the horizontal). `first` is the original its first reference
/// names.
fn on_turned(
    model: &SketchModel,
    c: &Constraint,
    first: GeoId,
    turn: f64,
) -> Option<ConstraintKind> {
    let q = (turn / (PI / 2.0)).round();
    let quarter = ((turn - q * PI / 2.0).abs() < 1e-9).then_some((q as i64).rem_euclid(4));
    if quarter == Some(0) {
        return Some(c.kind);
    }
    let line = matches!(
        model.geometry(first).map(|g| &g.geometry),
        Some(Geometry::Line { .. })
    );
    match c.kind {
        ConstraintKind::Horizontal | ConstraintKind::Vertical => match quarter {
            Some(2) => Some(c.kind),
            Some(_) if c.kind == ConstraintKind::Horizontal => Some(ConstraintKind::Vertical),
            Some(_) => Some(ConstraintKind::Horizontal),
            None => None,
        },
        ConstraintKind::DistanceX | ConstraintKind::DistanceY => None,
        ConstraintKind::Angle if c.second.is_none() && line => None,
        kind => Some(kind),
    }
}

/// The copies and steps of the patterns whose originals are among
/// `moved`: what follows them as the solver moves them.
pub fn followers(model: &SketchModel, moved: &[GeoId]) -> Vec<GeoId> {
    let mut out: Vec<GeoId> = vec![];
    for c in &model.state.constraints {
        if c.kind == ConstraintKind::Pattern && moved.contains(&c.first.geo) {
            out.extend(c.second.map(|r| r.geo));
            out.extend(c.third.map(|r| r.geo));
        }
    }
    out.sort();
    out.dedup();
    out.retain(|g| !moved.contains(g));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::test_support::{added, ctx};
    use cad_protocol::sketch::{GeometryItem, SketchState};

    fn c(id: u32, kind: ConstraintKind, refs: &[GeoRef], value: Option<f64>) -> Constraint {
        Constraint {
            id: ConstraintId(id),
            kind,
            first: refs[0],
            second: refs.get(1).copied(),
            third: refs.get(2).copied(),
            value,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        }
    }

    fn line(id: i32, a: Point2, b: Point2, construction: bool) -> GeometryItem {
        GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start: a, end: b },
            construction,
        }
    }

    /// A click at `p` as the editor makes one into the pane's box: the
    /// one picker takes what the box's set takes there and the tool
    /// admits. Every underlay element is in reach; those `theirs` are
    /// another sketch's, the rest the model's.
    fn click_at(t: &mut PatternTool, m: &SketchModel, p: Point2, theirs: &[usize]) -> ToolOutput {
        let c = ctx(m);
        let picks = t
            .pane()
            .unwrap()
            .boxes
            .into_iter()
            .find(|b| b.active)
            .unwrap()
            .picks;
        let reaches = |_: usize| true;
        let theirs =
            |g: GeoId| crate::model::underlay_index(g).is_some_and(|k| theirs.contains(&k));
        let construction = |_: GeoId| false;
        let under = crate::items::Underlay {
            reaches: &reaches,
            theirs: &theirs,
            construction: &construction,
        };
        let taken =
            crate::items::take_with(m, p, c.snap.tolerance, picks, &under, |i| t.admits(i, &c));
        let c = ToolContext { taken, ..ctx(m) };
        t.handle(ToolEvent::Click(p), &c)
    }

    /// A horizontal line from the origin, its length dimensioned.
    fn model() -> SketchModel {
        SketchModel::new(SketchState {
            geometry: vec![line(0, [0.0, 0.0], [10.0, 0.0], false)],
            constraints: vec![
                c(
                    0,
                    ConstraintKind::Coincident,
                    &[at(GeoId(0), PointPos::Start), origin()],
                    None,
                ),
                c(1, ConstraintKind::Horizontal, &[edge(GeoId(0))], None),
                c(2, ConstraintKind::Distance, &[edge(GeoId(0))], Some(10.0)),
            ],
            ..Default::default()
        })
    }

    /// Its line patterned twice 20 up a vertical step line from its start,
    /// as `ops` makes it: copies 1 and 2, the step 3, its relations 3 to
    /// 5, the ties 6 and 7.
    fn patterned() -> SketchModel {
        let mut state = model().state.clone();
        state.geometry = vec![
            line(0, [0.0, 0.0], [10.0, 0.0], false),
            line(1, [0.0, 20.0], [10.0, 20.0], false),
            line(2, [0.0, 40.0], [10.0, 40.0], false),
            line(3, [0.0, 0.0], [0.0, 20.0], true),
        ];
        let step = GeoId(3);
        state.constraints.extend([
            c(
                3,
                ConstraintKind::Coincident,
                &[at(step, PointPos::Start), at(GeoId(0), PointPos::Start)],
                None,
            ),
            c(4, ConstraintKind::Distance, &[edge(step)], Some(20.0)),
            c(5, ConstraintKind::Vertical, &[edge(step)], None),
            c(
                6,
                ConstraintKind::Pattern,
                &[edge(GeoId(0)), edge(GeoId(1)), edge(step)],
                Some(1.0),
            ),
            c(
                7,
                ConstraintKind::Pattern,
                &[edge(GeoId(0)), edge(GeoId(2)), edge(step)],
                Some(2.0),
            ),
        ]);
        SketchModel::new(state)
    }

    fn up(count: usize) -> Spec {
        Spec {
            kind: Kind::Linear,
            originals: vec![GeoId(0)],
            axis: Some(edge(GeoId::V_AXIS)),
            free: [0.0, 1.0],
            count,
            extent: 20.0,
            reverse: false,
        }
    }

    fn relations(ops: &[SketchOp]) -> Vec<(ConstraintKind, Vec<GeoRef>, Option<f64>)> {
        ops.iter()
            .filter_map(|op| match op {
                SketchOp::AddConstraint {
                    kind,
                    first,
                    second,
                    third,
                    value,
                    ..
                } => Some((
                    *kind,
                    [Some(*first), *second, *third]
                        .into_iter()
                        .flatten()
                        .collect(),
                    *value,
                )),
                _ => None,
            })
            .collect()
    }

    /// A pattern's copies take none of the original's
    /// relations or dimensions, only a tie each to it through one step
    /// line, held to the original and dimensioned once.
    #[test]
    fn a_pattern_ties_its_copies_to_the_original_through_one_step() {
        let ops = ops(&model(), &up(3), None);
        assert_eq!(
            added(&ops),
            vec![
                Geometry::Line {
                    start: [0.0, 20.0],
                    end: [10.0, 20.0]
                },
                Geometry::Line {
                    start: [0.0, 40.0],
                    end: [10.0, 40.0]
                },
                Geometry::Line {
                    start: [0.0, 0.0],
                    end: [0.0, 20.0]
                },
            ]
        );
        assert!(matches!(
            ops[2],
            SketchOp::AddGeometry {
                construction: true,
                ..
            }
        ));
        let step = pending_geo(2);
        assert_eq!(
            relations(&ops),
            vec![
                (
                    ConstraintKind::Coincident,
                    vec![at(step, PointPos::Start), at(GeoId(0), PointPos::Start)],
                    None
                ),
                (ConstraintKind::Distance, vec![edge(step)], Some(20.0)),
                (ConstraintKind::Vertical, vec![edge(step)], None),
                (
                    ConstraintKind::Pattern,
                    vec![edge(GeoId(0)), edge(pending_geo(0)), edge(step)],
                    Some(1.0)
                ),
                (
                    ConstraintKind::Pattern,
                    vec![edge(GeoId(0)), edge(pending_geo(1)), edge(step)],
                    Some(2.0)
                ),
            ]
        );
    }

    /// Round the origin, six by default: the step an arc about it from
    /// the original's farthest point, held on the origin, its sweep 60°.
    #[test]
    fn a_circular_pattern_steps_round_its_centre() {
        let mut spec = Spec::new(Kind::Circular);
        spec.originals = vec![GeoId(0)];
        let ops = ops(&model(), &spec, None);
        assert_eq!(added(&ops).len(), 6, "five copies and the step");
        let Some(Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        }) = added(&ops).pop()
        else {
            panic!("the step is an arc")
        };
        assert_eq!(center, [0.0, 0.0]);
        assert!((radius - 10.0).abs() < 1e-9, "from the line's end");
        assert!((end_angle - start_angle - PI / 3.0).abs() < 1e-9);
        let step = pending_geo(5);
        let rel = relations(&ops);
        assert!(
            rel.iter()
                .any(|(kind, refs, value)| *kind == ConstraintKind::Angle
                    && refs == &vec![edge(step)]
                    && value.is_some_and(|v| (v - 60.0).abs() < 1e-9))
        );
        assert!(rel.contains(&(
            ConstraintKind::Coincident,
            vec![at(step, PointPos::Mid), origin()],
            None
        )));
        assert_eq!(
            rel.iter()
                .filter(|r| r.0 == ConstraintKind::Pattern)
                .count(),
            5
        );
    }

    /// What `ops` made reads back as the pane had it.
    #[test]
    fn a_pattern_reads_back_as_it_was_made() {
        let (spec, made) = read(&patterned(), GeoId(3)).expect("a pattern");
        assert_eq!(spec, up(3));
        assert_eq!(made.step, GeoId(3));
        assert_eq!(
            made.copies,
            BTreeMap::from([((GeoId(0), 1), GeoId(1)), ((GeoId(0), 2), GeoId(2))])
        );
        assert!(read(&patterned(), GeoId(1)).is_none(), "a copy is no step");
    }

    /// Opened again and made with two instances: the first copy kept and
    /// moved where it goes, tied again through a new step; the second
    /// copy and the old step deleted, last and highest first.
    #[test]
    fn a_pattern_edited_keeps_the_copies_it_still_has() {
        let m = patterned();
        let (mut spec, made) = read(&m, GeoId(3)).unwrap();
        spec.count = 2;
        spec.extent = 30.0;
        let ops = ops(&m, &spec, Some(&made));
        assert_eq!(
            ops[0],
            SketchOp::SetGeometry {
                geo: GeoId(1),
                geometry: Geometry::Line {
                    start: [0.0, 30.0],
                    end: [10.0, 30.0]
                }
            }
        );
        let step = pending_geo(0);
        assert!(relations(&ops).contains(&(
            ConstraintKind::Pattern,
            vec![edge(GeoId(0)), edge(GeoId(1)), edge(step)],
            Some(1.0)
        )));
        assert_eq!(
            ops[ops.len() - 2..],
            [
                SketchOp::DeleteGeometry { geo: GeoId(3) },
                SketchOp::DeleteGeometry { geo: GeoId(2) },
            ]
        );
    }

    /// The pane: the selection is what it patterns; a click on a curve
    /// adds it and again takes it out; the direction box takes a line or
    /// an axis, then clicks go back to the entities; Reverse turns it;
    /// OK makes it, Esc leaves.
    #[test]
    fn the_pane_takes_picks_and_ok_makes_the_pattern() {
        let m = model();
        let c = ctx(&m);
        let mut t = PatternTool::new(Kind::Linear);
        t.begin_with(&[SketchItem::Edge { geo: GeoId(0) }]);
        let out = t.handle(ToolEvent::Move([0.0, 0.0]), &c);
        assert_eq!(out.fields.len(), 2);
        assert_eq!(
            out.fields[1].value, 13.0,
            "10 long, a quarter more, a whole mm"
        );
        let pane = t.pane().unwrap();
        assert_eq!(
            pane.boxes[0].items,
            vec![SketchItem::Edge { geo: GeoId(0) }]
        );
        assert_eq!(
            pane.boxes[1].items,
            vec![SketchItem::Edge { geo: GeoId::H_AXIS }]
        );
        // the direction: the vertical axis
        assert!(t.option("box", "axis"));
        click_at(&mut t, &m, [0.0, 33.0], &[]);
        let pane = t.pane().unwrap();
        assert_eq!(
            pane.boxes[1].items,
            vec![SketchItem::Edge { geo: GeoId::V_AXIS }]
        );
        assert!(pane.boxes[0].active, "clicks back to the entities");
        t.handle(
            ToolEvent::SetField {
                index: 1,
                value: Some(20.0),
            },
            &c,
        );
        assert!(t.option("reverse", "toggle"));
        let out = t.handle(ToolEvent::Confirm, &c);
        assert!(out.done);
        assert_eq!(out.commit_name, "Linear Pattern");
        assert_eq!(
            added(&out.commit)[0],
            Geometry::Line {
                start: [0.0, -20.0],
                end: [10.0, -20.0]
            },
            "reversed: down"
        );
        let mut t = PatternTool::new(Kind::Circular);
        let out = t.handle(ToolEvent::Confirm, &c);
        assert!(!out.done && out.commit.is_empty(), "nothing picked: no OK");
        assert!(t.handle(ToolEvent::Cancel, &c).done);
    }

    /// The centre box takes what `CENTRE` takes, by the one picker: a
    /// circle by its rim stands for its centre, a point for itself; a
    /// line is no centre, refused and said; an entity's end gives its
    /// curve, not a point, and a click on a picked one takes it out.
    #[test]
    fn the_centre_takes_a_circle_by_its_rim_or_a_point() {
        let mut state = model().state.clone();
        state.geometry.push(GeometryItem {
            id: GeoId(1),
            geometry: Geometry::Circle {
                center: [30.0, 0.0],
                radius: 5.0,
            },
            construction: false,
        });
        let m = SketchModel::new(state);
        let mut t = PatternTool::new(Kind::Circular);
        t.begin_with(&[SketchItem::Edge { geo: GeoId(0) }]);
        let centre = |t: &PatternTool| t.pane().unwrap().boxes[1].items.clone();
        assert!(t.option("box", "axis"));
        click_at(&mut t, &m, [30.0, 5.2], &[]);
        assert_eq!(
            centre(&t),
            vec![SketchItem::Point {
                geo: GeoId(1),
                pos: PointPos::Mid
            }],
            "the circle's centre"
        );
        assert_eq!(t.spec.centre(&m), Some([30.0, 0.0]));
        assert!(
            t.pane().unwrap().boxes[0].active,
            "clicks back to the entities"
        );
        // a line is no centre: refused, the centre kept
        assert!(t.option("box", "axis"));
        let out = click_at(&mut t, &m, [5.0, 0.2], &[]);
        assert_eq!(
            out.hint,
            "Select a point, a circle or an arc for the centre"
        );
        assert_eq!(centre(&t)[0].geo(), Some(GeoId(1)));
        // a point: the line's end
        click_at(&mut t, &m, [10.1, 0.0], &[]);
        assert_eq!(
            centre(&t),
            vec![SketchItem::Point {
                geo: GeoId(0),
                pos: PointPos::End
            }]
        );
        // × on the centre: the box empty and taking clicks, nothing holding
        // the centre, which stays where it was
        assert!(t.option("remove", "axis"));
        t.handle(ToolEvent::Move([40.0, 40.0]), &ctx(&m));
        let pane = t.pane().unwrap();
        assert!(pane.boxes[1].items.is_empty() && pane.boxes[1].active);
        assert_eq!(t.spec.centre(&m), Some([10.0, 0.0]));
        assert!(!ops(&m, &t.spec, None).iter().any(|op| matches!(
            op,
            SketchOp::AddConstraint {
                kind: ConstraintKind::Coincident,
                second: Some(r),
                ..
            } if r.geo == GeoId(0) && r.pos == PointPos::End
        )));
        click_at(&mut t, &m, [10.1, 0.0], &[]);
        assert_eq!(centre(&t)[0].geo(), Some(GeoId(0)), "picked again");
        // among the entities a curve's end gives the curve: out, then in
        click_at(&mut t, &m, [10.1, 0.0], &[]);
        assert!(t.spec.originals.is_empty(), "taken out again");
        click_at(&mut t, &m, [10.1, 0.0], &[]);
        assert_eq!(t.spec.originals, vec![GeoId(0)]);
    }

    /// The model's circle and another sketch's line, under the sketch:
    /// the centre takes the circle's (linked when the pattern is made),
    /// the direction the line; the entities neither (only the sketch's
    /// own).
    #[test]
    fn the_model_and_other_sketches_give_a_centre_or_a_direction() {
        use cad_core::ids::{ElementKind, ElementName};
        use cad_protocol::methods::feature::ElementRef;
        use cad_protocol::sketch::{UnderlayItem, pending_external};
        let mut m = model();
        m.set_underlay(vec![
            UnderlayItem {
                source: ElementRef {
                    object: "Pad".into(),
                    element: ElementName::new(ElementKind::Edge, 3),
                },
                geometry: Geometry::Circle {
                    center: [0.0, 30.0],
                    radius: 4.0,
                },
                in_plane: true,
                crosses: false,
                space: None,
            },
            UnderlayItem {
                source: ElementRef {
                    object: "Sketch001".into(),
                    element: ElementName::new(ElementKind::Edge, 1),
                },
                geometry: Geometry::Line {
                    start: [20.0, -10.0],
                    end: [20.0, 10.0],
                },
                in_plane: true,
                crosses: false,
                space: None,
            },
        ]);
        let theirs = [1];
        let circle = crate::model::underlay_id(0);
        let line = crate::model::underlay_id(1);
        let mut t = PatternTool::new(Kind::Circular);
        // another sketch's line is none of this sketch's to pattern
        let out = click_at(&mut t, &m, [20.0, 5.0], &theirs);
        assert_eq!(out.hint, "Select a curve of the sketch to pattern");
        assert!(t.spec.originals.is_empty());
        click_at(&mut t, &m, [5.0, 0.0], &theirs);
        assert_eq!(t.spec.originals, vec![GeoId(0)]);
        assert!(t.option("box", "axis"));
        click_at(&mut t, &m, [4.1, 30.0], &theirs);
        assert_eq!(t.spec.axis, Some(at(circle, PointPos::Mid)));
        assert_eq!(t.spec.centre(&m), Some([0.0, 30.0]));
        let out = t.handle(ToolEvent::Confirm, &ctx(&m));
        assert!(out.done);
        // the model's circle is linked first, the step's centre held on it
        let ops = crate::underlay::resolve(&m, out.commit);
        assert_eq!(
            ops[0],
            SketchOp::AddExternal {
                object: "Pad".into(),
                element: ElementName::new(ElementKind::Edge, 3),
            }
        );
        assert!(ops.iter().any(|op| matches!(
            op,
            SketchOp::AddConstraint {
                kind: ConstraintKind::Coincident,
                second: Some(r),
                ..
            } if *r == at(pending_external(0), PointPos::Mid)
        )));
        // a linear pattern along another sketch's line
        let mut t = PatternTool::new(Kind::Linear);
        t.begin_with(&[SketchItem::Edge { geo: GeoId(0) }]);
        assert!(t.option("box", "axis"));
        click_at(&mut t, &m, [20.0, 5.0], &theirs);
        assert_eq!(t.spec.axis, Some(edge(line)));
        assert_eq!(t.spec.way(&m), Some([0.0, 1.0]));
    }

    /// Break Pattern Link on a copy frees that copy alone, giving it the
    /// original's relations and dimensions among what was copied (not its
    /// coincidence with the origin), the step kept for the other; on the
    /// step, every copy is freed and the step goes, last.
    #[test]
    fn breaking_the_link_frees_a_copy_with_its_originals_relations() {
        let m = patterned();
        let kinds = |ops: &[SketchOp]| -> Vec<(ConstraintKind, GeoId)> {
            ops.iter()
                .filter_map(|op| match op {
                    SketchOp::AddConstraint { kind, first, .. } => Some((*kind, first.geo)),
                    _ => None,
                })
                .collect()
        };
        let ops = break_ops(&m, &[GeoId(1)]);
        assert_eq!(
            ops[0],
            SketchOp::DeleteConstraint {
                constraint: ConstraintId(6)
            }
        );
        assert_eq!(
            kinds(&ops),
            vec![
                (ConstraintKind::Horizontal, GeoId(1)),
                (ConstraintKind::Distance, GeoId(1)),
            ]
        );
        assert!(ops.contains(&SketchOp::AddConstraint {
            kind: ConstraintKind::Distance,
            first: edge(GeoId(1)),
            second: None,
            third: None,
            value: Some(10.0),
            driving: true,
            picked_first: None,
        }));
        assert!(
            !ops.iter()
                .any(|op| matches!(op, SketchOp::DeleteGeometry { .. })),
            "the step still holds the other copy"
        );

        let ops = break_ops(&m, &[GeoId(3)]);
        assert_eq!(
            ops[..2],
            [
                SketchOp::DeleteConstraint {
                    constraint: ConstraintId(7)
                },
                SketchOp::DeleteConstraint {
                    constraint: ConstraintId(6)
                },
            ]
        );
        assert_eq!(kinds(&ops).len(), 4, "both copies given the relations");
        assert_eq!(
            ops.last(),
            Some(&SketchOp::DeleteGeometry { geo: GeoId(3) })
        );
        assert!(break_ops(&model(), &[GeoId(0)]).is_empty());
    }

    /// Moved, a pattern's original takes its copies and its step along:
    /// their ties and the step's hold to it stay.
    #[test]
    fn a_moved_original_keeps_its_pattern() {
        let m = patterned();
        let ops = crate::tools::transform::change_ops(&m, &[GeoId(0)], Transform::Move([5.0, 0.0]));
        // only the origin's coincident goes
        let gone: Vec<&SketchOp> = ops
            .iter()
            .filter(|op| matches!(op, SketchOp::DeleteConstraint { .. }))
            .collect();
        assert_eq!(
            gone,
            vec![&SketchOp::DeleteConstraint {
                constraint: ConstraintId(0)
            }]
        );
    }
}
