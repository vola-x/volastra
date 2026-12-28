//! Groups in a part: the commands that make, take apart, rename and
//! select them, what of the selection a group holds, what selecting a
//! group selects, and the Group selection filter (6) standing what is
//! clicked, hovered or boxed for its group. The model is
//! `cad_core::groups`.
//!
//! - **Group** (⌘G) makes a group of what is selected: a body, by any
//!   face, edge or vertex of it (a face is its body's, never grouped apart
//!   from it), a curve of the Curves (or a point of one) as its curve, a
//!   plane, axis, point or sketch whole. A group all of whose items are
//!   selected goes in whole, as a sub-group. The new group goes into the
//!   lowest group holding all it takes.
//! - **Ungroup** (⇧⌘G) takes a group away, what it held going to its parent;
//!   **Remove from Group** takes what is selected out of its groups.
//! - A click on a group's row selects the group alone (as a folder's): F2
//!   renames it, Group puts it in a new group, Ungroup takes it away. Its
//!   menu's Select All selects what it holds.
//! - Each is one step of the part's Undo (`AppStep::Groups`) and a change to
//!   the part; the groups are kept in its file (`files`, `groups`).
//! - **The filter**: with Groups on (6, or Shift+6 beside the kinds) a
//!   gesture of the view's (a click, a box, the Curves' click) selects, for
//!   each thing it took that is in a group, everything in the lowest group
//!   it is in and every group below it; with Shift it adds that, or takes
//!   it out when it took something out. Alone, what is in no group is not
//!   taken. The hover lights the group's bodies. The tree is not filtered:
//!   a row selects itself, a group's row the group.
//! - A curve of the Curves deleted leaves its group and goes back where it
//!   was in it when an Undo or Redo brings it back ([`CurveFollow`]), so the
//!   groups come out the same either way.
//!
//! A child module of `app_state`.

use super::*;
use crate::part_state::{AppStep, PartField};
use cad_core::groups::{GroupId, Groups, Left, Member};
use cad_protocol::sketch::SpaceShape;
use cad_words::StepName;
use cad_words::ui::app_groups as words;

/// The steps that change the part's groups.
pub const MAKE_STEP: cad_words::Msg = words::GROUP;
pub const UNGROUP_STEP: cad_words::Msg = words::UNGROUP;
pub const REMOVE_STEP: cad_words::Msg = words::REMOVE_FROM_GROUP;
pub const RENAME_STEP: cad_words::Msg = words::RENAME_GROUP;
pub const MOVE_STEP: cad_words::Msg = words::MOVE_TO_GROUP;
pub const MOVE_GROUP_STEP: cad_words::Msg = words::MOVE_GROUP;

/// A row of the Outliner by the key `outline_drag` carries and drops it on: `{"body"}` by lasting id, `{"group"}`,
/// `{"member"}` a curve or reference in a group as the group names it, and
/// `{"groups": true}` the Groups heading.
#[derive(Clone, Debug, PartialEq)]
pub enum OutlineRow {
    Body(ObjectName),
    Group(GroupId),
    Member(Member),
    Groups,
}

impl OutlineRow {
    pub fn of(key: &Value) -> Option<OutlineRow> {
        if let Some(b) = key.get("body").and_then(Value::as_str) {
            return Some(OutlineRow::Body(ObjectName::from(b)));
        }
        if let Some(g) = key.get("group").and_then(Value::as_u64) {
            return Some(OutlineRow::Group(g as GroupId));
        }
        if let Some(m) = key.get("member") {
            return serde_json::from_value(m.clone())
                .ok()
                .map(OutlineRow::Member);
        }
        key.get("groups")
            .and_then(Value::as_bool)
            .filter(|g| *g)
            .map(|_| OutlineRow::Groups)
    }
}

/// The tree's key of the Groups folder in `OpenDocument::expanded`.
pub const GROUPS_FOLDER: &str = "__groups";

/// The tree's key of a group's row, and of a folder of one kind in it.
pub fn group_key(id: GroupId) -> ObjectName {
    ObjectName::from(format!("__group:{id}").as_str())
}

pub fn group_folder_key(id: GroupId, kind: &str) -> ObjectName {
    ObjectName::from(format!("__group:{id}:{kind}").as_str())
}

/// How the groups follow the Curves as they come anew (a delete, its Undo, a
/// fold): their shapes as last seen, and the grouped curves deleted, each
/// with where it was and its shape, to go back in when an Undo or Redo
/// brings it back. Kept as long as the part is open, as its Undo is.
#[derive(Clone, Debug, Default)]
pub struct CurveFollow {
    seen: Option<Vec<SpaceShape>>,
    gone: Vec<(Left, SpaceShape)>,
    /// Undos and Redos taken back, and how many the last change seen came
    /// after: a curve comes back into its group through them alone, never
    /// as a curve of its shape drawn anew.
    pub undos: u64,
    undos_seen: u64,
}

impl OpenDocument {
    /// An object a group can hold, as the engine lists it: one a feature
    /// made (a plane, axis, point or sketch of the user's). The part, its
    /// standard planes and its origin belong to no feature
    /// (`ObjectSummary::feature`) and stay out, as do the standard axes,
    /// which are no objects at all. Asked
    /// wherever a member is made or read, so a group saved holding one
    /// lists and selects it no more.
    pub(crate) fn groupable(
        &self,
        name: &ObjectName,
    ) -> Option<&cad_core::document::ObjectSummary> {
        self.state.objects.get(name).filter(|o| o.feature.is_some())
    }

    /// The member `item` of the selection is, as a group names it: a curve
    /// of the Curves (a point of one, its curve), a body by itself or any
    /// face, edge or vertex of it, a sketch by any curve of it, an object
    /// whole if a group can hold it (`groupable`).
    pub(crate) fn member_of(&self, item: &SelectionItem) -> Option<Member> {
        if let Some(curves) = self.free_curves()
            && &item.object == curves
        {
            return match item.element.as_ref().and_then(curves::item_of)? {
                SketchItem::Edge { geo } | SketchItem::Point { geo, .. } if geo.0 >= 0 => {
                    Some(Member::Curve { geo: geo.0 })
                }
                _ => None,
            };
        }
        // a face, edge or vertex of a body: the body; of the part's shape
        // and no body's, nothing (the part is not `groupable`)
        if let Some(e) = &item.element
            && let Some(b) = self.body_of_element(&item.object, e)
        {
            return self
                .body_by_name(b)
                .map(|b| Member::Body { id: b.id.clone() });
        }
        match self.body_by_name(&item.object) {
            Some(b) => Some(Member::Body { id: b.id.clone() }),
            None => self.groupable(&item.object).map(|_| Member::Object {
                name: item.object.clone(),
            }),
        }
    }

    /// What is selected, as a group holds it: a body by itself or anything
    /// of it; a curve once, however many of its points; the Curves whole as
    /// their every curve.
    pub fn selection_members(&self) -> Vec<Member> {
        let mut out: Vec<Member> = vec![];
        let mut push = |m: Member| {
            if !out.contains(&m) {
                out.push(m);
            }
        };
        for b in self.body_rows_selected() {
            if let Some(b) = self.body_by_name(b) {
                push(Member::Body { id: b.id.clone() });
            }
        }
        let curves = self.free_curves().cloned();
        for item in &self.selection.items {
            // the Curves' own row: every curve of them
            if Some(&item.object) == curves.as_ref() && item.element.is_none() {
                for (geo, _) in self.curve_geos() {
                    push(Member::Curve { geo });
                }
                continue;
            }
            if let Some(m) = self.member_of(item) {
                push(m);
            }
        }
        out
    }

    /// The Curves' curves (not construction), each with its name in the
    /// sketcher's words.
    pub fn curve_geos(&self) -> Vec<(i32, String)> {
        let Some(e) = self
            .editor
            .as_ref()
            .filter(|_| self.free_curves().is_some() && self.curves_session.is_some())
        else {
            return vec![];
        };
        e.model
            .state
            .geometry
            .iter()
            .filter(|g| !g.construction && g.id.0 >= 0)
            .map(|g| (g.id.0, crate::sketch_edit::geo_name(&e.model, g.id)))
            .collect()
    }

    /// The items selecting `members` selects now: a body by every face of
    /// it shown (itself where the mock kernel shows none), a curve of the
    /// Curves, an object whole. What the part no longer has, or what is
    /// hidden, nothing.
    pub fn items_of(&self, members: &[&Member]) -> Vec<SelectionItem> {
        let mut out: Vec<SelectionItem> = vec![];
        // bodies by name, their faces found in one pass
        let bodies: HashSet<ObjectName> = members
            .iter()
            .filter_map(|m| match m {
                Member::Body { id } => self
                    .body_by_id(id)
                    .filter(|_| !self.hidden.contains(&crate::part_state::body_key(id)))
                    .map(|b| b.name.clone()),
                _ => None,
            })
            .collect();
        if !bodies.is_empty() {
            if self.face_bodies.is_empty() {
                // the mock kernel shows no shapes: the bodies themselves
                out.extend(bodies.iter().map(|b| SelectionItem {
                    object: b.clone(),
                    element: None,
                }));
            } else {
                out.extend(
                    self.face_bodies
                        .iter()
                        .filter(|(_, b)| bodies.contains(*b))
                        .map(|((o, e), _)| SelectionItem {
                            object: o.clone(),
                            element: Some(e.clone()),
                        }),
                );
            }
        }
        let curves = self.free_curves().cloned();
        let count = self.curve_count();
        // what is in already, asked of a set: the bodies' faces may be
        // thousands
        let mut seen: HashSet<SelectionItem> = HashSet::new();
        for m in members {
            let item = match m {
                Member::Body { .. } => continue,
                Member::Curve { geo } => {
                    let Some(curves) = curves.as_ref() else {
                        continue;
                    };
                    if *geo < 0
                        || (*geo as usize) >= count
                        || self.curve_hidden(cad_protocol::sketch::GeoId(*geo))
                    {
                        continue;
                    }
                    SelectionItem {
                        object: curves.clone(),
                        element: Some(ElementName(format!("Geo{geo}"))),
                    }
                }
                Member::Dropped => continue,
                Member::Object { name } => {
                    if self.groupable(name).is_none() {
                        continue;
                    }
                    SelectionItem {
                        object: name.clone(),
                        element: None,
                    }
                }
            };
            if seen.insert(item.clone()) {
                out.push(item);
            }
        }
        out
    }

    /// How many curves the Curves hold, construction too: what a curve's
    /// number may run to.
    fn curve_count(&self) -> usize {
        self.free_curves()
            .and_then(|c| self.sketches.get(c))
            .map_or(0, |(s, _)| s.geometry.len())
    }

    /// The group selected by a click on its row, while it
    /// is the only one: what F2 renames.
    pub fn group_selected(&self) -> Option<GroupId> {
        match self.groups_selected().as_slice() {
            [id] => Some(*id),
            _ => None,
        }
    }

    /// The groups selected by clicks on their rows, a Shift-click's range or
    /// ⌘-clicks: while nothing else is selected, those still
    /// there.
    pub fn groups_selected(&self) -> Vec<GroupId> {
        let Some(crate::app_state::folders::RowPick::Groups(ids)) = &self.row_picked else {
            return Vec::new();
        };
        if !self.selection.is_empty() {
            return Vec::new();
        }
        ids.iter()
            .copied()
            .filter(|id| self.groups.get(*id).is_some())
            .collect()
    }

    /// Everything in `group` and every group below it, as the selection
    /// names it now.
    pub fn group_items(&self, group: GroupId) -> Vec<SelectionItem> {
        let members = self.groups.members_below(group);
        self.items_of(&members)
    }

    /// The lowest group `item` is in: its own; a face, edge or vertex, its
    /// body's; a point of the Curves, its curve's; a sketch's curve, the
    /// sketch's.
    pub fn group_of_item(&self, item: &SelectionItem) -> Option<GroupId> {
        if self.groups.is_empty() {
            return None;
        }
        let m = self.member_of(item)?;
        self.groups.lowest(&m)
    }

    /// Whether the filter in effect stands what a gesture takes for its
    /// group: Groups on, in Freeform's model with no tool running, or in an
    /// open sketch that picks the model.
    pub fn groups_filter(&self) -> bool {
        self.filter_in_effect().groups
            && (matches!(self.mode, Mode::Model) || self.sketch_picks_model())
            && self.feature_tool.is_none()
            && self.state.assembly.is_none()
    }

    /// The selection a gesture of the view's left (`after`, from `before`)
    /// as the Group filter has it: each thing it took that is in a group
    /// stands for that group's every item; with `extend`, what it took out
    /// takes its group out too. With Groups alone, what is in no group is
    /// not taken.
    fn as_groups(
        &self,
        before: &[SelectionItem],
        after: &[SelectionItem],
        extend: bool,
    ) -> Vec<SelectionItem> {
        let alone = !self.filter_in_effect().any_kind();
        let was: HashSet<&SelectionItem> = before.iter().collect();
        let now: HashSet<&SelectionItem> = after.iter().collect();
        let mut groups: Vec<GroupId> = vec![];
        let mut out: Vec<SelectionItem> = vec![];
        let mut ungrouped: Vec<SelectionItem> = vec![];
        let took: Vec<&SelectionItem> = if extend {
            after.iter().filter(|i| !was.contains(i)).collect()
        } else {
            after.iter().collect()
        };
        for item in took {
            match self.group_of_item(item) {
                Some(g) => {
                    if !groups.contains(&g) {
                        groups.push(g);
                    }
                }
                None if !alone => ungrouped.push(item.clone()),
                None => {}
            }
        }
        if extend {
            // what the gesture took out takes its whole group out
            let mut gone: Vec<GroupId> = before
                .iter()
                .filter(|i| !now.contains(i))
                .filter_map(|i| self.group_of_item(i))
                .collect();
            gone.sort_unstable();
            gone.dedup();
            let out_items: HashSet<SelectionItem> =
                gone.iter().flat_map(|&g| self.group_items(g)).collect();
            out.extend(
                before
                    .iter()
                    .filter(|i| now.contains(i) && !out_items.contains(*i))
                    .cloned(),
            );
        }
        // each once, in order: a set, as a group may hold thousands of faces
        let mut seen: HashSet<SelectionItem> = out.iter().cloned().collect();
        for item in groups
            .into_iter()
            .flat_map(|g| self.group_items(g))
            .chain(ungrouped)
        {
            if seen.insert(item.clone()) {
                out.push(item);
            }
        }
        out
    }

    /// What a Group filter's hover lights: the group of what is under the
    /// pointer, else nothing.
    pub fn hover_group(
        &self,
        object: &ObjectName,
        element: Option<&ElementName>,
    ) -> Option<GroupId> {
        if !self.groups_filter() {
            return None;
        }
        self.group_of_item(&SelectionItem {
            object: object.clone(),
            element: element.cloned(),
        })
    }

    /// What lighting `group` lights in the part's shape: its bodies whole.
    pub fn group_picked(&self, group: GroupId) -> crate::tool_lit::Picked {
        let mut picked = crate::tool_lit::Picked::default();
        for m in self.groups.members_below(group) {
            match m {
                Member::Body { id } => {
                    if let Some(b) = self
                        .body_by_id(id)
                        .filter(|_| !self.hidden.contains(&crate::part_state::body_key(id)))
                    {
                        picked.bodies.push(b.name.clone());
                    }
                }
                Member::Curve { .. } | Member::Object { .. } | Member::Dropped => {}
            }
        }
        picked
    }

    /// The groups' state as a step keeps it.
    pub fn groups_now(&self) -> Groups {
        self.groups.clone()
    }

    /// A step's groups put back (Undo, Redo).
    pub fn set_groups(&mut self, to: &Groups) {
        self.groups = to.clone();
        self.group_hover = None;
    }

    /// The groups a selection's items are in, lowest each, in order.
    fn groups_of_selection(&self) -> Vec<GroupId> {
        let mut out = vec![];
        for item in &self.selection.items {
            if let Some(g) = self.group_of_item(item)
                && !out.contains(&g)
            {
                out.push(g);
            }
        }
        out
    }

    /// The groups' curves follow the Curves as they come anew, however they
    /// came (a delete, its Undo, a fold): the shapes last seen against the
    /// Curves' now, after each tick; an equality of the shapes when nothing
    /// changed, nothing kept while there are no groups. A grouped curve stays
    /// in its group where its number moved, found by its shape; one gone
    /// leaves it, remembered with where it was, and goes back there when an
    /// Undo or Redo brings a curve of its shape back, so the groups come out
    /// of Undo and Redo as they were, either way.
    pub(super) fn follow_group_curves(&mut self) {
        if self.groups.is_empty() && self.curve_follow.gone.is_empty() {
            self.curve_follow.seen = None;
            return;
        }
        let Some(now) = self
            .free_curves()
            .and_then(|c| self.sketches.get(c))
            .and_then(|(s, _)| s.space.as_ref())
            .map(|sp| &sp.geometry)
        else {
            return;
        };
        match &self.curve_follow.seen {
            Some(seen) if seen == now => {}
            // an Undo or Redo's Curves come a reply after it: it counts for
            // the first change seen after it, not the ticks between
            Some(seen) => {
                let (old, new) = (seen.clone(), now.clone());
                let undone = self.curve_follow.undos != self.curve_follow.undos_seen;
                self.remap_group_curves(&old, &new, undone);
                self.curve_follow.seen = Some(new);
                self.curve_follow.undos_seen = self.curve_follow.undos;
            }
            None => {
                self.curve_follow.seen = Some(now.clone());
                self.curve_follow.undos_seen = self.curve_follow.undos;
            }
        }
    }

    fn remap_group_curves(&mut self, old: &[SpaceShape], new: &[SpaceShape], undone: bool) {
        let left = self.groups.remap_curves(|g| {
            curves::moved_curve(old, new, cad_protocol::sketch::GeoId(g)).map(|g| g.0)
        });
        // a curve gone remembers its group, where it was and its shape...
        for l in left {
            if let Some(shape) = old.get(l.geo as usize) {
                self.curve_follow.gone.push((l, shape.clone()));
            }
        }
        if !undone {
            return;
        }
        // ...and goes back there when an Undo or Redo brings it back: those
        // left together in the order they were in, so each lands where it was
        let mut back: Vec<(usize, Left, i32)> = vec![];
        let mut taken: HashSet<usize> = HashSet::new();
        for (i, (l, shape)) in self.curve_follow.gone.iter().enumerate().rev() {
            if let Some(j) = new
                .iter()
                .enumerate()
                .position(|(j, s)| curves::alike(s, shape) && !taken.contains(&j))
            {
                taken.insert(j);
                back.push((i, *l, j as i32));
            }
        }
        back.sort_by_key(|(_, l, _)| (l.group, l.at));
        let mut went: Vec<usize> = vec![];
        for (i, l, geo) in back {
            if self.groups.put_back(l.group, l.at, Member::Curve { geo }) {
                went.push(i);
            }
        }
        went.sort_unstable();
        for i in went.into_iter().rev() {
            self.curve_follow.gone.remove(i);
        }
    }
}

impl AppState {
    /// The groups' commands; `None` for any other.
    pub(super) fn groups_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            "group.make" => self.make_group(),
            "group.ungroup" => self.ungroup(args),
            "group.remove" => self.remove_from_group(),
            "group.select" => {
                let Some(g) = args.get("group").and_then(Value::as_u64) else {
                    return Some(Err(words::WHICH_GROUP.into()));
                };
                let extend = args.get("extend").and_then(Value::as_bool).unwrap_or(false);
                self.select_group(g as GroupId, extend)
            }
            "group.select_row" => match args.get("group").and_then(Value::as_u64) {
                Some(g) => {
                    let flag = |k: &str| args.get(k).and_then(Value::as_bool).unwrap_or(false);
                    self.select_group_row(g as GroupId, flag("extend"), flag("range"))
                }
                None => Err(words::WHICH_GROUP.into()),
            },
            "group.rename" => self.begin_group_rename(args),
            "body.drag_over" => self.body_drag_over(args),
            "body.drop_row" => self.body_drop_row(args),
            _ => return None,
        };
        Some(r)
    }

    /// A row carried in the Outliner over another row, `{"drag", "target", "at"}`, or let go over none
    /// (null). A body lands before or after a body of its kind, or into a
    /// group; a curve or reference in a group before or after another of its
    /// kind in a group, or into a group; a group into another, before or
    /// after one, or at the top on the Groups heading, never into itself or a
    /// group below it. Anywhere else, nowhere.
    fn body_drag_over(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        use cad_drawing::outline::DropAt;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if args.is_null() {
            d.pane.body_drop = None;
            d.pane.body_carried = None;
            return Ok(());
        }
        let target = args.get("target").cloned().unwrap_or(Value::Null);
        let mut at = crate::outline_drag::at_of(args);
        let drag = args.get("drag").and_then(OutlineRow::of);
        let ok = match (drag, OutlineRow::of(&target)) {
            (Some(OutlineRow::Body(g)), Some(OutlineRow::Body(t))) => {
                at != DropAt::Into
                    && t != g
                    && d.body_by_id(&g)
                        .zip(d.body_by_id(&t))
                        .is_some_and(|(g, t)| t.kind == g.kind)
            }
            (Some(OutlineRow::Body(_) | OutlineRow::Member(_)), Some(OutlineRow::Group(n))) => {
                at == DropAt::Into && d.groups.get(n).is_some()
            }
            (Some(OutlineRow::Member(m)), Some(OutlineRow::Member(t))) => {
                at != DropAt::Into
                    && m != t
                    && std::mem::discriminant(&m) == std::mem::discriminant(&t)
                    && d.groups.lowest(&t).is_some()
            }
            (Some(OutlineRow::Group(g)), Some(OutlineRow::Group(t))) => {
                // after an open group is where its first row is: into it
                if at == DropAt::After && d.expanded.contains(&group_key(t)) {
                    at = DropAt::Into;
                }
                t != g && d.groups.get(t).is_some() && !d.groups.below(g).contains(&t)
            }
            (Some(OutlineRow::Group(g)), Some(OutlineRow::Groups)) => {
                at == DropAt::Into && d.groups.get(g).is_some()
            }
            _ => false,
        };
        d.pane.body_drop = ok.then_some((target, at));
        Ok(())
    }

    /// The carried row let go where `body.drag_over` last said, its key the
    /// args: put there as the Outliner lists it, one step of the part's
    /// Undo. A body goes into the groups' order or the order of those
    /// outside every group; a curve or reference into a group; a group, with
    /// all it holds, into another, beside one or to the top.
    fn body_drop_row(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        use cad_core::groups::GroupPlace;
        use cad_drawing::outline::DropAt;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.pane.body_carried = None;
        let Some((target, at)) = d.pane.body_drop.take() else {
            return Ok(());
        };
        let listed: Vec<ObjectName> = d.bodies().iter().map(|b| b.id.clone()).collect();
        let after = at == DropAt::After;
        match (OutlineRow::of(args), OutlineRow::of(&target)) {
            (Some(OutlineRow::Body(id)), Some(OutlineRow::Body(t))) => {
                self.change_groups(words::REORDER_BODIES, |d| {
                    d.groups.move_body(&id, &t, after, &listed);
                    Ok(())
                })
            }
            (Some(OutlineRow::Body(id)), Some(OutlineRow::Group(g))) => {
                self.change_groups(MOVE_STEP, |d| {
                    d.groups
                        .move_body_into(&id, g)
                        .map(|_| ())
                        .map_err(|e| e.text())
                })
            }
            (Some(OutlineRow::Member(m)), Some(OutlineRow::Group(g))) => {
                self.change_groups(MOVE_STEP, |d| {
                    d.groups
                        .move_member_into(&m, g)
                        .map(|_| ())
                        .map_err(|e| e.text())
                })
            }
            (Some(OutlineRow::Member(m)), Some(OutlineRow::Member(t))) => {
                self.change_groups(MOVE_STEP, |d| {
                    d.groups.move_member_beside(&m, &t, after);
                    Ok(())
                })
            }
            (Some(OutlineRow::Group(g)), Some(OutlineRow::Group(t))) => {
                let to = match at {
                    DropAt::Into => GroupPlace::Into(t),
                    _ => GroupPlace::Beside(t, after),
                };
                self.change_groups(MOVE_GROUP_STEP, |d| {
                    d.groups.move_group(g, to).map(|_| ()).map_err(|e| e.text())
                })
            }
            (Some(OutlineRow::Group(g)), Some(OutlineRow::Groups)) => {
                self.change_groups(MOVE_GROUP_STEP, |d| {
                    d.groups
                        .move_group(g, GroupPlace::Top)
                        .map(|_| ())
                        .map_err(|e| e.text())
                })
            }
            _ => Ok(()),
        }
    }

    /// A change to the part's groups (`f`), one step of its Undo called
    /// `step`, the part changed: not in an assembly, nor while a sketch or
    /// a tool holds a step of the engine's open, nor in what the PDM holds
    /// read-only.
    fn change_groups(
        &mut self,
        step: impl Into<StepName>,
        f: impl FnOnce(&mut OpenDocument) -> Result<(), cad_words::Text>,
    ) -> Result<(), cad_words::Text> {
        let step = step.into();
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let doc = d.id;
        if d.state.assembly.is_some() || d.state.part.is_none() {
            return Err(words::GROUPS_ARE_A_PARTS.into());
        }
        if d.session().is_some() || d.feature_tool.is_some() || d.curves_gesture.is_some() {
            return Err(FINISH_FIRST.into());
        }
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why.into());
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let before = d.groups_now();
        f(d)?;
        let after = d.groups_now();
        if after == before {
            return Ok(());
        }
        let number = self.next_library_step;
        self.next_library_step += 1;
        self.library_steps
            .insert(number, AppStep::Groups(Box::new(before), Box::new(after)));
        self.send_library_step(doc, step, number, vec![]);
        Ok(())
    }

    /// Group (⌘G): what is selected made a group, open in the tree; groups
    /// selected by their rows, all they hold.
    fn make_group(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let picked = d.groups_selected();
        let members = if picked.is_empty() {
            d.selection_members()
        } else {
            let mut all: Vec<_> = Vec::new();
            for g in picked {
                for m in d.groups.members_below(g) {
                    if !all.contains(m) {
                        all.push(m.clone());
                    }
                }
            }
            all
        };
        if members.is_empty() {
            // something selected, none of it groupable: the standard planes
            // and the origin (`groupable`)
            return Err(match d.selection.items.is_empty() {
                true => words::SELECT_WHAT_TO_GROUP_FIRST,
                false => words::SELECT_WHAT_YOU_MADE_TO_GROUP,
            }
            .into());
        }
        let mut made = None;
        self.change_groups(MAKE_STEP, |d| {
            let id = d.groups.make(&members).map_err(|e| e.text())?;
            made = Some(id);
            Ok(())
        })?;
        let Some(id) = made else { return Ok(()) };
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        // the folder and the group open, to see it (the folder is open
        // until folded: its key says folded)
        d.expanded.remove(&ObjectName::from(GROUPS_FOLDER));
        for g in std::iter::once(id).chain(d.groups.ancestors(id)) {
            d.expanded.insert(group_key(g));
        }
        let name = d.groups.get(id).map(|g| g.name.clone()).unwrap_or_default();
        self.say_status(words::name_made(&name), false);
        Ok(())
    }

    /// Ungroup: the group named, else the groups selected by their rows,
    /// else the lowest groups of what is selected.
    fn ungroup(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let named = args
            .get("group")
            .and_then(Value::as_u64)
            .map(|g| g as GroupId);
        let picked = d.groups_selected();
        let which: Vec<GroupId> = match named {
            Some(g) => vec![g],
            None if !picked.is_empty() => picked,
            None => d.groups_of_selection(),
        };
        if which.is_empty() {
            return Err(words::NOTHING_SELECTED_IS_IN_A_GROUP.into());
        }
        self.change_groups(UNGROUP_STEP, |d| {
            for g in which {
                d.groups.ungroup(g).map_err(|e| e.text())?;
            }
            Ok(())
        })
    }

    /// Remove from Group: what is selected out of its groups.
    fn remove_from_group(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let members = d.selection_members();
        if members.is_empty() {
            return Err(words::SELECT_WHAT_TO_TAKE_OUT_OF.into());
        }
        self.change_groups(REMOVE_STEP, |d| {
            d.groups.remove(&members).map_err(|e| e.text())
        })
    }

    /// Select All of a group's menu: everything in it and below it selected
    /// (`extend`: added, or taken out when it all is already).
    pub(crate) fn select_group(
        &mut self,
        group: GroupId,
        extend: bool,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.groups.get(group).is_none() {
            return Err(words::NO_SUCH_GROUP.into());
        }
        let items = d.group_items(group);
        d.why = None;
        d.row_picked = None;
        if extend {
            let had: HashSet<&SelectionItem> = d.selection.items.iter().collect();
            if !items.is_empty() && items.iter().all(|i| had.contains(i)) {
                let theirs: HashSet<&SelectionItem> = items.iter().collect();
                d.selection.items.retain(|i| !theirs.contains(i));
            } else {
                let new: Vec<SelectionItem> =
                    items.into_iter().filter(|i| !had.contains(i)).collect();
                d.selection.items.extend(new);
            }
        } else {
            d.selection.items = items;
        }
        let doc = d.id;
        self.curves_follow_selection();
        self.measure_selection(doc);
        self.ask_element_ids(doc);
        Ok(())
    }

    /// A click on a group's row (as a folder's): the group itself selected,
    /// nothing else, so F2 renames it. Nothing while a sketch or a tool is
    /// open, whose picks are its own. `extend` (⌘): the group added to the
    /// groups picked, or taken out; `range` (Shift): every group's row from
    /// the last one clicked alone or with ⌘ to this one, that one kept, else
    /// as a click.
    pub(crate) fn select_group_row(
        &mut self,
        group: GroupId,
        extend: bool,
        range: bool,
    ) -> Result<(), cad_words::Text> {
        use crate::app_state::folders::RowPick;
        if self.mate_tool().is_some() || self.pattern_tool().is_some() {
            return Ok(());
        }
        // the groups' rows in the tree's order, for a range
        let order: Vec<GroupId> = if range {
            crate::feature_tree::outliner_rows(self)
                .into_iter()
                .filter_map(|r| r.group)
                .collect()
        } else {
            Vec::new()
        };
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.groups.get(group).is_none() {
            return Err(words::NO_SUCH_GROUP.into());
        }
        if d.session().is_some() || d.feature_tool.is_some() || !matches!(d.mode, Mode::Model) {
            return Ok(());
        }
        // the list's brain
        use cad_core::rows::{Click, pick};
        let click = if range {
            Click::Range
        } else if extend {
            Click::Toggle
        } else {
            Click::Plain
        };
        let picked = pick(
            &order,
            &d.groups_selected(),
            d.pane.group_anchor.as_ref(),
            &group,
            click,
        );
        d.pane.group_anchor = picked.anchor;
        let groups = picked.rows;
        d.why = None;
        d.selection.items.clear();
        d.pane.part_picked = false;
        d.row_picked = (!groups.is_empty()).then_some(RowPick::Groups(groups));
        let doc = d.id;
        self.curves_follow_selection();
        self.measure_selection(doc);
        Ok(())
    }

    /// A right-click on a group's row: the group selected, as a click does,
    /// unless some of what it holds is selected already, and its menu
    /// (`menus::group_row`).
    pub fn open_group_menu(&mut self, group: GroupId, at: (f32, f32)) {
        if self.mate_tool().is_some() || self.pattern_tool().is_some() {
            return;
        }
        let Some(d) = self
            .active()
            .filter(|d| d.feature_tool.is_none() && matches!(d.mode, Mode::Model))
        else {
            return;
        };
        let kept = d.group_items(group).iter().any(|i| d.selection.contains(i))
            || d.groups_selected().contains(&group);
        if !kept {
            let _ = self.select_group_row(group, false, false);
        }
        let entries = self
            .active()
            .map(|d| crate::menus::group_row(d, group))
            .unwrap_or_default();
        let several = self.several_selected();
        self.open_menu_on(at, entries, several);
    }

    /// A right-click on a group's item that is an element: a curve of the
    /// Curves its own menu, a face, edge or vertex what the view's
    /// right-click on it offers, it selected first.
    pub fn open_element_menu(&mut self, object: ObjectName, element: ElementName, at: (f32, f32)) {
        let curves = self.active().and_then(|d| d.free_curves().cloned());
        if curves.as_ref() == Some(&object) {
            return self.open_curve_menu(object, element, at);
        }
        let Some(d) = self
            .active()
            .filter(|d| d.feature_tool.is_none() && matches!(d.mode, Mode::Model))
        else {
            return;
        };
        let item = SelectionItem {
            object: object.clone(),
            element: Some(element.clone()),
        };
        if !cad_core::rows::keeps(&item, &d.selection.items) {
            self.run(
                "selection.set",
                serde_json::json!({ "object": object.to_string(), "element": element.as_str() }),
            );
        }
        let entries = self
            .active()
            .map(|d| crate::menus::view_pick(d, &ModelPick::Element(object, element)))
            .unwrap_or_default();
        let several = self.several_selected();
        self.open_menu_on(at, entries, several);
    }

    /// A group's name typed in its row (F2, a double-click, its menu).
    fn begin_group_rename(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let g = args
            .get("group")
            .and_then(Value::as_u64)
            .map(|g| g as GroupId)
            .ok_or(cad_words::Text::from(words::WHICH_GROUP))?;
        let name = d
            .groups
            .get(g)
            .ok_or(cad_words::Text::from(words::NO_SUCH_GROUP))?
            .name
            .clone();
        d.begin_typing(PartField::GroupName(g), name);
        Ok(())
    }

    /// A group's name typed, kept: one step.
    pub(crate) fn commit_group_name(
        &mut self,
        id: GroupId,
        text: String,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let Some(now) = d.groups.get(id).map(|g| g.name.clone()) else {
            return Ok(());
        };
        if text.is_empty() || text == now {
            return Ok(());
        }
        self.change_groups(RENAME_STEP, |d| {
            d.groups.rename(id, &text).map_err(|e| e.text())
        })
    }

    /// The Group filter over a gesture of the view's (`f`: a click, a box,
    /// the Curves' click): what it selected stands for its groups
    /// (`OpenDocument::as_groups`), the Curves' editor following.
    pub(crate) fn grouping<R>(&mut self, extend: bool, f: impl FnOnce(&mut Self) -> R) -> R {
        let before = self
            .active()
            .filter(|d| d.groups_filter())
            .map(|d| d.selection.items.clone());
        let r = f(self);
        let Some(before) = before else { return r };
        let Some(d) = self.active_mut() else { return r };
        if !d.groups_filter() {
            return r;
        }
        let after = d.as_groups(&before, &d.selection.items, extend);
        if after != d.selection.items {
            d.selection.items = after;
            let doc = d.id;
            self.curves_follow_selection();
            self.measure_selection(doc);
            self.ask_element_ids(doc);
        }
        r
    }

    /// After the replies a tick took: each part's groups follow its Curves
    /// as they came.
    pub(super) fn follow_groups(&mut self) {
        for d in &mut self.documents {
            d.follow_group_curves();
        }
    }
}
