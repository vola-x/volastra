//! The part's left pane beyond the feature tree, without GPUI: names typed into rows (a feature's,
//! a body's in the Outliner; a material's or a category's) and values typed in the material panel,
//! the Materials tab's selection, search and drags, and the commands that change bodies and the
//! part's materials and finishes. What a body is made of and finished with is the part's (the
//! kernel keeps it, each change one undo step). The library is the app's, a file in Settings'
//! Materials folder, and is not changed from the Materials tab: a change to one of its entries
//! makes the part's own copy of that name, listed below the library and standing in for it in the
//! part, the library left as it was; New and Duplicate make the part's own too. The part's own are
//! kept in its file (`files`, `own_looks`); each change of them is a step of its Undo all the same
//! (`part.library_step`); deleting a copy goes back to the library's, and deleting one its bodies
//! use asks first, saying how many. Its categories still change by command, each a step of the open
//! part's Undo, for a screen of the library's own. Which material is selected is the part's view's;
//! which section shows, which categories are open and the search are the app's for the session
//! (`AppState::looks`). Views: `part_panels.rs`.

use crate::app_state::{AppState, KernelReply, OpenDocument, block, human_text};
use crate::text_field::{KeyMods, TextField};
use cad_core::display_states::{DisplayStates, StateId};
use cad_core::document::Body;
use cad_core::ids::{ElementName, ObjectName};
use cad_core::materials::{Library, LookKind, Rgb};
use cad_core::units::NoScope;
use cad_drawing::outline::DropAt;
use cad_protocol::methods::part::{BodyChange, LibraryRename, LibraryStepParams, SetBodiesParams};
use cad_words::StepName;
use cad_words::ui::part_state as words;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

/// An edit the app keeps outside the engine, one step of the part's Undo
/// all the same (`part.library_step`, by its number): the library before
/// and after, or what showed before and after a Hide or
/// Show.
#[derive(Clone, Debug, PartialEq)]
pub enum AppStep {
    Library(Library, Library),
    Shown(Shown, Shown),
    /// The part's own materials and finishes before and after, and its display states where a finish renamed or
    /// deleted in them was set in a state.
    Own(
        Library,
        Library,
        Option<Box<(DisplayStates, DisplayStates)>>,
    ),
    /// The part's display states and what showed, before and after: a new one, Update, a rename, a finish set in one,
    /// the default moved.
    States(Box<StatesStep>, Box<StatesStep>),
    /// The document's units before and after: only how
    /// it reads changes.
    Units(cad_core::units::Units, cad_core::units::Units),
    /// The part's groups before and after (`app_groups`):
    /// Group, Ungroup, Remove from Group, a rename.
    Groups(Box<cad_core::groups::Groups>, Box<cad_core::groups::Groups>),
    /// What was selected before and after, in Freeform (`select_undo`).
    Selected(
        cad_core::selection::Selection,
        cad_core::selection::Selection,
    ),
    /// The document's folders before and after (`app_folders`): one made, renamed or deleted, rows in or out.
    Folders(
        Box<cad_core::folders::Folders>,
        Box<cad_core::folders::Folders>,
    ),
    /// The part's reference images before and after (`app_ref_images`): one made, changed or deleted.
    RefImages(
        Box<cad_core::ref_images::RefImages>,
        Box<cad_core::ref_images::RefImages>,
    ),
    /// An assembly's exploded views before and after (`exploded`): one made, edited, renamed, duplicated or deleted.
    Exploded(
        Box<cad_core::exploded::ExplodedViews>,
        Box<cad_core::exploded::ExplodedViews>,
    ),
    /// The document's kept sections before and after (`app_section_views`): one saved, edited, renamed or deleted.
    Sections(
        Box<cad_core::section_views::KeptSections>,
        Box<cad_core::section_views::KeptSections>,
    ),
}

/// What a step of a part's display states keeps: the states, and what
/// showed (a new state shows, a deleted one's place is taken).
#[derive(Clone, Debug, PartialEq)]
pub struct StatesStep {
    pub display: DisplayStates,
    pub shown: Shown,
}

impl AppStep {
    /// The same step the other way: what Undo makes of it.
    pub fn reversed(&self) -> AppStep {
        match self {
            AppStep::Library(before, after) => AppStep::Library(after.clone(), before.clone()),
            AppStep::Shown(before, after) => AppStep::Shown(after.clone(), before.clone()),
            AppStep::Own(before, after, states) => AppStep::Own(
                after.clone(),
                before.clone(),
                states
                    .as_ref()
                    .map(|s| Box::new((s.1.clone(), s.0.clone()))),
            ),
            AppStep::States(before, after) => AppStep::States(after.clone(), before.clone()),
            AppStep::Units(before, after) => AppStep::Units(*after, *before),
            AppStep::Groups(before, after) => AppStep::Groups(after.clone(), before.clone()),
            AppStep::Selected(before, after) => AppStep::Selected(after.clone(), before.clone()),
            AppStep::RefImages(before, after) => AppStep::RefImages(after.clone(), before.clone()),
            AppStep::Folders(before, after) => AppStep::Folders(after.clone(), before.clone()),
            AppStep::Exploded(before, after) => AppStep::Exploded(after.clone(), before.clone()),
            AppStep::Sections(before, after) => AppStep::Sections(after.clone(), before.clone()),
        }
    }
}

/// The names of the undo steps that change only what shows (`keep_shown`, and
/// an assembly's `assembly.set_visible`, whose two it shares). In the PDM
/// they are no change to commit and never listed as one, though Undo keeps
/// them. By name, as the engine's undo history
/// has nothing else to tell steps by; no other step is named any of these.
/// A step is named in English whatever shows ([`cad_words::StepName`]), so a document says the same of itself in every language and
/// after one is changed.
pub const SHOWN_STEPS: [cad_words::Msg; 6] = [
    // Hide and Show in a part; the engine's own for an
    // assembly are below, and in English alone were the same words
    cad_words::ui::app_state::HIDE,
    cad_words::ui::app_state::SHOW,
    // a selection in Freeform
    crate::app_state::select_undo::SELECT_STEP,
    // looking at another configuration
    crate::app_state::configurations::SHOW_STEP,
    words::SHOW_ALL,
    words::RESIZE_PLANE,
];

/// The steps of [`SHOWN_STEPS`] the engine names.
const ENGINE_SHOWN_STEPS: [&str; 7] = [
    // an algorithmic part's arguments: this computer's
    cad_protocol::methods::algo::SHOW_ARGUMENTS,
    // an algorithmic part built to a line
    cad_protocol::methods::algo::BUILD_TO_STEP,
    cad_core::assembly::HIDE_STEP,
    cad_core::assembly::SHOW_STEP,
    // how finely components are drawn
    cad_core::assembly::MESH_STEP,
    crate::app_state::display_states::SHOW_STEP,
    crate::app_state::display_states::REVERT_STEP,
];

/// Whether an undo step changes only what shows, by its name ([`SHOWN_STEPS`]).
pub fn is_shown_step(step: &str) -> bool {
    ENGINE_SHOWN_STEPS.contains(&step) || SHOWN_STEPS.iter().any(|m| m.english() == step)
}

/// What of a part shows by Hide and Show: hidden, shown over what hides
/// it, and the planes as a set (`OpenDocument::hidden`, `shown`,
/// `planes`); and how big the planes sized by hand are (`plane_rects`), which their Undo takes back the same way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    hidden: BTreeSet<ObjectName>,
    shown: BTreeSet<ObjectName>,
    planes: bool,
    rects: BTreeMap<ObjectName, cad_render::overlays::PlaneRect>,
    /// The display state showing: showing another, and
    /// Revert, are steps of this kind.
    state: StateId,
}

/// What is being typed in the part's panes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartField {
    /// A body's name in its Outliner row, by the body's lasting id.
    BodyName(ObjectName),
    /// A display state's name in its row.
    StateName(StateId),
    /// A group's name in its row.
    GroupName(cad_core::groups::GroupId),
    /// A folder's name in its row.
    FolderName(cad_core::folders::FolderId),
    /// One of the part's own templates' name in its row, by its identity.
    TemplateName(String),
    /// A feature's or sketch's name in its Features row.
    FeatureName(ObjectName),
    /// A material's or finish's name in its row (and the panel's).
    LookName(LookKind, String),
    /// A category's name in its row, by its id.
    CategoryName(String),
    /// The Materials tab's search: the tree follows each key.
    LookSearch,
    /// `#rrggbb`, in the panel.
    LookColor(LookKind, String),
    /// A material's density, kg/m³, in the panel.
    Density(String),
    /// A number of a version's (how it is printed, its share of solid), by
    /// `look.set`'s name for it.
    Fill(String, &'static str),
    /// A kept section's name in its Outliner row.
    SectionName(cad_core::section_views::SectionId),
    /// A section view's offset, mm.
    SectionOffset,
    /// A section view's Tilt (0) or Turn (1), degrees.
    SectionTilt(usize),
    /// Draft Analysis's angle, degrees.
    DraftAngle,
    /// A body's mass typed over its material's in Mass Properties, by the body's lasting id, in the part's mass unit
    /// (a number typed bare is in it).
    BodyMass {
        body: ObjectName,
    },
    /// A body's centre on one axis (0 X, 1 Y, 2 Z), in the part's units.
    BodyCentre {
        body: ObjectName,
        axis: usize,
    },
    /// A number for a bend's own rule, in Bend Data (`sheet_bends`).
    BendValue {
        bend: u64,
        kind: crate::sheet_bends::Typed,
    },
    /// A number for what a sheet's bends follow.
    SheetValue {
        body: ObjectName,
        kind: crate::sheet_bends::Typed,
    },
    /// A figure in the sheet's own copy of its table.
    TableCell {
        body: ObjectName,
        row: usize,
        column: crate::sheet_tables::Column,
    },
    /// The name of the sheet's own copy of its table.
    TableName {
        body: ObjectName,
    },
    /// Where its figures come from.
    TableSource {
        body: ObjectName,
    },
    /// A limit the Sheet Checks hold the part to.
    SheetLimit(crate::sheet_checks::Limit),
    /// The name of the sub-assembly being made.
    SubAssemblyName,
    /// An exploded view's name in its list, and in its tool with the distance
    /// of the step shown.
    ExplodedName(cad_core::exploded::ExplodedId),
    ExplodeName,
    ExplodeDistance,
    /// How near counts in Interference Analysis.
    InterferenceNear,
    /// A variable's name, value or comment in its Variables row
    /// (part_variables.rs), by its name.
    VariableName(String),
    VariableValue(String),
    VariableComment(String),
    /// A new variable's row: its name first (`None`), then its value.
    NewVariable(Option<String>),
    /// A configuration's name in its row, by its id.
    ConfigurationName(cad_core::ids::ConfigurationId),
    /// A new configuration's row: its name, empty until typed.
    NewConfiguration,
    /// What a variable is in one configuration: a cell of the table.
    ConfigurationValue {
        id: cad_core::ids::ConfigurationId,
        variable: String,
    },
    /// A property a configuration has of its own (its part number, its
    /// description): a cell of the table.
    ConfigurationProperty {
        id: cad_core::ids::ConfigurationId,
        property: String,
    },
    /// The Configuration table's search: the rows follow each key.
    ConfigurationSearch,
    /// A model property's name in its Properties row, by
    /// its key.
    PropertyName(String),
    /// A model property's value, the model's, by its key.
    PropertyValue(String),
    /// An algorithmic part's argument, by its name.
    Argument(String),
    /// A component's argument, an algorithmic part's use in an assembly, by
    /// the component and the argument's name.
    ComponentArgument(ObjectName, String),
    /// An argument of the algorithmic part the running Import makes bodies of,
    /// by its name.
    ImportArgument(String),
    /// A Number's unit, typed as its kind becomes Number or to change it.
    PropertyUnit(String),
    /// A Choice's list, the choices separated by commas.
    PropertyChoices(String),
    /// A new property's row: its name, empty until typed.
    NewProperty,
    /// The part's rule for its bodies' part numbers or descriptions: the Properties panel's Bodies section.
    BodyRule(cad_core::properties::BodyField),
    /// A body's own text in the Configuration table: in one configuration,
    /// or (no id) its own rule for every configuration.
    ConfigurationBody {
        id: Option<cad_core::ids::ConfigurationId>,
        body: cad_core::ids::ObjectName,
        field: cad_core::properties::BodyField,
    },
}

impl PartField {
    /// Names are replaced more often than edited: they start selected. A
    /// search goes on from where it was.
    fn selects_on_entry(&self) -> bool {
        !matches!(self, PartField::LookSearch | PartField::ConfigurationSearch)
    }

    /// A variable's field (part_variables.rs keeps what is typed).
    pub fn is_variable(&self) -> bool {
        matches!(
            self,
            PartField::VariableName(_)
                | PartField::VariableValue(_)
                | PartField::VariableComment(_)
                | PartField::NewVariable(_)
        )
    }
}

#[derive(Clone, Debug)]
pub struct PartEdit {
    pub target: PartField,
    pub buf: TextField,
    /// The text it opened with: gone past with Tab as it was, it is not
    /// set again, which would round a value to what its field shows.
    pub original: String,
}

impl std::ops::Deref for PartEdit {
    type Target = TextField;
    fn deref(&self) -> &TextField {
        &self.buf
    }
}

impl std::ops::DerefMut for PartEdit {
    fn deref_mut(&mut self) -> &mut TextField {
        &mut self.buf
    }
}

/// The pane's view state (not saved, not undone).
#[derive(Default)]
pub struct PartPane {
    pub typing: Option<PartEdit>,
    /// Where the field being typed in was drawn (window pixels: x, y, w,
    /// h), so a click inside it is not a click away.
    pub edit_box: Rc<Cell<Option<[f32; 4]>>>,
    /// The panels' fields as drawn, for Tab (`tab_order`).
    pub tab_order: crate::tab_order::TabOrder<PartField>,
    /// The material or finish whose panel is open.
    pub look_selected: Option<(LookKind, String)>,
    /// Where in the tree it was picked: its row under this category (by
    /// id, or `look_tree::NONE`) is the selection, its others show it is
    /// the same one. `None`: its first row.
    pub look_under: Option<String>,
    /// Where a dragged row would land: section, target row key
    /// (`look_tree::Row::key`), where.
    pub look_drop: Option<(LookKind, String, DropAt)>,
    /// A look being dragged on a slider: shown before it is kept, then
    /// kept as one undo step.
    pub preview: Option<Library>,
    /// The Outliner's Bodies and Display states sections folded.
    pub bodies_folded: bool,
    pub states_folded: bool,
    /// The display controls' looks menu is open.
    pub looks_open: bool,
    /// The display controls' environments menu is open.
    pub environments_open: bool,
    /// The command bar's More (the tools that do not fit) is open.
    pub more_open: bool,
    /// Apply clicked with no body selected: clicks on bodies now give them
    /// this material or finish (`None`: no material, Raw) until Esc (the
    /// tool first, then what it acts on:).
    pub applying: Option<(LookKind, Option<String>)>,
    /// The part's row at the top of the Outliner picked:
    /// what Apply gives a material to while nothing else is selected.
    pub part_picked: bool,
    /// What a click takes while Apply waits: what shows,
    /// kept while the part is open.
    pub apply_level: crate::app_state::face_finishes::ApplyLevel,
    /// Re-attach of a lost face finish waiting for a face:
    /// its lasting id. The face clicked takes its finish, and it goes.
    pub reattach: Option<String>,
    /// A row carried in the Outliner, by
    /// its key (`groups::OutlineRow`), and where it would land: the row's
    /// key and where on it.
    pub body_carried: Option<serde_json::Value>,
    pub body_drop: Option<(serde_json::Value, cad_drawing::outline::DropAt)>,
    /// Where a Shift-click inside a group ranges from: the
    /// row inside a group last clicked alone or with ⌘.
    pub member_anchor: Option<cad_core::selection::SelectionItem>,
    /// Where a Shift-click on a group's row ranges from: the group last
    /// clicked alone or with ⌘.
    pub group_anchor: Option<cad_core::groups::GroupId>,
    /// The Variables tab's selected variable, by name.
    pub variable_selected: Option<String>,
    /// Why what was typed into a variable's field was refused: shown under
    /// the field, which stays open.
    pub variable_error: Option<cad_words::Text>,
    /// The configurations' table as last read; none until
    /// the part has looked at it.
    pub configuration_table: Option<cad_protocol::methods::configuration::Table>,
    /// The table's row selected, by its variable's name.
    pub configuration_row: Option<String>,
    /// Which side of the Configuration table shows:
    /// what shows, not a change.
    pub configuration_side: crate::app_state::configurations::TableSide,
    /// The table's property column the Properties panel opened it at, by
    /// key.
    pub configuration_column: Option<String>,
    /// Why what was typed into a property's field was refused: under the field, which stays open.
    pub property_error: Option<cad_words::Text>,
    /// Why what was typed into an argument's field was refused:
    /// under the field, which stays open and keeps the part as it
    /// was.
    pub argument_error: Option<cad_words::Text>,
    /// The table's Properties side shows only what has a required value
    /// missing (its Show filter): what shows.
    pub configuration_missing_only: bool,
    /// Why what was typed into a cell was refused: under the cell.
    pub configuration_error: Option<cad_words::Text>,
    /// What the Configuration table's search holds: the configurations
    /// whose name or part number has it are the ones listed.
    pub configuration_search: String,
    /// Why the name typed in a feature's row was refused (one in use): the field stays open, ringed, saying it.
    pub name_error: Option<cad_words::Text>,
    /// The Outliner's row a pick lit, as last scrolled into sight
    /// (`reveal`).
    pub outliner_revealed: std::cell::RefCell<Option<ObjectName>>,
    /// The Features tree's row of the sketch open, as last scrolled into
    /// sight (`reveal_editing`), by its label: a new sketch has no name
    /// until the engine makes it.
    pub tree_revealed: std::cell::RefCell<Option<String>>,
    /// The Features tree's row to scroll to its middle once, as it is next
    /// drawn: the feature behind a click on the model.
    pub tree_follow: std::cell::RefCell<Option<ObjectName>>,
    /// Where the Features tree was scrolled before a held rebuild (a move,
    /// an edit's OK, Undo) began following the row building:
    /// put back once it ends with nothing failed, so the tree does not stay
    /// at the last feature built.
    pub tree_before_rebuild: std::cell::Cell<Option<f32>>,
}

impl PartPane {
    /// Whether the Outliner scrolls to `lit`, the body's row a pick lit: once each time it changes, so the list still
    /// scrolls by hand while it stays lit.
    pub fn reveal(&self, lit: Option<&ObjectName>) -> bool {
        let mut shown = self.outliner_revealed.borrow_mut();
        if shown.as_ref() == lit {
            return false;
        }
        *shown = lit.cloned();
        lit.is_some()
    }

    /// Whether the Features tree scrolls to `editing`, the row of the
    /// sketch open (on a long tree a new sketch's row was
    /// below the fold): once each time a sketch opens, so the tree still
    /// scrolls by hand while it is open.
    pub fn reveal_editing(&self, editing: Option<&str>) -> bool {
        let mut shown = self.tree_revealed.borrow_mut();
        if shown.as_deref() == editing {
            return false;
        }
        *shown = editing.map(str::to_owned);
        editing.is_some()
    }

    pub fn in_edit_box(&self, x: f32, y: f32) -> bool {
        self.typing.is_some()
            && self
                .edit_box
                .get()
                .is_some_and(|b| x >= b[0] && y >= b[1] && x <= b[0] + b[2] && y <= b[1] + b[3])
    }
}

/// One of the part's own materials or finishes that its bodies use,
/// asking before it is deleted. Its view
/// is `file_views::look_delete_question`.
#[derive(Clone, Debug, PartialEq)]
pub struct LookDeleteQuestion {
    pub kind: LookKind,
    /// The entry's id.
    pub name: String,
    /// What it is called.
    pub shown: String,
    /// Each open part with bodies using it, its name and how many, in
    /// tab order.
    pub users: Vec<(String, usize)>,
}

impl LookDeleteQuestion {
    /// "Delete Mild Steel?"
    pub fn title(&self) -> String {
        words::delete_name(&self.shown).to_string()
    }

    /// "Used by 3 bodies in 2 parts: Bracket and Housing. Those bodies
    /// will have no material."
    pub fn sentence(&self) -> String {
        let n: usize = self.users.iter().map(|(_, n)| n).sum();
        let bodies = cad_words::app::n_bodies(n).to_string();
        let parts: Vec<String> = self.users.iter().map(|(p, _)| p.clone()).collect();
        let used = match parts.as_slice() {
            [one] => words::used_by_bodies_in_one(&bodies, &one).to_string(),
            many => words::used_by_bodies_in_count_parts(
                &bodies,
                &many.len(),
                crate::app_state::delete::listed(many),
            )
            .to_string(),
        };
        let those = words::those_bodies(&n).to_string();
        let after = match self.kind {
            LookKind::Material => words::those_will_have_no_material(&those).to_string(),
            LookKind::Finish => words::those_will_go_back_to_raw(&those).to_string(),
        };
        format!("{used} {after}")
    }
}

impl OpenDocument {
    /// The library as it shows: a slider's preview, or the part's (the
    /// app's with the part's own over it).
    pub fn library(&self) -> std::borrow::Cow<'_, Library> {
        match &self.pane.preview {
            Some(p) => std::borrow::Cow::Borrowed(p),
            None => std::borrow::Cow::Borrowed(&self.library),
        }
    }

    /// Sees the app's library `app` with the part's own entries over it; the app's itself, shared, while it has none.
    pub fn take_library(&mut self, app: &Rc<Library>) {
        // those saved to it are shown as its
        let shared = std::mem::take(&mut self.own_in_library);
        self.own_looks.take_all(&shared);
        self.own_in_library = self.own_looks.split_the_librarys(app);
        self.app_library = app.clone();
        self.library = if self.own_looks.is_empty() {
            app.clone()
        } else {
            Rc::new(app.with_own(&self.own_looks))
        };
    }

    /// What it is, as the messages that name it choose by: an assembly's
    /// finishes are its own as a part's are the part's.
    pub fn what(&self) -> &'static str {
        if self.state.assembly.is_some() {
            "assembly"
        } else {
            "part"
        }
    }

    /// Whether `name` is one of the part's own.
    pub fn owns_look(&self, kind: LookKind, name: &str) -> bool {
        self.own_looks.has(kind, name)
    }

    /// The id of the entry `r` refers to in what the part sees, `r` an id or
    /// a name (one from before ids, or typed): what a reference is kept and
    /// sent as; `r` itself where the part sees none.
    pub fn look_id(&self, kind: LookKind, r: &str) -> String {
        self.library()
            .id_of(kind, r)
            .map_or_else(|| r.to_owned(), str::to_owned)
    }

    /// Whether the part's own entry `r` came with an Import's bodies.
    pub fn look_imported(&self, kind: LookKind, r: &str) -> bool {
        self.own_looks
            .id_of(kind, r)
            .is_some_and(|id| self.own_looks.imported(kind, id))
    }

    /// What showed the entry `from`, the selection, the panel and a field
    /// typed in, shows `to` (a library entry the part made its
    /// own, or one reverted to the library's).
    pub fn move_look(&mut self, kind: LookKind, from: &str, to: &str) {
        if from == to {
            return;
        }
        if let Some((k, n)) = self.pane.look_selected.as_mut()
            && *k == kind
            && n == from
        {
            *n = to.to_owned();
            self.pane.look_under = self
                .listed_own(kind, to)
                .then(|| crate::look_tree::OWN.to_owned());
        }
        if let Some(t) = self.pane.typing.as_mut() {
            match &mut t.target {
                PartField::LookName(k, n) | PartField::LookColor(k, n)
                    if *k == kind && n == from =>
                {
                    *n = to.to_owned();
                }
                PartField::Density(n) | PartField::Fill(n, _)
                    if kind == LookKind::Material && n == from =>
                {
                    *n = to.to_owned();
                }
                _ => {}
            }
        }
    }

    /// Whether the entry `id` is listed under "In this part": the part's own,
    /// but for an older copy of one the library has, which is in its place.
    pub fn listed_own(&self, kind: LookKind, id: &str) -> bool {
        self.own_looks.holds(kind, id) && !self.app_library.holds(kind, id)
    }

    /// The entry a script or the Terminal names, as its id: refused where it
    /// gives a name more than one entry the part sees has, as a guess could
    /// give the wrong one (names repeat), but for the part's
    /// copy of a library entry beside that entry, which is the copy. The
    /// app's own menus and panels send ids and never come here.
    pub fn look_typed(&self, kind: LookKind, r: &str) -> Result<String, cad_words::Text> {
        let lib = self.library();
        if lib.holds(kind, r) {
            return Ok(r.to_owned());
        }
        let stood_in = self.app_library.stood_in(kind);
        let named: Vec<String> = lib
            .ids(kind)
            .into_iter()
            .zip(lib.names(kind))
            .filter(|(_, n)| n == r)
            .map(|(id, _)| id)
            // the library's of the name, not the app's it stands in for
            .filter(|id| !stood_in.contains(id))
            .collect();
        match &named[..] {
            [] => return Ok(self.look_id(kind, r)),
            [one] => return Ok(one.clone()),
            _ => {}
        }
        // the part's copy of a library entry and that entry: the copy, which
        // is what the part uses in its place
        let copies: Vec<&String> = named
            .iter()
            .filter(|id| {
                self.own_looks
                    .from_of(kind, id)
                    .is_some_and(|f| named.iter().any(|n| n == f))
            })
            .collect();
        if let [copy] = copies[..]
            && let Some(f) = self.own_looks.from_of(kind, copy)
            && named.iter().all(|n| n == copy || n == f)
        {
            return Ok(copy.clone());
        }
        Err(match kind {
            LookKind::Material => words::materials_share_name(r),
            LookKind::Finish => words::finishes_share_name(r),
        })
    }

    /// What the entry `r` refers to is called, where a user reads it; `r`
    /// itself where the part sees none.
    pub fn look_name(&self, kind: LookKind, r: &str) -> String {
        self.library()
            .name_of(kind, r)
            .map_or_else(|| r.to_owned(), str::to_owned)
    }

    /// The entries of a section the part sees, each its id and the label a
    /// menu gives it: its name, saying it is the part's own, or imported, where the library has one of the same name
    /// (names repeat).
    pub fn look_choices(&self, kind: LookKind) -> Vec<(String, String)> {
        let lib = self.library();
        let hidden = self.stood_in(kind);
        let (ids, names): (Vec<String>, Vec<String>) = (lib.ids(kind).into_iter())
            .zip(lib.names(kind))
            .filter(|(id, _)| !hidden.contains(id))
            .unzip();
        ids.iter()
            .zip(&names)
            .map(|(id, name)| {
                let repeats = names.iter().filter(|n| *n == name).count() > 1;
                let label = if !repeats {
                    name.clone()
                } else if self.own_looks.imported(kind, id) {
                    words::name_imported(name).to_string()
                } else if self.owns_look(kind, id) {
                    words::name_in_this_what(name, self.what()).to_string()
                } else if self.app_library.stood_in(kind).contains(id) {
                    words::name_built_in(name).to_string()
                } else {
                    name.clone()
                };
                (id.clone(), label)
            })
            .collect()
    }

    /// Each way the part's references to the entry `id` may be written: its
    /// id, and its name where that comes to it (a reference from before ids,
    /// or typed in a script), so a change to its users finds them all.
    pub fn look_refs(&self, kind: LookKind, id: &str) -> Vec<String> {
        let lib = self.library();
        let mut out = vec![id.to_owned()];
        if let Some(name) = lib.name_of(kind, id)
            && lib.id_of(kind, name) == Some(id)
        {
            out.push(name.to_owned());
        }
        if let Some(e) = self.own_looks.name_of(kind, id)
            && !out.iter().any(|r| r == e)
            && self.own_looks.id_of(kind, e) == Some(id)
        {
            out.push(e.to_owned());
        }
        out
    }

    pub fn bodies(&self) -> &[Body] {
        self.state
            .part
            .as_ref()
            .map(|p| p.bodies.as_slice())
            .unwrap_or_default()
    }

    pub fn body_by_id(&self, id: &ObjectName) -> Option<&Body> {
        self.bodies().iter().find(|b| &b.id == id)
    }

    pub fn body_by_name(&self, name: &ObjectName) -> Option<&Body> {
        self.bodies().iter().find(|b| &b.name == name)
    }

    /// Shows or hides bodies (by id), the one way for the Outliner's eye,
    /// the menus and H. What is hidden is not left
    /// picked: its faces, edges and vertices leave the selection, and the
    /// body itself where it was selected whole.
    /// What Hide or Show acts on: the object or body
    /// `named`, or else what is selected, as H takes it. A menu's Hide on
    /// several rows asks the same, so its label and the key
    /// never disagree.
    pub(crate) fn hide_targets(&self, named: Option<&str>) -> HideTargets {
        let open = self.session().and_then(|s| s.sketch.clone());
        // Freeform's Curves: a curve or a point of one selected hides that
        // curve by itself, as a body hides, never the Curves whole; the Curves' own row selected hides them all
        let curves = match named {
            None if open.is_none() => self.selected_curves(),
            _ => vec![],
        };
        let curves_whole = self.free_curves().is_some_and(|c| {
            self.selection
                .items
                .iter()
                .any(|i| &i.object == c && i.element.is_none())
        });
        let free_curves = self.free_curves();
        let objects: Vec<ObjectName> = match named {
            Some(name) => vec![ObjectName::from(name)],
            None => self.selection.objects().cloned().collect(),
        }
        .into_iter()
        .filter(|o| self.hides(o) && open.as_ref() != Some(o))
        .filter(|o| named.is_some() || curves_whole || curves.is_empty() || Some(o) != free_curves)
        .collect();
        // Bodies selected whole (their rows in the Outliner, or all their
        // faces) hide as the eye hides them; a named
        // one by its id. A face, edge or vertex picked in the view hides its
        // body, as its right-click menu's Hide Body does.
        let mut bodies: Vec<ObjectName> = match named {
            Some(name) => self
                .bodies()
                .iter()
                .filter(|b| b.id.as_str() == name || b.name.as_str() == name)
                .map(|b| b.id.clone())
                .collect(),
            None if open.is_none() => {
                let picked = self.picked_bodies();
                let rows = self.body_rows_selected();
                self.bodies()
                    .iter()
                    .filter(|b| rows.contains(&b.name) || picked.contains(&b.name))
                    .map(|b| b.id.clone())
                    .collect()
            }
            None => vec![],
        };
        // A feature hides the bodies it made or changed: its row, named or selected
        if open.is_none() {
            let features: Vec<ObjectName> = match named {
                Some(name) => vec![ObjectName::from(name)],
                None => self
                    .selection
                    .items
                    .iter()
                    .filter(|i| i.element.is_none())
                    .map(|i| i.object.clone())
                    .collect(),
            };
            let features: Vec<ObjectName> =
                features.into_iter().filter(|f| !self.hides(f)).collect();
            for id in self.features_bodies(&features) {
                if !bodies.contains(&id) {
                    bodies.push(id);
                }
            }
        }
        HideTargets {
            objects,
            bodies,
            curves,
        }
    }

    /// A hidden body's faces, edges and vertices picked in the view leave
    /// the selection as a tool starts. Hidden things stay
    /// selected so H shows them again, but a tool takes nothing of a body
    /// the view does not show. A hidden body selected whole (its row in
    /// the Outliner selects every face) stays: it was picked on purpose. A
    /// plane, axis or sketch hidden while selected stays too: its row
    /// still shows it selected, and a click on a hidden row selects it.
    /// The selection as it was when anything went, for `execute_at` to put
    /// back if no tool opened.
    pub(crate) fn drop_hidden_picks(&mut self) -> Option<cad_core::Selection> {
        let hidden: HashSet<ObjectName> = self
            .bodies()
            .iter()
            .filter(|b| self.hidden.contains(&body_key(&b.id)))
            .map(|b| b.name.clone())
            .collect();
        if hidden.is_empty() {
            return None;
        }
        // each item's hidden body, if it is of one
        let of: Vec<Option<ObjectName>> = self
            .selection
            .items
            .iter()
            .map(|i| {
                let e = i.element.as_ref()?;
                self.body_of_element(&i.object, e)
                    .filter(|b| hidden.contains(*b))
                    .cloned()
            })
            .collect();
        if of.iter().all(Option::is_none) {
            return None;
        }
        // a hidden body every face of which is selected, as its row selects
        // it: (faces it has, faces selected)
        let mut faces: HashMap<&ObjectName, (usize, usize)> =
            of.iter().flatten().map(|b| (b, (0, 0))).collect();
        for b in self.face_bodies.values() {
            if let Some(n) = faces.get_mut(b) {
                n.0 += 1;
            }
        }
        let mut key = (ObjectName::default(), ElementName::default());
        for (i, b) in self.selection.items.iter().zip(&of) {
            let (Some(b), Some(e)) = (b, &i.element) else {
                continue;
            };
            key.0.clone_from(&i.object);
            key.1.clone_from(e);
            if self.face_bodies.contains_key(&key)
                && let Some(n) = faces.get_mut(b)
            {
                n.1 += 1;
            }
        }
        let whole: HashSet<ObjectName> = faces
            .into_iter()
            .filter(|(_, (all, picked))| *all > 0 && picked >= all)
            .map(|(b, _)| b.clone())
            .collect();
        let gone: Vec<bool> = of
            .iter()
            .map(|b| b.as_ref().is_some_and(|b| !whole.contains(b)))
            .collect();
        if !gone.contains(&true) {
            return None;
        }
        let before = self.selection.clone();
        let mut gone = gone.into_iter();
        self.selection
            .items
            .retain(|_| !gone.next().unwrap_or(false));
        Some(before)
    }

    /// The bodies a feature of the part's timeline goes with, by their
    /// lasting ids, for Hide and Show on its row:
    /// those it made (its own name or its name and a number, and those its
    /// row lists), the bodies it was the last to change, and every body
    /// with a face it made, so a Fillet's row hides the body it rounded.
    /// None for a row that is not a feature, or one that is suppressed or
    /// after the rollback bar, which has no shape now. Hidden bodies keep
    /// their faces here, so its row shows them again.
    pub fn feature_bodies(&self, feature: &ObjectName) -> Vec<ObjectName> {
        self.features_bodies(std::slice::from_ref(feature))
    }

    /// [`Self::feature_bodies`] for several features' rows at once, in one
    /// pass over the part's faces whatever their number, so H on many
    /// features of a big part answers at once.
    pub fn features_bodies(&self, features: &[ObjectName]) -> Vec<ObjectName> {
        let Some(part) = self.state.part.as_ref() else {
            return vec![];
        };
        let wanted: BTreeSet<&ObjectName> = features.iter().collect();
        let found: Vec<_> = part
            .features
            .iter()
            .filter(|f| wanted.contains(&f.name))
            .collect();
        if found.is_empty() {
            return vec![];
        }
        let names: BTreeSet<&ObjectName> = found.iter().map(|f| &f.name).collect();
        let made = |id: &ObjectName| {
            found.iter().any(|f| {
                id == &f.name
                    || id
                        .as_str()
                        .strip_prefix(f.name.as_str())
                        .is_some_and(|rest| rest.starts_with('#'))
                    || f.bodies.iter().any(|b| &b.id == id)
            })
        };
        let faced: BTreeSet<&ObjectName> = self
            .face_makers
            .iter()
            .filter(|(_, maker)| names.contains(maker))
            .filter_map(|(face, _)| self.face_bodies.get(face))
            .collect();
        self.bodies()
            .iter()
            .filter(|b| made(&b.id) || names.contains(&b.name) || faced.contains(&b.name))
            .map(|b| b.id.clone())
            .collect()
    }

    /// How many things are selected, as a person counts them:
    /// each row (a feature, plane, sketch, axis, point, body, group or
    /// component) and each face, edge or vertex not of a body selected
    /// whole; a body is selected as its faces, and counts once. A menu
    /// opened on one of more than one offers only what acts on them all.
    /// Asked when a menu opens, never per frame.
    pub fn selected_count(&self) -> usize {
        if let Some(a) = self.state.assembly.as_ref() {
            let inner = self.assembly.as_ref().map_or(0, |v| v.inner_picks.len());
            let mut objects: Vec<&ObjectName> = Vec::new();
            for i in &self.selection.items {
                let row = a.component(&i.object).is_some()
                    || a.mate(&i.object).is_some()
                    || a.patterns.iter().any(|p| p.name == i.object);
                if row && !objects.contains(&&i.object) {
                    objects.push(&i.object);
                }
            }
            return objects.len() + inner;
        }
        let bodies = self.body_rows_selected();
        let whole = |o: &ObjectName| {
            bodies.contains(o)
                || self
                    .bodies()
                    .iter()
                    .any(|b| &b.id == o && bodies.contains(&b.name))
        };
        let mut n = bodies.len() + self.groups_selected().len();
        for i in &self.selection.items {
            let of_body = match &i.element {
                None => whole(&i.object),
                Some(e) => self
                    .body_of_face(&i.object, e)
                    .is_some_and(|b| bodies.contains(b)),
            };
            n += usize::from(!of_body);
        }
        n
    }

    /// Whether Hide or Show on `t` shows: only when every one of them is
    /// hidden already (`rows::shows`), so H goes both ways.
    pub(crate) fn hide_shows(&self, t: &HideTargets) -> bool {
        cad_core::rows::shows(
            t.objects
                .iter()
                .map(|o| !self.visible(o))
                .chain(t.bodies.iter().map(|b| self.hidden.contains(&body_key(b))))
                .chain(t.curves.iter().map(|g| self.curve_hidden(*g))),
        )
    }

    pub fn set_bodies_visible(&mut self, ids: &[ObjectName], show: bool) {
        for id in ids {
            let key = body_key(id);
            if show {
                self.hidden.remove(&key);
            } else {
                self.hidden.insert(key);
            }
        }
        // A body hidden stays selected, its faces, edges and vertices as
        // they were picked, so H shows it again; the view draws nothing of it, lit or not.
    }

    /// Why `object` cannot be named `label`: another feature, sketch or
    /// engine object of the part has it (FreeCAD's labels are one each;
    /// it would rename it Base001 without a word).
    pub fn name_taken(&self, object: &ObjectName, label: &str) -> Option<cad_words::Text> {
        let other = self
            .state
            .objects
            .values()
            .find(|o| &o.name != object && o.label == label)?;
        Some(if other.kind.is_sketch() {
            words::a_sketch_named_label_already_exists(&label)
        } else if other.feature.as_ref() == Some(&other.name) {
            words::a_feature_named_label_already_exists(&label)
        } else {
            words::the_name_label_is_in_use(&label)
        })
    }

    /// What shows by Hide and Show now, to undo.
    pub fn shown_now(&self) -> Shown {
        Shown {
            hidden: self.hidden.clone(),
            shown: self.shown.clone(),
            planes: self.planes,
            rects: self.plane_rects.clone(),
            state: self.showing,
        }
    }

    /// Puts back what showed: Undo or Redo of a Hide or Show. What is
    /// hidden again stays selected, as after Hide.
    pub fn set_shown(&mut self, to: &Shown) {
        // the Curves' editor hears which curves hide (`sync_hidden_curves`)
        // after the command, as after Hide
        let newly: Vec<ObjectName> = to.hidden.difference(&self.hidden).cloned().collect();
        let back: Vec<ObjectName> = self.hidden.difference(&to.hidden).cloned().collect();
        self.hidden = to.hidden.clone();
        self.shown = to.shown.clone();
        self.planes = to.planes;
        self.plane_rects = to.rects.clone();
        self.showing = to.state;
        // hidden again, selected still but gone from the view
        self.selection.hid(&newly);
        self.selection.unhid(&back);
    }

    /// The bodies the selection is about: those with a picked face, edge
    /// or vertex, in the part's order. What Apply puts a material on.
    pub fn selected_bodies(&self) -> Vec<&Body> {
        let names = self.picked_bodies();
        self.bodies()
            .iter()
            .filter(|b| names.contains(&b.name))
            .collect()
    }

    /// The bodies the selection is, whole: their rows
    /// selected in the Outliner, all of each one's faces picked (or the
    /// body itself, where the view shows none of them) and nothing else.
    /// The properties pane shows their properties. In the mock, whose
    /// bodies are selected as objects, a feature named as its body is the
    /// feature unless the Outliner shows.
    pub fn selected_whole_bodies(&self) -> Vec<&Body> {
        let rows = self.body_rows_selected();
        if rows.is_empty() {
            return vec![];
        }
        let outliner = self.left_tab == crate::feature_tree::PartTab::Outliner;
        let whole = self.selection.items.iter().all(|i| match &i.element {
            Some(e) => self
                .body_of_element(&i.object, e)
                .is_some_and(|b| rows.contains(b)),
            None => {
                (outliner || !self.state.objects.contains_key(&i.object))
                    && self
                        .bodies()
                        .iter()
                        .any(|b| rows.contains(&b.name) && (i.object == b.name || i.object == b.id))
            }
        });
        if !whole {
            return vec![];
        }
        self.bodies()
            .iter()
            .filter(|b| rows.contains(&b.name))
            .collect()
    }

    /// Bodies that use a material or finish (what Delete asks about), `r`
    /// its id or a name.
    pub fn users_of(&self, kind: LookKind, r: &str) -> Vec<&Body> {
        let lib = self.library();
        let uses = |m: Option<&str>| m.is_some_and(|m| lib.same(kind, m, r));
        self.bodies()
            .iter()
            .filter(|b| match kind {
                LookKind::Material => uses(b.material.as_deref()),
                LookKind::Finish => uses(self.finish_of(b)),
            })
            .collect()
    }

    pub fn begin_typing(&mut self, target: PartField, text: String) {
        let number = self.takes_number(&target);
        self.begin_typing_as(target, text, number);
    }

    /// Whether `target` takes a number or an expression, typed and drawn with
    /// the language's decimal mark. An argument's is its
    /// script's to say: [`Self::begin_typing_as`].
    fn takes_number(&self, target: &PartField) -> bool {
        use PartField as F;
        match target {
            F::Density(_)
            | F::Fill(..)
            | F::SectionOffset
            | F::SectionTilt(_)
            | F::DraftAngle
            | F::BodyMass { .. }
            | F::BodyCentre { .. }
            | F::BendValue { .. }
            | F::SheetValue { .. }
            | F::TableCell { .. }
            | F::SheetLimit(_)
            | F::ExplodeDistance
            | F::InterferenceNear
            | F::VariableValue(_)
            | F::NewVariable(Some(_))
            | F::ConfigurationValue { .. } => true,
            F::PropertyValue(key) | F::ConfigurationProperty { property: key, .. } => {
                self.properties().iter().any(|p| {
                    p.property.key == *key
                        && matches!(p.property.kind, cad_core::properties::Kind::Number { .. })
                })
            }
            F::BodyName(_)
            | F::StateName(_)
            | F::GroupName(_)
            | F::FolderName(_)
            | F::TemplateName(_)
            | F::FeatureName(_)
            | F::LookName(..)
            | F::CategoryName(_)
            | F::LookSearch
            | F::LookColor(..)
            | F::SectionName(_)
            | F::TableName { .. }
            | F::TableSource { .. }
            | F::SubAssemblyName
            | F::ExplodedName(_)
            | F::ExplodeName
            | F::VariableName(_)
            | F::VariableComment(_)
            | F::NewVariable(None)
            | F::ConfigurationName(_)
            | F::NewConfiguration
            | F::ConfigurationSearch
            | F::PropertyName(_)
            | F::Argument(_)
            | F::ComponentArgument(..)
            | F::ImportArgument(_)
            | F::PropertyUnit(_)
            | F::PropertyChoices(_)
            | F::NewProperty
            | F::BodyRule(_)
            | F::ConfigurationBody { .. } => false,
        }
    }

    /// [`Self::begin_typing`], `number` saying whether it takes one.
    pub fn begin_typing_as(&mut self, target: PartField, text: String, number: bool) {
        let select = target.selects_on_entry();
        self.pane.edit_box.set(None);
        self.pane.name_error = None;
        self.pane.argument_error = None;
        self.pane.typing = Some(PartEdit {
            target,
            original: text.clone(),
            buf: match number {
                true => TextField::number(text, select),
                false => TextField::new(text, select),
            },
        });
    }
}

/// An edit's undo step.
/// Each way `refs` a user may name an entry by, named `to` instead: a
/// `part.library_step`'s renames.
fn repoint(kind: LookKind, refs: Vec<String>, to: &str) -> Vec<LibraryRename> {
    refs.into_iter()
        .filter(|from| from != to)
        .map(|from| LibraryRename {
            kind,
            from,
            to: Some(to.to_owned()),
        })
        .collect()
}

/// What `look.define` calls a wood's settings, and [`set_prop`] does.
const WOOD_SAID: [(&str, &str); 7] = [
    ("wood", "wood"),
    ("rings", "wood_rings"),
    ("contrast", "wood_contrast"),
    ("waves", "wood_waves"),
    ("pores", "wood_pores"),
    ("boards", "wood_boards"),
    ("plies", "wood_plies"),
];

/// What of a wood's grain is set, after `wood_`: mm, or 0 to 1.
fn is_wood_prop(prop: &str) -> bool {
    matches!(
        prop,
        "rings" | "contrast" | "waves" | "pores" | "boards" | "plies"
    )
}

/// The property `prop` of the entry `name` of `lib` set to `value`, as
/// [`AppState::look_set`] takes them, or a text as it is typed; its versions
/// follow it. `base`: what the material it is a version of is called.
pub(crate) fn set_prop(
    lib: &mut Library,
    kind: LookKind,
    name: &str,
    base: &str,
    prop: &str,
    value: &Value,
    units: cad_core::units::Units,
) -> Result<(), cad_words::Text> {
    let was = lib
        .material(name)
        .filter(|_| kind == LookKind::Material)
        .cloned();
    match prop {
        "color" => {
            let c = value
                .as_str()
                .and_then(Rgb::parse)
                .ok_or(cad_words::Text::from(words::A_COLOUR_IS_RRGGBB))?;
            lib.look_mut(kind, name)
                .ok_or(cad_words::Text::from(words::NO_SUCH_ENTRY))?
                .color = c;
        }
        "metallic" => {
            let on = value
                .as_bool()
                .ok_or(cad_words::Text::from(words::METAL_IS_ON_OR_OFF))?;
            lib.look_mut(kind, name)
                .ok_or(cad_words::Text::from(words::NO_SUCH_ENTRY))?
                .metallic = if on { 1.0 } else { 0.0 };
        }
        "roughness" => {
            let r = value
                .as_f64()
                .ok_or(cad_words::Text::from(words::ROUGHNESS_IS_0_TO_1))?;
            lib.look_mut(kind, name)
                .ok_or(cad_words::Text::from(words::NO_SUCH_ENTRY))?
                .roughness = (r as f32).clamp(0.0, 1.0);
        }
        "clear" => {
            let v = value
                .as_f64()
                .ok_or(cad_words::Text::from(words::CLARITY_IS_0_OPAQUE_TO_1))?;
            lib.look_mut(kind, name)
                .ok_or(cad_words::Text::from(words::NO_SUCH_ENTRY))?
                .clear = (v as f32).clamp(0.0, 1.0);
        }
        "coat" => {
            let v = value
                .as_f64()
                .ok_or(cad_words::Text::from(words::CLEARCOAT_IS_0_NONE_TO_1))?;
            lib.look_mut(kind, name)
                .ok_or(cad_words::Text::from(words::NO_SUCH_ENTRY))?
                .coat = (v as f32).clamp(0.0, 1.0);
        }
        // a grain, on or off, and how it is
        "wood" => {
            let on = value
                .as_bool()
                .ok_or(cad_words::Text::from(words::WOOD_GRAIN_IS_ON_OR_OFF))?;
            let look = lib
                .look_mut(kind, name)
                .ok_or(cad_words::Text::from(words::NO_SUCH_ENTRY))?;
            look.wood = on.then(|| look.wood.unwrap_or_default());
        }
        _ if prop.strip_prefix("wood_").is_some_and(is_wood_prop) => {
            let v = value
                .as_f64()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or(cad_words::Text::from(words::NO_SUCH_ENTRY))? as f32;
            let w = lib
                .look_mut(kind, name)
                .ok_or(cad_words::Text::from(words::NO_SUCH_ENTRY))?
                .wood
                .get_or_insert_default();
            match &prop["wood_".len()..] {
                "rings" => w.rings = v.clamp(0.5, 50.0),
                "contrast" => w.contrast = v.min(1.0),
                "waves" => w.waves = v.min(1.0),
                "pores" => w.pores = v.min(1.0),
                // boards side by side, or layers: one or the other
                "boards" => (w.boards, w.plies) = (v.min(2000.0), 0.0),
                _ => (w.boards, w.plies) = (0.0, v.min(20.0)),
            }
        }
        "density" if kind == LookKind::Material => {
            let v = value
                .as_f64()
                .or_else(|| {
                    value.as_str().and_then(|t| {
                        units
                            .read(t, cad_core::units::Quantity::Density, &NoScope)
                            .ok()
                    })
                })
                .filter(|v| *v > 0.0)
                .ok_or_else(|| {
                    words::a_density_is_a_number_of(
                        &units.suffix(cad_core::units::Quantity::Density),
                    )
                })?;
            lib.materials
                .iter_mut()
                .find(|m| m.id == name)
                .ok_or(cad_words::Text::from(words::NO_SUCH_MATERIAL))?
                .density = v;
        }
        _ if kind == LookKind::Material && fill_prop(prop).is_some() => {
            let fill = was
                .as_ref()
                .and_then(|m| m.fill)
                .ok_or(cad_words::Text::from(words::THIS_MATERIAL_IS_SOLID))?;
            let v = value
                .as_f64()
                .or_else(|| value.as_str().map(|t| fill_typed(prop, t, units)))
                .unwrap_or(f64::NAN);
            lib.set_fill(name, base, fill_with(fill, prop, v, units)?);
        }
        other => return Err(words::no_property_other(&other)),
    }
    // what it was before it changed, its versions follow
    if let Some(was) = &was {
        lib.versions_follow(name, was);
    }
    Ok(())
}

fn edit_step(kind: LookKind) -> cad_words::Msg {
    match kind {
        LookKind::Material => words::EDIT_MATERIAL,
        LookKind::Finish => words::EDIT_FINISH,
    }
}

/// Why an entry of the library is not renamed or deleted in a part.
fn library_not_here(name: &str) -> cad_words::Text {
    words::name_is_the_librarys_which_is(&name)
}

fn kind_arg(args: &Value) -> Result<LookKind, cad_words::Text> {
    args.get("kind")
        .and_then(Value::as_str)
        .and_then(LookKind::parse)
        .ok_or_else(|| words::WHICH_SECTION_MATERIAL_OR_FINISH.into())
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

/// A version's numbers, as `look.set` names them.
const FILL_PROPS: [&str; 7] = ["walls", "line", "top", "bottom", "layer", "infill", "share"];

/// The same numbers as a program says them (`look.define`, the Terminal's
/// `material.make`), each with what `look.set` calls it.
pub(crate) const FILL_SAID: [(&str, &str); 7] = [
    ("walls", "walls"),
    ("line_width", "line"),
    ("top_layers", "top"),
    ("bottom_layers", "bottom"),
    ("layer_height", "layer"),
    ("infill", "infill"),
    ("fill_share", "share"),
];

fn fill_prop(prop: &str) -> Option<&'static str> {
    FILL_PROPS.into_iter().find(|p| *p == prop)
}

/// A version's number as its field opens on it: lengths in the part's units,
/// shares as percentages. None: this one has no such number.
pub(crate) fn fill_text(
    fill: &cad_core::mass::Fill,
    prop: &str,
    units: cad_core::units::Units,
) -> Option<String> {
    use cad_core::mass::Fill;
    use cad_core::materials::percent;
    let length = |v: f64| {
        let shown = units.number(v, cad_core::units::Quantity::Length);
        shown.kept().to_owned()
    };
    Some(match (fill, prop) {
        (Fill::Printed(p), "walls") => p.walls.to_string(),
        (Fill::Printed(p), "line") => length(p.line),
        (Fill::Printed(p), "top") => p.top.to_string(),
        (Fill::Printed(p), "bottom") => p.bottom.to_string(),
        (Fill::Printed(p), "layer") => length(p.layer),
        (Fill::Printed(p), "infill") => percent(p.infill).kept().to_owned(),
        (Fill::Share { share }, "share") => percent(*share).kept().to_owned(),
        _ => return None,
    })
}

/// A version's number as typed, in mm, a count or a percentage; not a number
/// where it is none.
fn fill_typed(prop: &str, text: &str, units: cad_core::units::Units) -> f64 {
    let bare = text.trim().trim_end_matches('%').trim_end();
    match prop {
        "line" | "layer" => units
            .read(bare, cad_core::units::Quantity::Length, &NoScope)
            .unwrap_or(f64::NAN),
        _ => plain_number(bare).unwrap_or(f64::NAN),
    }
}

/// `fill` with its number `prop` changed to `v` (mm, a count, a percentage),
/// refused where no print or foam could be so.
fn fill_with(
    mut fill: cad_core::mass::Fill,
    prop: &str,
    v: f64,
    units: cad_core::units::Units,
) -> Result<cad_core::mass::Fill, cad_words::Text> {
    use cad_core::mass::Fill;
    let count = |least: u32, most: u32| {
        (v.fract() == 0.0 && (f64::from(least)..=f64::from(most)).contains(&v))
            .then_some(v as u32)
            .ok_or_else(|| words::type_a_whole_number_up_to(&least, &most))
    };
    let length = |least: f64, most: f64| {
        let show = |v: f64| units.show(v, cad_core::units::Quantity::Length);
        (least..=most)
            .contains(&v)
            .then_some(v)
            .ok_or_else(|| words::type_a_length_up_to(show(least), show(most)))
    };
    let share = |least: f64| {
        (least..=100.0)
            .contains(&v)
            .then_some(v / 100.0)
            .ok_or_else(|| words::type_a_percentage(&least.to_string()))
    };
    match (&mut fill, prop) {
        (Fill::Printed(p), "walls") => p.walls = count(1, 100)?,
        // a line lower than it is wide, or lines would not lie side by side
        (Fill::Printed(p), "line") => p.line = length(p.layer, 10.0)?,
        (Fill::Printed(p), "layer") => p.layer = length(0.01, p.line)?,
        (Fill::Printed(p), "top") => p.top = count(0, 1000)?,
        (Fill::Printed(p), "bottom") => p.bottom = count(0, 1000)?,
        (Fill::Printed(p), "infill") => p.infill = share(0.0)?,
        (Fill::Share { share: s }, "share") => *s = share(0.1)?,
        _ => return Err(words::no_property_other(&prop)),
    }
    Ok(fill)
}

/// A number as typed into a mass or a density (`cad_core::units`,
/// which reads every value).
pub use cad_core::units::plain_number;

impl AppState {
    /// The part pane's commands; `None` for anything else.
    pub(crate) fn part_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            "part.rename" => self.part_rename(args),
            // a face's own finish taken off, by its lasting id; Re-attach of a
            // lost one, waiting for a face
            "look.remove_face_finish" => {
                let Some(face) = str_arg(args, "face").map(str::to_owned) else {
                    return Some(Err(words::WHICH_FACE.into()));
                };
                Some(self.remove_face_finish(face))?
            }
            "look.reattach" => {
                let Some(face) = str_arg(args, "face").map(str::to_owned) else {
                    return Some(Err(words::WHICH_FACE.into()));
                };
                let d = self.active_mut()?;
                let Some(finish) = d.state_showing().face_finish(&face).map(str::to_owned) else {
                    return Some(Err(words::THAT_FACE_FINISH_IS_GONE.into()));
                };
                d.selection.clear();
                d.pane.part_picked = false;
                d.pane.applying = Some((LookKind::Finish, Some(finish)));
                d.pane.apply_level = crate::app_state::face_finishes::ApplyLevel::Face;
                d.pane.reattach = Some(face);
                Ok(())
            }
            // what a click takes while Apply waits
            "look.apply_level" => {
                let level = str_arg(args, "level")
                    .and_then(crate::app_state::face_finishes::ApplyLevel::from_arg);
                let Some(level) = level else {
                    return Some(Err(words::A_LEVEL_IS_FACE_BODY_OR.into()));
                };
                self.active_mut()?.pane.apply_level = level;
                Ok(())
            }
            // the part's row: the part picked, or, while
            // Apply waits for clicks, the part given the look
            "part.select" => {
                let d = self.active_mut()?;
                if let Some((kind, name)) = d.pane.applying.clone() {
                    return Some(self.look_apply(&json!({
                        "kind": kind.arg(), "name": name, "part": true,
                    })));
                }
                d.selection.clear();
                d.pane.part_picked = true;
                d.row_picked = None;
                Ok(())
            }
            // Applying: a click on a body (in the view or the Outliner)
            // gives it the look; the selection stays as it was
            "selection.set" | "selection.body"
                if self.active().is_some_and(|d| d.pane.applying.is_some()) =>
            {
                let d = self.active()?;
                let (kind, name) = d.pane.applying.clone()?;
                // what the prompt says a click takes
                use crate::app_state::face_finishes::{ApplyLevel, FinishTarget};
                let level = d.pane.apply_level.for_kind(kind);
                // an assembly's (prkn.3): a face of a component, its body, or
                // the component; nothing else is taken
                if let Some(a) = d.state.assembly.as_ref() {
                    let Some(c) = str_arg(args, "object")
                        .map(ObjectName::from)
                        .filter(|c| a.component(c).is_some())
                    else {
                        return Some(Ok(()));
                    };
                    let element = str_arg(args, "element")
                        .map(|e| cad_core::ids::ElementName(e.to_owned()))
                        .map(|e| match level {
                            // an edge or a corner of a component of one body
                            ApplyLevel::Body => {
                                crate::app_state::face_finishes::only_bodys_face(d, &c).unwrap_or(e)
                            }
                            _ => e,
                        });
                    let face = element.filter(|e| {
                        matches!(e.parse(), Some((cad_core::ids::ElementKind::Face, _)))
                    });
                    let target = match (level, face) {
                        (ApplyLevel::Part, _) => None,
                        (ApplyLevel::Face, Some(e)) => {
                            Some(FinishTarget::ComponentFaces(c.clone(), vec![e]))
                        }
                        (ApplyLevel::Body, Some(e)) => {
                            let bodies = crate::app_state::face_finishes::faces_bodies(d, &c, &[e]);
                            if bodies.is_empty() {
                                return Some(Ok(()));
                            }
                            Some(FinishTarget::ComponentBodies(c.clone(), bodies))
                        }
                        // a face or body level takes a face clicked
                        (_, None) => return Some(Ok(())),
                    };
                    let r = match target {
                        Some(t) => self.apply_finish_to(t, name),
                        None => self.set_component_finish(
                            &json!({ "component": c.as_str(), "finish": name }),
                        ),
                    };
                    return Some(r.map(|_| {
                        if let Some(d) = self.active_mut() {
                            d.render = true;
                        }
                    }));
                }
                let on_model = str_arg(args, "body").is_some()
                    || str_arg(args, "object").is_some_and(|o| {
                        d.state.part.as_ref().is_some_and(|p| p.name.as_str() == o)
                    });
                if level == ApplyLevel::Part {
                    return Some(if on_model {
                        self.look_apply(&json!({
                            "kind": kind.arg(), "name": name, "part": true,
                        }))
                    } else {
                        Ok(())
                    });
                }
                if level == ApplyLevel::Face
                    && let (Some(object), Some(e)) =
                        (str_arg(args, "object"), str_arg(args, "element"))
                    && d.state
                        .part
                        .as_ref()
                        .is_some_and(|p| p.name.as_str() == object)
                {
                    let face = cad_core::ids::ElementName(e.to_owned());
                    if matches!(face.parse(), Some((cad_core::ids::ElementKind::Face, _))) {
                        return Some(
                            self.apply_finish_to(FinishTarget::Faces(vec![face]), name)
                                .map(|_| {
                                    if let Some(d) = self.active_mut() {
                                        d.render = true;
                                    }
                                }),
                        );
                    }
                }
                let body = match (str_arg(args, "body"), str_arg(args, "object")) {
                    (Some(name), _) => d.body_by_name(&ObjectName::from(name)),
                    (None, Some(object)) => str_arg(args, "element").and_then(|e| {
                        // an edge or a corner too: the body it lights
                        let element = cad_core::ids::ElementName(e.to_owned());
                        let name = d.body_of_element(&ObjectName::from(object), &element)?;
                        d.body_by_name(name)
                    }),
                    _ => None,
                }
                .map(|b| b.id.to_string());
                match body {
                    Some(id) => self.look_apply(&json!({
                        "kind": kind.arg(), "name": name, "bodies": [id],
                    })),
                    // a click on nothing: still applying
                    None => Ok(()),
                }
            }
            // Esc: the looks and environments menus, then the material
            // panel, close first
            "selection.clear"
                if self.active().is_some_and(|d| {
                    d.pane.looks_open
                        || d.pane.environments_open
                        || d.pane.more_open
                        || d.pane.applying.is_some()
                        || (d.pane.look_selected.is_some() && d.selection.is_empty())
                }) =>
            {
                let d = self.active_mut()?;
                if d.pane.looks_open || d.pane.environments_open || d.pane.more_open {
                    d.pane.looks_open = false;
                    d.pane.environments_open = false;
                    d.pane.more_open = false;
                } else if d.pane.applying.is_some() {
                    d.pane.applying = None;
                    d.pane.reattach = None;
                } else {
                    d.pane.look_selected = None;
                }
                Ok(())
            }
            // ⌫ in the Materials tab: the selected material or finish
            "edit.delete"
                if self.active().is_some_and(|d| {
                    d.left_tab == crate::feature_tree::PartTab::Materials
                        && d.pane.look_selected.is_some()
                        && d.selection.is_empty()
                }) =>
            {
                self.look_delete(&Value::Null)
            }
            "part.edit" => self.part_edit(args),
            "look.select" => self.look_select(args),
            "look.section" => {
                let kind = match kind_arg(args) {
                    Ok(k) => k,
                    Err(e) => return Some(Err(e.into())),
                };
                self.looks.section = kind;
                Ok(())
            }
            "look.toggle_category" => {
                let kind = kind_arg(args).unwrap_or(self.looks.section);
                let key = str_arg(args, "category").unwrap_or(crate::look_tree::NONE);
                self.looks.toggle(kind, key);
                Ok(())
            }
            "look.edit_search" => self.look_edit_search(args),
            "look.search" => {
                if let Ok(kind) = kind_arg(args) {
                    self.looks.section = kind;
                }
                let text = str_arg(args, "text").unwrap_or_default().to_owned();
                if let Some(d) = self.active_mut()
                    && d.pane
                        .typing
                        .as_ref()
                        .is_some_and(|t| t.target == PartField::LookSearch)
                {
                    d.pane.typing = None;
                }
                *self.looks.search_mut() = text;
                Ok(())
            }
            "look.new" => self.look_new(args, false),
            "look.duplicate" => self.look_new(args, true),
            "look.save_to_library" => self.look_save(args),
            "look.delete" => self.look_delete(args),
            "look.delete_answer" => self.look_delete_answer(args),
            "look.apply" => self.look_apply(args),
            "look.set" => self.look_set(args),
            "look.define" => self.look_define(args),
            "look.drag_over" => {
                let d = self.active_mut()?;
                d.pane.look_drop = match (kind_arg(args), str_arg(args, "target")) {
                    (Ok(k), Some(t)) => {
                        let at = match str_arg(args, "at") {
                            Some("before") => DropAt::Before,
                            Some("after") => DropAt::After,
                            _ => DropAt::Into,
                        };
                        Some((k, t.to_owned(), at))
                    }
                    _ => None,
                };
                Ok(())
            }
            "look.drop" => self.look_drop(args),
            "look.new_category"
            | "look.rename_category"
            | "look.move_category"
            | "look.delete_category"
            | "look.add_to_category"
            | "look.remove_from_category" => self.look_category(id, args),
            "body.toggle_visible" => {
                let d = self.active_mut()?;
                let id = ObjectName::from(str_arg(args, "body").unwrap_or_default());
                if d.body_by_id(&id).is_none() {
                    return Some(Err(words::NO_SUCH_BODY.into()));
                }
                let before = d.shown_now();
                let show = d.hidden.contains(&body_key(&id));
                let label = d
                    .body_by_id(&id)
                    .map(|b| b.label.clone())
                    .unwrap_or_default();
                d.set_bodies_visible(&[id], show);
                // held on top of the display state showing
                let held = d.state_changes() > 0;
                let state = d.state_showing().name.clone();
                self.keep_shown(before, if show { words::SHOW } else { words::HIDE });
                if held {
                    // the message's choice
                    let how = if show { "shown" } else { "hidden" };
                    self.say_status(
                        words::label_how_for_now_update_state(&how, &label, &state),
                        false,
                    );
                }
                Ok(())
            }
            _ => return None,
        };
        Some(r)
    }

    /// F2, or a row's double-click: the name in its row, selected.
    fn part_rename(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        use crate::feature_tree::PartTab;
        if let (Ok(kind), Some(name)) = (kind_arg(args), str_arg(args, "name")) {
            return self.rename_look(kind, name.to_owned());
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if let Some(body) = str_arg(args, "body") {
            let id = ObjectName::from(body);
            let label = d
                .body_by_id(&id)
                .ok_or(cad_words::Text::from(words::NO_SUCH_BODY))?
                .label
                .clone();
            d.left_tab = PartTab::Outliner;
            d.begin_typing(PartField::BodyName(id), label);
            return Ok(());
        }
        if let Some(f) = str_arg(args, "feature") {
            let name = ObjectName::from(f);
            if !d.state.objects.contains_key(&name) {
                return Err(words::there_is_no_object_named_name(&name));
            }
            let label = d.label_of(&name);
            d.left_tab = PartTab::Features;
            d.begin_typing(PartField::FeatureName(name), label);
            return Ok(());
        }
        if let Some(id) = str_arg(args, "category") {
            let c = d
                .library()
                .category(id)
                .cloned()
                .ok_or_else(|| words::no_category_id(&id))?;
            d.left_tab = PartTab::Materials;
            let name = c.shown_name().to_owned();
            d.begin_typing(PartField::CategoryName(c.id.clone()), name);
            self.looks.section = c.kind;
            self.looks.search_mut().clear();
            return Ok(());
        }
        // a template's row clicked
        if let Some(uid) = d.template_selected().map(str::to_owned)
            && matches!(d.left_tab, PartTab::Features)
        {
            let name = d.part_template(&uid).map(|t| t.name.clone());
            d.begin_typing(PartField::TemplateName(uid), name.unwrap_or_default());
            return Ok(());
        }
        // a folder's row clicked: its name, in its row
        if let Some(id) = d.folder_selected()
            && matches!(d.left_tab, PartTab::Features)
        {
            let name = d
                .folders
                .get(id)
                .map(|f| f.name.clone())
                .unwrap_or_default();
            d.begin_typing(PartField::FolderName(id), name);
            return Ok(());
        }
        // a group's row clicked: its name, in its row
        if let Some(id) = d.group_selected()
            && matches!(d.left_tab, PartTab::Features | PartTab::Outliner)
        {
            let name = d.groups.get(id).map(|g| g.name.clone()).unwrap_or_default();
            d.begin_typing(PartField::GroupName(id), name);
            return Ok(());
        }
        // what is selected, in the tab showing
        match d.left_tab {
            PartTab::Variables => {
                let name = d
                    .pane
                    .variable_selected
                    .clone()
                    .ok_or(cad_words::Text::from(words::SELECT_A_VARIABLE_TO_RENAME))?;
                if let Some(why) = crate::part_variables::variables_wait(d) {
                    return Err(why.into());
                }
                d.begin_typing(PartField::VariableName(name.clone()), name);
                Ok(())
            }
            PartTab::Materials => {
                let (kind, name) = d
                    .pane
                    .look_selected
                    .clone()
                    .ok_or(cad_words::Text::from(words::SELECT_A_MATERIAL_OR_FINISH_TO))?;
                self.rename_look(kind, name)
            }
            tab => {
                let bodies: Vec<ObjectName> =
                    d.selected_bodies().iter().map(|b| b.id.clone()).collect();
                let objects: Vec<ObjectName> = d
                    .selection
                    .items
                    .iter()
                    .filter(|i| i.element.is_none())
                    .map(|i| i.object.clone())
                    .collect();
                match (tab, bodies.as_slice(), objects.as_slice()) {
                    (_, [], [one]) => {
                        let label = d.label_of(one);
                        d.left_tab = PartTab::Features;
                        d.begin_typing(PartField::FeatureName(one.clone()), label);
                        Ok(())
                    }
                    (_, [one], []) => {
                        let label = d
                            .body_by_id(one)
                            .map(|b| b.label.clone())
                            .unwrap_or_default();
                        d.left_tab = PartTab::Outliner;
                        d.begin_typing(PartField::BodyName(one.clone()), label);
                        Ok(())
                    }
                    (_, [], []) => Err(words::SELECT_SOMETHING_TO_RENAME.into()),
                    _ => Err(words::SELECT_ONE_THING_TO_RENAME.into()),
                }
            }
        }
    }

    fn rename_look(&mut self, kind: LookKind, name: String) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let (name, shown) = (d.look_typed(kind, &name)?, d.look_name(kind, &name));
        // the library's are renamed in the library, not here
        if !d.owns_look(kind, &name) {
            return Err(library_not_here(&shown));
        }
        d.left_tab = crate::feature_tree::PartTab::Materials;
        d.begin_typing(PartField::LookName(kind, name), shown);
        Ok(())
    }

    /// The Materials tab's search, or the Finishes': typing goes on from what
    /// is there. A command of its own, as it changes nothing of the part.
    fn look_edit_search(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        // the panel's own search, Materials' or Finishes'
        if let Ok(kind) = kind_arg(args) {
            if self.looks.section != kind {
                self.commit_part_typing();
            }
            self.looks.section = kind;
        }
        let text = self.looks.search_mut().clone();
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.pane.typing.as_ref().map(|t| &t.target) != Some(&PartField::LookSearch) {
            self.commit_part_typing();
            let d = self
                .active_mut()
                .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
            d.begin_typing(PartField::LookSearch, text);
        }
        Ok(())
    }

    /// A click into a panel field: typing starts there.
    fn part_edit(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let (kind, name) = match (kind_arg(args), str_arg(args, "name")) {
            (Ok(k), Some(n)) => (k, d.look_typed(k, n)?),
            _ => return Err(words::WHICH_MATERIAL.into()),
        };
        let lib = d.library().into_owned();
        let (field, text) = match str_arg(args, "field") {
            Some("look_color") => (
                PartField::LookColor(kind, name.clone()),
                lib.look_of(kind, &name)
                    .map(|l| l.color.hex())
                    .unwrap_or_default(),
            ),
            Some("density") => (
                PartField::Density(name.clone()),
                lib.material(&name)
                    .map(|m| d.units.field(m.density, cad_core::units::Quantity::Density))
                    .unwrap_or_default(),
            ),
            Some("look_name") => return self.rename_look(kind, name),
            Some(prop) if fill_prop(prop).is_some() => {
                let prop = fill_prop(prop).expect("checked in the guard");
                let text = lib
                    .material(&name)
                    .and_then(|m| fill_text(m.fill.as_ref()?, prop, d.units))
                    .unwrap_or_default();
                (PartField::Fill(name.clone(), prop), text)
            }
            other => return Err(words::no_field_other(&format!("{other:?}"))),
        };
        if d.pane.typing.as_ref().is_some_and(|t| t.target != field) {
            self.commit_part_typing();
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.begin_typing(field, text);
        Ok(())
    }

    /// New or ⌘D (copying the selected, the library's or the part's): one
    /// of the part's own, selected, its name ready to
    /// type in its row.
    fn look_new(&mut self, args: &Value, duplicate: bool) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let selected = d.pane.look_selected.clone();
        let kind = match (kind_arg(args), &selected) {
            (Ok(k), _) => k,
            (Err(_), Some((k, _))) if duplicate => *k,
            (Err(_), _) => self.looks.section,
        };
        let base = selected
            .filter(|s| s.0 == kind)
            .map(|s| s.1)
            .filter(|_| duplicate);
        if duplicate && base.is_none() {
            return Err(words::SELECT_A_MATERIAL_OR_FINISH_TO_2.into());
        }
        // named free of all the part sees, made as the library makes one
        let mut sees = d.library.as_ref().clone();
        let made = sees.add(kind, base.as_deref());
        // by its id, the last of its section (`add` puts it at the end)
        let name = sees.ids(kind).pop().unwrap_or_else(|| made.clone());
        let mut own = d.own_looks.clone();
        own.take_copy(&sees, kind, &name);
        let step = match (duplicate, kind) {
            (true, _) => words::DUPLICATE,
            (false, LookKind::Material) => words::NEW_MATERIAL,
            (false, LookKind::Finish) => words::NEW_FINISH,
        };
        self.keep_own(own, step, vec![])?;
        self.show_look(kind, &name);
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.begin_typing(PartField::LookName(kind, name), made);
        Ok(())
    }

    /// `look.select`: the entry (`name`; none closes its panel), picked in
    /// its row under `under` (a category's id, `none`, or the part's own
    /// list), or from elsewhere: then the tree opens to show it. A
    /// library row of a name the part has its own of picks the part's: in the part, the name is that one.
    fn look_select(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        // one floating panel at a time: an evaluation's closes
        d.evaluate.panel = None;
        let pick = match (kind_arg(args), str_arg(args, "name")) {
            (Ok(k), Some(n)) if d.library().has(k, n) => Some((k, d.look_typed(k, n)?)),
            _ => None,
        };
        match pick {
            Some((kind, name)) => {
                let under = str_arg(args, "under").map(str::to_owned);
                if under.is_some() {
                    let d = self
                        .active_mut()
                        .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
                    let under = match d.listed_own(kind, &name) {
                        true => Some(crate::look_tree::OWN.to_owned()),
                        false => under,
                    };
                    d.pane.look_selected = Some((kind, name));
                    d.pane.look_under = under;
                    self.looks.section = kind;
                } else {
                    self.show_look(kind, &name);
                }
            }
            None => {
                d.pane.look_selected = None;
                d.pane.look_under = None;
            }
        }
        Ok(())
    }

    /// Selects the material or finish the panel's search found that is nearest
    /// what was typed.
    fn look_first_found(&mut self) {
        let kind = self.looks.section;
        let query = self.looks.search(kind).to_owned();
        let Some(d) = self.active().filter(|_| !query.trim().is_empty()) else {
            return;
        };
        let rows = crate::look_tree::sections(
            &self.library,
            &d.library(),
            &d.own_looks,
            kind,
            &d.stood_in(kind),
            &self.looks.open,
            &query,
        );
        let found = rows.into_iter().filter_map(|r| match r.kind {
            crate::look_tree::RowKind::Entry { id, name, under } => {
                Some((crate::look_tree::nearness(&name, &query), id, under))
            }
            _ => None,
        });
        if let Some((_, id, under)) = found.min_by_key(|(near, ..)| *near) {
            let args = json!({ "kind": kind.arg(), "name": id, "under": under });
            self.run("look.select", args);
        }
    }

    /// Selects an entry and shows it: its section, the Materials tab, the
    /// part's own row, or the library's categories it is in open (or "Not
    /// in a category"), the search cleared if it hides it.
    pub(crate) fn show_look(&mut self, kind: LookKind, name: &str) {
        let app = self.library.clone();
        let Some(d) = self.active_mut() else {
            return;
        };
        d.left_tab = crate::feature_tree::PartTab::Materials;
        d.pane.look_selected = Some((kind, name.to_owned()));
        let own = d.listed_own(kind, name);
        d.pane.look_under = own.then(|| crate::look_tree::OWN.to_owned());
        self.looks.section = kind;
        self.looks.to_show.set(true);
        if !own && app.has(kind, name) {
            self.looks.reveal(&app, kind, name);
        }
        let shown = self
            .active()
            .map(|d| d.look_name(kind, name))
            .unwrap_or_default();
        let q = self.looks.search(kind).trim().to_lowercase();
        if !q.is_empty() && !shown.to_lowercase().contains(&q) {
            self.looks.search_mut().clear();
        }
    }

    /// `look.define {"kind", "name", "make"?, "like"?, "rename"?, "color"?,
    /// "metal"?, "roughness"?, "clear"?, "coat"?, "density"?, and a version's
    /// ([`FILL_SAID`])}`: a material or
    /// finish made whole (`make`, like another of them), or changed, in one
    /// step of the part's Undo: what a script says of one.
    fn look_define(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let kind = kind_arg(args)?;
        let name = str_arg(args, "name")
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .ok_or(cad_words::Text::from(words::WHICH_ONE))?
            .to_owned();
        let make = args.get("make").and_then(Value::as_bool) == Some(true);
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.state.part.is_none() {
            return Err(words::a_noun_is_a_parts_open(&kind.noun()));
        }
        let sees = d.library().into_owned();
        let units = d.units;
        let mut own = d.own_looks.clone();
        // the material a version is made of
        let mut base = None;
        // the entry, by its id from here on, and what was asked for: an edit
        // of a library entry goes through `keep_edit`
        let mut asked = None;
        let name = if make {
            // a name an entry has, not one that only derives an id
            if sees.named(kind, &name) {
                return Err(words::there_is_a_noun_called_name(&name));
            }
            let like = str_arg(args, "like")
                .map(|l| d.look_typed(kind, l))
                .transpose()?;
            if let Some(l) = like.as_deref().filter(|l| !sees.has(kind, l)) {
                return Err(words::no_noun_called_l(&l, &kind.noun()));
            }
            let mut all = sees.clone();
            all.add(kind, like.as_deref());
            // `add` puts it at the end
            let id = all.ids(kind).pop().unwrap_or_default();
            all.rename(kind, &id, &name).map_err(|e| e.text())?;
            own.take_copy(&all, kind, &id);
            base = like;
            id
        } else {
            let said = d.look_typed(kind, &name)?;
            let (o, id) = self.own_for_edit(kind, &said)?;
            own = o;
            asked = Some(said);
            id
        };
        let share = |key: &str| -> Result<Option<f32>, cad_words::Text> {
            match args.get(key).filter(|v| !v.is_null()) {
                None => Ok(None),
                Some(v) => v
                    .as_f64()
                    .filter(|v| (0.0..=1.0).contains(v))
                    .map(|v| Some(v as f32))
                    .ok_or_else(|| words::key_is_0_to_1(&key)),
            }
        };
        let (roughness, clear, coat) = (share("roughness")?, share("clear")?, share("coat")?);
        let look = own
            .look_mut(kind, &name)
            .ok_or(cad_words::Text::from(words::NO_SUCH_ENTRY))?;
        if let Some(v) = args.get("color").filter(|v| !v.is_null()) {
            look.color = v
                .as_str()
                .and_then(Rgb::parse)
                .ok_or(cad_words::Text::from(words::COLOR_IS_RRGGBB))?;
        }
        if let Some(v) = args.get("metal").filter(|v| !v.is_null()) {
            look.metallic = if v
                .as_bool()
                .ok_or(cad_words::Text::from(words::METAL_IS_TRUE_OR_FALSE))?
            {
                1.0
            } else {
                0.0
            };
        }
        if let Some(v) = roughness {
            look.roughness = v;
        }
        if let Some(v) = clear {
            look.clear = v;
        }
        if let Some(v) = coat {
            look.coat = v;
        }
        // a wood's grain, then how it is
        for (key, prop) in WOOD_SAID {
            if let Some(v) = args.get(key).filter(|v| !v.is_null()) {
                set_prop(&mut own, kind, &name, "", prop, v, units)?;
            }
        }
        if let Some(v) = args.get("density").filter(|v| !v.is_null()) {
            if kind != LookKind::Material {
                return Err(words::A_FINISH_HAS_NO_DENSITY_IT.into());
            }
            let v = v
                .as_f64()
                .filter(|v| *v > 0.0)
                .ok_or(cad_words::Text::from(words::DENSITY_IS_A_NUMBER_OF_KG))?;
            let id = own.id_of(kind, &name).unwrap_or(&name).to_owned();
            let m = own
                .materials
                .iter_mut()
                .find(|m| m.id == id)
                .ok_or(cad_words::Text::from(words::NO_SUCH_MATERIAL))?;
            let was = m.clone();
            m.density = v;
            // its versions weigh by it, as when it is typed in its panel
            own.versions_follow(&id, &was);
        }
        // how a version is filled
        let filled: Vec<(&str, f64)> = FILL_SAID
            .iter()
            .filter_map(|(key, prop)| {
                let v = args.get(*key).filter(|v| !v.is_null())?;
                Some((*prop, v.as_f64().unwrap_or(f64::NAN)))
            })
            .collect();
        if !filled.is_empty() && kind == LookKind::Material {
            use cad_core::mass::Fill;
            let m = own
                .materials
                .iter_mut()
                .find(|m| m.id == name)
                .ok_or(cad_words::Text::from(words::NO_SUCH_MATERIAL))?;
            let mut fill = match m.fill {
                Some(f) => f,
                None if make => {
                    m.of = Some(base.ok_or(words::SAY_WHICH_MATERIAL_IT_IS)?);
                    // where its material is, and no sheet to bend
                    (m.bends, m.categories) = (None, vec![]);
                    match filled.iter().any(|(p, _)| *p == "share") {
                        true => Fill::Share { share: 0.1 },
                        false => Fill::Printed(Default::default()),
                    }
                }
                None => return Err(words::THIS_MATERIAL_IS_SOLID.into()),
            };
            for (prop, v) in filled {
                fill = fill_with(fill, prop, v, units)?;
            }
            m.fill = Some(fill);
        }
        // a rename changes the entry alone: its users name it by its id
        if let Some(to) = str_arg(args, "rename")
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            own.rename_own(kind, &name, to).map_err(|e| e.text())?;
        }
        let step = match (make, kind) {
            (true, LookKind::Material) => words::NEW_MATERIAL,
            (true, LookKind::Finish) => words::NEW_FINISH,
            (false, LookKind::Material) => words::EDIT_MATERIAL,
            (false, LookKind::Finish) => words::EDIT_FINISH,
        };
        match asked {
            Some(asked) => self.keep_edit(own, kind, &asked, &name, step),
            None => self.keep_own(own, step, vec![]),
        }
    }

    /// Delete: one of the part's own, the library's
    /// being changed in the library, not here. A copy of a library entry
    /// goes at once, the part's bodies taking the library's again; one
    /// that is only the part's, used by its bodies, asks first, saying how
    /// many.
    fn look_delete(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        if self.look_question.is_some() {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let (kind, name) = match (kind_arg(args), str_arg(args, "name")) {
            (Ok(k), Some(n)) => (k, d.look_typed(k, n)?),
            _ => d.pane.look_selected.clone().ok_or(cad_words::Text::from(
                words::SELECT_A_MATERIAL_OR_FINISH_TO_3,
            ))?,
        };
        let shown = d.look_name(kind, &name);
        if !d.owns_look(kind, &name) {
            return Err(library_not_here(&shown).into());
        }
        let users = d.users_of(kind, &name).len();
        // the part's alone: its users lose it, so it asks first
        if users > 0 && d.own_looks.reverts_to(&self.library, kind, &name).is_none() {
            let users = vec![(d.state.label.clone(), users)];
            self.look_question = Some(LookDeleteQuestion {
                kind,
                name,
                shown,
                users,
            });
            return Ok(());
        }
        self.delete_look(kind, name)
    }

    /// `look.delete_answer`: `{"answer": "delete"}` deletes the entry
    /// asked about, `"cancel"` nothing.
    fn look_delete_answer(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let answer = str_arg(args, "answer").unwrap_or_default();
        if !matches!(answer, "delete" | "cancel") {
            return Err(words::LOOK_DELETE_ANSWER_TAKES_DELETE_OR.into());
        }
        let q = self.look_question.take().ok_or(cad_words::Text::from(
            words::NOTHING_IS_WAITING_TO_BE_DELETED,
        ))?;
        if answer == "cancel" {
            return Ok(());
        }
        self.delete_look(q.kind, q.name)
    }

    /// The question takes the keyboard: Esc cancels, Enter deletes; the
    /// rest waits, but the app's own chords (Quit).
    pub(crate) fn look_question_key(&mut self, key: &str, chord: &str) -> Option<bool> {
        self.look_question.as_ref()?;
        match key {
            "escape" => self.run("look.delete_answer", json!({ "answer": "cancel" })),
            "enter" => self.run("look.delete_answer", json!({ "answer": "delete" })),
            _ if chord.starts_with("cmd-") => return Some(false),
            _ => {}
        }
        Some(true)
    }

    /// One of the part's own out, one step of its Undo: its bodies take
    /// the library's of that name again (Revert to Library), or have none.
    fn delete_look(&mut self, kind: LookKind, name: String) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let mut own = d.own_looks.clone();
        // every way its users may name it, before it is gone
        let refs = d.look_refs(kind, &name);
        // the library's entry it goes back to, else none
        let back = own.reverts_to(&self.library, kind, &name);
        if !own.remove_own(kind, &name) {
            return Err(library_not_here(&d.look_name(kind, &name)).into());
        }
        let step = match (&back, kind) {
            (Some(_), _)
                if crate::look_library::behind(&self.library, &d.own_looks, kind, &name)
                    .is_some() =>
            {
                cad_words::ui::look_library::UPDATE_TO_THE_LIBRARYS
            }
            (Some(_), _) => words::REVERT_TO_LIBRARY,
            (None, LookKind::Material) => words::DELETE_MATERIAL,
            (None, LookKind::Finish) => words::DELETE_FINISH,
        };
        let renames = match &back {
            // a copy from before ids: the library's of its id is there again
            Some(lib) if *lib == name => vec![],
            // its users, bodies, configurations and display states, take
            // the library's entry it came from again
            Some(lib) => repoint(kind, refs, lib),
            None => refs
                .into_iter()
                .map(|from| LibraryRename {
                    kind,
                    from,
                    to: None,
                })
                .collect(),
        };
        self.keep_own(own, step, renames)?;
        // the library's selected in its place
        if let Some(d) = self.active_mut()
            && d.pane.look_selected.as_ref() == Some(&(kind, name.clone()))
        {
            match &back {
                Some(lib) => d.move_look(kind, &name, lib),
                None => d.pane.look_selected = None,
            }
            d.pane.look_under = None;
        }
        Ok(())
    }

    /// Apply: the material or finish (`name: null`, no material or Raw)
    /// onto the selected bodies, as one undo step. A material under a
    /// finish does not show; a notice says the finish is still on.
    fn look_apply(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let kind = kind_arg(args)?;
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        // kept and sent as its id, asked for by a name too
        let name = str_arg(args, "name")
            .map(|n| d.look_typed(kind, n))
            .transpose()?;
        // in an assembly, a finish over the selected components' parts'
        if d.state.assembly.is_some() {
            // a material is the part's: set in the part, never the
            // assembly's
            if kind == LookKind::Material {
                return self.material_from_assembly(args, name);
            }
            use crate::app_state::face_finishes::{FinishTarget, assembly_target};
            // a component's faces or bodies, or the component, asked for by
            // name (a face's menu, a body's row, prkn.3)
            if let Some(c) = str_arg(args, "component") {
                let c = ObjectName::from(c);
                let names = |key: &str| -> Option<Vec<String>> {
                    let list = args.get(key)?.as_array()?;
                    Some(
                        list.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect(),
                    )
                };
                if let Some(faces) = names("faces") {
                    let faces = faces.into_iter().map(cad_core::ids::ElementName).collect();
                    return self.apply_finish_to(FinishTarget::ComponentFaces(c, faces), name);
                }
                if let Some(bodies) = names("bodies") {
                    let bodies = bodies
                        .iter()
                        .map(|b| ObjectName::from(b.as_str()))
                        .collect();
                    return self.apply_finish_to(FinishTarget::ComponentBodies(c, bodies), name);
                }
                return self
                    .set_component_finish(&json!({ "component": c.as_str(), "finish": name }));
            }
            // faces of components picked, or bodies inside them, get it
            // themselves; else the components
            match assembly_target(d) {
                Some(
                    t @ (FinishTarget::ComponentFaces(..) | FinishTarget::ComponentBodies(..)),
                ) => {
                    return self.apply_finish_to(t, name);
                }
                _ => {}
            }
            if crate::assembly_state::selected_components(d).is_empty() {
                // nothing selected: clicks take it from here (A1, prkn.3)
                let d = self
                    .active_mut()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                d.pane.applying = Some((kind, name));
                return Ok(());
            }
            return self.set_component_finish(&serde_json::json!({ "finish": name }));
        }
        if let Some(n) = &name
            && !d.library().has(kind, n)
        {
            return Err(words::no_noun_called_n(&n, &kind.noun()));
        }
        // faces asked for by name (a face's menu)
        if kind == LookKind::Finish
            && let Some(faces) = args.get("faces").and_then(Value::as_array)
        {
            let faces: Vec<cad_core::ids::ElementName> = faces
                .iter()
                .filter_map(Value::as_str)
                .map(|e| cad_core::ids::ElementName(e.to_owned()))
                .collect();
            self.apply_finish_to(
                crate::app_state::face_finishes::FinishTarget::Faces(faces),
                name,
            )?;
            if let Some(d) = self.active_mut() {
                d.render = true;
            }
            return Ok(());
        }
        let to_part = args.get("part").and_then(Value::as_bool) == Some(true)
            || (args.get("bodies").is_none() && part_target(d));
        // the part's finish, in the display state showing
        if kind == LookKind::Finish && to_part {
            self.apply_finish_to(crate::app_state::face_finishes::FinishTarget::Part, name)?;
            if let Some(d) = self.active_mut() {
                d.render = true;
            }
            return Ok(());
        }
        // the part itself: its row picked, or asked for
        if kind == LookKind::Material && to_part {
            self.set_part_material(name);
            if let Some(d) = self.active_mut() {
                d.render = true;
            }
            return Ok(());
        }
        let bodies: Vec<ObjectName> = match args.get("bodies").and_then(Value::as_array) {
            Some(ids) => ids
                .iter()
                .filter_map(Value::as_str)
                .filter_map(|id| d.body_by_id(&ObjectName::from(id)))
                .map(|b| b.name.clone())
                .collect(),
            None => d.selected_bodies().iter().map(|b| b.name.clone()).collect(),
        };
        if bodies.is_empty() {
            // the tool first: clicks on bodies take it from here
            if args.get("bodies").is_none() {
                let d = self
                    .active_mut()
                    .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
                d.pane.applying = Some((kind, name.clone()));
                return Ok(());
            }
            return Err(words::select_a_body_to_give_the(&kind.noun()));
        }
        // a finish over a material hides it, so the body looks as it did:
        // the finish stays (it is what the part is finished with) and
        // a notice says why nothing changed
        let mut finishes: Vec<String> = bodies
            .iter()
            .filter_map(|n| d.body_by_name(n))
            .filter_map(|b| d.finish_of(b).map(|f| d.look_name(LookKind::Finish, f)))
            .collect();
        let shown = name.as_deref().map(|n| d.look_name(kind, n));
        finishes.sort();
        finishes.dedup();
        match kind {
            LookKind::Material => self.set_bodies(bodies, BodyChange::Material(name.clone())),
            // a finish goes into the display state showing,
            // the body's material staying its own: on what is selected,
            // faces picked getting it themselves, or
            // the bodies asked for
            LookKind::Finish => {
                let target = match args.get("bodies") {
                    Some(_) => crate::app_state::face_finishes::FinishTarget::Bodies(bodies),
                    None => crate::app_state::face_finishes::finish_target(d).unwrap_or(
                        crate::app_state::face_finishes::FinishTarget::Bodies(bodies),
                    ),
                };
                self.apply_finish_to(target, name.clone())?;
            }
        }
        if kind == LookKind::Material
            && let Some((last, rest)) = finishes.split_last()
        {
            let title = match &shown {
                Some(n) => words::material_set_to_n(&n),
                None => words::MATERIAL_REMOVED.into(),
            };
            let detail = match rest {
                [] => words::finish_still_last(&last),
                _ => words::finishes_still_join_and_last(
                    &rest.join(cad_words::app::LIST_SEPARATOR.text()),
                    &last,
                ),
            };
            self.notice(title, Some(detail));
        }
        // what was applied shows
        if let Some(d) = self.active_mut()
            && !d.render
        {
            d.render = true;
        }
        Ok(())
    }

    /// A property of a material or finish: `color` (`#rrggbb`),
    /// `metallic` (bool), `roughness` (0..1), `clear` (0 opaque..1),
    /// `coat` (0 none..1), `density` (kg/m³). With
    /// `preview: true` it only shows (a slider being dragged); without,
    /// it is kept as one undo step. It changes the part's own: one of the
    /// library's is copied into the part first, the library left as it
    /// was.
    fn look_set(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        // a density typed as text reads in the part's units (a number is kg/m³)
        let units = self.units();
        let kind = kind_arg(args)?;
        let name = str_arg(args, "name").ok_or(cad_words::Text::from(words::WHICH_ONE))?;
        // by its id, asked for by a name too
        let name = match self.active() {
            Some(d) => d.look_typed(kind, name)?,
            None => name.to_owned(),
        };
        let preview = args
            .get("preview")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let asked = name;
        let (mut lib, name) = self.own_for_edit(kind, &asked)?;
        let value = args.get("value").cloned().unwrap_or(Value::Null);
        let prop = str_arg(args, "prop").unwrap_or_default();
        let base = self
            .active()
            .and_then(|d| Some(d.library().base_of(&name)?.name.clone()))
            .unwrap_or_default();
        set_prop(&mut lib, kind, &name, &base, prop, &value, units)?;
        if preview {
            let sees = self.library.with_own(&lib);
            let d = self
                .active_mut()
                .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
            d.pane.preview = Some(sees);
            return Ok(());
        }
        let was = self.active().and_then(|d| d.pane.look_under.clone());
        self.keep_edit(lib, kind, &asked, &name, edit_step(kind))?;
        // its row in the part's own list is the selection
        if let Some(d) = self.active_mut()
            && let Some((k, n)) = d.pane.look_selected.clone()
            && k == kind
            && d.listed_own(kind, &n)
        {
            let own = Some(crate::look_tree::OWN.to_owned());
            d.pane.look_under.clone_from(&own);
            self.looks.to_show.set(was != own);
        }
        Ok(())
    }

    /// The part's own entries with the entry `r` refers to among them, and
    /// its id there: what an edit changes. A library entry
    /// is taken in under its own id while it is edited, so a preview shows on
    /// what uses it; `keep_edit` makes it one of the part's with an id of its
    /// own when the edit is kept. A library entry the part
    /// has a copy of already: that copy, never a second.
    fn own_for_edit(&self, kind: LookKind, r: &str) -> Result<(Library, String), cad_words::Text> {
        let d = self.active().ok_or(words::OPEN_A_PART_FIRST)?;
        let mut own = d.own_looks.clone();
        let mut id = d.look_id(kind, r);
        if !own.holds(kind, &id)
            && let Some(copy) = own.copy_of(kind, &id)
        {
            id = copy.to_owned();
        }
        if !own.take_copy(&self.library, kind, &id) {
            return Err(words::no_noun_called_name(
                &d.look_name(kind, r),
                &kind.noun(),
            ));
        }
        Ok((own, id))
    }

    /// An edit of entry `id` kept, `own` the part's entries after it, one
    /// step of the part's Undo called `step`. A library
    /// entry taken in for it becomes the part's own, with an id of its own
    /// and `from` the library's, and everything in the part that used the
    /// library's uses it, in the same step: bodies, the part's material,
    /// each configuration's and every display state's finishes. Unchanged,
    /// it is no copy and no step. A copy from before ids, standing in for the
    /// library's entry of its id, stays so unless renamed. `asked` is what
    /// the edit was asked of: a library entry the part has a copy of
    /// (`own_for_edit`), whose users here take the copy too.
    fn keep_edit(
        &mut self,
        mut own: Library,
        kind: LookKind,
        asked: &str,
        id: &str,
        step: impl Into<StepName>,
    ) -> Result<(), cad_words::Text> {
        let step = step.into();
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let asked = d.look_id(kind, asked);
        let was_own = d.own_looks.holds(kind, id);
        // a copy the library was updated from: changed from what is there now
        if was_own
            && own != d.own_looks
            && d.own_looks.as_copied(&self.library, kind, id)
            && let Some(from) = own.from_of(kind, id).map(str::to_owned)
        {
            own.set_revision(kind, id, self.library.revision_of(kind, &from));
        }
        let mut kept = id.to_owned();
        let mut renames: Vec<LibraryRename> = vec![];
        let changed = own != d.own_looks;
        if self.library.holds(kind, id) {
            // taken in for this edit, and left as the library has it
            if !was_own && own.same_as(&self.library, kind, id) {
                if let Some(d) = self.active_mut() {
                    d.pane.preview = None;
                }
                return Ok(());
            }
            let renamed = own.name_of(kind, id) != self.library.name_of(kind, id);
            // one the part was saved with, the library's changed since: edited,
            // it is the part's
            let kept_old = changed && !Library::is_builtin(kind, id);
            if !was_own || renamed || kept_old {
                kept = own
                    .fork(kind, id)
                    .ok_or(cad_words::Text::from(words::NO_SUCH_ENTRY))?;
                renames = repoint(kind, d.look_refs(kind, id), &kept);
            }
        } else if asked != id && changed {
            // the library's entry, edited where the part has a copy of it
            renames = repoint(kind, d.look_refs(kind, &asked), id);
        }
        self.keep_own(own, step, renames)?;
        // what showed it, the panel and its fields, show the part's own
        if let Some(d) = self.active_mut() {
            d.move_look(kind, &asked, &kept);
            if asked != id {
                d.move_look(kind, id, &kept);
            }
        }
        Ok(())
    }

    /// The part's own materials and finishes are now `own`: shown at once, and one step of its Undo called
    /// `step` (`part.library_step`), its bodies following `renames` in
    /// it. Not in what the PDM holds read-only.
    pub(crate) fn keep_own(
        &mut self,
        own: Library,
        step: impl Into<StepName>,
        renames: Vec<LibraryRename>,
    ) -> Result<(), cad_words::Text> {
        let step = step.into();
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        // its file is its script alone
        if d.state.algo.is_some() {
            return Err(crate::app_script_file::NOT_KEPT.into());
        }
        let doc = d.id;
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why.into());
        }
        let app = self.library.clone();
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.pane.preview = None;
        if d.own_looks == own && renames.is_empty() {
            return Ok(());
        }
        let before = std::mem::replace(&mut d.own_looks, own.clone());
        d.take_library(&app);
        // a finish renamed or deleted: the display states setting it follow
        // in the same step
        let mut display = d.display.clone();
        for r in renames.iter().filter(|r| r.kind == LookKind::Finish) {
            display.rename_finish(&r.from, r.to.as_deref());
        }
        let states = (display != d.display).then(|| {
            let was = std::mem::replace(&mut d.display, display.clone());
            Box::new((was, display))
        });
        sync_scene(d);
        let number = self.next_library_step;
        self.next_library_step += 1;
        self.library_steps
            .insert(number, AppStep::Own(before, own, states));
        self.send_library_step(doc, step, number, renames);
        Ok(())
    }

    /// A row let go where `look.drag_over` last said it would land: an
    /// entry (`entry`) into a category, a category (`category`) inside or
    /// beside another (`look_tree::drop_command`); the category it went in opens.
    fn look_drop(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        use crate::look_tree::Dragged;
        let kind = kind_arg(args)?;
        let dragged = match (str_arg(args, "entry"), str_arg(args, "category")) {
            (Some(n), _) => Dragged::Entry(n.to_owned()),
            (None, Some(c)) => Dragged::Category(c.to_owned()),
            _ => return Err(words::WHAT_WAS_DRAGGED.into()),
        };
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let Some((k, target, at)) = d.pane.look_drop.take() else {
            return Ok(());
        };
        if k != kind {
            return Ok(());
        }
        let lib = d.library().into_owned();
        let Some((cmd, args)) = crate::look_tree::drop_command(&lib, kind, &dragged, &target, at)
        else {
            if let Dragged::Entry(n) = &dragged
                && let Some(c) = target.strip_prefix("c:").and_then(|c| lib.category(c))
            {
                let n = lib.name_of(kind, n).unwrap_or(n);
                self.say_status(words::n_is_in_name_already(&n, &c.name), false);
            }
            return Ok(());
        };
        self.look_category(cmd, &args)?;
        // what it went in shows it
        let into = match (&dragged, at) {
            (Dragged::Entry(_), _) | (Dragged::Category(_), DropAt::Into) => {
                target.strip_prefix("c:").map(str::to_owned)
            }
            _ => None,
        };
        if let Some(c) = into {
            self.looks.open.insert((kind, c));
        }
        Ok(())
    }

    /// A category made, renamed, moved or deleted, or a material or finish
    /// put in one or taken out: one step of the part's
    /// Undo, as every edit of the library. A category made without a name
    /// is named in its row straight away; `with` puts an entry in it in
    /// the same step (the card's + Category › New Category). A move to the
    /// top takes `by_use`: which side of the line.
    fn look_category(&mut self, id: &str, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let mut lib = d.library().into_owned();
        let category =
            || str_arg(args, "category").ok_or(cad_words::Text::from(words::WHICH_CATEGORY));
        let mut made = None;
        let step = match id {
            "look.new_category" => {
                let kind = kind_arg(args).unwrap_or(self.looks.section);
                let parent = str_arg(args, "parent");
                let c = lib
                    .add_category(kind, str_arg(args, "name"), parent)
                    .map_err(|e| e.text())?;
                if let Some(entry) = str_arg(args, "with") {
                    lib.set_in_category(kind, entry, &c, true)
                        .map_err(|e| e.text())?;
                }
                made = Some((kind, c, parent.map(str::to_owned)));
                words::NEW_CATEGORY
            }
            "look.rename_category" => {
                let name = str_arg(args, "name")
                    .ok_or(cad_words::Text::from(words::A_CATEGORY_NEEDS_A_NAME))?;
                lib.rename_category(category()?, name)
                    .map_err(|e| e.text())?;
                words::RENAME_CATEGORY
            }
            "look.move_category" => {
                let c = category()?;
                let parent = str_arg(args, "parent");
                lib.move_category(c, parent, str_arg(args, "before"))
                    .map_err(|e| e.text())?;
                if let Some(by_use) = args.get("by_use").and_then(Value::as_bool) {
                    lib.set_category_by_use(c, by_use).map_err(|e| e.text())?;
                }
                words::MOVE_CATEGORY
            }
            "look.delete_category" => {
                lib.delete_category(category()?).map_err(|e| e.text())?;
                words::DELETE_CATEGORY
            }
            _ => {
                let c = category()?;
                // the category says which section, unless told
                let kind = match kind_arg(args) {
                    Ok(k) => k,
                    Err(_) => lib
                        .category(c)
                        .map(|c| c.kind)
                        .ok_or_else(|| words::no_category_c(&c))?,
                };
                let name = str_arg(args, "name")
                    .ok_or(cad_words::Text::from(words::WHICH_MATERIAL_OR_FINISH))?;
                let into = id == "look.add_to_category";
                lib.set_in_category(kind, name, c, into)
                    .map_err(|e| e.text())?;
                if into {
                    words::ADD_TO_CATEGORY
                } else {
                    words::REMOVE_FROM_CATEGORY
                }
            }
        };
        self.keep_library(lib, step);
        if let Some((kind, c, parent)) = made {
            // where it is shows: its section, its parent open
            self.looks.section = kind;
            if let Some(p) = parent {
                let lib = self.library.clone();
                let mut at = lib.category(&p);
                for _ in 0..=lib.categories.len() {
                    let Some(x) = at else { break };
                    self.looks.open.insert((kind, x.id.clone()));
                    at = x.parent.as_deref().and_then(|p| lib.category(p));
                }
            }
            if str_arg(args, "name").is_none() {
                let name = self
                    .library
                    .category(&c)
                    .map(|c| c.shown_name().to_owned())
                    .unwrap_or_default();
                self.looks.search_mut().clear();
                let d = self
                    .active_mut()
                    .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
                d.left_tab = crate::feature_tree::PartTab::Materials;
                d.begin_typing(PartField::CategoryName(c), name);
            }
        }
        Ok(())
    }

    /// A material's or finish's row right-clicked in the Materials tab:
    /// selected where it was clicked, and what it can do open at `at`
    /// (window pixels).
    pub fn open_look_menu(
        &mut self,
        kind: LookKind,
        name: &str,
        under: Option<String>,
        at: (f32, f32),
    ) {
        self.run(
            "look.select",
            json!({ "kind": kind.arg(), "name": name, "under": under }),
        );
        let entries = self
            .active()
            .map(|d| {
                // a row gives its entry's id, a caller perhaps its name
                let id = d.look_typed(kind, name).unwrap_or_else(|_| name.to_owned());
                let to = self.look_choices_to_save(&d.own_looks, kind, &id);
                crate::menus::look_entry(&self.library, &d.own_looks, kind, &id, &to)
            })
            .unwrap_or_default();
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// The library edited (its categories, by the commands a screen of the
    /// library's own would run; the Materials tab no longer changes it): kept (and saved) at once, and one step of the
    /// open part's Undo, called `step`.
    pub(crate) fn keep_library(&mut self, lib: Library, step: impl Into<StepName>) {
        let step = step.into();
        let Some(d) = self.active_mut() else {
            return;
        };
        let doc = d.id;
        d.pane.preview = None;
        if *self.library == lib {
            return;
        }
        let number = self.next_library_step;
        self.next_library_step += 1;
        self.library_steps.insert(
            number,
            AppStep::Library((*self.library).clone(), lib.clone()),
        );
        self.set_library(lib);
        self.send_library_step(doc, step, number, vec![]);
    }

    /// One library edit as an undo step of `doc` (`part.library_step`),
    /// its bodies following `renames`.
    pub(crate) fn send_library_step(
        &mut self,
        doc: cad_core::ids::DocId,
        step: impl Into<StepName>,
        number: u64,
        renames: Vec<LibraryRename>,
    ) {
        let step = step.into();
        let params = LibraryStepParams {
            doc,
            name: step.clone(),
            step: number,
            renames,
        };
        let what = step.said();
        self.worker
            .submit(move |k| match block(k.part_library_step(params)) {
                Ok(tree) => KernelReply::PartChanged { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what,
                    message: human_text(&e),
                    leave_sketch: false,
                },
            });
    }

    /// The library is now `lib`: every part shows it, and it is saved
    /// (not under the harness or in tests).
    pub(crate) fn set_library(&mut self, lib: Library) {
        self.show_library(lib);
        if self.settings_persist
            && let Err(e) =
                crate::settings::save_library(&self.settings.materials_dir, &self.library)
        {
            self.say_status(words::the_material_library_could_not_be(&e), true);
        }
    }

    /// The library is now `lib`, as its file has it: every part shows it, but
    /// for what it uses that changed, which it keeps.
    pub(crate) fn show_library(&mut self, lib: Library) {
        let was = std::mem::replace(&mut self.library, Rc::new(lib));
        for d in &mut self.documents {
            d.library_moved(&was, &self.library);
        }
    }

    /// Hide or Show changed what shows (`before` was): one step of the
    /// part's Undo, called `step`;
    /// the change is the app's (`OpenDocument::hidden`), the engine keeps
    /// its number (`part.library_step`). Not while a sketch, a tool or a
    /// mate holds a step of the engine's open. What the PDM holds read-only
    /// keeps it too: the step reaches its Undo, never its file, and asks
    /// for nothing.
    pub(crate) fn keep_shown(&mut self, before: Shown, step: impl Into<StepName>) {
        let step = step.into();
        debug_assert!(
            is_shown_step(step.as_str()),
            "{} is not in SHOWN_STEPS",
            step.as_str()
        );
        let Some(d) = self.active() else {
            return;
        };
        let doc = d.id;
        let after = d.shown_now();
        let open = d.session().is_some()
            || d.feature_tool.is_some()
            || d.state.part.is_none()
            || d.assembly.is_some();
        if after == before || open {
            return;
        }
        let number = self.next_library_step;
        self.next_library_step += 1;
        self.library_steps
            .insert(number, AppStep::Shown(before, after));
        let params = LibraryStepParams {
            doc,
            name: step.clone(),
            step: number,
            renames: vec![],
        };
        let what = step.said();
        // the view changed at once: the engine's step holds nothing
        self.worker
            .submit_as(crate::busy::Task::Background, move |k| {
                match block(k.part_library_step(params)) {
                    Ok(tree) => KernelReply::PartChanged { doc, tree },
                    Err(e) => KernelReply::Failed {
                        doc: Some(doc),
                        what,
                        message: human_text(&e),
                        leave_sketch: false,
                    },
                }
            });
    }

    /// The undo step's name for a material or finish applied to document
    /// `doc`'s bodies: "Apply" and the entry's name, as the engine would name
    /// it had it the name (it is given the id). None for
    /// anything else, which the engine names.
    pub(crate) fn applied_step(
        &self,
        doc: cad_core::ids::DocId,
        change: &BodyChange,
    ) -> Option<cad_words::StepName> {
        let (kind, r) = match change {
            BodyChange::Material(Some(m))
            | BodyChange::Look {
                material: Some(m), ..
            } => (LookKind::Material, m),
            BodyChange::Finish(Some(f)) => (LookKind::Finish, f),
            // nothing typed over its mass: its print direction alone
            BodyChange::Mass(Some(m)) if !m.typed() => {
                return Some(words::SET_PRINT_DIRECTION.into());
            }
            _ => return None,
        };
        let name = self.doc(doc)?.look_name(kind, r);
        Some(cad_words::ui::app_face_finishes::apply_unwrap_or(&name).into())
    }

    pub(crate) fn set_bodies(&mut self, bodies: Vec<ObjectName>, change: BodyChange) {
        let Some(d) = self.active() else {
            return;
        };
        let doc = d.id;
        // a part the PDM holds read-only here: whatever led here (a typed
        // mass committed by a click passes no command gate)
        if let Some(why) = self.pdm_refuse_change(doc) {
            self.say_status(why, true);
            return;
        }
        let what = cad_words::Text::from(match &change {
            BodyChange::Label(_) => words::RENAME_BODY,
            BodyChange::Material(_) | BodyChange::Look { .. } => words::APPLY_MATERIAL,
            BodyChange::Finish(_) => words::APPLY_FINISH,
            BodyChange::Mass(_) => words::OVERRIDE_MASS,
        });
        let step = self.applied_step(doc, &change);
        let params = SetBodiesParams {
            doc,
            bodies,
            change,
            part: false,
            step,
        };
        self.worker
            .submit(move |k| match block(k.part_set_bodies(params)) {
                Ok(tree) => KernelReply::PartChanged { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what,
                    message: human_text(&e),
                    leave_sketch: false,
                },
            });
        // open assemblies using the part take its new looks
        self.assemblies_part_changed(doc);
    }

    /// The part's own material: every body without one
    /// of its own is made of it. One step, as a body's is.
    pub(crate) fn set_part_material(&mut self, material: Option<String>) {
        let Some(d) = self.active() else {
            return;
        };
        let doc = d.id;
        if let Some(why) = self.pdm_refuse_change(doc) {
            self.say_status(why, true);
            return;
        }
        let change = BodyChange::Material(material);
        let params = SetBodiesParams {
            doc,
            bodies: vec![],
            step: self.applied_step(doc, &change),
            change,
            part: true,
        };
        self.worker
            .submit(move |k| match block(k.part_set_bodies(params)) {
                Ok(tree) => KernelReply::PartChanged { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::APPLY_MATERIAL.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            });
        self.assemblies_part_changed(doc);
    }

    /// `part.set_bodies` on document `doc` (not the tab showing): what a
    /// material set from an assembly sends its part. `bodies`
    /// empty with `part`: the part's own material.
    pub(crate) fn set_looks_in(
        &mut self,
        doc: cad_core::ids::DocId,
        bodies: Vec<ObjectName>,
        material: Option<String>,
        part: bool,
    ) {
        if let Some(why) = self.pdm_refuse_change(doc) {
            self.say_status(why, true);
            return;
        }
        let change = BodyChange::Material(material);
        let params = SetBodiesParams {
            doc,
            bodies,
            step: self.applied_step(doc, &change),
            change,
            part,
        };
        self.worker
            .submit(move |k| match block(k.part_set_bodies(params)) {
                Ok(tree) => KernelReply::PartChanged { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::APPLY_MATERIAL.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            });
        // every open assembly using the part takes its new looks, after
        // the change in the part's lane (a material changes no shape, so no
        // new shapes tell them)
        self.assemblies_part_changed(doc);
    }

    pub(crate) fn rename_feature(&mut self, object: ObjectName, label: String) {
        let Some(d) = self.active() else {
            return;
        };
        let doc = d.id;
        // a component's or mate's name is a step of its own, never in a
        // previewed mate's
        if self.mate_previewing(doc) {
            self.say_status(crate::app_state::FINISH_FIRST, true);
            return;
        }
        // a virtual component's is its part's
        if self.rename_virtual(&object, &label) {
            return;
        }
        // a name: nothing holds the app for it
        self.worker
            .submit_as(crate::busy::Task::Background, move |k| {
                let r = block(async {
                    k.object_set_label(doc, &object, &label).await?;
                    k.doc_tree(doc).await
                });
                match r {
                    Ok(tree) => KernelReply::PartChanged { doc, tree },
                    Err(e) => KernelReply::Failed {
                        doc: Some(doc),
                        what: words::RENAME.into(),
                        message: human_text(&e),
                        leave_sketch: false,
                    },
                }
            });
    }

    /// Ends what is being typed in the part's panes, keeping it. Whether
    /// anything was being typed.
    pub(crate) fn commit_part_typing(&mut self) -> bool {
        let Some(d) = self.active_mut() else {
            return false;
        };
        let Some(edit) = d.pane.typing.take() else {
            return false;
        };
        // a section's value previewed as typed: emptied, as it was
        let before = d.evaluate.before_typing.take();
        if matches!(
            edit.target,
            PartField::SectionOffset | PartField::SectionTilt(_)
        ) && edit.text.trim().is_empty()
            && let Some(before) = before
        {
            d.evaluate.section = Some(before);
        }
        if edit.target.is_variable() {
            d.pane.variable_error = None;
            let text = edit.text.clone();
            self.commit_variable_field(edit.target, text, false);
            return true;
        }
        let text = edit.text.trim().to_owned();
        let result: Result<(), cad_words::Text> = match edit.target {
            PartField::StateName(id) => self.commit_state_name(id, text),
            PartField::SectionName(id) => self.commit_section_name(id, text),
            PartField::GroupName(id) => self.commit_group_name(id, text),
            PartField::FolderName(id) => self.commit_folder_name(id, text),
            PartField::SubAssemblyName => self.commit_sub_assembly_name(text),
            PartField::ExplodedName(id) => self.commit_exploded_name(id, text),
            PartField::ExplodeName => self.commit_explode_name(text),
            PartField::ExplodeDistance => self.commit_explode_distance(&text),
            PartField::TemplateName(uid) => self.commit_template_name(uid, text),
            PartField::Argument(name) => self.commit_argument(name, text),
            PartField::ComponentArgument(c, name) => self.commit_component_argument(c, name, text),
            PartField::ImportArgument(name) => self.commit_import_argument(name, text),
            target @ (PartField::ConfigurationName(_) | PartField::NewConfiguration) => {
                self.commit_configuration_name(target, text)
            }
            PartField::ConfigurationValue { id, variable } => {
                self.commit_configuration_value(id, variable, text)
            }
            PartField::ConfigurationProperty { id, property } => {
                self.commit_configuration_property(id, property, text)
            }
            target @ (PartField::PropertyName(_)
            | PartField::PropertyValue(_)
            | PartField::PropertyUnit(_)
            | PartField::PropertyChoices(_)
            | PartField::NewProperty) => self.commit_property_field(target, text),
            target @ (PartField::BodyRule(_) | PartField::ConfigurationBody { .. }) => {
                self.commit_body_field(target, text)
            }
            PartField::BodyName(id) => {
                match d.body_by_id(&id) {
                    Some(b) if b.label != text => {
                        let name = b.name.clone();
                        // empty: the default name again
                        let label = (!text.is_empty()).then_some(text);
                        self.set_bodies(vec![name], BodyChange::Label(label));
                    }
                    _ => {}
                }
                Ok(())
            }
            PartField::FeatureName(object) => {
                if !text.is_empty() && d.label_of(&object) != text {
                    match d.name_taken(&object, &text) {
                        // the field stays open with the name, ringed, and
                        // says why: the engine would have
                        // made it Base001 without a word
                        Some(why) => {
                            d.begin_typing(PartField::FeatureName(object), text);
                            if let Some(t) = d.pane.typing.as_mut() {
                                t.buf.click(t.buf.text.len(), 1, false);
                            }
                            d.pane.name_error = Some(why.clone());
                            Err(why)
                        }
                        None => {
                            self.rename_feature(object, text);
                            Ok(())
                        }
                    }
                } else {
                    Ok(())
                }
            }
            PartField::LookName(kind, old) => {
                // only the part's own are renamed here
                // `old` is its id: the selection, and its users, stay on it
                let mut own = d.own_looks.clone();
                let was = own.name_of(kind, &old).map(str::to_owned);
                match own.rename_own(kind, &old, &text) {
                    Ok(()) if was.as_deref() != Some(text.trim()) => {
                        let step = match kind {
                            LookKind::Material => words::RENAME_MATERIAL,
                            LookKind::Finish => words::RENAME_FINISH,
                        };
                        // a copy from before ids, standing in for the
                        // library's entry, stands apart once renamed
                        self.keep_edit(own, kind, &old, &old, step)
                    }
                    Ok(()) => Ok(()),
                    Err(e) => Err(e.text()),
                }
            }
            PartField::CategoryName(id) => {
                let mut lib = d.library().into_owned();
                // as its row shows it: left as it was, nothing is renamed in
                // any language
                let now = lib.category(&id).map(|c| c.shown_name().to_owned());
                match lib.rename_category(&id, &text) {
                    Ok(()) if now.as_deref() != Some(text.as_str()) => {
                        self.keep_library(lib, words::RENAME_CATEGORY);
                        Ok(())
                    }
                    Ok(()) => Ok(()),
                    // emptied: it keeps the name it had
                    Err(_) if text.is_empty() => Ok(()),
                    Err(e) => Err(e.text()),
                }
            }
            PartField::LookSearch => {
                *self.looks.search_mut() = text;
                Ok(())
            }
            PartField::ConfigurationSearch => {
                d.pane.configuration_search = text;
                Ok(())
            }
            PartField::LookColor(kind, name) => match Rgb::parse(&text) {
                Some(c) if d.library.look_of(kind, &name).is_some_and(|l| l.color != c) => self
                    .look_set(&json!({
                        "kind": kind.arg(), "name": name, "prop": "color", "value": c.hex(),
                    })),
                Some(_) => Ok(()),
                None if text.is_empty() => Ok(()),
                None => Err(words::text_is_not_a_colour_type(&text)),
            },
            PartField::Density(name) => match d
                .units
                .read(&text, cad_core::units::Quantity::Density, &NoScope)
                .ok()
                .filter(|v| v.is_finite() && *v > 0.0)
            {
                Some(v)
                    if d.library
                        .material(&name)
                        .is_some_and(|m| (m.density - v).abs() > 1e-9) =>
                {
                    self.look_set(&json!({
                        "kind": "material", "name": name, "prop": "density", "value": v,
                    }))
                }
                Some(_) => Ok(()),
                None if text.is_empty() => Ok(()),
                None => Err(words::text_is_not_a_density_type(
                    &text,
                    &d.units.suffix(cad_core::units::Quantity::Density),
                )),
            },
            PartField::Fill(..) if text.is_empty() => Ok(()),
            PartField::Fill(name, prop) => {
                let v = fill_typed(prop, &text, d.units);
                let now = d.library.material(&name).and_then(|m| m.fill);
                match now.is_some_and(|f| fill_with(f, prop, v, d.units) == Ok(f)) {
                    true => Ok(()),
                    false => self.look_set(&json!({
                        "kind": "material", "name": name, "prop": prop, "value": v,
                    })),
                }
            }
            PartField::SectionOffset | PartField::SectionTilt(_) | PartField::DraftAngle
                if text.is_empty() =>
            {
                Ok(())
            }
            PartField::DraftAngle => self.set_draft_angle(&text),
            PartField::SectionOffset => self.set_section_offset(&text),
            PartField::SectionTilt(which) => self.set_section_tilt(which, &text),
            PartField::BodyMass { body } => self.type_body_mass(&body, &text),
            PartField::BodyCentre { body, axis } => self.type_body_centre(&body, axis, &text),
            target @ (PartField::BendValue { .. }
            | PartField::SheetValue { .. }
            | PartField::TableCell { .. }
            | PartField::TableName { .. }
            | PartField::TableSource { .. }) => self.type_bend_field(target, &text),
            PartField::SheetLimit(which) => self.type_sheet_limit(which, &text),
            PartField::InterferenceNear => self.type_interference_near(&text),
            // kept above (part_variables.rs)
            PartField::VariableName(_)
            | PartField::VariableValue(_)
            | PartField::VariableComment(_)
            | PartField::NewVariable(_) => Ok(()),
        };
        if let Err(e) = result {
            self.say_status(e, true);
        }
        true
    }

    /// Tab in a panel's field: what is typed is kept and the panel's next
    /// field opens, all of it selected (Shift-Tab the one before). A field
    /// left as it opened sets nothing. One refused stays open with its
    /// reason. `false`: not a panel's field, or alone in it, and Tab keeps
    /// it as Enter does.
    fn tab_from_part_field(&mut self, back: bool) -> bool {
        let Some(d) = self.active_mut() else {
            return false;
        };
        let Some(edit) = d.pane.typing.as_ref() else {
            return false;
        };
        let Some((cmd, args)) = d.pane.tab_order.next(&edit.target, back) else {
            return false;
        };
        let p = &d.pane;
        let refused = p.variable_error.is_some()
            || p.property_error.is_some()
            || p.configuration_error.is_some()
            || p.argument_error.is_some();
        if edit.buf.text == edit.original && !refused {
            d.pane.typing = None;
            // a section's value typed and typed back: where it was, as Esc
            if let Some(before) = d.evaluate.before_typing.take() {
                d.evaluate.section = Some(before);
            }
            d.explode_untype();
        } else {
            self.commit_part_typing();
        }
        if self.active().is_some_and(|d| d.pane.typing.is_none()) {
            self.run(cmd, args);
            if let Some(e) = self.active_mut().and_then(|d| d.pane.typing.as_mut()) {
                e.buf.select_all();
            }
            self.field_presses.show_opened();
        }
        true
    }

    /// A key while something in the part's panes is typed in: Enter
    /// keeps it, Tab too and goes on to the panel's next field, Esc drops
    /// it, the rest edit the text.
    pub(crate) fn part_typing_key(&mut self, key: &str, ch: Option<char>, m: KeyMods) -> bool {
        if key == "tab" && self.tab_from_part_field(m.shift) {
            return true;
        }
        let Some(d) = self.active_mut() else {
            return false;
        };
        let Some(edit) = d.pane.typing.as_mut() else {
            return false;
        };
        match key {
            // a variable's field: Tab or Enter goes on (a new one's name to
            // its value)
            "enter" | "tab" if edit.target.is_variable() => {
                let edit = d.pane.typing.take().expect("checked above");
                d.pane.variable_error = None;
                self.commit_variable_field(edit.target, edit.buf.text.clone(), true);
            }
            // the nearest found, as in the Library
            "enter" if edit.target == PartField::LookSearch => {
                self.commit_part_typing();
                self.look_first_found();
            }
            "enter" | "tab" => {
                self.commit_part_typing();
            }
            // Esc in the search empties it
            "escape" if edit.target == PartField::LookSearch => {
                d.pane.typing = None;
                self.looks.search_mut().clear();
            }
            "escape" if edit.target == PartField::ConfigurationSearch => {
                d.pane.typing = None;
                d.pane.configuration_search.clear();
            }
            "escape" => {
                d.pane.typing = None;
                d.pane.variable_error = None;
                d.pane.property_error = None;
                d.pane.argument_error = None;
                // a section's value typed: back where it was
                if let Some(before) = d.evaluate.before_typing.take() {
                    d.evaluate.section = Some(before);
                }
                // and an exploded view's step
                d.explode_untype();
            }
            "up" => edit.buf.move_to(0, m.shift),
            "down" => {
                let n = edit.text.len();
                edit.buf.move_to(n, m.shift);
            }
            _ => {
                let used = edit.buf.key(key, ch, m);
                // a text property's `{{` closes itself, so the list opens
                // between the braces, as a drawing's text does
                if used && ch == Some('{') && crate::app_state::model_properties::braced(d) {
                    let edit = d.pane.typing.as_mut().expect("checked above");
                    let at = edit.buf.caret;
                    if edit.buf.text[..at].ends_with("{{") && !edit.buf.text[at..].starts_with("}}")
                    {
                        edit.buf.text.insert_str(at, "}}");
                    }
                }
                if used {
                    self.preview_section_typing();
                    self.preview_explode_typing();
                }
                return used;
            }
        }
        true
    }
}

/// Whether Apply gives a material to the part itself: its
/// row picked and nothing else selected.
pub fn part_target(d: &OpenDocument) -> bool {
    d.pane.part_picked && d.selection.is_empty() && d.state.assembly.is_none()
}

/// A body's material is the part's, not its own.
pub fn material_from_part(d: &OpenDocument, b: &Body) -> bool {
    d.state
        .part
        .as_ref()
        .is_some_and(|p| p.material_from_part.contains(&b.id))
}

/// What a material's Apply says it gives the material to:
/// the part, a body by its name, or how many.
pub fn material_target_label(d: &OpenDocument) -> Option<String> {
    if part_target(d) {
        return Some(words::APPLY_TO_PART.text().into());
    }
    match &d.selected_bodies()[..] {
        [] => None,
        [b] => Some(words::apply_to_label(&b.label).to_string()),
        many => Some(words::apply_to_count_bodies(&many.len()).to_string()),
    }
}

/// Brings the view's render settings into the scene before a frame: the
/// shading (Render on: materials; off: the matcap), the Edges, Shadows and
/// Ambient Occlusion switches, the bodies hidden in the Outliner, and each body's look from its material
/// and finish.
pub fn sync_scene(d: &mut OpenDocument) {
    use cad_render::looks::Matcap;
    use cad_render::scene::Shading;
    d.scene.shading = match (d.render, d.matcap) {
        (true, _) => Shading::Materials,
        (false, Matcap::Studio) => Shading::Plain,
        (false, Matcap::Zebra) => Shading::Zebra,
        (false, _) => Shading::Matcap,
    };
    d.scene.hide_edges = !d.edges;
    d.scene.shadows = d.shadows;
    d.scene.occlusion = d.occlusion;
    d.scene.ground = d.ground;
    if tree_ahead(d) {
        return;
    }
    let hidden: BTreeSet<ObjectName> = d
        .bodies()
        .iter()
        // what Isolate leaves out, as hidden
        .filter(|b| d.hidden.contains(&body_key(&b.id)) || d.body_isolated_out(&b.id))
        // (Interference Analysis shows what it compares, hidden or not)
        .filter(|b| !crate::interference::shows_body(d, b))
        .map(|b| b.name.clone())
        // a Move/Copy's bodies while they show moved
        .chain(crate::move_preview::hidden(d))
        .collect();
    d.scene.set_hidden_bodies(hidden);
    show_curves(d);
    // an assembly's components have their looks from `assembly_state::
    // sync_scene`, which leaves one whose mesh is on its way as it is: cleared
    // here, it was drawn plain until then
    if d.state.assembly.is_some() {
        return;
    }
    // each body's look by its name, each material and finish worked out
    // once, the library borrowed: a body's looked for among them all for
    // each group was the bodies squared every frame, and the library
    // copied
    let lib: &Library = match &d.pane.preview {
        Some(p) => p,
        None => &d.library,
    };
    // each body's finish the display state showing gives it
    let bodies = d.state.part.as_ref().map_or(&[][..], |p| &p.bodies[..]);
    let looks = body_looks(bodies, lib, d.display.resolve(d.showing));
    // faces with a finish of their own, on the part's
    // object alone
    let faces = crate::app_state::face_finishes::face_looks(d, lib);
    let part = d.state.part.as_ref().map(|p| p.name.clone());
    set_looks(&mut d.scene.objects, &looks);
    for o in &mut d.scene.objects {
        o.face_looks = if Some(&o.name) == part.as_ref() {
            faces.clone()
        } else {
            vec![]
        };
    }
}

/// Whether the part's tree has come before its shapes: what is drawn has a
/// body the tree named and names no more (another configuration's, one deleted
/// or undone). It stays as it was, its finishes and what it hides, until the
/// shapes of this tree come: that body has no look to find
/// here, and was drawn plain. A tool's preview is not that: its bodies the
/// tree never named.
fn tree_ahead(d: &mut OpenDocument) -> bool {
    let Some(part) = d.state.part.as_ref() else {
        return false;
    };
    let Some(shape) = d.scene.source(&part.name) else {
        d.looks_of = None;
        return false;
    };
    let version = d.scene.source_version(&part.name);
    let named: std::collections::HashSet<&ObjectName> =
        part.bodies.iter().map(|b| &b.name).collect();
    let all = shape
        .result
        .bodies
        .iter()
        .filter_map(|b| b.body.as_ref())
        .all(|b| named.contains(b));
    let ahead = !all && d.looks_of == Some(version);
    if !ahead {
        d.looks_of = all.then_some(version);
    }
    ahead
}

/// Each body's look by its engine name, in `state` (its finish the state's,
/// its material its own), each material and finish worked out once.
pub(crate) fn body_looks<'a>(
    bodies: &'a [Body],
    lib: &Library,
    state: &cad_core::display_states::DisplayState,
) -> HashMap<&'a ObjectName, Option<cad_render::looks::LookParams>> {
    use cad_render::looks::LookParams;
    let mut made: HashMap<(Option<String>, Option<String>), Option<LookParams>> = HashMap::new();
    bodies
        .iter()
        .map(|b| {
            let key = (
                b.material.clone(),
                state.finish_of_body(b, bodies).map(str::to_owned),
            );
            let look = *made.entry(key.clone()).or_insert_with(|| {
                lib.look(key.0.as_deref(), key.1.as_deref())
                    .map(|l| LookParams::from_look(&l))
            });
            (&b.name, look)
        })
        .collect()
}

/// The objects' looks, group by group, from each body's.
pub(crate) fn set_looks(
    objects: &mut [cad_render::scene::RenderObject],
    looks: &HashMap<&ObjectName, Option<cad_render::looks::LookParams>>,
) {
    // what is drawn around a part edited in context has its own parts' looks
    for o in objects.iter_mut().filter(|o| {
        !o.name
            .as_str()
            .starts_with(cad_render::scene::CONTEXT_PREFIX)
    }) {
        o.group_looks = o
            .mesh
            .group_bodies
            .iter()
            .map(|g| g.as_ref().and_then(|g| looks.get(g).copied().flatten()))
            .collect();
    }
}

/// A curve hidden (Hide, or a feature that took it, or the Reference
/// Geometry switch off) is left out of the view, its picks
/// and a zoom to fit, its mesh kept to show it again.
pub fn show_curves(d: &mut OpenDocument) {
    let curves: Vec<(ObjectName, bool)> = d
        .state
        .part
        .iter()
        .flat_map(|p| &p.curves)
        .map(|c| {
            let shows = d.references && d.visible(&c.name) && !d.isolated_out(&c.name);
            (c.name.clone(), shows)
        })
        .collect();
    for (name, shows) in curves {
        if let Some(o) = d.scene.get_mut(&name) {
            o.visible = shows;
        }
    }
}

/// The key that hides a body in `OpenDocument::hidden` (bodies share it
/// with planes and sketches, by their lasting id).
/// What Hide or Show acts on in a part (`OpenDocument::hide_targets`): the
/// objects that hide by themselves (planes, sketches, axes, points, the
/// Curves), bodies by id, and curves of the Curves by their ids.
#[derive(Clone, Debug, Default)]
pub(crate) struct HideTargets {
    pub objects: Vec<ObjectName>,
    pub bodies: Vec<ObjectName>,
    pub curves: Vec<cad_sketch::GeoId>,
}

impl HideTargets {
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty() && self.bodies.is_empty() && self.curves.is_empty()
    }
}

pub fn body_key(id: &ObjectName) -> ObjectName {
    ObjectName::from(format!("body:{id}").as_str())
}

/// The key that hides a curve of Freeform's Curves in
/// `OpenDocument::hidden`, by its id among them: each hides by itself, as a
/// body does, with Hide's Undo, Show All and the
/// file's view as every key has them.
pub fn curve_key(curves: &ObjectName, geo: cad_sketch::GeoId) -> ObjectName {
    ObjectName::from(format!("curve:{curves}:Geo{}", geo.0).as_str())
}

/// A density as the panel shows it.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn densities_read_in_kg_or_g() {
        // in metres a density reads in kg/m³
        let metres = cad_core::units::Units::of(cad_core::units::LengthUnit::M);
        let parse_density = |t: &str| {
            metres
                .read(t, cad_core::units::Quantity::Density, &NoScope)
                .ok()
                .filter(|v| *v > 0.0)
        };
        let format_density = |v: f64| metres.number(v, cad_core::units::Quantity::Density);
        assert_eq!(parse_density("7850"), Some(7850.0));
        assert_eq!(parse_density("7,850 kg/m³"), Some(7850.0));
        assert!((parse_density("2.7 g/cm3").unwrap() - 2700.0).abs() < 1e-9);
        assert_eq!(parse_density("-1"), None);
        // a comma only between thousands: "1,5" is no 15
        assert_eq!(parse_density("1,5"), None);
        assert_eq!(parse_density("2,70 g/cm3"), None);
        assert_eq!(plain_number("1,200.5"), Some(1200.5));
        assert_eq!(plain_number("12,345,678"), Some(12_345_678.0));
        assert_eq!(plain_number("1234,567"), None);
        assert_eq!(plain_number("1.5"), Some(1.5));
        assert_eq!(parse_density("steel"), None);
        assert_eq!(format_density(7850.0), "7850");
        assert_eq!(format_density(0.5), "0.5");
    }

    /// The question a delete asks names the bodies in every open part.
    #[test]
    fn the_delete_question_says_who_uses_it() {
        let q = |kind, users: &[(&str, usize)]| LookDeleteQuestion {
            kind,
            name: "Mild Steel".into(),
            shown: "Mild Steel".into(),
            users: users.iter().map(|(p, n)| ((*p).to_owned(), *n)).collect(),
        };
        let one = q(LookKind::Material, &[("Bracket", 1)]);
        assert_eq!(one.title(), "Delete Mild Steel?");
        assert_eq!(
            one.sentence(),
            "Used by 1 body in Bracket. That body will not have a material."
        );
        assert_eq!(
            q(LookKind::Material, &[("Bracket", 2), ("Housing", 1)]).sentence(),
            "Used by 3 bodies in 2 parts: Bracket and Housing. Those bodies will not have a material."
        );
        assert_eq!(
            q(LookKind::Finish, &[("Bracket", 2)]).sentence(),
            "Used by 2 bodies in Bracket. Those bodies will change back to Raw."
        );
    }

    // ------------------------------------- the part's own across parts

    fn app() -> AppState {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s
    }

    /// Opens the mock's sample part (a body, "Pad") from `path`.
    fn open(s: &mut AppState, path: &'static str) {
        s.worker.submit(move |k| {
            let info = block(k.doc_open(std::path::Path::new(path))).unwrap();
            KernelReply::ShowcaseBuilt {
                tree: block(k.doc_tree(info.id)).unwrap(),
                problem: None,
            }
        });
        s.settle();
    }

    fn run(s: &mut AppState, id: &str, args: Value) {
        use cad_commands::CommandHandler;
        let spec = s.commands.get(id).unwrap().id;
        s.execute(spec, args).unwrap();
        s.settle();
    }

    fn type_name(s: &mut AppState, text: &str) {
        let at = s.active_mut().unwrap();
        at.pane.typing.as_mut().expect("a name to type").buf =
            crate::text_field::TextField::new(text.to_owned(), false);
        assert!(s.text_input_chord("enter", None, "enter"));
        s.settle();
    }

    /// Each open part's one body's finish, by name, in tab order: kept
    /// by id.
    fn finishes(s: &AppState) -> Vec<Option<String>> {
        s.documents
            .iter()
            .flat_map(|d| {
                d.bodies()
                    .iter()
                    .map(|b| d.finish_of(b).map(|f| d.look_name(LookKind::Finish, f)))
            })
            .collect()
    }

    /// The open parts with bodies (the blank part the app starts with
    /// has none), in tab order.
    fn parts(s: &AppState) -> Vec<&OpenDocument> {
        s.documents
            .iter()
            .filter(|d| !d.bodies().is_empty())
            .collect()
    }

    /// Two parts, each with a body in the library's Gloss Paint: the
    /// second part showing. (Tab 0 is the blank part the app starts
    /// with.)
    fn two_parts_in_gloss_paint() -> AppState {
        let mut s = app();
        open(&mut s, "/tmp/first.vola");
        open(&mut s, "/tmp/second.vola");
        assert_eq!(parts(&s).len(), 2);
        for part in [1, 2] {
            run(&mut s, "window.show_tab", json!({ "part": part }));
            run(
                &mut s,
                "look.apply",
                json!({ "kind": "finish", "name": "Gloss Paint", "bodies": ["Pad"] }),
            );
        }
        let some = Some("Gloss Paint".to_owned());
        assert_eq!(finishes(&s), vec![some.clone(), some]);
        s
    }

    /// A change to one of the library's in one part is that part's own: the other part, and the library, keep the
    /// library's; its file keeps the part's own; Undo there touches
    /// nothing else.
    #[test]
    fn an_edit_in_one_part_leaves_the_others() {
        let mut s = two_parts_in_gloss_paint();
        let gloss = s.library.look_of(LookKind::Finish, "Gloss Paint").unwrap();
        run(
            &mut s,
            "look.set",
            json!({ "kind": "finish", "name": "Gloss Paint", "prop": "color", "value": "#204080" }),
        );
        // the finish each part's body has, by its id: the
        // part's own copy has an id of its own, its name the library's
        let look = |d: &OpenDocument| {
            let id = d.finish_of(&d.bodies()[0]).unwrap();
            d.library.look_of(LookKind::Finish, id).unwrap()
        };
        let (first, second) = (parts(&s)[0], parts(&s)[1]);
        assert_eq!(look(first), gloss, "the other part's");
        assert_eq!(look(second).color, Rgb([0x20, 0x40, 0x80]));
        let id = |d: &OpenDocument| d.finish_of(&d.bodies()[0]).unwrap().to_owned();
        assert_ne!(id(second), id(first), "a copy with an id of its own");
        assert_eq!(
            second.own_looks.from_of(LookKind::Finish, &id(second)),
            Some(id(first).as_str()),
            "linked to the library's"
        );
        assert_eq!(
            s.library.look_of(LookKind::Finish, "Gloss Paint"),
            Some(gloss)
        );
        assert_eq!(second.state.undo[0], "Edit Finish");
        assert_eq!(
            first.state.undo[0], "Apply Gloss Paint",
            "nothing done there"
        );
        let sections = s.part_sections(second);
        let own: Library =
            serde_json::from_value(sections[crate::files::section::OWN_LOOKS].clone()).unwrap();
        assert_eq!(own.names(LookKind::Finish), ["Gloss Paint"]);
        assert!(
            !s.part_sections(first)
                .contains_key(crate::files::section::OWN_LOOKS)
        );
        run(&mut s, "edit.undo", Value::Null);
        assert_eq!(look(parts(&s)[1]), gloss, "undone");
        assert_eq!(parts(&s)[0].state.undo[0], "Apply Gloss Paint");
    }

    /// One of the part's own its bodies use asks before it is deleted,
    /// saying how many; Esc keeps it, Enter deletes it
    /// from the bodies. One no body uses goes at once.
    #[test]
    fn a_delete_asks_who_uses_it() {
        let mut s = two_parts_in_gloss_paint();
        run(&mut s, "look.new", json!({ "kind": "finish" }));
        type_name(&mut s, "Racing Green");
        run(
            &mut s,
            "look.apply",
            json!({ "kind": "finish", "name": "Racing Green", "bodies": ["Pad"] }),
        );
        run(
            &mut s,
            "look.delete",
            json!({ "kind": "finish", "name": "Racing Green" }),
        );
        let q = s.look_question.clone().expect("asked");
        assert_eq!(
            q.sentence(),
            "Used by 1 body in second. That body will change back to Raw."
        );
        // the question takes the keys: Esc keeps it
        assert_eq!(s.modal_key("x", Some('x'), "x"), Some(true));
        assert!(s.look_question.is_some());
        assert_eq!(s.modal_key("escape", None, "escape"), Some(true));
        s.settle();
        assert!(s.look_question.is_none());
        assert!(
            s.active()
                .unwrap()
                .own_looks
                .finish("Racing Green")
                .is_some()
        );
        // Enter deletes it, from the body
        run(
            &mut s,
            "look.delete",
            json!({ "kind": "finish", "name": "Racing Green" }),
        );
        assert_eq!(s.modal_key("enter", None, "enter"), Some(true));
        s.settle();
        assert!(s.active().unwrap().own_looks.is_empty());
        assert_eq!(finishes(&s), vec![Some("Gloss Paint".to_owned()), None]);
        assert_eq!(s.active().unwrap().state.undo[0], "Delete Finish");
        // one nobody uses: at once
        run(&mut s, "look.new", json!({ "kind": "finish" }));
        type_name(&mut s, "Spare");
        run(
            &mut s,
            "look.delete",
            json!({ "kind": "finish", "name": "Spare" }),
        );
        assert!(s.look_question.is_none());
        assert!(s.active().unwrap().own_looks.is_empty());
    }

    /// A body's row selected: the properties pane is about the body, its
    /// volume asked of the engine once; a value clicked
    /// is copied, saying so until the next command.
    #[test]
    fn a_body_row_shows_the_body_and_values_copy() {
        let mut s = app();
        open(&mut s, "/tmp/first.vola");
        run(&mut s, "part.left_tab", json!({ "tab": "outliner" }));
        run(&mut s, "window.toggle_properties", Value::Null);
        run(&mut s, "selection.body", json!({ "body": "Pad" }));
        let d = s.active().unwrap();
        let whole: Vec<&str> = d
            .selected_whole_bodies()
            .iter()
            .map(|b| b.label.as_str())
            .collect();
        assert_eq!(whole, ["Boss-Extrude1"]);
        let r = d.evaluate.mass.as_ref().expect("measured");
        assert_eq!(r.bodies[0].volume, Some(1000.0), "the mock's cube");
        // the answer is kept: shown again, the body is not asked again
        s.worker.log.clear();
        run(&mut s, "selection.clear", Value::Null);
        run(&mut s, "selection.body", json!({ "body": "Pad" }));
        assert_eq!(s.worker.log, [], "asked once until the part changes");
        // the feature selected in the Features tab is the feature
        run(&mut s, "part.left_tab", json!({ "tab": "features" }));
        assert!(s.active().unwrap().selected_whole_bodies().is_empty());
        // a value copied: "Copied" for a moment, or until the next
        // command
        let copy = |s: &mut AppState| {
            use cad_commands::CommandHandler;
            let spec = s.commands.get("edit.copy_value").unwrap().id;
            s.execute(spec, json!({ "text": "1000 mm³", "key": "volume" }))
                .unwrap();
        };
        copy(&mut s);
        assert_eq!(s.clipboard_out.as_deref(), Some("1000 mm³"));
        assert!(s.just_copied("volume"));
        assert!(!s.just_copied("area"));
        s.tick(std::time::Instant::now() + std::time::Duration::from_secs(2));
        assert!(!s.just_copied("volume"), "for a moment");
        copy(&mut s);
        run(&mut s, "part.left_tab", json!({ "tab": "outliner" }));
        assert!(!s.just_copied("volume"), "until the next command");
    }
}
