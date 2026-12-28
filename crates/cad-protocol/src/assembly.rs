//! `assembly.*`: assemblies of parts and the mates between them.
//! An assembly document is made with `doc.new`
//! (`assembly: true`); its tree is `DocumentState::assembly`. Components
//! tessellate with `shape.tessellate` as their part (in the part's own
//! frame; `Component::placement` places them), are hidden with
//! `object.set_visible`, renamed with `object.set_label` and deleted, with
//! their mates, by `object.delete`, as mates are.
//!
//! The vocabulary is the app's: mates, Fix and Float. A mate
//! is asked for as its tool's call (`cad_tools::MATE`), as a feature
//! is; the app's engine and the mock solve them with
//! `cad_core::assembly`.

use crate::methods::feature::{Expressions, ToolCall, Verdicts};
use crate::methods::part as cad_protocol_part;
use cad_core::assembly::{Entity, HiddenItem, MateRef, Placement};
use cad_core::document::DocumentState;
use cad_core::ids::{DocId, ObjectName};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Engines with assemblies list it in `kernel.hello`'s `capabilities`.
pub const CAPABILITY: &str = "assembly";

/// Hides or shows something inside a component, in this assembly alone
/// ([`SetHiddenParams`]) -> [`AssemblyResult`]. One undo step (`Hide` or `Show`)
/// where it changes anything.
pub const SET_HIDDEN: &str = "assembly.set_hidden";
/// Hides or shows whole components ([`SetVisibleParams`]) -> [`AssemblyResult`].
/// One undo step (`Hide` or `Show`) where it changes anything.
pub const SET_VISIBLE: &str = "assembly.set_visible";
/// How finely components are drawn, Normal or Fast ([`SetMeshParams`]) -> [`AssemblyResult`]. One undo step (`Mesh Quality`)
/// where it changes anything.
pub const SET_MESH: &str = "assembly.set_mesh";
/// Puts components in another place in the assembly's list, as its tree
/// lists them ([`ReorderParams`]) -> [`AssemblyResult`]. One
/// undo step (`Reorder Components`) where it changes anything; nothing is
/// solved or built.
pub const REORDER: &str = "assembly.reorder";
/// Makes a component pattern, or changes one ([`PatternParams`]) -> [`AssemblyResult`], `made` naming it: copies of
/// its seeds along a direction or round an axis, each a component of its
/// own the pattern places. One undo step.
pub const PATTERN: &str = "assembly.pattern";
/// Puts a part in the assembly as a new component -> [`AssemblyResult`].
/// The first component is fixed; the rest float. One undo step (`Insert
/// <part>`), or part of the transaction the app opened.
pub const INSERT: &str = "assembly.insert";
/// Copies components, as the app's Paste and Duplicate make them: each copy a new component of the same part or
/// sub-assembly, hiding inside what its original hides, shown, floating and
/// with no mates (Copy and Paste; Copy with Mates is another
/// command) ([`CopyParams`]) -> [`AssemblyResult`], `copies` naming them in
/// the order asked. Nothing is read again: the copies are of what the
/// assembly holds. One undo step (`Paste <component>`, `Paste <n>
/// Components`), or part of the transaction the app opened.
pub const COPY: &str = "assembly.copy";
/// Split Part…: a component of a whole part replaced by
/// one component for each of the bodies named, each where it sat, so
/// nothing moves ([`SplitParams`]) -> [`AssemblyResult`], `copies` naming
/// them. A mate on a body kept moves to its component; one on a body left
/// out waits to be attached again; one on the component's planes or origin
/// goes to the first. Never undone but by Undo. One undo step (`Split
/// <component>`). Refused for a pattern's seed or copy.
pub const SPLIT: &str = "assembly.split";
/// What Split Part… would do to a component ([`SplitPlanParams`]) ->
/// [`SplitPlan`]: its part's solid bodies, and the body each of its mates is
/// on. Reads only.
pub const SPLIT_PLAN: &str = "assembly.split_plan";
/// Make Sub-assembly: components put in a new sub-assembly
/// in their place, with the patterns that made them (all of a pattern with one
/// of them in it) and the mates between them; a mate with what stays holds the
/// sub-assembly ([`MakeSubParams`]) -> [`AssemblyResult`], `made` naming it.
/// Nothing moves. It is kept in the assembly's own file (`PartLink::inside`).
/// One undo step (`Make Sub-assembly`).
pub const MAKE_SUB: &str = "assembly.make_sub";
/// What [`MAKE_SUB`] would do ([`MakeSubParams`]) -> [`MakeSubPlan`]. Reads
/// only.
pub const MAKE_SUB_PLAN: &str = "assembly.make_sub_plan";
/// Dissolve Sub-assembly: what is in a sub-assembly put in
/// the assembly in its place, one level down, with its mates and patterns
/// ([`DissolveSubParams`]) -> [`AssemblyResult`], `copies` naming the
/// components. Nothing moves; its file stays. One undo step (`Dissolve
/// Sub-assembly`).
pub const DISSOLVE_SUB: &str = "assembly.dissolve_sub";
/// What [`DISSOLVE_SUB`] would do ([`DissolveSubParams`]) -> [`DissolvePlan`].
/// Reads only.
pub const DISSOLVE_SUB_PLAN: &str = "assembly.dissolve_sub_plan";
/// A blank part kept in the assembly's own file (a virtual part), put in it at its origin and fixed there
/// ([`NewInsideParams`]) -> [`AssemblyResult`], `made` naming it. It opens by
/// its `PartLink::path` as any part does. One undo step (`New Part`).
pub const NEW_INSIDE: &str = "assembly.new_inside";
/// One of those given a file of its own, every use of it in the assembly that
/// file's from then on ([`SaveOutParams`]) -> [`AssemblyResult`]. One undo step
/// (`Save to Its Own File`), which leaves the file.
pub const SAVE_OUT: &str = "assembly.save_out";
/// A component's part or sub-assembly copied into the assembly's own file,
/// every use of it in the assembly that copy ([`TakeInParams`]) ->
/// [`AssemblyResult`]. Its file stays, no longer used. Refused for an
/// algorithmic part, whose file is its script. One undo step (`Make Virtual`).
pub const TAKE_IN: &str = "assembly.take_in";
/// One kept in the assembly's file called something else, there and in the
/// assembly ([`RenameInsideParams`]) -> [`AssemblyResult`]. One undo step
/// (`Rename`).
pub const RENAME_INSIDE: &str = "assembly.rename_inside";
/// Points components at another part (another version of the same item,
/// the PDM's Use Release or Pin): each keeps its name, placement and
/// mates, solved -> [`AssemblyResult`]. One undo step (`Replace with
/// <part>`).
pub const REPLACE: &str = "assembly.replace";
/// The same for what is used inside the sub-assemblies kept in the assembly's
/// own file (virtual ones), at any depth: files that are elsewhere now, each
/// read where it is ([`RelinkParams`]) -> [`AssemblyResult`]. Not an undo step,
/// as a change made in one of them is not.
pub const RELINK: &str = "assembly.relink";
/// Moves a component and solves (Move and Rotate Component, a drag) ->
/// [`AssemblyResult`].
pub const MOVE: &str = "assembly.move";
/// Fixes components in place or lets them float -> [`AssemblyResult`].
pub const FIX: &str = "assembly.fix";
/// Makes uses of sub-assemblies flexible, what their own mates leave loose
/// moving in this assembly, or rigid again as the sub-assemblies have them ->
/// [`AssemblyResult`].
pub const SET_FLEXIBLE: &str = "assembly.set_flexible";
/// Makes a mate from its tool's call (`cad_tools::MATE`: its two
/// entities, its kind, alignment, distance or angle and flip) and solves
/// -> [`AssemblyResult`] naming it, with a verdict per entity.
pub const MATE_CREATE: &str = "assembly.mate_create";
/// Changes a mate to what its call says (its kind, alignment, value, what
/// it mates) and solves -> [`AssemblyResult`], with a verdict per entity.
pub const MATE_UPDATE: &str = "assembly.mate_update";
/// Suppresses mates or brings them back, and solves -> [`AssemblyResult`].
pub const MATE_SUPPRESS: &str = "assembly.mate_suppress";
/// Suppresses the assembly's own components or brings them back, and solves -> [`AssemblyResult`]: one suppressed is not
/// drawn, solved or exported, and its mates wait. A pattern's copy alone is
/// refused, naming its pattern; a seed takes its copies.
pub const COMPONENT_SUPPRESS: &str = "assembly.component_suppress";
/// Brings the assembly up to date with its parts (one changed in its own
/// tab) and solves -> [`AssemblyResult`]. Not an undo step.
pub const UPDATE: &str = "assembly.update";
/// What picked elements of components are, as mates take them ->
/// [`EntitiesResult`].
pub const ENTITIES: &str = "assembly.entities";

/// A part's result as its own engine gave it (`part.result`), with that
/// answer's attachments: an open part in another engine, edits and all.
/// The assembly holds it until the part closes;
/// `assembly.insert` and `assembly.update` take it before the part's file.
/// Changes nothing of the assembly until `assembly.update`, and is no undo
/// step: [`PartResultParams`] -> null.
pub const PART_RESULT: &str = "assembly.part_result";
/// Which versions of a part's bodies the assembly holds, to ask its engine
/// for the others: [`PartHeldParams`] -> [`PartHeldResult`].
pub const PART_HELD: &str = "assembly.part_held";
/// The part's own tab closed: its unsaved changes went with it, and the next
/// `assembly.update` takes its file: [`PartHeldParams`] -> null.
pub const PART_CLOSED: &str = "assembly.part_closed";
/// Where documents whose files moved are now, by uid: a
/// part whose file went to Imbrex, found there by its uid. The engine keeps
/// them for every assembly it holds, at any depth, and reads a link's file
/// there once its own is gone, before a document of that uid open here
/// (which may be another version). Changes nothing until `assembly.update`,
/// which writes the link's new file outside the undo history:
/// [`FoundPartsParams`] -> null.
pub const FOUND_PARTS: &str = "assembly.found_parts";

/// The set of its algorithmic part's arguments each component uses, one undo step: [`SetArgumentsParams`], answers the
/// tree.
pub const SET_ARGUMENTS: &str = "assembly.set_arguments";
/// [`SET_ARGUMENTS`]'s step.
pub const SET_ARGUMENTS_STEP: &str = "Set Arguments";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetArgumentsParams {
    pub doc: DocId,
    pub components: Vec<ObjectName>,
    /// The values the uses take, by argument; one not given, its default.
    pub arguments: std::collections::BTreeMap<String, serde_json::Value>,
    /// The arguments that follow the assembly's variables, each by the
    /// expression it follows (`=width/2`): bound, and
    /// worked out again as a variable changes or another configuration
    /// shows. An argument not here follows nothing.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub expressions: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartResultParams {
    pub doc: DocId,
    pub result: cad_protocol_part::PartResult,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartHeldParams {
    pub doc: DocId,
    #[serde(default)]
    pub path: Option<PathBuf>,
    #[serde(default)]
    pub uid: Option<String>,
    /// Which of the part's configurations the versions are asked of; none: the use that names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<cad_core::ids::ConfigurationId>,
    /// `assembly.part_held` only: the assembly's configuration whose uses
    /// of the part are asked (`uses`); none: what its components use now.
    /// What Rebuild All Configurations asks before it has the part's own
    /// engine build them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<cad_core::ids::ConfigurationId>,
}

/// [`FOUND_PARTS`]: `doc` names the assembly, whose engine is told.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FoundPartsParams {
    pub doc: DocId,
    /// Each document's uid and where its file is now.
    pub found: std::collections::BTreeMap<String, PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartHeldResult {
    pub versions: Vec<String>,
    /// The configurations of the part its components name, at any depth
    /// (`null`: its default): the part's engine is asked for each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<Option<cad_core::ids::ConfigurationId>>,
    /// `drawing.part_held` only: the sheet metal bodies of the part the
    /// drawing's document holds, each with its flat. What
    /// Flat Pattern lists while the part's tab is closed, since the app then
    /// has no tab to read them from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sheets: Vec<HeldSheet>,
    /// An algorithmic part's sets of arguments its components name other
    /// than its defaults, at any depth, each with the versions held of it: the part's engine is asked for each, and for its
    /// defaults.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sets: Vec<HeldSet>,
    /// It is a sub-assembly one of whose uses, at any depth, is flexible: its
    /// engine is asked what moves in it (`part.result`'s `joints`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flexible: bool,
}

/// A set of an algorithmic part's arguments an assembly uses, as a use names
/// it (`PartLink::arguments`), and the versions it holds of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HeldSet {
    pub arguments: std::collections::BTreeMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<String>,
}

/// A sheet metal body a drawing's document holds of a part: its lasting id
/// (what a flat pattern view names) and its name in the tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeldSheet {
    pub body: ObjectName,
    pub label: String,
}

/// The part a new component is an instance of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PartSource {
    /// A part open in the app (it must have a file: the assembly links
    /// it by its file and uid).
    Open { part: DocId },
    /// A part file, opened (whole) if it is not open.
    File {
        path: PathBuf,
        /// What the part is called where its file holds no name: an
        /// algorithmic part's is its script alone, so it is called after the
        /// file, which a cache names alike for every part.
        /// Not read for a file with a name in it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        called: Option<String>,
    },
}

impl PartSource {
    /// The file at `path`, called what it says itself.
    pub fn file(path: impl Into<PathBuf>) -> Self {
        Self::File {
            path: path.into(),
            called: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InsertParams {
    pub doc: DocId,
    pub source: PartSource,
    /// Where it goes (default: the part's origin at the assembly's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<Placement>,
    /// A part open in a tab: the bodies hidden there now, which only the app
    /// knows, by `Body::id`. They start hidden in the component. Without it,
    /// what its file saved as hidden.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<Vec<ObjectName>>,
    /// Split parts: each of these solid bodies of the
    /// part, by `Body::id`, goes in as a component of its own, placed as it
    /// sits in the part, together in one undo step; empty: the part whole.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<ObjectName>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SplitParams {
    pub doc: DocId,
    pub component: ObjectName,
    /// The solid bodies kept, by `Body::id`, one component each.
    pub bodies: Vec<ObjectName>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SplitPlanParams {
    pub doc: DocId,
    pub component: ObjectName,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SplitPlan {
    /// The part's solid bodies: `Body::id` and name.
    pub bodies: Vec<(ObjectName, String)>,
    /// Each mate on the component: its name, its label and the body it is on
    /// (none: the component's planes or origin, or the component whole).
    pub mates: Vec<(ObjectName, String, Option<ObjectName>)>,
    /// Its solid bodies that are pieces of it, by name:
    /// they stay, the component holding them, and so do mates not on a body
    /// split off. Empty: the component goes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rest: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MakeSubParams {
    pub doc: DocId,
    pub components: Vec<ObjectName>,
    /// The sub-assembly's name.
    #[serde(default)]
    pub name: String,
    /// The component fixed inside it; none: the first fixed now, else the
    /// first a mate holds to what stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed: Option<ObjectName>,
    /// The app's sections it is to have (its exploded views), as `doc.save` takes the assembly's own.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub data: std::collections::BTreeMap<String, serde_json::Value>,
    /// The app's step that goes with it, in the same undo step
    /// (`part.library_step`): the assembly's exploded views after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_step: Option<u64>,
}

/// What Make Sub-assembly would do, each by its name in the assembly.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MakeSubPlan {
    /// What the sub-assembly will be called in the assembly's tree, and where
    /// it will sit.
    pub made: ObjectName,
    pub placement: Placement,
    /// Everything that goes in, in the tree's order.
    pub components: Vec<ObjectName>,
    /// The patterns that go in with them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patterns: Vec<ObjectName>,
    /// The mates that go in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moving: Vec<ObjectName>,
    /// The mates that stay, and hold the sub-assembly.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub staying: Vec<ObjectName>,
    /// Those of `staying` that must be attached again: on a plane, an axis or
    /// the origin of a component that is not one of the sub-assembly's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<ObjectName>,
    pub fixed: Option<ObjectName>,
    /// The components that can move against the rest of those going in, and in a
    /// rigid sub-assembly cannot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turning: Vec<ObjectName>,
    /// The assembly's variables they read, which the sub-assembly gets a copy
    /// of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<String>,
}

/// [`NEW_INSIDE`]'s.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewInsideParams {
    pub doc: DocId,
    pub name: String,
    /// The app's sections it is to have.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub data: std::collections::BTreeMap<String, serde_json::Value>,
    /// As [`MakeSubParams::library_step`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_step: Option<u64>,
}

/// [`SAVE_OUT`]'s.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SaveOutParams {
    pub doc: DocId,
    /// Which: its `PartLink::path`.
    pub path: PathBuf,
    /// Its file from now on, named for it. One there already of `uid` is it,
    /// saved by the engine it is open in, and is not written.
    pub to: PathBuf,
    /// Its new identity, as a Save As gives one.
    pub uid: String,
    /// The app's sections the file is to have instead of those it has; null
    /// takes one out.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub data: std::collections::BTreeMap<String, serde_json::Value>,
}

/// [`TAKE_IN`]'s.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TakeInParams {
    pub doc: DocId,
    pub component: ObjectName,
    /// As [`SaveOutParams::data`].
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub data: std::collections::BTreeMap<String, serde_json::Value>,
}

/// [`RENAME_INSIDE`]'s.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RenameInsideParams {
    pub doc: DocId,
    /// Which: its `PartLink::path`.
    pub path: PathBuf,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DissolveSubParams {
    pub doc: DocId,
    pub component: ObjectName,
    /// As [`MakeSubParams::library_step`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_step: Option<u64>,
}

/// What Dissolve Sub-assembly would do, each as the assembly would show it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DissolvePlan {
    /// Every one that comes back, the copies too: its object inside, its
    /// object in the assembly, and how the assembly will show it.
    pub names: Vec<(ObjectName, ObjectName, String)>,
    /// The components that come back, but patterns' copies.
    pub components: Vec<String>,
    /// How many come back, the copies too.
    pub count: usize,
    /// Those numbered anew: what each is called inside, and what it will be.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub renamed: Vec<(String, String)>,
    /// The patterns that come back, and whether each is a circular one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patterns: Vec<(String, bool)>,
    /// The mates inside that come back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub back: Vec<String>,
    /// The mates on the sub-assembly, which hold its components again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holding: Vec<String>,
    /// Those of `holding` that must be attached again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<String>,
    /// The mates inside on the sub-assembly's own planes or origin, which go
    /// with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<String>,
    /// Its file, which stays; none: the assembly keeps it in its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CopyParams {
    pub doc: DocId,
    /// What is copied: one copy an entry, in this order.
    pub components: Vec<ObjectName>,
    /// Where each copy goes, one for each of `components`; none: each where
    /// its original is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub placements: Vec<Placement>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PatternParams {
    pub doc: DocId,
    /// The pattern to change; none makes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<ObjectName>,
    pub seeds: Vec<ObjectName>,
    pub how: cad_core::assembly::PatternHow,
    /// Its direction or axis: an edge, a face or a datum.
    pub along: cad_core::assembly::MateRef,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    /// Its second direction, with `how`'s `rows` and only with
    /// them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub across: Option<cad_core::assembly::MateRef>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip_across: bool,
    /// The instances to leave out, each a copy's index (1 the first past the
    /// seed), for every seed; one past the count is
    /// dropped, and one at least must stay.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skip: Vec<u32>,
    /// Its values as typed, by value (`count`, and `spacing` or `angle`; a
    /// second direction's `count2` and `spacing2`), each bound to the variables it names; a value
    /// left out follows nothing.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub expressions: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetMeshParams {
    pub doc: DocId,
    pub components: Vec<ObjectName>,
    pub level: cad_core::assembly::MeshLevel,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReorderParams {
    pub doc: DocId,
    /// What moves, kept in the order the assembly lists them.
    pub components: Vec<ObjectName>,
    /// The component they go just after; none: first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<ObjectName>,
    /// Mates that move instead of components, kept in the
    /// order the assembly lists them; `after` is then a mate.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mates: Vec<ObjectName>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetVisibleParams {
    pub doc: DocId,
    pub components: Vec<ObjectName>,
    pub visible: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetHiddenParams {
    pub doc: DocId,
    pub component: ObjectName,
    pub item: HiddenItem,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplaceParams {
    pub doc: DocId,
    pub components: Vec<ObjectName>,
    pub source: PartSource,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RelinkParams {
    pub doc: DocId,
    /// Each file as those sub-assemblies name it, and where it is now.
    pub files: Vec<(std::path::PathBuf, std::path::PathBuf)>,
}

/// A drag's phase (`assembly.move`): begin opens one undo step ("Move
/// Component") unless the app opened a transaction, each update moves and
/// solves, end commits, cancel puts everything back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MovePhase {
    Begin,
    Update,
    End,
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveParams {
    pub doc: DocId,
    pub component: ObjectName,
    /// What inside a flexible sub-assembly is moved, by its path in it; none:
    /// the component. `placement` is then where that is in the assembly, and
    /// `pull`'s point in its frame.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub within: Vec<ObjectName>,
    /// Where the pointer asks the component to be; the solve takes it to
    /// the nearest place its mates allow. Ignored on `end` and `cancel`,
    /// and when `pull` is given.
    pub placement: Placement,
    /// None: one move, its own undo step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<MovePhase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<Pull>,
    /// It turns the component (Rotate Component, a gizmo's ring): the
    /// undo step is `Rotate Component`, else `Move Component`. A drag sends it on every
    /// phase.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rotate: bool,
    /// Where the app's own solve of a drag put the other components it moved, sent with the placement it was let go at: set as
    /// they are before the solve, so the engine lands where the app showed.
    /// Empty: the engine finds them, moving them as little as it can.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<Placed>,
}

/// A component and where it is (`MoveParams::others`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub component: ObjectName,
    /// As [`MoveParams::within`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub within: Vec<ObjectName>,
    pub placement: Placement,
}

/// A drag's pull (`assembly.move`): `point`, in the component's own
/// frame, brought as near the pointer's ray (`origin`, `direction`, world
/// mm) as the mates allow, so what was grabbed stays under the pointer.
/// A placement on a plane facing the camera, solved, fell
/// short of the pointer wherever the free direction ran into the screen.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pull {
    pub point: [f64; 3],
    pub origin: [f64; 3],
    pub direction: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FixParams {
    pub doc: DocId,
    pub components: Vec<ObjectName>,
    pub fixed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlexibleParams {
    pub doc: DocId,
    pub components: Vec<ObjectName>,
    pub flexible: bool,
}

/// A mate asked for as its tool's call (protocol 4): `entities` its two picks,
/// each a component's
/// element, one of its planes, axes or its origin (or the assembly's own) by
/// its token, or a component whole; options `kind`, `align` (left out: as
/// they point now, or as the mate edited had them) and `flip`; params
/// `distance` (mm, not negative) or `angle` (degrees, 0..180).
/// `expressions` binds the value to variables as typed (`{"distance":
/// "=gap*2"}`, the param what it comes to); none unbinds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MateCreateParams {
    pub doc: DocId,
    pub call: ToolCall,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub expressions: Expressions,
}

/// A mate changed to what its call says, as [`MateCreateParams`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MateUpdateParams {
    pub doc: DocId,
    pub mate: ObjectName,
    pub call: ToolCall,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub expressions: Expressions,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SuppressParams {
    pub doc: DocId,
    pub mates: Vec<ObjectName>,
    pub suppressed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentSuppressParams {
    pub doc: DocId,
    pub components: Vec<ObjectName>,
    pub suppressed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EntitiesParams {
    pub doc: DocId,
    pub refs: Vec<MateRef>,
}

/// In the order asked: each in its component's own frame (place it with
/// the component's placement); `None` for an element a mate cannot take
/// (a spline, a cone).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EntitiesResult {
    pub entities: Vec<Option<Entity>>,
    /// Those on something that moves inside a flexible sub-assembly, by their
    /// place in the list: its path there. The entity is then in its frame.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub within: std::collections::BTreeMap<usize, Vec<ObjectName>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssemblyResult {
    /// The assembly after it: placements solved, definition counted.
    pub tree: DocumentState,
    /// The component inserted, or the mate made; a copy's first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<ObjectName>,
    /// What `assembly.copy` made, one for each component it copied, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copies: Vec<ObjectName>,
    /// A mate's: a verdict per entity, in its call's order (`Ok`, or
    /// `Refused` with why), as a feature's are (`FeatureResult::verdicts`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub verdicts: Verdicts,
    /// The mates the one made or changed cannot be met with, each alone,
    /// where it conflicts (`MateStatus::Conflicting`); empty where it takes
    /// more than one of them to make way for it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub against: Vec<ObjectName>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drag's update pulls the grabbed point toward the pointer's ray;
    /// a move without one leaves `pull` off the wire.
    #[test]
    fn a_pull_on_the_wire() {
        let v = serde_json::json!({
            "doc": 1, "component": "Pin", "phase": "update",
            "placement": {"translation": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0]},
            "pull": {"point": [0.0, 0.0, 5.0], "origin": [10.0, 0.0, 100.0], "direction": [0.0, 0.0, -1.0]}
        });
        let p: MoveParams = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(p.pull.unwrap().point, [0.0, 0.0, 5.0]);
        assert_eq!(serde_json::to_value(&p).unwrap(), v);
        let plain = MoveParams { pull: None, ..p };
        assert!(serde_json::to_value(&plain).unwrap().get("pull").is_none());
        assert!(
            serde_json::to_value(&plain)
                .unwrap()
                .get("rotate")
                .is_none()
        );
    }

    /// A drag solved in the app sends where it put the others with the
    /// placement it was let go at; a move without any leaves them off the
    /// wire.
    #[test]
    fn others_on_the_wire() {
        let v = serde_json::json!({
            "doc": 1, "component": "Pin", "phase": "update",
            "placement": {"translation": [1.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0]},
            "others": [{"component": "Plate",
                "placement": {"translation": [0.0, 2.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0]}}]
        });
        let p: MoveParams = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(p.others[0].component, ObjectName::from("Plate"));
        assert_eq!(serde_json::to_value(&p).unwrap(), v);
        let plain = MoveParams {
            others: vec![],
            ..p
        };
        assert!(
            serde_json::to_value(&plain)
                .unwrap()
                .get("others")
                .is_none()
        );
    }

    /// A turn names its undo step; a move leaves
    /// `rotate` off the wire.
    #[test]
    fn a_turn_on_the_wire() {
        let v = serde_json::json!({
            "doc": 1, "component": "Pin", "phase": "begin", "rotate": true,
            "placement": {"translation": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0]}
        });
        let p: MoveParams = serde_json::from_value(v.clone()).unwrap();
        assert!(p.rotate);
        assert_eq!(serde_json::to_value(&p).unwrap(), v);
    }

    #[test]
    fn sources_and_mate_calls_on_the_wire() {
        let open: PartSource = serde_json::from_value(serde_json::json!({"part": 3})).unwrap();
        assert_eq!(open, PartSource::Open { part: DocId(3) });
        let file: PartSource =
            serde_json::from_value(serde_json::json!({"path": "/tmp/Pin.FCStd"})).unwrap();
        assert!(matches!(file, PartSource::File { .. }));
        let mate: MateCreateParams = serde_json::from_value(serde_json::json!({
            "doc": 1,
            "call": {
                "tool": "assembly.mate", "version": 2,
                "inputs": {"entities": [
                    {"object": "Plate", "element": "Face6"},
                    {"object": "Block", "element": "Face5"}
                ]},
                "options": {"kind": "coincident", "align": "anti_aligned"}
            }
        }))
        .unwrap();
        let tool = &cad_tools::MATE;
        assert_eq!(mate.call.chosen(tool, "kind"), Some("coincident"));
        assert_eq!(mate.call.chosen(tool, "align"), Some("anti_aligned"));
        assert_eq!(mate.call.input("entities").len(), 2);
        assert!(mate.expressions.is_empty());
        let e: Entity = serde_json::from_value(serde_json::json!({
            "form": "cylinder", "origin": [20.0, 30.0, 0.0], "axis": [0.0, 0.0, 1.0], "radius": 5.0
        }))
        .unwrap();
        assert_eq!(e.radius(), 5.0);
    }
}
