//! Reordering features: a feature's
//! row dragged to another place in the tree. While it is carried, the
//! place it would land shows as a line between the rows, the accent's
//! where it can go, the error colour's where it cannot, the status bar
//! saying why (`Part::move_to`: it stays below what it uses, above what
//! uses it, and above the rollback bar). Dropped, `feature.move` sends it
//! to the engine, which builds the part anew in the new order, one undo
//! step, or refuses, nothing changed, saying why (a feature that builds
//! would fail there). The tree shows it where it was dropped until the
//! engine answers (`moving`), as the rollback bar does
//! (`rollback_sent`). Rows drag as the drawing's outliner does (gpui's
//! drag, `feature_tree`); the state is the rollback bar's pattern.
//! A folder's row drags too: the rows it
//! holds go together, only where every one of them could go
//! (`Part::move_run_to`), never inside another folder.
//! A child module of `app_state` (declared there).

use super::*;
use cad_core::document::{MoveTo, Part};
use cad_words::ui::app_reorder as words;

/// A feature's row being carried in the tree: where it would land, the
/// place before `features[slot]` (`None`: over no row yet).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReorderDrag {
    pub feature: ObjectName,
    /// A folder carried: it, and the last row of its run,
    /// which goes with `feature`, its first.
    pub folder: Option<(cad_core::folders::FolderId, ObjectName)>,
    pub slot: Option<usize>,
    /// The folder it would land in: the one whose rows it is
    /// over, or whose row's lower half; none, out of every folder.
    pub into: Option<cad_core::folders::FolderId>,
}

/// A move sent to the engine: what the tree shows until it answers.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SentMove {
    pub feature: ObjectName,
    pub after: Option<ObjectName>,
    /// The last row of a run moving with `feature` (a folder's).
    pub through: Option<ObjectName>,
}

impl OpenDocument {
    /// Where the carried row would land, if it is over the tree: there,
    /// or why not.
    pub fn reorder_drop(&self) -> Option<MoveTo> {
        let drag = self.reorder_drag.as_ref()?;
        let part = self.state.part.as_ref()?;
        let slot = drag.slot?;
        Some(match &drag.folder {
            None => part.move_to(&drag.feature, slot),
            Some((id, last)) => match self.inside_folder(*id, slot) {
                Some(why) => MoveTo::Refused(why),
                None => part.move_run_to(&drag.feature, last, slot),
            },
        })
    }

    /// Why folder `id` cannot land at `slot` of the Features tree: strictly
    /// inside another folder's run, as folders do not nest.
    fn inside_folder(
        &self,
        id: cad_core::folders::FolderId,
        slot: usize,
    ) -> Option<cad_words::Text> {
        use cad_core::folders::FolderTree;
        let order = self.folder_order(FolderTree::Features);
        self.folders
            .spans(FolderTree::Features, &order)
            .into_iter()
            .find(|s| s.id != id && s.start < slot && slot <= s.end)
            .map(|_| words::A_FOLDER_CANNOT_GO_INSIDE_ANOTHER.into())
    }

    /// The first and last rows of folder `id`'s run in the Features tree.
    pub fn folder_run(&self, id: cad_core::folders::FolderId) -> Option<(ObjectName, ObjectName)> {
        use cad_core::folders::FolderTree;
        let order = self.folder_order(FolderTree::Features);
        let s = self
            .folders
            .spans(FolderTree::Features, &order)
            .into_iter()
            .find(|s| s.id == id)?;
        Some((order[s.start].clone(), order[s.end].clone()))
    }

    /// The part as the tree shows it: a move on its way to the engine
    /// already made, as a dropped rollback bar is shown
    /// where it was dropped.
    pub fn shown_part(&self) -> Option<std::borrow::Cow<'_, Part>> {
        let part = self.state.part.as_ref()?;
        Some(
            match self.moving.as_ref().and_then(|m| {
                let last = m.through.as_ref().unwrap_or(&m.feature);
                part.moved_run(&m.feature, last, m.after.as_ref())
            }) {
                Some(moved) => std::borrow::Cow::Owned(moved),
                None => std::borrow::Cow::Borrowed(part),
            },
        )
    }
}

impl AppState {
    /// `feature.move`; `None` for any other command.
    pub(super) fn reorder_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        match id {
            "feature.move" => Some(self.move_feature(args)),
            _ => None,
        }
    }

    /// A feature's row is picked up to be dragged: only in the model, no
    /// tool running and no move on its way.
    pub fn reorder_drag_begin(&mut self, feature: ObjectName) {
        if let Some(d) = self.active_mut()
            && matches!(d.mode, Mode::Model)
            && d.feature_tool.is_none()
            && d.moving.is_none()
        {
            d.reorder_drag = Some(ReorderDrag {
                feature,
                folder: None,
                slot: None,
                into: None,
            });
        }
    }

    /// A folder's row is picked up: its run carried
    /// together, as a feature's row is.
    pub fn reorder_folder_begin(&mut self, id: cad_core::folders::FolderId) {
        if let Some(d) = self.active_mut()
            && matches!(d.mode, Mode::Model)
            && d.feature_tool.is_none()
            && d.moving.is_none()
            && let Some((first, last)) = d.folder_run(id)
        {
            d.reorder_drag = Some(ReorderDrag {
                feature: first,
                folder: Some((id, last)),
                slot: None,
                into: None,
            });
        }
    }

    /// The carried row is over the tree: it would land at `slot`. `true`
    /// if that changed.
    pub fn reorder_drag_to(
        &mut self,
        slot: usize,
        into: Option<cad_core::folders::FolderId>,
    ) -> bool {
        let carried = self.active_mut().and_then(|d| d.reorder_drag.as_mut());
        // a folder goes into none
        let into = into.filter(|_| carried.as_ref().is_none_or(|g| g.folder.is_none()));
        match carried {
            Some(drag) if drag.slot != Some(slot) || drag.into != into => {
                drag.slot = Some(slot);
                drag.into = into;
                true
            }
            _ => false,
        }
    }

    /// The row was let go: the args of the `feature.move` it makes, if it
    /// was over the tree; the drag ends either way.
    pub fn reorder_drag_end(&mut self) -> Option<Value> {
        let drag = self.active_mut()?.reorder_drag.take()?;
        let slot = drag.slot?;
        // a folder's run: its folders stay as they are
        if let Some((id, _)) = drag.folder {
            return Some(serde_json::json!({ "folder_run": id, "slot": slot }));
        }
        Some(serde_json::json!({
            "feature": drag.feature.to_string(),
            "slot": slot,
            // the folder it lands in, null for none
            "folder": drag.into,
        }))
    }

    /// `feature.move`: `{"feature", "slot"}`, the place
    /// before `features[slot]` a row was dropped on, or `{"feature",
    /// "after"}`, the row it goes below (null: first); `{"folder_run",
    /// ...}` in place of `feature`, a folder's rows together. Refused with why where `Part::move_run_to` says it
    /// cannot go; nothing done where it is.
    fn move_feature(&mut self, args: &Value) -> Result<(), cad_words::Text> {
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
        let folder = args
            .get("folder_run")
            .and_then(Value::as_u64)
            .map(|f| f as cad_core::folders::FolderId);
        let (feature, through) = match folder {
            Some(id) => {
                let (first, last) = d
                    .folder_run(id)
                    .ok_or(cad_words::Text::from(words::NO_SUCH_FOLDER))?;
                (first, Some(last))
            }
            None => (
                args.get("feature")
                    .and_then(Value::as_str)
                    .map(ObjectName::from)
                    .ok_or(cad_words::Text::from(words::WHICH_FEATURE_MOVES))?,
                None,
            ),
        };
        let at = |n: &ObjectName| part.features.iter().position(|f| &f.name == n);
        let slot = match (args.get("slot").and_then(Value::as_u64), args.get("after")) {
            (Some(slot), _) => slot as usize,
            (None, Some(Value::String(after))) => {
                at(&ObjectName::from(after.as_str()))
                    .ok_or(cad_words::Text::from(words::NO_SUCH_FEATURE_TO_GO_BELOW))?
                    + 1
            }
            _ => 0,
        };
        if let Some(why) = folder.and_then(|id| d.inside_folder(id, slot)) {
            return Err(why);
        }
        let to = part.move_run_to(&feature, through.as_ref().unwrap_or(&feature), slot);
        if let MoveTo::Refused(why) = to {
            return Err(why);
        }
        // the folder it was let go in: staged, sent in one
        // transaction with the move, so one Undo takes both
        let staged = match args.get("folder") {
            Some(folder) => {
                let into = folder.as_u64().map(|f| f as cad_core::folders::FolderId);
                self.stage_folders(&feature, into)?
            }
            None => None,
        };
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let doc = d.id;
        let after = match to {
            MoveTo::Stays | MoveTo::Refused(_) => {
                // only the folders change: their step alone
                if let Some(number) = staged {
                    self.folders_settled(doc, true);
                    self.send_library_step(
                        doc,
                        crate::app_state::folders::MOVE_STEP,
                        number,
                        vec![],
                    );
                }
                return Ok(());
            }
            MoveTo::After(after) => after,
        };
        let label = match folder.and_then(|id| d.folders.get(id)) {
            Some(f) => f.name.clone(),
            None => d.label_of(&feature),
        };
        let sent = SentMove {
            feature: feature.clone(),
            after: after.clone(),
            through: through.clone(),
        };
        if let Some(d) = self.active_mut() {
            d.moving = Some(sent.clone());
            d.hover = None;
        }
        self.worker.submit_as(
            Task::named(words::reordering_label(&label).to_string()),
            move |k| {
                // the folders' step staged with it goes in the move's own
                // undo step
                let params = pfeature::MoveParams {
                    doc,
                    feature,
                    after,
                    library_step: staged,
                    through,
                };
                let tree = block(k.feature_move(params)).map_err(|e| human_text(&e));
                KernelReply::Moved { doc, sent, tree }
            },
        );
        Ok(())
    }

    /// The engine's answer to a move: the tree in its new order, or why
    /// not, said as it is (the tree shows the order it had).
    pub(super) fn feature_moved(
        &mut self,
        doc: DocId,
        sent: SentMove,
        tree: Result<DocumentState, cad_words::Text>,
    ) {
        if let Some(d) = self.doc_mut(doc)
            && d.moving.as_ref() == Some(&sent)
        {
            d.moving = None;
        }
        // folders staged with it: kept, or put back
        self.folders_settled(doc, tree.is_ok());
        match tree {
            Ok(tree) => self.apply_reply(KernelReply::Tree { doc, tree }),
            Err(message) => self.say(message, true),
        }
    }

    /// The status bar while a row is carried: where it would land, or why
    /// it cannot.
    pub(super) fn reorder_hint(&self) -> Option<String> {
        let d = self.active()?;
        let drag = d.reorder_drag.as_ref()?;
        let label = match drag.folder.as_ref().and_then(|(id, _)| d.folders.get(*id)) {
            Some(f) => f.name.clone(),
            None => d.label_of(&drag.feature),
        };
        let part = d.state.part.as_ref()?;
        Some(match d.reorder_drop() {
            None | Some(MoveTo::Stays) => words::drag_label_to_another_place_in(&label).to_string(),
            Some(MoveTo::Refused(why)) => why.to_string(),
            Some(MoveTo::After(Some(after))) => {
                words::drop_to_move_label_below_after(&d.label_of(&after), &label).to_string()
            }
            Some(MoveTo::After(None)) => match part.features.first() {
                Some(first) => {
                    words::drop_to_move_label_above_label2(&label, &first.label).to_string()
                }
                None => String::new(),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::methods::sketch as psk;
    use serde_json::json;

    /// The mock's sample part (Boss-Extrude1, Pad, from Sketch), then a
    /// sketch on the Top Plane and one on the Front Plane: nothing uses
    /// another, so each moves anywhere above the bar. The rows' names.
    fn part() -> (AppState, Vec<String>) {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s.worker.submit(|k| {
            let info = block(k.doc_open(std::path::Path::new("/tmp/3noh-sample.vola"))).unwrap();
            for plane in [psk::BasePlane::Xy, psk::BasePlane::Xz] {
                block(k.sketch_create(psk::CreateParams {
                    doc: info.id,
                    support: psk::SketchSupport::BasePlane { plane },
                    label: None,
                }))
                .unwrap();
            }
            KernelReply::ShowcaseBuilt {
                tree: block(k.doc_tree(info.id)).unwrap(),
                problem: None,
            }
        });
        s.settle();
        s.sticky_status = true;
        let names = rows(&s);
        (s, names)
    }

    fn run(s: &mut AppState, id: &str, args: Value) -> Result<(), cad_words::Text> {
        let spec = s.commands.get(id).unwrap().id;
        let r = s.execute(spec, args);
        s.settle();
        r
    }

    fn rows(s: &AppState) -> Vec<String> {
        s.active()
            .and_then(|d| d.shown_part())
            .map(|p| p.features.iter().map(|f| f.name.to_string()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_dragged_row_lands_where_it_was_let_go() {
        let (mut s, names) = part();
        assert_eq!(names.len(), 3, "{names:?}");
        // picked up, carried over the top of the first row
        s.reorder_drag_begin(names[2].as_str().into());
        assert!(s.reorder_drag_to(0, None));
        assert!(!s.reorder_drag_to(0, None), "the same place: no change");
        assert_eq!(
            s.active().unwrap().reorder_drop(),
            Some(MoveTo::After(None))
        );
        assert!(
            s.hint().starts_with("Release to move Sketch")
                && s.hint().ends_with("above Boss-Extrude1"),
            "{}",
            s.hint()
        );
        // let go: one undo step, the new order kept
        let args = s.reorder_drag_end().unwrap();
        assert!(s.active().unwrap().reorder_drag.is_none());
        run(&mut s, "feature.move", args).unwrap();
        assert_eq!(
            rows(&s),
            [names[2].clone(), names[0].clone(), names[1].clone()]
        );
        let d = s.active().unwrap();
        assert!(d.moving.is_none());
        assert!(
            d.state.undo[0].starts_with("Reorder Sketch"),
            "{:?}",
            d.state.undo
        );
        // by name: below the boss
        run(
            &mut s,
            "feature.move",
            json!({ "feature": names[2], "after": names[0] }),
        )
        .unwrap();
        assert_eq!(
            rows(&s),
            [names[0].clone(), names[2].clone(), names[1].clone()]
        );
        // undone, back on top
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert_eq!(
            rows(&s),
            [names[2].clone(), names[0].clone(), names[1].clone()]
        );
    }

    #[test]
    fn the_tree_shows_a_move_on_its_way() {
        let (mut s, names) = part();
        if let Some(d) = s.active_mut() {
            d.moving = Some(SentMove {
                feature: names[1].as_str().into(),
                after: None,
                through: None,
            });
        }
        assert_eq!(
            rows(&s),
            [names[1].clone(), names[0].clone(), names[2].clone()]
        );
        // what the tree draws follows it
        let shown: Vec<String> = crate::feature_tree::rows(&s)
            .into_iter()
            .filter(|r| r.depth == 1 && r.object.is_some())
            .map(|r| r.object.unwrap().to_string())
            .filter(|n| names.contains(n))
            .collect();
        assert_eq!(
            shown,
            [names[1].clone(), names[0].clone(), names[2].clone()]
        );
        // and a second waits for it
        assert_eq!(
            run(
                &mut s,
                "feature.move",
                json!({ "feature": names[2], "slot": 0 })
            ),
            Err(FINISH_FIRST.into())
        );
    }

    #[test]
    fn a_row_let_go_where_it_was_or_off_the_tree_does_nothing() {
        let (mut s, names) = part();
        let undo = s.active().unwrap().state.undo.clone();
        s.reorder_drag_begin(names[1].as_str().into());
        assert_eq!(
            s.active().unwrap().reorder_drop(),
            None,
            "not over a row yet"
        );
        s.reorder_drag_to(2, None);
        assert_eq!(s.active().unwrap().reorder_drop(), Some(MoveTo::Stays));
        let args = s.reorder_drag_end().unwrap();
        run(&mut s, "feature.move", args).unwrap();
        // off the tree: no place, no move
        s.reorder_drag_begin(names[1].as_str().into());
        assert_eq!(s.reorder_drag_end(), None);
        assert_eq!(s.active().unwrap().state.undo, undo);
        assert_eq!(rows(&s), names);
    }

    #[test]
    fn a_row_cannot_go_below_the_rollback_bar() {
        let (mut s, names) = part();
        run(&mut s, "feature.rollback_to", json!({ "count": 2 })).unwrap();
        assert_eq!(
            s.active()
                .unwrap()
                .state
                .part
                .as_ref()
                .unwrap()
                .rollback_index(),
            2
        );
        s.reorder_drag_begin(names[0].as_str().into());
        s.reorder_drag_to(3, None);
        let why = "Boss-Extrude1 cannot be moved below the rollback bar".to_owned();
        assert_eq!(s.hint(), why);
        let args = s.reorder_drag_end().unwrap();
        assert_eq!(
            run(&mut s, "feature.move", args),
            Err(cad_words::Text::verbatim(why))
        );
        assert_eq!(rows(&s), names);
        // nor does one below it move
        assert_eq!(
            run(
                &mut s,
                "feature.move",
                json!({ "feature": names[2], "slot": 0 })
            ),
            Err(cad_words::Text::verbatim(format!(
                "{} is below the rollback bar. Use Roll to End before you move it.",
                s.active().unwrap().label_of(&names[2].as_str().into())
            )))
        );
    }
}
