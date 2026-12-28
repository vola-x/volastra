//! One branch of a part or an assembly merged into another: the
//! one open, what it was when the two parted, and the other as it is, compared a
//! feature and a setting at a time (an assembly's, a component, a mate or a
//! component pattern). What only one of them changed is taken from it;
//! what both changed is a conflict, answered with one, the other or both.
//!
//! It runs in the app's transaction (`doc.transaction_begin`): each
//! [`SET`] makes the part what the answers so far come to and builds it, so
//! the view shows it, and committing the transaction makes the whole merge one
//! undo step.

use cad_core::assembly::MateKind;
use cad_core::document::{DocumentState, FeatureKind};
use cad_core::ids::{ConfigurationId, DocId, ObjectName};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Makes the part the merge as answered so far ([`SetParams`]) ->
/// [`SetResult`]. Refused outside a transaction, for anything but a part or an
/// assembly, for a part in Freeform, and for two of different kinds. An
/// algorithmic part's is its script merged line by line and run
/// ([`What::Lines`]).
pub const SET: &str = "merge.set";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetParams {
    pub doc: DocId,
    /// The file of the version both come from.
    pub base: PathBuf,
    /// The file of the version merged into the part.
    pub theirs: PathBuf,
    /// That version, which the part says it has merged from then on.
    pub version: Merged,
    /// The versions merged on the way from `base` to the part, and from `base`
    /// to `theirs`, the oldest first: by them, ids given again at an earlier
    /// merge are found.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub through_ours: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub through_theirs: Vec<String>,
    /// The conflicts answered so far, by [`Row::key`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub answers: BTreeMap<String, Answer>,
    /// The configuration to show the merge in, as [`Configured::id`] says it;
    /// none, or one the merge has not: the one the part shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<ConfigurationId>,
}

/// A version's file as the part it is, built and meshed, to show beside the
/// merge ([`LookParams`]) -> `configuration::MeshResult`, its faces named by
/// the features of that file. The part open does not change.
pub const LOOK: &str = "merge.look";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookParams {
    /// The part merged into.
    pub doc: DocId,
    pub file: PathBuf,
    /// As which of its configurations, by its id in that file
    /// ([`Configured::base`], [`Configured::theirs`]); none: as it was saved.
    /// In a part with one it says nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<ConfigurationId>,
    /// As `shape.tessellate`'s, mm.
    pub linear_deflection: f64,
    /// As `shape.tessellate`'s: Settings' Mesh quality.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fineness: Option<crate::methods::shape::Fineness>,
}

/// A version merged into the part, as Imbrex knows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Merged {
    pub version: String,
    pub branch: String,
}

/// Which of the two: the part's own branch, or the one merged into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Ours,
    Theirs,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Ours => Side::Theirs,
            Side::Theirs => Side::Ours,
        }
    }
}

/// How a conflict is answered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    One(Side),
    /// Each setting ([`Unit::key`]) from the branch said; one not said from
    /// the only branch that changed it, and asked where both did.
    Both(BTreeMap<String, Side>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetResult {
    /// The two timelines as one, in order, what was deleted where it was.
    pub rows: Vec<Row>,
    /// What is no feature: variables, configurations, properties, bodies; only
    /// what differs.
    pub others: Vec<Row>,
    /// The conflicts not answered yet.
    pub left: usize,
    /// The materials and finishes the two versions' files keep.
    #[serde(default)]
    pub looks: Looks,
    /// Which of [`NOT_MERGED`] the merged branch changed: the part keeps its
    /// own, and the user is told.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_merged: Vec<String>,
    /// The merge's configurations in the part's order, the other branch's new
    /// ones after them; empty where it has one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configurations: Vec<Configured>,
    /// The one the merge is in: every row's values that vary are its.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub showing: Option<ConfigurationId>,
    /// An algorithmic part's: the script in each of the three. The merge's own
    /// is the tree's (`DocumentState.algo`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scripts: Option<Scripts>,
    pub tree: DocumentState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scripts {
    pub base: String,
    pub ours: String,
    pub theirs: String,
}

/// The app's sections of a version's file that hold its materials and finishes
/// ([`LOOK_SECTIONS`]; its display states give its bodies most of theirs), by name: the engine keeps them and does not read them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Looks {
    pub base: BTreeMap<String, serde_json::Value>,
    pub theirs: BTreeMap<String, serde_json::Value>,
}

pub const LOOK_SECTIONS: [&str; 3] = ["own_looks", "materials", "display_states"];

/// The app's sections a merge leaves as the branch merged into has them.
pub const NOT_MERGED: [&str; 6] = [
    "display_states",
    "groups",
    "folders",
    "section_views",
    "reference_images",
    "exploded_views",
];

/// One of the merge's configurations, and what each of the three has for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Configured {
    pub id: ConfigurationId,
    pub name: String,
    /// The part has it, under the same id.
    pub ours: bool,
    /// Its id in the common version's file and in the other branch's; none
    /// where that has no such configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<ConfigurationId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theirs: Option<ConfigurationId>,
    /// An assembly's, once every conflict is answered: a mate cannot be met in
    /// it that could in the branches. (A part's says so once it is built.)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fails: bool,
}

/// A feature, or another thing of the part, in the merge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Row {
    /// What an answer names it by.
    pub key: String,
    pub what: What,
    /// Its name as the user gave it.
    pub label: String,
    /// Taken from this branch without a question; none: the same in both, or
    /// a conflict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Side>,
    /// What that branch did to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<Change>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict: Option<Conflict>,
    /// A value only one branch changed (a variable, a property): what it is
    /// in each. A conflict has its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Values>,
    /// What only one branch changed of a feature, setting by setting. A
    /// conflict has its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub units: Vec<Unit>,
    /// A changed feature's settings that follow variables: a number of theirs
    /// is only what it came to in the configuration its file was saved in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub follows: Vec<Follows>,
    /// Whether the feature is suppressed in the configuration showing, where
    /// it is in any of the four; none in a part of one configuration, where
    /// it is a setting of the feature's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suppressed: Option<Suppressed>,
    /// What the common version and each branch call it, a component with its
    /// `<n>`, where one of them calls it otherwise than the merge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub called: Option<Values>,
    /// The branch that deleted it with the component it was on, which the merge
    /// keeps and it with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gone_in: Option<Side>,
    /// The merge leaves it out: the component it is on is deleted, as a conflict
    /// was answered.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dropped: bool,
    /// What a configuration's value asks, the same text in each that asks the
    /// same: the same thing, as it was and as each branch has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same: Option<String>,
    /// It does not build in the merge, though it builds in the branch or
    /// branches that have it: why, in a few words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fails: Option<cad_words::Text>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum What {
    Feature {
        name: ObjectName,
        kind: FeatureKind,
        /// The feature that absorbed it (an extrude's sketch).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        under: Option<ObjectName>,
        /// Its name in the common version's file and in the other branch's,
        /// where that is not `name`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        in_base: Option<ObjectName>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        in_theirs: Option<ObjectName>,
    },
    /// An assembly's component, its label without its `<n>`; a component
    /// pattern's copies are in no row, for they follow it.
    Component {
        name: ObjectName,
        instance: u32,
        /// It is a sub-assembly.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        assembly: bool,
        /// Its part is an algorithmic one.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        algorithmic: bool,
        /// As [`What::Feature`]'s.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        in_base: Option<ObjectName>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        in_theirs: Option<ObjectName>,
    },
    Mate {
        name: ObjectName,
        mate: MateKind,
        /// The components it mates, as they are called, the assembly's own
        /// planes and origin none.
        of: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        in_base: Option<ObjectName>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        in_theirs: Option<ObjectName>,
    },
    /// A component pattern, round an axis or along a direction.
    ComponentPattern {
        name: ObjectName,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        circular: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        in_base: Option<ObjectName>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        in_theirs: Option<ObjectName>,
    },
    Variable,
    Property,
    /// Something of configuration `id`, called `name`: `field` is what (`whole`
    /// where a branch added or deleted it, `name`, `display_only`, `value`,
    /// `material`, `property`, `body`, or `use`, the configuration of its part
    /// a component is), `label` of what.
    Configuration {
        id: ConfigurationId,
        name: String,
        field: String,
    },
    /// Something the user gave a body, `label`, or with none the part: its
    /// `label`, `material`, `finish`, `mass`, `part_number`, `description` or
    /// `role`.
    Body {
        field: String,
    },
    /// A run of lines of an algorithmic part's script, where it is in each of
    /// the three and in the merge. The rows are the whole script, in order.
    Lines {
        base: Lines,
        ours: Lines,
        theirs: Lines,
        merged: Lines,
    },
    /// A drawing's sheet with what is on it but for its views, by its number in
    /// the merge. A drawing is the app's, which makes these rows itself
    /// (`cad_drawing::merge`); no engine sends them.
    Sheet {
        sheet: u32,
        /// A branch added or deleted it: a change of the drawing, on no sheet.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        whole: bool,
    },
    /// A drawing's view with what is placed in it, and the sheet it is on.
    View {
        view: u32,
        sheet: u32,
        kind: DrawnView,
    },
    /// A part or an assembly a drawing shows.
    DrawnModel,
    /// A drawing's own settings, its styles by name, its revisions.
    DrawingSettings,
    DrawingStyle,
    DrawingRevisions,
    /// The timeline's order.
    Order,
    /// Something else the part keeps, by its name in the file.
    Other {
        name: String,
    },
}

/// What a drawing's view is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrawnView {
    Model,
    Projected,
    Section,
    Detail,
    Flat,
}

/// Lines of a text, from line 1: with none, `first` is the line they would
/// stand before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lines {
    pub first: u32,
    pub count: u32,
}

impl Lines {
    /// Whether line `n` is one of them.
    pub fn has(&self, n: u32) -> bool {
        (self.first..self.first + self.count).contains(&n)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Added,
    Changed,
    Deleted,
    Moved,
    /// Not changed, and used by a feature the branch added or changed: the
    /// other deleted it.
    Used,
}

/// What both branches changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Conflict {
    /// What each did to it: never both deleted.
    pub ours: Change,
    pub theirs: Change,
    /// Whether [`Answer::Both`] can answer it.
    pub both: bool,
    /// Its settings that differ, each by itself; none where it is one value.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub units: Vec<Unit>,
    /// One value's text in the common version and in each branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Values>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<Answer>,
    /// `answer` settles it.
    pub answered: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Values {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ours: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theirs: Option<String>,
}

/// A setting that follows variables: its expression as typed in each of the
/// three; none where it is a number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Follows {
    /// As [`UnitIs::Settings`] names it.
    pub setting: String,
    pub values: Values,
}

/// Whether a feature is suppressed in each of the three and in the merge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suppressed {
    pub base: bool,
    pub ours: bool,
    pub theirs: bool,
    pub merged: bool,
}

impl Suppressed {
    pub fn of(&self, side: Side) -> bool {
        match side {
            Side::Ours => self.ours,
            Side::Theirs => self.theirs,
        }
    }
}

/// A part of a feature changed as one: a setting, a sketch's dimension, its
/// curves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Unit {
    pub key: String,
    /// Which of the two changed it.
    pub ours: bool,
    pub theirs: bool,
    pub is: UnitIs,
}

impl Unit {
    /// The one branch that changed it; none where both did.
    pub fn changed_by(&self) -> Option<Side> {
        match (self.ours, self.theirs) {
            (true, false) => Some(Side::Ours),
            (false, true) => Some(Side::Theirs),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitIs {
    /// A tool's settings, as its contract names them: `inputs.edges`,
    /// `params.radius`, `options.end`.
    Settings(Vec<String>),
    /// The feature's name.
    Label,
    /// Suppressed in one and not in the other.
    Suppressed,
    /// A sketch's dimension: its name, or none, and what it is set to in the
    /// common version and in each branch, an expression as typed.
    Dimension {
        kind: crate::sketch::ConstraintKind,
        name: Option<String>,
        values: Values,
    },
    /// A sketch's curves and relations.
    Curves,
    /// Where a sketch's curves are, no dimension or relation changed.
    Moved,
    /// What a sketch is drawn on.
    Placement,
    /// A setting of a component, a mate or a component pattern.
    Assembly {
        field: AssemblyField,
        /// What it is in the common version and in each branch, as
        /// [`AssemblyField`] says; none of one that has no such setting.
        values: Values,
    },
    /// An argument of the algorithmic part a component uses.
    Argument {
        name: String,
        /// As the part's script declares it: its label, its kind and its
        /// default; none where the part was not found.
        declared: Option<cad_core::algo::Declared>,
        /// JSON as the component keeps it, or `=` and an expression; none:
        /// the default.
        values: Values,
    },
    /// A setting of a drawing, a sheet or a view, or something placed there.
    Drawing {
        field: DrawingField,
        /// A title block's field, by its name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// What it is in each, as the user reads it; none where it is nothing
        /// to read: that it changed is.
        values: Values,
    },
}

/// The settings of what a drawing is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrawingField {
    Name,
    /// A sheet's paper and which way up it is.
    Paper,
    Scale,
    Template,
    TitleBlock,
    /// The sheet a view is on, and the model it shows.
    Sheet,
    Model,
    Direction,
    CutLine,
    DetailCircle,
    Position,
    Rotation,
    HiddenLines,
    TangentEdges,
    /// A section's or a detail's letter, and whether its label shows.
    Label,
    /// The components a view leaves out, or leaves uncut.
    Components,
    Styles,
    Sketch,
    DisplayState,
    ExplodedView,
    Hidden,
    Locked,
    /// One dimension, note or table: its number in the merge is in the unit's
    /// key.
    Placed,
    /// How many dimensions and notes one branch put there.
    Added,
    Standard,
    Projection,
    Units,
    MassUnits,
    Precision,
    AnglePrecision,
    DimensionText,
    /// The file of the version of its part a model shows, as
    /// [`AssemblyField::Version`].
    Version,
    /// As [`AssemblyField::Configuration`].
    Configuration,
    Properties,
}

/// The settings of what an assembly is made of, and what each one's text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssemblyField {
    /// Its name.
    Name,
    /// `true` or `false`, as every switch here.
    Suppressed,
    /// Another part in its place: the part's name.
    Part,
    /// Another version of the same part: its file.
    Version,
    /// One body of the part, or all of it: the body as the part names it,
    /// empty for all.
    Body,
    /// The part's configuration it uses: its name, empty for the part's
    /// default.
    Configuration,
    Fixed,
    /// The parts inside a sub-assembly move in this use of it.
    Flexible,
    /// Where it is: nothing to read.
    Position,
    /// `normal` or `fast`.
    MeshQuality,
    /// A mate's kind (`MateKind`).
    Mate,
    /// What a mate's sides are, the components' names.
    First,
    Second,
    /// `aligned` or `anti_aligned`.
    Alignment,
    /// Millimetres, or an expression as typed.
    Distance,
    /// Degrees, or an expression as typed.
    Angle,
    Flip,
    /// The ends of a mate's limits, `least..most`, each as a distance or an
    /// angle is here, or nothing where it is open.
    DistanceLimits,
    AngleLimits,
    AlignAxes,
    /// The components a pattern copies, by name.
    Components,
    /// What it goes along or round: the component's name.
    Direction,
    Spacing,
    Instances,
    EqualSpacing,
    /// Which it leaves out, counted from the first; in a grid its number
    /// along and its row's (`3 × 2`).
    Skipped,
    /// A linear pattern's second direction: what it is on, as
    /// `Direction`.
    Direction2,
    /// Its instances and its spacing across: `2 × 44`.
    Rows,
    Flip2,
}
