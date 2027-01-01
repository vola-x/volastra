//! A drawing's data: what the user made and what is saved. Projections are not
//! data: they are cached results of
//! `drawing.project`, kept by the app beside the drawing.
//!
//! Frames: a view's own content (dimensions it holds, sketch geometry
//! drawn on it) is in the view frame, model millimetres with y up, so it
//! moves and scales with the view. Sheet-owned content is in sheet
//! millimetres, y down.

use crate::geom::{Bounds, P2};
use crate::standard::{LengthUnit, Orientation, Paper, Projection, Scale, Standard};
use crate::style::Styles;
use cad_core::ids::{ElementName, ObjectName};
use cad_protocol::methods::drawing::{ElementGeometry, ViewFrame};
use cad_words::drawing::model as words;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

macro_rules! id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(
            Clone,
            Copy,
            Debug,
            Default,
            PartialEq,
            Eq,
            Hash,
            PartialOrd,
            Ord,
            Serialize,
            Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub u32);
    };
}

id!(SheetId, "A sheet of a drawing.");
id!(ViewId, "A view on a sheet.");
id!(
    AnnId,
    "An annotation: a dimension, note, mark or sketch shape."
);
id!(ModelId, "A part the drawing shows.");

/// Settings of one drawing, set from its template (Drawing Properties).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub standard: Standard,
    pub projection: Projection,
    /// Shown units only: everything is stored in millimetres.
    pub units: LengthUnit,
    /// The unit the masses of its title block and bills of materials read
    /// in, over their models'; none: as each model has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass: Option<cad_core::units::MassUnit>,
    /// Decimals of lengths: every dimension's, and its tolerance's, unless
    /// its style or itself says otherwise.
    pub precision: u8,
    /// Decimals of angles.
    pub angle_precision: u8,
    /// Dimension text templates; `{{dim}}` is the measured value.
    pub linear_text: String,
    pub angle_text: String,
    pub radius_text: String,
    pub diameter_text: String,
}

impl Settings {
    pub fn for_standard(standard: Standard) -> Settings {
        let units = match standard {
            Standard::Iso => LengthUnit::Mm,
            Standard::Ansi => LengthUnit::In,
        };
        Settings {
            standard,
            projection: standard.projection(),
            units,
            mass: None,
            // ISO's 0.1 mm, ANSI's .123 in
            precision: units.precision(),
            angle_precision: 0,
            linear_text: "{{dim}}".into(),
            angle_text: "{{dim}}°".into(),
            radius_text: "R{{dim}}".into(),
            diameter_text: "Ø{{dim}}".into(),
        }
    }
}

/// A user variable: `{{name}}` in any text (decision 5: the name keeps
/// the case it is written in; the value may be an expression).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Variable {
    pub name: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// A part the drawing shows: its document by label and path, the solid
/// views project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelLink {
    pub id: ModelId,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The part's file relative to the drawing's folder, tried first when
    /// it opens: a drawing and its parts moved together, or opened from
    /// another computer's PDM cache (whose layout is the same), find each other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rel: Option<String>,
    /// The part's document uid, to find it when it moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    pub object: ObjectName,
    /// Properties the drawing's text can name (`part_number`,
    /// `material`, ...) that the drawing sets for the part; one set here
    /// wins over the part's own.
    #[serde(default)]
    pub properties: BTreeMap<String, String>,
    /// What the part itself says, live, for `{{name}}`:
    /// its variables and the properties it knows (`material` from its
    /// bodies). The app keeps it current from the open part; never saved.
    #[serde(skip)]
    pub part_names: Vec<PartName>,
    /// The model is an assembly: its views
    /// show components, which a BOM counts, balloons number and `H`
    /// hides.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub assembly: bool,
    /// An assembly's components in the order inserted, live from the open
    /// assembly (never saved, as `part_names`).
    #[serde(skip)]
    pub components: Vec<ComponentInfo>,
    /// Which of the part's configurations its views show,
    /// as a component names its part's in an assembly; none: the part's
    /// default, whichever that is now. One part shown as two
    /// configurations is two of these, each view on the one it shows. One
    /// the part no longer has reads as its default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<cad_core::ids::ConfigurationId>,
    /// That configuration's name as the drawing last saw it: said when the
    /// part no longer has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration_name: Option<String>,
    /// The part's configurations, live from the open part (never saved, as
    /// `part_names`); empty: it has one.
    #[serde(skip)]
    pub configurations: Vec<cad_core::assembly::PartConfiguration>,
    /// Its display states and what each hides, as last seen:
    /// kept in the file, as its views' lines are, so the drawing opens as it
    /// was saved. Empty: not known, and its views show what the model shows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<ModelState>,
    /// An assembly's exploded views as last seen, kept as
    /// `states` are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exploded: Vec<ModelExploded>,
}

/// One of an assembly's exploded views as its drawing has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelExploded {
    pub id: cad_core::exploded::ExplodedId,
    pub name: String,
    /// The assembly draws its explode lines.
    #[serde(default)]
    pub lines: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<ModelMove>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trails: Vec<cad_protocol::methods::drawing::ExplodeTrail>,
}

/// What an exploded view draws away from where it is assembled.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelMove {
    #[serde(flatten)]
    pub moved: cad_protocol::methods::drawing::ExplodedMove,
    /// One body's: which of the component's faces, edges and vertices are
    /// its, each the first and how many.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elements: Option<[[u32; 2]; 3]>,
}

impl ModelExploded {
    /// How far it draws `element` of `component` from where it is assembled.
    pub fn by(&self, component: &ObjectName, element: &ElementName) -> [f64; 3] {
        use cad_core::ids::ElementKind;
        let of = element.parse();
        self.moves
            .iter()
            .filter(|m| {
                &m.moved.component == component
                    && m.elements.is_none_or(|[faces, edges, vertices]| {
                        of.is_some_and(|(kind, n)| {
                            let [first, count] = match kind {
                                ElementKind::Face => faces,
                                ElementKind::Edge => edges,
                                ElementKind::Vertex => vertices,
                            };
                            (first..first + count).contains(&n)
                        })
                    })
            })
            .fold([0.0; 3], |a, m| v3::add(a, m.moved.by))
    }
}

/// `g` moved `by`.
pub fn moved_geometry(mut g: ElementGeometry, by: [f64; 3]) -> ElementGeometry {
    if by == [0.0; 3] {
        return g;
    }
    let go = |p: &mut [f64; 3]| *p = v3::add(*p, by);
    match &mut g {
        ElementGeometry::Point { at } => go(at),
        ElementGeometry::Line { start, end } => {
            go(start);
            go(end);
        }
        ElementGeometry::Circle {
            center, start, end, ..
        } => {
            go(center);
            start.iter_mut().chain(end).for_each(go);
        }
        ElementGeometry::Curve { points } => points.iter_mut().for_each(go),
        ElementGeometry::Plane { origin, .. } | ElementGeometry::Cylinder { origin, .. } => {
            go(origin)
        }
        ElementGeometry::Surface { center } => go(center),
    }
    g
}

/// One of a model's display states as its drawing has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelState {
    pub id: cad_core::display_states::StateId,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default: bool,
    #[serde(
        default,
        skip_serializing_if = "cad_protocol::methods::drawing::StateHides::is_empty"
    )]
    pub hides: cad_protocol::methods::drawing::StateHides,
}

impl ModelLink {
    /// The state `id` names, else its default; none while its states are not
    /// known.
    pub fn state(&self, id: Option<cad_core::display_states::StateId>) -> Option<&ModelState> {
        id.and_then(|id| self.states.iter().find(|s| s.id == id))
            .or_else(|| self.states.iter().find(|s| s.default))
    }

    /// The configuration its views show, where the part has it: the one it
    /// names, else the part's default. None for a part with one.
    pub fn configuration_used(&self) -> Option<&cad_core::assembly::PartConfiguration> {
        self.configuration
            .and_then(|id| self.configurations.iter().find(|c| c.id == id))
            .or_else(|| self.configurations.iter().find(|c| c.default))
    }

    /// The name of the configuration its views are set to, as the part has it
    /// now, else as the drawing last saw it. None on the part's default, and
    /// where the part no longer has it (its default shows, and the Models
    /// panel says so).
    pub fn configuration_set(&self) -> Option<&str> {
        let id = self.configuration?;
        match self.configurations.iter().find(|c| c.id == id) {
            Some(c) => Some(c.name.as_str()),
            None if self.configurations.is_empty() => self.configuration_name.as_deref(),
            None => None,
        }
        .filter(|n| !n.is_empty())
    }

    /// It names a configuration its part no longer has (the part open, its
    /// configurations known): its default shows in its place.
    pub fn configuration_missing(&self, part_open: bool) -> bool {
        part_open
            && self
                .configuration
                .is_some_and(|id| !self.configurations.iter().any(|c| c.id == id))
    }

    /// The same part, whichever configuration of it each shows: by uid,
    /// else by file, and the same solid of it.
    pub fn same_part(&self, other: &ModelLink) -> bool {
        self.object == other.object
            && match (&self.uid, &other.uid) {
                (Some(a), Some(b)) => a == b,
                _ => self.path.is_some() && self.path == other.path || self.id == other.id,
            }
    }
}

/// A component of an assembly a drawing shows: what the BOM counts and
/// balloons number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComponentInfo {
    /// The engine's object (what projected curves name).
    pub name: ObjectName,
    /// Its part: one key for every instance of the part (its uid, else its
    /// file).
    pub part: String,
    /// That part whichever of its configurations is used, and the name of
    /// the one used; both empty for a part with one alone.
    pub configured: String,
    pub configuration: String,
    /// The part's name.
    pub label: String,
    /// As the tree names it (`Pin<2>`).
    pub display: String,
    /// What its part's properties come to as the configuration it uses, by
    /// key: its BOM row's part number and description.
    pub properties: std::collections::BTreeMap<String, String>,
    /// The one body of its part it is, by the body's
    /// name: a BOM row of its own, with that body's number.
    pub body: Option<String>,
    /// Its part's solid bodies in the part's order, each with its part
    /// number and description as the configuration it uses says them; empty for a part of one body.
    pub bodies: Vec<(String, [String; 2])>,
    /// What it is made of, each material once, and what it weighs as the
    /// assembly's units say it: a BOM's columns for them; empty while not
    /// known, or not set.
    pub material: String,
    pub mass: String,
}

impl ComponentInfo {
    /// What a BOM counts it under: its part, or its part's body.
    pub fn item_key(&self) -> String {
        match &self.body {
            Some(b) => format!("{}#{b}", self.part),
            None => self.part.clone(),
        }
    }

    /// Its own body's part number and description.
    pub fn body_number(&self) -> Option<&[String; 2]> {
        let b = self.body.as_ref()?;
        self.bodies.iter().find(|(n, _)| n == b).map(|(_, x)| x)
    }
}

/// A name the part gives drawings' text: a variable or a property.
#[derive(Clone, Debug, PartialEq)]
pub struct PartName {
    pub name: String,
    /// A number (a variable, in mm or degrees) or text (a property).
    pub value: crate::vars::Value,
    pub description: String,
    /// What a variable was called before a rename: a
    /// drawing closed through the rename still says `{{old}}` and reads
    /// the variable by it; never suggested.
    pub former: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub id: SheetId,
    pub name: String,
    pub paper: Paper,
    pub orientation: Orientation,
    /// `Custom` paper's size, landscape, millimetres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<P2>,
    pub scale: Scale,
    /// The sheet template it uses, by key: the app's
    /// own (`iso`, `ansi`), a file's (`file:Acme`) or the organisation's
    /// (`pdm:<id>`); the drawing draws the template's sheet for this
    /// one's paper and place ([`crate::template`]). None draws no border
    /// or title block. Read from `format` too: drawings saved before
    /// templates named their sheet format there, by the same keys.
    #[serde(
        default,
        alias = "format",
        deserialize_with = "crate::template::read_key",
        skip_serializing_if = "Option::is_none"
    )]
    pub template: Option<String>,
    /// Title block field values, by field name; a field unset shows its
    /// default. A value whose field the template has not is kept: it shows
    /// again on a template that has one.
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    /// In a sheet template's own document: which of a drawing's sheets it
    /// is drawn for (its first, or every one after).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<crate::template::SheetRole>,
    /// In a sheet template's own document: the sheet's border, zones,
    /// fields, pictures and projection symbol; its lines are its sketch,
    /// its fixed words its notes. What a drawing draws for the sheet is
    /// all of them made one ([`crate::template::flatten`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<Box<crate::format::FormatDef>>,
    /// Hidden from the outliner's eye: what is on it is not drawn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// What is on it cannot be moved (the outliner's lock).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// Its sketch, in sheet mm, y up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sketch: Option<crate::sketches::DrawingSketch>,
    /// Where its top-left corner was put on the canvas, millimetres, by
    /// dragging its grip. None: side by side in sheet
    /// order after the placed ones ([`Drawing::sheet_origin`]), as every
    /// drawing saved before sheets moved. Only the canvas reads it: the
    /// sheet's number is its place in `sheets`, which exports follow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<P2>,
}

impl Sheet {
    /// Width and height as drawn, millimetres.
    pub fn size(&self) -> P2 {
        let l = match self.paper {
            Paper::Custom => self.custom.unwrap_or(Paper::Custom.landscape()),
            p => p.landscape(),
        };
        match self.orientation {
            Orientation::Landscape => [l[0].max(l[1]), l[0].min(l[1])],
            Orientation::Portrait => [l[0].min(l[1]), l[0].max(l[1])],
        }
    }
}

/// The standard orientations, and isometrics from any corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "is")]
pub enum Orient {
    Front,
    Back,
    Top,
    Bottom,
    Left,
    Right,
    /// Seen from the corner `(x, y, z)`, each ±1; `(1, -1, 1)` is the
    /// usual front-right-top isometric.
    Iso {
        x: i8,
        y: i8,
        z: i8,
    },
}

impl Orient {
    pub const ISO: Orient = Orient::Iso { x: 1, y: -1, z: 1 };
    pub const PICKER: [Orient; 7] = [
        Orient::Front,
        Orient::Top,
        Orient::Right,
        Orient::ISO,
        Orient::Back,
        Orient::Bottom,
        Orient::Left,
    ];

    /// The orientation's name in English: what commands send, lowercased,
    /// and the Terminal reads. [`shown`](Self::shown) is the one a user reads.
    pub fn name(self) -> &'static str {
        match self {
            Orient::Front => "Front",
            Orient::Back => "Back",
            Orient::Top => "Top",
            Orient::Bottom => "Bottom",
            Orient::Left => "Left",
            Orient::Right => "Right",
            Orient::Iso { .. } => "Isometric",
        }
    }

    /// The orientation's name as a user reads it, in the language showing.
    pub fn shown(self) -> &'static str {
        match self {
            Orient::Front => words::FRONT.text(),
            Orient::Back => words::BACK.text(),
            Orient::Top => words::TOP.text(),
            Orient::Bottom => words::BOTTOM.text(),
            Orient::Left => words::LEFT.text(),
            Orient::Right => words::RIGHT.text(),
            Orient::Iso { .. } => words::ISOMETRIC.text(),
        }
    }

    pub fn frame(self) -> ViewFrame {
        let f = |tv: [f64; 3], right: [f64; 3]| ViewFrame {
            toward_viewer: tv,
            right,
        };
        match self {
            Orient::Front => f([0.0, -1.0, 0.0], [1.0, 0.0, 0.0]),
            Orient::Back => f([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]),
            Orient::Top => f([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
            Orient::Bottom => f([0.0, 0.0, -1.0], [1.0, 0.0, 0.0]),
            Orient::Right => f([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            Orient::Left => f([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
            Orient::Iso { x, y, z } => {
                let tv = v3::norm([x as f64, y as f64, z as f64]);
                frame_with_up(tv, [0.0, 0.0, 1.0])
            }
        }
    }
}

/// Small 3D vector helpers for view frames.
pub mod v3 {
    pub type V3 = [f64; 3];

    pub fn add(a: V3, b: V3) -> V3 {
        [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
    }

    pub fn mul(a: V3, k: f64) -> V3 {
        [a[0] * k, a[1] * k, a[2] * k]
    }

    pub fn dot(a: V3, b: V3) -> f64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    pub fn cross(a: V3, b: V3) -> V3 {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }

    pub fn norm(a: V3) -> V3 {
        let l = dot(a, a).sqrt();
        if l < 1e-12 {
            [0.0, 0.0, 1.0]
        } else {
            mul(a, 1.0 / l)
        }
    }

    pub fn neg(a: V3) -> V3 {
        mul(a, -1.0)
    }
}

/// A frame looking along `-tv` with `up_hint`'s direction up as far as it
/// can be (straight down the hint: any right).
pub fn frame_with_up(tv: [f64; 3], up_hint: [f64; 3]) -> ViewFrame {
    let mut right = v3::cross(up_hint, tv);
    if v3::dot(right, right) < 1e-12 {
        right = v3::cross([0.0, 1.0, 0.0], tv);
    }
    ViewFrame {
        toward_viewer: tv,
        right: v3::norm(right),
    }
}

/// What a view shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ViewKind {
    /// A view of the model from a standard direction.
    Model { orient: Orient },
    /// Projected from `parent` toward a sheet direction: `dir` is
    /// `(right, up)`, each -1, 0 or 1 (diagonals give isometrics).
    Projected { parent: ViewId, dir: [i8; 2] },
    /// Cut along the line `a`-`b` drawn on `parent` (its view frame); seen
    /// from the side `perp(b - a)` points to, or the other with `flip`.
    Section {
        parent: ViewId,
        a: P2,
        b: P2,
        flip: bool,
    },
    /// The part of `parent` inside a circle (its view frame), enlarged.
    Detail {
        parent: ViewId,
        center: P2,
        radius: f64,
    },
    /// A sheet metal body laid flat (`body` its lasting
    /// `Body::id`), as its flat DXF lays it out: seen from the top, its
    /// outline, its bend lines and their notes.
    Flat { body: ObjectName },
}

impl ViewKind {
    pub fn parent(&self) -> Option<ViewId> {
        match self {
            ViewKind::Model { .. } | ViewKind::Flat { .. } => None,
            ViewKind::Projected { parent, .. }
            | ViewKind::Section { parent, .. }
            | ViewKind::Detail { parent, .. } => Some(*parent),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "from", content = "scale")]
pub enum ViewScale {
    /// The sheet's scale.
    #[default]
    Sheet,
    /// The parent view's scale (projected and section views).
    Parent,
    Custom(Scale),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HiddenLines {
    #[default]
    Removed,
    /// Drawn dashed.
    Visible,
    /// Every edge drawn as if visible.
    Wireframe,
}

impl HiddenLines {
    pub fn label(self) -> &'static str {
        match self {
            HiddenLines::Removed => words::REMOVED.text(),
            HiddenLines::Visible => words::SHOWN.text(),
            HiddenLines::Wireframe => words::WIREFRAME.text(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TangentEdges {
    /// Drawn as visible edges are ("Tangent Edges Visible").
    Visible,
    /// Drawn with the Tangent edges line style (the default: editing that style changes them).
    #[default]
    Font,
    Removed,
}

impl TangentEdges {
    pub fn label(self) -> &'static str {
        match self {
            TangentEdges::Visible => words::AS_VISIBLE.text(),
            TangentEdges::Font => words::STYLED.text(),
            TangentEdges::Removed => words::REMOVED.text(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub id: ViewId,
    pub sheet: SheetId,
    /// "Drawing View1", "Section View A-A", "Detail View B".
    pub name: String,
    pub model: ModelId,
    pub kind: ViewKind,
    /// Where the model's origin sits on the sheet, millimetres: anchored to
    /// the model's axes, so a model edit never moves the view.
    pub at: P2,
    pub scale: ViewScale,
    pub hidden_lines: HiddenLines,
    pub tangent: TangentEdges,
    /// Section and detail letter.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub letter: String,
    pub show_label: bool,
    /// Projected and section views keep in line with their parent.
    pub aligned: bool,
    /// Cannot be moved, nor anything in it (the outliner's lock).
    #[serde(default)]
    pub locked: bool,
    /// Not drawn, nor anything in it (the outliner's eye).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// The label moved from where it sits under the view (sheet mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_at: Option<P2>,
    /// Model edges hidden in this view (`H` on an edge's part): reserved
    /// for assemblies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_parts: Vec<ObjectName>,
    /// The hidden components drawn as ghosts, dashed and faint, to be
    /// picked and shown again (Shift+H).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ghosts: bool,
    /// A section of an assembly: the components it leaves whole
    /// (fasteners, shafts, pins; excluded from the section). A section of it leaves them whole too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uncut_parts: Vec<ObjectName>,
    /// A section's hatch style over the drawing's (the Styles tab's Apply).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hatch: Option<String>,
    /// A section of an assembly: a component's own hatch style, over the
    /// view's, by the component's name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub part_hatches: BTreeMap<String, String>,
    /// A line style for all its linework, visible, hidden and tangent alike,
    /// over the drawing's styles for each.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// Line styles of single edges, by the model element they show, over
    /// `line`: kept by name, so they hold when the view is projected
    /// again or the model changes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub edge_lines: BTreeMap<String, String>,
    /// Its sketch, in the view frame in model mm: it moves and
    /// scales with the view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sketch: Option<crate::sketches::DrawingSketch>,
    /// How far it is turned on the sheet, degrees counter-clockwise: a section cut from a plan, lying on its side,
    /// stood up. What is in its frame turns with it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turn: f64,
    /// The display state of its model it shows; none: what
    /// the view it hangs from shows, a view of its own the model's default,
    /// whichever that is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_state: Option<cad_core::display_states::StateId>,
    /// The exploded view of its assembly it shows; none:
    /// what the view it hangs from shows, a view of its own assembled.
    /// [`ASSEMBLED`] is assembled whatever that one shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exploded: Option<cad_core::exploded::ExplodedId>,
    /// Explode lines drawn or not; none: as the exploded view has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explode_lines: Option<bool>,
}

/// [`View::exploded`] of a view shown assembled: no exploded view's number.
pub const ASSEMBLED: cad_core::exploded::ExplodedId = 0;

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// Which point of a referenced element an anchor means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorAt {
    /// The element itself: a vertex's point, a line, a circle.
    #[default]
    Whole,
    /// A circle's or arc's centre.
    Centre,
    /// An edge's start or end (when no vertex reference exists).
    Start,
    End,
    /// A curved face's outline in the view (a cylinder's side seen
    /// edge-on): the reference names the face, `last` holds the line as
    /// picked, which says which side when the face shows two.
    Silhouette,
    /// A circle's or arc's extreme in the view it is dimensioned in
    /// (the arc condition): 0 right, 1 up, 2 left, 3 down.
    Quadrant(u8),
    /// A curved face's outline's extreme in the view (a loft's side seen
    /// from the side): 0 right, 1 up, 2 left, 3 down, as
    /// a quadrant. The reference names the face; `last` holds the point as
    /// last seen, which says which outline when the face shows several.
    Outline(u8),
}

impl AnchorAt {
    /// A quadrant's direction in a view: right, up, left or down.
    pub fn quadrant_dir(k: u8) -> P2 {
        match k % 4 {
            0 => [1.0, 0.0],
            1 => [0.0, 1.0],
            2 => [-1.0, 0.0],
            _ => [0.0, -1.0],
        }
    }
}

/// A reference to model geometry: the engine's
/// opaque id, what it named when made, how it was last seen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    /// The engine's reference id; empty until the engine has answered.
    pub reference: String,
    /// The element as picked (`Edge12`), for messages and the mock.
    pub element: ElementName,
    #[serde(default)]
    pub at: AnchorAt,
    /// The last geometry seen, kept so a lost reference still draws.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<ElementGeometry>,
    /// The component it is on, in a view of an assembly:
    /// `element` is its part's, referenced through it. None: the model's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<cad_core::ids::ObjectName>,
    /// The hole it is on as last seen, where a Hole feature made it: what a
    /// callout says while its part is closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hole: Option<cad_protocol::methods::drawing::HoleCallout>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Measure {
    /// Whichever the cursor suggests (Automode Dimension).
    #[default]
    Auto,
    Horizontal,
    Vertical,
    Aligned,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum DimKind {
    /// Between two points, or a line's length.
    Linear {
        measure: Measure,
    },
    Radius,
    Diameter,
    /// Between two lines; `reflex` takes the outside of the angle.
    /// `sides` is the sector it was placed in (which way along each line),
    /// so moving its text never turns 30° into 150°; unset, the text's.
    Angle {
        reflex: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sides: Option<[bool; 2]>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Tolerance {
    #[default]
    None,
    /// ± one value.
    Symmetric { value: f64 },
    /// +upper / -lower.
    Deviation { upper: f64, lower: f64 },
    /// The limits written instead of the value.
    Limits { upper: f64, lower: f64 },
}

impl Tolerance {
    /// Each value times `k`.
    pub fn scaled(self, k: f64) -> Tolerance {
        match self {
            Tolerance::None => Tolerance::None,
            Tolerance::Symmetric { value } => Tolerance::Symmetric { value: value * k },
            Tolerance::Deviation { upper, lower } => Tolerance::Deviation {
                upper: upper * k,
                lower: lower * k,
            },
            Tolerance::Limits { upper, lower } => Tolerance::Limits {
                upper: upper * k,
                lower: lower * k,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    /// Along the dimension line.
    #[default]
    Parallel,
    /// Across the dimension line (a linear dimension's text turned 90°).
    Perpendicular,
    /// Horizontal on the sheet, whatever the line's angle (ANSI's
    /// unidirectional text).
    Horizontal,
}

impl TextAlign {
    /// What a horizontal or vertical dimension's text is: horizontal
    /// text runs along a horizontal line and across a vertical one.
    pub fn on(self, measure: Measure) -> Self {
        match (self, measure) {
            (TextAlign::Horizontal, Measure::Horizontal) => TextAlign::Parallel,
            (TextAlign::Horizontal, Measure::Vertical) => TextAlign::Perpendicular,
            (a, _) => a,
        }
    }
}

/// Where a linear dimension's text sits on its line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextPlace {
    /// In the line, the line broken round it.
    #[default]
    Inline,
    /// Clear of the line, on the side away from what it measures (ISO's
    /// text above the line), the line unbroken.
    Offset,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dimension {
    pub kind: DimKind,
    /// One (an edge's length, a circle) or two.
    pub anchors: Vec<Anchor>,
    /// Where the text sits, view frame: the dimension line passes through
    /// it. The only placement the user owns; values and anchors follow
    /// the model.
    pub text_at: P2,
    /// Placed or dropped on its middle (a linear one midway between its
    /// extension lines, an angle on its bisector): it stays there as the
    /// model changes, `text_at` saying how far out the line is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub centred: bool,
    /// Placed or dropped with its line outside its view: it stays so far
    /// outside as the model or the scale changes, `text_at` saying where
    /// along the line its text is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beyond: Option<Beyond>,
    /// The text template; empty uses the drawing's for the kind.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Override value: what the text shows in
    /// place of the measured value, millimetres for a length and degrees
    /// for an angle; unset shows what the model measures. Set in a field
    /// of its own, never typed over the value in passing, and drawn
    /// underlined, as ISO 129-1 and ASME Y14.5 mark a value not to scale
    /// (`layout::overridden`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_override: Option<f64>,
    #[serde(default)]
    pub tolerance: Tolerance,
    #[serde(default)]
    pub align: TextAlign,
    #[serde(default)]
    pub place: TextPlace,
    /// Arrows outside the extension lines.
    #[serde(default)]
    pub arrows_out: bool,
    /// Radius and diameter: the leader on the far side.
    #[serde(default)]
    pub far_side: bool,
    /// Decimals; unset takes the style's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precision: Option<u8>,
    /// Style; unset takes the drawing's default dimension style.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
}

/// Which side of its view a dimension's line or a balloon is on, and how far
/// out. In millimetres on the paper, so it is as clear of the view
/// at another scale.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Beyond {
    pub side: Side,
    pub by: f64,
}

/// A side of a view, as the sheet shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Above,
    Left,
    Below,
    Right,
}

impl Side {
    /// The side this one is once its view is turned a quarter,
    /// counter-clockwise.
    pub fn turned(self) -> Side {
        match self {
            Side::Above => Side::Left,
            Side::Left => Side::Below,
            Side::Below => Side::Right,
            Side::Right => Side::Above,
        }
    }
}

impl Beyond {
    /// Where a line running along `dir` through `at` (sheet) is outside
    /// `outline`, what its view draws; none for one inside it, and for one
    /// neither level nor upright.
    pub fn of(dir: P2, at: P2, outline: &Bounds) -> Option<Beyond> {
        let (before, after, axis) = if dir[1].abs() < 1e-6 {
            (Side::Above, Side::Below, 1)
        } else if dir[0].abs() < 1e-6 {
            (Side::Left, Side::Right, 0)
        } else {
            return None;
        };
        let (side, by) = if at[axis] < outline.min[axis] {
            (before, outline.min[axis] - at[axis])
        } else {
            (after, at[axis] - outline.max[axis])
        };
        (by > 1e-6).then_some(Beyond { side, by })
    }

    /// Where a point at `at` (sheet) is outside `outline`, by the side it is
    /// farthest out on; none for one inside it.
    pub fn of_point(at: P2, outline: &Bounds) -> Option<Beyond> {
        [[1.0, 0.0], [0.0, 1.0]]
            .into_iter()
            .filter_map(|dir| Beyond::of(dir, at, outline))
            .max_by(|a, b| a.by.total_cmp(&b.by))
    }

    /// The point at `t` brought to where it is now, as far out on its side.
    pub fn place_point(&self, t: P2, outline: &Bounds) -> P2 {
        self.place(self.way(), t, outline)
    }

    /// The way a line on this side runs.
    pub fn way(&self) -> P2 {
        match self.side {
            Side::Above | Side::Below => [1.0, 0.0],
            Side::Left | Side::Right => [0.0, 1.0],
        }
    }

    /// `t`, on a line running along `dir`, brought to where the line is now;
    /// as it is where the line does not run along that side (what it
    /// measures was changed).
    pub fn place(&self, dir: P2, t: P2, outline: &Bounds) -> P2 {
        if crate::geom::cross(dir, self.way()).abs() > 1e-6 {
            return t;
        }
        match self.side {
            Side::Above => [t[0], outline.min[1] - self.by],
            Side::Below => [t[0], outline.max[1] + self.by],
            Side::Left => [outline.min[0] - self.by, t[1]],
            Side::Right => [outline.max[0] + self.by, t[1]],
        }
    }
}

/// Where a note's leader points.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "on")]
pub enum Tip {
    /// Model geometry: the leader follows it (an arrow).
    Model {
        anchor: Anchor,
        at: P2,
        /// Where the leader bends before its shoulder (owner frame);
        /// unset: level with the box's corner, a shoulder's length out.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bend: Option<P2>,
    },
    /// A free point in the frame (a dot).
    Free {
        at: P2,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bend: Option<P2>,
    },
}

impl Tip {
    pub fn at(&self) -> P2 {
        match self {
            Tip::Model { at, .. } | Tip::Free { at, .. } => *at,
        }
    }

    pub fn bend(&self) -> Option<P2> {
        match self {
            Tip::Model { bend, .. } | Tip::Free { bend, .. } => *bend,
        }
    }
}

/// How a note's lines sit in its box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// A corner of a note's box, where its leaders meet it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// The text's top-left corner, owner frame.
    pub at: P2,
    pub text: String,
    #[serde(default)]
    pub leaders: Vec<Tip>,
    #[serde(default)]
    pub border: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(default)]
    pub align: NoteAlign,
    /// Cap height over the font style's (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// The corner leaders meet; unset: the one facing the first
    /// tip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner: Option<Corner>,
    /// Leaders kept but not drawn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_leaders: bool,
}

/// Tagged `type`, not `kind`: a dimension has a `kind` of its own, and
/// the two in one JSON object read back as neither.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum AnnKind {
    Dimension(Dimension),
    Note(Note),
    /// A circle's centre cross, following it.
    CentreMark {
        anchor: Anchor,
    },
    /// The axis between two centres, or between two lines.
    Centreline {
        a: Anchor,
        b: Anchor,
    },
    /// Where two straight edges meet when carried on (a virtual sharp: the
    /// corner a fillet or chamfer took away), following them. A point to
    /// dimension and point leaders to.
    Intersection {
        a: Anchor,
        b: Anchor,
    },
    /// An assembly's bill of materials, on the sheet.
    Bom(Bom),
    /// A component's item number in a circle, its leader on the
    /// component, in its view.
    Balloon(Balloon),
    /// A flat pattern view's bends in a table, on the
    /// sheet: each bend's tag, direction, angle, radius and K; with one,
    /// the view tags its bend lines instead of noting them in full.
    BendTable(BendTable),
    /// The drawing's revisions in a table, on the sheet.
    RevisionTable(crate::revisions::RevisionTable),
    /// A cloud round what a revision changed, in a view or on the sheet.
    RevisionCloud(crate::revisions::RevisionCloud),
    /// A triangle with a revision's letter, in a view or on the sheet.
    RevisionMark(crate::revisions::RevisionMark),
    /// A tolerance frame, a datum, a weld or a surface finish, on an edge, a point or another annotation.
    Symbol(crate::symbols::Symbol),
}

/// A flat pattern's bend table (the usual columns: TAG, DIRECTION, ANGLE,
/// INNER RADIUS, and K), its rows the view's bends, live.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BendTable {
    /// The flat pattern view whose bends it lists.
    pub view: ViewId,
    /// Its top-left corner (sheet mm).
    pub at: P2,
}

/// A bill of materials: the parts an assembly is made of and how many of
/// each, counted from its components, live.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bom {
    /// The assembly it lists.
    pub model: ModelId,
    /// The corner it stays put by (sheet mm): its top right, which it
    /// hangs from, or its bottom right where it `stands`.
    pub at: P2,
    /// It keeps its foot where it is and grows up, its headings still on top:
    /// put where there is no room for a row under it, on the frame or the
    /// title block.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stands: bool,
    /// What a row says besides its count, by part (`ComponentInfo::part`): a
    /// part number or description typed in; unset, the part's name and
    /// nothing.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cells: BTreeMap<String, BomCells>,
    /// The parts of several bodies that went in whole whose bodies are
    /// listed under them, by part: this BOM's, never the assembly's.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub expanded: std::collections::BTreeSet<String>,
    /// The columns it has besides its four.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub columns: std::collections::BTreeSet<BomColumn>,
    /// How many rows are under each other before the table goes on beside
    /// itself, its headings again: a list longer than its sheet is tall. None: all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows_per_column: Option<u32>,
}

/// A column a BOM shows when asked to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BomColumn {
    /// What the part is made of.
    Material,
    /// What one of the part weighs.
    Mass,
}

/// A BOM row's cells as typed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BomCells {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// A balloon: in a view of an assembly, the item number its BOM gives the
/// component's part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Balloon {
    pub component: ObjectName,
    /// The element of the component's part it was put on (`Edge12`), so
    /// its leader follows the component in the view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<ElementName>,
    /// Where the leader ends (view frame).
    pub tip: P2,
    /// The circle's centre (view frame).
    pub at: P2,
    /// Put or dropped outside its view: it stays so far outside as the model
    /// or the scale changes, `at` saying where along that side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beyond: Option<Beyond>,
}

/// Where an annotation lives: in a view it moves with the view; on
/// the sheet it stays put.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "in", content = "id")]
pub enum Placement {
    View(ViewId),
    Sheet(SheetId),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    pub id: AnnId,
    pub placement: Placement,
    pub kind: AnnKind,
    /// A line style over the role's, for sketch geometry, centre marks
    /// and centrelines (the Styles tab's Apply).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// A name given in the outliner; unset shows what it is ("Linear 42").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
}

impl Annotation {
    /// Every model anchor, to resolve and to list lost ones.
    pub fn anchors(&self) -> Vec<&Anchor> {
        match &self.kind {
            AnnKind::Dimension(d) => d.anchors.iter().collect(),
            AnnKind::Note(n) => n
                .leaders
                .iter()
                .filter_map(|t| match t {
                    Tip::Model { anchor, .. } => Some(anchor),
                    Tip::Free { .. } => None,
                })
                .collect(),
            AnnKind::Symbol(s) => s
                .tips()
                .filter_map(|t| match t {
                    Tip::Model { anchor, .. } => Some(anchor),
                    Tip::Free { .. } => None,
                })
                .collect(),
            AnnKind::CentreMark { anchor } => vec![anchor],
            AnnKind::Centreline { a, b } | AnnKind::Intersection { a, b } => vec![a, b],
            AnnKind::Bom(_)
            | AnnKind::Balloon(_)
            | AnnKind::BendTable(_)
            | AnnKind::RevisionTable(_)
            | AnnKind::RevisionCloud(_)
            | AnnKind::RevisionMark(_) => vec![],
        }
    }

    /// The annotation it is on, which it goes with.
    pub fn on_annotation(&self) -> Option<AnnId> {
        match &self.kind {
            AnnKind::Symbol(crate::symbols::Symbol {
                on: crate::symbols::On::Annotation(a),
                ..
            }) => Some(*a),
            _ => None,
        }
    }

    pub fn anchors_mut(&mut self) -> Vec<&mut Anchor> {
        match &mut self.kind {
            AnnKind::Dimension(d) => d.anchors.iter_mut().collect(),
            AnnKind::Note(n) => n
                .leaders
                .iter_mut()
                .filter_map(|t| match t {
                    Tip::Model { anchor, .. } => Some(anchor),
                    Tip::Free { .. } => None,
                })
                .collect(),
            AnnKind::Symbol(s) => s
                .tips_mut()
                .filter_map(|t| match t {
                    Tip::Model { anchor, .. } => Some(anchor),
                    Tip::Free { .. } => None,
                })
                .collect(),
            AnnKind::CentreMark { anchor } => vec![anchor],
            AnnKind::Centreline { a, b } | AnnKind::Intersection { a, b } => vec![a, b],
            AnnKind::Bom(_)
            | AnnKind::Balloon(_)
            | AnnKind::BendTable(_)
            | AnnKind::RevisionTable(_)
            | AnnKind::RevisionCloud(_)
            | AnnKind::RevisionMark(_) => vec![],
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match &self.kind {
            AnnKind::Dimension(d) => match d.kind {
                DimKind::Linear { .. } => words::DIMENSION.text(),
                DimKind::Radius => words::RADIUS.text(),
                DimKind::Diameter => words::DIAMETER.text(),
                DimKind::Angle { .. } => words::ANGLE.text(),
            },
            AnnKind::Note(_) => words::NOTE.text(),
            AnnKind::CentreMark { .. } => words::CENTRE_MARK.text(),
            AnnKind::Centreline { .. } => words::CENTRELINE.text(),
            AnnKind::Intersection { .. } => words::INTERSECTION.text(),
            AnnKind::Bom(_) => words::BILL_OF_MATERIALS.text(),
            AnnKind::Balloon(_) => words::BALLOON.text(),
            AnnKind::BendTable(_) => words::BEND_TABLE.text(),
            AnnKind::RevisionTable(_) => words::REVISION_TABLE.text(),
            AnnKind::RevisionCloud(_) => words::REVISION_CLOUD.text(),
            AnnKind::RevisionMark(_) => words::REVISION_MARK.text(),
            AnnKind::Symbol(s) => s.name(),
        }
    }
}

/// A whole drawing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Drawing {
    pub name: String,
    /// A sheet template's own document's description (what the pickers
    /// say under its title); a drawing's is empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Holder id for the engine's references (unique per drawing).
    pub key: String,
    pub settings: Settings,
    #[serde(default)]
    pub variables: Vec<Variable>,
    pub models: Vec<ModelLink>,
    pub sheets: Vec<Sheet>,
    pub views: Vec<View>,
    pub annotations: Vec<Annotation>,
    /// Its revisions.
    #[serde(default, skip_serializing_if = "crate::revisions::Revisions::is_empty")]
    pub revisions: crate::revisions::Revisions,
    pub styles: Styles,
    /// Edits to the app's own formats' fields (label, default, height), by
    /// format id then field name, made in Edit Sheet Format before sheet
    /// templates: still read and drawn, no longer made.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub format_edits: BTreeMap<String, BTreeMap<String, crate::format::FieldOverride>>,
    /// Copies of the sheet templates its sheets use, by key, the app's
    /// own apart: each with the template's sheets as the
    /// drawing took them, so it draws the same on any computer, with the
    /// template's file or without, until Reload takes a newer one.
    #[serde(
        default,
        deserialize_with = "crate::template::read_keyed",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub templates: BTreeMap<String, crate::template::TemplateCopy>,
    /// The versions of its other branches merged into it,
    /// the oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<crate::merge::Note>,
    pub(crate) next_id: u32,
}

/// Room left between sheets on the canvas, millimetres.
pub const SHEET_GAP: f64 = 40.0;

impl Drawing {
    /// The drawing's units: its lengths read and are typed through them
    /// as every document's are (`cad_core::units`).
    pub fn units(&self) -> cad_core::units::Units {
        cad_core::units::Units {
            length: self.settings.units,
            mass: self.settings.mass,
        }
    }

    pub fn new(name: &str, key: &str, standard: Standard) -> Drawing {
        Drawing {
            name: name.into(),
            description: String::new(),
            key: key.into(),
            settings: Settings::for_standard(standard),
            variables: Vec::new(),
            models: Vec::new(),
            sheets: Vec::new(),
            views: Vec::new(),
            annotations: Vec::new(),
            revisions: Default::default(),
            styles: Styles::for_standard(standard),
            format_edits: BTreeMap::new(),
            templates: BTreeMap::new(),
            merged: Vec::new(),
            next_id: 1,
        }
    }

    /// A drawing saved before its Precision applied (a file
    /// of version 1) made to read as it showed. Its standard's dimension
    /// style held the decimals (a style that set none showed 1), whatever
    /// Drawing Properties said: they become the drawing's, so Precision
    /// then changes them, and a style the user made keeps its own. A
    /// tolerance was shown as typed, in the drawing's units: a length's is
    /// made millimetres, as every length is kept (an angle's stays degrees).
    pub fn upgrade_precision(&mut self) {
        let builtin = |name: &str| {
            [Standard::Iso, Standard::Ansi]
                .into_iter()
                .any(|s| Styles::is_builtin(s, crate::style::StyleKind::Dimension, name))
        };
        let mut shown = 1;
        for s in self.styles.dims.iter_mut().filter(|s| builtin(&s.name)) {
            if let Some(p) = s.precision.take() {
                shown = p;
            }
        }
        self.settings.precision = shown;
        let k = self.settings.units.mm();
        if k == 1.0 {
            return;
        }
        for a in &mut self.annotations {
            if let AnnKind::Dimension(dim) = &mut a.kind
                && !matches!(dim.kind, DimKind::Angle { .. })
            {
                dim.tolerance = dim.tolerance.scaled(k);
            }
        }
        let sketches = self
            .views
            .iter_mut()
            .filter_map(|v| v.sketch.as_mut())
            .chain(self.sheets.iter_mut().filter_map(|s| s.sketch.as_mut()));
        for sk in sketches {
            for c in &sk.state.constraints {
                if c.kind != cad_protocol::sketch::ConstraintKind::Angle
                    && let Some(look) = sk.looks.get_mut(&c.id.0)
                {
                    look.tolerance = look.tolerance.scaled(k);
                }
            }
        }
    }

    fn next(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn add_model(&mut self, label: &str, object: ObjectName) -> ModelId {
        let id = ModelId(self.next());
        self.models.push(ModelLink {
            id,
            label: label.into(),
            path: None,
            rel: None,
            uid: None,
            object,
            properties: BTreeMap::new(),
            part_names: Vec::new(),
            assembly: false,
            components: Vec::new(),
            configuration: None,
            configuration_name: None,
            configurations: Vec::new(),
            states: Vec::new(),
            exploded: Vec::new(),
        });
        id
    }

    /// Every view of model `model` shows the part as `configuration`: [`Drawing::set_view_configuration`] for all of
    /// them. Whether anything changed.
    pub fn set_model_configuration(
        &mut self,
        model: ModelId,
        configuration: Option<cad_core::ids::ConfigurationId>,
        name: Option<String>,
    ) -> bool {
        let Some(to) = self.model_as(model, configuration, name) else {
            return false;
        };
        if to == model {
            return false;
        }
        for v in &mut self.views {
            if v.model == model {
                v.model = to;
            }
        }
        self.models.retain(|m| m.id != model);
        true
    }

    /// The link of the same part as `of` shown as `configuration`: the one
    /// there is, else a new one like it, with nothing the drawing set for
    /// the other's own.
    pub fn model_as(
        &mut self,
        of: ModelId,
        configuration: Option<cad_core::ids::ConfigurationId>,
        name: Option<String>,
    ) -> Option<ModelId> {
        let from = self.model(of)?.clone();
        if let Some(have) = self
            .models
            .iter_mut()
            .find(|m| m.same_part(&from) && m.configuration == configuration)
        {
            have.configuration_name = name;
            return Some(have.id);
        }
        let id = ModelId(self.next());
        self.models.push(ModelLink {
            id,
            configuration,
            configuration_name: name,
            ..from
        });
        Some(id)
    }

    /// The display state `view` shows, its own or the view's it hangs from;
    /// none while the model's states are not known.
    pub fn state_of(&self, view: ViewId) -> Option<&ModelState> {
        let link = self.model(self.view(view)?.model)?;
        let mut at = view;
        for _ in 0..64 {
            let v = self.view(at)?;
            // a detail is its parent's lines, so its state too
            let own = v
                .display_state
                .filter(|_| !matches!(v.kind, ViewKind::Detail { .. }))
                .filter(|id| link.states.iter().any(|s| s.id == *id));
            match (own, v.kind.parent()) {
                (Some(id), _) => return link.state(Some(id)),
                (None, Some(parent)) => at = parent,
                (None, None) => break,
            }
        }
        link.state(None)
    }

    /// Which exploded view `view` is set to, by itself or by the view it hangs
    /// from; none: assembled. One the assembly has no more is still named.
    pub fn exploded_set(&self, view: ViewId) -> Option<cad_core::exploded::ExplodedId> {
        let mut at = view;
        for _ in 0..64 {
            let v = self.view(at)?;
            // a detail is its parent's lines
            let own = v
                .exploded
                .filter(|_| !matches!(v.kind, ViewKind::Detail { .. }));
            match (own, v.kind.parent()) {
                (Some(id), _) => return Some(id).filter(|id| *id != ASSEMBLED),
                (None, Some(parent)) => at = parent,
                (None, None) => return None,
            }
        }
        None
    }

    /// The exploded view `view` shows; none: it is assembled.
    pub fn exploded_of(&self, view: ViewId) -> Option<&ModelExploded> {
        let id = self.exploded_set(view)?;
        self.model(self.view(view)?.model)?
            .exploded
            .iter()
            .find(|x| x.id == id)
    }

    /// Whether `view` draws its exploded view's lines: as it is set, or the
    /// view it hangs from, else as the assembly has them.
    pub fn shows_explode_lines(&self, view: ViewId) -> bool {
        let mut at = Some(view);
        for _ in 0..64 {
            let Some(v) = at.and_then(|v| self.view(v)) else {
                break;
            };
            if let Some(on) = v.explode_lines {
                return on;
            }
            at = v.kind.parent();
        }
        self.exploded_of(view).is_some_and(|x| x.lines)
    }

    /// How far `view` draws `element` of `component` from where it is
    /// assembled.
    pub fn exploded_by(
        &self,
        view: ViewId,
        component: Option<&ObjectName>,
        element: &ElementName,
    ) -> [f64; 3] {
        match (component, self.exploded_of(view)) {
            (Some(c), Some(x)) => x.by(c, element),
            _ => [0.0; 3],
        }
    }

    /// The root of `view` (itself, a model or flat view) and every view
    /// that hangs from it: what shows one configuration together.
    pub fn family_of(&self, view: ViewId) -> Vec<ViewId> {
        let mut root = view;
        for _ in 0..64 {
            match self.view(root).and_then(|v| v.kind.parent()) {
                Some(p) => root = p,
                None => break,
            }
        }
        let mut out = vec![root];
        let mut at = 0;
        while at < out.len() {
            for v in &self.views {
                if v.kind.parent() == Some(out[at]) && !out.contains(&v.id) {
                    out.push(v.id);
                }
            }
            at += 1;
        }
        out
    }

    /// The views of `view`'s family show the part as `configuration`: they go to the link of their part shown as it,
    /// and a link of that part left with no view goes. Whether anything
    /// changed.
    pub fn set_view_configuration(
        &mut self,
        view: ViewId,
        configuration: Option<cad_core::ids::ConfigurationId>,
        name: Option<String>,
    ) -> bool {
        let Some(was) = self.view(view).map(|v| v.model) else {
            return false;
        };
        let Some(to) = self.model_as(was, configuration, name) else {
            return false;
        };
        if to == was {
            return false;
        }
        for id in self.family_of(view) {
            if let Some(v) = self.view_mut(id)
                && v.model == was
            {
                v.model = to;
            }
        }
        // the link they left, where no view of it is left and another
        // stands for its part
        if !self.views.iter().any(|v| v.model == was) {
            self.models.retain(|m| m.id != was);
        }
        true
    }

    pub fn add_sheet(
        &mut self,
        paper: Paper,
        orientation: Orientation,
        template: Option<String>,
    ) -> SheetId {
        let id = SheetId(self.next());
        let n = self.sheets.len() + 1;
        let scale = self.sheets.last().map(|s| s.scale).unwrap_or_default();
        self.sheets.push(Sheet {
            id,
            name: format!("Sheet{n}"),
            paper,
            orientation,
            custom: None,
            scale,
            template,
            fields: BTreeMap::new(),
            role: None,
            own: None,
            hidden: false,
            locked: false,
            sketch: None,
            at: None,
        });
        id
    }

    pub fn sheet(&self, id: SheetId) -> Option<&Sheet> {
        self.sheets.iter().find(|s| s.id == id)
    }

    pub fn sheet_mut(&mut self, id: SheetId) -> Option<&mut Sheet> {
        self.sheets.iter_mut().find(|s| s.id == id)
    }

    pub fn sheet_index(&self, id: SheetId) -> Option<usize> {
        self.sheets.iter().position(|s| s.id == id)
    }

    /// Where each sheet's top-left corner sits on the canvas: where it was
    /// put, else side by side in sheet order, tops aligned, to the right
    /// of every sheet that was put somewhere (decision 1
    /// for a drawing whose sheets never moved).
    pub fn sheet_origin(&self, id: SheetId) -> P2 {
        if let Some(at) = self.sheet(id).and_then(|s| s.at) {
            return at;
        }
        let mut x = self
            .sheets
            .iter()
            .filter_map(|s| s.at.map(|a| a[0] + s.size()[0] + SHEET_GAP))
            .fold(0.0, f64::max);
        for s in self.sheets.iter().filter(|s| s.at.is_none()) {
            if s.id == id {
                return [x, 0.0];
            }
            x += s.size()[0] + SHEET_GAP;
        }
        [x, 0.0]
    }

    /// Every sheet put where it shows now, so moving one moves no other
    /// and changing the order moves none.
    pub fn place_sheets(&mut self) {
        let at: Vec<(SheetId, P2)> = self
            .sheets
            .iter()
            .map(|s| (s.id, self.sheet_origin(s.id)))
            .collect();
        for (id, o) in at {
            if let Some(s) = self.sheet_mut(id) {
                s.at = Some(o);
            }
        }
    }

    /// The sheet under a canvas point: the last drawn, on top, where
    /// placed sheets overlap.
    pub fn sheet_at(&self, p: P2) -> Option<SheetId> {
        self.sheets.iter().rev().find_map(|s| {
            let o = self.sheet_origin(s.id);
            let z = s.size();
            (p[0] >= o[0] && p[0] <= o[0] + z[0] && p[1] >= o[1] && p[1] <= o[1] + z[1])
                .then_some(s.id)
        })
    }

    /// A view's or a sheet's sketch, if it has one.
    pub fn sketch(&self, of: crate::sketches::SketchOf) -> Option<&crate::sketches::DrawingSketch> {
        use crate::sketches::SketchOf;
        match of {
            SketchOf::View(v) => self.view(v)?.sketch.as_ref(),
            SketchOf::Sheet(s) => self.sheet(s)?.sketch.as_ref(),
        }
    }

    /// A view's or a sheet's sketch to change, made empty if it has none;
    /// `None` when the view or sheet is gone.
    pub fn sketch_mut(
        &mut self,
        of: crate::sketches::SketchOf,
    ) -> Option<&mut crate::sketches::DrawingSketch> {
        use crate::sketches::SketchOf;
        let slot = match of {
            SketchOf::View(v) => &mut self.view_mut(v)?.sketch,
            SketchOf::Sheet(s) => &mut self.sheet_mut(s)?.sketch,
        };
        Some(slot.get_or_insert_with(Default::default))
    }

    pub fn view(&self, id: ViewId) -> Option<&View> {
        self.views.iter().find(|v| v.id == id)
    }

    /// Whether a view is pictorial: an isometric, a view projected
    /// diagonally (an isometric too), or a detail of one. Its dimensions
    /// measure true lengths and angles; every other view's measure in its
    /// plane, as it is drawn.
    pub fn pictorial(&self, id: ViewId) -> bool {
        let mut at = id;
        for _ in 0..=self.views.len() {
            let Some(v) = self.view(at) else {
                return false;
            };
            match &v.kind {
                ViewKind::Model { orient } => return matches!(orient, Orient::Iso { .. }),
                ViewKind::Projected { dir, .. } if dir[0] != 0 && dir[1] != 0 => return true,
                ViewKind::Projected { parent, .. } | ViewKind::Detail { parent, .. } => {
                    at = *parent
                }
                ViewKind::Section { .. } | ViewKind::Flat { .. } => return false,
            }
        }
        false
    }

    pub fn view_mut(&mut self, id: ViewId) -> Option<&mut View> {
        self.views.iter_mut().find(|v| v.id == id)
    }

    pub fn model(&self, id: ModelId) -> Option<&ModelLink> {
        self.models.iter().find(|m| m.id == id)
    }

    pub fn annotation(&self, id: AnnId) -> Option<&Annotation> {
        self.annotations.iter().find(|a| a.id == id)
    }

    pub fn annotation_mut(&mut self, id: AnnId) -> Option<&mut Annotation> {
        self.annotations.iter_mut().find(|a| a.id == id)
    }

    /// The next "Drawing ViewN" name.
    pub(crate) fn next_view_name(&self) -> String {
        let n = (1..)
            .find(|n| {
                !self
                    .views
                    .iter()
                    .any(|v| v.name == format!("Drawing View{n}"))
            })
            .unwrap_or(1);
        format!("Drawing View{n}")
    }

    /// The next free section or detail letter (I, O and Q skipped).
    pub fn next_letter(&self) -> String {
        (0..)
            .map(crate::standard::letter)
            .find(|l| !self.views.iter().any(|v| &v.letter == l))
            .unwrap_or_default()
    }

    pub fn add_view(&mut self, sheet: SheetId, model: ModelId, kind: ViewKind, at: P2) -> ViewId {
        let kind_is_flat = matches!(kind, ViewKind::Flat { .. });
        let id = ViewId(self.next());
        let letter = match kind {
            ViewKind::Section { .. } | ViewKind::Detail { .. } => self.next_letter(),
            _ => String::new(),
        };
        let name = match kind {
            ViewKind::Section { .. } => format!("Section View {letter}-{letter}"),
            ViewKind::Detail { .. } => format!("Detail View {letter}"),
            _ => self.next_view_name(),
        };
        let parent = kind.parent().and_then(|p| self.view(p));
        let (scale, hidden_lines, tangent) = match (&kind, parent) {
            (ViewKind::Detail { .. }, Some(p)) => (
                ViewScale::Custom(self.view_scale(p.id).times(2.0)),
                p.hidden_lines,
                p.tangent,
            ),
            (ViewKind::Section { .. }, Some(p)) => {
                (ViewScale::Parent, HiddenLines::Removed, p.tangent)
            }
            (ViewKind::Projected { dir, .. }, Some(p)) => (
                ViewScale::Parent,
                // isometrics read better without hidden lines
                if dir[0] != 0 && dir[1] != 0 {
                    HiddenLines::Removed
                } else {
                    p.hidden_lines
                },
                p.tangent,
            ),
            _ => (ViewScale::Sheet, HiddenLines::Removed, TangentEdges::Font),
        };
        let aligned = matches!(
            kind,
            ViewKind::Section { .. }
                | ViewKind::Projected {
                    dir: [0, _] | [_, 0],
                    ..
                }
        );
        self.views.push(View {
            id,
            sheet,
            name,
            model,
            kind,
            at,
            scale,
            hidden_lines,
            tangent,
            letter,
            show_label: false,
            aligned,
            locked: false,
            hidden: false,
            label_at: None,
            hidden_parts: Vec::new(),
            ghosts: false,
            uncut_parts: Vec::new(),
            hatch: None,
            part_hatches: BTreeMap::new(),
            line: None,
            edge_lines: BTreeMap::new(),
            sketch: None,
            turn: 0.0,
            display_state: None,
            exploded: None,
            explode_lines: None,
        });
        let v = self.views.last_mut().expect("the view just pushed");
        v.show_label = matches!(
            v.kind,
            ViewKind::Section { .. } | ViewKind::Detail { .. } | ViewKind::Flat { .. }
        );
        if kind_is_flat {
            // its bend lines' styles, in a drawing from before them
            let standard = self.settings.standard;
            self.styles.add_missing_lines(standard);
        }
        id
    }

    /// A view's scale, resolved through its parent and sheet.
    pub fn view_scale(&self, id: ViewId) -> Scale {
        let mut seen = 0;
        let mut cur = self.view(id);
        while let Some(v) = cur {
            match v.scale {
                ViewScale::Custom(s) => return s,
                ViewScale::Sheet => {
                    return self.sheet(v.sheet).map(|s| s.scale).unwrap_or_default();
                }
                ViewScale::Parent => {
                    cur = v.kind.parent().and_then(|p| self.view(p));
                    seen += 1;
                    if seen > 32 {
                        break;
                    }
                }
            }
        }
        cur.and_then(|v| self.sheet(v.sheet))
            .map(|s| s.scale)
            .unwrap_or_default()
    }

    /// A view's frame: what direction it looks from.
    pub fn view_frame(&self, id: ViewId) -> ViewFrame {
        self.frame_of(id, 0)
    }

    fn frame_of(&self, id: ViewId, depth: usize) -> ViewFrame {
        let Some(v) = self.view(id) else {
            return Orient::Front.frame();
        };
        if depth > 32 {
            return Orient::Front.frame();
        }
        match &v.kind {
            ViewKind::Model { orient } => orient.frame(),
            ViewKind::Projected { parent, dir } => {
                let p = self.frame_of(*parent, depth + 1);
                projected_frame(&p, *dir, self.settings.projection)
            }
            ViewKind::Section { parent, a, b, flip } => {
                let p = self.frame_of(*parent, depth + 1);
                section_frame(&p, *a, *b, *flip).0
            }
            ViewKind::Detail { parent, .. } => self.frame_of(*parent, depth + 1),
            ViewKind::Flat { .. } => flat_frame(),
        }
    }

    /// The cut a section view projects with: its own plane, and the
    /// planes of the sections it is a section of (through details of
    /// them), so it keeps only what they kept. `None`
    /// for any other view.
    pub fn section_cut(&self, id: ViewId) -> Option<cad_protocol::methods::drawing::SectionCut> {
        self.section_cut_at(id, 0)
    }

    fn section_cut_at(
        &self,
        id: ViewId,
        depth: usize,
    ) -> Option<cad_protocol::methods::drawing::SectionCut> {
        let ViewKind::Section { parent, a, b, flip } = &self.view(id)?.kind else {
            return None;
        };
        if depth > 32 {
            return None;
        }
        let (_, mut cut) = section_frame(&self.frame_of(*parent, 0), *a, *b, *flip);
        cut.parents = self.section_parents_at(*parent, depth + 1);
        cut.uncut = self.section_uncut(id);
        Some(cut)
    }

    /// The components a section leaves whole: its own,
    /// and those the sections it is a section of left whole, since it
    /// keeps only what they kept. Sorted; none for any other view.
    pub fn section_uncut(&self, id: ViewId) -> Vec<ObjectName> {
        let mut out: Vec<ObjectName> = Vec::new();
        let mut at = id;
        for _ in 0..32 {
            let Some(v) = self.view(at) else { break };
            match &v.kind {
                ViewKind::Section { parent, .. } => {
                    out.extend(v.uncut_parts.iter().cloned());
                    at = *parent;
                }
                ViewKind::Detail { parent, .. } => at = *parent,
                _ => break,
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// The components a section leaves whole because a section it is a
    /// section of does: shown so, and not to be cut here.
    pub fn uncut_above(&self, id: ViewId) -> Vec<ObjectName> {
        let Some(ViewKind::Section { parent, .. }) = self.view(id).map(|v| &v.kind) else {
            return Vec::new();
        };
        self.section_uncut(*parent)
    }

    /// The planes a section cut from view `parent` keeps inside: the
    /// parent's own and its parents', when it is a section (or a detail
    /// of one); none otherwise.
    pub fn section_parents(
        &self,
        parent: ViewId,
    ) -> Vec<cad_protocol::methods::drawing::SectionPlane> {
        self.section_parents_at(parent, 0)
    }

    fn section_parents_at(
        &self,
        parent: ViewId,
        depth: usize,
    ) -> Vec<cad_protocol::methods::drawing::SectionPlane> {
        use cad_protocol::methods::drawing::SectionPlane;
        let mut above = parent;
        for _ in 0..32 {
            match self.view(above).map(|v| &v.kind) {
                Some(ViewKind::Detail { parent, .. }) => above = *parent,
                _ => break,
            }
        }
        match self.section_cut_at(above, depth) {
            Some(p) => {
                let mut planes = p.parents;
                planes.push(SectionPlane {
                    origin: p.origin,
                    normal: p.normal,
                });
                planes
            }
            None => Vec::new(),
        }
    }

    /// Views on a sheet, in order.
    pub fn views_on(&self, sheet: SheetId) -> impl Iterator<Item = &View> {
        self.views.iter().filter(move |v| v.sheet == sheet)
    }

    /// Views that hang off `id` (projected, sections, details), directly.
    pub fn children_of(&self, id: ViewId) -> Vec<ViewId> {
        self.views
            .iter()
            .filter(|v| v.kind.parent() == Some(id))
            .map(|v| v.id)
            .collect()
    }

    /// Renames a style and everything in the drawing that names it.
    pub fn rename_style(
        &mut self,
        kind: crate::style::StyleKind,
        from: &str,
        to: &str,
    ) -> Result<(), crate::RenameError> {
        use crate::style::StyleKind;
        self.styles.rename(kind, from, to)?;
        let to = to.trim();
        let fix = |n: &mut Option<String>| {
            if n.as_deref() == Some(from) {
                *n = Some(to.to_owned());
            }
        };
        for a in &mut self.annotations {
            match (kind, &mut a.kind) {
                (StyleKind::Dimension, AnnKind::Dimension(d)) => fix(&mut d.style),
                (StyleKind::Font, AnnKind::Note(n)) => fix(&mut n.style),
                (StyleKind::Line, _) => fix(&mut a.line),
                _ => {}
            }
        }
        for v in &mut self.views {
            match kind {
                StyleKind::Hatch => {
                    fix(&mut v.hatch);
                    for s in v.part_hatches.values_mut() {
                        if s == from {
                            *s = to.to_owned();
                        }
                    }
                }
                StyleKind::Line => {
                    fix(&mut v.line);
                    for s in v.edge_lines.values_mut() {
                        if s == from {
                            *s = to.to_owned();
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Who names a style in this drawing: annotations and views. Deleting
    /// it sends them back to Inherit.
    pub fn clear_style(&mut self, kind: crate::style::StyleKind, name: &str) {
        use crate::style::StyleKind;
        let clear = |n: &mut Option<String>| {
            if n.as_deref() == Some(name) {
                *n = None;
            }
        };
        for a in &mut self.annotations {
            match (kind, &mut a.kind) {
                (StyleKind::Dimension, AnnKind::Dimension(d)) => clear(&mut d.style),
                (StyleKind::Font, AnnKind::Note(n)) => clear(&mut n.style),
                (StyleKind::Line, _) => clear(&mut a.line),
                _ => {}
            }
        }
        for v in &mut self.views {
            match kind {
                StyleKind::Hatch => {
                    clear(&mut v.hatch);
                    v.part_hatches.retain(|_, s| s != name);
                }
                StyleKind::Line => {
                    clear(&mut v.line);
                    v.edge_lines.retain(|_, s| s != name);
                }
                _ => {}
            }
        }
    }

    /// The line style a view's curve showing `element` takes over the
    /// drawing's: its own, its view's, and for a detail, what it enlarges
    /// (the edge, then the view), nearest first.
    pub fn line_style_of(&self, view: ViewId, element: Option<&str>) -> Option<&str> {
        let v = self.view(view)?;
        let source = match v.kind {
            ViewKind::Detail { parent, .. } => self.view(parent),
            _ => None,
        };
        fn edge<'a>(x: &'a View, element: Option<&str>) -> Option<&'a str> {
            element
                .and_then(|e| x.edge_lines.get(e))
                .map(String::as_str)
        }
        edge(v, element)
            .or_else(|| source.and_then(|s| edge(s, element)))
            .or(v.line.as_deref())
            .or_else(|| source.and_then(|s| s.line.as_deref()))
    }

    /// An id for an annotation about to be added.
    pub fn new_ann_id(&mut self) -> AnnId {
        AnnId(self.next())
    }

    pub fn add_annotation(&mut self, placement: Placement, kind: AnnKind) -> AnnId {
        let id = AnnId(self.next());
        self.annotations.push(Annotation {
            id,
            placement,
            kind,
            line: None,
            name: None,
            hidden: false,
            locked: false,
        });
        id
    }

    /// The sheet an annotation is on.
    pub fn annotation_sheet(&self, a: &Annotation) -> Option<SheetId> {
        match a.placement {
            Placement::Sheet(s) => Some(s),
            Placement::View(v) => self.view(v).map(|v| v.sheet),
        }
    }

    /// Removes a view, the views hanging off it and everything placed in
    /// them. Returns the references that are no longer needed.
    pub fn remove_view(&mut self, id: ViewId) -> Vec<String> {
        let mut gone = vec![id];
        let mut i = 0;
        while i < gone.len() {
            let kids = self.children_of(gone[i]);
            gone.extend(kids);
            i += 1;
        }
        let mut refs = Vec::new();
        self.annotations.retain(|a| {
            let keep = !matches!(a.placement, Placement::View(v) if gone.contains(&v));
            if !keep {
                refs.extend(a.anchors().iter().map(|x| x.reference.clone()));
            }
            keep
        });
        self.views.retain(|v| !gone.contains(&v.id));
        refs.retain(|r| !r.is_empty());
        refs
    }

    /// Removes an annotation, and the symbols on it: a frame under a
    /// dimension, and the datum under that frame.
    pub fn remove_annotation(&mut self, id: AnnId) -> Vec<String> {
        let mut gone = vec![id];
        let mut i = 0;
        while i < gone.len() {
            let on = gone[i];
            gone.extend(
                self.annotations
                    .iter()
                    .filter(|a| a.on_annotation() == Some(on))
                    .map(|a| a.id),
            );
            i += 1;
        }
        let mut refs = Vec::new();
        self.annotations.retain(|a| {
            if gone.contains(&a.id) {
                refs.extend(a.anchors().iter().map(|x| x.reference.clone()));
                false
            } else {
                true
            }
        });
        refs.retain(|r| !r.is_empty());
        refs
    }

    /// Removes a sheet and everything on it.
    pub fn remove_sheet(&mut self, id: SheetId) -> Vec<String> {
        let views: Vec<ViewId> = self.views_on(id).map(|v| v.id).collect();
        let mut refs = Vec::new();
        for v in views {
            refs.extend(self.remove_view(v));
        }
        let anns: Vec<AnnId> = self
            .annotations
            .iter()
            .filter(|a| a.placement == Placement::Sheet(id))
            .map(|a| a.id)
            .collect();
        for a in anns {
            refs.extend(self.remove_annotation(a));
        }
        self.sheets.retain(|s| s.id != id);
        for (i, s) in self.sheets.iter_mut().enumerate() {
            if s.name.starts_with("Sheet") && s.name[5..].parse::<usize>().is_ok() {
                s.name = format!("Sheet{}", i + 1);
            }
        }
        refs
    }

    /// Every reference the drawing holds, to resolve.
    pub fn references(&self) -> Vec<(ModelId, String)> {
        let mut out = Vec::new();
        for a in &self.annotations {
            let model = match a.placement {
                Placement::View(v) => self.view(v).map(|v| v.model),
                Placement::Sheet(_) => None,
            };
            if let Some(m) = model {
                for x in a.anchors() {
                    if !x.reference.is_empty() {
                        out.push((m, x.reference.clone()));
                    }
                }
            }
        }
        // the model edges views' sketches relate to
        for v in &self.views {
            for x in v.sketch.iter().flat_map(|s| &s.externals) {
                if !x.reference.is_empty() {
                    out.push((v.model, x.reference.clone()));
                }
            }
        }
        out
    }
}

/// The frame of a view projected from `parent` toward sheet direction
/// `dir` (`(right, up)`). Third angle draws the view from the right on the
/// right; first angle on the left. Diagonals look from that corner.
pub fn projected_frame(parent: &ViewFrame, dir: [i8; 2], projection: Projection) -> ViewFrame {
    let k = match projection {
        Projection::Third => 1.0,
        Projection::First => -1.0,
    };
    let (sx, sy) = (dir[0] as f64 * k, dir[1] as f64 * k);
    let tv = parent.toward_viewer;
    let r = parent.right;
    let up = parent.up();
    if dir[0] != 0 && dir[1] != 0 {
        // An isometric looks from the corner the cursor points to, in
        // either projection angle: from above and to the right for the
        // upper right (first angle would otherwise look from below).
        let corner = v3::norm(v3::add(
            v3::add(tv, v3::mul(r, dir[0] as f64)),
            v3::mul(up, dir[1] as f64),
        ));
        return frame_with_up(corner, up);
    }
    if dir[0] != 0 {
        // turn about the parent's up
        let ntv = v3::mul(r, sx);
        ViewFrame {
            toward_viewer: ntv,
            right: v3::norm(v3::cross(up, ntv)),
        }
    } else if dir[1] != 0 {
        // turn about the parent's right
        ViewFrame {
            toward_viewer: v3::mul(up, sy),
            right: r,
        }
    } else {
        *parent
    }
}

/// A section's frame and cut, from the line `a`-`b` on the parent (view
/// frame). The plane holds the line and the parent's line of sight; the
/// viewer stands on `perp(b - a)`'s side (or the other with `flip`) and
/// what lies between them and the plane is taken away.
pub fn section_frame(
    parent: &ViewFrame,
    a: P2,
    b: P2,
    flip: bool,
) -> (ViewFrame, cad_protocol::methods::drawing::SectionCut) {
    let u = crate::geom::norm(crate::geom::sub(b, a));
    let n2 = crate::geom::perp(u);
    let (r, up) = (parent.right, parent.up());
    let to3 = |d: P2| v3::add(v3::mul(r, d[0]), v3::mul(up, d[1]));
    let mut tv = v3::norm(to3(n2));
    if flip {
        tv = v3::neg(tv);
    }
    // Keep the parent's up where the view allows (a vertical cut shows a
    // side view standing up); seen from above or below, keep its right.
    let right = if v3::dot(tv, up).abs() > 0.999 {
        r
    } else {
        frame_with_up(tv, up).right
    };
    let origin = to3(a);
    (
        ViewFrame {
            toward_viewer: tv,
            right,
        },
        cad_protocol::methods::drawing::SectionCut {
            origin,
            normal: tv,
            parents: Vec::new(),
            uncut: Vec::new(),
        },
    )
}

/// A flat pattern view's frame: the flat lies in its own x-y plane, seen
/// from the top.
pub fn flat_frame() -> ViewFrame {
    ViewFrame {
        toward_viewer: [0.0, 0.0, 1.0],
        right: [1.0, 0.0, 0.0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drawing saved before Precision applied reads as it
    /// showed: the standard's style's decimals become the drawing's, a
    /// style the user made keeps its own, and an inch drawing's tolerances,
    /// kept as typed, become millimetres (an angle's stays degrees).
    #[test]
    fn an_older_drawing_keeps_its_decimals_and_tolerances() {
        use crate::sketches::{DimLook, DrawingSketch, SketchOf};
        let mut d = Drawing::new("Old", "Old-1", Standard::Ansi);
        let m = d.add_model("Part", "Body".into());
        let s = d.add_sheet(Paper::Letter, Orientation::Landscape, None);
        let v = d.add_view(
            s,
            m,
            ViewKind::Model {
                orient: Orient::Front,
            },
            [100.0, 100.0],
        );
        // as every drawing was made before: the standard's style said 1
        let name = d.styles.dim_default.clone();
        d.styles.dims[0].precision = Some(1);
        d.styles.dims.push(crate::style::DimStyle {
            name: "Mine".into(),
            based_on: Some(name),
            precision: Some(2),
            ..Default::default()
        });
        d.settings.precision = 4;
        let dim = |kind, value| {
            AnnKind::Dimension(Dimension {
                kind,
                anchors: Vec::new(),
                text_at: [0.0, 0.0],
                centred: false,
                beyond: None,
                text: String::new(),
                tolerance: Tolerance::Symmetric { value },
                align: TextAlign::Horizontal,
                place: Default::default(),
                arrows_out: false,
                value_override: None,
                far_side: false,
                precision: None,
                style: None,
            })
        };
        let length = d.add_annotation(
            Placement::View(v),
            dim(
                DimKind::Linear {
                    measure: Measure::Auto,
                },
                0.005,
            ),
        );
        let angle = d.add_annotation(
            Placement::View(v),
            dim(
                DimKind::Angle {
                    reflex: false,
                    sides: None,
                },
                0.5,
            ),
        );
        let state: cad_protocol::sketch::SketchState = serde_json::from_value(serde_json::json!({
            "geometry": [],
            "constraints": [
                {"id": 0, "kind": "distance", "first": {"geo": 0}},
                {"id": 1, "kind": "angle", "first": {"geo": 0}}
            ]
        }))
        .unwrap();
        let mut sk = DrawingSketch {
            state,
            ..Default::default()
        };
        for id in [0, 1] {
            sk.looks.insert(
                id,
                DimLook {
                    tolerance: Tolerance::Symmetric { value: 0.01 },
                    ..Default::default()
                },
            );
        }
        *d.sketch_mut(SketchOf::View(v)).unwrap() = sk;
        d.upgrade_precision();
        assert_eq!(d.settings.precision, 1, "what it showed");
        assert_eq!(
            d.styles.default_dim().precision,
            None,
            "Precision decides now"
        );
        assert_eq!(
            d.styles.dim("Mine").precision,
            Some(2),
            "the user's own stays"
        );
        let tol = |a: AnnId| match &d.annotation(a).unwrap().kind {
            AnnKind::Dimension(x) => x.tolerance,
            _ => Tolerance::None,
        };
        assert_eq!(
            tol(length),
            Tolerance::Symmetric {
                value: 0.005 * 25.4
            }
        );
        assert_eq!(tol(angle), Tolerance::Symmetric { value: 0.5 });
        let looks = &d.sketch(SketchOf::View(v)).unwrap().looks;
        assert_eq!(
            looks[&0].tolerance,
            Tolerance::Symmetric { value: 0.01 * 25.4 }
        );
        assert_eq!(looks[&1].tolerance, Tolerance::Symmetric { value: 0.01 });
    }

    /// A drawing goes into its file as JSON and must
    /// come back the same: every kind of view, annotation, tip and
    /// tolerance, a sketch on a view and on a sheet, variables and a
    /// model's file.
    #[test]
    fn a_drawing_round_trips_through_json() {
        use crate::sketches::{DimLook, SketchOf};
        let mut d = Drawing::new("Bracket Drawing", "Bracket-1-7", Standard::Iso);
        let m = d.add_model("Bracket", "Part".into());
        d.models[0].path = Some("/parts/Bracket.vola".into());
        d.models[0].uid = Some("2e123438-8f32-44a9-a79d-48fac2dab0a3".into());
        d.models[0]
            .properties
            .insert("part_number".into(), "BR-1".into());
        let s1 = d.add_sheet(Paper::A3, Orientation::Landscape, Some("iso".into()));
        let front = d.add_view(
            s1,
            m,
            ViewKind::Model {
                orient: Orient::Front,
            },
            [100.0, 150.0],
        );
        d.add_view(
            s1,
            m,
            ViewKind::Model {
                orient: Orient::ISO,
            },
            [300.0, 80.0],
        );
        d.add_view(
            s1,
            m,
            ViewKind::Projected {
                parent: front,
                dir: [0, 1],
            },
            [100.0, 60.0],
        );
        d.add_view(
            s1,
            m,
            ViewKind::Section {
                parent: front,
                a: [0.0, -30.0],
                b: [0.0, 30.0],
                flip: true,
            },
            [250.0, 150.0],
        );
        d.add_view(
            s1,
            m,
            ViewKind::Detail {
                parent: front,
                center: [10.0, 5.0],
                radius: 8.0,
            },
            [300.0, 220.0],
        );
        let anchor = |e: &str, at: AnchorAt| Anchor {
            reference: format!("Bracket-1-7:{e}"),
            element: ElementName(e.into()),
            at,
            last: Some(ElementGeometry::Line {
                start: [0.0, 0.0, 0.0],
                end: [10.0, 0.0, 0.0],
            }),
            component: None,
            hole: None,
        };
        let dims = [
            (
                DimKind::Linear {
                    measure: Measure::Horizontal,
                },
                Tolerance::Symmetric { value: 0.1 },
            ),
            (
                DimKind::Radius,
                Tolerance::Deviation {
                    upper: 0.1,
                    lower: 0.05,
                },
            ),
            (
                DimKind::Diameter,
                Tolerance::Limits {
                    upper: 10.1,
                    lower: 9.9,
                },
            ),
            (
                DimKind::Angle {
                    reflex: true,
                    sides: Some([true, false]),
                },
                Tolerance::None,
            ),
        ];
        for (kind, tolerance) in dims {
            d.add_annotation(
                Placement::View(front),
                AnnKind::Dimension(Dimension {
                    kind,
                    anchors: vec![
                        anchor("Edge1", AnchorAt::Whole),
                        anchor("Edge2", AnchorAt::Quadrant(2)),
                    ],
                    text_at: [5.0, -8.0],
                    centred: false,
                    beyond: None,
                    text: "{{dim}} TYP".into(),
                    tolerance,
                    align: TextAlign::default(),
                    place: TextPlace::Offset,
                    arrows_out: true,
                    value_override: None,
                    far_side: true,
                    precision: Some(2),
                    style: Some("Ticks".into()),
                }),
            );
        }
        d.add_annotation(
            Placement::Sheet(s1),
            AnnKind::Note(Note {
                at: [20.0, 30.0],
                text: "MATERIAL: {{material}}".into(),
                leaders: vec![
                    Tip::Model {
                        anchor: anchor("Face3", AnchorAt::Silhouette),
                        at: [1.0, 2.0],
                        bend: Some([3.0, 4.0]),
                    },
                    Tip::Free {
                        at: [5.0, 6.0],
                        bend: None,
                    },
                ],
                border: true,
                corner: Some(Corner::BottomRight),
                hide_leaders: true,
                ..Default::default()
            }),
        );
        d.add_annotation(
            Placement::View(front),
            AnnKind::CentreMark {
                anchor: anchor("Edge9", AnchorAt::Centre),
            },
        );
        d.add_annotation(
            Placement::View(front),
            AnnKind::Centreline {
                a: anchor("Edge3", AnchorAt::Start),
                b: anchor("Edge4", AnchorAt::End),
            },
        );
        d.add_annotation(
            Placement::View(front),
            AnnKind::Intersection {
                a: anchor("Edge5", AnchorAt::Whole),
                b: anchor("Edge6", AnchorAt::Whole),
            },
        );
        for of in [SketchOf::View(front), SketchOf::Sheet(s1)] {
            let sk = d.sketch_mut(of).unwrap();
            sk.state.geometry.push(cad_protocol::sketch::GeometryItem {
                id: cad_protocol::sketch::GeoId(0),
                geometry: cad_protocol::sketch::Geometry::Line {
                    start: [0.0, 0.0],
                    end: [30.0, 0.0],
                },
                construction: false,
            });
            sk.externals.push(anchor("Edge7", AnchorAt::Whole));
            sk.looks.insert(
                0,
                DimLook {
                    text: "{{dim}}".into(),
                    diameter: Some(true),
                    ..Default::default()
                },
            );
        }
        let json = serde_json::to_string(&d).unwrap();
        let back: Drawing = serde_json::from_str(&json).unwrap_or_else(|e| panic!("{e}: {json}"));
        assert_eq!(back, d);
    }

    fn close(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
    }

    #[test]
    fn orientations_are_right_handed_with_z_up() {
        for o in Orient::PICKER {
            let f = o.frame();
            assert!(v3::dot(f.toward_viewer, f.right).abs() < 1e-12, "{o:?}");
            if !matches!(o, Orient::Top | Orient::Bottom) {
                assert!(f.up()[2] > 0.0, "{o:?} up {:?}", f.up());
            }
        }
        assert!(close(Orient::Top.frame().up(), [0.0, 1.0, 0.0]));
    }

    #[test]
    fn projected_views_follow_the_projection_angle() {
        let front = Orient::Front.frame();
        // third angle: the view drawn right of the front is seen from the right
        let r = projected_frame(&front, [1, 0], Projection::Third);
        assert!(close(r.toward_viewer, Orient::Right.frame().toward_viewer));
        assert!(close(r.right, Orient::Right.frame().right));
        let t = projected_frame(&front, [0, 1], Projection::Third);
        assert!(close(t.toward_viewer, Orient::Top.frame().toward_viewer));
        assert!(close(t.up(), Orient::Top.frame().up()));
        // first angle: drawn right of the front is the view from the left
        let l = projected_frame(&front, [1, 0], Projection::First);
        assert!(close(l.toward_viewer, Orient::Left.frame().toward_viewer));
        let b = projected_frame(&front, [0, -1], Projection::First);
        assert!(close(b.toward_viewer, Orient::Top.frame().toward_viewer));
        // a diagonal from the front, up and right: the usual iso, in either
        // angle
        for p in [Projection::Third, Projection::First] {
            let iso = projected_frame(&front, [1, 1], p);
            assert!(close(iso.toward_viewer, Orient::ISO.frame().toward_viewer));
        }
    }

    #[test]
    fn a_horizontal_cut_seen_from_above_is_a_top_view() {
        let front = Orient::Front.frame();
        let (f, cut) = section_frame(&front, [-50.0, 5.0], [50.0, 5.0], false);
        assert!(close(f.toward_viewer, [0.0, 0.0, 1.0]));
        assert!(close(f.right, [1.0, 0.0, 0.0]));
        assert!(close(cut.origin, [-50.0, 0.0, 5.0]));
        let (g, _) = section_frame(&front, [-50.0, 5.0], [50.0, 5.0], true);
        assert!(close(g.toward_viewer, [0.0, 0.0, -1.0]));
        // a vertical cut on the front stands up like a side view
        let (side, _) = section_frame(&front, [10.0, -20.0], [10.0, 20.0], false);
        assert!(close(side.toward_viewer, [-1.0, 0.0, 0.0]));
        assert!(close(side.up(), [0.0, 0.0, 1.0]));
    }

    #[test]
    fn a_section_of_a_section_keeps_inside_its_parents_planes() {
        let mut d = Drawing::new("Showcase", "D1", Standard::Iso);
        let m = d.add_model("Showcase", "Body".into());
        let s = d.add_sheet(Paper::A3, Orientation::Landscape, None);
        let front = d.add_view(
            s,
            m,
            ViewKind::Model {
                orient: Orient::Front,
            },
            [100.0, 100.0],
        );
        assert_eq!(d.section_cut(front), None);
        let section = |parent, a, b| ViewKind::Section {
            parent,
            a,
            b,
            flip: false,
        };
        let aa = d.add_view(
            s,
            m,
            section(front, [-50.0, 5.0], [50.0, 5.0]),
            [100.0, 200.0],
        );
        assert!(d.section_cut(aa).unwrap().parents.is_empty());
        let bb = d.add_view(
            s,
            m,
            section(aa, [10.0, -20.0], [10.0, 20.0]),
            [200.0, 200.0],
        );
        let a_cut = d.section_cut(aa).unwrap();
        let b_cut = d.section_cut(bb).unwrap();
        assert_eq!(b_cut.parents.len(), 1);
        assert_eq!(
            (b_cut.parents[0].origin, b_cut.parents[0].normal),
            (a_cut.origin, a_cut.normal)
        );
        // through a detail of B-B: both planes, outermost first
        let detail = d.add_view(
            s,
            m,
            ViewKind::Detail {
                parent: bb,
                center: [0.0, 0.0],
                radius: 5.0,
            },
            [300.0, 200.0],
        );
        let planes = d.section_parents(detail);
        assert_eq!(planes.len(), 2);
        assert_eq!(planes[0].normal, a_cut.normal);
        assert_eq!(planes[1].normal, b_cut.normal);
    }

    #[test]
    fn views_name_and_letter_themselves() {
        let mut d = Drawing::new("Showcase", "D1", Standard::Iso);
        let m = d.add_model("Showcase", "Body".into());
        let s = d.add_sheet(Paper::A3, Orientation::Landscape, None);
        let v1 = d.add_view(
            s,
            m,
            ViewKind::Model {
                orient: Orient::Front,
            },
            [100.0, 100.0],
        );
        let v2 = d.add_view(
            s,
            m,
            ViewKind::Projected {
                parent: v1,
                dir: [1, 0],
            },
            [200.0, 100.0],
        );
        assert_eq!(d.view(v2).unwrap().name, "Drawing View2");
        assert!(d.view(v2).unwrap().aligned);
        let sec = d.add_view(
            s,
            m,
            ViewKind::Section {
                parent: v1,
                a: [-10.0, 0.0],
                b: [10.0, 0.0],
                flip: false,
            },
            [100.0, 200.0],
        );
        assert_eq!(d.view(sec).unwrap().name, "Section View A-A");
        let det = d.add_view(
            s,
            m,
            ViewKind::Detail {
                parent: sec,
                center: [0.0, 0.0],
                radius: 5.0,
            },
            [300.0, 200.0],
        );
        assert_eq!(d.view(det).unwrap().letter, "B");
        d.sheet_mut(s).unwrap().scale = Scale::new(1.0, 2.0);
        assert_eq!(d.view_scale(sec), Scale::new(1.0, 2.0));
        // a detail keeps the scale it was made with: twice its parent's then
        assert_eq!(d.view_scale(det), Scale::new(2.0, 1.0));
        // removing a view takes what hangs off it
        d.remove_view(v1);
        assert!(d.views.is_empty());
    }

    #[test]
    fn sheets_sit_side_by_side() {
        let mut d = Drawing::new("D", "D1", Standard::Iso);
        let a = d.add_sheet(Paper::A3, Orientation::Landscape, None);
        let b = d.add_sheet(Paper::A4, Orientation::Portrait, None);
        assert_eq!(d.sheet_origin(a), [0.0, 0.0]);
        assert_eq!(d.sheet_origin(b), [420.0 + SHEET_GAP, 0.0]);
        assert_eq!(d.sheet(b).unwrap().size(), [210.0, 297.0]);
        assert_eq!(d.sheet_at([470.0, 10.0]), Some(b));
        assert_eq!(d.sheet_at([440.0, 10.0]), None);
        d.remove_sheet(a);
        assert_eq!(d.sheets[0].name, "Sheet1");
    }
}
