//! Move/Copy Bodies while it runs (Move/Copy
//! Body): how it moves, one way at a time, and its copies. GPUI-free. It
//! is on its contract (`cad_tools::MOVE_BODIES`):
//! its boxes, what a click goes into, Tab and its panel are the frame's,
//! and `tool_bind` carries its boxes into these fields; this is what the
//! fields mean, where it moves and its gizmo's drag.
//!
//! - Translate: ΔX ΔY ΔZ, ΔX the tool's value (typed first).
//! - Along: a distance (the tool's value) along an edge, a sketch's
//!   line, an axis, or a plane's or flat face's normal.
//! - Point to point: from one point to another (vertices, points, the
//!   origin), From's box, then To's.
//! - Rotate: an angle (the tool's value) about the part's X, Y or Z
//!   through the origin or a picked point, or about a picked edge, line,
//!   axis or round face.
//!
//! It builds nothing while it runs: the app draws the
//! bodies' meshes moved by the transform the values say (`placement`,
//! `move_preview`), at once, and the kernel builds once, on OK. What a
//! way's references are (an edge's line, a point) the engine says once
//! each is picked (`shape.locate`, `places`), so the preview goes by the
//! very lines the build will. The shared transform gizmo moves it, which
//! its contract's values invoke (`Handle::Transform`; `gizmo`, `drag`):
//! Translate's arrows, plane squares and centre, Along's one arrow,
//! Rotate's rings about the pivot; Point to point has none.
//!
//! Orientation and Pivot: ΔX ΔY ΔZ and
//! Rotate's X, Y, Z go along the part's axes or a plane picked's
//! (`frame`), and Rotate turns through the pivot among the bodies (Bbox,
//! Median, Active, or the origin as before) unless a point is picked. The
//! app works out the axes and the pivot's point each frame
//! (`move_preview::sync`: `axes`, `pivot_at`), the engine the same from
//! exact boxes.
//!
//! Copy: how many, each moved again from the one before. Each way keeps
//! its own values while another is shown, and only the shown one's go in the spec; a reference's box
//! goes with its way, as every tool's do. An older part's Move/Copy
//! (before `how`) translated, then turned about an axis: it opens as
//! Translate with that turn kept (`turn_after`, its axis in a box of its
//! own) until its switch drops it.

use crate::feature_edit::FeatureTool;
use crate::feature_ops::{Field, Op};
use crate::tool_words::{BodyMove, WorldAxis};
use cad_core::frame::Pivot;
use cad_core::units::Quantity;
use cad_protocol::methods::feature::ElementRef;
use cad_protocol::methods::shape::Place;
use cad_render::gizmo::{Gizmo, Handle, Motion, frame_along, snap};
use cad_sketch::tools::FieldKind;
use cad_words::ui::feature_move as words;
use glam::{DAffine3, DQuat, DVec3};

/// The ways it moves, in the panel's order.
pub const WAYS: [BodyMove; 4] = [
    BodyMove::Translate,
    BodyMove::Along,
    BodyMove::PointToPoint,
    BodyMove::Rotate,
];

/// How the app names a way (`feature.option {"how": ...}`), as the
/// protocol does.
pub fn word(how: BodyMove) -> &'static str {
    match how {
        BodyMove::Translate => "translate",
        BodyMove::Along => "along",
        BodyMove::PointToPoint => "point_to_point",
        BodyMove::Rotate => "rotate",
    }
}

pub fn parse_how(word: &str) -> Option<BodyMove> {
    WAYS.into_iter().find(|w| self::word(*w) == word)
}

/// Where Rotate turns among its bodies (Pivot), or the origin, as a Move/Copy made before it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BodyPivot {
    #[default]
    Bbox,
    Median,
    Active,
    Origin,
}

impl BodyPivot {
    pub const ALL: [BodyPivot; 4] = [
        BodyPivot::Bbox,
        BodyPivot::Median,
        BodyPivot::Active,
        BodyPivot::Origin,
    ];

    /// As its contract's choice.
    pub fn word(self) -> &'static str {
        match self {
            BodyPivot::Bbox => "bbox",
            BodyPivot::Median => "median",
            BodyPivot::Active => "active",
            BodyPivot::Origin => "origin",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.word() == word)
    }
}

/// The point `pivot` stands at among `boxes` (each body's, in the order
/// picked, the last the active one): the engine's own
/// (`cad_core::frame::Pivot::among`), from the meshes the view has.
/// `None` with no box.
pub fn pivot_among(pivot: BodyPivot, boxes: &[(DVec3, DVec3)]) -> Option<DVec3> {
    let among = match pivot {
        BodyPivot::Bbox => Pivot::Bbox,
        BodyPivot::Median => Pivot::Median,
        BodyPivot::Active => Pivot::Active,
        BodyPivot::Origin => return boxes.last().map(|_| DVec3::ZERO),
    };
    let boxes: Vec<([f64; 3], [f64; 3])> = boxes
        .iter()
        .map(|(lo, hi)| (lo.to_array(), hi.to_array()))
        .collect();
    among.among(&boxes).map(DVec3::from_array)
}

/// What a Move/Copy holds beyond its bodies.
#[derive(Clone, Debug, PartialEq)]
pub struct Moving {
    pub how: BodyMove,
    /// Translate: ΔX ΔY ΔZ, mm. ΔX is the tool's value while Translate
    /// shows; this keeps it while another way does.
    pub delta: [f64; 3],
    /// Along: what along, and how far (the tool's value while it shows).
    pub along: Option<ElementRef>,
    pub distance: f64,
    /// Point to point.
    pub from: Option<ElementRef>,
    pub to: Option<ElementRef>,
    /// Rotate: about the part's X, Y or Z (`None`: about `axis`, picked),
    /// through `centre` (the origin when none).
    pub about: Option<WorldAxis>,
    pub axis: Option<ElementRef>,
    pub centre: Option<ElementRef>,
    /// Rotate's angle, degrees (the tool's value while it shows); an older
    /// part's turn after its translate.
    pub angle: f64,
    /// An older part's Move/Copy: Translate, then a turn of `angle` about
    /// `axis`.
    pub turn_after: bool,
    pub copy: bool,
    pub count: u32,
    /// Orientation Plane: Translate's and Rotate's X, Y and Z go along the
    /// plane `frame`'s (none: the Top Plane's); off, the part's.
    pub on_plane: bool,
    pub frame: Option<ElementRef>,
    /// Where Rotate turns, with no point picked.
    pub pivot: BodyPivot,
    /// The axes the orientation says, as the app works them out each frame
    /// (`move_preview::sync`): X, Y and Z, unit, square to each other.
    pub axes: [DVec3; 3],
    /// The pivot's point among the bodies, worked out with `axes`; `None`
    /// until their meshes are cut.
    pub pivot_at: Option<DVec3>,
    /// Rotate about the line from its first point to its second (Freestyle
    /// Rotate's clicks): `about` is `None` while it is.
    pub line: Option<[DVec3; 2]>,
    /// Where its references are, as the engine said (`shape.locate`).
    pub places: Vec<(ElementRef, Place)>,
    /// Asked of the engine, not answered yet.
    pub asked: Vec<ElementRef>,
}

impl Default for Moving {
    fn default() -> Self {
        Self {
            how: BodyMove::Translate,
            delta: [0.0; 3],
            along: None,
            distance: 0.0,
            from: None,
            to: None,
            about: Some(WorldAxis::Z),
            axis: None,
            centre: None,
            angle: 0.0,
            turn_after: false,
            copy: false,
            count: 1,
            on_plane: false,
            frame: None,
            pivot: BodyPivot::Bbox,
            axes: Gizmo::WORLD,
            pivot_at: None,
            line: None,
            places: vec![],
            asked: vec![],
        }
    }
}

/// The main value of `how` as kept while another way shows.
pub(crate) fn kept(m: &Moving, how: BodyMove) -> f64 {
    match how {
        BodyMove::Translate => m.delta[0],
        BodyMove::Along => m.distance,
        BodyMove::Rotate => m.angle,
        BodyMove::PointToPoint => 0.0,
    }
}

fn keep(m: &mut Moving, how: BodyMove, value: f64) {
    match how {
        BodyMove::Translate => m.delta[0] = value,
        BodyMove::Along => m.distance = value,
        BodyMove::Rotate => m.angle = value,
        BodyMove::PointToPoint => {}
    }
}

/// Another way of moving: the tool's value (`main`) goes back to the way
/// it was, and the new way's comes out.
pub fn set_how(main: &mut f64, m: &mut Moving, how: BodyMove) {
    if m.how != how {
        keep(m, m.how, *main);
        m.how = how;
        *main = kept(m, how);
        // Rotate's angle typed first goes about Z, unless it had an axis
        if how == BodyMove::Rotate && m.about.is_none() && m.axis.is_none() {
            m.about = Some(WorldAxis::Z);
        }
    }
}

/// Rotate about X, Y, Z (`Some`) or a picked axis (`None`).
pub fn set_about(m: &mut Moving, about: Option<WorldAxis>) {
    if m.about != about {
        m.about = about;
    }
}

/// Waiting for a reference its way goes by (the bodies are the body
/// op's to wait for; what to click, its contract's prompts): nothing to
/// build until it has it.
pub fn waiting(m: &Moving) -> bool {
    match m.how {
        BodyMove::Along => m.along.is_none(),
        BodyMove::PointToPoint => m.from.is_none() || m.to.is_none(),
        BodyMove::Rotate => m.about.is_none() && m.axis.is_none(),
        // an older part's turn after it, its axis taken out
        BodyMove::Translate => m.turn_after && m.axis.is_none(),
    }
}

/// Values that move nothing: nothing to build until one is typed. A copy
/// moved nothing is a copy in place, built as it is (a body duplicated
/// with no new tool).
pub fn moves_nothing(tool: &FeatureTool, m: &Moving) -> bool {
    if m.copy {
        return false;
    }
    let small = |v: f64| v.abs() < 1e-9;
    match m.how {
        BodyMove::Translate => {
            small(tool.value)
                && small(m.delta[1])
                && small(m.delta[2])
                && !(m.turn_after && !small(m.angle))
        }
        BodyMove::Along | BodyMove::Rotate => small(tool.value),
        // two points the same: the kernel says so
        BodyMove::PointToPoint => false,
    }
}

/// What to type, while it moves nothing.
pub fn zero_message(m: &Moving) -> Option<cad_words::Msg> {
    match m.how {
        BodyMove::Translate => Some(words::TYPE_HOW_FAR_IT_MOVES_X),
        BodyMove::Along => Some(words::TYPE_HOW_FAR_ALONG_IT_MOVES),
        BodyMove::Rotate => Some(words::TYPE_THE_ANGLE_IT_TURNS_OR),
        BodyMove::PointToPoint => None,
    }
}

/// Whether the tool's main value means anything (Point to point has
/// none: its points say how far).
pub fn has_main(m: &Moving) -> bool {
    m.how != BodyMove::PointToPoint
}

/// The values it shows and takes typed, the tool's main value first
/// (Point to point has none: its first is not shown).
pub fn fields(tool: &FeatureTool, m: &Moving) -> Vec<Field> {
    let length = |label, value, path| Field {
        label,
        value,
        kind: FieldKind::Length,
        whole: false,
        path,
    };
    // (each by its contract's param id, as its call binds it)
    let angle = |label, value, path| Field {
        label,
        value,
        kind: FieldKind::Angle,
        whole: false,
        path: Some(path),
    };
    let mut out = match m.how {
        BodyMove::Translate => {
            let mut v = vec![
                length("ΔX", tool.value, Some("dx")),
                length("ΔY", m.delta[1], Some("dy")),
                length("ΔZ", m.delta[2], Some("dz")),
            ];
            if m.turn_after {
                v.push(angle(words::THEN_TURNS.text(), m.angle, "turn"));
            }
            v
        }
        BodyMove::Along => vec![length(words::DISTANCE.text(), tool.value, Some("distance"))],
        BodyMove::PointToPoint => vec![length("", 0.0, None)],
        BodyMove::Rotate => {
            let mut v = vec![angle(words::ANGLE.text(), tool.value, "angle")];
            if let Some(line) = m.line {
                v.extend(line_fields(line));
            }
            v
        }
    };
    out.push(Field {
        label: words::COPIES.text(),
        value: m.count as f64,
        kind: FieldKind::Length,
        whole: true,
        path: Some("count"),
    });
    out
}

/// The value along the gizmo's axis `i` a digit typed goes to while a key
/// drives the gizmo along it (X, Y or Z): Translate's
/// ΔX, ΔY or ΔZ, Scale's X, Y or Z apart; `None`, the main value.
pub fn axis_path(tool: &FeatureTool, i: usize) -> Option<&'static str> {
    let b = tool.op.as_ref()?.bodies()?;
    match b.kind {
        crate::feature_ops::OpKind::Scale if !b.scaling.uniform => ["x", "y", "z"].get(i).copied(),
        crate::feature_ops::OpKind::MoveBodies if b.moving.how == BodyMove::Translate => {
            ["dx", "dy", "dz"].get(i).copied()
        }
        _ => None,
    }
}

/// A line's two points as fields, From X to To Z (Freestyle's), each by its contract's param id.
pub fn line_fields(line: [DVec3; 2]) -> Vec<Field> {
    LINE_FIELDS
        .iter()
        .map(|(label, id, k)| Field {
            label: label.text(),
            value: line[k / 3][k % 3],
            kind: FieldKind::Length,
            whole: false,
            path: Some(id),
        })
        .collect()
}

/// Each of a line's fields: its label, its param's id, which coordinate.
pub const LINE_FIELDS: [(cad_words::Msg, &str, usize); 6] = [
    (words::FROM_X, "from_x", 0),
    (words::FROM_Y, "from_y", 1),
    (words::FROM_Z, "from_z", 2),
    (words::TO_X, "to_x", 3),
    (words::TO_Y, "to_y", 4),
    (words::TO_Z, "to_z", 5),
];

/// Line `line`'s coordinate named by its field's label or its param's id
/// set to `value`; whether that was one of them.
pub fn set_line(line: &mut [DVec3; 2], name: &str, value: f64) -> bool {
    let Some((_, _, k)) = LINE_FIELDS
        .iter()
        .find(|(l, id, _)| *l == name || *id == name)
    else {
        return false;
    };
    line[k / 3][k % 3] = value;
    true
}

/// A line's coordinate by its param's id.
pub fn line_value(line: &[DVec3; 2], id: &str) -> Option<f64> {
    LINE_FIELDS
        .iter()
        .find(|(_, i, _)| *i == id)
        .map(|(_, _, k)| line[k / 3][k % 3])
}

/// A typed value for one of its fields beyond the main one, by its
/// param's id (`Field::path`).
pub fn set_field(m: &mut Moving, id: &str, value: f64) -> Result<(), cad_words::Text> {
    if let Some(line) = m.line.as_mut()
        && set_line(line, id, value)
    {
        return Ok(());
    }
    match id {
        "dy" => m.delta[1] = value,
        "dz" => m.delta[2] = value,
        "turn" => m.angle = value,
        "count" => {
            let n = value.round();
            if n < 1.0 {
                return Err(words::_1_AT_LEAST.into());
            }
            m.count = n as u32;
        }
        _ => return Err(words::THAT_VALUE_IS_NOT_THE_TOOLS.into()),
    }
    Ok(())
}

// ------------------------------------------------------- where it moves

/// The references the way shown goes by.
fn refs_in_use(m: &Moving) -> Vec<&ElementRef> {
    let mut out = Vec::new();
    // the plane its axes go along: a face's normal is the engine's to say
    if m.on_plane && matches!(m.how, BodyMove::Translate | BodyMove::Rotate) {
        out.extend(m.frame.as_ref());
    }
    match m.how {
        BodyMove::Translate if m.turn_after => out.extend(m.axis.as_ref()),
        BodyMove::Translate => {}
        BodyMove::Along => out.extend(m.along.as_ref()),
        BodyMove::PointToPoint => out.extend(m.from.iter().chain(m.to.iter())),
        BodyMove::Rotate => match m.about {
            Some(_) => out.extend(m.centre.as_ref()),
            None => out.extend(m.axis.as_ref()),
        },
    }
    out
}

/// What to ask the engine where (`shape.locate`): the references in use
/// it has not said yet, and not asked already, but those that are `gone`. Marked asked.
pub fn to_locate(m: &mut Moving, gone: &[ElementRef]) -> Vec<ElementRef> {
    let want: Vec<ElementRef> = refs_in_use(m)
        .into_iter()
        .filter(|r| {
            !m.places.iter().any(|(k, _)| k == *r) && !m.asked.contains(r) && !gone.contains(r)
        })
        .cloned()
        .collect();
    m.asked.extend(want.iter().cloned());
    want
}

/// The engine said where `refs` are (`None`: nothing to keep, asked
/// again next time); one that is neither a line nor a point is kept with
/// why.
pub fn located(m: &mut Moving, refs: &[ElementRef], places: Option<&[Place]>) {
    m.asked.retain(|r| !refs.contains(r));
    let Some(places) = places else { return };
    for (r, p) in refs.iter().zip(places) {
        m.places.retain(|(k, _)| k != r);
        m.places.push((r.clone(), p.clone()));
    }
}

fn place<'a>(m: &'a Moving, r: &ElementRef) -> Option<&'a Place> {
    m.places.iter().find(|(k, _)| k == r).map(|(_, p)| p)
}

/// A reference's line (a point and a unit direction), as the engine
/// builds with it.
pub(crate) fn line_of(m: &Moving, r: &ElementRef) -> Option<(DVec3, DVec3)> {
    let l = place(m, r)?.line?;
    let d = DVec3::from_array(l.direction).try_normalize()?;
    Some((DVec3::from_array(l.point), d))
}

fn point_of(m: &Moving, r: &ElementRef) -> Option<DVec3> {
    place(m, r)?.point.map(DVec3::from_array)
}

/// Why a reference in use cannot be gone by: the engine's word, or what
/// it is not ("a point has no direction").
pub fn place_problem(m: &Moving) -> Option<cad_words::Text> {
    let lines = |r: &ElementRef| -> Option<cad_words::Text> {
        let p = place(m, r)?;
        p.line.is_none().then(|| {
            p.error
                .clone()
                .unwrap_or_else(|| words::THAT_HAS_NO_DIRECTION_PICK_AN.into())
        })
    };
    let points = |r: &ElementRef| -> Option<cad_words::Text> {
        let p = place(m, r)?;
        p.point.is_none().then(|| {
            p.error
                .clone()
                .unwrap_or_else(|| words::THAT_IS_NOT_A_POINT_PICK.into())
        })
    };
    match m.how {
        BodyMove::Along => m.along.as_ref().and_then(lines),
        BodyMove::PointToPoint => m
            .from
            .as_ref()
            .and_then(points)
            .or_else(|| m.to.as_ref().and_then(points)),
        BodyMove::Rotate if m.about.is_some() => m.centre.as_ref().and_then(points),
        BodyMove::Rotate => m.axis.as_ref().and_then(lines),
        BodyMove::Translate => None,
    }
}

/// A turn of `degrees` about the line through `point` along `dir`,
/// right-handed (the engine's `_turn`).
pub fn turn(point: DVec3, dir: DVec3, degrees: f64) -> DAffine3 {
    let r = DQuat::from_axis_angle(dir.normalize_or(DVec3::Z), degrees.to_radians());
    DAffine3::from_rotation_translation(r, point - r * point)
}

/// Which of the orientation's axes `a` is.
fn index(a: WorldAxis) -> usize {
    match a {
        WorldAxis::X => 0,
        WorldAxis::Y => 1,
        WorldAxis::Z => 2,
    }
}

const WORLD_AXES: [WorldAxis; 3] = [WorldAxis::X, WorldAxis::Y, WorldAxis::Z];

/// Where the `step`th move (or copy) puts a body, `main` the tool's
/// value: moved `step` times, as the engine's `_placement` does. `None`
/// while a reference it goes by is not placed yet.
pub fn placement(m: &Moving, main: f64, step: u32) -> Option<DAffine3> {
    let k = step as f64;
    match m.how {
        BodyMove::Translate => {
            let shift = DAffine3::from_translation(shift_of(m, main) * k);
            if m.turn_after && m.angle.abs() > 1e-12 {
                // an older part's: translated, then turned
                let (p, d) = line_of(m, m.axis.as_ref()?)?;
                return Some(turn(p, d, m.angle * k) * shift);
            }
            Some(shift)
        }
        BodyMove::Along => {
            let (_, d) = line_of(m, m.along.as_ref()?)?;
            Some(DAffine3::from_translation(d * main * k))
        }
        BodyMove::PointToPoint => {
            let from = point_of(m, m.from.as_ref()?)?;
            let to = point_of(m, m.to.as_ref()?)?;
            Some(DAffine3::from_translation((to - from) * k))
        }
        BodyMove::Rotate => {
            let (p, d) = pivot(m)?;
            Some(turn(p, d, main * k))
        }
    }
}

/// Translate's ΔX ΔY ΔZ (`main` the first) along the orientation's axes.
fn shift_of(m: &Moving, main: f64) -> DVec3 {
    m.axes[0] * main + m.axes[1] * m.delta[1] + m.axes[2] * m.delta[2]
}

/// A Rotate about X, Y or Z through its pivot (no point picked, not the
/// origin) as the line it turns about, from the pivot along the axis: how
/// it goes to the engine while it carries the Curves' curves, whose box its
/// pivot stands among with the bodies' and which the engine knows nothing
/// of. `None` for any other.
pub fn pivot_line(m: &Moving) -> Option<[DVec3; 2]> {
    let turns_at_pivot = m.how == BodyMove::Rotate
        && m.about.is_some()
        && m.centre.is_none()
        && m.line.is_none()
        && m.pivot != BodyPivot::Origin;
    let (p, d) = pivot(m).filter(|_| turns_at_pivot)?;
    Some([p, p + d])
}

/// Rotate's line: the orientation's X, Y or Z through the point picked,
/// else the pivot among the bodies, else the origin; or the axis picked.
fn pivot(m: &Moving) -> Option<(DVec3, DVec3)> {
    if let Some([a, b]) = m.line {
        return Some((a, (b - a).try_normalize()?));
    }
    match m.about {
        Some(a) => {
            let p = match (&m.centre, m.pivot) {
                (Some(r), _) => point_of(m, r)?,
                (None, BodyPivot::Origin) => DVec3::ZERO,
                (None, _) => m.pivot_at?,
            };
            Some((p, m.axes[index(a)]))
        }
        None => line_of(m, m.axis.as_ref()?),
    }
}

// ---------------------------------------------------------- the gizmo

/// The values a gizmo drag starts from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragStart {
    main: f64,
    delta: [f64; 3],
    about: Option<WorldAxis>,
}

/// The values put back to `start`: Esc while a key drives the gizmo.
pub fn restore(tool: &mut FeatureTool, start: &DragStart) {
    let Some(Op::Bodies(b)) = tool.op.as_mut() else {
        return;
    };
    let m = &mut b.moving;
    if m.about != start.about {
        set_about(m, start.about);
    }
    m.delta = start.delta;
    tool.value = start.main;
    tool.rebuild();
}

pub fn drag_start(tool: &FeatureTool) -> Option<DragStart> {
    let m = &tool.op.as_ref()?.bodies()?.moving;
    Some(DragStart {
        main: tool.value,
        delta: m.delta,
        about: m.about,
    })
}

/// Its gizmo, at `middle` (the bodies' middle) moved as
/// the values say: Translate's arrows, plane squares and centre; Along's
/// arrow on its direction; Rotate's rings about the pivot (X, Y and Z
/// through its point, or the one about the axis picked, round the
/// bodies); none for Point to point, or while what it goes by is not
/// placed yet.
pub fn gizmo(tool: &FeatureTool, middle: DVec3) -> Option<Gizmo> {
    let m = &tool.op.as_ref()?.bodies()?.moving;
    let main = tool.value;
    match m.how {
        BodyMove::Translate => Some(Gizmo::translate(middle + shift_of(m, main), m.axes)),
        BodyMove::Along => {
            let (_, d) = line_of(m, m.along.as_ref()?)?;
            Some(Gizmo::arrow(middle + d * main, d))
        }
        BodyMove::PointToPoint => None,
        BodyMove::Rotate => {
            let (p, d) = pivot(m)?;
            Some(match m.about {
                Some(_) => Gizmo::rotate(p, m.axes, [true; 3]),
                // on the axis, level with the bodies
                None => Gizmo::rotate(
                    p + d * (middle - p).dot(d),
                    frame_along(d),
                    [false, false, true],
                ),
            })
        }
    }
}

/// A drag of its gizmo: the values moved by `motion` from `start`, each
/// rounded to `step` (mm) or `turn_step` (degrees); 0, as dragged.
/// Dragging a ring of another axis turns about that one instead.
pub fn drag(
    tool: &mut FeatureTool,
    start: &DragStart,
    handle: Handle,
    motion: Motion,
    step: f64,
    turn_step: f64,
) {
    let Some(Op::Bodies(b)) = tool.op.as_mut() else {
        return;
    };
    let m = &mut b.moving;
    let mut main = tool.value;
    // what the drag sets is a value again, bound to nothing
    let mut unbound: Vec<&str> = Vec::new();
    match (m.how, motion) {
        (BodyMove::Translate, Motion::Shift(v)) => {
            // along the orientation's axes
            let v = DVec3::new(v.dot(m.axes[0]), v.dot(m.axes[1]), v.dot(m.axes[2]));
            let moves = |k: usize| match handle {
                Handle::Arrow(i) => k == i,
                Handle::Plane(i) => k != i,
                _ => true,
            };
            let mut d = [start.main, start.delta[1], start.delta[2]];
            for (k, value) in d.iter_mut().enumerate() {
                if moves(k) {
                    *value = snap(*value + v[k], step);
                    unbound.push(["dx", "dy", "dz"][k]);
                }
            }
            main = d[0];
            m.delta[1] = d[1];
            m.delta[2] = d[2];
        }
        (BodyMove::Along, Motion::Shift(v)) => {
            if let Some((_, d)) = m.along.as_ref().and_then(|r| line_of(m, r)) {
                main = snap(start.main + v.dot(d), step);
                unbound.push("distance");
            }
        }
        (BodyMove::Rotate, Motion::Turn(deg)) => {
            match (m.about, handle) {
                (Some(_), Handle::Ring(i)) => {
                    let axis = WORLD_AXES[i];
                    if start.about == Some(axis) {
                        main = snap(start.main + deg, turn_step);
                    } else {
                        set_about(m, Some(axis));
                        main = snap(deg, turn_step);
                    }
                }
                _ => main = snap(start.main + deg, turn_step),
            }
            unbound.push("angle");
        }
        _ => {}
    }
    // a value typed next is the one dragged, where it is one
    if let [path] = unbound[..] {
        tool.type_at = Some(path);
    }
    for path in unbound {
        tool.expressions.remove(path);
    }
    tool.value = main;
    // nothing builds (it previews itself); what it goes by is asked
    tool.rebuild();
}

/// What the value beside the pointer says while `handle` is dragged.
pub fn drag_label(tool: &FeatureTool, handle: Handle) -> Option<String> {
    let m = &tool.op.as_ref()?.bodies()?.moving;
    let d = [tool.value, m.delta[1], m.delta[2]];
    let u = tool.units;
    let named = |k: usize| {
        format!(
            "{} {}",
            ["ΔX", "ΔY", "ΔZ"][k],
            u.number(d[k], Quantity::Length)
        )
    };
    let unit = u.suffix(Quantity::Length);
    Some(match (m.how, handle) {
        (BodyMove::Translate, Handle::Arrow(i)) => format!("{} {unit}", named(i)),
        (BodyMove::Translate, Handle::Plane(i)) => {
            let (a, b) = ((i + 1) % 3, (i + 2) % 3);
            let (a, b) = (a.min(b), a.max(b));
            format!("{}  {} {unit}", named(a), named(b))
        }
        (BodyMove::Translate, _) => format!("{}  {}  {} {unit}", named(0), named(1), named(2)),
        (BodyMove::Along, _) => u.show(tool.value, Quantity::Length).to_string(),
        (BodyMove::Rotate, _) => u.show(tool.value, Quantity::Angle).to_string(),
        (BodyMove::PointToPoint, _) => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature_bodyops::BodyOp;
    use crate::feature_edit::{Request, Target};
    use crate::feature_ops::{Op, OpKind};
    use crate::tool_model::Toggled;
    use cad_core::document::DocumentState;
    use cad_core::ids::{DocId, ElementName, ObjectName};
    use cad_protocol::methods::feature::{FeatureResult, PickRef, ToolCall};
    use cad_render::gizmo::{Handle, Motion};
    use cad_tools::{Element, FaceFacts, FaceKind, Pick};
    use serde_json::json;

    fn r(o: &str, e: &str) -> ElementRef {
        ElementRef {
            object: o.into(),
            element: ElementName(e.into()),
        }
    }

    /// The tool without its boxes, as a new one starts.
    fn bare() -> FeatureTool {
        FeatureTool::start_op(
            OpKind::MoveBodies,
            ObjectName::from("Part"),
            Target::Op,
            0.0,
            DVec3::ZERO,
            DVec3::Z,
        )
    }

    /// Started with nothing selected, on its contract (as
    /// `start_body_op` starts it).
    fn start() -> FeatureTool {
        let mut t = bare();
        let o = crate::tool_bind::options_of(&t);
        t.contract = Some(crate::tool_model::OnContract::new(
            &cad_tools::MOVE_BODIES,
            &o,
        ));
        t
    }

    /// An edit opened on `call`, as the app opens one
    /// (`tool_bind::open_call`): its boxes what the call names.
    fn opened(call: &ToolCall) -> FeatureTool {
        let mut t = FeatureTool::edit_call(
            crate::feature_edit::ToolKind::Op(OpKind::MoveBodies),
            ObjectName::from("Part"),
            DVec3::ZERO,
            DVec3::Z,
            "Move".into(),
            "Body-Move/Copy1".into(),
        );
        let d = crate::app_state::OpenDocument::new(DocId(1), DocumentState::default());
        crate::tool_bind::open_call(&d, &mut t, call);
        t
    }

    /// Input `id`'s picks as references.
    fn refs(c: &ToolCall, id: &str) -> Vec<ElementRef> {
        c.input(id)
            .iter()
            .map(|p| ElementRef {
                object: p.object.clone(),
                element: p.element.clone(),
            })
            .collect()
    }

    fn one(c: &ToolCall, id: &str) -> Option<ElementRef> {
        refs(c, id).into_iter().next()
    }

    fn op(t: &mut FeatureTool) -> &mut BodyOp {
        match t.op.as_mut() {
            Some(Op::Bodies(b)) => b,
            _ => panic!("not a body op"),
        }
    }

    /// A click on `pick` in the view, routed as the app routes it
    /// (`AppState::contract_pick`): into the box that takes it, a face
    /// standing for its body there; what it did, `None` where no box
    /// takes it.
    fn click(t: &mut FeatureTool, pick: Pick) -> Option<Toggled> {
        let o = crate::tool_bind::options_of(t);
        let on = t.contract.as_mut()?;
        let active = on.active_now(&o)?.id;
        let routed = on.tool.route(&o, active, &pick.element).ok()?;
        let set = on.tool.input(&o, routed.input)?.set;
        let pick = crate::tool_model::taken_whole(pick, set)?;
        let done = on.toggle(&o, routed.input, pick);
        crate::tool_bind::sync(t);
        Some(done)
    }

    /// A flat face of body `name`.
    fn face_of(name: &str) -> Pick {
        Pick::new(
            Element::Face(FaceFacts::kind(FaceKind::Flat)),
            "Part",
            "Face1",
        )
        .on(name)
    }

    fn axis(name: &str) -> Pick {
        Pick::whole(Element::Axis, name)
    }

    fn vertex(e: &str) -> Pick {
        Pick::new(Element::Vertex, "Part", e)
    }

    fn edge(e: &str) -> Pick {
        Pick::new(Element::Edge(None), "Part", e)
    }

    /// `feature.option` as the panel sends it.
    fn option(t: &mut FeatureTool, args: serde_json::Value) {
        assert_eq!(crate::tool_bind::option(t, &args), Some(Ok(())));
    }

    fn way(t: &mut FeatureTool, how: BodyMove) {
        option(t, json!({ "how": word(how) }));
    }

    /// The box clicks go into.
    fn active(t: &FeatureTool) -> Option<&'static str> {
        let o = crate::tool_bind::options_of(t);
        t.contract.as_ref()?.active_now(&o).map(|i| i.id)
    }

    /// What it would build on OK, while nothing is built before: `None` while it waits or moves nothing.
    fn last_call(t: &mut FeatureTool) -> Option<ToolCall> {
        for q in t.take_requests() {
            match q {
                Request::Call { .. } => {
                    panic!("nothing builds before OK")
                }
                // still to answer
                Request::Locate { refs, .. } => t.locate(refs),
                _ => {}
            }
        }
        if t.waiting() || crate::feature_ops::builds_nothing(t) == Some(true) {
            return None;
        }
        crate::tool_bind::call_of(t)
    }

    /// The engine's answer to the places asked: lines and points as given.
    fn answer(t: &mut FeatureTool, given: &[(ElementRef, Place)]) {
        let asked: Vec<ElementRef> = t
            .take_requests()
            .into_iter()
            .flat_map(|q| match q {
                Request::Locate { refs, .. } => refs,
                _ => vec![],
            })
            .collect();
        let places: Vec<Place> = asked
            .iter()
            .map(|r| {
                given
                    .iter()
                    .find(|(k, _)| k == r)
                    .map(|(_, p)| p.clone())
                    .unwrap_or_default()
            })
            .collect();
        crate::feature_ops::located(t, &asked, Ok(places));
    }

    fn line(point: [f64; 3], direction: [f64; 3]) -> Place {
        Place {
            line: Some(cad_protocol::methods::shape::Line { point, direction }),
            ..Default::default()
        }
    }

    fn at(point: [f64; 3]) -> Place {
        Place {
            point: Some(point),
            ..Default::default()
        }
    }

    fn moving(t: &FeatureTool) -> &Moving {
        &t.op.as_ref().and_then(Op::bodies).unwrap().moving
    }

    /// A field clicked by its label, to type into.
    fn focus(t: &mut FeatureTool, label: &str) -> bool {
        let Some(i) = crate::feature_ops::fields(t)
            .iter()
            .position(|f| f.label == label)
        else {
            return false;
        };
        t.focus_field(i);
        true
    }

    fn labels(t: &FeatureTool) -> Vec<&'static str> {
        crate::feature_ops::fields(t)
            .iter()
            .map(|f| f.label)
            .collect()
    }

    /// Translate: the bodies, then ΔX typed (the tool's value), ΔY and ΔZ,
    /// each its param's field on the one panel; nothing builds, and no
    /// error shows, until something moves.
    #[test]
    fn translate_takes_x_y_z_typed() {
        let mut t = start();
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some(
                "Select the bodies to move. Select a face of each, or their rows in the Outliner."
            )
        );
        assert_eq!(click(&mut t, face_of("A")), Some(Toggled::In));
        t.rebuild();
        assert!(last_call(&mut t).is_none(), "nothing typed yet");
        assert!(t.error.is_none(), "no error before anything is typed");
        assert!(t.type_char('2') && t.type_char('5'));
        assert!(t.tab());
        assert!(focus(&mut t, "ΔZ"));
        assert!(t.type_char('-') && t.type_char('4'));
        assert!(t.tab());
        let c = last_call(&mut t).unwrap();
        assert_eq!(c.choice("how"), Some("translate"));
        assert_eq!(
            [c.param("dx"), c.param("dy"), c.param("dz")],
            [Some(25.0), Some(0.0), Some(-4.0)]
        );
        assert_eq!(one(&c, "turn_axis"), None);
        assert_eq!(refs(&c, "bodies"), [r("A", "")]);
        assert_eq!(labels(&t), ["ΔX", "ΔY", "ΔZ", "Copies"]);
        // ΔX shows with ΔY and ΔZ, not at the panel's top: no main value
        assert!(crate::feature_ops::main_in_sections(&t));
        for (id, k) in [("dx", 0), ("dy", 1), ("dz", 2)] {
            assert_eq!(crate::tool_bind::field_of(&t, id), Some(k), "{id}");
        }
        // back to nothing: OK says what to type
        focus(&mut t, "ΔZ");
        t.type_char('0');
        t.tab();
        t.set_value(0.0);
        assert!(!t.accept());
        assert_eq!(
            t.error.as_ref().map(|e| e.english()).as_deref(),
            Some("Type how far to move: ΔX, ΔY or ΔZ, or drag an arrow")
        );
    }

    /// Tab goes from ΔX to ΔY to ΔZ, as the values are typed in a row; a
    /// click elsewhere takes the value without going on.
    #[test]
    fn tab_types_x_then_y_then_z() {
        let mut t = start();
        click(&mut t, face_of("A"));
        t.rebuild();
        for c in "20".chars() {
            assert!(t.type_char(c));
        }
        assert!(t.tab_key());
        assert_eq!(labels(&t)[t.field], "ΔY");
        for c in "10".chars() {
            assert!(t.type_char(c));
        }
        assert!(t.tab_key());
        assert_eq!(labels(&t)[t.field], "ΔZ");
        for c in "-5".chars() {
            assert!(t.type_char(c));
        }
        assert!(t.tab_key());
        assert!(t.entry.is_none(), "ΔZ is the last");
        let c = last_call(&mut t).unwrap();
        assert_eq!(
            [c.param("dx"), c.param("dy"), c.param("dz")],
            [Some(20.0), Some(10.0), Some(-5.0)]
        );
        // shown with their sign
        assert_eq!(crate::feature_ops_panel::shown(&t, 2), "-5 mm");
        // a click elsewhere (`tab`) does not go on
        assert!(focus(&mut t, "ΔX"));
        t.type_char('3');
        assert!(t.tab());
        assert!(t.entry.is_none());
        // Shift-Tab goes back along the row
        focus(&mut t, "ΔZ");
        t.type_char('4');
        assert!(t.tab_key_to(false));
        assert_eq!(labels(&t)[t.field], "ΔY");
        t.type_char('1');
        assert!(t.tab_key_to(false));
        assert_eq!(labels(&t)[t.field], "ΔX");
    }

    /// Along: its box takes the clicks, waiting for what it moves along; a
    /// flat face clicked there is its normal, not a body, an axis another
    /// in its place; the distance is the tool's value, the gizmo's one
    /// arrow on the line the engine says. Its box goes with its way, as
    /// every tool's do; the distance is kept.
    #[test]
    fn along_takes_a_direction_and_a_distance() {
        let mut t = start();
        click(&mut t, face_of("A"));
        way(&mut t, BodyMove::Along);
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select an edge, an axis or a plane to move along")
        );
        assert_eq!(active(&t), Some("along"));
        assert_eq!(click(&mut t, face_of("B")), Some(Toggled::In));
        assert_eq!(op(&mut t).moving.along, Some(r("Part", "Face1")));
        assert_eq!(op(&mut t).bodies, vec![ObjectName::from("A")]);
        assert_eq!(click(&mut t, axis("X_Axis")), Some(Toggled::In));
        t.set_value(12.0);
        let c = last_call(&mut t).unwrap();
        assert_eq!(
            (
                c.choice("how"),
                one(&c, "along"),
                c.param("distance"),
                c.param("dx")
            ),
            (Some("along"), Some(r("X_Axis", "")), Some(12.0), None)
        );
        // where the axis runs, asked of the engine once (nothing built):
        // the bodies moved along it, the gizmo's one arrow on it
        assert!(placement(moving(&t), 12.0, 1).is_none(), "not placed yet");
        answer(
            &mut t,
            &[(r("X_Axis", ""), line([0.0; 3], [1.0, 0.0, 0.0]))],
        );
        assert!(t.error.is_none());
        let p = placement(moving(&t), t.value, 1).unwrap();
        assert!((p.transform_point3(DVec3::ZERO) - DVec3::new(12.0, 0.0, 0.0)).length() < 1e-12);
        assert!(crate::gizmos::transforms(&t), "invoked by its distance");
        let g = crate::tool_bind::transform_of(&t, DVec3::new(1.0, 2.0, 3.0)).unwrap();
        assert_eq!(g.arrows, [false, false, true]);
        assert!((g.centre - DVec3::new(13.0, 2.0, 3.0)).length() < 1e-12);
        t.rebuild();
        assert!(
            t.take_requests().is_empty(),
            "asked once: nothing more to ask, nothing to build"
        );
        // another way: Translate's values; back, the distance kept and
        // its box empty again
        way(&mut t, BodyMove::Translate);
        assert_eq!(t.value, 0.0, "ΔX as it was");
        way(&mut t, BodyMove::Along);
        assert_eq!(t.value, 12.0, "the distance kept");
        assert!(t.waiting(), "its direction went with its box");
        click(&mut t, axis("X_Axis"));
        assert!(!t.waiting());
        // a point is no direction: said, as the engine says it
        let vertex = r("Part", "Vertex1");
        op(&mut t).moving.along = Some(vertex.clone());
        t.rebuild();
        answer(&mut t, &[(vertex, at([0.0; 3]))]);
        assert_eq!(
            t.error.as_ref().map(|e| e.english()).as_deref(),
            Some("That does not have a direction. Select an edge, an axis or a plane.")
        );
    }

    /// Point to point: From's box, then To's (From moves on once it has
    /// its point); Tab round the boxes; there is no value to type; a face
    /// clicked is a body still; a point's × waits for it again.
    #[test]
    fn point_to_point_takes_two_points() {
        let mut t = start();
        click(&mut t, face_of("A"));
        way(&mut t, BodyMove::PointToPoint);
        assert!(
            t.waiting_for()
                .map(|m| m.english())
                .unwrap()
                .starts_with("Select the point to move from")
        );
        assert!(!t.has_main());
        assert!(!t.type_char('5'), "no value to type");
        assert!(!crate::gizmos::transforms(&t), "no gizmo");
        click(&mut t, vertex("Vertex3"));
        assert_eq!(active(&t), Some("to"));
        assert!(
            t.waiting_for()
                .map(|m| m.english())
                .unwrap()
                .starts_with("Select the point to move to")
        );
        click(&mut t, Pick::whole(Element::Point, "Origin001"));
        t.rebuild();
        let c = last_call(&mut t).unwrap();
        assert_eq!(
            (c.choice("how"), one(&c, "from"), one(&c, "to")),
            (
                Some("point_to_point"),
                Some(r("Part", "Vertex3")),
                Some(r("Origin001", ""))
            )
        );
        // Tab round the boxes to From: the next point goes there, in place
        // of the one it had
        assert!(t.tab() && t.tab());
        assert_eq!(active(&t), Some("from"));
        assert_eq!(click(&mut t, vertex("Vertex7")), Some(Toggled::In));
        assert_eq!(op(&mut t).moving.from, Some(r("Part", "Vertex7")));
        // a face is still a body
        click(&mut t, face_of("B"));
        assert_eq!(op(&mut t).bodies.len(), 2);
        // ×: waiting for that point again
        assert!(t.contract.as_mut().unwrap().remove("to", 0));
        crate::tool_bind::sync(&mut t);
        assert!(t.waiting());
    }

    /// Rotate: about Z through the origin from the start; X, Y or Z through
    /// a point clicked (the bodies' box passing it on to Through's); about
    /// an axis, its own box, an edge clicked there.
    #[test]
    fn rotate_turns_about_x_y_z_or_an_edge() {
        let mut t = start();
        click(&mut t, face_of("A"));
        way(&mut t, BodyMove::Rotate);
        assert!(!t.waiting());
        t.set_value(30.0);
        let c = last_call(&mut t).unwrap();
        assert_eq!(
            (
                c.choice("about"),
                one(&c, "centre"),
                one(&c, "axis"),
                c.param("angle")
            ),
            (Some("z"), None, None, Some(30.0))
        );
        option(&mut t, json!({ "about": "x" }));
        assert_eq!(click(&mut t, vertex("Vertex2")), Some(Toggled::In));
        t.rebuild();
        let c = last_call(&mut t).unwrap();
        assert_eq!(
            (c.choice("about"), one(&c, "centre")),
            (Some("x"), Some(r("Part", "Vertex2")))
        );
        // an edge is not a point to turn through
        assert_eq!(click(&mut t, edge("Edge4")), None);
        // about an axis: its box takes the clicks, an edge there
        option(&mut t, json!({ "about": "axis" }));
        assert!(t.waiting());
        assert_eq!(active(&t), Some("axis"));
        assert_eq!(click(&mut t, edge("Edge4")), Some(Toggled::In));
        t.rebuild();
        let c = last_call(&mut t).unwrap();
        assert_eq!(
            (c.choice("about"), one(&c, "centre"), one(&c, "axis")),
            (Some("axis"), None, Some(r("Part", "Edge4")))
        );
        // the edge's line once the engine says it: a turn about it, the
        // gizmo's one ring on it, level with the bodies
        answer(
            &mut t,
            &[(r("Part", "Edge4"), line([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]))],
        );
        let p = placement(moving(&t), t.value, 1).unwrap();
        let turned = p.transform_point3(DVec3::new(10.0, 0.0, 0.0));
        assert!(
            (turned - DVec3::new(30f64.to_radians().cos(), 30f64.to_radians().sin(), 0.0) * 10.0)
                .length()
                < 1e-9
        );
        let g = crate::tool_bind::transform_of(&t, DVec3::new(10.0, 0.0, 4.0)).unwrap();
        assert_eq!(g.rings, [false, false, true]);
        assert!((g.centre - DVec3::new(0.0, 0.0, 4.0)).length() < 1e-12);
        // X again: through the origin, the point it had gone with its box
        option(&mut t, json!({ "about": "x" }));
        t.rebuild();
        let c = last_call(&mut t).unwrap();
        assert_eq!(
            (c.choice("about"), one(&c, "centre"), one(&c, "axis")),
            (Some("x"), None, None)
        );
    }

    /// Copy: on, how many (its field the one panel's); each copy a step
    /// further (the kernel's).
    #[test]
    fn copies_go_with_any_way() {
        let mut t = start();
        click(&mut t, face_of("A"));
        way(&mut t, BodyMove::Rotate);
        assert_eq!(crate::tool_bind::field_of(&t, "count"), Some(1));
        option(&mut t, json!({ "copy": true }));
        assert!(focus(&mut t, "Copies"));
        t.type_char('3');
        assert!(t.tab());
        t.set_value(90.0);
        let c = last_call(&mut t).unwrap();
        assert_eq!((c.switch("copy"), c.param("count")), (true, Some(3.0)));
        assert!(set_field(&mut op(&mut t).moving, "count", 0.0).is_err());
    }

    /// An older part's Move/Copy (a translate, then a turn): it edits as
    /// Translate with the turn kept, its axis in a box of its own, until
    /// its switch drops it.
    #[test]
    fn an_older_parts_move_keeps_its_turn() {
        let older = ToolCall::of(&cad_tools::MOVE_BODIES)
            .with_picks("bodies", [PickRef::whole("A")])
            .with_choice("how", "translate")
            .with_param("dx", 10.0)
            .with_param("dy", 0.0)
            .with_param("dz", 0.0)
            .with_switch("turn_after", true)
            .with_picks("turn_axis", [PickRef::whole("Z_Axis")])
            .with_param("turn", 90.0)
            .with_switch("copy", false)
            .with_choice("orientation", "world")
            // whole bodies, as every move before faces were
            .with_switch("move_faces", false);
        let mut t = opened(&older);
        assert_eq!(
            (
                op(&mut t).bodies.len(),
                t.value,
                op(&mut t).moving.turn_after
            ),
            (1, 10.0, true)
        );
        let on = t.contract.as_ref().unwrap();
        assert_eq!(on.inputs.of("turn_axis").len(), 1);
        assert_eq!(on.inputs.of("bodies").len(), 1);
        assert_eq!(last_call(&mut t), Some(older.clone()));
        assert_eq!(labels(&t), ["ΔX", "ΔY", "ΔZ", "Then turns", "Copies"]);
        assert_eq!(crate::tool_bind::field_of(&t, "turn"), Some(3));
        option(&mut t, json!({ "turn_after": false }));
        t.rebuild();
        let c = last_call(&mut t).unwrap();
        assert_eq!((one(&c, "turn_axis"), c.param("turn")), (None, None));
        assert!(
            t.contract
                .as_ref()
                .unwrap()
                .inputs
                .of("turn_axis")
                .is_empty()
        );
        // each way's call opened on its contract, and the same call again
        for way in WAYS {
            let call = ToolCall::of(&cad_tools::MOVE_BODIES)
                .with_picks("bodies", [PickRef::whole("A")])
                .with_choice("how", word(way))
                .with_switch("copy", false)
                .with_switch("move_faces", false);
            let call = match way {
                BodyMove::Translate => call
                    .with_param("dx", 7.0)
                    .with_param("dy", 0.0)
                    .with_param("dz", 0.0)
                    .with_switch("turn_after", false)
                    .with_choice("orientation", "world"),
                BodyMove::Along => call
                    .with_picks("along", [PickRef::whole("X_Axis")])
                    .with_param("distance", 7.0),
                BodyMove::PointToPoint => call
                    .with_picks("from", [PickRef::of("Part", "Vertex1")])
                    .with_picks("to", [PickRef::of("Part", "Vertex2")]),
                BodyMove::Rotate => call
                    .with_choice("about", "z")
                    .with_param("angle", 7.0)
                    .with_choice("orientation", "world")
                    .with_choice("pivot", "origin"),
            };
            assert_eq!(parse_how(word(way)), Some(way));
            let mut e = opened(&call);
            let main = if way == BodyMove::PointToPoint {
                0.0
            } else {
                7.0
            };
            assert_eq!((moving(&e).how, e.value), (way, main), "{way:?}");
            assert!(!e.waiting(), "{way:?} opens with what it needs");
            assert_eq!(last_call(&mut e), Some(call), "{way:?}");
        }
    }

    /// It builds nothing while it runs: the values move
    /// the app's preview at once; OK builds once, and finishes when that
    /// comes back whole; an edit left as it was asks nothing.
    #[test]
    fn ok_builds_once_what_was_previewed() {
        let mut t = start();
        click(&mut t, face_of("A"));
        t.rebuild();
        for c in "15".chars() {
            assert!(t.type_char(c));
        }
        // shown as typed, before Tab: the app's preview, nothing built
        assert_eq!(t.value, 15.0);
        assert!(t.tab());
        assert!(last_call(&mut t).is_some());
        assert!(!t.accept(), "OK builds first");
        let sent: Vec<Request> = t.take_requests();
        assert!(
            sent.iter()
                .any(|q| matches!(q, Request::Call { feature: None, .. })),
            "{sent:?}"
        );
        assert!(!sent.iter().any(|q| matches!(q, Request::Commit)));
        t.built(&result(None, None, None));
        assert!(t.ready_to_finish());
        // an edit opened and left as it was: OK keeps it, nothing built
        let call = crate::tool_bind::call_of(&t).unwrap();
        let mut e = opened(&call);
        e.editing = Some("Body-Move/Copy1".into());
        e.feature = Some("Move".into());
        assert!(e.accept(), "kept at once");
        // nothing asked of the engine at all
        assert_eq!(e.take_requests(), []);
    }

    /// Pivot and Orientation: Rotate turns
    /// about the pivot among the bodies' boxes, and ΔX, ΔY, ΔZ, the gizmo's
    /// axes and a drag go along the plane's axes.
    #[test]
    fn rotate_turns_about_the_pivot_and_a_plane_turns_the_axes() {
        let boxes = [
            (DVec3::ZERO, DVec3::new(2.0, 2.0, 2.0)),
            (DVec3::new(10.0, 0.0, 0.0), DVec3::new(12.0, 4.0, 2.0)),
        ];
        assert_eq!(
            pivot_among(BodyPivot::Bbox, &boxes),
            Some(DVec3::new(6.0, 2.0, 1.0))
        );
        assert_eq!(
            pivot_among(BodyPivot::Median, &boxes),
            Some(DVec3::new(6.0, 1.5, 1.0))
        );
        assert_eq!(
            pivot_among(BodyPivot::Active, &boxes),
            Some(DVec3::new(11.0, 2.0, 1.0))
        );
        assert_eq!(pivot_among(BodyPivot::Origin, &boxes), Some(DVec3::ZERO));
        assert_eq!(pivot_among(BodyPivot::Bbox, &[]), None);
        // a half turn about Z through the box's middle
        let mut m = Moving {
            how: BodyMove::Rotate,
            pivot_at: pivot_among(BodyPivot::Bbox, &boxes),
            ..Moving::default()
        };
        let p = placement(&m, 180.0, 1).unwrap();
        assert!((p.transform_point3(DVec3::ZERO) - DVec3::new(12.0, 4.0, 0.0)).length() < 1e-12);
        // not worked out yet: nothing to show
        m.pivot_at = None;
        assert!(placement(&m, 180.0, 1).is_none());
        // ΔX, ΔY, ΔZ along a plane facing -Y: its Y the part's Z
        m.how = BodyMove::Translate;
        m.axes = crate::transform_frame::plane_axes(-DVec3::Y);
        m.delta = [0.0, 2.0, 3.0];
        let p = placement(&m, 1.0, 1).unwrap();
        assert!((p.transform_point3(DVec3::ZERO) - DVec3::new(1.0, -3.0, 2.0)).length() < 1e-12);
    }

    /// Copies each a step further: the n-th placed n times over.
    #[test]
    fn each_copy_is_a_step_further() {
        let mut m = Moving {
            how: BodyMove::Rotate,
            copy: true,
            count: 3,
            pivot: BodyPivot::Origin,
            ..Moving::default()
        };
        let p = placement(&m, 90.0, 3).unwrap();
        assert!((p.transform_point3(DVec3::X) - DVec3::new(0.0, -1.0, 0.0)).length() < 1e-12);
        m.how = BodyMove::Translate;
        m.delta = [0.0, 2.0, -1.0];
        let p = placement(&m, 5.0, 2).unwrap();
        assert_eq!(p.transform_point3(DVec3::ZERO), DVec3::new(10.0, 4.0, -2.0));
        // about Z through a point not placed yet: nothing to show
        m.how = BodyMove::Rotate;
        m.centre = Some(r("Part", "Vertex2"));
        assert!(placement(&m, 90.0, 1).is_none());
    }

    /// Its gizmo, which its values invoke through its contract: Translate's
    /// arrows, squares and centre move ΔX, ΔY, ΔZ, rounded to the step;
    /// Rotate's rings turn about their axis, a ring of another axis
    /// turning about that one instead. What a drag sets is a value again,
    /// unbound from its variable; the rest stay bound.
    #[test]
    fn the_gizmo_moves_the_values() {
        let mut t = start();
        click(&mut t, face_of("A"));
        assert!(crate::gizmos::transforms(&t));
        assert!(crate::gizmos::of(&t).is_empty(), "none of the others");
        let g = crate::tool_bind::transform_of(&t, DVec3::new(1.0, 1.0, 1.0)).unwrap();
        assert!(g.arrows == [true; 3] && g.planes == [true; 3] && g.free);
        for path in ["dx", "dy", "dz", "angle"] {
            t.expressions.insert(path.into(), "=shift".into());
        }
        let s = drag_start(&t).unwrap();
        drag(
            &mut t,
            &s,
            Handle::Arrow(1),
            Motion::Shift(DVec3::new(0.0, 12.3, 0.0)),
            0.5,
            1.0,
        );
        assert_eq!((t.value, moving(&t).delta[1]), (0.0, 12.5));
        assert_eq!(
            (t.bound_at(0), t.bound_at(1), t.bound_at(2)),
            (Some("=shift"), None, Some("=shift")),
            "only ΔY dragged"
        );
        let s = drag_start(&t).unwrap();
        drag(
            &mut t,
            &s,
            Handle::Plane(1),
            Motion::Shift(DVec3::new(3.2, 0.0, -4.4)),
            1.0,
            1.0,
        );
        assert_eq!(
            (t.value, moving(&t).delta[1], moving(&t).delta[2]),
            (3.0, 12.5, -4.0)
        );
        assert_eq!(
            drag_label(&t, Handle::Plane(1)).as_deref(),
            Some("ΔX 3  ΔZ -4 mm")
        );
        let g = gizmo(&t, DVec3::new(1.0, 1.0, 1.0)).unwrap();
        assert!((g.centre - DVec3::new(4.0, 13.5, -3.0)).length() < 1e-12);
        // Rotate about Z: the rings; Y's dragged turns about Y, its choice
        // following (through the pivot among the bodies, as the preview
        // works it out)
        way(&mut t, BodyMove::Rotate);
        op(&mut t).moving.pivot_at = Some(DVec3::ZERO);
        let g = gizmo(&t, DVec3::ZERO).unwrap();
        assert_eq!(g.rings, [true; 3]);
        let s = drag_start(&t).unwrap();
        drag(&mut t, &s, Handle::Ring(2), Motion::Turn(29.6), 0.0, 1.0);
        assert_eq!((t.value, t.bound()), (30.0, None));
        let s = drag_start(&t).unwrap();
        drag(&mut t, &s, Handle::Ring(1), Motion::Turn(-44.8), 0.0, 1.0);
        assert_eq!((t.value, moving(&t).about), (-45.0, Some(WorldAxis::Y)));
        let on = t.contract.as_ref().unwrap();
        let o = crate::tool_bind::options_of(&t);
        assert_eq!(on.tool.chosen(&o, "about"), Some("y"));
        // no step: as dragged
        drag(&mut t, &s, Handle::Ring(1), Motion::Turn(-44.8), 0.0, 0.0);
        assert_eq!(t.value, -44.8);
        // Point to point has none
        way(&mut t, BodyMove::PointToPoint);
        assert!(gizmo(&t, DVec3::ZERO).is_none());
        assert!(!crate::gizmos::transforms(&t));
        assert!(last_call(&mut t).is_none(), "nothing built by dragging");
    }

    /// A Move opened along a plane that is gone: where it
    /// is is not asked (the engine would answer with its object's name
    /// alone), so why it fails stays said.
    #[test]
    fn a_reference_that_is_gone_is_not_located() {
        use cad_protocol::methods::feature::{LOST_MISSING, PlacedRef};
        let mut t = start();
        click(&mut t, face_of("A"));
        let plane = r("Plane001", "");
        let m = &mut op(&mut t).moving;
        m.how = BodyMove::Along;
        m.along = Some(plane.clone());
        t.take_requests();
        t.gone = vec![PlacedRef {
            element: plane,
            points: vec![],
            problem: Some(cad_words::Text::verbatim(LOST_MISSING)),
            label: Some("Plane1".into()),
            body: None,
            met: None,
            joined: false,
            section: None,
            tension: None,
        }];
        t.error = Some(cad_words::Text::verbatim(
            "A selected face or edge no longer exists.",
        ));
        crate::feature_ops::ask_places(&mut t);
        assert!(
            !t.take_requests()
                .iter()
                .any(|q| matches!(q, Request::Locate { .. })),
            "nothing to ask"
        );
        assert_eq!(
            t.error.as_ref().map(|e| e.english()).as_deref(),
            Some("A selected face or edge no longer exists.")
        );
    }

    fn result(
        anchor: Option<[f64; 3]>,
        axis: Option<[f64; 3]>,
        pivot: Option<[f64; 3]>,
    ) -> FeatureResult {
        FeatureResult {
            feature: "Move".into(),
            recompute: cad_protocol::methods::doc::RecomputeResult {
                ok: true,
                failures: vec![],
                changed: vec![],
                tree: Default::default(),
            },
            operation: None,
            follows: vec![],
            refs: vec![],
            anchor,
            axis,
            pivot,
            found: vec![],
            file: None,
            updated: None,
            pieces: vec![],
            reach: vec![],
            only: vec![],
            verdicts: Default::default(),
            named_before: None,
        }
    }
}
