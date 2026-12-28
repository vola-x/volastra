//! A feature's numbers a variable can drive, in one list.
//!
//! [`Feature::numbers`] names each number a feature has now: where it is
//! kept in the feature ([`Number::path`], what a file's bindings hold), and
//! what its tool's contract calls it ([`Number::params`], what a call and a
//! panel's field say). Reading a number (`Data::number`), setting one
//! (`Data::set_number`) and finding which one a call's param is
//! ([`Feature::path_of`]) all read this list, so a number listed here is
//! bound, followed, saved and given back with nothing more to write.
//!
//! There were three lists before, one here to read, one here to set and one
//! in the engine from a call's params, and a param left out of the engine's
//! was refused ("Its start_offset cannot follow a variable"). Every feature is taken apart field by field, with no
//! `..`, so a number added to one does not compile until it is listed here
//! or passed over by name; and `cad-engine`'s `tests/numbers.rs` binds
//! every param of every contract on a real part, so one a tool gains cannot
//! be left out either.
//!
//! A sketch's dimensions, a mate's value, a component's arguments and a
//! component pattern's values are not a feature tool's params: they are read
//! and set in `Data for Feature` itself.

use crate::{
    BaseFlange, BendNotch, BodyMotion, BreakCorner, Chamfer, CircularPattern, ClosedCorner,
    CornerRelief, Datum, Draft, EdgeFlange, End, ExtendSurface, Extrude, Feature, Fill, Fillet,
    Hem, Hole, HoleEnd, Jog, LinearPattern, Loft, MoveBodies, OffsetSurface, Revolve, RevolveEnd,
    ScaleAbout, ScaleBodies, Shell, SketchedBend, Start, Sweep, Thicken, Thin,
};
use cad_core::sheet_metal::BendRule;
use cad_words::Text;
use cad_words::features::lib as words;

/// Where a number is kept, and as what.
enum Kept<'a> {
    Real(&'a mut f64),
    /// None is 0 in its tool's call: the sheet's own size, or its kind's.
    OrNone(&'a mut Option<f64>),
    /// A count: whole, at least `least`.
    Count {
        n: &'a mut u32,
        least: u32,
    },
}

/// What a value is taken as, from the number there now and the one it is
/// set to: as the app takes the same value typed.
type Taken = fn(f64, f64) -> Result<f64, Text>;

/// One number of a feature.
pub struct Number<'a> {
    /// Where the feature keeps it. Files hold it: never renamed.
    pub path: &'static str,
    /// What its tool's contract calls it: more than one where an option says
    /// which (Scale's one factor is X's).
    pub params: &'static [&'static str],
    kept: Kept<'a>,
    taken: Taken,
}

impl<'a> Number<'a> {
    fn new(path: &'static str, params: &'static [&'static str], kept: Kept<'a>) -> Self {
        // what the value comes to, sign and all: one the build cannot use it
        // refuses in words
        let taken: Taken = |_, v| Ok(v);
        Self {
            path,
            params,
            kept,
            taken,
        }
    }

    fn real(path: &'static str, params: &'static [&'static str], v: &'a mut f64) -> Self {
        Self::new(path, params, Kept::Real(v))
    }

    fn or_none(
        path: &'static str,
        params: &'static [&'static str],
        v: &'a mut Option<f64>,
    ) -> Self {
        Self::new(path, params, Kept::OrNone(v)).takes(|_, v| {
            if v < 0.0 {
                return Err(words::a_size_of_value_is_less(v));
            }
            Ok(v)
        })
    }

    fn count(
        path: &'static str,
        params: &'static [&'static str],
        n: &'a mut u32,
        least: u32,
    ) -> Self {
        Self::new(path, params, Kept::Count { n, least })
    }

    fn takes(mut self, taken: Taken) -> Self {
        self.taken = taken;
        self
    }

    /// Whether it is the number at `path`: Scale's one factor was `factor`
    /// before each axis had its own.
    fn is_at(&self, path: &str) -> bool {
        self.path == path || (path == "factor" && self.path == "factors.0")
    }

    fn get(&self) -> f64 {
        match &self.kept {
            Kept::Real(v) => **v,
            Kept::OrNone(v) => v.unwrap_or(0.0),
            Kept::Count { n, .. } => f64::from(**n),
        }
    }

    /// Whether it changed, or why it cannot be `value`.
    fn set(self, value: f64) -> Result<bool, Text> {
        let value = (self.taken)(self.get(), value)?;
        match self.kept {
            Kept::Real(v) => crate::set(v, value),
            Kept::OrNone(v) => crate::set(v, Some(value).filter(|v| *v != 0.0)),
            Kept::Count { n, least } => crate::set(n, crate::whole(value, least)?),
        }
    }
}

/// An extrude's end's number: its length, or its offset from what it stops at.
fn end_number<'a>(
    end: &'a mut End,
    length_at: (&'static str, &'static [&'static str]),
    offset_at: (&'static str, &'static [&'static str]),
) -> Option<Number<'a>> {
    match end {
        End::Blind { length } | End::MidPlane { length } => {
            Some(Number::real(length_at.0, length_at.1, length))
        }
        End::OffsetFromSurface {
            offset,
            face: _,
            past: _,
            reversed: _,
        } => Some(Number::real(offset_at.0, offset_at.1, offset)),
        End::ThroughAll { reversed: _ }
        | End::UpToNext { reversed: _ }
        | End::UpToVertex {
            vertex: _,
            reversed: _,
        }
        | End::UpToSurface {
            face: _,
            reversed: _,
        }
        | End::UpToBody {
            body: _,
            reversed: _,
        } => None,
    }
}

/// A thin feature's wall's thickness.
fn wall(thin: &mut Option<Thin>) -> Option<Number<'_>> {
    let Thin { thickness, side: _ } = thin.as_mut()?;
    Some(Number::real("thin.thickness", &["thickness"], thickness))
}

/// A line's two points, Move/Copy's and Scale's.
fn line_numbers<'a>(from: &'a mut [f64; 3], to: &'a mut [f64; 3]) -> [Number<'a>; 6] {
    let [fx, fy, fz] = from;
    let [tx, ty, tz] = to;
    [
        Number::real("line.0.0", &["from_x"], fx),
        Number::real("line.0.1", &["from_y"], fy),
        Number::real("line.0.2", &["from_z"], fz),
        Number::real("line.1.0", &["to_x"], tx),
        Number::real("line.1.1", &["to_y"], ty),
        Number::real("line.1.2", &["to_z"], tz),
    ]
}

/// A spacing: none is no pattern.
fn spacing(_: f64, v: f64) -> Result<f64, Text> {
    if v == 0.0 {
        return Err(words::INSTANCES_0_MM_APART_ARE_ONE.into());
    }
    Ok(v)
}

impl Feature {
    /// Every number it has now that a variable can drive.
    fn numbers(&mut self) -> Vec<Number<'_>> {
        match self {
            Feature::Extrude(x) => {
                let Extrude {
                    end,
                    second,
                    start,
                    draft,
                    second_draft,
                    thin,
                    profile: _,
                    bases: _,
                    operation: _,
                    merge: _,
                    surface: _,
                    flip: _,
                    direction: _,
                    apart: _,
                    only: _,
                } = x;
                let first = end_number(
                    end,
                    ("end.length", &["distance"]),
                    ("end.offset", &["offset"]),
                );
                // the side its sign says is kept: a length bound goes on the
                // way it went
                let first = first.map(|n| match n.path {
                    "end.length" => n.takes(|was, v| {
                        let v = if was < 0.0 { -v.abs() } else { v };
                        if v == 0.0 {
                            return Err(words::AN_EXTRUDE_OF_0_MM_MAKES.into());
                        }
                        Ok(v)
                    }),
                    _ => n,
                });
                let other = second.as_mut().and_then(|e| {
                    end_number(
                        e,
                        ("second.length", &["second"]),
                        ("second.offset", &["second_offset"]),
                    )
                });
                let from = match start {
                    Start::Offset { distance } => {
                        Some(Number::real("start.distance", &["start_offset"], distance))
                    }
                    Start::Sketch | Start::Plane { plane: _ } => None,
                };
                let lean = draft
                    .as_mut()
                    .map(|t| Number::real("draft.angle", &["draft"], &mut t.angle));
                let lean2 = second_draft
                    .as_mut()
                    .map(|t| Number::real("second_draft.angle", &["draft2"], &mut t.angle));
                [first, other, from, lean, lean2, wall(thin)]
                    .into_iter()
                    .flatten()
                    .collect()
            }
            Feature::Fillet(x) => {
                let Fillet {
                    radius,
                    // read from a file of before contracts alone: no tool
                    // gives an edge a radius of its own
                    radii: _,
                    base: _,
                    bases: _,
                    edges: _,
                } = x;
                vec![Number::real("radius", &["radius"], radius).takes(|_, v| {
                    if v <= 0.0 {
                        return Err(words::a_radius_of_value_mm_is(v));
                    }
                    Ok(v)
                })]
            }
            Feature::Chamfer(x) => {
                let Chamfer {
                    size,
                    second,
                    angle,
                    base: _,
                    bases: _,
                    edges: _,
                } = x;
                let size = Number::real("size", &["size"], size).takes(|_, v| {
                    if v <= 0.0 {
                        return Err(words::a_chamfer_of_value_mm_is(v));
                    }
                    Ok(v)
                });
                let ids: &[&str] = if *angle { &["angle"] } else { &["second"] };
                let second = second.as_mut().map(|v| Number::real("second", ids, v));
                [Some(size), second].into_iter().flatten().collect()
            }
            Feature::Revolve(x) => {
                let Revolve {
                    end,
                    thin,
                    profile: _,
                    bases: _,
                    axis: _,
                    operation: _,
                    merge: _,
                    surface: _,
                    apart: _,
                    only: _,
                } = x;
                let (angle, second) = match end {
                    RevolveEnd::Blind { angle } | RevolveEnd::MidPlane { angle } => (angle, None),
                    RevolveEnd::TwoDirections { angle, second } => (angle, Some(second)),
                };
                let angle = Number::real("end.angle", &["angle"], angle).takes(|_, v| {
                    if v == 0.0 || v.abs() > 360.0 {
                        return Err(words::a_revolve_of_value_is_no(v));
                    }
                    Ok(v)
                });
                let second = second.map(|v| Number::real("end.second", &["second"], v));
                [Some(angle), second, wall(thin)]
                    .into_iter()
                    .flatten()
                    .collect()
            }
            Feature::Loft(x) => {
                let Loft {
                    thin,
                    profiles: _,
                    bases: _,
                    operation: _,
                    surface: _,
                    ruled: _,
                    closed: _,
                    guides: _,
                    guide_joins: _,
                    merge: _,
                    // its tensions, each a choice of a few
                    skin: _,
                    apart: _,
                    only: _,
                } = x;
                wall(thin).into_iter().collect()
            }
            Feature::Sweep(x) => {
                let Sweep {
                    thin,
                    profile: _,
                    path: _,
                    bases: _,
                    frenet: _,
                    operation: _,
                    surface: _,
                    merge: _,
                    apart: _,
                    only: _,
                } = x;
                wall(thin).into_iter().collect()
            }
            Feature::Shell(x) => {
                let Shell {
                    thickness,
                    base: _,
                    faces: _,
                    outward: _,
                    solid: _,
                    follow: _,
                } = x;
                vec![
                    Number::real("thickness", &["thickness"], thickness).takes(|_, v| {
                        if v <= 0.0 {
                            return Err(words::walls_value_mm_thick_are_no(v));
                        }
                        Ok(v)
                    }),
                ]
            }
            Feature::Draft(x) => {
                let Draft {
                    angle,
                    base: _,
                    faces: _,
                    neutral: _,
                    reversed: _,
                    neutral_base: _,
                } = x;
                vec![Number::real("angle", &["angle"], angle).takes(|_, v| {
                    if v == 0.0 || v.abs() >= 89.0 {
                        return Err(words::a_draft_of_value_is_no(v));
                    }
                    Ok(v)
                })]
            }
            Feature::Hole(x) => {
                let Hole {
                    end,
                    bases: _,
                    at: _,
                    kind: _,
                    // a standard size, by its name
                    size: _,
                    fit: _,
                    only: _,
                } = x;
                match end {
                    HoleEnd::Blind { depth } => {
                        vec![Number::real("end.depth", &["depth"], depth).takes(|_, v| {
                            if v <= 0.0 {
                                return Err(words::a_hole_value_mm_deep_is(v));
                            }
                            Ok(v)
                        })]
                    }
                    HoleEnd::ThroughAll => vec![],
                }
            }
            Feature::LinearPattern(x) => {
                let LinearPattern {
                    first,
                    second,
                    bases: _,
                    of: _,
                    skip: _,
                    only: _,
                } = x;
                let mut out = vec![
                    Number::real("first.spacing", &["spacing"], &mut first.spacing).takes(spacing),
                    Number::count("first.count", &["count"], &mut first.count, 1),
                ];
                if let Some(d) = second {
                    out.push(
                        Number::real("second.spacing", &["spacing2"], &mut d.spacing)
                            .takes(spacing),
                    );
                    out.push(Number::count("second.count", &["count2"], &mut d.count, 1));
                }
                out
            }
            Feature::CircularPattern(x) => {
                let CircularPattern {
                    count,
                    angle,
                    bases: _,
                    of: _,
                    axis: _,
                    equal: _,
                    reversed: _,
                    skip: _,
                    only: _,
                } = x;
                vec![
                    Number::count("count", &["count"], count, 2),
                    Number::real("angle", &["angle"], angle).takes(|_, v| {
                        if v == 0.0 || v.abs() > 360.0 {
                            return Err(words::a_turn_of_value_is_no(v));
                        }
                        Ok(v)
                    }),
                ]
            }
            Feature::MoveBodies(x) => {
                let MoveBodies {
                    motion,
                    count,
                    bases: _,
                    bodies: _,
                    faces: _,
                    copy: _,
                } = x;
                let mut out = vec![Number::count("count", &["count"], count, 1)];
                match motion {
                    BodyMotion::Translate {
                        by: [dx, dy, dz],
                        angle,
                        axis: _,
                        frame: _,
                    } => out.extend([
                        Number::real("translate.0", &["dx"], dx),
                        Number::real("translate.1", &["dy"], dy),
                        Number::real("translate.2", &["dz"], dz),
                        Number::real("angle", &["turn"], angle),
                    ]),
                    BodyMotion::Along { distance, along: _ } => {
                        out.push(Number::real("distance", &["distance"], distance));
                    }
                    BodyMotion::PointToPoint { from: _, to: _ } => {}
                    BodyMotion::Rotate {
                        angle,
                        line,
                        axis: _,
                        about: _,
                        centre: _,
                        frame: _,
                        pivot: _,
                    } => {
                        out.push(Number::real("angle", &["angle"], angle));
                        if let Some([from, to]) = line {
                            out.extend(line_numbers(from, to));
                        }
                    }
                }
                out
            }
            Feature::Scale(x) => {
                let ScaleBodies {
                    factors: [x, y, z],
                    about,
                    bases: _,
                    bodies: _,
                    faces: _,
                    uniform: _,
                    frame: _,
                } = x;
                let mut out = vec![
                    Number::real("factors.0", &["factor", "x"], x),
                    Number::real("factors.1", &["y"], y),
                    Number::real("factors.2", &["z"], z),
                ];
                if let ScaleAbout::Line { from, to } = about {
                    out.extend(line_numbers(from, to));
                }
                out
            }
            Feature::Datum(x) => {
                let has = x.has_value();
                let Datum {
                    value,
                    method: _,
                    refs: _,
                    fixed: _,
                    axes: _,
                } = x;
                // an offset's mm or an angle's degrees, sign and all
                has.then(|| Number::real("value", &["offset", "angle"], value))
                    .into_iter()
                    .collect()
            }
            Feature::Fill(x) => {
                let Fill {
                    relax,
                    edges: _,
                    velar: _,
                    guides: _,
                    guide_joins: _,
                    bases: _,
                    preview: _,
                    skin: _,
                    settled: _,
                } = x;
                // how near it keeps to its guides, as its call has it: a size
                relax
                    .as_mut()
                    .map(|v| {
                        Number::real("relax", &["relax_within"], v)
                            .takes(|_, v| Ok(v.abs().max(crate::surface::LEAST_RELAX)))
                    })
                    .into_iter()
                    .collect()
            }
            Feature::BaseFlange(x) => {
                let BaseFlange {
                    thickness,
                    radius,
                    rule,
                    depth,
                    profile: _,
                    side: _,
                    mid_depth: _,
                } = x;
                let mut out = vec![
                    Number::real("thickness", &["sheet_thickness"], thickness),
                    Number::real("radius", &["radius"], radius),
                    Number::real("depth", &["depth"], depth),
                ];
                // a table, an allowance or a deduction is Bend Data's, and
                // has no K
                if let BendRule::K(k) = rule {
                    out.push(Number::real("rule.k", &["k"], k));
                }
                out
            }
            Feature::EdgeFlange(x) => {
                let EdgeFlange {
                    length,
                    angle,
                    radius,
                    start_offset,
                    end_offset,
                    relief_width,
                    relief_depth,
                    gap,
                    base: _,
                    edges: _,
                    from: _,
                    position: _,
                    flip: _,
                    relief: _,
                } = x;
                vec![
                    Number::real("length", &["length"], length),
                    Number::real("angle", &["angle"], angle),
                    Number::or_none("radius", &["radius"], radius),
                    Number::real("start_offset", &["start_offset"], start_offset),
                    Number::real("end_offset", &["end_offset"], end_offset),
                    Number::or_none("relief_width", &["relief_width"], relief_width),
                    Number::or_none("relief_depth", &["relief_depth"], relief_depth),
                    Number::real("gap", &["gap"], gap),
                ]
            }
            Feature::Hem(x) => {
                let Hem {
                    length,
                    gap,
                    radius,
                    angle,
                    start_offset,
                    end_offset,
                    base: _,
                    edges: _,
                    hem: _,
                    outside: _,
                    flip: _,
                    relief: _,
                } = x;
                vec![
                    Number::real("length", &["length"], length),
                    Number::or_none("gap", &["hem_gap"], gap),
                    Number::or_none("radius", &["hem_radius"], radius),
                    Number::or_none("angle", &["hem_angle"], angle),
                    Number::real("start_offset", &["start_offset"], start_offset),
                    Number::real("end_offset", &["end_offset"], end_offset),
                ]
            }
            Feature::BreakCorner(x) => {
                let BreakCorner {
                    size,
                    base: _,
                    edges: _,
                    corner: _,
                } = x;
                vec![Number::real("size", &["size"], size)]
            }
            Feature::CornerRelief(x) => {
                let CornerRelief {
                    size,
                    base: _,
                    corners: _,
                    shape: _,
                    own: _,
                } = x;
                vec![Number::or_none("size", &["relief_size"], size)]
            }
            Feature::BendNotch(x) => {
                let BendNotch {
                    depth,
                    base: _,
                    bends: _,
                    all: _,
                    shape: _,
                    own: _,
                } = x;
                vec![Number::real("depth", &["notch_depth"], depth)]
            }
            Feature::SketchedBend(x) => {
                let SketchedBend {
                    angle,
                    radius,
                    bases: _,
                    profile: _,
                    position: _,
                    flip: _,
                    other_side: _,
                    own: _,
                } = x;
                vec![
                    Number::real("angle", &["angle"], angle),
                    Number::or_none("radius", &["radius"], radius),
                ]
            }
            Feature::Jog(x) => {
                let Jog {
                    offset,
                    angle,
                    radius,
                    bases: _,
                    profile: _,
                    position: _,
                    flip: _,
                    other_side: _,
                    own: _,
                } = x;
                vec![
                    Number::real("offset", &["jog_offset"], offset),
                    Number::real("angle", &["angle"], angle),
                    Number::or_none("radius", &["radius"], radius),
                ]
            }
            Feature::ClosedCorner(x) => {
                let ClosedCorner {
                    gap,
                    base: _,
                    faces: _,
                    meet: _,
                } = x;
                vec![Number::real("gap", &["gap"], gap)]
            }
            Feature::Thicken(x) => {
                let Thicken {
                    thickness,
                    bases: _,
                    bodies: _,
                    side: _,
                    result: _,
                    only: _,
                } = x;
                vec![Number::real("thickness", &["thickness"], thickness)]
            }
            Feature::OffsetSurface(x) => {
                let OffsetSurface {
                    distance,
                    bases: _,
                    faces: _,
                } = x;
                vec![Number::real("distance", &["distance"], distance)]
            }
            Feature::ExtendSurface(x) => {
                let ExtendSurface {
                    distance,
                    base: _,
                    bases: _,
                    edges: _,
                    extension: _,
                } = x;
                vec![Number::real("distance", &["distance"], distance)]
            }
            // no number of their own: picks and choices (a Boundary's and a
            // Bridge's tensions are each a choice of a few)
            Feature::Combine(_)
            | Feature::Mirror(_)
            | Feature::DeleteBody(_)
            | Feature::Import(_)
            | Feature::Boundary(_)
            | Feature::Knit(_)
            | Feature::ProjectedCurve(_)
            | Feature::Bridge(_)
            | Feature::NormalCut(_)
            | Feature::Tab(_)
            | Feature::Cut(_)
            | Feature::DeleteFace(_)
            | Feature::RepairSurface(_)
            | Feature::SplitSurface(_)
            | Feature::Base(_) => vec![],
            // read and set in `Data for Feature`
            Feature::Sketch(_)
            | Feature::Component(_)
            | Feature::Mate(_)
            | Feature::ComponentPattern(_) => vec![],
        }
    }

    /// The number at `path`, if it has one there now.
    pub(crate) fn tool_number(&self, path: &str) -> Option<f64> {
        self.read(|n| n.is_at(path), |n| n.get())
    }

    /// Sets the number at `path`: whether it changed, or why not.
    pub(crate) fn set_tool_number(&mut self, path: &str, value: f64) -> Result<bool, Text> {
        let Some(n) = self.numbers().into_iter().find(|n| n.is_at(path)) else {
            // a table or an allowance chosen since is its rule, not the K:
            // the variable has nothing to drive, and nothing is wrong
            if matches!(self, Feature::BaseFlange(_)) && path == "rule.k" {
                return Ok(false);
            }
            return Err(self.why_none(path));
        };
        n.set(value)
    }

    /// Where it keeps the number its tool's contract calls `param`; none for
    /// one it does not have as it is now.
    pub fn path_of(&self, param: &str) -> Option<&'static str> {
        self.read(|n| n.params.contains(&param), |n| n.path)
    }

    /// Whether `param` is one its call carries whose value it does not use as
    /// it is now, only the way it goes: an extrude's distance under an end
    /// that is not a distance (Through All). An expression there has nothing
    /// to drive.
    pub fn only_a_way(&self, param: &str) -> bool {
        matches!(self, Feature::Extrude(x) if param == "distance"
            && !matches!(x.end, End::Blind { .. } | End::MidPlane { .. } | End::OffsetFromSurface { .. }))
    }

    /// `f` of the first number `which` says. The list is made to be set
    /// through; read, it is a copy's (a few picks and numbers).
    fn read<T>(
        &self,
        which: impl Fn(&Number<'_>) -> bool,
        f: impl Fn(&Number<'_>) -> T,
    ) -> Option<T> {
        // never copied for nothing: these may be big and have none
        if matches!(
            self,
            Feature::Sketch(_)
                | Feature::Import(_)
                | Feature::Base(_)
                | Feature::Component(_)
                | Feature::Mate(_)
                | Feature::ComponentPattern(_)
        ) {
            return None;
        }
        self.clone().numbers().iter().find(|n| which(n)).map(f)
    }

    /// Why it has no number at `path` as it is now.
    fn why_none(&self, path: &str) -> Text {
        match (self, path) {
            (Feature::Extrude(_), "end.length") => words::ITS_END_IS_NO_LENGTH.into(),
            (Feature::Extrude(_), "end.offset") => words::ITS_END_IS_NO_OFFSET.into(),
            (Feature::Extrude(_), "second.length") => words::ITS_SECOND_END_IS_NO_LENGTH.into(),
            (Feature::Extrude(_), "second.offset") => words::ITS_SECOND_END_IS_NO_OFFSET.into(),
            (Feature::Extrude(_), "draft.angle" | "second_draft.angle") => {
                words::IT_HAS_NO_DRAFT.into()
            }
            (_, "thin.thickness") => words::IT_HAS_NO_WALL.into(),
            (Feature::Revolve(_), "end.second") => words::IT_TURNS_ONE_WAY_IT_HAS.into(),
            (Feature::Hole(_), "end.depth") => words::IT_GOES_THROUGH_ALL_IT_HAS.into(),
            (Feature::LinearPattern(_), "second.spacing" | "second.count") => {
                words::IT_HAS_NO_SECOND_DIRECTION.into()
            }
            (Feature::MoveBodies(_), "distance") => words::IT_MOVES_ALONG_NOTHING_IT_HAS.into(),
            (Feature::MoveBodies(_), "angle") => words::IT_TURNS_NOTHING_IT_HAS_NO.into(),
            (Feature::MoveBodies(_), p) if p.starts_with("line.") => {
                words::IT_TURNS_ABOUT_NO_LINE_THROUGH.into()
            }
            (Feature::Scale(_), p) if p.starts_with("line.") => {
                words::IT_SCALES_ALONG_NO_LINE_THROUGH.into()
            }
            (_, p) => words::p_cannot_follow_a_variable(p),
        }
    }
}
