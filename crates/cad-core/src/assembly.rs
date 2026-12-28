//! Assemblies: components placed in an assembly and the mates
//! between them, as the UI presents them (Insert
//! Components, Coincident, Concentric, Fix and Float, `Pin<2>`).
//!
//! Also the framework-independent geometry of mates: what two picked
//! entities suggest ([`suggest`]), the equations a mate holds
//! ([`equations`]), the solver ([`solve`]) and the count of what each
//! component has left free and which mates over-define ([`analyse`]). The
//! app places the components itself: the kernel's adapter solves real
//! assemblies with a port of these, kept in step, and keeps them as
//! FreeCAD's joints, whose own solver never runs; the mock kernel and the
//! app's drag solve with these.

use crate::document::Variable;
use crate::ids::{ConfigurationId, ElementName, ObjectName};
use cad_words::core::assembly as words;
use glam::{DMat4, DQuat, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

mod flexible;
pub use flexible::*;

/// Where a component is in the assembly: a rotation, then a translation
/// (mm). The quaternion is `[x, y, z, w]`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub translation: [f64; 3],
    pub rotation: [f64; 4],
}

impl Default for Placement {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Placement {
    pub const IDENTITY: Placement = Placement {
        translation: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
    };

    pub fn new(rotation: DQuat, translation: DVec3) -> Self {
        Self {
            translation: translation.to_array(),
            rotation: rotation.normalize().to_array(),
        }
    }

    pub fn translated(translation: DVec3) -> Self {
        Self::new(DQuat::IDENTITY, translation)
    }

    pub fn rotation(&self) -> DQuat {
        let q = DQuat::from_array(self.rotation);
        if q.length_squared() < 1e-12 {
            DQuat::IDENTITY
        } else {
            q.normalize()
        }
    }

    pub fn translation(&self) -> DVec3 {
        DVec3::from_array(self.translation)
    }

    /// A point of the component, in the assembly.
    pub fn point(&self, p: DVec3) -> DVec3 {
        self.rotation() * p + self.translation()
    }

    /// A direction of the component, in the assembly.
    pub fn vector(&self, v: DVec3) -> DVec3 {
        self.rotation() * v
    }

    pub fn inverse(&self) -> Self {
        let r = self.rotation().inverse();
        Self::new(r, -(r * self.translation()))
    }

    /// `self` after `inner`: a point placed by `inner`, then by `self`.
    pub fn then(&self, inner: &Placement) -> Self {
        Self::new(
            self.rotation() * inner.rotation(),
            self.point(inner.translation()),
        )
    }

    pub fn matrix(&self) -> DMat4 {
        DMat4::from_rotation_translation(self.rotation(), self.translation())
    }

    /// Within `tol` mm, and rotations within `tol` radians.
    pub fn near(&self, other: &Placement, tol: f64) -> bool {
        self.translation().distance(other.translation()) <= tol
            && self.rotation().angle_between(other.rotation()) <= tol
    }
}

/// The assembly of an assembly document (`DocumentState::assembly`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Assembly {
    /// The engine object holding it.
    pub name: ObjectName,
    pub label: String,
    /// In the order inserted. The first one inserted is fixed.
    #[serde(default)]
    pub components: Vec<Component>,
    /// In the order made (the tree's Mates folder).
    #[serde(default)]
    pub mates: Vec<Mate>,
    /// Its component patterns.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patterns: Vec<ComponentPattern>,
    /// How defined the assembly is, as the status bar says it.
    #[serde(default)]
    pub definition: Definition,
    /// The assembly's own variables, as a part's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<Variable>,
    /// What the app shows of each part its components use, by
    /// [`PartLink::key`]: each body's material and finish,
    /// and the part's display states and own materials as its file has them.
    /// A part missing has none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, LinkedPart>,
    /// The app's number for its last edit kept in this assembly's undo
    /// history (`part.library_step`, as `Part::library_step` is a part's):
    /// its display states.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_step: Option<u64>,
    /// Its own configurations, as a part's: empty with
    /// one. What varies in them: its variables, the components and mates
    /// left out, and which configuration of its part each component uses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configurations: Vec<crate::document::Configuration>,
    /// Its own properties, as a part's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub properties: Vec<crate::properties::PropertyState>,
    /// The copy of the template it uses, as a part's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property_template: Option<crate::properties::Template>,
    /// Its required properties with no value somewhere, as a part's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<crate::properties::Missing>,
    /// The folder the parts and sub-assemblies it keeps in its own file lie
    /// in while it is open: one there is its own. None
    /// where it has never had any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inside: Option<PathBuf>,
    /// The versions of its item in Imbrex merged into it, as `Part::merged`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<crate::document::MergedVersion>,
}

/// What an assembly shows of a part it uses.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LinkedPart {
    /// Its bodies, in the order of its mesh.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<LinkedBody>,
    /// Its `display_states` section, unread (the app's
    /// `cad_core::display_states::DisplayStates`): which of them a
    /// component shows is the assembly's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_states: Option<serde_json::Value>,
    /// A sub-assembly's `exploded_views` section, unread
    /// (`crate::exploded::ExplodedViews`): an exploded view
    /// of the assembly using it may show one of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exploded: Option<serde_json::Value>,
    /// Its `materials` section, unread: the materials and finishes of its
    /// own its bodies may name, in any of its configurations (its
    /// `own_looks` with it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub materials: Option<serde_json::Value>,
    /// A sub-assembly's: what it shows of each part its components use, by
    /// [`PartLink::key`], as its own [`Assembly::parts`].
    /// Its bodies are theirs one after another, as [`InnerComponent::bodies`]
    /// counts them, so the state it shows can be applied inside it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, LinkedPart>,
    /// The part's configurations, in its order; empty: it
    /// has one. What a component's pill lists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configurations: Vec<PartConfiguration>,
    /// The one of them this use is: the one its link names, else the
    /// part's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<ConfigurationId>,
    /// What the part's properties come to in that configuration, by key,
    /// empty where it has none: a BOM's part number and
    /// description, what a drawing of the assembly says of the part.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: BTreeMap<String, String>,
    /// Each solid body's part number and description in that configuration,
    /// by the body's name, empty for a part of one body:
    /// a BOM's row for a body component, and a part expanded into its bodies.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub numbers: BTreeMap<String, [String; 2]>,
    /// What the checks of its bodies' numbers found, over every
    /// configuration, as its file kept them at its save (or as the part
    /// open says): bodies of different shapes given one number. An Add to
    /// Imbrex reads it of a part not open, which otherwise had to open it. None for a part of one body, and of a
    /// file saved before they were kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_checks: Option<crate::properties::BodyChecks>,
    /// An algorithmic part's: the set this use is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub algo: Option<crate::algo::SetUse>,
    /// The sketches and planes the part offers to other parts, as rows: what each is, is asked for by its key
    /// (`assembly.interface`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interface: Vec<crate::interface::InterfaceRow>,
    /// Its copies of other parts' items, and where it has each: what the
    /// assembly tells a copy out of place by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interface_uses: Vec<crate::interface::InterfaceUse>,
    /// A sub-assembly's: something in it can move against the rest of it, so a
    /// use of it can be made flexible ([`Assembly::loose`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub moves: bool,
    /// A flexible use's: what moves inside it and what holds that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joints: Option<Joints>,
}

/// One of a part's configurations, as an assembly using the part lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartConfiguration {
    pub id: ConfigurationId,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default: bool,
    /// How it stands in the part, as the part last said; none: not said (a
    /// list of thousands says it for the first of them).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<crate::document::ConfigurationStatus>,
    /// What its part number comes to, empty where it has none; none: not
    /// said (as `status`, the first of a long list only). An Add to
    /// Imbrex refuses a part whose configurations have no number or
    /// share one before it sends anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
    /// Its bodies' numbers and descriptions in it, by the body's name, as
    /// the part last said (`part_number`'s first of a long list only); empty
    /// for a part of one body. An Add refuses one blank or held by another
    /// item before it sends anything, with no need to open the part.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub numbers: BTreeMap<String, [String; 2]>,
    /// Made to show something, not a product: no part
    /// number of its own, and a component uses it only in its assembly's
    /// own display-only configurations.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub display_only: bool,
}

impl LinkedPart {
    /// The name of the configuration this use is, where the part has more
    /// than one.
    pub fn configuration_name(&self) -> Option<&str> {
        let id = self.configuration?;
        self.configurations
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.name.as_str())
    }
}

/// A body of a part an assembly uses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkedBody {
    /// What its component's mesh calls it (`shape.tessellate`'s bodies, as
    /// [`Component::hidden_bodies`] names them).
    pub mesh: ObjectName,
    /// What the part calls it (`Body::id`): what a display state and
    /// [`HiddenItem::body`] name.
    pub id: ObjectName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
    /// The body (its `id`) it was made from (`Body::from`): what its part's
    /// display state sets of that one it shows too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<ObjectName>,
}

impl Assembly {
    pub fn component(&self, name: &ObjectName) -> Option<&Component> {
        self.components.iter().find(|c| &c.name == name)
    }

    /// What a mate's side may name: a component, or the assembly itself
    /// (its own planes, axes and origin).
    pub fn holds(&self, name: &ObjectName) -> bool {
        name == &self.name || self.component(name).is_some()
    }

    /// Where `name` is: a component's placement, the assembly's own frame
    /// for the assembly.
    pub fn placement_of(&self, name: &ObjectName) -> Option<Placement> {
        if name == &self.name {
            return Some(Placement::IDENTITY);
        }
        self.component(name).map(|c| c.placement)
    }

    /// `name`'s index among what the solver moves: a component's own, and
    /// for the assembly one past the components, where
    /// [`Assembly::solver_bodies`] puts it, fixed at the origin.
    pub fn solver_index(&self, name: &ObjectName) -> Option<usize> {
        if name == &self.name {
            return Some(self.components.len());
        }
        self.components.iter().position(|c| &c.name == name)
    }

    /// The placements and fixedness the solver takes: each component's
    /// (a missing part's held where it is), then the assembly's own frame,
    /// fixed, which a mate to the assembly's planes, axes or origin holds
    /// a component to. Results are read back by zipping
    /// with `components`, so the last is dropped.
    pub fn solver_bodies(&self) -> (Vec<Placement>, Vec<bool>) {
        let mut placements: Vec<Placement> = self.components.iter().map(|c| c.placement).collect();
        let mut fixed: Vec<bool> = self
            .components
            .iter()
            .map(|c| c.fixed || c.part.missing || c.out())
            .collect();
        placements.push(Placement::IDENTITY);
        fixed.push(true);
        (placements, fixed)
    }

    /// As the tree and the panels name a mate's side's owner: `Pin<2>`,
    /// or the assembly's label.
    pub fn owner_name(&self, name: &ObjectName) -> String {
        if name == &self.name {
            return self.label.clone();
        }
        self.component(name)
            .map(|c| c.display_name())
            .unwrap_or_else(|| name.to_string())
    }

    pub fn mate(&self, name: &ObjectName) -> Option<&Mate> {
        self.mates.iter().find(|m| &m.name == name)
    }

    /// The mates on `component`, in order.
    pub fn mates_of<'a>(&'a self, component: &'a ObjectName) -> impl Iterator<Item = &'a Mate> {
        self.mates
            .iter()
            .filter(move |m| &m.first.component == component || &m.second.component == component)
    }

    /// The components of one part (by its uid, else its file), in order:
    /// its instances.
    pub fn instances<'a>(&'a self, part: &'a PartLink) -> impl Iterator<Item = &'a Component> {
        self.components.iter().filter(move |c| c.part.same(part))
    }

    /// The uses of one body of a part (none: of the part whole), each
    /// numbered apart: a rack split into its bodies
    /// reads Shelf<1>, Shelf<2>, Upright<1>.
    pub fn instances_of<'a>(
        &'a self,
        part: &'a PartLink,
        body: Option<&'a ObjectName>,
    ) -> impl Iterator<Item = &'a Component> {
        self.instances(part)
            .filter(move |c| c.body.as_ref() == body)
    }
}

/// How finely a component is drawn: Normal at the app's
/// Mesh quality, Fast coarse, for a part used many times over whose detail
/// nobody looks at. Each use its own, kept in the assembly.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum MeshLevel {
    #[default]
    Normal,
    Fast,
}

impl MeshLevel {
    pub const ALL: [MeshLevel; 2] = [MeshLevel::Normal, MeshLevel::Fast];

    pub fn is_normal(&self) -> bool {
        *self == MeshLevel::Normal
    }

    /// As menus and scripts say it.
    pub fn name(self) -> &'static str {
        match self {
            MeshLevel::Normal => "Normal",
            MeshLevel::Fast => "Fast",
        }
    }

    /// From a script's word, either case.
    pub fn parse(s: &str) -> Option<MeshLevel> {
        MeshLevel::ALL
            .into_iter()
            .find(|l| l.name().eq_ignore_ascii_case(s.trim()))
    }
}

/// A part placed in the assembly: an instance of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Component {
    /// The engine object (a link to the part).
    pub name: ObjectName,
    /// The part's name, as the tree shows it before the instance number.
    pub label: String,
    /// The `<n>` after its name: this part's n-th instance in the assembly.
    pub instance: u32,
    pub part: PartLink,
    pub placement: Placement,
    /// Fixed in place (`(f)`); else floating, moved by its
    /// mates and by dragging.
    pub fixed: bool,
    pub visible: bool,
    /// Degrees of freedom its mates leave it (0..6). A fixed component has
    /// none; above 0 the tree marks it under-defined (`(-)`).
    #[serde(default)]
    pub dof: u8,
    /// A mate on it over-defines the assembly (`(+)`).
    #[serde(default)]
    pub over: bool,
    /// It is a sub-assembly: what is in it. Rigid unless its use is flexible
    /// ([`PartLink::flexible`]): to this assembly it is one body, its faces its
    /// parts' as they sit in it; nothing here solves them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<Vec<InnerComponent>>,
    /// A part of more than one body: its bodies, for the tree. With one, the
    /// component's own eye hides it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own_bodies: Vec<ComponentBody>,
    /// What inside it does not show in this assembly:
    /// this use's own, kept in this assembly's file. It starts as what was
    /// hidden in what went in, and no link to it stays.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<HiddenItem>,
    /// `hidden` as the bodies of its mesh it leaves out, by what
    /// `shape.tessellate` of it calls them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_bodies: Vec<ObjectName>,
    /// Left out of the assembly's configuration showing:
    /// it keeps its row, is not drawn, and its mates wait with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left_out: bool,
    /// Suppressed, in every configuration: as
    /// left out, its row kept, struck through. Only the assembly's own
    /// components are suppressed, never one inside a sub-assembly.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppressed: bool,
    /// How finely it is drawn.
    #[serde(default, skip_serializing_if = "MeshLevel::is_normal")]
    pub mesh: MeshLevel,
    /// Its link names a configuration its part no longer has, so it is the
    /// part's default: that configuration's name as the
    /// assembly last saw it, empty where it never did. The row says so until
    /// another is picked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_configuration: Option<String>,
    /// A copy a component pattern placed: placed by it,
    /// never moved, fixed or mated on its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<PatternCopy>,
    /// One body of its part, by what the part calls it (`Body::id`): the
    /// component is that body alone, a part of its own,
    /// drawn, picked, counted and exported as it; none: the whole part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<ObjectName>,
    /// Its body is not in its part, in the configuration it uses: it keeps
    /// its place and its mates wait, as a missing part's do; the name it
    /// had, for its row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_body: Option<String>,
    /// Its body (`body`) is a piece of its part, not a part of its own: its part says so now, so it has no part number
    /// and an Add stops until the part makes it one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub piece: bool,
    /// The expressions of the assembly's variables its algorithmic part's
    /// arguments follow, by argument (`length` → `=width/2`); an argument not here is its own value.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub argument_expressions: std::collections::BTreeMap<String, String>,
    /// The arguments it takes in each of the assembly's other
    /// configurations, where they follow variables: what a
    /// release bakes for every configuration. Empty with one configuration,
    /// or where no argument follows a variable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments_elsewhere: Vec<ArgumentsElsewhere>,
    /// What it is in each of the assembly's other configurations where that
    /// is not what it is in the one showing: suppressed or
    /// not, another configuration of its part. What a commit counts for the
    /// default configuration, whichever shows. A pattern's copy is as its seed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses_elsewhere: Vec<UseElsewhere>,
}

/// A component in a configuration of its assembly that is not showing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UseElsewhere {
    pub configuration: crate::ids::ConfigurationId,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppressed: bool,
    /// Which of its part's configurations it is there; none: the part's
    /// default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uses: Option<crate::ids::ConfigurationId>,
}

/// The arguments a component takes in a configuration not showing: those not
/// at their default, made regular, as `PartLink::arguments` keeps them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArgumentsElsewhere {
    pub configuration: crate::ids::ConfigurationId,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub arguments: std::collections::BTreeMap<String, serde_json::Value>,
    /// Its set's part number and description, where the engine holds that
    /// set (it was built or read here); none where it is not built yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Which pattern placed a copy, of which of its seeds, and which copy: a
/// count changed keeps the copies that stay, their Hide and mesh level.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatternCopy {
    pub pattern: ObjectName,
    pub seed: ObjectName,
    /// 1 for the first copy past the seed. In a grid, its place along the
    /// first direction and [`ROW`] for each step across it.
    pub index: u32,
}

/// How far apart two copies' indexes are that stand one step apart across a
/// pattern's first direction: more than a row ever holds, so a
/// copy keeps its index, and all kept by it (its Hide, its mates, whether it
/// is skipped), when either count changes, and a pattern of one direction
/// numbers its copies as it did before there was a second.
pub const ROW: u32 = 1000;

/// A linear pattern's second direction (Direction 2): its rows,
/// the first of them the seed's.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PatternRows {
    /// mm from one row to the next.
    pub spacing: f64,
    pub count: u32,
}

/// Where a component pattern goes, in the assembly: a point its axis runs
/// through, its direction or its axis, and its second direction (none:
/// zero), each a unit vector.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PatternWay {
    pub origin: DVec3,
    pub direction: DVec3,
    pub across: DVec3,
}

/// How a component pattern places its copies (Linear and Circular Component Pattern): `count` instances
/// along a direction or round an axis, the seed the first.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PatternHow {
    /// `spacing` mm apart; with `rows`, each row again across it.
    Linear {
        spacing: f64,
        count: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rows: Option<PatternRows>,
    },
    /// `angle` degrees apart; with `equal`, `count` spread over `angle` as
    /// a whole (360 all round).
    Circular {
        angle: f64,
        count: u32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        equal: bool,
    },
}

impl PatternHow {
    /// The instances in its direction, the seed one of them.
    pub fn count(&self) -> u32 {
        match *self {
            PatternHow::Linear { count, .. } | PatternHow::Circular { count, .. } => count.max(1),
        }
    }

    /// Its second direction, if it has one.
    pub fn rows(&self) -> Option<PatternRows> {
        match *self {
            PatternHow::Linear { rows, .. } => rows,
            PatternHow::Circular { .. } => None,
        }
    }

    /// How many instances across its direction, the seed's row one of them.
    pub fn row_count(&self) -> u32 {
        self.rows().map_or(1, |r| r.count.max(1))
    }

    /// Every instance it makes, the seed one of them.
    pub fn total(&self) -> u64 {
        u64::from(self.count()) * u64::from(self.row_count())
    }

    /// Whether it has a copy of this index.
    fn holds(&self, index: u32) -> bool {
        index != 0 && index % ROW < self.count() && index / ROW < self.row_count()
    }

    /// The copies it makes, each by its index (1 the first past the seed),
    /// those `skip` names left out.
    pub fn copies<'a>(&self, skip: &'a [u32]) -> impl Iterator<Item = u32> + 'a {
        let count = self.count();
        (0..self.row_count())
            .flat_map(move |row| (0..count).map(move |i| row * ROW + i))
            .filter(move |i| *i != 0 && !skip.contains(i))
    }

    /// `skip` as it applies to this pattern: each copy's index once, in
    /// order, none past its last copy (a count lowered drops those) and
    /// never the seed.
    pub fn skipped(&self, skip: &[u32]) -> Vec<u32> {
        let mut kept: Vec<u32> = skip.iter().copied().filter(|i| self.holds(*i)).collect();
        kept.sort_unstable();
        kept.dedup();
        kept
    }

    /// From one instance to the next: mm along a row, degrees round a ring.
    pub fn each(&self) -> f64 {
        match *self {
            PatternHow::Linear { spacing, .. } => spacing,
            PatternHow::Circular {
                angle,
                count,
                equal: true,
            } => {
                // all round: count apart; less: the ends at its ends
                let gaps = if angle.abs() >= 360.0 - 1e-9 {
                    count.max(1)
                } else {
                    count.max(2) - 1
                };
                angle / f64::from(gaps)
            }
            PatternHow::Circular { angle, .. } => angle,
        }
    }

    /// Where copy `index` (1 the first past the seed) goes from the seed:
    /// a move along the directions, or a turn about the axis. A copy's
    /// placement is this after the seed's (`Placement::then`).
    pub fn step(&self, way: &PatternWay, index: u32) -> Placement {
        match *self {
            PatternHow::Linear { spacing, rows, .. } => {
                let (row, i) = (f64::from(index / ROW), f64::from(index % ROW));
                let over = rows.map_or(0.0, |r| r.spacing * row);
                Placement::translated(way.direction * spacing * i + way.across * over)
            }
            PatternHow::Circular { .. } => {
                let angle = self.each() * f64::from(index);
                let turn = DQuat::from_axis_angle(way.direction, angle.to_radians());
                // about the axis through `origin`: there, turned, and back
                Placement::new(turn, way.origin - turn * way.origin)
            }
        }
    }
}

/// A component pattern in the tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentPattern {
    pub name: ObjectName,
    pub label: String,
    /// The components it copies.
    pub seeds: Vec<ObjectName>,
    pub how: PatternHow,
    /// Its direction, or its axis: an edge, a face or a datum, as a mate's
    /// side is picked.
    pub along: MateRef,
    /// The other way along it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    /// Its second direction, picked as the first is: with `how`'s
    /// `rows` and only with them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub across: Option<MateRef>,
    /// The other way across.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip_across: bool,
    /// Why it places nothing new: its direction is lost or reads as none.
    #[serde(
        with = "cad_words::wire::option",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub problem: Option<cad_words::Text>,
    /// The instances it leaves out, by place: each a
    /// copy's index, 1 the first past the seed, for every seed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skip: Vec<u32>,
    /// The expressions its values follow, by value:
    /// `count`, and `spacing` or `angle`, and a second direction's `count2`
    /// and `spacing2`; a value not here is its own.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub expressions: std::collections::BTreeMap<String, String>,
}

/// The direction a pattern goes along, or the axis it turns about, from
/// what was picked for it, in the frame the entity is in: a line's or an
/// axis's, a plane's normal, a cylinder's or a circle's axis. None for a
/// point, a sphere or a whole component; a plane is no axis to turn about.
pub fn pattern_axis(e: &Entity, circular: bool) -> Option<(DVec3, DVec3)> {
    let (origin, dir) = match *e {
        Entity::Line { origin, direction } => (origin, direction),
        Entity::Plane { origin, normal } if !circular => (origin, normal),
        Entity::Cylinder { origin, axis, .. } | Entity::Turned { origin, axis, .. } => {
            (origin, axis)
        }
        Entity::Circle { centre, normal, .. } => (centre, normal),
        _ => return None,
    };
    let dir = dir.try_normalize()?;
    Some((origin, dir))
}

/// Something inside a component that does not show: everything at `path`, or
/// the one body there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct HiddenItem {
    /// The way down through sub-assemblies, by their components' names; empty:
    /// the component itself, a part.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<ObjectName>,
    /// One body of the part there, by what the part calls it (`Body::id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<ObjectName>,
}

/// The undo steps of what shows in an assembly: undone as any step, and nothing
/// a commit is for (no display states yet, so nothing a version keeps of them).
pub const HIDE_STEP: &str = "Hide";
pub const SHOW_STEP: &str = "Show";
/// The undo step that changes how finely components are drawn: what shows, as Hide and Show are.
pub const MESH_STEP: &str = "Mesh Quality";
/// The undo step that puts components in another place in the assembly's
/// list: a change to the assembly, its file keeping it.
pub const REORDER_STEP: &str = "Reorder Components";
/// Mates dragged to another place in the Mates folder.
pub const MATE_REORDER_STEP: &str = "Reorder Mates";

/// `list` with `moving` taken out, in the order `list` has them, and put
/// back just after `after` (none: first); `after` among `moving` or not in
/// `list` puts them where the first of them was. One order for a tree's
/// rows dragged, the app's and the engine's alike.
pub fn moved<T: Clone + PartialEq>(list: &[T], moving: &[T], after: Option<&T>) -> Vec<T> {
    let taken: Vec<T> = list
        .iter()
        .filter(|x| moving.contains(x))
        .cloned()
        .collect();
    let first = list
        .iter()
        .position(|x| moving.contains(x))
        .unwrap_or(list.len());
    let mut rest: Vec<T> = list
        .iter()
        .filter(|x| !moving.contains(x))
        .cloned()
        .collect();
    let at = match after {
        None => 0,
        Some(a) => match rest.iter().position(|x| x == a) {
            Some(i) => i + 1,
            // where the first of them was, among the rest
            None => list[..first].iter().filter(|x| !moving.contains(x)).count(),
        },
    };
    for (k, x) in taken.into_iter().enumerate() {
        rest.insert(at + k, x);
    }
    rest
}

/// Showing another display state, and Revert: steps of
/// what shows, a part's as an assembly's (the app's `SHOWN_STEPS`).
pub const SHOW_STATE_STEP: &str = "Show Display State";
pub const REVERT_STATE_STEP: &str = "Revert Display State";

/// Whether an assembly's undo step is only of what shows.
pub fn is_view_step(name: &str) -> bool {
    [
        HIDE_STEP,
        SHOW_STEP,
        SHOW_STATE_STEP,
        REVERT_STATE_STEP,
        MESH_STEP,
    ]
    .contains(&name)
}

/// Whether `hidden` leaves out what is at `path` (with `body`, that body): it
/// or anything it is inside.
pub fn is_hidden(hidden: &[HiddenItem], path: &[ObjectName], body: Option<&ObjectName>) -> bool {
    hidden.iter().any(|h| match &h.body {
        None => !h.path.is_empty() && path.starts_with(&h.path),
        Some(b) => h.path == path && body == Some(b),
    })
}

/// A body of a part, as an assembly's tree lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentBody {
    /// What the part calls it (`Body::id`), lasting through its edits.
    pub name: ObjectName,
    pub label: String,
    /// A surface body, not a solid.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub surface: bool,
    /// A part of its own: what Split Part offers. A
    /// piece of the part is not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own: bool,
}

/// A component inside a sub-assembly, as the tree and an export read it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InnerComponent {
    /// Its object in the sub-assembly.
    pub name: ObjectName,
    pub label: String,
    pub instance: u32,
    pub part: PartLink,
    /// Where it sits in the sub-assembly.
    pub placement: Placement,
    /// How many of the sub-assembly's bodies are its, in order; none where
    /// its part is missing.
    #[serde(default)]
    pub bodies: u32,
    /// Itself a sub-assembly: what is in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<Vec<InnerComponent>>,
    /// A part of more than one body: its bodies, for the tree.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own_bodies: Vec<ComponentBody>,
    /// Hidden in the sub-assembly itself, and what inside it is: what an
    /// assembly taking it in starts from, and nothing after that.
    #[serde(default = "shown", skip_serializing_if = "is_shown")]
    pub visible: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<HiddenItem>,
    /// Suppressed in the sub-assembly: listed, faint, with
    /// no bodies, and nothing inside it has any either.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppressed: bool,
    /// The sub-assembly's component it is a pattern's copy of: it has that one's finish until given its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<ObjectName>,
}

/// `inner` as a suppressed component holds it: every row
/// kept, for the tree, none with a body, so the bodies after it are still
/// read as the components they are.
pub fn emptied(inner: &[InnerComponent]) -> Vec<InnerComponent> {
    inner
        .iter()
        .map(|c| InnerComponent {
            bodies: 0,
            sub: c.sub.as_deref().map(emptied),
            suppressed: true,
            ..c.clone()
        })
        .collect()
}

fn shown() -> bool {
    true
}

fn is_shown(visible: &bool) -> bool {
    *visible
}

impl Component {
    /// The component it is a pattern's copy of.
    pub fn seed(&self) -> Option<&ObjectName> {
        self.pattern.as_ref().map(|p| &p.seed)
    }
}

impl InnerComponent {
    /// As the tree names it: `Pin<2>`.
    pub fn display_name(&self) -> String {
        format!("{}<{}>", self.label, self.instance)
    }
}

/// Whether anything in `inner` is what `wanted` says, not looking inside
/// what `answers` says speaks for itself: [`Component::reaches`].
fn inner_reaches(
    inner: &[InnerComponent],
    wanted: &dyn Fn(&PartLink) -> bool,
    answers: &dyn Fn(&PartLink) -> bool,
) -> bool {
    inner.iter().any(|c| {
        wanted(&c.part)
            || (!answers(&c.part)
                && c.sub
                    .as_deref()
                    .is_some_and(|s| inner_reaches(s, wanted, answers)))
    })
}

/// What in `inner` is hidden in the sub-assembly itself, as an assembly taking
/// it in starts from: each of its components hidden, and what
/// each of them hides as its own. Not what is hidden further down as of now: a
/// component's own list says what shows in that use, and nothing links it to the
/// sub-assembly it holds.
pub fn hidden_inside(inner: &[InnerComponent]) -> Vec<HiddenItem> {
    let mut out = vec![];
    for c in inner {
        if !c.visible {
            out.push(HiddenItem {
                path: vec![c.name.clone()],
                body: None,
            });
        }
        for h in &c.hidden {
            let mut path = vec![c.name.clone()];
            path.extend(h.path.iter().cloned());
            out.push(HiddenItem {
                path,
                body: h.body.clone(),
            });
        }
    }
    out
}

impl InnerComponent {
    /// How many of the sub-assembly's bodies are its, as [`item_bodies`]
    /// counts them.
    pub fn body_count(&self) -> usize {
        match &self.sub {
            Some(sub) => bodies_in(sub),
            None => self.bodies as usize,
        }
    }
}

/// How many bodies `inner` comes to, in the order of the mesh it makes.
fn bodies_in(inner: &[InnerComponent]) -> usize {
    inner
        .iter()
        .map(|c| match &c.sub {
            Some(sub) => bodies_in(sub),
            None => c.bodies as usize,
        })
        .sum()
}

/// What is at `path` inside a sub-assembly.
pub fn inner_at<'a>(
    inner: &'a [InnerComponent],
    path: &[ObjectName],
) -> Option<&'a InnerComponent> {
    let (first, rest) = path.split_first()?;
    let c = inner.iter().find(|c| &c.name == first)?;
    if rest.is_empty() {
        Some(c)
    } else {
        inner_at(c.sub.as_deref()?, rest)
    }
}

/// Which of `component`'s bodies `item` is, by their order in its mesh: a
/// sub-assembly's parts lie in it one after another, as they are listed. So the
/// app can light one part of a mesh it holds whole. `None`: it is no longer
/// there.
pub fn item_bodies(component: &Component, item: &HiddenItem) -> Option<std::ops::Range<usize>> {
    let mut start = 0;
    let mut list = component.sub.as_deref();
    let mut own = component.own_bodies.as_slice();
    let mut len = None;
    for name in &item.path {
        let here = list?;
        let at = here.iter().position(|c| &c.name == name)?;
        start += bodies_in(&here[..at]);
        let found = &here[at];
        len = Some(match &found.sub {
            Some(sub) => bodies_in(sub),
            None => found.bodies as usize,
        });
        list = found.sub.as_deref();
        own = &found.own_bodies;
    }
    match &item.body {
        Some(body) => {
            let i = own.iter().position(|b| &b.name == body)?;
            Some(start + i..start + i + 1)
        }
        None => Some(start..start + len?),
    }
}

/// The way to the part inside `component` whose body is the `index`th of the
/// component's mesh ([`HiddenItem::path`]'s): the inverse of [`item_bodies`],
/// for what a click on the mesh landed on. Empty for a part's component;
/// `None` past its last body.
pub fn item_of_body(component: &Component, index: usize) -> Option<Vec<ObjectName>> {
    match component.sub.as_deref() {
        Some(inner) => item_in(inner, index),
        None => Some(vec![]),
    }
}

/// [`item_of_body`] of a sub-assembly holding `inner`.
pub fn item_in(inner: &[InnerComponent], index: usize) -> Option<Vec<ObjectName>> {
    let mut list = inner;
    let mut path = vec![];
    let mut i = index;
    'down: loop {
        for c in list {
            let n = c.body_count();
            if i < n {
                path.push(c.name.clone());
                match &c.sub {
                    Some(sub) => {
                        list = sub;
                        continue 'down;
                    }
                    None => return Some(path),
                }
            }
            i -= n;
        }
        return None;
    }
}

/// Where something inside `component` sits in the assembly holding it: the
/// component's placement, then each placement down `path` (as
/// [`HiddenItem::path`] goes). `None`: it is no longer there.
pub fn inner_placement(component: &Component, path: &[ObjectName]) -> Option<Placement> {
    let mut at = component.placement;
    let mut list = component.sub.as_deref();
    for name in path {
        let c = list?.iter().find(|c| &c.name == name)?;
        at = at.then(&c.placement);
        list = c.sub.as_deref();
    }
    Some(at)
}

/// How many bodies `component`'s mesh lists for what is in it, a
/// sub-assembly's: what [`item_bodies`] and [`item_of_body`] count by, which
/// a mesh read as it changed may not have.
pub fn listed_bodies(component: &Component) -> Option<usize> {
    component.sub.as_deref().map(bodies_in)
}

/// Everything `inner` uses, at any depth: `visit` hears each.
pub fn visit_inner(inner: &[InnerComponent], visit: &mut dyn FnMut(&InnerComponent)) {
    for c in inner {
        visit(c);
        if let Some(sub) = &c.sub {
            visit_inner(sub, visit);
        }
    }
}

impl Component {
    /// Not in the assembly as it is now: left out of the configuration
    /// showing, or suppressed. It is not drawn, solved,
    /// exported or counted, and its mates wait.
    pub fn out(&self) -> bool {
        self.left_out || self.suppressed
    }

    /// As the tree names it: `Pin<2>`.
    pub fn display_name(&self) -> String {
        format!("{}<{}>", self.label, self.instance)
    }

    /// Whether this component uses what `wanted` says, itself or anything
    /// inside it. `answers` says of a sub-assembly that it speaks for what
    /// is inside it (it is open in a tab of its own, and what it publishes
    /// has them), so nothing inside it is looked at.
    pub fn reaches(
        &self,
        wanted: &dyn Fn(&PartLink) -> bool,
        answers: &dyn Fn(&PartLink) -> bool,
    ) -> bool {
        wanted(&self.part)
            || (!answers(&self.part)
                && self
                    .sub
                    .as_deref()
                    .is_some_and(|s| inner_reaches(s, wanted, answers)))
    }

    /// Its mates leave it no way to move, whatever it is mated to moving with
    /// it: not said of one no mate is on, whose solve may
    /// still be on its way.
    pub fn held_by_mates(&self, a: &Assembly) -> bool {
        !self.fixed
            && self.dof == 0
            && a.mates.iter().any(|m| {
                !m.suppressed
                    && !m.left_out
                    && (m.first.component == self.name || m.second.component == self.name)
            })
    }

    /// The prefix: `(f)` fixed, `(-)` under-defined, `(+)`
    /// over-defined, none when fully defined.
    pub fn prefix(&self) -> &'static str {
        if self.fixed {
            "(f)"
        } else if self.over {
            "(+)"
        } else if self.dof > 0 {
            "(-)"
        } else {
            ""
        }
    }
}

/// The part file a component is an instance of.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartLink {
    /// The part's name (its file's).
    pub label: String,
    /// Its file, as the assembly last found it.
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// The part's lasting identity, so a part that moved is found.
    #[serde(default)]
    pub uid: Option<String>,
    /// Not found: the component keeps its place but is not drawn, and its
    /// mates wait until the part is located.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
    /// Which of the part's configurations this use is;
    /// none: the part's default, whichever that is now. One the part no
    /// longer has reads as its default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<ConfigurationId>,
    /// An algorithmic part's use: the values this use
    /// sets of the script's arguments, each regular, those at their default
    /// left out, so one set is one key; empty: the script's defaults.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub arguments: BTreeMap<String, serde_json::Value>,
    /// It is kept in the file of the assembly that uses it and has none of
    /// its own (a virtual part or sub-assembly): `path` is
    /// where it lies while that assembly is open ([`kept_inside`]). Read off
    /// `path` as `missing` is found, never kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inside: bool,
    /// A sub-assembly this use of which is flexible: the component that use
    /// is, a pattern's copies naming their seed. Its insides lie as that use has
    /// them, so it is held, drawn and measured apart from the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flexible: Option<ObjectName>,
}

/// The extension of the folder an open assembly's own parts lie in.
pub const INSIDE_FOLDER: &str = "inside-assembly";

/// Whether the file at `path` is one an open assembly keeps in its own file: it lies in a folder the engine made for that assembly
/// alone, which goes when the assembly closes.
pub fn kept_inside(path: &std::path::Path) -> bool {
    path.parent()
        .and_then(|p| p.extension())
        .is_some_and(|x| x == INSIDE_FOLDER)
}

impl PartLink {
    /// The same part: by uid when both have one, else by file.
    pub fn same(&self, other: &PartLink) -> bool {
        match (&self.uid, &other.uid) {
            (Some(a), Some(b)) => a == b,
            _ => self.path.is_some() && self.path == other.path,
        }
    }

    /// A key for things kept per part as it is used (its mesh): the file,
    /// else the uid, else the name, and the configuration where one is
    /// named. The file first: versions of one part are copies of one
    /// document and share its uid (the PDM's, in their own folders). A flexible
    /// use's is its own.
    pub fn key(&self) -> String {
        match &self.flexible {
            Some(used) => format!("{}#~{used}", self.shared_key()),
            None => self.shared_key(),
        }
    }

    /// [`PartLink::key`] of what is used, flexible or not: what is read, and
    /// counted, as one thing.
    pub fn shared_key(&self) -> String {
        let part = self.part_key();
        let part = match self.configuration {
            Some(c) => format!("{part}#{}", c.0),
            None => part,
        };
        // an algorithmic part's set: a mesh, a BOM's line and where-used
        // are per set
        if self.arguments.is_empty() {
            part
        } else {
            format!("{part}#a{}", crate::algo::key(&self.arguments))
        }
    }

    /// [`PartLink::key`] of the part whatever configuration of it is used.
    pub fn part_key(&self) -> String {
        self.path
            .as_ref()
            .map(|p| p.display().to_string())
            .or_else(|| self.uid.clone())
            .unwrap_or_else(|| self.label.clone())
    }
}

/// The standard mates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MateKind {
    Coincident,
    Parallel,
    Perpendicular,
    Tangent,
    Concentric,
    Lock,
    Distance,
    Angle,
}

impl MateKind {
    /// In the order Mate panel lists them.
    pub const ALL: [MateKind; 8] = [
        MateKind::Coincident,
        MateKind::Parallel,
        MateKind::Perpendicular,
        MateKind::Tangent,
        MateKind::Concentric,
        MateKind::Lock,
        MateKind::Distance,
        MateKind::Angle,
    ];

    /// Its name in the language showing. [`display_name`](Self::display_name)
    /// is the base of the names an assembly keeps.
    pub fn shown(self) -> &'static str {
        match self {
            MateKind::Coincident => words::COINCIDENT,
            MateKind::Parallel => words::PARALLEL,
            MateKind::Perpendicular => words::PERPENDICULAR,
            MateKind::Tangent => words::TANGENT,
            MateKind::Concentric => words::CONCENTRIC,
            MateKind::Lock => words::LOCK,
            MateKind::Distance => words::DISTANCE,
            MateKind::Angle => words::ANGLE,
        }
        .text()
    }

    pub fn display_name(self) -> &'static str {
        match self {
            MateKind::Coincident => "Coincident",
            MateKind::Parallel => "Parallel",
            MateKind::Perpendicular => "Perpendicular",
            MateKind::Tangent => "Tangent",
            MateKind::Concentric => "Concentric",
            MateKind::Lock => "Lock",
            MateKind::Distance => "Distance",
            MateKind::Angle => "Angle",
        }
    }

    /// Takes a value: a distance (mm) or an angle (degrees).
    pub fn has_value(self) -> bool {
        matches!(self, MateKind::Distance | MateKind::Angle)
    }

    /// Has Aligned and Anti-Aligned.
    pub fn has_alignment(self) -> bool {
        !matches!(self, MateKind::Lock | MateKind::Perpendicular)
    }
}

/// Which way the two entities' normals or axes point (Mate
/// alignment).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MateAlign {
    /// The same way.
    Aligned,
    /// Opposite ways: two faces against each other.
    #[default]
    AntiAligned,
}

impl MateAlign {
    pub fn flipped(self) -> Self {
        match self {
            MateAlign::Aligned => MateAlign::AntiAligned,
            MateAlign::AntiAligned => MateAlign::Aligned,
        }
    }

    /// It in the language showing.
    pub fn shown(self) -> &'static str {
        match self {
            MateAlign::Aligned => words::ALIGNED.text(),
            MateAlign::AntiAligned => words::ANTI_ALIGNED.text(),
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            MateAlign::Aligned => "Aligned",
            MateAlign::AntiAligned => "Anti-Aligned",
        }
    }
}

/// A component's reference geometry, or the assembly's own: the
/// standard planes, the origin's axes and the origin. A
/// part's are its standard planes (`OriginPlane`, Front the XZ plane
/// facing -Y), its X, Y and Z axes and its origin, in its own frame; the
/// assembly's are the same in the assembly's frame. Centring a symmetric
/// part (its Front Plane on the assembly's) or putting the first one's
/// origin on the assembly's mates them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Datum {
    FrontPlane,
    TopPlane,
    RightPlane,
    XAxis,
    YAxis,
    ZAxis,
    Origin,
}

impl Datum {
    /// In the order the tree lists them: the planes, the origin, then its
    /// axes (under the origin).
    pub const ALL: [Datum; 7] = [
        Datum::FrontPlane,
        Datum::TopPlane,
        Datum::RightPlane,
        Datum::Origin,
        Datum::XAxis,
        Datum::YAxis,
        Datum::ZAxis,
    ];

    /// Its name as it is kept, sent and answered to a script: English in every
    /// language. Drawn by [`shown_name`](Self::shown_name).
    pub fn kept_name(self) -> &'static str {
        match self {
            Datum::FrontPlane => "Front Plane",
            Datum::TopPlane => "Top Plane",
            Datum::RightPlane => "Right Plane",
            Datum::XAxis => "X Axis",
            Datum::YAxis => "Y Axis",
            Datum::ZAxis => "Z Axis",
            Datum::Origin => "Origin",
        }
    }

    /// Its name in the language showing, to be drawn; `kept_name` is what
    /// is kept, sent and answered to a script.
    pub fn shown_name(self) -> String {
        use crate::document::{OriginPlane, shown_axis};
        match self {
            Datum::FrontPlane => OriginPlane::Front.shown_name().to_owned(),
            Datum::TopPlane => OriginPlane::Top.shown_name().to_owned(),
            Datum::RightPlane => OriginPlane::Right.shown_name().to_owned(),
            Datum::XAxis => shown_axis("X"),
            Datum::YAxis => shown_axis("Y"),
            Datum::ZAxis => shown_axis("Z"),
            Datum::Origin => cad_words::core::document::ORIGIN.text().to_owned(),
        }
    }

    pub fn is_axis(self) -> bool {
        matches!(self, Datum::XAxis | Datum::YAxis | Datum::ZAxis)
    }

    /// The standard plane it is, if it is one.
    pub fn plane(self) -> Option<crate::document::OriginPlane> {
        use crate::document::OriginPlane;
        match self {
            Datum::FrontPlane => Some(OriginPlane::Front),
            Datum::TopPlane => Some(OriginPlane::Top),
            Datum::RightPlane => Some(OriginPlane::Right),
            _ => None,
        }
    }

    /// What it is as mates take it, in its owner's own frame: the planes
    /// through the origin with a part's standard planes' normals, the axes
    /// through it, the origin.
    pub fn entity(self) -> Entity {
        let origin = DVec3::ZERO;
        let line = |direction| Entity::Line { origin, direction };
        match self {
            Datum::XAxis => line(DVec3::X),
            Datum::YAxis => line(DVec3::Y),
            Datum::ZAxis => line(DVec3::Z),
            Datum::Origin => Entity::Point { at: origin },
            plane => {
                let frame = plane.plane().map(|p| p.frame()).unwrap_or_default();
                Entity::Plane {
                    origin,
                    normal: DVec3::from_array(frame[3]),
                }
            }
        }
    }

    /// As a selection names it in the assembly: the element of a
    /// selection item whose object is its owner (`@front_plane`), never an
    /// engine's element name.
    pub fn token(self) -> String {
        format!("@{}", self.key())
    }

    fn key(self) -> &'static str {
        match self {
            Datum::FrontPlane => "front_plane",
            Datum::TopPlane => "top_plane",
            Datum::RightPlane => "right_plane",
            Datum::XAxis => "x_axis",
            Datum::YAxis => "y_axis",
            Datum::ZAxis => "z_axis",
            Datum::Origin => "origin",
        }
    }

    /// The datum a selection's element names (`Datum::token`).
    pub fn from_token(element: &str) -> Option<Datum> {
        let key = element.strip_prefix('@')?;
        Datum::ALL.into_iter().find(|d| d.key() == key)
    }
}

/// One side of a mate: an element of a component (`Face6`), one of its
/// planes, axes or its origin (`datum`, the element empty; its owner may
/// be the assembly itself), or the component itself (neither: Lock).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MateRef {
    pub component: ObjectName,
    #[serde(default)]
    pub element: ElementName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datum: Option<Datum>,
}

impl MateRef {
    pub fn new(component: impl Into<String>, element: impl Into<String>) -> Self {
        Self {
            component: ObjectName::new(component),
            element: ElementName(element.into()),
            datum: None,
        }
    }

    /// `datum` of `owner` (a component, or the assembly itself).
    pub fn datum(owner: impl Into<String>, datum: Datum) -> Self {
        Self {
            component: ObjectName::new(owner),
            element: ElementName::default(),
            datum: Some(datum),
        }
    }

    /// What a pick names: an element of `object`, a datum by its token
    /// (`Datum::token`), or `object` whole.
    pub fn from_pick(object: &ObjectName, element: Option<&str>) -> Self {
        match element.and_then(Datum::from_token) {
            Some(d) => Self::datum(object.as_str(), d),
            None => Self::new(object.as_str(), element.unwrap_or_default()),
        }
    }

    /// The component itself (Lock): neither an element nor a datum.
    pub fn whole(&self) -> bool {
        self.element.0.is_empty() && self.datum.is_none()
    }

    /// As a selection names it: the element, or the datum's token.
    pub fn pick_element(&self) -> Option<ElementName> {
        match self.datum {
            Some(d) => Some(ElementName(d.token())),
            None if self.element.0.is_empty() => None,
            None => Some(self.element.clone()),
        }
    }
}

/// A mate in the tree's Mates folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mate {
    pub name: ObjectName,
    /// `Coincident1`, or what the user named it.
    pub label: String,
    pub kind: MateKind,
    pub first: MateRef,
    pub second: MateRef,
    #[serde(default)]
    pub align: MateAlign,
    /// Distance (mm) or angle (degrees).
    #[serde(default)]
    pub value: Option<f64>,
    /// The distance taken the other way (Flip dimension).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    /// How far a Distance or an Angle may go. With these it is not held at
    /// `value`, which is then what it is now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<Limits>,
    /// An origin on an origin, Coincident, with each one's X, Y and Z axes
    /// lined up with the other's too: the two frames one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub align_axes: bool,
    /// The value as typed when it names variables (`=gap*2`): bound to
    /// them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expression: Option<String>,
    #[serde(default)]
    pub suppressed: bool,
    /// Left out of the assembly's configuration showing, itself or with a
    /// component it mates: `suppressed` here only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left_out: bool,
    #[serde(default)]
    pub status: MateStatus,
}

/// How far a Distance (mm) or an Angle (degrees) may go, each end alone if the
/// other is left open.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub least: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<f64>,
    /// What an angle turns about, where its two components can only turn one
    /// way about each other. With it an angle has a sign, so a lid shut at 0°
    /// stops there; without it an angle is read as 0° to 180° either way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<Turning>,
    /// The ends as typed when they name variables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub least_expression: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most_expression: Option<String>,
}

/// An axis in the first component's frame.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Turning {
    pub point: [f64; 3],
    pub direction: [f64; 3],
}

/// Why two limits are none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitsError {
    /// Neither end is given.
    Open,
    /// The least is not below the most.
    Crossed,
    /// More than a full turn apart, or an end past one.
    PastATurn,
}

impl LimitsError {
    pub fn text(self) -> cad_words::Text {
        match self {
            LimitsError::Open => words::ENTER_A_MINIMUM_A_MAXIMUM_OR.into(),
            LimitsError::Crossed => words::THE_MINIMUM_MUST_BE_SMALLER.into(),
            LimitsError::PastATurn => words::ANGLE_LIMITS_ARE_WITHIN_ONE_TURN.into(),
        }
    }
}

impl Limits {
    /// Whether these can hold a mate of `kind`.
    pub fn check(&self, kind: MateKind) -> Result<(), LimitsError> {
        if self.least.is_none() && self.most.is_none() {
            return Err(LimitsError::Open);
        }
        if let (Some(l), Some(m)) = (self.least, self.most) {
            if l >= m {
                return Err(LimitsError::Crossed);
            }
            if kind == MateKind::Angle && m - l > 360.0 {
                return Err(LimitsError::PastATurn);
            }
        }
        let far = |v: Option<f64>| v.is_some_and(|v| v.abs() > 360.0);
        if kind == MateKind::Angle && (far(self.least) || far(self.most)) {
            return Err(LimitsError::PastATurn);
        }
        Ok(())
    }

    /// `value`, or the end it is past.
    pub fn nearest(&self, value: f64) -> f64 {
        match (self.least, self.most) {
            (Some(l), _) if value < l => l,
            (_, Some(m)) if value > m => m,
            _ => value,
        }
    }

    /// Whether `value` is between them.
    pub fn hold(&self, value: f64) -> bool {
        self.least.is_none_or(|l| value >= l - PAST) && self.most.is_none_or(|m| value <= m + PAST)
    }
}

/// How a mate stands after the solve.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MateStatus {
    #[default]
    Ok,
    /// Holds what other mates already hold (it adds nothing; met).
    Redundant,
    /// Cannot be met with the others: the assembly is over-defined.
    Conflicting,
    /// What it mates is gone (a part edited, a part missing). Its message
    /// is sent by id, so the app shows it in its language.
    Broken {
        #[serde(with = "cad_words::wire")]
        message: cad_words::Text,
    },
}

/// The assembly's verdict, for the status bar ("Under
/// Defined", "Fully Defined", "Over Defined").
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Definition {
    #[default]
    Empty,
    Fully,
    /// Degrees of freedom left in all.
    Under {
        dof: u32,
    },
    /// The mates that conflict.
    Over {
        mates: Vec<ObjectName>,
    },
    /// The engine could not solve, in the app's words.
    Failed {
        message: String,
    },
}

impl Definition {
    pub fn display_name(&self) -> String {
        match self {
            Definition::Empty => words::EMPTY.text().into(),
            Definition::Fully => words::FULLY_DEFINED.text().into(),
            Definition::Under { .. } => words::UNDER_DEFINED.text().into(),
            Definition::Over { .. } => words::OVER_DEFINED.text().into(),
            Definition::Failed { .. } => words::NOT_SOLVED.text().into(),
        }
    }
}

// ---------------------------------------------------------------- geometry

/// The cone a tapered face is on, in its component's own frame: what seats a
/// countersunk screw in its countersink.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cone {
    pub apex: DVec3,
    /// From the apex along the axis, the way it widens.
    pub opens: DVec3,
    /// From its axis to its side, radians.
    pub half_angle: f64,
    /// The material is outside it (a countersink), not inside (a screw's head).
    pub hollow: bool,
}

impl Cone {
    /// Where its axis is when it is `radius` from its side: the centre of a
    /// round edge that lies on it.
    fn at_radius(&self, radius: f64) -> DVec3 {
        self.apex + self.opens * (radius / self.half_angle.tan())
    }
}

/// How far two cones' half angles may differ and one still sit in the other,
/// radians: 3 micrometres on an M3's head.
const SAME_TAPER: f64 = 1e-3;

/// What a picked element is, in its component's own frame, as mates need
/// it: a plane, a line or axis, a point, a round face or edge, a sphere,
/// or the component itself.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "form", rename_all = "snake_case")]
pub enum Entity {
    Plane {
        origin: DVec3,
        normal: DVec3,
    },
    /// A straight edge, or an axis.
    Line {
        origin: DVec3,
        direction: DVec3,
    },
    Point {
        at: DVec3,
    },
    /// A cylindrical face: a point on its axis, the axis, the radius.
    Cylinder {
        origin: DVec3,
        axis: DVec3,
        radius: f64,
    },
    /// A face round about an axis at no one radius, a taper's or a ring's: a
    /// point on the axis beside the face, and the axis.
    Turned {
        origin: DVec3,
        axis: DVec3,
        /// A taper's; none for a ring's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cone: Option<Cone>,
    },
    /// A circular edge or arc: its centre, its plane's normal, its radius.
    Circle {
        centre: DVec3,
        normal: DVec3,
        radius: f64,
    },
    Sphere {
        centre: DVec3,
        radius: f64,
    },
    /// The component itself (Lock).
    Whole,
}

/// The broad class two entities are matched by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Plane,
    Line,
    Point,
    Cylinder,
    Turned,
    Circle,
    Sphere,
    Whole,
}

impl Entity {
    fn class(&self) -> Class {
        match self {
            Entity::Plane { .. } => Class::Plane,
            Entity::Line { .. } => Class::Line,
            Entity::Point { .. } => Class::Point,
            Entity::Cylinder { .. } => Class::Cylinder,
            Entity::Turned { .. } => Class::Turned,
            Entity::Circle { .. } => Class::Circle,
            Entity::Sphere { .. } => Class::Sphere,
            Entity::Whole => Class::Whole,
        }
    }

    /// A plane's normal, a line's direction, a round thing's axis.
    pub fn direction(&self) -> Option<DVec3> {
        match *self {
            Entity::Plane { normal, .. } => Some(normal),
            Entity::Line { direction, .. } => Some(direction),
            Entity::Cylinder { axis, .. } | Entity::Turned { axis, .. } => Some(axis),
            Entity::Circle { normal, .. } => Some(normal),
            _ => None,
        }
    }

    /// A point on it: a plane's, a line's or an axis's point, a centre.
    pub fn origin(&self) -> Option<DVec3> {
        match *self {
            Entity::Plane { origin, .. } => Some(origin),
            Entity::Line { origin, .. } => Some(origin),
            Entity::Point { at } => Some(at),
            Entity::Cylinder { origin, .. } | Entity::Turned { origin, .. } => Some(origin),
            Entity::Circle { centre, .. } => Some(centre),
            Entity::Sphere { centre, .. } => Some(centre),
            Entity::Whole => None,
        }
    }

    pub fn radius(&self) -> f64 {
        match *self {
            Entity::Cylinder { radius, .. }
            | Entity::Circle { radius, .. }
            | Entity::Sphere { radius, .. } => radius,
            _ => 0.0,
        }
    }

    /// Placed in the assembly.
    pub fn placed(&self, p: &Placement) -> Entity {
        match *self {
            Entity::Plane { origin, normal } => Entity::Plane {
                origin: p.point(origin),
                normal: p.vector(normal),
            },
            Entity::Line { origin, direction } => Entity::Line {
                origin: p.point(origin),
                direction: p.vector(direction),
            },
            Entity::Point { at } => Entity::Point { at: p.point(at) },
            Entity::Cylinder {
                origin,
                axis,
                radius,
            } => Entity::Cylinder {
                origin: p.point(origin),
                axis: p.vector(axis),
                radius,
            },
            Entity::Turned { origin, axis, cone } => Entity::Turned {
                origin: p.point(origin),
                axis: p.vector(axis),
                cone: cone.map(|c| Cone {
                    apex: p.point(c.apex),
                    opens: p.vector(c.opens),
                    ..c
                }),
            },
            Entity::Circle {
                centre,
                normal,
                radius,
            } => Entity::Circle {
                centre: p.point(centre),
                normal: p.vector(normal),
                radius,
            },
            Entity::Sphere { centre, radius } => Entity::Sphere {
                centre: p.point(centre),
                radius,
            },
            Entity::Whole => Entity::Whole,
        }
    }
}

/// The cones of two tapered faces where one sits in the other: of one angle,
/// one hollow and the other solid.
fn seat(a: &Entity, b: &Entity) -> Option<(Cone, Cone)> {
    match (a, b) {
        (Entity::Turned { cone: Some(x), .. }, Entity::Turned { cone: Some(y), .. })
            if x.hollow != y.hollow && (x.half_angle - y.half_angle).abs() < SAME_TAPER =>
        {
            Some((*x, *y))
        }
        _ => None,
    }
}

/// The cone of a tapered face, where one of the two is one and the other a
/// round edge: the edge lies on it where it is as wide.
fn edge_on_taper(a: &Entity, b: &Entity) -> Option<Cone> {
    match (a, b) {
        (Entity::Circle { .. }, Entity::Turned { cone, .. })
        | (Entity::Turned { cone, .. }, Entity::Circle { .. }) => *cone,
        _ => None,
    }
}

/// The mates two entities can take, the usual first choice first: two
/// flat faces
/// Coincident, a flat and a round face Tangent, two round faces or edges
/// Concentric, a taper in the taper it fits Coincident, two whole components
/// Lock. Empty: they cannot be mated.
pub fn suggest(a: &Entity, b: &Entity) -> Vec<MateKind> {
    use Class::*;
    use MateKind::*;
    let (x, y) = (a.class(), b.class());
    let pair = |p: Class, q: Class| (x == p && y == q) || (x == q && y == p);
    if x == Whole || y == Whole {
        return vec![Lock];
    }
    let mut out = if pair(Plane, Plane) {
        vec![Coincident, Parallel, Perpendicular, Distance, Angle]
    } else if pair(Plane, Line) {
        vec![Coincident, Parallel, Perpendicular, Distance]
    } else if pair(Plane, Point) || pair(Line, Point) || pair(Point, Point) {
        vec![Coincident, Distance]
    } else if pair(Plane, Cylinder) {
        vec![Tangent, Distance, Parallel, Perpendicular]
    } else if pair(Plane, Sphere) {
        vec![Tangent, Distance]
    } else if pair(Plane, Circle) {
        vec![Coincident, Parallel, Perpendicular, Distance]
    } else if pair(Line, Line) {
        vec![Coincident, Parallel, Perpendicular, Distance, Angle]
    } else if pair(Line, Cylinder) || pair(Line, Circle) {
        vec![Concentric, Parallel, Perpendicular]
    } else if pair(Cylinder, Cylinder) {
        vec![Concentric, Tangent, Parallel, Perpendicular, Distance]
    } else if pair(Cylinder, Circle) {
        vec![Concentric, Parallel, Perpendicular]
    } else if seat(a, b).is_some() {
        vec![Coincident, Concentric, Parallel, Perpendicular]
    } else if edge_on_taper(a, b).is_some() {
        vec![Concentric, Coincident, Parallel, Perpendicular]
    } else if x == Turned && matches!(y, Line | Cylinder | Turned | Circle)
        || y == Turned && matches!(x, Line | Cylinder | Circle)
    {
        vec![Concentric, Parallel, Perpendicular]
    } else if pair(Turned, Plane) {
        vec![Perpendicular, Parallel]
    } else if pair(Turned, Point) || pair(Turned, Sphere) || pair(Line, Sphere) {
        vec![Concentric]
    } else if pair(Circle, Circle) {
        vec![Concentric, Coincident, Parallel, Perpendicular]
    } else if pair(Sphere, Sphere) {
        vec![Concentric, Tangent, Distance]
    } else if pair(Cylinder, Sphere) {
        vec![Tangent, Concentric, Distance]
    } else if pair(Point, Cylinder) {
        vec![Coincident, Concentric, Distance]
    } else if pair(Point, Sphere) {
        vec![Coincident, Distance]
    } else if pair(Point, Circle) || pair(Sphere, Circle) {
        vec![Concentric]
    } else {
        Vec::new()
    };
    // any two components can be locked together
    out.push(Lock);
    out
}

/// Whether Aligned and Anti-Aligned say anything of `kind` between `a` and
/// `b`: whether one of its equations holds a direction the way they say. A
/// flat face on a straight edge is met either way up, and an angle says by
/// its value which way round it is.
pub fn aligns(kind: MateKind, a: &Entity, b: &Entity) -> bool {
    let params = MateParams {
        // neither end of an angle, which is held as a direction is
        value: 45.0,
        align: Some(MateAlign::Aligned),
        ..Default::default()
    };
    kind.has_alignment()
        // a taper sits in another one way round alone
        && !(kind == MateKind::Coincident && seat(a, b).is_some())
        && equations(kind, a, b, &params)
            .is_ok_and(|e| e.iter().any(|e| matches!(e, Equation::Along { .. })))
}

/// Which way two entities' directions point now: aligned when they point
/// the same way (or have none to compare).
pub fn alignment_now(a: &Entity, b: &Entity) -> MateAlign {
    match (a.direction(), b.direction()) {
        (Some(p), Some(q)) if p.dot(q) < -1e-9 => MateAlign::AntiAligned,
        _ => MateAlign::Aligned,
    }
}

/// Whether a new mate's component is to be turned over before it is solved,
/// `a` and `b` placed as they are now: their directions point the other way
/// from what is asked, which a solve from exactly opposite has no slope to
/// leave.
pub fn starts_turned(kind: MateKind, a: &Entity, b: &Entity, want: MateAlign) -> bool {
    match seat(a, b) {
        Some((x, y)) if kind == MateKind::Coincident => x.opens.dot(y.opens) < -1e-9,
        _ => aligns(kind, a, b) && alignment_now(a, b) != want,
    }
}

/// Whether a distance or tangency between `a` and `b` (placed in the
/// assembly, as they are now) keeps the side they are on with `flip`: so a
/// new mate holds them where they are rather than across.
pub fn flip_keeps_side(kind: MateKind, a: &Entity, b: &Entity, value: f64) -> bool {
    if !matches!(kind, MateKind::Distance | MateKind::Tangent) {
        return false;
    }
    let miss = |flip: bool| {
        let params = MateParams {
            value,
            flip,
            ..Default::default()
        };
        equations(kind, a, b, &params)
            .map(|equations| {
                Constraint {
                    first: 0,
                    second: 1,
                    equations,
                    ..Default::default()
                }
                .residual(&[Placement::IDENTITY, Placement::IDENTITY])
                .iter()
                .map(|r| r * r)
                .sum::<f64>()
            })
            .unwrap_or(f64::MAX)
    };
    miss(true) < miss(false)
}

// ---------------------------------------------------------------- equations

/// Which component of a mate a point or direction is fixed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    First,
    Second,
}

/// A point fixed in one side's component.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub side: Side,
    pub local: DVec3,
}

/// A direction fixed in one side's component, with two directions square
/// to it (also fixed in it), so the equations are smooth in the placement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dir {
    pub side: Side,
    pub local: DVec3,
    pub u: DVec3,
    pub v: DVec3,
}

impl Dir {
    pub fn new(side: Side, local: DVec3) -> Self {
        let d = local.normalize_or_zero();
        let (u, v) = d.any_orthonormal_pair();
        Self {
            side,
            local: d,
            u,
            v,
        }
    }
}

/// One of the equations a mate holds, each one or more rows that are zero
/// when it is met.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Equation {
    /// Two points the same (3 rows).
    Coincide { a: Pt, b: Pt },
    /// `p` at `offset` along the plane's normal (1).
    OnPlane {
        p: Pt,
        origin: Pt,
        normal: Dir,
        offset: f64,
    },
    /// `p` on the line (2).
    OnLine { p: Pt, origin: Pt, direction: Dir },
    /// `p` at `distance` (> 0) from the line (1).
    FromLine {
        p: Pt,
        origin: Pt,
        direction: Dir,
        distance: f64,
    },
    /// Two points `distance` (> 0) apart (1).
    Apart { a: Pt, b: Pt, distance: f64 },
    /// Two directions parallel, either way (2).
    Parallel { a: Dir, b: Dir },
    /// Two directions parallel the way a mate's alignment says: the same way
    /// (`same`), or opposite (2). [`Equation::Parallel`]'s rows where they point
    /// within a right angle of that way, so a solve and the analysis read it as
    /// they read that; past it, rows that grow on to the wrong way round (twice
    /// as far as a right angle there), so no solve ever settles on it and no drag
    /// flips a mate over (Coincident mates flipped between Aligned and
    /// Anti-Aligned as other parts moved, Parallel being met either way).
    Along { a: Dir, b: Dir, same: bool },
    /// Two directions square (1).
    Square { a: Dir, b: Dir },
    /// The cosine of the angle between two directions (1).
    Cosine { a: Dir, b: Dir, cos: f64 },
    /// `b` turned `angle` (radians) from `a` about `axis`, the way the axis says
    /// (1). Unlike [`Equation::Cosine`] it tells one side of `a` from the other,
    /// and its slope is as good at nought and a half turn as anywhere.
    Turned {
        a: Dir,
        b: Dir,
        axis: Dir,
        angle: f64,
    },
    /// The second component where it is relative to the first (6).
    Lock { relative: Placement },
}

/// The turn from `a` to `b` about `n`, radians, each taken square to it.
fn turn_about(a: DVec3, b: DVec3, n: DVec3) -> f64 {
    let s = n.dot(a.cross(b));
    let c = a.dot(b) - a.dot(n) * b.dot(n);
    s.atan2(c)
}

/// An angle (radians) brought within half a turn of nought.
fn half_turn(x: f64) -> f64 {
    x - std::f64::consts::TAU * (x / std::f64::consts::TAU).round()
}

/// A row's slope over the two components' twists: how it changes with the
/// first's turn and move, then the second's.
type Slope = [DVec3; 4];

/// `coeff` dotted with a point on `side`, `r` from its component's origin:
/// (w × r + v) · coeff = w · (r × coeff) + v · coeff.
fn on_point(s: &mut Slope, side: Side, r: DVec3, coeff: DVec3) {
    let k = if side == Side::First { 0 } else { 2 };
    s[k] += r.cross(coeff);
    s[k + 1] += coeff;
}

/// `coeff` dotted with a direction `d` on `side`: (w × d) · coeff = w · (d ×
/// coeff).
fn on_dir(s: &mut Slope, side: Side, d: DVec3, coeff: DVec3) {
    let k = if side == Side::First { 0 } else { 2 };
    s[k] += d.cross(coeff);
}

/// How far an Along is from being met while its direction points the wrong
/// way (more than a quarter turn off, `c` the cosine below nought, `n` the
/// sine): 1 at the quarter turn, where the right half's sine leaves off,
/// growing with the angle past it to [`ALONG_WRONG_MOST`] the wrong way
/// exactly. By the angle, not by the sine (2 less it, as it was): the sine
/// has no slope at the quarter turn, so a solve started upside down came to
/// rest a quarter turn round, square to where its mate wanted it.
fn along_wrong(n: f64, c: f64) -> f64 {
    1.0 + (-c).atan2(n)
}

/// [`along_wrong`] the wrong way exactly.
const ALONG_WRONG_MOST: f64 = 1.0 + std::f64::consts::FRAC_PI_2;

impl Equation {
    /// Whether it holds which way its two sides face and nothing of where they
    /// are.
    fn is_direction(&self) -> bool {
        match self {
            Equation::Parallel { .. }
            | Equation::Along { .. }
            | Equation::Square { .. }
            | Equation::Cosine { .. }
            | Equation::Turned { .. } => true,
            Equation::Coincide { .. }
            | Equation::OnPlane { .. }
            | Equation::OnLine { .. }
            | Equation::FromLine { .. }
            | Equation::Apart { .. }
            | Equation::Lock { .. } => false,
        }
    }

    /// The points it holds, on either side.
    fn points(&self) -> Vec<Pt> {
        match self {
            Equation::Coincide { a, b } | Equation::Apart { a, b, .. } => vec![*a, *b],
            Equation::OnPlane { p, origin, .. }
            | Equation::OnLine { p, origin, .. }
            | Equation::FromLine { p, origin, .. } => vec![*p, *origin],
            Equation::Parallel { .. }
            | Equation::Along { .. }
            | Equation::Square { .. }
            | Equation::Cosine { .. }
            | Equation::Turned { .. }
            | Equation::Lock { .. } => vec![],
        }
    }

    pub fn rows(&self) -> usize {
        match self {
            Equation::Coincide { .. } => 3,
            Equation::OnLine { .. } | Equation::Parallel { .. } | Equation::Along { .. } => 2,
            Equation::Lock { .. } => 6,
            _ => 1,
        }
    }

    fn eval(&self, first: &Placement, second: &Placement, out: &mut Vec<f64>) {
        let place = |side: Side| if side == Side::First { first } else { second };
        let pt = |p: &Pt| place(p.side).point(p.local);
        let dir = |d: &Dir| place(d.side).vector(d.local);
        let du = |d: &Dir| place(d.side).vector(d.u);
        let dv = |d: &Dir| place(d.side).vector(d.v);
        match self {
            Equation::Coincide { a, b } => {
                let d = pt(a) - pt(b);
                out.extend_from_slice(&[d.x, d.y, d.z]);
            }
            Equation::OnPlane {
                p,
                origin,
                normal,
                offset,
            } => out.push((pt(p) - pt(origin)).dot(dir(normal)) - offset),
            Equation::OnLine {
                p,
                origin,
                direction,
            } => {
                let d = pt(p) - pt(origin);
                out.push(d.dot(du(direction)));
                out.push(d.dot(dv(direction)));
            }
            Equation::FromLine {
                p,
                origin,
                direction,
                distance,
            } => {
                let d = pt(p) - pt(origin);
                let (x, y) = (d.dot(du(direction)), d.dot(dv(direction)));
                out.push(x.hypot(y) - distance);
            }
            Equation::Apart { a, b, distance } => out.push(pt(a).distance(pt(b)) - distance),
            Equation::Parallel { a, b } => {
                let x = dir(a);
                out.push(x.dot(du(b)));
                out.push(x.dot(dv(b)));
            }
            Equation::Along { a, b, same } => {
                let s = if *same { 1.0 } else { -1.0 };
                let x = dir(a) * s;
                let g = [x.dot(du(b)), x.dot(dv(b))];
                let c = x.dot(dir(b));
                if c >= 0.0 {
                    out.extend_from_slice(&g);
                } else {
                    let n = g[0].hypot(g[1]);
                    // the wrong way exactly: as far as can be, and no way out
                    // that the slope shows (`stuck` turns it a little)
                    if n < 1e-12 {
                        out.extend_from_slice(&[ALONG_WRONG_MOST, 0.0]);
                    } else {
                        let k = along_wrong(n, c) / n;
                        out.extend_from_slice(&[g[0] * k, g[1] * k]);
                    }
                }
            }
            Equation::Square { a, b } => out.push(dir(a).dot(dir(b))),
            Equation::Cosine { a, b, cos } => out.push(dir(a).dot(dir(b)) - cos),
            Equation::Turned { a, b, axis, angle } => {
                out.push(half_turn(turn_about(dir(a), dir(b), dir(axis)) - angle));
            }
            Equation::Lock { relative } => {
                let want = first.then(relative);
                let d = second.translation() - want.translation();
                out.extend_from_slice(&[d.x, d.y, d.z]);
                // the small rotation taking `want` to `second`: twice the
                // quaternion's vector part (smooth through zero, where an
                // angle from acos is not)
                let q = second.rotation() * want.rotation().inverse();
                let e = q.xyz() * if q.w < 0.0 { -2.0 } else { 2.0 };
                out.extend_from_slice(&[e.x, e.y, e.z]);
            }
        }
    }

    /// Each row's exact slope over the two components' twists, in the order
    /// [`Equation::eval`] gives the rows: a twist turns a component about
    /// its own origin and moves it, so a point `r` from that origin changes
    /// by w × r + v and a direction `d` by w × d. Nothing here adds a far-off
    /// origin to a lever arm: what central differences lost to rounding
    /// there (1e-7, the size of [`RANK_TOL`]) counted as freedoms on long
    /// chains and kept assemblies metres across from converging.
    fn slopes(&self, first: &Placement, second: &Placement, out: &mut Vec<Slope>) {
        let place = |side: Side| if side == Side::First { first } else { second };
        let pt = |p: &Pt| place(p.side).point(p.local);
        let arm = |p: &Pt| place(p.side).vector(p.local);
        let dir = |d: &Dir| place(d.side).vector(d.local);
        let du = |d: &Dir| place(d.side).vector(d.u);
        let dv = |d: &Dir| place(d.side).vector(d.v);
        let zero = [DVec3::ZERO; 4];
        // `coeff` · (p - o)
        let across = |s: &mut Slope, p: &Pt, o: &Pt, coeff: DVec3| {
            on_point(s, p.side, arm(p), coeff);
            on_point(s, o.side, arm(o), -coeff);
        };
        match self {
            Equation::Coincide { a, b } => {
                for axis in [DVec3::X, DVec3::Y, DVec3::Z] {
                    let mut s = zero;
                    across(&mut s, a, b, axis);
                    out.push(s);
                }
            }
            Equation::OnPlane {
                p, origin, normal, ..
            } => {
                let mut s = zero;
                across(&mut s, p, origin, dir(normal));
                on_dir(&mut s, normal.side, dir(normal), pt(p) - pt(origin));
                out.push(s);
            }
            Equation::OnLine {
                p,
                origin,
                direction,
            } => {
                let d = pt(p) - pt(origin);
                for along in [du(direction), dv(direction)] {
                    let mut s = zero;
                    across(&mut s, p, origin, along);
                    on_dir(&mut s, direction.side, along, d);
                    out.push(s);
                }
            }
            Equation::FromLine {
                p,
                origin,
                direction,
                ..
            } => {
                let d = pt(p) - pt(origin);
                let (u, v) = (du(direction), dv(direction));
                let (x, y) = (d.dot(u), d.dot(v));
                let h = x.hypot(y);
                let mut s = zero;
                // on the line its slope has no direction: nought, as `stuck`
                // reads a row nothing moves
                if h > 1e-12 {
                    across(&mut s, p, origin, (u * x + v * y) / h);
                    on_dir(&mut s, direction.side, u, d * (x / h));
                    on_dir(&mut s, direction.side, v, d * (y / h));
                }
                out.push(s);
            }
            Equation::Apart { a, b, .. } => {
                let d = pt(a) - pt(b);
                let n = d.length();
                let mut s = zero;
                if n > 1e-12 {
                    across(&mut s, a, b, d / n);
                }
                out.push(s);
            }
            Equation::Parallel { a, b } => {
                let x = dir(a);
                for along in [du(b), dv(b)] {
                    let mut s = zero;
                    on_dir(&mut s, a.side, x, along);
                    on_dir(&mut s, b.side, along, x);
                    out.push(s);
                }
            }
            Equation::Along { a, b, same } => {
                let sign = if *same { 1.0 } else { -1.0 };
                let x = dir(a) * sign;
                // g's rows, as Parallel's, of x turned the way asked
                let slope_g = |along: DVec3| {
                    let mut s = zero;
                    on_dir(&mut s, a.side, x, along);
                    on_dir(&mut s, b.side, along, x);
                    s
                };
                let (u, v) = (du(b), dv(b));
                let rows = [slope_g(u), slope_g(v)];
                if x.dot(dir(b)) >= 0.0 {
                    out.extend_from_slice(&rows);
                    return;
                }
                let g = [x.dot(u), x.dot(v)];
                let n = g[0].hypot(g[1]);
                if n < 1e-12 {
                    out.extend_from_slice(&[zero, zero]);
                    return;
                }
                // r = g m/n, m = 1 + φ, φ = atan2(-c, n) (`along_wrong`):
                // dr = (m/n) dg + g (dφ/n - m dn/n²), dn = (g · dg)/n and,
                // the directions unit, dφ = c dn - n dc
                let y = dir(b);
                let c = x.dot(y);
                let mut dc = zero;
                on_dir(&mut dc, a.side, x, y);
                on_dir(&mut dc, b.side, y, x);
                let m = along_wrong(n, c);
                let k = m / n;
                let dn: [DVec3; 4] =
                    std::array::from_fn(|q| (rows[0][q] * g[0] + rows[1][q] * g[1]) / n);
                let dphi: [DVec3; 4] = std::array::from_fn(|q| dn[q] * c - dc[q] * n);
                let dk: [DVec3; 4] = std::array::from_fn(|q| dphi[q] / n - dn[q] * (m / (n * n)));
                for (i, row) in rows.iter().enumerate() {
                    out.push(std::array::from_fn(|q| row[q] * k + dk[q] * g[i]));
                }
            }
            Equation::Square { a, b } | Equation::Cosine { a, b, .. } => {
                let (x, y) = (dir(a), dir(b));
                let mut s = zero;
                on_dir(&mut s, a.side, x, y);
                on_dir(&mut s, b.side, y, x);
                out.push(s);
            }
            Equation::Turned { a, b, axis, .. } => {
                // atan2(s, c): (c ds - s dc) / (s² + c²)
                let (x, y, n) = (dir(a), dir(b), dir(axis));
                let (xn, yn) = (x.dot(n), y.dot(n));
                let sin = n.dot(x.cross(y));
                let cos = x.dot(y) - xn * yn;
                let size = (sin * sin + cos * cos).max(1e-24);
                let (ds, dc) = (cos / size, -sin / size);
                let mut s = zero;
                on_dir(&mut s, a.side, x, y.cross(n) * ds + (y - n * yn) * dc);
                on_dir(&mut s, b.side, y, n.cross(x) * ds + (x - n * xn) * dc);
                on_dir(
                    &mut s,
                    axis.side,
                    n,
                    x.cross(y) * ds - (x * yn + y * xn) * dc,
                );
                out.push(s);
            }
            Equation::Lock { relative } => {
                let want = first.then(relative);
                // second's origin less where the first holds it
                let lever = want.translation() - first.translation();
                for axis in [DVec3::X, DVec3::Y, DVec3::Z] {
                    let mut s = zero;
                    s[3] += axis;
                    s[0] -= lever.cross(axis);
                    s[1] -= axis;
                    out.push(s);
                }
                // q = q₂ q_w⁻¹, each turned on its left: δq = (w₂/2) q - q
                // (w₁/2), and e is twice q's vector part, signed
                let q = second.rotation() * want.rotation().inverse();
                let (sign, v, w) = if q.w < 0.0 {
                    (-1.0, q.xyz(), q.w)
                } else {
                    (1.0, q.xyz(), q.w)
                };
                for axis in [DVec3::X, DVec3::Y, DVec3::Z] {
                    // the row e · axis against w₂: (w q + w₂ × v) · axis
                    let mut s = zero;
                    s[2] = (axis * w + v.cross(axis)) * sign;
                    s[0] = -(axis * w - v.cross(axis)) * sign;
                    out.push(s);
                }
            }
        }
    }
}

/// What a mate needs that the entities do not say.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MateParams {
    /// Distance (mm) or angle (degrees).
    pub value: f64,
    /// The distance taken the other way.
    pub flip: bool,
    /// Lock: the second component's placement relative to the first's.
    pub relative: Placement,
    /// Which way the two directions point, held ([`Equation::Along`]); none:
    /// either way.
    pub align: Option<MateAlign>,
    /// Coincident origins with their axes lined up too ([`Mate::align_axes`]).
    pub align_axes: bool,
}

/// Why a mate cannot be made between two entities.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum MateError {
    #[error("{}", cad_words::core::assembly::kind_does_not_take_what(.kind, .what.clone()))]
    Unsupported {
        kind: &'static str,
        what: cad_words::Text,
    },
    #[error("{}", cad_words::core::assembly::A_DISTANCE_CANNOT_BE_NEGATIVE)]
    Negative,
    #[error("{}", cad_words::core::assembly::AN_ANGLE_IS_BETWEEN_0_AND)]
    BadAngle,
}

impl MateError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::Unsupported { kind, what } => {
                cad_words::core::assembly::kind_does_not_take_what(kind, what.clone())
            }
            Self::Negative => cad_words::core::assembly::A_DISTANCE_CANNOT_BE_NEGATIVE.into(),
            Self::BadAngle => cad_words::core::assembly::AN_ANGLE_IS_BETWEEN_0_AND.into(),
        }
    }
}

fn describe(e: &Entity) -> cad_words::Msg {
    match e.class() {
        Class::Plane => words::A_FLAT_FACE,
        Class::Line => words::A_STRAIGHT_EDGE,
        Class::Point => words::A_VERTEX,
        Class::Cylinder => words::A_ROUND_FACE,
        Class::Turned => words::A_TAPERED_FACE,
        Class::Circle => words::A_ROUND_EDGE,
        Class::Sphere => words::A_SPHERICAL_FACE,
        Class::Whole => words::A_COMPONENT,
    }
}

/// The equations mate `kind` holds between `a` (on the first component)
/// and `b` (on the second), in each component's own frame.
pub fn equations(
    kind: MateKind,
    a: &Entity,
    b: &Entity,
    params: &MateParams,
) -> Result<Vec<Equation>, MateError> {
    use Class::*;
    use Equation as E;
    use MateKind as K;
    let unsupported = || MateError::Unsupported {
        kind: kind.display_name(),
        what: words::a_and_b(describe(a), describe(b)),
    };
    if kind == K::Lock {
        return Ok(vec![E::Lock {
            relative: params.relative,
        }]);
    }
    // put the "reference" (plane, then axis) second, as the equations read
    let rank = |c: Class| match c {
        Point => 0,
        Sphere => 1,
        Line => 2,
        Circle => 3,
        Cylinder => 4,
        Turned => 5,
        Plane => 6,
        Whole => 7,
    };
    let (p, q, ps, qs) = if rank(a.class()) > rank(b.class()) {
        (b, a, Side::Second, Side::First)
    } else {
        (a, b, Side::First, Side::Second)
    };
    let pt = |side: Side, e: &Entity| Pt {
        side,
        local: e.origin().unwrap_or_default(),
    };
    let dir = |side: Side, e: &Entity| Dir::new(side, e.direction().unwrap_or(DVec3::Z));
    // two directions parallel: the way the mate's alignment says, else either
    let along = |a: Dir, b: Dir| match params.align {
        Some(align) => E::Along {
            a,
            b,
            same: align == MateAlign::Aligned,
        },
        None => E::Parallel { a, b },
    };
    let value = params.value;
    if kind == K::Distance && value < 0.0 {
        return Err(MateError::Negative);
    }
    let sign = if params.flip { -1.0 } else { 1.0 };
    let (pc, qc) = (p.class(), q.class());
    let both = |x: Class, y: Class| pc == x && qc == y;
    let eqs = match kind {
        K::Coincident | K::Distance => {
            let d = if kind == K::Distance { value } else { 0.0 };
            if both(Plane, Plane) || both(Circle, Plane) || both(Line, Plane) {
                let mut v = vec![E::OnPlane {
                    p: pt(ps, p),
                    origin: pt(qs, q),
                    normal: dir(qs, q),
                    offset: sign * d,
                }];
                if pc == Line {
                    v.push(E::Square {
                        a: dir(ps, p),
                        b: dir(qs, q),
                    });
                } else {
                    v.push(along(dir(ps, p), dir(qs, q)));
                }
                v
            } else if both(Point, Plane) {
                vec![E::OnPlane {
                    p: pt(ps, p),
                    origin: pt(qs, q),
                    normal: dir(qs, q),
                    offset: sign * d,
                }]
            } else if both(Sphere, Plane) {
                vec![E::OnPlane {
                    p: pt(ps, p),
                    origin: pt(qs, q),
                    normal: dir(qs, q),
                    offset: sign * (d + p.radius()),
                }]
            } else if both(Point, Point)
                && kind == K::Coincident
                && params.align_axes
                && p.origin() == Some(DVec3::ZERO)
                && q.origin() == Some(DVec3::ZERO)
            {
                // two origins, each frame's axes on the other's: the two
                // components' frames one, as a Lock holding them with nothing
                // between them
                vec![E::Lock {
                    relative: Placement::default(),
                }]
            } else if both(Point, Point) {
                if d > 0.0 {
                    vec![E::Apart {
                        a: pt(ps, p),
                        b: pt(qs, q),
                        distance: d,
                    }]
                } else {
                    vec![E::Coincide {
                        a: pt(ps, p),
                        b: pt(qs, q),
                    }]
                }
            } else if both(Point, Line) || both(Line, Line) {
                let mut v = Vec::new();
                if pc == Line {
                    v.push(along(dir(ps, p), dir(qs, q)));
                }
                v.push(if d > 0.0 {
                    E::FromLine {
                        p: pt(ps, p),
                        origin: pt(qs, q),
                        direction: dir(qs, q),
                        distance: d,
                    }
                } else {
                    E::OnLine {
                        p: pt(ps, p),
                        origin: pt(qs, q),
                        direction: dir(qs, q),
                    }
                });
                v
            } else if both(Circle, Circle) && kind == K::Coincident {
                vec![
                    E::Coincide {
                        a: pt(ps, p),
                        b: pt(qs, q),
                    },
                    along(dir(ps, p), dir(qs, q)),
                ]
            } else if let (K::Coincident, Some(cone)) = (kind, edge_on_taper(p, q)) {
                vec![
                    E::Coincide {
                        a: pt(ps, p),
                        b: Pt {
                            side: qs,
                            local: cone.at_radius(p.radius()),
                        },
                    },
                    along(dir(ps, p), dir(qs, q)),
                ]
            } else if let (K::Coincident, Some((x, y))) = (kind, seat(p, q)) {
                vec![
                    E::Coincide {
                        a: Pt {
                            side: ps,
                            local: x.apex,
                        },
                        b: Pt {
                            side: qs,
                            local: y.apex,
                        },
                    },
                    E::Along {
                        a: Dir::new(ps, x.opens),
                        b: Dir::new(qs, y.opens),
                        same: true,
                    },
                ]
            } else if both(Point, Cylinder) {
                vec![E::FromLine {
                    p: pt(ps, p),
                    origin: pt(qs, q),
                    direction: dir(qs, q),
                    distance: q.radius() + d,
                }]
            } else if both(Point, Sphere) || both(Sphere, Sphere) {
                vec![E::Apart {
                    a: pt(ps, p),
                    b: pt(qs, q),
                    distance: p.radius() + q.radius() + d,
                }]
            } else if both(Cylinder, Plane) {
                vec![
                    E::OnPlane {
                        p: pt(ps, p),
                        origin: pt(qs, q),
                        normal: dir(qs, q),
                        offset: sign * (d + p.radius()),
                    },
                    E::Square {
                        a: dir(ps, p),
                        b: dir(qs, q),
                    },
                ]
            } else if both(Cylinder, Cylinder) {
                vec![
                    along(dir(ps, p), dir(qs, q)),
                    E::FromLine {
                        p: pt(ps, p),
                        origin: pt(qs, q),
                        direction: dir(qs, q),
                        distance: p.radius() + q.radius() + d,
                    },
                ]
            } else if both(Sphere, Cylinder) {
                vec![E::FromLine {
                    p: pt(ps, p),
                    origin: pt(qs, q),
                    direction: dir(qs, q),
                    distance: p.radius() + q.radius() + d,
                }]
            } else {
                return Err(unsupported());
            }
        }
        K::Tangent => {
            let tangent = MateParams {
                value: 0.0,
                ..*params
            };
            let ok = both(Cylinder, Plane)
                || both(Sphere, Plane)
                || both(Cylinder, Cylinder)
                || both(Sphere, Sphere)
                || both(Sphere, Cylinder);
            if !ok {
                return Err(unsupported());
            }
            return equations(K::Distance, a, b, &tangent);
        }
        K::Concentric => {
            let round = |c: Class| matches!(c, Line | Cylinder | Turned | Circle);
            if round(pc) && round(qc) && !(pc == Line && qc == Line) {
                vec![
                    along(dir(ps, p), dir(qs, q)),
                    E::OnLine {
                        p: pt(ps, p),
                        origin: pt(qs, q),
                        direction: dir(qs, q),
                    },
                ]
            } else if matches!(pc, Point | Sphere) && matches!(qc, Sphere | Circle) {
                vec![E::Coincide {
                    a: pt(ps, p),
                    b: pt(qs, q),
                }]
            } else if matches!(pc, Point | Sphere) && round(qc) && !(pc == Point && qc == Line) {
                // a vertex or a ball's centre on the axis
                vec![E::OnLine {
                    p: pt(ps, p),
                    origin: pt(qs, q),
                    direction: dir(qs, q),
                }]
            } else {
                return Err(unsupported());
            }
        }
        K::Parallel | K::Perpendicular | K::Angle => {
            let (Some(_), Some(_)) = (p.direction(), q.direction()) else {
                return Err(unsupported());
            };
            // a plane's normal stands square to what lies in it
            let crossed = (pc == Plane) != (qc == Plane);
            let (x, y) = (dir(ps, p), dir(qs, q));
            match (kind, crossed) {
                (K::Parallel, false) => vec![along(x, y)],
                (K::Perpendicular, true) => vec![E::Parallel { a: x, b: y }],
                (K::Parallel, true) | (K::Perpendicular, false) => {
                    vec![E::Square { a: x, b: y }]
                }
                _ => {
                    if !(0.0..=180.0).contains(&value) {
                        return Err(MateError::BadAngle);
                    }
                    let angle = if crossed { 90.0 - value } else { value };
                    // at 0° or 180° the cosine has no slope: the two
                    // directions the same way, or opposite
                    if angle.abs() < 1e-9 || (angle - 180.0).abs() < 1e-9 {
                        vec![E::Along {
                            a: x,
                            b: y,
                            same: angle.abs() < 1e-9,
                        }]
                    } else {
                        vec![E::Cosine {
                            a: x,
                            b: y,
                            cos: angle.to_radians().cos(),
                        }]
                    }
                }
            }
        }
        K::Lock => unreachable!(),
    };
    Ok(eqs)
}

// ---------------------------------------------------------------- solving

/// A mate as the solver takes it: the two components (by index into the
/// placements) and its equations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Constraint {
    pub first: usize,
    pub second: usize,
    pub equations: Vec<Equation>,
    /// A side on a pattern's copy solves as its seed,
    /// `first`, with the pattern's step after it: the copy is
    /// `step.then(seed)`, so a mate on it moves the seed.
    pub first_step: Option<Placement>,
    pub second_step: Option<Placement>,
    /// What it holds only at an end of its reach: between them it is as if
    /// this were not there.
    pub limit: Option<Limit>,
}

/// How far a limited mate may go, as the solver takes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub what: Reach,
    pub least: Option<f64>,
    pub most: Option<f64>,
}

/// What a limit reads: mm, or degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reach {
    /// How far `p` is along the plane's normal times `sign`, less what is round
    /// on it.
    Off {
        p: Pt,
        origin: Pt,
        normal: Dir,
        sign: f64,
        less: f64,
    },
    /// How far `p` is from the line, less what is round on them.
    FromLine {
        p: Pt,
        origin: Pt,
        direction: Dir,
        less: f64,
    },
    /// How far apart two points are, less what is round on them.
    Apart { a: Pt, b: Pt, less: f64 },
    /// The turn from `a` to `b` about `axis`, times `sign`; from square to it
    /// where one is `crossed` (a line and a plane).
    Turn {
        a: Dir,
        b: Dir,
        axis: Dir,
        sign: f64,
        crossed: bool,
    },
    /// The angle between two directions, 0 to 180, that turn about no one axis.
    Between { a: Dir, b: Dir, crossed: bool },
}

/// How far past a limit is at it: mm, or degrees.
const PAST: f64 = 1e-6;

impl Turning {
    /// The same axis, its way the one nearer `other`'s.
    pub fn the_way_of(self, other: &Turning) -> Turning {
        let (a, b) = (
            DVec3::from_array(self.direction),
            DVec3::from_array(other.direction),
        );
        Turning {
            direction: if a.dot(b) < -1e-6 { -a } else { a }.to_array(),
            ..self
        }
    }

    /// Whether the two are one axis, but for rounding.
    pub fn near(&self, other: &Turning) -> bool {
        let [a, b, p, q] =
            [self.direction, other.direction, self.point, other.point].map(DVec3::from_array);
        a.distance(b) < 1e-9 && (p - q).cross(a).length() < 1e-6
    }
}

impl Reach {
    /// The two directions an angle is between, each in its own component's
    /// frame.
    pub fn directions(&self) -> Option<(DVec3, DVec3)> {
        match self {
            Reach::Turn { a, b, .. } | Reach::Between { a, b, .. } => Some((a.local, b.local)),
            _ => None,
        }
    }

    /// It goes round: a turn on from where it ends is where it starts.
    fn goes_round(&self) -> bool {
        matches!(self, Reach::Turn { .. })
    }

    fn is_angle(&self) -> bool {
        matches!(self, Reach::Turn { .. } | Reach::Between { .. })
    }

    /// What it reads now.
    fn now(&self, first: &Placement, second: &Placement) -> f64 {
        let place = |side: Side| if side == Side::First { first } else { second };
        let pt = |p: &Pt| place(p.side).point(p.local);
        let dir = |d: &Dir| place(d.side).vector(d.local);
        match self {
            Reach::Off {
                p,
                origin,
                normal,
                sign,
                less,
            } => (pt(p) - pt(origin)).dot(dir(normal)) * sign - less,
            Reach::FromLine {
                p,
                origin,
                direction,
                less,
            } => {
                let (d, n) = (pt(p) - pt(origin), dir(direction));
                (d - n * d.dot(n)).length() - less
            }
            Reach::Apart { a, b, less } => pt(a).distance(pt(b)) - less,
            Reach::Turn {
                a,
                b,
                axis,
                sign,
                crossed,
            } => {
                let turn = turn_about(dir(a), dir(b), dir(axis)).to_degrees();
                sign * if *crossed { 90.0 - turn } else { turn }
            }
            Reach::Between { a, b, crossed } => {
                let (x, y) = (dir(a), dir(b));
                let turn = x.cross(y).length().atan2(x.dot(y)).to_degrees();
                if *crossed { 90.0 - turn } else { turn }
            }
        }
    }

    /// What holds it at `value`.
    fn at(&self, value: f64) -> Equation {
        match *self {
            Reach::Off {
                p,
                origin,
                normal,
                sign,
                less,
            } => Equation::OnPlane {
                p,
                origin,
                normal,
                offset: sign * (value + less),
            },
            Reach::FromLine {
                p,
                origin,
                direction,
                less,
            } => match value + less {
                d if d > 1e-9 => Equation::FromLine {
                    p,
                    origin,
                    direction,
                    distance: d,
                },
                _ => Equation::OnLine {
                    p,
                    origin,
                    direction,
                },
            },
            Reach::Apart { a, b, less } => match value + less {
                d if d > 1e-9 => Equation::Apart { a, b, distance: d },
                _ => Equation::Coincide { a, b },
            },
            Reach::Turn {
                a,
                b,
                axis,
                sign,
                crossed,
            } => {
                let turn = sign * value;
                Equation::Turned {
                    a,
                    b,
                    axis,
                    angle: if crossed { 90.0 - turn } else { turn }.to_radians(),
                }
            }
            Reach::Between { a, b, crossed } => {
                let angle = if crossed { 90.0 - value } else { value };
                if angle.abs() < 1e-9 || (angle - 180.0).abs() < 1e-9 {
                    Equation::Along {
                        a,
                        b,
                        same: angle.abs() < 1e-9,
                    }
                } else {
                    Equation::Cosine {
                        a,
                        b,
                        cos: angle.to_radians().cos(),
                    }
                }
            }
        }
    }

    fn scaled(&self, f: f64) -> Self {
        let at = |p: Pt| Pt {
            side: p.side,
            local: p.local * f,
        };
        match *self {
            Reach::Off {
                p,
                origin,
                normal,
                sign,
                less,
            } => Reach::Off {
                p: at(p),
                origin: at(origin),
                normal,
                sign,
                less: less * f,
            },
            Reach::FromLine {
                p,
                origin,
                direction,
                less,
            } => Reach::FromLine {
                p: at(p),
                origin: at(origin),
                direction,
                less: less * f,
            },
            Reach::Apart { a, b, less } => Reach::Apart {
                a: at(a),
                b: at(b),
                less: less * f,
            },
            other => other,
        }
    }
}

/// One end of a limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Least,
    Most,
}

impl Limit {
    /// The end `value` is at, if it is at one: as close as is shown.
    pub fn end_at(&self, value: f64) -> Option<End> {
        let at = |end: Option<f64>| end.is_some_and(|e| (value - e).abs() < 1e-4);
        if at(self.least) {
            Some(End::Least)
        } else {
            at(self.most).then_some(End::Most)
        }
    }

    /// The end it went past going from reading `start` to reading `end`, if
    /// any. A turn is followed the short way from where it was, so a lid pulled
    /// on past where it stops stays there and does not come round from behind;
    /// one with a single end stops at that end from either side.
    fn passed(&self, start: f64, end: f64) -> Option<f64> {
        if !self.what.goes_round() {
            return match (self.least, self.most) {
                (Some(l), _) if end < l - PAST => Some(l),
                (_, Some(m)) if end > m + PAST => Some(m),
                _ => None,
            };
        }
        let short = |x: f64| x - 360.0 * (x / 360.0).round();
        // how far on round from `x` to `y`, a hair behind it being behind it
        let on = |x: f64, y: f64| match (y - x).rem_euclid(360.0) {
            r if r > 360.0 - PAST * 10.0 => r - 360.0,
            r => r,
        };
        let from = match (self.least, self.most) {
            (Some(l), Some(m)) => {
                let middle = (l + m) / 2.0;
                middle + short(start - middle)
            }
            (Some(l), None) => l + on(l, start),
            (None, Some(m)) => m - on(start, m),
            (None, None) => return None,
        };
        let to = from + short(end - start);
        let least = self.least.unwrap_or(f64::NEG_INFINITY);
        let most = self.most.unwrap_or(f64::INFINITY);
        if to < least - PAST {
            self.least
        } else if to > most + PAST {
            self.most
        } else if self.most.is_none() && to > least + 360.0 + PAST {
            self.least
        } else if self.least.is_none() && to < most - 360.0 - PAST {
            self.most
        } else {
            None
        }
    }

    /// How far out of its reach `now` is: mm, or radians as an equation's.
    fn miss(&self, now: f64) -> f64 {
        let Some(end) = self.passed(now, now) else {
            return 0.0;
        };
        match (self.what.goes_round(), self.what.is_angle()) {
            (true, _) => half_turn((now - end).to_radians()).abs(),
            (_, true) => (now - end).to_radians().abs(),
            _ => (now - end).abs(),
        }
    }
}

impl Constraint {
    /// What its limit reads at these placements.
    pub fn reads(&self, placements: &[Placement]) -> Option<f64> {
        let (first, second) = self.sides(placements);
        Some(self.limit.as_ref()?.what.now(&first, &second))
    }

    /// What its limit reads, as it is shown: a turn that has gone on round is
    /// read on from the end it started at, 190° and not -170°.
    pub fn value(&self, placements: &[Placement]) -> Option<f64> {
        let (now, l) = (self.reads(placements)?, self.limit.as_ref()?);
        if !l.what.goes_round() {
            return Some(now);
        }
        let round = |x: f64| match x.rem_euclid(360.0) {
            r if r > 360.0 - PAST * 10.0 => r - 360.0,
            r => r,
        };
        Some(match (l.least, l.most) {
            (Some(a), Some(b)) => {
                let (middle, off) = ((a + b) / 2.0, now - (a + b) / 2.0);
                middle + off - 360.0 * (off / 360.0).round()
            }
            (Some(a), None) => a + round(now - a),
            (None, Some(b)) => b - round(b - now),
            (None, None) => now,
        })
    }

    /// As the solver takes it: its limit gone, held at `end` where it is at one.
    pub fn holding(&self, end: Option<f64>) -> Constraint {
        let mut c = self.clone();
        if let (Some(limit), Some(end)) = (c.limit.take(), end) {
            c.equations.push(limit.what.at(end));
        }
        c
    }

    fn rows(&self) -> usize {
        self.equations.iter().map(Equation::rows).sum()
    }

    /// Where its two sides are at these placements: each component's, or a
    /// copy's after its seed's.
    pub fn sides(&self, placements: &[Placement]) -> (Placement, Placement) {
        let at = |i: usize, step: &Option<Placement>| match step {
            Some(s) => s.then(&placements[i]),
            None => placements[i],
        };
        (
            at(self.first, &self.first_step),
            at(self.second, &self.second_step),
        )
    }

    /// Its rows at these placements.
    pub fn residual(&self, placements: &[Placement]) -> Vec<f64> {
        let mut out = Vec::with_capacity(self.rows());
        let (first, second) = self.sides(placements);
        for e in &self.equations {
            e.eval(&first, &second, &mut out);
        }
        out
    }

    /// Met within `tol` (mm, and radians for directions).
    pub fn met(&self, placements: &[Placement], tol: f64) -> bool {
        self.residual(placements).iter().all(|r| r.abs() <= tol)
            && self.limit.is_none_or(|l| {
                (self.reads(placements)).is_none_or(|now| l.miss(now) <= tol.max(PAST))
            })
    }
}

/// How far a mate may miss and still be met: mm, and the sine of an angle.
pub const MET: f64 = 1e-6;

/// How near a solve goes on to, well past met: what a component is free to
/// do is read off where the solve leaves it ([`analyse`]), and stopped at
/// a tenth of [`MET`] a chain of two dozen links leaned a hair (a tenth of
/// a micrometre a metre), its far links counting freedoms they do not have. Gauss-Newton takes a step or two more to get there.
const POLISH: f64 = MET * 1e-4;

/// Rotation columns are scaled by this length, so turning and moving
/// weigh alike (mm).
const TURN_SCALE: f64 = 100.0;

fn twisted(p: &Placement, x: &[f64]) -> Placement {
    let w = DVec3::new(x[0], x[1], x[2]) / TURN_SCALE;
    let v = DVec3::new(x[3], x[4], x[5]);
    Placement::new(
        DQuat::from_scaled_axis(w) * p.rotation(),
        p.translation() + v,
    )
}

fn residuals(constraints: &[Constraint], placements: &[Placement]) -> Vec<f64> {
    constraints
        .iter()
        .flat_map(|c| c.residual(placements))
        .collect()
}

// ------------------------------------------------------- sparse algebra
//
// A mate's rows move only with its own two components: twelve columns at
// most of the six each free component has. Rows keep only those (`Row`);
// reductions and solves follow the mates' graph, not the square of the
// assembly (dense rows as wide as the assembly, a dense J Jᵀ and a dense
// echelon took a second a pointer move at 80 components).

/// A row's nonzero entries: (column, value), each column once.
type Row = Vec<(usize, f64)>;

/// What reduces to less than this adds nothing (rows of unit length). A
/// mechanism read from a file's seven digits closes a loop only to about 6e-6,
/// and moves all the same (Ondsel's `Schmidt_Coupling_Ass_1-1`); what truly holds
/// something is far above it.
const RANK_TOL: f64 = 1e-5;

/// Each component's first column (six each: turn about x, y, z, then
/// move along them), `None` for one not free.
fn columns(free: &[usize], n: usize) -> Vec<Option<usize>> {
    let mut out = vec![None; n];
    for (k, &i) in free.iter().enumerate() {
        out[i] = Some(k * 6);
    }
    out
}

/// Constraint `c`'s rows of the Jacobian over the free components' twists,
/// exact ([`Equation::slopes`]): only its own two components' columns.
fn rows_of(c: &Constraint, placements: &[Placement], columns: &[Option<usize>]) -> Vec<Row> {
    let (first, second) = c.sides(placements);
    let mut slopes: Vec<Slope> = Vec::with_capacity(c.rows());
    for e in &c.equations {
        e.slopes(&first, &second, &mut slopes);
    }
    // a copy's twist is its seed's turned by the step (both about their own
    // origins), so the seed's slope is the copy's turned back
    for (k, step) in [(0, &c.first_step), (2, &c.second_step)] {
        if let Some(s) = step {
            let back = s.rotation().inverse();
            for slope in &mut slopes {
                slope[k] = back * slope[k];
                slope[k + 1] = back * slope[k + 1];
            }
        }
    }
    slopes
        .iter()
        .map(|s| {
            let mut row = Row::with_capacity(12);
            let mut put = |base: Option<usize>, turn: DVec3, along: DVec3| {
                let Some(base) = base else {
                    return;
                };
                // a column's twist is scaled ([`TURN_SCALE`])
                let t = turn / TURN_SCALE;
                for (k, v) in [t.x, t.y, t.z, along.x, along.y, along.z]
                    .into_iter()
                    .enumerate()
                {
                    if v != 0.0 {
                        row.push((base + k, v));
                    }
                }
            };
            put(columns[c.first], s[0], s[1]);
            put(columns[c.second], s[2], s[3]);
            row
        })
        .collect()
}

/// Every constraint's rows, in the order of [`residuals`].
fn jacobian(
    constraints: &[Constraint],
    placements: &[Placement],
    columns: &[Option<usize>],
) -> Vec<Row> {
    constraints
        .iter()
        .flat_map(|c| rows_of(c, placements, columns))
        .collect()
}

fn unit(row: &[(usize, f64)]) -> Row {
    let n = row.iter().map(|(_, x)| x * x).sum::<f64>().sqrt();
    if n < 1e-12 {
        Row::new()
    } else {
        row.iter().map(|&(c, x)| (c, x / n)).collect()
    }
}

/// The span of the rows added so far: each kept row has its pivot first and
/// is 0 at the pivots of the rows kept before it, and a row added is reduced
/// against those it meets, in the order they came, touching only them.
///
/// Where a row pivots decides everything. On the largest entry, as this was, a
/// long chain's rows pivoted on an old link's free turn, whose lever arm is the
/// largest thing in them; what was truly new in a row past about 100 links then
/// came to less than [`RANK_TOL`], and a held twist counted free. Pivoted where fewest kept rows reach, among entries not
/// small against the largest, each row pivots on what it brings: the old links'
/// turns stay free, carried along as the lever arms they are, a hub's columns
/// stay free while each of its spokes pivots on its own, and nothing grows.
struct Basis {
    rows: Vec<Row>,
    /// Each column's kept row, where it is a pivot.
    at: Vec<Option<usize>>,
    /// The row being added, in full (kept between adds: all 0).
    work: Vec<f64>,
    /// Which add last met each column and kept row.
    met_col: Vec<u64>,
    met_row: Vec<u64>,
    tick: u64,
    /// How many kept rows each column is in, as they were first kept.
    count: Vec<u32>,
}

/// What reduction leaves below this is rounding, and no entry.
const REDUCED_NOISE: f64 = 1e-14;

/// How small a pivot may be against the largest entry left in its row.
const PIVOT_AT_LEAST: f64 = 0.1;

impl Basis {
    fn new(ncols: usize) -> Self {
        Self {
            rows: Vec::new(),
            at: vec![None; ncols],
            work: vec![0.0; ncols],
            met_col: vec![0; ncols],
            met_row: Vec::new(),
            tick: 0,
            count: vec![0; ncols],
        }
    }

    fn rank(&self) -> usize {
        self.rows.len()
    }

    /// Adds `row` (scaled to unit length first); whether it held anything
    /// new.
    fn add(&mut self, row: &[(usize, f64)]) -> bool {
        use std::cmp::Reverse;
        let row = unit(row);
        let mut cols: Vec<usize> = Vec::with_capacity(row.len() * 2);
        // a row of a long chain meets few of its columns and kept rows, so
        // nothing as wide as the assembly is set for it
        self.tick += 1;
        let tick = self.tick;
        self.met_row.resize(self.rows.len(), 0);
        let mut queue = std::collections::BinaryHeap::new();
        let (at, met_col, met_row) = (&self.at, &mut self.met_col, &mut self.met_row);
        let mut meet =
            |c: usize,
             cols: &mut Vec<usize>,
             queue: &mut std::collections::BinaryHeap<Reverse<usize>>| {
                if met_col[c] != tick {
                    met_col[c] = tick;
                    cols.push(c);
                }
                if let Some(j) = at[c]
                    && met_row[j] != tick
                {
                    met_row[j] = tick;
                    queue.push(Reverse(j));
                }
            };
        let (work, rows) = (&mut self.work, &self.rows);
        for &(c, x) in &row {
            work[c] += x;
            meet(c, &mut cols, &mut queue);
        }
        while let Some(Reverse(j)) = queue.pop() {
            let kept = &rows[j];
            let (p, a) = kept[0];
            let v = std::mem::take(&mut work[p]);
            if v == 0.0 {
                continue;
            }
            let f = v / a;
            // what it brings in is at later pivots, still to come: a kept row
            // is 0 at earlier ones
            for &(c, x) in &kept[1..] {
                work[c] -= f * x;
                meet(c, &mut cols, &mut queue);
            }
        }
        let largest = cols
            .iter()
            .filter(|&&c| self.at[c].is_none())
            .fold(0.0f64, |m, &c| m.max(self.work[c].abs()));
        let mut added = false;
        if largest > RANK_TOL {
            // its pivot large enough and in the column fewest kept rows have: a
            // hub's columns stay free while each of its 80 spokes pivots on its
            // own, and a row that meets the hub then meets no spoke. Failing that
            // the largest.
            let usable = |c: &usize| {
                self.at[*c].is_none() && self.work[*c].abs() >= largest * PIVOT_AT_LEAST
            };
            let pivot = cols
                .iter()
                .copied()
                .filter(|c| usable(c))
                .min_by(|&a, &b| {
                    self.count[a]
                        .cmp(&self.count[b])
                        .then(self.work[b].abs().total_cmp(&self.work[a].abs()))
                })
                .expect("the largest column itself is usable");
            let mut kept: Row = Vec::with_capacity(cols.len());
            kept.push((pivot, self.work[pivot]));
            for &c in &cols {
                let x = self.work[c];
                if c != pivot && self.at[c].is_none() && x.abs() > largest * REDUCED_NOISE {
                    kept.push((c, x));
                    self.count[c] += 1;
                }
            }
            self.at[pivot] = Some(self.rows.len());
            self.rows.push(kept);
            added = true;
        }
        for &c in &cols {
            self.work[c] = 0.0;
        }
        added
    }

    /// A motion the rows hold nothing of: the columns no row has as its pivot
    /// as `value` says, the rest what the rows then make them.
    fn motion(&self, mut value: impl FnMut() -> f64) -> Vec<f64> {
        let mut x: Vec<f64> = self
            .at
            .iter()
            .map(|a| if a.is_none() { value() } else { 0.0 })
            .collect();
        for row in self.rows.iter().rev() {
            let (p, a) = row[0];
            let rest: f64 = row[1..].iter().map(|&(c, v)| v * x[c]).sum();
            x[p] = -rest / a;
        }
        x
    }
}

/// The six ways all that is free can go as one piece, turning about its middle
/// and moving along the axes, and what holds them.
struct Together {
    middle: DVec3,
    /// What is held, square to one another.
    held: Vec<[f64; 6]>,
}

impl Together {
    fn new(placements: &[Placement], free: &[usize]) -> Self {
        let sum: DVec3 = free.iter().map(|&i| placements[i].translation()).sum();
        Self {
            middle: sum / free.len().max(1) as f64,
            held: vec![],
        }
    }

    /// Takes a row of the Jacobian ([`rows_of`]).
    fn hold(&mut self, row: &[(usize, f64)], placements: &[Placement], free: &[usize]) {
        let mut r = [0.0; 6];
        for &(column, v) in row {
            let (k, q) = (column / 6, column % 6);
            r[q] += v;
            // turning the whole carries each component about the middle
            if q >= 3 {
                let arm = placements[free[k]].translation() - self.middle;
                let along = DVec3::AXES[q - 3] * v;
                let turn = arm.cross(along) / TURN_SCALE;
                for (x, t) in r.iter_mut().zip(turn.to_array()) {
                    *x += t;
                }
            }
        }
        let long = |r: &[f64; 6]| r.iter().map(|x| x * x).sum::<f64>().sqrt();
        let before = long(&r);
        for h in &self.held {
            let d: f64 = r.iter().zip(h).map(|(x, y)| x * y).sum();
            for (x, y) in r.iter_mut().zip(h) {
                *x -= d * y;
            }
        }
        let after = long(&r);
        if before > REDUCED_NOISE && after > before * RANK_TOL {
            self.held.push(r.map(|x| x / after));
        }
    }

    fn left(&self) -> u32 {
        6 - self.held.len().min(6) as u32
    }
}

/// How many motions a component's freedom is sampled with: more than its six.
const SAMPLES: usize = 8;

/// A sampled twist less than this of the largest is none.
const TWIST_TOL: f64 = 1e-6;

/// The rank of a component's six twists over those samples.
fn twists_rank(mut m: [[f64; SAMPLES]; 6], floor: f64) -> u8 {
    let largest = m.iter().flatten().fold(0.0f64, |w, x| w.max(x.abs()));
    // what solving leaves of a plane's mates is a tilt of 1e-12 or so, carried
    // down a chain as motions out of the plane, some way under the least motion
    // that is true (a nearly straight chain's along itself, about 1e-3 of the
    // largest): rank by rank, a 200-link chain shows the gap between them. What
    // the mates hold outright is rounding on anything's scale, so the whole
    // assembly's largest motion sets a floor.
    let tol = (largest * TWIST_TOL).max(floor);
    let mut rank = 0;
    for c in 0..SAMPLES {
        let Some(pivot) = (rank..6).max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs())) else {
            break;
        };
        if m[pivot][c].abs() <= tol {
            continue;
        }
        m.swap(rank, pivot);
        let top = m[rank];
        for row in m.iter_mut().skip(rank + 1) {
            let f = row[c] / top[c];
            for (x, y) in row.iter_mut().zip(top) {
                *x -= f * y;
            }
        }
        rank += 1;
    }
    rank as u8
}

/// A sparse symmetric positive definite matrix factored as L D Lᵀ,
/// eliminating the unknown with the fewest neighbours first (a chain of
/// components stays a chain; a hub goes last), so the work follows the
/// mates' graph (`mates.SparseLdl`).
struct SparseLdl {
    order: Vec<usize>,
    cols: Vec<Row>,
    pivots: Vec<f64>,
}

impl SparseLdl {
    /// From the diagonal and each unknown's neighbours `{j: a_ij}` (both
    /// ways); `None` when a pivot is not positive.
    fn factor(
        mut d: Vec<f64>,
        mut adj: Vec<std::collections::BTreeMap<usize, f64>>,
    ) -> Option<Self> {
        use std::cmp::Reverse;
        let n = d.len();
        let mut heap: std::collections::BinaryHeap<Reverse<(usize, usize)>> =
            (0..n).map(|i| Reverse((adj[i].len(), i))).collect();
        let mut done = vec![false; n];
        let mut out = SparseLdl {
            order: Vec::with_capacity(n),
            cols: Vec::with_capacity(n),
            pivots: Vec::with_capacity(n),
        };
        while let Some(Reverse((deg, v))) = heap.pop() {
            if done[v] || deg != adj[v].len() {
                continue;
            }
            done[v] = true;
            let piv = d[v];
            // not positive, or not a number
            if piv.is_nan() || piv <= 0.0 {
                return None;
            }
            let nb: Row = std::mem::take(&mut adj[v]).into_iter().collect();
            for &(u, _) in &nb {
                adj[u].remove(&v);
            }
            let mut col = Row::with_capacity(nb.len());
            for (a, &(u, auv)) in nb.iter().enumerate() {
                let l = auv / piv;
                col.push((u, l));
                d[u] -= l * auv;
                for &(w, awv) in &nb[a + 1..] {
                    let x = adj[u].get(&w).copied().unwrap_or(0.0) - l * awv;
                    adj[u].insert(w, x);
                    adj[w].insert(u, x);
                }
            }
            for &(u, _) in &nb {
                heap.push(Reverse((adj[u].len(), u)));
            }
            out.order.push(v);
            out.cols.push(col);
            out.pivots.push(piv);
        }
        Some(out)
    }

    fn solve(&self, b: &[f64]) -> Vec<f64> {
        let mut z = b.to_vec();
        for (&v, col) in self.order.iter().zip(&self.cols) {
            let zv = z[v];
            if zv != 0.0 {
                for &(u, l) in col {
                    z[u] -= l * zv;
                }
            }
        }
        for (&v, &piv) in self.order.iter().zip(&self.pivots) {
            z[v] /= piv;
        }
        for (&v, col) in self.order.iter().zip(&self.cols).rev() {
            let s: f64 = col.iter().map(|&(u, l)| l * z[u]).sum();
            z[v] -= s;
        }
        z
    }
}

/// Rᵀ R for `rows` (R's rows) over `ncols` columns: its diagonal and each
/// column's neighbours. Two columns meet where a row holds both, so a
/// mate's two components meet and nothing else (where R Rᵀ made every
/// row at a hub meet every other).
fn normal(rows: &[Row], ncols: usize) -> (Vec<f64>, Vec<std::collections::BTreeMap<usize, f64>>) {
    let mut diag = vec![0.0; ncols];
    let mut off = vec![std::collections::BTreeMap::new(); ncols];
    for r in rows {
        for (a, &(c, x)) in r.iter().enumerate() {
            diag[c] += x * x;
            for &(c2, y) in &r[a + 1..] {
                *off[c].entry(c2).or_insert(0.0) += x * y;
                *off[c2].entry(c).or_insert(0.0) += x * y;
            }
        }
    }
    (diag, off)
}

/// `(Rᵀ R + μ)⁻¹`'s solve, μ a hair over rounding and under what any row
/// holds; `None` when nothing holds anything.
fn damped_normal(rows: &[Row], ncols: usize, hair: f64) -> Option<(SparseLdl, f64)> {
    let (diag, off) = normal(rows, ncols);
    let mu = hair * diag.iter().copied().fold(0.0, f64::max);
    let ldl = SparseLdl::factor(diag.iter().map(|x| x + mu).collect(), off)?;
    Some((ldl, mu))
}

/// What `v` has where `rows` leave things free, the rest taken off:
/// μ (Rᵀ R + μ)⁻¹ keeps that and all but μ/λ of the rest (λ what the
/// rows hold it with); twice, and only rounding is left.
fn free_part(ldl: &SparseLdl, mu: f64, v: &[f64]) -> Vec<f64> {
    let mut v = v.to_vec();
    for _ in 0..2 {
        v = ldl.solve(&v).into_iter().map(|x| x * mu).collect();
    }
    v
}

/// Solves `a x = b` for square `a` by elimination with partial pivoting;
/// `None` when singular.
fn solve_square(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-14 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let (top, rest) = a.split_at_mut(col + 1);
        let pivot_row = &top[col];
        for (k, row) in rest.iter_mut().enumerate() {
            let f = row[col] / pivot_row[col];
            if f != 0.0 {
                for (x, p) in row[col..n].iter_mut().zip(&pivot_row[col..n]) {
                    *x -= f * p;
                }
                b[col + 1 + k] -= f * b[col];
            }
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let s: f64 = (row + 1..n).map(|k| a[row][k] * x[k]).sum();
        x[row] = (b[row] - s) / a[row][row];
    }
    Some(x)
}

/// What [`solve`] did.
#[derive(Clone, Debug, PartialEq)]
pub struct Solved {
    pub placements: Vec<Placement>,
    /// Every constraint met.
    pub converged: bool,
}

/// What a row not met whose slope is less than this cannot be moved by:
/// an angle or a squareness between parallel directions, parallel ones
/// square, a distance between two points at one place.
const STUCK: f64 = 1e-6;

/// How far a start held so is turned or moved (scaled twists: ten
/// degrees, or about 17 mm), each way a component is free to go:
/// FreeCAD's joint turned a part ten degrees before an Angle or a
/// Perpendicular joint solved from parallel faces (`preventParallel`).
const NUDGE: f64 = 10.0 * std::f64::consts::PI / 180.0 * TURN_SCALE;

/// Moves the components not `fixed` as little as it can until every
/// constraint is met (damped Gauss-Newton, the least change each step:
/// so a component dragged somewhere lands at the nearest place its mates
/// allow). A mate that cannot see which way to go where it starts (two
/// faces parallel for an Angle or a Perpendicular, two points at one
/// place for a Distance) holds the solve there: it starts again from each
/// of that mate's components turned or moved a little each way the other
/// mates leave it free, and keeps the start that meets every constraint,
/// nearest where they were (the kernel's `mates.solve`
/// does the same). Constraints that cannot all be met are met as nearly
/// as they can be (`converged` false).
pub fn solve(placements: &[Placement], fixed: &[bool], constraints: &[Constraint]) -> Solved {
    within_limits(placements, constraints, &|c, _| {
        solve_weighed(placements, fixed, c, &[])
    })
}

/// `run` with the constraints it is to meet, their limits kept: first as if no
/// mate had any, then with those it went past held at the end they went past,
/// until it goes past none. `run` is told whether any is held. Each is taken
/// one at a time, the furthest past first, since holding one often keeps the
/// others within theirs; at the end one held that turns out not to be needed is
/// let go.
fn within_limits(
    placements: &[Placement],
    constraints: &[Constraint],
    run: &dyn Fn(&[Constraint], bool) -> Solved,
) -> Solved {
    let limited: Vec<usize> = (0..constraints.len())
        .filter(|&k| constraints[k].limit.is_some())
        .collect();
    if limited.is_empty() {
        return run(constraints, false);
    }
    let mut held: Vec<Option<f64>> = vec![None; constraints.len()];
    let solve = |held: &[Option<f64>]| {
        let c: Vec<Constraint> = (constraints.iter().zip(held))
            .map(|(c, end)| c.holding(*end))
            .collect();
        run(&c, held.iter().any(Option::is_some))
    };
    let past = |held: &[Option<f64>], after: &[Placement]| -> Option<(usize, f64)> {
        limited
            .iter()
            .filter(|&&k| held[k].is_none())
            .filter_map(|&k| {
                let c = &constraints[k];
                let (start, end) = (c.reads(placements)?, c.reads(after)?);
                let stop = c.limit.as_ref()?.passed(start, end)?;
                Some((k, stop, (end - stop).abs()))
            })
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(k, stop, _)| (k, stop))
    };
    let mut out = solve(&held);
    for _ in 0..limited.len() {
        let Some((k, stop)) = past(&held, &out.placements) else {
            break;
        };
        held[k] = Some(stop);
        out = solve(&held);
    }
    if held.iter().flatten().count() > 1 {
        for &k in &limited {
            let Some(stop) = held[k].take() else {
                continue;
            };
            let s = solve(&held);
            if s.converged && past(&held, &s.placements).is_none() {
                out = s;
            } else {
                held[k] = Some(stop);
            }
        }
    }
    out
}

/// What moving a component other than the one being moved costs against
/// moving that one ([`solve_preferring`], [`drive`]), as a length: ten times
/// as far, a hundred times the cost. Larger only slows the solve (the steps'
/// sums get as wide as its square), and the first stage already left the rest
/// alone wherever the one moved could do it alone.
const OTHERS_WEIGHT: f64 = 10.0;

/// A component's weight in a solve: what moving it costs, as a length (1 for
/// one `weights` does not name).
fn weight_of(weights: &[f64], i: usize) -> f64 {
    weights.get(i).copied().unwrap_or(1.0)
}

/// As [`solve`], each component's change weighed by `weights` (as lengths: 10
/// moves a tenth as far for the same miss mended); empty, all alike.
fn solve_weighed(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    weights: &[f64],
) -> Solved {
    at_usual_size(placements, constraints, |p, c| {
        solve_at_scale(p, fixed, c, weights)
    })
}

/// `solve` with every length brought to the usual size ([`USUAL_SIZE`]) and its
/// answer brought back.
fn at_usual_size(
    placements: &[Placement],
    constraints: &[Constraint],
    solve: impl Fn(&[Placement], &[Constraint]) -> Solved,
) -> Solved {
    let f = scale_for(constraints);
    if f == 1.0 {
        return solve(placements, constraints);
    }
    let (p, c) = scaled(placements, constraints, f);
    let mut s = solve(&p, &c);
    for q in &mut s.placements {
        *q = Placement::new(q.rotation(), q.translation() / f);
    }
    s
}

/// Solves as [`solve`] does, `mover` going first: it alone where it alone can
/// meet every constraint, the rest held; else everything not fixed, the rest
/// moving as little as it can ([`OTHERS_WEIGHT`]). So a new mate takes its
/// first pick's component to the second's, not both to somewhere between, and what a drag let go of lands where
/// it was let go. It turns no further than its mates' directions ask
/// ([`turn_then_slide`]).
pub fn solve_preferring(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    mover: usize,
) -> Solved {
    within_limits(placements, constraints, &|c, _| {
        solve_mover_first(placements, fixed, c, mover)
    })
}

fn solve_mover_first(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    mover: usize,
) -> Solved {
    if mover >= placements.len() {
        return solve(placements, fixed, constraints);
    }
    let unmet: Vec<usize> = (0..constraints.len())
        .filter(|&k| !constraints[k].met(placements, MET))
        .collect();
    // fixed, or held wholly by the mates it has: what is mated to it comes to
    // it, that alone, where there is but one
    let stays = fixed[mover]
        || free_motions(
            placements,
            constraints,
            &unmet,
            mover,
            &columns(&[mover], placements.len()),
        )
        .is_empty();
    let goes = match stays {
        false => Some(mover),
        true => {
            let mut others = unmet.iter().map(|&k| {
                let c = &constraints[k];
                match (c.first == mover, c.second == mover) {
                    (true, false) => Some(c.second),
                    (false, true) => Some(c.first),
                    _ => None,
                }
            });
            others
                .next()
                .flatten()
                .filter(|&one| !fixed[one] && others.all(|c| c == Some(one)))
        }
    };
    if let Some(s) = goes.and_then(|i| turn_then_slide(placements, constraints, i)) {
        return s;
    }
    if fixed[mover] {
        return solve(placements, fixed, constraints);
    }
    let alone: Vec<bool> = (0..placements.len()).map(|i| i != mover).collect();
    let first = solve(placements, &alone, constraints);
    if first.converged {
        return first;
    }
    solve_weighed(
        placements,
        fixed,
        constraints,
        &preferring(placements.len(), mover),
    )
}

/// `which` alone taken to where every constraint is met: turned no further than
/// their directions ask, about the point of it that is mated, then moved
/// without a turn. `None` where that meets not all of them.
///
/// The least change by itself ([`solve`]) mixes the two: a corner put on an axis
/// left its part leaning, a little turn having spared it some of the way, and a
/// face laid on another came to it spun as well.
fn turn_then_slide(
    placements: &[Placement],
    constraints: &[Constraint],
    which: usize,
) -> Option<Solved> {
    let held: Vec<bool> = (0..placements.len()).map(|i| i != which).collect();
    let mut start = placements.to_vec();
    let directions: Vec<Constraint> = constraints
        .iter()
        .filter(|c| c.first == which || c.second == which)
        .map(|c| Constraint {
            equations: c
                .equations
                .iter()
                .filter(|e| e.is_direction())
                .cloned()
                .collect(),
            ..c.clone()
        })
        .filter(|c| !c.equations.is_empty())
        .collect();
    if directions.iter().any(|c| !c.met(placements, MET)) {
        // the way straight there first: from square to where it goes, the
        // commonest start, a solve sees no way (the sine's slope is nought)
        let mut turned = Solved {
            placements: placements.to_vec(),
            converged: false,
        };
        if let Some(turn) = least_turn(placements, &directions, which) {
            let p = &mut turned.placements[which];
            *p = Placement::new(turn * p.rotation(), p.translation());
        }
        if !directions.iter().all(|c| c.met(&turned.placements, MET)) {
            // what else holds the way it faces has a say
            let straight = turned.placements;
            turned = [placements, &straight[..]]
                .into_iter()
                .map(|from| solve(from, &held, &directions))
                .find(|s| s.converged)?;
        }
        // the points of it in what is not met yet stay where they are
        let own: Vec<DVec3> = constraints
            .iter()
            .filter(|c| (c.first == which) != (c.second == which) && !c.met(placements, MET))
            .flat_map(|c| {
                let side = if c.first == which {
                    Side::First
                } else {
                    Side::Second
                };
                c.equations
                    .iter()
                    .flat_map(Equation::points)
                    .filter(move |p| p.side == side)
                    .map(|p| p.local)
            })
            .collect();
        let pivot = match own.len() {
            0 => DVec3::ZERO,
            n => own.iter().sum::<DVec3>() / n as f64,
        };
        let turn = turned.placements[which].rotation();
        let was = placements[which];
        start[which] = Placement::new(turn, was.point(pivot) - turn * pivot);
    }
    let s = at_usual_size(&start, constraints, |p, c| {
        descend(p, &held, c, &[], Moves::Slide)
    });
    s.converged.then_some(s)
}

/// The least turn of `which` that lays its direction along the other's, in the
/// first of `constraints` that asks for it and is not met: the way its alignment
/// says, else whichever is nearer.
fn least_turn(placements: &[Placement], constraints: &[Constraint], which: usize) -> Option<DQuat> {
    let c = constraints
        .iter()
        .find(|c| (c.first == which) != (c.second == which) && !c.met(placements, MET))?;
    let (first, second) = c.sides(placements);
    let side = if c.first == which {
        Side::First
    } else {
        Side::Second
    };
    let at = |d: &Dir| match d.side {
        Side::First => first.vector(d.local),
        Side::Second => second.vector(d.local),
    };
    c.equations.iter().find_map(|e| {
        let (a, b, same) = match e {
            Equation::Along { a, b, same } => (a, b, Some(*same)),
            Equation::Parallel { a, b } => (a, b, None),
            _ => return None,
        };
        let (mine, other) = if a.side == side { (a, b) } else { (b, a) };
        let (mine, other) = (at(mine).normalize(), at(other).normalize());
        let same = same.unwrap_or(mine.dot(other) >= 0.0);
        Some(DQuat::from_rotation_arc(
            mine,
            if same { other } else { -other },
        ))
    })
}

/// Weights for a solve that moves `mover` before the rest.
fn preferring(n: usize, mover: usize) -> Vec<f64> {
    (0..n)
        .map(|i| if i == mover { 1.0 } else { OTHERS_WEIGHT })
        .collect()
}

/// The size past which an assembly is solved in scaled lengths: within it a
/// turn and a move weigh alike as [`TURN_SCALE`] has them, and nothing is
/// changed; a bridge's parts or a watch's are brought to that size first, as
/// a turn of them moves metres or microns, and neither converged nor counted
/// (mm, the longest lever arm of its mates).
const USUAL_SIZE: (f64, f64) = (10.0, 1000.0);

/// Lever arms up to this (mm) are none at all.
const NO_SIZE: f64 = 1e-3;

/// What to multiply lengths by to solve at the usual size: 1 where it is.
fn scale_for(constraints: &[Constraint]) -> f64 {
    let mut longest = 0.0f64;
    let mut see = |x: f64| longest = longest.max(x.abs());
    for e in constraints.iter().flat_map(|c| &c.equations) {
        match e {
            Equation::Coincide { a, b } | Equation::Apart { a, b, .. } => {
                see(a.local.length());
                see(b.local.length());
            }
            Equation::OnPlane { p, origin, .. }
            | Equation::OnLine { p, origin, .. }
            | Equation::FromLine { p, origin, .. } => {
                see(p.local.length());
                see(origin.local.length());
            }
            Equation::Lock { relative } => see(relative.translation().length()),
            Equation::Parallel { .. }
            | Equation::Along { .. }
            | Equation::Square { .. }
            | Equation::Cosine { .. }
            | Equation::Turned { .. } => {}
        }
    }
    // every point on an origin but for rounding: no size to go by, and scaling
    // that up made a micrometre's miss look like a hundred lever arms, turned
    // to mend it
    if longest <= NO_SIZE || (USUAL_SIZE.0..=USUAL_SIZE.1).contains(&longest) {
        1.0
    } else {
        100.0 / longest
    }
}

/// The placements and constraints with every length times `f`.
fn scaled(
    placements: &[Placement],
    constraints: &[Constraint],
    f: f64,
) -> (Vec<Placement>, Vec<Constraint>) {
    let at = |p: &Pt| Pt {
        side: p.side,
        local: p.local * f,
    };
    let p = placements
        .iter()
        .map(|q| Placement::new(q.rotation(), q.translation() * f))
        .collect();
    let c = constraints
        .iter()
        .map(|c| Constraint {
            first: c.first,
            second: c.second,
            first_step: c
                .first_step
                .map(|s| Placement::new(s.rotation(), s.translation() * f)),
            second_step: c
                .second_step
                .map(|s| Placement::new(s.rotation(), s.translation() * f)),
            limit: c.limit.map(|l| {
                let size = if l.what.is_angle() { 1.0 } else { f };
                Limit {
                    what: l.what.scaled(f),
                    least: l.least.map(|v| v * size),
                    most: l.most.map(|v| v * size),
                }
            }),
            equations: c
                .equations
                .iter()
                .map(|e| match *e {
                    Equation::Coincide { a, b } => Equation::Coincide {
                        a: at(&a),
                        b: at(&b),
                    },
                    Equation::OnPlane {
                        p,
                        origin,
                        normal,
                        offset,
                    } => Equation::OnPlane {
                        p: at(&p),
                        origin: at(&origin),
                        normal,
                        offset: offset * f,
                    },
                    Equation::OnLine {
                        p,
                        origin,
                        direction,
                    } => Equation::OnLine {
                        p: at(&p),
                        origin: at(&origin),
                        direction,
                    },
                    Equation::FromLine {
                        p,
                        origin,
                        direction,
                        distance,
                    } => Equation::FromLine {
                        p: at(&p),
                        origin: at(&origin),
                        direction,
                        distance: distance * f,
                    },
                    Equation::Apart { a, b, distance } => Equation::Apart {
                        a: at(&a),
                        b: at(&b),
                        distance: distance * f,
                    },
                    Equation::Lock { relative } => Equation::Lock {
                        relative: Placement::new(relative.rotation(), relative.translation() * f),
                    },
                    other => other,
                })
                .collect(),
        })
        .collect();
    (p, c)
}

fn solve_at_scale(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    weights: &[f64],
) -> Solved {
    let islands = islands(placements.len(), fixed, constraints);
    if islands.len() < 2 {
        return solve_island(placements, fixed, constraints, weights);
    }
    // what mates do not join moves apart: a mate that cannot hold in one
    // group never disturbs another
    let mut p = placements.to_vec();
    let mut converged = true;
    for (held, inside) in islands {
        let kept: Vec<Constraint> = inside.iter().map(|&k| constraints[k].clone()).collect();
        let fixed_here: Vec<bool> = (0..p.len()).map(|i| fixed[i] || !held[i]).collect();
        let s = solve_island(&p, &fixed_here, &kept, weights);
        converged &= s.converged;
        for (i, q) in s.placements.into_iter().enumerate() {
            if held[i] && !fixed[i] {
                p[i] = q;
            }
        }
    }
    Solved {
        placements: p,
        converged,
    }
}

/// The groups mates join: for each, which components are in it and which
/// constraints hold it. Something fixed joins nothing: everything mated to
/// the ground is its own group.
fn islands(n: usize, fixed: &[bool], constraints: &[Constraint]) -> Vec<(Vec<bool>, Vec<usize>)> {
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for c in constraints {
        if !fixed[c.first] && !fixed[c.second] {
            let (a, b) = (find(&mut parent, c.first), find(&mut parent, c.second));
            parent[a] = b;
        }
    }
    let mut groups: std::collections::BTreeMap<usize, (Vec<bool>, Vec<usize>)> = Default::default();
    for i in (0..n).filter(|&i| !fixed[i]) {
        let root = find(&mut parent, i);
        groups
            .entry(root)
            .or_insert_with(|| (vec![false; n], vec![]))
            .0[i] = true;
    }
    for (k, c) in constraints.iter().enumerate() {
        let side = if !fixed[c.first] {
            c.first
        } else if !fixed[c.second] {
            c.second
        } else {
            continue;
        };
        let root = find(&mut parent, side);
        if let Some(g) = groups.get_mut(&root) {
            g.1.push(k);
        }
    }
    groups.into_values().collect()
}

fn solve_island(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    weights: &[f64],
) -> Solved {
    let first = descend(placements, fixed, constraints, weights, Moves::All);
    if first.converged {
        return first;
    }
    let free: Vec<usize> = (0..placements.len()).filter(|&i| !fixed[i]).collect();
    let columns = columns(&free, placements.len());
    let at = &first.placements;
    let stuck = stuck(constraints, at, &columns);
    if stuck.is_empty() {
        return first;
    }
    let mut best: Option<(f64, Solved)> = None;
    let mut tried = vec![false; placements.len()];
    for &k in &stuck {
        let c = &constraints[k];
        for i in [c.second, c.first] {
            if columns[i].is_none() || tried[i] {
                continue;
            }
            tried[i] = true;
            for m in free_motions(at, constraints, &stuck, i, &columns) {
                for sign in [1.0, -1.0] {
                    let mut start = at.clone();
                    let x: Vec<f64> = m.iter().map(|v| sign * NUDGE * v).collect();
                    start[i] = twisted(&at[i], &x);
                    let s = descend(&start, fixed, constraints, weights, Moves::All);
                    if !s.converged {
                        continue;
                    }
                    let moved = change(placements, &s.placements, fixed, weights);
                    if best.as_ref().is_none_or(|(b, _)| moved < b - 1e-9) {
                        best = Some((moved, s));
                    }
                }
            }
        }
    }
    best.map(|(_, s)| s).unwrap_or(first)
}

/// The constraints with a row not met that nothing moves: its slope
/// nought where it is.
fn stuck(
    constraints: &[Constraint],
    placements: &[Placement],
    columns: &[Option<usize>],
) -> Vec<usize> {
    constraints
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            let r = c.residual(placements);
            if r.iter().all(|x| x.abs() <= MET) {
                return false;
            }
            rows_of(c, placements, columns)
                .iter()
                .zip(&r)
                .any(|(row, x)| x.abs() > MET && row.iter().all(|(_, v)| v.abs() < STUCK))
        })
        .map(|(k, _)| k)
        .collect()
}

/// The twists of component `i` the constraints but `held` leave it free to
/// make, the others where they are: orthonormal, in scaled twists.
fn free_motions(
    placements: &[Placement],
    constraints: &[Constraint],
    held: &[usize],
    i: usize,
    columns: &[Option<usize>],
) -> Vec<[f64; 6]> {
    let Some(base) = columns[i] else {
        return Vec::new();
    };
    let dot = |a: &[f64; 6], b: &[f64; 6]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let take_off = |u: &mut [f64; 6], basis: &[[f64; 6]]| {
        for _ in 0..2 {
            for b in basis {
                let f = dot(u, b);
                for (x, y) in u.iter_mut().zip(b) {
                    *x -= f * y;
                }
            }
        }
    };
    let mut spanned: Vec<[f64; 6]> = Vec::new();
    for (k, c) in constraints.iter().enumerate() {
        if held.contains(&k) || (c.first != i && c.second != i) {
            continue;
        }
        for row in rows_of(c, placements, columns) {
            let mut mine = [0.0; 6];
            for (col, v) in row {
                if (base..base + 6).contains(&col) {
                    mine[col - base] = v;
                }
            }
            if mine.iter().all(|v| *v == 0.0) {
                continue;
            }
            take_off(&mut mine, &spanned);
            let n = dot(&mine, &mine).sqrt();
            if n > 1e-9 {
                spanned.push(mine.map(|x| x / n));
            }
        }
    }
    let mut free: Vec<[f64; 6]> = Vec::new();
    for q in 0..6 {
        let mut u = [0.0; 6];
        u[q] = 1.0;
        let both: Vec<[f64; 6]> = spanned.iter().chain(&free).copied().collect();
        take_off(&mut u, &both);
        let n = dot(&u, &u).sqrt();
        if n > 1e-6 {
            free.push(u.map(|x| x / n));
        }
    }
    free
}

/// How far the components not `fixed` went, a turn weighed as the solve
/// weighs it (`TURN_SCALE`), each by its weight, squared.
fn change(before: &[Placement], after: &[Placement], fixed: &[bool], weights: &[f64]) -> f64 {
    before
        .iter()
        .zip(after)
        .zip(fixed)
        .enumerate()
        .filter(|(_, (_, f))| !**f)
        .map(|(i, ((p, q), _))| {
            let c = p.rotation().dot(q.rotation()).abs().min(1.0);
            let angle = 2.0 * c.acos();
            let d =
                (q.translation() - p.translation()).length_squared() + (angle * TURN_SCALE).powi(2);
            d * weight_of(weights, i).powi(2)
        })
        .sum()
}

/// What a descent may do to the components it moves.
#[derive(Clone, Copy, PartialEq)]
enum Moves {
    /// Turn them and move them.
    All,
    /// Move them, each keeping the way it faces.
    Slide,
}

/// Damped Gauss-Newton from `placements`, the least change each step, each
/// component's weighed by `weights` (its columns scaled down by it, the step
/// solved there and scaled back: the least weighed change).
fn descend(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    weights: &[f64],
    moves: Moves,
) -> Solved {
    let free: Vec<usize> = (0..placements.len()).filter(|&i| !fixed[i]).collect();
    // each column's weight, where any is other than 1
    let col_weight: Option<Vec<f64>> =
        free.iter().any(|&i| weight_of(weights, i) != 1.0).then(|| {
            free.iter()
                .flat_map(|&i| [weight_of(weights, i); 6])
                .collect()
        });
    let mut p = placements.to_vec();
    let norm = |r: &[f64]| r.iter().map(|x| x * x).sum::<f64>().sqrt();
    let mut r = residuals(constraints, &p);
    if free.is_empty() || r.is_empty() {
        return Solved {
            converged: r.iter().all(|x| x.abs() <= MET),
            placements: p,
        };
    }
    let columns = columns(&free, placements.len());
    let n = free.len() * 6;
    // which rows hold something new, found once it is met
    let mut holding: Option<Vec<usize>> = None;
    for _ in 0..60 {
        if r.iter().all(|x| x.abs() <= POLISH) {
            break;
        }
        let mut j = jacobian(constraints, &p, &columns);
        if moves == Moves::Slide {
            // a component's columns: its turns, then its moves
            for row in &mut j {
                row.retain(|(c, _)| c % 6 >= 3);
            }
        }
        if let Some(w) = &col_weight {
            for row in &mut j {
                for (c, x) in row.iter_mut() {
                    *x /= w[*c];
                }
            }
        }
        // the least change: (Jᵀ J + μ) x = -Jᵀ r, μ a hair (it is
        // Jᵀ (J Jᵀ + μ)⁻¹ (-r), over the components, not the rows), then
        // what rounding left where the mates leave things free taken off.
        //
        // That hair keeps a step sane far from the answer, but what it damps it
        // never mends: a long chain's slowest bend weighs less than it, and such
        // a chain stops with each mate met and its far end out of true. So once
        // met, the rest is done with next to no hair, on only the rows that hold
        // something new: one that nearly repeats another, a hair out (a file's
        // digits, a redundant mate), would ask for a step as large as it is
        // nearly repeated. Everything that reaches [`POLISH`] the plain way
        // never gets here.
        let met = r.iter().all(|x| x.abs() <= MET);
        if met && holding.is_none() {
            let mut basis = Basis::new(n);
            holding = Some((0..j.len()).filter(|&k| basis.add(&j[k])).collect());
        }
        let rows: Vec<usize> = match (met, &holding) {
            (true, Some(h)) => h.clone(),
            _ => (0..j.len()).collect(),
        };
        let j: Vec<Row> = rows.iter().map(|&k| j[k].clone()).collect();
        let hair = if met { 1e-14 } else { 1e-10 };
        let Some((ldl, mu)) = damped_normal(&j, n, hair) else {
            break;
        };
        let mut jtr = vec![0.0; n];
        for (row, &k) in j.iter().zip(&rows) {
            for &(c, x) in row {
                jtr[c] -= x * r[k];
            }
        }
        let step = ldl.solve(&jtr);
        let leak = free_part(&ldl, mu, &step);
        let mut step: Vec<f64> = step.iter().zip(&leak).map(|(s, l)| s - l).collect();
        if let Some(w) = &col_weight {
            for (s, w) in step.iter_mut().zip(w) {
                *s /= w;
            }
        }
        // halve the step until it helps
        let before = norm(&r);
        let mut t = 1.0;
        let mut taken = false;
        for _ in 0..12 {
            let mut q = p.clone();
            for (k, &i) in free.iter().enumerate() {
                let x: Vec<f64> = step[k * 6..k * 6 + 6].iter().map(|s| s * t).collect();
                q[i] = twisted(&p[i], &x);
            }
            let rq = residuals(constraints, &q);
            if norm(&rq) < before {
                p = q;
                r = rq;
                taken = true;
                break;
            }
            t *= 0.5;
        }
        if !taken {
            break;
        }
    }
    Solved {
        converged: r.iter().all(|x| x.abs() <= MET),
        placements: p,
    }
}

/// How defined an assembly is after its solve.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Analysis {
    /// Each component's degrees of freedom left (0 for fixed ones): what it
    /// can do, moving what it is mated to if need be, so a link far down a
    /// hinged chain counts a plane's three though the chain has a turn a
    /// link.
    pub dof: Vec<u8>,
    /// How free the assembly is as a whole: the independent ways it can
    /// move (the Jacobian's null space), a turn a link on that chain.
    pub free: u32,
    /// How many of those move all that is not fixed as one piece: the six where
    /// nothing holds any of it to what is.
    pub whole: u32,
    /// How much of the assembly's freedom each constraint takes, given those
    /// before it: fewer than its rows and it is redundant in part.
    pub holds: Vec<u32>,
    /// Constraints that add nothing the ones before them do not hold.
    pub redundant: Vec<usize>,
    /// Constraints not met: they conflict.
    pub conflicting: Vec<usize>,
    /// Something inside a flexible sub-assembly is not where that one's own
    /// mates have it ([`Bodies::analyse`]).
    pub inside: bool,
}

impl Analysis {
    pub fn total(&self) -> u32 {
        self.dof.iter().map(|d| *d as u32).sum()
    }

    pub fn definition(&self, mates: &[ObjectName], components: usize) -> Definition {
        if components == 0 {
            Definition::Empty
        } else if !self.conflicting.is_empty() {
            Definition::Over {
                mates: self
                    .conflicting
                    .iter()
                    .filter_map(|&i| mates.get(i).cloned())
                    .collect(),
            }
        } else if self.free > 0 {
            // the independent ways it can move, as the status bar says it:
            // a hinged chain has a turn a link, though each link, moving what
            // it is mated to, can do more (`dof`)
            Definition::Under { dof: self.free }
        } else {
            Definition::Fully
        }
    }
}

/// A mate's equations on the assembly's components, from its two entities
/// (each in its own component's frame) and, for a lock, where the second
/// component sits relative to the first; or why not. The mock kernel
/// solves with it, and the app drags with it without waiting for the
/// kernel.
pub fn constraint_of(
    a: &Assembly,
    m: &Mate,
    first: &Entity,
    second: &Entity,
    relative: Placement,
) -> Result<Constraint, cad_words::Text> {
    // the assembly's own planes, axes and origin are one past the
    // components (`Assembly::solver_bodies`); a pattern's copy solves as its
    // seed, its step after it as the two are placed now
    let side = |n: &ObjectName| -> Option<(usize, Option<Placement>)> {
        match a.component(n).and_then(|c| Some((c, c.pattern.as_ref()?))) {
            Some((copy, x)) => {
                let seed = a.component(&x.seed)?;
                let step = copy.placement.then(&seed.placement.inverse());
                Some((a.solver_index(&x.seed)?, Some(step)))
            }
            None => Some((a.solver_index(n)?, None)),
        }
    };
    let (Some((i, first_step)), Some((j, second_step))) =
        (side(&m.first.component), side(&m.second.component))
    else {
        return Err(words::A_COMPONENT_IS_GONE.into());
    };
    if i == j && (first_step.is_some() || second_step.is_some()) {
        return Err(COPY_OF_ITSELF.into());
    }
    constraint_between(
        m,
        first,
        second,
        relative,
        (i, first_step),
        (j, second_step),
    )
}

/// [`constraint_of`] between two bodies, by their indices, each with its step
/// where it is a pattern's copy.
fn constraint_between(
    m: &Mate,
    first: &Entity,
    second: &Entity,
    relative: Placement,
    (i, first_step): (usize, Option<Placement>),
    (j, second_step): (usize, Option<Placement>),
) -> Result<Constraint, cad_words::Text> {
    let params = MateParams {
        value: m.value.unwrap_or(0.0),
        flip: m.flip,
        relative,
        align: m.kind.has_alignment().then_some(m.align),
        align_axes: m.align_axes,
    };
    let (equations, limit) = match &m.limits {
        Some(limits) if m.kind.has_value() => {
            limits.check(m.kind).map_err(LimitsError::text)?;
            limited(m.kind, first, second, &params, limits).map_err(|e| e.text())?
        }
        _ => (
            equations(m.kind, first, second, &params).map_err(|e| e.text())?,
            None,
        ),
    };
    Ok(Constraint {
        first: i,
        second: j,
        equations,
        first_step,
        second_step,
        limit,
    })
}

/// A Distance's or an Angle's equations when it has limits: what it holds
/// always (two faces a distance apart stay parallel), and what it holds at an
/// end of its reach.
pub fn limited(
    kind: MateKind,
    a: &Entity,
    b: &Entity,
    params: &MateParams,
    limits: &Limits,
) -> Result<(Vec<Equation>, Option<Limit>), MateError> {
    let reach = |what: Reach| {
        Some(Limit {
            what,
            least: limits.least,
            most: limits.most,
        })
    };
    if kind == MateKind::Angle {
        // refused as the mate held at one angle is
        let at = MateParams {
            value: 90.0,
            ..*params
        };
        equations(kind, a, b, &at)?;
        let x = Dir::new(Side::First, a.direction().unwrap_or(DVec3::Z));
        let y = Dir::new(Side::Second, b.direction().unwrap_or(DVec3::Z));
        let crossed = (a.class() == Class::Plane) != (b.class() == Class::Plane);
        return Ok((
            vec![],
            reach(match &limits.about {
                Some(t) => Reach::Turn {
                    a: x,
                    b: y,
                    axis: Dir::new(Side::First, DVec3::from_array(t.direction)),
                    sign: if params.flip { -1.0 } else { 1.0 },
                    crossed,
                },
                None => Reach::Between {
                    a: x,
                    b: y,
                    crossed,
                },
            }),
        ));
    }
    // held a millimetre off, the equation that says how far says what is round
    // on the two as well
    let at = MateParams {
        value: 1.0,
        ..*params
    };
    let mut all = equations(kind, a, b, &at)?;
    let far = all.iter().position(|e| {
        matches!(
            e,
            Equation::OnPlane { .. } | Equation::FromLine { .. } | Equation::Apart { .. }
        )
    });
    let Some(far) = far.map(|k| all.remove(k)) else {
        return Ok((all, None));
    };
    let sign = if params.flip { -1.0 } else { 1.0 };
    let what = match far {
        Equation::OnPlane {
            p,
            origin,
            normal,
            offset,
        } => Reach::Off {
            p,
            origin,
            normal,
            sign,
            less: offset * sign - 1.0,
        },
        Equation::FromLine {
            p,
            origin,
            direction,
            distance,
        } => Reach::FromLine {
            p,
            origin,
            direction,
            less: distance - 1.0,
        },
        Equation::Apart { a, b, distance } => Reach::Apart {
            a,
            b,
            less: distance - 1.0,
        },
        _ => unreachable!("one of the three, by the search above"),
    };
    // these have no other side to go to
    if !matches!(what, Reach::Off { .. })
        && [limits.least, limits.most]
            .iter()
            .flatten()
            .any(|v| *v < 0.0)
    {
        return Err(MateError::Negative);
    }
    Ok((all, reach(what)))
}

/// What `second` can only turn about against `first`, as the other constraints
/// leave the two: the axis in `first`'s frame, square to both directions. None
/// where they turn about more than one axis, or not at all.
pub fn turning_between(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    of: &Constraint,
    directions: (DVec3, DVec3),
) -> Option<Turning> {
    let (first, second) = of.sides(placements);
    let (x, y) = (first.vector(directions.0), second.vector(directions.1));
    let kept = |axis: DVec3, point: DVec3| {
        let square = axis.dot(x).abs() < 1e-4 && axis.dot(y).abs() < 1e-4;
        square.then(|| {
            // the way that makes the angle now a positive one
            let axis = if turn_about(x, y, axis) < -1e-9 {
                -axis
            } else {
                axis
            };
            Turning {
                point: first.inverse().point(point).to_array(),
                direction: first.rotation().inverse().mul_vec3(axis).to_array(),
            }
        })
    };
    let free: Vec<usize> = (0..placements.len()).filter(|&i| !fixed[i]).collect();
    let columns = columns(&free, placements.len());
    let mut basis = Basis::new(free.len() * 6);
    for c in constraints {
        for row in rows_of(c, placements, &columns) {
            basis.add(&row);
        }
    }
    // a pattern's copy moves as its seed does, turned by the step
    let step = |i: usize| match i {
        0 => of.first_step,
        _ => of.second_step,
    };
    let origins = [first.translation(), second.translation()];
    // the free motions, mixed a few ways: where the one turns about the other
    // the same way in each, that is the only way it can
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut only: Option<(DVec3, DVec3)> = None;
    let twist = |m: &[f64], i: usize| match columns[i] {
        Some(k) => (
            DVec3::new(m[k], m[k + 1], m[k + 2]) / TURN_SCALE,
            DVec3::new(m[k + 3], m[k + 4], m[k + 5]),
        ),
        None => (DVec3::ZERO, DVec3::ZERO),
    };
    let base = second.translation();
    let mut many = false;
    for _ in 0..SAMPLES {
        let m = basis.motion(|| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 32) as f64 / (1u64 << 32) as f64 - 0.5
        });
        // at the second's origin, in the assembly
        let at = |i: usize, component: usize| {
            let (w, v) = twist(&m, component);
            let turned = |d: DVec3| step(i).map_or(d, |s| s.rotation() * d);
            let (w, v) = (turned(w), turned(v));
            (w, v + w.cross(base - origins[i]))
        };
        let ((w1, v1), (w2, v2)) = (at(0, of.first), at(1, of.second));
        let (w, v) = (w2 - w1, v2 - v1);
        let Some(axis) = w.try_normalize().filter(|_| w.length() > 1e-9) else {
            continue;
        };
        let point = base + w.cross(v) / w.length_squared();
        match only {
            None => only = Some((axis, point)),
            Some((a, _)) if a.cross(axis).length() > 1e-6 => many = true,
            Some(_) => {}
        }
    }
    if let Some((axis, point)) = only.filter(|_| !many) {
        return kept(axis, point);
    }
    // free to turn every way: about what the angle between them is now
    let axis = x
        .cross(y)
        .try_normalize()
        .filter(|_| x.cross(y).length() > 1e-6)?;
    kept(axis, base)
}

/// A mate between a pattern's seed and its copy, or two of its copies: the
/// pattern places both from the seed, so it holds nothing either can move.
pub const COPY_OF_ITSELF: cad_words::Msg = words::A_PATTERN_PLACES_ITS_COPIES_AFTER;

/// Counts what the constraints leave each component free to do, which of
/// them add nothing (redundant) and which are not met (conflicting), at
/// the placements given (solved first).
pub fn analyse(placements: &[Placement], fixed: &[bool], constraints: &[Constraint]) -> Analysis {
    let f = scale_for(constraints);
    if f == 1.0 {
        return analyse_at_scale(placements, fixed, constraints);
    }
    let (p, c) = scaled(placements, constraints, f);
    analyse_at_scale(&p, fixed, &c)
}

fn analyse_at_scale(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
) -> Analysis {
    let n = placements.len();
    let free: Vec<usize> = (0..n).filter(|&i| !fixed[i]).collect();
    let mut dof = vec![0u8; n];
    let unmet: Vec<usize> = constraints
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.met(placements, MET * 10.0))
        .map(|(i, _)| i)
        .collect();
    if free.is_empty() {
        let redundant = (0..constraints.len())
            .filter(|i| !unmet.contains(i))
            .collect();
        return Analysis {
            dof,
            free: 0,
            whole: 0,
            holds: vec![0; constraints.len()],
            redundant,
            conflicting: unmet,
            inside: false,
        };
    }
    let columns = columns(&free, n);
    let ncols = free.len() * 6;
    // the constraints that hold nothing the ones before them do not
    let mut dependent = Vec::new();
    let mut basis = Basis::new(ncols);
    let mut holds = Vec::with_capacity(constraints.len());
    let mut whole = Together::new(placements, &free);
    for (ci, c) in constraints.iter().enumerate() {
        let mut held = 0;
        // one between two that move, no pattern's step in it, lets both go
        // together anywhere
        let anchors =
            fixed[c.first] || fixed[c.second] || c.first_step.is_some() || c.second_step.is_some();
        for row in rows_of(c, placements, &columns) {
            if anchors {
                whole.hold(&row, placements, &free);
            }
            held += u32::from(basis.add(&row));
        }
        holds.push(held);
        // one with limits holds something at their ends, whatever it adds now
        if held == 0 && c.limit.is_none() {
            dependent.push(ci);
        }
    }
    // what over-defines is a later mate asking again for what earlier
    // ones hold, differently (the one added is flagged, not the
    // ones it fights); unmet without one, they all are
    let culprits: Vec<usize> = unmet
        .iter()
        .copied()
        .filter(|i| dependent.contains(i))
        .collect();
    let conflicting = if culprits.is_empty() { unmet } else { culprits };
    let redundant: Vec<usize> = dependent
        .into_iter()
        .filter(|i| !conflicting.contains(i))
        .collect();
    // a component's freedom: how many of its six twists the assembly's free
    // motions move, counted on a few motions at random (each is every free
    // motion in some mix, so they show every twist any of them moves; asking
    // each one apart is the square of the assembly)
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let samples: Vec<Vec<f64>> = (0..SAMPLES)
        .map(|_| {
            basis.motion(|| {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (seed >> 32) as f64 / (1u64 << 32) as f64 - 0.5
            })
        })
        .collect();
    let floor = samples.iter().flatten().fold(0.0f64, |w, x| w.max(x.abs())) * 1e-11;
    for (k, &i) in free.iter().enumerate() {
        let m = std::array::from_fn(|q| std::array::from_fn(|s| samples[s][k * 6 + q]));
        dof[i] = twists_rank(m, floor);
    }
    Analysis {
        free: (ncols - basis.rank()) as u32,
        whole: whole.left(),
        dof,
        holds,
        redundant,
        conflicting,
        inside: false,
    }
}

/// Solves, and when mates conflict solves again without the ones that
/// over-define, so they leave the others met and the components where
/// those put them (the assembly kept and the mate flagged);
/// then counts.
pub fn solve_and_analyse(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
) -> (Solved, Analysis) {
    solve_and_analyse_preferring(placements, fixed, constraints, None)
}

/// As [`solve_and_analyse`], `mover` (when given) going first
/// ([`solve_preferring`]): a new mate's first pick, a component let go.
pub fn solve_and_analyse_preferring(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    mover: Option<usize>,
) -> (Solved, Analysis) {
    let solve = |p: &[Placement], f: &[bool], c: &[Constraint]| match mover {
        Some(m) => solve_preferring(p, f, c, m),
        None => solve(p, f, c),
    };
    let solved = solve(placements, fixed, constraints);
    let analysis = analyse(&solved.placements, fixed, constraints);
    if analysis.conflicting.is_empty() {
        return (solved, analysis);
    }
    let (again, out) =
        without_conflicts(placements, fixed, constraints, &solved, &analysis, &solve);
    let mut analysis2 = analyse(&again.placements, fixed, constraints);
    // what had to go to solve the rest: the rest is met now
    analysis2.conflicting = out;
    analysis2
        .redundant
        .retain(|i| !analysis2.conflicting.contains(i));
    (again, analysis2)
}

/// How many solves a search for what conflicts may take before it settles
/// for all that is not met.
const CONFLICT_SOLVES: usize = 64;

/// The solve [`without_conflicts`] is handed: the placements, which of them
/// are fixed and the constraints in, what they solve to out.
type Solver<'a> = dyn Fn(&[Placement], &[bool], &[Constraint]) -> Solved + 'a;

/// The fewest mates, newest first, without which the rest solve: a mate
/// asking for what earlier ones hold, differently, is the one flagged, not
/// the ones it fights, and the least squares a solve leaves
/// among mates that fight is no guide to which it is. Those not met are
/// tried newest first, one at a time, and with them the newer ones of a
/// component one of them is on: a solve can meet the mate that does not go
/// with the rest and leave an earlier one not met (a distance between planes
/// that point the other way than a concentric mate turned them). When no one alone frees the rest, the newest not met
/// goes and the search goes on. Past [`CONFLICT_SOLVES`], all not met go, as
/// the first look said.
fn without_conflicts(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    solved: &Solved,
    first: &Analysis,
    solve: &Solver<'_>,
) -> (Solved, Vec<usize>) {
    let without = |out: &[usize]| -> Solved {
        let kept: Vec<Constraint> = constraints
            .iter()
            .enumerate()
            .filter(|(i, _)| !out.contains(i))
            .map(|(_, c)| c.clone())
            .collect();
        solve(placements, fixed, &kept)
    };
    let mut out: Vec<usize> = vec![];
    let mut last = solved.clone();
    let mut solves = 0;
    loop {
        // those not met where the rest leave them, newest first
        let mut unmet: Vec<usize> = constraints
            .iter()
            .enumerate()
            .filter(|(i, c)| !out.contains(i) && !c.met(&last.placements, MET * 10.0))
            .map(|(i, _)| i)
            .collect();
        unmet.reverse();
        let Some(&newest) = unmet.first() else {
            out.sort_unstable();
            return (last, out);
        };
        let mut freed = None;
        for k in fighting(&unmet, fixed, constraints, &out) {
            solves += 1;
            if solves > CONFLICT_SOLVES {
                let all = first.conflicting.clone();
                return (without(&all), all);
            }
            let mut trial = out.clone();
            trial.push(k);
            let s = without(&trial);
            if s.converged {
                freed = Some((k, s));
                break;
            }
        }
        match freed {
            Some((k, s)) => {
                out.push(k);
                out.sort_unstable();
                return (s, out);
            }
            None => {
                out.push(newest);
                last = without(&out);
            }
        }
    }
}

/// The constraints not met and those added after the first of them on a
/// component that moves and one of them is on, but those `out`, newest first.
fn fighting(
    unmet: &[usize],
    fixed: &[bool],
    constraints: &[Constraint],
    out: &[usize],
) -> Vec<usize> {
    let on = |c: &Constraint| [c.first, c.second];
    let moves = |i: usize| fixed.get(i) == Some(&false);
    let touched: Vec<usize> = unmet
        .iter()
        .flat_map(|&k| on(&constraints[k]))
        .filter(|&i| moves(i))
        .collect();
    let first = unmet.iter().copied().min().unwrap_or(0);
    let mut all: Vec<usize> = (first..constraints.len())
        .filter(|k| {
            !out.contains(k)
                && (unmet.contains(k) || on(&constraints[*k]).iter().any(|i| touched.contains(i)))
        })
        .collect();
    all.reverse();
    all
}

/// Which of the mates the mate at `which` cannot be met with, each alone: the
/// ones without any one of which it and the rest solve. Looked for among those
/// its components are on, through the ones that move, nearest first; none
/// where it takes more than one of them to make way for it.
pub fn disagrees_with(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    which: usize,
) -> Vec<usize> {
    let moves = |i: usize| fixed.get(i) == Some(&false);
    let on = |k: usize| [constraints[k].first, constraints[k].second];
    // those that share a component that moves with it, then with those
    let mut order: Vec<usize> = vec![which];
    let mut at = 0;
    while at < order.len() {
        let here: Vec<usize> = on(order[at]).into_iter().filter(|&i| moves(i)).collect();
        for k in 0..constraints.len() {
            if !order.contains(&k) && on(k).iter().any(|i| here.contains(i)) {
                order.push(k);
            }
        }
        at += 1;
    }
    // where they stand, and each one that moves turned a little: a mate that
    // asks two faces turned exactly against each other to face the same way
    // has no slope to follow from there, and a solve from it goes nowhere
    let turned: Vec<Placement> = placements
        .iter()
        .enumerate()
        .map(|(i, p)| match moves(i) {
            true => Placement::new(
                DQuat::from_axis_angle(DVec3::new(0.48, 0.6, 0.64), 0.05) * p.rotation(),
                p.translation(),
            ),
            false => *p,
        })
        .collect();
    order
        .into_iter()
        .skip(1)
        .take(CONFLICT_SOLVES)
        .filter(|&k| {
            let kept: Vec<Constraint> = constraints
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != k)
                .map(|(_, c)| c.clone())
                .collect();
            solve(placements, fixed, &kept).converged || solve(&turned, fixed, &kept).converged
        })
        .collect()
}

/// How much a turn weighs against a move when a drag can do either: a free
/// component dragged moves, it does not spin; one that can only turn (a
/// hinge) turns.
const PULL_TURN_WEIGHT: f64 = 1000.0;

/// How far `point` (in component `which`'s own frame) is from the line
/// through `origin` along `direction`, across it.
pub fn pull_miss(
    placements: &[Placement],
    which: usize,
    point: DVec3,
    origin: DVec3,
    direction: DVec3,
) -> DVec3 {
    let d = direction.normalize_or_zero();
    let v = placements[which].point(point) - origin;
    v - d * v.dot(d)
}

/// The components a drag of `which` can move: it and those mated to it
/// through others not `fixed` (a fixed one holds what is mated to it).
fn moving_with(which: usize, fixed: &[bool], constraints: &[Constraint]) -> Vec<bool> {
    let mut group = vec![false; fixed.len()];
    group[which] = true;
    let mut grown = true;
    while grown {
        grown = false;
        for c in constraints {
            for (a, b) in [(c.first, c.second), (c.second, c.first)] {
                if group[a] && !group[b] && !fixed[b] {
                    group[b] = true;
                    grown = true;
                }
            }
        }
    }
    group
}

/// A drag of `which` as the solver takes it: everything not moving with it
/// fixed, and only the mates holding what does. The rest stays put
/// whatever its mates say (a mate this solver reads a little differently
/// from the kernel's must not move a part nobody touched).
fn only_moving_with(
    which: usize,
    fixed: &[bool],
    constraints: &[Constraint],
) -> (Vec<bool>, Vec<Constraint>) {
    let group = moving_with(which, fixed, constraints);
    let fixed = group.iter().map(|g| !g).collect();
    let constraints = constraints
        .iter()
        .filter(|c| group[c.first] || group[c.second])
        .cloned()
        .collect();
    (fixed, constraints)
}

/// Solves what moves with `which`, put where it is asked to be: it alone
/// where it alone can meet its mates, the rest held; else what moves with
/// it, the rest as little as it can ([`solve_preferring`]). Nothing that does
/// not move with it moves.
pub fn solve_moving(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    which: usize,
) -> Solved {
    if which >= placements.len() || fixed[which] {
        return solve(placements, fixed, &[]);
    }
    let (fixed, constraints) = only_moving_with(which, fixed, constraints);
    solve_preferring(placements, &fixed, &constraints, which)
}

/// What a drag asks of the component it holds ([`drive`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goal {
    /// `point` (in its own frame) onto the pointer's ray.
    Ray {
        point: DVec3,
        origin: DVec3,
        direction: DVec3,
    },
    /// It at this placement (Rotate Component, a gizmo).
    Place(Placement),
}

impl Goal {
    /// How far `which` is from it: zero where it is met. A ray's miss is the
    /// point across the line (mm); a placement's, the turn to it (in scaled
    /// twists, as the solve weighs them) and the move to it.
    fn miss(&self, placements: &[Placement], which: usize) -> Vec<f64> {
        let at = &placements[which];
        match *self {
            Goal::Ray {
                point,
                origin,
                direction,
            } => pull_miss(placements, which, point, origin, direction)
                .to_array()
                .to_vec(),
            Goal::Place(to) => {
                let q = at.rotation() * to.rotation().inverse();
                let q = if q.w < 0.0 { -q } else { q };
                let turn = q.to_scaled_axis() * TURN_SCALE;
                let d = at.translation() - to.translation();
                vec![turn.x, turn.y, turn.z, d.x, d.y, d.z]
            }
        }
    }

    /// How each of `which`'s scaled twists (turn about x, y, z, then move)
    /// changes the miss: a row per entry of it.
    fn slopes(&self, placements: &[Placement], which: usize) -> Vec<[f64; 6]> {
        match *self {
            Goal::Ray {
                point, direction, ..
            } => {
                let d = direction.normalize_or_zero();
                let at = &placements[which];
                let r = at.point(point) - at.translation();
                let across: [DVec3; 6] = std::array::from_fn(|q| {
                    let mut v = [0.0; 6];
                    v[q] = 1.0;
                    let w = DVec3::new(v[0], v[1], v[2]) / TURN_SCALE;
                    let dp = w.cross(r) + DVec3::new(v[3], v[4], v[5]);
                    dp - d * dp.dot(d)
                });
                (0..3)
                    .map(|i| std::array::from_fn(|q| across[q][i]))
                    .collect()
            }
            Goal::Place(_) => (0..6)
                .map(|i| std::array::from_fn(|q| if q == i { 1.0 } else { 0.0 }))
                .collect(),
        }
    }
}

/// One step of a drive: the components not `fixed` moved, within what the
/// constraints leave free (the null space of their Jacobian), the least that
/// meets the goal to first order, a turn weighing [`PULL_TURN_WEIGHT`] times
/// a move (so it moves where moving can, and turns for the rest) and each
/// component by its weight. Linear: a solve puts them back on the
/// constraints, and turns want more steps. `None` when `which` cannot move.
fn drive_step(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    which: usize,
    goal: &Goal,
    weights: &[f64],
) -> Option<Vec<Placement>> {
    if fixed[which] {
        return None;
    }
    // only what moves with it, and the mates that hold that
    let group = moving_with(which, fixed, constraints);
    let free: Vec<usize> = (0..group.len()).filter(|&i| group[i]).collect();
    let columns = columns(&free, placements.len());
    let k = columns[which]?;
    let e = goal.miss(placements, which);
    let ncols = free.len() * 6;
    let weight = |c: usize| {
        let turn = if c % 6 < 3 { PULL_TURN_WEIGHT } else { 1.0 };
        turn * weight_of(weights, free[c / 6])
    };
    // the rows that hold something (as the analysis finds them), over
    // weighed twists (z = W x): what the mates leave free, turns weighed,
    // is what is square to them (no basis of the free motions: that was
    // dense, and squared in them)
    let mut basis = Basis::new(ncols);
    let mut held: Vec<Row> = Vec::new();
    for c in constraints
        .iter()
        .filter(|c| group[c.first] || group[c.second])
    {
        for row in rows_of(c, placements, &columns) {
            if basis.add(&row) {
                let weighed: Row = row.iter().map(|&(c, x)| (c, x / weight(c))).collect();
                held.push(unit(&weighed));
            }
        }
    }
    // held in every way: what would be left is rounding, and a step along it
    // only costs the solves that show it goes nowhere
    if basis.rank() == ncols {
        return None;
    }
    let held = if held.is_empty() {
        None
    } else {
        Some(damped_normal(&held, ncols, 1e-12)?)
    };
    let free_of = |g: &[f64]| match &held {
        Some((ldl, mu)) => free_part(ldl, *mu, g),
        None => g.to_vec(),
    };
    // how each of the held component's weighed twists changes the miss (G =
    // C W⁻¹, a row per entry of it)
    let slopes = goal.slopes(placements, which);
    let g: Vec<Vec<f64>> = slopes
        .iter()
        .map(|s| {
            let mut gi = vec![0.0; ncols];
            for q in 0..6 {
                gi[k + q] = s[q] / weight(k + q);
            }
            gi
        })
        .collect();
    // the free motions that change it, orthonormal: g's free parts (what is
    // left of a part the mates hold is rounding, dropped: it would be scaled
    // up with the rest where nothing changes the miss)
    let length = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    let floor = 1e-10 * g.iter().map(|gi| length(gi)).fold(0.0, f64::max);
    let mut motions: Vec<Vec<f64>> = Vec::new();
    for gi in &g {
        let mut u = free_of(gi);
        for _ in 0..2 {
            for b in &motions {
                let f: f64 = u.iter().zip(b).map(|(x, y)| x * y).sum();
                for (x, y) in u.iter_mut().zip(b) {
                    *x -= f * y;
                }
            }
        }
        let n = length(&u);
        if n > floor {
            motions.push(u.iter().map(|x| x / n).collect());
        }
    }
    let m = g.len();
    // each motion's change of the miss, a row per motion
    let a: Vec<Vec<f64>> = motions
        .iter()
        .map(|b| {
            g.iter()
                .map(|gi| {
                    gi[k..k + 6]
                        .iter()
                        .zip(&b[k..k + 6])
                        .map(|(x, y)| x * y)
                        .sum::<f64>()
                })
                .collect()
        })
        .collect();
    // the least motion meeting the goal: Aᵀ (A Aᵀ)⁻¹ (-e), A Aᵀ square in
    // the miss's entries, scaled by its trace (a hinge's turn alone moves a
    // point little) and damped a hair for what nothing changes
    let aat: Vec<Vec<f64>> = (0..m)
        .map(|i| {
            (0..m)
                .map(|j| a.iter().map(|ai| ai[i] * ai[j]).sum())
                .collect()
        })
        .collect();
    let trace: f64 = (0..m).map(|i| aat[i][i]).sum();
    if trace < 1e-30 {
        return None;
    }
    let scaled: Vec<Vec<f64>> = aat
        .iter()
        .enumerate()
        .map(|(i, row)| {
            row.iter()
                .enumerate()
                .map(|(j, x)| x / trace + if i == j { 1e-9 } else { 0.0 })
                .collect()
        })
        .collect();
    let y = solve_square(scaled, e.iter().map(|x| -x / trace).collect())?;
    let mut step = vec![0.0; ncols];
    for (ai, b) in a.iter().zip(&motions) {
        let coef: f64 = ai.iter().zip(&y).map(|(p, q)| p * q).sum();
        for (s, x) in step.iter_mut().zip(b) {
            *s += coef * x;
        }
    }
    let mut out = placements.to_vec();
    for (kk, &i) in free.iter().enumerate() {
        let x: Vec<f64> = (0..6)
            .map(|q| step[kk * 6 + q] / weight(kk * 6 + q))
            .collect();
        out[i] = twisted(&placements[i], &x);
    }
    Some(out)
}

/// How near a drive must bring its goal to stop: a tenth of a micrometre
/// across a ray, or as much of a placement.
const DRIVEN: f64 = 1e-4;

/// Steps of [`drive_step`], each solved back onto the constraints (each
/// component's change weighed by `weights`), until the goal comes no nearer.
fn drive_with(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    which: usize,
    goal: &Goal,
    weights: &[f64],
) -> Vec<Placement> {
    let mut p = placements.to_vec();
    let norm = |v: Vec<f64>| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    // a step that came off its mates is no step, however near it landed
    let off = |at: &[Placement]| {
        constraints
            .iter()
            .flat_map(|c| c.residual(at))
            .fold(0.0f64, |w, r| w.max(r.abs()))
    };
    for _ in 0..4 {
        let before = norm(goal.miss(&p, which));
        if before < DRIVEN {
            break;
        }
        let Some(moved) = drive_step(&p, fixed, constraints, which, goal, weights) else {
            break;
        };
        let solved = solve_weighed(&moved, fixed, constraints, weights).placements;
        if off(&solved) > off(&p).max(MET) {
            break;
        }
        let now = norm(goal.miss(&solved, which));
        // what comes no nearer is not taken: a pointer held still moves
        // nothing (a part turned on and on under one)
        if now > before - DRIVEN {
            break;
        }
        p = solved;
    }
    p
}

/// A drag of `which` toward `goal`, everything else moving as little as it can
/// (dragging one part turned another on and on). First `which` alone,
/// everything else held: where its own freedom takes it there, nothing else
/// moves at all. What it cannot reach alone, what moves with it then helps
/// with, each of those weighing [`OTHERS_WEIGHT`] against it. Nothing that does
/// not move with it ever moves (a mate this solver reads a little differently
/// from another engine's must not move a part nobody touched).
pub fn drive(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    which: usize,
    goal: Goal,
) -> Vec<Placement> {
    within_limits(placements, constraints, &|c, held| {
        // a drive goes along what its mates leave free: one stopped at a limit
        // is brought to it first
        let start = match held {
            true => solve_moving(placements, fixed, c, which).placements,
            false => placements.to_vec(),
        };
        let placements = drive_free(&start, fixed, c, which, goal);
        Solved {
            converged: c.iter().all(|c| c.met(&placements, MET)),
            placements,
        }
    })
    .placements
}

/// [`drive`], the constraints without limits.
fn drive_free(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    which: usize,
    goal: Goal,
) -> Vec<Placement> {
    let p = placements.to_vec();
    if which >= p.len() || fixed[which] {
        return p;
    }
    let (fixed, constraints) = &only_moving_with(which, fixed, constraints);
    let (fixed, constraints) = (fixed.as_slice(), constraints.as_slice());
    let alone: Vec<bool> = (0..p.len()).map(|i| i != which).collect();
    let p = drive_with(&p, &alone, constraints, which, &goal, &[]);
    let miss = goal
        .miss(&p, which)
        .iter()
        .map(|x| x * x)
        .sum::<f64>()
        .sqrt();
    if miss < DRIVEN || fixed.iter().filter(|f| !**f).count() < 2 {
        return p;
    }
    drive_with(
        &p,
        fixed,
        constraints,
        which,
        &goal,
        &preferring(p.len(), which),
    )
}

/// A drag: `point` (in component `which`'s own frame) brought as near the
/// pointer's ray (`origin`, `direction`) as the constraints allow, so what was
/// grabbed stays under the pointer. A target on a plane facing the camera,
/// solved, fell short of the pointer by the cosine squared of how steeply the
/// free direction runs into the screen (the drag felt elastic). [`drive`] toward
/// the ray.
pub fn pull(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    which: usize,
    point: DVec3,
    origin: DVec3,
    direction: DVec3,
) -> Vec<Placement> {
    drive(
        placements,
        fixed,
        constraints,
        which,
        Goal::Ray {
            point,
            origin,
            direction,
        },
    )
}

/// A drag that puts `which` at `to` (Rotate Component, a gizmo, a typed
/// move): [`drive`] toward it, so a component held to another that floats
/// takes that one along where it cannot go alone, and else goes alone.
pub fn place(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    which: usize,
    to: Placement,
) -> Vec<Placement> {
    drive(placements, fixed, constraints, which, Goal::Place(to))
}

/// Where a drag asks a component at `now` to be, `to`, no more than a half turn
/// from it. A limit holds the component while the pointer goes on round, and
/// past a half turn `to` alone reads as asked for from the other side: it would
/// jump to its other limit. `turned` is how far round it is asked to go, kept
/// from one step of the drag to the next (zero as it starts).
pub fn followed(now: &Placement, to: &Placement, turned: &mut DVec3) -> Placement {
    use std::f64::consts::{PI, TAU};
    let mut by = to.rotation() * now.rotation().inverse();
    if by.w < 0.0 {
        by = -by;
    }
    let turn = by.to_scaled_axis();
    let axis = turn
        .try_normalize()
        .or(turned.try_normalize())
        .unwrap_or(DVec3::X);
    let angle = turn.dot(axis);
    let round = angle + ((turned.dot(axis) - angle) / TAU).round() * TAU;
    *turned = axis * round;
    // short of the half turn itself, which is as near either way round
    let most = PI * 0.95;
    if round.abs() <= most {
        return *to;
    }
    let by = DQuat::from_axis_angle(axis, most.copysign(round));
    Placement::new(by * now.rotation(), to.translation())
}

/// `which` at `to` and nothing else moved, where every mate is met so. Asked for
/// by where it is to be, it goes there whatever lies between: [`place`] follows
/// a limited turn the short way, and would stop at a limit on the way to an
/// angle past the half turn that the limits allow.
pub fn stands(
    placements: &[Placement],
    fixed: &[bool],
    constraints: &[Constraint],
    which: usize,
    to: Placement,
) -> Option<Vec<Placement>> {
    if fixed.get(which) != Some(&false) {
        return None;
    }
    let mut there = placements.to_vec();
    there[which] = to;
    (constraints.iter())
        .filter(|c| c.first == which || c.second == which)
        .all(|c| c.met(&there, MET))
        .then_some(there)
}

/// Turns the component of `side` over (half a turn about an axis square
/// to its entity's direction, through its origin) so a mate starts on its
/// other alignment, as FreeCAD's "reverse" does before it solves.
pub fn flip_over(placement: &Placement, entity: &Entity) -> Placement {
    let (Some(d), Some(o)) = (entity.direction(), entity.origin()) else {
        return *placement;
    };
    let d = placement.vector(d).normalize_or_zero();
    let o = placement.point(o);
    let axis = d.any_orthonormal_vector();
    let turn = DQuat::from_axis_angle(axis, std::f64::consts::PI);
    Placement::new(
        turn * placement.rotation(),
        turn * (placement.translation() - o) + o,
    )
}

#[cfg(test)]
mod slope_tests {
    use super::*;

    /// A side on a pattern's copy solves as its seed with the step after it: its rows are the copy's, and their slopes over
    /// the seed's twist are what central differences say, at a step that
    /// turns and moves.
    #[test]
    fn a_copys_side_slopes_over_its_seed() {
        let seed = Placement::new(
            DQuat::from_euler(glam::EulerRot::XYZ, 0.4, -1.1, 0.7),
            DVec3::new(12.0, -30.0, 8.0),
        );
        let other = Placement::new(
            DQuat::from_euler(glam::EulerRot::XYZ, -0.9, 0.3, 2.2),
            DVec3::new(-4.0, 21.0, 17.0),
        );
        let step = Placement::new(
            DQuat::from_axis_angle(DVec3::new(0.3, 0.5, 0.8).normalize(), 1.3),
            DVec3::new(40.0, -7.0, 3.0),
        );
        let c = Constraint {
            first: 0,
            second: 1,
            equations: vec![
                Equation::Coincide {
                    a: Pt {
                        side: Side::First,
                        local: DVec3::new(3.0, -2.0, 9.0),
                    },
                    b: Pt {
                        side: Side::Second,
                        local: DVec3::new(-7.0, 4.0, 1.0),
                    },
                },
                Equation::Parallel {
                    a: Dir::new(Side::First, DVec3::new(0.2, 0.9, -0.4)),
                    b: Dir::new(Side::Second, DVec3::new(-0.6, 0.3, 0.7)),
                },
            ],
            first_step: Some(step),
            second_step: None,
            limit: None,
        };
        // the rows are the copy's, where the copy is
        let plain = Constraint {
            first_step: None,
            ..c.clone()
        };
        assert_eq!(
            c.residual(&[seed, other]),
            plain.residual(&[step.then(&seed), other])
        );
        let columns = [Some(0), None];
        let rows = rows_of(&c, &[seed, other], &columns);
        let h = 1e-5;
        for k in 0..6 {
            let mut x = [0.0; 6];
            x[k] = h;
            let plus = c.residual(&[twisted(&seed, &x), other]);
            x[k] = -h;
            let minus = c.residual(&[twisted(&seed, &x), other]);
            for (row, got) in rows.iter().enumerate() {
                let want = (plus[row] - minus[row]) / (2.0 * h);
                let got = got
                    .iter()
                    .find(|(col, _)| *col == k)
                    .map_or(0.0, |(_, v)| *v);
                assert!(
                    (got - want).abs() < 1e-5,
                    "row {row} column {k}: exact {got}, differences {want}"
                );
            }
        }
    }

    /// Every equation's exact slope is what central differences of its own
    /// rows say, at awkward placements: what `descend` and `analyse` rest on.
    #[test]
    fn exact_slopes_are_the_rows_slopes() {
        let first = Placement::new(
            DQuat::from_euler(glam::EulerRot::XYZ, 0.4, -1.1, 0.7),
            DVec3::new(12.0, -30.0, 8.0),
        );
        let second = Placement::new(
            DQuat::from_euler(glam::EulerRot::XYZ, -0.9, 0.3, 2.2),
            DVec3::new(-4.0, 21.0, 17.0),
        );
        let pa = Pt {
            side: Side::First,
            local: DVec3::new(3.0, -2.0, 9.0),
        };
        let pb = Pt {
            side: Side::Second,
            local: DVec3::new(-7.0, 4.0, 1.0),
        };
        let da = Dir::new(Side::First, DVec3::new(0.2, 0.9, -0.4));
        let db = Dir::new(Side::Second, DVec3::new(-0.6, 0.3, 0.7));
        let cases = [
            Equation::Coincide { a: pa, b: pb },
            Equation::OnPlane {
                p: pb,
                origin: pa,
                normal: da,
                offset: 2.0,
            },
            Equation::OnLine {
                p: pb,
                origin: pa,
                direction: da,
            },
            Equation::FromLine {
                p: pb,
                origin: pa,
                direction: da,
                distance: 5.0,
            },
            Equation::Apart {
                a: pa,
                b: pb,
                distance: 4.0,
            },
            Equation::Parallel { a: da, b: db },
            // the way asked, and the wrong way round
            Equation::Along {
                a: da,
                b: db,
                same: true,
            },
            Equation::Along {
                a: da,
                b: db,
                same: false,
            },
            Equation::Square { a: da, b: db },
            Equation::Cosine {
                a: da,
                b: db,
                cos: 0.5,
            },
            Equation::Lock {
                relative: Placement::new(DQuat::from_rotation_y(0.6), DVec3::new(1.0, 2.0, 3.0)),
            },
        ];
        let h = 1e-5;
        for e in &cases {
            let mut slopes = vec![];
            e.slopes(&first, &second, &mut slopes);
            assert_eq!(slopes.len(), e.rows(), "{e:?}");
            for (which, base) in [(0usize, &first), (1, &second)] {
                for k in 0..6 {
                    let mut x = [0.0; 6];
                    x[k] = h;
                    let plus = twisted(base, &x);
                    x[k] = -h;
                    let minus = twisted(base, &x);
                    let rows = |p: &Placement| {
                        let (a, b) = if which == 0 {
                            (p, &second)
                        } else {
                            (&first, p)
                        };
                        let mut r = vec![];
                        e.eval(a, b, &mut r);
                        r
                    };
                    let (rp, rm) = (rows(&plus), rows(&minus));
                    for row in 0..e.rows() {
                        let want = (rp[row] - rm[row]) / (2.0 * h);
                        let s = slopes[row];
                        // a column is scaled: x's turn is w × TURN_SCALE
                        let (t, m) = if which == 0 {
                            (s[0], s[1])
                        } else {
                            (s[2], s[3])
                        };
                        let t = t / TURN_SCALE;
                        let got = [t.x, t.y, t.z, m.x, m.y, m.z][k];
                        assert!(
                            (got - want).abs() < 1e-5,
                            "{e:?} row {row} of {which} column {k}: exact {got}, differences {want}"
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A broken mate's message goes to the app by its id,
    /// so the app shows it in its language; an older engine's bare string
    /// still reads.
    #[test]
    fn a_broken_mates_message_is_sent_by_id() {
        let message: cad_words::Text = words::A_COMPONENT_IS_GONE.into();
        let status = MateStatus::Broken {
            message: message.clone(),
        };
        let sent = serde_json::to_value(&status).unwrap();
        assert_eq!(sent["message"]["id"].as_str(), message.id());
        let back: MateStatus = serde_json::from_value(sent).unwrap();
        assert_eq!(back, status);
        let older: MateStatus =
            serde_json::from_value(serde_json::json!({"state": "broken", "message": "gone"}))
                .unwrap();
        let MateStatus::Broken { message } = older else {
            panic!("a broken mate reads as broken");
        };
        assert_eq!(message.english(), "gone");
    }

    /// A pattern's copies: along a direction, each the
    /// seed moved, turned as it is; round an axis off the origin, each the
    /// seed turned about it, its own turn with it; equal spacing all round
    /// and over less.
    #[test]
    fn a_patterns_copies_go_along_and_round_turned_as_the_seed() {
        let seed = Placement::new(DQuat::from_rotation_z(0.3), DVec3::new(10.0, 0.0, 0.0));
        let row = PatternHow::Linear {
            spacing: 25.0,
            count: 3,
            rows: None,
        };
        let way = |origin, direction| PatternWay {
            origin,
            direction,
            across: DVec3::X,
        };
        let second = row.step(&way(DVec3::ZERO, DVec3::Y), 2).then(&seed);
        assert!(second.translation().distance(DVec3::new(10.0, 50.0, 0.0)) < 1e-9);
        assert!(second.rotation().angle_between(seed.rotation()) < 1e-12);
        // round the Z axis through (0, 100, 0), a quarter at a time
        let ring = PatternHow::Circular {
            angle: 90.0,
            count: 4,
            equal: false,
        };
        let centre = DVec3::new(0.0, 100.0, 0.0);
        let first = ring.step(&way(centre, DVec3::Z), 1).then(&seed);
        assert!(first.translation().distance(DVec3::new(100.0, 110.0, 0.0)) < 1e-9);
        let turned = DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2) * seed.rotation();
        assert!(first.rotation().angle_between(turned) < 1e-9);
        // a point of the part goes where the seed's went, turned
        let p = DVec3::new(1.0, 0.0, 0.0);
        let by_seed = seed.point(p);
        let expect =
            centre + DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2) * (by_seed - centre);
        assert!(first.point(p).distance(expect) < 1e-9);
        let all_round = |angle, count| PatternHow::Circular {
            angle,
            count,
            equal: true,
        };
        let q = all_round(360.0, 4).step(&way(DVec3::ZERO, DVec3::Z), 1);
        assert!(
            (q.rotation().angle_between(DQuat::IDENTITY) - std::f64::consts::FRAC_PI_2).abs()
                < 1e-9
        );
        // over 90, three instances: the last at its end
        let q = all_round(90.0, 3).step(&way(DVec3::ZERO, DVec3::Z), 2);
        assert!(
            (q.rotation().angle_between(DQuat::IDENTITY) - std::f64::consts::FRAC_PI_2).abs()
                < 1e-9
        );
    }

    /// A grid: a copy named by its place, so one that stays keeps
    /// its name as either count changes, and one direction's are as they were.
    #[test]
    fn a_grids_copies_keep_their_index_as_its_counts_change() {
        let grid = |count, rows| PatternHow::Linear {
            spacing: 10.0,
            count,
            rows: Some(PatternRows {
                spacing: 7.0,
                count: rows,
            }),
        };
        let of = |h: PatternHow| h.copies(&[]).collect::<Vec<_>>();
        assert_eq!(of(grid(2, 2)), [1, 1000, 1001]);
        assert_eq!(of(grid(3, 2)), [1, 2, 1000, 1001, 1002]);
        assert_eq!(grid(3, 2).total(), 6);
        // one gone from the row, and one past its rows
        assert_eq!(grid(2, 2).skipped(&[1001, 2, 2001, 0, 1001]), [1001]);
        let way = PatternWay {
            direction: DVec3::X,
            across: DVec3::Y,
            ..PatternWay::default()
        };
        let at = grid(3, 2).step(&way, 1002).translation();
        assert!(at.distance(DVec3::new(20.0, 7.0, 0.0)) < 1e-12);
    }

    fn inner_part(name: &str, bodies: &[&str]) -> InnerComponent {
        InnerComponent {
            name: ObjectName::from(name),
            label: name.to_owned(),
            instance: 1,
            part: PartLink::default(),
            placement: Placement::IDENTITY,
            bodies: bodies.len() as u32,
            sub: None,
            own_bodies: if bodies.len() < 2 {
                vec![]
            } else {
                bodies
                    .iter()
                    .map(|b| ComponentBody {
                        own: false,
                        name: ObjectName::from(*b),
                        label: (*b).to_owned(),
                        surface: false,
                    })
                    .collect()
            },
            visible: true,
            hidden: vec![],
            suppressed: false,
            seed: None,
        }
    }

    #[test]
    fn an_items_bodies_are_where_its_mesh_has_them() {
        let mut deep = inner_part("Deep", &[]);
        deep.sub = Some(vec![inner_part("Pin", &["P"]), inner_part("Nut", &["N"])]);
        let top = Component {
            sub: Some(vec![
                inner_part("Two", &["A", "B"]),
                deep,
                inner_part("Gone", &[]),
                inner_part("Last", &["L"]),
            ]),
            ..Component::default()
        };
        let item = |path: &[&str], body: Option<&str>| HiddenItem {
            path: path.iter().map(|n| ObjectName::from(*n)).collect(),
            body: body.map(ObjectName::from),
        };
        assert_eq!(item_bodies(&top, &item(&["Two"], None)), Some(0..2));
        assert_eq!(item_bodies(&top, &item(&["Two"], Some("B"))), Some(1..2));
        assert_eq!(item_bodies(&top, &item(&["Deep"], None)), Some(2..4));
        assert_eq!(item_bodies(&top, &item(&["Deep", "Nut"], None)), Some(3..4));
        // a missing part has none, and takes no place
        assert_eq!(item_bodies(&top, &item(&["Gone"], None)), Some(4..4));
        assert_eq!(item_bodies(&top, &item(&["Last"], None)), Some(4..5));
        assert_eq!(item_bodies(&top, &item(&["Nothing"], None)), None);
        assert_eq!(item_bodies(&top, &item(&["Two"], Some("C"))), None);

        // a part of several bodies, used directly
        let part = Component {
            own_bodies: inner_part("", &["A", "B"]).own_bodies,
            ..Component::default()
        };
        assert_eq!(item_bodies(&part, &item(&[], Some("B"))), Some(1..2));
    }

    fn plane(o: [f64; 3], n: [f64; 3]) -> Entity {
        Entity::Plane {
            origin: DVec3::from_array(o),
            normal: DVec3::from_array(n),
        }
    }

    fn cyl(o: [f64; 3], a: [f64; 3], r: f64) -> Entity {
        Entity::Cylinder {
            origin: DVec3::from_array(o),
            axis: DVec3::from_array(a),
            radius: r,
        }
    }

    fn constraint(kind: MateKind, a: Entity, b: Entity, params: MateParams) -> Constraint {
        Constraint {
            first: 0,
            second: 1,
            equations: equations(kind, &a, &b, &params).unwrap(),
            ..Default::default()
        }
    }

    #[test]
    fn placements_compose_and_invert() {
        let p = Placement::new(
            DQuat::from_axis_angle(DVec3::Z, 0.7),
            DVec3::new(1.0, 2.0, 3.0),
        );
        let q = p.then(&p.inverse());
        assert!(q.near(&Placement::IDENTITY, 1e-12));
        let x = DVec3::new(4.0, -1.0, 2.0);
        assert!((p.inverse().point(p.point(x)) - x).length() < 1e-12);
    }

    #[test]
    fn suggestions_put_the_usual_mate_first() {
        let top = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        let bottom = plane([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let hole = cyl([20.0, 30.0, 0.0], [0.0, 0.0, 1.0], 5.0);
        assert_eq!(suggest(&top, &bottom)[0], MateKind::Coincident);
        assert_eq!(suggest(&top, &hole)[0], MateKind::Tangent);
        assert_eq!(suggest(&hole, &hole)[0], MateKind::Concentric);
        assert_eq!(suggest(&Entity::Whole, &hole), vec![MateKind::Lock]);
        assert_eq!(alignment_now(&top, &bottom), MateAlign::AntiAligned);
    }

    #[test]
    fn a_block_lands_on_a_plate() {
        // plate fixed, its top at z = 10; a block's bottom face mated to it
        let a = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        let b = plane([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let c = constraint(MateKind::Coincident, a, b, MateParams::default());
        let start = Placement::new(
            DQuat::from_axis_angle(DVec3::X, 0.2),
            DVec3::new(30.0, 20.0, 50.0),
        );
        let s = solve(
            &[Placement::IDENTITY, start],
            &[true, false],
            std::slice::from_ref(&c),
        );
        assert!(s.converged);
        let block = s.placements[1];
        assert!((block.point(DVec3::ZERO).z - 10.0).abs() < 1e-6);
        // it slides in the plane and turns about its normal: 3 left
        let an = analyse(&s.placements, &[true, false], &[c]);
        assert_eq!(an.dof, vec![0, 3]);
        assert!(an.redundant.is_empty() && an.conflicting.is_empty());
    }

    /// A drag keeps the grabbed point under the pointer as far as the
    /// mates allow: a block on a plate, grabbed on its top, the pointer's
    /// ray at an isometric slant lands the point on the ray, still on the
    /// plate and not turned (a target on a plane facing the camera fell
    /// short by the cosine squared of the slant); a pin in a hole turns a
    /// quarter turn to follow; a free part moves without turning; a fixed
    /// one stays.
    #[test]
    fn a_drag_keeps_the_grabbed_point_under_the_pointer() {
        let top = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        let bottom = plane([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let c = constraint(MateKind::Coincident, top, bottom, MateParams::default());
        let start = [
            Placement::IDENTITY,
            Placement::new(
                DQuat::from_axis_angle(DVec3::Z, 25f64.to_radians()),
                DVec3::new(30.0, 20.0, 10.0),
            ),
        ];
        let grab = DVec3::new(0.0, 0.0, 20.0);
        let target = DVec3::new(50.0, 10.0, 30.0);
        let view = DVec3::new(1.0, -1.0, 1.0).normalize();
        let origin = target + view * 200.0;
        let fixed = [true, false];
        let moved = pull(
            &start,
            &fixed,
            std::slice::from_ref(&c),
            1,
            grab,
            origin,
            -view,
        );
        assert!((moved[1].point(grab) - target).length() < 1e-4);
        assert!(c.met(&moved, MET * 10.0));
        assert!(moved[1].rotation().angle_between(start[1].rotation()) < 1e-6);
        let still = pull(&start, &[true, true], &[c], 1, grab, origin, -view);
        assert_eq!(still[1], start[1]);

        let hole = cyl([20.0, 30.0, 0.0], [0.0, 0.0, 1.0], 5.0);
        let pin = cyl([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 5.0);
        let cs = [
            constraint(MateKind::Concentric, hole, pin, MateParams::default()),
            constraint(MateKind::Coincident, top, bottom, MateParams::default()),
        ];
        let p = [
            Placement::IDENTITY,
            Placement::translated(DVec3::new(20.0, 30.0, 10.0)),
        ];
        let arm = DVec3::new(20.0, 0.0, 5.0);
        let (origin, down) = (DVec3::new(20.0, 50.0, 100.0), DVec3::NEG_Z);
        let turned = pull(&p, &fixed, &cs, 1, arm, origin, down);
        assert!(pull_miss(&turned, 1, arm, origin, down).length() < 1e-3);
        assert!((turned[1].translation() - p[1].translation()).length() < 1e-6);

        let free = [Placement::new(
            DQuat::from_axis_angle(DVec3::new(1.0, 1.0, 0.0).normalize(), 0.5),
            DVec3::ZERO,
        )];
        let grab = DVec3::new(100.0, 40.0, 0.0);
        let (origin, d) = (DVec3::new(0.0, 0.0, 500.0), DVec3::new(0.2, 0.1, -1.0));
        let moved = pull(&free, &[false], &[], 0, grab, origin, d);
        assert!(pull_miss(&moved, 0, grab, origin, d).length() < 1e-4);
        assert!(moved[0].rotation().angle_between(free[0].rotation()) < 1e-6);
    }

    /// A plate fixed, a floating base mated flat on it, a block mated flat on
    /// the base: [plate, base, block], the block's mate to the base.
    fn stacked() -> (Vec<Placement>, Vec<bool>, Vec<Constraint>) {
        let up = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        let down = plane([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let anti = MateParams {
            align: Some(MateAlign::AntiAligned),
            ..Default::default()
        };
        let on = |first, second| Constraint {
            first,
            second,
            equations: equations(MateKind::Coincident, &up, &down, &anti).unwrap(),
            ..Default::default()
        };
        let p = vec![
            Placement::IDENTITY,
            Placement::translated(DVec3::new(0.0, 0.0, 10.0)),
            Placement::new(DQuat::from_rotation_z(0.3), DVec3::new(15.0, 5.0, 20.0)),
        ];
        (p, vec![true, false, false], vec![on(0, 1), on(1, 2)])
    }

    /// Dragging one part moves the rest as little as it can (dragging A, a
    /// mated B turned on and on): a block on a floating base slides on it
    /// alone, the base not moving at all; asked again for the same, nothing
    /// moves; pulled where it cannot go alone (up, off the base's top), the
    /// base comes along, moving, never turning.
    #[test]
    fn a_drag_moves_the_rest_as_little_as_it_can() {
        let (p, fixed, cs) = stacked();
        let grab = DVec3::new(0.0, 0.0, 10.0);
        let target = DVec3::new(60.0, -40.0, 30.0);
        let view = DVec3::new(1.0, -1.0, 1.0).normalize();
        let origin = target + view * 300.0;
        let moved = pull(&p, &fixed, &cs, 2, grab, origin, -view);
        assert!((moved[2].point(grab) - target).length() < 1e-3);
        assert_eq!(moved[1], p[1], "the base is not touched");
        assert!(cs.iter().all(|c| c.met(&moved, MET * 10.0)));
        let again = pull(&moved, &fixed, &cs, 2, grab, origin, -view);
        assert_eq!(again, moved, "a pointer held still moves nothing");

        // straight up the screen's z: the block cannot leave the base, which
        // cannot leave the plate: it stays on both, no part turning
        let cs = [cs[1].clone()];
        let fixed = [true, false, false];
        let (origin, down) = (DVec3::new(15.0, 5.0, 80.0), DVec3::new(0.0, 1.0, 0.0));
        let lifted = pull(&p, &fixed, &cs, 2, DVec3::ZERO, origin, down);
        assert!(cs[0].met(&lifted, MET * 10.0));
        assert!(
            (lifted[2].translation().z - 80.0).abs() < 1e-3,
            "{:?}",
            lifted[2]
        );
        // the base came along, as a move
        assert!((lifted[1].translation().z - 70.0).abs() < 1e-3);
        assert!(lifted[1].rotation().angle_between(p[1].rotation()) < 1e-6);
    }

    /// A component turned (Rotate Component, a gizmo) within its mates: on a
    /// floating base, it turns about the base's normal alone; held to it
    /// every way (Lock), the base turns with it.
    #[test]
    fn a_turn_moves_the_rest_as_little_as_it_can() {
        let (p, fixed, cs) = stacked();
        let turn = DQuat::from_rotation_z(0.8) * DQuat::from_rotation_x(0.2);
        let to = Placement::new(turn * p[2].rotation(), p[2].translation());
        let turned = place(&p, &fixed, &cs, 2, to);
        assert_eq!(turned[1], p[1], "the base is not touched");
        assert!(cs.iter().all(|c| c.met(&turned, MET * 10.0)));
        // about the normal alone: as far as the turn asked goes about it
        let got = turned[2].rotation() * p[2].rotation().inverse();
        let (axis, angle) = got.to_axis_angle();
        assert!(axis.cross(DVec3::Z).length() < 1e-6, "{axis:?}");
        assert!(angle > 0.5, "{angle}");

        let lock = Constraint {
            first: 1,
            second: 2,
            equations: vec![Equation::Lock {
                relative: p[1].inverse().then(&p[2]),
            }],
            ..Default::default()
        };
        let cs = vec![cs[0].clone(), lock];
        let turned = place(&p, &fixed, &cs, 2, to);
        assert!(cs.iter().all(|c| c.met(&turned, MET * 10.0)));
        assert!(
            turned[1].rotation().angle_between(p[1].rotation()) > 0.5,
            "the base turns with it"
        );
    }

    /// A mate holds its alignment: started the wrong way round, a solve turns
    /// it over to the way the mate says, and nothing it does flips it back
    /// (Coincident mates flipped between Aligned and Anti-Aligned while other
    /// parts moved).
    #[test]
    fn a_mate_keeps_its_alignment() {
        let top = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        let bottom = plane([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        for (align, sign) in [(MateAlign::AntiAligned, -1.0), (MateAlign::Aligned, 1.0)] {
            let params = MateParams {
                align: Some(align),
                ..Default::default()
            };
            let c = constraint(MateKind::Coincident, top, bottom, params);
            for tilt in [0.3, 2.9, std::f64::consts::PI] {
                let start =
                    Placement::new(DQuat::from_rotation_x(tilt), DVec3::new(30.0, 20.0, 50.0));
                let s = solve(
                    &[Placement::IDENTITY, start],
                    &[true, false],
                    std::slice::from_ref(&c),
                );
                assert!(s.converged, "{align:?} from {tilt}");
                let n = s.placements[1].vector(DVec3::NEG_Z);
                assert!((n.z - sign).abs() < 1e-6, "{align:?} from {tilt}: {n:?}");
            }
            // either way, it holds as much as Parallel does: three left
            let s = solve(
                &[
                    Placement::IDENTITY,
                    Placement::new(
                        DQuat::from_rotation_x(if sign < 0.0 { 0.0 } else { 3.1 }),
                        DVec3::ZERO,
                    ),
                ],
                &[true, false],
                std::slice::from_ref(&c),
            );
            let an = analyse(&s.placements, &[true, false], &[c]);
            assert_eq!(an.dof, vec![0, 3], "{align:?}");
        }
    }

    /// A new mate takes its first pick's component to the second's (they met
    /// somewhere between); fixed, the second comes to it.
    #[test]
    fn a_new_mate_moves_its_first_pick() {
        let top = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        let bottom = plane([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let params = MateParams {
            align: Some(MateAlign::AntiAligned),
            ..Default::default()
        };
        // [a fixed ground, B, A]: A's bottom onto B's top
        let c = Constraint {
            first: 2,
            second: 1,
            equations: equations(MateKind::Coincident, &bottom, &top, &params).unwrap(),
            ..Default::default()
        };
        let p = [
            Placement::IDENTITY,
            Placement::translated(DVec3::new(0.0, 0.0, 40.0)),
            Placement::translated(DVec3::new(10.0, 0.0, 100.0)),
        ];
        let fixed = [true, false, false];
        let (s, an) = solve_and_analyse_preferring(&p, &fixed, std::slice::from_ref(&c), Some(2));
        assert!(s.converged && an.conflicting.is_empty());
        assert_eq!(s.placements[1], p[1], "B stays");
        assert!((s.placements[2].translation().z - 50.0).abs() < 1e-6);
        // the first fixed: the second comes to it
        let fixed = [true, true, false];
        let c = Constraint {
            first: 1,
            second: 2,
            equations: equations(MateKind::Coincident, &top, &bottom, &params).unwrap(),
            ..Default::default()
        };
        let s = solve_preferring(&p, &fixed, std::slice::from_ref(&c), 1);
        assert!(s.converged);
        assert!((s.placements[2].translation().z - 50.0).abs() < 1e-6);
    }

    #[test]
    fn concentric_then_coincident_leaves_the_turn() {
        let hole = cyl([20.0, 30.0, 0.0], [0.0, 0.0, 1.0], 5.0);
        let pin = cyl([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 5.0);
        let top = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        let pin_bottom = plane([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let mates = vec![
            constraint(MateKind::Concentric, hole, pin, MateParams::default()),
            constraint(MateKind::Coincident, top, pin_bottom, MateParams::default()),
        ];
        let start = Placement::translated(DVec3::new(25.0, 28.0, 40.0));
        let s = solve(&[Placement::IDENTITY, start], &[true, false], &mates);
        assert!(s.converged);
        let at = s.placements[1].point(DVec3::ZERO);
        assert!((at - DVec3::new(20.0, 30.0, 10.0)).length() < 1e-5, "{at}");
        let an = analyse(&s.placements, &[true, false], &mates);
        assert_eq!(an.dof[1], 1);
    }

    #[test]
    fn a_conflict_is_found_and_a_repeat_is_redundant() {
        let a = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        let b = plane([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        let zero = constraint(MateKind::Coincident, a, b, MateParams::default());
        let three = constraint(
            MateKind::Distance,
            a,
            b,
            MateParams {
                value: 3.0,
                ..Default::default()
            },
        );
        let start = Placement::translated(DVec3::new(0.0, 0.0, 30.0));
        let fixed = [true, false];
        let s = solve(
            &[Placement::IDENTITY, start],
            &fixed,
            &[zero.clone(), three],
        );
        assert!(!s.converged);
        let an = analyse(
            &s.placements,
            &fixed,
            &[
                zero.clone(),
                constraint(
                    MateKind::Distance,
                    a,
                    b,
                    MateParams {
                        value: 3.0,
                        ..Default::default()
                    },
                ),
            ],
        );
        assert!(!an.conflicting.is_empty());
        // the one added later over-defines; the first stays met
        let (s2, an2) = solve_and_analyse(
            &[Placement::IDENTITY, start],
            &fixed,
            &[
                zero.clone(),
                constraint(
                    MateKind::Distance,
                    a,
                    b,
                    MateParams {
                        value: 3.0,
                        ..Default::default()
                    },
                ),
            ],
        );
        assert_eq!(an2.conflicting, vec![1]);
        assert!(zero.met(&s2.placements, MET * 10.0));

        let s = solve(
            &[Placement::IDENTITY, start],
            &fixed,
            &[zero.clone(), zero.clone()],
        );
        assert!(s.converged);
        let an = analyse(&s.placements, &fixed, &[zero.clone(), zero]);
        assert_eq!(an.redundant, vec![1]);
        assert!(an.conflicting.is_empty());
    }

    /// A concentric mate turned the component round, and a
    /// distance between planes that then point against one another was taken,
    /// the concentric one flagged: the newest is, and what it cannot be met
    /// with is the concentric one.
    #[test]
    fn the_newest_of_mates_that_fight_is_flagged() {
        use MateAlign::Aligned;
        let bore = cyl([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0], 5.0);
        let shaft = cyl([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 5.0);
        let across = plane([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        let aligned = |value| MateParams {
            align: Some(Aligned),
            value,
            ..Default::default()
        };
        let on_shaft = constraint(MateKind::Concentric, shaft, bore, aligned(0.0));
        let place = constraint(MateKind::Distance, across, across, aligned(40.0));
        let start = [Placement::IDENTITY, Placement::translated(DVec3::X * 10.0)];
        let fixed = [true, false];
        let all = [on_shaft.clone(), place];
        let (s, an) = solve_and_analyse(&start, &fixed, &all);
        assert_eq!(an.conflicting, vec![1]);
        assert!(on_shaft.met(&s.placements, MET * 10.0));
        assert_eq!(disagrees_with(&start, &fixed, &all, 1), vec![0]);
    }

    #[test]
    fn lock_holds_where_they_are() {
        let rel = Placement::new(
            DQuat::from_axis_angle(DVec3::Y, 0.3),
            DVec3::new(5.0, 0.0, 2.0),
        );
        let c = Constraint {
            first: 0,
            second: 1,
            equations: equations(
                MateKind::Lock,
                &Entity::Whole,
                &Entity::Whole,
                &MateParams {
                    relative: rel,
                    ..Default::default()
                },
            )
            .unwrap(),
            ..Default::default()
        };
        let start = Placement::translated(DVec3::new(9.0, 9.0, 9.0));
        let s = solve(
            &[Placement::IDENTITY, start],
            &[true, false],
            std::slice::from_ref(&c),
        );
        assert!(s.converged);
        assert!(s.placements[1].near(&rel, 1e-6));
        let an = analyse(&s.placements, &[true, false], &[c]);
        assert_eq!(an.dof, vec![0, 0]);
    }

    /// A mate whose equation has no slope where the solve
    /// starts held it there, unmet and reported conflicting: an Angle or a
    /// Perpendicular between faces parallel now, a Distance between two
    /// points at one place. The solve starts again from the component
    /// turned or moved each way its other mates leave it free and keeps
    /// the nearest start that meets everything: a flap hinged on a plate
    /// tilts about its hinge, nowhere else.
    #[test]
    fn a_solve_held_where_it_starts_starts_again() {
        let top = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        let hinge = Entity::Line {
            origin: DVec3::ZERO,
            direction: DVec3::X,
        };
        let flap_top = plane([0.0, 0.0, 4.0], [0.0, 0.0, 1.0]);
        let on_plate = constraint(MateKind::Coincident, top, hinge, MateParams::default());
        let angle = constraint(
            MateKind::Angle,
            top,
            flap_top,
            MateParams {
                value: 30.0,
                ..Default::default()
            },
        );
        let start = [
            Placement::IDENTITY,
            Placement::translated(DVec3::new(150.0, 50.0, 10.0)),
        ];
        let fixed = [true, false];
        // the descent alone stays where it starts: the angle's slope is nought
        let held = descend(
            &start,
            &fixed,
            &[on_plate.clone(), angle.clone()],
            &[],
            Moves::All,
        );
        assert!(!held.converged);
        let s = solve(&start, &fixed, &[on_plate.clone(), angle.clone()]);
        assert!(s.converged);
        let flap = s.placements[1];
        let tilt = flap.vector(DVec3::Z).angle_between(DVec3::Z).to_degrees();
        assert!((tilt - 30.0).abs() < 1e-5, "{tilt}");
        // about its hinge: the hinge still along x, where it was
        assert!(flap.vector(DVec3::X).distance(DVec3::X) < 1e-6);
        assert!(
            (flap.translation() - start[1].translation()).length() < 1e-6,
            "{flap:?}"
        );

        // square to faces parallel now
        let below = plane([0.0; 3], [0.0, 0.0, 1.0]);
        let square = constraint(MateKind::Perpendicular, top, below, MateParams::default());
        let s = solve(
            &[Placement::IDENTITY, Placement::translated(DVec3::Z * 30.0)],
            &fixed,
            std::slice::from_ref(&square),
        );
        assert!(s.converged);
        assert!(s.placements[1].vector(DVec3::Z).dot(DVec3::Z).abs() < 1e-6);

        // two vertices at one place, 5 apart
        let point = Entity::Point { at: DVec3::ZERO };
        let apart = constraint(
            MateKind::Distance,
            point,
            point,
            MateParams {
                value: 5.0,
                ..Default::default()
            },
        );
        let s = solve(
            &[Placement::IDENTITY, Placement::IDENTITY],
            &fixed,
            std::slice::from_ref(&apart),
        );
        assert!(s.converged);
        assert!((s.placements[1].translation().length() - 5.0).abs() < 1e-6);

        // an angle a parallel mate forbids still conflicts: no start helps
        let parallel = constraint(MateKind::Parallel, top, flap_top, MateParams::default());
        let (s, an) = solve_and_analyse(&start, &fixed, &[parallel, angle]);
        assert!(s.converged, "the parallel one met");
        assert_eq!(an.conflicting, vec![1]);
    }

    /// A countersunk screw in its countersink by one mate, its
    /// head's cone on the countersink's: the head 6 mm across in a
    /// countersink of 6.7 sits 0.35 mm below its rim, turning freely.
    #[test]
    fn a_taper_sits_in_the_taper_it_fits() {
        let taper = |rim: DVec3, r: f64, half: f64, hollow: bool, axis: DVec3| Entity::Turned {
            origin: rim,
            axis,
            cone: Some(Cone {
                apex: rim - DVec3::Z * (r / half.tan()),
                opens: DVec3::Z,
                half_angle: half,
                hollow,
            }),
        };
        let half = 45f64.to_radians();
        let hole = DVec3::new(37.0, 22.0, 32.0);
        let sink = taper(hole, 3.35, half, true, -DVec3::Z);
        let head = taper(DVec3::ZERO, 3.0, half, false, DVec3::Z);
        assert_eq!(suggest(&sink, &head)[0], MateKind::Coincident);
        assert!(!aligns(MateKind::Coincident, &sink, &head));
        assert!(aligns(MateKind::Concentric, &sink, &head));
        for params in [MateAlign::Aligned, MateAlign::AntiAligned].map(|a| MateParams {
            align: Some(a),
            ..Default::default()
        }) {
            let c = constraint(MateKind::Coincident, sink, head, params);
            let start = Placement::translated(DVec3::new(60.0, -10.0, 55.0));
            let (s, how) = solve_and_analyse(
                &[Placement::IDENTITY, start],
                &[true, false],
                std::slice::from_ref(&c),
            );
            assert!(s.converged);
            let top = s.placements[1].point(DVec3::ZERO);
            assert!(top.distance(hole - DVec3::Z * 0.35) < 1e-6, "{top}");
            assert!(s.placements[1].vector(DVec3::Z).z > 1.0 - 1e-9);
            assert!(how.conflicting.is_empty());
        }
        // upside down, it is turned over before it is solved
        assert!(!starts_turned(
            MateKind::Coincident,
            &sink,
            &head,
            MateAlign::AntiAligned
        ));
        let over = flip_over(&Placement::IDENTITY, &head);
        assert!(starts_turned(
            MateKind::Coincident,
            &sink,
            &head.placed(&over),
            MateAlign::Aligned
        ));
        // the head's rim, or its neck, on the countersink: the same seat
        for (r, down) in [(3.0, 0.0), (1.5, -1.5)] {
            let edge = Entity::Circle {
                centre: DVec3::Z * down,
                normal: DVec3::Z,
                radius: r,
            };
            for (a, b) in [(sink, edge), (edge, sink)] {
                assert_eq!(suggest(&a, &b)[0], MateKind::Concentric);
                assert!(suggest(&a, &b).contains(&MateKind::Coincident));
            }
            let params = MateParams {
                align: Some(MateAlign::AntiAligned),
                ..Default::default()
            };
            let c = constraint(MateKind::Coincident, sink, edge, params);
            let start = Placement::translated(DVec3::new(60.0, -10.0, 55.0));
            let s = solve(
                &[Placement::IDENTITY, start],
                &[true, false],
                std::slice::from_ref(&c),
            );
            assert!(s.converged);
            let top = s.placements[1].point(DVec3::ZERO);
            assert!(top.distance(hole - DVec3::Z * 0.35) < 1e-6, "{r}: {top}");
        }
        // two of another angle, two heads or two countersinks: as they were
        let blunt = taper(DVec3::ZERO, 3.0, 50f64.to_radians(), false, DVec3::Z);
        for (a, b) in [(sink, blunt), (head, head), (sink, sink)] {
            assert_eq!(suggest(&a, &b)[0], MateKind::Concentric);
            assert!(equations(MateKind::Coincident, &a, &b, &MateParams::default()).is_err());
        }
    }

    #[test]
    fn tangent_cylinder_on_a_plane() {
        let floor = plane([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let roller = cyl([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 8.0);
        let c = constraint(MateKind::Tangent, floor, roller, MateParams::default());
        let start = Placement::translated(DVec3::new(3.0, 4.0, 20.0));
        let s = solve(
            &[Placement::IDENTITY, start],
            &[true, false],
            std::slice::from_ref(&c),
        );
        assert!(s.converged);
        let axis_z = s.placements[1].point(DVec3::ZERO).z;
        assert!((axis_z - 8.0).abs() < 1e-5, "{axis_z}");
    }

    #[test]
    fn angle_and_flip() {
        let a = plane([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let b = plane([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let c = constraint(
            MateKind::Angle,
            a,
            b,
            MateParams {
                value: 30.0,
                ..Default::default()
            },
        );
        let start = Placement::new(DQuat::from_axis_angle(DVec3::X, 0.2), DVec3::ZERO);
        let s = solve(
            &[Placement::IDENTITY, start],
            &[true, false],
            std::slice::from_ref(&c),
        );
        assert!(s.converged);
        let n = s.placements[1].vector(DVec3::Z);
        assert!((n.dot(DVec3::Z) - 30f64.to_radians().cos()).abs() < 1e-6);
        let flipped = flip_over(&Placement::IDENTITY, &b);
        assert!(flipped.vector(DVec3::Z).dot(DVec3::Z) < -0.999);
    }

    #[test]
    fn unsupported_pairs_say_what() {
        let p = Entity::Point { at: DVec3::ZERO };
        let e = equations(MateKind::Parallel, &p, &p, &MateParams::default()).unwrap_err();
        assert_eq!(e.to_string(), "Parallel cannot mate a vertex and a vertex");
    }

    #[test]
    fn components_say_their_prefix_and_name() {
        let mut c = Component {
            label: "Pin".into(),
            instance: 2,
            dof: 1,
            ..Default::default()
        };
        assert_eq!(c.display_name(), "Pin<2>");
        assert_eq!(c.prefix(), "(-)");
        c.fixed = true;
        c.dof = 0;
        assert_eq!(c.prefix(), "(f)");
    }

    /// `n` links, the first fixed, each pinned to the one before (its
    /// hole on the last one's pin, sitting on it), each turned a little
    /// more: a hinge a link, all about z.
    fn chain(n: usize) -> (Vec<Placement>, Vec<bool>, Vec<Constraint>) {
        let mut ps = vec![Placement::IDENTITY];
        let mut cs = Vec::new();
        for k in 1..n {
            let prev = ps[k - 1];
            ps.push(Placement::new(
                prev.rotation() * DQuat::from_rotation_z(13f64.to_radians()),
                prev.point(DVec3::new(50.0, 0.0, 10.0)),
            ));
            for (kind, a, b) in [
                (
                    MateKind::Concentric,
                    cyl([50.0, 0.0, 0.0], [0.0, 0.0, 1.0], 5.0),
                    cyl([0.0; 3], [0.0, 0.0, 1.0], 5.0),
                ),
                (
                    MateKind::Coincident,
                    plane([50.0, 0.0, 10.0], [0.0, 0.0, 1.0]),
                    plane([0.0; 3], [0.0, 0.0, -1.0]),
                ),
            ] {
                cs.push(Constraint {
                    first: k - 1,
                    second: k,
                    equations: equations(kind, &a, &b, &MateParams::default()).unwrap(),
                    ..Default::default()
                });
            }
        }
        let fixed = (0..n).map(|i| i == 0).collect();
        (ps, fixed, cs)
    }

    /// A plate, a hub sitting on it free to slide and turn, and `n - 2`
    /// pins on the hub, each in its own hole.
    fn hub(n: usize) -> (Vec<Placement>, Vec<bool>, Vec<Constraint>) {
        let up = [0.0, 0.0, 1.0];
        let down = [0.0, 0.0, -1.0];
        let mut ps = vec![
            Placement::IDENTITY,
            Placement::translated(DVec3::new(0.0, 0.0, 10.0)),
        ];
        let p = MateParams::default();
        let mut cs = vec![Constraint {
            first: 0,
            second: 1,
            equations: equations(
                MateKind::Coincident,
                &plane([0.0, 0.0, 10.0], up),
                &plane([0.0; 3], down),
                &p,
            )
            .unwrap(),
            ..Default::default()
        }];
        for k in 2..n {
            let (x, y) = (30.0 * (k % 10) as f64, 30.0 * (k / 10) as f64);
            ps.push(Placement::translated(DVec3::new(x, y, 20.0)));
            for (kind, a, b) in [
                (
                    MateKind::Concentric,
                    cyl([x, y, 0.0], up, 5.0),
                    cyl([0.0; 3], up, 5.0),
                ),
                (
                    MateKind::Coincident,
                    plane([x, y, 10.0], up),
                    plane([0.0; 3], down),
                ),
            ] {
                cs.push(Constraint {
                    first: 1,
                    second: k,
                    equations: equations(kind, &a, &b, &p).unwrap(),
                    ..Default::default()
                });
            }
        }
        let fixed = (0..n).map(|i| i == 0).collect();
        (ps, fixed, cs)
    }

    /// The dragging solver's Jacobian was dense and
    /// its solve and echelon dense in the rows: a second a pointer move
    /// at 80 components (`pull` 1.1 s, `solve_moving` 0.5 s, a chain;
    /// `solve` 1.5 s about a hub). Sparse rows and a factor following the
    /// mates' graph take a few ms. 40 and 80 components, a chain and a
    /// hub, every step of a drag within the click budget (a tenth of a
    /// second), and each answer right.
    #[test]
    fn eighty_components_drag_within_the_budget() {
        let budget = std::time::Duration::from_millis(100);
        for n in [40, 80] {
            for (name, (ps, fixed, cs), which) in [("chain", chain(n), n - 1), ("hub", hub(n), 1)] {
                assert!(cs.iter().all(|c| c.met(&ps, MET)), "{name} {n} met");
                let start = std::time::Instant::now();
                let an = analyse(&ps, &fixed, &cs);
                let took = start.elapsed();
                assert!(took < budget, "{name} {n}: analysed in {took:?}");
                assert!(an.redundant.is_empty() && an.conflicting.is_empty());
                if name == "chain" {
                    // hinges about z: three at most, in the plane
                    assert_eq!(&an.dof[..5], &[0, 1, 2, 3, 3]);
                    assert!(an.dof[3..].iter().all(|&d| d == 3), "{:?}", an.dof);
                } else {
                    // the hub slides and turns; a pin turns too, which
                    // its hub's turn and slide make three
                    assert_eq!(&an.dof[..2], &[0, 3]);
                    assert!(an.dof[2..].iter().all(|&d| d == 3), "{:?}", an.dof);
                }
                let (point, origin, dir) = (
                    DVec3::new(0.0, 0.0, 5.0),
                    DVec3::new(100.0, 100.0, 900.0),
                    DVec3::new(0.05, 0.02, -1.0),
                );
                let start = std::time::Instant::now();
                let pulled = pull(&ps, &fixed, &cs, which, point, origin, dir);
                let took = start.elapsed();
                assert!(took < budget, "{name} {n}: pulled in {took:?}");
                assert!(
                    cs.iter().all(|c| c.met(&pulled, MET)),
                    "{name} {n}: mates kept"
                );
                assert!(
                    pull_miss(&pulled, which, point, origin, dir).length()
                        < pull_miss(&ps, which, point, origin, dir).length(),
                    "{name} {n}: nearer the pointer"
                );
                // turned off its mates, solved back onto them
                let mut asked = ps.clone();
                asked[which] = Placement::new(
                    asked[which].rotation() * DQuat::from_rotation_x(0.1),
                    asked[which].translation(),
                );
                let start = std::time::Instant::now();
                let solved = solve_moving(&asked, &fixed, &cs, which);
                let took = start.elapsed();
                assert!(took < budget, "{name} {n}: solved in {took:?}");
                assert!(solved.converged, "{name} {n}: solved");
                // the least change: what nothing asked to move stays
                assert!(solved.placements[0].near(&ps[0], 1e-9));
            }
        }
    }

    #[test]
    fn a_loop_closed_twice_is_redundant() {
        // a link pinned to the plate at both ends: the second pin holds
        // only the turn the first left, its square to the plate repeats
        let up = [0.0, 0.0, 1.0];
        let p = MateParams::default();
        let c = |kind, a: Entity, b: Entity| Constraint {
            first: 0,
            second: 1,
            equations: equations(kind, &a, &b, &p).unwrap(),
            ..Default::default()
        };
        let cs = [
            c(
                MateKind::Concentric,
                cyl([0.0; 3], up, 5.0),
                cyl([0.0; 3], up, 5.0),
            ),
            c(
                MateKind::Coincident,
                plane([0.0, 0.0, 10.0], up),
                plane([0.0; 3], [0.0, 0.0, -1.0]),
            ),
            c(
                MateKind::Concentric,
                cyl([50.0, 0.0, 0.0], up, 5.0),
                cyl([50.0, 0.0, 0.0], up, 5.0),
            ),
            c(
                MateKind::Parallel,
                plane([0.0, 0.0, 10.0], up),
                plane([0.0; 3], [0.0, 0.0, -1.0]),
            ),
        ];
        let at = [
            Placement::IDENTITY,
            Placement::translated(DVec3::new(0.0, 0.0, 10.0)),
        ];
        let an = analyse(&at, &[true, false], &cs);
        assert_eq!(an.dof, vec![0, 0]);
        assert_eq!(an.redundant, vec![3]);
        assert!(an.conflicting.is_empty());
    }

    #[test]
    fn the_sparse_factor_solves_what_a_dense_solve_does() {
        // a chain's band and a hub's arrow, symmetric positive definite
        let n = 12;
        let mut a = vec![vec![0.0; n]; n];
        for i in 0..n {
            a[i][i] = 4.0 + i as f64;
            if i + 1 < n {
                a[i][i + 1] = 1.0 + 0.1 * i as f64;
                a[i + 1][i] = a[i][i + 1];
            }
            if i > 1 {
                a[0][i] = 0.3;
                a[i][0] = 0.3;
            }
        }
        let diag = (0..n).map(|i| a[i][i]).collect();
        let off = (0..n)
            .map(|i| {
                (0..n)
                    .filter(|&j| j != i && a[i][j] != 0.0)
                    .map(|j| (j, a[i][j]))
                    .collect()
            })
            .collect();
        let b: Vec<f64> = (0..n).map(|i| (i as f64 + 1.0).sin()).collect();
        let x = SparseLdl::factor(diag, off).unwrap().solve(&b);
        let want = solve_square(a, b).unwrap();
        assert!(x.iter().zip(&want).all(|(p, q)| (p - q).abs() < 1e-12));
    }

    /// A component's planes, axes and origin, and the
    /// assembly's own, as mates take them; a selection names them by
    /// token; a mate to the assembly's Front Plane holds the component to
    /// the assembly's frame, which the solve keeps fixed.
    #[test]
    fn a_component_mates_to_the_assembly_s_own_planes() {
        assert_eq!(
            Datum::FrontPlane.entity(),
            Entity::Plane {
                origin: DVec3::ZERO,
                normal: -DVec3::Y
            }
        );
        assert_eq!(
            Datum::ZAxis.entity(),
            Entity::Line {
                origin: DVec3::ZERO,
                direction: DVec3::Z
            }
        );
        for d in Datum::ALL {
            assert_eq!(Datum::from_token(&d.token()), Some(d));
        }
        assert_eq!(Datum::from_token("Face6"), None);
        let r = MateRef::from_pick(&"Block".into(), Some("@top_plane"));
        assert_eq!(r, MateRef::datum("Block", Datum::TopPlane));
        assert!(!r.whole());
        assert_eq!(r.pick_element(), Some(ElementName("@top_plane".into())));
        assert!(MateRef::from_pick(&"Block".into(), None).whole());
        // serialised, a datum side says so; an element's says nothing new
        let json = serde_json::to_value(&r).unwrap();
        assert_eq!(json["datum"], "top_plane");
        assert!(serde_json::to_value(MateRef::new("Pin", "Face1")).unwrap()["datum"].is_null());

        let a = Assembly {
            name: "Assembly".into(),
            label: "Assembly1".into(),
            components: vec![Component {
                name: "Block".into(),
                label: "Block".into(),
                instance: 1,
                placement: Placement::new(
                    DQuat::from_axis_angle(DVec3::Z, 0.3),
                    DVec3::new(30.0, 12.0, 4.0),
                ),
                visible: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(a.holds(&"Assembly".into()) && a.holds(&"Block".into()));
        assert_eq!(a.owner_name(&"Assembly".into()), "Assembly1");
        assert_eq!(a.solver_index(&"Assembly".into()), Some(1));
        let m = Mate {
            name: "Joint".into(),
            label: "Coincident1".into(),
            kind: MateKind::Coincident,
            first: MateRef::datum("Assembly", Datum::FrontPlane),
            second: MateRef::datum("Block", Datum::FrontPlane),
            align: MateAlign::Aligned,
            value: None,
            flip: false,
            limits: None,
            align_axes: false,
            expression: None,
            suppressed: false,
            left_out: false,
            status: MateStatus::Ok,
        };
        let c = constraint_of(
            &a,
            &m,
            &Datum::FrontPlane.entity(),
            &Datum::FrontPlane.entity(),
            Placement::IDENTITY,
        )
        .unwrap();
        assert_eq!((c.first, c.second), (1, 0));
        let (placements, fixed) = a.solver_bodies();
        assert_eq!(fixed, vec![false, true]);
        let solved = solve(&placements, &fixed, &[c]);
        assert!(solved.converged);
        let block = solved.placements[0];
        assert!(
            block.point(DVec3::ZERO).y.abs() < 1e-6,
            "on the Front Plane"
        );
        assert!(
            (block.vector(-DVec3::Y).y.abs() - 1.0).abs() < 1e-6,
            "its Front Plane square to Y"
        );
        assert!(
            solved.placements[1].near(&Placement::IDENTITY, 1e-12),
            "the assembly stays"
        );
    }

    /// A component inside a sub-assembly, for the tests below.
    fn inner(
        name: &str,
        bodies: u32,
        placement: Placement,
        sub: Option<Vec<InnerComponent>>,
    ) -> InnerComponent {
        InnerComponent {
            name: name.into(),
            label: name.into(),
            instance: 1,
            part: PartLink::default(),
            placement,
            bodies,
            sub,
            own_bodies: vec![],
            visible: true,
            hidden: vec![],
            suppressed: false,
            seed: None,
        }
    }

    /// Edit in Context: a body of a sub-assembly's mesh is
    /// the part it is of, found at any depth, past a part not found (no bodies)
    /// and an empty sub-assembly, and `item_bodies` of that way holds the body
    /// again. Past the last body, nothing; a part's component, no way inside.
    #[test]
    fn a_body_of_a_sub_assemblys_mesh_is_its_part_at_any_depth() {
        let at = Placement::IDENTITY;
        let c = Component {
            name: "Sub".into(),
            sub: Some(vec![
                inner("Plate", 2, at, None),
                inner("Missing", 0, at, None),
                inner("Empty", 0, at, Some(vec![])),
                inner(
                    "Deep",
                    0,
                    at,
                    Some(vec![inner("Pin", 1, at, None), inner("Cap", 3, at, None)]),
                ),
                inner("Block", 1, at, None),
            ]),
            ..Default::default()
        };
        assert_eq!(listed_bodies(&c), Some(7));
        let way = |i: usize| {
            item_of_body(&c, i).map(|p| {
                p.iter()
                    .map(|n| n.as_str().to_owned())
                    .collect::<Vec<_>>()
                    .join("/")
            })
        };
        let want = [
            "Plate", "Plate", "Deep/Pin", "Deep/Cap", "Deep/Cap", "Deep/Cap", "Block",
        ];
        for (i, w) in want.iter().enumerate() {
            assert_eq!(way(i).as_deref(), Some(*w), "body {i}");
            let path = item_of_body(&c, i).unwrap();
            let range = item_bodies(&c, &HiddenItem { path, body: None }).unwrap();
            assert!(range.contains(&i), "body {i} in {range:?}");
        }
        assert_eq!(way(7), None);
        assert_eq!(way(usize::MAX), None);

        let part = Component {
            name: "Part".into(),
            ..Default::default()
        };
        assert_eq!(item_of_body(&part, 5), Some(vec![]));
        assert_eq!(listed_bodies(&part), None);
        let empty = Component {
            sub: Some(vec![]),
            ..Default::default()
        };
        assert_eq!(item_of_body(&empty, 0), None);
        assert_eq!(listed_bodies(&empty), Some(0));
    }

    /// Something inside a sub-assembly sits where each placement down to it
    /// puts it, the outer one last: a turn of the component turns where the
    /// inner ones sit, not only how they face. A way that is no longer there
    /// is nothing.
    #[test]
    fn something_inside_a_sub_assembly_sits_where_each_placement_down_puts_it() {
        let quarter = DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2);
        let c = Component {
            name: "Sub".into(),
            placement: Placement::new(quarter, DVec3::new(100.0, 0.0, 0.0)),
            sub: Some(vec![inner(
                "Deep",
                0,
                Placement::new(DQuat::IDENTITY, DVec3::new(10.0, 0.0, 0.0)),
                Some(vec![inner(
                    "Pin",
                    1,
                    Placement::new(quarter, DVec3::new(0.0, 5.0, 0.0)),
                    None,
                )]),
            )]),
            ..Default::default()
        };
        assert_eq!(inner_placement(&c, &[]), Some(c.placement));
        let pin = inner_placement(&c, &["Deep".into(), "Pin".into()]).unwrap();
        // (0, 5) in Deep, (10, 5) in Sub, turned a quarter (-5, 10), moved
        assert!(
            pin.translation().distance(DVec3::new(95.0, 10.0, 0.0)) < 1e-9,
            "{pin:?}"
        );
        // turned twice over: a half turn
        assert!(pin.vector(DVec3::X).distance(-DVec3::X) < 1e-9);
        assert_eq!(inner_placement(&c, &["Gone".into()]), None);
        assert_eq!(
            inner_placement(&c, &["Deep".into(), "Pin".into(), "Below".into()]),
            None
        );
        let part = Component::default();
        assert_eq!(inner_placement(&part, &["Pin".into()]), None);
    }
}
