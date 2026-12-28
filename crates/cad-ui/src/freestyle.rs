//! Freestyle Move, Rotate and Scale ("the one I use most often"): a transform
//! worked out from points clicked in the view, landing as the Curves' clicks
//! land, instead of from its gizmo. F while Move, Rotate or Scale runs, or
//! Freestyle Move, Rotate and Scale from the palette; the Curves' session and
//! the bodies' Move/Copy and Scale alike take what it comes to
//! (`app_freestyle`). GPUI-free.
//!
//! - Move: where from, then where to; between the two the pointer drags.
//! - Rotate: the axis's start and end, then a point to turn from; the
//!   pointer turns about the axis, a click sets the angle.
//! - Scale: the start and end of the axis to scale along; the pointer
//!   scales, a click sets it: along the axis alone (Ratio, or Length, a
//!   length typed for the axis), or every way (Uniform), about its start.
//!
//! A value typed while the pointer drives sets it as the last click would:
//! Move's distance along the way from the first click to the pointer,
//! Rotate's angle, Scale's ratio or length.

use crate::value_field::ValueField;
use cad_core::expr::Kind as FieldKind;
use cad_words::ui::freestyle as words;
use glam::DVec3;

/// What it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Move,
    Rotate,
    Scale,
}

/// How Scale reads the pointer and a value typed (its card's choice).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScaleBy {
    /// Along the axis alone, by a ratio.
    #[default]
    Ratio,
    /// Along the axis alone, the axis becoming the length typed.
    Length,
    /// Every way alike, by a ratio.
    Uniform,
}

impl ScaleBy {
    pub const ALL: [ScaleBy; 3] = [ScaleBy::Ratio, ScaleBy::Length, ScaleBy::Uniform];

    pub fn word(self) -> &'static str {
        match self {
            ScaleBy::Ratio => "ratio",
            ScaleBy::Length => "length",
            ScaleBy::Uniform => "uniform",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ScaleBy::Ratio => words::RATIO.text(),
            ScaleBy::Length => words::LENGTH.text(),
            ScaleBy::Uniform => words::UNIFORM.text(),
        }
    }

    pub fn parse(w: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.word() == w)
    }
}

/// What the clicks, the pointer and a value typed come to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Shift(DVec3),
    /// Turned `deg` degrees, right-handed, about the line through `at`
    /// along `axis` (unit).
    Turn {
        at: DVec3,
        axis: DVec3,
        deg: f64,
    },
    /// Scaled by `k` about `at`: along `axis` (unit) alone, or every way
    /// (`None`).
    Scale {
        at: DVec3,
        axis: Option<DVec3>,
        k: f64,
    },
}

/// Freestyle, while it runs.
#[derive(Clone, Debug)]
pub struct Freestyle {
    pub kind: Kind,
    /// The points clicked so far.
    pub points: Vec<DVec3>,
    /// Where a click would land now (the pointer's, snapped).
    pub at: Option<DVec3>,
    /// Whether `at` snapped to what the view draws (a vertex, an edge, a
    /// sketch's point or curve), lit as such.
    pub snapped: bool,
    /// A value being typed while the pointer drives.
    pub typed: Option<ValueField>,
    /// The value typed and kept (↵): it stands for the last click.
    pub value: Option<f64>,
    pub by: ScaleBy,
}

impl Freestyle {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            points: vec![],
            at: None,
            snapped: false,
            typed: None,
            value: None,
            by: ScaleBy::default(),
        }
    }

    /// The clicks it takes before the pointer drives it; one more sets it.
    pub fn driving_after(&self) -> usize {
        match self.kind {
            Kind::Move => 1,
            Kind::Rotate => 3,
            Kind::Scale => 2,
        }
    }

    /// Whether it is set: its last click made, or a value typed for it.
    pub fn set(&self) -> bool {
        self.value.is_some() || self.points.len() > self.driving_after()
    }

    /// Whether the pointer drives it now.
    pub fn driven(&self) -> bool {
        self.points.len() == self.driving_after() && self.value.is_none()
    }

    /// What the status bar asks for next.
    pub fn prompt(&self) -> cad_words::Msg {
        let n = self.points.len();
        match (self.kind, n) {
            _ if self.set() => words::SET_OR_A_RIGHT_CLICK_KEEPS,
            (Kind::Move, 0) => words::FREESTYLE_MOVE_CLICK_WHERE_FROM_A,
            (Kind::Move, _) => words::CLICK_WHERE_TO_OR_TYPE_THE,
            (Kind::Rotate, 0) => words::FREESTYLE_ROTATE_CLICK_THE_AXISS_START,
            (Kind::Rotate, 1) => words::CLICK_THE_AXISS_END,
            (Kind::Rotate, 2) => words::CLICK_A_POINT_TO_TURN_FROM,
            (Kind::Rotate, _) => words::CLICK_TO_SET_THE_ANGLE_OR,
            (Kind::Scale, 0) => words::FREESTYLE_SCALE_CLICK_THE_START_OF,
            (Kind::Scale, 1) => words::CLICK_THE_AXISS_END,
            (Kind::Scale, _) => match self.by {
                ScaleBy::Length => words::CLICK_TO_SET_IT_OR_TYPE,
                _ => words::CLICK_TO_SET_IT_OR_TYPE_2,
            },
        }
    }

    /// A click landed at `p`. Whether that set it.
    pub fn click(&mut self, p: DVec3) -> bool {
        if self.set() {
            return true;
        }
        // an axis has a length
        let same = self.points.last().is_some_and(|q| (*q - p).length() < 1e-9);
        if same
            && matches!(
                (self.kind, self.points.len()),
                (Kind::Rotate | Kind::Scale, 1)
            )
        {
            return false;
        }
        self.points.push(p);
        self.typed = None;
        self.set()
    }

    /// Esc: a click back, the value typed first. Whether there was one.
    pub fn back(&mut self) -> bool {
        if self.typed.take().is_some() || self.value.take().is_some() {
            return true;
        }
        self.points.pop().is_some()
    }

    /// Typing starts while the pointer drives: Move's distance, Rotate's
    /// angle, Scale's ratio or length.
    pub fn field_kind(&self) -> FieldKind {
        match (self.kind, self.by) {
            (Kind::Move, _) | (Kind::Scale, ScaleBy::Length) => FieldKind::Length,
            (Kind::Rotate, _) => FieldKind::Angle,
            (Kind::Scale, _) => FieldKind::Number,
        }
    }

    /// The last click, or where the pointer is while it drives.
    fn to(&self) -> Option<DVec3> {
        self.points.get(self.driving_after()).copied().or(self.at)
    }

    /// What it comes to now; `None` before the pointer drives it, or where
    /// the clicks make nothing (a turn from on the axis).
    pub fn motion(&self) -> Option<Motion> {
        let p = &self.points;
        if p.len() < self.driving_after() {
            return None;
        }
        match self.kind {
            Kind::Move => {
                let from = p[0];
                let to = self.to().unwrap_or(from);
                Some(Motion::Shift(match self.value {
                    Some(v) => (to - from).try_normalize()? * v,
                    None => to - from,
                }))
            }
            Kind::Rotate => {
                let (a, axis) = (p[0], (p[1] - p[0]).try_normalize()?);
                let flat = |v: DVec3| v - axis * v.dot(axis);
                let deg = match self.value {
                    Some(v) => v,
                    None => {
                        let u = flat(p[2] - a).try_normalize()?;
                        let Some(v) = self.to().and_then(|to| flat(to - a).try_normalize()) else {
                            return Some(Motion::Turn {
                                at: a,
                                axis,
                                deg: 0.0,
                            });
                        };
                        u.cross(v).dot(axis).atan2(u.dot(v)).to_degrees()
                    }
                };
                Some(Motion::Turn { at: a, axis, deg })
            }
            Kind::Scale => {
                let a = p[0];
                let len = (p[1] - a).length();
                let d = (p[1] - a).try_normalize()?;
                let k = match (self.value, self.by) {
                    (Some(v), ScaleBy::Length) => v / len,
                    (Some(v), _) => v,
                    (None, _) => self.to().map_or(1.0, |to| (to - a).dot(d) / len),
                };
                // never flat or inside out
                let k = k.max(1e-3);
                let axis = (self.by != ScaleBy::Uniform).then_some(d);
                Some(Motion::Scale { at: a, axis, k })
            }
        }
    }

    /// What the label beside the pointer says: the value typed as typed,
    /// else what it comes to, in the part's `units`.
    pub fn label(&self, units: cad_core::units::Units) -> Option<String> {
        use cad_core::units::Quantity;
        if let Some(f) = &self.typed {
            return Some(f.text().to_owned());
        }
        Some(match self.motion()? {
            Motion::Shift(v) => units.show(v.length(), Quantity::Length).to_string(),
            Motion::Turn { deg, .. } => units.show(deg, Quantity::Angle).to_string(),
            Motion::Scale { k, .. } if self.by == ScaleBy::Length => {
                let len = (self.points[1] - self.points[0]).length();
                units.show(k * len, Quantity::Length).to_string()
            }
            Motion::Scale { k, .. } => {
                format!("\u{d7}{}", units.number(k, Quantity::Number))
            }
        })
    }
}
