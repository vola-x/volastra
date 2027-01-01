//! Typed params and results, one module per method area. Method names are
//! `area.verb` strings; the constants here are the only place they are spelled
//! out on the Rust side.

use cad_core::document::DocumentState;
use cad_core::ids::{DocId, ElementName, ObjectName};
use cad_core::property::PropertyInfo;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub mod kernel {
    use super::*;

    /// First call after the ready sentinel.
    pub const HELLO: &str = "kernel.hello";
    /// Graceful exit; the process ends after the response.
    pub const SHUTDOWN: &str = "kernel.shutdown";
    /// Stops a long request while it runs: an Import
    /// reading its file or making its bodies looks for this between its
    /// steps and fails `stopped`. Sent while that request is in flight
    /// (the client does not wait for it), answered after it, `null`;
    /// with nothing running it does nothing.
    pub const STOP: &str = "kernel.stop";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct HelloResult {
        pub protocol_version: u32,
        /// Which engine answers, for people: `FreeCAD`, `Mock`. The UI
        /// never branches on it; differences between engines go
        /// in `capabilities`.
        pub engine: String,
        /// e.g. `1.1.4`
        pub engine_version: String,
        /// What the engine is built on, name to version, for the about box
        /// and bug reports: `OCCT`, `Python`.
        #[serde(default)]
        pub components: std::collections::BTreeMap<String, String>,
        pub platform: String,
        /// Optional features the kernel supports, e.g. `numpy`, `assembly`.
        #[serde(default)]
        pub capabilities: Vec<String>,
        /// The tool contracts the engine builds, by id and version: the app hides a
        /// tool not listed, or listed at another version, as it hides any
        /// command that does nothing. FreeCAD's kernel lists
        /// none (frozen); its client says which it builds
        /// (`cad-kernel`'s launcher).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub tools: Vec<ToolVersion>,
    }

    /// A tool contract an engine builds: its id (`cad_tools::Tool::id`,
    /// its command) and the version it builds.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ToolVersion {
        pub id: String,
        pub version: u32,
    }

    impl ToolVersion {
        pub fn of(tool: &cad_tools::Tool) -> Self {
            Self {
                id: tool.id.to_owned(),
                version: tool.version,
            }
        }

        /// Every contract, as an engine that builds them all lists them.
        pub fn every() -> Vec<Self> {
            cad_tools::ALL.iter().map(|t| Self::of(t)).collect()
        }
    }
}

pub mod doc {
    use super::*;
    pub const NEW: &str = "doc.new";
    pub const OPEN: &str = "doc.open";
    pub const SAVE: &str = "doc.save";
    pub const CLOSE: &str = "doc.close";
    /// The document's name, set without its file's: a title (the PDM). Never an
    /// undo step. -> `DocInfo`
    pub const RENAME: &str = "doc.rename";
    /// The document is this file from now on, nothing written: a working
    /// copy it was saved as before it had one (the PDM's Add saves into a
    /// new folder and the item's working copy is made from that). -> `DocInfo`
    pub const SET_FILE: &str = "doc.set_file";
    pub const LIST: &str = "doc.list";
    /// Full tree snapshot as `DocumentState`.
    pub const TREE: &str = "doc.tree";
    pub const RECOMPUTE: &str = "doc.recompute";
    /// A part opened with `rebuild_later` built as it would have been as it
    /// opened, each object it builds said in `doc.progress`
    /// events; any other part rebuilt as after a change. `kernel.stop`
    /// stops it, what it had not built waiting for the next rebuild.
    /// `DocParams` -> `DocumentState`
    pub const REBUILD: &str = "doc.rebuild";
    pub const UNDO: &str = "doc.undo";
    pub const REDO: &str = "doc.redo";
    /// Transactions group kernel mutations into one undo step. While
    /// one is open, every mutating method joins it instead of making its own
    /// step (a sketch session: accept commits, discard aborts), and
    /// `doc.undo` / `doc.redo` are refused.
    pub const TRANSACTION_BEGIN: &str = "doc.transaction_begin";
    pub const TRANSACTION_COMMIT: &str = "doc.transaction_commit";
    pub const TRANSACTION_ABORT: &str = "doc.transaction_abort";
    /// the app's own data kept in the document's file, by
    /// section (`doc.save`'s `data`), as it was last saved or opened.
    /// -> [`DataResult`]
    pub const DATA: &str = "doc.data";
    /// Engines whose Import feature reads STEP files list this
    /// (`feature.import`).
    pub const IMPORT_STEP_CAPABILITY: &str = "import.step";
    /// Engines whose Import also takes a CAD part's file (`.volapart`,
    /// its bodies as it last saved them) list this: the app offers CAD Part… and PDM Part… then.
    pub const IMPORT_CAD_CAPABILITY: &str = "import.cad";
    /// An Import says how far the engine's read of its file is
    /// (`FeatureProgress::fraction`), not only the bodies it makes.
    pub const IMPORT_PROGRESS_CAPABILITY: &str = "import.progress";
    /// What files an engine saves, as `files.<extension>`: the app's own
    /// engine lists one per kind, `files.volapart`, `files.volaasm` and
    /// `files.voladraw`, saves under
    /// those (or Imbrex's store's `.vola`) and opens a file by what it
    /// holds, whatever its extension. The app names every file it makes
    /// for a document with its kind's (Save As, autosaves; Imbrex's items
    /// keep `item.vola`).
    pub const FILES_CAPABILITY_PREFIX: &str = "files.";

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct NewParams {
        pub label: String,
        /// A part: the document gets its part, made outside any
        /// transaction so it is ready to sketch on and not an undo step.
        #[serde(default)]
        pub part: bool,
        /// An assembly: the document gets its assembly, empty,
        /// likewise not an undo step.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub assembly: bool,
        /// A sketch entity template: one sketch on the
        /// top plane, empty, its origin the point it is placed by; saved as
        /// a template file. Not an undo step.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub template: bool,
        /// What a template starts with instead of an empty sketch: one a part keeps, opened to be edited.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub content: Option<Box<crate::sketch::TemplateCopy>>,
        /// An algorithmic part (`algo`): a part whose
        /// features its script makes, its script empty. Not an undo step.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub algorithmic: bool,
        /// An algorithmic part's starting script (the tab opens with a
        /// script that builds), run as it is made, not an undo step.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub script: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct OpenParams {
        pub path: PathBuf,
        /// `path` is an autosave of a document (a copy, `doc.save`'s
        /// `copy`): it opens as that document, its file `file` (none: one
        /// never saved) and its name `label`, so Save writes the user's
        /// file, never the autosave.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub recovered: Option<Recovered>,
        /// Answer once the file is read, before what it must rebuild is
        /// built: the answer's `rebuild` lists it, the part
        /// shows its saved shapes, and only `doc.tree`, `doc.data`,
        /// `shape.tessellate`, `doc.rebuild` and `doc.close` are taken for
        /// it until `doc.rebuild` has built it. Without it, the open builds
        /// it first, as always.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub rebuild_later: bool,
        /// The folder the parts it keeps in its own file lay in
        /// (`Assembly::inside`) before its engine stopped:
        /// it has them there again, those there already as they are, since
        /// tabs of theirs are open on them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub inside: Option<PathBuf>,
    }

    /// What a part opened with `rebuild_later` must build before it is
    /// the part.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct RebuildDue {
        /// The objects to build, by name, in timeline order.
        pub objects: Vec<String>,
        /// The geometry engine version the file's results were built by;
        /// none in a file from before it was kept.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub built_by: Option<u32>,
        /// This engine's geometry engine version.
        #[serde(default)]
        pub engine: u32,
        /// The file kept results to show while it rebuilds.
        #[serde(default)]
        pub saved: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Recovered {
        #[serde(default)]
        pub file: Option<PathBuf>,
        pub label: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct DocParams {
        pub doc: DocId,
    }

    /// `doc.rename`: its name, and its part's (or assembly's).
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct RenameParams {
        pub doc: DocId,
        pub name: String,
    }

    /// `doc.set_file`: the file, which must be there; the name stays.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetFileParams {
        pub doc: DocId,
        pub path: std::path::PathBuf,
    }

    /// `doc.save`. With a transaction the app opened still open (a sketch
    /// being edited) the document saves as it is and the transaction
    /// stays open.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct SaveParams {
        pub doc: DocId,
        /// `None` saves in place; `Some` is Save As (the document takes the
        /// file's name), or with `copy` where the copy goes.
        #[serde(default)]
        pub path: Option<PathBuf>,
        /// Writes a copy to `path` and leaves the document as it is: its
        /// file, its name (autosave).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub copy: bool,
        /// Save As keeping the document's name rather than taking its
        /// file's (the PDM: every item's file is `item.FCStd`, its name
        /// its title, kept in the `file` section's `name`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub keep_name: bool,
        /// The uid the file is written with; none: the
        /// document's. A new one for Save As of a document that had a file
        /// and for a copy out of Imbrex, so a copy is never taken for its
        /// original; a drawing's own, whose document is made for the save.
        /// Without `copy` the document takes it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub uid: Option<String>,
        /// The app's own data, kept in the file beside the engine's
        /// objects and stored unread, by section (`view`, `materials`,
        /// `drawing`, ...): a value replaces its section, `null` removes
        /// it, a section not named stays. Read back with `doc.data`.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        pub data: BTreeMap<String, serde_json::Value>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct DocInfo {
        pub id: DocId,
        pub label: String,
        pub path: Option<PathBuf>,
        pub modified: bool,
        /// The document's lasting identity: made with it, kept by every
        /// save but one given a new one (`SaveParams::uid`: Save As, a
        /// copy), so a drawing finds a part that moved and Imbrex knows a
        /// document it holds.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub uid: Option<String>,
        /// What became of another program's file opened as a part of our own
        /// features: said by the `doc.open` that made it, never again.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub made_in: Option<MadeIn>,
        /// The file could not be read whole: something in
        /// it (an object, a value, a file it holds) did not come back, so
        /// the document may lack it. Said by the `doc.open` that read it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub partly_read: bool,
        /// What a part opened with `rebuild_later` must build before it is
        /// the part; none once built.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub rebuild: Option<RebuildDue>,
        /// A sketch entity template: a part holding one
        /// sketch, its origin the point the template is placed by, and the
        /// variables a placed copy takes; saved, it is a template file again
        /// (`kind` "sketch_entity_template" in its manifest).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub template: bool,
        /// An algorithmic part's document: its features
        /// are what its script makes (`algo`), saved as its script alone,
        /// plain text (`cad_brand::algo_ext!`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub algorithmic: bool,
    }

    /// Another program's file as the part it opened as: [`DocInfo::made_in`].
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct MadeIn {
        /// The program ("FreeCAD").
        pub program: String,
        /// How many steps the file has.
        pub steps: u32,
        /// Those that are a fixed shape here, or nothing, in order.
        #[serde(default)]
        pub fixed: Vec<FixedStep>,
        /// The bodies whose shape is not the file's.
        #[serde(default)]
        pub unlike: Vec<UnlikeBody>,
        /// The relations and dimensions of its sketches left out.
        #[serde(default)]
        pub relations_left_out: u32,
        /// Copies it places of a body or of another file's, left out.
        #[serde(default)]
        pub copies_left_out: u32,
        /// What became of the rest of an assembly; none: it is a part.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub assembly: Option<AssemblyMadeIn>,
    }

    /// Another program's assembly as the one it opened as: what
    /// [`MadeIn::assembly`] says besides its parts' steps. A file it links that
    /// was not found is a missing part, as in any assembly.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct AssemblyMadeIn {
        /// How many joints the file has.
        pub joints: u32,
        /// Those with no mates here.
        #[serde(default)]
        pub joints_left_out: Vec<NotMade>,
        /// What it holds that no component was made of.
        #[serde(default)]
        pub left_out: Vec<NotMade>,
        /// The parts that are their geometry alone, their own files' steps not
        /// read.
        #[serde(default)]
        pub shapes: Vec<NotMade>,
        /// It holds its parts by relations of an add-on's, none of which is read.
        #[serde(default)]
        pub add_ons_relations: bool,
    }

    /// Something of another program's file that is not here.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct NotMade {
        /// As the file calls it.
        pub name: String,
        /// Why, after its name and a colon.
        #[serde(with = "cad_words::wire")]
        pub why: cad_words::Text,
    }

    /// A body whose shape is not the one the file has for it.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct UnlikeBody {
        /// The part it is in, where the file is an assembly.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub part: Option<String>,
        /// As the file calls it.
        pub body: String,
    }

    /// One step of another program's file that is no feature here.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct FixedStep {
        /// The part it is in, where the file is an assembly.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub part: Option<String>,
        /// As the file calls it.
        pub step: String,
        /// The row it is in the tree, by its label; none where nothing came
        /// of it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub row: Option<String>,
        /// Why, after its name and a colon.
        #[serde(with = "cad_words::wire")]
        pub why: cad_words::Text,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct DataResult {
        #[serde(default)]
        pub sections: BTreeMap<String, serde_json::Value>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct TransactionParams {
        pub doc: DocId,
        /// Undo-menu label, e.g. `Add line`, in English.
        pub name: cad_words::StepName,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct RecomputeFailure {
        pub object: ObjectName,
        /// Kernel's message, already humanised where possible, by its id
        /// where the catalogue has it.
        #[serde(with = "cad_words::wire")]
        pub message: cad_words::Text,
        /// The engine's words behind the message, for the details panel:
        /// the app's, never OCCT's own, which the engine logs.
        #[serde(default)]
        pub raw: String,
        /// Sub-elements the kernel could blame (e.g. the open wire's end
        /// vertices), for highlighting.
        #[serde(default)]
        pub elements: Vec<ElementName>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct RecomputeResult {
        pub ok: bool,
        #[serde(default)]
        pub failures: Vec<RecomputeFailure>,
        /// Objects whose shape changed; the UI re-tessellates only these.
        #[serde(default)]
        pub changed: Vec<ObjectName>,
        pub tree: DocumentState,
    }

    #[cfg(test)]
    mod tests {
        use cad_core::document::FeatureKind;

        /// An Import on the wire: what it reports as it
        /// goes, and its feature's kind; and the kind of a body imported
        /// before Import was one feature.
        #[test]
        fn an_import_on_the_wire() {
            use crate::methods::events::{FeatureProgress, ProgressPhase};
            use crate::methods::feature::FoundBody;

            let v = serde_json::json!({
                "doc": 3, "phase": "bodies", "done": 12, "total": 40,
                "body": {"name": "Fin", "kind": "solid", "object": "Imported011", "ticked": true},
                "mesh": {"faces": [], "edges": [], "vertex_count": 0, "bbox": [[0, 0, 0], [1, 1, 1]]}
            });
            let p: FeatureProgress = serde_json::from_value(v).unwrap();
            assert_eq!(p.phase, ProgressPhase::Bodies);
            assert_eq!((p.done, p.total), (Some(12), Some(40)));
            assert_eq!(
                p.body,
                Some(FoundBody {
                    name: "Fin".into(),
                    kind: cad_core::document::BodyKind::Solid,
                    object: "Imported011".into(),
                    ticked: true
                })
            );
            let reading: FeatureProgress =
                serde_json::from_value(serde_json::json!({"doc": 3, "phase": "reading"})).unwrap();
            assert_eq!(
                (reading.phase, reading.fraction),
                (ProgressPhase::Reading, None)
            );
            let kind = serde_json::to_value(FeatureKind::Import).unwrap();
            assert_eq!(kind, serde_json::json!({"kind": "import"}));
            assert_eq!(FeatureKind::Import.display_name(), "Import");
            let kind = serde_json::to_value(FeatureKind::Imported).unwrap();
            assert_eq!(kind, serde_json::json!({"kind": "imported"}));
            assert_eq!(FeatureKind::Imported.display_name(), "Imported");
        }

        /// Update from File on the wire: said in the answer.
        #[test]
        fn update_from_file_on_the_wire() {
            use crate::methods::feature::{FeatureResult, ImportUpdate};

            let r: FeatureResult = serde_json::from_value(serde_json::json!({
                "feature": "Import",
                "recompute": {"ok": false, "failures": [], "changed": [],
                              "tree": cad_core::document::DocumentState::default()},
                "updated": {"bodies": 3, "new": ["Washer"], "gone": ["Spacer"],
                            "renamed": [["Cover", "Lid"]], "found": 4,
                            "lost": [{"feature": "Fillet", "label": "Fillet1", "what": "edge",
                                      "body": "Spacer", "element": "Edge3",
                                      "reason": "Spacer is not in the file any more"}]}
            }))
            .unwrap();
            let u: ImportUpdate = r.updated.unwrap();
            assert_eq!((u.bodies, u.found, u.renamed[0][1].as_str()), (3, 4, "Lid"));
            assert_eq!(u.lost[0].label, "Fillet1");
        }
    }
}

pub mod object {
    use super::*;
    pub const PROPERTIES: &str = "object.properties";
    pub const SET_VISIBLE: &str = "object.set_visible";
    /// Rename the user-facing label.
    pub const SET_LABEL: &str = "object.set_label";
    pub const DELETE: &str = "object.delete";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ObjectParams {
        pub doc: DocId,
        pub object: ObjectName,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct PropertiesResult {
        pub properties: Vec<PropertyInfo>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetVisibleParams {
        pub doc: DocId,
        pub object: ObjectName,
        pub visible: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetLabelParams {
        pub doc: DocId,
        pub object: ObjectName,
        pub label: String,
    }
}

/// The part's bodies and its library of materials and finishes. Both are document state: saved with the
/// part and each change one undo step.
pub mod part {
    use super::*;
    use cad_core::materials::LookKind;

    /// Engines that answer [`RESULT`] and take a part's result from another
    /// engine (`assembly.part_result`) list this: a document never moves
    /// to another engine for an assembly to use it.
    pub const RESULT_CAPABILITY: &str = "part.result";
    /// What a part's users take of it: its bodies at the bar. [`ResultParams`]
    /// -> [`PartResult`], each body not in `have` with two attachments,
    /// `<version>.shape` (OCCT's binary BRep) and `<version>.ids` (its
    /// element ids), opaque to the app, which forwards them as they come.
    pub const RESULT: &str = "part.result";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ResultParams {
        pub doc: DocId,
        /// The versions the asker holds: those bodies come without bytes.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub have: Vec<String>,
        /// The asker draws sheet metal flat (a drawing):
        /// each sheet metal body comes with its flat (`ResultBody::flat`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub flats: bool,
        /// Which of its configurations the asker uses;
        /// none: its default. One that is out of date is built for it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub configuration: Option<cad_core::ids::ConfigurationId>,
        /// An algorithmic part's arguments the asker uses,
        /// by name, any other its default: the part as that set, built apart
        /// from the set its tab shows, which does not change. None: as it
        /// shows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub arguments: Option<std::collections::BTreeMap<String, serde_json::Value>>,
        /// The asker has a flexible use of it: a sub-assembly says what moves
        /// in it (`PartResult::joints`) whatever its mates are.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub joints: bool,
    }

    /// A part's result: who it is, and its bodies in the part's order, which
    /// is what `Face6` of it counts through.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct PartResult {
        pub label: String,
        #[serde(default)]
        pub path: Option<PathBuf>,
        #[serde(default)]
        pub uid: Option<String>,
        pub bodies: Vec<ResultBody>,
        /// An assembly's: what is in it, its components' bodies in the order
        /// `bodies` lists them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub inner: Option<Vec<cad_core::assembly::InnerComponent>>,
        /// The configuration asked for (`ResultParams::configuration`),
        /// the part's configurations, and the one this result is: the one
        /// asked for where the part has it, else its default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub configuration: Option<cad_core::ids::ConfigurationId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub configurations: Vec<cad_core::assembly::PartConfiguration>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub used: Option<cad_core::ids::ConfigurationId>,
        /// What its properties come to as `used`, by key, empty where unset: what an assembly's BOM reads of it.
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        pub properties: std::collections::BTreeMap<String, String>,
        /// Its bodies' numbers as `used`, by body name.
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        pub numbers: std::collections::BTreeMap<String, [String; 2]>,
        /// What an algorithmic part's set came to, where one was asked for: its key, part number and description.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub arguments: Option<cad_core::algo::SetBuilt>,
        /// The sketches and planes it offers to other parts as `used`, each whole, and what it uses of theirs; an
        /// assembly's, those every part in it offers.
        #[serde(
            default,
            skip_serializing_if = "crate::interface::WholeInterface::is_empty"
        )]
        pub interface: crate::interface::WholeInterface,
        /// The holes its Hole features made, for a drawing's callouts.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub holes: Vec<super::drawing::PublishedHole>,
        /// An assembly's: something in it can move against the rest of it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub moves: bool,
        /// An assembly's, where something moves or it was asked: what moves in it
        /// and what holds that.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub joints: Option<cad_core::assembly::Joints>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct ResultBody {
        /// Its lasting id in the part.
        pub id: u64,
        pub name: ObjectName,
        /// As the part's tree names it.
        #[serde(default)]
        pub label: String,
        /// This state of it: the same version is the same shape.
        pub version: String,
        /// `solid` or `surface`.
        pub kind: String,
        /// Its two attachments follow, in the bodies' order.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub sent: bool,
        /// A sheet metal body's flat, when the asker asked for flats
        /// (`ResultParams::flats`): sent whole every time, being small.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub flat: Option<super::drawing::PublishedFlat>,
        /// Its own part, where it is: what Split Part
        /// offers. A modelling helper is never sent.
        #[serde(
            default,
            skip_serializing_if = "cad_core::properties::BodyRole::is_piece"
        )]
        pub role: cad_core::properties::BodyRole,
        /// An assembly's: the part's body it is one use of.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub mesh_of: Option<MeshOf>,
    }

    /// What an assembly's body is drawn from: a body of
    /// one of its parts, through every sub-assembly between them, so that
    /// all its uses are meshed once.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct MeshOf {
        /// That body's version.
        pub version: String,
        /// Where it sits, a rigid motion's three rows of four.
        pub at: [f64; 12],
        /// Its component, or one it is inside, is drawn Fast.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub fast: bool,
    }

    /// Renames bodies or sets their material or finish, all of
    /// `bodies` as one undo step. `bodies` are `Body::name`s. -> DocumentState
    pub const SET_BODIES: &str = "part.set_bodies";
    /// An edit of the app's material library, one step of the
    /// part's undo called `name`: the part keeps `step` (`Part::
    /// library_step`), so an undo or redo of it tells the app which of its
    /// edits to take back or make again; `renames` say what bodies naming
    /// an entry now name, in the same step. -> DocumentState
    pub const LIBRARY_STEP: &str = "part.library_step";
    /// Deletes features and sketches of the part together, one
    /// undo step. With `ask`, a delete that would break
    /// features that build now is taken back, the part as it was, and
    /// the reply names them: Confirm Delete asks whether to
    /// delete them too. -> [`DeleteFeaturesResult`]
    pub const DELETE_FEATURES: &str = "part.delete_features";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct DeleteFeaturesParams {
        pub doc: DocId,
        /// Features and sketches, by name: a feature goes with all it is
        /// made of; a sketch it absorbed stays unless named too.
        pub objects: Vec<ObjectName>,
        /// Take the delete back when it breaks anything (`breaks`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub ask: bool,
        /// The undo step's name; the engine's own ("Delete Fillet1",
        /// "Delete 3 items") when none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub name: Option<cad_words::StepName>,
    }

    /// The tree after the delete, or, asked and something breaks, none:
    /// nothing changed.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct DeleteFeaturesResult {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub tree: Option<DocumentState>,
        /// The features and sketches that built before and fail after,
        /// in the timeline's order (those deleted aside): what an asked
        /// delete would break, or what this one broke.
        #[serde(default)]
        pub breaks: Vec<Broken>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Broken {
        pub name: ObjectName,
        pub label: String,
    }

    /// The lasting id of each of `elements` of `object`, as a
    /// reference `drawing.reference.resolve` takes (`id:e12`), or none
    /// where the part has none for it now (its bar moved up, a tool
    /// previewing, no such element): the selection's, found again after a
    /// rebuild, an undo or a redo. Writes nothing.
    /// -> [`ElementIdsResult`]
    pub const ELEMENT_IDS: &str = "part.element_ids";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ElementIdsParams {
        pub doc: DocId,
        pub object: ObjectName,
        /// Faces, edges or vertices of the part as the app names them.
        pub elements: Vec<ElementName>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct ElementIdsResult {
        /// One per element, in order.
        pub ids: Vec<Option<String>>,
    }

    /// The part's bodies written for manufacturing: STEP (exact),
    /// STL or 3MF (meshes of the solid bodies). Engines that can list
    /// [`EXPORT_CAPABILITY`]. -> [`ExportResult`]
    pub const EXPORT: &str = "part.export";

    /// The engine has the Base, Collapse and Free mode: without it the app
    /// hides their commands.
    pub const FREE_CAPABILITY: &str = "part.free";

    /// Folds every feature of the part into its Base, as the part stands at
    /// the end of its timeline: one undo step, "Collapse". {doc, shown?} ->
    /// the tree (`DocumentState`). Refused, changing nothing, with more
    /// than one configuration, the rollback bar not at the end, a
    /// transaction open, in an assembly, and with nothing to collapse.
    pub const COLLAPSE: &str = "part.collapse";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct CollapseParams {
        pub doc: DocId,
        /// What shows: the sketches and curves whose curves go into the
        /// Curves (in a part Hide and Show are the app's, over the engine's
        /// visibility); none: those the engine shows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub shown: Option<Vec<ObjectName>>,
    }

    /// Puts the part in Free mode or back in Features mode: one undo step,
    /// named as the app's commands are,
    /// "Convert to Freeform" or "Convert to Features". {doc, mode,
    /// collapse?, shown?} -> the tree (`DocumentState`). Free while the timeline
    /// holds nothing but the Base, the Curves and reference geometry, with
    /// one configuration; with `collapse` (Convert to Freeform…) its features
    /// are folded into the Base first, in the same
    /// step, refused as a collapse is. It makes the Curves where there are
    /// none. Features always; nothing is converted. Asking for the mode the
    /// part is in changes nothing.
    pub const SET_MODE: &str = "part.set_mode";

    /// Free mode's Edit: the feature a body's note
    /// kept put back after the Base and the Curves, as it was, and the rows of
    /// the bodies it made taken out of the Base, inside a transaction the app
    /// opened ("Edit Loft1"); from there the app edits it as any feature
    /// (`feature.get`, `feature.update`) and the commit folds it again, each
    /// body taking back its id, name, label and looks. {doc, body} -> {feature}.
    /// Refused with no transaction open, outside Free mode, and for a body with
    /// no note that holds (`Body.made` none).
    pub const REMAKE: &str = "part.remake";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct RemakeParams {
        pub doc: DocId,
        /// The body, by its `Body::name` or `Body::id`.
        pub body: ObjectName,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct RemakeResult {
        /// The feature put back, to edit.
        pub feature: ObjectName,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetModeParams {
        pub doc: DocId,
        pub mode: cad_core::document::PartMode,
        /// To Free: the features folded into the Base first, in the same
        /// step (`part.collapse`'s work and refusals); none to fold, nothing
        /// done for it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub collapse: bool,
        /// With `collapse`: what shows, as [`CollapseParams::shown`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub shown: Option<Vec<ObjectName>>,
    }

    /// The engine lays sheet metal flat, and has its tools.
    pub const SHEET_METAL_CAPABILITY: &str = "sheet_metal";

    /// The part's sheet metal bodies at the bar as they lie flat: a view of
    /// them, never a change to the part. {doc} -> [`FlatResult`].
    pub const FLAT: &str = "part.flat";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct FlatParams {
        pub doc: DocId,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct FlatResult {
        pub bodies: Vec<FlatBody>,
    }

    /// One sheet metal body flat, or why it does not lie flat.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct FlatBody {
        pub body: ObjectName,
        /// Why it stays folded; its other fields mean nothing then.
        #[serde(
            with = "cad_words::wire::option",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        pub refused: Option<cad_words::Text>,
        /// Near where, mm.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub at: Option<[f64; 3]>,
        /// Mm, the flat's own box.
        #[serde(default)]
        pub low: [f64; 3],
        #[serde(default)]
        pub high: [f64; 3],
        #[serde(default)]
        pub thickness: f64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub bends: Vec<FlatBendInfo>,
    }

    /// Part `part.bends`: every bend of each sheet body at the bar
    /// and how long it comes to, whether or not the body lies flat.
    pub const BENDS: &str = "part.bends";
    /// `part.set_bend`: a bend given a rule of its own, or none to follow its sheet's.
    /// One undo step. Nothing rebuilds, unless a cut placed in the flat depends on it.
    pub const SET_BEND: &str = "part.set_bend";
    /// `part.set_sheet_rule`: what a sheet body's bends follow, kept on its Base Flange,
    /// so the part rebuilds. A material's table comes whole: the part's own copy.
    pub const SET_SHEET_RULE: &str = "part.set_sheet_rule";
    /// `part.sheet_checks`: what would come back wrong from the shop
    /// on each sheet body at the bar. Warnings: nothing stops a build for them.
    pub const SHEET_CHECKS: &str = "part.sheet_checks";
    /// `part.set_sheet_limits`: what those checks hold the part's sheets to. One undo
    /// step, and nothing rebuilds.
    pub const SET_SHEET_LIMITS: &str = "part.set_sheet_limits";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct BendsParams {
        pub doc: DocId,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct BendsResult {
        pub bodies: Vec<SheetBends>,
    }

    /// One sheet body's bends.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SheetBends {
        pub body: ObjectName,
        /// Mm.
        pub thickness: f64,
        /// What its bends follow unless they have their own.
        pub rule: cad_core::sheet_metal::BendRule,
        /// The feature that rule is kept on; none: this body is a copy or a piece
        /// whose rule cannot be told apart, so it is changed where it was made.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub rule_on: Option<ObjectName>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub bends: Vec<BendInfo>,
    }

    /// One bend: its shape, what it comes to, and what says so.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct BendInfo {
        pub id: u64,
        /// The feature that made it, as the tree names it.
        pub made_by: String,
        /// Degrees.
        pub angle: f64,
        /// Mm.
        pub radius: f64,
        /// Its own rule; none: it follows its sheet's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub own: Option<cad_core::sheet_metal::BendRule>,
        /// What its rule comes to; none where it cannot be used, and `problem` says why.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub length: Option<cad_core::sheet_metal::BendLength>,
        #[serde(
            with = "cad_words::wire::option",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        pub problem: Option<cad_words::Text>,
        /// Its round faces at the bar, `FaceN` of the part: what lights it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub faces: Vec<ElementName>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetBendParams {
        pub doc: DocId,
        pub bend: u64,
        pub rule: Option<cad_core::sheet_metal::BendRule>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetSheetRuleParams {
        pub doc: DocId,
        pub body: ObjectName,
        pub rule: cad_core::sheet_metal::BendRule,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SheetChecksParams {
        pub doc: DocId,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct SheetChecksResult {
        /// The part's limits as typed; one not typed follows the usual rule.
        pub limits: cad_core::sheet_metal::SheetLimits,
        pub bodies: Vec<SheetCheckBody>,
    }

    /// One sheet body's checks.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct SheetCheckBody {
        pub body: ObjectName,
        /// mm.
        pub thickness: f64,
        /// Why it could not be read: it has no flat outline at all.
        #[serde(
            with = "cad_words::wire::option",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        pub refused: Option<cad_words::Text>,
        /// What was looked at, so a clean sheet is seen to have been.
        pub holes: u32,
        pub bends: u32,
        pub used: LimitsUsed,
        pub findings: Vec<SheetFinding>,
    }

    /// The limits as they came to on this sheet, mm: lowest and highest where one depends
    /// on a bend's radius.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct LimitsUsed {
        pub hole_to_bend: f64,
        pub flange: [f64; 2],
        pub relief_width: f64,
        pub relief_depth: [f64; 2],
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum SheetCheck {
        Overlap,
        HoleNearBend,
        ShortFlange,
        SmallRelief,
        RadiusOffTable,
    }

    /// One thing that would come back wrong, and where.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SheetFinding {
        pub kind: SheetCheck,
        #[serde(with = "cad_words::wire")]
        pub message: cad_words::Text,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub bend: Option<u64>,
        /// Faces of the folded part that show it, `FaceN` of the part.
        #[serde(default)]
        pub faces: Vec<ElementName>,
        /// What was measured, in the flat's place.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub line: Option<[[f64; 3]; 2]>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetSheetLimitsParams {
        pub doc: DocId,
        pub limits: cad_core::sheet_metal::SheetLimits,
    }

    /// One bend as it lies in the flat.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct FlatBendInfo {
        pub bend: u64,
        /// Its line, mm, in the middle of its length in the flat.
        pub from: [f64; 3],
        pub to: [f64; 3],
        /// Towards the side it is laid out from.
        pub up: bool,
        /// Degrees.
        pub angle: f64,
        /// Mm.
        pub radius: f64,
        /// Mm.
        pub allowance: f64,
        /// Mm; none from 179°.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub deduction: Option<f64>,
        pub k: f64,
    }
    pub const EXPORT_CAPABILITY: &str = "export";

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub enum ExportFormat {
        #[default]
        #[serde(rename = "step")]
        Step,
        #[serde(rename = "stl")]
        Stl,
        #[serde(rename = "3mf")]
        ThreeMf,
        /// A sheet metal body's flat, to cut from: 1:1 millimetres, lines, arcs and
        /// circles, its bends on layers of their own.
        #[serde(rename = "flat_dxf")]
        FlatDxf,
    }

    impl ExportFormat {
        pub const ALL: [ExportFormat; 4] = [
            ExportFormat::Step,
            ExportFormat::Stl,
            ExportFormat::ThreeMf,
            ExportFormat::FlatDxf,
        ];

        /// The files' extension.
        pub fn ext(self) -> &'static str {
            match self {
                ExportFormat::Step => "step",
                ExportFormat::Stl => "stl",
                ExportFormat::ThreeMf => "3mf",
                ExportFormat::FlatDxf => "dxf",
            }
        }

        pub fn name(self) -> &'static str {
            match self {
                ExportFormat::Step => "STEP",
                ExportFormat::Stl => "STL",
                ExportFormat::ThreeMf => "3MF",
                ExportFormat::FlatDxf => "Flat DXF",
            }
        }

        /// A mesh, not exact geometry.
        pub fn is_mesh(self) -> bool {
            matches!(self, ExportFormat::Stl | ExportFormat::ThreeMf)
        }
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ExportParams {
        pub doc: DocId,
        pub path: PathBuf,
        pub format: ExportFormat,
        /// `Body::name`s; empty: every body at the bar.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub bodies: Vec<ObjectName>,
        /// Meshes: the most a facet strays from the surface, mm.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub tolerance: Option<f64>,
        /// STL: a file a body (`<name> - <body>.stl`) rather than one.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub per_body: bool,
        /// 3MF and STEP: each body's material or finish, by name and
        /// colour (STEP writes the colour on the body's faces).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub looks: Vec<BodyLook>,
        /// Files already there are written over. Without it an export
        /// that would write over one writes nothing and answers them in
        /// `ExportResult::exists`: the app asks first.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub replace: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct BodyLook {
        pub body: ObjectName,
        pub name: String,
        pub color: [u8; 3],
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct ExportResult {
        pub files: Vec<PathBuf>,
        /// Bodies written.
        pub bodies: usize,
        /// Meshes: facets written.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub triangles: Option<u64>,
        /// Bodies left out: surfaces have no inside to mesh.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub skipped: Vec<String>,
        /// Asked without `replace`: the files it would have written over,
        /// nothing written (`files` empty).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub exists: Vec<PathBuf>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetBodiesParams {
        pub doc: DocId,
        pub bodies: Vec<ObjectName>,
        pub change: BodyChange,
        /// The part itself rather than `bodies`: its
        /// material, which every body without a material of its own takes,
        /// a body made later too. Only `material` is set on it; `bodies` is
        /// then empty.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub part: bool,
        /// The undo step's name, the app's: what was applied named as the
        /// user knows it, since a material or finish goes by its id. None: the engine names it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub step: Option<cad_words::StepName>,
    }

    /// One change to bodies. `None` gives back the default: the name of
    /// the last feature that changed the body, no material, Raw, the mass
    /// and centre its material gives.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "set", content = "value", rename_all = "snake_case")]
    pub enum BodyChange {
        Label(Option<String>),
        Material(Option<String>),
        Finish(Option<String>),
        /// Material and finish at once, one step.
        Look {
            material: Option<String>,
            finish: Option<String>,
        },
        /// A mass (kg) and centre (mm, axis by axis) typed over what the
        /// material gives, kept with the body's material.
        /// The whole override: what it leaves out is computed again.
        Mass(Option<cad_core::mass::MassOverride>),
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct LibraryStepParams {
        pub doc: DocId,
        /// The undo step's name ("New Material", "Edit Finish"), in English.
        pub name: cad_words::StepName,
        /// The app's number for the edit, rising.
        pub step: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub renames: Vec<LibraryRename>,
    }

    /// Bodies naming an entry as `from` (its id, or its name from before ids) name `to` instead, or none (`to: None`, deleted). A
    /// rename of an entry needs none: bodies name it by its id.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct LibraryRename {
        pub kind: LookKind,
        pub from: String,
        pub to: Option<String>,
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_delete_of_features_on_the_wire() {
            let p = DeleteFeaturesParams {
                doc: DocId(1),
                objects: vec!["Extrude".into(), "Sketch".into()],
                ask: true,
                name: None,
            };
            assert_eq!(
                serde_json::to_value(&p).unwrap(),
                serde_json::json!({"doc": 1, "objects": ["Extrude", "Sketch"], "ask": true})
            );
            // not asked: no `ask` on the wire, and none read back as false
            let p: DeleteFeaturesParams =
                serde_json::from_value(serde_json::json!({"doc": 1, "objects": ["Fillet"]}))
                    .unwrap();
            assert!(!p.ask && p.name.is_none());
            // asked and something breaks: no tree, the breaks
            let r: DeleteFeaturesResult = serde_json::from_value(serde_json::json!({
                "breaks": [{"name": "Fillet", "label": "Fillet1"}]
            }))
            .unwrap();
            assert!(r.tree.is_none());
            assert_eq!(r.breaks[0].label, "Fillet1");
            // deleted: the tree, and nothing broken
            let r: DeleteFeaturesResult = serde_json::from_value(serde_json::json!({
                "tree": DocumentState::default(), "breaks": []
            }))
            .unwrap();
            assert!(r.tree.is_some() && r.breaks.is_empty());
        }

        #[test]
        fn body_changes_on_the_wire() {
            let look = BodyChange::Look {
                material: Some("Steel".into()),
                finish: None,
            };
            let v = serde_json::to_value(&look).unwrap();
            assert_eq!(
                v,
                serde_json::json!({"set": "look", "value": {"material": "Steel", "finish": null}})
            );
            assert_eq!(serde_json::from_value::<BodyChange>(v).unwrap(), look);
            let v = serde_json::to_value(BodyChange::Finish(None)).unwrap();
            assert_eq!(v, serde_json::json!({"set": "finish", "value": null}));
        }

        /// A mass typed over the material's: kg, and the
        /// centre axis by axis in mm; null takes the override off.
        #[test]
        fn a_mass_override_on_the_wire() {
            use cad_core::mass::MassOverride;
            let set = BodyChange::Mass(Some(MassOverride {
                mass: Some(0.18),
                centre: [None, Some(-12.5), None],
                ..Default::default()
            }));
            let v = serde_json::to_value(&set).unwrap();
            assert_eq!(
                v,
                serde_json::json!({"set": "mass", "value": {"mass": 0.18, "centre": [null, -12.5, null]}})
            );
            assert_eq!(serde_json::from_value::<BodyChange>(v).unwrap(), set);
            let v = serde_json::to_value(BodyChange::Mass(None)).unwrap();
            assert_eq!(v, serde_json::json!({"set": "mass", "value": null}));
            assert_eq!(
                serde_json::from_value::<BodyChange>(v).unwrap(),
                BodyChange::Mass(None)
            );
            // a body in the tree carries it, and one without says nothing
            let b: cad_core::document::Body = serde_json::from_value(serde_json::json!({
                "name": "Pad", "id": "Pad", "label": "Battery", "kind": "solid",
                "visible": true, "material": "Aluminium", "mass": {"mass": 0.18}
            }))
            .unwrap();
            assert_eq!(b.mass.and_then(|m| m.mass), Some(0.18));
            let mut plain = b.clone();
            plain.mass = None;
            let v = serde_json::to_value(&plain).unwrap();
            assert!(v.get("mass").is_none(), "{v}");
        }
    }
}

/// The part's variables: named values and expressions that
/// sketch dimensions, feature inputs and drawings' `{{name}}` use. Each
/// change is one undo step of the part and answers its new state; they are
/// listed in `Part::variables`.
pub mod variable {
    use super::*;

    /// Makes a variable, or changes one's expression or comment:
    /// `{doc, name, expression?, comment?}`. Refused with what is wrong: a
    /// name that is not one or is taken (units, functions, the part's
    /// properties), a name in the expression that is not a variable, an
    /// expression that uses itself. -> DocumentState
    pub const SET: &str = "variable.set";
    /// Renames a variable and every use of it (other variables,
    /// dimensions, feature inputs). -> DocumentState
    pub const RENAME: &str = "variable.rename";
    /// Deletes a variable; refused while anything uses it, saying
    /// what. -> DocumentState
    pub const DELETE: &str = "variable.delete";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetParams {
        pub doc: DocId,
        pub name: String,
        /// Its value or expression (`cad_core::expr`); required for a
        /// new variable.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub expression: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub comment: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct RenameParams {
        pub doc: DocId,
        pub from: String,
        pub to: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct DeleteParams {
        pub doc: DocId,
        pub name: String,
    }
}

/// A model's properties: metadata that drives nothing in
/// it, read by drawings, the PDM and what is outside the app. A part's or
/// an assembly's, listed in `Part::properties` (`Assembly::properties`) in
/// the Properties panel's order, the core ones (part number, description)
/// first; each change is one undo step of the document and answers its
/// new state. A configuration's own value of one is
/// `configuration.set_property`.
pub mod property {
    use super::*;
    pub use cad_core::properties::{Group, Kind, Property, PropertyState};

    /// The engine keeps a model's properties: the app offers them only on
    /// one that says so.
    pub const CAPABILITY: &str = "property";

    /// `{doc, name, kind?, required?, starts?}`: a property of
    /// the model's own, last of them, its value what it `starts` as. Its
    /// key is made from its name (`Lead time`: `lead_time`). Refused for a
    /// name another property has, a key a variable has or that is a core
    /// or physical property's, a unit's or a function's, a Choice with
    /// nothing to choose, or a start its kind does not take.
    /// -> DocumentState
    pub const ADD: &str = "property.add";
    /// `{doc, key, name}`: its key follows the name, the old one
    /// kept as a former one (`Property::former`); every configuration's
    /// own value moves with it. A core property keeps its name.
    /// -> DocumentState
    pub const RENAME: &str = "property.rename";
    /// `{doc, key}`, every configuration's own value of it with
    /// it; never a core property. -> DocumentState
    pub const DELETE: &str = "property.delete";
    /// `{doc, key, to}`: its place among those of its group.
    /// -> DocumentState
    pub const MOVE: &str = "property.move";
    /// `{doc, key, value}`: the model's value, the same in every
    /// configuration with none of its own (empty: not set). Checked by its
    /// kind: a Number a number, a Choice one of its list, Yes or No `yes`
    /// or `no`; a Text may name variables in `{{braces}}`. -> DocumentState
    pub const SET: &str = "property.set";
    /// `{doc, key, required}`: set before the model can be
    /// released. -> DocumentState
    pub const SET_REQUIRED: &str = "property.set_required";
    /// `{doc, key, kind}`: refused while one of its values, the
    /// model's or a configuration's own, does not fit, naming it; a core
    /// property is always text. -> DocumentState
    pub const SET_KIND: &str = "property.set_kind";
    /// `{doc, template}`: the model uses the
    /// template, its own copy of it, in place of the one it used: its
    /// properties the model's Template ones, starting as it says; one of a
    /// key the model has becomes the template's, keeping its value; one the
    /// old template had and this one has not stays as the model's own where
    /// it has a value anywhere. Refused while a value does not fit the
    /// template's kind, naming it. One undo step (`Use Template`).
    /// -> DocumentState
    pub const USE_TEMPLATE: &str = "property.use_template";
    /// `{doc}`: the model uses no template; what it had stays as
    /// the model's own where it has a value. One undo step (`Remove
    /// Template`). -> DocumentState
    pub const REMOVE_TEMPLATE: &str = "property.remove_template";
    /// `{doc, field, text}`: the part's rule
    /// for each solid body's part number or description, every body's
    /// default; `{{names}}` in it are a property text's and `body` (the
    /// body's name) and `configuration` (its name). Empty: the default
    /// rule again (`{{part_number}}-{{body}}`, `{{description}}, {{body}}`).
    /// One undo step (`Edit Body Rule`). -> DocumentState
    pub const SET_BODY_RULE: &str = "property.set_body_rule";
    /// What bodies are: a piece of their part, their own
    /// part, or a modelling helper. One undo step; nothing builds.
    pub const SET_BODY_ROLE: &str = "property.set_body_role";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct AddParams {
        pub doc: DocId,
        pub name: String,
        #[serde(default)]
        pub kind: Kind,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub required: bool,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub starts: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct RenameParams {
        pub doc: DocId,
        pub key: String,
        pub name: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct KeyParams {
        pub doc: DocId,
        pub key: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct MoveParams {
        pub doc: DocId,
        pub key: String,
        pub to: usize,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetParams {
        pub doc: DocId,
        pub key: String,
        #[serde(default)]
        pub value: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetRequiredParams {
        pub doc: DocId,
        pub key: String,
        pub required: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetKindParams {
        pub doc: DocId,
        pub key: String,
        pub kind: Kind,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct UseTemplateParams {
        pub doc: DocId,
        pub template: cad_core::properties::Template,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct DocParams {
        pub doc: DocId,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetBodyRuleParams {
        pub doc: DocId,
        pub field: cad_core::properties::BodyField,
        #[serde(default)]
        pub text: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetBodyRoleParams {
        pub doc: DocId,
        /// By their lasting ids (`Body::id`).
        pub bodies: Vec<cad_core::ids::ObjectName>,
        pub role: cad_core::properties::BodyRole,
    }
}

pub mod configuration {
    use super::*;
    use cad_core::ids::ConfigurationId;

    /// The engine keeps configurations: the app offers
    /// them only on one that says so.
    pub const CAPABILITY: &str = "configuration";

    /// Makes a configuration, a copy of the one showing, and
    /// shows it: `{doc, name}`. The first made names the document's one
    /// configuration too (`Default`), which stays the default. Refused
    /// without a name or with another's. One undo step (`Add
    /// Configuration`); nothing rebuilds. -> DocumentState
    pub const ADD: &str = "configuration.add";
    /// `{doc, id, name}`. -> DocumentState
    pub const RENAME: &str = "configuration.rename";
    /// `{doc, id}`. The default is never deleted; one showing
    /// leaves the default showing. Down to one, nothing varies any more:
    /// the variables keep their texts and what the last leaves out is
    /// suppressed. -> DocumentState
    pub const DELETE: &str = "configuration.delete";
    /// `{doc, id}`: the one a new use shows. -> DocumentState
    pub const SET_DEFAULT: &str = "configuration.set_default";
    /// `{doc, id, to}`: its place in the list. -> DocumentState
    pub const MOVE: &str = "configuration.move";
    /// `{doc, id}`: the document becomes that configuration
    /// (its variables' texts, its features left out) and what differs is
    /// built, nothing else. One undo step (`Show Configuration`), which
    /// the app counts as what shows, not a change. -> DocumentState
    pub const SHOW: &str = "configuration.show";
    /// `{doc, variable, varies}`: a variable takes a text per
    /// configuration (each starts with the one it has), or one text again
    /// (that of the configuration showing). With one configuration, a second
    /// is made for it to vary in, the one there was still showing.
    /// -> DocumentState
    pub const VARY: &str = "configuration.vary";
    /// `{doc, id, variable, expression}`: what a variable is in
    /// one configuration, making it vary if it did not. Refused as
    /// `variable.set` refuses, read with that configuration's texts. In
    /// the configuration showing the part follows; in another nothing is
    /// built. -> DocumentState
    pub const SET_VALUE: &str = "configuration.set_value";
    /// `{doc, id, features, left_out}`: features left out of
    /// one configuration, or put back; built as suppressed ones are
    /// (`feature.suppress`), in that configuration alone. -> DocumentState
    pub const LEAVE_OUT: &str = "configuration.leave_out";
    /// `{doc, body, varies}`: a body's material is said per
    /// configuration (each starts with the one it has), or once again
    /// (that of the configuration showing). `body` is its lasting id
    /// (`Body::id`). Never its finish, a display state's. -> DocumentState
    pub const VARY_MATERIAL: &str = "configuration.vary_material";
    /// `{doc, id, body, material?}`: a body's material in one
    /// configuration (none: no material), making it vary if it did not;
    /// in the configuration showing the body takes it. `part.set_bodies`
    /// on a body whose material varies sets it in the one showing.
    /// -> DocumentState
    pub const SET_MATERIAL: &str = "configuration.set_material";
    /// `{doc, id}`: builds a configuration that is not showing,
    /// in a copy of the document, and keeps how it came out (its
    /// `status`); the document, what shows and its undo history are as
    /// they were, and showing it afterwards finds its results kept. What
    /// Rebuild All Configurations asks for each one out of date.
    /// -> DocumentState
    pub const BUILD: &str = "configuration.build";
    /// `{doc, configurations?}` -> [`Table`]: what varies, row
    /// by row, in each configuration asked for (none named: all). Reads
    /// only; builds nothing.
    pub const TABLE: &str = "configuration.table";
    /// An assembly's: `{doc, id?, components, configuration?}`,
    /// which configuration of its part each of `components` uses (none:
    /// the part's default) in the assembly's configuration `id` (none: the
    /// one showing). With more than one configuration the choice is that
    /// configuration's alone, the others keeping what they use. In the
    /// one showing the components become it and the assembly solves; in
    /// another nothing changes but the table. One undo step (`Use
    /// Configuration`). -> DocumentState
    pub const SET_USE: &str = "configuration.set_use";
    /// `{doc, id, property, value}`: a configuration's own value
    /// of a property the document defines, by its key (`property.*`), or of
    /// its `title`; empty: none of its own, the model's. Checked by the
    /// property's kind as `property.set` is. Nothing is built.
    /// -> DocumentState
    pub const SET_PROPERTY: &str = "configuration.set_property";
    /// `{doc, id?, body, field, text}`: a solid
    /// body's own part number or description: with `id`, that
    /// configuration's text for it alone; without, the body's own rule for
    /// every configuration. Either over the part's rule; empty: none there,
    /// the place before it says it again. Builds nothing. One undo step
    /// (`Edit Body Number`). -> DocumentState
    pub const SET_BODY: &str = "configuration.set_body";
    /// `{doc, id, display_only}`: a
    /// configuration made to show something, not a product: no part number
    /// of its own, used only by drawings and an assembly's own display-only
    /// configurations. The default never is (refused). One undo step
    /// (`Mark Display Only`); nothing builds. -> DocumentState
    pub const SET_DISPLAY_ONLY: &str = "configuration.set_display_only";
    /// `{doc, id, path}` -> [`BakeResult`]: a part's
    /// configuration baked: built where it is out of
    /// date, then its bodies' exact geometry, their ids and a sheet body's
    /// flat written to the file at `path`, of the save the document was
    /// read from. A release makes one for each configuration, beside the
    /// part's file as `baked-<id>.vola`, and whatever uses that
    /// configuration of that save reads it there, building nothing. One
    /// whose features fail is not written: `failures` says which and why.
    /// Nothing of the document changes.
    pub const BAKE: &str = "configuration.bake";

    /// `{doc, id, linear_deflection, angular_deflection, fineness?}`
    /// -> [`MeshResult`]: a part's bodies as configuration `id` builds them,
    /// meshed whole as `shape.tessellate` meshes the part (`mesh`, with the
    /// attachments it names), each face's `body` the body's lasting id
    /// (`Body::id`), and each body's material there and own finish: what a thumbnail of the default configuration is
    /// drawn from while another shows. One that is not showing is taken
    /// from where it is kept or built apart, as `part.result` takes it;
    /// nothing of the document changes. A document of one configuration
    /// answers as it is. Refused for an assembly, whose configurations are
    /// its parts'.
    pub const MESH: &str = "configuration.mesh";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct MeshParams {
        pub doc: DocId,
        pub id: ConfigurationId,
        /// As `shape.tessellate`'s, mm.
        pub linear_deflection: f64,
        /// As `shape.tessellate`'s, degrees.
        pub angular_deflection: f64,
        /// As `shape.tessellate`'s: Settings' Mesh quality.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fineness: Option<super::shape::Fineness>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct MeshResult {
        pub mesh: super::shape::TessellateResult,
        /// The bodies in the mesh's order.
        #[serde(default)]
        pub bodies: Vec<MeshBody>,
        /// In a version of an algorithmic part (`merge.look`): the line of its
        /// script that made each feature, as `AlgoState::lines`.
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        pub lines: std::collections::BTreeMap<ObjectName, u32>,
    }

    /// One body of a [`MeshResult`].
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct MeshBody {
        /// Its lasting id (`Body::id`): what the mesh's faces say.
        pub id: ObjectName,
        /// As the part's tree names it.
        #[serde(default)]
        pub label: String,
        /// Its material in that configuration.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub material: Option<String>,
        /// Its own finish (a finish never varies by configuration: a
        /// display state sets one over it).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub finish: Option<String>,
        /// The body (its `id`) it was made from (`Body::from`): what a
        /// display state sets of that one it sets of this one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub from: Option<ObjectName>,
        /// In a version of an assembly (`merge.look`): the component it is of.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub component: Option<ObjectName>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct BakeParams {
        pub doc: DocId,
        pub id: ConfigurationId,
        pub path: std::path::PathBuf,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct BakeResult {
        /// The features that fail in that configuration; empty: it built,
        /// and the file is written.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub failures: Vec<BakeFailure>,
        /// How many bodies were written.
        #[serde(default)]
        pub bodies: u32,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct BakeFailure {
        pub feature: ObjectName,
        /// As the tree names it.
        pub label: String,
        pub message: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetUseParams {
        pub doc: DocId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub id: Option<ConfigurationId>,
        pub components: Vec<ObjectName>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub configuration: Option<ConfigurationId>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetPropertyParams {
        pub doc: DocId,
        pub id: ConfigurationId,
        pub property: String,
        #[serde(default)]
        pub value: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetBodyParams {
        pub doc: DocId,
        /// None: the body's own rule, for every configuration.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub id: Option<ConfigurationId>,
        pub body: ObjectName,
        pub field: cad_core::properties::BodyField,
        #[serde(default)]
        pub text: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct AddParams {
        pub doc: DocId,
        pub name: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct RenameParams {
        pub doc: DocId,
        pub id: ConfigurationId,
        pub name: String,
    }

    /// `configuration.delete`, `.set_default` and `.show`.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct IdParams {
        pub doc: DocId,
        pub id: ConfigurationId,
    }

    /// `configuration.set_display_only`.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct DisplayOnlyParams {
        pub doc: DocId,
        pub id: ConfigurationId,
        pub display_only: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct MoveParams {
        pub doc: DocId,
        pub id: ConfigurationId,
        pub to: usize,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct VaryParams {
        pub doc: DocId,
        pub variable: String,
        pub varies: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetValueParams {
        pub doc: DocId,
        pub id: ConfigurationId,
        pub variable: String,
        pub expression: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct LeaveOutParams {
        pub doc: DocId,
        pub id: ConfigurationId,
        pub features: Vec<ObjectName>,
        pub left_out: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct VaryMaterialParams {
        pub doc: DocId,
        pub body: ObjectName,
        pub varies: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetMaterialParams {
        pub doc: DocId,
        pub id: ConfigurationId,
        pub body: ObjectName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub material: Option<String>,
        /// The undo step's name, as `part.set_bodies`'.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub step: Option<cad_words::StepName>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct TableParams {
        pub doc: DocId,
        /// The configurations wanted, in this order (empty: every one, in
        /// the list's): a table of thousands asks for the rows it shows.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub configurations: Vec<ConfigurationId>,
    }

    /// The one table of what varies. Every row has a cell per
    /// configuration of `configurations`, in its order.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct Table {
        pub configurations: Vec<ConfigurationId>,
        /// How each stands, in the same order.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub statuses: Vec<cad_core::document::ConfigurationStatus>,
        /// The variables that vary, in the order they were made.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub variables: Vec<VariableRow>,
        /// The features some configuration leaves out, in the timeline's
        /// order.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub features: Vec<FeatureRow>,
        /// The bodies whose material varies.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub materials: Vec<MaterialRow>,
        /// An assembly's: the components whose part's configuration
        /// varies.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub uses: Vec<UseRow>,
        /// Every property the document defines, in its order (and a
        /// `title` some configuration has of its own, last).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub properties: Vec<PropertyRow>,
        /// Each solid body's part number and description:
        /// the bodies of the configuration showing, then any another one
        /// has or one with a text of its own, a row each per field.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub bodies: Vec<BodyRow>,
    }

    /// One of a body's texts in each configuration asked for.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct BodyRow {
        /// Its lasting id (`Body::id`).
        pub body: ObjectName,
        pub label: String,
        pub field: cad_core::properties::BodyField,
        /// Its own rule for every configuration; none: the part's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub all: Option<String>,
        /// The part's rule, what `all` stands over.
        pub rule: String,
        /// What each configuration comes to, in the table's order: the
        /// text kept, where from, as shown.
        pub cells: Vec<cad_core::properties::BodyComesTo>,
        /// Each configuration that is built and has no such body, in the
        /// same order; one not built is not known and says nothing.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub absent: Vec<bool>,
    }

    /// A component whose part's configuration varies: which one it uses in
    /// each configuration (none: the part's default), and the part's
    /// configurations to choose among.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct UseRow {
        pub component: ObjectName,
        pub label: String,
        pub cells: Vec<Option<ConfigurationId>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub choices: Vec<cad_core::assembly::PartConfiguration>,
    }

    /// A property by its key: each configuration's own value (empty: none
    /// of its own, the model's), and what it comes to there as text, the
    /// model's where it has none.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct PropertyRow {
        pub property: String,
        pub cells: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub shown: Vec<String>,
    }

    /// A body whose material varies: its lasting id (`Body::id`), its
    /// name, and its material in each configuration (none: no material).
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct MaterialRow {
        pub body: ObjectName,
        pub label: String,
        pub cells: Vec<Option<String>>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct VariableRow {
        pub name: String,
        pub cells: Vec<Cell>,
    }

    /// A variable in one configuration: its text as typed and what it
    /// comes to there, or why it has no value.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct Cell {
        pub expression: String,
        pub value: f64,
        #[serde(
            with = "cad_words::wire::option",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        pub error: Option<cad_words::Text>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct FeatureRow {
        pub name: ObjectName,
        pub label: String,
        /// Per configuration: left out of it.
        pub left_out: Vec<bool>,
    }
}

pub mod shape {
    use super::*;
    use crate::envelope::AttachmentMeta;

    /// Tessellate an object's shape with per-element ranges so the
    /// viewport can pick faces, edges and vertices. Binary attachments:
    ///
    /// | name             | dtype | shape   | meaning                                   |
    /// |------------------|-------|---------|-------------------------------------------|
    /// | `positions`      | f32   | [n, 3]  | triangle vertex positions (mm)            |
    /// | `normals`        | f32   | [n, 3]  | per-vertex normals                        |
    /// | `indices`        | u32   | [m]     | triangle list, 3 per triangle             |
    /// | `edge_positions` | f32   | [k, 3]  | polyline vertices of all edges, concatenated |
    /// | `vertex_positions` | f32 | [v, 3]  | topological vertices                      |
    pub const TESSELLATE: &str = "shape.tessellate";

    /// How finely the app's engine meshes past the linear deflection (Settings › Appearance › 3D
    /// view's Mesh quality): none, as it always has, FreeCAD's angle from the deflection and a big
    /// body down to its box's diagonal over 5000. FreeCAD's engine reads `angular_deflection`, and
    /// none of this.
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Fineness {
        /// The most a facet turns from the one beside it, degrees; none,
        /// FreeCAD's angle from the linear deflection.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub max_angle: Option<f64>,
        /// A body is meshed no finer than its box's diagonal over this: its
        /// deflection doubled while it stays within it ([`Fineness::PER_SIZE`]
        /// by default); 0, never coarser than asked.
        pub per_size: f64,
    }

    impl Fineness {
        /// What a body's size makes coarser when nothing says otherwise: a
        /// body metres tall meshed at a twentieth of a millimetre took
        /// seconds a feature.
        pub const PER_SIZE: f64 = 5000.0;
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct TessellateParams {
        pub doc: DocId,
        pub object: ObjectName,
        /// Linear deflection in mm. The UI derives it from the bounding box.
        pub linear_deflection: f64,
        /// Angular deflection in degrees.
        pub angular_deflection: f64,
        /// For a feature: which of its shapes.
        #[serde(default)]
        pub part: ShapePart,
        /// The keys of the meshes the client has: given,
        /// the part's or a feature's shape comes as [`MeshPiece`]s, a body
        /// each, and only the pieces not listed bring their data.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub have: Option<Vec<String>>,
        /// How finely, past `linear_deflection` (the app's engine); none,
        /// as it always has.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fineness: Option<Fineness>,
        /// What the components a sub-assembly draws Fast are meshed at
        /// (`MeshLevel::Fast`). Given with `have`, a
        /// sub-assembly's body used many times comes once, each use of it a
        /// piece that says where it sits ([`MeshPiece::at`]); none, every
        /// use a mesh of its own, all at the fineness above.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fast: Option<FastMesh>,
    }

    /// See [`TessellateParams::fast`].
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    pub struct FastMesh {
        pub linear_deflection: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fineness: Option<Fineness>,
    }

    /// Which shape of the part or of one of its features. The part's
    /// shape is every body at the rollback bar, as one; a feature's is
    /// every body as the timeline leaves them after it. A tool
    /// previewing what it adds shows the part as it was with the new
    /// material see-through over it, rather than the result, whose faces
    /// would show the inside of the part through it.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum ShapePart {
        /// The part, or the part as the feature leaves it.
        #[default]
        Result,
        /// The part before the feature; empty when it is the first.
        Before,
        /// What it adds of its own: the solid an extrude or a loft adds or
        /// takes away, or the body it starts (a Boundary's or a Fill's
        /// surface); an error for a feature that only changes a body.
        Tool,
        /// What it takes away, so a preview can show the
        /// material a cut removes: a cut's (an extrude's, a revolve's, a
        /// sweep's, a loft's, a pattern's of them) and a hole's material,
        /// where its tool meets the solids it cuts; a Delete Body's
        /// bodies, as the part before it has them (their faces say their
        /// `body`). An error for a feature that takes nothing away.
        Removed,
        /// The part with its sheet metal bodies laid flat: of the
        /// part only. A sheet that does not lie flat, and any other body,
        /// comes as it is; `part.flat` says why.
        Flat,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct FaceRange {
        pub element: ElementName,
        /// Offset into `indices`, in indices (not triangles).
        pub start: u32,
        pub count: u32,
        /// The feature that made this face, when the object is the part or
        /// a feature: selecting a feature lights its faces, picking a face
        /// names its feature.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub made_by: Option<ObjectName>,
        /// What a double-click on it opens, where that is another feature
        /// than `made_by`: a copied face's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub opens: Option<Opens>,
        /// The body this face is part of (`Body::name`), when the object is
        /// the part or a feature.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub body: Option<ObjectName>,
        /// Its shape: flat, round (with an axis) or other, so the view takes only what the
        /// tool's input takes. None from an engine that does not say
        /// (FreeCAD's): the view then works flatness out from the mesh and
        /// leaves round open.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub kind: Option<cad_tools::FaceKind>,
    }

    /// What a double-click on a face opens where its maker copied it, or
    /// joined it from pieces of one feature: the feature it came from, one
    /// the user can edit, and the features that copied it on the way, the
    /// last to copy it first. A hole patterned and the pattern mirrored opens
    /// the hole, copied by the mirror and the pattern.
    #[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct Opens {
        pub feature: ObjectName,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub copied_by: Vec<ObjectName>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct EdgeRange {
        pub element: ElementName,
        /// Offset into `edge_positions`, in vertices.
        pub start: u32,
        pub count: u32,
        /// The feature that made this edge, as a face's: picking an
        /// edge names its feature too.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub made_by: Option<ObjectName>,
        /// Its shape: straight, circular (a circle or an arc) or other, as a
        /// face's `kind`; none from an engine that does not say.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub kind: Option<cad_tools::EdgeKind>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct BodyElements {
        /// `Body::name`; `None` for a shape no body holds.
        pub body: Option<ObjectName>,
        pub faces: u32,
        pub edges: u32,
        pub vertices: u32,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct TessellateResult {
        pub faces: Vec<FaceRange>,
        pub edges: Vec<EdgeRange>,
        /// `vertex_positions[i]` is `Vertex{i+1}`.
        pub vertex_count: u32,
        /// Axis-aligned bounds, mm: `[min, max]`.
        pub bbox: [[f64; 3]; 2],
        /// Hash of the shape so the UI can skip re-uploading unchanged meshes.
        #[serde(default)]
        pub shape_hash: Option<String>,
        /// The part's or a feature's: how many faces, edges and vertices
        /// each body has, in the order they are numbered (the first
        /// body's `Face1..FaceN`, then the next's). Empty for other shapes.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub bodies: Vec<BodyElements>,
        /// Copy of the attachment table, for convenience when decoding.
        #[serde(default)]
        pub attachments: Vec<AttachmentMeta>,
        /// Asked with `have`: the shape as its objects' meshes one after
        /// another, numbered on as a compound of them (the second's
        /// `Face1` follows the first's last face). `faces`, `edges` and
        /// `vertex_count` are then empty; the attachments are the sent
        /// pieces' arrays one after another, each piece's `indices` among
        /// its own points.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub pieces: Vec<MeshPiece>,
    }

    /// One object's mesh in a shape sent as pieces. The
    /// same key is the same mesh, its faces saying the same, for as long
    /// as the engine runs: one the client listed in `have` comes as its
    /// key and counts alone.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct MeshPiece {
        pub key: String,
        /// Its faces, edges and vertices.
        pub counts: [u32; 3],
        /// Sent: how many points its triangles have, a corner several of a
        /// face's share being one: its `indices` are
        /// places among them.
        #[serde(default)]
        pub points: u32,
        /// Sent: its faces and edges, numbered on their own (`Face1` its
        /// first, `start` into its own arrays), the faces with their
        /// `body`, `made_by` and `opens`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub faces: Option<Vec<FaceRange>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub edges: Option<Vec<EdgeRange>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub bbox: Option<[[f64; 3]; 2]>,
        /// One use of a body of a sub-assembly: `key`'s
        /// mesh is the body in its own part, and this is where it goes, a
        /// rigid motion's three rows of four. None: the mesh is in place.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub at: Option<[f64; 12]>,
        /// The body it is, given with `at`: the mesh's faces name none, as
        /// they are the same for every use.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub body: Option<ObjectName>,
    }

    /// What picked faces, edges and vertices are: their form, size,
    /// where they are and which feature made them, for the property panel.
    pub const MEASURE: &str = "shape.measure";

    /// The run of edges one stands for (Alt and a click in a box of
    /// curves), in order along it, however far it goes before something
    /// leaves a choice. An element that is no edge of the object, itself
    /// alone.
    pub const EDGE_RUN: &str = "shape.edge_run";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct EdgeRunParams {
        pub doc: DocId,
        pub object: ObjectName,
        pub element: ElementName,
        /// Which run: left out, the usual one.
        #[serde(default, skip_serializing_if = "RunMode::is_usual")]
        pub mode: RunMode,
    }

    /// Which run of edges `shape.edge_run` finds.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum RunMode {
        /// A solid's edge along the edges tangent to it, an open edge along
        /// the open edges meeting it (Alt and a click in a box of curves).
        #[default]
        Usual,
        /// Along the edges tangent to it, open or not (Freeform's ⌘ and a
        /// click).
        Tangent,
        /// The tangent run and every open edge joined to it through open
        /// edges (⌘ and a click again).
        Open,
    }

    impl RunMode {
        pub fn is_usual(&self) -> bool {
            *self == RunMode::Usual
        }
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct EdgeRunResult {
        pub edges: Vec<ElementName>,
    }

    /// What a selection gesture takes of the model (the
    /// grammar in `cad_tools::gesture`): the elements `relation`
    /// relates to the first of `elements` (a run, a loop, smooth faces, those
    /// alike), or to every one of them (another kind of each, a selection
    /// changed to points, edges or faces).
    pub const RELATED: &str = "shape.related";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct RelatedParams {
        pub doc: DocId,
        /// The part, or a feature for its result, as `shape.edge_run`'s; in
        /// an assembly a component, its elements its part's result's.
        pub object: ObjectName,
        /// The element clicked first; a change of kind takes them all.
        pub elements: Vec<ElementName>,
        pub relation: Relation,
        /// The face beside an edge a loop goes round: the one under the
        /// pointer. Left out, or none beside it, the first beside it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub beside: Option<ElementName>,
    }

    /// What `shape.related` finds.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum Relation {
        /// An edge's run, as `shape.edge_run`'s usual one.
        Run,
        /// An open edge's every open edge joined to it through open edges,
        /// whatever corners they turn; nothing for a solid's edge.
        Rim,
        /// The loop of edges round the face beside the edge (`beside`).
        Loop,
        /// The faces joined to a face across smooth edges.
        Smooth,
        /// The body's edges or faces of the same kind and size as the one
        /// given: a circle's radius, a line's length and direction, a
        /// cylinder's or sphere's radius, a plane's direction (parallel).
        Alike,
        /// The vertices of the elements.
        Vertices,
        /// The edges of the elements (a vertex's edges, a face's).
        Edges,
        /// The faces of the elements (an edge's, a vertex's).
        Faces,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct RelatedResult {
        pub elements: Vec<ElementName>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct MeasureParams {
        pub doc: DocId,
        pub object: ObjectName,
        pub elements: Vec<ElementName>,
        /// Of the part laid flat (`ShapePart::Flat`), numbered as its mesh is.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub flat: bool,
        /// Where the section cuts whose faces `object` names, where it is
        /// `evaluate::SECTION_OBJECT`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub section: Option<CutPlane>,
    }

    /// Where a section view cuts: through `origin`, cutting away the side
    /// `normal` points to. mm, world (an assembly's).
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    pub struct CutPlane {
        pub origin: [f64; 3],
        pub normal: [f64; 3],
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct MeasureResult {
        /// In the order asked for.
        pub elements: Vec<ElementInfo>,
    }

    /// The kind of surface, curve or point an element is.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum Form {
        Plane,
        Cylinder,
        Cone,
        Sphere,
        Torus,
        Line,
        Arc,
        Circle,
        Ellipse,
        Point,
        /// Splines and anything else without a simpler description.
        Freeform,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ElementInfo {
        pub element: ElementName,
        pub form: Form,
        /// Faces, mm².
        #[serde(default)]
        pub area: Option<f64>,
        /// Edges, mm.
        #[serde(default)]
        pub length: Option<f64>,
        /// Cylinders, spheres, arcs and circles, mm.
        #[serde(default)]
        pub radius: Option<f64>,
        /// A plane's outward normal, a line's direction, an axis.
        #[serde(default)]
        pub direction: Option<[f64; 3]>,
        /// A vertex, a circle's centre, a face's centre of mass (a
        /// cylinder's: its axis level with that), mm.
        #[serde(default)]
        pub position: Option<[f64; 3]>,
        /// The feature that made the element (a Fillet's round face), when
        /// the engine can tell.
        #[serde(default)]
        pub made_by: Option<ObjectName>,
        /// An arc's, or a round face's that does not go all the way round,
        /// first, middle and last point round its axis, mm: Measure's longest
        /// distance stays on it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub arc: Option<[[f64; 3]; 3]>,
        /// A cylinder's axis level with the face's two ends, mm: Measure's
        /// longest distance across a hole stays on the hole.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub axis_ends: Option<[[f64; 3]; 2]>,
    }

    /// Where references are, as a tool takes them, without building
    /// anything: the line (a point and a direction) and the
    /// point each gives. A tool that draws its own preview while it runs
    /// (Move/Copy's bodies moved along an edge or turned about an axis)
    /// goes by the very lines the engine builds with on OK.
    pub const LOCATE: &str = "shape.locate";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct LocateParams {
        pub doc: DocId,
        pub refs: Vec<super::feature::ElementRef>,
        /// Named on the part before this feature (a tool editing it);
        /// absent, on the part at the bar, where a new feature goes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub before: Option<ObjectName>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct LocateResult {
        /// In the order asked for.
        pub places: Vec<Place>,
    }

    /// What one reference gives; neither, `error` says why.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct Place {
        /// A straight edge's or sketch line's (first point to last), a
        /// circle's, arc's or round face's axis, a plane's or flat face's
        /// normal (a face's out of the material), an axis's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub line: Option<Line>,
        /// A vertex, a point (the origin's, a reference point, a
        /// sketch's), a circle's or arc's centre.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub point: Option<[f64; 3]>,
        #[serde(
            with = "cad_words::wire::option",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        pub error: Option<cad_words::Text>,
    }

    /// A line through `point` along `direction` (unit).
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Line {
        pub point: [f64; 3],
        pub direction: [f64; 3],
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn places_on_the_wire() {
            let p: LocateParams = serde_json::from_value(serde_json::json!({
                "doc": 1, "refs": [{"object": "Part", "element": "Edge3"}, {"object": "XY_Plane", "element": ""}]
            }))
            .unwrap();
            assert_eq!((p.refs.len(), p.before), (2, None));
            let r: LocateResult = serde_json::from_value(serde_json::json!({"places": [
                {"line": {"point": [0.0, 0.0, 0.0], "direction": [0.0, 0.0, 1.0]}},
                {"point": [1.0, 2.0, 3.0]},
                {"error": "That face has no axis: select a straight edge, a cylinder or a plane"}
            ]}))
            .unwrap();
            assert_eq!(r.places[0].line.unwrap().direction, [0.0, 0.0, 1.0]);
            assert_eq!(r.places[1].point, Some([1.0, 2.0, 3.0]));
            assert!(r.places[2].line.is_none() && r.places[2].error.is_some());
            // nothing it does not have goes out
            let out = serde_json::to_value(&r.places[1]).unwrap();
            assert_eq!(out, serde_json::json!({"point": [1.0, 2.0, 3.0]}));
        }

        #[test]
        fn element_info_on_the_wire() {
            let info: ElementInfo = serde_json::from_value(serde_json::json!({
                "element": "Face3", "form": "cylinder", "area": 12.5, "radius": 2.0,
                "direction": [0.0, 0.0, 1.0], "made_by": "Fillet"
            }))
            .unwrap();
            assert_eq!(info.form, Form::Cylinder);
            assert_eq!(info.length, None);
            assert_eq!(info.made_by, Some("Fillet".into()));
        }
    }
}

pub mod sketch {
    use super::*;
    pub use crate::sketch::*;

    /// Create a sketch in the part on a base plane (`XY`, `XZ`,
    /// `YZ`) or on a planar face, after the rollback bar.
    pub const CREATE: &str = "sketch.create";
    /// Edit Sketch Plane: the
    /// sketch put on another plane or flat face, its geometry as it is in
    /// the sketch, one undo step ("Edit Sketch Plane"), the part rebuilt.
    /// Refused where the plane or face is made after the sketch (it would
    /// be built from what comes after it). See [`SetSupportParams`];
    /// gives what [`GET`] gives.
    pub const SET_SUPPORT: &str = "sketch.set_support";
    /// Full state: geometry, constraints, solver report.
    pub const GET: &str = "sketch.get";
    /// Every sketch of the document with its key, and the state and
    /// placement of those whose key the client does not have: after a change the app asks once, with the
    /// keys it keeps, and is sent only the sketches that changed. A key
    /// names one state of one sketch for the engine's life. See
    /// [`StatesParams`].
    pub const STATES: &str = "sketch.states";
    /// Apply a batch of operations in one transaction and return the
    /// new state. This is the workhorse: every tool commit goes through it.
    pub const APPLY: &str = "sketch.apply";
    /// Drag: move a point (or translate a curve) and re-solve. Outside
    /// an app-opened transaction a drag (begin..end) is one undo step "Drag";
    /// inside one (a sketch session) it joins it. See [`MovePointParams`].
    pub const MOVE_POINT: &str = "sketch.move_point";
    /// Re-run the solver and return the report.
    pub const SOLVE: &str = "sketch.solve";
    /// The model under the sketch, projected into it: what drawing
    /// snaps to and Project Geometry picks from ([`UnderlayItem`]); only
    /// what the sketch may refer to (what comes before it). Projecting is
    /// `SketchOp::AddExternal` in `sketch.apply`.
    pub const UNDERLAY: &str = "sketch.underlay";
    /// Solve a sketch the app holds, not one in a document
    /// (drawing sketches): apply `ops` to `state` as
    /// `sketch.apply` would, or drag as `sketch.move_point` would, solve,
    /// and return the new state. Nothing is kept between calls and no undo
    /// step is made. `state.external` is fixed geometry the constraints may
    /// refer to (ids -3, -4, ...); the app manages it, so `add_external`,
    /// `project` and `delete_external` are refused. See [`SolveStateParams`].
    pub const SOLVE_STATE: &str = "sketch.solve_state";
    /// Save as Sketch Entity Template…: the curves picked
    /// of a sketch written as a template file at `path`, moved so the point
    /// picked as its origin is at 0, 0 and held there; the relations wholly
    /// among them kept, the rest dropped; the variables its dimensions use
    /// carried with their values now as defaults. A text or template among
    /// the curves, or a file already at `path`, refuses it. With no `path`
    /// the part keeps it, one undo step, refused where
    /// another of the part's has the name. See [`SaveTemplateParams`]. ->
    /// [`SaveTemplateResult`]
    pub const SAVE_TEMPLATE: &str = "sketch.save_template";
    /// A template the part keeps, for a copy to
    /// be put down: `{doc, uid}` -> [`crate::sketch::TemplateCopy`].
    pub const PART_TEMPLATE: &str = "sketch.part_template";
    /// A template from a file or Imbrex kept in the part as one of
    /// its own, under its name or the first free after it: `{doc, copy}` ->
    /// [`crate::sketch::TemplateCopy`]. One undo step (`Save as Template`).
    pub const KEEP_TEMPLATE: &str = "sketch.keep_template";
    /// `{doc, uid, name}`: one of the part's renamed, its copies
    /// with it, one undo step (`Rename Template`). -> DocumentState
    pub const RENAME_TEMPLATE: &str = "sketch.rename_template";
    /// `{doc, uid}`: one of the part's deleted, one undo step
    /// (`Delete Template`); refused while the part has a copy of it. ->
    /// DocumentState
    pub const DELETE_TEMPLATE: &str = "sketch.delete_template";
    /// `{doc, copy}`: every copy in the part of the template `copy`
    /// is a version or a save of (`shared.entry`, else `uid`) made that one,
    /// one undo step (`Update <name>`). -> DocumentState
    pub const UPDATE_COPIES: &str = "sketch.update_copies";
    /// `{doc, uid, path}`: one of the part's written as a template
    /// file, the part unchanged; refused where a file is at `path`. -> null
    pub const WRITE_TEMPLATE: &str = "sketch.write_template";
    /// What a template's document holds now:
    /// `{doc}` -> [`crate::sketch::TemplateCopy`]; refused, saying why, where
    /// it cannot be a template.
    pub const HELD_TEMPLATE: &str = "sketch.held_template";
    /// `{doc, uid, copy}`: the part's template `uid` made what
    /// `copy` holds, and every copy of it in the part with it, one undo step
    /// (`Edit <name>`). -> DocumentState
    pub const TAKE_TEMPLATE: &str = "sketch.take_template";
    /// A sketch entity template file read: `{path}` ->
    /// [`crate::sketch::TemplateCopy`], its one sketch solved and its
    /// variables, for a copy to be put down. Refused for a file that is not
    /// a template; no document is left open.
    pub const READ_TEMPLATE: &str = "sketch.read_template";
    /// `kernel.hello` capability for [`SOLVE_STATE`].
    pub const SOLVE_STATE_CAPABILITY: &str = "sketch.detached_solve";
    /// `kernel.hello` capability for a sketch on no plane
    /// ([`SketchSupport::Space`]). The engine that has it has Bridge Curve too.
    pub const SPACE_CAPABILITY: &str = "sketch.space";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "on", rename_all = "snake_case")]
    pub enum SketchSupport {
        BasePlane {
            plane: BasePlane,
        },
        /// A planar face: `object` is the part, a feature or a body, as in
        /// a feature's `ElementRef`.
        Face {
            object: ObjectName,
            element: ElementName,
        },
        /// On no plane: a 3D sketch (`SketchState::space`), its curves where
        /// they are, read from whichever way it is looked at.
        Space,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "UPPERCASE")]
    pub enum BasePlane {
        Xy,
        Xz,
        Yz,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct CreateParams {
        pub doc: DocId,
        pub support: SketchSupport,
        #[serde(default)]
        pub label: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetSupportParams {
        pub doc: DocId,
        pub sketch: ObjectName,
        pub support: SketchSupport,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct CreateResult {
        pub sketch: ObjectName,
        pub state: SketchState,
        /// Sketch plane in world space, so the viewport can align the camera:
        /// origin, x axis, y axis, normal (mm, unit vectors).
        pub placement: SketchPlacement,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SketchPlacement {
        pub origin: [f64; 3],
        pub x_axis: [f64; 3],
        pub y_axis: [f64; 3],
        pub normal: [f64; 3],
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SketchParams {
        pub doc: DocId,
        pub sketch: ObjectName,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct GetResult {
        pub state: SketchState,
        pub placement: SketchPlacement,
    }

    /// [`STATES`]: the keys of the sketch states the client keeps (none
    /// to start).
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct StatesParams {
        pub doc: DocId,
        #[serde(default)]
        pub have: Vec<String>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct StatesResult {
        /// Every sketch of the document, in the engine's order.
        pub sketches: Vec<SketchEntry>,
    }

    /// One sketch of [`StatesResult`]: `state` and `placement` only when
    /// `key` was not in `have` (they are then what `sketch.get` gives).
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SketchEntry {
        pub sketch: ObjectName,
        pub key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub state: Option<SketchState>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub placement: Option<SketchPlacement>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ApplyParams {
        pub doc: DocId,
        pub sketch: ObjectName,
        /// Undo label, in English.
        pub name: cad_words::StepName,
        pub ops: Vec<SketchOp>,
        /// What it rebuilds: the part, or the sketch alone, what depends on
        /// it waiting for the next build (a dimension changed while a feature
        /// that uses the sketch is edited, its own build after it).
        #[serde(default, skip_serializing_if = "super::feature::Scope::is_all")]
        pub scope: super::feature::Scope,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ApplyResult {
        pub state: SketchState,
        /// Ids assigned to geometry added by this batch, in op order.
        #[serde(default)]
        pub new_geometry: Vec<GeoId>,
        #[serde(default)]
        pub new_constraints: Vec<ConstraintId>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct MovePointParams {
        pub doc: DocId,
        pub sketch: ObjectName,
        pub geo: GeoId,
        pub pos: PointPos,
        /// Where the point at `pos` should go (absolute, sketch mm). With
        /// `pos: none` the whole curve translates and `to` is the new
        /// position of a line's midpoint, a circle's or arc's centre
        /// (FreeCAD's `moveGeometry(geo, 0, to, False)`). A circle's
        /// `start` is its rim, which passes through `to`. The solver keeps
        /// every constraint; fixed geometry does not follow.
        pub to: [f64; 2],
        /// A 3D sketch's: where it goes in space, world mm (`to` is then not
        /// read).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub to3: Option<crate::sketch::Point3>,
        /// First call of a drag opens a transaction; last call commits.
        pub phase: DragPhase,
        /// The rest of a selection dragged together: each
        /// point, or whole curve (`pos: none`), moves by as much as the
        /// point at `pos` does, the solver keeping every constraint
        /// (FreeCAD's `moveGeometries`, relative).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub along: Vec<GeoRef>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum DragPhase {
        Begin,
        Update,
        End,
        Cancel,
    }

    /// `sketch.underlay`.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct UnderlayParams {
        pub doc: DocId,
        pub sketch: ObjectName,
        /// The other sketches showing in the view, a feature's own ones
        /// among them when shown: those before the sketch
        /// come. `None`: the sketches before it that no feature uses.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub sketches: Option<Vec<ObjectName>>,
        /// The bodies hidden in the view (`Body::id`): none of their
        /// edges or vertices come, so none lights or picks.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub hidden: Vec<ObjectName>,
        /// What other parts of the assembly offer this one, and it has no copy
        /// of yet: their sketches come as the part's own do,
        /// each under the name sent.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub offered: Vec<crate::interface::UseItem>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct UnderlayResult {
        pub items: Vec<UnderlayItem>,
    }

    /// `sketch.solve_state`: the answer is an [`ApplyResult`] (the solved
    /// state; `new_geometry` and `new_constraints` for `ops`, empty for a
    /// drag).
    /// [`SAVE_TEMPLATE`]'s.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SaveTemplateParams {
        pub doc: DocId,
        pub sketch: ObjectName,
        /// The curves and points the template holds.
        pub curves: Vec<GeoId>,
        /// The point it is placed by: one of theirs, or the sketch's origin.
        pub origin: GeoRef,
        /// Its name, what a placed copy is called.
        pub name: String,
        /// The file to write; none, the part keeps it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub path: Option<PathBuf>,
    }

    /// [`PART_TEMPLATE`]'s and [`DELETE_TEMPLATE`]'s.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct PartTemplateParams {
        pub doc: DocId,
        /// Which of the part's templates.
        pub uid: String,
    }

    /// [`TAKE_TEMPLATE`]'s.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct TakeTemplateParams {
        pub doc: DocId,
        pub uid: String,
        pub copy: crate::sketch::TemplateCopy,
    }

    /// [`KEEP_TEMPLATE`]'s.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct KeepTemplateParams {
        pub doc: DocId,
        pub copy: crate::sketch::TemplateCopy,
    }

    /// [`RENAME_TEMPLATE`]'s.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct RenameTemplateParams {
        pub doc: DocId,
        pub uid: String,
        pub name: String,
    }

    /// [`WRITE_TEMPLATE`]'s.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct WriteTemplateParams {
        pub doc: DocId,
        pub uid: String,
        pub path: PathBuf,
    }

    /// [`READ_TEMPLATE`]'s.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ReadTemplateParams {
        pub path: PathBuf,
    }

    /// What [`SAVE_TEMPLATE`] wrote.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct SaveTemplateResult {
        /// The file written, where one was asked for.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub path: Option<PathBuf>,
        /// The template as the part keeps it, where it does.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub copy: Option<crate::sketch::TemplateCopy>,
        /// The variables it carries, by name.
        #[serde(default)]
        pub variables: Vec<String>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct SolveStateParams {
        /// The sketch as the app holds it: geometry, constraints, and
        /// `external`, fixed geometry in id order (-3, -4, ...) that comes
        /// back as given. `solve` and `external_links` are not read;
        /// `external_links` comes back as given.
        pub state: SketchState,
        /// Applied in order, as in `sketch.apply` (placeholders included),
        /// all or nothing.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub ops: Vec<SketchOp>,
        /// After `ops`: drag a point as `sketch.move_point` does.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub drag: Option<SolveDrag>,
    }

    /// A drag step in [`SolveStateParams`], as [`MovePointParams`]: `to` is
    /// where the point at `pos` goes, or with `pos: none` the new midpoint
    /// (centre) of the whole curve. A drag is sent as `begin`, `update`s,
    /// `end`, each call self-contained (the state is the app's at that
    /// moment, the reply the moved state). There are no undo steps to open
    /// or close, so `begin`, `update` and `end` all just move; `cancel`
    /// moves nothing and returns the state solved as sent: the app goes
    /// back to its own copy from before `begin`.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SolveDrag {
        pub geo: GeoId,
        #[serde(default)]
        pub pos: PointPos,
        pub to: Point2,
        pub phase: DragPhase,
        /// As [`MovePointParams::along`].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub along: Vec<GeoRef>,
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::json;

        /// What a change of a sketch builds: a request that
        /// says nothing of it, an older app's or a recorded one, builds the
        /// part, and is written as it was.
        #[test]
        fn apply_params_scope_on_the_wire() {
            use crate::methods::feature::Scope;
            let wire = json!({"doc": 1, "sketch": "Sketch", "name": "Edit", "ops": []});
            let mut p: ApplyParams = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(p.scope, Scope::All);
            assert_eq!(serde_json::to_value(&p).unwrap(), wire);
            p.scope = Scope::Feature;
            let alone = serde_json::to_value(&p).unwrap();
            assert_eq!(alone["scope"], "feature");
            assert_eq!(serde_json::from_value::<ApplyParams>(alone).unwrap(), p);
        }

        #[test]
        fn solve_state_params_on_the_wire() {
            // The smallest request: a state with one external, no report.
            let p: SolveStateParams = serde_json::from_value(json!({
                "state": {
                    "geometry": [],
                    "constraints": [],
                    "external": [{"id": -3, "construction": true,
                                  "geometry": {"type": "line", "start": [0.0, 0.0], "end": [10.0, 0.0]}}]
                },
                "ops": [
                    {"op": "add_geometry", "geometry": {"type": "point", "at": [1.0, 2.0]}},
                    {"op": "add_constraint", "kind": "coincident",
                     "first": {"geo": -500_000, "pos": "start"}, "second": {"geo": -3, "pos": "end"}}
                ]
            }))
            .unwrap();
            assert_eq!(p.state.external[0].id, GeoId(-3));
            assert_eq!(p.state.solve, SolveReport::default());
            assert_eq!(p.ops.len(), 2);
            assert_eq!(p.drag, None);
            let back: SolveStateParams =
                serde_json::from_value(serde_json::to_value(&p).unwrap()).unwrap();
            assert_eq!(back, p);

            let drag = SolveStateParams {
                state: SketchState::default(),
                ops: vec![],
                drag: Some(SolveDrag {
                    geo: GeoId(0),
                    pos: PointPos::End,
                    to: [3.0, 4.0],
                    phase: DragPhase::Begin,
                    along: vec![],
                }),
            };
            let v = serde_json::to_value(&drag).unwrap();
            assert_eq!(v.get("ops"), None, "no ops: left out");
            assert_eq!(
                v["drag"],
                json!({"geo": 0, "pos": "end", "to": [3.0, 4.0], "phase": "begin"})
            );
            let d: SolveDrag =
                serde_json::from_value(json!({"geo": 1, "to": [0.0, 0.0], "phase": "update"}))
                    .unwrap();
            assert_eq!(d.pos, PointPos::None, "no pos: the whole curve");
            assert!(d.along.is_empty(), "no along: it moves alone");
            let d: SolveDrag = serde_json::from_value(json!({"geo": 1, "to": [0.0, 0.0],
                "phase": "update", "along": [{"geo": 2, "pos": "none"}, {"geo": 3, "pos": "start"}]}))
            .unwrap();
            assert_eq!(d.along.len(), 2, "a selection dragged together");
            assert!(
                serde_json::from_value::<SolveDrag>(json!({"geo": 1, "to": [0.0, 0.0]})).is_err(),
                "a drag says its phase, as sketch.move_point"
            );
        }
    }
}

pub mod feature {
    use super::*;

    /// The engine has Split Surface: a sketch's curves
    /// split faces of a body, the body staying one.
    pub const SPLIT_SURFACE_CAPABILITY: &str = "feature.split_surface";

    /// Create a feature from its tool's call ([`ToolCall`]) after the
    /// part's rollback bar, which moves onto
    /// it.
    /// Inside an app-opened transaction it joins it: a feature session is
    /// `doc.transaction_begin`, `feature.create`, any number of
    /// `feature.update` while the user drags or types, then
    /// `doc.transaction_commit` (accept) or `doc.transaction_abort`
    /// (cancel). The new feature's element names are settled before it
    /// returns, so references to its faces hold.
    pub const CREATE: &str = "feature.create";
    /// Re-apply a whole call to a feature. When the call needs a
    /// different kind of feature (an extrude crossing from adding to
    /// cutting, a fillet becoming a chamfer) the engine replaces it; the
    /// result names the feature that now stands in its place. A call of
    /// another tool's family is refused.
    pub const UPDATE: &str = "feature.update";
    /// Set the rollback position.
    pub const SET_TIP: &str = "feature.set_tip";
    /// Moves a feature in the timeline, a row dragged in the
    /// tree (reorder), one undo step; refused,
    /// nothing changed, with why in the error's message. -> DocumentState
    pub const MOVE: &str = "feature.move";
    /// Leaves features out of the build, or puts them back
    /// (Suppress and Unsuppress), one undo
    /// step, the part built anew; see [`SuppressParams`]. -> DocumentState
    pub const SUPPRESS: &str = "feature.suppress";

    /// One tool's call: what
    /// `feature.create` and `feature.update` carry and `feature.get` answers,
    /// one shape for every tool. `tool` is its contract's id and `version`
    /// the contract's (`cad_tools::ALL`); `inputs` its picks by input
    /// id, each in the order picked; `params` its numbers by param id (mm,
    /// degrees, counts; a sign is a way, as the contract says); `options`
    /// its choices and switches by option id. What an input, param or
    /// option means is the engine's (`cad-features`' `resolve`), read
    /// by its id; one the contract does not have now is not sent.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct ToolCall {
        pub tool: String,
        pub version: u32,
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        pub inputs: std::collections::BTreeMap<String, Vec<PickRef>>,
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        pub params: std::collections::BTreeMap<String, f64>,
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        pub options: std::collections::BTreeMap<String, OptValue>,
        /// Bodies the feature leaves as they are whatever it does: never
        /// merged into, cut, or read to decide between adding and cutting
        /// (Freeform's hidden bodies). By lasting id
        /// (`Body::id`); a tool that adds to or cuts no body ignores it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub apart: Vec<ObjectName>,
        /// The way the view looked as the tool began, a unit from the eye: what a Cut's curve
        /// is swept along, as Cut by a curve is. Kept with the
        /// feature, so editing it keeps the way it was made; a tool that
        /// sweeps nothing ignores it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub view: Option<[f64; 3]>,
    }

    impl ToolCall {
        /// A call of `tool` with nothing in it yet.
        pub fn of(tool: &cad_tools::Tool) -> Self {
            Self {
                tool: tool.id.to_owned(),
                version: tool.version,
                ..Self::default()
            }
        }

        /// With input `id`'s picks (none: the input not sent).
        pub fn with_picks(mut self, id: &str, picks: impl IntoIterator<Item = PickRef>) -> Self {
            let picks: Vec<PickRef> = picks.into_iter().collect();
            if picks.is_empty() {
                self.inputs.remove(id);
            } else {
                self.inputs.insert(id.to_owned(), picks);
            }
            self
        }

        /// With param `id` at `value`.
        pub fn with_param(mut self, id: &str, value: f64) -> Self {
            self.params.insert(id.to_owned(), value);
            self
        }

        /// With option `id` at `choice`.
        pub fn with_choice(mut self, id: &str, choice: &str) -> Self {
            self.options
                .insert(id.to_owned(), OptValue::Choice(choice.to_owned()));
            self
        }

        /// With switch `id` on or off.
        pub fn with_switch(mut self, id: &str, on: bool) -> Self {
            self.options.insert(id.to_owned(), OptValue::Switch(on));
            self
        }

        /// With text option `id` (`OptKind::Text`: where a file is).
        pub fn with_text(mut self, id: &str, text: &str) -> Self {
            self.options
                .insert(id.to_owned(), OptValue::Choice(text.to_owned()));
            self
        }

        /// This call as `tool`'s contract is now: what an
        /// older version sent as an option and is a number of the same id
        /// now (a surface's tension) sent as one; what the tool does not
        /// have said, for left out without a word it built something else
        /// than was asked.
        pub fn current(mut self, tool: &cad_tools::Tool) -> Result<Self, Stray> {
            let is_param = |id: &str| tool.params.iter().any(|p| p.id == id);
            if self.version < tool.version {
                let numbers: Vec<(String, f64)> = self
                    .options
                    .iter()
                    .filter(|(id, _)| is_param(id) && !tool.options.iter().any(|o| o.id == *id))
                    .filter_map(|(id, v)| match v {
                        OptValue::Choice(c) => Some((id.clone(), c.parse().ok()?)),
                        OptValue::Switch(_) => None,
                    })
                    .collect();
                for (id, n) in numbers {
                    self.options.remove(&id);
                    self.params.entry(id).or_insert(n);
                }
            }
            if let Some(id) = self
                .inputs
                .keys()
                .find(|id| !tool.inputs.iter().any(|i| i.id == **id))
            {
                return Err(Stray::Input(id.clone()));
            }
            if let Some(id) = self.params.keys().find(|id| !is_param(id)) {
                return Err(Stray::Param(id.clone()));
            }
            for (id, v) in &self.options {
                let Some(opt) = tool.options.iter().find(|o| o.id == *id) else {
                    return Err(Stray::Option(id.clone()));
                };
                let known = match (&opt.kind, v) {
                    (cad_tools::OptKind::OneOf { choices, .. }, OptValue::Choice(c)) => {
                        choices.iter().any(|x| x.id == c)
                    }
                    (cad_tools::OptKind::Switch { .. }, OptValue::Switch(_))
                    | (cad_tools::OptKind::Text, OptValue::Choice(_)) => true,
                    _ => false,
                };
                if !known {
                    let value = match v {
                        OptValue::Switch(on) => on.to_string(),
                        OptValue::Choice(c) => c.clone(),
                    };
                    return Err(Stray::Value(id.clone(), value));
                }
            }
            Ok(self)
        }

        /// The picks of input `id`, none when it has none.
        pub fn input(&self, id: &str) -> &[PickRef] {
            self.inputs.get(id).map(Vec::as_slice).unwrap_or(&[])
        }

        /// Param `id`'s number, if sent.
        pub fn param(&self, id: &str) -> Option<f64> {
            self.params.get(id).copied()
        }

        /// Option `id`'s choice, if sent and a choice.
        pub fn choice(&self, id: &str) -> Option<&str> {
            match self.options.get(id) {
                Some(OptValue::Choice(c)) => Some(c),
                _ => None,
            }
        }

        /// Text option `id` as sent (`OptKind::Text`), none read against
        /// choices.
        pub fn text(&self, id: &str) -> Option<&str> {
            self.choice(id)
        }

        /// Switch `id`, off when not sent.
        pub fn switch(&self, id: &str) -> bool {
            matches!(self.options.get(id), Some(OptValue::Switch(true)))
        }

        /// Option `id`'s choice as `tool`'s contract reads it: as sent, where
        /// the contract has that choice (one its panel greys as to come may
        /// be built already by the engine: a chamfer's two distances), else
        /// where the option starts, so a call may leave out what it does not
        /// change.
        pub fn chosen<'a>(&'a self, tool: &cad_tools::Tool, id: &str) -> Option<&'a str> {
            let opt = tool.options.iter().find(|o| o.id == id)?;
            let cad_tools::OptKind::OneOf {
                choices, default, ..
            } = &opt.kind
            else {
                return None;
            };
            match self.choice(id) {
                Some(c) if choices.iter().any(|x| x.id == c) => Some(c),
                _ => *default,
            }
        }

        /// Switch `id` as `tool`'s contract reads it: as sent, else as it
        /// starts.
        pub fn is_on(&self, tool: &cad_tools::Tool, id: &str) -> bool {
            match self.options.get(id) {
                Some(OptValue::Switch(on)) => *on,
                _ => tool.options.iter().any(|o| {
                    o.id == id && matches!(o.kind, cad_tools::OptKind::Switch { default: true, .. })
                }),
            }
        }
    }

    /// What a call carries that its tool does not have, by id
    /// ([`ToolCall::current`]).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Stray {
        Input(String),
        Param(String),
        Option(String),
        /// An option the tool has, at a value it cannot take.
        Value(String, String),
    }

    /// An option's value in a call: a choice of one of several, by its id,
    /// or a switch.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(untagged)]
    pub enum OptValue {
        Switch(bool),
        Choice(String),
    }

    /// One pick of a call's input: what it is by its object and element
    /// (`Face3` of the part, `Geo2` of a sketch, a body, sketch or plane by
    /// its object alone), and what names it beyond that where its input
    /// says so.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct PickRef {
        pub object: ObjectName,
        #[serde(default, skip_serializing_if = "is_no_element")]
        pub element: ElementName,
        /// A sketch's region, by a point well inside it, in the sketch's
        /// plane (mm): the engine's numbering of regions moves as the
        /// sketch changes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub inside: Option<[f64; 2]>,
        /// Where it was clicked (mm), where that names it: a place on a
        /// face (a hole's), a Cut's piece.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub at: Option<[f64; 3]>,
        /// Its own choice, where its input gives each pick one
        /// (`cad_tools::Input::each`: how a curve meets what it ends
        /// on), by the choice's id.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub choice: Option<String>,
        /// In an input of chains (`Input::chains`): whether it runs on into
        /// the next pick as one curve (true) or apart (false), as said; none:
        /// as they meet.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub joined: Option<bool>,
        /// A solid's edge met Tangent takes the other face of its two, not
        /// the first the engine finds (`feature.pick_other_face`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub other_face: bool,
    }

    impl PickRef {
        /// A whole object: a body, a sketch, a plane, a feature.
        pub fn whole(object: impl Into<ObjectName>) -> Self {
            Self {
                object: object.into(),
                ..Self::default()
            }
        }

        /// `element` of `object` (`Face3` of the part, `Geo2` of a sketch).
        pub fn of(object: impl Into<ObjectName>, element: &str) -> Self {
            Self {
                object: object.into(),
                element: ElementName(element.to_owned()),
                ..Self::default()
            }
        }
    }

    impl From<&ElementRef> for PickRef {
        fn from(r: &ElementRef) -> Self {
            Self {
                object: r.object.clone(),
                element: r.element.clone(),
                ..Self::default()
            }
        }
    }

    fn is_no_element(e: &ElementName) -> bool {
        e.as_str().is_empty()
    }

    fn is_false(b: &bool) -> bool {
        !*b
    }

    /// What Update from File did, for the app to say in
    /// plain words ("Updated from file: 38 bodies, 2 new, 1 gone; 41
    /// references found, 3 to pick again").
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct ImportUpdate {
        /// How many bodies the file holds now.
        pub bodies: u32,
        /// The file's names of the bodies new in it (ticked).
        #[serde(default)]
        pub new: Vec<String>,
        /// The names of the bodies gone from it: a later feature that
        /// used one fails, as on an unticked body.
        #[serde(default)]
        pub gone: Vec<String>,
        /// Bodies found by their shapes under another name: `[was, now]`.
        #[serde(default)]
        pub renamed: Vec<[String; 2]>,
        /// How many of later features' face, edge and vertex references
        /// to the Import's bodies were found again.
        #[serde(default)]
        pub found: u32,
        /// Those that were not: each fails its feature, which asks for it
        /// to be picked again.
        #[serde(default)]
        pub lost: Vec<LostReference>,
    }

    /// A reference Update from File did not find.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct LostReference {
        /// The feature that has it, and its label.
        pub feature: ObjectName,
        pub label: String,
        /// `face`, `edge` or `vertex`.
        pub what: String,
        /// The file's name for the body it was on.
        pub body: String,
        /// The element as it was named on that body before.
        #[serde(default)]
        pub element: String,
        /// Why it was not found, in the app's words ("no edge of Bracket
        /// is where it was").
        #[serde(with = "cad_words::wire", default)]
        pub reason: cad_words::Text,
    }

    /// A body an Import's file holds: made when ticked.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct FoundBody {
        /// The file's name for it, unique in the file: its key in the
        /// Import (what it found, ticked or not).
        pub name: String,
        pub kind: cad_core::document::BodyKind,
        /// The engine object holding it, ticked or not: a tessellation's
        /// faces name it (`FaceRange::body`), so a pick on it is a pick of
        /// it; ticked, it is the body's `Body::id`.
        pub object: ObjectName,
        pub ticked: bool,
    }

    /// An Import's file as the part keeps it.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct ImportFile {
        /// The file's name ("sailplane.step").
        pub name: String,
        /// Its size in bytes.
        #[serde(default)]
        pub size: u64,
        /// What it holds that makes no body, as the user reads it:
        /// `["12 curves", "3 points"]`.
        #[serde(
            with = "cad_words::wire::vec",
            default,
            skip_serializing_if = "Vec::is_empty"
        )]
        pub skipped: Vec<cad_words::Text>,
        /// An algorithmic part's: its script's
        /// arguments, the set the Import runs it with, and what that comes
        /// to, so its panel shows them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub algo: Option<cad_core::algo::SetUse>,
        /// It is no file of the user's but the shape another program's file
        /// had of one of its steps: why that step is a fixed shape here.
        #[serde(
            with = "cad_words::wire::option",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        pub fixed: Option<cad_words::Text>,
    }

    /// What a build reports while it runs (an Import): each
    /// body's mesh with the meshes' deflections, as `shape.tessellate`
    /// takes them, so the part's tessellation after it reuses them.
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ProgressParams {
        pub linear_deflection: f64,
        pub angular_deflection: f64,
        /// As `shape.tessellate`'s.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fineness: Option<crate::methods::shape::Fineness>,
    }

    /// A face, edge or vertex of an object's shape. On the part or a
    /// feature (the part as built through it), it names an element of
    /// that shape, every body as one: a new feature reads the part at the
    /// bar, an updated one the part before it. On a body's own object (a
    /// sketch, a body as `FeatureResult::refs` names it), it names that
    /// object's element.
    #[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct ElementRef {
        pub object: ObjectName,
        pub element: ElementName,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum Operation {
        /// An extrude adds, unless it starts into material: then it cuts.
        /// A loft adds. The result says which the engine chose.
        Auto,
        Add,
        Cut,
    }

    /// A feature's inputs bound to variables: a param's id to the
    /// expression as typed (`=depth*2`). The call holds what they come to
    /// now; the engine keeps them following the variables.
    pub type Expressions = std::collections::BTreeMap<String, String>;

    /// `feature.create`: the tool's call, what it is
    /// labelled, what it rebuilds, the params bound to variables (by their
    /// ids), and whether it reports as it goes (`events::FeatureProgress`,
    /// stopped by `kernel.stop`: an Import's read and bodies).
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct CreateParams {
        pub doc: DocId,
        pub call: ToolCall,
        #[serde(default)]
        pub label: Option<String>,
        #[serde(default)]
        pub scope: Scope,
        #[serde(default, skip_serializing_if = "Expressions::is_empty")]
        pub expressions: Expressions,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub progress: Option<ProgressParams>,
    }

    /// `feature.update`, as [`CreateParams`].
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct UpdateParams {
        pub doc: DocId,
        pub feature: ObjectName,
        pub call: ToolCall,
        #[serde(default)]
        pub scope: Scope,
        #[serde(default, skip_serializing_if = "Expressions::is_empty")]
        pub expressions: Expressions,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub progress: Option<ProgressParams>,
    }

    /// What a create or update rebuilds. While a feature is edited the
    /// part is rolled back to it: only it rebuilds,
    /// fast however much comes after; what comes after rebuilds when the
    /// session commits.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum Scope {
        /// Everything that depends on it: the final part.
        #[default]
        All,
        /// The feature alone: its own shape is the part as far as it.
        Feature,
    }

    impl Scope {
        pub fn is_all(&self) -> bool {
            *self == Scope::All
        }
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct FeatureResult {
        /// The feature (after `update`, possibly a replacement).
        pub feature: ObjectName,
        pub recompute: doc::RecomputeResult,
        /// For an extrude or a solid loft: the operation the engine applied
        /// (`Add` or `Cut`, never `Auto`).
        #[serde(default)]
        pub operation: Option<Operation>,
        /// For a fillet or chamfer: edges beyond the picked ones it carries
        /// on to because they meet them tangentially (an engine may not be
        /// able to stop at the picked edge; OCCT cannot).
        #[serde(default)]
        pub follows: Vec<ElementName>,
        /// For a fillet or chamfer: its edges named on the body it builds
        /// on, with where they are. Edits keep these (the names it was
        /// given may have been picked on a shape the preview replaced).
        /// A linear pattern's: its directions, each two points a unit
        /// apart the way it copies (before `reversed`), for the handles
        /// along them; a knit's: its open edges, where its surfaces do not
        /// meet, none when they close a volume. A
        /// boundary's curves, a fill's edges and then its guides, in the
        /// spec's order: a guide point's
        /// `points` is the point.
        #[serde(default)]
        pub refs: Vec<PlacedRef>,
        /// The bodies it is limited to (a tool's input `only`): each by its lasting id, with what it is called
        /// and what its faces say (`PlacedRef::body`) in the part before the
        /// feature, `problem` saying one that is gone from there.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub only: Vec<PlacedRef>,
        /// For a fillet or chamfer: where its handle goes now (its first
        /// edge's midpoint) and the direction out of the material there,
        /// as `feature.get` gives them.
        #[serde(default)]
        pub anchor: Option<[f64; 3]>,
        #[serde(default)]
        pub axis: Option<[f64; 3]>,
        /// For a feature that turns (a revolve; a draft; a
        /// circular pattern): a point on what it turns
        /// about; `axis` is then that line's direction (a circular
        /// pattern's the way its copies go round) and `anchor` where its
        /// handle starts (the profile's centre, a draft's first face's
        /// middle, the middle of what a pattern copies).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub pivot: Option<[f64; 3]>,
        /// An Import's: every body its file holds, in the file's order,
        /// ticked or not, and the file.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub found: Vec<FoundBody>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub file: Option<ImportFile>,
        /// An Import updated from its file: what happened.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub updated: Option<ImportUpdate>,
        /// A Cut's pieces, and the points of its `delete`
        /// that name no piece any more.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub pieces: Vec<CutPiece>,
        /// An extrude's: how far it reaches from its profile as built,
        /// along the line through the profile's centre, Direction 1's
        /// then Direction 2's: where its handle's dots go
        /// when an end is something it stops at.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub reach: Vec<f64>,
        /// What the engine says of each pick of the call it built:
        /// per input, a
        /// verdict a pick in the call's order: used, refused (why), lost
        /// (why). What the tool's boxes light.
        #[serde(default, skip_serializing_if = "Verdicts::is_empty")]
        pub verdicts: Verdicts,
        /// Each face and edge of the part as the feature leaves it (numbered
        /// as `shape.tessellate` numbers the part) whose name on the part
        /// before it differs, by its name there, or none where the part
        /// before has none (one it made). Given by the tools
        /// that take a pick on their own result (Shell, Draft and the surface
        /// tools on bodies), none by the others: a click on the preview is
        /// named on the part before as it lands, by the preview it landed
        /// on, so no build after it can give its number to another element.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub named_before: Option<NamedBefore>,
    }

    /// An update's or a create's refusal that is of picks, in its error's
    /// `data`: which, each by its input's contract id and
    /// its place among that input's picks in the call.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct PicksRefused {
        pub refused: Vec<PickAt>,
    }

    /// A pick of a call: its input's contract id, its place among its picks.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct PickAt {
        pub input: String,
        pub index: usize,
    }

    /// [`FeatureResult::named_before`]: a name on the result, its name on
    /// the part before (none: the part before has none).
    pub type NamedBefore = std::collections::BTreeMap<ElementName, Option<ElementName>>;

    /// A verdict per pick, by input id ([`FeatureResult::verdicts`]).
    pub type Verdicts = std::collections::BTreeMap<String, Vec<cad_tools::Verdict>>;

    /// One piece a Cut makes, or a point of its `delete`
    /// no piece holds any more (no `object`).
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct CutPiece {
        /// Its engine object: what the faces of the part shown through the
        /// Cut, and of what it takes away, say they belong to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub object: Option<ObjectName>,
        /// The body it was cut from, as `refs` names it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub body: Option<ObjectName>,
        /// The points of `delete` that name it: deleted when there are any.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub points: Vec<[f64; 3]>,
    }

    impl CutPiece {
        pub fn deleted(&self) -> bool {
            !self.points.is_empty()
        }
    }

    /// An edge or face reference and its polyline, mm.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct PlacedRef {
        pub element: ElementRef,
        #[serde(default)]
        pub points: Vec<[f64; 3]>,
        /// Why the feature does not build on this one, when that is known
        /// ("does not fit": a fillet's radius is too big for it, of many
        /// edges only those tested in a second; "no corner to round": its
        /// faces meet smoothly along it; "gone": a
        /// Delete Body's body the part before it no longer has; "out of
        /// reach", "missed by 0.05 mm": a fill's guide it does not pass
        /// through, building all the same; a surface a
        /// Thicken folds over, building too).
        #[serde(
            with = "cad_words::wire::option",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        pub problem: Option<cad_words::Text>,
        /// What it is called, where the app may not have it to look up:
        /// a Delete Body's bodies, which the part no longer lists.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub label: Option<String>,
        /// A body it takes, as the part before the feature names it (what
        /// its faces say, `FaceRange::body`), to light it by: a Thicken's
        /// surfaces, which `element` names by id, and an id is not what
        /// the faces say once a feature has changed the body.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub body: Option<ObjectName>,
        /// What a surface came to at this curve, in words
        /// for its row: "Tangent within 0.02°". Where it came out far off
        /// what it was asked, `problem` says so instead.
        #[serde(
            with = "cad_words::wire::option",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        pub met: Option<cad_words::Text>,
        /// A surface tool's: it runs on from the row before it as one curve, as it was told or as the engine read it.
        #[serde(default, skip_serializing_if = "is_false")]
        pub joined: bool,
        /// A loft's or a boundary's: which of its sections this curve is of,
        /// from 0 (rows that run on from one another are one).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub section: Option<u32>,
        /// A surface tool's: the end of the surface this curve bounds has a
        /// tension, and what it can do there. One row an end;
        /// none where the surface has no ends (a loop filled, a network).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub tension: Option<TensionAt>,
    }

    /// An end of a surface that has a tension.
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    pub struct TensionAt {
        /// The last end's, `end_tension`; else the first's, `start_tension`.
        #[serde(default, skip_serializing_if = "is_false")]
        pub last: bool,
        /// Where it is dragged; none while it shapes nothing, the end met in
        /// contact.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub arrow: Option<TensionArrow>,
        /// No face lies beside the end's curves (a sketch's), so it cannot be
        /// met in more than contact.
        #[serde(default, skip_serializing_if = "is_false")]
        pub no_face: bool,
    }

    /// Where an end's tension shows: an arrow from `at` along `way`, as long
    /// as `reach` times the tension. It is the same whatever the tensions are.
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    pub struct TensionArrow {
        /// On the curve, mm.
        pub at: [f64; 3],
        /// The way the surface leaves the curve there, a unit.
        pub way: [f64; 3],
        /// The arrow's length at a tension of 1, mm.
        pub reach: f64,
    }

    /// A lost reference's `problem` (`GetResult::lost`): a Delete Body
    /// before the feature removes the body it names.
    pub const LOST_DELETED: &str = "deleted";
    /// A lost reference's `problem` otherwise: what it names is gone.
    pub const LOST_MISSING: &str = "missing";

    /// An existing feature as its tool's call and where its tool's
    /// handle goes, for editing it again (`feature.update` takes the call).
    pub const GET: &str = "feature.get";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct GetParams {
        pub doc: DocId,
        pub feature: ObjectName,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct GetResult {
        pub feature: ObjectName,
        pub label: String,
        /// The last feature built before it (none for the first): the part
        /// as that leaves it is what this one builds on, and a fillet's
        /// edges are picked on it.
        #[serde(default)]
        pub base: Option<ObjectName>,
        /// A fillet's or chamfer's edges, as in `call`, with where they are;
        /// a linear pattern's directions, a knit's open edges, a
        /// boundary's curves and a fill's edges and guides, as
        /// [`FeatureResult::refs`] (one whose object went is left out).
        #[serde(default)]
        pub refs: Vec<PlacedRef>,
        /// The bodies it is limited to ([`FeatureResult::only`]).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub only: Vec<PlacedRef>,
        /// Where the edges it lost were, when known (empty when not): the
        /// model before it changed and no longer has them. `call` leaves
        /// them out, so any update drops them.
        #[serde(default)]
        pub missing: Vec<Vec<[f64; 3]>>,
        /// What it was given that the part before it no longer has: a body a Delete Body removes before it or no
        /// feature makes any more, a face or edge the model before it
        /// changed away, a sketch, plane or feature deleted. `call` still
        /// names each where it was given (`element` as `call` has it: a
        /// body, sketch or feature by its object, no element), so the app
        /// shows it there, missing; `problem` says why in a word
        /// ([`LOST_DELETED`], else [`LOST_MISSING`]), `label` what it was
        /// called where the app cannot look it up, `points` where it was
        /// when known. An update cannot build on one: the app leaves them
        /// out of the next.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub lost: Vec<PlacedRef>,
        /// The feature as its tool's call: what the
        /// app opens an edit from. An operation is what the feature does
        /// (add or cut), never Auto. None for a feature this engine does
        /// not build.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub call: Option<ToolCall>,
        /// Its inputs bound to variables (`CreateParams::expressions`).
        #[serde(default, skip_serializing_if = "Expressions::is_empty")]
        pub expressions: Expressions,
        /// The handle: an extrude's profile centre and normal, a fillet's
        /// first edge's midpoint and the direction out of the material; a
        /// feature without a handle (a loft, a surface) gives its centre.
        pub anchor: [f64; 3],
        pub axis: [f64; 3],
        /// A revolve's, a draft's or a circular pattern's: a point on its
        /// axis (`axis` is the axis's direction, `anchor` the profile's or
        /// the face's centre, or the middle of what the pattern copies).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub pivot: Option<[f64; 3]>,
        /// An Import's, as [`FeatureResult::found`] and
        /// [`FeatureResult::file`].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub found: Vec<FoundBody>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub file: Option<ImportFile>,
        /// A Cut's, as [`FeatureResult::pieces`].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub pieces: Vec<CutPiece>,
        /// An extrude's, as [`FeatureResult::reach`].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub reach: Vec<f64>,
        /// Of `call`'s picks, as [`FeatureResult::verdicts`]: a reference
        /// it lost is lost, one its last build could not use refused.
        #[serde(default, skip_serializing_if = "Verdicts::is_empty")]
        pub verdicts: Verdicts,
        /// As [`FeatureResult::named_before`], of the feature as built: the
        /// part as it leaves it is what shows while its edit opens.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub named_before: Option<NamedBefore>,
    }

    /// `feature.move`: `feature`, a row of the part's
    /// features, with the sketches it alone absorbed, goes just after the
    /// row `after` (`None`: before every feature). Both above the
    /// rollback bar; the feature stays below what it uses
    /// (`Feature::uses`) and above what uses it, and a move that would
    /// fail a feature that builds is refused.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct MoveParams {
        pub doc: DocId,
        pub feature: ObjectName,
        #[serde(default)]
        pub after: Option<ObjectName>,
        /// The last row of a run from `feature` that moves with it, in its
        /// order (a folder dragged): none of the run passes
        /// a row it uses or one that uses it (`Part::move_run_to`). None:
        /// `feature` alone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub through: Option<ObjectName>,
        /// The app's step of its own that goes with the move, in the same
        /// undo step (`part.library_step`'s `step`): the Features tree's
        /// folders a row dragged into one or out changed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub library_step: Option<u64>,
    }

    /// `feature.suppress`: `features`, rows of the
    /// part's features or a sketch one absorbed, left out of the build
    /// (`suppressed`) or put back. Left out, what does not build without
    /// one is suppressed with it, never failed (its status says with
    /// which); put back, one suppressed with another puts that one back
    /// too, as a feature's parents come back with it.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SuppressParams {
        pub doc: DocId,
        pub features: Vec<ObjectName>,
        pub suppressed: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetTipParams {
        pub doc: DocId,
        /// The last feature built (the rollback bar goes below it); `None`
        /// rolls back to before the first feature.
        pub feature: Option<ObjectName>,
        /// The bar goes just before `feature` instead: between it and the
        /// sketches it absorbed, which then show as features of their own
        /// above the bar, built, `feature` below it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub before: bool,
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// What a cut takes away is asked for as `removed`;
        /// a request without `part` is the result.
        #[test]
        fn a_move_on_the_wire() {
            let p = MoveParams {
                doc: DocId(1),
                feature: "Fillet".into(),
                after: Some("Shell".into()),
                library_step: None,
                through: None,
            };
            assert_eq!(
                serde_json::to_value(&p).unwrap(),
                serde_json::json!({"doc": 1, "feature": "Fillet", "after": "Shell"})
            );
            // first: `after` null, or left out
            let p: MoveParams =
                serde_json::from_value(serde_json::json!({"doc": 1, "feature": "Fillet"})).unwrap();
            assert_eq!(p.after, None);
            assert_eq!(MOVE, "feature.move");
        }

        #[test]
        fn a_suppress_on_the_wire() {
            let p = SuppressParams {
                doc: DocId(1),
                features: vec!["Fillet".into(), "Shell".into()],
                suppressed: true,
            };
            assert_eq!(
                serde_json::to_value(&p).unwrap(),
                serde_json::json!({"doc": 1, "features": ["Fillet", "Shell"], "suppressed": true})
            );
            assert_eq!(SUPPRESS, "feature.suppress");
        }

        #[test]
        fn the_removed_shape_part_on_the_wire() {
            use crate::methods::shape::{ShapePart, TessellateParams};
            assert_eq!(
                serde_json::to_value(ShapePart::Removed).unwrap(),
                serde_json::json!("removed")
            );
            let p: TessellateParams = serde_json::from_value(serde_json::json!({
                "doc": 1, "object": "Cut", "linear_deflection": 0.1,
                "angular_deflection": 15.0, "part": "removed"
            }))
            .unwrap();
            assert_eq!(p.part, ShapePart::Removed);
            let p: TessellateParams = serde_json::from_value(serde_json::json!({
                "doc": 1, "object": "Cut", "linear_deflection": 0.1, "angular_deflection": 15.0
            }))
            .unwrap();
            assert_eq!(p.part, ShapePart::Result);
        }

        /// Settings' qualities: none is nothing on the wire,
        /// as a request was before them.
        #[test]
        fn how_finely_on_the_wire() {
            use crate::methods::drawing::CurveFineness;
            use crate::methods::shape::{Fineness, TessellateParams};
            let p: TessellateParams = serde_json::from_value(serde_json::json!({
                "doc": 1, "object": "Part", "linear_deflection": 0.05, "angular_deflection": 12.0
            }))
            .unwrap();
            assert_eq!(p.fineness, None);
            assert!(serde_json::to_value(&p).unwrap().get("fineness").is_none());
            let fine = Fineness {
                max_angle: Some(4.0),
                per_size: 0.0,
            };
            let with = TessellateParams {
                fineness: Some(fine),
                fast: None,
                ..p
            };
            let v = serde_json::to_value(&with).unwrap();
            assert_eq!(
                v["fineness"],
                serde_json::json!({"max_angle": 4.0, "per_size": 0.0})
            );
            let back: TessellateParams = serde_json::from_value(v).unwrap();
            assert_eq!(back.fineness, Some(fine));
            let none_angle: Fineness =
                serde_json::from_value(serde_json::json!({"per_size": 5000.0})).unwrap();
            assert_eq!(none_angle.max_angle, None);
            let c: CurveFineness =
                serde_json::from_value(serde_json::json!({"tolerance": 0.01, "per_size": 20000.0}))
                    .unwrap();
            assert_eq!(c.tolerance, 0.01);
        }

        /// Delete Body: its bodies, and how the engine says
        /// them back, named, one gone.
        /// A body a feature was given, said by its label where it is gone.
        #[test]
        fn placed_refs_on_the_wire() {
            let refs: Vec<PlacedRef> = serde_json::from_value(serde_json::json!([
                {"element": {"object": "Imported001", "element": ""}, "points": [], "label": "Flap L"},
                {"element": {"object": "Extrude", "element": ""}, "points": [], "label": "Boss-Extrude2",
                 "problem": "gone"}
            ]))
            .unwrap();
            assert_eq!(refs[0].label.as_deref(), Some("Flap L"));
            assert_eq!(
                refs[1].problem.as_ref().map(|m| m.english()).as_deref(),
                Some("gone")
            );
            let fillet = serde_json::to_value(PlacedRef {
                element: ElementRef {
                    object: "Pad".into(),
                    element: ElementName("Edge1".into()),
                },
                points: vec![],
                problem: None,
                label: None,
                body: None,
                met: None,
                joined: false,
                section: None,
                tension: None,
            })
            .unwrap();
            assert!(fillet.get("label").is_none(), "{fillet}");
        }

        /// What the engine says of each pick: per
        /// input, a verdict a pick in the call's order; none said, none
        /// sent.
        #[test]
        fn verdicts_on_the_wire() {
            use cad_tools::Verdict;
            let r: FeatureResult = serde_json::from_value(serde_json::json!({
                "feature": "Fillet",
                "recompute": {"ok": false, "failures": [], "changed": [],
                              "tree": cad_core::document::DocumentState::default()},
                "verdicts": {"edges": [
                    {"verdict": "ok"},
                    {"verdict": "refused", "reason": "The 5 mm radius does not fit its edge."},
                    {"verdict": "lost", "reason": "Lost: gone"}
                ]}
            }))
            .unwrap();
            assert_eq!(
                r.verdicts["edges"],
                [
                    Verdict::Ok,
                    Verdict::Refused {
                        reason: cad_words::Text::verbatim("The 5 mm radius does not fit its edge.")
                    },
                    Verdict::Lost {
                        reason: cad_words::Text::verbatim("Lost: gone")
                    }
                ]
            );
            let mut quiet = r.clone();
            quiet.verdicts.clear();
            assert!(
                serde_json::to_value(&quiet)
                    .unwrap()
                    .get("verdicts")
                    .is_none()
            );
        }

        /// What a feature was given that is gone: none
        /// unless said, and said only when there is some.
        #[test]
        fn lost_references_on_the_wire() {
            let mut got: GetResult = serde_json::from_value(serde_json::json!({
                "feature": "Mirror", "label": "Mirror1", "base": "Extrude001",
                "call": {"tool": "feature.mirror", "version": 1,
                         "inputs": {"bodies": [{"object": "Extrude"}, {"object": "Extrude001"}],
                                    "plane": [{"object": "XY_Plane", "element": ""}]},
                         "params": {}, "options": {"of": "bodies", "merge": false}},
                "anchor": [0.0, 0.0, 0.0], "axis": [0.0, 0.0, 1.0]
            }))
            .unwrap();
            assert!(got.lost.is_empty());
            assert!(serde_json::to_value(&got).unwrap().get("lost").is_none());
            got = serde_json::from_value(serde_json::json!({
                "feature": "Mirror", "label": "Mirror1",
                "call": {"tool": "feature.mirror", "version": 1,
                         "inputs": {"bodies": [{"object": "Extrude"}, {"object": "Extrude001"}],
                                    "plane": [{"object": "XY_Plane", "element": ""}]},
                         "params": {}, "options": {"of": "bodies"}},
                "anchor": [0.0, 0.0, 0.0], "axis": [0.0, 0.0, 1.0],
                "lost": [{"element": {"object": "Extrude", "element": ""}, "points": [],
                          "problem": "deleted", "label": "Boss-Extrude1"},
                         {"element": {"object": "Part", "element": "?Face3"}, "problem": "missing"}]
            }))
            .unwrap();
            let problems: Vec<Option<String>> = got
                .lost
                .iter()
                .map(|l| l.problem.as_ref().map(|m| m.english()))
                .collect();
            assert_eq!(
                got.lost
                    .iter()
                    .zip(&problems)
                    .map(|(l, p)| (l.element.object.as_str(), p.as_deref(), l.label.as_deref()))
                    .collect::<Vec<_>>(),
                [
                    ("Extrude", Some(LOST_DELETED), Some("Boss-Extrude1")),
                    ("Part", Some(LOST_MISSING), None)
                ]
            );
        }
    }
}

pub mod drawing {
    //! Projected views and model references for drawings. The
    //! engine projects and keeps references; the app lays out, measures
    //! and draws. Coordinates on the wire are millimetres: 3D in the
    //! model's frame, 2D in the view frame (x along `right`, y along
    //! `toward_viewer × right`, origin at the model origin), unscaled.

    use super::*;

    /// Hidden-line projection of an object's shape onto a view
    /// plane, optionally cut by a section plane first. Seam edges are never
    /// sent; straight splines arrive as lines; other splines as polylines
    /// within 0.01 mm. Engines without exact projection omit the
    /// [`CAPABILITY`] and refuse it.
    pub const PROJECT: &str = "drawing.project";
    /// Remember model elements for a drawing; returns opaque ids.
    pub const REFERENCE_ADD: &str = "drawing.reference.add";
    /// What each reference names now, with its geometry.
    pub const REFERENCE_RESOLVE: &str = "drawing.reference.resolve";
    /// Point a reference at another element (re-attach).
    pub const REFERENCE_REBIND: &str = "drawing.reference.rebind";
    /// Forget references (their annotation was deleted).
    pub const REFERENCE_REMOVE: &str = "drawing.reference.remove";
    /// A reference through an assembly's component: what
    /// `drawing.reference.add` with `component` answers,
    /// `in:<component>/<what the engine keeps of the element of its part>`.
    /// A component's name has no `/` (letters, digits and `_`).
    pub const THROUGH_COMPONENT: &str = "in:";

    /// The reference through `component` to what `inner` keeps of its
    /// element.
    pub fn through_component(component: &ObjectName, inner: &str) -> String {
        format!("{THROUGH_COMPONENT}{component}/{inner}")
    }

    /// A reference through a component: the component, and what the engine
    /// keeps of the element of its part; none: not one.
    pub fn component_of(reference: &str) -> Option<(ObjectName, &str)> {
        let rest = reference.strip_prefix(THROUGH_COMPONENT)?;
        let (component, inner) = rest.split_once('/')?;
        Some((ObjectName::from(component), inner))
    }

    /// `kernel.hello` capability for [`PROJECT`].
    pub const CAPABILITY: &str = "drawing.exact_projection";
    /// `kernel.hello` capability: a drawing's own document holds the parts
    /// it draws as their published results, sent by
    /// their engines ([`PART_RESULT`]) or read from their files, and
    /// projects and resolves references on them ([`HeldPart`]); its parts'
    /// engines go on modelling meanwhile.
    pub const PUBLISHED_CAPABILITY: &str = "drawing.published";
    /// A part's result as its own engine gave it (`part.result`), with that
    /// answer's attachments, held by a drawing's document until the part
    /// changes again or closes; no undo step:
    /// [`crate::assembly::PartResultParams`] (`doc` the drawing's) -> null.
    pub const PART_RESULT: &str = "drawing.part_result";
    /// Which versions of a part's bodies a drawing's document holds, to
    /// ask the part's engine for the others:
    /// [`crate::assembly::PartHeldParams`] -> [`crate::assembly::PartHeldResult`].
    pub const PART_HELD: &str = "drawing.part_held";
    /// The part's own tab closed, or it was never open: the drawing's
    /// document reads it from its file (its published result, no model, no
    /// rebuild), else no longer has it: [`crate::assembly::PartHeldParams`]
    /// -> null.
    pub const PART_CLOSED: &str = "drawing.part_closed";

    /// A part as a drawing's own document holds it (`drawing.published`):
    /// by its file, else its document's uid. Absent from a request, `doc`
    /// is the part's own document, as before.
    #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    pub struct HeldPart {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub path: Option<PathBuf>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub uid: Option<String>,
        /// Which of the part's configurations it is held as; none: its default, whichever the part shows.
        /// The document holds each one a view uses apart.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub configuration: Option<cad_core::ids::ConfigurationId>,
    }

    /// The direction a view looks from and its horizontal axis, in model
    /// coordinates; both unit length and perpendicular.
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ViewFrame {
        /// From the model toward the viewer (Front: `[0, -1, 0]`).
        pub toward_viewer: [f64; 3],
        /// The sheet's +x in the model (Front: `[1, 0, 0]`).
        pub right: [f64; 3],
    }

    impl ViewFrame {
        /// The sheet's +y in the model: `toward_viewer × right`.
        pub fn up(&self) -> [f64; 3] {
            let (a, b) = (self.toward_viewer, self.right);
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        }

        /// A model point in the view frame (mm, unscaled).
        pub fn map(&self, p: [f64; 3]) -> [f64; 2] {
            let (r, u) = (self.right, self.up());
            [
                p[0] * r[0] + p[1] * r[1] + p[2] * r[2],
                p[0] * u[0] + p[1] * u[1] + p[2] * u[2],
            ]
        }

        /// A model direction in the view frame (not normalised).
        pub fn map_dir(&self, d: [f64; 3]) -> [f64; 2] {
            self.map(d)
        }

        /// How far a model point is toward the viewer.
        pub fn depth(&self, p: [f64; 3]) -> f64 {
            let n = self.toward_viewer;
            p[0] * n[0] + p[1] * n[1] + p[2] * n[2]
        }
    }

    /// A section plane: what lies on the `normal` side of the plane through
    /// `origin` (toward the viewer) is taken away before projecting.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SectionCut {
        pub origin: [f64; 3],
        pub normal: [f64; 3],
        /// The sections this one is a section of, outermost first: each
        /// takes its side away first, so a section of a section keeps
        /// only what its parent kept. Only this plane's faces are
        /// `regions`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub parents: Vec<SectionPlane>,
        /// An assembly's components it leaves whole (fasteners, shafts,
        /// pins: excluded from the section): kept as they are where
        /// its planes would cut them, gone only when they lie wholly on a
        /// side the planes take away, and no region of theirs hatched.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub uncut: Vec<ObjectName>,
    }

    /// One plane of a [`SectionCut`]'s parents.
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SectionPlane {
        pub origin: [f64; 3],
        pub normal: [f64; 3],
    }

    fn yes() -> bool {
        true
    }

    /// How finely a drawing's curves are drawn (Settings › Drawings' Curve
    /// quality): a projected curve that is neither a line, an arc nor an
    /// ellipse's is a polyline within `tolerance` mm of it, coarser on a
    /// big model, down to its box's diagonal over `per_size` by doublings
    /// (0: never coarser). None: within 0.01 mm whatever the model's size,
    /// as always.
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    pub struct CurveFineness {
        pub tolerance: f64,
        pub per_size: f64,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ProjectParams {
        pub doc: DocId,
        /// A body (its result) or any object with a solid.
        pub object: ObjectName,
        pub frame: ViewFrame,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub section: Option<SectionCut>,
        /// Send hidden curves (`visible: false`) too.
        #[serde(default = "yes")]
        pub hidden: bool,
        /// With `hidden`: where there are more hidden curves than this they
        /// are left out after all, and the reply says so
        /// (`ProjectResult::hidden_left_out`). None: they
        /// are sent however many.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub hidden_at_most: Option<usize>,
        /// Send tangent (smooth) edges.
        #[serde(default = "yes")]
        pub tangent: bool,
        /// An assembly's components left out (hidden in this view, `H`):
        /// what they hid shows.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub hide: Vec<ObjectName>,
        /// Only these components of an assembly (a view's hidden ones,
        /// shown as ghosts); empty: all of them but `hide`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub only: Vec<ObjectName>,
        /// An assembly's view as this configuration of it;
        /// none: its default. A part's is its `part`'s.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub configuration: Option<cad_core::ids::ConfigurationId>,
        /// The part as the drawing's document (`doc`) holds it; none: `doc`
        /// is the part's own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub part: Option<HeldPart>,
        /// A sheet metal body of the part (its `Body::name`) laid flat, in
        /// place of the part: its outline and holes as
        /// visible curves and its bends as `bends`, in the flat's own plane
        /// as its flat DXF lays it out; `frame` and `section` play no part.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub flat: Option<ObjectName>,
        /// Only check: the revision of a projection the app
        /// holds (saved in the drawing's file). Nothing is projected; the
        /// reply carries the revision what would be projected has now, and
        /// no curves. An engine that does not know it projects as usual.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub check: Option<String>,
        /// How finely its curves are drawn; none, as always.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub curves: Option<CurveFineness>,
        /// What the view's display state hides, in place of
        /// what the document hides now; none: as the document shows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub state: Option<StateHides>,
        /// An assembly drawn exploded: what is drawn away
        /// from where the assembly has it, the app working it out from the
        /// exploded view. Two of one body add up.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub moves: Vec<ExplodedMove>,
        /// Its explode lines, drawn where no part is in front of them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub trails: Vec<ExplodeTrail>,
    }

    /// Where a component goes from where it is assembled to where an exploded
    /// view draws it: its explode line, in the assembly's frame.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ExplodeTrail {
        pub component: ObjectName,
        pub points: Vec<[f64; 3]>,
    }

    /// How far a component, or one body of it, is drawn from where the
    /// assembly has it: mm, in the assembly's frame.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ExplodedMove {
        pub component: ObjectName,
        /// As the component's mesh names it (`Component::hidden_bodies`);
        /// none: all of the component.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub body: Option<ObjectName>,
        pub by: [f64; 3],
    }

    /// How far `moves` take body `body` of `component`.
    pub fn moved_by(
        moves: &[ExplodedMove],
        component: &ObjectName,
        body: Option<&ObjectName>,
    ) -> [f64; 3] {
        moves
            .iter()
            .filter(|m| &m.component == component && (m.body.is_none() || m.body.as_ref() == body))
            .fold([0.0; 3], |a, m| {
                [a[0] + m.by[0], a[1] + m.by[1], a[2] + m.by[2]]
            })
    }

    /// What a display state hides, for a projection: the app works it out,
    /// down through an assembly's parts' own states.
    #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    pub struct StateHides {
        /// An assembly's components, whole.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub components: Vec<ObjectName>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub bodies: Vec<HiddenBody>,
    }

    impl StateHides {
        pub fn is_empty(&self) -> bool {
            self.components.is_empty() && self.bodies.is_empty()
        }

        /// Whether it hides body `body` of `component` (none: of the part
        /// drawn).
        pub fn hides(&self, component: Option<&ObjectName>, body: &ObjectName) -> bool {
            self.bodies
                .iter()
                .any(|b| b.component.as_ref() == component && &b.body == body)
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
    pub struct HiddenBody {
        /// The component whose part has it, in an assembly.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub component: Option<ObjectName>,
        /// A component's as its mesh names it (`Component::hidden_bodies`), a
        /// part's as the part does (`Body::id`).
        pub body: ObjectName,
    }

    /// A sheet metal body as it lies flat, for a drawing: in the
    /// flat's own plane as its flat DXF lays it out (x along its longest
    /// straight side, seen from the positive side of the model, the low
    /// corner of what is cut at the origin), mm.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct PublishedFlat {
        /// Why it does not lie flat; nothing else is sent then.
        #[serde(
            with = "cad_words::wire::option",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        pub refused: Option<cad_words::Text>,
        /// Mm.
        #[serde(default)]
        pub thickness: f64,
        /// What is cut: the outline and every hole, lines, arcs and circles.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub outline: Vec<Curve2>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub bends: Vec<FlatBendLine>,
        /// For each of `outline`, the folded body's edges along it (1-based,
        /// longest first): what a reference to that line of the flat lasts by. None from a file saved before.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub edges: Vec<Vec<u32>>,
        /// Where the outline's lines and arcs meet, each with the folded
        /// body's vertices there.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub corners: Vec<FlatCorner>,
    }

    /// A corner of a flat ([`PublishedFlat::corners`]).
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct FlatCorner {
        pub at: [f64; 2],
        /// The folded body's vertices there (1-based).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub vertices: Vec<u32>,
    }

    /// One bend of a flat: its line and what it comes to.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct FlatBendLine {
        /// The bend's lasting id (`part.bends`).
        pub bend: u64,
        /// Its line, in the middle of its length in the flat.
        pub from: [f64; 2],
        pub to: [f64; 2],
        /// It folds toward whoever reads the flat (its DXF's BEND_UP).
        pub up: bool,
        /// Degrees.
        pub angle: f64,
        /// Mm, inside.
        pub radius: f64,
        /// Mm.
        pub allowance: f64,
        /// Mm; none from 179°.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub deduction: Option<f64>,
        pub k: f64,
    }

    /// A 2D curve in the view frame. Angles are radians, counter-clockwise
    /// from +x; arcs run counter-clockwise from `start` to `end`.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum Curve2 {
        Line {
            start: [f64; 2],
            end: [f64; 2],
        },
        Circle {
            center: [f64; 2],
            radius: f64,
        },
        Arc {
            center: [f64; 2],
            radius: f64,
            start: f64,
            end: f64,
        },
        /// `rotation` is the major axis's angle.
        Ellipse {
            center: [f64; 2],
            major: f64,
            minor: f64,
            rotation: f64,
        },
        /// Parameter angles on the ellipse, counter-clockwise.
        EllipticArc {
            center: [f64; 2],
            major: f64,
            minor: f64,
            rotation: f64,
            start: f64,
            end: f64,
        },
        Polyline {
            points: Vec<[f64; 2]>,
        },
    }

    /// What kind of model edge a projected curve draws.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum EdgeClass {
        /// A real edge where faces meet at an angle.
        #[default]
        Sharp,
        /// An edge between faces that meet smoothly (a fillet's boundary).
        Tangent,
        /// The outline of a curved face seen edge-on (a cylinder's sides).
        Silhouette,
        /// A piece of an explode line (`ProjectParams::trails`): no edge of
        /// the model, so it has no source.
        Trail,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ProjectedCurve {
        pub curve: Curve2,
        pub visible: bool,
        #[serde(default)]
        pub class: EdgeClass,
        /// The model edge it draws (`Edge12`); silhouettes name their face.
        /// Of an assembly: the element of `component`'s part.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub source: Option<ElementName>,
        /// Of an assembly: the component it belongs to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub component: Option<ObjectName>,
        /// A line drawn of a circle or an arc seen edge-on (a cylinder's rim
        /// from the side): its ends are where the round edge turns, its
        /// extremes in the view, not corners of the model.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub edge_on: bool,
    }

    /// A model vertex as the view shows it, for picking and dimensions.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ProjectedPoint {
        pub at: [f64; 2],
        pub visible: bool,
        pub source: ElementName,
        /// Of an assembly: the component it belongs to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub component: Option<ObjectName>,
    }

    /// Where a section plane cuts material: loops in the view frame, the
    /// outer boundary first, then holes. Hatched by the app.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SectionRegion {
        pub loops: Vec<Vec<Curve2>>,
        /// The solid it cuts, so neighbours hatch apart: a part's body, an
        /// assembly's component.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub body: Option<ObjectName>,
        /// Which of the part's bodies that is, from 0 in the part's order,
        /// hidden ones counted: it hatches alike in every section, whatever
        /// else that one cuts. None for a component, whose place the
        /// assembly has.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub nth: Option<u32>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct ProjectResult {
        /// Changes whenever the projected shape does (a shape hash), so the
        /// app can skip rebuilding a view that did not change.
        pub revision: String,
        pub curves: Vec<ProjectedCurve>,
        #[serde(default)]
        pub points: Vec<ProjectedPoint>,
        #[serde(default)]
        pub regions: Vec<SectionRegion>,
        /// A flat's bends (`ProjectParams::flat`), in the flat's plane.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub bends: Vec<FlatBendLine>,
        /// `[min, max]` of everything sent, view frame.
        pub bounds: [[f64; 2]; 2],
        /// The hidden curves and points were asked for and are not here:
        /// there are more than `ProjectParams::hidden_at_most`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub hidden_left_out: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ReferenceAddParams {
        /// The part's document: references live with the model.
        pub doc: DocId,
        pub object: ObjectName,
        /// Who holds them (the drawing's id), so a drawing's references can
        /// be found and dropped together.
        pub holder: String,
        /// Vertices, edges or faces.
        pub elements: Vec<ElementName>,
        /// The part as the drawing's document (`doc`) holds it; none: `doc`
        /// is the part's own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub part: Option<HeldPart>,
        /// The elements are of this sheet metal body laid flat (a flat
        /// pattern view's, `ProjectParams::flat`), named as that view names
        /// them: its outline's curves, then its bend lines, as `Edge`s, its
        /// corners as `Vertex`es.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub flat: Option<ObjectName>,
        /// The elements are of this component's part, in a view of the
        /// assembly `doc` is: named as that part names them,
        /// as `drawing.project` on an assembly names each curve's `source`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub component: Option<ObjectName>,
        /// The assembly as this configuration of it, as the view is drawn
        /// (`ProjectParams::configuration`); none: as it shows. Only with
        /// `component`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub configuration: Option<cad_core::ids::ConfigurationId>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct ReferenceAddResult {
        /// One per element, in order. Opaque.
        pub refs: Vec<String>,
        /// The part's document changed (it has something to save): never
        /// for references by the part's lasting element ids.
        #[serde(default)]
        pub written: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ReferencesParams {
        pub doc: DocId,
        pub refs: Vec<String>,
        /// The part as the drawing's document (`doc`) holds it; none: `doc`
        /// is the part's own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub part: Option<HeldPart>,
        /// An assembly's references through its components (`in:`), resolved
        /// on the assembly as this configuration of it, as their view is
        /// drawn; none: as it shows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub configuration: Option<cad_core::ids::ConfigurationId>,
        /// Every piece descended from each id, the one keeping it too: a
        /// face split in two is `ambiguous` with both, where the plain
        /// answer is the piece keeping its id (a face's finish). Ids of the part only.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub pieces: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct RebindParams {
        pub doc: DocId,
        #[serde(rename = "ref")]
        pub reference: String,
        pub element: ElementName,
        /// The part as the drawing's document (`doc`) holds it; none: `doc`
        /// is the part's own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub part: Option<HeldPart>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum RefState {
        /// Names one element; `element` and `geometry` say which and where.
        Ok,
        /// What it named is gone (deleted, or changed so that nothing
        /// stands for it). The app keeps the last geometry it saw.
        Lost,
        /// Several elements could be it (it was split, and each piece
        /// descends from it); `candidates` lists them. Never chosen
        /// silently.
        Ambiguous,
    }

    /// An element's geometry in model coordinates, mm.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum ElementGeometry {
        Point {
            at: [f64; 3],
        },
        Line {
            start: [f64; 3],
            end: [f64; 3],
        },
        /// A full circle, or an arc from `start` to `end` (points on it).
        Circle {
            center: [f64; 3],
            axis: [f64; 3],
            radius: f64,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            start: Option<[f64; 3]>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            end: Option<[f64; 3]>,
        },
        /// Any other curve, sampled.
        Curve {
            points: Vec<[f64; 3]>,
        },
        Plane {
            origin: [f64; 3],
            normal: [f64; 3],
        },
        Cylinder {
            origin: [f64; 3],
            axis: [f64; 3],
            radius: f64,
        },
        /// Any other face: its centre of mass.
        Surface {
            center: [f64; 3],
        },
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Resolved {
        #[serde(rename = "ref")]
        pub reference: String,
        pub state: RefState,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub element: Option<ElementName>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub geometry: Option<ElementGeometry>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub candidates: Vec<ElementName>,
        /// The body it is of, named as `StateHides` names one: whether a
        /// view's display state hides it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub body: Option<ObjectName>,
        /// What a drawing says of the hole it is an edge or a face of, where a
        /// Hole feature made it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub hole: Option<HoleCallout>,
    }

    /// Holes a Hole feature made, as a drawing says them: lengths in mm,
    /// angles in degrees.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct HoleCallout {
        /// How many of them the body has, patterns' and mirrors' copies too.
        pub count: u32,
        /// Of the hole; a tapped one's drill.
        pub diameter: f64,
        /// To the drill point's shoulder; none: through.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub depth: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub thread: Option<HoleThread>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub cut: Option<HoleCut>,
    }

    /// An ISO metric coarse thread.
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    pub struct HoleThread {
        pub diameter: f64,
        pub pitch: f64,
    }

    /// What is cut round a hole's mouth.
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum HoleCut {
        Counterbore {
            diameter: f64,
            depth: f64,
        },
        /// `angle`: the whole of it, side to side.
        Countersink {
            diameter: f64,
            angle: f64,
        },
    }

    /// The holes one feature made in a body, as what uses the part holds them.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct PublishedHole {
        /// The body's lasting id.
        pub body: u64,
        /// The lasting ids of their round faces.
        pub faces: Vec<String>,
        pub callout: HoleCallout,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct ResolveResult {
        /// In the order asked for.
        pub results: Vec<Resolved>,
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn frames_map_points() {
            let front = ViewFrame {
                toward_viewer: [0.0, -1.0, 0.0],
                right: [1.0, 0.0, 0.0],
            };
            assert_eq!(front.up(), [0.0, 0.0, 1.0]);
            assert_eq!(front.map([3.0, 7.0, 5.0]), [3.0, 5.0]);
            assert_eq!(front.depth([3.0, -7.0, 5.0]), 7.0);
        }

        #[test]
        fn curves_and_states_on_the_wire() {
            let c: ProjectedCurve = serde_json::from_value(serde_json::json!({
                "curve": {"kind": "arc", "center": [0, 0], "radius": 2, "start": 0, "end": 1.5},
                "visible": false, "class": "tangent", "source": "Edge7"
            }))
            .unwrap();
            assert_eq!(c.class, EdgeClass::Tangent);
            assert!(!c.visible);
            let r: Resolved = serde_json::from_value(serde_json::json!({
                "ref": "D1:3", "state": "ok", "element": "Edge4",
                "geometry": {"kind": "line", "start": [0, 0, 0], "end": [1, 0, 0]}
            }))
            .unwrap();
            assert_eq!(r.state, RefState::Ok);
            let p = ProjectParams {
                hidden_at_most: None,
                curves: None,
                doc: DocId(1),
                object: "Body".into(),
                frame: ViewFrame {
                    toward_viewer: [0.0, 0.0, 1.0],
                    right: [1.0, 0.0, 0.0],
                },
                section: None,
                hidden: true,
                tangent: true,
                hide: vec![],
                only: vec![],
                part: None,
                flat: None,
                check: None,
                state: None,
                moves: vec![],
                trails: vec![],
                configuration: None,
            };
            let v = serde_json::to_value(&p).unwrap();
            assert!(v.get("section").is_none());
            assert!(v.get("hide").is_none() && v.get("only").is_none());
            let back: ProjectParams =
                serde_json::from_value(serde_json::json!({"doc": 1, "object": "Body",
                    "frame": {"toward_viewer": [0, 0, 1], "right": [1, 0, 0]}}))
                .unwrap();
            assert!(back.hidden && back.tangent && back.hide.is_empty());
            // an assembly's curve says its component
            let c: ProjectedCurve = serde_json::from_value(serde_json::json!({
                "curve": {"kind": "line", "start": [0, 0], "end": [1, 0]},
                "visible": true, "source": "Edge3", "component": "Pin001"
            }))
            .unwrap();
            assert_eq!(c.component, Some("Pin001".into()));
        }
    }
}

pub mod algo {
    //! An algorithmic part: a part whose features
    //! its script makes, every one through a tool's call as a click would
    //! make it. The script and the arguments showing are the document's;
    //! `DocumentState.algo` says what it declares and how its last run went.
    //! A part's methods that change its features, sketches, variables and
    //! configurations are refused on it by name.

    use super::*;

    /// The engine has algorithmic parts: the app offers them only on one
    /// that says so.
    pub const CAPABILITY: &str = "part.algorithmic";

    /// The methods that run a script and answer a `kernel.stop` with the
    /// tree, its run `stopped` and the part as far as it built, never
    /// with the error a stopped method gives.
    pub const REPORTS_STOP: [&str; 3] = [SET_SCRIPT, SET_ARGUMENTS, RELOAD];

    /// Sets the script and runs it with the arguments showing: one undo step
    /// ("Edit Script"), a change. `{doc, script}` -> the tree. Where the run
    /// fails or is stopped (`kernel.stop`), the script is kept, the part is
    /// what the calls before the failing one built, and
    /// `DocumentState.algo.run` says where, why and up to which line it
    /// built.
    pub const SET_SCRIPT: &str = "algo.set_script";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetScriptParams {
        pub doc: DocId,
        pub script: String,
    }

    /// Shows the part as the arguments make it: what shows, never a change,
    /// as showing a configuration is (its step, "Show Arguments", is one the
    /// app counts as what shows). `{doc, values}` -> the tree; a value not
    /// given is its default. A failing run is kept as for `set_script`.
    pub const SET_ARGUMENTS: &str = "algo.set_arguments";

    /// The name of `SET_ARGUMENTS`'s step.
    pub const SHOW_ARGUMENTS: &str = "Show Arguments";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SetArgumentsParams {
        pub doc: DocId,
        /// Each argument's value by its name.
        #[serde(default)]
        pub values: BTreeMap<String, serde_json::Value>,
    }

    /// The script as its file has it now, where another program saved it
    /// (the file is the script alone, and the app watches
    /// it): `{doc, force}` -> the tree. Nothing where the file holds the
    /// script the part has. Else the file's script is set and run, one step
    /// ("Edit Script"), the part its file again (not a change). Where the
    /// part has changes not saved, it is refused (`data`: `{"unsaved":
    /// true}`), unless `force`: the file's script then replaces them.
    pub const RELOAD: &str = "algo.reload";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ReloadParams {
        pub doc: DocId,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub force: bool,
    }

    /// An algorithmic part's file as a set of arguments makes it, with no
    /// tab open: `{path, arguments, have}` -> the
    /// `part.result` answer, its `arguments` saying what the set came to.
    /// Read from this computer's cache where the same set of the same script
    /// was built before, else built from the file and kept there. A set that
    /// fails is refused with its line and sentence (`data`: `{line,
    /// message}`), nothing kept.
    pub const RESULT: &str = "algo.result";

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct ResultParams {
        pub path: std::path::PathBuf,
        #[serde(default)]
        pub arguments: BTreeMap<String, serde_json::Value>,
        /// The versions the asker holds: those bodies come without bytes.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub have: Vec<String>,
    }

    /// What a script declares, read without building anything: `{doc}` an open algorithmic part's, or `{path}` a
    /// file's, its script alone read; with `values`, the set they make (any
    /// other argument its default), without, the document's showing ->
    /// `cad_core::algo::Declaration`: the arguments, the set, its key,
    /// part number and description, and `refused` where the script is for
    /// it. An assembly reads it before it builds a use.
    pub const DECLARED: &str = "algo.declared";

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct DeclaredParams {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub doc: Option<DocId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub values: Option<BTreeMap<String, serde_json::Value>>,
    }

    /// Every function a script has, for the Script
    /// panel's list as a name is typed and its help: the engine's own, so
    /// the app names none of them. No params.
    pub const FUNCTIONS: &str = "algo.functions";

    /// One function of a script's.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct Function {
        pub name: String,
        /// How it is called: `fillet(edges, radius)`.
        pub call: String,
        /// What it does, in a line.
        pub title: String,
        /// What it takes, as the reference says it.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub help: String,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct FunctionsResult {
        pub functions: Vec<Function>,
    }

    /// Build to Here: `{doc, line}` -> the tree, the part built as the script
    /// made it up to that line, the rollback bar after the last object a line
    /// no later made before the first a later line made; `line` none, built
    /// whole (Build All). One step, `BUILD_TO_STEP`, the app counts as what
    /// shows. `AlgoState::here` says the line while it is so; any run builds
    /// it whole again.
    pub const BUILD_TO: &str = "algo.build_to";

    /// The name of `BUILD_TO`'s step.
    pub const BUILD_TO_STEP: &str = "Build to Here";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct BuildToParams {
        pub doc: DocId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub line: Option<u32>,
    }

    /// The query a script writes for elements clicked: `{doc, elements}`, the part's faces, edges
    /// or vertices by their names in it (`Face3`), all of one kind -> `{query}`: the fewest of a
    /// find's words that find those alone, as the script writes them (`knob.edges(z: height)`), on
    /// the variable holding the feature that made them where the script has one. Refused where they
    /// are of several kinds or not on the part.
    pub const QUERY_OF: &str = "algo.query_of";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct QueryOfParams {
        pub doc: DocId,
        pub elements: Vec<ElementName>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct QueryOfResult {
        pub query: String,
    }

    /// One set of an algorithmic part's arguments baked for a release: `{path, arguments, out}`, the part's file and
    /// the set (any other argument its default) -> [`BakeResult`]. The set
    /// built, never from this computer's cache, and its bodies written whole
    /// to `out`, a part file of the script's stamp, which `algo.result` and
    /// an assembly read beside the script (`cad_files::baked_set_name`)
    /// in place of running it. A set that fails is not written: `failed`
    /// says its line and why.
    pub const BAKE: &str = "algo.bake";

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct BakeParams {
        pub path: std::path::PathBuf,
        #[serde(default)]
        pub arguments: BTreeMap<String, serde_json::Value>,
        pub out: std::path::PathBuf,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct BakeResult {
        /// The set's key.
        pub key: String,
        pub bodies: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub failed: Option<cad_core::algo::Refused>,
    }

    /// Whether an open algorithmic part may be released:
    /// `{doc}` -> [`CheckResult`]: its script's hash, what it declares, and
    /// why it is refused where it does not build at its defaults or its
    /// part number does not change with every argument. The defaults built
    /// as `part.result` builds a set (the tab's own where it shows them, the
    /// cache, else apart); the tab does not change.
    pub const CHECK: &str = "algo.check";

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct CheckResult {
        /// The script's text hashed (xxh3, 16 hex digits).
        pub script: String,
        /// The version of the functions it calls (`cad_algo::API`).
        pub api: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub declared: Vec<cad_core::algo::Declared>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub refused: Option<cad_core::algo::Refused>,
    }
}

pub mod events {
    //! Events the kernel emits unsolicited.

    use serde::{Deserialize, Serialize};

    /// [`FeatureProgress`]: a build asked to report (`progress` on
    /// `feature.create` / `update`) says how far it is.
    pub const FEATURE_PROGRESS: &str = "feature.progress";

    /// Where a build that reports is.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum ProgressPhase {
        /// Reading the file: `fraction` of it read, when the engine says
        /// (`import.progress`).
        Reading,
        /// Making the bodies found: `done` of `total`, the one just made
        /// in `body` with its `mesh` (attachments as `shape.tessellate`'s,
        /// its faces' `body` its object); `done` 0 when the read is done.
        Bodies,
    }

    /// [`RebuildProgress`]: a part's rebuild says how far it is.
    pub const DOC_PROGRESS: &str = "doc.progress";

    /// `doc.progress`'s params: the objects the rebuild builds, by name in
    /// timeline order, those built so far and those building now. A
    /// `doc.rebuild` sends it when it knows what it builds; any other
    /// rebuild of a part once it has run [`SAY_AFTER_MS`],
    /// so an ordinary edit's says nothing. Then at most every tenth of a
    /// second while objects start and finish, and once more at the end.
    #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    pub struct RebuildProgress {
        pub doc: cad_core::ids::DocId,
        pub total: u32,
        /// What it builds, as many as `total` (empty from an engine before that changed).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub planned: Vec<String>,
        #[serde(default)]
        pub built: Vec<String>,
        #[serde(default)]
        pub building: Vec<String>,
    }

    /// How long a rebuild other than `doc.rebuild` runs before it sends
    /// [`RebuildProgress`]: less than the app waits before it holds itself
    /// (half a second), more than an ordinary edit's rebuild takes.
    pub const SAY_AFTER_MS: u64 = 300;

    /// `feature.progress`'s params (attachments: `mesh`'s).
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct FeatureProgress {
        pub doc: cad_core::ids::DocId,
        pub phase: ProgressPhase,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fraction: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub done: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub total: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub body: Option<super::feature::FoundBody>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub mesh: Option<super::shape::TessellateResult>,
    }
}
