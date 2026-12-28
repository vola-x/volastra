//! Delete in the model: the features and sketches selected (in the tree,
//! its menu, X) go in one undo step, and a delete that would break others
//! asks first, as Confirm Delete does. The delete is sent asking
//! (`part.delete_features` with `ask`): one that breaks nothing is made at
//! once, as before; one that would fail features or sketches that build
//! now changes nothing, and the question lists them, each with a tick box
//! under a Delete children switch: ticked ones go too, the others stay and
//! fail, the status bar naming each; off, every one stays. It also asks
//! whether the sketches the deleted features absorbed go too (off: they
//! stay, rows of their own, the unchecked default). The question is modal:
//! Esc cancels, Enter deletes what is ticked. Its view is
//! `file_views::delete_question`. A child module of `app_state` (declared
//! there).

use super::*;
use cad_protocol::methods::part as ppart;
use cad_words::ui::app_delete as words;

/// The question a delete that would break features asks.
#[derive(Clone, Debug, PartialEq)]
pub struct DeleteQuestion {
    pub doc: DocId,
    /// What was asked to be deleted, features and sketches.
    pub objects: Vec<ObjectName>,
    /// What that breaks: the features and sketches that build now and
    /// would fail, in the tree's order.
    pub breaks: Vec<ppart::Broken>,
    /// Delete children: what it breaks goes too, but for `kept`; off,
    /// every one stays.
    pub children: bool,
    /// The children unticked: they stay, and fail.
    pub kept: Vec<ObjectName>,
    /// The sketches the deleted features absorbed go too.
    pub sketches: bool,
}

/// An object's name as the user knows it.
fn label(d: &DocumentState, name: &ObjectName) -> String {
    d.objects
        .get(name)
        .map(|o| o.label.clone())
        .unwrap_or_else(|| name.to_string())
}

impl DeleteQuestion {
    /// "Delete Boss-Extrude1?", "Delete 3 items?"
    pub fn title(&self, d: &DocumentState) -> String {
        match self.objects.as_slice() {
            [one] => words::delete_one(&label(d, one)).to_string(),
            many => words::delete_count_items(&many.len()).to_string(),
        }
    }

    /// Whether child `name` (of `breaks`) is ticked: it goes too.
    pub fn deletes(&self, name: &ObjectName) -> bool {
        self.children && !self.kept.contains(name)
    }

    /// What the answer deletes: what was asked, the children ticked, and,
    /// switched on, the sketches those features absorbed.
    pub fn chosen(&self, d: &DocumentState) -> Vec<ObjectName> {
        self.with(d, |b| self.deletes(&b.name))
    }

    /// What an answer deletes whatever is ticked: what was asked, with
    /// every child for `all` (a script's Delete All), and, switched on, the
    /// sketches those features absorbed.
    pub fn to_delete(&self, d: &DocumentState, all: bool) -> Vec<ObjectName> {
        self.with(d, |_| all)
    }

    fn with(&self, d: &DocumentState, take: impl Fn(&ppart::Broken) -> bool) -> Vec<ObjectName> {
        let mut out = self.objects.clone();
        for b in self.breaks.iter().filter(|b| take(b)) {
            if !out.contains(&b.name) {
                out.push(b.name.clone());
            }
        }
        if self.sketches {
            let more = absorbed(d, &out);
            out.extend(more);
        }
        out
    }

    /// The sketches the switch would take with what is ticked, by label.
    pub fn sketch_labels(&self, d: &DocumentState) -> Vec<String> {
        let mut all = self.objects.clone();
        all.extend(
            self.breaks
                .iter()
                .filter(|b| self.deletes(&b.name))
                .map(|b| b.name.clone()),
        );
        absorbed(d, &all).iter().map(|s| label(d, s)).collect()
    }
}

/// The sketches features among `deleted` absorbed (their rows under
/// them) that are not deleted themselves and that no feature staying
/// absorbs too.
pub fn absorbed(d: &DocumentState, deleted: &[ObjectName]) -> Vec<ObjectName> {
    let sketch = |n: &ObjectName| d.objects.get(n).is_some_and(|o| o.kind.is_sketch());
    let features: &[Feature] = d
        .part
        .as_ref()
        .map(|p| p.features.as_slice())
        .unwrap_or_default();
    let mut out: Vec<ObjectName> = vec![];
    for f in features.iter().filter(|f| deleted.contains(&f.name)) {
        for c in &f.children {
            let kept = features
                .iter()
                .any(|g| !deleted.contains(&g.name) && g.children.contains(c));
            if sketch(c) && !deleted.contains(c) && !out.contains(c) && !kept {
                out.push(c.clone());
            }
        }
    }
    out
}

/// "Fillet1", "Fillet1 and Shell1", "Fillet1, Shell1 and Shell2",
/// "Fillet1, Shell1 and 3 more".
pub fn listed(labels: &[String]) -> cad_words::Text {
    match labels {
        [] => cad_words::Text::default(),
        [one] => cad_words::Text::verbatim(one.clone()),
        [a, b] => words::a_and_b(&a, &b),
        [a, b, c] => words::a_b_and_c(&a, &b, &c),
        [a, b, rest @ ..] => words::a_b_and_count_more(&a, &b, rest.len()),
    }
}

/// What the status bar says of features a change failed, each named:
/// "Fillet1 failed: missing geometry"; "Fillet1 and Shell1 failed:
/// missing geometry; something it uses failed" (each reason once).
pub fn failed_message(failed: &[(String, cad_words::Text)]) -> Option<cad_words::Text> {
    match failed {
        [] => None,
        [(label, why)] => Some(words::label_failed_why(&label, why.clone())),
        many => {
            let labels: Vec<String> = many.iter().map(|(l, _)| l.clone()).collect();
            let mut whys: Vec<&cad_words::Text> = vec![];
            for (_, why) in many {
                if !whys.contains(&why) {
                    whys.push(why);
                }
            }
            let join = whys
                .into_iter()
                .cloned()
                .reduce(cad_words::app::reasons)
                .unwrap_or_default();
            Some(words::labels_failed_join(join, listed(&labels)))
        }
    }
}

impl AppState {
    /// The question's commands; `None` for anything else.
    pub(super) fn delete_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        match id {
            "edit.delete_answer" => Some(self.delete_answer(args)),
            "edit.delete_option" => Some(self.delete_option(args)),
            _ => None,
        }
    }

    /// Delete in the model: the features and sketches named in
    /// `objects`, or those selected, in one undo step, asking first when
    /// that breaks others. What used a deleted sketch fails and says so.
    pub(super) fn delete_objects(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        // an assembly's components and mates
        if self.active().is_some_and(|d| d.state.assembly.is_some()) {
            return self.delete_assembly_items(args);
        }
        if self.delete_question.is_some() {
            return Err(FINISH_FIRST.into());
        }
        let Some(d) = self.active() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if d.feature_tool.is_some() || !matches!(d.mode, Mode::Model) {
            return Err(FINISH_FIRST.into());
        }
        // a template's row clicked
        if args.get("objects").is_none()
            && let Some(uid) = d.template_selected().map(str::to_owned)
        {
            self.run("part_template.delete", serde_json::json!({ "uid": uid }));
            return Ok(());
        }
        let named: Vec<ObjectName> = match args.get("objects").and_then(Value::as_array) {
            Some(list) => list
                .iter()
                .filter_map(Value::as_str)
                .map(ObjectName::from)
                .collect(),
            None => d
                .selection
                .items
                .iter()
                .filter(|i| i.element.is_none())
                .map(|i| i.object.clone())
                .collect(),
        };
        let in_body = |n: &ObjectName| {
            d.state
                .part
                .iter()
                .flat_map(|b| &b.features)
                .any(|f| &f.name == n || f.children.contains(n))
        };
        let standard = named
            .iter()
            .any(|n| d.plane_of(n).is_some_and(|p| p.standard.is_some()));
        let mut names: Vec<ObjectName> = vec![];
        for n in named.into_iter().filter(|n| in_body(n)) {
            if !names.contains(&n) {
                names.push(n);
            }
        }
        let curves = d
            .selection
            .items
            .iter()
            .any(|i| i.element.as_ref().is_some_and(is_sketch_element));
        // Freeform has no features to delete: X on faces deletes them at
        // once (a Delete Face, OK'd as its build comes back); a body
        // goes whole when it is picked as one, with Bodies selecting
        // (`delete_body_command`)
        let faces = d.selection.items.iter().any(|i| {
            i.element
                .as_ref()
                .is_some_and(|e| e.as_str().starts_with("Face"))
        });
        if names.is_empty() && d.is_free() && faces {
            self.run_result("feature.delete_face", Value::Null)?;
            self.feature_accept();
            return Ok(());
        }
        // and X on the edges a cut left in a surface fills the cut back (a Repair Surface,
        // folded at once): a body's edges, not the Curves'
        let edges: Vec<pfeature::PickRef> = d
            .selection
            .items
            .iter()
            .filter(|i| d.free_curves() != Some(&i.object))
            .filter_map(|i| {
                let e = i.element.as_ref()?;
                matches!(e.parse(), Some((cad_core::ids::ElementKind::Edge, _)))
                    .then(|| pfeature::PickRef::of(i.object.clone(), e.as_str()))
            })
            .collect();
        if names.is_empty() && d.is_free() && !edges.is_empty() {
            return self.repair_surface(edges);
        }
        if names.is_empty() {
            return Err(if standard {
                match self.key_label("selection.hide") {
                    Some(k) => words::the_standard_planes_cannot_be_deleted(&k),
                    None => words::THE_STANDARD_PLANES_CANNOT_BE_DELETED_2.into(),
                }
            } else if curves {
                words::CURVES_AND_POINTS_ARE_DELETED_IN.into()
            } else {
                words::SELECT_A_FEATURE_OR_SKETCH_TO.into()
            });
        }
        let doc = d.id;
        if let Some(d) = self.active_mut() {
            d.hover = None;
        }
        self.send_delete(doc, names, true);
        Ok(())
    }

    /// Freeform's X on the edges a cut left in a surface: one Repair
    /// Surface of `edges`, made and folded into the Base in one undo step,
    /// as a Delete Body is; refused, nothing changes and the engine's
    /// sentence says why.
    fn repair_surface(&mut self, edges: Vec<pfeature::PickRef>) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let doc = d.id;
        if let Some(d) = self.active_mut() {
            d.selection.clear();
            d.hover = None;
        }
        let undo = self
            .key_label("edit.undo")
            .unwrap_or_else(|| words::UNDO.text().into());
        let title = cad_tools::REPAIR_SURFACE.title;
        self.worker
            .submit_as(Task::named(format!("{title}…")), move |k| {
                let done = block(async {
                    k.transaction_begin(doc, title).await?;
                    let mut call = pfeature::ToolCall::of(&cad_tools::REPAIR_SURFACE);
                    call.inputs.insert("edges".into(), edges);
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
                    // a build refused is said in its own words and taken
                    // back (the fold would refuse it and leave the step open)
                    let refused = match &made {
                        Ok(r) => r
                            .recompute
                            .failures
                            .iter()
                            .find(|f| f.object == r.feature)
                            .map(|f| f.message.clone()),
                        Err(_) => None,
                    };
                    let made = match (made, &refused) {
                        (Ok(_), None) => k.transaction_commit(doc).await.map(|_| None),
                        (Ok(_), Some(why)) => Ok(Some(why.clone())),
                        (Err(e), _) => Err(e),
                    };
                    match made {
                        Ok(None) => k.doc_tree(doc).await.map(Ok),
                        Ok(Some(why)) => {
                            k.transaction_abort(doc).await?;
                            Ok(Err(why))
                        }
                        Err(e) => {
                            let _ = k.transaction_abort(doc).await;
                            Err(e)
                        }
                    }
                });
                let done = match done {
                    Ok(Ok(tree)) => Ok(tree),
                    Ok(Err(why)) => Err(why),
                    Err(e) => Err(human_text(&e)),
                };
                match done {
                    Ok(tree) => KernelReply::TreeSaid {
                        doc,
                        tree,
                        said: words::the_surface_is_filled_back_undo(&undo),
                    },
                    Err(message) => KernelReply::Failed {
                        doc: Some(doc),
                        what: title.into(),
                        message,
                        leave_sketch: false,
                    },
                }
            });
        Ok(())
    }

    /// One undo step deleting `objects`; `ask`: taken back, and the
    /// question asked, when it breaks anything.
    fn send_delete(&mut self, doc: DocId, objects: Vec<ObjectName>, ask: bool) {
        let Some(d) = self.doc(doc) else { return };
        let name = match objects.as_slice() {
            [one] => words::delete_one_2(&d.label_of(one)),
            many => words::delete_count_items_2(&many.len()),
        };
        self.worker
            .submit_as(Task::named(words::DELETING.text()), move |k| {
                let params = ppart::DeleteFeaturesParams {
                    doc,
                    objects: objects.clone(),
                    ask,
                    name: Some(name.into()),
                };
                match block(k.part_delete_features(params)) {
                    Ok(ppart::DeleteFeaturesResult {
                        tree: Some(tree), ..
                    }) => KernelReply::Tree { doc, tree },
                    Ok(ppart::DeleteFeaturesResult { tree: None, breaks }) => {
                        KernelReply::DeleteAsks {
                            doc,
                            objects,
                            breaks,
                        }
                    }
                    Err(e) => KernelReply::Failed {
                        doc: Some(doc),
                        what: words::DELETE.into(),
                        message: human_text(&e),
                        leave_sketch: false,
                    },
                }
            });
    }

    /// `edit.delete_answer`: `{"answer": "delete"}` deletes what was asked
    /// and the children ticked, `"all"` it and every child, `"only"` what
    /// was asked, `"cancel"` nothing.
    fn delete_answer(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let answer = args.get("answer").and_then(Value::as_str).unwrap_or("");
        if !matches!(answer, "delete" | "all" | "only" | "cancel") {
            return Err(words::EDIT_DELETE_ANSWER_TAKES_DELETE_ALL.into());
        }
        let Some(q) = self.delete_question.take() else {
            return Err(words::NOTHING_IS_WAITING_TO_BE_DELETED.into());
        };
        if answer == "cancel" {
            return Ok(());
        }
        let d = self
            .doc(q.doc)
            .ok_or(cad_words::Text::from(words::THAT_PART_IS_CLOSED))?;
        let objects = match answer {
            "delete" => q.chosen(&d.state),
            all => q.to_delete(&d.state, all == "all"),
        };
        self.send_delete(q.doc, objects, false);
        Ok(())
    }

    /// `edit.delete_option`: `{"sketches": bool}`, whether the absorbed
    /// sketches go too; `{"children": bool}`, Delete children;
    /// `{"object": name, "delete": bool}`, one child ticked or not.
    fn delete_option(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let q = self.delete_question.as_mut().ok_or(cad_words::Text::from(
            words::NOTHING_IS_WAITING_TO_BE_DELETED,
        ))?;
        if let Some(on) = args.get("sketches").and_then(Value::as_bool) {
            q.sketches = on;
        }
        if let Some(on) = args.get("children").and_then(Value::as_bool) {
            q.children = on;
        }
        if let Some(name) = args.get("object").and_then(Value::as_str) {
            let name = ObjectName::from(name);
            if !q.breaks.iter().any(|b| b.name == name) {
                return Err(words::name_is_not_among_what_the(&name));
            }
            let delete = args.get("delete").and_then(Value::as_bool).unwrap_or(true);
            q.kept.retain(|k| k != &name);
            if !delete {
                q.kept.push(name);
            }
        }
        Ok(())
    }

    /// The question takes the keyboard: Esc cancels, Enter deletes all;
    /// the rest waits, but the app's own chords (Quit).
    pub(crate) fn delete_question_key(&mut self, key: &str, chord: &str) -> Option<bool> {
        self.delete_question.as_ref()?;
        match key {
            "escape" => self.run(
                "edit.delete_answer",
                serde_json::json!({ "answer": "cancel" }),
            ),
            "enter" => self.run(
                "edit.delete_answer",
                serde_json::json!({ "answer": "delete" }),
            ),
            _ if chord.starts_with("cmd-") => return Some(false),
            _ => {}
        }
        Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::document::{FeatureKind, ObjectStatus, ObjectSummary, Part};
    use serde_json::json;

    fn feature(name: &str, label: &str, children: &[&str]) -> Feature {
        Feature {
            uses: vec![],
            name: name.into(),
            label: label.into(),
            kind: if children.is_empty() && name.starts_with("Sketch") {
                FeatureKind::Sketch
            } else {
                FeatureKind::Extrude
            },
            status: ObjectStatus::Ok,
            suppressed: false,
            visible: true,
            children: children.iter().map(|c| ObjectName::from(*c)).collect(),
            bodies: vec![],
        }
    }

    /// A part as the tree has it: Boss-Extrude1 from Sketch1, Fillet1,
    /// Cut-Extrude1 from Sketch2, Shell1, and Sketch3 on its own.
    fn part() -> DocumentState {
        let mut d = DocumentState::default();
        let features = vec![
            feature("Extrude", "Boss-Extrude1", &["Sketch"]),
            feature("Fillet", "Fillet1", &[]),
            feature("Pocket", "Cut-Extrude1", &["Sketch001"]),
            feature("Shell", "Shell1", &[]),
            feature("Sketch002", "Sketch3", &[]),
        ];
        for (name, label, sketch) in [
            ("Extrude", "Boss-Extrude1", false),
            ("Fillet", "Fillet1", false),
            ("Pocket", "Cut-Extrude1", false),
            ("Shell", "Shell1", false),
            ("Sketch", "Sketch1", true),
            ("Sketch001", "Sketch2", true),
            ("Sketch002", "Sketch3", true),
        ] {
            d.objects.insert(
                name.into(),
                ObjectSummary {
                    name: name.into(),
                    label: label.into(),
                    kind: if sketch {
                        FeatureKind::Sketch
                    } else {
                        FeatureKind::Extrude
                    },
                    visible: true,
                    status: ObjectStatus::Ok,
                    feature: Some(name.into()),
                    shape: !sketch,
                },
            );
        }
        d.part = Some(Part {
            features,
            ..Default::default()
        });
        d
    }

    fn broken(names: &[(&str, &str)]) -> Vec<ppart::Broken> {
        names
            .iter()
            .map(|(n, l)| ppart::Broken {
                name: (*n).into(),
                label: (*l).into(),
            })
            .collect()
    }

    fn names(v: &[ObjectName]) -> Vec<&str> {
        v.iter().map(|n| n.as_str()).collect()
    }

    #[test]
    fn the_question_names_what_it_deletes() {
        let d = part();
        let mut q = DeleteQuestion {
            doc: DocId(1),
            objects: vec!["Extrude".into()],
            breaks: broken(&[("Fillet", "Fillet1"), ("Shell", "Shell1")]),
            children: true,
            kept: vec![],
            sketches: false,
        };
        assert_eq!(q.title(&d), "Delete Boss-Extrude1?");
        q.objects.push("Pocket".into());
        assert_eq!(q.title(&d), "Delete 2 items?");
    }

    #[test]
    fn the_answers_delete_what_they_say() {
        let d = part();
        let mut q = DeleteQuestion {
            doc: DocId(1),
            objects: vec!["Extrude".into()],
            breaks: broken(&[("Fillet", "Fillet1"), ("Pocket", "Cut-Extrude1")]),
            children: true,
            kept: vec![],
            sketches: false,
        };
        assert_eq!(names(&q.to_delete(&d, false)), ["Extrude"]);
        assert_eq!(
            names(&q.to_delete(&d, true)),
            ["Extrude", "Fillet", "Pocket"]
        );
        // the absorbed sketches of what goes, switched on
        assert_eq!(q.sketch_labels(&d), ["Sketch1", "Sketch2"]);
        q.sketches = true;
        assert_eq!(names(&q.to_delete(&d, false)), ["Extrude", "Sketch"]);
        assert_eq!(
            names(&q.to_delete(&d, true)),
            ["Extrude", "Fillet", "Pocket", "Sketch", "Sketch001"]
        );
    }

    #[test]
    fn a_sketch_another_feature_absorbs_stays() {
        let mut d = part();
        // Shell1 uses Sketch1 too (a sketch shared, say)
        if let Some(p) = d.part.as_mut() {
            p.features[3].children.push("Sketch".into());
        }
        assert!(absorbed(&d, &["Extrude".into()]).is_empty());
        assert_eq!(
            names(&absorbed(&d, &["Extrude".into(), "Shell".into()])),
            ["Sketch"]
        );
        // named itself: not again
        assert!(absorbed(&d, &["Extrude".into(), "Shell".into(), "Sketch".into()]).is_empty());
    }

    /// The mock's sample part: Boss-Extrude1 (Pad) from Sketch.
    fn sample() -> AppState {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s.worker.submit(|k| {
            let info = block(k.doc_open(std::path::Path::new("/tmp/opyv-sample.vola"))).unwrap();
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

    fn rows(s: &AppState) -> Vec<(String, bool)> {
        let d = s.active().unwrap();
        d.state
            .part
            .iter()
            .flat_map(|p| &p.features)
            .map(|f| (f.label.clone(), d.problem(&f.name).is_some()))
            .collect()
    }

    fn said(s: &AppState) -> Option<String> {
        s.status_text().map(|(m, _)| m)
    }

    /// X on the sketch Boss-Extrude1 absorbed: the question, nothing
    /// changed; Esc keeps it all; Delete Only This leaves the extrude
    /// failing, said by name; Enter deletes both in one step.
    #[test]
    fn a_delete_that_breaks_a_feature_asks_first() {
        let mut s = sample();
        run(&mut s, "selection.set", json!({ "object": "Sketch" })).unwrap();
        let undo = s.active().unwrap().state.undo.clone();
        run(&mut s, "edit.delete", Value::Null).unwrap();
        let q = s.delete_question.clone().expect("asked");
        let d = s.active().unwrap();
        assert_eq!(q.objects, [ObjectName::from("Sketch")]);
        assert_eq!(q.breaks.len(), 1);
        assert_eq!(rows(&s), [("Boss-Extrude1".to_owned(), false)]);
        assert_eq!(d.state.undo, undo);
        assert_eq!(d.selection.items.len(), 1, "still selected");
        // the question takes the keyboard: X waits, Esc keeps everything
        assert_eq!(s.delete_question_key("x", "x"), Some(true));
        assert!(s.delete_question.is_some());
        assert_eq!(s.delete_question_key("escape", "escape"), Some(true));
        s.settle();
        assert!(s.delete_question.is_none());
        assert_eq!(s.active().unwrap().state.undo, undo);
        // Delete Only This: the extrude fails, and is named
        run(&mut s, "edit.delete", Value::Null).unwrap();
        run(&mut s, "edit.delete_answer", json!({ "answer": "only" })).unwrap();
        assert_eq!(rows(&s), [("Boss-Extrude1".to_owned(), true)]);
        // (the sample's objects are labelled by their names)
        assert_eq!(said(&s).as_deref(), Some("Pad failed: missing geometry"));
        run(&mut s, "edit.undo", Value::Null).unwrap();
        // Delete All (Enter): both, one step
        run(&mut s, "edit.delete", json!({ "objects": ["Sketch"] })).unwrap();
        assert!(s.delete_question.is_some());
        assert_eq!(s.delete_question_key("enter", "enter"), Some(true));
        s.settle();
        assert!(s.delete_question.is_none());
        assert!(rows(&s).is_empty());
        assert_eq!(s.active().unwrap().state.undo[0], "Delete 2 items");
        // answered with nothing asked: says so
        assert!(run(&mut s, "edit.delete_answer", json!({ "answer": "all" })).is_err());
    }

    /// The extrude alone breaks nothing: deleted at once, its sketch a
    /// row of its own again.
    #[test]
    fn a_delete_that_breaks_nothing_is_made_at_once() {
        let mut s = sample();
        run(&mut s, "edit.delete", json!({ "objects": ["Pad"] })).unwrap();
        assert!(s.delete_question.is_none());
        assert_eq!(rows(&s), [("Sketch".to_owned(), false)]);
        assert_eq!(s.active().unwrap().state.undo[0], "Delete Pad");
    }

    /// Shift-click in the tree: every row from the last one clicked; the
    /// menu of one of them keeps them, and its Delete takes them all.
    #[test]
    fn a_range_in_the_tree_and_its_menus_delete() {
        let mut s = sample();
        run(&mut s, "tree.toggle", json!({ "object": "Pad" })).unwrap();
        run(&mut s, "selection.set", json!({ "object": "Sketch" })).unwrap();
        run(
            &mut s,
            "selection.set",
            json!({ "object": "Pad", "extend": true, "range": true }),
        )
        .unwrap();
        let picked = |s: &AppState| -> Vec<String> {
            s.active()
                .unwrap()
                .selection
                .objects()
                .map(|o| o.to_string())
                .collect()
        };
        assert_eq!(picked(&s), ["Pad", "Sketch"]);
        s.open_tree_menu("Sketch".into(), (100.0, 100.0));
        assert_eq!(picked(&s), ["Pad", "Sketch"], "kept");
        let menu = crate::menus::tree_row(s.active().unwrap(), &"Sketch".into());
        let delete = menu.iter().find_map(|e| match e {
            crate::menus::MenuEntry::Item(i) if i.label == "Delete" => i.command.clone(),
            _ => None,
        });
        assert_eq!(
            delete,
            Some(("edit.delete", json!({ "objects": ["Pad", "Sketch"] })))
        );
        // a row outside the selection: itself
        s.menu = None;
        run(&mut s, "selection.set", json!({ "object": "Pad" })).unwrap();
        let menu = crate::menus::tree_row(s.active().unwrap(), &"Sketch".into());
        assert!(menu.iter().any(|e| matches!(e,
            crate::menus::MenuEntry::Item(i) if i.label == "Delete"
                && i.command == Some(("edit.delete", json!({ "objects": ["Sketch"] }))))));
    }

    #[test]
    fn what_failed_is_said_each_by_name() {
        let f = |l: &str, w: &'static str| (l.to_owned(), cad_words::Text::verbatim(w));
        let english = |t: Option<cad_words::Text>| t.map(|t| t.english());
        assert_eq!(failed_message(&[]), None);
        assert_eq!(
            english(failed_message(&[f("Fillet1", "missing geometry")])).as_deref(),
            Some("Fillet1 failed: missing geometry")
        );
        assert_eq!(
            english(failed_message(&[
                f("Fillet1", "missing geometry"),
                f("Shell1", "something it uses failed"),
                f("Shell2", "something it uses failed"),
            ]))
            .as_deref(),
            Some("Fillet1, Shell1 and Shell2 failed: missing geometry; something it uses failed")
        );
    }
}
