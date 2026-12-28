//! Motion layers: the
//! part posed along an axis, sent once by an extension and played by the
//! host. Flow's flight modes, a disturbance with another simulation flown
//! beside it, and the trim at each speed are motion layers.
//!
//!
//! Responsibilities:
//!
//! - the layer's metadata (`MotionMeta`): the axis (time, or another
//!   quantity: speed), the frame (the pivot the part turns about, its
//!   level, its trimmed speed), the control surfaces and the bodies that
//!   turn about each hinge, the ghosts, the trail, the traces, the
//!   caption, the lane of a run flown beside another, Motion xN, the
//!   scrubber's zones and readout, forces and markers, how it plays;
//! - its arrays, decoded and checked (`MotionTrack::decode`);
//! - sampling it anywhere along the axis: a pose (positions linearly,
//!   attitudes by slerp), a surface's angle, a trace's value, the trail
//!   up to the playhead, the ghosts passed, the zone and the readout;
//! - the matrices that pose a body (`Pose::matrix`) and turn a surface
//!   about its hinge (`hinge_matrix`).
//!
//! Nothing here plays: the playhead, the camera and the drawing are the
//! host's (`cad-ui::extension_motion`). Quaternions are `[w, x, y,
//! z]`, unit, in the part's frame; lengths millimetres; angles of
//! surfaces degrees, right-handed about the hinge from its first point to
//! its second.

use crate::protocol::Tone;
use cad_protocol::attachments::{AttachmentError, Attachments};
use cad_protocol::envelope::AttachmentMeta;
use cad_words::extension::motion as words;
use serde::{Deserialize, Serialize};

/// The axis quantity a motion plays along in time; any other (speed) is
/// scrubbed, not played.
pub const TIME: &str = "time";

/// The playback rates offered when a layer names none (the approved
/// design's ½×, 1×, 2×).
pub const DEFAULT_RATES: [f64; 3] = [0.5, 1.0, 2.0];

/// A unit quaternion `[w, x, y, z]`.
pub type Quat = [f64; 4];

/// A column-major 4x4 matrix (the renderer's model matrices).
pub type Mat4 = [[f64; 4]; 4];

// ------------------------------------------------------------- metadata

/// A motion layer's metadata: `LayerData::motion` (`mode.layer`, kind
/// `motion`). Its arrays are the event's attachments (`MotionTrack`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MotionMeta {
    /// Layers of one group play under one playhead (a disturbance's run
    /// and the one flown beside it); none: the layer's own id.
    #[serde(default)]
    pub group: Option<String>,
    /// The playback bar's name for it ("Phugoid").
    #[serde(default)]
    pub title: String,
    /// The extension's word for what it is (`mode`, `disturbance`,
    /// `speeds`): not drawn.
    #[serde(default)]
    pub track: Option<String>,
    pub axis: AxisMeta,
    /// Samples along the axis (`t`'s length).
    pub samples: usize,
    /// How the view looks at it while it shows; none: the camera stays.
    #[serde(default)]
    pub camera: Option<CameraHint>,
    #[serde(default)]
    pub playback: PlaybackSpec,
    pub frame: MotionFrame,
    /// Control surfaces: each turns its bodies about its hinge by its
    /// angle (`angles`).
    #[serde(default)]
    pub surfaces: Vec<SurfaceMeta>,
    /// Axis values of the faint earlier poses, each drawn once the
    /// playhead has passed it.
    #[serde(default)]
    pub ghosts: Vec<f64>,
    /// The pivot's path behind it; none: no trail.
    #[serde(default)]
    pub trail: Option<Trail>,
    /// Traces along the axis (`trace.<id>`), real units: the first is the
    /// playback bar's.
    #[serde(default)]
    pub traces: Vec<TraceMeta>,
    /// The chip at the view's top left.
    #[serde(default)]
    pub caption: Option<Caption>,
    /// Words for moments along the axis: the caption's last line shows
    /// the latest one the playhead has reached.
    #[serde(default)]
    pub notes: Vec<Note>,
    /// Motion xN's poses are sent beside the real ones
    /// (`exaggerated.positions`, `exaggerated.attitudes`).
    #[serde(default)]
    pub exaggerated: Option<Exaggerated>,
    /// A run flown beside another, in its own lane: lane 0 the main one,
    /// the others drawn faint.
    #[serde(default)]
    pub lane: Option<Lane>,
    /// Marks along the axis, on the playback bar's trace or the scrubber
    /// ("Hit", "Stall").
    #[serde(default)]
    pub marks: Vec<Mark>,
    /// An axis that is not time is scrubbed: its zones and readout.
    #[serde(default)]
    pub scrubber: Option<Scrubber>,
    /// Forces at the pivot, not turning with the part (`force.<id>`).
    #[serde(default)]
    pub forces: Vec<Force>,
    /// Points on the part, turning with it (the CG, the neutral point).
    #[serde(default)]
    pub markers: Vec<Marker>,
    /// The way the air moves past the part (the scrubber's airflow lines,
    /// and the angle between it and the part).
    #[serde(default)]
    pub airflow: Option<[f64; 3]>,
    /// The air moving across the view when it gusts (`wind`: its
    /// strength along the axis).
    #[serde(default)]
    pub wind: Option<Wind>,
}

impl MotionMeta {
    /// The group this layer plays in (its own id when it names none).
    pub fn group_or<'a>(&'a self, id: &'a str) -> &'a str {
        self.group.as_deref().unwrap_or(id)
    }

    /// The axis is time: it plays (else it is scrubbed).
    pub fn is_time(&self) -> bool {
        self.axis.quantity == TIME
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AxisMeta {
    /// `time`, or another quantity (`speed`).
    pub quantity: String,
    /// `s`, `m/s`.
    #[serde(default)]
    pub unit: String,
    /// What the scrubber calls it ("Speed"); the quantity capitalised
    /// when none.
    #[serde(default)]
    pub label: Option<String>,
}

/// How the view looks at a motion (the host's cameras).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraHint {
    /// A three-quarter view from the side, moving with the trimmed
    /// flight, framing the trail as it fades.
    Side,
    /// Chasing from behind and above.
    Behind,
    /// A three-quarter view from above, framing the whole path.
    Above,
    /// The right side, square on, framing the part.
    Right,
}

/// How a motion plays, as the extension would have it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaybackSpec {
    /// Where the playhead starts (the axis's first value when none).
    #[serde(default)]
    pub start: Option<f64>,
    /// The rate it starts at (1: real time).
    #[serde(default = "one")]
    pub rate: f64,
    /// The rates to choose from (½×, 1×, 2×).
    #[serde(default = "default_rates")]
    pub rates: Vec<f64>,
    /// At the end it stops, or starts again.
    #[serde(default)]
    pub end: End,
    /// It plays once shown (a time axis's default); false: it waits for
    /// Play.
    #[serde(default)]
    pub play: Option<bool>,
}

impl Default for PlaybackSpec {
    fn default() -> Self {
        Self {
            start: None,
            rate: 1.0,
            rates: default_rates(),
            end: End::Stop,
            play: None,
        }
    }
}

impl PlaybackSpec {
    /// The rates offered, the starting one among them, slowest first.
    pub fn choices(&self) -> Vec<f64> {
        let mut r: Vec<f64> = self
            .rates
            .iter()
            .copied()
            .filter(|r| r.is_finite() && *r > 0.0)
            .collect();
        if r.is_empty() {
            r = DEFAULT_RATES.to_vec();
        }
        if self.rate.is_finite() && self.rate > 0.0 && !r.iter().any(|x| same(*x, self.rate)) {
            r.push(self.rate);
        }
        r.sort_by(f64::total_cmp);
        r
    }

    /// The rate it starts at: the layer's, when it is a usable one.
    pub fn first_rate(&self) -> f64 {
        if self.rate.is_finite() && self.rate > 0.0 {
            self.rate
        } else {
            1.0
        }
    }
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

fn one() -> f64 {
    1.0
}

fn default_rates() -> Vec<f64> {
    DEFAULT_RATES.to_vec()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// It holds the last pose; Play starts it again.
    #[default]
    Stop,
    /// It starts again from the start.
    Loop,
}

/// The frame a motion is posed in: the part's, millimetres.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MotionFrame {
    /// The way the trimmed flight goes, up, and to the right (unit
    /// vectors in the part's frame).
    pub forward: [f64; 3],
    pub up: [f64; 3],
    pub right: [f64; 3],
    /// What the part turns about (its centre of gravity), mm.
    pub pivot: [f64; 3],
    /// The height it started at, along `up` (mm): drawn dashed.
    #[serde(default)]
    pub level: Option<f64>,
    /// The trimmed flight's speed along `forward`, m/s (the side camera
    /// moves with it).
    #[serde(default)]
    pub speed: Option<f64>,
}

impl Default for MotionFrame {
    fn default() -> Self {
        Self {
            forward: [0.0, -1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            right: [1.0, 0.0, 0.0],
            pivot: [0.0; 3],
            level: None,
            speed: None,
        }
    }
}

/// A control surface: its hinge and the part's bodies that turn about it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SurfaceMeta {
    pub name: String,
    /// Two points on the hinge axis, mm; a positive angle turns
    /// right-handed about the axis from the first to the second.
    pub hinge: [[f64; 3]; 2],
    /// The bodies (`BodyInfo::id`) that turn with it.
    #[serde(default)]
    pub bodies: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Trail {
    /// Seconds (axis units) over which it fades behind the part; none:
    /// it does not fade.
    #[serde(default)]
    pub fade: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TraceMeta {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub unit: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Caption {
    pub title: String,
    /// Under the title, muted (the report's words, the start).
    #[serde(default)]
    pub lines: Vec<String>,
    /// The title's colour as a verdict; `info`: plain.
    #[serde(default)]
    pub tone: Tone,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// From this axis value on.
    pub at: f64,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Exaggerated {
    /// N of Motion xN.
    pub factor: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    /// 0: the run itself; others are flown beside it, faint.
    #[serde(default)]
    pub index: u32,
    /// Under the part ("002 · bigger winglets").
    #[serde(default)]
    pub name: String,
    /// Where its lane is from the first's, mm (added to its positions).
    #[serde(default)]
    pub offset: [f64; 3],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub at: f64,
    pub label: String,
    #[serde(default)]
    pub tone: Tone,
}

/// The scrubber of an axis that is not time (speed): its zones, and the
/// readout under it at each sample.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scrubber {
    #[serde(default)]
    pub zones: Vec<Zone>,
    /// The line under the scrubber, one a sample (the nearest one's
    /// shows).
    #[serde(default)]
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub from: f64,
    pub to: f64,
    pub label: String,
    #[serde(default)]
    pub tone: Tone,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Force {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub unit: String,
    /// Which way it acts, in the part's frame (not turning with it).
    pub direction: [f64; 3],
    /// Its colour as a tone (lift `good`, drag `warning`, weight
    /// `info`).
    #[serde(default)]
    pub tone: Tone,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub id: String,
    pub label: String,
    /// On the part as modelled, mm (it turns with the part).
    pub at: [f64; 3],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Wind {
    /// The way the air moves while it gusts, in the part's frame.
    pub direction: [f64; 3],
    /// What it is ("gust, 3 m/s").
    #[serde(default)]
    pub label: String,
    /// The strength at its full (the `wind` array's largest), for scale.
    #[serde(default)]
    pub strength: f64,
}

// ----------------------------------------------------------- the arrays

/// A pose of the part: the pivot moved to `position` and the part turned
/// about it by `attitude`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: [f64; 3],
    pub attitude: Quat,
}

impl Pose {
    /// Where a point of the part as modelled goes: `position + scale
    /// R (p - pivot)` (a part drawn larger than the path, about its
    /// pivot).
    pub fn place(&self, pivot: [f64; 3], scale: f64, p: [f64; 3]) -> [f64; 3] {
        let r = rotate(self.attitude, sub(p, pivot));
        [
            self.position[0] + scale * r[0],
            self.position[1] + scale * r[1],
            self.position[2] + scale * r[2],
        ]
    }

    /// `place` as a column-major 4x4.
    pub fn matrix(&self, pivot: [f64; 3], scale: f64) -> Mat4 {
        let m = rotation(self.attitude);
        let mut out = [[0.0; 4]; 4];
        for (c, col) in out.iter_mut().enumerate().take(3) {
            for (r, v) in col.iter_mut().enumerate().take(3) {
                *v = scale * m[r][c];
            }
        }
        let t = self.place(pivot, scale, [0.0; 3]);
        out[3] = [t[0], t[1], t[2], 1.0];
        out
    }
}

/// A turn of `degrees` about the hinge `a -> b` (right-handed), as a
/// column-major 4x4 in the part's frame.
pub fn hinge_matrix(hinge: [[f64; 3]; 2], degrees: f64) -> Mat4 {
    let axis = normalize(sub(hinge[1], hinge[0]));
    let q = axis_angle(axis, degrees.to_radians());
    let turn = Pose {
        position: hinge[0],
        attitude: q,
    };
    turn.matrix(hinge[0], 1.0)
}

/// `a * b` (column-major: `b` applies first).
pub fn mat_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut out = [[0.0; 4]; 4];
    for (c, col) in out.iter_mut().enumerate() {
        for (r, v) in col.iter_mut().enumerate() {
            *v = (0..4).map(|k| a[k][r] * b[c][k]).sum();
        }
    }
    out
}

/// A layer's metadata and arrays, checked: everything the host plays.
#[derive(Clone, Debug, PartialEq)]
pub struct MotionTrack {
    pub meta: MotionMeta,
    /// The axis, `samples` values, increasing.
    pub axis: Vec<f64>,
    /// The pivot's place at each sample (or one for all), mm, the lane's
    /// offset added.
    positions: Vec<[f64; 3]>,
    attitudes: Vec<Quat>,
    /// Surfaces' angles, a row a sample (or one row), a column a surface.
    angles: Vec<f64>,
    angle_rows: usize,
    traces: Vec<Vec<f64>>,
    exaggerated: Option<(Vec<[f64; 3]>, Vec<Quat>)>,
    forces: Vec<Vec<f64>>,
    wind: Option<Vec<f64>>,
}

#[derive(Debug, thiserror::Error)]
pub enum MotionError {
    #[error("{0}")]
    Attachment(#[from] AttachmentError),
    #[error("{0}")]
    Shape(String),
}

fn has(metas: &[AttachmentMeta], name: &str) -> bool {
    metas.iter().any(|m| m.name == name)
}

fn f64s(att: &Attachments<'_>, name: &str) -> Result<Vec<f64>, MotionError> {
    Ok(att.f32s(name)?.into_iter().map(f64::from).collect())
}

fn triples(v: &[f64]) -> Vec<[f64; 3]> {
    v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect()
}

fn quats(v: &[f64], what: &str) -> Result<Vec<Quat>, MotionError> {
    v.chunks_exact(4)
        .enumerate()
        .map(|(i, c)| {
            let q = [c[0], c[1], c[2], c[3]];
            let n = norm4(q);
            if !n.is_finite() || (n - 1.0).abs() > 1e-2 {
                return Err(MotionError::Shape(
                    words::what_i_is_not_a_unit(i, what).to_string(),
                ));
            }
            Ok(q.map(|x| x / n))
        })
        .collect()
}

impl MotionTrack {
    /// From a `mode.layer` event's metadata and attachments: `t` [n],
    /// `positions` [n or 1, 3], `attitudes` [n, 4], `angles` [n or 1,
    /// surfaces] (with surfaces), `trace.<id>` [n], `exaggerated.positions`
    /// and `exaggerated.attitudes` (with `exaggerated`), `force.<id>` [n or
    /// 1], `wind` [n] (with `wind`). Checks the sizes, that the axis
    /// increases and the attitudes are unit quaternions.
    pub fn decode(
        meta: MotionMeta,
        metas: &[AttachmentMeta],
        buffers: &[Vec<u8>],
    ) -> Result<Self, MotionError> {
        let att = Attachments::new(metas, buffers);
        let bad = |m: String| Err(MotionError::Shape(m));
        let axis = f64s(&att, "t")?;
        let n = axis.len();
        if n != meta.samples {
            return bad(words::n_axis_values_for_samples_samples(n, meta.samples).to_string());
        }
        if n < 2 {
            return bad(words::A_MOTION_NEEDS_TWO_SAMPLES_OR.text().into());
        }
        if axis.windows(2).any(|w| w[1] <= w[0] || !w[1].is_finite()) || !axis[0].is_finite() {
            return bad(words::THE_AXIS_DOES_NOT_INCREASE.text().into());
        }
        let posed = |p: &str, a: &str| -> Result<(Vec<[f64; 3]>, Vec<Quat>), MotionError> {
            let flat = f64s(&att, p)?;
            if flat.len() != 3 && flat.len() != 3 * n {
                return Err(MotionError::Shape(
                    words::count_coordinates_in_p_for_n(flat.len(), n, p).to_string(),
                ));
            }
            if flat.iter().any(|v| !v.is_finite()) {
                return Err(MotionError::Shape(words::p_is_not_finite(p).to_string()));
            }
            let lane = meta.lane.as_ref().map_or([0.0; 3], |l| l.offset);
            let positions = triples(&flat)
                .into_iter()
                .map(|q| [q[0] + lane[0], q[1] + lane[1], q[2] + lane[2]])
                .collect();
            let flat = f64s(&att, a)?;
            if flat.len() != 4 * n {
                return Err(MotionError::Shape(
                    words::count_numbers_in_a_for_n(a, flat.len(), n).to_string(),
                ));
            }
            Ok((positions, quats(&flat, a)?))
        };
        let (positions, attitudes) = posed("positions", "attitudes")?;
        let k = meta.surfaces.len();
        let (angles, angle_rows) = if k == 0 {
            (Vec::new(), 0)
        } else {
            let a = f64s(&att, "angles")?;
            if a.len() != k && a.len() != k * n {
                return bad(words::count_surface_angles_for_k_surfaces(a.len(), k, n).to_string());
            }
            let rows = a.len() / k;
            (a, rows)
        };
        let mut traces = Vec::new();
        for tr in &meta.traces {
            let v = f64s(&att, &format!("trace.{}", tr.id))?;
            if v.len() != n {
                return bad(words::trace_id_has_count_values_for(v.len(), &tr.id, n).to_string());
            }
            traces.push(v);
        }
        let exaggerated = match &meta.exaggerated {
            Some(_) => Some(posed("exaggerated.positions", "exaggerated.attitudes")?),
            None => None,
        };
        let mut forces = Vec::new();
        for f in &meta.forces {
            let v = f64s(&att, &format!("force.{}", f.id))?;
            if v.len() != 1 && v.len() != n {
                return bad(words::force_id_has_count_values_for(v.len(), &f.id, n).to_string());
            }
            forces.push(v);
        }
        let wind = if meta.wind.is_some() && has(metas, "wind") {
            let v = f64s(&att, "wind")?;
            if v.len() != n {
                return bad(words::count_wind_values_for_n_samples(v.len(), n).to_string());
            }
            Some(v)
        } else {
            None
        };
        if let Some(s) = &meta.scrubber
            && !s.lines.is_empty()
            && s.lines.len() != n
        {
            return bad(words::count_scrubber_lines_for_n_samples(s.lines.len(), n).to_string());
        }
        Ok(Self {
            meta,
            axis,
            positions,
            attitudes,
            angles,
            angle_rows,
            traces,
            exaggerated,
            forces,
            wind,
        })
    }

    pub fn len(&self) -> usize {
        self.axis.len()
    }

    pub fn is_empty(&self) -> bool {
        self.axis.is_empty()
    }

    pub fn start(&self) -> f64 {
        self.axis[0]
    }

    pub fn end(&self) -> f64 {
        self.axis[self.axis.len() - 1]
    }

    /// Where the playhead starts.
    pub fn first(&self) -> f64 {
        self.clamp(self.meta.playback.start.unwrap_or(self.start()))
    }

    pub fn clamp(&self, at: f64) -> f64 {
        if at.is_nan() {
            return self.start();
        }
        at.clamp(self.start(), self.end())
    }

    /// The sample at or before `at` and how far towards the next, 0..1.
    pub fn locate(&self, at: f64) -> (usize, f64) {
        let at = self.clamp(at);
        let n = self.axis.len();
        let i = self.axis.partition_point(|v| *v <= at).saturating_sub(1);
        let i = i.min(n - 2);
        let (a, b) = (self.axis[i], self.axis[i + 1]);
        (i, ((at - a) / (b - a)).clamp(0.0, 1.0))
    }

    /// The nearest sample to `at`.
    pub fn nearest(&self, at: f64) -> usize {
        let (i, u) = self.locate(at);
        if u >= 0.5 { i + 1 } else { i }
    }

    pub fn has_exaggerated(&self) -> bool {
        self.exaggerated.is_some()
    }

    fn posed(&self, exaggerated: bool) -> (&[[f64; 3]], &[Quat]) {
        match (&self.exaggerated, exaggerated) {
            (Some((p, a)), true) => (p, a),
            _ => (&self.positions, &self.attitudes),
        }
    }

    /// The pose at sample `i`.
    pub fn pose_at(&self, i: usize, exaggerated: bool) -> Pose {
        let (p, a) = self.posed(exaggerated);
        Pose {
            position: p[if p.len() == 1 { 0 } else { i.min(p.len() - 1) }],
            attitude: a[i.min(a.len() - 1)],
        }
    }

    /// The pose at `at`: positions linearly, attitudes by slerp.
    pub fn pose(&self, at: f64, exaggerated: bool) -> Pose {
        let (i, u) = self.locate(at);
        let (a, b) = (
            self.pose_at(i, exaggerated),
            self.pose_at(i + 1, exaggerated),
        );
        Pose {
            position: lerp3(a.position, b.position, u),
            attitude: slerp(a.attitude, b.attitude, u),
        }
    }

    /// Surface `k`'s angle at `at`, degrees.
    pub fn angle(&self, at: f64, k: usize) -> f64 {
        let s = self.meta.surfaces.len();
        if k >= s || self.angle_rows == 0 {
            return 0.0;
        }
        if self.angle_rows == 1 {
            return self.angles[k];
        }
        let (i, u) = self.locate(at);
        let (a, b) = (self.angles[i * s + k], self.angles[(i + 1) * s + k]);
        a + (b - a) * u
    }

    /// A trace's values (the bar's is the first).
    pub fn trace(&self, k: usize) -> Option<&[f64]> {
        self.traces.get(k).map(Vec::as_slice)
    }

    /// A trace's value at `at`.
    pub fn trace_at(&self, k: usize, at: f64) -> Option<f64> {
        let v = self.traces.get(k)?;
        Some(sample(v, self.locate(at)))
    }

    /// Force `k` at `at` (one value for all, or a sample's).
    pub fn force_at(&self, k: usize, at: f64) -> Option<f64> {
        let v = self.forces.get(k)?;
        Some(if v.len() == 1 {
            v[0]
        } else {
            sample(v, self.locate(at))
        })
    }

    /// The wind's strength at `at`.
    pub fn wind_at(&self, at: f64) -> Option<f64> {
        self.wind.as_ref().map(|v| sample(v, self.locate(at)))
    }

    /// The pivot's path from the start to `at` (the sample points passed,
    /// then the playhead's place), each with its axis value.
    pub fn trail(&self, at: f64, exaggerated: bool) -> Vec<(f64, [f64; 3])> {
        let (p, _) = self.posed(exaggerated);
        if p.len() == 1 {
            return Vec::new();
        }
        let at = self.clamp(at);
        let mut out: Vec<(f64, [f64; 3])> = self
            .axis
            .iter()
            .zip(p)
            .take_while(|(t, _)| **t < at)
            .map(|(t, q)| (*t, *q))
            .collect();
        out.push((at, self.pose(at, exaggerated).position));
        out
    }

    /// The ghosts the playhead has passed, the oldest first.
    pub fn ghosts_passed(&self, at: f64) -> Vec<f64> {
        let at = self.clamp(at);
        let mut g: Vec<f64> = self
            .meta
            .ghosts
            .iter()
            .copied()
            .filter(|g| g.is_finite() && *g <= at - 1e-9 && *g >= self.start())
            .collect();
        g.sort_by(f64::total_cmp);
        g
    }

    /// The scrubber's zone at `at`.
    pub fn zone(&self, at: f64) -> Option<&Zone> {
        let s = self.meta.scrubber.as_ref()?;
        let at = self.clamp(at);
        s.zones
            .iter()
            .find(|z| at >= z.from && at < z.to)
            .or_else(|| {
                s.zones
                    .iter()
                    .rev()
                    .find(|z| at >= z.to - 1e-9 && at <= z.to)
            })
            .or_else(|| s.zones.first().filter(|z| at <= z.from))
    }

    /// The readout under the scrubber at `at` (the nearest sample's).
    pub fn line(&self, at: f64) -> Option<&str> {
        let s = self.meta.scrubber.as_ref()?;
        s.lines.get(self.nearest(at)).map(String::as_str)
    }

    /// The latest note the playhead has reached.
    pub fn note(&self, at: f64) -> Option<&str> {
        self.meta
            .notes
            .iter()
            .filter(|n| n.at <= at + 1e-9)
            .max_by(|a, b| a.at.total_cmp(&b.at))
            .map(|n| n.text.as_str())
    }

    /// The box round the pivot's path (with the lane's offset), mm.
    pub fn extent(&self, exaggerated: bool) -> ([f64; 3], [f64; 3]) {
        let (p, _) = self.posed(exaggerated);
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for q in p {
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        (lo, hi)
    }
}

fn sample(v: &[f64], (i, u): (usize, f64)) -> f64 {
    match (v.get(i), v.get(i + 1)) {
        (Some(a), Some(b)) => a + (b - a) * u,
        (Some(a), None) => *a,
        _ => 0.0,
    }
}

// ----------------------------------------------------------------- maths

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn lerp3(a: [f64; 3], b: [f64; 3], u: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * u,
        a[1] + (b[1] - a[1]) * u,
        a[2] + (b[2] - a[2]) * u,
    ]
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n > 0.0 && n.is_finite() {
        [v[0] / n, v[1] / n, v[2] / n]
    } else {
        [1.0, 0.0, 0.0]
    }
}

fn norm4(q: Quat) -> f64 {
    (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt()
}

/// A turn of `radians` about the unit `axis`.
pub fn axis_angle(axis: [f64; 3], radians: f64) -> Quat {
    let (s, c) = (radians * 0.5).sin_cos();
    [c, axis[0] * s, axis[1] * s, axis[2] * s]
}

/// Spherical interpolation from `a` to `b` the short way.
pub fn slerp(a: Quat, b: Quat, u: f64) -> Quat {
    let mut d = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    let b = if d < 0.0 {
        d = -d;
        b.map(|x| -x)
    } else {
        b
    };
    let (wa, wb) = if d > 0.9995 {
        // nearly the same turn: linear, normalised below
        (1.0 - u, u)
    } else {
        let th = d.clamp(-1.0, 1.0).acos();
        let s = th.sin();
        (((1.0 - u) * th).sin() / s, (u * th).sin() / s)
    };
    let q = [
        wa * a[0] + wb * b[0],
        wa * a[1] + wb * b[1],
        wa * a[2] + wb * b[2],
        wa * a[3] + wb * b[3],
    ];
    let n = norm4(q);
    q.map(|x| x / n)
}

/// The rotation matrix of a unit quaternion, by rows.
pub fn rotation(q: Quat) -> [[f64; 3]; 3] {
    let [w, x, y, z] = q;
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - w * z),
            2.0 * (x * z + w * y),
        ],
        [
            2.0 * (x * y + w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - w * x),
        ],
        [
            2.0 * (x * z - w * y),
            2.0 * (y * z + w * x),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

/// `v` turned by `q`.
pub fn rotate(q: Quat, v: [f64; 3]) -> [f64; 3] {
    let m = rotation(q);
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

/// A column-major matrix applied to a point.
pub fn transform_point(m: &Mat4, p: [f64; 3]) -> [f64; 3] {
    let mut out = [0.0; 3];
    for (r, o) in out.iter_mut().enumerate() {
        *o = m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::Outgoing;
    use serde_json::json;

    fn metas(out: &[Outgoing<'_>]) -> (Vec<AttachmentMeta>, Vec<Vec<u8>>) {
        (
            out.iter()
                .map(|o| AttachmentMeta {
                    name: o.name.into(),
                    dtype: o.dtype,
                    shape: o.shape.clone(),
                    len: o.bytes.len() as u64,
                })
                .collect(),
            out.iter().map(|o| o.bytes.to_vec()).collect(),
        )
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    fn close3(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-6)
    }

    /// A nose-up turn about +y (the part's right, as the showcase's).
    fn pitch(deg: f64) -> Quat {
        axis_angle([0.0, 1.0, 0.0], deg.to_radians())
    }

    fn meta() -> MotionMeta {
        serde_json::from_value(json!({
            "group": "motion", "title": "Phugoid", "track": "mode",
            "axis": {"quantity": "time", "unit": "s"}, "samples": 3,
            "camera": "side",
            "frame": {"forward": [0, -1, 0], "up": [0, 0, 1], "right": [1, 0, 0],
                      "pivot": [0, 100, 0], "level": 0, "speed": 12},
            "surfaces": [{"name": "Elevon R", "hinge": [[0, 200, 0], [100, 200, 0]],
                          "bodies": ["Loft003"]}],
            "ghosts": [0.5, 1.5, 9.0],
            "trail": {"fade": 1.0},
            "traces": [{"id": "height", "label": "Height", "unit": "m"}],
            "caption": {"title": "Phugoid", "lines": ["a slow swoop"], "tone": "good"},
            "notes": [{"at": 1.0, "text": "climbing"}],
            "marks": [{"at": 1.0, "label": "Hit"}]
        }))
        .unwrap()
    }

    fn arrays() -> Vec<(&'static str, Vec<f32>, u64)> {
        let q0 = pitch(0.0).map(|v| v as f32);
        let q1 = pitch(10.0).map(|v| v as f32);
        let q2 = pitch(20.0).map(|v| v as f32);
        vec![
            ("t", vec![0.0, 1.0, 2.0], 1),
            (
                "positions",
                vec![0.0, 100.0, 0.0, 0.0, -11900.0, 50.0, 0.0, -23900.0, 0.0],
                3,
            ),
            ("attitudes", [q0, q1, q2].concat(), 4),
            ("angles", vec![-4.0], 1),
            ("trace.height", vec![0.0, 0.05, 0.0], 1),
        ]
    }

    fn decode(m: MotionMeta, a: &[(&'static str, Vec<f32>, u64)]) -> Result<MotionTrack, String> {
        let out: Vec<Outgoing<'_>> = a.iter().map(|(n, v, w)| Outgoing::f32s(n, v, *w)).collect();
        let (metas, buffers) = metas(&out);
        MotionTrack::decode(m, &metas, &buffers).map_err(|e| e.to_string())
    }

    #[test]
    fn the_documented_layer_parses_with_its_defaults() {
        let l: crate::protocol::LayerData = serde_json::from_value(json!({
            "id": "motion", "kind": "motion",
            "motion": {"axis": {"quantity": "speed", "unit": "m/s", "label": "Speed"},
                       "samples": 2, "camera": "right",
                       "frame": {"forward": [0, -1, 0], "up": [0, 0, 1], "right": [1, 0, 0],
                                 "pivot": [0, 4, 4]},
                       "playback": {"start": 12.1, "rates": [0.25, 0.5, 1], "rate": 0.25},
                       "scrubber": {"zones": [{"from": 7.7, "to": 9, "label": "Stalls", "tone": "error"}],
                                    "lines": ["a", "b"]},
                       "forces": [{"id": "lift", "label": "Lift", "unit": "N",
                                   "direction": [0, 0, 1], "tone": "good"}],
                       "markers": [{"id": "cg", "label": "CG", "at": [0, 4, 4]}],
                       "airflow": [0, 1, 0]}
        }))
        .unwrap();
        assert_eq!(l.kind, crate::protocol::LayerKind::Motion);
        let m = l.motion.unwrap();
        assert!(!m.is_time());
        assert_eq!(m.group_or("motion"), "motion");
        assert_eq!(m.camera, Some(CameraHint::Right));
        assert_eq!(m.playback.choices(), vec![0.25, 0.5, 1.0]);
        assert_eq!(m.playback.first_rate(), 0.25);
        assert_eq!(m.playback.end, End::Stop);
        assert_eq!(m.scrubber.unwrap().zones[0].tone, Tone::Error);
        assert_eq!(m.forces[0].tone, Tone::Good);
        // a bare playback: ½×, 1×, 2×, from 1×
        let p = PlaybackSpec::default();
        assert_eq!(p.choices(), DEFAULT_RATES.to_vec());
        // a starting rate not among the choices is offered too
        let p: PlaybackSpec = serde_json::from_value(json!({"rate": 0.25})).unwrap();
        assert_eq!(p.choices(), vec![0.25, 0.5, 1.0, 2.0]);
        // the metadata goes back out as it came
        let back: MotionMeta =
            serde_json::from_value(serde_json::to_value(meta()).unwrap()).unwrap();
        assert_eq!(back, meta());
    }

    /// A whole example parses.
    #[test]
    fn the_documented_motion_parses() {
        let l: crate::protocol::LayerData = serde_json::from_value(json!(
            {"id": "motion", "kind": "motion", "motion": {
              "group": "motion", "title": "Phugoid", "track": "mode",
              "axis": {"quantity": "time", "unit": "s", "label": "Time"}, "samples": 1204,
              "camera": "side",
              "playback": {"start": 0, "rate": 1, "rates": [0.5, 1, 2], "end": "stop", "play": true},
              "frame": {"forward": [0, -1, 0], "up": [0, 0, 1], "right": [-1, 0, 0],
                        "pivot": [0, 4, 4], "level": 4, "speed": 12.0},
              "surfaces": [{"name": "Elevon R", "hinge": [[-110, 154, 3], [-410, 262, 18]],
                            "bodies": ["Loft003"]}],
              "ghosts": [1.43, 2.86], "trail": {"fade": 11.5},
              "traces": [{"id": "height", "label": "Height", "unit": "m"}],
              "caption": {"title": "Phugoid", "lines": ["a slow swoop every 5.7 s",
                          "Started 2 m/s too fast"], "tone": "info"},
              "notes": [{"at": 40.1, "text": "Stopped at ..."}],
              "exaggerated": {"factor": 3},
              "lane": {"index": 1, "name": "002 · CG 8 mm back", "offset": [-1800, 0, 0]},
              "marks": [{"at": 1.0, "label": "Hit", "tone": "warning"}],
              "scrubber": {"zones": [{"from": 7.7, "to": 9.0, "label": "Stalls", "tone": "error"}],
                           "lines": ["..."]},
              "forces": [{"id": "lift", "label": "Lift", "unit": "N", "direction": [0, 0, 1],
                          "tone": "good"}],
              "markers": [{"id": "cg", "label": "CG", "at": [0, 4, 4]}],
              "airflow": [0, 1, 0],
              "wind": {"direction": [-1, 0, 0], "label": "gust, 3 m/s", "strength": 3}
            }}
        ))
        .unwrap();
        let m = l.motion.unwrap();
        assert_eq!(m.playback.end, End::Stop);
        assert_eq!(m.surfaces[0].bodies, ["Loft003"]);
        assert_eq!(m.lane.as_ref().unwrap().index, 1);
        assert_eq!(m.exaggerated.as_ref().unwrap().factor, 3.0);
        assert_eq!(m.wind.as_ref().unwrap().label, "gust, 3 m/s");
        assert_eq!(m.frame.speed, Some(12.0));
        // only the axis, the samples and the frame are needed
        let bare: MotionMeta = serde_json::from_value(json!({
            "axis": {"quantity": "time"}, "samples": 2,
            "frame": {"forward": [0, -1, 0], "up": [0, 0, 1], "right": [-1, 0, 0], "pivot": [0, 0, 0]}
        }))
        .unwrap();
        assert!(bare.is_time() && bare.camera.is_none() && bare.surfaces.is_empty());
    }

    #[test]
    fn a_track_decodes_and_samples_between_its_samples() {
        let t = decode(meta(), &arrays()).unwrap();
        assert_eq!((t.len(), t.start(), t.end(), t.first()), (3, 0.0, 2.0, 0.0));
        // positions linearly
        let p = t.pose(0.5, false);
        assert!(close3(p.position, [0.0, -5900.0, 25.0]), "{p:?}");
        // attitudes by slerp: half way is 5° nose up
        let half = t.pose(0.5, false).attitude;
        let d = half[0] * pitch(5.0)[0] + half[2] * pitch(5.0)[2];
        assert!(close(d.abs(), 1.0), "{half:?}");
        // past the ends: held there
        assert_eq!(t.pose(-3.0, false), t.pose_at(0, false));
        assert_eq!(t.pose(7.0, false), t.pose_at(2, false));
        // one angle for every sample, a trace a sample
        assert_eq!(t.angle(1.3, 0), -4.0);
        assert!(close(t.trace_at(0, 1.5).unwrap(), 0.025));
        assert_eq!(t.trace(0).unwrap().len(), 3);
        // the trail: the samples passed, then the playhead's place
        let trail = t.trail(1.5, false);
        assert_eq!(trail.len(), 3);
        assert_eq!(trail[2].0, 1.5);
        assert!(close3(trail[2].1, t.pose(1.5, false).position));
        // ghosts once passed, notes once reached
        assert_eq!(t.ghosts_passed(1.0), vec![0.5]);
        assert_eq!(t.ghosts_passed(2.0), vec![0.5, 1.5]);
        assert_eq!(t.note(0.9), None);
        assert_eq!(t.note(1.2), Some("climbing"));
        assert_eq!(t.nearest(1.6), 2);
    }

    #[test]
    fn broken_tracks_are_refused_with_a_reason() {
        let mut a = arrays();
        a[1].1.truncate(6);
        assert!(decode(meta(), &a).unwrap_err().contains("coordinates"));
        let mut a = arrays();
        a[2].1[0] = 3.0;
        assert!(decode(meta(), &a).unwrap_err().contains("unit quaternion"));
        let mut a = arrays();
        a[0].1 = vec![0.0, 2.0, 1.0];
        assert!(decode(meta(), &a).unwrap_err().contains("increase"));
        let mut a = arrays();
        a.pop();
        assert!(decode(meta(), &a).unwrap_err().contains("trace.height"));
        let mut m = meta();
        m.samples = 4;
        assert!(decode(m, &arrays()).unwrap_err().contains("samples"));
        let mut m = meta();
        m.exaggerated = Some(Exaggerated { factor: 3.0 });
        assert!(decode(m, &arrays()).unwrap_err().contains("exaggerated"));
    }

    #[test]
    fn exaggerated_poses_and_a_lane_offset() {
        let mut m = meta();
        m.exaggerated = Some(Exaggerated { factor: 3.0 });
        m.lane = Some(Lane {
            index: 1,
            name: "002".into(),
            offset: [900.0, 0.0, 0.0],
        });
        let mut a = arrays();
        a.push((
            "exaggerated.positions",
            vec![0.0, 100.0, 0.0, 0.0, -11900.0, 150.0, 0.0, -23900.0, 0.0],
            3,
        ));
        let q = [pitch(0.0), pitch(30.0), pitch(60.0)].concat();
        a.push((
            "exaggerated.attitudes",
            q.iter().map(|v| *v as f32).collect(),
            4,
        ));
        let t = decode(m, &a).unwrap();
        assert!(t.has_exaggerated());
        assert!(close3(t.pose(1.0, true).position, [900.0, -11900.0, 150.0]));
        assert!(close3(t.pose(1.0, false).position, [900.0, -11900.0, 50.0]));
        let (lo, hi) = t.extent(false);
        assert!(close3(lo, [900.0, -23900.0, 0.0]) && close3(hi, [900.0, 100.0, 50.0]));
    }

    /// The scrubber's zones and readout at a speed, one position for all.
    #[test]
    fn a_scrubbed_axis_reads_its_zone_and_line() {
        let m: MotionMeta = serde_json::from_value(json!({
            "axis": {"quantity": "speed", "unit": "m/s"}, "samples": 3,
            "frame": {"forward": [0, -1, 0], "up": [0, 0, 1], "right": [1, 0, 0], "pivot": [0, 4, 4]},
            "scrubber": {"zones": [{"from": 8, "to": 9, "label": "Stalls", "tone": "error"},
                                   {"from": 9, "to": 10, "label": "Slow", "tone": "warning"}],
                         "lines": ["stalls", "slow", "slow too"]},
            "forces": [{"id": "drag", "label": "Drag", "direction": [0, 1, 0]}]
        }))
        .unwrap();
        let q = [pitch(12.0), pitch(9.0), pitch(7.0)].concat();
        let a = vec![
            ("t", vec![8.0, 9.0, 10.0], 1),
            ("positions", vec![0.0, 4.0, 4.0], 3),
            ("attitudes", q.iter().map(|v| *v as f32).collect(), 4),
            ("force.drag", vec![0.5, 0.6, 0.8], 1),
        ];
        let t = decode(m, &a).unwrap();
        assert_eq!(t.zone(8.5).unwrap().label, "Stalls");
        assert_eq!(t.zone(9.0).unwrap().label, "Slow");
        assert_eq!(
            t.zone(10.0).unwrap().label,
            "Slow",
            "the top end is the last zone's"
        );
        assert_eq!(t.line(9.6), Some("slow too"));
        assert!(close(t.force_at(0, 9.5).unwrap(), 0.7));
        // one place: every pose there, no trail
        assert_eq!(t.pose(9.5, false).position, [0.0, 4.0, 4.0]);
        assert!(t.trail(9.5, false).is_empty());
    }

    #[test]
    fn poses_and_hinges_as_matrices() {
        // a quarter turn about +y (x goes to −z) about a pivot, the pivot
        // moved up a metre
        let pose = Pose {
            position: [0.0, 0.0, 1000.0],
            attitude: axis_angle([0.0, 1.0, 0.0], std::f64::consts::FRAC_PI_2),
        };
        let pivot = [10.0, 0.0, 0.0];
        let p = [20.0, 5.0, 0.0];
        let placed = pose.place(pivot, 1.0, p);
        assert!(close3(placed, [0.0, 5.0, 990.0]), "{placed:?}");
        let m = pose.matrix(pivot, 1.0);
        assert!(close3(transform_point(&m, p), placed));
        // drawn twice the size about the pivot
        assert!(close3(
            transform_point(&pose.matrix(pivot, 2.0), p),
            [0.0, 10.0, 980.0]
        ));
        // a hinge along +x: 90° turns +y to +z, points on it stay
        let h = hinge_matrix([[0.0, 10.0, 0.0], [5.0, 10.0, 0.0]], 90.0);
        assert!(close3(
            transform_point(&h, [3.0, 10.0, 0.0]),
            [3.0, 10.0, 0.0]
        ));
        assert!(close3(
            transform_point(&h, [3.0, 11.0, 0.0]),
            [3.0, 10.0, 1.0]
        ));
        // composed: the hinge first, then the pose
        let both = mat_mul(&m, &h);
        let q = [3.0, 11.0, 0.0];
        let want = transform_point(&m, transform_point(&h, q));
        assert!(close3(transform_point(&both, q), want));
    }

    #[test]
    fn slerp_takes_the_short_way_at_a_steady_rate() {
        let a = pitch(170.0);
        let b = pitch(-170.0).map(|v| -v); // the same turn as -170°, other side
        let mid = slerp(a, b, 0.5);
        // half way between 170° and 190° is 180°
        let want = pitch(180.0);
        let d: f64 = (0..4).map(|k| mid[k] * want[k]).sum();
        assert!(close(d.abs(), 1.0), "{mid:?}");
        // a quarter of a 40° turn is 10°
        let q = slerp(pitch(0.0), pitch(40.0), 0.25);
        let d: f64 = (0..4).map(|k| q[k] * pitch(10.0)[k]).sum();
        assert!(close(d.abs(), 1.0));
        assert!(close(norm4(q), 1.0));
    }
}
