//! Selection model. One selection per document; the viewport, the feature tree
//! and the property panel all read and write this and nothing else. Owned by
//! the app state, mutated only through commands.

use crate::ids::{ElementName, ObjectName};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SelectionItem {
    pub object: ObjectName,
    /// `None` selects the whole object (tree click); `Some` a sub-element
    /// (viewport pick).
    pub element: Option<ElementName>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub items: Vec<SelectionItem>,
    /// Where a Shift-click's range starts: the object
    /// last clicked alone or with Cmd, as Finder and a feature tree
    /// keep it; a range leaves it where it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<ObjectName>,
    /// The anchor is a body's row in the Outliner, not an object's in the
    /// tree: a body and the feature that made it may share
    /// a name, and a Shift-click in one list never ranges from the other's.
    #[serde(skip)]
    pub anchor_body: bool,
    /// Rows hidden while they were selected:
    /// they stay selected, so Hide goes back to Show on them, but are not
    /// drawn for being selected, as a hidden row clicked in the tree is (to
    /// see which it is); else Hide would seem to do nothing. A new
    /// selection forgets them (`set`, `range`, `clear`; `toggle` the row
    /// toggled). See `rows`.
    #[serde(skip)]
    pub quiet: BTreeSet<ObjectName>,
}

impl Selection {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.anchor = None;
        self.anchor_body = false;
        self.quiet.clear();
    }

    /// `names` were hidden: those selected stay so, quiet (not drawn for
    /// being selected) until the selection changes.
    pub fn hid<'a>(&mut self, names: impl IntoIterator<Item = &'a ObjectName>) {
        for n in names {
            if self.items.iter().any(|i| &i.object == n) {
                self.quiet.insert(n.clone());
            }
        }
    }

    /// `names` were shown again: drawn as selected rows are.
    pub fn unhid<'a>(&mut self, names: impl IntoIterator<Item = &'a ObjectName>) {
        for n in names {
            self.quiet.remove(n);
        }
    }

    /// Whether `name` is selected as a row to draw lit, though it may be
    /// hidden: selected whole or in part, and not hidden while selected
    /// (`quiet`).
    pub fn previews(&self, name: &ObjectName) -> bool {
        !self.quiet.contains(name) && self.items.iter().any(|i| &i.object == name)
    }

    pub fn contains(&self, item: &SelectionItem) -> bool {
        self.items.contains(item)
    }

    /// Adds the item, or removes it if already present (shift/ctrl click).
    pub fn toggle(&mut self, item: SelectionItem) {
        self.anchor = item.element.is_none().then(|| item.object.clone());
        self.anchor_body = false;
        self.quiet.remove(&item.object);
        if let Some(pos) = self.items.iter().position(|i| i == &item) {
            self.items.remove(pos);
        } else {
            self.items.push(item);
        }
    }

    pub fn set(&mut self, item: SelectionItem) {
        self.anchor = item.element.is_none().then(|| item.object.clone());
        self.anchor_body = false;
        self.quiet.clear();
        self.items.clear();
        self.items.push(item);
    }

    /// A Shift-click on `to` in a list shown in `order` (the feature
    /// tree's rows): every object from the anchor to it,
    /// whole, in the list's order, in place of what was selected. With
    /// no anchor in the list, or one no longer selected, `to` alone, which
    /// becomes the anchor (`rows::pick`).
    pub fn range(&mut self, order: &[ObjectName], to: &ObjectName) {
        // the lists' brain: from a row still selected, as
        // its row lights: anything of its object selected
        let selected: Vec<ObjectName> = self.items.iter().map(|i| i.object.clone()).collect();
        let anchor = self.anchor.as_ref().filter(|_| !self.anchor_body);
        let picked = crate::rows::pick(order, &selected, anchor, to, crate::rows::Click::Range);
        if picked.rows.len() == 1 && picked.anchor.as_ref() == Some(to) {
            self.set(SelectionItem {
                object: to.clone(),
                element: None,
            });
            return;
        }
        self.quiet.clear();
        self.items = picked
            .rows
            .into_iter()
            .map(|o| SelectionItem {
                object: o,
                element: None,
            })
            .collect();
    }

    pub fn objects(&self) -> impl Iterator<Item = &ObjectName> {
        self.items.iter().map(|i| &i.object)
    }
}

/// What a tool is willing to accept. Picking consults this before it consults
/// the depth buffer, so a tool that wants faces never hits an edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionFilter {
    pub objects: bool,
    pub faces: bool,
    pub edges: bool,
    pub vertices: bool,
    pub sketch_geometry: bool,
}

impl SelectionFilter {
    pub const EVERYTHING: SelectionFilter = SelectionFilter {
        objects: true,
        faces: true,
        edges: true,
        vertices: true,
        sketch_geometry: true,
    };
    pub const FACES: SelectionFilter = SelectionFilter {
        objects: false,
        faces: true,
        edges: false,
        vertices: false,
        sketch_geometry: false,
    };
    pub const EDGES: SelectionFilter = SelectionFilter {
        objects: false,
        faces: false,
        edges: true,
        vertices: false,
        sketch_geometry: false,
    };
    /// Faces and planes, what "pick a sketch plane" wants.
    pub const PLANAR: SelectionFilter = SelectionFilter {
        objects: true,
        faces: true,
        edges: false,
        vertices: false,
        sketch_geometry: false,
    };
}

impl Default for SelectionFilter {
    fn default() -> Self {
        Self::EVERYTHING
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_runs_from_the_anchor_either_way() {
        let order: Vec<ObjectName> = ["Plane", "Sketch1", "Extrude", "Fillet", "Shell"]
            .into_iter()
            .map(ObjectName::from)
            .collect();
        let whole = |o: &str| SelectionItem {
            object: o.into(),
            element: None,
        };
        let names = |sel: &Selection| -> Vec<String> {
            sel.items.iter().map(|i| i.object.to_string()).collect()
        };
        let mut sel = Selection::default();
        // nothing clicked before: the row alone, and the anchor from now
        sel.range(&order, &"Extrude".into());
        assert_eq!(names(&sel), ["Extrude"]);
        sel.range(&order, &"Shell".into());
        assert_eq!(names(&sel), ["Extrude", "Fillet", "Shell"]);
        // the anchor stays: another Shift-click goes from it again, upwards
        sel.range(&order, &"Sketch1".into());
        assert_eq!(names(&sel), ["Sketch1", "Extrude"]);
        // a Cmd-click moves it
        sel.toggle(whole("Shell"));
        sel.range(&order, &"Fillet".into());
        assert_eq!(names(&sel), ["Fillet", "Shell"]);
        // a face picked in the view is no anchor
        sel.set(SelectionItem {
            object: "Extrude".into(),
            element: Some(ElementName("Face1".into())),
        });
        sel.range(&order, &"Fillet".into());
        assert_eq!(names(&sel), ["Fillet"]);
        sel.clear();
        assert_eq!(sel.anchor, None);
    }

    #[test]
    fn toggle_adds_and_removes() {
        let mut sel = Selection::default();
        let item = SelectionItem {
            object: "Pad".into(),
            element: Some(ElementName("Face3".into())),
        };
        sel.toggle(item.clone());
        assert!(sel.contains(&item));
        sel.toggle(item.clone());
        assert!(sel.is_empty());
    }
}
