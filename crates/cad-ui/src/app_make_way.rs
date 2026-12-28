//! A start finishes what is armed, then starts (tool switching everywhere). A tool or a
//! feature chosen while a feature tool runs, a sketch is open, New Sketch waits for a
//! plane, or something is armed on Freeform's Curves is OK on what is armed, then the
//! switch; Exit Sketch keeps what the sketch's tool was drawing. Both were refused or
//! dropped: a start said FINISH_FIRST and Exit threw a spline half drawn away.
//!
//! What finishing asks of the engine (a feature kept, a sketch closed, a
//! curve's step) comes back before what was chosen runs, so the next tool
//! starts on the part as it now is: the choice waits as
//! [`PendingStart`], run from `tick` once nothing of what finished is out,
//! and dropped by anything else the user does meanwhile. A child module of
//! `app_state` (declared there). GPUI-free.

use super::*;
use crate::feature_edit::MakeWay;

/// How many times a waiting choice is asked again, a layer finishing each
/// time (a sketch's curve kept, then the sketch closed), before it is let
/// go: a finish that makes no headway never asks for ever.
const TRIES: u8 = 4;

/// How long a waiting choice waits for what a tool kept in Freeform to be
/// selected (`select_made`, the next tool's input) before it goes on.
const MADE_WAIT: Duration = Duration::from_secs(3);

/// What Exit Sketch did (`AppState::close_sketch_as`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// The sketch closes: its reply is to come.
    Closing,
    /// What its tool was drawing went to the engine first: Exit is asked
    /// again once that is in.
    Waits,
    /// It stays open: Exit stopped once for what it found wrong with the
    /// profile (marked and said), or there was no sketch.
    Stopped,
}

/// What finishing what is open did (`AppState::finish_what_is_open`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finishing {
    /// It is done, or its replies are to come.
    Going,
    /// It stays open: Exit Sketch stopped once for what it found wrong with
    /// the profile.
    Stopped,
}

/// A choice waiting for what was armed to finish ([`AppState::make_way_for`]).
#[derive(Clone, Debug)]
pub struct PendingStart {
    doc: DocId,
    window: crate::windows::WinId,
    id: String,
    args: Value,
    tries: u8,
    since: Instant,
    /// Asked again now (`run_pending_start`): a choice still running once
    /// that returns started or was refused, and is done.
    running: bool,
}

impl AppState {
    /// `id` waits for what is open (`start_waits`): what is open finishes
    /// as OK finishes it, then `id` runs, now or once that is back. A tool
    /// that cannot be kept stays, saying why, and `id` does not run.
    pub(crate) fn make_way_for(&mut self, id: &str, args: &Value) -> Result<(), cad_words::Text> {
        // a double-click's edit is no choice of a tool: refused, as it was,
        // the picks it may have slipped from kept
        // (beside one only looked at, there is nothing to keep: it opens in
        // its place)
        if args.get("implicit").and_then(Value::as_bool) == Some(true) && !self.viewing() {
            return Err(FINISH_FIRST.into());
        }
        // one that would not run once that is kept (Edit Feature with
        // nothing to edit) keeps nothing either
        if !self.start_would_run(id) {
            let title = self.commands.get(id).map_or(id, |s| s.title());
            return Err(cad_words::app::not_available(title));
        }
        let Some(d) = self.active() else {
            return Err(FINISH_FIRST.into());
        };
        // the tool running asked for again carries on (its button is lit),
        // as a drawing's does
        if d.feature_tool.is_some() && d.tool_opened_by.as_deref() == Some(id) {
            return Ok(());
        }
        match self.finish_what_is_open()? {
            Finishing::Stopped => Ok(()),
            Finishing::Going => self.start_when_settled(id, args),
        }
    }

    /// What is open in the part showing finishes, as OK finishes it: a tool
    /// that cannot be kept stays, saying why.
    pub(crate) fn finish_what_is_open(&mut self) -> Result<Finishing, cad_words::Text> {
        let Some(d) = self.active() else {
            return Err(FINISH_FIRST.into());
        };
        if d.feature_tool.is_some() {
            let way = self
                .active_mut()
                .and_then(|d| d.feature_tool.as_mut())
                .map(FeatureTool::make_way);
            match way {
                Some(MakeWay::Kept) => self.finish_feature(),
                Some(MakeWay::Dropped) => {
                    // an Import reading: the engine stops at once
                    self.import_stop_if_loading();
                    self.finish_feature();
                }
                // kept once its build comes back (`accept_after_build`)
                Some(MakeWay::Building) => self.flush_feature(),
                Some(MakeWay::Stays) | None => {
                    self.flush_feature();
                    let why = self
                        .active()
                        .and_then(|d| d.feature_tool.as_ref())
                        .and_then(|t| t.ok_refused().or(t.error.as_ref()))
                        .cloned();
                    return Err(why.unwrap_or_else(|| FINISH_FIRST.into()));
                }
            }
            return Ok(Finishing::Going);
        }
        match d.mode {
            // the sketch accepted as Exit Sketch accepts it, what its tool
            // was drawing kept first (`close_sketch`)
            Mode::Sketch(_) => match self.close_sketch_as(true)? {
                // stopped once for what it found wrong with the profile,
                // marked and said: nothing starts
                Exit::Stopped => Ok(Finishing::Stopped),
                Exit::Closing | Exit::Waits => Ok(Finishing::Going),
            },
            // New Sketch waiting for a plane makes way at once
            Mode::Picking { .. } => {
                if let Some(d) = self.active_mut() {
                    d.mode = Mode::Model;
                    d.plane_refused = false;
                    d.plane_why = None;
                }
                Ok(Finishing::Going)
            }
            Mode::Model => {
                // Freeform's Curves: what is armed on them is kept as ↵
                // keeps it; their Move or Fit is kept as its OK keeps it
                if self.active().is_some_and(|d| d.curves_move.is_some()) {
                    self.run("curves.transform_accept", Value::Null);
                } else if self.active().is_some_and(|d| d.curves_fit.is_some()) {
                    self.run("curves.fit_accept", Value::Null);
                } else if let Some(waits) = self.ref_image_tool().map(|t| t.ok_waits().is_some()) {
                    // a reference image is kept as its OK keeps it; one
                    // still waiting for its plane or picture has nothing to
                    // keep
                    if waits {
                        self.ref_image_drop();
                    } else {
                        self.run("ref_image.accept", Value::Null);
                    }
                } else if self.section_tool_running() {
                    // the Section tool is kept as its OK keeps it; one with
                    // nothing to cut at closes as Cancel closes it
                    if self.section_ok_waits().is_some() {
                        let _ = self.section_cancel();
                    } else {
                        self.run("evaluate.section_accept", Value::Null);
                    }
                } else if let Some(e) = self
                    .active_mut()
                    .filter(|d| d.curves_live())
                    .and_then(|d| d.editor.as_mut())
                {
                    e.leave_all();
                    self.after_sketch_input();
                }
                Ok(Finishing::Going)
            }
        }
    }

    /// Whether `id`, a start waiting for what is open (`start_waits`),
    /// would run once that is kept: its `When` read with nothing open, a
    /// sketch kept being selected. Its key and button pass
    /// only then, and nothing is kept for one that would not.
    pub(crate) fn start_would_run(&self, id: &str) -> bool {
        let Some(spec) = self.commands.get(id) else {
            return false;
        };
        let mut ctx = self.command_context();
        // as it will be selected: a sketch kept is, a feature kept in
        // Features mode leaves nothing (`finish_feature`)
        if let Some(d) = self.active() {
            if matches!(d.mode, Mode::Sketch(_)) {
                ctx.selection_count = 1;
            } else if d.feature_tool.is_some() && !d.is_free() {
                ctx.selection_count = 0;
            }
        }
        ctx.sketch_active = false;
        ctx.feature_tool = false;
        ctx.transform_tool = false;
        ctx.mate_tool = false;
        spec.when.holds(&ctx) && self.engine_builds(id)
    }

    /// `id` runs now if nothing it waits for is still out, else once that
    /// is back (`run_pending_start`).
    fn start_when_settled(&mut self, id: &str, args: &Value) -> Result<(), cad_words::Text> {
        let tries = self
            .pending_start
            .take()
            .filter(|p| p.id == id)
            .map_or(0, |p| p.tries);
        let Some(doc) = self.active().map(|d| d.id) else {
            return Ok(());
        };
        self.pending_start = Some(PendingStart {
            doc,
            window: self.windows.current(),
            id: id.to_owned(),
            args: args.clone(),
            tries,
            since: Instant::now(),
            running: false,
        });
        self.run_pending_start();
        Ok(())
    }

    /// What Exit Sketch (`id`) or a start waits for, set where it found
    /// something to wait for; `run_pending_start` asks it again.
    pub(crate) fn wait_then(&mut self, id: &str, args: Value) {
        let Some(doc) = self.active().map(|d| d.id) else {
            return;
        };
        self.pending_start = Some(PendingStart {
            doc,
            window: self.windows.current(),
            id: id.to_owned(),
            args,
            tries: 0,
            since: Instant::now(),
            running: false,
        });
    }

    /// A choice waiting since another command: the user went on to
    /// something else, so it goes (a view's command, the harness's
    /// captures and what only hovers do not count).
    pub(super) fn drop_pending_start(&mut self, id: &str) {
        let Some(p) = &self.pending_start else { return };
        if p.id == id {
            return;
        }
        let keeps = self.commands.get(id).is_some_and(|s| {
            matches!(
                s.category,
                cad_commands::Category::View | cad_commands::Category::Debug
            )
        });
        if !keeps {
            self.pending_start = None;
        }
    }

    /// The waiting choice runs once what it waits for is back: its part
    /// held by nothing, no feature tool building, the sketch at work with
    /// nothing out, no sketch closing, no curve's step open, what a tool
    /// kept in Freeform selected. Gone with its part or its window. `true`
    /// when it ran.
    pub(crate) fn run_pending_start(&mut self) -> bool {
        let Some(p) = self.pending_start.clone() else {
            return false;
        };
        if self.windows.get(p.window).is_none() || self.doc(p.doc).is_none() {
            self.pending_start = None;
            return false;
        }
        let home = self.windows.current();
        self.enter_window(p.window);
        let ready = self.pending_ready(&p);
        match ready {
            Some(true) if p.tries < TRIES => {
                if let Some(n) = self.pending_start.as_mut() {
                    n.tries += 1;
                    n.running = true;
                }
                self.run(&p.id, p.args.clone());
                // started, or refused saying why: done; finishing another
                // layer first set it waiting again (`start_when_settled`)
                if self.pending_start.as_ref().is_some_and(|n| n.running) {
                    self.pending_start = None;
                }
            }
            Some(false) => {}
            _ => self.pending_start = None,
        }
        self.enter_window(home);
        ready == Some(true)
    }

    /// Whether `p` may run now (`Some(true)`), waits (`Some(false)`), or
    /// waits for nothing that will come (`None`: what was armed stayed,
    /// its panel saying why; another tab shows).
    fn pending_ready(&self, p: &PendingStart) -> Option<bool> {
        let d = self.active()?;
        if d.id != p.doc {
            return None;
        }
        if self.held_task().is_some() {
            return Some(false);
        }
        if let Some(t) = &d.feature_tool {
            // kept once its build is back; one that stays (its build
            // failed) holds the choice no longer
            return t.accept_after_build.then_some(false);
        }
        if d.editor.as_ref().is_some_and(Editor::busy) || d.curves_gesture.is_some() {
            return Some(false);
        }
        if d.session().is_some_and(|s| s.closing) {
            return Some(false);
        }
        if d.select_made.is_some() && p.since.elapsed() < MADE_WAIT {
            return Some(false);
        }
        Some(true)
    }

    /// The open sketch's editor puts down what is armed, keeping what it
    /// can as OK does (Exit Sketch); `true` when that went
    /// to the engine and the exit waits for its reply, so the check of the
    /// profile on exit sees the curve it kept.
    pub(crate) fn sketch_makes_way(&mut self) -> bool {
        let Some(e) = self
            .active_mut()
            .filter(|d| matches!(d.mode, Mode::Sketch(_)))
            .and_then(|d| d.editor.as_mut())
        else {
            return false;
        };
        if e.leave_all() {
            self.after_sketch_input();
        }
        self.active()
            .and_then(|d| d.editor.as_ref())
            .is_some_and(Editor::busy)
    }
}
