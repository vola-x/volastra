//! An assembly's views: the left pane (its tree: the
//! components with their state and instance, each opened with the mates that take it, then the Mates folder;
//! and its variables), the Mate panel
//! floating over the view (the two
//! picks, the standard mates the picks take, Aligned or Anti-Aligned, the
//! distance or angle), the Insert Components list, and Isolate's pill.
//! Rows are built from the state ([`rows`]) so they test without a window.

use crate::app_state::AppState;
use crate::assembly_edit::{
    AssemblyTab, InnerPick, MATES_FOLDER, MateField, MateTool, mate_row_label,
};
use crate::targets::Named as _;
use cad_words::ui::assembly_panels as words;
// as the tree, the status bar and the right pane say them
pub use crate::assembly_edit::{definition_text, mate_icon};
use crate::controls::{Choice, Segment, Tone, choice_list, segmented};
use crate::drawing_panels::{TreeRow, row_toggle, tree_row};
use crate::kit::{c, command, ic};
use cad_core::assembly::{
    Component, ComponentBody, ComponentPattern, Datum, Definition, HiddenItem, InnerComponent,
    Mate, MateAlign, MateKind, MateRef, MateStatus, PartLink, PatternHow, is_hidden,
};
use cad_core::ids::ObjectName;
use cad_theme::Theme;
use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, px,
};
use serde_json::json;

/// What a row of the assembly's tree is.
#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    Component,
    Folder,
    Mate,
    /// A plane, axis or the origin of a component, or the assembly's own.
    Datum,
    /// What is inside a component, a part in a sub-assembly or a body of a
    /// part: opened and hidden from here, not moved (rigid,
    /// .14.9). A click takes the top-level component it is in.
    Inner,
    /// A component pattern, its copies under it.
    Pattern,
    /// A folder the user made of components or of mates.
    UserFolder,
    /// A finish the assembly gives a face of a component (prkn.3), under the
    /// body it is on: B1's row, its chip, ×, a lost one's Re-attach.
    FaceFinish,
}

/// The key in `OpenDocument::expanded` of `owner`'s Origin row, open to
/// show its axes (a component's own row opens on its name).
pub fn origin_key(owner: &ObjectName) -> ObjectName {
    ObjectName::from(format!("__origin:{owner}").as_str())
}

/// The key in `OpenDocument::expanded` of the folder under `component`'s
/// row listing the mates that take it, "Mates in Assembly1": closed until opened, as the component is.
pub fn mates_key(component: &ObjectName) -> ObjectName {
    ObjectName::from(format!("__mates:{component}").as_str())
}

/// One row as the tree shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: RowKind,
    pub depth: usize,
    pub icon: &'static str,
    /// The state before the name: `(f)`, `(-)`, `(+)`.
    pub prefix: &'static str,
    pub label: String,
    pub object: Option<ObjectName>,
    pub selected: bool,
    pub hidden: bool,
    pub error: bool,
    /// Its part not found: in the warning colour a drawing's missing
    /// model has, with Locate….
    pub missing: bool,
    /// After the name, faint: why it is in error, or a count.
    pub note: Option<String>,
    pub closed: bool,
    /// A datum row's plane, axis or origin, and whose.
    pub datum: Option<MateRef>,
    /// Opens and closes (its chevron): the key it keeps in
    /// `OpenDocument::expanded`.
    pub toggle: Option<ObjectName>,
    /// An [`RowKind::Inner`] row's own.
    pub inner: Option<InnerRow>,
    /// A component's: the state of its part it shows, where that is not the
    /// part's default.
    pub tag: Option<String>,
    /// A component's: the finish set over its part's in the state showing
    /// (`None` inside: Raw), drawn as a ringed chip.
    pub finish_here: Option<Option<String>>,
    /// A component's: the configuration of its part it uses, where its
    /// part has more than one: a click lists them.
    pub configuration: Option<String>,
    /// That configuration is one its part no longer has, the part's default
    /// used in its place: the pill says so, lit.
    pub configuration_missing: bool,
    /// A component's: drawn Fast, a coarser mesh, marked
    /// so what is not at Normal shows in the tree.
    pub mesh_fast: bool,
    /// A sub-assembly's: what is inside it moves in this assembly, marked so, as
    /// one is rigid until made flexible.
    pub flexible: bool,
    /// What it is, is kept in the file of the assembly it is in: tagged Virtual.
    pub virtual_: bool,
    /// A component's: made transparent, tagged so, its row
    /// the one place it can be clicked to make it opaque again.
    pub see_through: bool,
    /// A body component's: the part it is a body of, a tag after
    /// its name.
    pub part_of: Option<String>,
    /// Its part no longer has its body: drawn and said in the warning colour,
    /// with nothing to locate (the part's file is found).
    pub body_missing: bool,
    /// A component of an algorithmic part's: its set's pill, a click opening its arguments.
    pub arguments: Option<crate::app_component_args::ArgsPill>,
    /// A [`RowKind::FaceFinish`] row's face, by its reference through the
    /// component (`object`).
    pub face_finish: Option<String>,
    /// A mate's: its two sides after its name, and the whole with the
    /// components for its tooltip.
    pub detail: Option<(String, String)>,
    /// A folder the user made: its row, among the components
    /// or in the Mates folder.
    pub user_folder: Option<cad_core::folders::FolderId>,
    /// In that folder: a component's rows (all under it) or a mate's.
    pub in_folder: Option<cad_core::folders::FolderId>,
    /// A closed folder's row over something selected in it:
    /// lit as the Features tree lights one, not selected, which is the
    /// folder itself.
    pub related: bool,
}

/// What an [`RowKind::Inner`] row is.
#[derive(Clone, Debug, PartialEq)]
pub struct InnerRow {
    /// The top-level component it is in: what a click takes while a tool is at
    /// work, which works on whole components.
    pub top: ObjectName,
    /// The part or sub-assembly a double-click opens.
    pub part: PartLink,
    /// What its eye hides or shows, in this assembly alone.
    pub item: HiddenItem,
    /// It is hidden itself, not only for being inside something hidden: its
    /// eye brings it back. Only inside something hidden, it has no eye.
    pub hidden_itself: bool,
}

fn component_row(c: &Component, selected: bool, closed: bool) -> Row {
    Row {
        kind: RowKind::Component,
        depth: 0,
        icon: if c.sub.is_some() {
            "start-assembly"
        } else {
            "part"
        },
        prefix: c.prefix(),
        label: c.display_name(),
        object: Some(c.name.clone()),
        selected,
        // left out of the configuration showing, or suppressed: faint, and said
        hidden: !c.visible || c.out(),
        error: c.over,
        missing: c.part.missing,
        // suppressed in the configuration showing, or by its own flag:
        // one word
        note: if c.part.missing {
            Some(words::MISSING_TAG.text().to_owned())
        } else {
            c.out().then(|| words::SUPPRESSED_TAG.text().to_owned())
        },
        closed,
        datum: None,
        // its planes, axes and origin under it, and what is
        // in it
        toggle: Some(c.name.clone()),
        inner: None,
        tag: None,
        finish_here: None,
        configuration: None,
        configuration_missing: false,
        part_of: None,
        body_missing: false,
        arguments: None,
        mesh_fast: c.mesh == cad_core::assembly::MeshLevel::Fast,
        flexible: c.part.flexible.is_some(),
        virtual_: c.part.inside,
        see_through: false,
        face_finish: None,
        detail: None,
        user_folder: None,
        in_folder: None,
        related: false,
    }
}

/// A component pattern's row: its copies folded under it, closed until
/// opened, so a pattern of hundreds is one row.
fn pattern_row(p: &ComponentPattern, selected: bool, closed: bool) -> Row {
    Row {
        kind: RowKind::Pattern,
        depth: 0,
        icon: pattern_icon(&p.how),
        prefix: "",
        label: p.label.clone(),
        object: Some(p.name.clone()),
        selected,
        hidden: false,
        error: p.problem.is_some(),
        missing: false,
        // its direction gone from its part: its copies stay where they were
        note: p
            .problem
            .as_ref()
            .map(|_| words::PICK_A_DIRECTION.text().to_owned()),
        closed,
        datum: None,
        toggle: Some(p.name.clone()),
        inner: None,
        tag: None,
        finish_here: None,
        configuration: None,
        configuration_missing: false,
        part_of: None,
        body_missing: false,
        arguments: None,
        mesh_fast: false,
        flexible: false,
        virtual_: false,
        see_through: false,
        face_finish: None,
        detail: None,
        user_folder: None,
        in_folder: None,
        related: false,
    }
}

/// A component pattern's icon: in a row, or round an axis.
pub fn pattern_icon(how: &PatternHow) -> &'static str {
    match how {
        PatternHow::Linear { .. } => "component-linear-pattern",
        PatternHow::Circular { .. } => "component-circular-pattern",
    }
}

/// What a row inside a component reads from it.
struct InnerRows<'a> {
    top: &'a Component,
    expanded: &'a dyn Fn(&ObjectName) -> bool,
    picks: &'a [InnerPick],
    /// What the states down through it hide in it, each with the state's
    /// name: such a row is hidden "by" it, with no
    /// eye, and so is what is inside it.
    by_state: &'a [(HiddenItem, String)],
    /// Just those, as [`is_hidden`] reads them.
    state_hides: &'a [HiddenItem],
    /// The state a part or sub-assembly in it shows where that is not its
    /// default, by the way to it.
    tags: &'a [(Vec<ObjectName>, String)],
    /// Finishes this assembly sets on its part's bodies in the state showing
    /// (prkn.3), by lasting id (`None`: Raw).
    body_finishes: Option<&'a std::collections::BTreeMap<ObjectName, Option<String>>>,
    /// The face finishes this assembly gives its faces, each under its body.
    faces: &'a [crate::app_state::face_finishes::ComponentFaceRow],
}

/// The key in `OpenDocument::expanded` of the row at `way` inside `top`.
pub fn inner_key(top: &ObjectName, way: &[ObjectName]) -> ObjectName {
    let names: Vec<&str> = way.iter().map(|n| n.as_str()).collect();
    ObjectName::from(format!("__inner:{top}/{}", names.join("/")).as_str())
}

impl InnerRows<'_> {
    /// The state that hides `item` itself, if one does.
    fn hidden_by(&self, item: &HiddenItem) -> Option<&str> {
        self.by_state
            .iter()
            .find(|(h, _)| h == item)
            .map(|(_, n)| n.as_str())
    }

    fn picked(&self, item: &HiddenItem) -> bool {
        self.picks
            .iter()
            .any(|p| p.component == self.top.name && &p.item == item)
    }

    /// What is inside a sub-assembly, at `depth`, those open with what is in
    /// them; each row's key says the way to it.
    /// `moves`: they move in this assembly, each of those they are in being
    /// flexible.
    fn parts(
        &self,
        list: &[InnerComponent],
        way: &[ObjectName],
        moves: bool,
        depth: usize,
        out: &mut Vec<Row>,
    ) {
        for i in list {
            let mut here = way.to_vec();
            here.push(i.name.clone());
            let key = inner_key(&self.top.name, &here);
            let flexible = moves && i.part.flexible.is_some();
            let opens = i.sub.is_some() || !i.own_bodies.is_empty();
            let open = opens && (self.expanded)(&key);
            let item = HiddenItem {
                path: here.clone(),
                body: None,
            };
            let hidden_itself = self.top.hidden.contains(&item);
            let by = self.hidden_by(&item);
            out.push(Row {
                kind: RowKind::Inner,
                depth,
                icon: if i.sub.is_some() {
                    "start-assembly"
                } else {
                    "part"
                },
                prefix: "",
                label: i.display_name(),
                object: None,
                selected: self.picked(&item),
                hidden: i.suppressed
                    || is_hidden(&self.top.hidden, &here, None)
                    || is_hidden(self.state_hides, &here, None),
                error: false,
                missing: i.part.missing,
                note: if i.suppressed {
                    // suppressed in the sub-assembly
                    Some(words::SUPPRESSED_TAG.text().to_owned())
                } else if i.part.missing {
                    Some(words::MISSING_TAG.text().to_owned())
                } else {
                    by.filter(|_| !hidden_itself)
                        .map(|s| words::by_s(&s).to_string())
                },
                closed: !open,
                datum: None,
                toggle: opens.then_some(key),
                inner: Some(InnerRow {
                    top: self.top.name.clone(),
                    part: i.part.clone(),
                    item,
                    hidden_itself,
                }),
                tag: self
                    .tags
                    .iter()
                    .find(|(p, _)| p == &here)
                    .map(|(_, t)| t.clone()),
                finish_here: None,
                configuration: None,
                configuration_missing: false,
                part_of: None,
                body_missing: false,
                arguments: None,
                mesh_fast: false,
                flexible,
                virtual_: i.part.inside,
                see_through: false,
                face_finish: None,
                detail: None,
                user_folder: None,
                in_folder: None,
                related: false,
            });
            if !open {
                continue;
            }
            if let Some(sub) = &i.sub {
                self.parts(sub, &here, flexible, depth + 1, out);
            }
            self.bodies(&i.own_bodies, &i.part, &here, depth + 1, out);
        }
    }

    /// A part's bodies, at `depth`; `way` is where the part is.
    fn bodies(
        &self,
        list: &[ComponentBody],
        part: &PartLink,
        way: &[ObjectName],
        depth: usize,
        out: &mut Vec<Row>,
    ) {
        for b in list {
            let item = HiddenItem {
                path: way.to_vec(),
                body: Some(b.name.clone()),
            };
            let hidden_itself = self.top.hidden.contains(&item);
            // a state hides it: hidden by it, its own eye only for a hide of
            // this use's
            let by = self.hidden_by(&item);
            out.push(Row {
                kind: RowKind::Inner,
                depth,
                icon: if b.surface { "surface" } else { "solid" },
                prefix: "",
                label: b.label.clone(),
                object: None,
                selected: self.picked(&item),
                hidden: by.is_some()
                    || is_hidden(&self.top.hidden, way, Some(&b.name))
                    || is_hidden(self.state_hides, way, Some(&b.name)),
                error: false,
                missing: false,
                note: by
                    .filter(|_| !hidden_itself)
                    .map(|s| words::by_s(&s).to_string()),
                closed: true,
                datum: None,
                toggle: None,
                inner: Some(InnerRow {
                    top: self.top.name.clone(),
                    part: part.clone(),
                    item,
                    hidden_itself,
                }),
                tag: None,
                // a finish set on it here (prkn.3), the top part's alone
                finish_here: way
                    .is_empty()
                    .then(|| self.body_finishes.and_then(|m| m.get(&b.name)).cloned())
                    .flatten(),
                configuration: None,
                configuration_missing: false,
                part_of: None,
                body_missing: false,
                arguments: None,
                mesh_fast: false,
                flexible: false,
                virtual_: false,
                see_through: false,
                face_finish: None,
                detail: None,
                user_folder: None,
                in_folder: None,
                related: false,
            });
            if way.is_empty() {
                let hidden = out.last().is_some_and(|r| r.hidden);
                let label = b.label.clone();
                let mine: Vec<_> = self
                    .faces
                    .iter()
                    .filter(|f| f.body.as_ref() == Some(&b.name))
                    .collect();
                let many = mine.len() > 1;
                for (i, f) in mine.into_iter().enumerate() {
                    out.push(self.face_row(
                        f,
                        depth + 1,
                        hidden,
                        if many {
                            words::face_i_of_label(&(i + 1), &label).to_string()
                        } else {
                            words::face_of_label(&label).to_string()
                        },
                    ));
                }
            }
        }
        // lost, or not found yet: after the bodies
        if way.is_empty() {
            for f in self.faces.iter().filter(|f| f.body.is_none()) {
                let label = if f.lost {
                    words::FACE_LOST.text()
                } else {
                    words::FACE.text()
                };
                out.push(self.face_row(f, depth, false, label.to_owned()));
            }
        }
    }

    /// A face finish's row (prkn.3).
    fn face_row(
        &self,
        f: &crate::app_state::face_finishes::ComponentFaceRow,
        depth: usize,
        hidden: bool,
        label: String,
    ) -> Row {
        Row {
            kind: RowKind::FaceFinish,
            depth,
            icon: if f.lost { "warn" } else { "select-faces" },
            prefix: "",
            label,
            object: Some(self.top.name.clone()),
            selected: f.selected,
            hidden,
            error: false,
            missing: false,
            note: None,
            closed: true,
            datum: None,
            toggle: None,
            inner: None,
            tag: None,
            finish_here: None,
            configuration: None,
            configuration_missing: false,
            part_of: None,
            body_missing: false,
            mesh_fast: false,
            flexible: false,
            virtual_: false,
            see_through: false,
            arguments: None,
            face_finish: Some(f.face.clone()),
            detail: None,
            user_folder: None,
            in_folder: None,
            related: false,
        }
    }
}

/// `owner`'s planes, the origin, and (the origin open) its axes, at
/// `depth`; `picked` says which are picked.
/// The row of an origin (an assembly's own, or a component's).
fn is_origin_row(r: &Row) -> bool {
    r.kind == RowKind::Datum
        && r.datum
            .as_ref()
            .is_some_and(|m| m.datum == Some(Datum::Origin))
}

fn datum_rows(
    owner: &ObjectName,
    depth: usize,
    origin_open: bool,
    picked: &dyn Fn(&MateRef) -> bool,
) -> Vec<Row> {
    let mut out = Vec::new();
    for d in Datum::ALL {
        if d.is_axis() && !origin_open {
            continue;
        }
        let r = MateRef::datum(owner.as_str(), d);
        out.push(Row {
            kind: RowKind::Datum,
            depth: if d.is_axis() { depth + 1 } else { depth },
            icon: if d.plane().is_some() {
                "plane"
            } else if d.is_axis() {
                "axis"
            } else {
                "origin"
            },
            prefix: "",
            label: d.shown_name(),
            object: None,
            selected: picked(&r),
            hidden: false,
            error: false,
            missing: false,
            note: None,
            closed: !origin_open,
            toggle: (d == Datum::Origin).then(|| origin_key(owner)),
            datum: Some(r),
            inner: None,
            tag: None,
            finish_here: None,
            configuration: None,
            configuration_missing: false,
            part_of: None,
            body_missing: false,
            arguments: None,
            mesh_fast: false,
            flexible: false,
            virtual_: false,
            see_through: false,
            face_finish: None,
            detail: None,
            user_folder: None,
            in_folder: None,
            related: false,
        });
    }
    out
}

/// A mate's row, at `depth`: in the Mates folder, or again in the folder
/// of a component it takes.
fn mate_row(m: &Mate, depth: usize, label: String, selected: bool) -> Row {
    let (error, note) = match &m.status {
        MateStatus::Ok => (false, None),
        MateStatus::Redundant => (false, Some("redundant".to_owned())),
        MateStatus::Conflicting => (true, Some("over-defines".to_owned())),
        MateStatus::Broken { .. } => (true, Some("broken".to_owned())),
    };
    Row {
        kind: RowKind::Mate,
        depth,
        icon: mate_icon(m.kind),
        prefix: "",
        label,
        object: Some(m.name.clone()),
        selected,
        hidden: m.suppressed,
        error,
        missing: false,
        note: if m.left_out || m.suppressed {
            Some(words::SUPPRESSED_TAG.text().to_owned())
        } else {
            note
        },
        closed: false,
        datum: None,
        toggle: None,
        inner: None,
        tag: None,
        finish_here: None,
        configuration: None,
        configuration_missing: false,
        part_of: None,
        body_missing: false,
        arguments: None,
        mesh_fast: false,
        flexible: false,
        virtual_: false,
        see_through: false,
        face_finish: None,
        detail: None,
        user_folder: None,
        in_folder: None,
        related: false,
    }
}

/// A folder's row: the Mates folder, or a component's folder of its mates.
fn mates_folder_row(label: String, key: ObjectName, depth: usize, n: usize, closed: bool) -> Row {
    Row {
        kind: RowKind::Folder,
        depth,
        icon: "mate",
        prefix: "",
        label,
        object: Some(key),
        selected: false,
        hidden: false,
        error: false,
        missing: false,
        note: Some(n.to_string()),
        closed,
        datum: None,
        toggle: None,
        inner: None,
        tag: None,
        finish_here: None,
        configuration: None,
        configuration_missing: false,
        part_of: None,
        body_missing: false,
        arguments: None,
        mesh_fast: false,
        flexible: false,
        virtual_: false,
        see_through: false,
        face_finish: None,
        detail: None,
        user_folder: None,
        in_folder: None,
        related: false,
    }
}

/// A mate's row typed in by Rename is the Mates folder's alone: the same
/// mate listed again under a component it takes selects, lights and edits
/// as it does there, and one field for one name is enough.
fn renamed_here(r: &Row) -> bool {
    r.kind != RowKind::Mate || r.depth == 1 || r.in_folder.is_some()
}

/// What a Shift-click on `to` in the tree ranges over: the
/// rows of its kind as they are listed, components and patterns or mates,
/// each once (a mate is listed again under each component it takes), never
/// a folder, a datum or what is inside a component. Empty where `to` is
/// none of those.
pub fn range_order(state: &AppState, to: &ObjectName) -> Vec<ObjectName> {
    let rows = rows(state);
    let kind = |k: &RowKind| match k {
        RowKind::Component | RowKind::Pattern => Some(0),
        RowKind::Mate => Some(1),
        _ => None,
    };
    let Some(of) = rows
        .iter()
        .find(|r| r.object.as_ref() == Some(to))
        .and_then(|r| kind(&r.kind))
    else {
        return vec![];
    };
    let mut seen = std::collections::HashSet::new();
    rows.into_iter()
        .filter(|r| kind(&r.kind) == Some(of))
        .filter_map(|r| r.object)
        .filter(|o| seen.insert(o.clone()))
        .collect()
}

/// The tree: components in the order inserted, each opened with the mates
/// that take it first ("Mates in Assembly1"),
/// then the Mates folder with every mate.
pub fn rows(state: &AppState) -> Vec<Row> {
    let Some(d) = state.active() else {
        return vec![];
    };
    let Some(a) = &d.state.assembly else {
        return vec![];
    };
    // looked up once a render, not once a row
    let selected: std::collections::HashSet<&ObjectName> =
        d.selection.items.iter().map(|i| &i.object).collect();
    let picked = |n: &ObjectName| selected.contains(n);
    let transparent = |n: &ObjectName| {
        d.assembly
            .as_ref()
            .is_some_and(|v| v.transparent.contains(n))
    };
    let mut names: std::collections::HashMap<&ObjectName, String> = a
        .components
        .iter()
        .map(|c| (&c.name, c.display_name()))
        .collect();
    // a mate to the assembly's own planes names the assembly
    names.insert(&a.name, a.label.clone());
    // the planes, axes and origins picked: by the Mate tool, or before it
    let v = d.assembly.as_ref();
    let datum_picked = |r: &MateRef| {
        v.is_some_and(|v| {
            v.datum_picks.contains(r) || v.mate.as_ref().is_some_and(|t| t.picks.contains(r))
        })
    };
    // what a mate's two sides are, after its name
    let no_entities = Default::default();
    let entities = v.map_or(&no_entities, |v| &v.entities);
    let detail = |m: &Mate| {
        crate::assembly_edit::mate_detail(m, entities, d.units, |c| names.get(c).cloned())
    };
    // the assembly's own planes and origin first
    // them
    let mut out: Vec<Row> = datum_rows(
        &a.name,
        1,
        d.expanded.contains(&origin_key(&a.name)),
        &datum_picked,
    );
    // its origin hidden, and the axes through it (Toggle Origin)
    if v.is_some_and(|v| v.origin_hidden) {
        let of_origin = |r: &Row| {
            r.datum
                .as_ref()
                .and_then(|m| m.datum)
                .is_some_and(|d| d == Datum::Origin || d.is_axis())
        };
        for r in out.iter_mut().filter(|r| of_origin(r)) {
            r.hidden = true;
        }
    }
    let showing = d.state_showing();
    // a pattern's copies are listed under it, not among the components: grouped once, before any row's work
    let mut copies: std::collections::HashMap<&ObjectName, Vec<&Component>> =
        std::collections::HashMap::new();
    for c in &a.components {
        if let Some(x) = &c.pattern {
            copies.entry(&x.pattern).or_default().push(c);
        }
    }
    for c in &a.components {
        if c.pattern.is_some() {
            continue;
        }
        let open = d.expanded.contains(&c.name);
        let mut row = component_row(c, picked(&c.name), !open);
        row.see_through = transparent(&c.name);
        // the state of its part it shows, and a finish set over its part's
        row.tag = d.part_state_tag(c);
        row.finish_here = showing.finish_over(&c.name, None).cloned();
        // one body of its part: the part after its name,
        // and said where the part no longer has the body
        if c.body.is_some() {
            row.part_of = Some(c.part.label.clone());
        }
        if let Some(body) = &c.missing_body {
            row.body_missing = true;
            row.note = Some(words::missing_body(&body).to_string());
        }
        match &c.missing_configuration {
            // its part no longer has the one it names: said, by name where
            // the assembly saw it
            Some(name) => {
                row.configuration = Some(if name.is_empty() {
                    words::MISSING_CONFIGURATION.text().to_owned()
                } else {
                    words::missing_name(&name).to_string()
                });
                row.configuration_missing = true;
            }
            None => {
                row.configuration = d
                    .use_of(c)
                    .and_then(|l| l.configuration_name())
                    .map(str::to_owned);
            }
        }
        // an algorithmic part's set: its part number, or
        // where it fails, the row then in the error colour
        if let Some(set) = d.use_of(c).and_then(|l| l.algo.as_ref()) {
            let pill = crate::app_component_args::ArgsPill::of(set);
            row.icon = "algo-part";
            row.error |= pill.failed.is_some();
            row.arguments = Some(pill);
        }
        out.push(row);
        let first_inner = out.len();
        if open {
            // the mates that take it, first; all
            // of them stay in the Mates folder too
            let takes = |m: &&Mate| m.first.component == c.name || m.second.component == c.name;
            let n = a.mates.iter().filter(takes).count();
            if n > 0 {
                let key = mates_key(&c.name);
                let closed = !d.expanded.contains(&key);
                out.push(mates_folder_row(
                    words::mates_in_label(&a.label).to_string(),
                    key,
                    1,
                    n,
                    closed,
                ));
                if !closed {
                    out.extend(a.mates.iter().filter(takes).map(|m| {
                        let mut row = mate_row(
                            m,
                            2,
                            mate_row_label(m, |c| names.get(c).cloned()),
                            picked(&m.name),
                        );
                        row.detail = Some(detail(m));
                        row
                    }));
                }
            }
            out.extend(datum_rows(
                &c.name,
                1,
                d.expanded.contains(&origin_key(&c.name)),
                &datum_picked,
            ));
            let open_ones = |key: &ObjectName| d.expanded.contains(key);
            let drawn = d.drawn_of(c).unwrap_or_default();
            let state_hides: Vec<HiddenItem> =
                drawn.hidden.iter().map(|(h, _)| h.clone()).collect();
            let face_rows = match c.sub {
                Some(_) => vec![],
                None => crate::app_state::face_finishes::component_face_rows(d, &c.name),
            };
            let inside = InnerRows {
                top: c,
                expanded: &open_ones,
                picks: v.map_or(&[], |v| &v.inner_picks),
                by_state: &drawn.hidden,
                state_hides: &state_hides,
                tags: &drawn.tags,
                body_finishes: showing.body_finishes.get(&c.name),
                faces: &face_rows,
            };
            if let Some(sub) = &c.sub {
                inside.parts(sub, &[], c.part.flexible.is_some(), 1, &mut out);
            }
            inside.bodies(&c.own_bodies, &c.part, &[], 1, &mut out);
            // suppressed: what is in it is faint with it
            if c.out() {
                for r in &mut out[first_inner..] {
                    r.hidden = true;
                }
            }
        }
    }
    for p in &a.patterns {
        let closed = !d.expanded.contains(&p.name);
        let mut row = pattern_row(p, picked(&p.name), closed);
        // faint once every copy it makes is hidden
        row.hidden = copies
            .get(&p.name)
            .is_some_and(|l| !l.is_empty() && l.iter().all(|c| !c.visible));
        out.push(row);
        if closed {
            continue;
        }
        let mut list = copies.remove(&p.name).unwrap_or_default();
        // by seed, then as far along as each is
        list.sort_by_key(|c| {
            let x = c.pattern.as_ref().expect("a copy");
            (p.seeds.iter().position(|s| s == &x.seed), x.index)
        });
        for c in list {
            let mut row = component_row(c, picked(&c.name), true);
            row.see_through = transparent(&c.name);
            row.depth = 1;
            // its pattern places it: not (f), and nothing inside opened here
            row.prefix = "";
            row.toggle = None;
            row.finish_here = showing.finish_over(&c.name, c.seed()).cloned();
            out.push(row);
        }
    }
    let closed = !d.expanded.contains(&ObjectName::from(MATES_FOLDER));
    out.push(mates_folder_row(
        words::MATES.text().into(),
        ObjectName::from(MATES_FOLDER),
        0,
        a.mates.len(),
        closed,
    ));
    if !closed {
        out.extend(a.mates.iter().map(|m| {
            let mut row = mate_row(
                m,
                1,
                mate_row_label(m, |c| names.get(c).cloned()),
                picked(&m.name),
            );
            row.detail = Some(detail(m));
            row
        }));
    }
    fold_into_folders(d, out)
}

/// The tree's rows put in the folders the user made: a
/// folder of components where its first component is, one of mates in the
/// Mates folder where its first mate is; what it holds one step in under it
/// while open, none of it while closed, the folder's row lit (`related`)
/// where something of it is selected.
fn fold_into_folders(d: &crate::app_state::OpenDocument, rows: Vec<Row>) -> Vec<Row> {
    use crate::app_state::folders::folder_key;
    use cad_core::folders::FolderTree;
    if d.folders.is_empty() {
        return rows;
    }
    let comps = d.folder_order(FolderTree::Components);
    let mates = d.folder_order(FolderTree::Mates);
    let cspans = d.folders.spans(FolderTree::Components, &comps);
    let mspans = d.folders.spans(FolderTree::Mates, &mates);
    if cspans.is_empty() && mspans.is_empty() {
        return rows;
    }
    let place = |order: &[ObjectName], o: &ObjectName| order.iter().position(|n| n == o);
    let mates_folder = ObjectName::from(MATES_FOLDER);
    let mut in_mates = false;
    let mut out: Vec<Row> = Vec::with_capacity(rows.len() + cspans.len() + mspans.len());
    // the folder these rows are in: its id, whether open, its row's place
    let mut current: Option<(cad_core::folders::FolderId, bool, usize)> = None;
    for mut row in rows {
        if row.kind == RowKind::Folder && row.object.as_ref() == Some(&mates_folder) {
            in_mates = true;
            current = None;
            out.push(row);
            continue;
        }
        let base = usize::from(in_mates);
        if row.depth <= base {
            current = None;
            let (kind, order, spans) = if in_mates {
                (RowKind::Mate, &mates, &mspans)
            } else {
                (RowKind::Component, &comps, &cspans)
            };
            let span = (row.kind == kind)
                .then(|| row.object.as_ref().and_then(|o| place(order, o)))
                .flatten()
                .and_then(|i| spans.iter().find(|s| s.holds(i)).copied());
            if let Some(s) = span {
                match out.iter().rposition(|r| r.user_folder == Some(s.id)) {
                    Some(at) => current = Some((s.id, !out[at].closed, at)),
                    None => {
                        let open = d.expanded.contains(&folder_key(s.id));
                        let name = d
                            .folders
                            .get(s.id)
                            .map(|f| f.name.clone())
                            .unwrap_or_default();
                        out.push(Row {
                            kind: RowKind::UserFolder,
                            depth: base,
                            icon: "folder",
                            prefix: "",
                            label: name,
                            object: Some(folder_key(s.id)),
                            selected: d.folder_selected() == Some(s.id),
                            hidden: false,
                            error: false,
                            missing: false,
                            note: Some(s.len().to_string()),
                            closed: !open,
                            datum: None,
                            toggle: Some(folder_key(s.id)),
                            inner: None,
                            tag: None,
                            finish_here: None,
                            configuration: None,
                            configuration_missing: false,
                            part_of: None,
                            body_missing: false,
                            arguments: None,
                            mesh_fast: false,
                            flexible: false,
                            virtual_: false,
                            see_through: false,
                            face_finish: None,
                            detail: None,
                            user_folder: Some(s.id),
                            in_folder: None,
                            related: false,
                        });
                        current = Some((s.id, open, out.len() - 1));
                    }
                }
                // the component or mate itself is in it; what is under it
                // only follows
                row.in_folder = Some(s.id);
            }
        }
        match current {
            Some((_, true, _)) => {
                row.depth += 1;
                out.push(row);
            }
            Some((_, false, at)) => {
                if row.selected {
                    out[at].related = true;
                }
            }
            None => out.push(row),
        }
    }
    out
}

/// The left pane: Assembly | Variables.
pub fn left_pane(state_entity: &Entity<AppState>, state: &AppState) -> impl IntoElement {
    let t = &state.theme;
    // the part's Variables tab is the assembly's too (one machinery)
    let tab = match state.active().map(|d| d.left_tab) {
        Some(crate::feature_tree::PartTab::Variables) => AssemblyTab::Variables,
        _ => AssemblyTab::Assembly,
    };
    let st = state_entity.clone();
    let tabs = segmented(
        "assembly-left-tabs",
        t,
        Tone::Pane,
        vec![
            Segment::new(AssemblyTab::Assembly, words::ASSEMBLY.text()),
            Segment::new(AssemblyTab::Variables, words::VARIABLES.text()),
        ],
        Some(&tab),
        move |tab, _, cx| {
            let arg = match tab {
                AssemblyTab::Assembly => "assembly",
                AssemblyTab::Variables => "variables",
            };
            st.update(cx, |s, cx| {
                s.run("assembly.left_tab", json!({ "tab": arg }));
                cx.notify();
            });
        },
    )
    .flex_1();
    let body = match tab {
        AssemblyTab::Assembly => tree(state_entity, state).into_any_element(),
        AssemblyTab::Variables => crate::variables_panel::pane(state_entity, state),
    };
    div()
        .w(px(state.settings.left_pane))
        .flex_none()
        .flex()
        .flex_col()
        .bg(c(t.ui.bg_surface))
        .rounded(crate::kit::radius(10.))
        .overflow_hidden()
        .child(
            div()
                .flex_none()
                .min_h(crate::kit::dense(40.))
                .px(crate::kit::dense(8.))
                .py(crate::kit::dense(6.))
                .flex()
                .items_center()
                .child(tabs),
        )
        .child(body)
}

pub(crate) fn tree(state_entity: &Entity<AppState>, state: &AppState) -> impl IntoElement {
    let t = &state.theme;
    let pane_w = state.panel_w.get();
    let d = state.active();
    let a = d.and_then(|d| d.state.assembly.as_ref());
    let (pane, scroll) = crate::controls::scroll_y_in("assembly-tree-scroll", d.map(|d| d.id));
    let rows = rows(state);
    // Only the rows in view are built: a big
    // assembly's hundreds of components and mates cost a screen a render,
    // not all of them. Every row is a tree row's height; the assembly's
    // own row and the padding over it come first.
    let pitch = crate::kit::dense_f(26.) + 2.0 * crate::kit::dense_f(0.5);
    let empty = a.is_none_or(|a| a.components.is_empty());
    let lead = crate::kit::dense_f(4.) + pitch;
    let (range, above, below) = if empty {
        (0..rows.len() + 1, 0.0, 0.0)
    } else {
        let tops = crate::controls::tops_of(
            std::iter::once(lead).chain(std::iter::repeat_n(pitch, rows.len())),
        );
        // the component clicked in the view, or just put in, or what is
        // inside one: its row in the middle, once
        if let Some(d) = d
            && let Some(i) = (d.pane.tree_follow.borrow_mut().take())
                .and_then(|target| follow_row(d, &rows, &target))
                .or_else(|| {
                    let p = d.assembly.as_ref()?.follow_inner.borrow_mut().take()?;
                    rows.iter().position(|r| {
                        let inner = r.inner.as_ref();
                        inner.is_some_and(|i| i.top == p.component && i.item == p.item)
                    })
                })
        {
            let total = tops.last().copied().unwrap_or(0.);
            crate::controls::centre(&scroll, tops[i + 1], tops[i + 2], total);
        }
        crate::controls::rows_in_view(&scroll, &tops)
    };
    let mut list = div()
        .flex()
        .flex_col()
        .pb(crate::kit::dense(4.))
        .child(div().flex_none().h(px(above)));
    // the assembly itself at the top
    if let (Some(d), Some(a)) = (d, a)
        && range.start == 0
    {
        // short beside the name; the status bar says which mates, and what
        // is lost
        let (text, bad) = match &a.definition {
            // its file still on its way: what it holds is not known
            _ if d.opening.is_some() => (String::new(), false),
            _ if crate::assembly_edit::lost_text(a).is_some() => {
                (words::ERRORS.text().to_owned(), true)
            }
            Definition::Over { .. } => (words::OVER_DEFINED.text().to_owned(), true),
            Definition::Failed { .. } => (words::NOT_SOLVED.text().to_owned(), true),
            _ => definition_text(a),
        };
        let mut top = TreeRow::new(
            "asm-top".into(),
            0,
            ic("start-assembly", 13., t.ui.text_muted).into_any_element(),
            d.state.label.clone(),
        );
        top.pane_w = pane_w;
        // what is wrong is a word or two and stays whole; how far it is
        // defined is cut short before the name is
        let wrong = bad.then(|| text.clone());
        if !bad && !text.is_empty() {
            top.detail = Some((text.clone(), text));
            top.detail_end = true;
        }
        top.meta = Some(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .children(wrong.map(|text| div().text_color(c(t.ui.error)).child(text)))
                // its state and lock in the PDM
                .children(crate::pdm_doc_views::tree_mark(state_entity, state))
                .into_any_element(),
        );
        list = list
            .child(div().flex_none().h(crate::kit::dense(4.)))
            .child(tree_row(state_entity, t, top));
    }
    if a.is_some_and(|a| a.components.is_empty()) && d.is_some_and(|d| d.opening.is_none()) {
        list = list.child(
            div()
                .flex()
                .px(crate::kit::dense(14.))
                .py(crate::kit::dense(10.))
                .child(small_button(
                    state_entity,
                    t,
                    "asm-insert-empty",
                    words::INSERT_COMPONENTS.text(),
                    "assembly.insert",
                    true,
                )),
        );
    }
    // each component's reference in the PDM
    let refs = state
        .active()
        .map(|d| crate::pdm_refs::components(state, d))
        .unwrap_or_default();
    let doc = state.active().map(|d| d.id);
    let shown = range.start.saturating_sub(1)..range.end.saturating_sub(1).min(rows.len());
    for (i, r) in rows
        .into_iter()
        .enumerate()
        .take(shown.end)
        .skip(shown.start)
    {
        let mark = match (&r.kind, &r.object, doc) {
            (RowKind::Component, Some(o), Some(doc)) if r.note.is_none() && !r.missing => {
                crate::pdm_refs_views::component_mark(state_entity, state, doc, o, &refs)
            }
            _ => None,
        };
        let name = format!("tree/{}", r.label);
        list = list.child(row_element(state_entity, state, i, r, mark).named(|| name));
    }
    list = list.child(div().flex_none().h(px(below)));
    // the assembly's saved sections under its components
    list = list.children(crate::section_views::outliner_rows(state_entity, state));
    // a row let go over none of them forgets where it would have landed
    let pane = crate::outline_drag::forget_on_up(
        pane.flex_1().min_h_0().child(list),
        state_entity,
        COMPONENT_ROWS,
    );
    crate::controls::with_thumb(pane, scroll, true, t)
}

/// The row that stands for the component `target`: its own, else its
/// pattern's, closed over its copies, else that of the closed folder it is in.
fn follow_row(
    d: &crate::app_state::OpenDocument,
    rows: &[Row],
    target: &ObjectName,
) -> Option<usize> {
    let row_of = |kind: RowKind, name: &ObjectName| {
        rows.iter()
            .position(|r| r.kind == kind && r.object.as_ref() == Some(name))
    };
    let c = d.state.assembly.as_ref()?.component(target)?;
    row_of(RowKind::Component, target)
        .or_else(|| row_of(RowKind::Pattern, &c.pattern.as_ref()?.pattern))
        .or_else(|| {
            rows.iter()
                .position(|r| r.kind == RowKind::UserFolder && r.closed && r.related)
        })
}

/// The tag on a component's row naming the state of its part it shows,
/// where that is not the part's default ("Lid off").
fn state_tag(t: &Theme, key: &str, name: String) -> AnyElement {
    let theme = t.clone();
    let tip = words::shows_its_parts_display_state_name(&name).to_string();
    div()
        .id(gpui::SharedString::from(format!("{key}-tag")))
        .flex_none()
        .max_w(px(110.))
        .h(crate::kit::dense(17.))
        .px(crate::kit::dense(6.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(4.))
        .bg(c(t.ui.bg_elevated))
        .text_size(px(10.5))
        .text_color(c(t.ui.text_muted))
        .child(div().truncate().child(name))
        .tooltip(move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx))
        .into_any_element()
}

/// A component made transparent: said on its row, the one
/// place a click still lands on it.
fn see_through_tag(t: &Theme, key: &str) -> AnyElement {
    let theme = t.clone();
    let tip = words::CLICKS_IN_THE_VIEW_GO_THROUGH.text();
    div()
        .id(gpui::SharedString::from(format!("{key}-see-through")))
        .flex_none()
        .h(crate::kit::dense(17.))
        .px(crate::kit::dense(6.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(4.))
        .bg(c(t.ui.bg_elevated))
        .text_size(px(10.5))
        .text_color(c(t.ui.text_muted))
        .child(words::TRANSPARENT.text())
        .tooltip(move |_, cx| crate::kit::Tooltip::view(tip, None, &theme, cx))
        .into_any_element()
}

/// A virtual one's tag: whose file it is saved in.
fn virtual_tag(t: &Theme, key: &str, assembly: &str, inner: bool) -> AnyElement {
    use cad_words::ui::virtual_docs as words;
    let theme = t.clone();
    let tip = match inner {
        true => words::SAVED_IN_THE_FILE_OF_ITS_SUB_ASSEMBLY
            .text()
            .to_owned(),
        false => words::saved_in_the_file_of(assembly).to_string(),
    };
    div()
        .id(gpui::SharedString::from(format!("{key}-virtual")))
        .flex_none()
        .h(crate::kit::dense(17.))
        .px(crate::kit::dense(6.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(4.))
        .bg(c(t.ui.bg_elevated))
        .text_size(px(10.5))
        .text_color(c(t.ui.text_muted))
        .child(words::VIRTUAL.text())
        .tooltip(move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx))
        .into_any_element()
}

/// A component drawn Fast: the Mesh Quality icon, so a
/// component not at Normal shows in the tree, the tooltip saying where it
/// is changed.
fn fast_mark(t: &Theme, key: &str) -> AnyElement {
    let theme = t.clone();
    let tip = words::MESH_QUALITY_IS_FAST_DRAWN_WITH.text();
    div()
        .id(gpui::SharedString::from(format!("{key}-fast")))
        .flex_none()
        .flex()
        .items_center()
        .child(ic("performance", 12., t.ui.text_muted))
        .tooltip(move |_, cx| crate::kit::Tooltip::view(tip, None, &theme, cx))
        .into_any_element()
}

/// A flexible sub-assembly: Make Flexible's icon, lit, as nothing else says that
/// a drag moves what is inside it.
fn flexible_mark(t: &Theme, key: &str) -> AnyElement {
    let theme = t.clone();
    let tip = words::THIS_SUB_ASSEMBLY_IS_FLEXIBLE.text();
    div()
        .id(gpui::SharedString::from(format!("{key}-flexible")))
        .flex_none()
        .flex()
        .items_center()
        .child(ic("flexible", 14., t.ui.accent))
        .tooltip(move |_, cx| crate::kit::Tooltip::view(tip, None, &theme, cx))
        .into_any_element()
}

/// The configuration of its part a component uses: its name, a click
/// listing the part's to pick from.
fn configuration_pill(
    st: &Entity<AppState>,
    t: &Theme,
    key: &str,
    name: String,
    component: ObjectName,
    missing: bool,
    tips: bool,
) -> AnyElement {
    let tip = if missing {
        words::ITS_PART_NO_LONGER_HAS_THE.text().to_owned()
    } else {
        words::uses_its_parts_configuration_name_a(&name).to_string()
    };
    let target = format!("assembly/configuration/{component}");
    pill_of(
        st,
        t,
        key,
        name,
        missing,
        tips.then_some(tip),
        target,
        move |s, at| s.open_use_menu(component.clone(), at),
    )
}

/// A component's set of its algorithmic part's arguments: its part number, a click opening the
/// arguments beside it; where the set fails, "Fails at line N" in the error colour, the sentence in
/// its tooltip.
fn arguments_pill(
    st: &Entity<AppState>,
    t: &Theme,
    key: &str,
    pill: crate::app_component_args::ArgsPill,
    component: ObjectName,
    tips: bool,
) -> AnyElement {
    let theme = t.clone();
    let (label, line, ink, tip) = match &pill.failed {
        Some((at, why)) => (
            at.clone(),
            t.ui.error,
            t.ui.error,
            words::why_it_shows_as_it_last(&why).to_string(),
        ),
        None => (
            pill.label.clone(),
            t.ui.border,
            t.ui.text_muted,
            words::part_number_label_a_click_opens(&pill.label).to_string(),
        ),
    };
    let state = st.clone();
    let hover = t.ui.bg_hover;
    let target = format!("assembly/arguments/{component}");
    let mut el = div()
        .id(gpui::SharedString::from(format!("{key}-arguments")))
        .min_w(px(PILL_MIN))
        .max_w(px(150.))
        .h(crate::kit::dense(17.))
        .px(crate::kit::dense(6.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(3.))
        .rounded(crate::kit::radius(4.))
        .border_1()
        .border_color(c(line))
        .text_size(px(10.5))
        .text_color(c(ink))
        .cursor_pointer()
        .hover(move |s| s.bg(c(hover)))
        .child(ic("sliders", 9., ink))
        .child(
            div()
                .truncate()
                .font_family(crate::assets::MONO)
                .child(label),
        )
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |ev, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(ev.position().x), f32::from(ev.position().y));
            state.update(cx, |s, cx| {
                s.run(
                    "assembly.arguments",
                    serde_json::json!({ "component": component.0, "at": [at.0, at.1] }),
                );
                cx.notify();
            })
        });
    el.style().flex_shrink = Some(PILL_SHRINK);
    if tips {
        el.tooltip(move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx))
            .region(move || target)
            .into_any_element()
    } else {
        el.region(move || target).into_any_element()
    }
}

/// The narrowest a pill on a tree row gets, and how much sooner than the
/// row's name it gives way: the name tells one row from another.
const PILL_MIN: f32 = 44.;
const PILL_SHRINK: f32 = 1000.;

/// A pill naming a configuration of a part something uses (a component, a
/// drawing's model): lit where the part no longer has it, a click running
/// `open` at the pointer (its list to pick from).
#[allow(clippy::too_many_arguments)]
pub(crate) fn pill_of(
    st: &Entity<AppState>,
    t: &Theme,
    key: &str,
    name: String,
    missing: bool,
    tip: Option<String>,
    target: String,
    open: impl Fn(&mut AppState, (f32, f32)) + 'static,
) -> AnyElement {
    let theme = t.clone();
    let (line, ink) = if missing {
        (t.ui.warning, t.ui.warning)
    } else {
        (t.ui.border, t.ui.text_muted)
    };
    let state = st.clone();
    let hover = t.ui.bg_hover;
    let mut pill = div()
        .id(gpui::SharedString::from(format!("{key}-configuration")))
        .min_w(px(PILL_MIN))
        .max_w(px(if missing { 170. } else { 110. }))
        .h(crate::kit::dense(17.))
        .px(crate::kit::dense(6.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(3.))
        .rounded(crate::kit::radius(4.))
        .border_1()
        .border_color(c(line))
        .text_size(px(10.5))
        .text_color(c(ink))
        .cursor_pointer()
        .hover(move |s| s.bg(c(hover)))
        .child(div().truncate().child(name))
        .child(ic("chevron-down", 8., t.ui.text_faint))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |ev, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(ev.position().x), f32::from(ev.position().y));
            state.update(cx, |s, cx| {
                open(s, at);
                cx.notify();
            })
        });
    pill.style().flex_shrink = Some(PILL_SHRINK);
    match tip {
        Some(tip) => pill
            .tooltip(move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx))
            .region(move || target)
            .into_any_element(),
        None => pill.region(move || target).into_any_element(),
    }
}

/// A finish set over a component's part's in the state showing: its chip,
/// ringed ("a ringed chip is a finish set in this assembly").
fn finish_ring(state: &AppState, key: &str, finish: Option<String>) -> AnyElement {
    let t = &state.theme;
    let chip = match finish.as_deref().and_then(|f| state.library.finish(f)) {
        Some(f) => crate::part_panels::look_chip(&f.look, 12.),
        None => ic("chip-raw", 12., t.ui.text_faint).into_any_element(),
    };
    let theme = t.clone();
    // by name
    let tip = words::unwrap_or_set_here_over_its(state.finish_shown(finish.as_deref())).to_string();
    div()
        .id(gpui::SharedString::from(format!("{key}-finish")))
        .flex_none()
        .size(crate::kit::dense(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(c(t.ui.accent))
        .child(chip)
        .tooltip(move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx))
        .into_any_element()
}

/// The row is of a component Isolate leaves out of the view: faint as a
/// hidden one, its eye as it was, since Show would not bring it back.
fn isolated_out(state: &AppState, r: &Row) -> bool {
    let Some(d) = state.active() else {
        return false;
    };
    let Some(only) = d.assembly.as_ref().and_then(|v| v.isolated.last()) else {
        return false;
    };
    match (&r.kind, &r.inner, &r.object) {
        (_, Some(inner), _) => !only.contains(&inner.top),
        (RowKind::Component, _, Some(o)) => !only.contains(o),
        // a pattern's row is its copies'
        (RowKind::Pattern, _, Some(o)) => {
            !crate::assembly_state::pattern_copies(d, o).any(|c| only.contains(&c.name))
        }
        _ => false,
    }
}

fn row_element(
    state_entity: &Entity<AppState>,
    state: &AppState,
    index: usize,
    r: Row,
    mark: Option<AnyElement>,
) -> AnyElement {
    let t = &state.theme;
    let key = format!("asm-row-{index}");
    let isolated_out = isolated_out(state, &r);
    let color = if r.error {
        t.ui.error
    } else if r.missing || r.body_missing {
        t.ui.warning
    } else if r.hidden || isolated_out {
        t.ui.text_faint
    } else {
        t.ui.text_muted
    };
    let label = if r.prefix.is_empty() {
        r.label.clone()
    } else {
        format!("{} {}", r.prefix, r.label)
    };
    let mut row = TreeRow::new(
        key.clone(),
        r.depth,
        ic(r.icon, 13., color).into_any_element(),
        label,
    );
    row.pane_w = state.panel_w.get();
    row.selected = r.selected;
    row.related = r.related && !r.selected;
    row.dimmed = r.hidden || isolated_out;
    row.error = r.error;
    // the part a body component is a body of, after its
    // name and giving way to it: bodies of one part all say the same part
    if let Some(part) = r.part_of.clone() {
        let whole = words::label_is_one_body_of_part(&row.label, &part).to_string();
        row.detail = Some((part, whole));
    }
    // the state of its part it shows, and a finish set here
    if let Some(tag) = r.tag.clone() {
        row.suffix.push(state_tag(t, &key, tag));
    }
    if let Some(finish) = r.finish_here.clone() {
        row.suffix.push(finish_ring(state, &key, finish));
    }
    // a mate's: its name and its two sides, the components it joins in
    // the tooltip, where the label had them; the label
    // stays the row's name for scripts
    if let (RowKind::Mate, Some((short, whole))) = (&r.kind, r.detail.clone()) {
        // `mate_row_label`'s components are its last bracket
        row.label = r
            .label
            .rsplit_once(" (")
            .map_or(r.label.as_str(), |(n, _)| n)
            .to_owned();
        row.detail = Some((short, whole));
    }
    if r.mesh_fast {
        row.suffix.push(fast_mark(t, &key));
    }
    if r.flexible {
        row.suffix.push(flexible_mark(t, &key));
    }
    if r.virtual_ {
        let within = state.active().map_or("", |d| &d.state.label);
        row.suffix
            .push(virtual_tag(t, &key, within, r.kind == RowKind::Inner));
    }
    if r.see_through {
        row.suffix.push(see_through_tag(t, &key));
    }
    if let (Some(pill), Some(o)) = (r.arguments.clone(), r.object.clone()) {
        // no tooltip over the popover it opens
        row.suffix.push(arguments_pill(
            state_entity,
            t,
            &key,
            pill,
            o,
            state.menu.is_none() && state.component_args.is_none(),
        ));
    }
    if let (Some(name), Some(o)) = (r.configuration.clone(), r.object.clone()) {
        // no tooltip over the list it opens
        row.suffix.push(configuration_pill(
            state_entity,
            t,
            &key,
            name,
            o,
            r.configuration_missing,
            state.menu.is_none(),
        ));
    }
    // its name typed in place (F2, Rename): the part's typing, as a
    // feature's row
    let target = match r.user_folder {
        Some(id) => crate::part_state::PartField::FolderName(id),
        None => crate::part_state::PartField::FeatureName(r.object.clone().unwrap_or_default()),
    };
    if let (Some(_), Some(d), true) = (&r.object, state.active(), renamed_here(&r))
        && let Some(edit) = d.pane.typing.as_ref().filter(|e| e.target == target)
    {
        row.renaming = Some(edit.buf.clone());
        row.rename_buf = Some(crate::field_mouse::part_buf());
        row.probe = Some(crate::part_panels::edit_probe(d));
    }
    if let Some(note) = r.note.clone() {
        row.meta = Some(
            div()
                .text_color(c(if r.error {
                    t.ui.error
                } else if r.missing || r.body_missing {
                    t.ui.warning
                } else {
                    t.ui.text_faint
                }))
                .child(note)
                .into_any_element(),
        );
    } else if let Some(mark) = mark {
        // what it follows stays in sight while the row is selected or
        // hovered, the eye beside it
        row.suffix.push(mark);
    }
    let object = r.object.clone().map(|o| o.to_string()).unwrap_or_default();
    if let Some(key) = &r.toggle {
        row.chevron = Some((
            r.closed,
            "tree.toggle",
            json!({ "object": key.to_string() }),
        ));
    }
    match r.kind {
        RowKind::Datum => {
            let Some(datum) = r.datum.clone() else {
                return tree_row(state_entity, t, row).into_any_element();
            };
            // the assembly's own origin hides and shows by its eye
            let own = state
                .active()
                .and_then(|d| d.state.assembly.as_ref())
                .is_some_and(|a| a.name == datum.component);
            if own && is_origin_row(&r) {
                let eye = row_toggle(
                    state_entity,
                    t,
                    format!("{key}-eye"),
                    if r.hidden { "hide" } else { "eye" },
                    if r.hidden {
                        words::SHOW.text()
                    } else {
                        words::HIDE.text()
                    },
                    !r.hidden,
                    "view.toggle_origin",
                    serde_json::Value::Null,
                );
                if r.hidden {
                    row.pinned.push(eye);
                } else {
                    row.actions = vec![eye];
                    row.actions_w = 22.0;
                }
            }
            let st = state_entity.clone();
            let hover = state_entity.clone();
            let hovered = datum.clone();
            let args = json!({
                "component": datum.component.to_string(),
                "datum": datum.datum,
            });
            tree_row(state_entity, t, row)
                .on_hover(move |on, _, cx| {
                    let r = hovered.clone();
                    hover.update(cx, |s, cx| {
                        if s.set_datum_hover(r, *on) {
                            cx.notify();
                        }
                    })
                })
                .on_click(move |event, window, cx| {
                    let extend =
                        event.modifiers().shift || crate::shell::primary(event.modifiers());
                    let mut a = args.clone();
                    a["extend"] = json!(extend);
                    command(&st, "assembly.pick_datum", a)(event, window, cx);
                })
                .into_any_element()
        }
        RowKind::Inner => {
            let Some(inner) = r.inner.clone() else {
                return tree_row(state_entity, t, row).into_any_element();
            };
            let InnerRow {
                top,
                part,
                item,
                hidden_itself,
            } = inner.clone();
            let name = top.to_string();
            // nothing to do while what it is inside is hidden
            if !r.hidden || hidden_itself {
                let eye = row_toggle(
                    state_entity,
                    t,
                    format!("{key}-eye"),
                    if r.hidden { "hide" } else { "eye" },
                    if r.hidden {
                        words::SHOW.text()
                    } else {
                        words::HIDE.text()
                    },
                    !r.hidden,
                    "assembly.toggle_inner",
                    json!({ "component": name, "item": item }),
                );
                if r.hidden {
                    row.pinned.push(eye);
                } else {
                    row.actions = vec![eye];
                    row.actions_w = 22.0;
                }
            }
            let st = state_entity.clone();
            let menu = state_entity.clone();
            let hover_on = state_entity.clone();
            let pointed = InnerPick {
                component: top.clone(),
                item: item.clone(),
            };
            let (hidden, opens_assembly) = (r.hidden, r.icon == "start-assembly");
            tree_row(state_entity, t, row)
                .on_hover(move |on, _, cx| {
                    let p = pointed.clone();
                    hover_on.update(cx, |s, cx| {
                        if s.set_inner_hover(p, *on) {
                            cx.notify();
                        }
                    })
                })
                .on_click(move |event, window, cx| {
                    if event.click_count() >= 2 {
                        command(&st, "assembly.open_part", json!({ "inner": part }))(
                            event, window, cx,
                        );
                    } else {
                        let extend =
                            event.modifiers().shift || crate::shell::primary(event.modifiers());
                        command(
                            &st,
                            "assembly.pick_inner",
                            json!({ "component": name, "item": item, "extend": extend }),
                        )(event, window, cx);
                    }
                })
                .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                    cx.stop_propagation();
                    let at = (f32::from(event.position.x), f32::from(event.position.y));
                    menu.update(cx, |s, cx| {
                        s.open_inner_menu(&inner, hidden, opens_assembly, at);
                        cx.notify();
                    });
                })
                .into_any_element()
        }
        // a folder the user made, as a part's: a click
        // selects the folder alone, two name it, a
        // right-click offers its menu (Select All selects what it holds),
        // its chevron opens it; a row of its tree let go on it goes in
        RowKind::UserFolder => {
            let id = r.user_folder.unwrap_or_default();
            row.chevron = Some((r.closed, "tree.toggle", json!({ "object": object })));
            let st = state_entity.clone();
            let menu = state_entity.clone();
            let mates = state
                .active()
                .and_then(|d| d.folders.get(id))
                .is_some_and(|f| f.tree == cad_core::folders::FolderTree::Mates);
            // where a carried row would land on it, and it carried: it drags, its rows going together
            let view = state.active().and_then(|d| d.assembly.as_ref());
            let me = r.object.as_ref();
            let (drop, carried) = match view {
                Some(v) if mates => (&v.mate_drop, &v.mate_carried),
                Some(v) => (&v.row_drop, &v.row_carried),
                None => (&None, &None),
            };
            row.drop = drop
                .as_ref()
                .filter(|(t, _)| Some(t) == me)
                .map(|(_, at)| *at);
            row.dragging = carried.as_ref() == me;
            let el = tree_row(state_entity, t, row);
            crate::outline_drag::row(
                el,
                state_entity,
                t,
                if mates { MATE_ROWS } else { COMPONENT_ROWS },
                json!({ "folder": id }),
                Some(r.label.clone()),
                true,
            )
            .on_click(move |event, window, cx| {
                if event.click_count() >= 2 {
                    command(&st, "tree.rename_folder", json!({ "folder": id }))(event, window, cx);
                } else {
                    command(&st, "tree.select_folder", json!({ "folder": id }))(event, window, cx);
                }
            })
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                let at = (f32::from(event.position.x), f32::from(event.position.y));
                menu.update(cx, |s, cx| {
                    s.open_folder_menu(id, at);
                    cx.notify();
                });
            })
            .into_any_element()
        }
        RowKind::Folder => {
            row.chevron = Some((r.closed, "tree.toggle", json!({ "object": object })));
            tree_row(state_entity, t, row)
                .on_click(command(
                    state_entity,
                    "tree.toggle",
                    json!({ "object": object }),
                ))
                .into_any_element()
        }
        RowKind::Component => {
            // where a carried row would land, and the one carried
            let view = state.active().and_then(|d| d.assembly.as_ref());
            let me = r.object.as_ref();
            row.drop = view
                .and_then(|v| v.row_drop.as_ref())
                .filter(|(t, _)| Some(t) == me)
                .map(|(_, at)| *at);
            row.dragging = view.is_some_and(|v| v.row_carried.as_ref() == me);
            let eye = row_toggle(
                state_entity,
                t,
                format!("{key}-eye"),
                if r.hidden { "hide" } else { "eye" },
                if r.hidden {
                    words::SHOW.text()
                } else {
                    words::HIDE.text()
                },
                !r.hidden,
                "assembly.toggle_visible",
                json!({ "component": object }),
            );
            if r.missing {
                // its part found again from here, as a drawing's model's
                row.pinned.push(
                    crate::drawing_panels::locate_button(
                        state_entity,
                        t,
                        format!("{key}-locate"),
                        words::LOCATE.text(),
                        words::THE_PARTS_FILE_WAS_NOT_FOUND.text(),
                        "assembly.locate_part",
                        json!({ "component": object }),
                    )
                    .into_any_element(),
                );
                row.meta = None;
            } else if r.hidden {
                row.pinned.push(eye);
            } else {
                row.actions = vec![eye];
                row.actions_w = 22.0;
            }
            let st = state_entity.clone();
            let menu = state_entity.clone();
            let name = object.clone();
            let menu_name = ObjectName::from(object.as_str());
            // a pattern's copies stay under it: only the components it
            // lists at the top drag
            let label = (r.depth == 0).then(|| r.label.clone());
            let el = tree_row(state_entity, t, row);
            crate::outline_drag::row(
                el,
                state_entity,
                t,
                COMPONENT_ROWS,
                json!({ "component": object }),
                label,
                false,
            )
            .on_hover(hover(state_entity, &menu_name))
            .on_click(move |event, window, cx| {
                if event.click_count() >= 2 {
                    command(&st, "assembly.open_part", json!({ "component": name }))(
                        event, window, cx,
                    );
                } else {
                    // ⌘ adds or takes one, Shift every row of its kind
                    // from the last clicked
                    let c = crate::shell::row_click(event.modifiers());
                    command(
                        &st,
                        "selection.set",
                        json!({ "object": name, "extend": c.extends(), "range": c.ranges() }),
                    )(event, window, cx);
                }
            })
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                let at = (f32::from(event.position.x), f32::from(event.position.y));
                menu.update(cx, |s, cx| {
                    s.open_tree_menu(menu_name.clone(), at);
                    cx.notify();
                });
            })
            .into_any_element()
        }
        RowKind::FaceFinish => {
            let (Some(face), Some(component)) = (r.face_finish.clone(), r.object.clone()) else {
                return tree_row(state_entity, t, row).into_any_element();
            };
            let lost = r.icon == "warn";
            let d = state.active();
            let finish = d.and_then(|d| d.state_showing().face_finish(&face).map(str::to_owned));
            if let Some(look) = finish
                .as_deref()
                .and_then(|f| state.library.finish(f))
                .map(|f| f.look.clone())
            {
                let tip = state.finish_shown(finish.as_deref()).to_string();
                let theme = t.clone();
                row.suffix.push(
                    div()
                        .id(gpui::SharedString::from(format!("{key}-look")))
                        .flex_none()
                        .child(crate::part_panels::look_chip(&look, 14.))
                        .tooltip(move |_, cx| {
                            crate::kit::Tooltip::view(tip.clone(), None, &theme, cx)
                        })
                        .into_any_element(),
                );
            }
            if lost {
                row.meta = Some(
                    div()
                        .text_color(c(t.ui.warning))
                        .child(words::RIGHT_CLICK_TO_RE_ATTACH.text())
                        .into_any_element(),
                );
            }
            row.actions = vec![row_toggle(
                state_entity,
                t,
                format!("{key}-x"),
                "x",
                words::REMOVE_FACE_FINISH.text(),
                false,
                "look.remove_face_finish",
                json!({ "face": face }),
            )];
            row.actions_w = 22.0;
            let items: Vec<serde_json::Value> = d
                .and_then(|d| d.face_finishes.at.get(&face))
                .into_iter()
                .flatten()
                .map(|e| json!({ "object": component.to_string(), "element": e.0 }))
                .collect();
            let st = state_entity.clone();
            let menu = state_entity.clone();
            tree_row(state_entity, t, row)
                .on_click(move |event, _, cx| {
                    if items.is_empty() {
                        return;
                    }
                    let extend =
                        event.modifiers().shift || crate::shell::primary(event.modifiers());
                    st.update(cx, |s, cx| {
                        s.run(
                            "selection.set",
                            json!({ "items": items.clone(), "extend": extend }),
                        );
                        cx.notify();
                    })
                })
                .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                    cx.stop_propagation();
                    let at = (f32::from(event.position.x), f32::from(event.position.y));
                    menu.update(cx, |s, cx| {
                        s.open_face_finish_menu(face.clone(), at);
                        cx.notify();
                    });
                })
                .into_any_element()
        }
        RowKind::Pattern => {
            let st = state_entity.clone();
            let menu = state_entity.clone();
            let name = object.clone();
            let menu_name = ObjectName::from(object.as_str());
            tree_row(state_entity, t, row)
                .on_hover(hover(state_entity, &menu_name))
                .on_click(move |event, window, cx| {
                    if event.click_count() >= 2 {
                        command(&st, "assembly.edit_pattern", json!({ "pattern": name }))(
                            event, window, cx,
                        );
                    } else {
                        // ⌘ adds or takes one, Shift every row of its kind
                        // from the last clicked
                        let c = crate::shell::row_click(event.modifiers());
                        command(
                            &st,
                            "selection.set",
                            json!({ "object": name, "extend": c.extends(), "range": c.ranges() }),
                        )(event, window, cx);
                    }
                })
                .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                    cx.stop_propagation();
                    let at = (f32::from(event.position.x), f32::from(event.position.y));
                    menu.update(cx, |s, cx| {
                        s.open_tree_menu(menu_name.clone(), at);
                        cx.notify();
                    });
                })
                .into_any_element()
        }
        RowKind::Mate => {
            let st = state_entity.clone();
            let menu = state_entity.clone();
            let name = object.clone();
            let menu_name = ObjectName::from(object.as_str());
            // in the Mates folder, it drags to another place there; listed again under a component, it does not
            let in_folder = renamed_here(&r);
            let view = state.active().and_then(|d| d.assembly.as_ref());
            let me = r.object.as_ref();
            if in_folder {
                row.drop = view
                    .and_then(|v| v.mate_drop.as_ref())
                    .filter(|(t, _)| Some(t) == me)
                    .map(|(_, at)| *at);
                row.dragging = view.is_some_and(|v| v.mate_carried.as_ref() == me);
            }
            let el = tree_row(state_entity, t, row);
            let el = if in_folder {
                crate::outline_drag::row(
                    el,
                    state_entity,
                    t,
                    MATE_ROWS,
                    json!({ "mate": object }),
                    Some(r.label.clone()),
                    false,
                )
            } else {
                el
            };
            el.on_hover(hover(state_entity, &menu_name))
                .on_click(move |event, window, cx| {
                    if event.click_count() >= 2 {
                        command(&st, "assembly.edit_mate", json!({ "mate": name }))(
                            event, window, cx,
                        );
                    } else {
                        // ⌘ adds or takes one, Shift every row of its kind
                        // from the last clicked
                        let c = crate::shell::row_click(event.modifiers());
                        command(
                            &st,
                            "selection.set",
                            json!({ "object": name, "extend": c.extends(), "range": c.ranges() }),
                        )(event, window, cx);
                    }
                })
                .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                    cx.stop_propagation();
                    let at = (f32::from(event.position.x), f32::from(event.position.y));
                    menu.update(cx, |s, cx| {
                        s.open_tree_menu(menu_name.clone(), at);
                        cx.notify();
                    });
                })
                .into_any_element()
        }
    }
}

/// An assembly's components as `outline_drag` drags them,
/// each by `{"component"}`.
pub(crate) const COMPONENT_ROWS: crate::outline_drag::Tree = crate::outline_drag::Tree {
    name: "components",
    over: "assembly.drag_over",
    drop: "assembly.drop_row",
    now: component_drop_now,
    carrying: component_carrying,
    picked_up: component_picked_up,
};

fn component_drop_now(s: &AppState) -> Option<(serde_json::Value, crate::outline_drag::DropAt)> {
    let (t, at) = s.active()?.assembly.as_ref()?.row_drop.clone()?;
    Some((key_of(&t, "component"), at))
}

/// A row's key for the drag: a folder's by its number, any
/// other by its name under `kind`.
fn key_of(name: &ObjectName, kind: &str) -> serde_json::Value {
    match name
        .as_str()
        .strip_prefix("__folder:")
        .and_then(|n| n.parse::<u32>().ok())
    {
        Some(id) => json!({ "folder": id }),
        None => json!({ kind: name.as_str() }),
    }
}

/// An assembly's mates in its Mates folder as `outline_drag` drags them, each by `{"mate"}`, a folder of them by `{"folder"}`.
pub(crate) const MATE_ROWS: crate::outline_drag::Tree = crate::outline_drag::Tree {
    name: "mates",
    over: "assembly.mate_drag_over",
    drop: "assembly.mate_drop_row",
    now: mate_drop_now,
    carrying: mate_carrying,
    picked_up: mate_picked_up,
};

fn mate_drop_now(s: &AppState) -> Option<(serde_json::Value, crate::outline_drag::DropAt)> {
    let (t, at) = s.active()?.assembly.as_ref()?.mate_drop.clone()?;
    Some((key_of(&t, "mate"), at))
}

fn mate_carrying(s: &AppState) -> bool {
    s.active()
        .and_then(|d| d.assembly.as_ref())
        .is_some_and(|v| v.mate_carried.is_some())
}

/// The row a drag's key names: a component's or mate's by its name under
/// `kind`, a folder's by its key in the tree.
fn named_by(key: &serde_json::Value, kind: &str) -> Option<ObjectName> {
    match key.get("folder").and_then(serde_json::Value::as_u64) {
        Some(id) => Some(crate::app_state::folders::folder_key(id as u32)),
        None => key
            .get(kind)
            .and_then(serde_json::Value::as_str)
            .map(ObjectName::from),
    }
}

fn mate_picked_up(s: &mut AppState, key: &serde_json::Value) {
    let name = named_by(key, "mate");
    if let Some(v) = s.active_mut().and_then(|d| d.assembly.as_mut()) {
        v.mate_carried = name;
    }
}

fn component_carrying(s: &AppState) -> bool {
    s.active()
        .and_then(|d| d.assembly.as_ref())
        .is_some_and(|v| v.row_carried.is_some())
}

fn component_picked_up(s: &mut AppState, key: &serde_json::Value) {
    let name = named_by(key, "component");
    if let Some(v) = s.active_mut().and_then(|d| d.assembly.as_mut()) {
        v.row_carried = name;
    }
}

/// A component's or a mate's row pointed at: it lights in the view, as a
/// feature's row lights what it made.
pub(crate) fn hover(
    state_entity: &Entity<AppState>,
    name: &ObjectName,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    let st = state_entity.clone();
    let name = name.clone();
    move |hovering, _, cx| {
        st.update(cx, |s, cx| {
            let changed = if *hovering {
                s.set_hover(Some(name.clone()))
            } else {
                s.leave_hover(&name)
            };
            if changed {
                cx.notify();
            }
        })
    }
}

fn stop(_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

/// The shared small button (`controls::small_button`)
/// running `cmd`.
fn small_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    label: &'static str,
    cmd: &'static str,
    enabled: bool,
) -> impl IntoElement {
    small_button_with(
        state_entity,
        t,
        id,
        label,
        cmd,
        serde_json::Value::Null,
        enabled,
    )
}

/// [`small_button`], its command with `args`.
fn small_button_with(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    label: &'static str,
    cmd: &'static str,
    args: serde_json::Value,
    enabled: bool,
) -> impl IntoElement + use<> {
    let el = crate::controls::small_button(id, t, label, enabled);
    let el = if enabled {
        el.on_click(command(state_entity, cmd, args))
    } else {
        el
    };
    crate::kit::unless_refused(id, cmd, el, t)
}

fn pick_name(state: &AppState, r: &cad_core::assembly::MateRef) -> String {
    // the assembly's own planes say the assembly's name
    let comp = state
        .active()
        .and_then(|d| d.state.assembly.as_ref())
        .map(|a| a.owner_name(&r.component))
        .unwrap_or_else(|| r.component.to_string());
    let what = if let Some(d) = r.datum {
        d.shown_name()
    } else if r.element.as_str().is_empty() {
        cad_words::ui::assembly_edit::WHOLE.text().to_owned()
    } else {
        crate::app_state::pick_noun(&[&r.element])
    };
    // on a sub-assembly, or a part of several bodies, which of them
    if let Some((_, inside)) = state
        .active()
        .and_then(|d| crate::assembly_state::inner_under(d, &r.component, &r.element))
    {
        return words::what_of_inside_in_comp(&comp, &inside, &what).to_string();
    }
    words::what_of_comp(&comp, &what).to_string()
}

/// The Mate panel while the tool runs: a part tool's card, bottom left, its two entities in one pick box (Entities
/// to Mate), the standard mates, the value and the alignment;
/// what the previewed mate does to the assembly before OK; the keys bottom right, OK and Cancel clicked
/// there as a part tool's.
pub fn mate_panel(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    use crate::feature_overlay::{card_note, keys_card, tool_card, tool_card_at, tool_section};
    let t = &state.theme;
    let Some(tool) = state.mate_tool() else {
        return vec![];
    };
    let title = tool
        .editing
        .clone()
        .unwrap_or_else(|| words::MATE.text().to_owned());
    // where it is only looked at, what sets it is greyed
    let why = tool.viewing.then(|| state.locked_why()).flatten();
    let greyed =
        |id: &'static str, el: AnyElement| div().child(crate::kit::inert(id, el, why.as_ref(), t));
    let mut card = tool_card(
        state_entity,
        state,
        tool.kind.map(mate_icon).unwrap_or("mate"),
        title,
        tool.editing.is_some(),
        tool.busy.then(|| {
            crate::feature_overlay::running_note(
                state_entity,
                state,
                t,
                words::SOLVING.text(),
                tool.busy_since,
            )
        }),
    );
    if let Some(error) = &tool.error {
        card = card.child(card_note(t, error.render().into_owned(), true));
    }
    let a = state.active().and_then(|d| d.state.assembly.as_ref());
    if let Some((text, error)) = a.and_then(|a| crate::assembly_edit::preview_status(a, tool)) {
        card = card.child(card_note(t, text, error));
    }
    // the two entities in one box (Entities to Mate), each
    // taken out by its × and lit in the view while its row is pointed at
    let editing = tool.editing.is_some();
    let picks: Vec<(String, cad_core::assembly::MateRef)> = tool
        .picks
        .iter()
        .map(|r| (pick_name(state, r), r.clone()))
        .collect();
    let lost = tool.lost.clone();
    let mut entities = crate::pick_box::pick_box("mate-picks")
        .active(true)
        // Lock's way in: components picked whole in the tree
        .empty(
            words::PICK_A_FACE_EDGE_VERTEX_OR.text(),
            words::NONE_YET.text(),
        )
        .entries(picks.len(), |i| {
            let (label, r) = picks[i].clone();
            let mut e = crate::pick_box::PickEntry::new("mate-pick", i, label)
                .remove_cmd("mate.unpick", json!({ "index": i }));
            // gone from its part since the mate was made, or picked and not
            // something a mate takes: a pick takes its place
            if lost.contains(&i) {
                e = e.state(crate::picks::lost_because(words::GONE_FROM_ITS_PART_OR_NOT));
            }
            e = e.on_hover(move |on, s| point_at_pick(s, &r, on));
            e
        });
    if !lost.is_empty() {
        entities = entities.note(crate::pick_box::waiting_row(
            t,
            words::PICK_ANOTHER_TO_TAKE_THE_MISSING.text(),
        ));
    } else if editing && picks.len() == 2 {
        // an edit changes what it mates
        entities = entities.note(crate::pick_box::waiting_row(
            t,
            words::PICK_ANOTHER_TO_REPLACE_ONE.text(),
        ));
    } else if picks.len() == 1 {
        entities = entities.note(crate::pick_box::waiting_row(
            t,
            words::THEN_ONE_OF_ANOTHER_COMPONENT.text(),
        ));
    }
    let (body, body_scroll) = crate::controls::scroll_y("mate-panel-body");
    let mut body = body.flex().flex_col().min_h_0().child(tool_section(
        state_entity,
        state,
        t,
        "mate.entities",
        words::ENTITIES_TO_MATE.text(),
        div().child(entities.looked(tool.viewing).render(state_entity, t)),
    ));
    // every key the keymap's where keys go now
    let key = |id: &str| state.key_label(id);
    let mut keys: Vec<(&'static str, Option<String>)> = vec![
        (
            cad_words::app::OK.text(),
            Some(crate::command_bar::ok_keys(state, "mate.accept")),
        ),
        (cad_words::app::CANCEL.text(), key("mate.cancel")),
    ];
    // the standard mates: one chosen, those the picks
    // cannot take faint
    if tool.picks.len() == 2 {
        let st = state_entity.clone();
        let choices: Vec<Choice<MateKind>> = MateKind::ALL
            .iter()
            .map(|k| Choice {
                value: *k,
                label: k.shown().into(),
                detail: None,
                enabled: tool.kinds.contains(k),
            })
            .collect();
        body = body.child(tool_section(
            state_entity,
            state,
            t,
            "mate.kinds",
            words::STANDARD_MATES.text(),
            greyed(
                "mate-kinds",
                choice_list(
                    "mate-kinds",
                    t,
                    choices,
                    tool.kind.as_ref(),
                    move |k, _, cx| {
                        st.update(cx, |s, cx| {
                            s.run("mate.kind", json!({ "kind": k }));
                            cx.notify();
                        });
                    },
                )
                .into_any_element(),
            ),
        ));
        if let Some(kind) = tool.kind {
            if kind.has_value() {
                body = body.child(greyed(
                    "mate-value",
                    value_row(state_entity, state, tool, kind).into_any_element(),
                ));
                // digits type, whatever the keymap binds
                keys.push((words::TYPE_A_VALUE.text(), Some("0\u{2013}9".to_owned())));
            } else if tool.flips() {
                // a tangent on a flat face: which side of it
                body = body.child(tool_section(
                    state_entity,
                    state,
                    t,
                    "mate.side",
                    words::SIDE.text(),
                    greyed(
                        "mate-side",
                        flip_row(state_entity, state).into_any_element(),
                    ),
                ));
            }
            if tool.flips() {
                keys.push((words::FLIP.text(), key("mate.flip")));
            }
            if tool.types_a_distance() {
                keys.push((words::TYPE_A_DISTANCE.text(), Some("0\u{2013}9".to_owned())));
            }
            if tool.aligns() {
                let st = state_entity.clone();
                body = body.child(tool_section(
                    state_entity,
                    state,
                    t,
                    "mate.align",
                    words::ALIGNMENT.text(),
                    greyed(
                        "mate-align",
                        segmented(
                            "mate-align",
                            t,
                            Tone::Accent,
                            vec![
                                Segment::new(MateAlign::Aligned, words::ALIGNED.text())
                                    .key(key("mate.align").unwrap_or_default()),
                                Segment::new(MateAlign::AntiAligned, words::ANTI_ALIGNED.text()),
                            ],
                            Some(&tool.align),
                            move |a, _, cx| {
                                st.update(cx, |s, cx| {
                                    let on = s.mate_tool().map(|t| t.align);
                                    if on != Some(a) {
                                        s.run("mate.align", serde_json::Value::Null);
                                    }
                                    cx.notify();
                                });
                            },
                        )
                        .into_any_element(),
                    )
                    .pt(crate::kit::dense(2.)),
                ));
                keys.push((words::ALIGNED_ANTI_ALIGNED.text(), key("mate.align")));
            }
            // an origin on an origin: the axes lined up too, if asked
            if tool.aligns_axes() {
                let st = state_entity.clone();
                body = body.child(tool_section(
                    state_entity,
                    state,
                    t,
                    "mate.align_axes",
                    words::AXES.text(),
                    greyed(
                        "mate-align-axes",
                        crate::controls::switch_row(
                            "mate-align-axes",
                            t,
                            words::ALIGN_AXES.text(),
                            Some(words::EACH_PARTS_X_Y_AND_Z.text().into()),
                            tool.align_axes,
                            move |_, _, cx| {
                                st.update(cx, |s, cx| {
                                    s.run("mate.align_axes", serde_json::Value::Null);
                                    cx.notify();
                                });
                            },
                        )
                        .into_any_element(),
                    ),
                ));
            }
        }
    }
    card = card.child(crate::controls::with_thumb(body, body_scroll, false, t));
    if tool.viewing {
        keys = crate::feature_overlay::view_keys(state);
    }
    // OK keeps nothing yet with one entity, two the mates cannot take or
    // whose mate failed to build: greyed, why in its tooltip
    vec![
        tool_card_at(state, card),
        keys_card(
            state_entity,
            t,
            &keys,
            "mate.accept",
            "mate.cancel",
            tool.ok_waits().map(|w| w.render().into_owned()),
        ),
    ]
}

/// A row of the Mate tool's or a pattern's picks pointed at, or left: what
/// it names lit in the view.
fn point_at_pick(s: &mut AppState, r: &cad_core::assembly::MateRef, on: bool) -> bool {
    let Some(v) = s.active_mut().and_then(|d| d.assembly.as_mut()) else {
        return false;
    };
    // left for the next row, which has lit its own already
    if !on && v.pointed_pick.as_ref() != Some(r) {
        return false;
    }
    let want = on.then(|| r.clone());
    let changed = v.pointed_pick != want;
    v.pointed_pick = want;
    changed
}

/// Linear or Circular Component Pattern's panel: its
/// direction or axis and the components it copies in pick boxes (Tab, or a
/// click on one, sends clicks there), its spacing or angle and how many,
/// Equal Spacing round an axis, Reverse Direction; OK and Cancel bottom
/// right, as every tool's.
pub fn pattern_panel(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    use crate::assembly_edit::{ACROSS_BOX, ALONG_BOX, PatternField, SEEDS_BOX, SKIP_BOX};
    use crate::feature_overlay::{card_note, keys_card, tool_card, tool_card_at, tool_section};
    let t = &state.theme;
    let Some(tool) = state.pattern_tool() else {
        return vec![];
    };
    let icon = if tool.circular {
        "component-circular-pattern"
    } else {
        "component-linear-pattern"
    };
    // where it is only looked at, what sets it is greyed
    let why = tool.viewing.then(|| state.locked_why()).flatten();
    let greyed =
        |id: &'static str, el: AnyElement| div().child(crate::kit::inert(id, el, why.as_ref(), t));
    let mut card = tool_card(
        state_entity,
        state,
        icon,
        tool.title(),
        tool.editing.is_some(),
        tool.busy.then(|| {
            crate::feature_overlay::running_note(
                state_entity,
                state,
                t,
                words::BUILDING.text(),
                tool.busy_since,
            )
        }),
    );
    let a = state.active().and_then(|d| d.state.assembly.as_ref());
    // a value that follows a variable varying by configuration, typed at:
    // where it is changed (as a mate's)
    if let Some(note) = state
        .active()
        .and_then(|d| tool.refused_note(d.state.variables()))
    {
        card = card.child(card_note(t, note, false)).child(
            div()
                .mx(crate::kit::dense(10.))
                .mt(crate::kit::dense(4.))
                .flex()
                .flex_wrap()
                .gap(crate::kit::dense(6.))
                .child(crate::file_views::button(
                    state_entity,
                    t,
                    "pattern-show-variable".into(),
                    words::SHOW_VARIABLE.text(),
                    None,
                    true,
                    ("variable.show_bound", serde_json::Value::Null),
                ))
                .child(crate::file_views::button(
                    state_entity,
                    t,
                    "pattern-unlink".into(),
                    words::UNLINK.text(),
                    None,
                    false,
                    ("variable.unlink_field", serde_json::Value::Null),
                )),
        );
    }
    if let Some(error) = &tool.error {
        card = card.child(card_note(t, error.render().into_owned(), true));
    } else if let Some(why) = tool
        .made
        .as_ref()
        .and_then(|n| a?.patterns.iter().find(|p| &p.name == n)?.problem.clone())
    {
        card = card.child(card_note(t, why.to_string(), true));
    }
    // its boxes' words, its values' and options', from its contract
    let boxes = tool.contract().inputs;
    let param = |id: &str| {
        tool.contract()
            .params
            .iter()
            .find(|p| p.id == id)
            .map_or("", |p| p.label.text())
    };
    let opt = |id: &str| {
        tool.contract()
            .options
            .iter()
            .find(|o| o.id == id)
            .map_or("", |o| o.label.text())
    };
    // a direction's box: the first's or the axis's, and Direction 2's
    let way = |id: &'static str, index: usize, on: &Option<MateRef>| {
        let picked: Vec<(String, MateRef)> = on
            .iter()
            .map(|r| (pick_name(state, r), r.clone()))
            .collect();
        crate::pick_box::pick_box(id)
            .active(tool.active == index)
            .tab(tool.next_box() == index)
            .target(move |s| s.run("pattern.box", json!({ "index": index })))
            .empty(boxes[index].prompt.text(), words::NONE_YET.text())
            .entries(picked.len(), |i| {
                let (label, r) = picked[i].clone();
                crate::pick_box::PickEntry::new(id, i, label)
                    .remove_cmd("pattern.unpick", json!({ "box": index }))
                    .on_hover(move |on, s| point_at_pick(s, &r, on))
            })
            .looked(tool.viewing)
            .render(state_entity, t)
    };
    let reverse = |id: &'static str, second: bool, enabled: bool| {
        greyed(
            id,
            small_button_with(
                state_entity,
                t,
                id,
                opt(if second { "flip2" } else { "flip" }),
                "pattern.flip",
                json!({ "second": second }),
                enabled,
            )
            .into_any_element(),
        )
        .pt(crate::kit::dense(4.))
    };
    let names: Vec<String> = tool
        .seeds
        .iter()
        .map(|n| {
            a.and_then(|a| a.component(n))
                .map_or_else(|| n.to_string(), |c| c.display_name())
        })
        .collect();
    let seeds = tool.seeds.clone();
    let components = crate::pick_box::pick_box("pattern-seeds")
        .active(tool.active == SEEDS_BOX)
        .tab(tool.next_box() == SEEDS_BOX)
        .target(|s| s.run("pattern.box", json!({ "index": 1 })))
        .empty(boxes[1].prompt.text(), words::NONE_YET.text())
        .entries(names.len(), |i| {
            let name = seeds[i].clone();
            crate::pick_box::PickEntry::new("pattern-seed", i, names[i].clone())
                .remove_cmd("pattern.unpick", json!({ "box": 1, "index": i }))
                .on_hover(move |on, s| {
                    let want = on.then(|| name.clone());
                    match want {
                        Some(n) => s.set_hover(Some(n)),
                        None => s.leave_hover(&name),
                    }
                })
        });
    let (body, body_scroll) = crate::controls::scroll_y("pattern-panel-body");
    let mut body = body
        .flex()
        .flex_col()
        .min_h_0()
        .child(tool_section(
            state_entity,
            state,
            t,
            "pattern.along",
            boxes[0].label.text(),
            div()
                .flex()
                .flex_col()
                .child(way("pattern-along", ALONG_BOX, &tool.along))
                .child(reverse("pattern-flip", false, tool.along.is_some())),
        ))
        .child(tool_section(
            state_entity,
            state,
            t,
            "pattern.seeds",
            boxes[1].label.text(),
            div().child(components.looked(tool.viewing).render(state_entity, t)),
        ));
    let units = state.units();
    let field = |key: &'static str, label: &'static str, which: PatternField| {
        let typed = (tool.typing == which)
            .then_some(tool.entry.as_ref())
            .flatten();
        let shown = match typed {
            Some(f) => f.text().to_owned(),
            None if which.counts() => (tool.value(which) as u32).to_string(),
            None => units
                .show(tool.value(which), tool.kind(which).into())
                .to_string(),
        };
        crate::expression_view::row(
            t,
            label,
            crate::expression_view::field(
                key,
                t,
                state.variables(),
                typed,
                shown,
                tool.expression(which),
                96.,
                true,
                // a press types it, the caret where it lands
                Some(
                    crate::field_mouse::ValueCaret::new(
                        state_entity,
                        crate::field_mouse::pattern_buf(which),
                    )
                    .opens(move |s| {
                        s.run("pattern.type", json!({ "field": which.name() }));
                    }),
                ),
            )
            // Vary by Configuration, Show Variable, Unlink
            .on_mouse_down(MouseButton::Right, {
                let st = state_entity.clone();
                move |ev, _, cx| {
                    cx.stop_propagation();
                    let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                    st.update(cx, |s, cx| {
                        s.open_pattern_field_menu(which, at);
                        cx.notify();
                    });
                }
            }),
        )
        .mt(crate::kit::dense(6.))
        .px(crate::kit::dense(12.))
    };
    let gap_label = match (tool.circular, tool.equal) {
        (false, _) => param("spacing"),
        // with Equal spacing the angle is shared out over them all
        (true, true) => words::TOTAL_ANGLE.text(),
        (true, false) => param("angle"),
    };
    let mut values = div()
        .flex()
        .flex_col()
        .child(field("pattern-gap", gap_label, PatternField::Gap))
        .child(field("pattern-count", param("count"), PatternField::Count));
    if tool.circular {
        let st = state_entity.clone();
        values = values.child(
            div()
                .mt(crate::kit::dense(6.))
                .child(crate::controls::switch_row(
                    "pattern-equal",
                    t,
                    opt("equal"),
                    Some(words::THE_INSTANCES_SPREAD_OVER_THE_TOTAL.text().into()),
                    tool.equal,
                    move |_, _, cx| {
                        st.update(cx, |s, cx| {
                            s.run("pattern.equal", serde_json::Value::Null);
                            cx.notify();
                        })
                    },
                )),
        );
    }
    body = body.child(tool_section(
        state_entity,
        state,
        t,
        "pattern.values",
        words::INSTANCES.text(),
        greyed("pattern-values", values.into_any_element()),
    ));
    // Direction 2, as a part's Linear Pattern has it: its switch in
    // the heading, folded while off
    if !tool.circular {
        let values = div()
            .flex()
            .flex_col()
            .child(field(
                "pattern-gap-across",
                param("spacing2"),
                PatternField::GapAcross,
            ))
            .child(field(
                "pattern-count-across",
                param("count2"),
                PatternField::CountAcross,
            ));
        body = body.child(crate::feature_overlay::tool_section_switched(
            state_entity,
            state,
            t,
            "pattern.across",
            boxes[ACROSS_BOX].label.text(),
            ("pattern.second", tool.second),
            why.as_ref(),
            div()
                .flex()
                .flex_col()
                .child(way("pattern-across", ACROSS_BOX, &tool.across))
                .child(reverse("pattern-flip-across", true, tool.across.is_some()))
                .child(greyed("pattern-values-across", values.into_any_element())),
        ));
    }
    // the instances it leaves out, by place: a copy
    // clicked while this box takes clicks, its × making it again
    let skipped = tool.skipped();
    let skip = crate::pick_box::pick_box("pattern-skip")
        .active(tool.active == SKIP_BOX)
        .tab(tool.next_box() == SKIP_BOX)
        .target(|s| s.run("pattern.box", json!({ "index": 2 })))
        .empty(boxes[2].prompt.text(), words::NONE.text())
        .entries(skipped.len(), |i| {
            use cad_core::assembly::ROW;
            let (along, row) = (skipped[i] % ROW + 1, skipped[i] / ROW + 1);
            let label = match tool.has_second() {
                true => words::instance_i_of_row(&along, &row).to_string(),
                false => words::instance_i(&along).to_string(),
            };
            crate::pick_box::PickEntry::new("pattern-skipped", i, label)
                .remove_cmd("pattern.unpick", json!({ "box": 2, "index": i }))
        });
    body = body.child(tool_section(
        state_entity,
        state,
        t,
        "pattern.skip",
        boxes[2].label.text(),
        div().child(skip.looked(tool.viewing).render(state_entity, t)),
    ));
    card = card.child(crate::controls::with_thumb(body, body_scroll, false, t));
    let mut keys: Vec<(&'static str, Option<String>)> = vec![
        (
            cad_words::app::OK.text(),
            Some(crate::command_bar::OK_KEYS.text().to_owned()),
        ),
        (
            cad_words::app::CANCEL.text(),
            state.key_label("selection.clear"),
        ),
        (words::NEXT_BOX.text(), Some(words::TAB.text().to_owned())),
        (words::TYPE_A_VALUE.text(), Some("0\u{2013}9".to_owned())),
    ];
    if tool.viewing {
        keys = crate::feature_overlay::view_keys(state);
    }
    vec![
        tool_card_at(state, card),
        keys_card(
            state_entity,
            t,
            &keys,
            "pattern.accept",
            "pattern.cancel",
            tool.ok_waits().map(|w| w.render().into_owned()),
        ),
    ]
}

/// A tangent's side of the flat face it touches: what Flip changes, and
/// Flip.
fn flip_row(state_entity: &Entity<AppState>, state: &AppState) -> gpui::Div {
    let t = &state.theme;
    div()
        .mt(crate::kit::dense(6.))
        .h(crate::kit::dense(32.))
        .px(crate::kit::dense(12.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.5))
                .text_color(c(t.ui.text))
                .child(words::TOUCHES_THE_FACE_ON_ONE_SIDE.text()),
        )
        .child(small_button(
            state_entity,
            t,
            "mate-flip",
            words::FLIP.text(),
            "mate.flip",
            true,
        ))
}

/// The value follows a variable and was clicked or typed at: why nothing
/// happened and where it is changed, with Show Variable, Vary by
/// Configuration and Unlink (as a feature tool's card).
fn refused_card(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tool: &MateTool,
) -> Option<gpui::AnyElement> {
    let t = &state.theme;
    let d = state.active()?;
    let note = tool.refused_note(d.state.variables())?;
    let name = tool.refused_variable()?;
    let varies = d
        .state
        .variables()
        .iter()
        .any(|v| v.name == name && v.varies);
    let mut actions = div()
        .mt(crate::kit::dense(6.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(crate::kit::dense(6.))
        .child(crate::file_views::button(
            state_entity,
            t,
            "mate-show-variable".into(),
            words::SHOW_VARIABLE.text(),
            None,
            true,
            ("variable.show_bound", serde_json::Value::Null),
        ));
    if d.many_configurations() && !varies {
        actions = actions.child(crate::file_views::button(
            state_entity,
            t,
            "mate-vary".into(),
            words::VARY_BY_CONFIGURATION.text(),
            None,
            false,
            (
                "configuration.vary",
                json!({ "variable": name, "varies": true }),
            ),
        ));
    }
    actions = actions.child(crate::file_views::button(
        state_entity,
        t,
        "mate-unlink".into(),
        words::UNLINK.text(),
        None,
        false,
        ("variable.unlink_field", serde_json::Value::Null),
    ));
    Some(
        div()
            .mx(crate::kit::dense(10.))
            .mt(crate::kit::dense(4.))
            .px(crate::kit::dense(8.))
            .py(crate::kit::dense(6.))
            .rounded(crate::kit::radius(6.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.warning))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(c(t.ui.text))
            .child(note)
            .child(actions)
            .on_mouse_down(MouseButton::Left, stop)
            .into_any_element(),
    )
}

/// The distance or angle: the shared value field's look, Flip, and its limits:
/// a switch, and under it the minimum and the maximum, each empty where that end
/// is open.
fn value_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tool: &MateTool,
    kind: MateKind,
) -> impl IntoElement {
    use gpui::prelude::FluentBuilder as _;
    let t = &state.theme;
    let st = state_entity.clone();
    let row = |which: MateField, label: &'static str| {
        value_field_row(state_entity, state, tool, which, label)
    };
    let wrong = tool.limits_wrong();
    div()
        .flex()
        .flex_col()
        .child(
            row(MateField::Value, kind.shown()).children(tool.flips().then(|| {
                small_button(
                    state_entity,
                    t,
                    "mate-flip",
                    words::FLIP.text(),
                    "mate.flip",
                    true,
                )
            })),
        )
        .children(typing_error(t, tool, MateField::Value))
        .child(
            div()
                .mt(crate::kit::dense(4.))
                .px(crate::kit::dense(12.))
                .child(crate::controls::switch_row(
                    "mate-limits",
                    t,
                    words::LIMITS.text(),
                    Some(words::MOVES_BETWEEN_A_MINIMUM_AND_A.text().into()),
                    tool.limited,
                    move |on, _, cx| {
                        st.update(cx, |s, cx| {
                            s.run("mate.limits", json!({ "on": on }));
                            cx.notify();
                        });
                    },
                )),
        )
        .when(tool.is_limited(), |d| {
            d.child(
                div()
                    .pl(crate::kit::dense(12.))
                    .child(row(MateField::Least, words::MINIMUM.text()))
                    .children(typing_error(t, tool, MateField::Least))
                    .child(row(MateField::Most, words::MAXIMUM.text()))
                    .children(typing_error(t, tool, MateField::Most)),
            )
        })
        // two that contradict each other; none yet is what to do next
        .children(wrong.map(|why| {
            let open = tool.limits.least.is_none() && tool.limits.most.is_none();
            div()
                .px(crate::kit::dense(12.))
                .pt(crate::kit::dense(4.))
                .text_size(px(11.5))
                .text_color(c(if open { t.ui.text_muted } else { t.ui.error }))
                .child(crate::kit::Said::said(&why))
        }))
        .children(refused_card(state_entity, state, tool))
}

/// Why what is typed in one of the Mate tool's fields is not taken.
fn typing_error(t: &Theme, tool: &MateTool, which: MateField) -> Option<gpui::Div> {
    let e = (tool.entry.as_ref())
        .filter(|_| tool.typing == which)?
        .error
        .as_ref()?;
    Some(
        div()
            .px(crate::kit::dense(12.))
            .text_size(px(11.5))
            .text_color(c(t.ui.error))
            .child(crate::kit::Said::said(e)),
    )
}

/// One of the Mate tool's values: its name and its field.
fn value_field_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tool: &MateTool,
    which: MateField,
    label: &'static str,
) -> gpui::Div {
    let t = &state.theme;
    let units = state.units();
    let entry = tool.entry.as_ref().filter(|_| tool.typing == which);
    let (value, expression) = tool.field(which);
    let shown_value = value.map(|v| units.show(v, tool.value_kind().into()));
    let vars = state
        .active()
        .map(|d| d.state.variables())
        .unwrap_or_default();
    let shown = match (entry, expression, shown_value) {
        (Some(f), _, _) => f.text().to_owned(),
        (None, Some(e), Some(v)) => crate::value_field::bound_label(
            e,
            v,
            tool.value_kind(),
            units,
            &cad_core::units::Vars(vars),
        ),
        (None, _, Some(v)) => v.to_string(),
        (None, _, None) => words::NO_LIMIT.text().to_owned(),
    };
    let id = match which {
        MateField::Value => "mate-value",
        MateField::Least => "mate-least",
        MateField::Most => "mate-most",
    };
    crate::expression_view::row(
        t,
        label,
        crate::expression_view::field(
            id,
            t,
            state.variables(),
            entry,
            shown,
            expression,
            96.,
            true,
            Some(
                crate::field_mouse::ValueCaret::new(
                    state_entity,
                    crate::field_mouse::mate_buf(which),
                )
                .opens(move |s| s.run("mate.type_value", json!({ "field": which.name() }))),
            ),
        ),
    )
    .mt(crate::kit::dense(6.))
    .px(crate::kit::dense(12.))
}

/// Move or Rotate Component's card (the gizmo's
/// prototype): what to do, the distance or angle along or about the axis
/// last dragged, typed; the keys bottom right.
pub fn transform_panel(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    use crate::assembly_edit::Motion;
    use crate::feature_overlay::{card_note, keys_card, tool_card, tool_card_at};
    let t = &state.theme;
    let Some(d) = state.active() else {
        return vec![];
    };
    let Some(tool) = d.assembly.as_ref().and_then(|v| v.transform.as_ref()) else {
        return vec![];
    };
    let (icon, title) = match tool.motion {
        Motion::Move => ("component-move", words::MOVE_COMPONENT.text()),
        Motion::Rotate => ("component-rotate", words::ROTATE_COMPONENT.text()),
    };
    let mut card = tool_card(state_entity, state, icon, title.to_owned(), false, None);
    // one, its mates holding it as it goes; several together, their mates
    // solved on release; none, why
    let taken = crate::assembly_state::component_gizmo(d).map(|(_, c)| c.len());
    let picked = crate::assembly_state::selected_components(d);
    let note = match (taken, tool.motion) {
        (Some(1), Motion::Move) => words::DRAG_AN_ARROW_A_SQUARE_OR.text().into(),
        (Some(1), Motion::Rotate) => words::DRAG_A_RING_TO_TURN_IT.text().into(),
        (Some(n), Motion::Move) => words::drag_an_arrow_a_square_or_2(all_of(n)).to_string(),
        (Some(n), Motion::Rotate) => words::drag_a_ring_to_turn_n(all_of(n)).to_string(),
        (None, _) if picked.is_empty() => words::SELECT_FLOATING_COMPONENTS.text().into(),
        (None, _) => crate::assembly_grab::movable(d)
            .err()
            .map(|e| e.render().into_owned())
            .unwrap_or_default(),
    };
    card = card.child(card_note(t, note, false));
    // those selected that stay say why
    if taken.is_some()
        && let Ok((_, stay)) = crate::assembly_grab::movable(d)
        && !stay.is_empty()
    {
        let said = stay
            .into_iter()
            .reduce(cad_words::app::clauses)
            .unwrap_or_default();
        card = card.child(card_note(t, said.render().into_owned(), false));
    }
    let q = match tool.motion {
        Motion::Move => cad_core::units::Quantity::Length,
        Motion::Rotate => cad_core::units::Quantity::Angle,
    };
    let shown = match &tool.entry {
        Some(f) => f.text().to_owned(),
        None => state.units().show(tool.amount, q).to_string(),
    };
    card = card.child(
        crate::expression_view::row(
            t,
            tool.value_label(),
            crate::expression_view::field(
                "transform-value",
                t,
                state.variables(),
                tool.entry.as_ref(),
                shown,
                None,
                96.,
                true,
                Some(
                    crate::field_mouse::ValueCaret::new(
                        state_entity,
                        crate::field_mouse::transform_buf(),
                    )
                    .opens(|s| s.run("assembly.transform_type", serde_json::Value::Null)),
                ),
            ),
        )
        .mt(crate::kit::dense(6.))
        .mb(crate::kit::dense(10.))
        .px(crate::kit::dense(12.)),
    );
    let keys: Vec<(&'static str, Option<String>)> = vec![
        (
            cad_words::app::OK.text(),
            Some(crate::command_bar::OK_KEYS.text().to_owned()),
        ),
        (
            cad_words::app::CANCEL.text(),
            state.key_label("selection.clear"),
        ),
        (words::TYPE_A_VALUE.text(), Some("0\u{2013}9".to_owned())),
    ];
    vec![
        tool_card_at(state, card),
        keys_card(
            state_entity,
            t,
            &keys,
            "assembly.transform_accept",
            "assembly.transform_cancel",
            None,
        ),
    ]
}

/// Several components, as Move and Rotate Component's note says them:
/// "both", else "all 3".
fn all_of(n: usize) -> cad_words::Text {
    match n {
        2 => words::BOTH.into(),
        n => words::all_n(&n),
    }
}

/// The Insert Components list in a tool's card, bottom left as a part
/// tool's: the parts open in the app, a click
/// inserting one, and a file; Esc closes it.
pub fn insert_panel(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    use crate::feature_overlay::{keys_card, tool_card, tool_card_at, tool_section};
    let t = &state.theme;
    let Some(v) = state.active().and_then(|d| d.assembly.as_ref()) else {
        return vec![];
    };
    if !v.inserting {
        return vec![];
    }
    // the rows a drawing's models list too (`insert_list`): one look, each
    // open file's branch and version beside it
    let parts = state.insertable_parts();
    let mut list = div().flex().flex_col().gap(crate::kit::dense(2.));
    if parts.is_empty() {
        list = list.child(crate::insert_list::nothing_open(
            state,
            words::NOTHING_OPEN_TO_BRING_IN_OPEN.text(),
        ));
    }
    for (i, label, saved, assembly, doc) in parts {
        list = list.child(crate::insert_list::open_row(
            state_entity,
            state,
            crate::insert_list::OpenChoice {
                doc,
                name: format!("insert/{label}"),
                label,
                assembly,
                refused: (!saved).then_some(words::SAVE_IT_FIRST.text()),
                command: "assembly.insert",
                args: json!({ "part": i, "place": true }),
                id: format!("insert-part-{i}"),
                arguments: state
                    .doc(doc)
                    .and_then(|d| d.state.algo.as_ref())
                    .map(|a| a.declared.len()),
            },
        ));
    }
    let browse = crate::insert_list::file_row(
        state_entity,
        state,
        "insert-browse".into(),
        "assembly.insert_browse",
        serde_json::Value::Null,
        "insert/browse".into(),
    );
    // the PDM's library, in a dialog: only while it is on
    let pdm = crate::insert_list::pdm_row(
        state_entity,
        state,
        "insert-pdm".into(),
        "insert/pdm".into(),
    )
    .map(|row| {
        tool_section(
            state_entity,
            state,
            t,
            "insert.pdm",
            words::FROM_IMBREX.text(),
            div().child(row),
        )
    });
    let card = tool_card(
        state_entity,
        state,
        "plus",
        words::INSERT_COMPONENTS.text().to_owned(),
        false,
        None,
    )
    .child(tool_section(
        state_entity,
        state,
        t,
        "insert.parts",
        words::OPEN_PARTS_AND_ASSEMBLIES.text(),
        list,
    ))
    .child(tool_section(
        state_entity,
        state,
        t,
        "insert.file",
        words::FROM_A_FILE.text(),
        div().child(browse),
    ))
    .children(pdm);
    // one going in: a click in the view puts it down, OK leaves it where it
    // shows, Cancel takes it out; a part of several solid
    // bodies offers Split parts
    let card = match split_section(state_entity, state) {
        Some(sec) => card.child(sec),
        None => card,
    };
    if v.placing.is_some() {
        return vec![
            tool_card_at(state, card),
            keys_card(
                state_entity,
                t,
                &[
                    (
                        words::PUT_IT_DOWN.text(),
                        Some(words::CLICK.text().to_owned()),
                    ),
                    (
                        cad_words::app::OK.text(),
                        Some(crate::command_bar::OK_KEYS.text().to_owned()),
                    ),
                    (
                        cad_words::app::CANCEL.text(),
                        state.key_label("selection.clear"),
                    ),
                ],
                "assembly.place_accept",
                "assembly.place_cancel",
                None,
            ),
        ];
    }
    vec![
        tool_card_at(state, card),
        keys_card(
            state_entity,
            t,
            &[
                (
                    words::CHOOSE_ONE_FROM_THE_LIST.text(),
                    Some(words::CLICK.text().to_owned()),
                ),
                // Esc closes it, as it ends a tool (the
                // keymap's)
                (
                    cad_words::app::CANCEL.text(),
                    state.key_label("selection.clear"),
                ),
            ],
            "assembly.insert_close",
            "assembly.insert_close",
            None,
        ),
    ]
}

/// The placing card's Split parts: for a part of two or more solid bodies
/// on the pointer, a switch, off at every insert (the part goes in whole);
/// on, its bodies to tick, each with its part number where the part is open
/// here, each ticked going in as a component of its own, placed as it sits
/// in the part.
fn split_section(state_entity: &Entity<AppState>, state: &AppState) -> Option<gpui::Div> {
    use crate::feature_overlay::tool_section;
    let t = &state.theme;
    let d = state.active()?;
    let a = d.state.assembly.as_ref()?;
    let p = d.assembly.as_ref()?.placing.as_ref()?;
    let again = p.again.as_ref()?;
    // the part whole on the pointer says its bodies; split, they are kept
    let bodies: Vec<(ObjectName, String)> = if again.bodies.is_empty() {
        p.made
            .first()
            .and_then(|(n, _)| a.component(n))
            .map(|c| {
                // a body that is its own part
                c.own_bodies
                    .iter()
                    .filter(|b| b.own)
                    .map(|b| (b.name.clone(), b.label.clone()))
                    .collect()
            })
            .unwrap_or_default()
    } else {
        again.bodies.clone()
    };
    if bodies.is_empty() {
        return None;
    }
    // the part open in a tab says each body's number
    let open = match &again.source {
        cad_protocol::assembly::PartSource::Open { part } => state.doc(*part),
        cad_protocol::assembly::PartSource::File { path, .. } => state
            .documents
            .iter()
            .find(|o| o.state.path.as_deref() == Some(path.as_path())),
    };
    let st = state_entity.clone();
    let on = again.split;
    let mut body = div()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .child(crate::controls::switch_row(
            "insert-split",
            t,
            words::SPLIT_PARTS.text(),
            Some(words::EACH_BODY_TICKED_GOES_IN_AS.text().into()),
            on,
            move |v, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("assembly.insert_split", json!({ "on": v }));
                    cx.notify();
                })
            },
        ));
    if !on {
        body = body.child(
            div()
                .px(crate::kit::dense(8.))
                .pb(crate::kit::dense(4.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(
                    words::one_component_display_name_as_the(
                        &(p.made
                            .first()
                            .and_then(|(n, _)| a.component(n))
                            .map_or_else(|| again.label.clone(), |c| c.display_name())),
                    )
                    .to_string(),
                ),
        );
    } else {
        // a part of a hundred bodies: the list scrolls inside the card
        let mut ticks = div().flex().flex_col().gap(crate::kit::dense(2.));
        for (name, label) in &bodies {
            let ticked = again.ticked.contains(name);
            // one that is only the body's name (its part has no part
            // number) is not said again beside it
            let number = open
                .and_then(|o| crate::app_state::body_numbers::number_of(o, name))
                .map(|n| n.part_number.shown.clone())
                .filter(|n| n.trim() != label.trim());
            let st = state_entity.clone();
            let arg = name.to_string();
            ticks = ticks.child(
                div()
                    .id(gpui::SharedString::from(format!("insert-body-{name}")))
                    .h(crate::kit::dense(26.))
                    .px(crate::kit::dense(8.))
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(8.))
                    .rounded(crate::kit::radius(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                    .child(crate::import_panel::checkbox(
                        t,
                        if ticked {
                            crate::import_edit::Ticks::All
                        } else {
                            crate::import_edit::Ticks::None
                        },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(c(t.ui.text))
                            .child(label.clone()),
                    )
                    .children(number.map(|n| {
                        div()
                            .flex_none()
                            .max_w(crate::kit::dense(140.))
                            .min_w_0()
                            .truncate()
                            .font_family(crate::assets::MONO)
                            .text_size(px(11.))
                            .text_color(c(t.ui.text_faint))
                            .child(n)
                    }))
                    .on_click(move |_, _, cx| {
                        st.update(cx, |s, cx| {
                            s.run("assembly.insert_tick", json!({ "body": arg }));
                            cx.notify();
                        })
                    }),
            );
        }
        body = body.child(crate::feature_overlay::card_list("insert-bodies", t, ticks));
    }
    Some(
        tool_section(
            state_entity,
            state,
            t,
            "insert.split",
            words::BODIES.text(),
            body,
        )
        .min_h_0(),
    )
}

/// Copies going in: Paste's or Duplicate's card, naming
/// what they are copies of, and its keys as Insert Components' placing has
/// them: a click in the view puts them down, OK leaves them where they show,
/// Cancel takes them out.
pub fn paste_panel(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    use crate::feature_overlay::{keys_card, tool_card, tool_card_at, tool_section};
    let t = &state.theme;
    let Some(d) = state.active() else {
        return vec![];
    };
    let (Some(a), Some(p)) = (
        d.state.assembly.as_ref(),
        d.assembly.as_ref().and_then(|v| v.placing.as_ref()),
    ) else {
        return vec![];
    };
    let Some(title) = p.copying else {
        return vec![];
    };
    let mut list = div().flex().flex_col().gap(crate::kit::dense(2.));
    for name in &p.of {
        let Some(comp) = a.component(name) else {
            continue;
        };
        list = list.child(
            div()
                .h(crate::kit::dense(26.))
                .px(crate::kit::dense(8.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .text_size(px(12.5))
                .child(ic(
                    if comp.sub.is_some() {
                        "start-assembly"
                    } else {
                        "part"
                    },
                    14.,
                    t.ui.text_muted,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text))
                        .child(comp.display_name()),
                ),
        );
    }
    let card = tool_card(
        state_entity,
        state,
        "copy",
        title.text().to_owned(),
        false,
        None,
    )
    .child(tool_section(
        state_entity,
        state,
        t,
        "paste.of",
        words::COPIES_OF.text(),
        list,
    ));
    let put = words::put_them_down(&p.of.len()).to_string();
    // greyed until the engine has made them, saying so
    let waits = (!p.ready()).then(|| words::THE_COPIES_ARE_ON_THEIR_WAY.text().to_owned());
    vec![
        tool_card_at(state, card),
        keys_card(
            state_entity,
            t,
            &[
                (put.as_str(), Some(words::CLICK.text().to_owned())),
                (
                    cad_words::app::OK.text(),
                    Some(crate::command_bar::OK_KEYS.text().to_owned()),
                ),
                (
                    cad_words::app::CANCEL.text(),
                    state.key_label("selection.clear"),
                ),
            ],
            "assembly.place_accept",
            "assembly.place_cancel",
            waits,
        ),
    ]
}

/// Split Part…'s card: the component's part's solid bodies to keep, each
/// mate of the component and where it goes, and that only Undo puts it back
/// together. OK replaces the component with one for each body kept, each
/// where it sat.
pub fn split_panel(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    use crate::feature_overlay::{keys_card, tool_card, tool_card_at, tool_section};
    use gpui::prelude::FluentBuilder as _;
    let t = &state.theme;
    let Some(d) = state.active() else {
        return vec![];
    };
    let (Some(a), Some(sp)) = (
        d.state.assembly.as_ref(),
        d.assembly.as_ref().and_then(|v| v.splitting.as_ref()),
    ) else {
        return vec![];
    };
    let Some(comp) = a.component(&sp.component) else {
        return vec![];
    };
    let row = |id: String, left: AnyElement, label: String, right: Option<(String, bool)>| {
        div()
            .id(gpui::SharedString::from(id))
            .h(crate::kit::dense(26.))
            .px(crate::kit::dense(8.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .rounded(crate::kit::radius(6.))
            .child(left)
            .child(
                div()
                    .flex_1()
                    .min_w(crate::kit::dense(80.))
                    .truncate()
                    .text_size(px(12.5))
                    .text_color(c(t.ui.text))
                    .child(label),
            )
            .children(right.map(|(text, warn)| {
                div()
                    .flex_shrink(1.)
                    .min_w_0()
                    .max_w(crate::kit::dense(150.))
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(c(if warn { t.ui.warning } else { t.ui.text_muted }))
                    .child(text)
            }))
    };
    let mut card = tool_card(
        state_entity,
        state,
        "cut-bodies",
        words::split_display_name(&comp.display_name()).to_string(),
        false,
        None,
    );
    let Some(plan) = sp.plan.as_ref() else {
        card = card.child(
            div()
                .px(crate::kit::dense(12.))
                .py(crate::kit::dense(8.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(words::READING_THE_PARTS_BODIES.text()),
        );
        return vec![
            tool_card_at(state, card),
            keys_card(
                state_entity,
                t,
                &[(
                    cad_words::app::CANCEL.text(),
                    state.key_label("selection.clear"),
                )],
                "assembly.split_accept",
                "assembly.split_cancel",
                Some(words::STILL_READING_THE_PARTS_BODIES.text().into()),
            ),
        ];
    };
    // the part, in the configuration this component uses
    let used = d
        .use_of(comp)
        .and_then(|l| l.configuration_name())
        .map(str::to_owned);
    if let Some(name) = used {
        card = card.child(
            div()
                .px(crate::kit::dense(12.))
                .pt(crate::kit::dense(6.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(
                    words::label_in_name_the_configuration_it(&comp.part.label, &name).to_string(),
                ),
        );
    }
    let mut bodies = div().flex().flex_col().gap(crate::kit::dense(2.));
    for (name, label) in &plan.bodies {
        let ticked = sp.ticked.contains(name);
        let st = state_entity.clone();
        let arg = name.to_string();
        // its row pointed at lights it in the view, as its row in the tree
        // does
        let hover = state_entity.clone();
        let top = sp.component.clone();
        let pointed = InnerPick {
            component: top.clone(),
            item: cad_core::assembly::HiddenItem {
                path: vec![],
                body: Some(name.clone()),
            },
        };
        bodies = bodies.child(
            row(
                format!("split-body-{name}"),
                crate::import_panel::checkbox(
                    t,
                    if ticked {
                        crate::import_edit::Ticks::All
                    } else {
                        crate::import_edit::Ticks::None
                    },
                )
                .into_any_element(),
                label.clone(),
                None,
            )
            .cursor_pointer()
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .on_hover(move |on, _, cx| {
                let p = pointed.clone();
                hover.update(cx, |s, cx| {
                    if s.set_inner_hover(p, *on) {
                        cx.notify();
                    }
                })
            })
            .on_click(move |_, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("assembly.split_tick", json!({ "body": arg }));
                    cx.notify();
                })
            }),
        );
    }
    // All above them, as an import's bodies have it
    let ticks = match sp.ticked.len() {
        0 => crate::import_edit::Ticks::None,
        n if n == plan.bodies.len() => crate::import_edit::Ticks::All,
        _ => crate::import_edit::Ticks::Some,
    };
    let on = ticks != crate::import_edit::Ticks::All;
    let st = state_entity.clone();
    let list = div()
        .flex()
        .flex_col()
        .min_h_0()
        .when(plan.bodies.len() > 1, |l| {
            l.child(
                row(
                    "split-body-all".to_owned(),
                    crate::import_panel::checkbox(t, ticks).into_any_element(),
                    words::ALL_BODIES.text().to_owned(),
                    None,
                )
                .flex_none()
                .cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| {
                        s.run("assembly.split_tick", json!({ "all": on }));
                        cx.notify();
                    })
                }),
            )
        })
        .child(crate::feature_overlay::card_list("split-bodies", t, bodies));
    // a part of a hundred bodies: each list scrolls inside the card
    card = card.child(
        tool_section(
            state_entity,
            state,
            t,
            "split.bodies",
            if plan.rest.is_empty() {
                words::BODIES_TO_KEEP.text()
            } else {
                words::BODIES_TO_SPLIT_OFF.text()
            },
            list,
        )
        .min_h_0(),
    );
    // its pieces stay, as the part
    if !plan.rest.is_empty() {
        card = card.child(
            div()
                .px(crate::kit::dense(12.))
                .pt(crate::kit::dense(4.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(
                    words::names_are_part_of_part(
                        &comp.display_name(),
                        plan.rest.len(),
                        cad_words::and_list_text(&plan.rest),
                        &comp.part.label,
                    )
                    .to_string(),
                ),
        );
    }
    // where each mate goes: the body it is on, kept or not
    let label_of = |n: &ObjectName| {
        plan.bodies
            .iter()
            .find(|(x, _)| x == n)
            .map_or_else(|| n.to_string(), |(_, l)| l.clone())
    };
    let first = plan
        .bodies
        .iter()
        .find(|(n, _)| sp.ticked.contains(n))
        .map(|(_, l)| format!("{l}<…>"));
    if !plan.mates.is_empty() {
        let mut mates = div().flex().flex_col().gap(crate::kit::dense(2.));
        for (name, label, body) in &plan.mates {
            let split_off = |b: &ObjectName| plan.bodies.iter().any(|(n, _)| n == b);
            let goes = match body {
                Some(b) if sp.ticked.contains(b) => {
                    (words::moves_to_b(&label_of(b)).to_string(), false)
                }
                Some(b) if split_off(b) => {
                    (words::on_b_attach_again(&label_of(b)).to_string(), true)
                }
                // on what stays
                _ if !plan.rest.is_empty() => (
                    words::stays_on_name(&comp.display_name()).to_string(),
                    false,
                ),
                Some(b) => (words::on_b_attach_again(&label_of(b)).to_string(), true),
                None => (
                    first
                        .as_ref()
                        .map(|f| words::goes_to_clone(f).to_string())
                        .unwrap_or_default(),
                    false,
                ),
            };
            mates = mates.child(row(
                format!("split-mate-{name}"),
                ic("mate", 13., t.ui.text_muted).into_any_element(),
                label.clone(),
                Some(goes),
            ));
        }
        card = card.child(
            tool_section(
                state_entity,
                state,
                t,
                "split.mates",
                words::MATES.text(),
                crate::feature_overlay::card_list("split-mates", t, mates),
            )
            .min_h_0(),
        );
    }
    // what leaves, and that only Undo puts it back
    let left: Vec<String> = plan
        .bodies
        .iter()
        .filter(|(n, _)| !sp.ticked.contains(n))
        .map(|(_, l)| l.clone())
        .collect();
    /// How many of the bodies that leave are named: more are counted.
    const NAMED: usize = 4;
    let said = match left.as_slice() {
        many if many.len() > NAMED => {
            words::count_leave_the_assembly_a_split(many.len()).to_string()
        }
        [] => words::A_SPLIT_PART_CANNOT_BE_PUT.text().to_owned(),
        [one] => words::one_leaves_the_assembly_a_split(&one).to_string(),
        many => words::many_leave_the_assembly_a_split(&and_names(many)).to_string(),
    };
    card = card.child(
        div()
            .flex_none()
            .flex()
            .gap(crate::kit::dense(8.))
            .mx(crate::kit::dense(10.))
            .my(crate::kit::dense(8.))
            .px(crate::kit::dense(10.))
            .py(crate::kit::dense(8.))
            .rounded(crate::kit::radius(8.))
            .border_1()
            .border_color(c(t.ui.warning))
            .text_size(px(12.))
            .line_height(px(17.))
            .child(
                div()
                    .flex_none()
                    .pt(px(2.))
                    .child(ic("warn", 13., t.ui.warning)),
            )
            .child(div().flex_1().min_w_0().child(said)),
    );
    vec![
        tool_card_at(state, card),
        keys_card(
            state_entity,
            t,
            &[
                (
                    cad_words::app::OK.text(),
                    Some(crate::command_bar::OK_KEYS.text().to_owned()),
                ),
                (
                    cad_words::app::CANCEL.text(),
                    state.key_label("selection.clear"),
                ),
            ],
            "assembly.split_accept",
            "assembly.split_cancel",
            sp.ticked
                .is_empty()
                .then(|| words::TICK_A_BODY_TO_KEEP.text().into()),
        ),
    ]
}

/// Names in a sentence: "A and B", "A, B and C".
fn and_names(items: &[String]) -> String {
    cad_words::and_list(items)
}

/// Isolate's pill in the view's banners (`view_banners`): how many levels are in and what
/// shows, with Exit Isolate, which goes out one level; a
/// part's too, its levels alone.
pub fn isolate_pill(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let t = &state.theme;
    let d = state.active()?;
    let (levels, showing, exit) = match d.assembly.as_ref() {
        Some(v) => (
            v.isolated.len(),
            Some(words::n_component_else_showing(v.isolated.last()?.len()).to_string()),
            "assembly.exit_isolate",
        ),
        None => (d.isolated.len(), None, "selection.exit_isolate"),
    };
    if levels == 0 {
        return None;
    }
    let title = crate::assembly_state::isolated_text(levels);
    Some(
        div()
            .h(px(32.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(crate::kit::radius(8.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.accent))
            .text_size(px(12.5))
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_strong))
                    .child(crate::kit::Said::said(&title)),
            )
            .children(showing.map(|s| div().text_color(c(t.ui.text_muted)).child(s)))
            .child(small_button(
                state_entity,
                t,
                "exit-isolate",
                words::EXIT_ISOLATE.text(),
                exit,
                true,
            ))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::assembly::{Assembly, Mate, MateRef, PartLink};

    #[test]
    fn definitions_read_as_the_usual_words() {
        let mut a = Assembly {
            mates: vec![Mate {
                name: "Joint".into(),
                label: "Distance1".into(),
                kind: MateKind::Distance,
                first: MateRef::new("A", "Face1"),
                second: MateRef::new("B", "Face2"),
                align: MateAlign::AntiAligned,
                value: Some(3.0),
                flip: false,
                limits: None,
                align_axes: false,
                expression: None,
                suppressed: false,
                left_out: false,
                status: MateStatus::Conflicting,
            }],
            ..Default::default()
        };
        a.definition = Definition::Under { dof: 3 };
        assert_eq!(
            definition_text(&a),
            ("Under Defined · 3 free to move".into(), false)
        );
        a.definition = Definition::Over {
            mates: vec!["Joint".into()],
        };
        assert_eq!(
            definition_text(&a),
            ("Over Defined · Distance1".into(), true)
        );
        a.definition = Definition::Fully;
        assert_eq!(definition_text(&a).0, "Fully Defined");
        let c = Component {
            name: "B".into(),
            label: "Pin".into(),
            instance: 2,
            visible: true,
            part: PartLink {
                missing: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let r = component_row(&c, false, true);
        assert_eq!(r.label, "Pin<2>");
        assert_eq!(r.toggle, Some("B".into()), "it opens on its planes");
        // missing is the warning a drawing's lost part is, not an error
        assert!(r.missing && !r.error);
        assert_eq!(r.note.as_deref(), Some(words::MISSING_TAG.text()));
    }

    /// A component's planes and origin under it, the
    /// origin opening on its axes, each picked as a mate's side.
    #[test]
    fn a_component_opens_on_its_planes_axes_and_origin() {
        let owner = ObjectName::from("Block");
        let none = |_: &MateRef| false;
        let closed = datum_rows(&owner, 1, false, &none);
        assert_eq!(
            closed.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(),
            ["Front Plane", "Top Plane", "Right Plane", "Origin"]
        );
        assert_eq!(closed[3].toggle, Some(origin_key(&owner)));
        assert!(closed[3].closed);
        let picked = |r: &MateRef| r.datum == Some(Datum::YAxis);
        let open = datum_rows(&owner, 1, true, &picked);
        assert_eq!(open.len(), 7);
        let y = open.iter().find(|r| r.label == "Y Axis").unwrap();
        assert_eq!((y.depth, y.icon, y.selected), (2, "axis", true));
        assert_eq!(y.datum, Some(MateRef::datum("Block", Datum::YAxis)));
    }
}
