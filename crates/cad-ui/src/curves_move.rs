//! Move, Rotate, Scale and Duplicate of Freeform's Curves (G, R, S and D on curves): the curves and points selected,
//! moved, turned or scaled about the pivot by the shared gizmo, values typed
//! along or about the orientation's axes, ↵ or a right-click keeping it as
//! one step of the part's Undo, Esc putting it back. Duplicate copies them as
//! ⌘C does where they are, with no session (`app_transform::duplicate`); the copy's ops are still worked out here.
//!
//! Where it stands and which way its axes go are Pivot and
//! Orientation (`crate::transform_frame`): Bbox, Median or
//! Active, or a pivot placed with V; Normal, Pivot, Construction Plane or
//! World, W going round them. A change of either mid-way leaves the curves
//! where they are shown, the gizmo going to the new pivot.
//!
//! The changes are the 3D sketch's own (`cad_sketch::space_transform`,
//! the relations as Move, Rotate and Scale Entities leave them): worked out
//! from the Curves as they were when it began, shown in the Curves' editor
//! as they come (nothing is sent until OK), then sent as one batch, which
//! the Curves' gesture makes one step. GPUI-free.

use cad_core::expr::Kind;
use cad_protocol::sketch::{GeoId, GeoRef, Geometry, PointPos, SketchOp, SketchState, SpaceShape};
use cad_render::gizmo::{self, Gizmo, Handle, Motion};
use cad_sketch::SketchModel;
use cad_sketch::clipboard::Clip;
use cad_sketch::items::SketchItem;
use cad_sketch::space_transform::{self as space, SpaceTransform};
use cad_words::ui::curves_move as words;
use glam::{DQuat, DVec3};

use crate::transform_frame::{Choice, Item, Placed};
use crate::value_field::ValueField;

/// What it does to them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Move,
    Rotate,
    Scale,
}

/// One of its card's values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// Along the orientation's X, Y or Z (0, 1, 2): Move's distance, or
    /// Scale's factor there with Uniform off.
    Axis(usize),
    /// Rotate's angle, about the axis chosen.
    Angle,
    /// Scale's factor, the same every way.
    Scale,
}

impl Field {
    /// As a command names it (`curves.transform_type`'s `field`).
    pub fn word(self) -> &'static str {
        match self {
            Field::Axis(0) => "x",
            Field::Axis(1) => "y",
            Field::Axis(_) => "z",
            Field::Angle => "angle",
            Field::Scale => "scale",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "x" => Field::Axis(0),
            "y" => Field::Axis(1),
            "z" => Field::Axis(2),
            "angle" => Field::Angle,
            "scale" => Field::Scale,
            _ => return None,
        })
    }
}

/// An axis's name: the orientation's X, Y or Z.
pub fn axis_name(i: usize) -> &'static str {
    ["X", "Y", "Z"][i.min(2)]
}

/// The values a drag of a handle starts from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Values {
    pub shift: DVec3,
    pub turn: DQuat,
    /// Along the orientation's X, Y and Z: all one, a uniform scale.
    pub scale: DVec3,
}

impl Default for Values {
    fn default() -> Self {
        Self {
            shift: DVec3::ZERO,
            turn: DQuat::IDENTITY,
            scale: DVec3::ONE,
        }
    }
}

/// The session, while it runs.
#[derive(Clone, Debug)]
pub struct CurvesMove {
    pub how: How,
    /// Duplicate: copies are what move, the curves picked staying.
    pub copy: bool,
    /// The Curves as the engine holds them when it began: what every change
    /// is worked from, and what Esc shows again.
    pub before: SketchState,
    /// Curves and points taken whole.
    pub whole: Vec<GeoId>,
    /// Curves' own points taken by themselves (an end, a control point).
    pub points: Vec<GeoRef>,
    /// Each thing selected, in the order picked (the last the active one):
    /// what the pivot and Normal are worked from.
    pub items: Vec<Item>,
    pub choice: Choice,
    /// The construction plane's X, Y and normal, for Construction Plane;
    /// `None`, the Top Plane's.
    pub plane: Option<[DVec3; 3]>,
    /// What it turns and scales about, where the gizmo stood when it began.
    pub centre: DVec3,
    /// The orientation's axes: the gizmo's, and what X, Y and Z go along.
    pub axes: [DVec3; 3],
    pub values: Values,
    /// What they were before the last handle was taken (or a value typed).
    pub start: Values,
    /// The axis (0, 1, 2: the orientation's X, Y, Z) Rotate turns about and
    /// a value typed first goes along: the last handle dragged's, Z at first.
    pub axis: usize,
    /// Scale the same every way (one value), else X, Y and Z apart.
    pub uniform: bool,
    /// Whether an arc is among what it changes: an arc scales the same every
    /// way, being a circle's.
    pub arcs: bool,
    /// V pressed: the next click in the view places the pivot.
    pub placing: bool,
    /// Where it would land under the pointer while it is placed, and
    /// whether it snaps there: what the view marks.
    pub landing: Option<(DVec3, bool)>,
    /// The value `entry` types.
    pub field: Field,
    pub entry: Option<ValueField>,
    /// The last drag's distance, angle or factor: what its label shows, and
    /// Rotate's angle.
    pub amount: f64,
}

/// A curve's way: a line's along it, an arc's and a flat curve's normal.
fn way_of(shape: &SpaceShape) -> Option<DVec3> {
    match shape {
        SpaceShape::Line { start, end } => {
            Some(DVec3::from_array(*end) - DVec3::from_array(*start))
        }
        SpaceShape::Arc { normal, .. } | SpaceShape::WholeCircle { normal, .. } => {
            Some(DVec3::from_array(*normal))
        }
        SpaceShape::BSpline { poles, .. } => flat_normal(
            &poles
                .iter()
                .map(|p| DVec3::from_array(*p))
                .collect::<Vec<_>>(),
        ),
        _ => None,
    }
    .filter(|v| v.length_squared() > 1e-18)
}

/// The normal of the plane `points` lie in, if they lie in one and are not
/// all on a line.
fn flat_normal(points: &[DVec3]) -> Option<DVec3> {
    let o = *points.first()?;
    let far = points.iter().copied().max_by(|a, b| {
        (*a - o)
            .length_squared()
            .total_cmp(&(*b - o).length_squared())
    })?;
    let size = (far - o).length();
    if size < 1e-9 {
        return None;
    }
    let n = points
        .iter()
        .map(|p| (*p - o).cross(far - o))
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))?;
    if n.length() < 1e-9 * size * size {
        return None;
    }
    let n = n.normalize();
    points
        .iter()
        .all(|p| (*p - o).dot(n).abs() <= 1e-6 * size.max(1.0))
        .then_some(n)
}

/// What the pivot and Normal read of `item`: the box round it (an arc's
/// ends and middle, a spline's control points), and its curve's way.
fn item_of(truth: &SketchState, item: &SketchItem) -> Option<Item> {
    let shapes = &truth.space.as_deref()?.geometry;
    let shape = |g: GeoId| usize::try_from(g.0).ok().and_then(|i| shapes.get(i));
    match *item {
        SketchItem::Edge { geo } => {
            let s = shape(geo)?;
            let mut points: Vec<DVec3> = s.points().into_iter().map(DVec3::from_array).collect();
            if let SpaceShape::Arc { start, end, .. } = s {
                points = [Some(*start), Some(*end), s.arc_middle()]
                    .into_iter()
                    .flatten()
                    .map(DVec3::from_array)
                    .collect();
            }
            // a whole circle by its four quarters
            if let (SpaceShape::WholeCircle { start, center, .. }, Some(quarter)) =
                (s, s.circle_quarter())
            {
                let c = DVec3::from_array(*center);
                let (r, q) = (
                    DVec3::from_array(*start) - c,
                    DVec3::from_array(quarter) - c,
                );
                points = vec![c + r, c - r, c + q, c - q];
            }
            Item::round(&points, way_of(s))
        }
        SketchItem::Point { geo, pos } => {
            let at = DVec3::from_array(cad_gcs::point_now(truth, GeoRef { geo, pos })?);
            let curve = cad_sketch::control_points::pole_of(truth, geo).map_or(geo, |(c, _)| c);
            Item::round(&[at], shape(curve).and_then(way_of))
        }
        SketchItem::Constraint { .. } => None,
    }
}

impl CurvesMove {
    /// On the Curves' `truth` (as the engine holds them) and their editor's
    /// `selection`, standing and facing as `choice` says (`plane`, the
    /// construction plane's axes); why not, in words, where nothing of it
    /// can be.
    pub fn begin(
        how: How,
        copy: bool,
        truth: &SketchState,
        selection: &[SketchItem],
        choice: Choice,
        plane: Option<[DVec3; 3]>,
    ) -> Result<Self, cad_words::Text> {
        let model = SketchModel::new(truth.clone());
        let mut whole: Vec<GeoId> = vec![];
        let mut points: Vec<GeoRef> = vec![];
        let own_point = |geo: GeoId| {
            matches!(
                model.geometry(geo).map(|g| &g.geometry),
                Some(Geometry::Point { .. })
            )
        };
        let mut items: Vec<Item> = vec![];
        for item in selection {
            let taken = match *item {
                SketchItem::Edge { geo } if geo.0 >= 0 => {
                    whole.push(geo);
                    true
                }
                SketchItem::Point { geo, .. } if geo.0 >= 0 && own_point(geo) => {
                    whole.push(geo);
                    true
                }
                // a curve's own point; a copy takes the curve whole
                SketchItem::Point { geo, pos } if geo.0 >= 0 => {
                    let curve = cad_sketch::control_points::pole_of(&model.state, geo)
                        .map_or(geo, |(c, _)| c);
                    if copy {
                        whole.push(curve);
                    } else {
                        points.push(GeoRef { geo, pos });
                    }
                    true
                }
                _ => false,
            };
            if taken && let Some(i) = item_of(truth, item) {
                items.push(i);
            }
        }
        whole.sort();
        whole.dedup();
        points.retain(|r| !whole.contains(&r.geo));
        let middle =
            space::middle(&model, &whole, &points).ok_or(words::SELECT_CURVES_OR_POINTS_OF_THE)?;
        let shapes = truth
            .space
            .as_deref()
            .map(|s| s.geometry.as_slice())
            .unwrap_or_default();
        let arc = |g: GeoId| {
            matches!(
                usize::try_from(g.0).ok().and_then(|i| shapes.get(i)),
                Some(SpaceShape::Arc { .. } | SpaceShape::WholeCircle { .. })
            )
        };
        let arcs = whole.iter().any(|g| arc(*g)) || points.iter().any(|r| arc(r.geo));
        let mut m = Self {
            how,
            copy,
            before: truth.clone(),
            whole,
            points,
            items,
            choice,
            plane,
            centre: DVec3::from_array(middle),
            axes: Gizmo::WORLD,
            values: Values::default(),
            start: Values::default(),
            axis: 2,
            uniform: true,
            arcs,
            placing: false,
            landing: None,
            field: Field::Angle,
            entry: None,
            amount: if how == How::Scale { 1.0 } else { 0.0 },
        };
        m.field = m.first_field();
        m.set_choice(choice);
        Ok(m)
    }

    /// Where it stands and which way its axes go, chosen again: what is
    /// shown stays where it is (the shift taking up the pivot's move), the
    /// gizmo going to the new pivot, the values read along the new axes.
    pub fn set_choice(&mut self, choice: Choice) {
        let now = self.transform();
        self.choice = choice;
        if let Some(c) = choice.centre(&self.items) {
            let d = self.centre - c;
            let kept = d - DVec3::from_array(now.linear(d.to_array()));
            self.values.shift += kept;
            self.start.shift += kept;
            self.centre = c;
        }
        self.axes = choice.axes(&self.items, self.plane);
        self.placing = false;
        self.landing = None;
    }

    /// The pivot placed with V where a click landed (`normal`, the face's
    /// there), which stands in for Bbox, Median and Active until Alt+V.
    pub fn place_pivot(&mut self, at: DVec3, normal: Option<DVec3>) {
        let mut c = self.choice;
        c.placed = Some(Placed { at, normal });
        self.set_choice(c);
    }

    /// Its name, in the panel and the part's Undo.
    pub fn title(&self) -> &'static str {
        self.name().text()
    }

    /// Its name, as a message.
    pub fn name(&self) -> cad_words::Msg {
        match (self.copy, self.how) {
            (true, _) => words::DUPLICATE_CURVES,
            (false, How::Move) => words::MOVE_CURVES,
            (false, How::Rotate) => words::ROTATE_CURVES,
            (false, How::Scale) => words::SCALE_CURVES,
        }
    }

    /// The sketch's Move, Rotate, Scale and Copy Entities' icons: the
    /// Curves are a sketch's curves.
    pub fn icon(&self) -> &'static str {
        match (self.copy, self.how) {
            (true, _) => "sketch-copy",
            (false, How::Move) => "sketch-move",
            (false, How::Rotate) => "sketch-rotate",
            (false, How::Scale) => "sketch-scale",
        }
    }

    /// Its card's values, in the order Tab goes through them.
    pub fn fields(&self) -> Vec<Field> {
        match self.how {
            How::Rotate => vec![Field::Angle],
            How::Scale if self.uniform => vec![Field::Scale],
            How::Move | How::Scale => (0..3).map(Field::Axis).collect(),
        }
    }

    /// Where a value typed with no field open goes: along the last handle
    /// dragged.
    pub fn first_field(&self) -> Field {
        match self.how {
            How::Rotate => Field::Angle,
            How::Scale if self.uniform => Field::Scale,
            How::Move | How::Scale => Field::Axis(self.axis),
        }
    }

    /// The one after `f`, as Tab goes.
    pub fn next_field(&self, f: Field) -> Field {
        let all = self.fields();
        let i = all.iter().position(|x| *x == f).map_or(0, |i| i + 1);
        all[i % all.len()]
    }

    /// What field `f` holds.
    pub fn field_kind(&self, f: Field) -> Kind {
        match (self.how, f) {
            (How::Rotate, _) | (_, Field::Angle) => Kind::Angle,
            (How::Scale, _) | (_, Field::Scale) => Kind::Number,
            (How::Move, _) => Kind::Length,
        }
    }

    /// What field `f` says now: the distance moved along its axis, the
    /// factor along it, the angle.
    pub fn value_of(&self, f: Field) -> f64 {
        match (self.how, f) {
            (How::Move, Field::Axis(k)) => self.values.shift.dot(self.axes[k.min(2)]),
            (How::Scale, Field::Axis(k)) => self.values.scale[k.min(2)],
            (_, Field::Scale) => self.values.scale.x,
            _ => self.amount,
        }
    }

    /// The label beside field `f`.
    pub fn label_of(&self, f: Field) -> String {
        match f {
            Field::Axis(k) => axis_name(k).into(),
            Field::Angle => words::ANGLE.text().into(),
            Field::Scale => words::SCALE.text().into(),
        }
    }

    /// The transform as things stand.
    pub fn transform(&self) -> SpaceTransform {
        let (axis, angle) = self.values.turn.to_axis_angle();
        let k = self.values.scale;
        let even = (k.x - k.y).abs() < 1e-12 && (k.x - k.z).abs() < 1e-12;
        SpaceTransform {
            about: self.centre.to_array(),
            axis: axis.to_array(),
            angle,
            factor: if even { k.x } else { 1.0 },
            stretch: if even { [1.0; 3] } else { k.to_array() },
            frame: self.axes.map(|a| a.to_array()),
            shift: self.values.shift.to_array(),
        }
    }

    /// Whether it changes nothing yet.
    pub fn still(&self) -> bool {
        self.transform().still()
    }

    /// The batch that makes it so, and for Duplicate what it copied.
    pub fn ops(&self) -> (Vec<SketchOp>, Option<Clip>) {
        let model = SketchModel::new(self.before.clone());
        let t = self.transform();
        if self.copy {
            return match space::copy_ops(&model, &self.whole, &t) {
                Some((clip, ops)) => (ops, Some(clip)),
                None => (vec![], None),
            };
        }
        (
            space::change_ops(&model, &self.whole, &self.points, &t),
            None,
        )
    }

    /// The Curves as it leaves them, before the engine solves them.
    pub fn preview(&self) -> Option<SketchState> {
        let (ops, _) = self.ops();
        space::applied(&self.before, &ops)
    }

    /// Its gizmo: the arrows, squares and centre to move, the rings to turn,
    /// the scale circle to scale, at the pivot where it has gone, along the
    /// orientation's axes.
    pub fn gizmo(&self) -> Gizmo {
        let at = self.centre + self.values.shift;
        match self.how {
            How::Move => Gizmo::translate(at, self.axes),
            How::Rotate => Gizmo::rotate(at, self.axes, [true; 3]),
            How::Scale => Gizmo::scaling(at, self.axes),
        }
    }

    /// A handle taken: the drag goes from the values now, and a value typed
    /// then goes along or about its axis.
    pub fn grab(&mut self, handle: Handle) {
        self.start = self.values;
        self.entry = None;
        if let Some(i) = handle.axis() {
            self.axis = i;
            self.field = self.first_field();
        }
    }

    /// A drag of `handle` moved by `motion`, rounded to `step` (mm) and
    /// `turn_step` (degrees), 0 as dragged.
    pub fn dragged(&mut self, handle: Handle, motion: Motion, step: f64, turn_step: f64) {
        match (handle, motion) {
            (Handle::Arrow(i), Motion::Shift(by)) => {
                let a = self.axes[i];
                let along = gizmo::snap(by.dot(a), step);
                self.values.shift = self.start.shift + a * along;
                self.amount = along;
            }
            (_, Motion::Shift(by)) => {
                let by: DVec3 = self
                    .axes
                    .iter()
                    .map(|a| *a * gizmo::snap(by.dot(*a), step))
                    .sum();
                self.values.shift = self.start.shift + by;
                self.amount = by.length();
            }
            (Handle::Ring(i), Motion::Turn(deg)) => {
                let deg = gizmo::snap(deg, turn_step);
                self.values.turn =
                    DQuat::from_axis_angle(self.axes[i], deg.to_radians()) * self.start.turn;
                self.amount = deg;
            }
            (_, Motion::Scale(k)) => {
                let k = if step > 0.0 {
                    gizmo::snap(k, 0.01).max(0.01)
                } else {
                    k.max(1e-3)
                };
                self.values.scale = self.start.scale * k;
                self.amount = k;
            }
            // along some axes alone (X, Y or Z pressed, or Shift and one): never flat or inside out
            (_, Motion::Stretch(k)) => {
                let k = k.map(|f| {
                    let f = if step > 0.0 { gizmo::snap(f, 0.01) } else { f };
                    f.max(0.01)
                });
                self.values.scale = self.start.scale * DVec3::from(k);
                self.amount = match handle {
                    Handle::Arrow(i) => k[i],
                    Handle::Plane(i) => k[(i + 1) % 3],
                    _ => k[0],
                };
            }
            _ => {}
        }
    }

    /// `value` typed into field `f`: Move's distance along its axis, Scale's
    /// factor (along its axis), or Rotate's angle about the axis chosen,
    /// which replaces the last turn dragged.
    pub fn typed(&mut self, f: Field, value: f64) -> Result<(), cad_words::Text> {
        match (self.how, f) {
            (How::Move, Field::Axis(k)) => {
                let a = self.axes[k.min(2)];
                self.values.shift += a * (value - self.values.shift.dot(a));
            }
            (How::Rotate, _) => {
                self.values.turn = DQuat::from_axis_angle(self.axes[self.axis], value.to_radians())
                    * self.start.turn;
            }
            (How::Scale, f) => {
                // 0 along an axis flattens what is scaled onto the plane
                // through the pivot square to it: X, 0, a right-click; never all of it
                // to a point, nor inside out
                if value < 0.0 {
                    return Err(words::A_SCALE_IS_0_OR_MORE.into());
                }
                let mut k = self.values.scale;
                match f {
                    Field::Axis(i) => k[i.min(2)] = value,
                    _ => k = DVec3::splat(value),
                }
                if k.max_element() <= 0.0 || (value <= 0.0 && !matches!(f, Field::Axis(_))) {
                    return Err(words::_0_FLATTENS_ALONG_ONE_AXIS_PRESS.into());
                }
                let even = (k.x - k.y).abs() < 1e-12 && (k.x - k.z).abs() < 1e-12;
                if self.arcs && !even {
                    return Err(words::AN_ARC_OR_A_CIRCLE_SCALES.into());
                }
                self.values.scale = k;
            }
            _ => return Err(words::MOVE_TAKES_A_DISTANCE_ALONG_X.into()),
        }
        self.amount = value;
        Ok(())
    }

    /// A key drives the gizmo along axis `i` (X, Y or Z): a value typed next
    /// goes along it, or about it.
    pub fn type_along(&mut self, i: usize) {
        self.axis = i.min(2);
        self.entry = None;
        self.field = self.first_field();
    }

    /// Rotate about the orientation's axis `axis`: the last turn made about
    /// it instead.
    pub fn set_axis(&mut self, axis: usize) {
        self.axis = axis.min(2);
        if self.how == How::Rotate {
            self.values.turn =
                DQuat::from_axis_angle(self.axes[self.axis], self.amount.to_radians())
                    * self.start.turn;
        }
    }

    /// Scale the same every way, or X, Y and Z apart; made uniform, by its
    /// X's factor.
    pub fn set_uniform(&mut self, on: bool) {
        self.uniform = on;
        self.entry = None;
        if on {
            self.values.scale = DVec3::splat(self.values.scale.x);
        }
        self.field = self.first_field();
    }

    /// The selection the Curves' editor keeps after OK: what moved, or the
    /// copies once made (`AfterApply::Paste` selects those).
    pub fn kept_selection(&self) -> Vec<SketchItem> {
        self.whole
            .iter()
            .map(|geo| SketchItem::Edge { geo: *geo })
            .chain(self.points.iter().map(|r| SketchItem::Point {
                geo: r.geo,
                pos: if r.pos == PointPos::None {
                    PointPos::Start
                } else {
                    r.pos
                },
            }))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{GeometryItem, Space, SpaceShape};

    /// One line of the Curves along X, from the origin.
    fn curves() -> SketchState {
        let shape = SpaceShape::Line {
            start: [0.0; 3],
            end: [10.0, 0.0, 0.0],
        };
        SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: shape.top(),
                construction: false,
            }],
            space: Some(Box::new(Space {
                geometry: vec![shape],
                ..Default::default()
            })),
            ..Default::default()
        }
    }

    fn line_of(s: &SketchState) -> ([f64; 3], [f64; 3]) {
        match &s.space.as_ref().unwrap().geometry[0] {
            SpaceShape::Line { start, end } => (*start, *end),
            other => panic!("{other:?}"),
        }
    }

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
    }

    #[test]
    fn a_ring_turns_them_about_their_middle_and_a_value_typed_replaces_the_drag() {
        let edge = [SketchItem::Edge { geo: GeoId(0) }];
        let mut m = CurvesMove::begin(
            How::Rotate,
            false,
            &curves(),
            &edge,
            Choice::default(),
            None,
        )
        .unwrap();
        assert_eq!(m.centre, DVec3::new(5.0, 0.0, 0.0));
        assert!(m.still());
        m.grab(Handle::Ring(2));
        m.dragged(Handle::Ring(2), Motion::Turn(44.6), 0.0, 1.0);
        assert_eq!(m.amount, 45.0);
        m.typed(Field::Angle, 90.0).unwrap();
        let (a, b) = line_of(&m.preview().unwrap());
        assert!(
            near(a, [5.0, -5.0, 0.0]) && near(b, [5.0, 5.0, 0.0]),
            "{a:?} {b:?}"
        );
        assert_eq!(m.title(), "Rotate Curves");
    }

    #[test]
    fn an_arrow_moves_them_along_it_and_the_scale_circle_scales_them() {
        let edge = [SketchItem::Edge { geo: GeoId(0) }];
        let mut m =
            CurvesMove::begin(How::Move, false, &curves(), &edge, Choice::default(), None).unwrap();
        m.grab(Handle::Arrow(2));
        m.dragged(
            Handle::Arrow(2),
            Motion::Shift(DVec3::new(1.0, 2.0, 7.2)),
            0.5,
            1.0,
        );
        assert_eq!(m.values.shift, DVec3::new(0.0, 0.0, 7.0));
        assert_eq!(m.gizmo().centre, DVec3::new(5.0, 0.0, 7.0));
        let (a, _) = line_of(&m.preview().unwrap());
        assert!(near(a, [0.0, 0.0, 7.0]));

        let mut m = CurvesMove::begin(How::Scale, false, &curves(), &edge, Choice::default(), None)
            .unwrap();
        m.grab(Handle::Scale);
        m.dragged(Handle::Scale, Motion::Scale(2.003), 0.5, 1.0);
        let (a, b) = line_of(&m.preview().unwrap());
        assert!(near(a, [-5.0, 0.0, 0.0]) && near(b, [15.0, 0.0, 0.0]));
        assert!(m.typed(Field::Scale, 0.0).is_err());
        assert!(m.typed(Field::Scale, -1.0).is_err());
    }

    fn arc() -> SketchState {
        let shape = SpaceShape::Arc {
            start: [1.0, 0.0, 0.0],
            center: [0.0; 3],
            end: [0.0, 1.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: shape.top(),
                construction: false,
            }],
            space: Some(Box::new(Space {
                geometry: vec![shape],
                ..Default::default()
            })),
            ..Default::default()
        }
    }

    #[test]
    fn a_pivot_chosen_mid_way_leaves_them_where_they_are_shown() {
        let edge = [SketchItem::Edge { geo: GeoId(0) }];
        let mut m = CurvesMove::begin(
            How::Rotate,
            false,
            &curves(),
            &edge,
            Choice::default(),
            None,
        )
        .unwrap();
        m.typed(Field::Angle, 90.0).unwrap();
        let shown = line_of(&m.preview().unwrap());
        let mut c = m.choice;
        c.placed = Some(Placed {
            at: DVec3::ZERO,
            normal: None,
        });
        m.set_choice(c);
        let (a, b) = line_of(&m.preview().unwrap());
        assert!(near(a, shown.0) && near(b, shown.1), "{a:?} {b:?}");
        // the gizmo where the pivot went: the line's start, turned with it
        assert!((m.gizmo().centre - DVec3::new(5.0, -5.0, 0.0)).length() < 1e-9);
        // a quarter more about it now
        m.grab(Handle::Ring(2));
        m.dragged(Handle::Ring(2), Motion::Turn(90.0), 0.0, 1.0);
        let (a, b) = line_of(&m.preview().unwrap());
        assert!(
            near(a, [5.0, -5.0, 0.0]) && near(b, [-5.0, -5.0, 0.0]),
            "{a:?} {b:?}"
        );
    }

    #[test]
    fn normal_takes_the_curves_way_and_x_y_z_go_along_it() {
        let edge = [SketchItem::Edge { geo: GeoId(0) }];
        let choice = Choice {
            orientation: crate::transform_frame::Orientation::Normal,
            ..Default::default()
        };
        let mut m = CurvesMove::begin(How::Move, false, &curves(), &edge, choice, None).unwrap();
        // a line's Z is along it
        assert!((m.axes[2] - DVec3::X).length() < 1e-12);
        assert_eq!(m.fields(), [Field::Axis(0), Field::Axis(1), Field::Axis(2)]);
        assert_eq!(m.next_field(Field::Axis(2)), Field::Axis(0));
        m.typed(Field::Axis(2), 3.0).unwrap();
        let (a, _) = line_of(&m.preview().unwrap());
        assert!(near(a, [3.0, 0.0, 0.0]), "{a:?}");
        assert!((m.value_of(Field::Axis(2)) - 3.0).abs() < 1e-12);
        // World again: the same move read along the part's X
        let mut c = m.choice;
        c.orientation = crate::transform_frame::Orientation::World;
        m.set_choice(c);
        assert!((m.value_of(Field::Axis(0)) - 3.0).abs() < 1e-12);
    }

    #[test]
    fn scale_goes_x_y_and_z_apart_but_an_arc_the_same_every_way() {
        let edge = [SketchItem::Edge { geo: GeoId(0) }];
        let mut m = CurvesMove::begin(How::Scale, false, &curves(), &edge, Choice::default(), None)
            .unwrap();
        assert_eq!(m.fields(), [Field::Scale]);
        m.set_uniform(false);
        m.typed(Field::Axis(0), 2.0).unwrap();
        m.typed(Field::Axis(1), 3.0).unwrap();
        let (a, b) = line_of(&m.preview().unwrap());
        assert!(near(a, [-5.0, 0.0, 0.0]) && near(b, [15.0, 0.0, 0.0]));
        assert!(m.transform().uneven());
        // Uniform again: X's factor every way
        m.set_uniform(true);
        assert_eq!(m.values.scale, DVec3::splat(2.0));

        let mut m =
            CurvesMove::begin(How::Scale, false, &arc(), &edge, Choice::default(), None).unwrap();
        assert!(m.arcs);
        m.set_uniform(false);
        assert!(m.typed(Field::Axis(0), 2.0).is_err());
        m.typed(Field::Axis(0), 1.0).unwrap();
        // an arc's Normal is its plane's
        let mut c = m.choice;
        c.orientation = crate::transform_frame::Orientation::Normal;
        m.set_choice(c);
        assert!((m.axes[2] - DVec3::Z).length() < 1e-12);
    }

    #[test]
    fn duplicate_moves_a_copy_and_leaves_the_curve() {
        let edge = [SketchItem::Edge { geo: GeoId(0) }];
        let mut m =
            CurvesMove::begin(How::Move, true, &curves(), &edge, Choice::default(), None).unwrap();
        m.typed(Field::Axis(2), 20.0).unwrap();
        let (ops, clip) = m.ops();
        assert!(clip.is_some());
        assert!(ops.iter().any(|o| matches!(o, SketchOp::AddSpace { .. })));
        let after = m.preview().unwrap();
        assert_eq!(after.geometry.len(), 2);
        assert_eq!(m.title(), "Duplicate Curves");
        assert!(
            CurvesMove::begin(How::Move, false, &curves(), &[], Choice::default(), None).is_err()
        );
    }
}
