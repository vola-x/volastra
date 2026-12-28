//! Edit of a body's note in Freeform: a body a tool made new keeps how it was
//! made while it is as that tool left it (`Body.made`, the engine's note). Its
//! row carries the tool's mark, its menu Edit Loft… with a (?) saying what it
//! does, and a double-click on its row or ↵ with it selected edits too. Edit
//! opens a transaction, asks `part.remake`, and edits the feature that answers
//! as any feature is edited (`feature.get`, the panel filled, its picks lit
//! and lost ones shown so); OK folds it again, Cancel aborts it all. A body
//! with no note offers no Edit and says nothing. A child module of
//! `app_state`.

use super::*;
use crate::menus::MenuItem;
use cad_words::ui::app_edit_note as words;
use serde_json::json;

/// The icon of the tool a note names, by its title as the engine says it
/// (`Loft`, `Boundary Surface`, the mock's `Surface-Loft`): its feature's
/// icon in the tree, a plain solid's where none fits.
pub fn made_icon(tool: &str) -> &'static str {
    let word = tool.to_ascii_lowercase();
    let has = |w: &str| word.contains(w);
    if has("loft") {
        "loft"
    } else if has("velar") || has("fill") {
        "velar"
    } else if has("boundary") {
        "boundary"
    } else if has("knit") {
        "knit"
    } else if has("offset") {
        "offset-surface"
    } else if has("thicken") {
        "thicken"
    } else if has("revolve") {
        "revolve"
    } else if has("sweep") {
        "sweep"
    } else if has("circular") {
        "circular-pattern"
    } else if has("pattern") {
        "linear-pattern"
    } else if has("mirror") {
        "mirror"
    } else if has("import") {
        "import-bodies"
    } else if has("move") || has("copy") {
        "move-bodies"
    } else if has("scale") {
        "scale-bodies"
    } else if has("extrude") && has("surface") {
        "surface"
    } else {
        "boss"
    }
}

/// What Edit does, in the (?)'s tooltip and the mark's.
pub fn what_edit_does(tool: &str, body: &str) -> String {
    words::tool_made_body_update_reopens_that(&body, &tool).to_string()
}

/// What a body's menu in Freeform starts with when it keeps a note: Update
/// Loft… (it builds again through the curves as they are now), its (?) saying
/// what it does, ↵ its key. Nothing for a body without one.
pub fn edit_item(d: &OpenDocument, body: &cad_core::document::Body) -> Option<MenuItem> {
    let tool = body.made.as_deref().filter(|_| d.is_free())?;
    let mut item = MenuItem::new(
        words::update_tool(&tool).to_string(),
        made_icon(tool),
        "body.edit",
        json!({ "body": body.id.to_string() }),
    );
    // ↵ edits what is selected, this among it
    item.key_for = Some("feature.edit");
    item.note = Some(what_edit_does(tool, &body.label));
    Some(item)
}

/// What a double-click on a body's row runs: Edit where Freeform keeps how a
/// tool made it, else Rename, as everywhere.
pub fn double_click(d: Option<&OpenDocument>, body: &ObjectName) -> &'static str {
    let noted = d.is_some_and(|d| {
        d.is_free()
            && d.bodies()
                .iter()
                .any(|b| (&b.id == body || &b.name == body) && b.made.is_some())
    });
    if noted { "body.edit" } else { "part.rename" }
}

impl OpenDocument {
    /// The one body the selection is, in Freeform, when it keeps a note:
    /// what ↵ edits (Edit Feature's key) where no feature is selected.
    pub fn selected_noted_body(&self) -> Option<&cad_core::document::Body> {
        if !self.is_free() {
            return None;
        }
        let mut bodies = self
            .selection
            .items
            .iter()
            .filter_map(|i| match &i.element {
                Some(e) => self.body_of_element(&i.object, e),
                None => self.body_by_name(&i.object).map(|b| &b.name),
            });
        let first = bodies.next()?.clone();
        if bodies.any(|b| *b != first) {
            return None;
        }
        self.bodies()
            .iter()
            .find(|b| b.name == first)
            .filter(|b| b.made.is_some())
    }
}

impl AppState {
    /// `body.edit` (`{"body": id}`, else the body selected): Freeform's Edit
    /// of a body's note.
    pub(super) fn edit_note(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let Some(d) = self.active() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if !d.is_free() {
            return Err(words::EDIT_REMAKES_A_BODY_IN_FREEFORM.into());
        }
        if d.feature_tool.is_some() || !matches!(d.mode, Mode::Model) {
            return Err(FINISH_FIRST.into());
        }
        let named = args
            .get("body")
            .and_then(Value::as_str)
            .map(ObjectName::from);
        let body = match &named {
            Some(n) => d
                .bodies()
                .iter()
                .find(|b| &b.id == n || &b.name == n)
                .ok_or(cad_words::Text::from(words::THERE_IS_NO_SUCH_BODY))?,
            None => d
                .selected_noted_body()
                .ok_or(cad_words::Text::from(words::SELECT_A_BODY_A_TOOL_MADE))?,
        };
        if body.made.is_none() {
            return Err(words::label_keeps_no_note_of_how(&body.label));
        }
        let (doc, id, label) = (d.id, body.id.clone(), body.label.clone());
        let task = Task::named(words::opening_label(&label).to_string());
        self.worker.submit_as(task, move |k| {
            let opened = block(async {
                k.transaction_begin(doc, words::update_label(&label))
                    .await?;
                let asked = async {
                    let remade = k.part_remake(doc, id).await?;
                    let got = k
                        .feature_get(pfeature::GetParams {
                            doc,
                            feature: remade.feature,
                        })
                        .await?;
                    let tree = k.doc_tree(doc).await?;
                    Ok::<_, cad_kernel::KernelError>((tree, got))
                };
                match asked.await {
                    Ok(answer) => Ok(answer),
                    // nothing half made: the transaction goes with it
                    Err(e) => {
                        let _ = k.transaction_abort(doc).await;
                        Err(e)
                    }
                }
            });
            match opened {
                Ok((tree, got)) => KernelReply::Remade {
                    doc,
                    tree,
                    got: Box::new(got),
                },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::EDIT_THE_BODY.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            }
        });
        Ok(())
    }

    /// `part.remake`'s answer: the part as remade, then its feature opened
    /// as Edit Feature opens one, inside the transaction Edit opened, so OK
    /// commits (and folds) it and Cancel aborts it, remake and all. Where the
    /// tool did not open, the transaction goes back.
    pub(super) fn remade(
        &mut self,
        doc: DocId,
        tree: DocumentState,
        got: Box<pfeature::GetResult>,
    ) {
        let feature = got.feature.clone();
        self.apply_reply(KernelReply::Tree { doc, tree });
        self.apply_reply(KernelReply::FeatureLoaded { doc, got });
        let opened = self
            .doc_mut(doc)
            .and_then(|d| d.feature_tool.as_mut())
            .filter(|t| t.feature.as_ref() == Some(&feature));
        match opened {
            Some(t) => t.opened_in_transaction(),
            None => {
                self.worker.submit_as(Task::Background, move |k| {
                    match block(async {
                        k.transaction_abort(doc).await?;
                        k.doc_tree(doc).await
                    }) {
                        Ok(tree) => KernelReply::Cancelled { doc, tree },
                        Err(e) => KernelReply::Failed {
                            doc: Some(doc),
                            what: words::EDIT_THE_BODY.into(),
                            message: human_text(&e),
                            leave_sketch: false,
                        },
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::{run, scratch, state};
    use crate::menus::MenuEntry;

    /// A STEP file of two parts the mock makes boxes of.
    fn pair() -> std::path::PathBuf {
        let path = scratch("edit-note").join("pair.step");
        std::fs::write(
            &path,
            "ISO-10303-21;\nDATA;\n#1 = PRODUCT('Pair','Pair','',(#9));\n\
             #2 = PRODUCT_DEFINITION_FORMATION('','',#1);\n#3 = PRODUCT_DEFINITION('design','',#2,#8);\n\
             #4 = PRODUCT('A','A','',(#9));\n#5 = PRODUCT_DEFINITION_FORMATION('','',#4);\n\
             #6 = PRODUCT_DEFINITION('design','',#5,#8);\n#7 = PRODUCT('B','B','',(#9));\n\
             #10 = PRODUCT_DEFINITION_FORMATION('','',#7);\n#11 = PRODUCT_DEFINITION('design','',#10,#8);\n\
             #20 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','A','',#3,#6,$);\n\
             #21 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','B','',#3,#11,$);\nENDSEC;\n",
        )
        .unwrap();
        path
    }

    /// A blank part in Freeform with a file's two bodies imported and kept:
    /// each keeps the note of the Import that made it.
    fn imported() -> AppState {
        let mut s = state();
        run(&mut s, "part.convert_free", Value::Null).unwrap();
        run(&mut s, "part.convert_answer", json!({"answer": "convert"})).unwrap();
        assert!(s.active().unwrap().is_free());
        run(&mut s, "feature.import", json!({ "path": pair() })).unwrap();
        run(&mut s, "feature.accept", Value::Null).unwrap();
        s
    }

    fn bodies(s: &AppState) -> Vec<cad_core::document::Body> {
        s.active().unwrap().bodies().to_vec()
    }

    fn first_label(entries: &[MenuEntry]) -> Option<&str> {
        match entries.first()? {
            MenuEntry::Item(i) => Some(&i.label),
            MenuEntry::Separator => None,
        }
    }

    /// What a tool kept in Freeform made is selected once its fold is back: the Import's two bodies, whole, so the next key
    /// acts on them; in Features mode a kept tool clears the selection, as
    /// ever.
    /// A note's mark is its tool's icon, by the title the engine or the
    /// mock says.
    #[test]
    fn a_notes_mark_is_its_tools_icon() {
        for (tool, icon) in [
            ("Loft", "loft"),
            ("Surface-Loft", "loft"),
            ("Boundary Surface", "boundary"),
            ("Velar", "velar"),
            ("Offset Surface", "offset-surface"),
            ("Move/Copy Bodies", "move-bodies"),
            ("Mirror", "mirror"),
            ("Circular Pattern", "circular-pattern"),
            ("Extrude", "boss"),
        ] {
            assert_eq!(made_icon(tool), icon, "{tool}");
            let path = format!("icons/{icon}.svg");
            assert!(
                crate::assets::ICONS.iter().any(|(p, _)| *p == path),
                "{icon} is an icon"
            );
        }
    }

    #[test]
    fn what_a_tool_made_is_selected_after_ok_in_freeform() {
        let s = imported();
        let d = s.active().unwrap();
        let made: Vec<_> = bodies(&s).into_iter().map(|b| b.name).collect();
        assert_eq!(made.len(), 2);
        assert!(!d.selection.is_empty(), "the bodies it made are selected");
        for item in &d.selection.items {
            let body = match &item.element {
                Some(e) => d.body_of_element(&item.object, e).cloned(),
                None => Some(item.object.clone()),
            };
            assert!(body.is_some_and(|b| made.contains(&b)), "{item:?}");
        }
        for b in &made {
            assert!(
                d.selection.items.iter().any(|i| match &i.element {
                    Some(e) => d.body_of_element(&i.object, e) == Some(b),
                    None => &i.object == b,
                }),
                "{b} selected"
            );
        }
        assert!(d.select_made.is_none());
        // Features mode: kept, nothing selected
        let mut s = state();
        run(&mut s, "feature.import", json!({ "path": pair() })).unwrap();
        run(&mut s, "feature.accept", Value::Null).unwrap();
        let d = s.active().unwrap();
        assert!(!d.is_free());
        assert!(d.selection.is_empty());
        assert!(d.select_made.is_none());
    }

    /// Edit is offered only with a note: its menu's first row, Update
    /// Import…, with what it does behind its (?), in the Outliner and in the
    /// view; a double-click on the row edits. A body without one offers no
    /// Edit, and its double-click renames.
    #[test]
    fn edit_is_offered_with_a_note_and_not_without() {
        let s = imported();
        let d = s.active().unwrap();
        let b = bodies(&s).remove(0);
        assert_eq!(b.made.as_deref(), Some("Import"));
        let menu = crate::menus::body_row(d, &b.id);
        assert_eq!(first_label(&menu), Some("Update Import…"));
        let MenuEntry::Item(edit) = &menu[0] else {
            panic!("an item")
        };
        assert_eq!(edit.command.as_ref().map(|c| c.0), Some("body.edit"));
        assert!(edit.enabled);
        assert!(
            edit.note
                .as_deref()
                .is_some_and(|n| n.starts_with("Import made")),
            "{:?}",
            edit.note
        );
        assert_eq!(edit.key_for, Some("feature.edit"));
        assert_eq!(double_click(Some(d), &b.id), "body.edit");
        // in the view, on one of its faces
        let face = d.face_bodies.iter().find(|(_, x)| **x == b.name);
        let ((object, element), _) = face.expect("its faces shown");
        {
            let pick = crate::app_state::ModelPick::Element(object.clone(), element.clone());
            let view = crate::menus::view_pick(d, &pick);
            assert!(
                view.iter()
                    .any(|e| matches!(e, MenuEntry::Item(i) if i.label == "Update Import…")),
                "{view:?}"
            );
            assert!(
                !view
                    .iter()
                    .any(|e| matches!(e, MenuEntry::Item(i) if i.label.contains("Base"))),
                "the Base has no Edit or Delete: {view:?}"
            );
        }
        // a body with no note: the Collapse's, which writes none
        let mut s = state();
        run(&mut s, "feature.import", json!({ "path": pair() })).unwrap();
        run(&mut s, "feature.accept", Value::Null).unwrap();
        run(&mut s, "part.convert_free", Value::Null).unwrap();
        run(&mut s, "part.convert_answer", json!({"answer": "convert"})).unwrap();
        let d = s.active().unwrap();
        let b = bodies(&s).remove(0);
        assert!(b.made.is_none());
        let menu = crate::menus::body_row(d, &b.id);
        assert_eq!(first_label(&menu), Some("Rename"));
        assert_eq!(double_click(Some(d), &b.id), "part.rename");
        assert!(run(&mut s, "body.edit", json!({ "body": b.id.to_string() })).is_err());
    }

    /// Edit then Cancel: the Import opens to edit inside Edit's
    /// transaction, its row back in the tree and its bodies once; Esc puts
    /// everything back, the bodies in the Base with their notes, no step
    /// left. Edit then OK folds it again.
    #[test]
    #[ignore = "draft: a start finishes what is armed; this changes at its hardening"]
    fn edit_then_cancel_puts_everything_back() {
        let mut s = imported();
        let before = bodies(&s);
        let steps = s.active().unwrap().state.undo.len();
        let id = before[0].id.to_string();
        run(&mut s, "selection.clear", Value::Null).unwrap();
        run(&mut s, "body.edit", json!({ "body": id })).unwrap();
        {
            let d = s.active().unwrap();
            let t = d.feature_tool.as_ref().expect("the Import opens to edit");
            assert!(t.editing.is_some());
            assert_eq!(d.bodies().len(), 2, "each body once");
            let rows: Vec<_> = d
                .state
                .part
                .as_ref()
                .unwrap()
                .features
                .iter()
                .map(|f| f.kind.clone())
                .collect();
            assert!(
                rows.contains(&cad_core::document::FeatureKind::Import),
                "{rows:?}"
            );
            // the Features panel: the body once, the Curves still listed,
            // never the feature put back
            let listed: Vec<String> = crate::feature_tree::rows(&s)
                .into_iter()
                .map(|r| r.label)
                .collect();
            assert!(listed.contains(&"Curves".to_owned()), "{listed:?}");
            assert!(!listed.contains(&"Import1".to_owned()), "{listed:?}");
        }
        // nothing else starts while it is open
        assert_eq!(
            run(&mut s, "body.edit", json!({ "body": id })),
            Err(FINISH_FIRST.into())
        );
        run(&mut s, "feature.cancel", Value::Null).unwrap();
        let d = s.active().unwrap();
        assert!(d.feature_tool.is_none());
        let after = bodies(&s);
        assert_eq!(after.len(), 2);
        assert!(after.iter().all(|b| b.made.as_deref() == Some("Import")));
        assert!(
            !d.state
                .part
                .as_ref()
                .unwrap()
                .features
                .iter()
                .any(|f| f.kind == cad_core::document::FeatureKind::Import),
            "the Import folded away again"
        );
        assert_eq!(d.state.undo.len(), steps, "Cancel leaves no step");
        // ↵ on the body selected edits it too, and OK folds it again
        let name = after[0].name.to_string();
        run(&mut s, "selection.body", json!({ "body": name })).unwrap();
        run(&mut s, "feature.edit", Value::Null).unwrap();
        assert!(s.active().unwrap().feature_tool.is_some());
        run(&mut s, "feature.accept", Value::Null).unwrap();
        let d = s.active().unwrap();
        assert!(d.feature_tool.is_none());
        assert!(
            bodies(&s)
                .iter()
                .all(|b| b.made.as_deref() == Some("Import"))
        );
        assert!(
            !d.state
                .part
                .as_ref()
                .unwrap()
                .features
                .iter()
                .any(|f| f.kind == cad_core::document::FeatureKind::Import)
        );
    }
}
