//! The selection kept through a change to the tree. A
//! face, edge or vertex picked in a part is named by its number in the
//! part's shape, which a rebuild, an undo, a redo or a feature accepted
//! numbers afresh: every pick went with every change. The kernel keeps a
//! lasting id on every element: each pick's is asked for as it
//! is picked (`part.element_ids`), and after a change the picks it dropped
//! are looked up by those ids (`drawing.reference.resolve`) and come back
//! under their new names. Only one deleted or split stays dropped, and so
//! does one picked before its id came. A child module of `app_state`
//! (declared there). GPUI-free.

use super::*;
use cad_protocol::methods::drawing::{RefState, Resolved};

/// A document's picks' lasting ids, and the picks a change to the tree
/// dropped that they are to find again.
#[derive(Clone, Debug, Default)]
pub struct Ids {
    /// Each picked element's id, by what it is called now: empty while
    /// it is asked for.
    known: HashMap<(ObjectName, ElementName), String>,
    /// Counts the changes to the tree: ids asked for, or picks found,
    /// before one are of names that are no longer.
    pub tree: u64,
    /// The picks the last changes dropped, to find again.
    refind: Option<Refind>,
}

#[derive(Clone, Debug, PartialEq)]
struct Refind {
    /// The selection as the change left it: what is found comes back
    /// only to it, a click since being the user's newer choice.
    kept: Vec<SelectionItem>,
    /// Each pick as it was called, and its id.
    picks: Vec<(SelectionItem, String)>,
    /// Their lookup is sent.
    asked: bool,
}

impl Ids {
    /// The tree changed and `dropped` went from the selection, `kept`
    /// staying: names are of another shape now. Those dropped whose ids
    /// are known are to be found again, with any an earlier change left
    /// still to find.
    pub fn tree_changed(&mut self, dropped: &[SelectionItem], kept: &[SelectionItem]) {
        self.tree += 1;
        let mut picks = self.refind.take().map(|r| r.picks).unwrap_or_default();
        for item in dropped {
            let Some(e) = &item.element else { continue };
            let Some(id) = self.known.get(&(item.object.clone(), e.clone())) else {
                continue;
            };
            if !id.is_empty() && !picks.iter().any(|(_, i)| i == id) {
                picks.push((item.clone(), id.clone()));
            }
        }
        self.known.clear();
        self.refind = (!picks.is_empty()).then(|| Refind {
            kept: kept.to_vec(),
            picks,
            asked: false,
        });
    }

    /// The faces, edges and vertices of `part` in `items` whose ids are
    /// not known nor asked for: marked asked.
    pub fn to_ask(&mut self, items: &[SelectionItem], part: &ObjectName) -> Vec<ElementName> {
        let mut out = vec![];
        for item in items.iter().filter(|i| &i.object == part) {
            let Some(e) = item.element.as_ref().filter(|e| e.parse().is_some()) else {
                continue;
            };
            let key = (item.object.clone(), e.clone());
            if !self.known.contains_key(&key) {
                self.known.insert(key, String::new());
                out.push(e.clone());
            }
        }
        out
    }

    /// The ids asked for while the tree was at `tree` came back (`None`
    /// when the asking failed): kept, unless the tree has changed since.
    pub fn took(
        &mut self,
        tree: u64,
        object: &ObjectName,
        elements: &[ElementName],
        ids: Option<Vec<Option<String>>>,
    ) {
        if tree != self.tree {
            return;
        }
        let ids = ids.unwrap_or_default();
        for (i, e) in elements.iter().enumerate() {
            let key = (object.clone(), e.clone());
            match ids.get(i).cloned().flatten() {
                Some(id) => {
                    self.known.insert(key, id);
                }
                None => {
                    self.known.remove(&key);
                }
            }
        }
    }

    /// The lookup to send, once a change left picks to find: the tree it
    /// is for and their ids.
    pub fn ask(&mut self) -> Option<(u64, Vec<String>)> {
        let r = self.refind.as_mut().filter(|r| !r.asked)?;
        r.asked = true;
        Some((
            self.tree,
            r.picks.iter().map(|(_, id)| id.clone()).collect(),
        ))
    }

    /// The lookup for `tree` came back, one result per id asked: the picks
    /// found, under their names now, to add to `selection`, if it is as
    /// the change left it. A pick lost or split is dropped; a lookup for
    /// a tree changed since waits for the one sent after it.
    pub fn found(
        &mut self,
        tree: u64,
        results: &[Resolved],
        selection: &[SelectionItem],
    ) -> Vec<SelectionItem> {
        if tree != self.tree {
            return vec![];
        }
        let Some(r) = self.refind.take() else {
            return vec![];
        };
        if selection != r.kept.as_slice() {
            return vec![];
        }
        let mut out: Vec<SelectionItem> = vec![];
        for ((item, id), got) in r.picks.iter().zip(results) {
            let Some(e) = got.element.as_ref().filter(|_| got.state == RefState::Ok) else {
                continue;
            };
            let back = SelectionItem {
                object: item.object.clone(),
                element: Some(e.clone()),
            };
            self.known
                .insert((back.object.clone(), e.clone()), id.clone());
            if !out.contains(&back) {
                out.push(back);
            }
        }
        out
    }
}

impl AppState {
    /// Asks the kernel for the lasting ids of the faces, edges and
    /// vertices picked in a part that it has not been asked for yet, so
    /// they can be found again after a change (`Ids`). Background: it
    /// holds nothing.
    pub(crate) fn ask_element_ids(&mut self, doc: DocId) {
        let Some(d) = self.doc_mut(doc) else { return };
        if d.state.assembly.is_some() || !matches!(d.mode, Mode::Model) {
            return;
        }
        let Some(part) = d.state.part.as_ref().map(|p| p.name.clone()) else {
            return;
        };
        let elements = d.ids.to_ask(&d.selection.items, &part);
        if elements.is_empty() {
            return;
        }
        let tree = d.ids.tree;
        self.worker.submit_as(Task::Background, move |k| {
            let ids = block(k.part_element_ids(doc, part.clone(), elements.clone()))
                .map_err(|e| human_text(&e));
            KernelReply::ElementIds {
                doc,
                tree,
                object: part,
                elements,
                ids,
            }
        });
    }

    pub(super) fn took_element_ids(
        &mut self,
        doc: DocId,
        tree: u64,
        object: ObjectName,
        elements: Vec<ElementName>,
        ids: Result<Vec<Option<String>>, cad_words::Text>,
    ) {
        if let Some(d) = self.doc_mut(doc) {
            d.ids.took(tree, &object, &elements, ids.ok());
        }
    }

    /// After the replies a tick took: the picks a change to the tree
    /// dropped, looked up by their ids, after the jobs the change sent
    /// (its mesh first, so they light on the shape they name).
    pub(super) fn ask_refinds(&mut self) {
        let asks: Vec<(DocId, u64, Vec<String>)> = self
            .documents
            .iter_mut()
            .filter_map(|d| {
                let (tree, refs) = d.ids.ask()?;
                Some((d.id, tree, refs))
            })
            .collect();
        for (doc, tree, refs) in asks {
            self.worker.submit_as(Task::Background, move |k| {
                let found = block(k.drawing_reference_resolve(doc, refs))
                    .map(|r| r.results)
                    .map_err(|e| human_text(&e));
                KernelReply::Refound { doc, tree, found }
            });
        }
    }

    /// The picks a change dropped, found: selected again under their new
    /// names, if the selection is as the change left it and the model is
    /// what clicks select in.
    pub(super) fn refound(
        &mut self,
        doc: DocId,
        tree: u64,
        found: Result<Vec<Resolved>, cad_words::Text>,
    ) {
        let Some(d) = self.doc_mut(doc) else { return };
        let results = found.unwrap_or_default();
        let back = d.ids.found(tree, &results, &d.selection.items);
        if back.is_empty() || !matches!(d.mode, Mode::Model) {
            return;
        }
        for item in back {
            if !d.selection.contains(&item) {
                d.selection.items.push(item);
            }
        }
        self.measure_selection(doc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(object: &str, element: Option<&str>) -> SelectionItem {
        SelectionItem {
            object: object.into(),
            element: element.map(|e| ElementName(e.into())),
        }
    }

    fn resolved(state: RefState, element: Option<&str>) -> Resolved {
        Resolved {
            reference: String::new(),
            state,
            element: element.map(|e| ElementName(e.into())),
            geometry: None,
            candidates: vec![],
            body: None,
            hole: None,
        }
    }

    /// Picks whose ids came are found again under their new
    /// names after a change; one lost stays dropped, as does one picked
    /// before its id came.
    #[test]
    fn picks_with_ids_come_back_after_a_change() {
        let mut ids = Ids::default();
        let part: ObjectName = "Part".into();
        let picked = [
            item("Part", Some("Face3")),
            item("Part", Some("Edge7")),
            item("Part", Some("Vertex2")),
            item("Sketch", None),
        ];
        let asked = ids.to_ask(&picked, &part);
        assert_eq!(asked.len(), 3, "the part's elements, not the sketch");
        assert!(ids.to_ask(&picked, &part).is_empty(), "asked once");
        ids.took(
            0,
            &part,
            &asked[..2],
            Some(vec![Some("id:e3".into()), Some("id:e7".into())]),
        );
        // the vertex's id has not come: it goes with the change
        let kept = [item("Sketch", None)];
        ids.tree_changed(&picked[..3], &kept);
        let (tree, refs) = ids.ask().expect("a lookup to send");
        assert_eq!(refs, ["id:e3", "id:e7"]);
        assert!(ids.ask().is_none(), "sent once");
        let back = ids.found(
            tree,
            &[
                resolved(RefState::Ok, Some("Face5")),
                resolved(RefState::Lost, None),
            ],
            &kept,
        );
        assert_eq!(back, [item("Part", Some("Face5"))]);
        // known under its new name: the next change finds it again
        assert!(ids.to_ask(&back, &part).is_empty());
    }

    /// Found after the user picked something else: the newer choice
    /// stands. Found for a tree changed since: the later lookup carries
    /// the picks, and the earlier answer is let go.
    #[test]
    fn a_newer_choice_or_a_newer_change_wins() {
        let part: ObjectName = "Part".into();
        let face = [item("Part", Some("Face1"))];
        let fresh = || {
            let mut ids = Ids::default();
            let asked = ids.to_ask(&face, &part);
            ids.took(0, &part, &asked, Some(vec![Some("id:e1".into())]));
            ids.tree_changed(&face, &[]);
            ids
        };
        let ok = [resolved(RefState::Ok, Some("Face2"))];
        let mut ids = fresh();
        let (tree, _) = ids.ask().unwrap();
        let clicked = [item("Part", Some("Face9"))];
        assert!(ids.found(tree, &ok, &clicked).is_empty());
        // a second change before the answer
        let mut ids = fresh();
        let (first, _) = ids.ask().unwrap();
        ids.tree_changed(&[], &[]);
        assert!(ids.found(first, &ok, &[]).is_empty(), "of the tree before");
        let (second, refs) = ids.ask().expect("asked again for the later tree");
        assert_eq!(refs, ["id:e1"]);
        assert_eq!(ids.found(second, &ok, &[]), [item("Part", Some("Face2"))]);
        // ids asked before a change are of names gone: not kept
        let mut ids = Ids::default();
        let asked = ids.to_ask(&face, &part);
        ids.tree_changed(&[], &[]);
        ids.took(0, &part, &asked, Some(vec![Some("id:e1".into())]));
        ids.tree_changed(&face, &[]);
        assert!(ids.ask().is_none());
    }

    /// Through the app and the mock kernel: a face picked keeps its place
    /// in the selection over a rebuild, found by its id.
    #[test]
    fn a_picked_face_survives_a_rebuild() {
        let mut s = crate::app_state::tests::sample_with_a_solid();
        let part = s
            .active()
            .unwrap()
            .state
            .part
            .as_ref()
            .unwrap()
            .name
            .clone();
        s.run(
            "selection.set",
            serde_json::json!({ "object": part.to_string(), "element": "Face1" }),
        );
        crate::app_state::tests::settle(&mut s);
        let face = item(part.as_str(), Some("Face1"));
        assert_eq!(s.active().unwrap().selection.items, [face.clone()]);
        // a change to the tree drops it, and its id finds it again
        let doc = s.active().unwrap().id;
        let tree = s.active().unwrap().state.clone();
        s.take_reply(KernelReply::Tree { doc, tree });
        assert!(
            s.active().unwrap().selection.items.is_empty(),
            "dropped at once"
        );
        crate::app_state::tests::settle(&mut s);
        assert_eq!(s.active().unwrap().selection.items, [face]);
    }
}
