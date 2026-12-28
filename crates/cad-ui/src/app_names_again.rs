//! A name the engine gives again. The engine frees an
//! object's name when the object is deleted and gives it to the next of
//! its kind (the first loft is always `Loft`), while the app keeps what
//! shows by name: Hide and Show (`OpenDocument::hidden`, `shown`; a body
//! under `body:` and the name of the feature that made it,
//! `part_state::body_key`), a plane's size (`plane_rects`) and the tree's
//! open rows (`expanded`). A loft hidden and then deleted left its key
//! behind, and every loft made after it started hidden.
//!
//! What the old object held stays while its name is free, so Undo of the
//! delete brings it back as it showed. A new object taking the name starts
//! as new: what the name held is set aside, and Undo of the new object
//! gives it back for the old one. Redo of the new object sets it aside
//! again. A file saved with such a key is put right the same way, when the
//! next object takes the name. A child module of `app_state` (declared
//! there).
//!
//! The part's display states hold bodies by the same names: hidden in a
//! state, a finish set on a body in it, a face's finish (`DisplayState`'s
//! `hidden`, `finishes`, `faces`). A Velar deleted with a finish in a state
//! gave that finish to the next Velar made: they are set
//! aside and given back as the rest is.

use super::*;

/// What the view held under a name, set aside when a new object took it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeldView {
    /// Keys of `hidden`: the name's own, its bodies'.
    hidden: Vec<ObjectName>,
    shown: bool,
    rect: Option<PlaneRect>,
    expanded: bool,
    /// What each display state held of its bodies.
    states: Vec<HeldState>,
}

impl HeldView {
    fn is_empty(&self) -> bool {
        self.hidden.is_empty()
            && !self.shown
            && self.rect.is_none()
            && !self.expanded
            && self.states.is_empty()
    }
}

/// What one display state held of a name's bodies, by their lasting ids.
#[derive(Clone, Debug, PartialEq)]
struct HeldState {
    id: cad_core::display_states::StateId,
    hidden: Vec<ObjectName>,
    finishes: Vec<(ObjectName, Option<String>)>,
    faces: Vec<cad_core::display_states::FaceFinish>,
}

/// How a new tree came to the part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeFrom {
    /// Anything but Undo and Redo: a feature or sketch made, a delete, a
    /// rebuild.
    Change,
    Undo,
    Redo,
}

impl OpenDocument {
    /// Before `tree` takes the part's place: a name it brings that the
    /// part did not have is a new object's, unless Undo brought it back
    /// (a delete taken back); a name Undo takes away was a new object's,
    /// and gets back what it held before.
    pub(crate) fn names_given_again(&mut self, tree: &DocumentState, from: TreeFrom) {
        // a part's first tree: nothing in it is new
        if self.state.part.is_none() || tree.part.is_none() {
            return;
        }
        let had = &self.state.objects;
        if from == TreeFrom::Undo {
            let went: Vec<ObjectName> = had
                .keys()
                .filter(|n| !tree.objects.contains_key(*n))
                .cloned()
                .collect();
            for name in went {
                if let Some(held) = self.held_views.remove(&name) {
                    self.give_back(&name, held);
                }
            }
            return;
        }
        let came: Vec<ObjectName> = tree
            .objects
            .keys()
            .filter(|n| !had.contains_key(*n))
            .cloned()
            .collect();
        for name in came {
            let held = self.set_aside(&name, tree);
            // a name given twice before Undo (a tool started, cancelled,
            // started again) keeps what the first time set aside
            if !held.is_empty() {
                self.held_views.insert(name, held);
            }
        }
    }

    /// Takes out of the view what it holds under `name`, for an object
    /// new in `tree`.
    fn set_aside(&mut self, name: &ObjectName, tree: &DocumentState) -> HeldView {
        let ids = body_ids_made_by(name, tree);
        let bodies: BTreeSet<ObjectName> = ids.iter().map(crate::part_state::body_key).collect();
        let mut states = Vec::new();
        for state in &mut self.display.states {
            let hidden: Vec<ObjectName> = state.hidden.intersection(&ids).cloned().collect();
            for id in &hidden {
                state.hidden.remove(id);
            }
            let finishes: Vec<(ObjectName, Option<String>)> = ids
                .iter()
                .filter_map(|id| state.finishes.remove(id).map(|f| (id.clone(), f)))
                .collect();
            let (faces, kept) = std::mem::take(&mut state.faces)
                .into_iter()
                .partition(|f| ids.contains(&f.body));
            state.faces = kept;
            if !hidden.is_empty() || !finishes.is_empty() || !faces.is_empty() {
                states.push(HeldState {
                    id: state.id,
                    hidden,
                    finishes,
                    faces,
                });
            }
        }
        let hidden: Vec<ObjectName> = self
            .hidden
            .iter()
            .filter(|k| *k == name || bodies.contains(*k))
            .cloned()
            .collect();
        for k in &hidden {
            self.hidden.remove(k);
        }
        HeldView {
            hidden,
            shown: self.shown.remove(name),
            rect: self.plane_rects.remove(name),
            expanded: self.expanded.remove(name),
            states,
        }
    }

    fn give_back(&mut self, name: &ObjectName, held: HeldView) {
        self.hidden.extend(held.hidden);
        if held.shown {
            self.shown.insert(name.clone());
        }
        if let Some(rect) = held.rect {
            self.plane_rects.insert(name.clone(), rect);
        }
        if held.expanded {
            self.expanded.insert(name.clone());
        }
        // a state deleted meanwhile has nothing to take back
        for back in held.states {
            if let Some(state) = self.display.states.iter_mut().find(|s| s.id == back.id) {
                state.hidden.extend(back.hidden);
                state.finishes.extend(back.finishes);
                state.faces.extend(back.faces);
            }
        }
    }
}

/// The lasting ids (`Body::id`) of the bodies an object named `name`
/// makes: its own name, or its name and a number (a body it made beside its
/// own, the engine's `body_id_name`), and those its row lists (an Import's,
/// named as its file names them).
fn body_ids_made_by(name: &ObjectName, tree: &DocumentState) -> BTreeSet<ObjectName> {
    let mut ids: BTreeSet<ObjectName> = tree
        .part
        .iter()
        .flat_map(|p| &p.bodies)
        .map(|b| &b.id)
        .filter(|id| {
            id.as_str() == name.as_str()
                || id
                    .as_str()
                    .strip_prefix(name.as_str())
                    .is_some_and(|rest| rest.starts_with('#'))
        })
        .cloned()
        .collect();
    ids.insert(name.clone());
    ids.extend(
        tree.part
            .iter()
            .flat_map(|p| &p.features)
            .filter(|f| &f.name == name)
            .flat_map(|f| f.bodies.iter().map(|b| b.id.clone())),
    );
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::part_state::body_key;
    use cad_core::document::{
        Body, BodyKind, Feature, FeatureBody, FeatureKind, ObjectSummary, Part,
    };

    fn object(name: &str, kind: FeatureKind) -> (ObjectName, ObjectSummary) {
        (
            name.into(),
            ObjectSummary {
                name: name.into(),
                label: name.into(),
                kind,
                visible: true,
                status: ObjectStatus::Ok,
                feature: Some(name.into()),
                shape: true,
            },
        )
    }

    fn body(id: &str) -> Body {
        Body {
            role: Default::default(),
            name: id.into(),
            id: id.into(),
            label: id.into(),
            kind: BodyKind::Solid,
            visible: true,
            material: None,
            finish: None,
            mass: None,
            sheet: None,
            from: None,
            made: None,
        }
    }

    /// A part of `objects`, each a loft making a body of its name.
    fn tree(objects: &[&str]) -> DocumentState {
        DocumentState {
            part: Some(Part {
                bodies: objects.iter().map(|n| body(n)).collect(),
                ..Default::default()
            }),
            objects: objects
                .iter()
                .map(|n| object(n, FeatureKind::Loft))
                .collect(),
            ..Default::default()
        }
    }

    fn doc(objects: &[&str]) -> OpenDocument {
        OpenDocument::new(DocId(1), tree(objects))
    }

    /// `tree` taken as the engine's answer `from`.
    fn take(d: &mut OpenDocument, tree: DocumentState, from: TreeFrom) {
        d.names_given_again(&tree, from);
        d.state = tree;
    }

    fn hidden(d: &OpenDocument, id: &str) -> bool {
        d.hidden.contains(&body_key(&id.into()))
    }

    #[test]
    fn a_loft_made_where_a_hidden_one_was_deleted_shows() {
        let mut d = doc(&["Sketch", "Loft"]);
        d.set_bodies_visible(&["Loft".into()], false);
        // deleted: its key stays, for Undo of the delete
        take(&mut d, tree(&["Sketch"]), TreeFrom::Change);
        assert!(hidden(&d, "Loft"));
        // a new loft gets its name: it starts shown
        take(&mut d, tree(&["Sketch", "Loft"]), TreeFrom::Change);
        assert!(!hidden(&d, "Loft"));
    }

    #[test]
    fn undo_gives_the_old_object_back_as_it_showed() {
        let mut d = doc(&["Sketch", "Loft"]);
        d.set_bodies_visible(&["Loft".into()], false);
        take(&mut d, tree(&["Sketch"]), TreeFrom::Change);
        take(&mut d, tree(&["Sketch", "Loft"]), TreeFrom::Change);
        // Undo of the new loft, then of the delete: the old one, hidden
        take(&mut d, tree(&["Sketch"]), TreeFrom::Undo);
        take(&mut d, tree(&["Sketch", "Loft"]), TreeFrom::Undo);
        assert!(hidden(&d, "Loft"));
        // Redo of both: the new one, shown
        take(&mut d, tree(&["Sketch"]), TreeFrom::Redo);
        take(&mut d, tree(&["Sketch", "Loft"]), TreeFrom::Redo);
        assert!(!hidden(&d, "Loft"));
    }

    /// A new Velar came in with the finish a display state had
    /// given a deleted one of its name.
    #[test]
    fn a_new_body_starts_without_the_finish_a_state_gave_a_deleted_one() {
        let finish = |d: &OpenDocument| d.display.states[0].finishes.get(&"Loft".into()).cloned();
        let mut d = doc(&["Sketch", "Loft"]);
        d.display.states[0]
            .finishes
            .insert("Loft".into(), Some("Black Powder Coat".into()));
        d.display.states[0].hidden.insert("Loft".into());
        take(&mut d, tree(&["Sketch"]), TreeFrom::Change);
        take(&mut d, tree(&["Sketch", "Loft"]), TreeFrom::Change);
        assert_eq!(finish(&d), None, "the new loft has no finish");
        assert!(d.display.states[0].hidden.is_empty(), "and shows");
        // Undo of the new loft, then of the delete: the old one as it was
        take(&mut d, tree(&["Sketch"]), TreeFrom::Undo);
        take(&mut d, tree(&["Sketch", "Loft"]), TreeFrom::Undo);
        assert_eq!(finish(&d), Some(Some("Black Powder Coat".into())));
        assert!(
            d.display.states[0]
                .hidden
                .contains(&ObjectName::from("Loft"))
        );
    }

    #[test]
    fn a_delete_undone_keeps_what_showed() {
        let mut d = doc(&["Sketch", "Loft"]);
        d.set_bodies_visible(&["Loft".into()], false);
        take(&mut d, tree(&["Sketch"]), TreeFrom::Change);
        take(&mut d, tree(&["Sketch", "Loft"]), TreeFrom::Undo);
        assert!(hidden(&d, "Loft"));
    }

    #[test]
    fn a_name_given_again_twice_keeps_what_it_held() {
        let mut d = doc(&["Sketch", "Loft"]);
        d.set_bodies_visible(&["Loft".into()], false);
        take(&mut d, tree(&["Sketch"]), TreeFrom::Change);
        // a tool makes it and is cancelled, then made and kept
        take(&mut d, tree(&["Sketch", "Loft"]), TreeFrom::Change);
        take(&mut d, tree(&["Sketch"]), TreeFrom::Change);
        take(&mut d, tree(&["Sketch", "Loft"]), TreeFrom::Change);
        assert!(!hidden(&d, "Loft"));
        take(&mut d, tree(&["Sketch"]), TreeFrom::Undo);
        assert!(hidden(&d, "Loft"));
    }

    #[test]
    fn a_sketch_and_a_plane_given_again_start_as_new() {
        let mut d = doc(&["Sketch", "Plane"]);
        d.hidden.insert("Sketch".into());
        d.shown.insert("Plane".into());
        d.plane_rects.insert("Plane".into(), [-5.0, -5.0, 5.0, 5.0]);
        d.expanded.insert("Sketch".into());
        take(&mut d, tree(&[]), TreeFrom::Change);
        take(&mut d, tree(&["Sketch", "Plane"]), TreeFrom::Change);
        assert!(!d.hidden.contains(&ObjectName::from("Sketch")));
        assert!(!d.shown.contains(&ObjectName::from("Plane")));
        assert!(!d.plane_rects.contains_key(&ObjectName::from("Plane")));
        assert!(!d.expanded.contains(&ObjectName::from("Sketch")));
        take(&mut d, tree(&[]), TreeFrom::Undo);
        assert!(d.hidden.contains(&ObjectName::from("Sketch")));
        assert!(d.shown.contains(&ObjectName::from("Plane")));
        assert_eq!(
            d.plane_rects.get(&ObjectName::from("Plane")),
            Some(&[-5.0, -5.0, 5.0, 5.0])
        );
        assert!(d.expanded.contains(&ObjectName::from("Sketch")));
    }

    #[test]
    fn bodies_beside_its_own_and_an_imports_go_with_the_name() {
        let mut d = doc(&["Mirror", "Import"]);
        for id in ["Mirror", "Mirror#00000002", "Bracket", "Other"] {
            d.hidden.insert(body_key(&id.into()));
        }
        take(&mut d, tree(&[]), TreeFrom::Change);
        let mut again = tree(&["Mirror", "Import"]);
        let part = again.part.as_mut().unwrap();
        part.bodies.push(body("Mirror#00000002"));
        part.features.push(Feature {
            name: "Import".into(),
            label: "Import1".into(),
            kind: FeatureKind::Other("import".into()),
            status: ObjectStatus::Ok,
            suppressed: false,
            visible: true,
            children: vec![],
            bodies: vec![FeatureBody {
                id: "Bracket".into(),
                label: "Bracket".into(),
                kind: BodyKind::Solid,
                ticked: true,
                shape: None,
            }],
            uses: vec![],
        });
        take(&mut d, again, TreeFrom::Change);
        for id in ["Mirror", "Mirror#00000002", "Bracket"] {
            assert!(!hidden(&d, id), "{id}");
        }
        // a body of another feature's keeps its key
        assert!(hidden(&d, "Other"));
    }

    #[test]
    fn a_name_that_only_starts_alike_keeps_its_key() {
        let mut d = doc(&["Loft001"]);
        d.hidden.insert(body_key(&"Loft001".into()));
        take(&mut d, tree(&["Loft001", "Loft"]), TreeFrom::Change);
        assert!(hidden(&d, "Loft001"));
    }
}
