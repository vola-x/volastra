//! The Terminal panel's terminals: which there are, which
//! shows in each window, what they start and where. The panel draws them
//! (`terminal_view`); `cad_terminal` runs them.
//!
//! A terminal is a document's: the panel shows the
//! terminals of the document showing, as the other panels show what is in
//! it, and the others' run on behind. It starts in the document's folder (a
//! folder of its own where it has none: not saved yet, or Imbrex's), with
//! the app's command line on its PATH; what is asked there without naming a
//! document is asked of its own. It closes with it.
//!
//! GPUI-free but for the views' registry.

use crate::agent_sessions;
use crate::app_state::AppState;
use crate::docks::PanelId;
use crate::windows::{TabKey, WinId};
use cad_brand::{APP, APP_ID};
use cad_core::ids::DocId;
use cad_script::agent::Is;
use cad_terminal::agents::{self, Agent};
use cad_terminal::keys::Held;
use cad_terminal::{Event, Launch, Palette, Session};
use cad_words::ui::terminals as words;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The command line in its folder `bin`, as the variable names it. On
/// Windows with forward slashes, which PowerShell, cmd and the Git Bash an
/// agent's hooks run in all read.
fn command_line_file(bin: &Path) -> String {
    let file = bin.join(format!("{APP_ID}{}", std::env::consts::EXE_SUFFIX));
    let file = file.to_string_lossy();
    match cfg!(windows) {
        true => file.replace('\\', "/"),
        false => file.into_owned(),
    }
}

/// The console program that is the command line, beside the app's own:
/// cargo's name for it, or a release's.
#[cfg(windows)]
fn windows_command_line() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    ["cad-cli.exe", concat!(cad_brand::app_id!(), "-cli.exe")]
        .iter()
        .map(|n| dir.join(n))
        .find(|f| f.is_file())
}

/// Whether `copy` is a copy of `from` already: the same size and time, as a
/// copy keeps its time.
#[cfg(windows)]
fn same_file(from: &Path, copy: &Path) -> bool {
    let (Ok(a), Ok(b)) = (std::fs::metadata(from), std::fs::metadata(copy)) else {
        return false;
    };
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}

/// A shell that ends sooner than this after it starts did not start well:
/// what it said stays to be read.
const SOON: Duration = Duration::from_secs(2);
/// How often what runs in them is asked, for their documents' tabs.
const ASK: Duration = Duration::from_millis(400);
/// How long an agent's title has said it is at rest, or at work, before
/// that is taken over what it last said itself: the two come apart.
const SETTLED: Duration = Duration::from_secs(2);

/// A terminal of the panel's.
pub struct Terminal {
    pub id: u64,
    pub session: Session,
    /// What it is: the shell, or the agent it started.
    pub name: String,
    /// What its program calls itself.
    pub title: Option<String>,
    /// The document it is of; a drawing by its own key
    /// (`pdm_docs::drawing_doc`).
    pub doc: DocId,
    /// What ran in it when last asked, and what its document's tab says: a
    /// program there twice, so one that is over at once marks nothing.
    front: Option<String>,
    runs: Option<String>,
    /// What the agent in it is doing, since when, and that nobody has
    /// looked since it ended.
    doing: Option<(Doing, Instant)>,
    unseen: bool,
    /// The agent was seen to run, and the session it talks in, once anything
    /// was said there.
    agent_ran: bool,
    talk: Option<agent_sessions::Session>,
    /// That as it is kept, and the document it is kept for.
    kept: Option<(OfDocument, agent_sessions::Session)>,
    /// Whether its title says it works, since when, and when it last said
    /// anything.
    busy: Option<(bool, Instant)>,
    titled: Option<Instant>,
    pub folder: Option<PathBuf>,
    /// Its shell ended before it could be used.
    pub ended: bool,
    started: Instant,
}

impl Terminal {
    /// The agent running in it.
    pub fn agent_name(&self) -> Option<&'static str> {
        Agent::of(&self.session.running()?).map(|a| a.name)
    }

    /// What runs in it besides its shell.
    pub fn running(&self) -> Option<String> {
        let program = self.session.running().filter(|_| !self.ended)?;
        Some(match Agent::of(&program) {
            Some(a) => a.name.to_owned(),
            None => program,
        })
    }

    /// Its name on its tab, less the sign some programs put before theirs
    /// for what they are doing.
    pub fn label(&self) -> String {
        let title = self.title.as_deref().unwrap_or_default();
        match title.trim_start_matches(|c: char| !c.is_ascii() && !c.is_alphanumeric()) {
            t if t.trim().is_empty() => self.name.clone(),
            t => t.trim().to_owned(),
        }
    }

    /// What is marked of it, and what that says.
    pub fn mark(&self) -> Option<(Mark, String)> {
        let name = self.runs.as_ref()?;
        let ended = |mark| if self.unseen { mark } else { Mark::Open };
        let (mark, doing) = match self.doing.map(|(d, _)| d) {
            None => (Mark::Running, words::IS_RUNNING.text()),
            Some(Doing::Said(Is::Idle)) => (Mark::Open, words::IS_OPEN.text()),
            Some(Doing::Said(Is::Working) | Doing::Works) => {
                (Mark::Running, words::IS_WORKING.text())
            }
            Some(Doing::Said(Is::Asking)) => (Mark::Asking, words::NEEDS_AN_ANSWER.text()),
            Some(Doing::Said(Is::Finished)) => (ended(Mark::Finished), words::HAS_FINISHED.text()),
            Some(Doing::Said(Is::Failed)) => {
                (ended(Mark::Failed), words::STOPPED_ON_AN_ERROR.text())
            }
            Some(Doing::Rests) => (
                ended(Mark::Asking),
                words::HAS_FINISHED_OR_NEEDS_AN_ANSWER.text(),
            ),
        };
        Some((mark, format!("{name} {doing}")))
    }

    /// Its program named it.
    fn titled(&mut self, title: Option<String>, now: Instant) {
        self.titled = Some(now);
        match title.as_deref().and_then(title_works) {
            Some(works) if self.busy.is_some_and(|(b, _)| b == works) => {}
            Some(works) => self.busy = Some((works, now)),
            None => self.busy = None,
        }
        self.title = title;
    }

    /// Takes what its title says, where that is news: a turn the user stops
    /// ends with nothing said, an answer given is said only once what it
    /// allowed is done, and an agent started by hand says nothing at all.
    fn heed_title(&mut self, now: Instant, looking: bool) {
        let Some((works, since)) = self.busy else {
            return;
        };
        let (doing, told) = match self.doing {
            Some((d, at)) => (Some(d), at),
            None => (None, since),
        };
        let settled = now.duration_since(since.max(told)) >= SETTLED;
        match doing {
            // a title's word for rest before any for work says no more
            // than that it is open
            None if works => self.doing = Some((Doing::Works, now)),
            Some(Doing::Said(Is::Working) | Doing::Works) if !works && settled => {
                self.doing = Some((Doing::Rests, now));
                self.unseen = !looking;
            }
            Some(Doing::Said(Is::Asking | Is::Idle) | Doing::Rests)
                if works && settled && self.titled.is_some_and(|t| t > told) =>
            {
                self.doing = Some((Doing::Works, now));
                self.unseen = false;
            }
            _ => {}
        }
    }
}

/// What a document is to this user on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
enum OfDocument {
    Item(String),
    File(PathBuf),
}

impl OfDocument {
    /// As it is kept: a file by its path with no link in it, which asks the
    /// disk.
    fn key(&self) -> String {
        match self {
            OfDocument::Item(id) => format!("item:{id}"),
            OfDocument::File(path) => {
                let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
                format!("file:{}", path.display())
            }
        }
    }
}

/// What an agent is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Doing {
    /// As it said itself.
    Said(Is),
    /// As its title shows.
    Works,
    Rests,
}

/// Whether a title says its program works (Claude Code's turn a sign, as
/// others' do) or is at rest; `None`, neither.
fn title_works(title: &str) -> Option<bool> {
    match title.chars().next()? {
        '\u{25D0}'..='\u{25D3}' | '\u{2800}'..='\u{28FF}' => Some(true),
        '\u{2733}' => Some(false),
        _ => None,
    }
}

/// What a document's tab marks of its terminals, the last first where there
/// are several.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    /// An agent is open, with nothing to do or looked at since it ended.
    Open,
    /// A program runs, or an agent works.
    Running,
    /// An agent finished, and its terminal has not been looked at since.
    Finished,
    Failed,
    /// An agent waits for an answer.
    Asking,
}

impl Mark {
    /// The user is wanted.
    pub fn calls(self) -> bool {
        self > Mark::Running
    }
}

/// Every terminal, and what the windows have of them.
pub struct Terminals {
    pub list: Vec<Terminal>,
    next: u64,
    /// Which one of each document's shows.
    shown: HashMap<DocId, u64>,
    /// The window whose terminal the keys go to, and whose terminal that
    /// was: where another document came to show since, they go nowhere
    /// until something is clicked.
    pub focused: Option<(WinId, DocId)>,
    /// Where each window drew its terminal: a press outside lets it go.
    pub boxes: HashMap<WinId, [f32; 4]>,
    /// The windows something is over the document in, as last drawn: a
    /// dialog, a menu. It has the keys.
    covered: RefCell<HashSet<WinId>>,
    /// The terminal each window shows, as last drawn.
    in_view: RefCell<HashMap<WinId, u64>>,
    /// Asking whether to close one a program runs in.
    pub closing: Option<u64>,
    /// Why a window's last one could not be opened, said in its panel.
    pub refused: Option<(WinId, cad_words::Text)>,
    /// The documents none is started for by itself when the panel shows:
    /// the last was closed.
    left_empty: HashSet<DocId>,
    /// When what runs in them was last asked.
    asked: Option<Instant>,
    /// The agents on this computer; `None` until they are known.
    pub agents: Option<Vec<&'static Agent>>,
    agents_rx: Option<crossbeam_channel::Receiver<Vec<&'static Agent>>>,
    /// An agent asked for before it was known which there are.
    agent_wanted: Option<Option<String>>,
    wake_tx: UnboundedSender<()>,
    wake_rx: Option<UnboundedReceiver<()>>,
    /// What draws each window's.
    pub views: HashMap<WinId, gpui::Entity<crate::terminal_view::TerminalView>>,
}

impl Default for Terminals {
    fn default() -> Self {
        let (wake_tx, wake_rx) = futures::channel::mpsc::unbounded();
        Terminals {
            list: vec![],
            next: 1,
            shown: HashMap::new(),
            focused: None,
            boxes: HashMap::new(),
            covered: RefCell::default(),
            in_view: RefCell::default(),
            closing: None,
            refused: None,
            left_empty: HashSet::new(),
            asked: None,
            agents: None,
            agents_rx: None,
            agent_wanted: None,
            wake_tx,
            wake_rx: Some(wake_rx),
            views: HashMap::new(),
        }
    }
}

impl Terminals {
    /// The terminals of a document's, in the order they were opened.
    pub fn of(&self, doc: DocId) -> impl Iterator<Item = &Terminal> {
        self.list.iter().filter(move |t| t.doc == doc)
    }

    pub fn get(&self, id: u64) -> Option<&Terminal> {
        self.list.iter().find(|t| t.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Terminal> {
        self.list.iter_mut().find(|t| t.id == id)
    }

    /// The one of a document's that shows.
    pub fn showing(&self, doc: DocId) -> Option<&Terminal> {
        self.shown
            .get(&doc)
            .and_then(|id| self.of(doc).find(|t| t.id == *id))
            .or_else(|| self.of(doc).last())
    }

    /// None was left of a document's, the last closed.
    pub fn left_empty(&self, doc: DocId) -> bool {
        self.left_empty.contains(&doc)
    }

    /// A window draws: whether something is over its document, and the
    /// terminal in its panel.
    pub(crate) fn drawn(&self, win: WinId, over: bool, shows: Option<u64>) {
        let mut covered = self.covered.borrow_mut();
        if over {
            covered.insert(win);
        } else {
            covered.remove(&win);
        }
        let mut in_view = self.in_view.borrow_mut();
        match shows {
            Some(id) => in_view.insert(win, id),
            None => in_view.remove(&win),
        };
    }

    /// What the marks are drawn from, for a view to tell they changed.
    pub(crate) fn marks(&self) -> Vec<(u64, Option<Mark>)> {
        self.list
            .iter()
            .map(|t| (t.id, t.mark().map(|(m, _)| m)))
            .collect()
    }

    pub fn take_wake(&mut self) -> Option<UnboundedReceiver<()>> {
        self.wake_rx.take()
    }

    /// A window closed: what was drawn in it goes.
    pub fn window_gone(&mut self, win: WinId) {
        self.boxes.remove(&win);
        self.views.remove(&win);
        self.covered.borrow_mut().remove(&win);
        self.in_view.borrow_mut().remove(&win);
        if self.focused.is_some_and(|(w, _)| w == win) {
            self.focused = None;
        }
    }

    /// A document closed, and its terminals with it.
    pub(crate) fn document_gone(&mut self, doc: DocId) {
        if let Some(id) = self.closing
            && self.get(id).is_some_and(|t| t.doc == doc)
        {
            self.closing = None;
        }
        self.list.retain(|t| t.doc != doc);
        self.shown.remove(&doc);
        self.left_empty.remove(&doc);
        if self.focused.is_some_and(|(_, d)| d == doc) {
            self.focused = None;
        }
    }

    /// Documents' ids changed (`recovery`): their terminals follow.
    pub(crate) fn remap(&mut self, to: &dyn Fn(DocId) -> DocId) {
        for t in &mut self.list {
            t.doc = to(t.doc);
        }
        self.shown = self.shown.drain().map(|(d, id)| (to(d), id)).collect();
        self.left_empty = self.left_empty.drain().map(to).collect();
        self.focused = self.focused.map(|(w, d)| (w, to(d)));
    }
}

/// The theme's colours as a terminal's programs ask for them.
pub fn palette(t: &cad_theme::Theme) -> Palette {
    let c = |c: cad_theme::Rgba| {
        let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        (b(c.r), b(c.g), b(c.b))
    };
    Palette {
        text: c(t.terminal.text),
        ground: c(t.terminal.ground),
        cursor: c(t.terminal.cursor),
        ansi: t.terminal.ansi.map(c),
    }
}

/// A chord's modifiers and its key.
fn parts(chord: &str) -> (bool, Held, &str) {
    let (mut cmd, mut held, mut rest) = (false, Held::default(), chord);
    loop {
        let cut = [("cmd-", 0), ("ctrl-", 1), ("alt-", 2), ("shift-", 3)]
            .into_iter()
            .find_map(|(p, n)| {
                rest.strip_prefix(p)
                    .filter(|r| !r.is_empty())
                    .map(|r| (n, r))
            });
        let Some((n, r)) = cut else { break };
        rest = r;
        match n {
            0 => cmd = true,
            1 => held.ctrl = true,
            2 => held.alt = true,
            _ => held.shift = true,
        }
    }
    (cmd, held, rest)
}

/// What runs, each once, as it is said.
fn running_said(runs: impl Iterator<Item = String>) -> Option<crate::extension_state::Running> {
    let mut names: Vec<String> = vec![];
    for name in runs {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let said = cad_words::and_list(&names);
    use crate::extension_state::Running;
    match names.len() {
        0 => None,
        1 => Some(Running::one(words::said_is_running(&said).to_string())),
        _ => Some(Running {
            said: words::said_are_running(&said).to_string(),
            several: true,
        }),
    }
}

/// What a key pressed in a terminal does.
#[derive(Debug, PartialEq, Eq)]
pub enum Pressed {
    /// It is the app's.
    App,
    Taken,
    Copy(String),
    Paste,
}

impl AppState {
    /// The document whose terminals a window shows: the one its tab is of.
    pub(crate) fn terminals_of(&self, win: WinId) -> Option<DocId> {
        match self.tab_of_window(win)? {
            TabKey::Part(d) => Some(d),
            TabKey::Drawing(d) => Some(crate::pdm_docs::drawing_doc(d)),
            TabKey::Ext(session) => self
                .extensions
                .tabs
                .iter()
                .find(|t| t.session == session)
                .map(|t| t.part),
            TabKey::Pdm | TabKey::Org | TabKey::Library => None,
        }
    }

    /// The terminal a window shows.
    pub(crate) fn terminal_in(&self, win: WinId) -> Option<&Terminal> {
        self.terminals.showing(self.terminals_of(win)?)
    }

    /// What runs in a document's terminals, which closing it stops: "sleep
    /// is running", "sleep and Claude Code are running".
    pub(crate) fn terminal_running(&self, doc: DocId) -> Option<crate::extension_state::Running> {
        running_said(self.terminals.of(doc).filter_map(Terminal::running))
    }

    /// What its tab marks of a document's terminals, and says of them.
    pub(crate) fn terminal_mark(&self, doc: DocId) -> Option<(Mark, String)> {
        let marks: Vec<(Mark, String)> =
            self.terminals.of(doc).filter_map(Terminal::mark).collect();
        let mark = marks.iter().map(|(m, _)| *m).max()?;
        let mut said: Vec<String> = vec![];
        for (_, s) in marks {
            if !said.contains(&s) {
                said.push(s);
            }
        }
        Some((
            mark,
            words::join_in_the_terminal(&said.join(cad_words::app::LIST_SEPARATOR.text()))
                .to_string(),
        ))
    }

    /// Where the agents' sessions are kept.
    fn sessions_file(&self) -> PathBuf {
        self.terminal_home().join("sessions.json")
    }

    /// What a document is to this user on this computer: an Imbrex item, or
    /// its file. One not saved yet is nothing.
    fn kept_document(&self, doc: DocId) -> Option<OfDocument> {
        if let Some(link) = self.pdm.docs.links.get(&doc) {
            return Some(OfDocument::Item(link.item.to_string()));
        }
        let path = match crate::pdm_docs::as_drawing(doc) {
            Some(d) => self.drawings.iter().find(|e| e.id == d)?.path.clone(),
            None => self.doc(doc)?.state.path.clone().map(PathBuf::from),
        }?;
        Some(OfDocument::File(path))
    }

    /// Keeps the session each agent talks in for its document as that is
    /// now, and forgets one that ended.
    fn keep_sessions(&mut self) {
        for i in 0..self.terminals.list.len() {
            let t = &self.terminals.list[i];
            if t.talk.is_none() && t.kept.is_none() {
                continue;
            }
            let wanted = t
                .talk
                .clone()
                .and_then(|talk| Some((self.kept_document(t.doc)?, talk)));
            if t.kept == wanted {
                continue;
            }
            let file = self.sessions_file();
            let t = &mut self.terminals.list[i];
            if let Some((document, session)) = t.kept.take() {
                agent_sessions::forget(&file, &document.key(), &session.id);
            }
            if let Some((document, session)) = &wanted {
                agent_sessions::keep(&file, &document.key(), session.clone());
            }
            t.kept = wanted;
        }
    }

    /// Goes on with the sessions open in a document's terminals when it was
    /// last open, `agent`'s alone or every one; whether there were any.
    fn reopen_sessions(&mut self, doc: DocId, agent: Option<&Agent>) -> bool {
        let Some(document) = self.kept_document(doc) else {
            return false;
        };
        let mut any = false;
        for session in agent_sessions::of(&self.sessions_file(), &document.key()) {
            let Some(of) = Agent::of(&session.agent)
                .filter(|a| agent.is_none_or(|w| w.id == a.id))
                .filter(|_| agent_sessions::Session::is_id(&session.id))
            else {
                continue;
            };
            match self.open_terminal_in(Some(of), Some(&session)) {
                Ok(()) => any = true,
                Err(e) => log::warn!("terminal: {}'s session was not opened again: {e}", of.name),
            }
        }
        any
    }

    /// An agent said what it is doing; whether that shows.
    pub(crate) fn agent_told(&mut self, terminal: u64, is: Is, session: Option<&str>) -> bool {
        let looking = self
            .terminals
            .in_view
            .borrow()
            .values()
            .any(|id| *id == terminal);
        let Some(t) = self.terminals.get_mut(terminal) else {
            return false;
        };
        log::debug!(
            target: "cad::terminal",
            "terminal {terminal}: its agent is {}, in session {}",
            is.word(),
            session.unwrap_or("none")
        );
        let before = t.mark();
        // a session nothing was said in cannot be gone on with
        if is != Is::Idle
            && let Some(id) = session.filter(|s| agent_sessions::Session::is_id(s))
            && t.talk.as_ref().is_none_or(|k| k.id != id)
            && let Some(agent) = t.session.running().and_then(|n| Agent::of(&n))
        {
            t.talk = Some(agent_sessions::Session {
                agent: agent.id.to_owned(),
                id: id.to_owned(),
                folder: t.folder.clone(),
            });
        }
        t.doing = Some((Doing::Said(is), Instant::now()));
        t.unseen = matches!(is, Is::Finished | Is::Failed) && !looking;
        t.mark() != before
    }

    /// Asks what runs in each; whether a tab says something else for it.
    fn ask_what_runs(&mut self) -> bool {
        let now = Instant::now();
        if self
            .terminals
            .asked
            .is_some_and(|t| now.duration_since(t) < ASK)
        {
            return false;
        }
        self.terminals.asked = Some(now);
        let mut changed = false;
        let in_view = self.terminals.in_view.borrow();
        for t in &mut self.terminals.list {
            let before = t.mark();
            let front = t.running();
            t.runs = front.clone().filter(|_| t.front.is_some());
            t.agent_ran |= front
                .as_ref()
                .is_some_and(|f| agents::AGENTS.iter().any(|a| a.name == f));
            // the agent ended: what it said is of nothing now, and its
            // session is not to be gone on with
            if front.is_none() && t.front.is_none() {
                t.doing = None;
                t.busy = None;
                if std::mem::take(&mut t.agent_ran) {
                    t.talk = None;
                }
            }
            t.front = front;
            let looking = in_view.values().any(|id| *id == t.id);
            t.heed_title(now, looking);
            t.unseen &= !looking;
            changed |= t.mark() != before;
        }
        drop(in_view);
        self.keep_sessions();
        changed
    }

    /// Where the Terminal's own files are: the command line, the skill, the
    /// folders of documents with none of their own.
    fn terminal_home(&self) -> PathBuf {
        match crate::settings::support_dir().filter(|_| self.settings_persist) {
            Some(d) => d.join("Terminal"),
            // a harness run, or a test: nothing of the user's
            None => std::env::temp_dir().join(format!("{APP_ID}-terminal-{}", std::process::id())),
        }
    }

    /// The folder a terminal opens in: the document's own, else one of its
    /// own here.
    fn terminal_folder(&self) -> Option<PathBuf> {
        let (path, name) = if let Some(d) = self.drawing() {
            let held = self.pdm_link(crate::pdm_docs::drawing_doc(d.id)).is_some();
            (d.path.clone().filter(|_| !held), d.drawing.name.clone())
        } else {
            let d = self.context_doc().and_then(|id| self.doc(id))?;
            let held = self.pdm_link(d.id).is_some();
            (
                d.state.path.clone().filter(|_| !held),
                d.state.label.clone(),
            )
        };
        if let Some(dir) = path.as_deref().and_then(Path::parent)
            && dir.is_dir()
        {
            return Some(dir.to_owned());
        }
        let safe: String = name
            .chars()
            .map(|c| match c {
                // and what Windows takes in no file's name
                '/' | '\\' | ':' | '\0' | '<' | '>' | '"' | '|' | '?' | '*' => '-',
                c => c,
            })
            .collect();
        let safe = match safe.trim().trim_start_matches('.') {
            "" => words::UNTITLED.text(),
            s => s,
        };
        let dir = self.terminal_home().join("Scratch").join(safe);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            log::warn!("terminal: no folder for it: {e}");
            return None;
        }
        Some(dir)
    }

    /// Puts the command line where a terminal's PATH finds it: a script that
    /// runs this very app. Its folder.
    fn command_line(&self) -> std::io::Result<PathBuf> {
        let dir = self.terminal_home().join("bin");
        std::fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let exe = std::env::current_exe()?;
            let file = dir.join(APP_ID);
            let text = words::bin_sh_exec_to_string_lossy(
                &(cad_script::cli::FLAG),
                &(agents::quoted(&exe.to_string_lossy())),
            )
            .to_string();
            if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
                std::fs::write(&file, text)?;
            }
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))?;
        }
        // the app is a windowed program on Windows, whose output no console
        // shows, so the command line is a console program of its own,
        // beside the app: a copy of it here, named as the command is
        #[cfg(windows)]
        {
            let file = dir.join(format!("{APP_ID}.exe"));
            match windows_command_line() {
                Some(from) if !same_file(&from, &file) => {
                    if let Err(e) = std::fs::copy(&from, &file) {
                        // one running holds the old copy: it still answers
                        log::warn!("terminal: the command line could not be copied: {e}");
                        if !file.is_file() {
                            return Err(e);
                        }
                    }
                }
                Some(_) => {}
                None => log::warn!(
                    "terminal: no command line beside {}: {APP_ID} is not on its PATH",
                    std::env::current_exe().unwrap_or_default().display()
                ),
            }
        }
        Ok(dir)
    }

    /// Writes the skill an agent starts with, as this app has it: its folder
    /// and its file.
    fn write_skill(&self) -> std::io::Result<(PathBuf, PathBuf)> {
        let dir = self.terminal_home().join("skill");
        let skill = dir.join("skills").join(APP_ID);
        std::fs::create_dir_all(dir.join(".claude-plugin"))?;
        std::fs::create_dir_all(&skill)?;
        std::fs::write(
            dir.join(".claude-plugin").join("plugin.json"),
            cad_script::reference::plugin(cad_brand::VERSION),
        )?;
        std::fs::create_dir_all(dir.join("hooks"))?;
        std::fs::write(
            dir.join("hooks").join("hooks.json"),
            cad_script::agent::hooks(),
        )?;
        let file = skill.join("SKILL.md");
        std::fs::write(&file, cad_script::guide::skill())?;
        // one an earlier version put there
        let _ = std::fs::remove_file(skill.join("reference.md"));
        Ok((dir, file))
    }

    /// Opens a terminal in the window in front, showing and typed into: the
    /// shell, or `agent` in it.
    pub(crate) fn open_terminal(
        &mut self,
        agent: Option<&'static Agent>,
    ) -> Result<(), cad_words::Text> {
        self.open_terminal_in(agent, None)
    }

    /// The same, the agent going on with a session of its.
    fn open_terminal_in(
        &mut self,
        agent: Option<&'static Agent>,
        resume: Option<&agent_sessions::Session>,
    ) -> Result<(), cad_words::Text> {
        if !cad_terminal::BUILT {
            return Err(words::TERMINALS_ARE_NOT_BUILT_FOR_THIS.into());
        }
        let id = self.terminals.next;
        let doc = self
            .terminals_of(self.windows.current())
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_AN_ASSEMBLY_OR))?;
        // where the session was started, which is where it is found
        let folder = resume
            .and_then(|s| s.folder.clone())
            .filter(|f| f.is_dir())
            .or_else(|| self.terminal_folder());
        let bin = self
            .command_line()
            .map_err(|e| words::the_command_line_could_not_be(&e))?;
        let mut env: Vec<(String, String)> = vec![
            ("PATH".into(), agents::path_with(&bin)),
            (cad_script::CLI_VAR.into(), command_line_file(&bin)),
            (cad_script::TERMINAL_VAR.into(), id.to_string()),
            ("TERM_PROGRAM".into(), APP.into()),
            ("TERM_PROGRAM_VERSION".into(), cad_brand::VERSION.into()),
        ];
        if let Some(socket) = self.script_socket()
            && let Ok(full) = std::path::absolute(socket)
        {
            env.push((
                cad_script::SOCKET_VAR.into(),
                full.to_string_lossy().into_owned(),
            ));
        }
        let mut run = None;
        let mut name = cad_terminal::session::shell_name();
        if let Some(agent) = agent {
            if self.script_socket().is_none() {
                return Err(words::turn_on_settings_general_scripting_first(&agent.name));
            }
            let (plugin, skill) = self
                .write_skill()
                .map_err(|e| words::the_skill_could_not_be_written(&e))?;
            env.extend(agent.env(&skill));
            let session = resume.map(|s| s.id.as_str());
            run = Some(agents::run_then_stay(&agent.command(&plugin, session)));
            name = agent.name.to_owned();
        }
        let wake = self.terminals.wake_tx.clone();
        let launch = Launch {
            run,
            folder: folder.clone(),
            env,
            palette: palette(&self.theme),
            ..Launch::default()
        };
        let session = Session::start(launch, move || {
            let _ = wake.unbounded_send(());
        })
        .map_err(|e| words::the_terminal_could_not_start_e(&e))?;
        self.terminals.next += 1;
        self.terminals.list.push(Terminal {
            id,
            session,
            name,
            title: None,
            doc,
            front: None,
            runs: None,
            doing: None,
            unseen: false,
            agent_ran: false,
            talk: resume.cloned(),
            kept: None,
            busy: None,
            titled: None,
            folder,
            ended: false,
            started: Instant::now(),
        });
        self.terminals.shown.insert(doc, id);
        self.terminals.left_empty.remove(&doc);
        self.find_agents();
        Ok(())
    }

    /// One for the document showing, the panel showing with none.
    pub(crate) fn ensure_terminal(&mut self) {
        let Some(doc) = self.terminals_of(self.windows.current()) else {
            return;
        };
        if self.terminals.of(doc).next().is_none() && !self.terminals.left_empty(doc) {
            let r = match self.reopen_sessions(doc, None) {
                true => Ok(()),
                false => self.open_terminal(None),
            };
            if r.is_err() {
                self.terminals.left_empty.insert(doc);
            }
            self.terminal_refused(r);
        }
        self.find_agents();
    }

    /// The keys go to the window in front's terminal.
    fn focus_terminal(&mut self) {
        let win = self.windows.current();
        self.terminals.focused = self.terminals_of(win).map(|d| (win, d));
    }

    /// Looks for the agents on this computer, off the window's thread.
    fn find_agents(&mut self) {
        if self.terminals.agents.is_some() || self.terminals.agents_rx.is_some() {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let wake = self.worker.waker();
        let looked = std::thread::Builder::new()
            .name("find-agents".into())
            .spawn(move || {
                let _ = tx.send(agents::found());
                let _ = wake.unbounded_send(());
            });
        if looked.is_ok() {
            self.terminals.agents_rx = Some(rx);
        }
    }

    /// What the terminals said, and the agents found; whether anything of
    /// the app's changed.
    pub(crate) fn terminals_tick(&mut self) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.terminals.agents_rx
            && let Ok(found) = rx.try_recv()
        {
            self.terminals.agents = Some(found);
            self.terminals.agents_rx = None;
            changed = true;
            if let Some(wanted) = self.terminals.agent_wanted.take() {
                let r = self.open_agent(wanted.as_deref());
                self.terminal_refused(r);
            }
        }
        let mut ended = vec![];
        for t in &mut self.terminals.list {
            for e in t.session.events() {
                match e {
                    // the panel's alone to draw: a program at work may
                    // change it many times a second
                    Event::Title(title) => t.titled(title, Instant::now()),
                    Event::Copy(text) => {
                        self.clipboard_out = Some(text);
                        changed = true;
                    }
                    Event::Bell => {}
                    Event::Ended if t.started.elapsed() < SOON => {
                        t.ended = true;
                        changed = true;
                    }
                    Event::Ended => ended.push(t.id),
                }
            }
        }
        for id in ended {
            self.drop_terminal(id);
            changed = true;
        }
        changed | self.ask_what_runs()
    }

    /// A terminal goes; the panel with its document's last, where that
    /// shows.
    fn drop_terminal(&mut self, id: u64) {
        let Some(t) = self.terminals.get(id) else {
            return;
        };
        let doc = t.doc;
        self.terminals.list.retain(|t| t.id != id);
        if self.terminals.closing == Some(id) {
            self.terminals.closing = None;
        }
        if self.terminals.of(doc).next().is_some() {
            return;
        }
        if self.terminals.focused.is_some_and(|(_, d)| d == doc) {
            self.terminals.focused = None;
        }
        // one that ended behind another document has a shell again when
        // its own shows
        let shows = self
            .windows
            .list
            .iter()
            .any(|w| self.terminals_of(w.id) == Some(doc));
        if !shows {
            return;
        }
        self.terminals.left_empty.insert(doc);
        let here = self.terminals_of(self.windows.current()) == Some(doc);
        // alone in its dock, the dock goes with it
        if here && self.panel_showing(PanelId::Terminal) && self.hide_panel(PanelId::Terminal) {
            self.terminals.left_empty.remove(&doc);
        }
    }

    /// The part or assembly what is asked in a terminal is of: its own
    /// document, or the one its drawing draws.
    pub(crate) fn terminal_document(&self, id: u64) -> Result<DocId, cad_words::Text> {
        let Some(t) = self.terminals.get(id) else {
            return self
                .script_showing()
                .ok_or_else(|| words::NO_PART_OR_ASSEMBLY_SHOWS_NAME.into());
        };
        let doc = match crate::pdm_docs::as_drawing(t.doc) {
            Some(d) => self
                .drawings
                .iter()
                .find(|e| e.id == d)
                .and_then(|e| e.models.values().next().map(|m| m.doc)),
            None => Some(t.doc),
        };
        doc.filter(|d| self.doc(*d).is_some())
            .ok_or_else(|| words::THE_DOCUMENT_THIS_TERMINAL_IS_OF.into())
    }

    /// Whether an agent asked for opens once it is known which there are.
    pub(crate) fn looking_for_agents(&self) -> bool {
        self.terminals.agent_wanted.is_some()
    }

    /// Why agents cannot be opened, where they cannot.
    pub(crate) fn agents_wait(&self) -> Option<String> {
        self.script_socket().is_none().then(|| {
            words::TURN_ON_SETTINGS_GENERAL_SCRIPTING_FIRST_2
                .text()
                .into()
        })
    }

    /// Says in the panel why one could not be opened.
    fn terminal_refused(&mut self, r: Result<(), cad_words::Text>) {
        self.terminals.refused = r.err().map(|why| (self.windows.current(), why));
    }

    fn open_agent(&mut self, wanted: Option<&str>) -> Result<(), cad_words::Text> {
        let found = self.terminals.agents.clone().unwrap_or_default();
        let agent = match wanted {
            Some(id) => Agent::of(id).ok_or_else(|| words::there_is_no_agent_called_id(&id))?,
            None => *found.first().ok_or_else(|| {
                let names: Vec<&str> = agents::AGENTS.iter().map(|a| a.name).collect();
                words::no_agent_was_found_on_this(cad_words::or_list_text(&names))
            })?,
        };
        if !found.contains(&agent) {
            return Err(words::name_was_not_found_on_this(&agent.name));
        }
        // the first of a document's goes on with what was open there
        let first = self
            .terminals_of(self.windows.current())
            .filter(|d| self.terminals.of(*d).next().is_none());
        if !first.is_some_and(|d| self.reopen_sessions(d, Some(agent))) {
            self.open_terminal(Some(agent))?;
        }
        self.focus_terminal();
        Ok(())
    }

    /// The Terminal's commands; `None` for any other.
    pub(crate) fn terminal_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let win = self.windows.current();
        let which = |s: &Self| {
            args.get("id")
                .and_then(Value::as_u64)
                .or_else(|| s.terminal_in(win).map(|t| t.id))
                .ok_or_else(|| cad_words::Text::from(words::NO_TERMINAL_IS_OPEN))
        };
        Some(match id {
            "terminal.toggle" => {
                if self.panel_showing(PanelId::Terminal) {
                    self.terminals.focused = None;
                    self.hide_panel(PanelId::Terminal);
                    Ok(())
                } else {
                    self.dock_show(PanelId::Terminal);
                    if let Some(doc) = self.terminals_of(win) {
                        self.terminals.left_empty.remove(&doc);
                    }
                    self.ensure_terminal();
                    self.focus_terminal();
                    Ok(())
                }
            }
            "terminal.new" => {
                self.dock_show(PanelId::Terminal);
                let r = self.open_terminal(None);
                if r.is_ok() {
                    self.focus_terminal();
                }
                self.terminal_refused(r);
                Ok(())
            }
            "terminal.agent" => {
                let wanted = args.get("agent").and_then(Value::as_str);
                // the shell is not wanted as well
                if let Some(doc) = self.terminals_of(win) {
                    self.terminals.left_empty.insert(doc);
                }
                self.dock_show(PanelId::Terminal);
                if self.terminals.agents.is_none() {
                    self.find_agents();
                    self.terminals.agent_wanted = Some(wanted.map(str::to_owned));
                } else {
                    let r = self.open_agent(wanted);
                    self.terminal_refused(r);
                }
                Ok(())
            }
            "terminal.dismiss" => {
                self.terminals.closing = None;
                self.terminals.refused = None;
                Ok(())
            }
            "terminal.select" => match which(self) {
                Ok(id) => {
                    if let Some(doc) = self.terminals.get(id).map(|t| t.doc) {
                        self.terminals.shown.insert(doc, id);
                    }
                    self.focus_terminal();
                    Ok(())
                }
                Err(e) => Err(e.into()),
            },
            "terminal.close" => match which(self) {
                Ok(id) => {
                    let anyway = args.get("anyway").and_then(Value::as_bool) == Some(true);
                    let t = self.terminals.get(id);
                    let doc = t.map(|t| t.doc);
                    let runs = t.is_some_and(|t| t.running().is_some());
                    if runs && !anyway {
                        self.terminals.closing = Some(id);
                        if let Some(doc) = doc {
                            self.terminals.shown.insert(doc, id);
                        }
                    } else {
                        // closed by the user: not to be gone on with
                        if let Some(t) = self.terminals.get_mut(id) {
                            t.talk = None;
                        }
                        self.keep_sessions();
                        self.drop_terminal(id);
                    }
                    Ok(())
                }
                Err(e) => Err(e.into()),
            },
            "terminal.type" => match which(self) {
                Ok(id) => {
                    if let Some(t) = self.terminals.get(id) {
                        if let Some(key) = args.get("key").and_then(Value::as_str) {
                            let (_, held, key) = parts(key);
                            t.session.key(key, None, held);
                        }
                        if let Some(text) = args.get("text").and_then(Value::as_str) {
                            t.session.write(text.replace('\n', "\r").into_bytes());
                        }
                        if let Some(text) = args.get("paste").and_then(Value::as_str) {
                            t.session.paste(text);
                        }
                    }
                    Ok(())
                }
                Err(e) => Err(e.into()),
            },
            "terminal.copy" => match self.terminal_in(win).and_then(|t| t.session.selected()) {
                Some(text) => {
                    self.clipboard_out = Some(text);
                    Ok(())
                }
                None => Err(words::SELECT_SOME_TEXT_FIRST.into()),
            },
            _ => return None,
        })
    }

    /// Whether the keys pressed in the window in front are its terminal's:
    /// it was clicked, it shows, and nothing is over it.
    pub(crate) fn terminal_has_keys(&self) -> bool {
        self.terminals
            .focused
            .is_some_and(|(w, _)| w == self.windows.current())
            && !self
                .terminals
                .covered
                .borrow()
                .contains(&self.windows.current())
            // asked on its tab
            && self.confirm_close.is_none()
            && self.confirm_close_drawing.is_none()
            && self.extensions.confirm_close.is_none()
            && self.panel_showing(PanelId::Terminal)
    }

    /// Whether what is typed goes to the terminal showing: it was clicked,
    /// and no other document came to show since.
    pub(crate) fn terminal_typed_in(&self) -> bool {
        let win = self.windows.current();
        self.terminal_has_keys() && self.terminals.focused.map(|(_, d)| d) == self.terminals_of(win)
    }

    /// A key pressed while the terminal has the keys.
    pub(crate) fn terminal_key(&mut self, chord: &str, ch: Option<char>) -> Pressed {
        let win = self.windows.current();
        let mac = cfg!(target_os = "macos");
        let (cmd, mut held, key) = parts(chord);
        // the app's are the key that hides it, and Save and Quit: every other is the program's
        match self.key_command(chord).as_deref() {
            Some("terminal.toggle") => return Pressed::App,
            Some("file.save" | "file.quit") if cmd && (mac || held.shift) => return Pressed::App,
            _ => {}
        }
        let Some(t) = self.terminal_in(win) else {
            return Pressed::App;
        };
        // a sentence being typed when a script showed another document is
        // neither its terminal's nor the app's
        if !self.terminal_typed_in() {
            return Pressed::Taken;
        }
        if cmd && mac {
            return match key {
                "c" if !held.shift => match t.session.selected() {
                    Some(text) => Pressed::Copy(text),
                    None => Pressed::Taken,
                },
                "v" if !held.shift => Pressed::Paste,
                "a" if !held.shift => {
                    t.session.select_all();
                    Pressed::Taken
                }
                // the line's start and end, and the whole of it, as macOS's
                // own terminals have them
                "left" => {
                    t.session.write(vec![0x01]);
                    Pressed::Taken
                }
                "right" => {
                    t.session.write(vec![0x05]);
                    Pressed::Taken
                }
                "backspace" => {
                    t.session.write(vec![0x15]);
                    Pressed::Taken
                }
                _ => Pressed::Taken,
            };
        }
        if cmd {
            // Control, off the Mac: the terminal's own only with Shift
            if held.shift {
                return match key {
                    "c" => match t.session.selected() {
                        Some(text) => Pressed::Copy(text),
                        None => Pressed::Taken,
                    },
                    "v" => Pressed::Paste,
                    _ => Pressed::Taken,
                };
            }
            held.ctrl = true;
        }
        if held.shift && matches!(key, "pageup" | "pagedown") {
            t.session.page(key == "pageup");
            return Pressed::Taken;
        }
        let text = ch.map(String::from);
        if t.ended {
            return Pressed::Taken;
        }
        t.session.key(key, text.as_deref(), held);
        Pressed::Taken
    }

    /// A press anywhere: outside its terminal, the keys are the app's again.
    pub(crate) fn terminal_press(&mut self, x: f32, y: f32) {
        let win = self.windows.current();
        if self.terminals.focused.is_none_or(|(w, _)| w != win) {
            return;
        }
        let inside = self
            .terminals
            .boxes
            .get(&win)
            .is_some_and(|b| x >= b[0] && y >= b[1] && x <= b[0] + b[2] && y <= b[1] + b[3]);
        if !inside {
            self.terminals.focused = None;
        }
    }

    /// The panel's terminals for a script or the harness to read.
    pub fn terminals_said(&self) -> Value {
        json!(
            self.terminals
                .list
                .iter()
                .map(|t| {
                    json!({
                        "id": t.id,
                        "doc": t.doc.0,
                        "name": t.label(),
                        "text": t.session.text(),
                    })
                })
                .collect::<Vec<_>>()
        )
    }
}
