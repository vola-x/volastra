//! Groups: a part's items gathered under a name, nested to any depth: bodies (solid or surface),
//! curves of Freeform's Curves, and planes, axes, points and sketches. A face, edge or vertex is
//! its body's and is never grouped apart from it: a face once knitted into a body goes with it.
//!
//! The groups are a tree. An item is in one group at most, and a group in
//! one parent at most (none: at the top), so every item has one lowest
//! group, the one holding it: what the Group selection filter takes
//! ([`Groups::lowest`]), with every group below it ([`Groups::below`]).
//!
//! Members are named lastingly, so a group keeps holding them as the part
//! changes: a body by its lasting id (`Body::id`), an object by its name. A
//! curve of the Curves is named by its number among them, which a curve
//! deleted before it moves: the app renumbers groups' curves as the Curves
//! come anew ([`Groups::remap_curves`]), and a curve deleted out of its group
//! goes back where it was in it when an Undo or Redo brings it back
//! ([`Groups::put_back`]), so Undo and Redo leave the groups as they were,
//! either way. Nothing else changes a group but the user: a body or object
//! the part no longer has is not listed, and comes back with it.
//!
//! The app keeps the groups with the part's file, and each change to them
//! is one step of the part's Undo.

use crate::ids::ObjectName;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};

/// A group's lasting number within its part: never given twice.
pub type GroupId = u32;

/// The name a group made without one takes, with its number after.
pub const NAME: &str = "Group";

/// What a part's groups refuse, worded for the status bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupError {
    Nothing,
    NoName,
    Missing,
    NotGrouped,
    IntoItself,
}

impl GroupError {
    /// Its words, in the language showing wherever they are drawn.
    pub fn text(&self) -> cad_words::Text {
        match self {
            GroupError::Nothing => (cad_words::core::groups::SELECT_WHAT_TO_GROUP_FIRST).into(),
            GroupError::NoName => (cad_words::core::groups::A_GROUP_NEEDS_A_NAME).into(),
            GroupError::Missing => (cad_words::core::groups::NO_SUCH_GROUP).into(),
            GroupError::NotGrouped => {
                (cad_words::core::groups::NOTHING_SELECTED_IS_IN_A_GROUP).into()
            }
            GroupError::IntoItself => {
                (cad_words::core::groups::A_GROUP_CANNOT_GO_INSIDE_ITSELF).into()
            }
        }
    }
}

impl std::fmt::Display for GroupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text().render())
    }
}

impl std::error::Error for GroupError {}

/// One item a group holds.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Member {
    /// A body, solid or surface, by its lasting id (`Body::id`).
    Body { id: ObjectName },
    /// A curve of Freeform's Curves, by its number among them (`GeoN`).
    Curve { geo: i32 },
    /// An object whole: a plane, an axis, a point, a sketch.
    Object { name: ObjectName },
    /// What an earlier draft held that groups hold no longer (a face, edge
    /// or vertex apart from its body): read, then dropped ([`Groups::tidy`]).
    #[serde(other)]
    Dropped,
}

/// A curve that left its group as the Curves came anew without it
/// ([`Groups::remap_curves`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Left {
    pub group: GroupId,
    /// Where it was among the group's members.
    pub at: usize,
    /// Its number among the Curves before.
    pub geo: i32,
}

/// Where a group's row dragged puts it ([`Groups::move_group`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupPlace {
    /// Into this group, last among the groups it holds.
    Into(GroupId),
    /// Just before this group, or after it (`true`), as its sibling.
    Beside(GroupId, bool),
    /// At the top, last.
    Top,
}

/// One group.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: GroupId,
    pub name: String,
    /// The group holding it; none at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<GroupId>,
    /// What it holds itself, in the order it took them; its sub-groups
    /// hold theirs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<Member>,
}

/// A part's groups, siblings in the order the Outliner lists them: as they
/// were made, or as their rows were dragged.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Groups {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
    /// The id the next group takes.
    #[serde(default)]
    pub next: GroupId,
    /// The order the Outliner lists the bodies outside every group in, by
    /// lasting id, as rows were dragged; those not in it
    /// follow, in the part's order. Only the listing: the part, its mesh
    /// and what numbers its faces keep theirs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<ObjectName>,
}

impl Groups {
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    pub fn get(&self, id: GroupId) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    fn get_mut(&mut self, id: GroupId) -> Option<&mut Group> {
        self.groups.iter_mut().find(|g| g.id == id)
    }

    /// The groups `parent` holds (none: those at the top), in the order
    /// the Outliner lists them.
    pub fn children(&self, parent: Option<GroupId>) -> impl Iterator<Item = &Group> {
        self.groups.iter().filter(move |g| g.parent == parent)
    }

    /// The group holding `member` itself, if one does.
    pub fn lowest(&self, member: &Member) -> Option<GroupId> {
        self.groups
            .iter()
            .find(|g| g.members.contains(member))
            .map(|g| g.id)
    }

    /// `id` and every group below it, `id` first, each before its own.
    pub fn below(&self, id: GroupId) -> Vec<GroupId> {
        let mut out = vec![];
        let mut stack = vec![id];
        while let Some(g) = stack.pop() {
            if out.contains(&g) || self.get(g).is_none() {
                continue;
            }
            out.push(g);
            let kids: Vec<GroupId> = self.children(Some(g)).map(|c| c.id).collect();
            stack.extend(kids.into_iter().rev());
        }
        out
    }

    /// Everything `id` holds and every group below it holds.
    pub fn members_below(&self, id: GroupId) -> Vec<&Member> {
        self.below(id)
            .into_iter()
            .filter_map(|g| self.get(g))
            .flat_map(|g| &g.members)
            .collect()
    }

    /// `id`'s parents, its own first, up to the top.
    pub fn ancestors(&self, id: GroupId) -> Vec<GroupId> {
        let mut out = vec![];
        let mut at = self.get(id).and_then(|g| g.parent);
        while let Some(g) = at {
            if out.contains(&g) {
                break;
            }
            out.push(g);
            at = self.get(g).and_then(|g| g.parent);
        }
        out
    }

    /// Every member in a group, to tell the grouped from the rest.
    pub fn grouped(&self) -> HashSet<&Member> {
        self.groups.iter().flat_map(|g| &g.members).collect()
    }

    /// Whether there is nothing to keep: no group, and the bodies listed in
    /// the part's order.
    pub fn is_unset(&self) -> bool {
        self.groups.is_empty() && self.order.is_empty()
    }

    /// Where each body dragged into an order is listed outside the groups
    /// ([`Groups::order`]): sort by it, those without one after, as they
    /// were.
    pub fn rank(&self) -> std::collections::HashMap<&ObjectName, usize> {
        self.order
            .iter()
            .enumerate()
            .map(|(i, id)| (id, i))
            .collect()
    }

    /// The bodies outside every group of `listed` (every body's id, in the
    /// part's order), as the Outliner lists them.
    fn top_order(&self, listed: &[ObjectName]) -> Vec<ObjectName> {
        let grouped = self.grouped();
        let rank = self.rank();
        let mut top: Vec<&ObjectName> = listed
            .iter()
            .filter(|id| !grouped.contains(&Member::Body { id: (*id).clone() }))
            .collect();
        top.sort_by_key(|id| rank.get(id).copied().unwrap_or(usize::MAX));
        top.into_iter().cloned().collect()
    }

    /// Body `id` put just before or after body `target` (`after`), as the
    /// Outliner lists them: into `target`'s group in its
    /// place there, out of any other; or, `target` in none, out of every
    /// group and beside it at the top. `listed` is every body's id in the
    /// part's order. Whether anything changed.
    pub fn move_body(
        &mut self,
        id: &ObjectName,
        target: &ObjectName,
        after: bool,
        listed: &[ObjectName],
    ) -> bool {
        if id == target {
            return false;
        }
        let before = self.clone();
        let me = Member::Body { id: id.clone() };
        let them = Member::Body { id: target.clone() };
        for g in &mut self.groups {
            g.members.retain(|m| *m != me);
        }
        match self.lowest(&them).and_then(|g| self.get_mut(g)) {
            Some(g) => {
                let at = g
                    .members
                    .iter()
                    .position(|m| *m == them)
                    .map_or(g.members.len(), |i| i + usize::from(after));
                g.members.insert(at, me);
            }
            None => {
                let mut top = self.top_order(listed);
                top.retain(|x| x != id);
                let at = top
                    .iter()
                    .position(|x| x == target)
                    .map_or(top.len(), |i| i + usize::from(after));
                top.insert(at, id.clone());
                self.order = top;
            }
        }
        *self != before
    }

    /// Body `id` put last in group `group`, out of any other. Whether anything changed.
    pub fn move_body_into(&mut self, id: &ObjectName, group: GroupId) -> Result<bool, GroupError> {
        self.move_member_into(&Member::Body { id: id.clone() }, group)
    }

    /// `member` put last in group `group`, out of any other
    /// (its row dragged onto the group's). Whether anything
    /// changed.
    pub fn move_member_into(
        &mut self,
        member: &Member,
        group: GroupId,
    ) -> Result<bool, GroupError> {
        if self.get(group).is_none() {
            return Err(GroupError::Missing);
        }
        let before = self.clone();
        for g in &mut self.groups {
            g.members.retain(|m| m != member);
        }
        if let Some(g) = self.get_mut(group) {
            g.members.push(member.clone());
        }
        Ok(*self != before)
    }

    /// `member` put just before or after `beside` (`after`) in the group
    /// holding `beside`, out of any other (its row dragged
    /// next to another in a group). Nothing where `beside` is in no group.
    /// Whether anything changed.
    pub fn move_member_beside(&mut self, member: &Member, beside: &Member, after: bool) -> bool {
        if member == beside || self.lowest(beside).is_none() {
            return false;
        }
        let before = self.clone();
        for g in &mut self.groups {
            g.members.retain(|m| m != member);
        }
        if let Some(g) = self.lowest(beside).and_then(|g| self.get_mut(g)) {
            let at = g
                .members
                .iter()
                .position(|m| m == beside)
                .map_or(g.members.len(), |i| i + usize::from(after));
            g.members.insert(at, member.clone());
        }
        *self != before
    }

    /// Group `id` moved, with all it holds (its row
    /// dragged): into another group, last among its groups; just before or
    /// after another group (`after`), into that one's parent; or to the
    /// top, last. Refused into itself or any group below it, which would
    /// leave it holding itself. Whether anything changed.
    pub fn move_group(&mut self, id: GroupId, to: GroupPlace) -> Result<bool, GroupError> {
        if self.get(id).is_none() {
            return Err(GroupError::Missing);
        }
        let (parent, beside) = match to {
            GroupPlace::Into(g) => (Some(g), None),
            GroupPlace::Beside(g, after) => {
                let parent = self.get(g).ok_or(GroupError::Missing)?.parent;
                if g == id {
                    return Ok(false);
                }
                if self.below(id).contains(&g) {
                    return Err(GroupError::IntoItself);
                }
                (parent, Some((g, after)))
            }
            GroupPlace::Top => (None, None),
        };
        if let Some(p) = parent {
            if self.get(p).is_none() {
                return Err(GroupError::Missing);
            }
            if self.below(id).contains(&p) {
                return Err(GroupError::IntoItself);
            }
        }
        let before = self.clone();
        let Some(i) = self.groups.iter().position(|g| g.id == id) else {
            return Err(GroupError::Missing);
        };
        let mut g = self.groups.remove(i);
        g.parent = parent;
        // siblings are listed in the order the groups are kept, so its place
        // among them is its place among all of them
        let at = beside
            .and_then(|(b, after)| {
                self.groups
                    .iter()
                    .position(|x| x.id == b)
                    .map(|j| j + usize::from(after))
            })
            .unwrap_or(self.groups.len());
        self.groups.insert(at, g);
        Ok(*self != before)
    }

    /// The name a new group takes: `Group` and the first number no group
    /// has after it.
    fn new_name(&self) -> String {
        let taken: BTreeSet<&str> = self.groups.iter().map(|g| g.name.as_str()).collect();
        (1..)
            .map(|n| format!("{NAME}{n}"))
            .find(|n| !taken.contains(n.as_str()))
            .expect("a free number")
    }

    /// A new group of what is selected (`selected`, each as a group names
    /// it). A group whose every item is selected goes into it whole, as a
    /// sub-group, unless its parent does; the rest go in one by one, out
    /// of the groups that held them. The new group goes into the lowest
    /// group holding all it takes, else at the top. Its id.
    pub fn make(&mut self, selected: &[Member]) -> Result<GroupId, GroupError> {
        let chosen: HashSet<&Member> = selected.iter().collect();
        if chosen.is_empty() {
            return Err(GroupError::Nothing);
        }
        // each group all of whose items are selected
        let full: HashSet<GroupId> = self
            .groups
            .iter()
            .filter(|g| {
                let all = self.members_below(g.id);
                !all.is_empty() && all.iter().all(|m| chosen.contains(m))
            })
            .map(|g| g.id)
            .collect();
        let whole: Vec<GroupId> = self
            .groups
            .iter()
            .filter(|g| full.contains(&g.id) && !g.parent.is_some_and(|p| full.contains(&p)))
            .map(|g| g.id)
            .collect();
        let inside: HashSet<&Member> = whole.iter().flat_map(|&g| self.members_below(g)).collect();
        let mut loose: Vec<Member> = vec![];
        for m in selected {
            if !inside.contains(m) && !loose.contains(m) {
                loose.push(m.clone());
            }
        }
        // where each thing taken is now: its group's place
        let places: Vec<Option<GroupId>> = whole
            .iter()
            .map(|&g| self.get(g).and_then(|g| g.parent))
            .chain(loose.iter().map(|m| self.lowest(m)))
            .collect();
        let parent = self.common(&places);
        let id = self.next;
        self.next += 1;
        let name = self.new_name();
        for g in &mut self.groups {
            g.members.retain(|m| !loose.contains(m));
            if whole.contains(&g.id) {
                g.parent = Some(id);
            }
        }
        self.groups.push(Group {
            id,
            name,
            parent,
            members: loose,
        });
        Ok(id)
    }

    /// The lowest group above or at every one of `places` (none: the top).
    fn common(&self, places: &[Option<GroupId>]) -> Option<GroupId> {
        let chain = |p: Option<GroupId>| -> Vec<GroupId> {
            match p {
                None => vec![],
                Some(g) => {
                    let mut c = vec![g];
                    c.extend(self.ancestors(g));
                    c
                }
            }
        };
        let mut chains = places.iter().map(|&p| chain(p));
        let first = chains.next()?;
        let rest: Vec<Vec<GroupId>> = chains.collect();
        first
            .into_iter()
            .find(|g| rest.iter().all(|c| c.contains(g)))
    }

    /// Ungroup: `id` goes, what it held and the groups it held going to
    /// its parent (to the top, none).
    pub fn ungroup(&mut self, id: GroupId) -> Result<(), GroupError> {
        let g = self.get(id).cloned().ok_or(GroupError::Missing)?;
        for c in &mut self.groups {
            if c.parent == Some(id) {
                c.parent = g.parent;
            }
        }
        if let Some(p) = g.parent.and_then(|p| self.get_mut(p)) {
            p.members.extend(g.members);
        }
        self.groups.retain(|c| c.id != id);
        Ok(())
    }

    /// Takes `members` out of the groups holding them.
    pub fn remove(&mut self, members: &[Member]) -> Result<(), GroupError> {
        let mut any = false;
        for g in &mut self.groups {
            let before = g.members.len();
            g.members.retain(|m| !members.contains(m));
            any |= g.members.len() != before;
        }
        if any {
            Ok(())
        } else {
            Err(GroupError::NotGrouped)
        }
    }

    pub fn rename(&mut self, id: GroupId, name: &str) -> Result<(), GroupError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(GroupError::NoName);
        }
        self.get_mut(id).ok_or(GroupError::Missing)?.name = name.to_owned();
        Ok(())
    }

    /// The curves of the Curves came anew: each grouped curve renumbered
    /// by `to` (`None`: gone, out of its group). The curves gone, each with
    /// the group it left, where it was among its members and its number
    /// before, for the app to put back where it was if it comes back
    /// ([`Groups::put_back`]).
    pub fn remap_curves(&mut self, to: impl Fn(i32) -> Option<i32>) -> Vec<Left> {
        let mut gone = vec![];
        for g in &mut self.groups {
            let id = g.id;
            let mut at = 0;
            g.members.retain_mut(|m| {
                let here = at;
                at += 1;
                match m {
                    Member::Curve { geo } => match to(*geo) {
                        Some(n) => {
                            *geo = n;
                            true
                        }
                        None => {
                            gone.push(Left {
                                group: id,
                                at: here,
                                geo: *geo,
                            });
                            false
                        }
                    },
                    _ => true,
                }
            });
        }
        gone
    }

    /// `member` back into `group` at `at` among its members (its end where
    /// it has fewer now), where the group is still there and the member in
    /// no group. Whether it went in. Members left together go back in the
    /// order they were in, lowest `at` first, so the group is as it was.
    pub fn put_back(&mut self, group: GroupId, at: usize, member: Member) -> bool {
        if self.lowest(&member).is_some() {
            return false;
        }
        match self.get_mut(group) {
            Some(g) => {
                let at = at.min(g.members.len());
                g.members.insert(at, member);
                true
            }
            None => false,
        }
    }

    /// A group's file read: groups whose parent is gone, or who are below
    /// themselves, at the top; members held twice, held by the first.
    pub fn tidy(mut self) -> Groups {
        let ids: HashSet<GroupId> = self.groups.iter().map(|g| g.id).collect();
        let lost: Vec<GroupId> = self
            .groups
            .iter()
            .filter(|g| {
                g.parent.is_some_and(|p| !ids.contains(&p)) || self.ancestors(g.id).contains(&g.id)
            })
            .map(|g| g.id)
            .collect();
        let mut seen: HashSet<Member> = HashSet::new();
        for g in &mut self.groups {
            if lost.contains(&g.id) {
                g.parent = None;
            }
            g.members
                .retain(|m| *m != Member::Dropped && seen.insert(m.clone()));
        }
        self.next = self
            .next
            .max(self.groups.iter().map(|g| g.id + 1).max().unwrap_or(0));
        self
    }
}
