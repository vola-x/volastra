//! Scripting: what programs on this
//! computer ask of the app (`cad_script`), the app's command line and
//! the agents in its Terminal among them.
//!
//! A request is of a document, the one showing or any other, and is done
//! where it is: the user's tab, tool, selection and status line are not
//! touched (`AppState::apart`). A change is a command, as a click's is,
//! so it is a step of the document's Undo, marks it unsaved and
//! is refused where Imbrex holds it read-only. What the user has open in
//! that document finishes first, as OK finishes it.
//!
//! Requests of one document are done in turn. Each is answered once what it
//! asked of the engine is back and shown, the jobs it started counted by
//! [`KernelWorker::script`]; with what failed, where anything did.
//!
//! A child module of `app_state` (declared there). GPUI-free.

use super::*;
use cad_script::message::Which;
use cad_script::{Answer, Request, actions, socket};
use cad_words::ui::app_script as words;
use serde_json::json;
use std::sync::Mutex;

/// A command's refusal in English: the Terminal is answered in English
/// whatever language the app shows.
pub(crate) trait InEnglish<T> {
    fn en(self) -> Result<T, String>;
}

impl<T> InEnglish<T> for Result<T, cad_words::Text> {
    fn en(self) -> Result<T, String> {
        self.map_err(|e| e.english())
    }
}

impl<T> InEnglish<T> for Result<T, Refusal> {
    fn en(self) -> Result<T, String> {
        self.map_err(Refusal::english)
    }
}

/// Why a request was refused, the sentence the Terminal answers with: its
/// own words, which are English, or the app's sentence read in English. A request's handlers return it, so `?` passes on either.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Refusal(String);

impl Refusal {
    /// The sentence, for the answer.
    pub(crate) fn english(self) -> String {
        self.0
    }

    /// The sentence where a command the Terminal sends (`model.change`,
    /// `drawing.change`) is refused: as it is, in English.
    pub(crate) fn shown(self) -> cad_words::Text {
        cad_words::Text::verbatim(self.0)
    }
}

impl From<String> for Refusal {
    fn from(s: String) -> Refusal {
        Refusal(s)
    }
}

impl From<&str> for Refusal {
    fn from(s: &str) -> Refusal {
        Refusal(s.to_owned())
    }
}

impl From<cad_words::Text> for Refusal {
    fn from(t: cad_words::Text) -> Refusal {
        Refusal(t.english())
    }
}

impl From<cad_words::Msg> for Refusal {
    fn from(m: cad_words::Msg) -> Refusal {
        Refusal(m.english().to_owned())
    }
}

#[path = "app_script/algo.rs"]
mod algo;
#[cfg(test)]
#[path = "app_script/algo_tests.rs"]
mod algo_tests;
#[path = "app_script/answers.rs"]
mod answers;
#[path = "app_script/app.rs"]
pub(crate) mod app;
#[path = "app_script/assembly.rs"]
mod assembly;
#[path = "app_script/came_to.rs"]
mod came_to;
#[path = "app_script/change.rs"]
pub(crate) mod change;
#[path = "app_script/drawing.rs"]
mod drawing;
#[path = "app_script/drawing_annotations.rs"]
mod drawing_annotations;
#[path = "app_script/drawing_dims.rs"]
mod drawing_dims;
#[path = "app_script/drawing_elements.rs"]
mod drawing_elements;
#[path = "app_script/drawing_export.rs"]
mod drawing_export;
#[path = "app_script/drawing_notes.rs"]
mod drawing_notes;
#[path = "app_script/drawing_picture.rs"]
mod drawing_picture;
#[path = "app_script/drawing_places.rs"]
mod drawing_places;
#[path = "app_script/drawing_read.rs"]
mod drawing_read;
#[path = "app_script/drawing_sheets.rs"]
mod drawing_sheets;
#[path = "app_script/drawing_styles.rs"]
mod drawing_styles;
#[path = "app_script/drawing_tables.rs"]
mod drawing_tables;
#[path = "app_script/drawing_views.rs"]
mod drawing_views;
#[path = "app_script/guide.rs"]
mod guide;
#[cfg(test)]
#[path = "app_script/guide_tests.rs"]
mod guide_tests;
#[path = "app_script/merge.rs"]
mod merge;
#[path = "app_script/model.rs"]
mod model;
#[cfg(test)]
#[path = "app_script/tests.rs"]
mod tests;

/// Where a listener is told to be, under the harness, which listens nowhere
/// else: a run never answers the user's own scripts.
const LISTEN_VAR: &str = "CAD_SCRIPT_LISTEN";

/// How often what is open is asked to finish, a layer each time (a sketch's
/// curve, then the sketch), before the request is refused.
const TRIES: u8 = 6;

/// How long after Stop another press is the same one.
const STOP_AGAIN: std::time::Duration = std::time::Duration::from_secs(3);

/// What came of what a script asked: its answer, or why not and the engine's
/// own words.
pub(crate) type Outcome = Result<Value, (String, Option<String>)>;

/// An answer read once what was started is done, from what its job
/// answered.
type Read = Box<dyn FnOnce(&mut AppState, Value) -> Outcome>;

/// What an action did when asked.
pub(crate) enum Did {
    /// Its answer, once what it started is done.
    Done(Value),
    /// Its answer, read once what it started is done.
    Then(Read),
    /// Its answer comes with a job's reply ([`KernelReply::Script`]).
    Asked,
    /// The same, read from that once it is there.
    AskedThen(Read),
}

/// The requests in hand and where they come from.
pub(crate) struct Script {
    listener: Option<socket::Listener>,
    heard_tx: crossbeam_channel::Sender<socket::Heard>,
    heard: crossbeam_channel::Receiver<socket::Heard>,
    /// Wakes the window when a request is heard: the worker's own, which an
    /// engine started again has anew.
    wake: std::sync::Arc<Mutex<Option<futures::channel::mpsc::UnboundedSender<()>>>>,
    asked: Vec<Asked>,
    next: u64,
    /// What the user's window showed as the request in hand was run.
    showing: Option<DocId>,
    /// The drawing it showed then, if one.
    drawing: Option<crate::drawing_edit::DrawingId>,
    /// What a change of a drawing (`drawing.change`) did.
    drew: Option<Did>,
    /// What the engine refused a drawing while a script's change of it
    /// waited: why that change is not made.
    drawing_failed: Option<(crate::drawing_edit::DrawingId, cad_words::Text)>,
    /// A document asked to be shown to the user.
    show: Option<DocId>,
    /// The request the engine was asked to stop, its change taken back, and
    /// when.
    stopping: Option<(u64, Instant)>,
    /// The harness's requests (`debug.script`), by action, until answered:
    /// one refused is logged.
    harness: Vec<(String, crossbeam_channel::Receiver<Answer>)>,
}

impl Default for Script {
    fn default() -> Self {
        let (heard_tx, heard) = crossbeam_channel::unbounded();
        Script {
            listener: None,
            heard_tx,
            heard,
            wake: Default::default(),
            asked: vec![],
            next: 1,
            showing: None,
            drawing: None,
            drew: None,
            drawing_failed: None,
            show: None,
            stopping: None,
            harness: vec![],
        }
    }
}

/// A request in hand.
struct Asked {
    /// The app's own number for it, its jobs'.
    id: u64,
    request: Request,
    doc: Option<DocId>,
    answer: crossbeam_channel::Sender<Answer>,
    stage: Stage,
    /// What its work came to, once known.
    outcome: Option<Outcome>,
    /// Read for its answer once its work is done.
    then: Option<Read>,
    /// The engine's own answer to it came: what the app says besides (a
    /// later feature broke) is said with it, and refuses nothing.
    answered: bool,
    /// What the app said of it, and whether as an error.
    said: Vec<(String, bool)>,
    /// What the engine itself said of the last of those.
    detail: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Waits for the requests before it of its document.
    Queued,
    /// What the user has open there is finishing, asked so many times.
    Finishing(u8),
    /// Its work is under way.
    Working,
}

impl AppState {
    /// Listens for scripts, or stops, as Settings says.
    pub(crate) fn script_listen(&mut self) {
        let scripted = self.sticky_status || cfg!(test);
        let told = scripted
            .then(|| std::env::var_os(LISTEN_VAR).map(std::path::PathBuf::from))
            .flatten();
        let path = match scripted {
            true => told,
            false => socket::path_of(std::process::id()),
        }
        .filter(|_| self.settings.scripting);
        let Some(path) = path else {
            self.script.listener = None;
            return;
        };
        if self
            .script
            .listener
            .as_ref()
            .is_some_and(|l| l.path() == path)
        {
            return;
        }
        let wake = self.script.wake.clone();
        let waking = move || {
            if let Ok(w) = wake.lock()
                && let Some(w) = w.as_ref()
            {
                let _ = w.unbounded_send(());
            }
        };
        self.script.listener = match socket::listen(&path, self.script.heard_tx.clone(), waking) {
            Ok(l) => {
                log::info!("scripting: listening");
                Some(l)
            }
            Err(e) => {
                log::warn!("scripting: cannot listen: {e}");
                None
            }
        };
    }

    /// Where scripts reach this app; `None` while it does not listen.
    pub(crate) fn script_socket(&self) -> Option<&std::path::Path> {
        self.script.listener.as_ref().map(socket::Listener::path)
    }

    /// Takes what was asked and moves what is in hand on; whether anything
    /// of the app's changed.
    pub(crate) fn script_tick(&mut self, _now: Instant) -> bool {
        self.script
            .harness
            .retain(|(action, answered)| match answered.try_recv() {
                Ok(a) => {
                    if !a.ok {
                        log::error!(
                            target: crate::logging::HARNESS,
                            "harness: {action} was refused: {}",
                            a.error.as_deref().unwrap_or_default()
                        );
                    }
                    false
                }
                Err(crossbeam_channel::TryRecvError::Empty) => true,
                Err(crossbeam_channel::TryRecvError::Disconnected) => false,
            });
        if self.script.listener.is_none()
            && self.script.asked.is_empty()
            && self.script.heard.is_empty()
        {
            return false;
        }
        // an engine started again has a waker of its own
        if let Ok(mut w) = self.script.wake.lock() {
            let now = self.worker.waker();
            if w.as_ref().is_none_or(|w| !w.same_receiver(&now)) {
                *w = Some(now);
            }
        }
        let mut changed = false;
        while let Ok(heard) = self.script.heard.try_recv() {
            changed |= self.script_heard(heard);
        }
        let mut i = 0;
        while i < self.script.asked.len() {
            changed |= self.script_step(i);
            // a drawing's views still being drawn for it
            if self.script_drawing_waits(i) || self.script_merge_waits(i) {
                i += 1;
                continue;
            }
            let a = &mut self.script.asked[i];
            let working = self.worker.script_jobs.contains_key(&a.id);
            // asked, and nothing is out that could answer it
            if a.stage == Stage::Working && a.outcome.is_none() && !working {
                a.outcome = Some(Err(("Nothing came of it".into(), None)));
            }
            if a.outcome.is_some() && !working {
                let mut asked = self.script.asked.remove(i);
                if let Some(read) = asked.then.take()
                    && let Some(Ok(v)) = asked.outcome.take_if(|o| o.is_ok())
                {
                    asked.outcome = Some(read(self, v));
                    // a document opened or made that came is done: what the
                    // app said of it besides (a reference its model lost) is
                    // said with it and refuses nothing
                    if matches!(asked.request.action.as_str(), "doc.open" | "doc.new")
                        && matches!(asked.outcome, Some(Ok(_)))
                    {
                        asked.answered = true;
                    }
                    // an algorithmic part's run that came is its answer, a
                    // failing one too: the app's saying it failed refuses
                    // nothing, as it changed the part
                    if asked.request.action.starts_with("algo.")
                        && matches!(&asked.outcome, Some(Ok(v)) if v.get("run").is_some())
                    {
                        asked.answered = true;
                    }
                    // what it read once its drawing was drawn is a job's,
                    // which answers (a picture, an export)
                    if matches!(asked.outcome, Some(Ok(_)))
                        && self.worker.script_jobs.contains_key(&asked.id)
                    {
                        asked.outcome = None;
                        self.script.asked.insert(i, asked);
                        i += 1;
                        continue;
                    }
                }
                self.script_says(&asked);
                script_answer(asked);
                changed = true;
                continue;
            }
            i += 1;
        }
        changed |= self.script_show();
        changed
    }

    /// What a script changed, in the status bar:
    /// "Script: Fillet1 added to Plate", or the agent's name for one's. An
    /// error being read there stays.
    fn script_says(&mut self, asked: &Asked) {
        let Some(Ok(v)) = &asked.outcome else { return };
        if asked.said.iter().any(|(_, error)| *error) && !asked.answered {
            return;
        }
        let action = asked.request.action.as_str();
        let label = asked
            .doc
            .and_then(|d| self.script_label(d))
            .unwrap_or_default();
        let Some(what) = self.script_did(action, &asked.request.args, v, &label) else {
            return;
        };
        if matches!(&self.status, Some((_, true))) {
            return;
        }
        let who = asked
            .request
            .terminal
            .and_then(|t| self.terminals.get(t))
            .and_then(|t| t.agent_name())
            .map(|name| cad_words::Text::verbatim(name.to_owned()))
            .unwrap_or_else(|| words::SCRIPT.into());
        self.say(words::who_did(what, who), false);
    }

    /// What an action that was done did, to the document `label`; `None`
    /// where it changed nothing.
    fn script_did(
        &self,
        action: &str,
        args: &Value,
        v: &Value,
        label: &str,
    ) -> Option<cad_words::Text> {
        // names as the document keeps them
        let said = |of: &Value, key: &str| -> Option<cad_words::Text> {
            match of.get(key)? {
                Value::String(s) => Some(cad_words::Text::verbatim(s.clone())),
                Value::Array(list) => {
                    let names: Vec<&str> = list.iter().filter_map(Value::as_str).collect();
                    (!names.is_empty()).then(|| cad_words::and_list_text(&names))
                }
                _ => None,
            }
        };
        let off = |key: &str| args.get(key).and_then(Value::as_bool) == Some(false);
        // the thing asked about, by whichever of its names it has
        let thing = || {
            [
                "feature",
                "features",
                "sketch",
                "body",
                "bodies",
                "component",
                "components",
                "mate",
                "mates",
                "configuration",
                "state",
                "names",
                "view",
                "views",
                "sheet",
                "name",
            ]
            .iter()
            .find_map(|k| said(args, k))
        };
        match action {
            "doc.save" => return Some(words::saved(label)),
            "doc.export" => {
                let file = std::path::Path::new(args.get("path")?.as_str()?).file_name()?;
                return Some(words::exported_from(&file.to_string_lossy(), label));
            }
            "edit.undo" | "edit.redo" => {
                let step = said(v, "step")?;
                return Some(match action {
                    "edit.undo" => words::undid_in(label, step),
                    _ => words::redid_in(label, step),
                });
            }
            // an algorithmic part's run, as the Script panel's header says
            // it
            "algo.set" | "algo.arguments" => {
                let came: cad_words::Text = match v.get("run")?.as_str()? {
                    "failed" => match v.get("line").and_then(Value::as_u64) {
                        Some(l) => words::it_fails_at_line(l),
                        None => words::IT_FAILS.into(),
                    },
                    "stopped" => words::IT_WAS_STOPPED.into(),
                    _ => words::IT_BUILDS.into(),
                };
                return Some(match action {
                    "algo.set" => words::its_script_changed(came, label),
                    _ => words::its_arguments_changed(came, label),
                });
            }
            "merge.finish" => {
                let from = said(v, "from")?;
                return Some(words::merged_into(from, v.get("finished")?.as_str()?));
            }
            "command.run" => {
                let c = self.commands.get(args.get("command")?.as_str()?)?;
                return crate::pdm_docs::changes_document(c.id.0)
                    .then(|| words::command_in(c.title_text(), label));
            }
            _ => {}
        }
        if label.is_empty() || !actions::find(action)?.changes {
            return None;
        }
        let (area, verb) = action.split_once('.')?;
        let made = match area {
            "sketch" | "feature" | "component" | "mate" => said(v, area),
            _ => said(v, area).or_else(|| said(args, "name")),
        };
        Some(match verb {
            "make" | "insert" | "copy" => words::added_to(label, made?),
            "delete" => words::deleted_from(label, thing()?),
            "set" => words::set_in(label, thing()?),
            "show" if off("show") => words::hidden_in(label, shown_said(args, thing)?),
            "show" => words::shown_in(label, shown_said(args, thing)?),
            "suppress" if off("suppress") => words::put_back_in(label, thing()?),
            "suppress" => words::suppressed_in(label, thing()?),
            "rename" => words::renamed_in(label, thing()?),
            "move" => words::moved_in(label, thing()?),
            "fix" if off("fixed") => words::floats_in(label, thing()?),
            "fix" => words::fixed_in(label, thing()?),
            "roll" => words::rollback_bar_moved_in(label),
            "update" => words::display_state_updated_in(label),
            _ => match thing() {
                Some(name) => words::changed_in(label, name),
                None => words::label_changed(label),
            },
        })
    }

    /// A request heard: in hand, or answered at once. Whether what shows
    /// changed.
    fn script_heard(&mut self, heard: socket::Heard) -> bool {
        // an agent on itself: nothing is asked of a document, so nothing
        // open finishes and nothing waits
        if heard.request.action == cad_script::agent::ACTION {
            let id = heard.request.id;
            let said = |k: &str| heard.request.args.get(k).and_then(Value::as_str);
            let session = said("session");
            let changed = heard
                .request
                .terminal
                .zip(said("is").and_then(cad_script::agent::Is::read))
                .is_some_and(|(terminal, is)| self.agent_told(terminal, is, session));
            let _ = heard.answer.send(Answer::done(id, Value::Null));
            return changed;
        }
        // what it stops is being worked on: it waits for nothing
        if heard.request.action == "edit.stop" {
            let id = heard.request.id;
            let said = self
                .script_document(&heard.request)
                .and_then(|doc| self.script_stop_of(doc));
            let _ = heard.answer.send(match said {
                Ok(v) => Answer::done(id, v),
                Err(why) => Answer::refused(id, why),
            });
            return true;
        }
        // the guide's, but for a plan, which is read in turn: a wait held
        // for the user holds nothing else up; the card names
        // the agent that spoke to it
        if heard.request.action.starts_with("guide.")
            && let Some(name) = heard
                .request
                .terminal
                .and_then(|t| self.terminals.get(t))
                .and_then(|t| t.agent_name())
        {
            self.show_me.agent = Some(name);
        }
        if heard.request.action.starts_with("guide.") && heard.request.action != "guide.show" {
            return self.script_guide_heard(heard);
        }
        self.script_taken(heard);
        false
    }

    /// `debug.script` (the harness's): `action` with `args`,
    /// of `doc` (a name or a number) or the document showing, handed in as
    /// the socket hands one and set going at once, so the harness waits for
    /// what comes of it as it waits for a command (`is_animating` counts the
    /// kernel's jobs, not requests in hand). One refused is logged, and the
    /// step after it finds nothing of it to click.
    pub(crate) fn harness_script(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1 << 40);
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .ok_or(cad_words::Text::verbatim("debug.script needs an action"))?
            .to_owned();
        let doc = args.get("doc").map(|d| match d {
            Value::String(name) => Which::read(name),
            other => Which::read(&other.to_string()),
        });
        let (answer, answered) = crossbeam_channel::unbounded();
        let request = Request {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            action: action.clone(),
            doc,
            terminal: None,
            args: args.get("args").cloned().unwrap_or(Value::Null),
        };
        self.script_heard(socket::Heard { request, answer });
        self.script_tick(Instant::now());
        self.script.harness.push((action, answered));
        Ok(())
    }

    /// Stops what a script's request is changing in `doc`, as Stop does, and
    /// never more: the engine runs on.
    fn script_stop_of(&mut self, doc: DocId) -> Result<serde_json::Value, String> {
        let label = self
            .doc(doc)
            .map_or_else(String::new, |d| d.state.label.clone());
        let was = self.script.stopping;
        if self.script_stop_in(crate::engines::engine_of(doc)) {
            return Ok(json!({ "stopping": true }));
        }
        Err(match (was, self.script.stopping) {
            (Some(a), Some(b)) if a == b && self.script.asked.iter().any(|x| x.id == a.0) => {
                format!(
                    "{label} has not stopped yet: Stop in the app starts its engine again, and what was not saved since goes"
                )
            }
            _ => format!("No script is changing {label}"),
        })
    }

    fn script_taken(&mut self, heard: socket::Heard) {
        let socket::Heard {
            mut request,
            answer,
        } = heard;
        if let Some(action) = actions::find(&request.action) {
            actions::named_right(action, &mut request.args);
        }
        let refuse = |why: String| {
            let _ = answer.send(Answer::refused(request.id, why));
        };
        // with what it does take, in a line, and where the rest is said:
        // the whole help after it buried the sentence
        let teach = |action: &actions::Action, why: &str| {
            let names: Vec<&str> = action.args.iter().map(|a| a.name).collect();
            let why = match names.is_empty() {
                true => why.to_owned(),
                false => format!(
                    "{why}: it takes {}; help {} says what each is",
                    names.join(", "),
                    action.id
                ),
            };
            let _ = answer.send(Answer::refused(request.id, why));
        };
        let Some(action) = actions::find(&request.action) else {
            return refuse(format!(
                "There is no action called {}{}",
                request.action,
                cad_script::reference::alike(&request.action)
            ));
        };
        if !(request.args.is_null() || request.args.is_object()) {
            return refuse("An action's arguments are an object".into());
        }
        // a name it does not take is refused: what it was meant to do would
        // be left out without a word
        if let Some(args) = request.args.as_object().filter(|_| action.open.is_empty())
            && let Some(name) = args
                .keys()
                .find(|k| !action.args.iter().any(|a| a.name == k.as_str()))
        {
            return teach(
                action,
                &if action.args.is_empty() {
                    format!("It takes no arguments, and was given {name}")
                } else {
                    format!("It does not take {name}")
                },
            );
        }
        if let Some(missing) = action.args.iter().find(|a| {
            a.required
                && request
                    .args
                    .get(a.name)
                    .is_none_or(serde_json::Value::is_null)
        }) {
            return teach(action, &format!("It needs {}", missing.name));
        }
        let doc = if action.of == actions::Of::App && request.doc.is_none() {
            None
        } else {
            match self.script_document_for(&request, action) {
                Ok(doc) => Some(doc),
                Err(why) => return refuse(why),
            }
        };
        if let Some(d) = doc.and_then(|id| self.doc(id)) {
            let assembly = d.state.assembly.is_some();
            let wrong = match action.of {
                actions::Of::Part if assembly => Some("an assembly: it is asked of a part"),
                actions::Of::Assembly if !assembly => Some("a part: it is asked of an assembly"),
                _ => None,
            };
            if let Some(wrong) = wrong {
                return refuse(format!("{} is {wrong}", d.state.label));
            }
        }
        let id = self.script.next;
        self.script.next += 1;
        self.script.asked.push(Asked {
            id,
            request,
            doc,
            answer,
            stage: Stage::Queued,
            outcome: None,
            then: None,
            answered: false,
            said: vec![],
            detail: None,
        });
    }

    /// The document a request is of.
    fn script_document(&self, request: &Request) -> Result<DocId, String> {
        match &request.doc {
            Some(Which::Id(n)) => self
                .documents
                .iter()
                .find(|d| u64::from(d.id.0) == *n)
                .map(|d| d.id)
                .ok_or_else(|| format!("No open document has the number {n}: see doc.list")),
            Some(Which::Name(name)) => {
                let found: Vec<DocId> = self
                    .documents
                    .iter()
                    .filter(|d| {
                        d.state.label == *name
                            || d.state
                                .path
                                .as_ref()
                                .is_some_and(|p| p.as_os_str() == name.as_str())
                    })
                    .map(|d| d.id)
                    .collect();
                match found.as_slice() {
                    [one] => Ok(*one),
                    [] => Err(format!("No open document is called {name}: see doc.list")),
                    _ => Err(format!(
                        "{} open documents are called {name}: name it by its number (doc.list)",
                        found.len()
                    )),
                }
            }
            None => {
                if let Some(t) = request.terminal {
                    return self.terminal_document(t).en();
                }
                self.script_showing().ok_or_else(|| {
                    "There is no open part or assembly. Name one, or open one.".into()
                })
            }
        }
    }

    /// The document the window used last shows: a part or an assembly, or
    /// the one the drawing or extension tab showing is about.
    pub(crate) fn script_showing(&self) -> Option<DocId> {
        self.context_doc()
    }

    /// Moves request `i` on.
    fn script_step(&mut self, i: usize) -> bool {
        let asked = &self.script.asked[i];
        let doc = asked.doc;
        if asked.outcome.is_some() || asked.stage == Stage::Working {
            return false;
        }
        // those before it of the same document first, and opens and news one
        // at a time; nothing else waits for what names no document. Each
        // connection asks one at a time, so these are other scripts': one
        // opening a big part held another's doc.list for a minute
        let changes_docs = |a: &Asked| {
            a.doc.is_none() && matches!(a.request.action.as_str(), "doc.new" | "doc.open")
        };
        let me = &self.script.asked[i];
        let waits = self.script.asked[..i].iter().any(|b| match (b.doc, doc) {
            (Some(x), Some(y)) => x == y,
            (None, None) => changes_docs(b) && changes_docs(me),
            _ => false,
        });
        if waits {
            return false;
        }
        if let Some(d) = doc
            && !self.script_is_open(d)
        {
            let why = "That document is not open now: it was closed, or opened again as the \
                       engine started again (doc.list)";
            self.script.asked[i].outcome = Some(Err((why.into(), None)));
            return false;
        }
        let action = self.script.asked[i].request.action.clone();
        let found = actions::find(&action);
        let shows = found.is_some_and(|a| a.shows);
        // one of the app's own commands changes it or not as it does
        let changes = match change::text(&self.script.asked[i].request.args, "command") {
            Some(command) if action == "command.run" => self
                .commands
                .get(command)
                .is_some_and(|c| crate::pdm_docs::changes_document(c.id.0)),
            _ => found.is_some_and(|a| a.changes),
        };
        // what does not apply to an algorithmic part, said before anything
        // the user has open finishes for it
        if let Some(why) = doc
            .filter(|d| self.doc(*d).is_some_and(|d| d.state.algo.is_some()))
            .and(algo::refused(&action))
        {
            self.script.asked[i].outcome = Some(Err((why.into(), None)));
            return true;
        }
        // what is wrong with it is said before anything the user has open
        // finishes for it
        if let Some(d) = doc.filter(|_| changes && asked_first(&self.script.asked[i])) {
            let refused = match shows {
                true => None,
                false => self.pdm_change_refused(d),
            };
            let checked = match refused {
                Some(why) => Err(why.english().into()),
                None => self.doc(d).map_or(Ok(()), |d| {
                    change::check(&action, &self.script.asked[i].request.args, &d.state)
                }),
            };
            if let Err(e) = checked {
                self.script.asked[i].outcome = Some(Err((e.why, e.detail)));
                return true;
            }
        }
        if let Some(d) = doc.filter(|_| changes) {
            match self.script_way(i, d) {
                Way::Clear => {}
                Way::Waits(moved) => return moved,
                Way::Refused(why) => {
                    self.script.asked[i].outcome = Some(Err((why, None)));
                    return true;
                }
            }
        }
        // the engine is starting, or the document still opening
        if doc.is_some_and(|d| self.doc(d).is_some_and(|d| d.loading))
            || doc.is_some_and(|d| self.script_drawing_loading(d))
            || matches!(
                self.kernel_status,
                KernelStatus::Starting | KernelStatus::Lost(_)
            )
        {
            return false;
        }
        let (id, args) = {
            let asked = &mut self.script.asked[i];
            asked.stage = Stage::Working;
            (asked.id, asked.request.args.clone())
        };
        let doc = doc.map(|d| self.script_merge_of(&action, d));
        let did = self.script_apart(id, doc, |s| s.script_do(id, &action, &args));
        if let Some(asked) = self.script.asked.iter_mut().find(|a| a.id == id) {
            match did {
                Ok(Did::Asked) => {}
                Ok(Did::Done(v)) => {
                    asked.outcome.get_or_insert(Ok(v));
                }
                Ok(Did::Then(read)) if asked.outcome.is_none() => {
                    asked.outcome = Some(Ok(Value::Null));
                    asked.then = Some(read);
                }
                Ok(Did::Then(_)) => {}
                Ok(Did::AskedThen(read)) => asked.then = Some(read),
                Err(why) => asked.outcome = Some(Err((why.english(), None))),
            }
        }
        true
    }

    /// Runs `f` as the request `id` would be run by a window of its own
    /// showing `doc`: what it asks of the engine is the request's, what it
    /// says the request's answer.
    fn script_apart<R>(
        &mut self,
        id: u64,
        doc: Option<DocId>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.script.showing = self.script_showing();
        self.script.drawing = self.drawing().map(|d| d.id);
        let drawn = self.next_drawing;
        // the user's own waiting choice of a tool is not dropped by it
        let waiting = self.pending_start.take();
        let toasts: Vec<u64> = self.toasts.iter().map(|t| t.id).collect();
        let was = self.worker.script.replace(id);
        let (r, apart) = self.apart(doc, f);
        self.worker.script = was;
        self.pending_start = waiting;
        // what it would have said in a toast is its answer too, in English
        // whatever language shows (the Terminal's answers stay English)
        let mut said: Vec<(String, bool)> = apart
            .said
            .into_iter()
            .map(|(t, e)| (t.english(), e))
            .collect();
        self.toasts.retain(|t| {
            if toasts.contains(&t.id) {
                return true;
            }
            said.push((
                match &t.detail {
                    Some(d) => format!("{}: {}", t.title.english(), d.english()),
                    None => t.title.english(),
                },
                // a warning is said, and refuses nothing
                !t.ok && !t.warning,
            ));
            false
        });
        if let Some(asked) = self.script.asked.iter_mut().find(|a| a.id == id) {
            // a drawing it made or opened is its document: answered once
            // its views are drawn
            if asked.doc.is_none() && self.next_drawing > drawn {
                let made = crate::drawing_edit::DrawingId(self.next_drawing);
                asked.doc = Some(crate::pdm_docs::drawing_doc(made));
            }
            asked.said.extend(said);
            asked.detail = apart.detail.or(asked.detail.take());
            if apart.asked && asked.outcome.is_none() {
                asked.outcome = Some(Err((
                    "It asks a question a script cannot answer: do it in the app".into(),
                    None,
                )));
            }
        }
        r
    }

    /// A reply to a job of the request `id`, taken where the user's view is
    /// left alone.
    pub(crate) fn take_script_reply(&mut self, id: u64, lane: u32, reply: KernelReply) {
        let asked = self.script.asked.iter().find(|a| a.id == id);
        let doc = asked.and_then(|a| a.doc);
        // what it may show the user, it may
        if asked.is_some_and(|a| a.stage != Stage::Working) {
            // the finishing of what the user had open is the user's own
            self.worker.script = Some(id);
            self.take_reply_in(lane, reply);
            self.worker.script = None;
        } else {
            self.script_apart(id, doc, |s| s.take_reply_in(lane, reply));
        }
        self.worker.script_job_done(id);
    }

    /// Stops the change a script is making in the document the user is
    /// shown holding, where the engine can: it is one step of Undo, all of it
    /// or none, so the engine is told to stop it and it is taken back, nothing
    /// else lost. False where nothing of a script's runs
    /// there, or it was told [`STOP_AGAIN`] ago and runs on: the engine is
    /// stopped then, as for any other task.
    pub(crate) fn script_stop(&mut self) -> bool {
        self.script_stop_in(self.hold_lane())
    }

    fn script_stop_in(&mut self, lane: u32) -> bool {
        // the job that runs is its own: a stop reaches whatever does, and one
        // of the user's is no transaction to take back
        let Some(running) = self.worker.script_running(lane) else {
            return false;
        };
        let Some(asked) = self.script.asked.iter().find(|a| {
            a.id == running
                && a.stage == Stage::Working
                && change::steps(&a.request.action, &a.request.args).is_some()
                && !change::own_step(&a.request.action)
        }) else {
            return false;
        };
        match self.script.stopping {
            // a double-click is one Stop: the engine has a moment to answer
            Some((id, at)) if id == asked.id => at.elapsed() < STOP_AGAIN,
            _ => {
                self.script.stopping = Some((asked.id, Instant::now()));
                self.worker.stop(lane);
                true
            }
        }
    }

    /// A job of a script's request went with its engine.
    pub(crate) fn script_lost(&mut self, id: Option<u64>) {
        let Some(id) = id else { return };
        self.worker.script_job_done(id);
        if let Some(asked) = self.script.asked.iter_mut().find(|a| a.id == id)
            && asked.outcome.is_none()
        {
            asked.outcome = Some(Err((
                "The engine stopped while it worked on it".into(),
                None,
            )));
        }
    }

    /// What a job of the request `id` came to.
    pub(crate) fn script_outcome(&mut self, id: u64, outcome: Outcome) {
        if let Some(asked) = self.script.asked.iter_mut().find(|a| a.id == id) {
            asked.answered = true;
            asked.outcome = Some(outcome);
        }
    }

    /// Whether what the user has open in `doc` is out of request `i`'s way;
    /// it is finished, as OK finishes it, where it is not.
    fn script_way(&mut self, i: usize, doc: DocId) -> Way {
        let (id, stage) = (self.script.asked[i].id, self.script.asked[i].stage);
        let tries = match stage {
            Stage::Finishing(n) => n,
            _ => 0,
        };
        // what it finished is still out
        if self.worker.script_jobs.contains_key(&id) {
            return Way::Waits(false);
        }
        match self.script_open(doc) {
            Open::Nothing => Way::Clear,
            Open::Busy => Way::Waits(false),
            Open::Something if tries >= TRIES => Way::Refused(FINISH_FIRST.english().into()),
            Open::Something => {
                self.script.asked[i].stage = Stage::Finishing(tries + 1);
                let done = self.script_apart(id, Some(doc), Self::script_finish);
                match done {
                    Ok(()) => Way::Waits(true),
                    Err(why) => Way::Refused(why.english()),
                }
            }
        }
    }

    /// What the user has open in `doc`, as what comes next has to wait for.
    fn script_open(&self, doc: DocId) -> Open {
        if let Some(open) = self.script_drawing_open(doc) {
            return open;
        }
        let Some(d) = self.doc(doc) else {
            return Open::Nothing;
        };
        if d.feature_tool
            .as_ref()
            .is_some_and(|t| t.accept_after_build)
            || d.editor.as_ref().is_some_and(Editor::busy)
            || d.curves_gesture.is_some()
            || d.session().is_some_and(|s| s.closing)
        {
            return Open::Busy;
        }
        let assembly = d.assembly.as_ref().is_some_and(|v| {
            v.mate.is_some() || v.pattern.is_some() || v.placing.is_some() || v.transform.is_some()
        });
        let curves = d.curves_move.is_some()
            || d.curves_fit.is_some()
            || d.curves_armed()
            || d.ref_image_tool.is_some();
        if d.feature_tool.is_some() || !matches!(d.mode, Mode::Model) || assembly || curves {
            return Open::Something;
        }
        Open::Nothing
    }

    /// What is open in the document showing apart finishes.
    fn script_finish(&mut self) -> Result<(), Refusal> {
        if self.drawing().is_some() {
            return self.script_drawing_finish();
        }
        let open = self.active().and_then(|d| d.assembly.as_ref()).map(|v| {
            (
                v.mate.is_some(),
                v.pattern.is_some(),
                v.placing.is_some(),
                v.transform.is_some(),
            )
        });
        if let Some((mate, pattern, placing, transform)) = open {
            for (on, accept, cancel) in [
                (mate, "mate.accept", "mate.cancel"),
                (pattern, "pattern.accept", "pattern.cancel"),
                (placing, "assembly.place_accept", "assembly.place_cancel"),
                (
                    transform,
                    "assembly.transform_accept",
                    "assembly.transform_cancel",
                ),
            ] {
                if !on {
                    continue;
                }
                // with nothing to keep it goes, as Cancel goes
                if self.script_run(accept, Value::Null).is_err() {
                    self.script_run(cancel, Value::Null)?;
                }
                return Ok(());
            }
            return Ok(());
        }
        // a profile's fault is said once, then it closes asked again
        // (`Finishing::Stopped`)
        let done = self.finish_what_is_open().map(|_| ());
        self.flush_sketch();
        self.flush_feature();
        Ok(done?)
    }

    /// Runs the command `id` as a click would, its refusal this one's.
    pub(crate) fn script_run(&mut self, id: &str, args: Value) -> Result<(), Refusal> {
        let spec = self
            .commands
            .get(id)
            .map(|s| s.id)
            .ok_or_else(|| format!("There is no command called {id}"))?;
        Ok(self.execute(spec, args)?)
    }
}

/// Whether nothing of a request was begun.
fn asked_first(asked: &Asked) -> bool {
    asked.stage == Stage::Queued
}

/// What the user has open in a document.
enum Open {
    Nothing,
    /// Something that is finishing already.
    Busy,
    Something,
}

/// Whether a request may go on.
enum Way {
    Clear,
    /// Not yet; whether anything changed.
    Waits(bool),
    Refused(String),
}

/// What `command.run` answers: the command, and what the app said of it.
fn command_said(request: &Request, v: Value, said: &[(String, bool)]) -> Value {
    if request.action != "command.run" || !v.is_null() {
        return v;
    }
    let mut o = serde_json::Map::new();
    o.insert("command".into(), request.args["command"].clone());
    if let Some((m, _)) = said.iter().rev().find(|(_, error)| !*error) {
        o.insert("said".into(), json!(m));
    }
    Value::Object(o)
}

/// Answers a request whose work is done.
fn script_answer(asked: Asked) {
    let id = asked.request.id;
    // what the app said as an error is why it was not done, unless its own
    // answer says otherwise
    let wrong: Option<String> = asked
        .said
        .iter()
        .rev()
        .find(|(_, error)| *error)
        .map(|(m, _)| m.clone());
    let answer = match asked.outcome {
        Some(Ok(v)) => match wrong {
            Some(why) if !asked.answered => Answer::refused(id, why).with_detail(asked.detail),
            said => Answer::done(id, command_said(&asked.request, v, &asked.said)).saying(said),
        },
        Some(Err((why, detail))) => Answer::refused(id, why).with_detail(detail),
        None => Answer::refused(id, "Nothing came of it"),
    };
    let _ = asked.answer.send(answer);
}

/// What a script showed or hid, for the status line: curves of the Curves
/// counted, not listed by the ids a script names them by ("Curves:Geo372,
/// Curves:Geo373, …" filled the line); anything else as
/// `thing` names it.
fn shown_said(
    args: &Value,
    thing: impl Fn() -> Option<cad_words::Text>,
) -> Option<cad_words::Text> {
    let curve = |t: &str| {
        t.rsplit_once(':')
            .and_then(|(_, e)| e.strip_prefix("Geo"))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    let list: Vec<&str> = args
        .get("names")
        .and_then(Value::as_array)
        .map(|l| l.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    match list.len() {
        0 => thing(),
        n if list.iter().all(|t| curve(t)) => Some(words::count_curves(n)),
        _ => thing(),
    }
}
