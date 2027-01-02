//! A long kernel task holds the app, quietly.
//!
//! A Mirror on a large imported part ran for about a minute with nothing
//! on screen, so it looked as if nothing had happened. Every kernel job
//! goes out through one queue (`app_state::KernelWorker`, where requests
//! go out and replies come back), each with the [`Task`] it is part of.
//! Once a job the app waits on has waited [`SHOW_AFTER`], the app is held:
//! a pill at the bottom of the view names the task, and what would change
//! the part (the tree, the command bar, picks in the view, the keys) is
//! drawn faint and waits until no such job is left. A click on it answers
//! at once: the pill pulses and the status bar says what it waits for. The
//! camera stays live, its commands pass ([`passes`]), and so do Quit and
//! the window itself.
//!
//! The card in the middle of the view, over a window dimmed whole, was too
//! intrusive. Jobs whose result shows where it was asked (a tool's
//! preview, a sketch's solve, a save) run unheld (`Task::Background`) and
//! say so in their own place; only what replaces the model under the
//! pointer holds.
//!
//! Opening a big part left the page it was opened from showing for
//! seconds, with only the pill. Opening a part, an assembly or a drawing
//! holds nothing now: its tab shows at once with the Loading card in it,
//! Stop on the card, and only that tab waits (`AppState::part_opening`,
//! `drawing_opening`, [`waits_for_rebuild`], [`waits_for_drawing_read`]).
//!
//! A kernel that dies lets go at once: recovery starts a new one, whose
//! queue is empty. One that never answers would hold the app for good, so
//! after [`STOP_AFTER`] the pill offers Stop (`task.stop`), which restarts
//! the engine; the parts open again from their autosaves (`recovery`). A
//! script's change is taken back instead, the engine running on
//! (`AppState::script_stop`); Stop again restarts it.
//! Where that loses work, Stop asks first in the pill's place, saying
//! what is lost (`recovery::StopQuestion`).
//!
//! No GPUI here: the window draws the hold and keeps the pointer off the
//! part (`shell`, `viewport`), and keys go through `AppState::held_key`.

use cad_commands::{Category, CommandSpec};
use cad_words::ui::busy as words;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How long a job the app waits on runs before the app is held. Builds on
/// an ordinary part take a tenth of a second or two and never show it; a
/// task past half a second shows it before anyone wonders whether the
/// click took (about a second, Nielsen's limit for keeping the flow).
pub const SHOW_AFTER: Duration = Duration::from_millis(500);

/// How long the app is held before the hold offers Stop: long enough that
/// a big part's ordinary build finishes first, short enough that a kernel
/// that hangs does not leave anyone staring at a spinner for minutes. A
/// mate's solve past it offers Stop in its panel too; a part tool's build
/// sooner ([`BUILD_STOP_AFTER`]).
pub const STOP_AFTER: Duration = Duration::from_secs(10);

/// How long a part tool's build runs before its panel offers Stop: as soon
/// as it says for how long, since Stop there ends that build alone, the
/// engine running on and the tool still open.
pub const BUILD_STOP_AFTER: Duration = TIME_AFTER;

/// How long something runs before it says for how long: under it a time
/// would only flicker past.
pub const TIME_AFTER: Duration = Duration::from_secs(3);

/// What a wait shows of its time, `ran` in: whole seconds once it has run
/// [`TIME_AFTER`], and whether Stop is offered ([`STOP_AFTER`]).
pub fn clock(ran: Duration) -> (Option<u64>, bool) {
    let secs = (ran >= TIME_AFTER).then(|| ran.as_secs());
    (secs, ran >= STOP_AFTER)
}

/// A wait's time as it reads: "12 s".
pub fn seconds(secs: u64) -> String {
    format!("{secs} s")
}

/// The name of a job no task was named for.
pub const WORKING: cad_words::Msg = words::WORKING;

/// What a kernel job is part of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Task {
    /// Something the app waits on, by its name while it holds the app
    /// ("Building Mirror"): a build, a rebuild, Undo, a STEP file's import.
    /// Opening a file is not one: its own tab waits.
    Waited(String),
    /// A save: nobody waits on it, the status bar and the
    /// tab of what it saves (`None`: a copy) saying it runs, but Quit
    /// waits for it, so the engine is never stopped halfway through a
    /// file. Jobs run in order, so what it writes is the document as it
    /// was when saved, whatever comes next.
    Saving(Option<crate::files::Target>),
    /// Something nobody waits on (an autosave, a drawing's projection, an
    /// extension's question, a step of a drag, a tool's preview): it
    /// never holds the app.
    Background,
}

impl Task {
    pub fn named(name: impl Into<String>) -> Self {
        Task::Waited(name.into())
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            Task::Waited(name) => Some(name),
            Task::Saving(_) | Task::Background => None,
        }
    }
}

/// How the harness poses the hold to capture it (`hold_busy`): shown at
/// once, its spinner still, with Stop offered or not, its clock at a
/// fixed time ([`Pose::ran`]) so captures do not change from run to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pose {
    Held,
    Stop,
}

impl Pose {
    /// How long the posed hold reads as having run: its time showing,
    /// Stop offered or not.
    pub fn ran(self) -> Duration {
        match self {
            Pose::Held => Duration::from_secs(4),
            Pose::Stop => Duration::from_secs(12),
        }
    }
}

/// The kernel's queue as the hold sees it.
#[derive(Debug, Default)]
pub struct Busy {
    /// The jobs not answered yet, oldest first (the worker runs them in
    /// order): what each is part of, and when it was queued.
    jobs: VecDeque<(Task, Instant)>,
    /// Since when the app has been held.
    since: Option<Instant>,
    /// Stop is offered.
    stop: bool,
    /// The seconds the pill shows, once it shows any.
    secs: Option<u64>,
    pose: Option<Pose>,
}

impl Busy {
    /// A job went out.
    pub fn queued(&mut self, task: Task, now: Instant) {
        self.jobs.push_back((task, now));
    }

    /// The oldest job was answered: the task it was part of, which what
    /// its reply sends next continues.
    pub fn answered(&mut self) -> Option<Task> {
        self.jobs.pop_front().map(|(task, _)| task)
    }

    /// Whether any job is not answered yet.
    pub fn pending(&self) -> bool {
        !self.jobs.is_empty()
    }

    /// The last job queued that the app waits on, still out: a job queued
    /// without a task of its own after it is part of it.
    pub fn last_waited(&self) -> Option<Task> {
        self.jobs
            .iter()
            .rev()
            .find(|(task, _)| task.name().is_some())
            .map(|(task, _)| task.clone())
    }

    /// When the oldest job the app waits on, still out, was asked: what a
    /// rebuild it holds for is timed from.
    pub fn waited_since(&self) -> Option<Instant> {
        self.jobs
            .iter()
            .find(|(task, _)| task.name().is_some())
            .map(|(_, queued)| *queued)
    }

    /// Whether a save is out: of `target`, or of anything (`None`).
    pub fn saving(&self, target: Option<crate::files::Target>) -> bool {
        self.jobs.iter().any(|(task, _)| match task {
            Task::Saving(of) => target.is_none() || *of == target,
            _ => false,
        })
    }

    /// Holds the app or lets it go, as the queue stands at `now`; whether
    /// what shows changed (held or not, Stop offered or not, the pill's
    /// seconds). Once held, the app stays held while any job it waits on
    /// is left, so a task's next step (the model's meshes after its build)
    /// does not flicker.
    pub fn update(&mut self, now: Instant) -> bool {
        let before = (self.since.is_some(), self.stop, self.secs);
        match self.jobs.iter().find(|(task, _)| task.name().is_some()) {
            None => {
                self.since = None;
                self.stop = false;
                self.secs = None;
            }
            Some((_, queued)) => {
                if self.since.is_none()
                    && (self.pose.is_some() || now.saturating_duration_since(*queued) >= SHOW_AFTER)
                {
                    self.since = Some(now);
                }
                self.stop = match self.pose {
                    Some(pose) => pose == Pose::Stop,
                    None => self
                        .since
                        .is_some_and(|since| now.saturating_duration_since(since) >= STOP_AFTER),
                };
                // how long the user has waited: since the job was asked
                let ran = match self.pose {
                    Some(pose) => pose.ran(),
                    None => now.saturating_duration_since(*queued),
                };
                self.secs = self.since.and_then(|_| clock(ran).0);
            }
        }
        before != (self.since.is_some(), self.stop, self.secs)
    }

    /// The task holding the app, by name: the oldest the app waits on.
    pub fn held(&self) -> Option<&str> {
        self.since?;
        self.jobs.iter().find_map(|(task, _)| task.name())
    }

    /// The hold offers Stop: it has held the app for [`STOP_AFTER`].
    pub fn stop_offered(&self) -> bool {
        self.held().is_some() && self.stop
    }

    /// The seconds the hold's pill shows: none before [`TIME_AFTER`].
    pub fn held_secs(&self) -> Option<u64> {
        self.held().and(self.secs)
    }

    /// The spinner holds still (the harness's capture).
    pub fn still(&self) -> bool {
        self.pose.is_some()
    }

    /// The harness's pose, or none to let the clock decide again.
    pub fn pose(&mut self, pose: Option<Pose>) {
        self.pose = pose;
    }
}

/// What still runs while the app is held: Quit (and its question, and the
/// app menu holding it), Stop,
/// the camera (it turns the view, not the part), going to
/// another tab or window or opening one ([`goes_elsewhere`]), and the
/// debug commands scripts drive the app with. Everything else is the
/// part's, and waits.
pub fn passes(spec: &CommandSpec) -> bool {
    matches!(
        spec.id.0,
        "file.quit"
            | "window.app_menu"
            | "app.check_updates"
            | "app.update"
            | "app.update_ui"
            | "app.whats_new"
            | "task.stop"
            | "view.fit"
            | "view.fit_selection"
            | "view.isometric"
            | "view.front"
            | "view.back"
            | "view.left"
            | "view.right"
            | "view.top"
            | "view.bottom"
            | "view.normal_to"
            | "view.toggle_perspective"
            | "view.toggle_shadows"
            | "view.toggle_occlusion"
    ) || goes_elsewhere(spec)
        || spec.category == Category::Debug
}

/// What leaves the part held for another tab or window, or opens one: each
/// part builds in an engine of its own, so a long build keeps nobody from
/// the others. None of these changes the part
/// held, and the tab gone to has its own engine's hold, if any.
fn goes_elsewhere(spec: &CommandSpec) -> bool {
    matches!(
        spec.id.0,
        "window.show_tab"
            | "window.next_tab"
            | "window.previous_tab"
            | "window.end_tab_cycle"
            | "window.start_page"
            | "window.move_tab"
            | "window.new_window"
            | "window.focus"
            | "file.new"
            | "file.new_assembly"
            | "file.new_algo"
            | "file.open"
            | "file.open_recent"
    )
}

/// What waits while the part showing rebuilds as it opened: what would change it, select in it, save or export it.
/// Everything else (the camera, tabs, other files, windows, Settings,
/// the PDM, closing it) runs.
pub fn waits_for_rebuild(spec: &CommandSpec) -> bool {
    if passes(spec) {
        return false;
    }
    match spec.category {
        Category::Edit
        | Category::Selection
        | Category::Sketch
        | Category::Constraint
        | Category::Feature
        | Category::Assembly
        | Category::Annotate
        | Category::Extension => true,
        Category::File => {
            spec.id.0.starts_with("file.save")
                || spec.id.0.starts_with("file.export")
                || spec.id.0 == "file.make_drawing"
        }
        _ => false,
    }
}

/// What waits while the drawing showing is still being read: what [`waits_for_rebuild`] holds back in a part, and
/// whatever acts on the drawing (its sheets, views, sketches and
/// annotations, the clipboard, printing). Closing it, the other tabs, other
/// files, Settings and the PDM run.
pub fn waits_for_drawing_read(spec: &CommandSpec) -> bool {
    use cad_commands::When;
    if passes(spec) {
        return false;
    }
    waits_for_rebuild(spec)
        || spec.category == Category::Drawing
        || matches!(
            spec.when,
            When::DrawingActive
                | When::DrawingSelection
                | When::DrawingNotTemplate
                | When::TemplateActive
                | When::SketchOrDrawing
                | When::SketchTool
                | When::CurveRelation
                | When::Clipboard
                | When::Cuttable
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_quick_task_never_holds_the_app() {
        let t0 = Instant::now();
        let mut b = Busy::default();
        b.queued(Task::named("Building Fillet"), t0);
        assert!(!b.update(t0 + ms(120)));
        assert_eq!(b.held(), None, "under half a second: nothing shows");
        assert_eq!(b.answered(), Some(Task::named("Building Fillet")));
        assert!(!b.update(t0 + ms(800)));
        assert_eq!(b.held(), None);
    }

    #[test]
    fn a_long_task_holds_the_app_until_it_is_answered() {
        let t0 = Instant::now();
        let mut b = Busy::default();
        b.queued(Task::named("Building Mirror"), t0);
        assert!(!b.update(t0 + ms(499)));
        assert!(b.update(t0 + SHOW_AFTER), "shown after the delay");
        assert_eq!(b.held(), Some("Building Mirror"));
        assert!(!b.stop_offered());
        // its next step continues it: no flicker between the two
        let task = b.answered().unwrap();
        b.queued(task, t0 + ms(900));
        assert!(!b.update(t0 + ms(901)));
        assert_eq!(b.held(), Some("Building Mirror"));
        b.answered();
        assert!(b.update(t0 + ms(950)), "let go when nothing is left");
        assert_eq!(b.held(), None);
    }

    #[test]
    fn background_jobs_never_hold_the_app() {
        let t0 = Instant::now();
        let mut b = Busy::default();
        b.queued(Task::Background, t0);
        assert!(!b.update(t0 + Duration::from_secs(30)));
        assert_eq!(b.held(), None, "an autosave alone holds nothing");
        // what the user asked for waits behind it, and holds the app once
        // it has waited long enough
        b.queued(Task::named("Rebuilding"), t0 + Duration::from_secs(30));
        assert!(b.update(t0 + Duration::from_secs(31)));
        assert_eq!(b.held(), Some("Rebuilding"));
        b.answered();
        assert_eq!(b.held(), Some("Rebuilding"));
        b.answered();
        assert!(b.update(t0 + Duration::from_secs(32)));
        assert_eq!(b.held(), None);
    }

    #[test]
    fn a_save_holds_nothing_but_is_known_to_run() {
        let t0 = Instant::now();
        let part = crate::files::Target::Part(cad_core::ids::DocId(1));
        let mut b = Busy::default();
        b.queued(Task::Saving(Some(part)), t0);
        assert!(!b.update(t0 + Duration::from_secs(20)));
        assert_eq!(b.held(), None, "a save never holds the app");
        assert!(b.saving(None) && b.saving(Some(part)));
        let other = crate::files::Target::Part(cad_core::ids::DocId(2));
        assert!(!b.saving(Some(other)));
        b.answered();
        assert!(!b.saving(None));
    }

    #[test]
    fn stop_is_offered_when_the_hold_has_lasted() {
        let t0 = Instant::now();
        let mut b = Busy::default();
        b.queued(Task::named("Building Mirror"), t0);
        b.update(t0 + SHOW_AFTER);
        // its seconds tick on meanwhile
        b.update(t0 + SHOW_AFTER + STOP_AFTER - ms(500));
        assert!(!b.update(t0 + SHOW_AFTER + STOP_AFTER - ms(1)));
        assert!(!b.stop_offered());
        assert!(b.update(t0 + SHOW_AFTER + STOP_AFTER), "Stop shows");
        assert!(b.stop_offered());
        b.answered();
        b.update(t0 + Duration::from_secs(60));
        assert!(!b.stop_offered() && b.held().is_none());
    }

    #[test]
    fn the_pill_says_how_long_from_three_seconds() {
        let t0 = Instant::now();
        let mut b = Busy::default();
        b.queued(Task::named("Rebuilding"), t0);
        b.update(t0 + SHOW_AFTER);
        assert_eq!(b.held_secs(), None, "no time yet");
        assert!(!b.update(t0 + ms(2999)));
        assert!(b.update(t0 + TIME_AFTER), "the time shows");
        assert_eq!(b.held_secs(), Some(3));
        assert!(!b.update(t0 + ms(3500)), "the same second: nothing to draw");
        assert!(b.update(t0 + ms(4000)));
        assert_eq!(b.held_secs(), Some(4));
        b.answered();
        assert!(b.update(t0 + ms(4100)));
        assert_eq!(b.held_secs(), None);
    }

    #[test]
    fn a_clock_shows_its_time_then_stop() {
        assert_eq!(clock(ms(2900)), (None, false));
        assert_eq!(clock(ms(3100)), (Some(3), false));
        assert_eq!(clock(STOP_AFTER), (Some(10), true));
        assert_eq!(seconds(12), "12 s");
    }

    #[test]
    fn the_harness_poses_the_hold_at_once_and_still() {
        let t0 = Instant::now();
        let mut b = Busy::default();
        b.pose(Some(Pose::Held));
        b.update(t0);
        assert_eq!(b.held(), None, "nothing running: nothing to hold");
        b.queued(Task::named("Building Mirror"), t0);
        assert!(b.update(t0), "no delay");
        assert!(b.still() && !b.stop_offered());
        assert_eq!(b.held_secs(), Some(4), "a fixed time for the capture");
        b.pose(Some(Pose::Stop));
        assert!(b.update(t0));
        assert!(b.stop_offered());
        assert_eq!(b.held_secs(), Some(12));
        b.pose(None);
        b.answered();
        assert!(b.update(t0));
        assert!(!b.still() && b.held().is_none());
    }

    #[test]
    fn only_quitting_stop_the_camera_other_tabs_and_debugging_pass_the_hold() {
        let commands = cad_commands::builtin::all();
        let pass = |id: &str| passes(commands.iter().find(|c| c.id.0 == id).unwrap());
        assert!(pass("file.quit"));
        assert!(pass("task.stop"));
        assert!(pass("debug.screenshot"));
        assert!(pass("view.fit"), "the camera turns the view, not the part");
        assert!(pass("view.front"));
        // a build holds its own part alone: the other tabs are gone to
        assert!(pass("window.show_tab") && pass("file.open"));
        for id in [
            "edit.undo",
            "file.save",
            "feature.mirror",
            "view.toggle_planes",
            "window.palette",
        ] {
            assert!(!pass(id), "{id} waits");
        }
    }
}
