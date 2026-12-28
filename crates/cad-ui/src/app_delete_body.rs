//! Delete Body (Delete/Keep Body) in the app: bodies selected in the Outliner
//! and X make one Delete Body at the rollback bar, which takes them all out;
//! there is no button on the rows. X is Delete's everywhere: in the Outliner,
//! with bodies selected, Delete hands them here. The same command is in the
//! palette and on a body's right-click menu; started with no body selected it
//! runs as a tool waiting for them, and so does an edit of one
//! (`feature_bodyops`), the view showing the part without the bodies it takes
//! out and them faint, to click back. A child module of `app_state` (declared
//! there), with the feature session's plumbing.

use super::*;
use crate::feature_ops::OpKind;
use crate::feature_tree::PartTab;
use cad_core::document::{Body, FeatureKind};
use cad_words::ui::app_delete_body as words;

impl OpenDocument {
    /// Whether a body's row is selected in the Outliner: all its faces
    /// picked, or, where the view shows none of them (the mock kernel
    /// builds no shapes), the body itself. To ask of many bodies, ask
    /// `body_rows_selected` once.
    pub fn body_selected(&self, body: &Body) -> bool {
        self.body_rows_selected().contains(&body.name)
    }

    /// The bodies whose rows are selected (`body_selected`), by name,
    /// worked out in one pass over the faces shown and one over the
    /// selection. The Outliner's rows and Mass Properties ask it of every
    /// body on every render: asked a body at a time, it walked every face
    /// for each, milliseconds a frame on a big part.
    pub fn body_rows_selected(&self) -> BTreeSet<&ObjectName> {
        use std::collections::{HashMap, HashSet};
        if self.selection.items.is_empty() {
            return BTreeSet::new();
        }
        let picked: HashSet<(&ObjectName, &ElementName)> = self
            .selection
            .items
            .iter()
            .filter_map(|i| Some((&i.object, i.element.as_ref()?)))
            .collect();
        // each body's faces shown, and how many of them are picked
        let mut faces: HashMap<&ObjectName, (usize, usize)> = HashMap::new();
        for ((o, e), body) in &self.face_bodies {
            let n = faces.entry(body).or_default();
            n.0 += 1;
            n.1 += usize::from(picked.contains(&(o, e)));
        }
        self.bodies()
            .iter()
            .filter(|b| match faces.get(&b.name) {
                Some(&(shown, chosen)) => chosen == shown,
                None => self
                    .selection
                    .items
                    .iter()
                    .any(|i| (i.object == b.name || i.object == b.id) && i.element.is_none()),
            })
            .map(|b| &b.name)
            .collect()
    }

    /// The bodies whose rows are selected, in the part's order.
    pub fn selected_body_rows(&self) -> Vec<&Body> {
        let chosen = self.body_rows_selected();
        self.bodies()
            .iter()
            .filter(|b| chosen.contains(&b.name))
            .collect()
    }

    /// Bodies selected in the Outliner and nothing else: what X there
    /// takes out (a face picked in the view is not its body).
    pub fn outliner_bodies(&self) -> Vec<&Body> {
        if self.left_tab != PartTab::Outliner {
            return vec![];
        }
        self.whole_bodies()
    }

    /// Bodies selected whole and nothing else, from their rows or in the
    /// view (every face of each picked: a body clicked with Bodies
    /// selecting, a surface of one face clicked): what X takes out, in any
    /// tab; a face of a body with more is Delete Face's.
    pub fn whole_bodies(&self) -> Vec<&Body> {
        if self.feature_tool.is_some() || !matches!(self.mode, Mode::Model) {
            return vec![];
        }
        let rows = self.selected_body_rows();
        let all_theirs = self.selection.items.iter().all(|i| {
            rows.iter().any(|b| match &i.element {
                Some(e) => self.body_of_face(&i.object, e) == Some(&b.name),
                None => i.object == b.name || i.object == b.id,
            })
        });
        if all_theirs { rows } else { vec![] }
    }

    /// Every body shown selected whole and nothing else, as ⌘A selects
    /// them in a part: X deletes them with one Delete
    /// Body in any tab, as in the Outliner. Asked when X is pressed, not
    /// on every frame.
    pub fn all_bodies_selected(&self) -> bool {
        if self.selection.items.is_empty()
            || self.feature_tool.is_some()
            || !matches!(self.mode, Mode::Model)
        {
            return false;
        }
        let shown: Vec<&Body> = self
            .bodies()
            .iter()
            .filter(|b| !self.hidden.contains(&crate::part_state::body_key(&b.id)))
            .collect();
        let rows = self.body_rows_selected();
        !shown.is_empty()
            && shown.iter().all(|b| rows.contains(&b.name))
            && self.selection.items.iter().all(|i| match &i.element {
                Some(e) => self.body_of_face(&i.object, e).is_some(),
                None => shown.iter().any(|b| i.object == b.name || i.object == b.id),
            })
    }
}

/// What the panel and the view call a body of a Delete Body's list, and
/// why it is a problem: as the kernel named it, else as the part has it
/// (at the bar, or taken out by a Delete Body), else its name.
pub fn listed_body(
    d: &OpenDocument,
    placed: &[pfeature::PlacedRef],
    name: &ObjectName,
) -> (String, Option<String>) {
    if let Some(r) = placed.iter().find(|r| &r.element.object == name)
        && let Some(label) = &r.label
    {
        return (label.clone(), r.problem.as_ref().map(ToString::to_string));
    }
    if let Some(b) = d.bodies().iter().find(|b| &b.name == name || &b.id == name) {
        return (b.label.clone(), None);
    }
    if let Some(r) = d
        .state
        .part
        .iter()
        .flat_map(|p| &p.removed)
        .find(|r| &r.id == name)
    {
        return (r.label.clone(), None);
    }
    // a pattern standing for every body it made: its
    // row's name, and how many it made now
    if let Some(f) = d
        .state
        .part
        .iter()
        .flat_map(|p| &p.features)
        .find(|f| &f.name == name)
    {
        let made = format!("{name}#");
        let n = d
            .bodies()
            .iter()
            .filter(|b| b.id.as_str().starts_with(&made))
            .count();
        return match n {
            0 => (f.label.clone(), None),
            n => (words::label_n_bodies(&f.label, &n).to_string(), None),
        };
    }
    (name.to_string(), None)
}

/// "Flap L", "Flap L and Flap R", "3 bodies".
fn what(labels: &[String]) -> String {
    match labels {
        [one] => one.clone(),
        [a, b] => words::a_and_b(&a, &b).to_string(),
        many => words::count_bodies(&many.len()).to_string(),
    }
}

impl AppState {
    /// `feature.delete_body`, and Delete (X) in the Outliner with bodies
    /// selected; `None` for anything else.
    pub(super) fn delete_body_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        match id {
            "feature.delete_body" => Some(self.delete_body(args)),
            // ⌘A's every body, in any tab; bodies picked in the view with
            // Bodies selecting (4), or faces that are all of their bodies
            // (a surface of one face: deleting it is deleting the body); a
            // face picked otherwise is Delete Face's (`delete_objects`)
            "edit.delete"
                if self
                    .active()
                    .is_some_and(|d| !d.whole_bodies().is_empty() || d.all_bodies_selected()) =>
            {
                Some(self.delete_body(&Value::Null))
            }
            _ => None,
        }
    }

    /// The bodies named in `{"bodies": [...]}` (ids or the names they
    /// show by), else those whose rows are selected, else those with a
    /// face picked: one Delete Body at the bar takes them out, at once.
    /// None: the tool, waiting for them.
    fn delete_body(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.feature_tool.is_some() {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        if !matches!(d.mode, Mode::Model) {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let part = d
            .state
            .part
            .as_ref()
            .ok_or(cad_words::Text::from(words::THIS_DOCUMENT_HAS_NO_PART))?
            .name
            .clone();
        if d.bodies().is_empty() {
            return Err(words::THERE_ARE_NO_BODIES_TO_DELETE.into());
        }
        let named: Vec<ObjectName> = match args.get("bodies").and_then(Value::as_array) {
            Some(list) => list
                .iter()
                .filter_map(Value::as_str)
                .map(ObjectName::from)
                .collect(),
            None => {
                let rows = d.selected_body_rows();
                let bodies = if rows.is_empty() {
                    d.selected_bodies()
                } else {
                    rows
                };
                bodies.iter().map(|b| b.name.clone()).collect()
            }
        };
        let mut bodies: Vec<&Body> = vec![];
        for n in &named {
            let b = d
                .bodies()
                .iter()
                .find(|b| &b.name == n || &b.id == n)
                .ok_or_else(|| words::there_is_no_body_n(&n))?;
            if !bodies.iter().any(|x| x.id == b.id) {
                bodies.push(b);
            }
        }
        if bodies.is_empty() {
            // nothing chosen: the tool, waiting for bodies to be clicked
            let mut tool = FeatureTool::start_op(
                OpKind::DeleteBody,
                part,
                feature_edit::Target::Op,
                0.0,
                DVec3::ZERO,
                DVec3::Z,
            );
            tool.final_result = self.show_final;
            // on its contract
            let o = crate::tool_bind::options_of(&tool);
            tool.contract = Some(crate::tool_model::OnContract::new(
                &cad_tools::DELETE_BODY,
                &o,
            ));
            let d = self
                .active_mut()
                .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
            d.feature_tool = Some(tool);
            d.why = None;
            d.hover = None;
            d.hover_element = None;
            self.contract_edited();
            return Ok(());
        }
        let n = bodies.len();
        let labels: Vec<String> = bodies.iter().map(|b| b.label.clone()).collect();
        let names: Vec<ObjectName> = bodies.iter().map(|b| b.name.clone()).collect();
        let doc = d.id;
        if let Some(d) = self.active_mut() {
            d.selection.clear();
            d.hover = None;
        }
        let undo = self
            .key_label("edit.undo")
            .unwrap_or_else(|| words::UNDO.text().into());
        let task = Task::named(words::deleting_labels(&what(&labels)).to_string());
        self.worker.submit_as(task, move |k| {
            let done = block(async {
                k.transaction_begin(doc, words::DELETE_BODY).await?;
                // its tool's call: the bodies by name
                let mut call = pfeature::ToolCall::of(&cad_tools::DELETE_BODY);
                call.inputs.insert(
                    "bodies".into(),
                    names
                        .into_iter()
                        .map(|object| pfeature::PickRef {
                            object,
                            ..Default::default()
                        })
                        .collect(),
                );
                let made = k
                    .feature_create(pfeature::CreateParams {
                        doc,
                        call,
                        label: None,
                        scope: pfeature::Scope::All,
                        expressions: Default::default(),
                        progress: None,
                    })
                    .await;
                let made = match made {
                    Ok(made) => made,
                    Err(e) => {
                        let _ = k.transaction_abort(doc).await;
                        return Err(e);
                    }
                };
                k.transaction_commit(doc).await?;
                let tree = k.doc_tree(doc).await?;
                Ok((made.feature, tree))
            });
            match done {
                Ok((feature, tree)) => {
                    let said = added(&tree, &feature, n, &undo);
                    KernelReply::TreeSaid { doc, tree, said }
                }
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::DELETE_BODY.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            }
        });
        Ok(())
    }

    /// The status bar while bodies are selected in the Outliner:
    /// what X does with them.
    pub(super) fn delete_body_hint(&self) -> Option<String> {
        let d = self.active()?;
        let bodies = d.outliner_bodies();
        if bodies.is_empty() {
            return None;
        }
        let key = self
            .keymap
            .keys_for("edit.delete", Some("model"))
            .first()
            .map(|k| crate::kit::chord_label(k))
            .unwrap_or_else(|| words::DELETE.text().into());
        Some(match bodies.as_slice() {
            [one] => words::label_selected_key_removes_it_with(&key, &one.label).to_string(),
            [_, _] => words::_2_bodies_selected_key_removes_both(&key).to_string(),
            many => words::count_bodies_selected_key_removes_them(&many.len(), &key).to_string(),
        })
    }
}

/// "Delete Body1 added after Import1 · ⌘Z puts the bodies back".
fn added(tree: &DocumentState, feature: &ObjectName, n: usize, undo: &str) -> cad_words::Text {
    let Some(part) = tree.part.as_ref() else {
        return cad_words::Text::default();
    };
    let Some(at) = part.features.iter().position(|f| &f.name == feature) else {
        return cad_words::Text::default();
    };
    let label = &part.features[at].label;
    let absorbed: BTreeSet<&ObjectName> = part.features.iter().flat_map(|f| &f.children).collect();
    let before = part.features[..at]
        .iter()
        .rev()
        .find(|f| !absorbed.contains(&f.name));
    let back = words::puts_the_bodies_back(&n);
    match before {
        Some(b) => words::label_added_after_label2_undo_back(back, &label, &b.label, &undo),
        None => words::label_added_undo_back(back, &label, &undo),
    }
}

/// Whether a feature row is a Delete Body (for the edit allowed on the
/// mock kernel, which builds it).
pub(super) fn is_delete_body(d: &OpenDocument, name: &ObjectName) -> bool {
    d.state
        .objects
        .get(name)
        .is_some_and(|o| o.kind == FeatureKind::DeleteBody)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The app on the mock kernel, its sample part open (Boss-Extrude1 and
    /// its body, "Pad"), status messages kept.
    fn sample() -> AppState {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s.worker.submit(|k| {
            let info = block(k.doc_open(std::path::Path::new("/tmp/vik-sample.vola"))).unwrap();
            KernelReply::ShowcaseBuilt {
                tree: block(k.doc_tree(info.id)).unwrap(),
                problem: None,
            }
        });
        s.settle();
        s.sticky_status = true;
        s
    }

    fn run(s: &mut AppState, id: &str, args: Value) -> Result<(), cad_words::Text> {
        let spec = s.commands.get(id).unwrap().id;
        let r = s.execute(spec, args);
        s.settle();
        r
    }

    fn bodies(s: &AppState) -> Vec<String> {
        s.active()
            .unwrap()
            .bodies()
            .iter()
            .map(|b| b.id.to_string())
            .collect()
    }

    fn last_feature(s: &AppState) -> Feature {
        s.active()
            .unwrap()
            .state
            .part
            .as_ref()
            .unwrap()
            .features
            .last()
            .unwrap()
            .clone()
    }

    /// 9A: a body selected in the Outliner, X: one Delete Body at the bar,
    /// the body gone from the Outliner, the status saying what was added
    /// and how to take it back; undone, it is back.
    #[test]
    fn x_in_the_outliner_deletes_the_selected_bodies() {
        let mut s = sample();
        run(&mut s, "part.left_tab", json!({ "tab": "outliner" })).unwrap();
        run(&mut s, "selection.body", json!({ "body": "Pad" })).unwrap();
        let d = s.active().unwrap();
        assert_eq!(d.outliner_bodies().len(), 1, "its row selected");
        assert_eq!(
            s.hint(),
            "Boss-Extrude1 selected · X removes it with a Delete Body feature"
        );
        // X is Delete's
        assert_eq!(s.keymap.resolve("x", Some("model")), Some("edit.delete"));
        run(&mut s, "edit.delete", Value::Null).unwrap();
        assert!(bodies(&s).is_empty());
        let f = last_feature(&s);
        assert_eq!(
            (f.label.as_str(), &f.kind),
            ("Delete Body1", &FeatureKind::DeleteBody)
        );
        let part = s.active().unwrap().state.part.as_ref().unwrap();
        assert_eq!(part.tip.as_ref(), Some(&f.name));
        assert_eq!(part.removed_by(&"Pad".into()), Some(&f.name));
        assert!(s.active().unwrap().selection.is_empty());
        let undo = crate::kit::chord_label("cmd-z");
        assert_eq!(
            s.status_text().as_ref().map(|(m, e)| (m.as_str(), *e)),
            Some((
                format!("Delete Body1 added after Boss-Extrude1 · {undo} puts the body back")
                    .as_str(),
                false
            ))
        );
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert_eq!(bodies(&s), ["Pad"]);
    }

    /// In the Features tab, or with nothing selected, Delete is as it was.
    #[test]
    fn x_elsewhere_is_delete() {
        let mut s = sample();
        run(&mut s, "part.left_tab", json!({ "tab": "outliner" })).unwrap();
        assert!(s.active().unwrap().outliner_bodies().is_empty());
        assert!(run(&mut s, "edit.delete", Value::Null).is_err());
        run(&mut s, "selection.body", json!({ "body": "Pad" })).unwrap();
        run(&mut s, "part.left_tab", json!({ "tab": "features" })).unwrap();
        assert!(s.active().unwrap().outliner_bodies().is_empty());
        assert!(s.delete_body_hint().is_none());
    }

    /// ⌘A in a part selects every body shown, whole, in
    /// any tab: H hides them, and Delete (or ⌫, or X) takes them out with
    /// one Delete Body, as in the Outliner; the hints still teach X.
    #[test]
    fn cmd_a_selects_every_body_and_delete_takes_them() {
        let mut s = sample();
        assert_eq!(s.key_command("cmd-a").as_deref(), Some("selection.all"));
        run(&mut s, "selection.all", Value::Null).unwrap();
        let d = s.active().unwrap();
        assert_eq!(d.left_tab, PartTab::Features);
        assert!(d.all_bodies_selected());
        assert_eq!(d.selected_body_rows().len(), 1);
        assert!(
            s.status
                .as_ref()
                .is_some_and(|(m, _)| m == "1 body selected")
        );
        assert_eq!(s.key_label("edit.delete").as_deref(), Some("X"));
        for chord in ["x", "backspace", "delete"] {
            assert_eq!(s.key_command(chord).as_deref(), Some("edit.delete"));
        }
        run(&mut s, "edit.delete", Value::Null).unwrap();
        assert!(bodies(&s).is_empty());
        assert_eq!(last_feature(&s).kind, FeatureKind::DeleteBody);
        // nothing selected, nothing taken
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert_eq!(bodies(&s).len(), 1);
        assert!(!s.active().unwrap().all_bodies_selected());
    }

    /// The row's right-click menu offers it, for the selected bodies.
    #[test]
    fn the_rows_menu_deletes_the_body() {
        let mut s = sample();
        run(&mut s, "part.left_tab", json!({ "tab": "outliner" })).unwrap();
        s.open_body_menu("Pad".into(), (100.0, 120.0));
        let menu = s.menu.clone().expect("a menu");
        let at = menu
            .entries
            .iter()
            .position(|e| {
                matches!(e, crate::menus::MenuEntry::Item(i)
                    if i.label == "Delete Body"
                        && i.command == Some(("feature.delete_body", json!({ "bodies": ["Pad"] })))
                        && i.key_for == Some("edit.delete"))
            })
            .expect("Delete Body on the menu");
        // the hint is Delete's key, read from the keymap as the menu draws
        assert_eq!(s.key_label("edit.delete").as_deref(), Some("X"));
        s.menu_click(0, at);
        s.settle();
        assert!(bodies(&s).is_empty());
        assert_eq!(last_feature(&s).label, "Delete Body1");
    }

    /// From the palette with nothing selected it waits for bodies; one
    /// clicked in the Outliner, Enter keeps it. Edited, a body taken out
    /// of its list comes back.
    #[test]
    fn the_tool_waits_then_edits_change_the_bodies() {
        let mut s = sample();
        run(&mut s, "feature.delete_body", Value::Null).unwrap();
        assert!(
            s.hint()
                .starts_with("Delete Body: select the bodies to delete")
        );
        run(&mut s, "selection.body", json!({ "body": "Pad" })).unwrap();
        let t = s.active().unwrap().feature_tool.as_ref().unwrap();
        assert!(!t.waiting());
        assert_eq!(t.placed[0].label.as_deref(), Some("Boss-Extrude1"));
        assert!(s.press("enter"));
        s.settle();
        assert!(s.active().unwrap().feature_tool.is_none());
        assert!(bodies(&s).is_empty());
        let f = last_feature(&s);
        // reopened (the mock builds it): its body listed, named
        run(
            &mut s,
            "selection.set",
            json!({ "object": f.name.to_string() }),
        )
        .unwrap();
        run(&mut s, "feature.edit", Value::Null).unwrap();
        let t = s.active().unwrap().feature_tool.as_ref().expect("editing");
        assert_eq!(t.feature.as_ref(), Some(&f.name));
        let listed = crate::app_state::delete_body::listed_body(
            s.active().unwrap(),
            &t.placed,
            &"Pad".into(),
        );
        assert_eq!(listed, ("Boss-Extrude1".to_owned(), None));
        // its only body taken out: it waits, and builds nothing
        run(
            &mut s,
            "feature.remove_pick",
            json!({ "input": "bodies", "index": 0 }),
        )
        .unwrap();
        assert!(s.active().unwrap().feature_tool.as_ref().unwrap().waiting());
        run(&mut s, "selection.body", json!({ "body": "Pad" })).unwrap();
        assert!(s.press("escape"));
        s.settle();
        assert!(bodies(&s).is_empty(), "cancelled: as it was");
    }

    #[test]
    fn says_what_was_added_and_how_to_take_it_back() {
        let feature = |name: &str, label: &str, kind, children: Vec<ObjectName>| Feature {
            uses: vec![],
            name: name.into(),
            label: label.into(),
            kind,
            status: ObjectStatus::Ok,
            suppressed: false,
            visible: true,
            children,
            bodies: vec![],
        };
        let tree = DocumentState {
            part: Some(cad_core::document::Part {
                features: vec![
                    feature("Import", "Import1", FeatureKind::Imported, vec![]),
                    feature("Sketch", "Sketch1", FeatureKind::Sketch, vec![]),
                    feature(
                        "Pad",
                        "Boss-Extrude1",
                        FeatureKind::Extrude,
                        vec!["Sketch".into()],
                    ),
                    feature(
                        "DeleteBody",
                        "Delete Body1",
                        FeatureKind::DeleteBody,
                        vec![],
                    ),
                ],
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            added(&tree, &"DeleteBody".into(), 2, "⌘Z"),
            "Delete Body1 added after Boss-Extrude1 · ⌘Z puts the bodies back"
        );
        let first = DocumentState {
            part: Some(cad_core::document::Part {
                features: vec![feature(
                    "DeleteBody",
                    "Delete Body1",
                    FeatureKind::DeleteBody,
                    vec![],
                )],
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            added(&first, &"DeleteBody".into(), 1, "⌘Z"),
            "Delete Body1 added · ⌘Z puts the body back"
        );
        assert_eq!(what(&["A".into(), "B".into()]), "A and B");
        assert_eq!(what(&["A".into(), "B".into(), "C".into()]), "3 bodies");
    }
}
