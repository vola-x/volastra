//! Delete Body and Move/Copy Bodies (Delete/Keep Body, and Move/Copy Body), as the app's kernel
//! builds them (`deletebody.build_delete_body`, `bodyops.build_move`).
//!
//! - **Delete Body**: bodies taken out of the part from its place on,
//!   whichever feature made them, kept by their lasting ids; a body no
//!   feature before it makes any more fails it, naming none it can see.
//!   The kernel's lead is an inert `Part::Feature` that ends its bodies.
//! - **Move/Copy Bodies**: bodies moved (each its new state) or copied
//!   (`count` copies, the k-th moved k times, each a body of its own: the
//!   kernel's `Part::Compound`s placed by their `Placement`), by ΔX ΔY ΔZ,
//!   a distance along a direction, from one point to another, or an angle
//!   about an axis (picked, or the part's X, Y or Z through a point). A
//!   moved body's elements are its own, moved; a copy's are images of its.
//! - **Faces and edges** (face modelling): a
//!   Move/Copy or a Scale given faces or edges of one body moves, turns or
//!   scales them on it, the faces round them following
//!   (`cad_occt::surfaces::move_faces`); its pivot stands among their
//!   boxes. The body stays one, its elements `Modified`.

use crate::bodies::{Bodies, Body, made_body, naming_failure};
use crate::resolve::{
    Axis, Cx, Pick, axis_of, bodies_each, direction_of, one, plane_axes_of, point_of, refusals,
};
use crate::target::{Target, refused};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, IDENTITY, Kind, Matrix, rotation_matrix, translation};
use cad_words::features::bodyops as words;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeleteBody {
    /// The features whose bodies make the part at its place (a join).
    pub bases: Vec<ObjectId>,
    /// The bodies it takes out, by their lasting ids.
    pub bodies: Vec<ObjectId>,
    /// What each of `bodies` was called when it was picked, as the part
    /// before it named it: what a body it removes is called once no
    /// feature makes it any more, or it was made into another (the
    /// kernel's `CadBodyLabels`). Kept with the
    /// picks, never by a build: nothing changes unless the user changed it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
}

/// Takes a Delete Body's bodies out of the part before it (borrowed: only
/// the bodies it keeps are copied into its result).
pub fn delete_body(d: &DeleteBody, before: &[&Body]) -> Result<Bodies, BuildError> {
    if d.bodies.is_empty() {
        return Err(BuildError::new(
            words::NO_BODIES,
            words::PICK_THE_BODIES_TO_DELETE,
        ));
    }
    // sorted ids, searched (a set's hashing cost more than the searches
    // it saved on a hundred bodies)
    let mut there: Vec<ObjectId> = before.iter().map(|b| b.id).collect();
    there.sort_unstable();
    let gone = d
        .bodies
        .iter()
        .filter(|b| there.binary_search(b).is_err())
        .count();
    if gone > 0 {
        return Err(BuildError::new(
            words::A_BODY_IT_DELETES_IS_GONE,
            if gone == 1 {
                cad_words::Text::from(words::A_BODY_IT_DELETES_IS_GONE_2)
            } else {
                words::gone_bodies_it_deletes_are_gone(gone)
            },
        ));
    }
    let mut deleted: Vec<ObjectId> = d.bodies.clone();
    deleted.sort_unstable();
    Ok(Bodies(
        before
            .iter()
            .filter(|b| deleted.binary_search(&b.id).is_err())
            .map(|b| (*b).clone())
            .collect(),
    ))
}

/// One of the part's own axes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum World {
    X,
    Y,
    #[default]
    Z,
}

/// Where a turn or a scale stands among the bodies it takes (its
/// Pivot): the middle of the box round them all, the
/// average of each one's box's middle, or the middle of the last one's.
/// Boxes are exact (`shape_box`, optimal). The app's too, for its preview
/// (`cad_core::frame`).
pub use cad_core::frame::Pivot;

/// The point `pivot` stands at among bodies `ids` (in the order picked,
/// the last the active one).
pub fn pivot_of(cx: &Cx<'_>, ids: &[ObjectId], pivot: Pivot) -> Result<[f64; 3], BuildError> {
    let mut boxes: Vec<([f64; 3], [f64; 3])> = vec![];
    for id in ids {
        let Some(b) = cx.bodies.get(*id) else {
            continue;
        };
        let found = cad_occt::fills::shape_box(&b.shape.shape, true).map_err(|e| {
            crate::bodies::occt_failure(
                e,
                words::DOES_NOT_BUILD,
                words::ITS_PIVOT_COULD_NOT_BE_FOUND,
            )
        })?;
        boxes.extend(found);
    }
    pivot_among(&boxes, pivot)
}

/// The point `pivot` stands at among `boxes` (in the order picked, the last
/// the active one's): bodies', or faces' and edges' moved on their body.
pub fn pivot_among(boxes: &[([f64; 3], [f64; 3])], pivot: Pivot) -> Result<[f64; 3], BuildError> {
    pivot
        .among(boxes)
        .ok_or_else(|| BuildError::new(words::NO_PIVOT, words::ITS_BODIES_HAVE_NO_SHAPE_TO))
}

/// The axes a motion or a scale goes along (Orientation Plane): the plane picked's X, Y and normal, else the part's.
pub fn axes_of(cx: &Cx<'_>, frame: &Option<Pick>) -> Result<[[f64; 3]; 3], BuildError> {
    match frame {
        Some(p) => one("frame", plane_axes_of(cx, p)),
        None => Ok([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]),
    }
}

/// How bodies move (each way its own inputs).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "how", rename_all = "snake_case")]
pub enum BodyMotion {
    /// By ΔX ΔY ΔZ (mm), along the plane `frame`'s X, Y and normal where
    /// one is picked; an older part's then turned `angle` about `axis`.
    Translate {
        by: [f64; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        axis: Option<Pick>,
        #[serde(default)]
        angle: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        frame: Option<Pick>,
    },
    /// `distance` along a direction (`resolve::direction_of`).
    Along { along: Pick, distance: f64 },
    /// From one point to another (`resolve::point_of`).
    PointToPoint { from: Pick, to: Pick },
    /// `angle` degrees about an axis picked, else about the part's own
    /// axis `about` (the plane `frame`'s X, Y or normal, where one is
    /// picked) through `centre`, else `pivot` among the bodies, else the
    /// origin; or about `line`, from its first point to its second
    /// (Freestyle Rotate's clicks).
    Rotate {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        axis: Option<Pick>,
        #[serde(default)]
        about: World,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        centre: Option<Pick>,
        angle: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        frame: Option<Pick>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pivot: Option<Pivot>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<[[f64; 3]; 2]>,
    },
}

/// The line from `from` to `to`: where it starts and its way, refused where
/// the two are one.
pub fn line_between(from: [f64; 3], to: [f64; 3]) -> Result<Axis, BuildError> {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if !(len > 1e-9 && len.is_finite() && from.iter().all(|v| v.is_finite())) {
        return Err(BuildError::new(
            words::NO_LINE,
            words::THE_LINES_TWO_POINTS_ARE_ONE,
        ));
    }
    Ok(Axis {
        point: from,
        direction: d.map(|v| v / len),
    })
}

/// Axes with X along a unit vector: Y square to it and to the part's Z (its
/// X where it runs nearly along Z), Z square to both. The app's too, for
/// its preview.
pub use cad_core::frame::axes_along;

impl BodyMotion {
    /// The picks it reads.
    pub fn picks(&self) -> Vec<&Pick> {
        match self {
            BodyMotion::Translate { axis, frame, .. } => axis.iter().chain(frame).collect(),
            BodyMotion::Along { along, .. } => vec![along],
            BodyMotion::PointToPoint { from, to } => vec![from, to],
            BodyMotion::Rotate {
                axis,
                centre,
                frame,
                ..
            } => axis.iter().chain(centre).chain(frame).collect(),
        }
    }
}

fn one_count() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveBodies {
    pub bases: Vec<ObjectId>,
    pub bodies: Vec<Pick>,
    /// Faces and edges of one body moved on it, the faces round them
    /// following: where any, `bodies` is empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<Target>,
    pub motion: BodyMotion,
    /// Copies, the bodies left where they are.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub copy: bool,
    #[serde(default = "one_count")]
    pub count: u32,
}

impl MoveBodies {
    pub fn links(&self) -> Vec<ObjectId> {
        let mut v = self.bases.clone();
        for p in self.motion.picks() {
            if let Some(l) = p.links()
                && !v.contains(&l)
            {
                v.push(l);
            }
        }
        v
    }
}

/// What a rotate turns about, beyond its axis picked: the axes `about`
/// is read along and where it stands.
pub struct Turning<'a> {
    pub about: World,
    pub centre: &'a Option<Pick>,
    pub frame: &'a Option<Pick>,
    pub pivot: Option<Pivot>,
    /// Where a pivot stands among what it turns.
    pub pivot_at: &'a dyn Fn(Pivot) -> Result<[f64; 3], BuildError>,
}

/// The line a rotate turns about: the axis picked, else the part's own
/// axis (the plane picked's) through the centre picked, else the pivot
/// among the bodies, else the origin.
pub fn rotate_line(cx: &Cx<'_>, axis: &Option<Pick>, t: &Turning<'_>) -> Result<Axis, BuildError> {
    if let Some(a) = axis {
        return one("axis", axis_of(cx, a));
    }
    let point = match (t.centre, t.pivot) {
        (Some(c), _) => one("centre", point_of(cx, c))?,
        (None, Some(p)) => (t.pivot_at)(p)?,
        (None, None) => [0.0; 3],
    };
    let axes = axes_of(cx, t.frame)?;
    let direction = match t.about {
        World::X => axes[0],
        World::Y => axes[1],
        World::Z => axes[2],
    };
    Ok(Axis { point, direction })
}

/// The motion of a move's `step`th time (the kernel's `_placement`), and
/// refused when it moves nothing (`_motion_ok`); `bodies`, what a pivot
/// stands among.
pub fn motion(
    cx: &Cx<'_>,
    m: &BodyMotion,
    bodies: &[ObjectId],
) -> Result<Box<dyn Fn(u32) -> Matrix>, BuildError> {
    motion_of(cx, m, false, &|p| pivot_of(cx, bodies, p))
}

/// [`motion`], a motion of nothing taken where `still` (a copy in place:
/// a body duplicated with Move/Copy and nothing moved or turned).
fn motion_of(
    cx: &Cx<'_>,
    m: &BodyMotion,
    still: bool,
    pivot_at: &dyn Fn(Pivot) -> Result<[f64; 3], BuildError>,
) -> Result<Box<dyn Fn(u32) -> Matrix>, BuildError> {
    let finite = |v: f64, what: &str| {
        if v.is_finite() {
            Ok(v)
        } else {
            Err(BuildError::new(
                words::NOT_A_NUMBER,
                words::its_what_is_not_a_number(what),
            ))
        }
    };
    Ok(match m {
        BodyMotion::Along { along, distance } => {
            let d = one("along", direction_of(cx, along))?;
            let distance = finite(*distance, "distance")?;
            if distance.abs() < 1e-12 && !still {
                return Err(BuildError::new(
                    words::NO_MOVE,
                    words::TYPE_HOW_FAR_ALONG_IT_MOVES,
                ));
            }
            Box::new(move |k| translation(d.map(|x| x * distance * f64::from(k))))
        }
        BodyMotion::PointToPoint { from, to } => {
            let a = one("from", point_of(cx, from))?;
            let b = one("to", point_of(cx, to))?;
            let v = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            if (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() < 1e-9 && !still {
                return Err(BuildError::new(
                    words::NO_MOVE,
                    words::THE_TWO_POINTS_ARE_ONE_PICK,
                ));
            }
            Box::new(move |k| translation(v.map(|x| x * f64::from(k))))
        }
        BodyMotion::Rotate {
            axis,
            about,
            centre,
            angle,
            frame,
            pivot,
            line,
        } => {
            let turning = Turning {
                about: *about,
                centre,
                frame,
                pivot: *pivot,
                pivot_at,
            };
            let Axis { point, direction } = match line {
                Some([a, b]) => line_between(*a, *b)?,
                None => rotate_line(cx, axis, &turning)?,
            };
            let angle = finite(*angle, "angle")?;
            if angle.abs() < 1e-12 && !still {
                return Err(BuildError::new(
                    words::NO_MOVE,
                    words::TYPE_THE_ANGLE_IT_TURNS,
                ));
            }
            Box::new(move |k| {
                rotation_matrix(point, direction, (angle * f64::from(k)).to_radians())
                    .unwrap_or(IDENTITY)
            })
        }
        BodyMotion::Translate {
            by,
            axis,
            angle,
            frame,
        } => {
            for v in by {
                finite(*v, "move")?;
            }
            // along the plane's axes: the part's ΔX, ΔY, ΔZ that make it
            let axes = axes_of(cx, frame)?;
            let by = &(0..3).fold([0.0; 3], |out, k| {
                [
                    out[0] + by[k] * axes[k][0],
                    out[1] + by[k] * axes[k][1],
                    out[2] + by[k] * axes[k][2],
                ]
            });
            let turn = match axis {
                Some(a) if angle.abs() > 1e-12 => {
                    Some((one("axis", axis_of(cx, a))?, finite(*angle, "angle")?))
                }
                _ => None,
            };
            if by.iter().all(|v| v.abs() < 1e-12) && turn.is_none() && !still {
                return Err(BuildError::new(
                    words::NO_MOVE,
                    words::TYPE_HOW_FAR_IT_MOVES_X,
                ));
            }
            let by = *by;
            Box::new(move |k| {
                let t = translation(by.map(|x| x * f64::from(k)));
                match turn {
                    // an older part's: translated, then turned
                    Some((Axis { point, direction }, angle)) => {
                        let r =
                            rotation_matrix(point, direction, (angle * f64::from(k)).to_radians())
                                .unwrap_or(IDENTITY);
                        multiply(&r, &t)
                    }
                    None => t,
                }
            })
        }
    })
}

/// `a` after `b` (3x4 matrices, row by row).
fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    let mut m = [0.0; 12];
    for r in 0..3 {
        for c in 0..4 {
            let mut v = if c == 3 { a[4 * r + 3] } else { 0.0 };
            for k in 0..3 {
                v += a[4 * r + k] * b[4 * k + c];
            }
            m[4 * r + c] = v;
        }
    }
    m
}

/// Moves or copies a Move/Copy Bodies' bodies (`cx`'s bodies before it).
pub fn move_bodies(
    feature: u64,
    m: &MoveBodies,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, crate::Resolved), BuildError> {
    let before = cx.bodies;
    // moved by a value, not to a point picked
    let by_value = !matches!(m.motion, BodyMotion::PointToPoint { .. });
    if !m.faces.is_empty() {
        if m.copy {
            return Err(BuildError::new(
                words::NO_COPY,
                words::COPY_TAKES_WHOLE_BODIES_FACES_AND,
            ));
        }
        let on = faces_on_body(cx, &m.faces)?;
        let at = motion_of(cx, &m.motion, by_value, &|p| pivot_among(&on.boxes, p))?;
        let still = |m: Matrix| m.iter().zip(IDENTITY).all(|(a, b)| (a - b).abs() < 1e-12);
        if still(at(1)) {
            return Ok((before.clone(), cx.take_verdicts()));
        }
        let moved = faces_moved(feature, &on, at(1))?;
        return Ok((before.with(on.body.id, feature, moved), cx.take_verdicts()));
    }
    if m.bodies.is_empty() {
        return Err(BuildError::new(
            words::NO_BODIES,
            words::PICK_THE_BODIES_TO_MOVE_OR,
        ));
    }
    let mut refused = vec![];
    let mut ids: Vec<ObjectId> = vec![];
    for (k, p) in m.bodies.iter().enumerate() {
        // a pattern stands for every body it made
        match bodies_each(cx, p) {
            Ok(each) => {
                for id in each {
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
            Err(r) => refused.push(("bodies", k, r)),
        }
    }
    if !refused.is_empty() {
        return Err(refusals(&refused));
    }
    let count = if m.copy { m.count.max(1) } else { 1 };
    if u64::from(count) * ids.len() as u64 > crate::MOST {
        return Err(BuildError::new(
            words::TOO_MANY,
            words::it_makes_most_copies_at_most(crate::MOST),
        ));
    }
    // a copy may stay where it is, a duplicate in place, and
    // a body its variables bring back to where it was: the panel is
    // what asks for a distance (`feature_move::zero_message`)
    let still = m.copy || by_value;
    let at = motion_of(cx, &m.motion, still, &|p| pivot_of(cx, &ids, p))?;
    let mut out = before.clone();
    for id in &ids {
        let b = before.get(*id).expect("found by bodies_of");
        if !m.copy {
            let moved =
                cad_topo::moved(feature, "move", &b.shape, at(1), false).map_err(naming_failure)?;
            out = out.with(b.id, feature, moved).sheet_moved(b.id, &at(1));
            continue;
        }
        for k in 1..=count {
            if cancel.is_cancelled() {
                return Err(BuildError::cancelled());
            }
            let copy = cad_topo::moved(feature, &format!("move.copy.{k}"), &b.shape, at(k), true)
                .map_err(naming_failure)?;
            out.0.push(Body {
                id: made_body(feature, b.id, k),
                changed_by: ObjectId(feature),
                from: Some(b.id),
                shape: copy,
                sheet: b
                    .sheet
                    .as_ref()
                    .map(|s| std::sync::Arc::new(s.copied(&at(k), u64::from(k)))),
            });
        }
    }
    Ok((out, cx.take_verdicts()))
}

/// What a Scale scales its bodies about (Scale about).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "about", rename_all = "snake_case")]
pub enum ScaleAbout {
    /// Each body about its own centre of volume.
    Centroid,
    /// Every body about the part's origin.
    Origin,
    /// Every body about a point picked (a vertex, a sketch's point, a
    /// reference point).
    Point {
        point: Pick,
    },
    /// Every body about a pivot among them.
    Bbox,
    Median,
    Active,
    /// About `from`, X along the line to `to` (Freestyle Scale's clicks).
    Line {
        from: [f64; 3],
        to: [f64; 3],
    },
}

/// Scale:
/// bodies, solid or surface, scaled about a point, alike every way or by
/// X, Y and Z apart, each body its new state. A sheet metal body is
/// refused (its thickness would change).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScaleBodies {
    pub bases: Vec<ObjectId>,
    pub bodies: Vec<Pick>,
    /// Faces and edges of one body scaled on it, the faces round them
    /// following: where any, `bodies` is empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<Target>,
    pub about: ScaleAbout,
    /// Alike every way, `factors[0]` for all three.
    #[serde(default = "yes")]
    pub uniform: bool,
    /// X's, Y's and Z's factors (only X's while `uniform`).
    pub factors: [f64; 3],
    /// The plane whose X, Y and normal the factors go along (Orientation
    /// Plane); none, the part's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Pick>,
}

fn yes() -> bool {
    true
}

impl ScaleBodies {
    pub fn links(&self) -> Vec<ObjectId> {
        let mut v = self.bases.clone();
        let point = match &self.about {
            ScaleAbout::Point { point } => Some(point),
            _ => None,
        };
        for p in point.into_iter().chain(&self.frame) {
            if let Some(l) = p.links()
                && !v.contains(&l)
            {
                v.push(l);
            }
        }
        v
    }

    /// The factors it scales by, X, Y and Z.
    pub fn each_way(&self) -> [f64; 3] {
        if self.uniform {
            [self.factors[0]; 3]
        } else {
            self.factors
        }
    }
}

/// Scales a Scale's bodies (`cx`'s bodies before it), each about its
/// centre of volume, the origin or the point picked.
pub fn scale_bodies(
    feature: u64,
    s: &ScaleBodies,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, crate::Resolved), BuildError> {
    let before = cx.bodies;
    if !s.faces.is_empty() {
        return Ok((faces_scaled(feature, s, cx)?, cx.take_verdicts()));
    }
    if s.bodies.is_empty() {
        return Err(BuildError::new(
            words::NO_BODIES,
            words::PICK_THE_BODIES_TO_SCALE,
        ));
    }
    let factors = s.each_way();
    if factors.iter().any(|f| !f.is_finite()) {
        return Err(BuildError::new(
            words::NOT_A_NUMBER,
            words::ITS_SCALE_IS_NOT_A_NUMBER,
        ));
    }
    if factors.iter().any(|f| *f <= 1e-9) {
        return Err(BuildError::new(
            words::NO_SCALE,
            words::A_SCALE_IS_MORE_THAN_0,
        ));
    }
    let mut refused = vec![];
    let mut ids: Vec<ObjectId> = vec![];
    for (k, p) in s.bodies.iter().enumerate() {
        // a pattern stands for every body it made
        match bodies_each(cx, p) {
            Ok(each) => {
                for id in each {
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
            Err(r) => refused.push(("bodies", k, r)),
        }
    }
    if !refused.is_empty() {
        return Err(refusals(&refused));
    }
    let fixed = match &s.about {
        ScaleAbout::Origin => Some([0.0; 3]),
        ScaleAbout::Point { point } => Some(one("point", point_of(cx, point))?),
        ScaleAbout::Bbox => Some(pivot_of(cx, &ids, Pivot::Bbox)?),
        ScaleAbout::Median => Some(pivot_of(cx, &ids, Pivot::Median)?),
        ScaleAbout::Active => Some(pivot_of(cx, &ids, Pivot::Active)?),
        ScaleAbout::Line { from, to } => Some(line_between(*from, *to)?.point),
        ScaleAbout::Centroid => None,
    };
    let axes = match &s.about {
        ScaleAbout::Line { from, to } => axes_along(line_between(*from, *to)?.direction),
        _ => axes_of(cx, &s.frame)?,
    };
    let mut out = before.clone();
    for id in &ids {
        if cancel.is_cancelled() {
            return Err(BuildError::cancelled());
        }
        let b = before.get(*id).expect("found by bodies_of");
        crate::bodies::not_on_sheet(b, words::SCALE)?;
        let centre = match fixed {
            Some(c) => c,
            None => {
                let m = b.shape.shape.weigh().map_err(|e| {
                    crate::bodies::occt_failure(
                        e,
                        words::DOES_NOT_BUILD,
                        words::ITS_CENTRE_COULD_NOT_BE_FOUND,
                    )
                })?;
                m.centre
            }
        };
        let made = cad_occt::scale_along(&b.shape.shape, centre, factors, axes).map_err(|e| {
            crate::bodies::occt_failure(
                e,
                words::DOES_NOT_BUILD,
                words::THE_BODY_COULD_NOT_BE_SCALED,
            )
        })?;
        let scaled = cad_topo::name(feature, "scale", &[&b.shape], made).map_err(naming_failure)?;
        out = out.with(b.id, feature, scaled);
    }
    Ok((out, cx.take_verdicts()))
}

/// A Move/Copy's or a Scale's faces and edges: the body
/// they are all on, each as its kind and number there, and the box round
/// each pick (in the order picked, for a pivot).
struct OnBody<'b> {
    body: &'b Body,
    picks: Vec<(Kind, u32)>,
    boxes: Vec<([f64; 3], [f64; 3])>,
}

/// Where `faces` are on the bodies before it; refused where one is gone or
/// on another body than the first.
fn faces_on_body<'b>(cx: &Cx<'b>, faces: &[Target]) -> Result<OnBody<'b>, BuildError> {
    let mut verdicts = vec![];
    let mut on: Option<&'b Body> = None;
    let mut picks: Vec<(Kind, u32)> = vec![];
    let mut boxes = vec![];
    for (k, t) in faces.iter().enumerate() {
        let what = if t.kind() == Kind::Face {
            words::THE_FACE_IT_MOVES
        } else {
            words::THE_EDGE_IT_MOVES
        };
        let (mut pick, at) = cx.as_last(t).pick(cx.bodies, "faces", k, what, true);
        cx.refresh(t, at.as_ref().map(|(b, _)| *b), &pick.verdict);
        cx.verdicts
            .borrow_mut()
            .push((t.clone(), pick.verdict.clone()));
        if let Some((body, found)) = at {
            if on.is_some_and(|b| b.id != body.id) {
                pick.problem = Some(words::ITS_FACES_AND_EDGES_ARE_ALL.into());
            } else {
                on = Some(body);
                let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
                for i in found {
                    if !picks.contains(&(t.kind(), i)) {
                        picks.push((t.kind(), i));
                    }
                    let found = body
                        .shape
                        .shape
                        .sub_shape(t.kind(), i)
                        .and_then(|s| cad_occt::fills::shape_box(&s, true));
                    if let Ok(Some((l, h))) = found {
                        for j in 0..3 {
                            lo[j] = lo[j].min(l[j]);
                            hi[j] = hi[j].max(h[j]);
                        }
                    }
                }
                if lo[0].is_finite() {
                    boxes.push((lo, hi));
                }
            }
        }
        verdicts.push(pick);
    }
    if let Some(e) = refused(&verdicts) {
        return Err(e);
    }
    let Some(body) = on else {
        return Err(BuildError::new(
            words::MISSING_GEOMETRY,
            words::A_FACE_OR_AN_EDGE_IT,
        ));
    };
    Ok(OnBody { body, picks, boxes })
}

/// The body `on` is on with its faces and edges moved by `matrix`, the
/// faces round them following (`cad_occt::surfaces::move_faces`, on a
/// copy of its own: it writes into what it moves).
fn faces_moved(
    feature: u64,
    on: &OnBody<'_>,
    matrix: Matrix,
) -> Result<cad_topo::NamedShape, BuildError> {
    crate::bodies::not_on_sheet(on.body, words::MOVING_FACES)?;
    let source =
        crate::profile::private_copy(&on.body.shape).unwrap_or_else(|| on.body.shape.clone());
    let made = cad_occt::surfaces::move_faces(&source.shape, &on.picks, matrix)
        .map_err(|e| crate::surfaceops::failed(e, words::THE_FACES_ROUND_IT_CANNOT_FOLLOW))?;
    cad_topo::name(feature, "move.faces", &[&source], made).map_err(naming_failure)
}

/// A Scale's faces and edges scaled on their body: about the pivot among
/// them (a centre of volume is a body's: theirs is their box's middle), the
/// origin, a point or a line's start; a factor may be 0 one way, flattening
/// them, never every way.
fn faces_scaled(feature: u64, s: &ScaleBodies, cx: &Cx<'_>) -> Result<Bodies, BuildError> {
    let factors = s.each_way();
    if factors.iter().any(|f| !f.is_finite()) {
        return Err(BuildError::new(
            words::NOT_A_NUMBER,
            words::ITS_SCALE_IS_NOT_A_NUMBER,
        ));
    }
    if factors.iter().any(|f| *f < 0.0) || factors.iter().all(|f| *f <= 1e-9) {
        return Err(BuildError::new(
            words::NO_SCALE,
            words::A_FACE_SCALES_BY_0_OR,
        ));
    }
    let on = faces_on_body(cx, &s.faces)?;
    let centre = match &s.about {
        ScaleAbout::Origin => [0.0; 3],
        ScaleAbout::Point { point } => one("point", point_of(cx, point))?,
        ScaleAbout::Median => pivot_among(&on.boxes, Pivot::Median)?,
        ScaleAbout::Active => pivot_among(&on.boxes, Pivot::Active)?,
        ScaleAbout::Line { from, to } => line_between(*from, *to)?.point,
        ScaleAbout::Bbox | ScaleAbout::Centroid => pivot_among(&on.boxes, Pivot::Bbox)?,
    };
    let axes = match &s.about {
        ScaleAbout::Line { from, to } => axes_along(line_between(*from, *to)?.direction),
        _ => axes_of(cx, &s.frame)?,
    };
    let moved = faces_moved(feature, &on, scaling(centre, factors, axes))?;
    Ok(cx.bodies.with(on.body.id, feature, moved))
}

/// The map that scales by `factors` along `axes` (unit, square to each
/// other) about `centre`, row by row.
fn scaling(centre: [f64; 3], factors: [f64; 3], axes: [[f64; 3]; 3]) -> Matrix {
    let mut m = [0.0; 12];
    for r in 0..3 {
        for c in 0..3 {
            m[4 * r + c] = (0..3).map(|k| factors[k] * axes[k][r] * axes[k][c]).sum();
        }
    }
    for r in 0..3 {
        m[4 * r + 3] = centre[r] - (0..3).map(|c| m[4 * r + c] * centre[c]).sum::<f64>();
    }
    m
}
