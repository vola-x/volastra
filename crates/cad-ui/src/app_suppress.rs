//! Suppress and Unsuppress: features left
//! out of the build and put back, from a row's menu in the tree, a face's
//! in the view, or the palette on what is selected. `feature.suppress`
//! sends them to the engine, which builds the part without them, one undo
//! step; what does not build without one is suppressed with it, never
//! failed, and putting that back puts back what it went with. The tree
//! says so (`ObjectStatus::Suppressed`): a suppressed row struck through
//! and faint, apart from a hidden one (faint) and a rolled-back one; a
//! suppressed feature is not edited until it is put back, and a suppressed
//! sketch is not drawn. A child module of `app_state` (declared there).

use super::*;
use cad_words::ui::app_suppress as words;

impl OpenDocument {
    /// Whether `name` is left out of the build: by the user, or with the
    /// feature it does not build without. Its object's status says so as
    /// its row's does (the engine's and the mock's), looked up by name: the
    /// tree asks it of every row as it draws.
    pub fn suppressed(&self, name: &ObjectName) -> bool {
        self.state
            .objects
            .get(name)
            .is_some_and(|o| o.status.is_suppressed())
    }

    /// Left out of the configuration showing only, itself
    /// or with the one it does not build without: in the part otherwise.
    pub fn left_out_here(&self, name: &ObjectName) -> bool {
        self.state
            .objects
            .get(name)
            .is_some_and(|o| o.status.is_left_out_here())
    }

    /// The feature `name` is suppressed with, when it went with another.
    pub fn suppressed_with(&self, name: &ObjectName) -> Option<&ObjectName> {
        self.state
            .objects
            .get(name)
            .and_then(|o| o.status.suppressed_with())
    }

    /// Why `name` cannot be edited while it is left out, in a sentence for
    /// the status bar; none when it is not.
    pub fn suppressed_refusal(&self, name: &ObjectName) -> Option<cad_words::Text> {
        if !self.suppressed(name) {
            return None;
        }
        let label = self.row_label(name);
        Some(match self.suppressed_with(name) {
            Some(with) => {
                words::label_is_suppressed_with_with_unsuppress(&label, &self.row_label(with))
            }
            None => words::label_is_suppressed_unsuppress_it_first(&label),
        })
    }

    /// A feature's name as its row in the tree says it, else as the user
    /// knows the object.
    fn row_label(&self, name: &ObjectName) -> String {
        self.state
            .part
            .iter()
            .flat_map(|p| &p.features)
            .find(|f| &f.name == name)
            .map_or_else(|| self.label_of(name), |f| f.label.clone())
    }

    /// The rows Suppress or Unsuppress takes with no rows named: the rows
    /// selected, and the features that made the faces picked in the view,
    /// in the tree's order; for Unsuppress, those left out.
    fn suppress_targets(&self, on: bool) -> Vec<ObjectName> {
        let Some(part) = self.state.part.as_ref() else {
            return vec![];
        };
        let picked: Vec<&ObjectName> = self
            .selection
            .items
            .iter()
            .filter(|i| i.element.is_none())
            .map(|i| &i.object)
            .collect();
        let makers = self.makers_of_selected_faces();
        part.features
            .iter()
            .filter(|f| picked.contains(&&f.name) || makers.contains(&f.name))
            .filter(|f| on || self.suppressed(&f.name))
            .map(|f| f.name.clone())
            .collect()
    }
}

impl AppState {
    /// Suppress and Unsuppress; `None` for any other command.
    pub(super) fn suppress_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        match id {
            "feature.suppress" => Some(self.suppress(args, true)),
            "feature.unsuppress" => Some(self.suppress(args, false)),
            _ => None,
        }
    }

    /// `{"features": [...]}`, rows of the part's features, else what is
    /// selected: left out of the build (`on`) or put back, in the engine,
    /// one undo step; the status bar says what went, or came back, with
    /// them.
    fn suppress(&mut self, args: &Value, on: bool) -> Result<(), cad_words::Text> {
        let Some(d) = self.active() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if d.feature_tool.is_some() || !matches!(d.mode, Mode::Model) || d.moving.is_some() {
            return Err(FINISH_FIRST.into());
        }
        let part = d
            .state
            .part
            .as_ref()
            .ok_or(cad_words::Text::from(words::THIS_DOCUMENT_HAS_NO_PART))?;
        let features: Vec<ObjectName> = match args.get("features").and_then(Value::as_array) {
            Some(named) => named
                .iter()
                .filter_map(Value::as_str)
                .map(ObjectName::from)
                .collect(),
            None => d.suppress_targets(on),
        };
        if features.is_empty() {
            return Err(if on {
                words::SELECT_THE_FEATURES_TO_SUPPRESS.into()
            } else {
                words::SELECT_THE_SUPPRESSED_FEATURES_TO_PUT.into()
            });
        }
        if let Some(f) = features
            .iter()
            .find(|f| !part.features.iter().any(|x| &x.name == *f))
        {
            return Err(words::label_of_is_not_a_feature(&d.label_of(f)));
        }
        let labels: Vec<String> = features.iter().map(|f| d.row_label(f)).collect();
        // put back, what each went with comes back too: said by name
        let with: Vec<String> = if on {
            vec![]
        } else {
            let mut v: Vec<String> = vec![];
            for f in &features {
                if let Some(w) = d.suppressed_with(f).map(|w| d.row_label(w))
                    && !v.contains(&w)
                    && !labels.contains(&w)
                {
                    v.push(w);
                }
            }
            v
        };
        let doc = d.id;
        let task = Task::named(if on {
            words::SUPPRESSING.text()
        } else {
            words::UNSUPPRESSING.text()
        });
        let sent = features.clone();
        self.worker.submit_as(task, move |k| {
            let params = pfeature::SuppressParams {
                doc,
                features: sent.clone(),
                suppressed: on,
            };
            match block(k.feature_suppress(params)) {
                Ok(tree) => {
                    let said = suppressed_said(&tree, &sent, &labels, &with, on);
                    KernelReply::TreeSaid { doc, tree, said }
                }
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: if on {
                        words::SUPPRESS
                    } else {
                        words::UNSUPPRESS
                    }
                    .into(),
                    message: crate::app_state::human_text(&e),
                    leave_sketch: false,
                },
            }
        });
        Ok(())
    }
}

/// What the status bar says once the engine has left `sent` out (`on`) or
/// put them back: by name, one or two, else how many; left out, how many
/// went with them; put back, what came back with them.
fn suppressed_said(
    tree: &DocumentState,
    sent: &[ObjectName],
    labels: &[String],
    with: &[String],
    on: bool,
) -> cad_words::Text {
    let named = match labels {
        [one] => cad_words::Text::verbatim(one.clone()),
        [a, b] => words::a_and_b(&a, &b),
        many => words::count_features(&many.len()),
    };
    if !on {
        return match with {
            [] => words::unsuppressed_named(named),
            w => words::unsuppressed_named_and_w_with_it(named, &listed(w)),
        };
    }
    let went = tree
        .part
        .iter()
        .flat_map(|p| &p.features)
        .filter(|f| f.status.suppressed_with().is_some_and(|w| sent.contains(w)))
        .count();
    match went {
        0 => words::suppressed_named(named),
        n => words::suppressed_named_and_n_features_that(&n, named),
    }
}

/// Names in a sentence: "A", "A and B", "A, B and C".
fn listed(names: &[String]) -> String {
    cad_words::and_list(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::document::ObjectStatus;
    use cad_protocol::methods::sketch as psk;
    use serde_json::json;

    /// The mock's sample part (Boss-Extrude1, Pad, from Sketch), a sketch
    /// on the Top Plane, and a Delete Body of the boss's body, which uses
    /// the boss: the rows' names.
    fn part() -> (AppState, Vec<String>) {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s.worker.submit(|k| {
            let info = block(k.doc_open(std::path::Path::new("/tmp/bmp4-sample.vola"))).unwrap();
            block(k.sketch_create(psk::CreateParams {
                doc: info.id,
                support: psk::SketchSupport::BasePlane {
                    plane: psk::BasePlane::Xy,
                },
                label: None,
            }))
            .unwrap();
            let mut call = pfeature::ToolCall::of(&cad_tools::DELETE_BODY);
            call.inputs.insert(
                "bodies".into(),
                vec![pfeature::PickRef {
                    object: "Pad".into(),
                    ..Default::default()
                }],
            );
            block(k.feature_create(pfeature::CreateParams {
                doc: info.id,
                call,
                label: None,
                scope: pfeature::Scope::All,
                expressions: Default::default(),
                progress: None,
            }))
            .unwrap();
            KernelReply::ShowcaseBuilt {
                tree: block(k.doc_tree(info.id)).unwrap(),
                problem: None,
            }
        });
        s.settle();
        s.sticky_status = true;
        let names = s
            .active()
            .and_then(|d| d.state.part.as_ref())
            .map(|p| p.features.iter().map(|f| f.name.to_string()).collect())
            .unwrap_or_default();
        (s, names)
    }

    fn run(s: &mut AppState, id: &str, args: Value) -> Result<(), cad_words::Text> {
        let spec = s.commands.get(id).unwrap().id;
        let r = s.execute(spec, args);
        s.settle();
        r
    }

    fn status(s: &AppState, name: &str) -> ObjectStatus {
        s.active().unwrap().state.objects[&ObjectName::from(name)]
            .status
            .clone()
    }

    /// From a row's menu: the boss left out, the Delete Body that uses it
    /// with it (the status bar counting it), the sketch beside them not;
    /// the Delete Body put back brings the boss back, said by name; one
    /// undo each.
    #[test]
    fn a_row_suppressed_from_its_menu_takes_what_uses_it() {
        let (mut s, names) = part();
        assert_eq!(names.len(), 3, "{names:?}");
        let (pad, sketch, gone) = (&names[0], &names[1], &names[2]);
        let menu = crate::menus::tree_row(s.active().unwrap(), &pad.as_str().into());
        let item = menu
            .iter()
            .find_map(|e| match e {
                crate::menus::MenuEntry::Item(i) if i.label == "Suppress" => Some(i.clone()),
                _ => None,
            })
            .expect("Suppress on the row's menu");
        let (id, args) = item.command.unwrap();
        assert_eq!(id, "feature.suppress");
        assert_eq!(args, json!({ "features": [pad] }));
        run(&mut s, id, args).unwrap();
        let d = s.active().unwrap();
        assert!(d.suppressed(&pad.as_str().into()));
        assert!(d.suppressed(&gone.as_str().into()));
        assert_eq!(
            d.suppressed_with(&gone.as_str().into()),
            Some(&ObjectName::from(pad.as_str()))
        );
        assert!(!d.suppressed(&sketch.as_str().into()));
        assert_eq!(
            s.status_text().as_ref().map(|(m, _)| m.as_str()),
            Some("Suppressed Boss-Extrude1, and 1 feature that uses it")
        );
        // its menu now offers Unsuppress, and no Edit
        let menu = crate::menus::tree_row(s.active().unwrap(), &gone.as_str().into());
        let labels: Vec<&str> = menu
            .iter()
            .filter_map(|e| match e {
                crate::menus::MenuEntry::Item(i) => Some(i.label.as_str()),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&"Unsuppress"), "{labels:?}");
        assert!(!labels.contains(&"Suppress"), "{labels:?}");
        assert!(!labels.contains(&"Edit Feature"), "{labels:?}");
        // put back from the one that went with it: the boss comes back too
        run(&mut s, "feature.unsuppress", json!({ "features": [gone] })).unwrap();
        assert_eq!(status(&s, pad), ObjectStatus::Ok);
        assert!(!s.active().unwrap().suppressed(&gone.as_str().into()));
        assert_eq!(
            s.status_text().as_ref().map(|(m, _)| m.as_str()),
            Some("Unsuppressed Delete Body1 and Boss-Extrude1")
        );
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert!(s.active().unwrap().suppressed(&pad.as_str().into()));
    }

    /// From the palette, on what is selected; with nothing selected it
    /// says what to select; a suppressed feature is not edited.
    #[test]
    fn the_palette_takes_the_selection_and_edit_waits_for_unsuppress() {
        let (mut s, names) = part();
        let gone = names[2].clone();
        assert_eq!(
            run(&mut s, "feature.suppress", Value::Null),
            Err(cad_words::Text::verbatim("Select the features to suppress"))
        );
        if let Some(d) = s.active_mut() {
            d.selection.set(cad_core::SelectionItem {
                object: gone.as_str().into(),
                element: None,
            });
        }
        run(&mut s, "feature.suppress", Value::Null).unwrap();
        assert!(s.active().unwrap().suppressed(&gone.as_str().into()));
        let why = run(&mut s, "feature.edit", json!({ "feature": gone })).unwrap_err();
        assert_eq!(why, "Delete Body1 is suppressed. Unsuppress it first.");
        run(&mut s, "feature.unsuppress", Value::Null).unwrap();
        assert!(!s.active().unwrap().suppressed(&gone.as_str().into()));
    }

    /// The tree tells suppressed rows from hidden ones: suppressed, struck
    /// and saying with what; hidden, faint alone.
    #[test]
    fn the_tree_tells_suppressed_rows_from_hidden_ones() {
        let (mut s, names) = part();
        let (pad, sketch, gone) = (&names[0], &names[1], &names[2]);
        run(
            &mut s,
            "selection.hide",
            json!({ "object": sketch.as_str() }),
        )
        .unwrap();
        run(&mut s, "feature.suppress", json!({ "features": [pad] })).unwrap();
        let rows = crate::feature_tree::rows(&s);
        let row = |n: &str| {
            rows.iter()
                .find(|r| r.object.as_ref().is_some_and(|o| o.as_str() == n))
                .unwrap()
                .clone()
        };
        let (p, g, h) = (row(pad), row(gone), row(sketch));
        assert!(p.suppressed && p.suppressed_with.is_none(), "{p:?}");
        assert!(g.suppressed, "{g:?}");
        assert_eq!(g.suppressed_with.as_deref(), Some("Boss-Extrude1"));
        assert!(h.hidden && !h.suppressed, "{h:?}");
        assert!(!p.hidden && !g.hidden, "suppressed is not hidden");
    }

    #[test]
    fn names_read_as_a_sentence() {
        let n = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(listed(&n(&["A"])), "A");
        assert_eq!(listed(&n(&["A", "B"])), "A and B");
        assert_eq!(listed(&n(&["A", "B", "C"])), "A, B and C");
    }
}
