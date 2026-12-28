//! The document and feature tree as the UI presents it: one part with an
//! ordered feature list, a rollback position and
//! the bodies its features make.
//!
//! - A `Part`'s `features` are its timeline.
//! - The rollback bar is the part's `tip`: features after it are shown
//!   rolled back (dimmed), and new features are inserted after it.
//! - `bodies` are results, not containers: the solid and
//!   surface bodies the features before the bar leave.
//! - Sketches and datums are *absorbed* under the feature that consumes them
//!   (`children`), as a sketch nests under the Boss-Extrude made from it.
//!   This nesting is decided by the kernel's tree builder, never by FreeCAD's
//!   Gui-side `claimChildren`, which we do not use.

use crate::ids::{ConfigurationId, DocId, ObjectName};
use cad_words::core::document as words;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Snapshot of one open document. Produced by the kernel (`doc.tree`) after
/// every change; the UI treats it as immutable and diffs against the previous
/// snapshot for animations and selection preservation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DocumentState {
    pub id: DocId,
    pub label: String,
    pub path: Option<PathBuf>,
    pub modified: bool,
    /// The part: its timeline, rollback bar, standard planes and bodies.
    /// `None` for a document without one (a FreeCAD file opened to look
    /// at).
    #[serde(default)]
    pub part: Option<Part>,
    /// The assembly of an assembly document: its components,
    /// mates and how defined it is. `None` for a part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assembly: Option<crate::assembly::Assembly>,
    /// Every object in the document, including the engine objects of the
    /// part's features.
    /// Keyed by internal name.
    #[serde(default)]
    pub objects: BTreeMap<ObjectName, ObjectSummary>,
    /// Undo step names, most recent first (`Undo New Sketch`).
    #[serde(default)]
    pub undo: Vec<String>,
    /// Each of [`Self::undo`]'s steps' own number, in its order, never
    /// another step's, and last the newest step gone from the log, 0 with
    /// none gone: undone back to a save, a part is as it was saved, and
    /// a step made in place of one undone is not it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undo_steps: Vec<u64>,
    /// Redo step names, most recent first.
    #[serde(default)]
    pub redo: Vec<String>,
    /// The document's lasting identity (kept by Save As), so a drawing
    /// finds a part that moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    /// A sketch entity template's document (`DocInfo`'s):
    /// one sketch, opened in a tab of its own and saved as a template file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub template: bool,
    /// An algorithmic part's script, arguments and last run;
    /// none for any other document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub algo: Option<crate::algo::AlgoState>,
}

impl DocumentState {
    /// A feature of the part, by name.
    pub fn feature(&self, name: &ObjectName) -> Option<(&Part, &Feature)> {
        let part = self.part.as_ref()?;
        part.features
            .iter()
            .find(|f| &f.name == name)
            .map(|f| (part, f))
    }

    /// The part's variables, or the assembly's (none without either).
    pub fn variables(&self) -> &[Variable] {
        if let Some(a) = &self.assembly {
            return &a.variables;
        }
        self.part
            .as_ref()
            .map(|p| p.variables.as_slice())
            .unwrap_or(&[])
    }

    /// An assembly document.
    pub fn is_assembly(&self) -> bool {
        self.assembly.is_some()
    }

    /// A variable's value by name, as expressions look names up.
    pub fn variable_value(&self, name: &str) -> Option<f64> {
        self.variables()
            .iter()
            .find(|v| v.name == name && v.error.is_none())
            .map(|v| v.value)
    }

    /// Shapes outside the part, in name order: what a FreeCAD file opened
    /// to look at holds (the surface showcase). Not the part
    /// itself, whose shape is its bodies (shown as the part), nor its
    /// planes, axes and points, which the app draws: the engine gives the
    /// part's object the bodies' shape and the origin's planes and axes
    /// endless ones, which are no shapes to show (the part
    /// was sent and meshed twice on every refresh).
    pub fn loose_shapes(&self) -> Vec<&ObjectName> {
        let of_part = |name: &ObjectName| {
            self.part.as_ref().is_some_and(|p| {
                &p.name == name
                    || p.planes.iter().any(|x| &x.name == name)
                    || p.axes.iter().any(|x| &x.name == name)
                    || p.points.iter().any(|x| &x.name == name)
                    || p.origin.as_ref().is_some_and(|o| {
                        [&o.xy_plane, &o.xz_plane, &o.yz_plane, &o.point].contains(&name)
                    })
            })
        };
        self.objects
            .values()
            .filter(|o| o.shape && o.visible && o.feature.is_none() && !of_part(&o.name))
            .map(|o| &o.name)
            .collect()
    }

    pub fn has_errors(&self) -> bool {
        self.objects
            .values()
            .any(|o| matches!(o.status, ObjectStatus::Error { .. }))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectSummary {
    pub name: ObjectName,
    pub label: String,
    /// What the object is, in the app's terms. The part and its standard
    /// planes are `Other` here; `Part::origin` says which they are.
    pub kind: FeatureKind,
    pub visible: bool,
    pub status: ObjectStatus,
    /// The part's feature this object is part of (one feature may be several
    /// engine objects); `None` outside the part.
    #[serde(default)]
    pub feature: Option<ObjectName>,
    /// Whether it has a shape the view can show (a datum plane, the part
    /// or a group has none).
    #[serde(default)]
    pub shape: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ObjectStatus {
    #[default]
    Ok,
    /// Needs a recompute (a parameter changed since the last one).
    Touched,
    /// The last recompute failed. `message` is the kernel's best explanation,
    /// already rewritten from OCCT-speak where we know how.
    /// `summary` is the few words a tooltip says ("missing geometry"),
    /// `message` the sentence. A solid feature that fails is skipped: the
    /// features after it build without it, each failing only on its own.
    Error {
        /// By its id where the catalogue has it.
        #[serde(with = "cad_words::wire")]
        message: cad_words::Text,
        #[serde(default, with = "cad_words::wire::option")]
        summary: Option<cad_words::Text>,
        /// The feature whose edit fixes it, when it is another's: an
        /// Import that unticked the body it used.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fix: Option<ObjectName>,
        /// What the engine itself said, for the details its card opens
        /// on request, in the app's words: never OCCT's
        /// own, which the engine logs; empty when the
        /// sentence is all there is.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        detail: String,
        /// Where in the model it went wrong, lit while its card is open: the edges a fillet does not fit, where the
        /// edges it lost were. Polylines, mm, as the part is shown.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        blame: Vec<Vec<[f64; 3]>>,
    },
    /// Left out of the build (Suppress, `feature.suppress`): nothing is wrong with it, it is not there; what
    /// builds on it builds on the part as it is without it. Suppressed by
    /// the user, or `with` the feature named: the user's suppressed one it
    /// does not build without (a feature's children are suppressed with it),
    /// which Unsuppress puts back too.
    Suppressed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        with: Option<ObjectName>,
        /// Left out of the configuration showing only:
        /// it, or the one it went `with`, is in the part and unticked in
        /// this configuration, not suppressed in every one.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        here: bool,
    },
}

impl ObjectStatus {
    /// Left out of the build: by the user, or with another.
    pub fn is_suppressed(&self) -> bool {
        matches!(self, ObjectStatus::Suppressed { .. })
    }

    /// Left out of the configuration showing, in the part otherwise.
    pub fn is_left_out_here(&self) -> bool {
        matches!(self, ObjectStatus::Suppressed { here: true, .. })
    }

    /// The feature it is suppressed with, when it is not suppressed itself.
    pub fn suppressed_with(&self) -> Option<&ObjectName> {
        match self {
            ObjectStatus::Suppressed { with, .. } => with.as_ref(),
            _ => None,
        }
    }
}

/// Which way a part is worked: with its features' history, or in
/// Free mode, its bodies and curves with no history and every tool folding
/// into them at OK.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartMode {
    #[default]
    Features,
    Free,
}

impl PartMode {
    /// Whether it is Features mode, the mode a part is in unless it says
    /// otherwise.
    pub fn is_features(&self) -> bool {
        *self == PartMode::Features
    }
}

/// The part: its features in timeline order, the rollback bar, its
/// standard planes, and the bodies its features make.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub name: ObjectName,
    pub label: String,
    /// The timeline. Index 0 is the first feature.
    pub features: Vec<Feature>,
    /// The last feature built (the rollback bar sits after it). Features
    /// after it are rolled back. `None`: nothing is built.
    pub tip: Option<ObjectName>,
    /// The part's standard planes and origin point. Shown as Front, Top and
    /// Right Plane and Origin at the top of the tree; FreeCAD's Origin
    /// container itself never shows.
    #[serde(default)]
    pub origin: Option<PartOrigin>,
    /// The bodies the features before the bar leave, in the order they
    /// were made.
    #[serde(default)]
    pub bodies: Vec<Body>,
    /// Every plane of the part: the three standard planes (Front, Top,
    /// Right), then the Plane features before the bar. All are drawn,
    /// picked, selected and sketched on alike; only a standard plane
    /// cannot be deleted.
    #[serde(default)]
    pub planes: Vec<RefPlane>,
    /// Every axis of the part: the origin's (X, Y, Z Axis), then the Axis
    /// features before the bar. A made one is drawn,
    /// picked and used as a reference as a plane is.
    #[serde(default)]
    pub axes: Vec<RefAxis>,
    /// Every point: the origin, then the Point features before the bar.
    #[serde(default)]
    pub points: Vec<RefPoint>,
    /// The Base's object: the bodies the part keeps with no
    /// history, the first row of its timeline; none where it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<ObjectName>,
    /// Which way the part is worked: Features
    /// unless it says otherwise, so every file from before opens as it was.
    #[serde(default, skip_serializing_if = "PartMode::is_features")]
    pub mode: PartMode,
    /// The Curves: the one 3D sketch holding the part's curves in
    /// Free mode, never opened; none until Free mode or a Collapse makes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_curves: Option<ObjectName>,
    /// The curves no body holds, before the bar: Projected Curves. Each is a shape of its own, meshed beside the
    /// bodies when shown; its edges draw and pick as `EdgeN` of it and
    /// are taken as a body's edges are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curves: Vec<RefCurve>,
    /// The part's own material: every body without a
    /// material of its own is made of it, a body made later too, and its
    /// `Body::material` says so; none, a body with none has no material.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// The bodies (lasting ids) made of the part's material, having none of
    /// their own: their `Body::material` is the part's, faint in the
    /// Outliner, and follows it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub material_from_part: Vec<ObjectName>,
    /// Every material its configurations give a body whose material varies
    /// by configuration, or the part itself, each once: those of the ones
    /// not showing are said nowhere else. None where none
    /// varies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configuration_materials: Vec<String>,
    /// The last edit of the material library in the part's history (the
    /// app's number for it): an undo or redo that changes it takes that
    /// edit back or makes it again (the library itself is
    /// the app's, outside the part).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_step: Option<u64>,
    /// The part's variables, in the order they were made:
    /// named values its sketch dimensions, feature inputs and drawings'
    /// `{{name}}` use. Kept in the part's document, so they save with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<Variable>,
    /// The part's configurations in the user's order;
    /// none: it has one and nothing is said of it. The part is always the
    /// one `showing`: its variables' values, its features left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configurations: Vec<Configuration>,
    /// The part's properties: metadata that drives nothing
    /// in it, in the Properties panel's order, the core ones (part number,
    /// description) first. Each says its value in the configuration
    /// showing and what that comes to. Its title is its name (`label`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub properties: Vec<crate::properties::PropertyState>,
    /// The model's copy of the template it uses: its
    /// Template properties are this one's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property_template: Option<crate::properties::Template>,
    /// Its required properties with no value somewhere,
    /// each with the configurations where it has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<crate::properties::Missing>,
    /// Each solid body's part number and description in the configuration
    /// showing, in the bodies' order: what it is called
    /// once it goes into an assembly as a part of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub body_numbers: Vec<crate::properties::BodyNumber>,
    /// The part's rule for them (the Properties panel's Bodies section):
    /// part number, then description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_rule: Option<[String; 2]>,
    /// What the checks of the bodies' numbers found:
    /// numbers given to bodies of different shapes, bodies of one shape
    /// under several numbers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_checks: Option<crate::properties::BodyChecks>,
    /// The bodies Delete Body features before the bar take out of the
    /// part, in timeline order: each by its lasting id,
    /// named and of the kind it was where it went, with the feature that
    /// removes it. An Import's row strikes through the bodies it made that
    /// are here. A Delete Body that fails removes nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<RemovedBody>,
    /// The sketches and planes it offers to other parts, and its copies of
    /// other parts'.
    #[serde(
        default,
        skip_serializing_if = "crate::interface::PartInterface::is_empty"
    )]
    pub interface: crate::interface::PartInterface,
    /// The sketch entity templates the part keeps itself,
    /// in the order they were saved.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub templates: Vec<PartTemplate>,
    /// The copies its sketches have of templates kept elsewhere, a file's or
    /// the organisation's: each template at each of its
    /// saves or versions once, with how many.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub template_copies: Vec<TemplateCopies>,
    /// The versions of its item in Imbrex merged into it, the
    /// oldest first: a commit says the last the server has not been told of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<MergedVersion>,
}

/// A version merged into a part, by its id in Imbrex, and the branch it was
/// the latest of, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergedVersion {
    pub version: String,
    pub branch: String,
}

/// Copies in a part of one save or version of a template kept elsewhere.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateCopies {
    /// The organisation's template in the PDM and which version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<(String, u32)>,
    /// A file's: which file and which save of it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub uid: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stamp: String,
    pub uses: u32,
}

/// A sketch entity template the part keeps itself: no
/// file, saved with the part, and only this part's sketches use it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartTemplate {
    /// Its lasting identity in the part.
    pub uid: String,
    pub name: String,
    /// Which change of it this is: another once it is edited.
    pub stamp: String,
    /// How many copies the part's sketches have of it.
    #[serde(default)]
    pub uses: u32,
}

/// A body a Delete Body takes out of the part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RemovedBody {
    /// The body's lasting id ([`Body::id`]).
    pub id: ObjectName,
    /// Its name just before the feature that removes it.
    pub label: String,
    pub kind: BodyKind,
    /// The Delete Body feature that removes it.
    pub by: ObjectName,
}

/// A variable of the part: a name for a value or an expression
/// (`cad_core::expr`), which dimensions and feature inputs bind to and
/// follow.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Variable {
    pub name: String,
    /// As the user typed it: a value with units (`40`, `1/2in`, `30deg`)
    /// or an expression of other variables (`=width/2`).
    pub expression: String,
    /// What it comes to, in internal units (mm, degrees) or a plain number.
    pub value: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
    /// Why it has no value now (a variable it names is gone), in
    /// the app's words.
    #[serde(
        with = "cad_words::wire::option",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub error: Option<cad_words::Text>,
    /// What uses it, as the user knows them: other variables by name,
    /// sketches and features by label.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_by: Vec<String>,
    /// The names it had before a rename that no variable has now: a drawing closed through the rename says
    /// `{{old}}`, and reads this variable by it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub former: Vec<String>,
    /// It has a text per configuration: `expression` and
    /// `value` are those of the configuration showing, and it is changed
    /// in the configurations' table (`configuration.set_value`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub varies: bool,
}

/// One of a document's configurations, as the document's
/// state lists it; what varies in each is the table's
/// (`configuration.table`), asked for when it is looked at.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Configuration {
    pub id: ConfigurationId,
    pub name: String,
    /// The one a new use shows: an assembly's new component, a thumbnail.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default: bool,
    /// The one the document is now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub showing: bool,
    /// Whether it is built as the document now has it; none: not worked
    /// out here (a list of thousands says it for those asked,
    /// `configuration.table`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ConfigurationStatus>,
    /// The properties it has of its own, by key (`part_number`, any the
    /// document defines, and a `title`); one it lacks is the document's.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: BTreeMap<String, String>,
    /// What each property comes to in it, by key, empty where it has no
    /// value, its `{{names}}` filled in as it has its variables: what a drawing showing it and a user of it read.
    /// Said for the first configurations a list holds, as `status` is (an
    /// empty map: not said); none with one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shown: BTreeMap<String, String>,
    /// Made to show something, not a product: no part
    /// number of its own, used only by drawings and an assembly's own
    /// display-only configurations.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub display_only: bool,
}

/// Why the default configuration is never display only: it is what a new
/// use shows, a product's.
pub const DEFAULT_NOT_DISPLAY: cad_words::Msg = words::THE_DEFAULT_CONFIGURATION_CANNOT_BE_DISPLAY;

/// How a configuration stands, known without building it: the engine
/// keeps what each was built from (a fingerprint) and compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigurationStatus {
    /// Built as the document now has it, every feature.
    Built,
    /// Not built since something it is built from changed, or never: it
    /// is built when shown or used, or by `configuration.build`.
    OutOfDate,
    /// Built as the document now has it, and features of it fail there.
    Fails,
}

/// An axis of the part: a point on it and its unit
/// direction (mm).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefAxis {
    pub name: ObjectName,
    /// "X Axis", or the Axis feature's label, alike in every
    /// language: what is kept, sent and answered to a script. Drawn by
    /// [`shown_label`](Self::shown_label), found by `name`.
    #[serde(rename = "label")]
    pub kept_label: String,
    pub origin: [f64; 3],
    pub direction: [f64; 3],
    /// One of the origin's.
    #[serde(default)]
    pub standard: bool,
}

/// A curve of the part that is no body: its feature
/// and whether it shows (Hide and Show, as a sketch).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefCurve {
    pub name: ObjectName,
    /// As the user sees it: "Projected Curve1".
    pub label: String,
    #[serde(default = "shown")]
    pub visible: bool,
}

fn shown() -> bool {
    true
}

/// A point of the part, where it is (mm).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefPoint {
    pub name: ObjectName,
    /// "Origin", or the Point feature's label, alike in every
    /// language: what is kept, sent and answered to a script. Drawn by
    /// [`shown_label`](Self::shown_label), found by `name`.
    #[serde(rename = "label")]
    pub kept_label: String,
    pub at: [f64; 3],
    /// The origin itself.
    #[serde(default)]
    pub standard: bool,
}

/// A plane of the part and its frame (mm; unit axes): origin, x axis, y
/// axis and normal, as a sketch on it is placed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefPlane {
    pub name: ObjectName,
    /// "Front Plane", or the Plane feature's label, alike in every
    /// language: what is kept, sent and answered to a script. Drawn by
    /// [`shown_label`](Self::shown_label), found by `name`.
    #[serde(rename = "label")]
    pub kept_label: String,
    pub frame: [[f64; 3]; 4],
    /// Which standard plane it is; `None` for a Plane feature.
    #[serde(default)]
    pub standard: Option<OriginPlane>,
    /// A Plane feature's lasting id: what another part that uses it knows it
    /// by (`InterfaceRow::id`), whatever it is called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
}

/// The name of the origin's axis `axis` ("X") in the language showing.
pub fn shown_axis(axis: &str) -> String {
    said_axis(axis).to_string()
}

/// The name of the origin's axis `axis` ("X") inside a sentence, which says it
/// in the sentence's language.
pub fn said_axis(axis: &str) -> cad_words::Text {
    words::axis_of_the_origin(axis)
}

/// The origin's name inside a sentence.
pub fn said_origin() -> cad_words::Msg {
    words::ORIGIN
}

impl RefAxis {
    /// Its name to draw: the origin's in the language showing, a feature's as
    /// it was named.
    pub fn shown_label(&self) -> String {
        if !self.standard {
            return self.kept_label.clone();
        }
        let along = (0..3).find(|i| self.direction[*i].abs() > 0.5);
        along.map_or_else(
            || self.kept_label.clone(),
            |i| shown_axis(["X", "Y", "Z"][i]),
        )
    }
}

impl RefPoint {
    /// Its name to draw: the origin's in the language showing, a feature's as
    /// it was named.
    pub fn shown_label(&self) -> &str {
        match self.standard {
            true => words::ORIGIN.text(),
            false => &self.kept_label,
        }
    }
}

impl RefPlane {
    /// Its name to draw: a standard plane's in the language showing, a
    /// feature's as it was named.
    pub fn shown_label(&self) -> &str {
        match self.standard {
            Some(which) => which.shown_name(),
            None => &self.kept_label,
        }
    }

    /// One of the part's standard planes, as FreeCAD 1.x attaches a
    /// sketch to it.
    pub fn standard(name: ObjectName, which: OriginPlane) -> Self {
        Self {
            name,
            kept_label: which.kept_name().to_owned(),
            frame: which.frame(),
            standard: Some(which),
            id: None,
        }
    }

    /// The normal as the property panel shows it: an axis ("+Z") when it
    /// is one, else its components.
    pub fn normal_label(&self) -> String {
        if let Some(which) = self.standard {
            return which.normal_label().to_owned();
        }
        let n = self.frame[3];
        for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
            if (n[i].abs() - 1.0).abs() < 1e-9 {
                return format!("{}{axis}", if n[i] > 0.0 { "+" } else { "−" });
            }
        }
        format!("({}, {}, {})", round3(n[0]), round3(n[1]), round3(n[2]))
    }

    /// A point it goes through, as the property panel shows it.
    pub fn through_label(&self) -> String {
        if self.standard.is_some() {
            return words::ORIGIN.text().into();
        }
        let o = self.frame[0];
        format!("({}, {}, {}) mm", round3(o[0]), round3(o[1]), round3(o[2]))
    }
}

/// A number with at most three decimals, trailing zeros dropped, no "-0".
fn round3(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    let r = if r == 0.0 { 0.0 } else { r };
    let s = format!("{r:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.replace('-', "−")
}

/// A solid or surface body: a result of the features, not a container.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Body {
    /// The engine object holding the body's shape at the bar.
    pub name: ObjectName,
    /// Who the body is through the timeline: `name` changes with every
    /// feature that changes the body, this does not (the engine's name for
    /// what first made it). Empty from an engine that does not say.
    #[serde(default)]
    pub id: ObjectName,
    /// Named after the last feature that changed it, unless
    /// the user named it.
    pub label: String,
    pub kind: BodyKind,
    pub visible: bool,
    /// What it is made of and finished with, by id in the material library
    /// (a name in a file from before ids); unset is no
    /// material and Raw. The material is
    /// the one it is made of: its own, else the part's (`Part::material`), so mass, a BOM and an assembly read it alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
    /// Its mass and centre typed over what its material gives: a bought part's weight, a shell modelled solid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass: Option<crate::mass::MassOverride>,
    /// A solid that is also a sheet: it lies flat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<crate::sheet_metal::SheetFacts>,
    /// The body (its `id`) this one was made from, where a feature made it
    /// new out of another: a piece taken off it, a copy of
    /// it or its Mirror image: what a
    /// display state sets of that body (its finish) it sets of this one until
    /// it sets this one's own. None for any other body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<ObjectName>,
    /// The title of the tool that made it, while the body is as that tool
    /// left it (Free mode's note): Edit remakes it
    /// with that tool. None for any other body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<String>,
    /// A piece of the part, its own part or a modelling helper; a part of one solid body: a piece.
    #[serde(default, skip_serializing_if = "crate::properties::BodyRole::is_piece")]
    pub role: crate::properties::BodyRole,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyKind {
    Solid,
    Surface,
}

impl Part {
    /// What the plane, axis or point `name` is called where it is drawn.
    pub fn reference_shown(&self, name: &ObjectName) -> Option<String> {
        let plane = self.planes.iter().find(|p| p.name == *name);
        let axis = || self.axes.iter().find(|a| a.name == *name);
        let point = || self.points.iter().find(|p| p.name == *name);
        plane
            .map(|p| p.shown_label().to_owned())
            .or_else(|| axis().map(RefAxis::shown_label))
            .or_else(|| point().map(|p| p.shown_label().to_owned()))
    }

    /// The solid bodies, then the surface ones (Solid Bodies
    /// and Surface Bodies folders).
    pub fn bodies_of(&self, kind: BodyKind) -> impl Iterator<Item = &Body> {
        self.bodies.iter().filter(move |b| b.kind == kind)
    }

    /// A body by its lasting id.
    pub fn body_by_id(&self, id: &ObjectName) -> Option<&Body> {
        self.bodies.iter().find(|b| &b.id == id)
    }

    /// A body by the engine object holding its shape.
    pub fn body(&self, name: &ObjectName) -> Option<&Body> {
        self.bodies.iter().find(|b| &b.name == name)
    }

    /// The Delete Body feature that takes the body with lasting id `id`
    /// out of the part, if one before the bar does.
    pub fn removed_by(&self, id: &ObjectName) -> Option<&ObjectName> {
        self.removed.iter().find(|r| &r.id == id).map(|r| &r.by)
    }
}

/// Object names of the part's standard planes and origin point.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartOrigin {
    pub xy_plane: ObjectName,
    pub xz_plane: ObjectName,
    pub yz_plane: ObjectName,
    pub point: ObjectName,
}

impl PartOrigin {
    pub fn plane(&self, which: OriginPlane) -> &ObjectName {
        match which {
            OriginPlane::Front => &self.xz_plane,
            OriginPlane::Top => &self.xy_plane,
            OriginPlane::Right => &self.yz_plane,
        }
    }

    /// Which standard plane an object is, if it is one of this part's.
    pub fn which(&self, name: &ObjectName) -> Option<OriginPlane> {
        OriginPlane::ALL
            .into_iter()
            .find(|p| self.plane(*p) == name)
    }
}

/// The three standard planes, by their names and in tree order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OriginPlane {
    /// XZ, seen from the front (normal -Y).
    Front,
    /// XY, seen from above (normal +Z).
    Top,
    /// YZ, seen from the right (normal +X).
    Right,
}

impl OriginPlane {
    pub const ALL: [OriginPlane; 3] = [OriginPlane::Front, OriginPlane::Top, OriginPlane::Right];

    /// Its name as it is kept, sent and answered to a script: English in every
    /// language. Drawn by [`shown_name`](Self::shown_name).
    pub fn kept_name(self) -> &'static str {
        match self {
            OriginPlane::Front => "Front Plane",
            OriginPlane::Top => "Top Plane",
            OriginPlane::Right => "Right Plane",
        }
    }

    /// Its name in the language showing. Only to be drawn: what is kept, sent
    /// and answered to a script says [`kept_name`](Self::kept_name), and
    /// what refers to it does by its id.
    pub fn shown_name(self) -> &'static str {
        self.said().text()
    }

    /// Its name inside a sentence, which says it in the sentence's language.
    pub fn said(self) -> cad_words::Msg {
        match self {
            OriginPlane::Front => words::FRONT_PLANE,
            OriginPlane::Top => words::TOP_PLANE,
            OriginPlane::Right => words::RIGHT_PLANE,
        }
    }

    /// The global axes the plane contains, as shown next to its name.
    pub fn axes(self) -> &'static str {
        match self {
            OriginPlane::Front => "XZ",
            OriginPlane::Top => "XY",
            OriginPlane::Right => "YZ",
        }
    }

    /// Placement of a sketch on this plane, as FreeCAD 1.x attaches it
    /// (verified against FreeCAD 1.1.4 in the kernel tests): origin, sketch x
    /// axis, sketch y axis, normal. The camera looks against the normal.
    pub fn frame(self) -> [[f64; 3]; 4] {
        match self {
            OriginPlane::Front => [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
            OriginPlane::Top => [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            OriginPlane::Right => [[0.0; 3], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
        }
    }

    /// The normal as shown in the property panel.
    pub fn normal_label(self) -> &'static str {
        match self {
            OriginPlane::Front => "−Y",
            OriginPlane::Top => "+Z",
            OriginPlane::Right => "+X",
        }
    }
}

impl Part {
    pub fn tip_index(&self) -> Option<usize> {
        let tip = self.tip.as_ref()?;
        self.features.iter().position(|f| &f.name == tip)
    }

    /// Where the rollback bar sits: how many features are above it, the
    /// tip the last of them. A sketch can be the tip, so the bar goes
    /// between any two features (under a sketch it could not go, over one
    /// it jumped below it); a new sketch becomes the tip, as a new
    /// feature does.
    pub fn rollback_index(&self) -> usize {
        self.tip_index().map_or(0, |t| t + 1)
    }

    /// The last feature above the bar that builds something (not a
    /// sketch): what a new feature builds on, its edges picked on it.
    pub fn last_built(&self) -> Option<&ObjectName> {
        self.features[..self.rollback_index()]
            .iter()
            .rev()
            .find(|f| !f.kind.is_sketch())
            .map(|f| &f.name)
    }

    /// Whether the feature at `index` is below the rollback bar: not built
    /// into the part.
    pub fn is_rolled_back(&self, index: usize) -> bool {
        index >= self.rollback_index()
    }

    /// The tip that puts the bar below the first `count` features: the last
    /// of them, or none for the very top.
    pub fn tip_for(&self, count: usize) -> Option<ObjectName> {
        count
            .checked_sub(1)
            .and_then(|i| self.features.get(i))
            .map(|f| f.name.clone())
    }

    /// `feature` dragged in the tree to `slot`, the place before
    /// `features[slot]` (`features.len()`: after the last): where it goes,
    /// or why not. It stays below what it uses
    /// ([`Feature::uses`]) and above what uses it, the nearest named; and
    /// above the rollback bar, where everything it passes is built. The
    /// engine tries the move and may still refuse one: what a feature
    /// names on a body may be made by the one it passes (a fillet's edges
    /// by a cut), which only a build tells.
    pub fn move_to(&self, feature: &ObjectName, slot: usize) -> MoveTo {
        self.move_run_to(feature, feature, slot)
    }

    /// The rows from `first` to `last` (a folder's run)
    /// dragged together to `slot`, as [`Part::move_to`] one row: they keep
    /// their order, so one of them may use another; none may pass a row it
    /// uses, nor a row that uses one of them. `MoveTo::After` names the row
    /// they go below.
    pub fn move_run_to(&self, first: &ObjectName, last: &ObjectName, slot: usize) -> MoveTo {
        let at = |n: &ObjectName| self.features.iter().position(|f| &f.name == n);
        let (Some(from), Some(to)) = (at(first), at(last)) else {
            return MoveTo::Refused(words::ONLY_A_FEATURES_OWN_ROW_MOVES.into());
        };
        if to < from {
            return MoveTo::Refused(words::ONLY_A_FEATURES_OWN_ROW_MOVES.into());
        }
        let slot = slot.min(self.features.len());
        let run = &self.features[from..=to];
        let single = from == to;
        if (from..=to + 1).contains(&slot) {
            return MoveTo::Stays;
        }
        let built = self.rollback_index();
        if to >= built {
            let lead = &self.features[if from >= built { from } else { built }];
            return MoveTo::Refused(words::label_is_below_the_rollback_bar(&lead.label));
        }
        if slot > built {
            return MoveTo::Refused(if single {
                words::label_cannot_go_below_the_rollback(&(run[0].label))
            } else {
                words::A_FOLDER_CANNOT_GO_BELOW_THE.into()
            });
        }
        if slot < from {
            // up: the nearest it passes that one of them uses
            for g in self.features[slot..from].iter().rev() {
                if let Some(m) = run.iter().find(|m| m.uses.contains(&g.name)) {
                    return MoveTo::Refused(words::label_uses_label2_so_it_cannot(
                        &m.label, &g.label,
                    ));
                }
            }
        } else {
            // down: the nearest it passes that uses one of them
            for g in &self.features[to + 1..slot] {
                if let Some(m) = run.iter().find(|m| g.uses.contains(&m.name)) {
                    return MoveTo::Refused(words::label_uses_label2_so_label2_cannot(
                        &g.label, &m.label,
                    ));
                }
            }
        }
        // the row before the slot: never one of the run (that stays)
        MoveTo::After(slot.checked_sub(1).map(|i| self.features[i].name.clone()))
    }

    /// The part with `feature` moved after `after` (`None`: first), the
    /// rollback bar under as many features as before: what the tree shows
    /// while the engine moves it, and the mock's move. `None` when either
    /// is not a row of the part.
    pub fn moved(&self, feature: &ObjectName, after: Option<&ObjectName>) -> Option<Part> {
        self.moved_run(feature, feature, after)
    }

    /// [`Part::moved`] for the rows from `first` to `last` together, in their order.
    pub fn moved_run(
        &self,
        first: &ObjectName,
        last: &ObjectName,
        after: Option<&ObjectName>,
    ) -> Option<Part> {
        let from = self.features.iter().position(|f| &f.name == first)?;
        let to = self.features.iter().position(|f| &f.name == last)?;
        if to < from {
            return None;
        }
        let built = self.rollback_index();
        let mut out = self.clone();
        let moving: Vec<Feature> = out.features.drain(from..=to).collect();
        let at = match after {
            None => 0,
            Some(a) => out.features.iter().position(|f| &f.name == a)? + 1,
        };
        for (i, f) in moving.into_iter().enumerate() {
            out.features.insert(at + i, f);
        }
        out.tip = out.tip_for(built);
        Some(out)
    }

    /// Whether `sketch` is the part's first sketch with nothing else drawn
    /// or built: every other feature a reference plane, axis or point. Its
    /// first dimension scales it (Scale Sketch on First
    /// Dimension); once anything else is made, the sketch's
    /// size is what the rest was made to.
    pub fn is_only_sketch(&self, sketch: &ObjectName) -> bool {
        self.features.iter().all(|f| {
            &f.name == sketch
                || matches!(
                    f.kind,
                    FeatureKind::Plane | FeatureKind::Axis | FeatureKind::Point
                )
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Feature {
    pub name: ObjectName,
    pub label: String,
    pub kind: FeatureKind,
    pub status: ObjectStatus,
    /// Left out of the build, by the user or with another: its status
    /// says which ([`ObjectStatus::Suppressed`]).
    pub suppressed: bool,
    pub visible: bool,
    /// Objects absorbed under this feature in the tree (its sketch, datums):
    /// what it is made from, not a sketch it only takes a point or line of.
    ///
    #[serde(default)]
    pub children: Vec<ObjectName>,
    /// The bodies it made, listed under its row: an Import's, in its
    /// file's order, ticked or not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<FeatureBody>,
    /// The features (rows of [`Part::features`]) it is built from or
    /// placed on, which it stays below when it is dragged in the tree
    /// (`feature.move`): a sketch's plane or face, what a
    /// feature takes that another feature made, a sketch it shares, the
    /// feature that made a body it changes and those that changed a body
    /// it ends. The body it changes is not among them: moved past another
    /// feature that changes that body, it builds on the body where it
    /// lands.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<ObjectName>,
}

/// Where a feature dragged in the tree goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoveTo {
    /// Where it is already: nothing to do.
    Stays,
    /// After this row, or first (`None`): `feature.move`'s `after`.
    After(Option<ObjectName>),
    /// Not there, and why, in a sentence for the status bar.
    Refused(cad_words::Text),
}

/// A body a feature made, as its row in the tree lists it (an Import's).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FeatureBody {
    /// The body's lasting id (`Body::id`): the engine object that made it.
    pub id: ObjectName,
    /// As the user knows it: the name they gave it, else the file's.
    pub label: String,
    pub kind: BodyKind,
    /// Made: false when it is unticked in the Import (listed faint). One
    /// a later Delete Body removes is listed struck through
    /// (`Part::removed_by`).
    pub ticked: bool,
    /// The Base's: the content hash of the body's shape as it keeps it,
    /// new whenever the shape is, so two versions of a Freeform
    /// part say which bodies changed (the Commit dialog's list). None from
    /// any other feature, and from an engine that keeps no such hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
}

/// Feature kinds the UI knows how to present. The engine maps its own types
/// to these. Anything else arrives as `Other` with the engine's
/// description of it, for display only: the UI never branches on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum FeatureKind {
    Sketch,
    /// Shown as "Boss-Extrude".
    Extrude,
    /// Shown as "Cut-Extrude".
    CutExtrude,
    /// Shown as "Surface-Extrude".
    SurfaceExtrude,
    Revolve,
    CutRevolve,
    Fillet,
    Chamfer,
    Hole,
    /// Shown as "Loft" (a solid, added).
    Loft,
    /// Shown as "Cut-Loft".
    CutLoft,
    /// Shown as "Surface-Loft".
    SurfaceLoft,
    /// Shown as "Boundary-Surface". One name with its tool and command; older data says `boundary_surface`.
    #[serde(alias = "boundary_surface")]
    Boundary,
    /// Shown as "Surface-Fill"; older data says `fill_surface`.
    #[serde(alias = "fill_surface")]
    Fill,
    /// Velar: a fill solved by Velarium, the app's surface solver, a
    /// tool beside Surface-Fill while the two are tried.
    VelarFill,
    /// Shown as "Surface-Knit".
    Knit,
    Sweep,
    Mirror,
    LinearPattern,
    CircularPattern,
    /// The reference Plane, Axis and Point; older data says
    /// `datum_plane`, `datum_axis` and `datum_point`.
    #[serde(alias = "datum_plane")]
    Plane,
    #[serde(alias = "datum_axis")]
    Axis,
    #[serde(alias = "datum_point")]
    Point,
    /// Shown as "Surface-Revolve".
    SurfaceRevolve,
    Shell,
    /// Shown as "Cut-Sweep".
    CutSweep,
    /// Shown as "Surface-Sweep".
    SurfaceSweep,
    /// Shown as "Draft".
    Draft,
    /// Shown as "Combine".
    Combine,
    /// Cut: bodies cut into pieces, some deleted. An older part's Split
    /// is one ("split" read as it).
    #[serde(alias = "split")]
    Cut,
    /// Shown as "Body-Move/Copy".
    MoveBodies,
    /// Scale: bodies scaled about a point.
    Scale,
    /// A body read from a file (shown as "Imported"): a STEP file's
    /// solid or surface, its shape as the file has it,
    /// in parts made before Import was one feature.
    Imported,
    /// Import: one feature that makes a file's bodies.
    Import,
    /// The bodies a part keeps with no history:
    /// always first in the timeline, its bodies under it as an Import's.
    Base,
    /// The bodies of a file another program made, of that program's own
    /// features (a FreeCAD file): one feature at the start
    /// of the timeline the file became a part with, each body's shape as
    /// the file holds it. Nothing to edit; deleted as any feature.
    Foreign,
    /// Shown as "Delete Body": bodies taken out of the part,
    /// whichever feature made them.
    DeleteBody,
    /// Shown as "Projected Curve", Sketch on Sketch:
    /// a curve where two sketches cross, no body (`Part::curves`).
    ProjectedCurve,
    /// A curve between two places on the model, met as asked.
    BridgeCurve,
    /// A Base Flange: what starts a sheet metal body.
    BaseFlange,
    EdgeFlange,
    Hem,
    NormalCut,
    BreakCorner,
    CornerRelief,
    BendNotch,
    /// Bent along a sketched line, and stepped by two bends.
    SketchedBend,
    Jog,
    /// Material added to a panel; flanges made to meet.
    Tab,
    ClosedCorner,
    /// Shown as "Thicken": surface bodies made solids.
    Thicken,
    /// Shown as "Cut-Thicken": a Thicken that cuts.
    CutThicken,
    /// Shown as "Surface-Offset".
    OffsetSurface,
    /// Shown as "Delete Face".
    DeleteFace,
    /// Shown as "Surface-Extend".
    ExtendSurface,
    /// What a cut took out of a surface filled back (a delete of a
    /// cut's edges).
    RepairSurface,
    /// A face split by a sketch projected onto it.
    SplitSurface,
    /// A part placed in an assembly.
    Component,
    /// A mate between two components.
    Mate,
    /// Copies of components along a direction or round an axis.
    ComponentPattern,
    Other(String),
}

impl FeatureKind {
    /// The noun a user reads.
    pub fn display_name(&self) -> &str {
        match self {
            FeatureKind::Sketch => "Sketch",
            FeatureKind::Extrude => "Boss-Extrude",
            FeatureKind::CutExtrude => "Cut-Extrude",
            FeatureKind::SurfaceExtrude => "Surface-Extrude",
            FeatureKind::Revolve => "Revolve",
            FeatureKind::CutRevolve => "Cut-Revolve",
            FeatureKind::Fillet => "Fillet",
            FeatureKind::Chamfer => "Chamfer",
            FeatureKind::Hole => "Hole",
            FeatureKind::Loft => "Loft",
            FeatureKind::CutLoft => "Cut-Loft",
            FeatureKind::SurfaceLoft => "Surface-Loft",
            FeatureKind::Boundary => "Boundary-Surface",
            FeatureKind::Fill => "Surface-Fill",
            FeatureKind::VelarFill => "Velar",
            FeatureKind::Knit => "Surface-Knit",
            FeatureKind::Sweep => "Sweep",
            FeatureKind::Mirror => "Mirror",
            FeatureKind::LinearPattern => "Linear Pattern",
            FeatureKind::CircularPattern => "Circular Pattern",
            FeatureKind::Plane => "Plane",
            FeatureKind::Axis => "Axis",
            FeatureKind::Point => "Point",
            FeatureKind::SurfaceRevolve => "Surface-Revolve",
            FeatureKind::Shell => "Shell",
            FeatureKind::CutSweep => "Cut-Sweep",
            FeatureKind::SurfaceSweep => "Surface-Sweep",
            FeatureKind::Draft => "Draft",
            FeatureKind::Combine => "Combine",
            FeatureKind::Cut => "Cut",
            FeatureKind::MoveBodies => "Body-Move/Copy",
            FeatureKind::Scale => "Scale",
            FeatureKind::Imported => "Imported",
            FeatureKind::Import => "Import",
            FeatureKind::Base => "Base",
            // the bodies of another program's file
            FeatureKind::Foreign => "Imported",
            FeatureKind::DeleteBody => "Delete Body",
            FeatureKind::ProjectedCurve => "Projected Curve",
            FeatureKind::BridgeCurve => "Bridge Curve",
            FeatureKind::BaseFlange => "Base Flange",
            FeatureKind::EdgeFlange => "Edge Flange",
            FeatureKind::Hem => "Hem",
            FeatureKind::NormalCut => "Normal Cut",
            FeatureKind::BreakCorner => "Break Corner",
            FeatureKind::CornerRelief => "Corner Relief",
            FeatureKind::BendNotch => "Bend Notch",
            FeatureKind::SketchedBend => "Sketched Bend",
            FeatureKind::Jog => "Jog",
            FeatureKind::Tab => "Tab",
            FeatureKind::ClosedCorner => "Closed Corner",
            FeatureKind::Thicken => "Thicken",
            FeatureKind::CutThicken => "Cut-Thicken",
            FeatureKind::OffsetSurface => "Surface-Offset",
            FeatureKind::DeleteFace => "Delete Face",
            FeatureKind::ExtendSurface => "Surface-Extend",
            FeatureKind::RepairSurface => "Repair Surface",
            FeatureKind::SplitSurface => "Split Surface",
            FeatureKind::Component => "Component",
            FeatureKind::Mate => "Mate",
            FeatureKind::ComponentPattern => "Component Pattern",
            FeatureKind::Other(detail) => detail,
        }
    }

    pub fn is_sketch(&self) -> bool {
        matches!(self, FeatureKind::Sketch)
    }

    /// Whether the part as built through it has bodies to show: not a
    /// sketch, a reference plane, axis or point, or a 3D curve, which
    /// change no body.
    pub fn builds_bodies(&self) -> bool {
        !matches!(
            self,
            FeatureKind::Sketch
                | FeatureKind::Plane
                | FeatureKind::Axis
                | FeatureKind::Point
                | FeatureKind::ProjectedCurve
                | FeatureKind::BridgeCurve
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One name per feature in the protocol: a kind
    /// says what its tool and command say, and data written
    /// under the older names (a recovered part, a version's tree) still
    /// reads.
    #[test]
    fn a_feature_kind_has_one_name_and_reads_its_older_ones() {
        let kinds = [
            ("plane", "datum_plane", FeatureKind::Plane),
            ("axis", "datum_axis", FeatureKind::Axis),
            ("point", "datum_point", FeatureKind::Point),
            ("boundary", "boundary_surface", FeatureKind::Boundary),
            ("fill", "fill_surface", FeatureKind::Fill),
            ("cut", "split", FeatureKind::Cut),
        ];
        for (name, older, kind) in kinds {
            let tag = |k: &str| serde_json::json!({ "kind": k });
            assert_eq!(serde_json::to_value(&kind).unwrap(), tag(name));
            assert_eq!(
                serde_json::from_value::<FeatureKind>(tag(name)).unwrap(),
                kind
            );
            assert_eq!(
                serde_json::from_value::<FeatureKind>(tag(older)).unwrap(),
                kind
            );
        }
    }

    #[test]
    fn loose_shapes_are_the_engine_shapes_outside_the_part() {
        let summary = |name: &str, visible, shape, feature: Option<&str>| ObjectSummary {
            name: name.into(),
            label: name.into(),
            kind: FeatureKind::Other(name.into()),
            visible,
            status: ObjectStatus::Ok,
            feature: feature.map(Into::into),
            shape,
        };
        let mut state = DocumentState::default();
        for o in [
            summary("Extrude", true, true, Some("Extrude")),
            summary("Fuse", true, true, Some("Extrude")),
            summary("Patch", true, true, None),
            summary("Rails", true, true, None),
            summary("Hidden", false, true, None),
            summary("Plane", true, false, None),
        ] {
            state.objects.insert(o.name.clone(), o);
        }
        let names: Vec<&str> = state.loose_shapes().iter().map(|n| n.as_str()).collect();
        assert_eq!(names, ["Patch", "Rails"]);
        // a part's own object (the engine gives it its bodies' shape) and
        // its origin's planes, axes and point (endless shapes) are the
        // part's, shown as it shows them
        for name in ["Part", "XY_Plane", "X_Axis", "Origin001"] {
            state
                .objects
                .insert(name.into(), summary(name, true, true, None));
        }
        state.part = Some(Part {
            name: "Part".into(),
            planes: vec![RefPlane::standard("XY_Plane".into(), OriginPlane::Top)],
            axes: vec![RefAxis {
                name: "X_Axis".into(),
                kept_label: "X Axis".into(),
                origin: [0.0; 3],
                direction: [1.0, 0.0, 0.0],
                standard: true,
            }],
            points: vec![RefPoint {
                name: "Origin001".into(),
                kept_label: "Origin".into(),
                at: [0.0; 3],
                standard: true,
            }],
            ..Default::default()
        });
        let names: Vec<&str> = state.loose_shapes().iter().map(|n| n.as_str()).collect();
        assert_eq!(names, ["Patch", "Rails"]);
    }

    /// What the part's own planes, axes and origin are called follows the
    /// language only where it is drawn: what is sent and kept is the same
    /// bytes in every one.
    #[test]
    fn the_parts_own_references_are_kept_alike_in_every_language() {
        use cad_words::{Language, in_language};
        let part = || Part {
            planes: OriginPlane::ALL
                .map(|p| RefPlane::standard(p.kept_name().into(), p))
                .to_vec(),
            axes: vec![RefAxis {
                name: "X_Axis".into(),
                kept_label: "X Axis".into(),
                origin: [0.0; 3],
                direction: [1.0, 0.0, 0.0],
                standard: true,
            }],
            points: vec![RefPoint {
                name: "Origin".into(),
                kept_label: "Origin".into(),
                at: [0.0; 3],
                standard: true,
            }],
            ..Default::default()
        };
        let kept = |l| in_language(l, || serde_json::to_string(&part()).unwrap());
        let shown = |l| {
            in_language(l, || {
                let p = part();
                let mut out: Vec<String> = p
                    .planes
                    .iter()
                    .map(|x| p.reference_shown(&x.name).unwrap())
                    .collect();
                out.push(p.reference_shown(&"X_Axis".into()).unwrap());
                out.push(p.reference_shown(&"Origin".into()).unwrap());
                out
            })
        };
        let english = kept(Language::EnGb);
        assert!(english.contains(r#""label":"Front Plane""#), "{english}");
        for l in [Language::De, Language::Fr, Language::It] {
            assert_eq!(kept(l), english);
        }
        assert_eq!(
            shown(Language::EnGb),
            [
                "Front Plane",
                "Top Plane",
                "Right Plane",
                "X Axis",
                "Origin"
            ]
        );
        assert_eq!(
            shown(Language::De),
            [
                "Ebene vorne",
                "Ebene oben",
                "Ebene rechts",
                "X-Achse",
                "Ursprung"
            ]
        );
        // a plane the user made is called what they called it
        let mut made = RefPlane::standard("Plane".into(), OriginPlane::Top);
        made.standard = None;
        made.kept_label = "Top Plane".into();
        assert_eq!(
            in_language(Language::De, || made.shown_label().to_owned()),
            "Top Plane"
        );
    }

    #[test]
    fn bodies_sort_into_solids_and_surfaces() {
        let body = |name: &str, kind| Body {
            role: Default::default(),
            material: None,
            finish: None,
            mass: None,
            name: name.into(),
            id: name.into(),
            label: name.into(),
            kind,
            visible: true,
            sheet: None,
            from: None,
            made: None,
        };
        let part = Part {
            axes: vec![],
            points: vec![],
            library_step: None,
            bodies: vec![
                body("Extrude", BodyKind::Solid),
                body("Patch", BodyKind::Surface),
                body("Fillet", BodyKind::Solid),
            ],
            ..Default::default()
        };
        let solids: Vec<&str> = part
            .bodies_of(BodyKind::Solid)
            .map(|b| b.name.as_str())
            .collect();
        assert_eq!(solids, ["Extrude", "Fillet"]);
        assert_eq!(part.bodies_of(BodyKind::Surface).count(), 1);
        assert_eq!(
            part.body(&"Patch".into()).map(|b| b.kind),
            Some(BodyKind::Surface)
        );
        let json = serde_json::to_string(&part.bodies[1]).unwrap();
        assert!(json.contains(r#""kind":"surface""#), "{json}");
    }

    /// What a Delete Body takes out, as the kernel says it:
    /// which feature removed a body, for an Import's row to strike it
    /// through; nothing said when nothing is removed.
    #[test]
    fn removed_bodies_say_which_delete_body_took_them() {
        let part: Part = serde_json::from_value(serde_json::json!({
            "name": "Part", "label": "Sailplane", "features": [
                {"name": "DeleteBody", "label": "Delete Body1", "kind": {"kind": "delete_body"},
                 "status": {"state": "ok"}, "suppressed": false, "visible": false}
            ],
            "tip": "DeleteBody",
            "removed": [{"id": "Imported001", "label": "Flap L", "kind": "solid", "by": "DeleteBody"}]
        }))
        .unwrap();
        assert_eq!(part.features[0].kind, FeatureKind::DeleteBody);
        assert_eq!(part.features[0].kind.display_name(), "Delete Body");
        assert_eq!(
            part.removed_by(&"Imported001".into()),
            Some(&ObjectName::from("DeleteBody"))
        );
        assert_eq!(part.removed_by(&"Imported002".into()), None);
        let json = serde_json::to_value(Part::default()).unwrap();
        assert!(json.get("removed").is_none(), "{json}");
    }

    /// A suppressed feature as the engine says it: its
    /// row suppressed, its status saying by whom; nothing more for one
    /// the user suppressed, the feature it went with for one suppressed
    /// with another. Neither is an error.
    #[test]
    fn a_suppressed_status_says_what_it_went_with() {
        let mut f = feature("Fillet1", FeatureKind::Fillet);
        f.suppressed = true;
        f.status = ObjectStatus::Suppressed {
            with: None,
            here: false,
        };
        let json = serde_json::to_value(&f).unwrap();
        assert_eq!(json["status"], serde_json::json!({"state": "suppressed"}));
        assert_eq!(json["suppressed"], serde_json::json!(true));
        let with: ObjectStatus =
            serde_json::from_value(serde_json::json!({"state": "suppressed", "with": "Extrude1"}))
                .unwrap();
        assert!(with.is_suppressed());
        assert_eq!(with.suppressed_with(), Some(&ObjectName::from("Extrude1")));
        assert_eq!(f.status.suppressed_with(), None);
        assert!(!ObjectStatus::Ok.is_suppressed());
        let state = DocumentState {
            objects: [(
                f.name.clone(),
                ObjectSummary {
                    name: f.name.clone(),
                    label: f.label.clone(),
                    kind: f.kind.clone(),
                    visible: true,
                    status: with,
                    feature: Some(f.name.clone()),
                    shape: true,
                },
            )]
            .into(),
            ..Default::default()
        };
        assert!(!state.has_errors(), "suppressed is no error");
    }

    fn feature(name: &str, kind: FeatureKind) -> Feature {
        Feature {
            uses: vec![],
            bodies: vec![],
            name: name.into(),
            label: name.into(),
            kind,
            status: ObjectStatus::Ok,
            suppressed: false,
            visible: true,
            children: vec![],
        }
    }

    #[test]
    fn rollback_follows_tip() {
        let body = Part {
            axes: vec![],
            points: vec![],
            library_step: None,
            name: "Part".into(),
            label: "Part".into(),
            features: vec![
                feature("Pad", FeatureKind::Extrude),
                feature("Pocket", FeatureKind::CutExtrude),
                feature("Fillet", FeatureKind::Fillet),
            ],
            tip: Some("Pocket".into()),
            ..Default::default()
        };
        assert_eq!(body.tip_index(), Some(1));
        assert!(!body.is_rolled_back(0));
        assert!(!body.is_rolled_back(1));
        assert!(body.is_rolled_back(2));
        assert_eq!(body.rollback_index(), 2);
        assert_eq!(body.tip_for(2), Some("Pocket".into()));
        assert_eq!(body.tip_for(0), None);
    }

    /// The bar goes between any two features, over a sketch or under one; what a new feature builds on is the last built.
    #[test]
    fn the_bar_goes_over_and_under_sketches() {
        let mut body = Part {
            axes: vec![],
            points: vec![],
            library_step: None,
            name: "Part".into(),
            label: "Part".into(),
            features: vec![
                feature("Sketch", FeatureKind::Sketch),
                feature("Pad", FeatureKind::Extrude),
                feature("Sketch2", FeatureKind::Sketch),
                feature("Pad2", FeatureKind::Extrude),
            ],
            tip: None,
            ..Default::default()
        };
        assert_eq!(body.rollback_index(), 0);
        assert_eq!(body.last_built(), None);
        body.tip = Some("Pad".into());
        assert_eq!(body.rollback_index(), 2, "over Sketch2");
        assert!(body.is_rolled_back(2));
        body.tip = Some("Sketch2".into());
        assert_eq!(body.rollback_index(), 3, "under Sketch2");
        assert_eq!(body.last_built(), Some(&ObjectName::from("Pad")));
        assert_eq!(body.tip_for(3), Some("Sketch2".into()));
        body.tip = Some("Pad2".into());
        assert_eq!(body.rollback_index(), 4);
        assert_eq!(body.last_built(), Some(&ObjectName::from("Pad2")));
    }

    /// A part as reorder sees it: Sketch1 on
    /// the Top Plane, Boss-Extrude1 from it (Sketch1 absorbed, not a row),
    /// Plane1 offset from a face of it, Sketch2 on Plane1, Fillet1 on the
    /// boss's body, Shell1 too; the bar under Shell1, Chamfer1 below it.
    fn reordered_part() -> Part {
        let named = |name: &str, kind, uses: &[&str]| Feature {
            label: format!("{name}1"),
            uses: uses.iter().map(|u| ObjectName::from(*u)).collect(),
            ..feature(name, kind)
        };
        Part {
            features: vec![
                named("Boss", FeatureKind::Extrude, &[]),
                named("Plane", FeatureKind::Plane, &["Boss"]),
                named("Sketch", FeatureKind::Sketch, &["Plane"]),
                // the body it changes is not among what it uses
                named("Fillet", FeatureKind::Fillet, &["Boss"]),
                named("Shell", FeatureKind::Shell, &["Boss"]),
                named("Chamfer", FeatureKind::Chamfer, &["Boss"]),
            ],
            tip: Some("Shell".into()),
            ..Default::default()
        }
    }

    #[test]
    fn a_feature_moves_between_what_it_uses_and_what_uses_it() {
        let part = reordered_part();
        let to = |f: &str, slot| part.move_to(&f.into(), slot);
        // where it is, either side of its own row
        assert_eq!(to("Fillet", 3), MoveTo::Stays);
        assert_eq!(to("Fillet", 4), MoveTo::Stays);
        // past what changes the same body: after the row before the slot
        assert_eq!(to("Fillet", 5), MoveTo::After(Some("Shell".into())));
        assert_eq!(to("Shell", 1), MoveTo::After(Some("Boss".into())));
        assert_eq!(to("Sketch", 4), MoveTo::After(Some("Fillet".into())));
        // first, past nothing it uses
        let free = Part {
            features: vec![
                feature("A", FeatureKind::Sketch),
                feature("B", FeatureKind::Sketch),
            ],
            tip: Some("B".into()),
            ..Default::default()
        };
        assert_eq!(free.move_to(&"B".into(), 0), MoveTo::After(None));
        // up past what it uses: the nearest named
        assert_eq!(
            to("Sketch", 0),
            MoveTo::Refused(cad_words::Text::verbatim(
                "Sketch1 uses Plane1, so it cannot be moved above it"
            ))
        );
        assert_eq!(
            to("Fillet", 0),
            MoveTo::Refused(cad_words::Text::verbatim(
                "Fillet1 uses Boss1, so it cannot be moved above it"
            ))
        );
        // down past what uses it
        assert_eq!(
            to("Plane", 4),
            MoveTo::Refused(cad_words::Text::verbatim(
                "Sketch1 uses Plane1, so Plane1 cannot be moved below it"
            ))
        );
        // the rollback bar: nothing goes below it, nothing below it moves
        assert_eq!(
            to("Fillet", 5),
            MoveTo::After(Some("Shell".into())),
            "just above it"
        );
        assert_eq!(
            to("Fillet", 6),
            MoveTo::Refused(cad_words::Text::verbatim(
                "Fillet1 cannot be moved below the rollback bar"
            ))
        );
        assert_eq!(
            to("Chamfer", 3),
            MoveTo::Refused(cad_words::Text::verbatim(
                "Chamfer1 is below the rollback bar. Use Roll to End before you move it."
            ))
        );
        assert!(matches!(to("Nothing", 0), MoveTo::Refused(_)));
    }

    #[test]
    fn a_moved_feature_keeps_the_bar_under_as_many() {
        let part = reordered_part();
        let names = |p: &Part| {
            p.features
                .iter()
                .map(|f| f.name.to_string())
                .collect::<Vec<_>>()
        };
        let up = part.moved(&"Shell".into(), Some(&"Boss".into())).unwrap();
        assert_eq!(
            names(&up),
            ["Boss", "Shell", "Plane", "Sketch", "Fillet", "Chamfer"]
        );
        assert_eq!(up.tip, Some("Fillet".into()), "five above the bar still");
        let down = part.moved(&"Fillet".into(), Some(&"Shell".into())).unwrap();
        assert_eq!(
            names(&down),
            ["Boss", "Plane", "Sketch", "Shell", "Fillet", "Chamfer"]
        );
        assert_eq!(down.tip, Some("Fillet".into()));
        let first = part.moved(&"Plane".into(), None).unwrap();
        assert_eq!(first.features[0].name, "Plane".into());
        assert!(
            part.moved(&"Plane".into(), Some(&"Nothing".into()))
                .is_none()
        );
    }

    #[test]
    fn what_a_feature_uses_is_on_the_wire_only_when_there() {
        let mut f = feature("Fillet", FeatureKind::Fillet);
        assert!(serde_json::to_value(&f).unwrap().get("uses").is_none());
        f.uses = vec!["Boss".into()];
        let json = serde_json::to_value(&f).unwrap();
        assert_eq!(json["uses"], serde_json::json!(["Boss"]));
        let back: Feature = serde_json::from_value(json).unwrap();
        assert_eq!(back, f);
    }

    #[test]
    fn kinds_on_the_wire() {
        assert_eq!(
            serde_json::to_string(&FeatureKind::Extrude).unwrap(),
            r#"{"kind":"extrude"}"#
        );
        let other: FeatureKind =
            serde_json::from_str(r#"{"kind":"other","detail":"Box"}"#).unwrap();
        assert_eq!(other, FeatureKind::Other("Box".into()));
        assert_eq!(FeatureKind::Extrude.display_name(), "Boss-Extrude");
    }

    #[test]
    fn document_state_round_trips_json() {
        let state = DocumentState {
            id: DocId(1),
            label: "Bracket".into(),
            path: None,
            modified: true,
            part: Some(Part {
                axes: vec![],
                points: vec![],
                library_step: None,
                name: "Part".into(),
                bodies: vec![Body {
                    role: Default::default(),
                    material: None,
                    finish: None,
                    mass: None,
                    name: "Extrude".into(),
                    id: "Extrude".into(),
                    label: "Boss-Extrude1".into(),
                    kind: BodyKind::Surface,
                    visible: true,
                    sheet: None,
                    from: None,
                    made: None,
                }],
                ..Default::default()
            }),
            assembly: None,
            objects: BTreeMap::new(),
            undo: vec!["New Sketch".into()],
            undo_steps: vec![1, 0],
            redo: vec![],
            uid: None,
            template: false,
            algo: None,
        };
        let json = serde_json::to_string(&state).unwrap();
        let back: DocumentState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, state);
    }
}
