//! Freeform: a part whose bodies keep no history. Convert to Freeform… sits in
//! the Features panel's ⋯ menu, semi-hidden since only Undo takes it back, and
//! asks first, saying what goes and what stays, counted from the part as it is
//! (`ConvertCounts`); a part that cannot convert says why in the question,
//! with what to do (`ConvertRefusal`), its Convert greyed. Convert folds every
//! feature into the bodies and switches, one undo step (`part.set_mode` with
//! `collapse`), naming what shows, since in a part Hide and Show are the app's
//! and the curves of the sketches that show are what stays. Convert to
//! Features, in the same menu in Freeform, asks nothing: nothing is lost. Both
//! hold the app as a rebuild does. The mode is the document's (`Part.mode`),
//! asked through [`OpenDocument::is_free`], never the app's `Mode`. A child
//! module of `app_state` (declared there).

use super::*;
use cad_core::document::{FeatureKind, PartMode};
use cad_words::ui::app_free as words;
use serde_json::json;

/// What a Convert to Freeform takes away and what it keeps, as the question
/// says it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConvertCounts {
    /// Features folded into the bodies: all but the Base, the Curves and
    /// reference geometry, sketches apart.
    pub features: usize,
    /// Sketches that do not show, which bring nothing.
    pub hidden_sketches: usize,
    /// Relations and dimensions of every sketch that goes.
    pub relations: usize,
    /// Fields that follow a variable: each sketch or feature a variable is
    /// used by.
    pub links: usize,
    pub bodies: usize,
    pub display_states: usize,
    /// Planes, axes and points made, fixed where they are.
    pub planes: usize,
    pub axes: usize,
    pub points: usize,
    /// Sketches that show, and the curves they bring into the Curves.
    pub shown_sketches: usize,
    pub curves: usize,
    /// Projected Curves that show, their edges brought as curves.
    pub shown_curves: usize,
    /// Sheet metal bodies, plain solids after.
    pub sheet_bodies: usize,
}

/// Why a part cannot convert, in the question where Convert would have run,
/// with what to do there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConvertRefusal {
    /// Several configurations: how many.
    Configurations(usize),
    /// The rollback bar above so many features.
    Bar(usize),
}

impl ConvertRefusal {
    /// The line the question shows.
    pub fn sentence(self) -> String {
        match self {
            ConvertRefusal::Configurations(n) => {
                words::this_part_has_n_configurations_freeform(&n).to_string()
            }
            ConvertRefusal::Bar(n) => words::the_rollback_bar_is_above_features(n).to_string(),
        }
    }

    /// Why Convert is greyed: the engine's words.
    pub fn why(self) -> cad_words::Msg {
        match self {
            ConvertRefusal::Configurations(_) => words::FREEFORM_KEEPS_ONE_CONFIGURATION_DELETE_THE,
            ConvertRefusal::Bar(_) => words::MOVE_THE_ROLLBACK_BAR_TO_THE,
        }
    }

    /// The button that does what it asks: its label and its answer.
    pub fn action(self) -> (&'static str, &'static str) {
        match self {
            ConvertRefusal::Configurations(_) => (words::CONFIGURATIONS.text(), "configurations"),
            ConvertRefusal::Bar(_) => (words::ROLL_TO_END.text(), "roll_to_end"),
        }
    }
}

impl OpenDocument {
    /// Whether the part is in Freeform: its document says so,
    /// and nothing else does.
    pub fn is_free(&self) -> bool {
        self.state.assembly.is_none()
            && self
                .state
                .part
                .as_ref()
                .is_some_and(|p| p.mode == PartMode::Free)
    }

    /// The Curves: the 3D sketch holding the part's curves.
    pub fn free_curves(&self) -> Option<&ObjectName> {
        self.state
            .part
            .as_ref()
            .and_then(|p| p.free_curves.as_ref())
    }

    /// Every sketch of the part but the Curves, a feature's absorbed ones
    /// with the rest, in the tree's order.
    fn sketches_but_curves(&self) -> Vec<&ObjectName> {
        let Some(part) = self.state.part.as_ref() else {
            return vec![];
        };
        part.features
            .iter()
            .flat_map(|f| std::iter::once(&f.name).chain(&f.children))
            .filter(|n| self.is_sketch(n) && Some(*n) != part.free_curves.as_ref())
            .collect()
    }

    /// What shows here of what a collapse brings curves of: the sketches
    /// and Projected Curves that show (Hide and Show are the app's), named
    /// for the engine (`part.set_mode`'s `shown`).
    pub fn shown_for_collapse(&self) -> Vec<ObjectName> {
        let curves = self
            .state
            .part
            .iter()
            .flat_map(|p| &p.curves)
            .map(|c| &c.name);
        self.sketches_but_curves()
            .into_iter()
            .chain(curves)
            .filter(|n| self.visible(n))
            .cloned()
            .collect()
    }

    /// What a Convert to Freeform would fold and keep, from the part as it
    /// stands.
    pub fn convert_counts(&self) -> ConvertCounts {
        self.convert_counts_of(&self.shown_for_collapse())
    }

    /// [`Self::convert_counts`], the curves of `shown` brought in place of
    /// those that show (a script's `keep`).
    pub fn convert_counts_of(&self, shown: &[ObjectName]) -> ConvertCounts {
        let mut n = ConvertCounts::default();
        let Some(part) = self.state.part.as_ref() else {
            return n;
        };
        for f in &part.features {
            match f.kind {
                FeatureKind::Base => {}
                FeatureKind::Plane => n.planes += 1,
                FeatureKind::Axis => n.axes += 1,
                FeatureKind::Point => n.points += 1,
                _ if f.kind.is_sketch() => {}
                _ => n.features += 1,
            }
        }
        for name in self.sketches_but_curves() {
            let Some((state, frame)) = self.sketches.get(name) else {
                continue;
            };
            n.relations += state.constraints.len();
            if shown.contains(name) {
                n.shown_sketches += 1;
                let on = cad_sketch::brought::On {
                    origin: frame[0].to_array(),
                    x: frame[1].to_array(),
                    y: frame[2].to_array(),
                };
                n.curves += cad_sketch::brought::curves(state, &on).len();
            } else {
                n.hidden_sketches += 1;
            }
        }
        n.shown_curves = part
            .curves
            .iter()
            .filter(|c| shown.contains(&c.name))
            .count();
        // a variable's users are other variables by name, sketches and
        // features by label: those but the Curves are the links that go
        let variables: HashSet<&str> = part.variables.iter().map(|v| v.name.as_str()).collect();
        let curves_label = part
            .free_curves
            .as_ref()
            .and_then(|c| self.state.objects.get(c))
            .map(|o| o.label.as_str());
        n.links = part
            .variables
            .iter()
            .flat_map(|v| &v.used_by)
            .filter(|u| !variables.contains(u.as_str()) && Some(u.as_str()) != curves_label)
            .count();
        n.bodies = part.bodies.len();
        n.sheet_bodies = part.bodies.iter().filter(|b| b.sheet.is_some()).count();
        n.display_states = self.display.states.len();
        n
    }

    /// Why Convert to Freeform cannot run now, none when it can: the
    /// engine's rule (`free::convert_refused`), asked of what the app has.
    pub fn convert_refusal(&self) -> Option<ConvertRefusal> {
        let part = self.state.part.as_ref()?;
        if self.many_configurations() {
            return Some(ConvertRefusal::Configurations(self.configurations().len()));
        }
        let below = part.features.len().saturating_sub(self.bar_count());
        (below > 0).then_some(ConvertRefusal::Bar(below))
    }

    /// Whether something is under way that a Convert would cut short: a
    /// tool, a sketch, a move, a pick.
    pub fn busy_for_convert(&self) -> bool {
        self.feature_tool.is_some() || !matches!(self.mode, Mode::Model) || self.moving.is_some()
    }

    /// What the running tool's last build made or changed, by lasting id, in
    /// Freeform: the bodies named after it and those it brought that were
    /// not there before it. None outside Freeform (but
    /// for Duplicate's, `FeatureTool::select_made`), with no tool, or where
    /// it made nothing.
    pub fn made_by_tool(&self) -> Option<Vec<ObjectName>> {
        let t = self
            .feature_tool
            .as_ref()
            .filter(|t| self.is_free() || t.select_made)?;
        let before: HashSet<&ObjectName> = self
            .state
            .part
            .iter()
            .flat_map(|p| &p.bodies)
            .map(|b| &b.id)
            .collect();
        let mut made = t.made.clone();
        for b in &t.built_bodies {
            if !before.contains(b) && !made.contains(b) {
                made.push(b.clone());
            }
        }
        (!made.is_empty()).then_some(made)
    }
}

impl AppState {
    /// What a tool kept in Freeform made, selected once its fold is back and
    /// the model meshed: Loft, ↵, then Thicken's key acts
    /// on the loft with no click between. A whole body's faces, as a click on
    /// its row selects it, the body alone where nothing is meshed (the mock
    /// kernel's); nothing where something was selected or started since.
    /// Whatever the selection filter takes: it says what a click or a box
    /// picks, and Edges set to box curves left the next H with nothing.
    pub(crate) fn select_made(&mut self, doc: DocId) {
        let solids = self.kernel_solids;
        let Some(d) = self.doc_mut(doc) else { return };
        let made = match d.select_made.take() {
            Some((made, true)) => made,
            waiting => {
                d.select_made = waiting;
                return;
            }
        };
        if !d.selection.is_empty() || d.feature_tool.is_some() || !matches!(d.mode, Mode::Model) {
            d.select_curves_made.clear();
            return;
        }
        let names: Vec<ObjectName> = d
            .state
            .part
            .iter()
            .flat_map(|p| &p.bodies)
            .filter(|b| made.contains(&b.id) || made.contains(&b.name))
            .map(|b| b.name.clone())
            .collect();
        let mut items = Vec::new();
        for body in &names {
            let faces: Vec<SelectionItem> = d
                .faces_of_body(body)
                .map(|(object, element)| SelectionItem {
                    object: object.clone(),
                    element: Some(element.clone()),
                })
                .collect();
            if faces.is_empty() && !solids {
                items.push(SelectionItem {
                    object: body.clone(),
                    element: None,
                });
            }
            items.extend(faces);
        }
        // the Curves' curves it carried, or their copies
        let carried = std::mem::take(&mut d.select_curves_made);
        if let Some(curves) = d.free_curves().cloned() {
            let count = d.sketches.get(&curves).map_or(0, |(s, _)| s.geometry.len());
            items.extend(
                carried
                    .into_iter()
                    .filter(|g| (*g as usize) < count)
                    .map(|g| SelectionItem {
                        object: curves.clone(),
                        element: Some(ElementName(format!("Geo{g}"))),
                    }),
            );
        }
        let curves = items.iter().any(|i| Some(&i.object) == d.free_curves());
        d.selection.items = items;
        if curves {
            self.curves_follow_selection();
        }
    }

    /// Freeform's commands; `None` for any other.
    pub(super) fn free_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        match id {
            "part.convert_free" => Some(self.convert_free()),
            "part.convert_answer" => Some(self.convert_answer(args)),
            "part.convert_features" => Some(self.convert_features()),
            "feature.direction_x" => Some(self.free_direction(0)),
            "feature.direction_y" => Some(self.free_direction(1)),
            "feature.direction_z" => Some(self.free_direction(2)),
            _ => None,
        }
    }

    /// X, Y or Z while a tool whose way can be picked runs in Freeform
    /// (Extrude, X, then drag): its Direction box takes the part's axis `k`
    /// (0 X, 1 Y, 2 Z) as a click on the axis would, the box that took clicks
    /// still taking them; the same key again takes it out, the profile going
    /// its own way again. A face or a sketch's region goes square to itself,
    /// so curves alone take it.
    fn free_direction(&mut self, k: usize) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let axis = d
            .state
            .part
            .as_ref()
            .and_then(|p| {
                p.axes
                    .iter()
                    .find(|a| a.standard && a.direction[k].abs() > 0.5)
            })
            .map(|a| a.name.clone())
            .ok_or(cad_words::Text::from(words::THIS_PART_HAS_NO_AXES))?;
        let t = d
            .feature_tool
            .as_mut()
            .ok_or(cad_words::Text::from(words::START_EXTRUDE_FIRST))?;
        if !crate::tool_bind::takes_direction(t) {
            return Err(words::THIS_TOOL_TAKES_NO_DIRECTION.into());
        }
        let curves = crate::tool_bind::profile_of_curves(t);
        let o = crate::tool_bind::options_of(t);
        let on = t
            .contract
            .as_mut()
            .ok_or(cad_words::Text::from(words::START_EXTRUDE_FIRST))?;
        if !curves && !on.inputs.of("profile").is_empty() {
            return Err(words::A_FACE_GOES_SQUARE_TO_ITSELF.into());
        }
        let clicks_go = on.active;
        on.toggle(
            &o,
            "direction",
            cad_tools::Pick::whole(cad_tools::Element::Axis, axis),
        );
        on.active = clicks_go;
        on.told = None;
        t.error = None;
        self.contract_edited();
        Ok(())
    }

    /// Convert to Freeform…: the question, over the window. It opens where
    /// the part cannot convert too, saying why there.
    fn convert_free(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.state.part.is_none() || d.state.assembly.is_some() {
            return Err(words::FREEFORM_WORKS_ON_A_PART_NOT.into());
        }
        if d.is_free() {
            return Err(words::THE_PART_IS_IN_FREEFORM_ALREADY.into());
        }
        if d.busy_for_convert() {
            return Err(FINISH_FIRST.into());
        }
        self.convert_question = Some(d.id);
        Ok(())
    }

    /// The question's answers: `{"answer": "convert"}` converts (refused,
    /// the question staying, where the part cannot), `"cancel"` closes it,
    /// and a refusal's `"configurations"` and `"roll_to_end"` close it and
    /// do what it asks.
    fn convert_answer(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let answer = args
            .get("answer")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let doc = self.convert_question.ok_or(cad_words::Text::from(
            words::CONVERT_TO_FREEFORM_IS_NOT_ASKING,
        ))?;
        match answer {
            "cancel" => {
                self.convert_question = None;
                Ok(())
            }
            "configurations" => {
                self.convert_question = None;
                self.run("dock.show", json!({ "panel": "configurations" }));
                Ok(())
            }
            "roll_to_end" => {
                self.convert_question = None;
                let end = self
                    .doc(doc)
                    .and_then(|d| d.state.part.as_ref())
                    .map_or(0, |p| p.features.len());
                self.run("feature.rollback_to", BarSlot::from(end).args());
                Ok(())
            }
            "convert" => {
                let d = self
                    .doc(doc)
                    .ok_or(cad_words::Text::from(words::THE_PART_IS_CLOSED))?;
                if let Some(why) = d.convert_refusal() {
                    return Err(why.why().into());
                }
                let shown = d.shown_for_collapse();
                self.convert_question = None;
                self.set_part_mode(doc, PartMode::Free, Some(shown));
                Ok(())
            }
            _ => Err(words::PART_CONVERT_ANSWER_TAKES_CONVERT_CANCEL.into()),
        }
    }

    /// Convert to Features: nothing to ask, nothing is lost; history starts
    /// again after the bodies, as they were.
    fn convert_features(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if !d.is_free() {
            return Err(words::THE_PART_IS_IN_FEATURES_MODE.into());
        }
        if d.busy_for_convert() {
            return Err(FINISH_FIRST.into());
        }
        let doc = d.id;
        self.set_part_mode(doc, PartMode::Features, None);
        Ok(())
    }

    /// The engine's `part.set_mode`, holding the app as a rebuild does (it
    /// replaces the model under the pointer); to Free, the features folded
    /// in first with the curves of `shown`. The status bar says what came
    /// of it.
    pub(crate) fn set_part_mode(
        &mut self,
        doc: DocId,
        mode: PartMode,
        shown: Option<Vec<ObjectName>>,
    ) {
        let free = mode == PartMode::Free;
        let task = Task::named(if free {
            words::CONVERTING_TO_FREEFORM.text()
        } else {
            words::CONVERTING_TO_FEATURES.text()
        });
        self.worker.submit_as(task, move |k| {
            match block(k.part_set_mode(doc, mode, free, shown.clone())) {
                Ok(tree) => KernelReply::TreeSaid {
                    doc,
                    tree,
                    said: if free {
                        words::CONVERTED_TO_FREEFORM_UNDO_BRINGS_THE.into()
                    } else {
                        words::CONVERTED_TO_FEATURES_HISTORY_STARTS_AFTER.into()
                    },
                },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: if free {
                        words::CONVERT_TO_FREEFORM
                    } else {
                        words::CONVERT_TO_FEATURES
                    }
                    .into(),
                    message: crate::app_state::human_text(&e),
                    leave_sketch: false,
                },
            }
        });
    }

    /// The Features panel's ⋯ clicked: its menu at `at`.
    pub fn open_features_more(&mut self, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        self.menu = Some(crate::menus::OpenMenu::new(
            at,
            crate::menus::features_more(d, self.settings.tree_follows_view),
        ));
    }

    /// The question takes the keyboard while it is up: Esc cancels, Enter
    /// converts; the rest waits, but the app's own chords (Quit).
    pub(crate) fn convert_question_key(&mut self, key: &str, chord: &str) -> Option<bool> {
        self.convert_question?;
        match key {
            "escape" => self.run("part.convert_answer", json!({ "answer": "cancel" })),
            "enter" => self.run("part.convert_answer", json!({ "answer": "convert" })),
            _ if chord.starts_with("cmd-") => return Some(false),
            _ => {}
        }
        Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::MenuEntry;
    use cad_protocol::methods::{configuration as pcfg, sketch as psk};
    use cad_protocol::sketch::{Geometry, SketchOp};

    /// The mock's sample part (Pad, from Sketch, which it took) and a
    /// sketch of two lines on the Top Plane beside it, which shows.
    fn part() -> AppState {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s.worker.submit(|k| {
            let info = block(k.doc_open(std::path::Path::new("/tmp/o9yq8-sample.vola"))).unwrap();
            let made = block(k.sketch_create(psk::CreateParams {
                doc: info.id,
                support: psk::SketchSupport::BasePlane {
                    plane: psk::BasePlane::Xy,
                },
                label: None,
            }))
            .unwrap();
            let line = |a: [f64; 2], b: [f64; 2]| SketchOp::AddGeometry {
                geometry: Geometry::Line { start: a, end: b },
                construction: false,
            };
            block(k.sketch_apply(psk::ApplyParams {
                doc: info.id,
                sketch: made.sketch,
                name: cad_words::StepName::plain("Lines"),
                ops: vec![
                    line([0.0, 0.0], [40.0, 0.0]),
                    line([40.0, 0.0], [40.0, 20.0]),
                ],
                scope: Default::default(),
            }))
            .unwrap();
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

    /// The More menu's Convert row (after New Folder and Scroll to Clicked
    /// Feature in Features mode).
    fn more(s: &AppState) -> crate::menus::MenuItem {
        crate::menus::features_more(s.active().unwrap(), s.settings.tree_follows_view)
            .into_iter()
            .find_map(|e| match e {
                MenuEntry::Item(i)
                    if i.command
                        .as_ref()
                        .is_some_and(|(c, _)| c.starts_with("part.convert")) =>
                {
                    Some(i)
                }
                _ => None,
            })
            .expect("the Convert row")
    }

    fn labels(s: &AppState) -> Vec<String> {
        crate::feature_tree::rows(s)
            .into_iter()
            .map(|r| r.label)
            .collect()
    }

    /// ⋯ › Convert to Freeform… asks, counting from the part; Esc closes it
    /// changing nothing; Enter converts, one undo step, the Features panel
    /// then the Bodies and the Curves with no bar, sketches not offered, the
    /// menu offering the way back; Undo brings the features back.
    #[test]
    fn convert_to_freeform_asks_then_converts_in_one_step() {
        let mut s = part();
        let before = labels(&s);
        let item = more(&s);
        assert_eq!(item.label, "Convert to Freeform…");
        assert!(item.enabled, "nothing under way");
        let (id, args) = item.command.unwrap();
        run(&mut s, id, args).unwrap();
        let doc = s.active().unwrap().id;
        assert_eq!(s.convert_question, Some(doc));
        let d = s.active().unwrap();
        assert_eq!(d.convert_refusal(), None);
        let n = d.convert_counts();
        assert_eq!(n.features, 1, "the Pad: {n:?}");
        assert_eq!(n.hidden_sketches, 1, "the sketch the Pad took: {n:?}");
        assert_eq!((n.shown_sketches, n.curves), (1, 2), "{n:?}");
        assert_eq!(n.bodies, d.state.part.as_ref().unwrap().bodies.len());
        // Esc: nothing changed
        assert_eq!(s.convert_question_key("escape", "escape"), Some(true));
        assert_eq!(s.convert_question, None);
        assert!(!s.active().unwrap().is_free());
        assert_eq!(labels(&s), before);
        // Enter converts
        run(&mut s, "part.convert_free", Value::Null).unwrap();
        assert_eq!(s.convert_question_key("enter", "enter"), Some(true));
        s.settle();
        assert_eq!(s.convert_question, None);
        let d = s.active().unwrap();
        assert!(d.is_free());
        assert_eq!(
            d.state.undo.first().map(String::as_str),
            Some("Convert to Freeform")
        );
        assert_eq!(
            s.status_text().as_ref().map(|(m, _)| m.as_str()),
            Some("Converted to Freeform. Use Undo to bring the features back.")
        );
        let rows = labels(&s);
        assert!(rows.contains(&"Solid Bodies".to_owned()), "{rows:?}");
        assert!(rows.contains(&"Curves".to_owned()), "{rows:?}");
        assert!(!rows.contains(&"Pad".to_owned()), "{rows:?}");
        // the bodies' folders open, each body under them
        let bodies = d.state.part.as_ref().unwrap().bodies.len();
        let under = crate::feature_tree::rows(&s)
            .iter()
            .filter(|r| r.body && r.depth == 2)
            .count();
        assert_eq!(under, bodies);
        // the Curves count what they hold: the two lines that showed
        let curves = crate::feature_tree::rows(&s)
            .into_iter()
            .find(|r| r.label == "Curves")
            .unwrap();
        assert_eq!(curves.badge.as_deref(), Some("2"));
        // nothing of a timeline offered, anywhere
        assert!(s.command_context().free_part);
        assert!(run(&mut s, "sketch.new", Value::Null).is_err());
        assert!(run(&mut s, "feature.rollback_to", json!({"count": 0})).is_err());
        // the Curves' row: no Edit Sketch, Rename or Delete (the sample
        // part has no planes to offer Sketch on)
        let held = s.active().unwrap().free_curves().cloned().unwrap();
        let menu = crate::menus::labels(&crate::menus::tree_row(s.active().unwrap(), &held));
        for no in ["Edit Sketch", "Edit Sketch Plane", "Rename", "Delete"] {
            assert!(!menu.iter().any(|l| l == no), "{no} in {menu:?}");
        }
        assert_eq!(more(&s).label, "Convert to Features");
        assert!(!s.panel_applies(crate::docks::PanelId::Configurations));
        // Undo: the features back, as they were
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert!(!s.active().unwrap().is_free());
        assert_eq!(labels(&s), before);
        assert_eq!(more(&s).label, "Convert to Freeform…");
    }

    /// Freeform's Features panel lists Solid Bodies and Surface Bodies in
    /// the Base's place, the Outliner's folders: each
    /// with its count and only with a body, after the reference geometry
    /// and before the Curves; a folder closes in both panels at once, and a
    /// body's row is the body's, renamed as the Outliner's.
    #[test]
    #[ignore = "draft: a selection is a step of Undo in Freeform, the engine's reply replacing the tree and this test's hand-made body; this changes at its hardening"]
    fn freeform_lists_solid_and_surface_bodies_as_the_outliner_does() {
        use crate::feature_tree::{SURFACE_BODIES, outliner_rows, rows};
        let mut s = part();
        run(&mut s, "part.convert_free", Value::Null).unwrap();
        run(&mut s, "part.convert_answer", json!({"answer": "convert"})).unwrap();
        let listed = labels(&s);
        assert!(!listed.contains(&"Bodies".to_owned()), "{listed:?}");
        assert!(
            !listed.contains(&"Surface Bodies".to_owned()),
            "no surface body, no folder: {listed:?}"
        );
        // a surface body beside the solid: its folder after the solids'
        {
            let part = s.active_mut().unwrap().state.part.as_mut().unwrap();
            let mut sheet = part.bodies[0].clone();
            sheet.kind = cad_core::document::BodyKind::Surface;
            (sheet.name, sheet.id, sheet.label) = ("Sheet".into(), "Sheet".into(), "Sheet".into());
            part.bodies.push(sheet);
        }
        let at = |s: &AppState, label: &str| {
            let listed = labels(s);
            listed
                .iter()
                .position(|l| l == label)
                .unwrap_or_else(|| panic!("{label} in {listed:?}"))
        };
        assert!(at(&s, "Solid Bodies") < at(&s, "Surface Bodies"));
        assert!(at(&s, "Surface Bodies") < at(&s, "Sheet"));
        assert!(at(&s, "Sheet") < at(&s, "Curves"));
        // the folders are the Outliner's, a level in
        let features: Vec<_> = rows(&s).into_iter().filter(|r| r.folder).collect();
        let outliner: Vec<_> = outliner_rows(&s).into_iter().filter(|r| r.folder).collect();
        assert_eq!(features.len(), 2);
        for (f, o) in features.iter().zip(&outliner) {
            assert_eq!(
                (&f.label, &f.badge, &f.object),
                (&o.label, &o.badge, &o.object)
            );
            assert_eq!(f.depth, o.depth + 1);
        }
        let sheet = rows(&s).into_iter().find(|r| r.label == "Sheet").unwrap();
        assert!(sheet.body && sheet.depth == 2 && sheet.icon == "surface");
        // closed from either panel, closed in both
        run(&mut s, "tree.toggle", json!({ "object": SURFACE_BODIES })).unwrap();
        assert!(!labels(&s).contains(&"Sheet".to_owned()));
        assert!(!outliner_rows(&s).iter().any(|r| r.label == "Sheet"));
        run(&mut s, "tree.toggle", json!({ "object": SURFACE_BODIES })).unwrap();
        // a click selects the body, two type its name as the Outliner's
        run(&mut s, "selection.body", json!({ "body": "Sheet" })).unwrap();
        assert!(
            rows(&s)
                .into_iter()
                .any(|r| r.label == "Sheet" && r.selected)
        );
        run(&mut s, "part.rename", json!({ "body": "Sheet" })).unwrap();
        let typing = s
            .active()
            .unwrap()
            .pane
            .typing
            .as_ref()
            .map(|e| e.target.clone());
        assert_eq!(
            typing,
            Some(crate::part_state::PartField::BodyName("Sheet".into()))
        );
    }

    /// In Freeform a tool's card and its keys stand clear of the Curves'
    /// side docks where they show, which step aside
    /// while a tool's card is up; in Features mode they
    /// stand where they always have.
    #[test]
    fn a_tools_card_and_keys_keep_clear_of_the_curves_docks() {
        use crate::feature_overlay::{card_left, keys_right};
        let mut s = part();
        assert_eq!((card_left(&s), keys_right(&s)), (14., 16.));
        run(&mut s, "part.convert_free", Value::Null).unwrap();
        run(&mut s, "part.convert_answer", json!({"answer": "convert"})).unwrap();
        assert!(s.active().unwrap().curves_docked());
        let dock = crate::sketch_docks::side_dock_room();
        assert!(card_left(&s) > dock, "{} past {dock}", card_left(&s));
        assert!(keys_right(&s) > dock, "{} past {dock}", keys_right(&s));
    }

    /// Back to Features asks nothing, one undo step; the Base then the
    /// Bodies' row, its bodies under it, with no Edit, Rename or Delete.
    #[test]
    fn convert_to_features_asks_nothing_and_the_bodies_row_has_no_edit() {
        let mut s = part();
        run(&mut s, "part.convert_free", Value::Null).unwrap();
        run(&mut s, "part.convert_answer", json!({"answer": "convert"})).unwrap();
        assert!(s.active().unwrap().is_free());
        let (id, args) = more(&s).command.unwrap();
        assert_eq!(id, "part.convert_features");
        run(&mut s, id, args).unwrap();
        assert_eq!(s.convert_question, None);
        let d = s.active().unwrap();
        assert!(!d.is_free());
        assert_eq!(
            d.state.undo.first().map(String::as_str),
            Some("Convert to Features")
        );
        let base = d.state.part.as_ref().unwrap().base.clone().unwrap();
        let first = crate::feature_tree::rows(&s)
            .into_iter()
            .find(|r| r.object.as_ref() == Some(&base))
            .unwrap();
        assert_eq!(first.label, "Bodies");
        assert!(first.badge.is_some(), "it counts its bodies");
        let menu = crate::menus::labels(&crate::menus::tree_row(s.active().unwrap(), &base));
        for no in ["Edit Feature", "Rename", "Delete"] {
            assert!(!menu.iter().any(|l| l == no), "{no} in {menu:?}");
        }
        // the timeline is back: sketches are offered again
        assert!(!s.command_context().free_part);
        assert!(s.command_context().document_open);
    }

    /// Each refusal reads in the question, Convert greyed saying why, with
    /// what to do: several configurations, the bar not at the end; Convert
    /// refused keeps the question; Roll to End closes it and rolls.
    #[test]
    fn the_question_says_why_it_cannot_convert_and_what_to_do() {
        let mut s = part();
        let doc = s.active().unwrap().id;
        run(&mut s, "feature.rollback_to", json!({"count": 0})).unwrap();
        run(&mut s, "part.convert_free", Value::Null).unwrap();
        let refusal = s.active().unwrap().convert_refusal().unwrap();
        assert!(
            matches!(refusal, ConvertRefusal::Bar(n) if n >= 1),
            "{refusal:?}"
        );
        assert_eq!(refusal.why(), "Move the rollback bar to the end first");
        assert_eq!(
            run(&mut s, "part.convert_answer", json!({"answer": "convert"})),
            Err(cad_words::Text::verbatim(
                "Move the rollback bar to the end first"
            ))
        );
        assert_eq!(s.convert_question, Some(doc), "the question stays");
        assert_eq!(refusal.action(), ("Roll to End", "roll_to_end"));
        run(
            &mut s,
            "part.convert_answer",
            json!({"answer": "roll_to_end"}),
        )
        .unwrap();
        assert_eq!(s.convert_question, None);
        assert_eq!(
            s.active().unwrap().convert_refusal(),
            None,
            "the bar at the end"
        );
        // two configurations
        s.worker.submit(move |k| {
            let tree = block(k.configuration_add(pcfg::AddParams {
                doc,
                name: "Other".into(),
            }))
            .unwrap();
            KernelReply::Tree { doc, tree }
        });
        s.settle();
        run(&mut s, "part.convert_free", Value::Null).unwrap();
        let refusal = s.active().unwrap().convert_refusal().unwrap();
        assert_eq!(refusal, ConvertRefusal::Configurations(2));
        assert_eq!(
            refusal.sentence(),
            "This part has 2 configurations. Delete all but one to use Freeform."
        );
        run(&mut s, "part.convert_answer", json!({"answer": "cancel"})).unwrap();
        assert!(!s.active().unwrap().is_free());
    }

    /// What shows is the app's: a sketch hidden here brings nothing, one a
    /// feature took and shown here brings its curves (`shown`).
    #[test]
    fn what_shows_here_is_what_the_engine_is_told() {
        let mut s = part();
        let d = s.active().unwrap();
        let sketches: Vec<ObjectName> = d.sketches_but_curves().into_iter().cloned().collect();
        let shown = d.shown_for_collapse();
        assert_eq!(shown.len(), 1, "the loose sketch: {shown:?}");
        let loose = shown[0].clone();
        let taken = sketches.into_iter().find(|n| *n != loose).unwrap();
        let d = s.active_mut().unwrap();
        d.set_visible(std::slice::from_ref(&loose), false);
        d.set_visible(std::slice::from_ref(&taken), true);
        assert_eq!(s.active().unwrap().shown_for_collapse(), [taken]);
        assert_eq!(s.active().unwrap().convert_counts().hidden_sketches, 1);
    }

    /// While a sketch is open the menu greys Convert to Freeform… saying to
    /// finish first.
    #[test]
    fn convert_waits_for_what_is_under_way() {
        let mut s = part();
        let sketch = s.active().unwrap().shown_for_collapse().remove(0);
        run(&mut s, "sketch.edit", json!({"sketch": sketch.to_string()})).unwrap();
        let item = more(&s);
        assert!(!item.enabled);
        assert_eq!(item.note.as_deref(), Some(FINISH_FIRST.text()));
        assert!(run(&mut s, "part.convert_free", Value::Null).is_err());
        assert_eq!(s.convert_question, None);
    }

    /// One keymap in both modes: a key means the same command in Features
    /// mode and in Freeform, the model's own first (L Loft, never the
    /// sketch's Line), and a curve tool's key its sketch command on the
    /// Curves (Shift L Line, C Spline); "." is Isolate in both.
    #[test]
    fn one_keymap_in_both_modes_and_the_curves() {
        // the selection filter's numbers and the change of kind's, in both
        // modes now
        let keys = [
            "l", "t", "o", "k", "j", "v", "shift-v", "m", "g", "shift-l", "c", ".", "alt-h", "1",
            "2", "3", "4", "5", "6", "shift-1", "shift-6", "alt-1", "alt-2", "alt-3", "alt-4",
        ];
        let mut s = part();
        let features: Vec<Option<String>> = keys.iter().map(|k| s.key_command(k)).collect();
        run(&mut s, "part.convert_free", Value::Null).unwrap();
        run(&mut s, "part.convert_answer", json!({"answer": "convert"})).unwrap();
        let free: Vec<Option<String>> = keys.iter().map(|k| s.key_command(k)).collect();
        assert_eq!(features, free, "{keys:?}");
        let of = |k: &str| free[keys.iter().position(|x| *x == k).unwrap()].as_deref();
        assert_ne!(of("l"), Some("sketch.line"), "the model's L first");
        assert_eq!(of("shift-l"), Some("sketch.line"));
        assert_eq!(of("c"), Some("sketch.spline"));
        assert_eq!(of("."), Some("selection.isolate"));
        assert_eq!(of("g"), Some("transform.move"));
        assert_eq!(of("alt-h"), Some("selection.show_all"));
        assert_eq!(of("2"), Some("selection.edges_only"));
        assert_eq!(of("shift-6"), Some("selection.toggle_groups"));
        assert_eq!(of("alt-1"), Some("selection.to_points"));
        assert_eq!(of("alt-3"), Some("selection.to_faces"));
    }

    /// A tool is kept with ↵ or a right-click before the next starts, in
    /// Freeform as in Features mode: a
    /// start while one runs is refused with FINISH_FIRST, the running tool
    /// untouched; Space starts the last tool again once it is done.
    #[test]
    #[ignore = "draft: a start finishes what is armed; this changes at its hardening"]
    fn a_start_waits_for_the_tool_running_in_both_modes() {
        for free in [false, true] {
            let mut s = part();
            if free {
                run(&mut s, "part.convert_free", Value::Null).unwrap();
                run(&mut s, "part.convert_answer", json!({"answer": "convert"})).unwrap();
            }
            // the tools open as on an engine that builds them, waiting
            s.kernel_solids = true;
            run(&mut s, "selection.clear", Value::Null).unwrap();
            assert_eq!(
                run(&mut s, "tool.repeat", Value::Null),
                Err(cad_words::Text::verbatim(
                    "No tool has been used in this part yet"
                ))
            );
            run(&mut s, "transform.move", Value::Null).unwrap();
            let kind = |s: &AppState| s.active().unwrap().feature_tool.as_ref().map(|t| t.kind);
            let moving = kind(&s);
            assert!(moving.is_some(), "Move opens (free: {free})");
            for start in ["transform.rotate", "feature.offset_surface", "tool.repeat"] {
                assert_eq!(
                    run(&mut s, start, Value::Null),
                    Err(FINISH_FIRST.into()),
                    "{start} (free: {free})"
                );
            }
            assert_eq!(kind(&s), moving, "the running tool untouched");
            run(&mut s, "feature.cancel", Value::Null).unwrap();
            assert_eq!(kind(&s), None);
            run(&mut s, "tool.repeat", Value::Null).unwrap();
            assert_eq!(kind(&s), moving, "Space: Move again (free: {free})");
        }
    }
}
