//! The outliner's tree: what sits under what, how far hide and lock reach, names,
//! and what a dragged row may be dropped on.
//!
//! Sheets hold their views and the annotations placed on them; a view
//! holds the annotations placed in it and the views projected from it on
//! the same sheet. Hiding or locking an item reaches everything under it
//! (the reference's "lock and hide cascade to children"), but for a section:
//! a view hidden leaves the sections cut from it shown, and their lines on
//! it, so a plan kept only to cut sections from can be hidden. The order shown
//! is the order everywhere: sheets left to right on the canvas and in
//! exports, annotations in drawing order.

use crate::RenameError;
use crate::layout;
use crate::model::{AnnId, AnnKind, Drawing, Placement, SheetId, Tip, ViewId};
use serde::{Deserialize, Serialize};

/// A row of the outliner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "item", content = "id")]
pub enum Item {
    Sheet(SheetId),
    View(ViewId),
    Ann(AnnId),
}

/// Where a dragged row lands relative to the row under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropAt {
    Before,
    Into,
    After,
}

impl Drawing {
    /// What `it` sits under in the tree; sheets sit at the top.
    pub fn parent_of(&self, it: Item) -> Option<Item> {
        match it {
            Item::Sheet(_) => None,
            Item::View(v) => {
                let view = self.view(v)?;
                // under its parent view when that is on the same sheet
                match view.kind.parent().and_then(|p| self.view(p)) {
                    Some(p) if p.sheet == view.sheet => Some(Item::View(p.id)),
                    _ => Some(Item::Sheet(view.sheet)),
                }
            }
            Item::Ann(a) => match self.annotation(a)?.placement {
                Placement::View(v) => Some(Item::View(v)),
                Placement::Sheet(s) => Some(Item::Sheet(s)),
            },
        }
    }

    /// What sits directly under `it` (under nothing: the sheets), in the
    /// order shown: a sheet's views then what is placed on it; a view's
    /// annotations then the views projected from it.
    pub fn children_in_tree(&self, it: Option<Item>) -> Vec<Item> {
        let Some(it) = it else {
            return self.sheets.iter().map(|s| Item::Sheet(s.id)).collect();
        };
        let anns = |p: Placement| {
            self.annotations
                .iter()
                .filter(move |a| a.placement == p)
                .map(|a| Item::Ann(a.id))
        };
        let views = self
            .views
            .iter()
            .filter(|v| self.parent_of(Item::View(v.id)) == Some(it))
            .map(|v| Item::View(v.id));
        match it {
            Item::Sheet(s) => views.chain(anns(Placement::Sheet(s))).collect(),
            Item::View(v) => anns(Placement::View(v)).chain(views).collect(),
            Item::Ann(_) => Vec::new(),
        }
    }

    /// Whether the item itself is hidden or locked (not through a parent).
    fn own_flags(&self, it: Item) -> (bool, bool) {
        match it {
            Item::Sheet(s) => self
                .sheet(s)
                .map_or((false, false), |s| (s.hidden, s.locked)),
            Item::View(v) => self
                .view(v)
                .map_or((false, false), |v| (v.hidden, v.locked)),
            Item::Ann(a) => self
                .annotation(a)
                .map_or((false, false), |a| (a.hidden, a.locked)),
        }
    }

    pub fn own_hidden(&self, it: Item) -> bool {
        self.own_flags(it).0
    }

    pub fn own_locked(&self, it: Item) -> bool {
        self.own_flags(it).1
    }

    /// Hidden itself or under something hidden: not drawn, not picked,
    /// not exported.
    pub fn is_hidden(&self, it: Item) -> bool {
        // a section is hidden by its own flag and its sheet's, never by the
        // view it was cut from
        let limit = self.views.len() + 3;
        std::iter::successors(Some(it), |x| match x {
            Item::View(v) if self.is_section(*v) => self.view(*v).map(|v| Item::Sheet(v.sheet)),
            x => self.parent_of(*x),
        })
        .take(limit)
        .any(|x| self.own_hidden(x))
    }

    fn is_section(&self, v: ViewId) -> bool {
        self.view(v)
            .is_some_and(|v| matches!(v.kind, crate::model::ViewKind::Section { .. }))
    }

    /// Locked itself or under something locked: it does not move.
    pub fn is_locked(&self, it: Item) -> bool {
        self.up_from(it).any(|x| self.own_locked(x))
    }

    /// `it`, its parent, its parent's parent... (bounded: views nest at
    /// most as deep as there are views).
    fn up_from(&self, it: Item) -> impl Iterator<Item = Item> + '_ {
        let limit = self.views.len() + 3;
        std::iter::successors(Some(it), |x| self.parent_of(*x)).take(limit)
    }

    pub fn set_hidden(&mut self, it: Item, on: bool) {
        match it {
            Item::Sheet(s) => self.sheet_mut(s).map(|s| s.hidden = on),
            Item::View(v) => self.view_mut(v).map(|v| v.hidden = on),
            Item::Ann(a) => self.annotation_mut(a).map(|a| a.hidden = on),
        };
    }

    pub fn set_locked(&mut self, it: Item, on: bool) {
        match it {
            Item::Sheet(s) => self.sheet_mut(s).map(|s| s.locked = on),
            Item::View(v) => self.view_mut(v).map(|v| v.locked = on),
            Item::Ann(a) => self.annotation_mut(a).map(|a| a.locked = on),
        };
    }

    /// Renames a row's item; a blank name is refused (an annotation's
    /// blank name goes back to saying what it is).
    pub fn rename_item(&mut self, it: Item, name: &str) -> Result<(), RenameError> {
        let name = name.trim();
        match it {
            Item::Ann(a) => {
                let a = self.annotation_mut(a).ok_or(RenameError::Gone)?;
                a.name = (!name.is_empty()).then(|| name.to_owned());
                return Ok(());
            }
            Item::Sheet(_) if name.is_empty() => return Err(RenameError::Blank("sheet")),
            Item::View(_) if name.is_empty() => return Err(RenameError::Blank("view")),
            Item::Sheet(s) => self.sheet_mut(s).ok_or(RenameError::Gone)?.name = name.into(),
            Item::View(v) => self.view_mut(v).ok_or(RenameError::Gone)?.name = name.into(),
        }
        Ok(())
    }

    /// Whether a dragged row can be dragged at all. Dimensions, centre marks
    /// and centrelines live on the geometry they measure (dimensions do not
    /// drag).
    pub fn can_drag(&self, it: Item) -> bool {
        match it {
            Item::Ann(a) => self
                .annotation(a)
                .is_some_and(|a| matches!(a.kind, AnnKind::Note(_))),
            Item::Sheet(_) | Item::View(_) => true,
        }
    }

    /// Where `drag` would go dropped `at` the row of `target`: its new
    /// parent, or none when it cannot go there. Rows move among rows of
    /// their own sort; views go into sheets; notes and sketch geometry go
    /// into views and sheets ("a placed item can be moved between
    /// the two") unless a leader holds them to their view's model.
    pub fn drop_parent(&self, drag: Item, target: Item, at: DropAt) -> Option<Item> {
        if drag == target || !self.can_drag(drag) {
            return None;
        }
        let parent = match at {
            DropAt::Into => target,
            DropAt::Before | DropAt::After => {
                let same_sort = matches!(
                    (drag, target),
                    (Item::Sheet(_), Item::Sheet(_))
                        | (Item::View(_), Item::View(_))
                        | (Item::Ann(_), Item::Ann(_))
                );
                if !same_sort {
                    return None;
                }
                match self.parent_of(target) {
                    Some(p) => p,
                    // between sheets
                    None => return matches!(drag, Item::Sheet(_)).then_some(target),
                }
            }
        };
        if self.parent_of(drag) == Some(parent) {
            return Some(parent);
        }
        match (drag, parent) {
            // a view changes sheet; it cannot hang under another view
            (Item::View(_), Item::Sheet(_)) => Some(parent),
            (Item::Ann(a), Item::Sheet(_) | Item::View(_)) => {
                let held = self
                    .annotation(a)?
                    .anchors()
                    .iter()
                    .any(|x| !x.reference.is_empty())
                    || matches!(&self.annotation(a)?.kind, AnnKind::Note(n)
                        if n.leaders.iter().any(|t| matches!(t, Tip::Model { .. })));
                (!held).then_some(parent)
            }
            _ => None,
        }
    }

    /// Moves a dragged row: reorders it among its siblings and, when the
    /// drop says so, gives it a new parent. A view keeps its place on the
    /// paper when it changes sheet (and stops lining up with a parent on
    /// another sheet); an annotation keeps its place on the sheet when it
    /// moves between a view and the sheet.
    pub fn move_item(&mut self, drag: Item, target: Item, at: DropAt) -> bool {
        let Some(parent) = self.drop_parent(drag, target, at) else {
            return false;
        };
        match drag {
            Item::Sheet(s) => {
                let Item::Sheet(t) = target else { return false };
                reorder(&mut self.sheets, |x| x.id == s, |x| x.id == t, at);
                renumber_sheets(self);
            }
            Item::View(v) => {
                // among a parent view's projections the sheet stays
                let sheet = match parent {
                    Item::Sheet(s) => s,
                    Item::View(p) => match self.view(p) {
                        Some(p) => p.sheet,
                        None => return false,
                    },
                    Item::Ann(_) => return false,
                };
                let parent_sheet = self
                    .view(v)
                    .and_then(|x| x.kind.parent())
                    .and_then(|p| self.view(p))
                    .map(|p| p.sheet);
                if let Some(view) = self.view_mut(v) {
                    view.sheet = sheet;
                    if parent_sheet.is_some_and(|ps| ps != sheet) {
                        view.aligned = false;
                    }
                }
                match target {
                    Item::View(t) if at != DropAt::Into => {
                        reorder(&mut self.views, |x| x.id == v, |x| x.id == t, at)
                    }
                    _ => move_to_end(&mut self.views, |x| x.id == v),
                }
            }
            Item::Ann(a) => {
                let to = match parent {
                    Item::View(v) => Placement::View(v),
                    Item::Sheet(s) => Placement::Sheet(s),
                    Item::Ann(_) => return false,
                };
                self.reown(a, to);
                match target {
                    Item::Ann(t) if at != DropAt::Into => {
                        reorder(&mut self.annotations, |x| x.id == a, |x| x.id == t, at)
                    }
                    _ => move_to_end(&mut self.annotations, |x| x.id == a),
                }
            }
        }
        true
    }

    /// Gives an annotation a new owner, its points carried through the
    /// sheet so it stays where it is drawn.
    pub fn reown(&mut self, id: AnnId, to: Placement) {
        let Some(a) = self.annotation(id) else { return };
        let from = a.placement;
        if from == to {
            return;
        }
        let pt = |p| layout::from_sheet(self, to, layout::to_sheet(self, from, p));
        let kind = match &a.kind {
            AnnKind::Note(n) => {
                let mut n = n.clone();
                n.at = pt(n.at);
                for t in &mut n.leaders {
                    match t {
                        Tip::Free { at, bend } => {
                            *at = pt(*at);
                            *bend = bend.map(pt);
                        }
                        Tip::Model { bend, .. } => *bend = bend.map(pt),
                    }
                }
                AnnKind::Note(n)
            }
            other => other.clone(),
        };
        if let Some(a) = self.annotation_mut(id) {
            a.placement = to;
            a.kind = kind;
        }
    }
}

/// Moves the element matching `item` to just before or after the one
/// matching `target`.
fn reorder<T>(v: &mut Vec<T>, item: impl Fn(&T) -> bool, target: impl Fn(&T) -> bool, at: DropAt) {
    let Some(i) = v.iter().position(&item) else {
        return;
    };
    let x = v.remove(i);
    let j = v.iter().position(&target).unwrap_or(v.len());
    let j = if at == DropAt::After { j + 1 } else { j };
    v.insert(j.min(v.len()), x);
}

fn move_to_end<T>(v: &mut Vec<T>, item: impl Fn(&T) -> bool) {
    if let Some(i) = v.iter().position(item) {
        let x = v.remove(i);
        v.push(x);
    }
}

/// Sheets still called "SheetN" follow their place.
fn renumber_sheets(d: &mut Drawing) {
    for (i, s) in d.sheets.iter_mut().enumerate() {
        if s.name.starts_with("Sheet") && s.name[5..].parse::<usize>().is_ok() {
            s.name = format!("Sheet{}", i + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Note, Orient, ViewKind};
    use crate::standard::{Orientation, Paper, Standard};

    fn drawing() -> (Drawing, SheetId, SheetId, ViewId, ViewId) {
        let mut d = Drawing::new("D", "k", Standard::Iso);
        let m = d.add_model("Part", "Body".into());
        let s1 = d.add_sheet(Paper::A3, Orientation::Landscape, None);
        let s2 = d.add_sheet(Paper::A3, Orientation::Landscape, None);
        let front = d.add_view(
            s1,
            m,
            ViewKind::Model {
                orient: Orient::Front,
            },
            [100.0, 100.0],
        );
        let right = d.add_view(
            s1,
            m,
            ViewKind::Projected {
                parent: front,
                dir: [1, 0],
            },
            [200.0, 100.0],
        );
        (d, s1, s2, front, right)
    }

    fn note(d: &mut Drawing, p: Placement, at: [f64; 2]) -> AnnId {
        d.add_annotation(
            p,
            AnnKind::Note(Note {
                at,
                text: "N".into(),
                leaders: vec![],
                border: false,
                style: None,
                ..Default::default()
            }),
        )
    }

    #[test]
    fn hide_and_lock_reach_everything_under() {
        let (mut d, s1, _, front, right) = drawing();
        let n = note(&mut d, Placement::View(right), [0.0, 0.0]);
        assert_eq!(d.parent_of(Item::View(right)), Some(Item::View(front)));
        assert_eq!(
            d.children_in_tree(Some(Item::Sheet(s1))),
            vec![Item::View(front)]
        );
        d.set_hidden(Item::View(front), true);
        assert!(d.is_hidden(Item::Ann(n)) && d.is_hidden(Item::View(right)));
        assert!(!d.own_hidden(Item::View(right)));
        d.set_locked(Item::Sheet(s1), true);
        assert!(d.is_locked(Item::Ann(n)));
    }

    /// A section stays shown when the view it was cut from is hidden, and so
    /// does what is placed in it; its sheet hidden, it hides
    /// (a plan kept only to cut sections from).
    #[test]
    fn a_section_outlives_the_view_it_was_cut_from_hidden() {
        let (mut d, s1, _, front, right) = drawing();
        let m = d.models[0].id;
        let sec = d.add_view(
            s1,
            m,
            ViewKind::Section {
                parent: front,
                a: [-5.0, 10.0],
                b: [45.0, 10.0],
                flip: false,
            },
            [100.0, 200.0],
        );
        let n = note(&mut d, Placement::View(sec), [0.0, 0.0]);
        assert_eq!(d.parent_of(Item::View(sec)), Some(Item::View(front)));
        d.set_hidden(Item::View(front), true);
        assert!(
            d.is_hidden(Item::View(right)),
            "a projected view goes with it"
        );
        assert!(!d.is_hidden(Item::View(sec)), "the section stays");
        assert!(!d.is_hidden(Item::Ann(n)), "and what is in it");
        d.set_hidden(Item::Sheet(s1), true);
        assert!(d.is_hidden(Item::View(sec)), "its sheet hidden, it hides");
        d.set_hidden(Item::Sheet(s1), false);
        d.set_hidden(Item::View(sec), true);
        assert!(
            d.is_hidden(Item::Ann(n)),
            "hidden itself, with what is in it"
        );
    }

    #[test]
    fn sheets_reorder_and_renumber() {
        let (mut d, s1, s2, ..) = drawing();
        assert!(d.move_item(Item::Sheet(s2), Item::Sheet(s1), DropAt::Before));
        assert_eq!(d.sheets[0].id, s2);
        assert_eq!(d.sheets[0].name, "Sheet1");
        assert_eq!(d.sheet(s1).unwrap().name, "Sheet2");
        // a sheet goes into nothing
        assert!(!d.move_item(Item::Sheet(s1), Item::Sheet(s2), DropAt::Into));
    }

    #[test]
    fn a_view_moves_to_another_sheet_and_stops_lining_up() {
        let (mut d, _, s2, front, right) = drawing();
        assert!(d.move_item(Item::View(right), Item::Sheet(s2), DropAt::Into));
        let v = d.view(right).unwrap();
        assert_eq!(v.sheet, s2);
        assert!(!v.aligned);
        assert_eq!(v.at, [200.0, 100.0]);
        assert_eq!(d.parent_of(Item::View(right)), Some(Item::Sheet(s2)));
        // a view does not go into a view
        assert!(
            d.drop_parent(Item::View(right), Item::View(front), DropAt::Into)
                .is_none()
        );
    }

    #[test]
    fn a_note_moves_between_view_and_sheet_where_it_is_drawn() {
        let (mut d, s1, _, front, _) = drawing();
        let n = note(&mut d, Placement::View(front), [10.0, 5.0]);
        let before = layout::to_sheet(&d, Placement::View(front), [10.0, 5.0]);
        assert!(d.move_item(Item::Ann(n), Item::Sheet(s1), DropAt::Into));
        let a = d.annotation(n).unwrap();
        assert_eq!(a.placement, Placement::Sheet(s1));
        let AnnKind::Note(nn) = &a.kind else { panic!() };
        assert!((nn.at[0] - before[0]).abs() < 1e-9 && (nn.at[1] - before[1]).abs() < 1e-9);
    }

    #[test]
    fn names_and_blank_names() {
        let (mut d, s1, _, front, _) = drawing();
        let n = note(&mut d, Placement::View(front), [0.0, 0.0]);
        assert!(d.rename_item(Item::Sheet(s1), "  ").is_err());
        d.rename_item(Item::View(front), "Front").unwrap();
        assert_eq!(d.view(front).unwrap().name, "Front");
        d.rename_item(Item::Ann(n), "Material").unwrap();
        assert_eq!(d.annotation(n).unwrap().name.as_deref(), Some("Material"));
        d.rename_item(Item::Ann(n), "").unwrap();
        assert_eq!(d.annotation(n).unwrap().name, None);
    }
}
