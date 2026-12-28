//! An algorithmic part's script, run from its tab.
//!
//! - **Three copies of the script**: the editor's, the engine's (the
//!   part's `algo.script`) and the file's. What is typed stays the editor's
//!   until Run Script sends it ([`ScriptDoc::typed`]): the view keeps the
//!   last build and the header says "Run to see your changes". A tab with
//!   text typed and not run is unsaved, Save runs it first, and the file's
//!   watcher leaves it alone (`app_script_file`).
//! - **A script that did not come from the editor** (opened, reloaded from
//!   its file, Undo, Redo, recovered) goes into the editor
//!   ([`AppState::sync_scripts`], every tick: one comparison of texts).
//! - **A run** goes to the engine on the part's own lane and holds nothing:
//!   the header says Building… and offers Stop at once, Esc too, since a
//!   script can loop; the camera stays live.
//! - **A run that fails or is stopped** leaves the part as built up to
//!   its failing line (the engine's `Partial::Keep`): a tag in the view's
//!   corner says so, the editor marks the line with its sentence, and the
//!   header names the line.

use cad_words::ui::app_script_run as words;
use std::time::{Duration, Instant};

use cad_core::algo::Run;
use cad_core::document::DocumentState;
use cad_core::ids::DocId;
use cad_protocol::methods::{algo as pa, doc as pd};
use gpui::prelude::*;
use gpui::{AnyElement, Bounds, Entity, Pixels, div, px};
use serde_json::Value;

use crate::app_state::{AppState, KernelReply, block, human_text};
use crate::busy::Task;
use crate::kit::{c, command, dense, float_shadow, ic};
use crate::script_editor::{Mark, Pending};

/// What a new algorithmic part's script holds (the tab opens with a script
/// that builds, asking nothing): a plate with a row of holes, its two
/// arguments, its own number and description, and each set's part number.
pub const STARTER: &str = r##"# A plate with a row of holes: change it, then Run Script.
arg :length, 80.mm, range: 40.mm..200.mm
arg :holes,  3, range: 1..8

base_number "PL"
base_description "Plate with a row of holes"
part_number "PL-#{"%g" % length}-#{holes}"

outline = sketch(:xy, name: "Outline") do |s|
  s.rectangle([0, 0], [length, 40.mm])
end
plate = extrude outline, 6.mm, name: "Plate"

holes.times do |i|
  x = length * (i + 1) / (holes + 1)
  spot = sketch(:xy) do |s|
    s.circle([x, 20.mm], radius: 3.mm)
  end
  extrude spot, 6.mm, operation: :cut, end: :through_all
end
"##;

/// What the app keeps of one algorithmic part's script beside the engine's.
#[derive(Clone, Debug, Default)]
pub struct ScriptDoc {
    /// The editor's text where it is not the script last sent: typed and
    /// not run. None where the two are the same.
    pub typed: Option<String>,
    /// The script the editor and the engine last agreed on: a tree whose
    /// script is another came from elsewhere, and the editor takes it.
    pub sent: Option<String>,
    /// The text a run under way sent.
    pub sending: Option<String>,
    /// A run under way (Run Script, or the file's script reloaded): since
    /// when.
    pub running: Option<Instant>,
    /// The seconds the header last showed of it.
    pub shown_secs: u64,
    /// How long the last run took, as the user waited for it.
    pub took: Option<Duration>,
    /// The run and script the editor's marks were made for.
    pub marked: Option<(Run, String)>,
    /// What the part's editor takes when it next draws.
    pub pending: Pending,
    /// What asked for the run under way: its panel's header says it
    /// builds.
    pub asked: Asked,
    /// Where the editor's cursor is, as it last moved.
    pub cursor: Option<crate::app_script_view::ScriptCursor>,
    /// Whether the editor has the focus: its cursor's line lights what it
    /// made, and a click in the view writes a query.
    pub in_editor: bool,
    /// The query a click last wrote, which the next click's replaces.
    pub written: Option<crate::app_script_view::Written>,
    /// The query a click asked for and the engine has not answered yet.
    pub asking: Option<crate::app_script_view::Asking>,
    /// How many trees the part has taken: a query's element names are of
    /// the part as it was built when it was asked.
    pub trees: u64,
}

/// What asked for a run: Run Script (or a reload), or an argument changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Asked {
    #[default]
    Script,
    Arguments,
    /// Build to Here or Build All.
    BuildTo,
}

impl Asked {
    /// What a failure to answer names.
    fn what(self) -> cad_words::Msg {
        match self {
            Asked::Script => words::RUN_SCRIPT,
            Asked::Arguments => words::SET_ARGUMENT,
            Asked::BuildTo => words::BUILD_TO_HERE,
        }
    }
}

impl ScriptDoc {
    /// The script as the editor holds it: typed, else the one sent, else
    /// the engine's.
    pub fn text_now(&self, state: &DocumentState) -> String {
        self.typed
            .clone()
            .or_else(|| self.sent.clone())
            .or_else(|| state.algo.as_ref().map(|a| a.script.clone()))
            .unwrap_or_default()
    }

    /// Text is typed and not run.
    pub fn edited(&self) -> bool {
        self.typed.is_some()
    }
}

/// The marks a run leaves on `script`: the line it failed at, with its
/// sentence, from its first character to its last.
pub fn marks_of(script: &str, run: &Run) -> Vec<Mark> {
    let Run::Failed {
        line: Some(line),
        message,
        ..
    } = run
    else {
        return Vec::new();
    };
    let at = line.saturating_sub(1);
    let text = script.lines().nth(at as usize).unwrap_or("");
    let from = text.chars().take_while(|ch| ch.is_whitespace()).count() as u32;
    let to = (text.chars().count() as u32).max(from + 1);
    vec![Mark {
        line: at,
        from,
        to,
        // the editor's marks are strings, made again at every run
        text: message.render().into_owned(),
    }]
}

impl AppState {
    /// The text of part `doc`'s editor, as typed: kept where it is not the
    /// script last sent.
    pub(crate) fn script_typed(&mut self, doc: DocId, text: String) {
        let Some(d) = self.doc_mut(doc) else { return };
        let sc = &mut d.script;
        let base = sc.sending.as_ref().or(sc.sent.as_ref());
        sc.typed = (base != Some(&text)).then_some(text);
    }

    /// Part `doc`'s script cannot be changed here: in Imbrex and not locked
    /// here, as a part's features cannot.
    pub(crate) fn script_read_only(&self, doc: DocId) -> bool {
        !self.pdm_access(doc).editable()
    }

    /// Each tick: a script that did not come from its editor goes into it,
    /// and a run's marks onto it. Whether anything is to draw again.
    pub(crate) fn sync_scripts(&mut self) -> bool {
        let mut changed = false;
        for d in self.documents.iter_mut() {
            let Some(algo) = &d.state.algo else { continue };
            let sc = &mut d.script;
            if let Some(since) = sc.running {
                // the header's clock
                let secs = since.elapsed().as_secs();
                if secs != sc.shown_secs {
                    sc.shown_secs = secs;
                    changed = true;
                }
                continue;
            }
            let fresh = sc.sent.as_deref() != Some(algo.script.as_str());
            let marked = sc
                .marked
                .as_ref()
                .is_some_and(|(r, s)| *r == algo.run && *s == algo.script);
            if !fresh && marked {
                continue;
            }
            sc.pending.next();
            // opened, reloaded, Undo, Redo, recovered: the editor takes it
            // and what was typed goes
            if fresh {
                sc.pending.text = Some(algo.script.clone());
                sc.pending.insert = None;
                sc.sent = Some(algo.script.clone());
                sc.typed = None;
                sc.written = None;
            }
            sc.pending.marks = marks_of(&algo.script, &algo.run);
            sc.marked = Some((algo.run.clone(), algo.script.clone()));
            changed = true;
        }
        changed
    }

    /// `algo.run`: Run Script, the part showing's script as its editor has it.
    pub(crate) fn run_script_command(&mut self) -> Result<(), cad_words::Text> {
        let doc = self
            .active()
            .filter(|d| d.state.algo.is_some())
            .map(|d| d.id)
            .ok_or(cad_words::Text::from(words::OPEN_AN_ALGORITHMIC_PART_FIRST))?;
        self.run_script(doc)
    }

    /// Sends part `doc`'s script as its editor has it, to run: off the UI
    /// thread on the part's lane, nothing held.
    pub(crate) fn run_script(&mut self, doc: DocId) -> Result<(), cad_words::Text> {
        let d = self
            .doc(doc)
            .ok_or(cad_words::Text::from(words::NO_SUCH_PART))?;
        if d.script.running.is_some() {
            return Err(words::THE_SCRIPT_IS_RUNNING_WAIT_FOR.into());
        }
        if let Some(why) = self.pdm_change_refused(doc) {
            return Err(why);
        }
        let text = d.script.text_now(&d.state);
        let d = self
            .doc_mut(doc)
            .ok_or(cad_words::Text::from(words::NO_SUCH_PART))?;
        d.script.sending = Some(text.clone());
        self.start_run(doc, Asked::Script, move |k| {
            block(k.call_typed::<DocumentState>(
                pa::SET_SCRIPT,
                pa::SetScriptParams { doc, script: text },
            ))
            .map_err(|e| crate::app_state::human_text(&e))
        });
        Ok(())
    }

    /// A run of part `doc`'s script, `job` asking it of the engine: off the
    /// UI thread on the part's own lane, nothing held, the asking panel's
    /// header saying it builds. Its answer is [`Self::script_ran`].
    pub(crate) fn start_run(
        &mut self,
        doc: DocId,
        asked: Asked,
        job: impl FnOnce(&cad_kernel::KernelClient) -> Result<DocumentState, cad_words::Text>
        + Send
        + 'static,
    ) {
        let Some(d) = self.doc_mut(doc) else { return };
        let sc = &mut d.script;
        sc.running = Some(Instant::now());
        sc.shown_secs = 0;
        sc.asked = asked;
        // the part is built again: a query's element names are of the last
        sc.asking = None;
        sc.written = None;
        // the last run's marks are of text since changed: gone while this
        // one runs, its own put back as it answers
        sc.pending.next();
        sc.pending.marks = Vec::new();
        sc.marked = None;
        let was = self.worker.lane;
        self.worker.lane = crate::engines::engine_of(doc);
        self.worker
            .submit_as(Task::Background, move |k| KernelReply::ScriptRan {
                doc,
                tree: job(k),
            });
        self.worker.lane = was;
    }

    /// What a run came to: the part as it built, the editor's text kept as
    /// sent. A run refused before it ran keeps the text as typed.
    pub(crate) fn script_ran(&mut self, doc: DocId, tree: Result<DocumentState, cad_words::Text>) {
        let took = self
            .doc(doc)
            .and_then(|d| d.script.running)
            .map(|t| t.elapsed());
        let asked = self.doc(doc).map(|d| d.script.asked).unwrap_or_default();
        match tree {
            Ok(tree) => {
                self.apply_reply(KernelReply::Tree { doc, tree });
                if let Some(d) = self.doc_mut(doc) {
                    let sc = &mut d.script;
                    if let Some(sent) = sc.sending.take() {
                        sc.sent = Some(sent);
                    }
                    if sc.typed == sc.sent {
                        sc.typed = None;
                    }
                    sc.running = None;
                    // Build to Here builds no script: the run's time stays
                    if asked != Asked::BuildTo {
                        sc.took = took;
                    }
                }
                // the Script panel's header says how it went; the status
                // bar adds a failure's whole sentence, which the header
                // shortens to its line
                if let Some(d) = self.doc(doc)
                    && let Some(algo) = &d.state.algo
                {
                    match &algo.run {
                        Run::Failed { line, message, .. } => {
                            let said = match line {
                                Some(l) => words::line_l_message(l, message.clone()),
                                None => message.clone(),
                            };
                            self.say(said, true);
                        }
                        Run::Built | Run::Stopped { .. } => self.status = None,
                    }
                }
            }
            Err(message) => {
                if let Some(d) = self.doc_mut(doc) {
                    let sc = &mut d.script;
                    if let Some(text) = sc.sending.take()
                        && sc.typed.is_none()
                    {
                        sc.typed = Some(text);
                    }
                    sc.running = None;
                }
                self.apply_reply(KernelReply::Failed {
                    doc: Some(doc),
                    what: asked.what().into(),
                    message: message.into(),
                    leave_sketch: false,
                });
            }
        }
    }

    /// `algo.stop`: Stop Script, the run under way in the part showing
    /// stopped where it is. What it built so far shows.
    pub(crate) fn stop_script(&mut self) -> Result<(), cad_words::Text> {
        let doc = self
            .active()
            .filter(|d| d.script.running.is_some())
            .map(|d| d.id)
            .ok_or(cad_words::Text::from(words::NO_SCRIPT_IS_RUNNING))?;
        self.worker.stop(crate::engines::engine_of(doc));
        self.say(words::STOPPING_THE_SCRIPT, false);
        Ok(())
    }

    /// `edit.undo` in an algorithmic part with text typed and not run: the
    /// text is taken back to the script last run, before any of the part's
    /// own steps. Whether it was.
    pub(crate) fn undo_typed(&mut self) -> bool {
        let Some(d) = self.active_mut().filter(|d| d.script.typed.is_some()) else {
            return false;
        };
        let sc = &mut d.script;
        sc.typed = None;
        sc.pending.next();
        sc.pending.text = sc.sent.clone();
        sc.pending.insert = None;
        sc.written = None;
        self.say(words::TOOK_BACK_WHAT_WAS_TYPED_SINCE, false);
        true
    }

    /// `file.new_algo`: New Algorithmic Part, a tab with the starting script
    /// built (it asks nothing first, as New Part does), `called` that, else
    /// the next PartN.
    pub(crate) fn new_algo(&mut self, called: Option<&str>) -> Result<(), cad_words::Text> {
        if !self.kernel_algo {
            return Err(words::THIS_ENGINE_HAS_NO_ALGORITHMIC_PARTS.into());
        }
        let label = self.new_part_label(called);
        let task = Task::named(words::creating_label(&label).to_string());
        self.worker.submit_as(task, move |k| {
            let made = block(async {
                let info: pd::DocInfo = k
                    .call_typed(
                        pd::NEW,
                        pd::NewParams {
                            label,
                            part: true,
                            algorithmic: true,
                            script: Some(STARTER.to_owned()),
                            ..Default::default()
                        },
                    )
                    .await?;
                k.doc_tree(info.id).await
            });
            match made {
                Ok(tree) => KernelReply::DocCreated { tree },
                Err(e) => KernelReply::Failed {
                    doc: None,
                    what: words::NEW_ALGORITHMIC_PART.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            }
        });
        Ok(())
    }
}

/// The Script panel's header, after its name: how the script stands and
/// what to press, with its key.
pub fn status(st: &Entity<AppState>, s: &AppState) -> Option<AnyElement> {
    let d = s.active()?;
    let algo = d.state.algo.as_ref()?;
    let t = &s.theme;
    #[allow(clippy::type_complexity)]
    let (words, colour, tip, press): (
        String,
        _,
        Option<String>,
        Option<(&'static str, &'static str)>,
    ) = if d.script.running.is_some() && d.script.asked == Asked::Arguments {
        // the Arguments panel's header says it builds
        return None;
    } else if let Some(since) = d.script.running {
        let secs = since.elapsed().as_secs();
        let words = if secs >= 1 {
            words::building_secs_s(&secs).to_string()
        } else {
            words::BUILDING.text().into()
        };
        (
            words,
            t.ui.text_muted,
            None,
            Some(("algo.stop", words::STOP.text())),
        )
    } else if d.script.edited() {
        (
            words::RUN_TO_SEE_YOUR_CHANGES.text().into(),
            t.ui.text_muted,
            None,
            Some(("algo.run", words::RUN_SCRIPT.text())),
        )
    } else {
        match &algo.run {
            Run::Built => (
                match d.script.took {
                    Some(took) => words::built_in_took(&took_said(took)).to_string(),
                    None => words::BUILT.text().into(),
                },
                t.ui.text_faint,
                None,
                None,
            ),
            Run::Failed { line, message, .. } => (
                match line {
                    Some(l) => words::line_l_fails(&l).to_string(),
                    None => words::THE_SCRIPT_FAILS.text().into(),
                },
                t.ui.error,
                Some(message.render().into_owned()),
                Some(("algo.run", words::RUN_SCRIPT.text())),
            ),
            Run::Stopped { line, .. } => {
                let at = line
                    .map(|l| words::at_line_l(&l).to_string())
                    .unwrap_or_default();
                let after = d
                    .script
                    .took
                    .map(|took| words::after_took(&took_said(took)).to_string())
                    .unwrap_or_default();
                (
                    words::stopped_at_after(&after, &at).to_string(),
                    t.ui.text_muted,
                    None,
                    Some(("algo.run", words::RUN_SCRIPT.text())),
                )
            }
        }
    };
    let theme = t.clone();
    // as wide as its words, after the head's spacer, giving way only where
    // the panel is narrower
    let mut row = div()
        .min_w_0()
        .flex()
        .items_center()
        .justify_end()
        .gap(dense(6.))
        .child(
            div()
                .id("script-status")
                .min_w_0()
                .truncate()
                .text_size(px(11.5))
                .text_color(c(colour))
                .child(words)
                .when_some(tip, |el, tip| {
                    el.tooltip(move |_, cx| {
                        crate::kit::Tooltip::view(tip.clone(), None, &theme, cx)
                    })
                }),
        );
    if let Some((cmd, title)) = press {
        let key = s.key_label(cmd);
        row = row.child(crate::kit::unless_refused(
            "script-press",
            cmd,
            crate::controls::small_button(format!("script-{cmd}"), t, title, true)
                .gap(dense(6.))
                .when_some(key, |b, key| {
                    b.child(div().text_color(c(t.ui.text_faint)).child(key))
                })
                .on_click(command(st, cmd, Value::Null)),
            t,
        ));
    }
    Some(row.into_any_element())
}

/// The tag in the view's corner while the part shows a run that failed or
/// stopped: how far it built, and the line that failed.
pub fn view_tag(s: &AppState, view: Option<Bounds<Pixels>>) -> Option<AnyElement> {
    let view = view?;
    // while a run is under way the last one's tag would mislead
    let d = s.active().filter(|d| d.script.running.is_none())?;
    let algo = d.state.algo.as_ref()?;
    let bodies = d.state.part.as_ref().is_some_and(|p| !p.bodies.is_empty());
    let built = |built_to: &Option<u32>| match built_to {
        Some(b) => words::built_to_line_b(&b).to_string(),
        // the head failed before anything ran: the last build shows
        None if bodies => words::THE_LAST_BUILD.text().into(),
        None => words::NOTHING_BUILT.text().into(),
    };
    let words = match &algo.run {
        // Build to Here
        Run::Built => match algo.here? {
            0 => words::BUILT_TO_THE_START_BUILD_ALL.text().into(),
            l => words::built_to_line_l_build_all(&l).to_string(),
        },
        Run::Failed { line, built_to, .. } => match line {
            Some(l) => words::built_to_line_l_fails(&built(built_to), &l).to_string(),
            None => words::built_to_the_script_fails(&built(built_to)).to_string(),
        },
        Run::Stopped { line, built_to } => match line {
            Some(l) => words::built_to_stopped_at_line_l(&built(built_to), &l).to_string(),
            None => words::built_to_stopped(&built(built_to)).to_string(),
        },
    };
    let t = &s.theme;
    // under the view's own bar, which a merge's models have none of
    let down = if s.merging().is_some() { 14. } else { 60. };
    // a stop is the user's, not a fault
    let (icon, tint) = match &algo.run {
        Run::Built => ("history", t.ui.accent),
        Run::Stopped { .. } => ("stop", t.ui.text_muted),
        _ => ("error-circle", t.ui.error),
    };
    Some(
        div()
            .absolute()
            .left(view.origin.x + dense(14.))
            .top(view.origin.y + dense(down))
            .h(dense(26.))
            .flex()
            .items_center()
            .gap(dense(7.))
            .pl(dense(9.))
            .pr(dense(11.))
            .rounded_full()
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.border))
            .shadow(float_shadow(t, 4., 12.))
            .text_size(px(12.))
            .text_color(c(t.ui.text_strong))
            .child(ic(icon, 12., tint))
            .child(words)
            .into_any_element(),
    )
}

/// The status bar's words for an algorithmic part: "Algorithmic part · 2
/// bodies · PL-80-3", the part number in mono where the script gives one.
pub fn status_item(st: &AppState) -> Option<AnyElement> {
    let d = st.active()?;
    let algo = d.state.algo.as_ref()?;
    let t = &st.theme;
    let bodies = d.state.part.as_ref().map_or(0, |p| p.bodies.len());
    let mut row = div().flex().items_center().gap(px(6.)).flex_none().child(
        words::algorithmic_part_bodies_bodies2(
            &bodies,
            &(if bodies == 1 { "body" } else { "bodies" }),
        )
        .to_string(),
    );
    if let Some(n) = &algo.part_number {
        row = row
            .child("·")
            .child(div().font_family(crate::assets::MONO).child(n.clone()));
    }
    Some(row.text_color(c(t.ui.text_muted)).into_any_element())
}

/// How long a run took, as the header says it: "40 ms" under a second,
/// "1.2 s" over.
fn took_said(took: Duration) -> String {
    if took < Duration::from_secs(1) {
        format!("{} ms", took.as_millis().max(1))
    } else {
        cad_words::Shown::new(format!("{:.1} s", took.as_secs_f64())).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(line: Option<u32>) -> Run {
        Run::Failed {
            line,
            message: cad_words::Text::verbatim("Make the plate longer"),
            built_to: None,
        }
    }

    /// A failure marks its line from its first character to its last, the
    /// indent left out; a line empty or past the end is still one wide.
    #[test]
    fn a_failure_marks_its_line() {
        let script = "x = 1\n  raise \"Make the plate longer\"\n\n";
        let marks = marks_of(script, &failed(Some(2)));
        assert_eq!(
            marks,
            [Mark {
                line: 1,
                from: 2,
                to: 31,
                text: "Make the plate longer".into(),
            }]
        );
        let empty = marks_of(script, &failed(Some(3)));
        assert_eq!((empty[0].line, empty[0].from, empty[0].to), (2, 0, 1));
        let past = marks_of(script, &failed(Some(40)));
        assert_eq!((past[0].line, past[0].from, past[0].to), (39, 0, 1));
        // a column counts characters, not bytes
        let wide = marks_of("é = 1\n", &failed(Some(1)));
        assert_eq!(wide[0].to, 5);
    }

    /// No line known, a run that built or one stopped: nothing to mark.
    #[test]
    fn only_a_failure_with_a_line_marks() {
        assert!(marks_of("x", &failed(None)).is_empty());
        assert!(marks_of("x", &Run::Built).is_empty());
        let stopped = Run::Stopped {
            line: Some(1),
            built_to: None,
        };
        assert!(marks_of("x", &stopped).is_empty());
    }
}
