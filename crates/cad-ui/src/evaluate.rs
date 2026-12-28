//! Evaluating the part without changing it, the Evaluate
//! tab, without GPUI: Measure, Mass Properties, Section View and
//! Draft Analysis. Nothing here is a feature or an undo step.
//!
//! - **Measure**: picks accumulate while it is open (a click adds a face,
//!   edge or vertex, or takes it out again; a click on nothing clears
//!   them; Esc closes). One pick says its size (`shape.measure`, the
//!   property panel's); two say how far apart they are, at their nearest
//!   (`shape.distance`) and centre to centre, with dX, dY, dZ, and the
//!   angle between them; more say their total length or area.
//! - **Mass Properties**: each body's volume, area, centre and inertia
//!   at unit density from the engine (`part.mass_properties`), weighed
//!   here by its material's density (`cad-core` materials) and put
//!   together about the part's centre of mass (`cad_core::mass`); a body with no material has no mass, and the
//!   panel says so. Extensions ask for the same (`part.mass`). A body's
//!   mass and centre can be typed over its material's (as
//!   Flight's Weight and CG: faint as computed, a typed value overrides,
//!   clearing it goes back; `cad_core::mass::MassOverride`): each
//!   body's mass in the panel is its field, its centre three more under a
//!   disclosure; the engine keeps what is typed with the body's material
//!   (`part.set_bodies`), so it is saved and undone with it.
//! - **Section View**: a plane (a standard one, a made one, or a flat
//!   face) with an offset along it and a flip; the view cuts the bodies
//!   away beyond it and fills what it cuts (`cad-render`). It stays
//!   on when its panel closes, until Section View is pressed again. While
//!   its panel is open the plane has the shared gizmo: an
//!   arrow slides it along the reference's normal (the offset), two rings
//!   tilt it about the point slid to (Tilt about the reference's first
//!   axis, then Turn about its second as Tilt leaves it: a gimbal's), the
//!   cut following at once; typed, the same values move the gizmo. The
//!   three values stay apart: tilting never changes the offset.
//! - **Draft Analysis**: a direction of pull (a plane,
//!   a flat face's normal or a straight edge, reversed at will) and a draft
//!   angle; the view colours each face by its draft against the pull,
//!   pixel by pixel (`cad-render`'s `DraftAnalysis`): positive,
//!   requires draft, negative. As Section View it starts at a plane (the
//!   Top Plane, pulling up) unless one is selected, and stays on when its
//!   panel closes, until pressed again.
//! - **Part Performance**: what the part costs to build
//!   and to draw. Time Rebuild rebuilds it whole apart from its own results
//!   (`part.performance`), each feature timed, holding the app as Rebuild
//!   does, Stop offered; the panel shows the rebuild's time, the features
//!   timed and the triangles drawn, the slowest features each with a bar
//!   against the slowest (the first ten, Show All for the rest) and the
//!   bodies by their triangles. A row's click selects it. A change to the
//!   part marks the times out of date until timed again. In an assembly
//!   it lists each part at each Mesh Quality with its
//!   uses and their triangles; a right-click sets their Mesh Quality
//!   (`menus::performance_use`).
//!
//! One floating panel at a time (`evaluate_panels.rs`).

use crate::app_state::{AppState, KernelReply, Mode, OpenDocument, block, human_text};
use crate::busy::Task;
use crate::part_state::PartField;
use cad_core::document::BodyKind;
use cad_core::ids::{DocId, ElementName, ObjectName};
use cad_core::mass::{self, MassBody, MassOverride, PrintAxis, Printed, Tensor};
use cad_core::materials::Library;
use cad_core::measure;
use cad_core::selection::SelectionItem;
use cad_core::units::{Quantity, Units, Vars};
use cad_protocol::evaluate::{
    DistanceParams, DistanceResult, MassPropertiesParams, MassPropertiesResult, PerformanceParams,
    PerformanceResult,
};
use cad_protocol::methods::shape::{ElementInfo, Form};
use cad_words::Shown;
use cad_words::ui::evaluate as words;
use glam::DVec3;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::BTreeSet;

/// How near a press must be to one of Point to Point's points to drag it,
/// px: its dot's radius and a little more.
const POINT_REACH_PX: f64 = 10.0;

/// The floating panel open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvalPanel {
    Measure,
    Mass,
    Section,
    Draft,
    /// Every bend of each sheet body (`sheet_bends`).
    Bends,
    /// What would come back wrong from the shop (`sheet_checks`).
    SheetChecks,
    /// What overlaps (`interference`): an assembly's too.
    Interference,
    /// What the part costs to rebuild and to draw: each
    /// feature's time in a full rebuild, timed when asked, and each body's
    /// triangles.
    Performance,
}

/// How Measure takes clicks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MeasureMode {
    /// Faces, edges and vertices, each click adding one or taking it out.
    #[default]
    Elements,
    /// Two points anywhere on the model, either dragged over it: for what
    /// has no edge or vertex where it is wanted (a complex surface).
    Points,
}

impl MeasureMode {
    /// As `evaluate.measure_mode` names it.
    pub fn id(self) -> &'static str {
        match self {
            MeasureMode::Elements => "elements",
            MeasureMode::Points => "points",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "elements" => Some(MeasureMode::Elements),
            "points" => Some(MeasureMode::Points),
            _ => None,
        }
    }
}

/// A face, edge or vertex of the part, as the selection names it.
pub type Pick = (ObjectName, ElementName);

/// The view's evaluation state (not saved, not undone).
#[derive(Clone, Debug, Default)]
pub struct Evaluate {
    pub panel: Option<EvalPanel>,
    /// Measure: the two picks the distance is between, and the engine's
    /// answer once it comes.
    pub distance: Option<(Pick, Pick, Option<DistanceResult>)>,
    /// In an assembly, where the two picks' components were when that
    /// distance was asked: one moved since (a drag, a mate
    /// solved) asks again.
    pub distance_placed: Vec<cad_core::assembly::Placement>,
    /// Measure's way of picking: faces, edges and vertices,
    /// or two points anywhere on the model.
    pub measure_mode: MeasureMode,
    /// Point to Point's two points, where they were put on the model.
    pub points: [Option<DVec3>; 2],
    /// In an assembly, the component each point was put on and where that
    /// component was then: a point moves with its component.
    pub points_on: [Option<(ObjectName, cad_core::assembly::Placement)>; 2],
    /// The point being dragged over the model.
    pub point_drag: Option<usize>,
    /// The point the pointer is over, lit to say it drags.
    pub point_hover: Option<usize>,
    /// Mass Properties as the engine last gave them.
    pub mass: Option<MassPropertiesResult>,
    /// Why the engine could not give them, said under the panel's
    /// heading (it said Measuring… for good).
    pub mass_error: Option<cad_words::Text>,
    /// The part changed since `mass` was given: a drawing showing it asks
    /// again for its `{{mass}}`.
    pub mass_stale: bool,
    /// What `mass` was last asked of.
    pub mass_weighed: Option<Weighed>,
    /// Part Performance's last timed rebuild.
    pub performance: Option<PerformanceResult>,
    /// Why timing it failed.
    pub performance_error: Option<cad_words::Text>,
    /// A timed rebuild runs.
    pub timing: bool,
    /// The part changed since it was timed.
    pub performance_stale: bool,
    /// Every row of its lists, not their first.
    pub performance_all: bool,
    /// Why measuring between two picks failed, if it did.
    pub error: Option<cad_words::Text>,
    /// The section view, on while there is one.
    pub section: Option<Section>,
    /// The kept section the one on is, as it was kept:
    /// none while it is one not kept, or one changed since.
    pub section_kept: Option<cad_core::section_views::SectionId>,
    /// The Section tool, while its panel is open: what
    /// Cancel puts back, and the kept section it edits.
    pub section_tool: Option<SectionTool>,
    /// A Precise section's cut, the engine's.
    pub section_cut: crate::section_cut::SectionCut,
    /// Draft Analysis, on while there is one.
    pub draft: Option<Draft>,
    /// Wireframe: the bodies' edges alone, hidden ones
    /// faint. What shows, never saved.
    pub wireframe: bool,
    /// The section as it was before a value of it was typed into, shown
    /// as typed: back to it on Esc.
    pub before_typing: Option<Section>,
    /// Bend Data as the engine last gave it, and why it could not.
    pub bends: Option<cad_protocol::methods::part::BendsResult>,
    pub bends_error: Option<cad_words::Text>,
    /// What the Sheet Checks panel shows, and which of its findings is chosen: which
    /// sheet in its list, and which of that sheet's.
    pub checks: Option<cad_protocol::methods::part::SheetChecksResult>,
    pub checks_error: Option<cad_words::Text>,
    pub check_chosen: Option<(usize, usize)>,
    /// What Interference Analysis found and shows.
    pub interference: crate::interference::Interference,
    /// The bend chosen in its panel: lit, and its rule shown to change.
    pub bend_chosen: Option<u64>,
    /// The body whose panel row is asking which material's table.
    pub table_asked: Option<ObjectName>,
    /// Mass Properties: the bodies whose centre shows, by lasting id.
    pub open_bodies: BTreeSet<ObjectName>,
    /// Mass properties were asked and nothing is kept of them yet: the
    /// answer is out (the properties pane's body; a
    /// drawing's `{{mass}}`), or the pane's ask failed.
    /// Asked once until the part changes: an answer is kept in `mass`,
    /// the pane's failure keeps this set, a drawing's unanswered ask
    /// clears it.
    pub mass_asked: bool,
    /// The engine could not weigh the part as it is: the Properties
    /// panel's physical properties do not ask again until it changes.
    pub mass_unanswered: bool,
}

/// The Section tool's own: what showed when it opened,
/// which Cancel puts back, and the kept section it edits, which OK writes.
#[derive(Clone, Debug, PartialEq)]
pub struct SectionTool {
    pub before: Option<Section>,
    pub before_kept: Option<cad_core::section_views::SectionId>,
    pub editing: Option<cad_core::section_views::SectionId>,
}

/// A section view: where it cuts and which side goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub reference: SectionRef,
    /// Fast (the view's own cut) or Precise (the engine's cut faces).
    pub mode: cad_core::section_views::SectionMode,
    /// mm along the reference's normal.
    pub offset: f64,
    /// The other side goes.
    pub flipped: bool,
    /// Degrees: Tilt about the reference's first axis, then Turn about its
    /// second as Tilt left it.
    pub tilt: [f64; 2],
    /// Where on the reference its gizmo sits, from the reference's origin
    /// (square to its normal): over the middle of the part when it was
    /// placed. It tilts about there, slid by the offset.
    pub drift: DVec3,
}

/// Draft Analysis: the way the part leaves its mould
/// and the least draft a face may have.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub pull: PullRef,
    /// Pulled the other way.
    pub reversed: bool,
    /// Degrees, 0 to under 90.
    pub angle: f64,
}

/// What a draft's pull is taken from.
#[derive(Clone, Debug, PartialEq)]
pub enum PullRef {
    /// A plane of the part, standard or made: along the normal it is seen
    /// from (the Top Plane's up), following the plane.
    Plane(ObjectName),
    /// A flat face's normal (out of the material) or a straight edge's
    /// direction, as it was when picked.
    Fixed { label: String, direction: [f64; 3] },
}

/// The draft angle to start from.
pub const DRAFT_ANGLE: f64 = 1.0;

impl Draft {
    pub fn new(pull: PullRef) -> Self {
        Self {
            pull,
            reversed: false,
            angle: DRAFT_ANGLE,
        }
    }

    /// The pull (unit, the part's frame), reversed as set.
    pub fn direction(&self, d: &OpenDocument) -> Option<DVec3> {
        let n = match &self.pull {
            PullRef::Plane(name) => d.plane_frame(name)?[3],
            PullRef::Fixed { direction, .. } => DVec3::from_array(*direction),
        }
        .try_normalize()?;
        Some(if self.reversed { -n } else { n })
    }

    /// What the pull is taken from, as the panel says it.
    pub fn label(&self, d: &OpenDocument) -> String {
        match &self.pull {
            PullRef::Plane(name) => d
                .plane_label(name)
                .map(str::to_owned)
                .unwrap_or_else(|| name.to_string()),
            PullRef::Fixed { label, .. } => shown_label(label),
        }
    }
}

/// What a gizmo drag of a section starts from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SectionStart {
    offset: f64,
    tilt: [f64; 2],
}

/// What a section's plane is placed by.
#[derive(Clone, Debug, PartialEq)]
pub enum SectionRef {
    /// A plane of the part, standard or made: it follows the plane.
    Plane(ObjectName),
    /// One of an assembly's own standard planes: an
    /// assembly has no part's planes, its own being where the standard
    /// ones are.
    Standard(cad_core::document::OriginPlane),
    /// A flat face, as it was when picked (a face's name changes with
    /// edits; the cut stays where it was put).
    Face {
        label: String,
        origin: [f64; 3],
        normal: [f64; 3],
    },
}

impl Section {
    /// At `reference`, untilted, its gizmo over the middle of the part.
    pub fn at(reference: SectionRef, d: &OpenDocument) -> Self {
        let mut s = Self {
            reference,
            mode: Default::default(),
            offset: 0.0,
            flipped: false,
            tilt: [0.0; 2],
            drift: DVec3::ZERO,
        };
        if let (Some([o, _, _, n]), Some([lo, hi])) = (s.frame(d), d.scene.bounds()) {
            let middle = (DVec3::from(lo.map(f64::from)) + DVec3::from(hi.map(f64::from))) * 0.5;
            let rel = middle - o;
            s.drift = rel - n * rel.dot(n);
        }
        s
    }

    /// The reference's origin, its two axes and its normal (unit).
    fn frame(&self, d: &OpenDocument) -> Option<[DVec3; 4]> {
        let (o, u, n) = match &self.reference {
            SectionRef::Plane(name) => {
                let f = d.plane_frame(name)?;
                (f[0], f[1], f[3])
            }
            SectionRef::Standard(p) => {
                let f = p.frame().map(DVec3::from_array);
                (f[0], f[1], f[3])
            }
            SectionRef::Face { origin, normal, .. } => {
                let n = DVec3::from_array(*normal);
                (DVec3::from_array(*origin), n.any_orthonormal_vector(), n)
            }
        };
        let n = n.try_normalize()?;
        let u = (u - n * u.dot(n)).try_normalize()?;
        Some([o, u, n.cross(u), n])
    }

    /// How it is tilted: Tilt about the first axis, Turn about the second
    /// as Tilt leaves it.
    fn turned(&self, f: &[DVec3; 4]) -> glam::DQuat {
        glam::DQuat::from_axis_angle(f[1], self.tilt[0].to_radians())
            * glam::DQuat::from_axis_angle(f[2], self.tilt[1].to_radians())
    }

    /// Its normal (not flipped) and the axes its rings turn about: Tilt's
    /// (the reference's first) and Turn's (the second, as Tilt left it).
    fn axes(&self, d: &OpenDocument) -> Option<(DVec3, [DVec3; 2])> {
        let f = self.frame(d)?;
        let q = self.turned(&f);
        let tilt = glam::DQuat::from_axis_angle(f[1], self.tilt[0].to_radians());
        Some((q * f[3], [f[1], tilt * f[2]]))
    }

    /// Where its gizmo is, and what it tilts about: the point over the
    /// middle of the part, slid by the offset along the reference's
    /// normal.
    fn centre(&self, d: &OpenDocument) -> Option<DVec3> {
        let f = self.frame(d)?;
        Some(f[0] + self.drift + f[3] * self.offset)
    }

    /// The way its arrow slides it: the reference's normal, towards the
    /// side cut away.
    fn slide(&self, d: &OpenDocument) -> Option<DVec3> {
        let n = self.frame(d)?[3];
        Some(if self.flipped { -n } else { n })
    }

    /// Where it cuts: a point of the plane and the normal of the side cut
    /// away. A plane's normal is the side it is seen from (Front's, -Y),
    /// so the part is cut open towards the view that plane names;
    /// a face's is out of the material.
    pub fn plane(&self, d: &OpenDocument) -> Option<(DVec3, DVec3)> {
        let (normal, _) = self.axes(d)?;
        let origin = self.centre(d)?;
        Some((origin, if self.flipped { -normal } else { normal }))
    }

    /// Its plane as the view outlines it while its panel is open: the corners of the rectangle round the part's box
    /// as the plane sees it, a little outside it.
    pub fn outline(&self, d: &OpenDocument) -> Option<[DVec3; 4]> {
        let f = self.frame(d)?;
        let q = self.turned(&f);
        let [lo, hi] = d.scene.bounds()?;
        let (centre, u, v) = (self.centre(d)?, q * f[1], q * f[2]);
        // the part's box as the plane sees it, a little round it
        let (mut a, mut b) = ([f64::MAX; 2], [f64::MIN; 2]);
        for i in 0..8 {
            let corner = DVec3::new(
                f64::from(if i & 1 == 0 { lo[0] } else { hi[0] }),
                f64::from(if i & 2 == 0 { lo[1] } else { hi[1] }),
                f64::from(if i & 4 == 0 { lo[2] } else { hi[2] }),
            ) - centre;
            for (k, axis) in [u, v].into_iter().enumerate() {
                a[k] = a[k].min(corner.dot(axis));
                b[k] = b[k].max(corner.dot(axis));
            }
        }
        let margin = 0.04 * (b[0] - a[0]).max(b[1] - a[1]).max(1.0);
        let (a, b) = (a.map(|x| x - margin), b.map(|x| x + margin));
        let at = |x: f64, y: f64| centre + u * x + v * y;
        Some([
            at(a[0], a[1]),
            at(b[0], a[1]),
            at(b[0], b[1]),
            at(a[0], b[1]),
        ])
    }

    /// Tilt (`which` 0) or Turn (1) to `degrees`, about its gizmo: the
    /// plane keeps going through it.
    pub fn set_tilt(&mut self, which: usize, degrees: f64) {
        self.tilt[which] = degrees;
    }

    /// What it is placed by, as the panel says it.
    pub fn label(&self, d: &OpenDocument) -> String {
        match &self.reference {
            SectionRef::Plane(name) => d
                .plane_label(name)
                .map(str::to_owned)
                .unwrap_or_else(|| name.to_string()),
            SectionRef::Standard(p) => p.shown_name().to_owned(),
            SectionRef::Face { label, .. } => shown_label(label),
        }
    }
}

/// An evaluation the engine answered.
#[derive(Clone, Debug)]
pub enum EvalReply {
    Distance {
        a: Pick,
        b: Pick,
        result: DistanceResult,
    },
    Mass(MassPropertiesResult),
    /// Mass Properties failed: said in its panel.
    MassFailed(cad_words::Text),
    /// Part Performance's timed rebuild, or why it failed.
    Performance(Result<PerformanceResult, cad_words::Text>),
    Failed(cad_words::Text),
    /// What a drawing asked for its `{{mass}}` did not come: the field
    /// stays as it was until the part changes.
    MassUnanswered,
    Bends(cad_protocol::methods::part::BendsResult),
    BendsFailed(cad_words::Text),
    SheetChecks(cad_protocol::methods::part::SheetChecksResult),
    SheetChecksFailed(cad_words::Text),
    /// Pairs compared, of the run numbered so.
    Interference {
        run: u64,
        result: Result<cad_protocol::evaluate::InterferencesResult, cad_words::Text>,
    },
    /// What the pair chosen shares.
    /// A Precise section's cut, made for `key`, and what could not be cut.
    SectionCut {
        key: crate::section_cut::CutKey,
        result: Result<
            (
                std::sync::Arc<cad_protocol::attachments::TessellatedShape>,
                Vec<ObjectName>,
            ),
            cad_words::Text,
        >,
    },
    InterferenceMesh {
        pair: crate::interference::Pair,
        mesh: Result<std::sync::Arc<cad_protocol::attachments::TessellatedShape>, cad_words::Text>,
    },
}

// ------------------------------------------------------------- measure

/// One line of what Measure says.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub label: &'static str,
    pub value: String,
}

fn reading(label: &'static str, value: String) -> Reading {
    Reading { label, value }
}

/// Which distance a row of Measure's panel and a line in the view is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gauge {
    /// The engine's, between the two picks at their nearest.
    Shortest,
    /// Between their centres, a round pick's centre or axis.
    Centre,
    /// Across a round pick to its far side.
    Longest,
    /// Point to Point's, between its two points.
    Points,
}

impl Gauge {
    /// Its row's label; `round` where a pick has a centre apart from
    /// itself, so the shortest is one of three.
    pub fn label(self, round: bool) -> &'static str {
        match self {
            Gauge::Shortest if round => words::MINIMUM_DISTANCE.text(),
            Gauge::Shortest | Gauge::Points => words::DISTANCE.text(),
            Gauge::Centre => words::CENTRE_DISTANCE.text(),
            Gauge::Longest => words::MAXIMUM_DISTANCE.text(),
        }
    }

    /// What its value is tagged with beside its line in the view, where
    /// there are several.
    pub fn tag(self) -> &'static str {
        match self {
            Gauge::Shortest => words::MIN.text(),
            Gauge::Centre => words::CENTRE.text(),
            Gauge::Longest => words::MAX.text(),
            Gauge::Points => "",
        }
    }
}

/// A distance Measure shows and the two points it runs between.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gauged {
    pub gauge: Gauge,
    pub ends: [DVec3; 2],
    /// mm: the engine's for the shortest, else between the ends.
    pub length: f64,
}

impl Gauged {
    fn between(gauge: Gauge, ends: [DVec3; 2]) -> Self {
        Self {
            gauge,
            ends,
            length: ends[0].distance(ends[1]),
        }
    }
}

/// What `info` is, as Measure's centre and longest distances read it
/// (`cad_core::measure`): none for what has neither a centre, an axis,
/// a line nor a plane (a cone, a spline).
pub fn pick_of(info: &ElementInfo) -> Option<measure::Pick> {
    let p = DVec3::from_array(info.position?);
    let dir = info.direction.map(DVec3::from_array);
    let arc = info.arc.map(|[start, middle, end]| measure::Arc {
        start: DVec3::from_array(start),
        middle: DVec3::from_array(middle),
        end: DVec3::from_array(end),
    });
    Some(match info.form {
        Form::Point => measure::Pick::Point(p),
        Form::Line => measure::Pick::Line {
            origin: p,
            direction: dir?,
        },
        Form::Plane => measure::Pick::Plane {
            origin: p,
            normal: dir?,
        },
        Form::Arc | Form::Circle => measure::Pick::Ring {
            centre: p,
            normal: dir?,
            radius: info.radius?,
            arc,
        },
        Form::Cylinder => measure::Pick::Tube {
            origin: p,
            axis: dir?,
            radius: info.radius?,
            ends: info.axis_ends.map(|e| e.map(DVec3::from_array)),
            arc,
        },
        Form::Sphere => measure::Pick::Ball {
            centre: p,
            radius: info.radius?,
        },
        _ => return None,
    })
}

/// Whether `info` has a centre apart from itself: a hole's face, a
/// circular edge, a sphere.
fn round(info: &ElementInfo) -> bool {
    pick_of(info).is_some_and(|p| p.round())
}

/// Two picks' distances in the order the panel lists them: the shortest
/// once the engine has said it, then, where either is round, between their
/// centres and the longest across them (all three at once,
/// never one to choose).
pub fn two_gauges(
    a: &ElementInfo,
    b: &ElementInfo,
    distance: Option<&DistanceResult>,
) -> Vec<Gauged> {
    let mut out = Vec::new();
    if let Some(d) = distance {
        out.push(Gauged {
            gauge: Gauge::Shortest,
            ends: d.points.map(DVec3::from_array),
            length: d.distance,
        });
    }
    if let (Some(p), Some(q)) = (pick_of(a), pick_of(b)) {
        if let Some(s) = measure::centre(&p, &q) {
            out.push(Gauged::between(Gauge::Centre, s.ends));
        }
        if let Some(s) = measure::longest(&p, &q) {
            out.push(Gauged::between(Gauge::Longest, s.ends));
        }
    }
    out
}

/// What `pick` is as Measure reads it: in an assembly its component's
/// element where the component is now (the engine says it in its part's own
/// frame), else as the engine said it. None until the engine
/// has said.
pub fn info_of<'a>(d: &'a OpenDocument, pick: &Pick) -> Option<Cow<'a, ElementInfo>> {
    let info = d.element_info.get(pick)?;
    // a Precise section's cut is where the assembly is already
    let Some(a) = d
        .state
        .assembly
        .as_ref()
        .filter(|_| !crate::section_cut::is_cut(&pick.0))
    else {
        return Some(Cow::Borrowed(info));
    };
    let at = a.component(&pick.0)?.placement;
    let point = |p: [f64; 3]| at.point(DVec3::from_array(p)).to_array();
    let mut placed = info.clone();
    placed.position = info.position.map(point);
    placed.direction = info
        .direction
        .map(|v| at.vector(DVec3::from_array(v)).to_array());
    placed.arc = info.arc.map(|a| a.map(point));
    placed.axis_ends = info.axis_ends.map(|a| a.map(point));
    Some(Cow::Owned(placed))
}

/// Each distance Measure shows now, with the two points it runs between:
/// its panel's rows and the view's lines alike. Two picks' (`two_gauges`),
/// or Point to Point's once both its points are down.
pub fn gauges(d: &OpenDocument) -> Vec<Gauged> {
    if d.evaluate.panel != Some(EvalPanel::Measure) {
        return vec![];
    }
    if d.evaluate.measure_mode == MeasureMode::Points {
        return match d.evaluate.points {
            [Some(a), Some(b)] => vec![Gauged::between(Gauge::Points, [a, b])],
            _ => vec![],
        };
    }
    let picks = picks(d);
    let [a, b] = picks.as_slice() else {
        return vec![];
    };
    let (Some(x), Some(y)) = (info_of(d, a), info_of(d, b)) else {
        return vec![];
    };
    two_gauges(&x, &y, measured(d, &picks))
}

/// The acute angle between two directions, degrees (which way a line or
/// an axis runs says nothing).
fn acute(a: DVec3, b: DVec3) -> f64 {
    let c = a.normalize().dot(b.normalize()).abs().min(1.0);
    c.acos().to_degrees()
}

/// What Measure says of its picks (in the order picked) and, for two,
/// the engine's distance between them.
pub fn readings(
    infos: &[&ElementInfo],
    distance: Option<&DistanceResult>,
    units: Units,
) -> Vec<Reading> {
    let mm = |v: f64| units.show(v, Quantity::Length);
    let area = |v: f64| units.show(v, Quantity::Area);
    let mut out = Vec::new();
    let delta = |out: &mut Vec<Reading>, d: DVec3| {
        out.push(reading("dX", mm(d.x.abs()).to_string()));
        out.push(reading("dY", mm(d.y.abs()).to_string()));
        out.push(reading("dZ", mm(d.z.abs()).to_string()));
    };
    match infos {
        [] => {}
        [info] => {
            if let Some(a) = info.area {
                out.push(reading(words::AREA.text(), area(a).to_string()));
            }
            if let Some(l) = info.length {
                out.push(reading(words::LENGTH.text(), mm(l).to_string()));
            }
            if let Some(r) = info.radius {
                out.push(reading(words::RADIUS.text(), mm(r).to_string()));
                out.push(reading(words::DIAMETER.text(), mm(2.0 * r).to_string()));
            }
            if let (Some(p), Form::Point) = (info.position, info.form) {
                out.push(reading("X", mm(p[0]).to_string()));
                out.push(reading("Y", mm(p[1]).to_string()));
                out.push(reading("Z", mm(p[2]).to_string()));
            } else if let (Some(p), Form::Arc | Form::Circle | Form::Sphere) =
                (info.position, info.form)
            {
                out.push(reading(
                    words::CENTRE.text(),
                    Shown::list([
                        units.number(p[0], Quantity::Length),
                        units.number(p[1], Quantity::Length),
                        mm(p[2]),
                    ])
                    .to_string(),
                ));
            }
        }
        [a, b] => {
            // the shortest, and where either is round the centre distance
            // and the longest, all three at once: a hole's
            // face and a vertex measure to the hole's axis and across it
            let gauges = two_gauges(a, b, distance);
            let round = round(a) || round(b);
            for g in &gauges {
                out.push(reading(g.gauge.label(round), mm(g.length).to_string()));
            }
            // parallel flat faces: how far apart along their normal
            if let (Form::Plane, Form::Plane) = (a.form, b.form)
                && let (Some(n), Some(m), Some(p), Some(q)) =
                    (a.direction, b.direction, a.position, b.position)
            {
                let (n, m) = (DVec3::from_array(n), DVec3::from_array(m));
                if acute(n, m) < 1e-6 {
                    let w = DVec3::from_array(q) - DVec3::from_array(p);
                    out.push(reading(
                        words::NORMAL_DISTANCE.text(),
                        mm(w.dot(n.normalize()).abs()).to_string(),
                    ));
                }
            }
            // dX, dY, dZ centre to centre where there are centres, else of
            // the nearest points
            let first = |g: Gauge| gauges.iter().find(|x| x.gauge == g);
            if let Some(g) = first(Gauge::Centre).or_else(|| first(Gauge::Shortest)) {
                delta(&mut out, g.ends[1] - g.ends[0]);
            }
            if let (Some(u), Some(v)) = (a.direction, b.direction) {
                let (u, v) = (DVec3::from_array(u), DVec3::from_array(v));
                let line = |f: Form| matches!(f, Form::Line);
                let plane = |f: Form| matches!(f, Form::Plane);
                // a line and a plane: from the plane, not from its normal
                let angle = if (line(a.form) && plane(b.form)) || (plane(a.form) && line(b.form)) {
                    90.0 - acute(u, v)
                } else {
                    acute(u, v)
                };
                out.push(reading(
                    words::ANGLE.text(),
                    units.show(angle, Quantity::Angle).to_string(),
                ));
            }
            match (a.length.zip(b.length), a.area.zip(b.area)) {
                (Some((x, y)), _) => {
                    out.push(reading(words::TOTAL_LENGTH.text(), mm(x + y).to_string()))
                }
                (_, Some((x, y))) => {
                    out.push(reading(words::TOTAL_AREA.text(), area(x + y).to_string()))
                }
                _ => {}
            }
        }
        many => {
            let lengths: Vec<f64> = many.iter().filter_map(|i| i.length).collect();
            let areas: Vec<f64> = many.iter().filter_map(|i| i.area).collect();
            if !lengths.is_empty() {
                out.push(reading(
                    words::TOTAL_LENGTH.text(),
                    mm(lengths.iter().sum()).to_string(),
                ));
            }
            if !areas.is_empty() {
                out.push(reading(
                    words::TOTAL_AREA.text(),
                    area(areas.iter().sum()).to_string(),
                ));
            }
        }
    }
    out
}

/// Picks the status bar measures at most: past this it says nothing,
/// rather than add up thousands every frame.
const STATUS_PICKS: usize = 500;

/// What the status bar says of the selection, from
/// what its measure already brought (`element_info`), so
/// a user with the Selection pane shut still reads it: an edge's length (an
/// arc's radius too), a face's area (a round one's radius); two picks how
/// far apart, from what each is alone (parallel flat faces along their
/// normal, two axes, two centres) and their angle where they are not
/// parallel; more their total length or area. Nothing until every pick is
/// measured, nor in a sketch or while Measure is open, which says it all.
pub fn status_readings(d: &OpenDocument) -> Vec<Reading> {
    if !matches!(d.mode, Mode::Model) || d.evaluate.panel == Some(EvalPanel::Measure) {
        return vec![];
    }
    let n = d.selection.items.len();
    if n == 0 || n > STATUS_PICKS {
        return vec![];
    }
    let picks = picks(d);
    if picks.len() != n {
        // a body, a plane or a sketch among them: nothing measured
        return vec![];
    }
    // each where its component is, in an assembly
    let mut placed = Vec::with_capacity(picks.len());
    for p in &picks {
        match info_of(d, p) {
            Some(i) => placed.push(i),
            None => return vec![],
        }
    }
    let infos: Vec<&ElementInfo> = placed.iter().map(|i| &**i).collect();
    let all = readings(&infos, None, d.units);
    let find = |label: &str| all.iter().find(|r| r.label == label);
    let mut out = Vec::new();
    match infos.as_slice() {
        [info] => {
            let wanted: &[&str] = match info.form {
                Form::Line | Form::Ellipse | Form::Freeform if info.length.is_some() => {
                    &[words::LENGTH.text()]
                }
                Form::Arc => &[words::LENGTH.text(), words::RADIUS.text()],
                Form::Circle => &[words::LENGTH.text(), words::DIAMETER.text()],
                Form::Cylinder | Form::Sphere => &[words::AREA.text(), words::RADIUS.text()],
                _ => &[words::AREA.text(), words::LENGTH.text()],
            };
            out.extend(wanted.iter().filter_map(|l| find(l)).cloned());
        }
        [..] if infos.len() == 2 => {
            // the one distance that means most for what they are
            let distance = [words::NORMAL_DISTANCE.text(), words::CENTRE_DISTANCE.text()]
                .iter()
                .find_map(|l| find(l));
            out.extend(distance.cloned());
            // their angle, unless it is none (parallel)
            let (a, b) = (infos[0], infos[1]);
            let turned = match (a.direction, b.direction) {
                (Some(u), Some(v)) => {
                    let acute = acute(DVec3::from_array(u), DVec3::from_array(v));
                    let flat = |f: Form| matches!(f, Form::Plane);
                    let line = |f: Form| matches!(f, Form::Line);
                    // a line and a plane: from the plane, as Measure says it
                    let angle = if (line(a.form) && flat(b.form)) || (flat(a.form) && line(b.form))
                    {
                        90.0 - acute
                    } else {
                        acute
                    };
                    angle.abs() > 1e-6
                }
                _ => false,
            };
            if turned && let Some(r) = find(words::ANGLE.text()) {
                out.push(r.clone());
            }
            if out.is_empty() {
                out.extend(
                    [words::TOTAL_LENGTH.text(), words::TOTAL_AREA.text()]
                        .iter()
                        .filter_map(|l| find(l))
                        .cloned(),
                );
            }
        }
        _ => out.extend(
            [words::TOTAL_LENGTH.text(), words::TOTAL_AREA.text()]
                .iter()
                .filter_map(|l| find(l))
                .cloned(),
        ),
    }
    out
}

/// Measure's distance in the view: the nearest points of
/// its two picks, and the distance to say beside the line between them;
/// none while the panel is shut or they touch.
pub fn callout(d: &OpenDocument) -> Option<([DVec3; 2], String)> {
    if d.evaluate.panel != Some(EvalPanel::Measure) {
        return None;
    }
    let r = measured(d, &picks(d))?;
    (r.distance > 1e-9).then(|| {
        (
            r.points.map(DVec3::from_array),
            d.units.show(r.distance, Quantity::Length).to_string(),
        )
    })
}

/// Where each of Measure's values goes beside its line in the view, px:
/// at `at` unless a value put before it is there, then below it, so values
/// on one line (a vertex to a hole: the shortest, the centre and the
/// longest all start at the vertex) never cover each other. `sizes` are
/// each value's width and height.
pub fn stack_labels(at: &[(f64, f64)], sizes: &[(f64, f64)]) -> Vec<(f64, f64)> {
    const GAP: f64 = 2.0;
    let mut order: Vec<usize> = (0..at.len()).collect();
    order.sort_by(|a, b| at[*a].1.total_cmp(&at[*b].1));
    let mut placed: Vec<(f64, f64, f64, f64)> = vec![];
    let mut out = at.to_vec();
    for i in order {
        let (x, mut y) = at[i];
        let (w, h) = sizes[i];
        // bounded: each pass moves it below one value at least
        for _ in 0..placed.len() {
            let Some(below) = placed
                .iter()
                .filter(|(px, py, pw, ph)| x < px + pw && *px < x + w && y < py + ph && *py < y + h)
                .map(|(_, py, _, ph)| py + ph + GAP)
                .reduce(f64::max)
            else {
                break;
            };
            y = below;
        }
        placed.push((x, y, w, h));
        out[i] = (x, y);
    }
    out
}

/// The distance between `picks`, the two Measure has now, once the
/// engine has said it: none while it is asked, or when what it said was
/// of others (a pair it does not ask of, picked since).
pub fn measured<'a>(d: &'a OpenDocument, picks: &[Pick]) -> Option<&'a DistanceResult> {
    d.evaluate
        .distance
        .as_ref()
        .filter(|(a, b, _)| picks.len() == 2 && a == &picks[0] && b == &picks[1])
        // in an assembly, of the components where they are now: one moved since is asked again
        .filter(|_| placements(d, picks) == d.evaluate.distance_placed)
        .and_then(|(_, _, r)| r.as_ref())
}

/// Where the components of `picks` are now, in an assembly; none in a part.
pub fn placements(d: &OpenDocument, picks: &[Pick]) -> Vec<cad_core::assembly::Placement> {
    let Some(a) = &d.state.assembly else {
        return vec![];
    };
    picks
        .iter()
        .filter_map(|p| a.component(&p.0).map(|c| c.placement))
        .collect()
}

/// The picks Measure works on: the selection's faces, edges and vertices.
pub fn picks(d: &OpenDocument) -> Vec<Pick> {
    d.selection
        .items
        .iter()
        .filter_map(|i| Some((i.object.clone(), i.element.clone()?)))
        .filter(|(_, e)| e.parse().is_some())
        .collect()
}

// --------------------------------------------------------------- mass

/// One body's mass properties as the panel shows them.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyMass {
    /// `Body::name`, the engine's.
    pub body: ObjectName,
    /// `Body::id`, the body's lasting one (what is typed is kept by it).
    pub id: ObjectName,
    pub label: String,
    pub kind: BodyKind,
    /// Its material's name (one the library lacks: as the body names it).
    pub material: Option<String>,
    /// kg/m³ over its whole volume, what is empty in it too, when it has a
    /// material the library knows.
    pub density: Option<f64>,
    /// mm³, a solid's.
    pub volume: Option<f64>,
    /// mm².
    pub area: f64,
    /// kg: a solid with a material, or a mass typed (a surface's too).
    pub mass: Option<f64>,
    /// kg: what its material gives, typed over or not.
    pub computed_mass: Option<f64>,
    /// mm: its centre of mass, the typed axes over the computed.
    pub centre: [f64; 3],
    /// mm: of its volume (a solid), of its area (a surface).
    pub computed_centre: [f64; 3],
    /// kg·mm² about `centre`, along the part's axes: a body with a mass.
    pub inertia: Option<Tensor>,
    /// What is typed over the material's.
    pub typed: Option<MassOverride>,
    /// A 3D printed one's: the axis it is printed along.
    pub print: Option<PrintAxis>,
}

impl BodyMass {
    /// Whether its mass, or its centre on an axis, is typed.
    pub fn mass_typed(&self) -> bool {
        self.typed.is_some_and(|o| o.mass.is_some())
    }

    pub fn centre_typed(&self, axis: usize) -> bool {
        self.typed.is_some_and(|o| o.centre[axis].is_some())
    }
}

/// The whole part's, from its bodies.
#[derive(Clone, Debug, PartialEq)]
pub struct PartMass {
    pub bodies: Vec<BodyMass>,
    /// kg, of the solids that have a material.
    pub mass: f64,
    /// mm³, every solid's.
    pub volume: f64,
    /// mm², every body's.
    pub area: f64,
    /// The centre of mass of the solids that have one; with none, the
    /// centre of the solids' volume.
    pub centre: Option<[f64; 3]>,
    /// kg·mm² about the centre of mass, along the part's axes: the
    /// weighed solids', each moved there by the parallel-axis rule. None
    /// when nothing has a mass.
    pub inertia: Option<Tensor>,
    /// Solids with no material (no mass), by name: the panel says so.
    pub unweighed: Vec<String>,
    /// A printed body's weight is on its way from the engine:
    /// among `unweighed` until then.
    pub waits: bool,
    /// Bodies weighed that are hidden, by name: the panel says it
    /// counts them: hidden bodies are weighed.
    pub hidden: Vec<String>,
}

/// What Mass Properties says of: the bodies selected,
/// when some are (in the Outliner, or by their faces); else the whole part. With how many of how many. A
/// face, edge or vertex picked selects its body.
pub fn chosen_mass(
    d: &OpenDocument,
    r: &MassPropertiesResult,
    lib: &Library,
) -> (PartMass, Option<(usize, usize)>) {
    let mut chosen = d.body_rows_selected();
    chosen.extend(d.picked_bodies());
    let of: Vec<_> = r
        .bodies
        .iter()
        .filter(|b| chosen.contains(&b.body))
        .cloned()
        .collect();
    if of.is_empty() || of.len() == r.bodies.len() {
        return (part_mass(d, r, lib), None);
    }
    let picked = (of.len(), r.bodies.len());
    let r = MassPropertiesResult {
        bodies: of,
        ..Default::default()
    };
    (bodies_mass(d, &r, lib, true), Some(picked))
}

/// What a part's or an assembly's weight hangs on besides a part's own shapes,
/// whose changes say so themselves (`evaluate_model_changed`): how its bodies
/// are 3D printed ([`MassPropertiesParams::printed`], `parts_printed`) and the
/// axis each is printed along, by its file in an assembly's parts; and an
/// assembly's parts, which of them it has, their shapes as they last changed
/// (`AssemblyView::part_generation`; none before the first came) and the
/// masses typed in them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Weighed {
    printed: std::collections::BTreeMap<ObjectName, Printed>,
    parts: std::collections::BTreeMap<String, Vec<Option<Printed>>>,
    along: Vec<(Option<std::path::PathBuf>, ObjectName, PrintAxis)>,
    shapes: std::collections::BTreeMap<String, Option<u64>>,
    typed: Vec<(std::path::PathBuf, ObjectName, MassOverride)>,
}

impl Weighed {
    fn of(d: &OpenDocument, p: &MassPropertiesParams) -> Weighed {
        let along =
            |file: Option<&std::path::PathBuf>, id: &ObjectName, o: Option<MassOverride>| {
                Some((file.cloned(), id.clone(), o?.print?))
            };
        let own = d.bodies().iter();
        let typed = p.typed.iter();
        // each part once, however many times it is used: this runs after
        // every command
        let used = d.state.assembly.iter().flat_map(|a| a.parts.keys());
        let shape = |key: &String| d.assembly.as_ref()?.part_generation.get(key).copied();
        Weighed {
            printed: p.printed.clone(),
            parts: p.parts_printed.clone(),
            along: own
                .filter_map(|b| along(None, &b.id, b.mass))
                .chain(typed.flat_map(|(file, bodies)| {
                    let each = bodies.iter();
                    each.filter_map(move |(id, o)| along(Some(file), id, Some(*o)))
                }))
                .collect(),
            shapes: used.map(|key| (key.clone(), shape(key))).collect(),
            typed: (p.typed.iter())
                .flat_map(|(file, of)| of.iter().map(|(id, o)| (file.clone(), id.clone(), *o)))
                .collect(),
        }
    }

    /// Whether what was weighed as `self` weighs the same as `now`: a part of
    /// an assembly gone from it is no longer asked about, and the first mesh
    /// of one is of the shape weighed already.
    fn still(&self, now: &Weighed) -> bool {
        let printed = self.printed == now.printed && self.parts == now.parts;
        let shapes = now.shapes.iter().all(|(key, shape)| {
            (self.shapes.get(key)).is_some_and(|was| was.is_none() || was == shape)
        });
        shapes
            && self.typed == now.typed
            && (self.none() && now.none() || printed && self.along == now.along)
    }

    /// Whether nothing is printed: then which way up changes nothing.
    fn none(&self) -> bool {
        self.printed.is_empty() && self.parts.is_empty()
    }
}

/// Says in `p` which of `d`'s bodies are 3D printed and how:
/// the engine works out where a print is empty, the materials being the app's.
fn printed_of(d: &OpenDocument, p: &mut MassPropertiesParams) {
    let Some(a) = &d.state.assembly else {
        let lib = d.library();
        p.printed = d
            .bodies()
            .iter()
            .filter_map(|b| {
                let print = lib.material(b.material.as_deref()?)?.printed()?;
                Some((b.name.clone(), *print))
            })
            .collect();
        return;
    };
    let showing = d.display.resolve(d.showing);
    // a part once, however many of it there are
    let mut read = std::collections::HashSet::new();
    for c in a.components.iter().filter(|c| !c.out() && !c.part.missing) {
        let key = c.part.key();
        if !read.insert(key.clone()) {
            continue;
        }
        let Some(linked) = d.assembly.as_ref().and_then(|v| v.linked.get(&key)) else {
            continue;
        };
        let of: Vec<Option<Printed>> = crate::assembly_state::drawn_of(showing, linked, c)
            .bodies
            .iter()
            .map(|b| {
                b.library
                    .material(b.material.as_deref()?)?
                    .printed()
                    .copied()
            })
            .collect();
        if of.iter().any(Option::is_some) {
            p.parts_printed.insert(key, of);
        }
    }
}

/// What a document's Mass Properties come to, a part's or an assembly's: a
/// drawing's `{{mass}}`.
pub fn whole_mass(d: &OpenDocument, r: &MassPropertiesResult) -> PartMass {
    match &d.state.assembly {
        Some(a) => components_mass(d, a, r, |_| true),
        None => part_mass(d, r, &d.library()),
    }
}

/// What each of an assembly's components is made of, each material once by its
/// name, and what it weighs once weighed: a bill of materials' columns.
pub fn made_and_weighed(
    d: &OpenDocument,
    a: &cad_core::assembly::Assembly,
) -> std::collections::BTreeMap<cad_core::ids::ObjectName, (Vec<String>, Option<f64>)> {
    let showing = d.display.resolve(d.showing);
    let mut out: std::collections::BTreeMap<_, (Vec<String>, Option<f64>)> = Default::default();
    for c in a.components.iter().filter(|c| !c.out() && !c.part.missing) {
        let Some(linked) = d
            .assembly
            .as_ref()
            .and_then(|v| v.linked.get(&c.part.key()))
        else {
            continue;
        };
        let drawn = crate::assembly_state::drawn_of(showing, linked, c);
        let of = &mut out.entry(c.name.clone()).or_default().0;
        for (body, drawn) in linked.bodies.iter().zip(&drawn.bodies) {
            if c.body.as_ref().is_some_and(|only| only != &body.id) {
                continue;
            }
            if let Some(m) = drawn
                .material
                .as_deref()
                .and_then(|m| drawn.library.material(m))
                && !of.contains(&m.name)
            {
                of.push(m.name.clone());
            }
        }
    }
    if let Some(r) = &d.evaluate.mass {
        for b in components_mass(d, a, r, |_| true).bodies {
            if let Some(e) = out.get_mut(&b.body) {
                e.1 = b.mass;
            }
        }
    }
    out
}

/// What bodies `of` of a component's mesh (`drawn`) are made of, each material
/// once by its name, and what they weigh in kilograms as `weighed` measured
/// them; no mass where a solid of them has no material or none was measured.
pub(crate) fn made_of_and_mass(
    drawn: &[crate::assembly_edit::DrawnBody],
    weighed: Option<&[cad_protocol::evaluate::BodyMass]>,
    of: impl Iterator<Item = usize>,
) -> (Vec<String>, Option<f64>) {
    let mut made_of: Vec<String> = Vec::new();
    let mut mass = weighed.map(|_| 0.0);
    for i in of {
        let material = (drawn.get(i)).and_then(|b| b.library.material(b.material.as_deref()?));
        if let Some(m) = material
            && !made_of.contains(&m.name)
        {
            made_of.push(m.name.clone());
        }
        let Some(m) = weighed.and_then(|w| w.get(i)) else {
            mass = None;
            continue;
        };
        let kg = m.mass.or_else(|| {
            let w = material?.weigh(m.volume?, m.centre, &m.inertia, m.empty.as_ref())?;
            Some(w.mass)
        });
        mass = match (mass, kg) {
            (Some(all), Some(kg)) => Some(all + kg),
            // a surface weighs nothing
            (Some(all), None) if m.volume.is_none() => Some(all),
            _ => None,
        };
    }
    (made_of, mass.filter(|kg| *kg > 0.0))
}

/// What Mass Properties says in an assembly: the components
/// selected, by themselves, a face of theirs or something inside them, when
/// some are; else all of it. With how many of how many.
pub fn chosen_components(
    d: &OpenDocument,
    r: &MassPropertiesResult,
) -> (PartMass, Option<(usize, usize)>) {
    let Some(a) = &d.state.assembly else {
        return (whole_mass(d, r), None);
    };
    let picked = |c: &cad_core::assembly::Component| {
        d.selection.items.iter().any(|i| i.object == c.name)
            || d.assembly
                .as_ref()
                .is_some_and(|v| v.inner_picks.iter().any(|p| p.component == c.name))
    };
    let there = |c: &&cad_core::assembly::Component| !c.out() && !c.part.missing;
    let all = a.components.iter().filter(there).count();
    let chosen = a
        .components
        .iter()
        .filter(there)
        .filter(|c| picked(c))
        .count();
    if chosen == 0 || chosen == all {
        return (whole_mass(d, r), None);
    }
    (components_mass(d, a, r, picked), Some((chosen, all)))
}

/// The mass properties of an assembly's components that are `wanted`: a row a
/// component, its bodies weighed by the materials it shows them in and placed
/// where it sits. One suppressed, or whose part is missing, weighs nothing; a
/// hidden one is weighed, and said, as a part's hidden body is.
fn components_mass(
    d: &OpenDocument,
    a: &cad_core::assembly::Assembly,
    r: &MassPropertiesResult,
    wanted: impl Fn(&cad_core::assembly::Component) -> bool,
) -> PartMass {
    let showing = d.display.resolve(d.showing);
    let mut rows = Vec::new();
    let mut unweighed = Vec::new();
    let mut hidden = Vec::new();
    let mut waits = false;
    for c in a.components.iter().filter(|c| !c.out() && !c.part.missing) {
        if !wanted(c) {
            continue;
        }
        let key = c.part.key();
        let linked = d.assembly.as_ref().and_then(|v| v.linked.get(&key));
        let (Some(weighed), Some(linked)) = (r.parts.get(&key), linked) else {
            continue;
        };
        let drawn = crate::assembly_state::drawn_of(showing, linked, c);
        let mut heavy = Vec::new();
        let (mut volume, mut area) = (0.0, 0.0);
        let mut by_volume = DVec3::ZERO;
        let mut solid = false;
        let mut lacks = false;
        for (i, m) in weighed.iter().enumerate() {
            let body = linked.bodies.get(i);
            // a component that is one body of its part
            if c.body.is_some() && body.map(|b| &b.id) != c.body.as_ref() {
                continue;
            }
            let computed = drawn.bodies.get(i).and_then(|b| {
                let material = b.library.material(b.material.as_deref()?)?;
                waits |= m.mass.is_none() && waits_for(material, m);
                material.weigh(m.volume?, m.centre, &m.inertia, m.empty.as_ref())
            });
            let per_unit = mass::per_unit(&m.inertia, m.volume.unwrap_or(m.area));
            let weight = match m.mass {
                Some(kg) => MassOverride {
                    mass: Some(kg),
                    ..Default::default()
                }
                .apply(computed, m.centre, per_unit),
                None => computed,
            };
            let centre = c.placement.point(DVec3::from_array(m.centre));
            area += m.area;
            if let Some(v) = m.volume {
                solid = true;
                volume += v;
                by_volume += centre * v;
            }
            match weight {
                Some(w) => heavy.push(MassBody {
                    mass: w.mass,
                    // a print's is where its plastic is, not its volume's
                    centre: c.placement.point(DVec3::from_array(w.centre)).to_array(),
                    inertia: mass::turned(&w.inertia, c.placement.rotation()),
                }),
                None => lacks |= m.volume.is_some(),
            }
        }
        let label = c.display_name();
        if lacks {
            unweighed.push(label.clone());
        }
        if !c.visible {
            hidden.push(label.clone());
        }
        let all = mass::combine(&heavy);
        let centre = all
            .as_ref()
            .map(|w| w.centre)
            .unwrap_or_else(|| (by_volume / if volume > 0.0 { volume } else { 1.0 }).to_array());
        rows.push(BodyMass {
            body: c.name.clone(),
            id: c.name.clone(),
            label,
            kind: if solid {
                BodyKind::Solid
            } else {
                BodyKind::Surface
            },
            material: None,
            density: None,
            volume: solid.then_some(volume),
            area,
            mass: all.as_ref().map(|w| w.mass),
            computed_mass: None,
            centre,
            computed_centre: centre,
            inertia: all.map(|w| w.inertia),
            typed: None,
            print: None,
        });
    }
    totalled(rows, unweighed, hidden, waits)
}

/// Whether `m`, a body of `material`, is a print the engine has not said the
/// empty part of yet: asked before it was one, and asked again since.
fn waits_for(
    material: &cad_core::materials::Material,
    m: &cad_protocol::evaluate::BodyMass,
) -> bool {
    material.printed().is_some() && m.volume.is_some() && m.empty.is_none()
}

/// The part's mass properties from the engine's geometry, each body's
/// material and what is typed over it.
pub fn part_mass(d: &OpenDocument, r: &MassPropertiesResult, lib: &Library) -> PartMass {
    // a modelling helper is no part of what the part weighs
    bodies_mass(d, r, lib, false)
}

/// The mass properties of `r`'s bodies; `helpers`: a modelling helper's too
/// (picked by hand).
fn bodies_mass(
    d: &OpenDocument,
    r: &MassPropertiesResult,
    lib: &Library,
    helpers: bool,
) -> PartMass {
    let mut bodies = Vec::new();
    let mut waits = false;
    for m in &r.bodies {
        let body = d.body_by_name(&m.body);
        if !helpers && body.is_some_and(|b| b.role == cad_core::properties::BodyRole::Helper) {
            continue;
        }
        let material = body.and_then(|b| b.material.clone());
        let found = material.as_deref().and_then(|n| lib.material(n));
        // what it is made of as a user reads it: its name, not its id
        let material = found.map(|m| m.name.clone()).or(material);
        let volume = m.volume;
        let computed = found.and_then(|f| f.weigh(volume?, m.centre, &m.inertia, m.empty.as_ref()));
        let density = found.map(|f| match (computed, volume) {
            (Some(c), Some(v)) if v > 0.0 => c.mass / mass::mass_of(1.0, v),
            _ => f.density,
        });
        let said = body.and_then(|b| b.mass);
        let typed = said.and_then(MassOverride::some_typed);
        waits |= typed.is_none_or(|o| o.mass.is_none()) && found.is_some_and(|f| waits_for(f, m));
        let print = found
            .filter(|f| f.printed().is_some() && volume.is_some())
            .map(|_| said.and_then(|o| o.print).unwrap_or_default());
        // a solid spread through its volume, a surface over its area
        let per_unit = mass::per_unit(&m.inertia, volume.unwrap_or(m.area));
        let weighed = match typed {
            Some(o) => o.apply(computed, m.centre, per_unit),
            None => computed,
        };
        // a print's is where its plastic is, not where its volume is
        let own = computed.map_or(m.centre, |c| c.centre);
        let centre = match typed {
            Some(o) => [0, 1, 2].map(|i| o.centre[i].unwrap_or(own[i])),
            None => own,
        };
        bodies.push(BodyMass {
            body: m.body.clone(),
            id: body.map_or_else(|| m.body.clone(), |b| b.id.clone()),
            label: body.map_or_else(|| m.body.to_string(), |b| b.label.clone()),
            kind: if volume.is_some() {
                BodyKind::Solid
            } else {
                BodyKind::Surface
            },
            material,
            density,
            volume,
            area: m.area,
            mass: weighed.map(|w| w.mass),
            computed_mass: computed.map(|c| c.mass),
            centre,
            computed_centre: own,
            inertia: weighed.map(|w| w.inertia),
            typed,
            print,
        });
    }
    let unweighed = bodies
        .iter()
        .filter(|b| b.volume.is_some() && b.mass.is_none())
        .map(|b| b.label.clone())
        .collect();
    let hidden = bodies
        .iter()
        .filter(|b| d.hidden.contains(&crate::part_state::body_key(&b.id)))
        .map(|b| b.label.clone())
        .collect();
    totalled(bodies, unweighed, hidden, waits)
}

/// The rows of a part's bodies, or an assembly's components, taken together.
fn totalled(
    bodies: Vec<BodyMass>,
    unweighed: Vec<String>,
    hidden: Vec<String>,
    waits: bool,
) -> PartMass {
    let weighed = |w: &dyn Fn(&BodyMass) -> Option<f64>| {
        let mut total = 0.0;
        let mut c = DVec3::ZERO;
        for b in &bodies {
            if let Some(w) = w(b).filter(|w| *w > 0.0) {
                total += w;
                c += DVec3::from_array(b.centre) * w;
            }
        }
        (total > 0.0).then(|| (c / total).to_array())
    };
    let mass = bodies.iter().filter_map(|b| b.mass).sum();
    let centre = weighed(&|b: &BodyMass| b.mass).or_else(|| {
        // nothing weighs: the solids' volume's centre, as computed
        let volume: f64 = bodies.iter().filter_map(|b| b.volume).sum();
        (volume > 0.0).then(|| {
            let c: DVec3 = bodies
                .iter()
                .filter_map(|b| Some(DVec3::from_array(b.computed_centre) * b.volume?))
                .sum();
            (c / volume).to_array()
        })
    });
    let solids: Vec<MassBody> = bodies
        .iter()
        .filter_map(|b| {
            Some(MassBody {
                mass: b.mass?,
                centre: b.centre,
                inertia: b.inertia?,
            })
        })
        .collect();
    PartMass {
        waits,
        mass,
        inertia: mass::combine(&solids).map(|c| c.inertia),
        volume: bodies.iter().filter_map(|b| b.volume).sum(),
        area: bodies.iter().map(|b| b.area).sum(),
        centre,
        unweighed,
        hidden,
        bodies,
    }
}

/// The part's inertia at its centre of mass as the panel lists it, in
/// the part's units (`Units::suffix(Inertia)`, the heading says which:
/// g·mm², lb·in²): the principal
/// moments Px ≤ Py ≤ Pz, then the moments along the part's axes and the
/// products, +∫xy dm. What is under 1e-5 of the largest moment is the
/// engine's integration, not the part (a symmetric wing's Lxy), and
/// reads 0.
pub fn inertia_readings(kg_mm2: &Tensor, units: Units) -> Vec<Reading> {
    let i = *kg_mm2;
    let (moments, _) = mass::principal(&i);
    let tiny = 1e-5 * moments.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let shown = |v: f64| units.number(if v.abs() < tiny { 0.0 } else { v }, Quantity::Inertia);
    let mut out: Vec<Reading> = [words::PX.text(), words::PY.text(), words::PZ.text()]
        .into_iter()
        .zip(moments)
        .map(|(label, v)| reading(label, shown(v).to_string()))
        .collect();
    for (label, k) in [
        (words::LXX.text(), 0),
        (words::LYY.text(), 1),
        (words::LZZ.text(), 2),
    ] {
        out.push(reading(label, shown(i[k][k]).to_string()));
    }
    for (label, a, b) in [
        (words::LXY.text(), 0, 1),
        (words::LXZ.text(), 0, 2),
        (words::LYZ.text(), 1, 2),
    ] {
        out.push(reading(label, shown(mass::product(&i, a, b)).to_string()));
    }
    out
}

/// A body's mass as typed (`Units::read`: a bare number in the part's
/// mass unit, or one marked g, kg, lb or oz), in kg: more than nothing.
pub fn parse_mass(text: &str, units: Units) -> Result<f64, cad_words::Text> {
    let v = units
        .read(text, Quantity::Mass, &cad_core::units::NoScope)
        .map_err(|e| e.text())?;
    if !v.is_finite() || v <= 0.0 {
        return Err(words::A_MASS_IS_MORE_THAN_NOTHING.into());
    }
    Ok(v)
}

/// A section's face as its panel names it: "Face of Body2 (+Z)", the
/// axis its normal runs along where it runs along one.
pub fn face_label(body: Option<&str>, normal: DVec3) -> String {
    element_label(words::FACE, body, normal)
}

/// A straight edge as Draft Analysis's panel names it: "Edge of Body2
/// (+Z)", as `face_label` names a face, by the way it runs.
pub fn edge_label(body: Option<&str>, along: DVec3) -> String {
    element_label(words::EDGE, body, along)
}

/// What a section keeps of the face it is at, in English in every language and
/// drawn by [`shown_label`]: a kept section's is in the file.
fn kept_label(said: cad_words::Text) -> String {
    cad_words::StepName::from(said).into()
}

/// A label [`kept_label`] made, in the language showing where this session
/// made it, else as the file has it.
pub fn shown_label(kept: &str) -> String {
    cad_words::shown_step(kept)
}

fn element_label(kind: cad_words::Msg, body: Option<&str>, direction: DVec3) -> String {
    let n = direction.normalize_or_zero();
    let axis = [("X", n.x), ("Y", n.y), ("Z", n.z)]
        .into_iter()
        .find(|(_, c)| (c.abs() - 1.0).abs() < 1e-6)
        .map(|(a, c)| format!(" ({}{a})", if c > 0.0 { "+" } else { "\u{2212}" }))
        .unwrap_or_default();
    match body {
        Some(b) => kept_label(words::kind_of_b_axis(&axis, &b, kind)),
        None => kept_label(words::kind_axis(&axis, kind)),
    }
}

/// A length or an angle typed into an evaluation's field, read as every
/// numeric field reads it: a value, units, `=` arithmetic and the part's
/// variables (these alone knew no variables).
pub fn read_value(
    d: &OpenDocument,
    text: &str,
    kind: cad_sketch::tools::FieldKind,
) -> Result<f64, cad_words::Text> {
    let vars = d.state.variables();
    cad_sketch::entry::parse_with(text, kind, d.units, &Vars(vars)).map_err(|e| e.text())
}

/// Which body a typed field is about: `body`, a lasting id.
fn body_arg(args: &Value) -> Result<ObjectName, cad_words::Text> {
    str_arg(args, "body")
        .map(ObjectName::from)
        .ok_or_else(|| words::WHICH_BODY.into())
}

// ------------------------------------------------------------ the view

/// The scene's share of it, every frame: where a section cuts, and which
/// body groups are solids (filled where it cuts them).
pub fn sync_scene(d: &mut OpenDocument) {
    // the Section tool closed by another panel opening: the section stays
    // as OK leaves it
    if d.evaluate.panel != Some(EvalPanel::Section) {
        d.evaluate.section_tool = None;
    }
    let cut = d
        .evaluate
        .section
        .as_ref()
        .and_then(|s| s.plane(d))
        .map(|(o, n)| cad_render::scene::SectionPlane {
            origin: o.to_array(),
            normal: n.to_array(),
        });
    // a set: asked of every group, a list was the bodies squared every
    // frame
    let solids: std::collections::HashSet<&ObjectName> = d
        .state
        .part
        .iter()
        .flat_map(|p| &p.bodies)
        .filter(|b| b.kind == BodyKind::Solid)
        .map(|b| &b.name)
        .collect();
    d.scene.section = cut;
    d.scene.wireframe = d.evaluate.wireframe;
    d.scene.draft = d.evaluate.draft.as_ref().and_then(|a| {
        Some(cad_render::scene::DraftAnalysis {
            pull: a.direction(d)?.to_array(),
            angle: a.angle,
        })
    });
    // an assembly's components: what it knows of its parts' bodies does
    // not say which are surfaces, so a section fills each cut body
    let assembly = d.state.assembly.is_some();
    for o in &mut d.scene.objects {
        o.group_solid = o
            .mesh
            .group_bodies
            .iter()
            .map(|g| assembly || g.as_ref().is_some_and(|g| solids.contains(g)))
            .collect();
    }
}

/// The section's gizmo while its panel is open: an arrow
/// along the side it cuts away, Tilt's and Turn's rings.
pub fn section_gizmo(d: &OpenDocument) -> Option<cad_render::gizmo::Gizmo> {
    if d.evaluate.panel != Some(EvalPanel::Section) {
        return None;
    }
    let s = d.evaluate.section.as_ref()?;
    let (centre, _) = s.plane(d)?;
    let (_, [tilt, turn]) = s.axes(d)?;
    Some(cad_render::gizmo::Gizmo {
        centre,
        axes: [tilt, turn, s.slide(d)?],
        arrows: [false, false, true],
        planes: [false; 3],
        free: false,
        rings: [true, true, false],
        scale: false,
    })
}

pub fn section_start(d: &OpenDocument) -> Option<SectionStart> {
    let s = d.evaluate.section.as_ref()?;
    Some(SectionStart {
        offset: s.offset,
        tilt: s.tilt,
    })
}

/// A drag of the section's gizmo: its arrow slides it along the
/// reference's normal (rounded to `step` mm), a ring tilts it (to
/// `turn_step` degrees); 0, as dragged.
pub fn section_drag(
    d: &mut OpenDocument,
    start: &SectionStart,
    handle: cad_render::gizmo::Handle,
    motion: cad_render::gizmo::Motion,
    step: f64,
    turn_step: f64,
) {
    use cad_render::gizmo::{Handle, Motion, snap};
    let Some(normal) = d
        .evaluate
        .section
        .as_ref()
        .and_then(|s| s.frame(d))
        .map(|f| f[3])
    else {
        return;
    };
    let Some(s) = d.evaluate.section.as_mut() else {
        return;
    };
    match (handle, motion) {
        (Handle::Arrow(_), Motion::Shift(v)) => s.offset = snap(start.offset + v.dot(normal), step),
        (Handle::Ring(i), Motion::Turn(deg)) if i < 2 => {
            s.set_tilt(i, snap(start.tilt[i] + deg, turn_step))
        }
        _ => {}
    }
}

/// What the value beside the pointer says while the section's gizmo is
/// dragged.
pub fn section_label(d: &OpenDocument, handle: cad_render::gizmo::Handle) -> Option<String> {
    use cad_render::gizmo::Handle;
    let s = d.evaluate.section.as_ref()?;
    Some(match handle {
        Handle::Ring(0) => words::tilt_tilt(d.units.show(s.tilt[0], Quantity::Angle)).to_string(),
        Handle::Ring(_) => words::turn_tilt(d.units.show(s.tilt[1], Quantity::Angle)).to_string(),
        _ => words::offset_offset(d.units.show(s.offset, Quantity::Length)).to_string(),
    })
}

/// What the status bar says while a panel is open.
pub fn hint(d: &OpenDocument) -> Option<String> {
    if d.feature_tool.is_some() || !matches!(d.mode, Mode::Model) {
        return None;
    }
    match d.evaluate.panel? {
        EvalPanel::Measure if d.evaluate.measure_mode == MeasureMode::Points => Some(
            match d.evaluate.points {
                [Some(_), Some(_)] => words::MEASURE_DRAG_A_POINT_OVER_THE.text(),
                [Some(_), None] => words::MEASURE_CLICK_THE_SECOND_POINT_ON.text(),
                _ => words::MEASURE_CLICK_TWO_POINTS_ON_THE.text(),
            }
            .into(),
        ),
        EvalPanel::Measure if picks(d).is_empty() => {
            Some(words::MEASURE_CLICK_FACES_EDGES_OR_VERTICES.text().into())
        }
        EvalPanel::Measure => Some(words::MEASURE_CLICK_TO_ADD_OR_TAKE.text().into()),
        EvalPanel::Mass if d.state.assembly.is_some() => {
            Some(words::MASS_PROPERTIES_SELECT_COMPONENTS.text().into())
        }
        EvalPanel::Mass => Some(words::MASS_PROPERTIES_ESC_CLOSES.text().into()),
        EvalPanel::Performance => Some(words::PART_PERFORMANCE_CLICK_A_ROW_TO.text().into()),
        EvalPanel::Bends => Some(words::BEND_DATA_CLICK_A_BEND_TO.text().into()),
        EvalPanel::SheetChecks => Some(words::SHEET_CHECKS_CLICK_ONE_TO_SEE.text().into()),
        EvalPanel::Interference => {
            crate::interference::active(d).then(|| crate::interference::hint(d))
        }
        EvalPanel::Section => Some(words::SECTION_VIEW_CLICK_A_PLANE_OR.text().into()),
        EvalPanel::Draft => Some(words::DRAFT_ANALYSIS_CLICK_A_PLANE_A.text().into()),
    }
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

impl AppState {
    /// A row of an assembly's Part Performance right-clicked: its components selected, as its click selects
    /// them, then their Mesh Quality (`menus::performance_use`). Nothing
    /// while a tool holds the picks, as the tree's menu.
    pub fn open_performance_menu(&mut self, row: usize, at: (f32, f32)) {
        if self.mate_tool().is_some() || self.pattern_tool().is_some() {
            return;
        }
        let Some(d) = self.active().filter(|d| d.feature_tool.is_none()) else {
            return;
        };
        let Some(r) = use_rows(d).into_iter().nth(row) else {
            return;
        };
        let items: Vec<Value> = r
            .components
            .iter()
            .map(|c| serde_json::json!({ "object": c.to_string() }))
            .collect();
        self.run("selection.set", serde_json::json!({ "items": items }));
        let entries = self
            .active()
            .map(|d| crate::menus::performance_use(d, &r))
            .unwrap_or_default();
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// The Evaluate tab's commands, and the selection's while a panel
    /// takes clicks; `None` for anything else.
    pub(crate) fn evaluate_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let modelling = self
            .active()
            .is_some_and(|d| d.feature_tool.is_none() && matches!(d.mode, Mode::Model));
        let panel = self.active().and_then(|d| d.evaluate.panel);
        if let Some(r) = self.interference_command(id, args) {
            return Some(r);
        }
        if let Some(r) = self.sheet_checks_command(id, args) {
            return Some(r);
        }
        if let Some(r) = self.bends_command(id, args) {
            return Some(r);
        }
        if let Some(r) = self.section_views_command(id, args) {
            return Some(r);
        }
        let r = match id {
            "evaluate.measure" => self.toggle_panel(EvalPanel::Measure),
            // `{"mode": "elements" | "points"}`
            "evaluate.measure_mode" => {
                let Some(mode) = str_arg(args, "mode").and_then(MeasureMode::from_id) else {
                    return Some(Err(words::WHICH_WAY_ELEMENTS_OR_POINTS.into()));
                };
                let d = self.active_mut()?;
                if d.evaluate.panel != Some(EvalPanel::Measure) {
                    return Some(Err(words::OPEN_MEASURE_FIRST.into()));
                }
                d.evaluate.measure_mode = mode;
                d.evaluate.point_drag = None;
                d.evaluate.point_hover = None;
                // Point to Point picks nothing: what was picked lets go
                if mode == MeasureMode::Points {
                    d.selection.clear();
                    d.evaluate.distance = None;
                }
                Ok(())
            }
            "evaluate.measure_point" => self.measure_point(args),
            // `{"open": true}` opens it and never closes it: the Properties
            // panel's Edit Mass Properties
            "evaluate.mass_properties" => {
                let open = self
                    .active()
                    .is_some_and(|d| d.evaluate.panel == Some(EvalPanel::Mass));
                if open && args.get("open").and_then(Value::as_bool) == Some(true) {
                    Ok(())
                } else {
                    self.toggle_panel(EvalPanel::Mass)
                }
            }
            "evaluate.part_performance" => self.toggle_panel(EvalPanel::Performance),
            "evaluate.time_rebuild" => self.time_rebuild(),
            "evaluate.performance_all" => {
                let d = self.active_mut()?;
                d.evaluate.performance_all = !d.evaluate.performance_all;
                Ok(())
            }
            "evaluate.section_view" => self.section_view(),
            "evaluate.draft_analysis" => self.draft_analysis(),
            // what shows, so it works while a tool runs too
            "evaluate.wireframe" => {
                let d = self.active_mut()?;
                d.evaluate.wireframe = !d.evaluate.wireframe;
                Ok(())
            }
            "evaluate.bends" => self.toggle_panel(EvalPanel::Bends),
            "evaluate.sheet_checks" => self.toggle_panel(EvalPanel::SheetChecks),
            "evaluate.draft_pull" => self.draft_pull(args),
            "evaluate.draft_reverse" => match self.active_mut()?.evaluate.draft.as_mut() {
                Some(a) => {
                    a.reversed = !a.reversed;
                    Ok(())
                }
                None => Err(words::TURN_DRAFT_ANALYSIS_ON_FIRST.into()),
            },
            "evaluate.draft_angle" => {
                let d = self.active_mut()?;
                match d.evaluate.draft.as_ref().map(|a| a.angle) {
                    Some(angle) => {
                        d.begin_typing(
                            PartField::DraftAngle,
                            d.units.field(angle, Quantity::Angle),
                        );
                        Ok(())
                    }
                    None => Err(words::TURN_DRAFT_ANALYSIS_ON_FIRST.into()),
                }
            }
            // the Section tool's is its Cancel
            "evaluate.close" if panel == Some(EvalPanel::Section) => self.section_cancel(),
            "evaluate.close" => {
                self.active_mut()?.evaluate.panel = None;
                Ok(())
            }
            "evaluate.section_flip" => match self.active_mut()?.evaluate.section.as_mut() {
                Some(s) => {
                    s.flipped = !s.flipped;
                    Ok(())
                }
                None => Err(words::TURN_SECTION_VIEW_ON_FIRST.into()),
            },
            "evaluate.section_plane" => self.section_reference(args),
            "evaluate.body_mass" => self.begin_body_field(args, None),
            "evaluate.body_centre" => {
                match args.get("axis").and_then(Value::as_u64).filter(|a| *a < 3) {
                    Some(axis) => self.begin_body_field(args, Some(axis as usize)),
                    None => Err(words::WHICH_AXIS_0_1_OR_2.into()),
                }
            }
            "evaluate.body_details" => self.body_details(args),
            "evaluate.body_print" => self.set_body_print(args),
            "evaluate.section_offset" => {
                let d = self.active_mut()?;
                match d.evaluate.section.as_ref().map(|s| s.offset) {
                    Some(offset) => {
                        d.begin_typing(
                            PartField::SectionOffset,
                            d.units.field(offset, Quantity::Length),
                        );
                        Ok(())
                    }
                    None => Err(words::TURN_SECTION_VIEW_ON_FIRST.into()),
                }
            }
            // Tilt (0) or Turn (1), typed: {"which": 0}
            "evaluate.section_tilt" => {
                let which = args
                    .get("which")
                    .and_then(Value::as_u64)
                    .filter(|w| *w < 2)
                    .unwrap_or(0) as usize;
                let d = self.active_mut()?;
                match d.evaluate.section.as_ref().map(|s| s.tilt[which]) {
                    Some(angle) => {
                        d.begin_typing(
                            PartField::SectionTilt(which),
                            d.units.field(angle, Quantity::Angle),
                        );
                        Ok(())
                    }
                    None => Err(words::TURN_SECTION_VIEW_ON_FIRST.into()),
                }
            }
            // Measure: a click adds a pick or takes it out; on nothing,
            // clears them
            "selection.set"
                if modelling
                    && panel == Some(EvalPanel::Measure)
                    && !self.assembly_tool_running() =>
            {
                let d = self.active_mut()?;
                // an assembly's rows inside a component and its planes are a
                // selection apart: a pick here lets them go
                if let Some(v) = d.assembly.as_mut() {
                    v.inner_picks.clear();
                    v.datum_picks.clear();
                }
                match (str_arg(args, "object"), str_arg(args, "element")) {
                    (Some(object), Some(element)) => {
                        let element = ElementName(element.to_owned());
                        // a face, an edge or a vertex: a datum's token is
                        // nothing to measure
                        if element.parse().is_some() {
                            d.selection.toggle(SelectionItem {
                                object: ObjectName::from(object),
                                element: Some(element),
                            });
                        }
                    }
                    (None, _) => d.selection.clear(),
                    // a whole object (a plane, a sketch) is nothing to measure
                    _ => {}
                }
                self.measure_picks();
                Ok(())
            }
            // Section View: a plane or a flat face clicked is where it cuts
            "selection.set" if modelling && panel == Some(EvalPanel::Section) => {
                if str_arg(args, "object").is_some()
                    && let Err(e) = self.section_reference(args)
                {
                    self.say_status(e, true);
                }
                Ok(())
            }
            // Draft Analysis: a plane, a flat face or a straight edge
            // clicked is what it pulls along
            "selection.set" if modelling && panel == Some(EvalPanel::Draft) => {
                if str_arg(args, "object").is_some()
                    && let Err(e) = self.draft_pull(args)
                {
                    self.say_status(e, true);
                }
                Ok(())
            }
            // Esc: the Section tool cancels, as every tool's Esc does
            "selection.clear" if modelling && panel == Some(EvalPanel::Section) => {
                self.section_cancel()
            }
            // Esc: the panel closes (Measure lets go of its picks; a
            // draft analysis stays)
            "selection.clear" if modelling && panel.is_some() => {
                let d = self.active_mut()?;
                if panel == Some(EvalPanel::Measure) {
                    d.selection.clear();
                    d.evaluate.distance = None;
                    d.evaluate.points = [None, None];
                    d.evaluate.points_on = [None, None];
                    d.evaluate.point_drag = None;
                }
                d.evaluate.panel = None;
                Ok(())
            }
            _ => return None,
        };
        Some(r)
    }

    fn toggle_panel(&mut self, which: EvalPanel) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        // an assembly's: its parts' triangles at each level,
        // Measure on its components and their mass
        let assembly = matches!(
            which,
            EvalPanel::Performance | EvalPanel::Measure | EvalPanel::Mass
        ) && d.state.assembly.is_some();
        if d.state.part.is_none() && !assembly {
            return Err(words::THIS_DOCUMENT_HAS_NO_PART.into());
        }
        if d.evaluate.panel == Some(which) {
            d.evaluate.panel = None;
            return Ok(());
        }
        d.evaluate.panel = Some(which);
        d.evaluate.error = None;
        // one floating panel at a time: the material's closes
        d.pane.look_selected = None;
        match which {
            EvalPanel::Measure => self.measure_picks(),
            EvalPanel::Mass => self.ask_mass(),
            EvalPanel::Bends => self.bend_data_opened(),
            EvalPanel::SheetChecks => self.ask_sheet_checks(),
            // opened by its own command, in an assembly too
            EvalPanel::Interference => {}
            // timed when asked: a full rebuild takes as long as Rebuild
            EvalPanel::Performance => {}
            EvalPanel::Section | EvalPanel::Draft => {}
        }
        Ok(())
    }

    /// Section View: the Section tool, on the section
    /// showing, else at the selected plane or flat face, else the Front
    /// Plane. Pressed again while it runs, nothing: it finishes by OK or
    /// Cancel, as every tool does, and never turns the section off.
    fn section_view(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.evaluate.panel == Some(EvalPanel::Section) {
            return Ok(());
        }
        d.evaluate.section_tool = Some(SectionTool {
            before: d.evaluate.section.clone(),
            before_kept: d.evaluate.section_kept,
            editing: None,
        });
        d.evaluate.panel = Some(EvalPanel::Section);
        d.pane.look_selected = None;
        if d.evaluate.section.is_some() {
            return Ok(());
        }
        let front = d
            .all_planes()
            .iter()
            .find(|p| p.standard == Some(cad_core::document::OriginPlane::Front))
            .map(|p| SectionRef::Plane(p.name.clone()));
        // an assembly cuts at its own Front Plane
        let front = match front {
            Some(f) => f,
            None if d.state.assembly.is_some() => {
                SectionRef::Standard(cad_core::document::OriginPlane::Front)
            }
            None => {
                d.evaluate.panel = None;
                d.evaluate.section_tool = None;
                return Err(words::THIS_DOCUMENT_HAS_NO_PART.into());
            }
        };
        d.evaluate.section = Some(Section::at(front, d));
        // a plane or flat face selected is where it cuts
        let picked = d.selection.items.first().cloned();
        if let Some(item) = picked {
            let args = match &item.element {
                Some(e) => {
                    serde_json::json!({ "object": item.object.as_str(), "element": e.as_str() })
                }
                None => serde_json::json!({ "object": item.object.as_str() }),
            };
            let _ = self.section_reference(&args);
        }
        Ok(())
    }

    /// Draft Analysis: on (along the selected plane, flat face or straight
    /// edge, else up from the Top Plane) with its panel open; pressed
    /// again, off.
    fn draft_analysis(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.evaluate.draft.is_some() {
            d.evaluate.draft = None;
            if d.evaluate.panel == Some(EvalPanel::Draft) {
                d.evaluate.panel = None;
            }
            return Ok(());
        }
        let top = d
            .all_planes()
            .iter()
            .find(|p| p.standard == Some(cad_core::document::OriginPlane::Top))
            .map(|p| p.name.clone())
            .ok_or(cad_words::Text::from(words::THIS_DOCUMENT_HAS_NO_PART))?;
        d.evaluate.draft = Some(Draft::new(PullRef::Plane(top)));
        d.evaluate.panel = Some(EvalPanel::Draft);
        d.pane.look_selected = None;
        let picked = d.selection.items.first().cloned();
        if let Some(item) = picked {
            let args = match &item.element {
                Some(e) => {
                    serde_json::json!({ "object": item.object.as_str(), "element": e.as_str() })
                }
                None => serde_json::json!({ "object": item.object.as_str() }),
            };
            let _ = self.draft_pull(&args);
        }
        Ok(())
    }

    /// What Draft Analysis pulls along: `plane` (a plane's name), or
    /// `object` and `element` (a flat face of the part, or a straight
    /// edge). The angle and which way stay.
    fn draft_pull(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        const TAKES: cad_words::Msg = words::DRAFT_PULLS_ALONG_A_PLANE_A;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let name = str_arg(args, "plane").or_else(|| str_arg(args, "object"));
        let element = str_arg(args, "element").map(|e| ElementName(e.to_owned()));
        let of = |d: &OpenDocument, body: &ObjectName, element: &ElementName| {
            d.body_of_element(body, element)
                .and_then(|b| d.body_by_name(b))
                .map(|b| b.label.clone())
        };
        let pull = match (name.map(ObjectName::from), element) {
            (Some(plane), None) if d.plane_of(&plane).is_some() => PullRef::Plane(plane),
            (Some(body), Some(face)) if face.as_str().starts_with("Face") => {
                let (_, normal) = d.face_frame(&body, &face).map_err(|_| TAKES.to_owned())?;
                PullRef::Fixed {
                    label: face_label(of(d, &body, &face).as_deref(), normal),
                    direction: normal.to_array(),
                }
            }
            (Some(body), Some(edge)) if edge.as_str().starts_with("Edge") => {
                let along = d
                    .edge_direction(&body, &edge)
                    .map_err(|_| TAKES.to_owned())?;
                PullRef::Fixed {
                    label: edge_label(of(d, &body, &edge).as_deref(), along),
                    direction: along.to_array(),
                }
            }
            _ => return Err(TAKES.into()),
        };
        let a = d
            .evaluate
            .draft
            .get_or_insert_with(|| Draft::new(pull.clone()));
        if a.pull != pull {
            a.pull = pull;
            a.reversed = false;
        }
        Ok(())
    }

    /// Draft Analysis's angle, typed (degrees, 0 to under 90).
    pub(crate) fn set_draft_angle(&mut self, text: &str) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let v = read_value(d, text, cad_sketch::tools::FieldKind::Angle)?;
        if !(0.0..90.0).contains(&v) {
            return Err(words::A_DRAFT_ANGLE_IS_FROM_0.into());
        }
        let a = self
            .active_mut()
            .and_then(|d| d.evaluate.draft.as_mut())
            .ok_or(cad_words::Text::from(words::NO_DRAFT_ANALYSIS))?;
        a.angle = v;
        Ok(())
    }

    /// Where the section cuts: `plane` (a plane's name), or `object` and
    /// `element` (a flat face of the part).
    fn section_reference(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let name = str_arg(args, "plane").or_else(|| str_arg(args, "object"));
        let element = str_arg(args, "element").map(|e| ElementName(e.to_owned()));
        // an assembly's: its own planes, a component's planes and faces
        // where the component is placed
        let reference = if d.state.assembly.is_some() {
            assembly_section_ref(d, args, name, element.as_ref())?
        } else {
            match (name.map(ObjectName::from), element) {
                (Some(plane), None) if d.plane_of(&plane).is_some() => SectionRef::Plane(plane),
                (Some(body), Some(face)) if face.as_str().starts_with("Face") => {
                    let (origin, normal) = d
                        .face_frame(&body, &face)
                        .map_err(|_| words::A_SECTION_CUTS_AT_A_PLANE)?;
                    // which face, as the panel's At says it (it said "Face")
                    let of = d
                        .body_of_face(&body, &face)
                        .and_then(|b| d.body_by_name(b))
                        .map(|b| b.label.clone());
                    SectionRef::Face {
                        label: face_label(of.as_deref(), normal),
                        origin: origin.to_array(),
                        normal: normal.to_array(),
                    }
                }
                _ => return Err(words::A_SECTION_CUTS_AT_A_PLANE.into()),
            }
        };
        if d.evaluate.section.as_ref().map(|s| &s.reference) != Some(&reference) {
            // Fast or Precise stays as chosen
            let mode = d.evaluate.section.as_ref().map(|s| s.mode);
            let mut s = Section::at(reference, d);
            s.mode = mode.unwrap_or_default();
            d.evaluate.section = Some(s);
        }
        Ok(())
    }

    /// Mass Properties open (it opens if it is not) with a body's mass, or
    /// its centre on `axis`, being typed: what is typed over the
    /// material's, empty when nothing is (the computed value shows faint).
    fn begin_body_field(
        &mut self,
        args: &Value,
        axis: Option<usize>,
    ) -> Result<(), cad_words::Text> {
        let id = body_arg(args)?;
        let open = self
            .active()
            .is_some_and(|d| d.evaluate.panel == Some(EvalPanel::Mass));
        if !open {
            self.toggle_panel(EvalPanel::Mass)?;
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let b = d
            .body_by_id(&id)
            .ok_or(cad_words::Text::from(words::THAT_BODY_IS_GONE))?;
        let typed = b.mass.unwrap_or_default();
        match axis {
            None => {
                let text = typed
                    .mass
                    .map(|m| d.units.field(m, Quantity::Mass))
                    .unwrap_or_default();
                d.begin_typing(PartField::BodyMass { body: id }, text);
            }
            Some(axis) => {
                let text = typed.centre[axis]
                    .map(|c| d.units.field(c, Quantity::Length))
                    .unwrap_or_default();
                d.evaluate.open_bodies.insert(id.clone());
                d.begin_typing(PartField::BodyCentre { body: id, axis }, text);
            }
        }
        Ok(())
    }

    /// A body's centre in Mass Properties shown or hidden (`open`, else
    /// the other way); the panel opens at it if it is closed (the
    /// Outliner's mark of a typed mass).
    fn body_details(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let id = body_arg(args)?;
        let want = args.get("open").and_then(Value::as_bool);
        let open = self
            .active()
            .is_some_and(|d| d.evaluate.panel == Some(EvalPanel::Mass));
        if !open {
            self.toggle_panel(EvalPanel::Mass)?;
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.body_by_id(&id).is_none() {
            return Err(words::THAT_BODY_IS_GONE.into());
        }
        let now = d.evaluate.open_bodies.contains(&id);
        if want.unwrap_or(!now || !open) {
            d.evaluate.open_bodies.insert(id);
        } else {
            d.evaluate.open_bodies.remove(&id);
        }
        Ok(())
    }

    /// A body's mass typed (in the part's mass unit, or as marked): over
    /// the material's, or, empty, the material's again. One undo step,
    /// kept with the body by the engine.
    pub(crate) fn type_body_mass(
        &mut self,
        id: &ObjectName,
        text: &str,
    ) -> Result<(), cad_words::Text> {
        let mass = if text.is_empty() {
            None
        } else {
            Some(parse_mass(text, self.units())?)
        };
        self.change_override(id, |o| o.mass = mass)
    }

    /// `evaluate.body_print {"body": id, "axis": "x" | "y" | "z"}`: the axis a
    /// body is 3D printed along, one undo step.
    fn set_body_print(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let id = args
            .get("body")
            .and_then(Value::as_str)
            .map(ObjectName::from)
            .ok_or(cad_words::Text::from(words::THAT_BODY_IS_GONE))?;
        let axis: PrintAxis = args
            .get("axis")
            .and_then(|a| serde_json::from_value(a.clone()).ok())
            .ok_or(cad_words::Text::from(words::THE_PRINT_DIRECTION_IS))?;
        // Z is where every print starts: nothing to say
        let axis = (axis != PrintAxis::default()).then_some(axis);
        self.change_override(&id, |o| o.print = axis)
    }

    /// A body's centre on one axis typed (mm), or, empty, computed again.
    pub(crate) fn type_body_centre(
        &mut self,
        id: &ObjectName,
        axis: usize,
        text: &str,
    ) -> Result<(), cad_words::Text> {
        let at = if text.is_empty() {
            None
        } else {
            let d = self
                .active()
                .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
            Some(read_value(d, text, cad_sketch::tools::FieldKind::Length)?)
        };
        self.change_override(id, |o| o.centre[axis] = at)
    }

    fn change_override(
        &mut self,
        id: &ObjectName,
        change: impl FnOnce(&mut MassOverride),
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let b = d
            .body_by_id(id)
            .ok_or(cad_words::Text::from(words::THAT_BODY_IS_GONE))?;
        let was = b.mass.and_then(MassOverride::some);
        let mut now = b.mass.unwrap_or_default();
        change(&mut now);
        let now = now.some();
        if now != was {
            let name = b.name.clone();
            self.set_bodies(
                vec![name],
                cad_protocol::methods::part::BodyChange::Mass(now),
            );
        }
        Ok(())
    }

    /// The section's offset, typed (mm).
    pub(crate) fn set_section_offset(&mut self, text: &str) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let v = read_value(d, text, cad_sketch::tools::FieldKind::Length)?;
        let s = self
            .active_mut()
            .and_then(|d| d.evaluate.section.as_mut())
            .ok_or(cad_words::Text::from(words::NO_SECTION_VIEW))?;
        s.offset = v;
        Ok(())
    }

    /// A section's value as it is typed: the cut follows
    /// each key that leaves a number; one half typed ("-") keeps the
    /// last; emptied, it is back where it was.
    pub(crate) fn preview_section_typing(&mut self) {
        let Some(d) = self.active_mut() else { return };
        let Some(edit) = d.pane.typing.as_ref() else {
            return;
        };
        let (target, text) = (edit.target.clone(), edit.text.trim().to_owned());
        let kind = match target {
            PartField::SectionOffset => cad_sketch::tools::FieldKind::Length,
            PartField::SectionTilt(_) => cad_sketch::tools::FieldKind::Angle,
            _ => return,
        };
        let Some(now) = d.evaluate.section.clone() else {
            return;
        };
        let mut next = d.evaluate.before_typing.get_or_insert(now).clone();
        if !text.is_empty() {
            let Ok(v) = read_value(d, &text, kind) else {
                return;
            };
            match target {
                PartField::SectionOffset => next.offset = v,
                PartField::SectionTilt(which) => next.set_tilt(which, v),
                _ => {}
            }
        }
        d.evaluate.section = Some(next);
    }

    /// The section's Tilt (0) or Turn (1), typed (degrees).
    pub(crate) fn set_section_tilt(
        &mut self,
        which: usize,
        text: &str,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let v = read_value(d, text, cad_sketch::tools::FieldKind::Angle)?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::NO_SECTION_VIEW))?;
        let s = d
            .evaluate
            .section
            .as_mut()
            .ok_or(cad_words::Text::from(words::NO_SECTION_VIEW))?;
        s.set_tilt(which, v);
        Ok(())
    }

    /// Measure's picks changed: what each is, and for two, the distance.
    fn measure_picks(&mut self) {
        let Some(d) = self.active_mut() else { return };
        let doc = d.id;
        let picks = picks(d);
        d.evaluate.error = None;
        let [a, b] = picks.as_slice() else {
            d.evaluate.distance = None;
            self.measure_selection(doc);
            return;
        };
        let (a, b) = (a.clone(), b.clone());
        // (in an assembly, with each component where it is now)
        let placed = placements(d, &picks);
        let asked = d
            .evaluate
            .distance
            .as_ref()
            .is_some_and(|(x, y, _)| x == &a && y == &b)
            && d.evaluate.distance_placed == placed;
        self.measure_selection(doc);
        // two objects (a Projected Curve's edge and a face of the part)
        // measure as one: the engine finds `b` on its own
        if asked || !self.kernel_solids {
            return;
        }
        let flat = self.active().is_some_and(|d| d.flat_shown);
        // a pick on a Precise section's cut: cut again where it was drawn
        let section = self
            .active()
            .and_then(|d| crate::section_cut::section_for(d, [&a.0, &b.0]));
        if let Some(d) = self.active_mut() {
            d.evaluate.distance = Some((a.clone(), b.clone(), None));
            d.evaluate.distance_placed = placed;
        }
        // its panel says Measuring… meanwhile: nothing holds the app for
        // it
        self.worker.submit_as(Task::Background, move |k| {
            let params = DistanceParams {
                doc,
                object: a.0.clone(),
                a: a.1.clone(),
                b: b.1.clone(),
                object_b: (b.0 != a.0).then(|| b.0.clone()),
                flat,
                section,
            };
            let reply = match block(k.shape_distance(params)) {
                Ok(result) => EvalReply::Distance { a, b, result },
                Err(e) => EvalReply::Failed(human_text(&e)),
            };
            KernelReply::Evaluate { doc, reply }
        });
    }

    /// An assembly's components may have moved (a drag, a mate solved, an
    /// undo): Measure asks again for a distance between components that are
    /// no longer where they were when it asked. What it
    /// works out itself (the centre and longest distances) follows at once.
    pub(crate) fn measure_follow(&mut self, doc: DocId) {
        // Point to Point's points go with the components they are on
        if let Some(d) = self.active_mut().filter(|d| d.id == doc) {
            let ev = &mut d.evaluate;
            for i in 0..2 {
                let (Some(p), Some((name, was))) = (ev.points[i], &ev.points_on[i]) else {
                    continue;
                };
                let now = d.state.assembly.as_ref().and_then(|a| a.component(name));
                match now.map(|c| c.placement) {
                    Some(now) if now != *was => {
                        ev.points[i] = Some(now.point(was.inverse().point(p)));
                        ev.points_on[i] = Some((name.clone(), now));
                    }
                    Some(_) => {}
                    // its component gone: the point with it
                    None => {
                        ev.points[i] = None;
                        ev.points_on[i] = None;
                    }
                }
            }
        }
        let Some(d) = self.active().filter(|d| d.id == doc) else {
            return;
        };
        if d.evaluate.panel != Some(EvalPanel::Measure)
            || d.evaluate.measure_mode != MeasureMode::Elements
            || d.evaluate.distance.is_none()
        {
            return;
        }
        let picks = picks(d);
        if placements(d, &picks) != d.evaluate.distance_placed {
            self.measure_picks();
        }
    }

    /// `evaluate.measure_point {"at": [x, y, z], "which"?: 0 | 1, "on"?:
    /// component}`: one of Point to Point's two points put on the model, in an assembly on the component `on`, which it then
    /// moves with. `which` moves that one (a drag); else the first not yet
    /// down, or with both down a new pair starts there. Without `at` both go
    /// (a click on nothing).
    fn measure_point(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.evaluate.panel != Some(EvalPanel::Measure)
            || d.evaluate.measure_mode != MeasureMode::Points
        {
            return Err(words::CHOOSE_POINT_TO_POINT_IN_MEASURE.into());
        }
        let at = args
            .get("at")
            .and_then(|v| serde_json::from_value::<[f64; 3]>(v.clone()).ok())
            .map(DVec3::from_array);
        let Some(at) = at else {
            d.evaluate.points = [None, None];
            d.evaluate.points_on = [None, None];
            return Ok(());
        };
        let which = args
            .get("which")
            .and_then(Value::as_u64)
            .filter(|w| *w < 2)
            .map(|w| w as usize);
        let on = args.get("on").and_then(Value::as_str).and_then(|n| {
            let name = ObjectName::from(n);
            let placed = d.state.assembly.as_ref()?.component(&name)?.placement;
            Some((name, placed))
        });
        let ev = &mut d.evaluate;
        let w = match (which, ev.points) {
            (Some(w), _) => w,
            (None, [None, _]) => 0,
            (None, [Some(_), None]) => 1,
            (None, [Some(_), Some(_)]) => {
                ev.points = [None, None];
                ev.points_on = [None, None];
                0
            }
        };
        ev.points[w] = Some(at);
        ev.points_on[w] = on;
        Ok(())
    }

    /// Whether the view's clicks put down Point to Point's points.
    pub fn measure_points_live(&self) -> bool {
        self.active().is_some_and(|d| {
            d.evaluate.panel == Some(EvalPanel::Measure)
                && d.evaluate.measure_mode == MeasureMode::Points
                && d.feature_tool.is_none()
                && matches!(d.mode, Mode::Model)
        })
    }

    /// The point of the model under `(x, y)`, on the face drawn there, as
    /// `evaluate.measure_point`'s arguments: in an assembly with the
    /// component it is on.
    fn model_point_at(
        &self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    ) -> Option<serde_json::Map<String, Value>> {
        let d = self.active()?;
        let hit = cad_render::raypick::pick_face(&d.scene, &d.camera, x, y, w, h)?;
        let (o, dir) = d.camera.ray(x, y, w, h);
        let mut args = serde_json::Map::new();
        args.insert(
            "at".into(),
            serde_json::json!((o + dir * hit.depth).to_array()),
        );
        if d.state.assembly.is_some()
            && let Some(name) = d.scene.name_for(hit.id.slot)
        {
            args.insert("on".into(), Value::String(name.as_str().to_owned()));
        }
        Some(args)
    }

    /// The point of Point to Point drawn under `(x, y)`, within reach of a
    /// press: the second first, put down last.
    pub fn measure_point_at(&self, x: f64, y: f64, w: f64, h: f64) -> Option<usize> {
        if !self.measure_points_live() {
            return None;
        }
        let d = self.active()?;
        (0..2).rev().find(|&i| {
            d.evaluate.points[i]
                .and_then(|p| d.camera.project(p, w, h))
                .is_some_and(|(px, py)| (px - x).hypot(py - y) <= POINT_REACH_PX)
        })
    }

    /// A press on one of Point to Point's points: it drags. Whether it
    /// took the press.
    pub fn measure_point_press(&mut self, x: f64, y: f64, w: f64, h: f64) -> bool {
        let Some(i) = self.measure_point_at(x, y, w, h) else {
            return false;
        };
        if let Some(d) = self.active_mut() {
            d.evaluate.point_drag = Some(i);
        }
        true
    }

    /// The point held follows the pointer over the model; off it, it stays
    /// where it last was on it.
    pub fn measure_point_drag_to(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let Some(i) = self.active().and_then(|d| d.evaluate.point_drag) else {
            return;
        };
        if let Some(mut args) = self.model_point_at(x, y, w, h) {
            args.insert("which".into(), serde_json::json!(i));
            self.run("evaluate.measure_point", Value::Object(args));
        }
    }

    /// The point held is let go where it is.
    pub fn measure_point_release(&mut self) {
        if let Some(d) = self.active_mut() {
            d.evaluate.point_drag = None;
        }
    }

    /// A click with Point to Point on: a point where it lands on the model,
    /// or on nothing, both points gone.
    pub fn measure_point_click(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let args = self.model_point_at(x, y, w, h).unwrap_or_default();
        self.run("evaluate.measure_point", Value::Object(args));
    }

    /// The pointer over the view: the point under it lit, to say it drags.
    /// Whether that changed.
    pub fn measure_point_hover(&mut self, x: f64, y: f64, w: f64, h: f64) -> bool {
        let at = self.measure_point_at(x, y, w, h);
        match self.active_mut() {
            Some(d) if d.evaluate.point_hover != at => {
                d.evaluate.point_hover = at;
                true
            }
            _ => false,
        }
    }

    /// A check's numbers in place of its picture (`--geometry-dir`): what the active part's engine has, written to `path`.
    /// A refusal is written too: the comparison says so where it reads it.
    #[cfg(feature = "harness")]
    pub(crate) fn ask_geometry(&mut self, check: String, path: std::path::PathBuf) {
        use cad_protocol::geometry::{GeometryParams, rounded, to_text};
        let write = move |answer: serde_json::Value| {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = std::fs::write(&path, to_text(&rounded(&answer))) {
                log::error!("{}: {e}", path.display());
            }
        };
        let Some(doc) = self.active().map(|d| d.id) else {
            // a file the geometry tests read: English, as every answer is
            write(serde_json::json!({"refused": words::NO_PART_IS_OPEN.english()}));
            return;
        };
        self.worker.submit_as(Task::Background, move |k| {
            let params = GeometryParams {
                doc,
                check: Some(check),
            };
            write(match block(k.part_geometry(params)) {
                Ok(answer) => answer,
                Err(e) => {
                    serde_json::json!({"refused": crate::app_state::human_text(&e).english()})
                }
            });
            KernelReply::Closed
        });
    }

    /// [`Self::mass_params`] of what `EvalState::mass` is asked for with, the
    /// prints in it remembered: [`Self::weigh_again`].
    pub(crate) fn mass_wanted(&mut self, doc: DocId) -> MassPropertiesParams {
        let p = self.mass_params(doc);
        if let Some(d) = self.documents.iter_mut().find(|d| d.id == doc) {
            d.evaluate.mass_weighed = Some(Weighed::of(d, &p));
        }
        p
    }

    /// Weighs again what was weighed as printed another way: a
    /// material applied, a version's infill or a body's print direction
    /// changed, or undone; and an assembly whose parts' shapes or typed
    /// masses changed, or that has a part it had not (a parts
    /// list kept the old weight). Nothing else asks for these. Called after a
    /// command and the engine's replies.
    pub(crate) fn weigh_again(&mut self) {
        let asked: Vec<DocId> = self
            .documents
            .iter()
            .filter(|d| {
                d.evaluate.mass_weighed.is_some()
                    && (d.evaluate.mass.is_some() || d.evaluate.mass_asked)
            })
            .map(|d| d.id)
            .collect();
        let mut changed = false;
        for doc in asked {
            let p = self.mass_params(doc);
            let active = self.active().is_some_and(|d| d.id == doc);
            let Some(d) = self.documents.iter_mut().find(|d| d.id == doc) else {
                continue;
            };
            let now = Weighed::of(d, &p);
            let was = d.evaluate.mass_weighed.as_ref();
            if was.is_none_or(|was| was.still(&now)) {
                d.evaluate.mass_weighed = Some(now);
                continue;
            }
            changed = true;
            let panel = d.evaluate.panel == Some(EvalPanel::Mass);
            // said once: asked again below, or when it is next wanted
            d.evaluate.mass_weighed = Some(now);
            d.evaluate.mass_stale = true;
            d.evaluate.mass_asked = false;
            d.evaluate.mass_unanswered = false;
            if !panel {
                d.evaluate.mass = None;
            }
            if active && panel {
                self.ask_mass();
            } else if active {
                self.ask_body_mass();
            }
        }
        // a drawing in front of an assembly, in this window or another
        if changed {
            self.drawings_want_mass();
        }
    }

    /// What Mass Properties is asked with: of an assembly, the masses typed
    /// in the parts open here, which their files may not have yet.
    pub(crate) fn mass_params(&self, doc: DocId) -> MassPropertiesParams {
        let mut p = MassPropertiesParams::of(doc);
        if self
            .documents
            .iter()
            .any(|d| d.id == doc && d.state.assembly.is_some())
        {
            for o in self.documents.iter().filter(|o| o.state.part.is_some()) {
                let Some(path) = o.state.path.clone() else {
                    continue;
                };
                let typed = o
                    .bodies()
                    .iter()
                    .filter_map(|b| Some((b.id.clone(), b.mass.and_then(MassOverride::some)?)))
                    .collect();
                p.typed.insert(path, typed);
            }
        }
        if let Some(d) = self.documents.iter().find(|d| d.id == doc) {
            printed_of(d, &mut p);
        }
        p
    }

    fn ask_mass(&mut self) {
        let Some(doc) = self.active().map(|d| d.id) else {
            return;
        };
        let params = self.mass_wanted(doc);
        // its panel says Measuring… meanwhile
        self.worker.submit_as(Task::Background, move |k| {
            let reply = match block(k.part_mass_properties(params)) {
                Ok(r) => EvalReply::Mass(r),
                Err(e) => EvalReply::MassFailed(human_text(&e)),
            };
            KernelReply::Evaluate { doc, reply }
        });
    }

    /// An evaluation came back.
    pub(crate) fn apply_evaluate(&mut self, doc: DocId, reply: EvalReply) {
        let Some(d) = self.documents.iter_mut().find(|d| d.id == doc) else {
            return;
        };
        match reply {
            EvalReply::Distance { a, b, result } => {
                // only if still the picks asked about
                if let Some((x, y, slot)) = &mut d.evaluate.distance
                    && x == &a
                    && y == &b
                {
                    *slot = Some(result);
                }
            }
            EvalReply::Mass(r) => {
                d.evaluate.mass = Some(r);
                d.evaluate.mass_error = None;
                d.evaluate.mass_stale = false;
                d.evaluate.mass_asked = false;
            }
            EvalReply::MassFailed(message) => {
                d.evaluate.mass = None;
                d.evaluate.mass_error = Some(message);
            }
            EvalReply::Failed(message) => d.evaluate.error = Some(message),
            EvalReply::Bends(r) => {
                d.evaluate.bends_error = None;
                d.evaluate.bends = Some(r);
            }
            EvalReply::BendsFailed(message) => d.evaluate.bends_error = Some(message),
            EvalReply::Performance(r) => {
                d.evaluate.timing = false;
                match r {
                    Ok(r) => {
                        d.evaluate.performance = Some(r);
                        d.evaluate.performance_error = None;
                        d.evaluate.performance_stale = false;
                    }
                    Err(e) => d.evaluate.performance_error = Some(e),
                }
            }
            EvalReply::SheetChecks(r) => {
                d.evaluate.checks_error = None;
                // the one chosen, if it is still there
                let still = d.evaluate.check_chosen.filter(|(body, finding)| {
                    r.bodies
                        .get(*body)
                        .is_some_and(|b| b.findings.get(*finding).is_some())
                });
                d.evaluate.check_chosen = still;
                d.evaluate.checks = Some(r);
            }
            EvalReply::SheetChecksFailed(message) => d.evaluate.checks_error = Some(message),
            EvalReply::Interference { run, result } => self.interference_page(doc, run, result),
            EvalReply::InterferenceMesh { pair, mesh } => self.interference_mesh(doc, pair, mesh),
            EvalReply::SectionCut { key, result } => self.section_cut_came(doc, key, result),
            EvalReply::MassUnanswered => {
                d.evaluate.mass_stale = false;
                d.evaluate.mass_asked = false;
                d.evaluate.mass_unanswered = true;
            }
        }
    }

    /// The drawing showing reads its parts' masses for `{{mass}}` (the
    /// title block's MASS): asked of the engine once a part changes, in
    /// the background, only for the drawing in front, as its projections
    /// are (the engine's one queue), and only of a part
    /// with something to weigh (a body with a material, or a mass typed).
    pub(crate) fn drawings_want_mass(&mut self) {
        let Some(e) = self.drawing() else { return };
        let docs: Vec<DocId> = e
            .models
            .values()
            .filter(|m| !m.missing)
            .map(|m| m.doc)
            .collect();
        for doc in docs {
            let Some(d) = self.documents.iter_mut().find(|d| d.id == doc) else {
                continue;
            };
            let fresh = d.evaluate.mass.is_some() && !d.evaluate.mass_stale;
            let weighs = d
                .bodies()
                .iter()
                .any(|b| b.material.is_some() || b.mass.is_some())
                // an assembly's: its parts say, as they are weighed
                || d.state
                    .assembly
                    .as_ref()
                    .is_some_and(|a| !a.components.is_empty());
            if d.evaluate.mass_asked || fresh || !weighs {
                continue;
            }
            d.evaluate.mass_asked = true;
            let params = self.mass_wanted(doc);
            self.worker.submit_as(Task::Background, move |k| {
                let reply = match block(k.part_mass_properties(params)) {
                    Ok(r) => EvalReply::Mass(r),
                    Err(_) => EvalReply::MassUnanswered,
                };
                KernelReply::Evaluate { doc, reply }
            });
        }
    }

    /// The part changed: what the panels show is measured again.
    pub(crate) fn evaluate_model_changed(&mut self, doc: DocId) {
        self.interference_model_changed(doc);
        let Some(d) = self.documents.iter_mut().find(|d| d.id == doc) else {
            return;
        };
        let panel = d.evaluate.panel;
        d.evaluate.distance = None;
        // what the properties pane showed of a body is of the part as it
        // was: asked again when it shows one
        if panel != Some(EvalPanel::Mass) {
            d.evaluate.mass = None;
            d.evaluate.mass_asked = false;
        }
        // a drawing's {{mass}} is weighed again, even with
        // an answer on its way: that one is of the part before (the newer
        // one comes after it, the engine's queue keeping their order)
        d.evaluate.mass_stale = true;
        d.evaluate.performance_stale = d.evaluate.performance.is_some();
        d.evaluate.mass_asked = false;
        d.evaluate.mass_unanswered = false;
        if self.active().is_none_or(|d| d.id != doc) {
            return;
        }
        match panel {
            Some(EvalPanel::Mass) => self.ask_mass(),
            Some(EvalPanel::Measure) => self.measure_picks(),
            Some(EvalPanel::Bends) => {
                self.ask_bends();
                self.ask_body_mass();
            }
            Some(EvalPanel::SheetChecks) => {
                self.ask_sheet_checks();
                self.ask_body_mass();
            }
            _ => self.ask_body_mass(),
        }
    }

    /// The properties pane showing whole bodies (their Outliner rows)
    /// says their volume and mass: the engine's mass
    /// properties, asked once until the part changes, as Mass Properties
    /// asks them; nothing holds the app for them.
    pub(crate) fn ask_body_mass(&mut self) {
        if !self.show_properties || self.pdm.on() {
            return;
        }
        let Some(d) = self.active() else {
            return;
        };
        if d.evaluate.mass.is_some()
            || d.evaluate.mass_asked
            || !matches!(d.mode, Mode::Model)
            || d.selected_whole_bodies().is_empty()
        {
            return;
        }
        if let Some(d) = self.active_mut() {
            d.evaluate.mass_asked = true;
        }
        self.ask_mass();
    }

    /// Time Rebuild (Part Performance): the part rebuilt
    /// whole apart from its own results, each feature timed. It takes as
    /// long as Rebuild and the engine does nothing else meanwhile, so it
    /// holds the app as Rebuild does, named, Stop offered; nothing of the
    /// part changes. The panel opens to show it.
    fn time_rebuild(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.state.part.is_none() {
            return Err(words::THIS_DOCUMENT_HAS_NO_PART.into());
        }
        if d.evaluate.timing {
            return Ok(());
        }
        d.evaluate.panel = Some(EvalPanel::Performance);
        d.pane.look_selected = None;
        d.evaluate.timing = true;
        d.evaluate.performance_error = None;
        let doc = d.id;
        self.worker
            .submit_as(Task::named(words::TIMING_THE_REBUILD.text()), move |k| {
                let r = block(k.part_performance(PerformanceParams { doc }))
                    .map_err(|e| human_text(&e));
                KernelReply::Evaluate {
                    doc,
                    reply: EvalReply::Performance(r),
                }
            });
        Ok(())
    }
}

/// A feature's line in Part Performance.
#[derive(Clone, Debug, PartialEq)]
pub struct TimeRow {
    pub object: ObjectName,
    pub label: String,
    pub seconds: f64,
    /// Of the slowest's time: how long its bar is.
    pub of_slowest: f32,
    /// Of the times added up.
    pub share: f64,
    pub failed: bool,
}

/// What was timed, slowest first; those that took under a millisecond
/// last, in the timeline's order, as the rebuild gave them.
pub fn time_rows(r: &PerformanceResult) -> Vec<TimeRow> {
    let added: f64 = r.objects.iter().map(|o| o.seconds).sum();
    let slowest = r.objects.iter().map(|o| o.seconds).fold(0.0, f64::max);
    let mut rows: Vec<TimeRow> = r
        .objects
        .iter()
        .map(|o| TimeRow {
            object: o.object.clone(),
            label: o.label.clone(),
            seconds: o.seconds,
            of_slowest: if slowest > 0.0 {
                (o.seconds / slowest) as f32
            } else {
                0.0
            },
            share: if added > 0.0 { o.seconds / added } else { 0.0 },
            failed: o.failed,
        })
        .collect();
    // a stable sort: equal times keep the timeline's order
    rows.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
    rows
}

/// An algorithmic part's times by the script's line that made what was
/// timed, slowest first: a line in a loop adds up every
/// feature it made, and its row selects the first. What no line made (the
/// standard planes) is left out.
pub fn line_rows(
    r: &PerformanceResult,
    lines: &std::collections::BTreeMap<ObjectName, u32>,
    script: &str,
) -> Vec<TimeRow> {
    let mut by_line: std::collections::BTreeMap<u32, TimeRow> = Default::default();
    for o in &r.objects {
        let Some(&line) = lines.get(&o.object) else {
            continue;
        };
        let row = by_line.entry(line).or_insert_with(|| {
            let code = script
                .lines()
                .nth(line.saturating_sub(1) as usize)
                .map(str::trim)
                .unwrap_or_default();
            TimeRow {
                object: o.object.clone(),
                label: words::line_line_code(&code, &line).to_string(),
                seconds: 0.0,
                of_slowest: 0.0,
                share: 0.0,
                failed: false,
            }
        });
        row.seconds += o.seconds;
        row.failed |= o.failed;
    }
    let mut rows: Vec<TimeRow> = by_line.into_values().collect();
    let added: f64 = rows.iter().map(|r| r.seconds).sum();
    let slowest = rows.iter().map(|r| r.seconds).fold(0.0, f64::max);
    for row in &mut rows {
        row.of_slowest = if slowest > 0.0 {
            (row.seconds / slowest) as f32
        } else {
            0.0
        };
        row.share = if added > 0.0 {
            row.seconds / added
        } else {
            0.0
        };
    }
    rows.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
    rows
}

/// How many of what was timed are features, as the tree has them: not
/// its sketches, planes, axes or points, nor the standard planes.
pub fn features_timed(d: &OpenDocument, r: &PerformanceResult) -> usize {
    use cad_core::document::FeatureKind as K;
    let Some(p) = d.state.part.as_ref() else {
        return 0;
    };
    r.objects
        .iter()
        .filter(|o| {
            p.features.iter().any(|f| {
                f.name == o.object && !matches!(f.kind, K::Sketch | K::Plane | K::Axis | K::Point)
            })
        })
        .count()
}

/// A body's line in Part Performance: how many triangles draw it.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshRow {
    pub body: ObjectName,
    pub label: String,
    pub triangles: u64,
    pub of_most: f32,
}

/// Each body of the part at the bar by its triangles, the most first,
/// counted as its mesh came (`OpenDocument::body_triangles`).
pub fn mesh_rows(d: &OpenDocument) -> Vec<MeshRow> {
    let Some(p) = d.state.part.as_ref() else {
        return vec![];
    };
    let counted = |b: &ObjectName| {
        d.body_triangles
            .get(&(p.name.clone(), b.clone()))
            .copied()
            .unwrap_or(0)
    };
    let most = p.bodies.iter().map(|b| counted(&b.name)).max().unwrap_or(0);
    let mut rows: Vec<MeshRow> = p
        .bodies
        .iter()
        .map(|b| {
            let triangles = counted(&b.name);
            MeshRow {
                body: b.name.clone(),
                label: b.label.clone(),
                triangles,
                of_most: if most > 0 {
                    triangles as f32 / most as f32
                } else {
                    0.0
                },
            }
        })
        .collect();
    rows.sort_by(|a, b| b.triangles.cmp(&a.triangles));
    rows
}

/// A part at one level in an assembly's Part Performance:
/// its components shown that draw with that mesh, the triangles of one and
/// of them all.
#[derive(Clone, Debug, PartialEq)]
pub struct UseRow {
    pub label: String,
    pub level: cad_core::assembly::MeshLevel,
    pub components: Vec<ObjectName>,
    pub each: u64,
    pub total: u64,
    pub of_most: f32,
}

/// What an assembly draws, the most triangles first: each part at each
/// level with the components drawn so, hidden and left out ones not counted.
pub fn use_rows(d: &OpenDocument) -> Vec<UseRow> {
    let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_ref()) else {
        return vec![];
    };
    let mut rows: Vec<UseRow> = vec![];
    for c in a.components.iter().filter(|c| v.shows(a, &c.name)) {
        let key = crate::assembly_edit::mesh_key(c);
        let each = v.meshes.get(&key).map_or(0, |m| m.triangle_count() as u64);
        match rows
            .iter_mut()
            .find(|r| r.level == c.mesh && r.label == c.part.label && r.each == each)
        {
            Some(r) => r.components.push(c.name.clone()),
            None => rows.push(UseRow {
                label: c.part.label.clone(),
                level: c.mesh,
                components: vec![c.name.clone()],
                each,
                total: 0,
                of_most: 0.0,
            }),
        }
    }
    for r in &mut rows {
        r.total = r.each * r.components.len() as u64;
    }
    let most = rows.iter().map(|r| r.total).max().unwrap_or(0);
    for r in &mut rows {
        r.of_most = if most > 0 {
            r.total as f32 / most as f32
        } else {
            0.0
        };
    }
    rows.sort_by(|a, b| b.total.cmp(&a.total));
    rows
}

/// A time as Part Performance says it: "<1 ms", "38 ms", "1.24 s".
pub fn took_text(seconds: f64) -> String {
    let ms = seconds * 1000.0;
    if ms < 1.0 {
        "<1 ms".into()
    } else if ms < 1000.0 {
        format!("{} ms", ms.round())
    } else if seconds < 10.0 {
        cad_words::Shown::new(format!("{seconds:.2} s")).to_string()
    } else {
        cad_words::Shown::new(format!("{seconds:.1} s")).to_string()
    }
}

/// A count as Part Performance says it: "640", "12.4k", "1.26 M".
pub fn count_text(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => cad_words::Shown::new(format!("{:.1}k", n as f64 / 1e3)).to_string(),
        _ => cad_words::Shown::new(format!("{:.2} M", n as f64 / 1e6)).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(form: Form) -> ElementInfo {
        ElementInfo {
            element: ElementName("Face1".into()),
            form,
            area: None,
            length: None,
            radius: None,
            direction: None,
            position: None,
            made_by: None,
            arc: None,
            axis_ends: None,
        }
    }

    fn value<'a>(r: &'a [Reading], label: &str) -> Option<&'a str> {
        r.iter()
            .find(|x| x.label == label)
            .map(|x| x.value.as_str())
    }

    #[test]
    fn one_pick_says_its_size() {
        let hole = ElementInfo {
            area: Some(31.4159),
            radius: Some(2.5),
            ..info(Form::Cylinder)
        };
        let r = readings(&[&hole], None, cad_core::units::Units::MM);
        assert_eq!(value(&r, "Radius"), Some("2.5 mm"));
        assert_eq!(value(&r, "Diameter"), Some("5 mm"));
        assert!(value(&r, "Area").is_some());
        let corner = ElementInfo {
            position: Some([1.0, -2.0, 3.5]),
            ..info(Form::Point)
        };
        let r = readings(&[&corner], None, cad_core::units::Units::MM);
        assert_eq!(value(&r, "Y"), Some("-2 mm"));
    }

    #[test]
    #[ignore = "draft: Measure gives minimum, centre and maximum, Axis distance gone; this changes at its hardening"]
    fn two_picks_say_how_far_apart_and_at_what_angle() {
        let a = ElementInfo {
            position: Some([0.0, 0.0, 0.0]),
            ..info(Form::Point)
        };
        let b = ElementInfo {
            position: Some([3.0, 4.0, 0.0]),
            radius: Some(1.0),
            direction: Some([0.0, 0.0, 1.0]),
            ..info(Form::Circle)
        };
        let d = DistanceResult {
            distance: 4.0,
            points: [[0.0; 3], [2.4, 3.2, 0.0]],
        };
        let r = readings(&[&a, &b], Some(&d), cad_core::units::Units::MM);
        assert_eq!(value(&r, "Centre distance"), Some("5 mm"));
        assert_eq!(value(&r, "Minimum distance"), Some("4 mm"));
        assert_eq!(value(&r, "dX"), Some("3 mm"), "centre to centre");
        assert_eq!(value(&r, "dY"), Some("4 mm"));
        // two faces: parallel, how far along their normal; the angle
        let top = ElementInfo {
            position: Some([0.0, 0.0, 4.0]),
            direction: Some([0.0, 0.0, 1.0]),
            ..info(Form::Plane)
        };
        let bottom = ElementInfo {
            position: Some([5.0, 2.0, 0.0]),
            direction: Some([0.0, 0.0, -1.0]),
            ..info(Form::Plane)
        };
        let d = DistanceResult {
            distance: 4.0,
            points: [[1.0, 1.0, 4.0], [1.0, 1.0, 0.0]],
        };
        let r = readings(&[&top, &bottom], Some(&d), cad_core::units::Units::MM);
        assert_eq!(value(&r, "Normal distance"), Some("4 mm"));
        assert_eq!(value(&r, "Distance"), Some("4 mm"));
        assert_eq!(value(&r, "dZ"), Some("4 mm"));
        assert_eq!(value(&r, "Angle"), Some("0°"));
        let side = ElementInfo {
            direction: Some([1.0, 0.0, 0.0]),
            ..info(Form::Plane)
        };
        assert_eq!(
            value(
                &readings(&[&top, &side], None, cad_core::units::Units::MM),
                "Angle"
            ),
            Some("90°")
        );
        // a line at 30° up from a flat face
        let line = ElementInfo {
            direction: Some([30f64.to_radians().cos(), 0.0, 30f64.to_radians().sin()]),
            ..info(Form::Line)
        };
        assert_eq!(
            value(
                &readings(&[&top, &line], None, cad_core::units::Units::MM),
                "Angle"
            ),
            Some("30°")
        );
        // two parallel holes: their axes' distance
        let hole = |x: f64| ElementInfo {
            position: Some([x, 0.0, 7.0]),
            direction: Some([0.0, 0.0, 1.0]),
            radius: Some(1.0),
            ..info(Form::Cylinder)
        };
        let (h1, h2) = (hole(0.0), hole(12.0));
        assert_eq!(
            value(
                &readings(&[&h1, &h2], None, cad_core::units::Units::MM),
                "Axis distance"
            ),
            Some("12 mm")
        );
    }

    /// A circle and a cylinder: how far the circle's centre is from the
    /// cylinder's axis.
    #[test]
    #[ignore = "draft: Measure works out the centre distance from what each pick is; this changes at its hardening"]
    fn a_circle_and_a_cylinder_say_their_centre_distance() {
        let mut circle = info(Form::Circle);
        circle.position = Some([10.0, 4.0, 3.0]);
        circle.direction = Some([0.0, 0.0, 1.0]);
        let mut cylinder = info(Form::Cylinder);
        cylinder.position = Some([0.0, 0.0, 7.0]);
        cylinder.direction = Some([0.0, 0.0, 1.0]);
        for picks in [[&circle, &cylinder], [&cylinder, &circle]] {
            let r = readings(&picks, None, Units::MM);
            assert_eq!(
                value(&r, "Centre distance").map(str::to_owned),
                Some(
                    Units::MM
                        .show((116.0f64).sqrt(), Quantity::Length)
                        .to_string()
                )
            );
        }
    }

    #[test]
    fn more_picks_add_up() {
        let e = |l: f64| ElementInfo {
            length: Some(l),
            ..info(Form::Line)
        };
        let (a, b, c) = (e(1.0), e(2.0), e(3.5));
        let r = readings(&[&a, &b, &c], None, cad_core::units::Units::MM);
        assert_eq!(value(&r, "Total length"), Some("6.5 mm"));
    }

    #[test]
    fn mass_from_density_and_volume() {
        // a litre of water weighs a kilogram; a steel 10 mm cube 7.85 g
        assert!((mass::mass_of(1000.0, 1e6) - 1.0).abs() < 1e-12);
        assert!((mass::mass_of(7850.0, 1000.0) - 0.00785).abs() < 1e-12);
        // grams in millimetres, kilograms in metres
        let metres = Units::of(cad_core::units::LengthUnit::M);
        assert_eq!(Units::MM.show(0.00785, Quantity::Mass), "7.85 g");
        assert_eq!(metres.show(2.5, Quantity::Mass), "2.5 kg");
    }

    /// The panel's inertia rows: principal moments smallest first, the
    /// moments along the axes, products +∫xy dm; noise reads 0.
    #[test]
    fn inertia_rows_in_the_usual_order() {
        // kg·mm²: a point mass 2 kg at (3, 4, 0) mm about the origin,
        // with a speck of noise in xz
        let mut t = mass::moved(&[[0.0; 3]; 3], 2.0, [3.0, 4.0, 0.0]);
        t[0][2] = 1e-5;
        t[2][0] = 1e-5;
        // in metres the panel reads kg·m², as it always did in millimetres
        let r = inertia_readings(&t, Units::of(cad_core::units::LengthUnit::M));
        let labels: Vec<&str> = r.iter().map(|x| x.label).collect();
        assert_eq!(
            labels,
            ["Px", "Py", "Pz", "Lxx", "Lyy", "Lzz", "Lxy", "Lxz", "Lyz"]
        );
        assert_eq!(value(&r, "Px"), Some("0"), "along the line through it");
        assert_eq!(value(&r, "Pz"), Some("5.000e-5"));
        assert_eq!(value(&r, "Lxx"), Some("3.200e-5"));
        assert_eq!(value(&r, "Lxy"), Some("2.400e-5"), "+∫xy dm");
        assert_eq!(value(&r, "Lxz"), Some("0"), "noise");
    }

    #[test]
    fn inertia_reads_to_four_figures() {
        // kg·m², a metre part's (the value given in kg·mm², as kept)
        let metres = Units::of(cad_core::units::LengthUnit::M);
        let format_inertia = |v: f64| metres.number(v * 1e6, Quantity::Inertia);
        assert_eq!(format_inertia(0.0), "0");
        assert_eq!(format_inertia(1.308333e-7), "1.308e-7");
        assert_eq!(format_inertia(-4.1883e-6), "-4.188e-6");
        assert_eq!(format_inertia(0.052341), "0.05234");
        assert_eq!(format_inertia(12.3456), "12.35");
        assert_eq!(format_inertia(2.5e5), "2.500e5");
    }

    // ------------------------------------------------- in the app (mock)

    use crate::LaunchOptions;
    use serde_json::json;

    /// A blank part, with its planes.
    fn blank() -> AppState {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s
    }

    /// The mock's sample part: one body, Pad (Boss-Extrude1).
    fn app() -> AppState {
        let mut s = blank();
        s.worker.submit(|k| {
            let info = block(k.doc_open(std::path::Path::new("/tmp/bracket.vola"))).unwrap();
            KernelReply::ShowcaseBuilt {
                tree: block(k.doc_tree(info.id)).unwrap(),
                problem: None,
            }
        });
        s.settle();
        s
    }

    fn said(s: &AppState) -> String {
        s.status_text().map(|m| m.0).unwrap_or_default().to_string()
    }

    fn pick(s: &mut AppState, face: &str) {
        s.run(
            "selection.set",
            json!({ "object": "Pad", "element": face, "extend": false }),
        );
    }

    /// Measure takes picks one after another, a second click takes one
    /// out, a click on nothing clears them; Esc closes it, letting go.
    #[test]
    fn measure_picks_add_up_and_esc_closes_it() {
        let mut s = app();
        s.run("evaluate.measure", Value::Null);
        assert_eq!(s.active().unwrap().evaluate.panel, Some(EvalPanel::Measure));
        assert!(hint(s.active().unwrap()).unwrap().contains("select faces"));
        pick(&mut s, "Face1");
        pick(&mut s, "Face2");
        assert_eq!(picks(s.active().unwrap()).len(), 2, "{}", said(&s));
        pick(&mut s, "Face1");
        assert_eq!(
            picks(s.active().unwrap()),
            vec![(ObjectName::from("Pad"), ElementName("Face2".into()))],
            "out again"
        );
        s.run("selection.set", json!({}));
        assert!(picks(s.active().unwrap()).is_empty(), "a click on nothing");
        pick(&mut s, "Face3");
        s.run("selection.clear", Value::Null);
        let d = s.active().unwrap();
        assert_eq!(d.evaluate.panel, None);
        assert!(d.selection.is_empty());
        // toggled from the bar, and not while a sketch is open
        s.run("evaluate.measure", Value::Null);
        s.run("evaluate.measure", Value::Null);
        assert_eq!(s.active().unwrap().evaluate.panel, None);
    }

    /// Measure's distance shows in the view while its panel is open: a line between the nearest points, its value
    /// beside it; none for picks that touch.
    #[test]
    fn measures_distance_is_called_out_in_the_view() {
        let mut s = app();
        let d = s.active_mut().unwrap();
        let pick = |e: &str| (ObjectName::from("Pad"), ElementName(e.into()));
        let result = |distance: f64| DistanceResult {
            distance,
            points: [[0.0, 0.0, 0.0], [0.0, 0.0, distance]],
        };
        d.evaluate.distance = Some((pick("Face1"), pick("Face2"), Some(result(5.0))));
        for e in ["Face1", "Face2"] {
            d.selection.items.push(SelectionItem {
                object: "Pad".into(),
                element: Some(ElementName(e.into())),
            });
        }
        assert_eq!(callout(d), None, "the panel shut");
        d.evaluate.panel = Some(EvalPanel::Measure);
        let (ends, label) = callout(d).expect("called out");
        assert_eq!(ends[1], DVec3::new(0.0, 0.0, 5.0));
        assert_eq!(label, "5 mm");
        // picked since: what was said was of others
        d.selection.items[1].element = Some(ElementName("Face3".into()));
        assert_eq!(callout(d), None, "not of these picks");
        d.selection.items[1].element = Some(ElementName("Face2".into()));
        d.evaluate.distance = Some((pick("Face1"), pick("Face2"), Some(result(0.0))));
        assert_eq!(callout(d), None, "touching");
    }

    /// Mass Properties of the bodies selected, when some are, as
    /// Selected Items; else of the part.
    #[test]
    fn mass_properties_of_the_bodies_selected() {
        let mut s = app();
        let d = s.active_mut().unwrap();
        let part = d.state.part.as_mut().unwrap();
        let mut second = part.bodies[0].clone();
        second.name = "Pad2".into();
        second.id = "Pad2".into();
        second.label = "Body 2".into();
        part.bodies.push(second);
        let body = |name: &str, volume: f64| cad_protocol::evaluate::BodyMass {
            body: name.into(),
            volume: Some(volume),
            area: 6.0 * volume.powf(2.0 / 3.0),
            centre: [0.0; 3],
            inertia: [[0.0; 3]; 3],
            mass: None,
            empty: None,
        };
        let r = MassPropertiesResult {
            parts: Default::default(),
            bodies: vec![body("Pad", 1000.0), body("Pad2", 500.0)],
        };
        let (m, chosen) = chosen_mass(d, &r, &d.library());
        assert_eq!(
            (m.volume, chosen),
            (1500.0, None),
            "nothing selected: the part"
        );
        d.selection.set(SelectionItem {
            object: "Pad2".into(),
            element: None,
        });
        let (m, chosen) = chosen_mass(d, &r, &d.library());
        assert_eq!((m.volume, chosen), (500.0, Some((1, 2))));
        assert_eq!(m.bodies.len(), 1);
    }

    /// Mass Properties weigh each solid by its material's density, its
    /// inertia too; one without a material has no
    /// mass, and says so.
    #[test]
    fn mass_properties_weigh_bodies_by_their_material() {
        let mut s = app();
        s.run(
            "look.apply",
            json!({ "kind": "material", "name": "Steel", "bodies": ["Pad"] }),
        );
        s.settle();
        s.run("evaluate.mass_properties", Value::Null);
        s.settle();
        let d = s.active().unwrap();
        let r = d.evaluate.mass.clone().expect("measured");
        let m = part_mass(d, &r, &d.library());
        assert!((m.mass - 0.00785).abs() < 1e-12, "{m:?}");
        assert!(m.unweighed.is_empty());
        assert_eq!(m.centre, Some([0.0; 3]));
        // the mock's 10 mm cube in steel: m·a²/6 about its centre, kg·mm²
        let i = m.inertia.expect("weighed");
        assert!((i[0][0] - 0.00785 * 100.0 / 6.0).abs() < 1e-12, "{i:?}");
        assert_eq!((i[1][1], i[2][2], i[0][1]), (i[0][0], i[0][0], 0.0));
        assert_eq!(m.bodies[0].inertia, Some(i), "one body: its own");
        assert_eq!(
            Units::of(cad_core::units::LengthUnit::M).number(i[0][0], Quantity::Inertia),
            "1.308e-7",
            "kg·m², shown in a metre part"
        );
        s.run(
            "look.apply",
            json!({ "kind": "material", "name": null, "bodies": ["Pad"] }),
        );
        s.settle();
        let d = s.active().unwrap();
        let m = part_mass(d, d.evaluate.mass.as_ref().unwrap(), &d.library());
        assert_eq!(m.unweighed, ["Boss-Extrude1"]);
        assert_eq!(m.mass, 0.0);
        assert_eq!(m.inertia, None, "nothing weighs");
        assert_eq!(m.volume, 1000.0, "its volume all the same");
        // one floating panel at a time
        s.run(
            "look.select",
            json!({ "kind": "material", "name": "Steel" }),
        );
        assert_eq!(s.active().unwrap().evaluate.panel, None);
    }

    fn type_in(s: &mut AppState, text: &str) {
        for ch in text.chars() {
            let key = match ch {
                ' ' => "space".to_owned(),
                '.' => "period".to_owned(),
                '-' => "minus".to_owned(),
                c => c.to_string(),
            };
            assert!(s.text_input_chord(&key, Some(ch), &key), "typed {ch:?}");
        }
    }

    fn weighed(s: &AppState) -> PartMass {
        let d = s.active().unwrap();
        part_mass(d, d.evaluate.mass.as_ref().expect("measured"), &d.library())
    }

    #[test]
    fn masses_typed_in_grams_or_kilograms() {
        // grams in a millimetre part, kilograms in a metre one
        let (g, kg) = (Units::MM, Units::of(cad_core::units::LengthUnit::M));
        let near = |a: Result<f64, cad_words::Text>, b: f64| (a.unwrap() - b).abs() < 1e-12;
        assert!(near(parse_mass("180", g), 0.18));
        assert!(near(parse_mass("2.5", kg), 2.5));
        assert!(near(parse_mass("180 g", kg), 0.18));
        assert!(near(parse_mass("0.25kg", g), 0.25));
        assert!((parse_mass("1 lb", g).unwrap() - 0.45359237).abs() < 1e-12);
        assert!((parse_mass("2 oz", g).unwrap() - 0.0566990463).abs() < 1e-9);
        assert!(near(parse_mass("1,200", g), 1.2));
        // "1,5" is no 15
        assert!(parse_mass("1,5", kg).is_err());
        assert!(parse_mass("0", g).is_err(), "nothing weighs nothing");
        assert!(parse_mass("-3", g).is_err());
        assert!(parse_mass("heavy", g).is_err());
        assert!(parse_mass("3 st", g).is_err());
        assert_eq!(g.show(0.18, Quantity::Mass), "180 g");
        assert_eq!(kg.show(1.25, Quantity::Mass), "1.25 kg");
    }

    /// A body's mass typed over its material's in Mass Properties: the field starts empty (the steel's mass faint
    /// under it), a number typed is grams as the field reads; the body
    /// weighs that, its inertia scaled by the ratio, the part with it;
    /// one undo step. Its centre typed on one axis moves its weight
    /// there; cleared, each goes back to the computed.
    #[test]
    #[ignore = "draft: a mass is read by Units::read, which words a text that is not a mass otherwise; this changes at its hardening"]
    fn a_typed_mass_and_centre_override_the_material_s() {
        let mut s = app();
        s.run(
            "look.apply",
            json!({ "kind": "material", "name": "Steel", "bodies": ["Pad"] }),
        );
        s.settle();
        s.run("evaluate.body_mass", json!({ "body": "Pad" }));
        s.settle();
        let d = s.active().unwrap();
        assert_eq!(d.evaluate.panel, Some(EvalPanel::Mass), "it opens");
        let typing = d.pane.typing.as_ref().expect("typing");
        assert_eq!(typing.target, PartField::BodyMass { body: "Pad".into() });
        assert_eq!(typing.buf.text, "", "nothing typed yet");
        let steel = weighed(&s).bodies[0].clone();
        assert!((steel.mass.unwrap() - 0.00785).abs() < 1e-12);
        assert!(!steel.mass_typed());
        type_in(&mut s, "25");
        s.commit_typing();
        s.settle();
        let body = s.active().unwrap().bodies()[0].clone();
        assert_eq!(body.mass.and_then(|o| o.mass), Some(0.025));
        assert_eq!(s.active().unwrap().state.undo[0], "Override Mass");
        let m = weighed(&s);
        let b = &m.bodies[0];
        assert!(b.mass_typed());
        assert_eq!(b.mass, Some(0.025));
        assert_eq!(b.computed_mass, steel.mass, "the steel's, to show faint");
        let ratio = 0.025 / 0.00785;
        let i = b.inertia.unwrap();
        assert!((i[0][0] - steel.inertia.unwrap()[0][0] * ratio).abs() < 1e-12);
        assert_eq!(m.mass, 0.025, "the part weighs it");
        // the field opens on what is typed; the same again changes nothing
        s.run("evaluate.body_mass", json!({ "body": "Pad" }));
        assert_eq!(
            s.active().unwrap().pane.typing.as_ref().unwrap().buf.text,
            "25"
        );
        s.commit_typing();
        s.settle();
        assert_eq!(s.active().unwrap().state.undo[0], "Override Mass");
        assert_eq!(
            s.active().unwrap().state.undo.get(1).map(String::as_str),
            Some("Apply Steel")
        );
        // the centre on Z, under its disclosure
        s.run("evaluate.body_details", json!({ "body": "Pad" }));
        assert!(
            s.active()
                .unwrap()
                .evaluate
                .open_bodies
                .contains(&ObjectName::from("Pad"))
        );
        s.run("evaluate.body_centre", json!({ "body": "Pad", "axis": 2 }));
        type_in(&mut s, "-12.5");
        s.commit_typing();
        s.settle();
        let m = weighed(&s);
        assert_eq!(m.bodies[0].centre, [0.0, 0.0, -12.5]);
        assert_eq!(m.bodies[0].computed_centre, [0.0; 3]);
        assert_eq!(m.centre, Some([0.0, 0.0, -12.5]));
        // undone: the centre computed again, the mass still typed
        s.run("edit.undo", Value::Null);
        s.settle();
        let m = weighed(&s);
        assert_eq!(m.bodies[0].centre, [0.0; 3]);
        assert_eq!(m.bodies[0].mass, Some(0.025));
        // the mass cleared: the steel's again, no override left
        s.run("evaluate.body_mass", json!({ "body": "Pad" }));
        for _ in 0..2 {
            assert!(s.text_input_chord("backspace", None, "backspace"));
        }
        s.commit_typing();
        s.settle();
        let d = s.active().unwrap();
        assert_eq!(d.bodies()[0].mass, None);
        assert_eq!(d.state.undo[0], "Remove Mass Override");
        let m = weighed(&s);
        assert_eq!(m.bodies[0].mass, steel.mass);
        // with no material, a typed mass is the body's all the same
        s.run(
            "look.apply",
            json!({ "kind": "material", "name": null, "bodies": ["Pad"] }),
        );
        s.settle();
        s.run("evaluate.body_mass", json!({ "body": "Pad" }));
        type_in(&mut s, "180");
        s.commit_typing();
        s.settle();
        let m = weighed(&s);
        assert_eq!(m.bodies[0].mass, Some(0.18));
        assert!(m.unweighed.is_empty(), "it weighs");
        // a mass that is not one says so and keeps what there was
        s.run("evaluate.body_mass", json!({ "body": "Pad" }));
        for _ in 0..3 {
            assert!(s.text_input_chord("backspace", None, "backspace"));
        }
        type_in(&mut s, "lots");
        s.commit_typing();
        assert!(said(&s).contains("not a mass"), "{}", said(&s));
        s.settle();
        assert_eq!(weighed(&s).bodies[0].mass, Some(0.18));
    }

    /// Section View cuts at the Front Plane to start with, follows a plane
    /// clicked, takes a typed offset and flips; OK keeps it on, Cancel in
    /// the tool opened again puts it back, Exit turns it off.
    #[test]
    fn section_view_cuts_where_it_is_told() {
        let mut s = blank();
        s.run("evaluate.section_view", Value::Null);
        let message = said(&s);
        let d = s.active_mut().unwrap();
        assert_eq!(
            d.evaluate.panel,
            Some(EvalPanel::Section),
            "{message} {:?}",
            d.all_planes()
        );
        sync_scene(d);
        let cut = d.scene.section.expect("cutting");
        assert_eq!(cut.normal, [0.0, -1.0, 0.0], "the Front Plane's side goes");
        // a plane clicked while its panel is open is where it cuts
        let top = d
            .all_planes()
            .iter()
            .find(|p| p.standard == Some(cad_core::document::OriginPlane::Top))
            .unwrap()
            .name
            .clone();
        s.run("selection.set", json!({ "object": top.as_str() }));
        s.run("evaluate.section_offset", Value::Null);
        for (key, ch) in [("2", '2'), ("period", '.'), ("5", '5')] {
            assert!(s.text_input_chord(key, Some(ch), key));
        }
        s.commit_typing();
        s.run("evaluate.section_flip", Value::Null);
        let d = s.active_mut().unwrap();
        sync_scene(d);
        let cut = d.scene.section.unwrap();
        assert_eq!(cut.normal, [0.0, 0.0, -1.0], "flipped: the side below goes");
        assert!((cut.origin[2] - 2.5).abs() < 1e-9, "{:?}", cut.origin);
        assert!(d.selection.is_empty(), "a click there picks nothing else");
        // OK keeps it, the tool closed; pressed again, the tool opens on
        // it, and Esc there puts back what showed; Exit turns it off
        s.run("evaluate.section_accept", Value::Null);
        let d = s.active_mut().unwrap();
        assert!(d.evaluate.panel.is_none() && d.evaluate.section.is_some());
        s.run("evaluate.section_view", Value::Null);
        s.run("evaluate.section_flip", Value::Null);
        s.run("selection.clear", Value::Null);
        let d = s.active_mut().unwrap();
        assert!(d.evaluate.panel.is_none());
        assert!(d.evaluate.section.as_ref().unwrap().flipped, "put back");
        s.run("evaluate.section_exit", Value::Null);
        let d = s.active_mut().unwrap();
        sync_scene(d);
        assert!(d.scene.section.is_none());
    }

    /// The section's offset and tilt, and a body's centre,
    /// read as every numeric field does, the part's variables too; a
    /// section's face is named by its body and the axis it faces.
    #[test]
    fn evaluate_fields_know_variables_and_a_face_says_whose() {
        let mut s = blank();
        s.run("evaluate.section_view", Value::Null);
        let d = s.active_mut().unwrap();
        d.state
            .part
            .as_mut()
            .unwrap()
            .variables
            .push(cad_core::document::Variable {
                name: "depth".into(),
                expression: "10".into(),
                value: 10.0,
                ..Default::default()
            });
        s.set_section_offset("=depth/2").unwrap();
        let d = s.active().unwrap();
        assert_eq!(d.evaluate.section.as_ref().unwrap().offset, 5.0);
        s.set_section_tilt(0, "=depth*2").unwrap();
        assert_eq!(
            s.active().unwrap().evaluate.section.as_ref().unwrap().tilt[0],
            20.0
        );
        assert!(s.set_section_offset("=nope").is_err());
        assert_eq!(face_label(Some("Body2"), DVec3::Z), "Face of Body2 (+Z)");
        assert_eq!(
            face_label(Some("Body2"), -DVec3::X),
            "Face of Body2 (\u{2212}X)"
        );
        assert_eq!(
            face_label(Some("Body2"), DVec3::new(1.0, 1.0, 0.0)),
            "Face of Body2"
        );
        assert_eq!(face_label(None, DVec3::Y), "Face (+Y)");
    }

    /// Section View's gizmo: while its panel is open, an
    /// arrow along the Front Plane's normal and Tilt's and Turn's rings;
    /// the arrow slides the cut, a ring tilts it about the gizmo, and the
    /// three values stay apart; typed, the cut follows each key, Esc puts
    /// it back.
    #[test]
    fn section_view_has_a_gizmo_and_follows_what_is_typed() {
        use cad_render::gizmo::{Handle, Motion};
        let mut s = blank();
        s.run("evaluate.section_view", Value::Null);
        let d = s.active_mut().unwrap();
        let g = section_gizmo(d).expect("a gizmo while the panel is open");
        assert_eq!(
            (g.arrows, g.rings),
            ([false, false, true], [true, true, false])
        );
        assert!((g.axes[2] - DVec3::new(0.0, -1.0, 0.0)).length() < 1e-12);
        let start = section_start(d).unwrap();
        section_drag(
            d,
            &start,
            Handle::Arrow(2),
            Motion::Shift(DVec3::new(0.0, -7.3, 0.0)),
            0.5,
            1.0,
        );
        assert_eq!(d.evaluate.section.as_ref().unwrap().offset, 7.5);
        let start = section_start(d).unwrap();
        section_drag(d, &start, Handle::Ring(0), Motion::Turn(89.6), 0.5, 1.0);
        let sec = d.evaluate.section.as_ref().unwrap();
        assert_eq!((sec.tilt, sec.offset), ([90.0, 0.0], 7.5));
        // Front's -Y turned a quarter about X: -Z; through where it slid to
        let (at, n) = sec.plane(d).unwrap();
        assert!((n - DVec3::new(0.0, 0.0, -1.0)).length() < 1e-9, "{n}");
        assert!((at - DVec3::new(0.0, -7.5, 0.0)).length() < 1e-9, "{at}");
        assert_eq!(
            section_label(d, Handle::Ring(0)).as_deref(),
            Some("Tilt 90°")
        );
        // Turn typed: each key moves it; Esc, as it was
        s.run("evaluate.section_tilt", json!({ "which": 1 }));
        for (key, ch) in [("3", '3'), ("0", '0')] {
            assert!(s.text_input_chord(key, Some(ch), key));
        }
        assert_eq!(
            s.active().unwrap().evaluate.section.as_ref().unwrap().tilt[1],
            30.0
        );
        assert!(s.text_input_chord("escape", None, "escape"));
        assert_eq!(
            s.active().unwrap().evaluate.section.as_ref().unwrap().tilt[1],
            0.0
        );
        // OK: the cut stays and the gizmo goes
        s.run("evaluate.section_accept", Value::Null);
        assert!(section_gizmo(s.active().unwrap()).is_none());
        assert!(s.active().unwrap().evaluate.section.is_some());
    }

    /// The Evaluate tab: Measure and Mass Properties light while their
    /// panel is open, Section while its tool runs: Measure
    /// started keeps the section as its OK would, and Section goes out.
    #[test]
    fn the_evaluate_tab_says_what_is_on() {
        use crate::command_bar::{Item, items};
        let mut s = blank();
        s.command_tab = crate::app_state::CommandTab::Evaluate;
        s.run("evaluate.section_view", Value::Null);
        s.run("evaluate.measure", Value::Null);
        let on: Vec<&str> = items(&s)
            .iter()
            .filter_map(|i| match i {
                Item::Button {
                    command, active, ..
                } if *active => Some(*command),
                _ => None,
            })
            .collect();
        assert_eq!(on, ["evaluate.measure"]);
        assert!(s.active().unwrap().evaluate.section.is_some());
    }
}

/// Where a section cuts in an assembly: `standard` (the
/// panel's Front, Top or Right) or one of the assembly's own planes
/// picked, as the assembly's own standard plane; a component's plane or
/// flat face picked, where the component is placed now, as a face is
/// taken in a part (it stays where it was put).
fn assembly_section_ref(
    d: &OpenDocument,
    args: &Value,
    object: Option<&str>,
    element: Option<&ElementName>,
) -> Result<SectionRef, cad_words::Text> {
    use cad_core::assembly::Datum;
    use cad_core::document::OriginPlane;
    const REFUSED: cad_words::Msg = words::A_SECTION_CUTS_AT_A_PLANE;
    if let Some(key) = str_arg(args, "standard") {
        let p = OriginPlane::ALL
            .into_iter()
            .find(|p| p.kept_name().to_lowercase().starts_with(key))
            .ok_or(REFUSED)?;
        return Ok(SectionRef::Standard(p));
    }
    let object = ObjectName::from(object.ok_or(REFUSED)?);
    let element = element.ok_or(REFUSED)?;
    let own = d.state.assembly.as_ref().is_some_and(|a| a.name == object);
    // where the component is drawn: its placement in the assembly
    let placed = |o: DVec3, n: DVec3| -> Option<(DVec3, DVec3)> {
        let obj = d.scene.objects.iter().find(|x| x.name == object)?;
        let m = glam::DMat4::from_cols_array_2d(&obj.transform.map(|c| c.map(f64::from)));
        Some((
            m.transform_point3(o),
            m.transform_vector3(n).try_normalize()?,
        ))
    };
    let component = d
        .state
        .assembly
        .as_ref()
        .and_then(|a| a.components.iter().find(|c| c.name == object))
        .map(|c| c.display_name())
        .unwrap_or_else(|| object.to_string());
    if let Some(datum) = Datum::from_token(element.as_str()) {
        let plane = datum.plane().ok_or(REFUSED)?;
        if own {
            return Ok(SectionRef::Standard(plane));
        }
        let f = plane.frame().map(DVec3::from_array);
        let (origin, normal) = placed(f[0], f[3]).ok_or(REFUSED)?;
        return Ok(SectionRef::Face {
            label: kept_label(words::display_name_of_component(&component, plane.said())),
            origin: origin.to_array(),
            normal: normal.to_array(),
        });
    }
    if !element.as_str().starts_with("Face") {
        return Err(REFUSED.into());
    }
    let (o, n) = d
        .face_frame(&object, element)
        .map_err(|_| REFUSED.to_owned())?;
    let (origin, normal) = placed(o, n).ok_or(REFUSED)?;
    Ok(SectionRef::Face {
        label: face_label(Some(&component), normal),
        origin: origin.to_array(),
        normal: normal.to_array(),
    })
}
