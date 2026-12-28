//! What moves between the store and this computer, as it moves: every file of a
//! transfer known with its size before the
//! first byte, so the total never grows; the bytes done, the rate measured
//! over the last few seconds and an estimate from it. The app watches the
//! latest of it ([`Client::transfers`](crate::Client::transfers)) and draws
//! it where the open or commit was asked; nothing here waits on the app.
//!
//! The estimate is the bytes left at the measured rate, plus the files not
//! yet started at the time each has taken to begin, spread over the
//! streams: many small files cost round trips, not bandwidth, and an
//! estimate from bytes alone would promise them too soon.

use pdm_protocol::{ItemId, VersionId};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// How many files move at once.
pub const STREAMS: usize = 8;
/// The rate is measured over this much of the recent past.
const WINDOW: Duration = Duration::from_secs(4);
/// An upload's first second is counted, never measured: its bytes are
/// counted as the sockets take them, and their buffers fill at once,
/// faster than any link (`served::Counted`).
const SETTLE: Duration = Duration::from_secs(1);
/// An upload's first rate is measured over at least this much.
const FIRST: Duration = Duration::from_secs(1);
/// A finished transfer stays in the list this long, for the app to show it
/// done.
const KEPT: Duration = Duration::from_secs(8);
/// The app is told at most this often while bytes flow (a state change is
/// told at once).
const TELL_EVERY: Duration = Duration::from_millis(50);

/// Every transfer running, and those finished in the last few seconds.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Transfers {
    pub list: Vec<Transfer>,
}

impl Transfers {
    /// Whether anything is moving now.
    pub fn busy(&self) -> bool {
        self.list.iter().any(|t| t.finished.is_none())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Direction {
    /// From the store into this computer's cache.
    Down,
    /// From this computer into the store.
    Up,
}

/// Its times cross Imbrex Link's local connection as how long ago they
/// were ([`Ages`]): an `Instant` is this process's alone.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(into = "Ages", from = "Ages")]
pub struct Transfer {
    pub id: u64,
    pub direction: Direction,
    pub files: Vec<FileTransfer>,
    /// Every file's size, from the start.
    pub total: u64,
    pub done: u64,
    /// Bytes a second over the last few seconds; none until measured.
    pub rate: Option<f64>,
    /// Time left at that rate; none until measured.
    pub left: Option<Duration>,
    pub started: Instant,
    pub finished: Option<Instant>,
    /// Why it stopped, when it did not finish.
    pub failed: Option<String>,
}

/// A [`Transfer`] as it crosses a connection: its times as how long ago.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Ages {
    id: u64,
    direction: Direction,
    files: Vec<FileTransfer>,
    total: u64,
    done: u64,
    rate: Option<f64>,
    left: Option<Duration>,
    started_ago: Duration,
    finished_ago: Option<Duration>,
    failed: Option<String>,
}

impl From<Transfer> for Ages {
    fn from(t: Transfer) -> Ages {
        Ages {
            id: t.id,
            direction: t.direction,
            files: t.files,
            total: t.total,
            done: t.done,
            rate: t.rate,
            left: t.left,
            started_ago: t.started.elapsed(),
            finished_ago: t.finished.map(|f| f.elapsed()),
            failed: t.failed,
        }
    }
}

impl From<Ages> for Transfer {
    fn from(a: Ages) -> Transfer {
        let now = Instant::now();
        let back = |d: Duration| now.checked_sub(d).unwrap_or(now);
        Transfer {
            id: a.id,
            direction: a.direction,
            files: a.files,
            total: a.total,
            done: a.done,
            rate: a.rate,
            left: a.left,
            started: back(a.started_ago),
            finished: a.finished_ago.map(back),
            failed: a.failed,
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FileTransfer {
    pub item: ItemId,
    pub version: VersionId,
    /// The item's title, as the version's manifest says.
    pub title: String,
    /// The file's name in its version where a transfer moves several of
    /// one version's (an upload's thumbnail, picture and features beside
    /// its file, `layout`'s names); empty: the version's own file. Read
    /// as empty from an Imbrex Link that did not tell it.
    #[serde(default)]
    pub name: String,
    pub size: u64,
    pub done: u64,
    pub state: FileState,
    /// Its pieces, each landed and checked or not, where it moves in
    /// pieces; empty when it moves whole.
    pub pieces: Vec<Piece>,
    /// How many bytes of each piece have moved, beside `pieces`: what a
    /// piece moving is drawn filled to. Empty
    /// from an Imbrex Link that did not tell it.
    #[serde(default)]
    pub moved: Vec<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FileState {
    Waiting,
    Moving,
    /// Whole; its hash being checked.
    Checking,
    Done,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Piece {
    Waiting,
    Moving,
    Checked,
    Bad,
}

/// What a transfer is to be: one file each.
#[derive(Clone, Debug)]
pub struct Planned {
    pub item: ItemId,
    pub version: VersionId,
    pub title: String,
    /// [`FileTransfer::name`].
    pub name: String,
    pub size: u64,
    pub pieces: usize,
}

/// Every transfer, and the channel the app watches them on.
#[derive(Debug)]
pub struct Board {
    tx: watch::Sender<Transfers>,
    inner: Mutex<BoardInner>,
}

#[derive(Debug, Default)]
struct BoardInner {
    next: u64,
    running: Vec<Arc<Mutex<Running>>>,
    finished: Vec<Transfer>,
    told: Option<Instant>,
}

#[derive(Debug)]
struct Running {
    t: Transfer,
    /// `(when, bytes done)`, the last few seconds of them.
    samples: VecDeque<(Instant, u64)>,
    /// When each file was started and when its first bytes came.
    begun: Vec<Option<Instant>>,
    /// The seconds files took from starting to their first bytes.
    waits: Vec<f64>,
}

impl Default for Board {
    fn default() -> Board {
        Board {
            tx: watch::Sender::new(Transfers::default()),
            inner: Mutex::new(BoardInner::default()),
        }
    }
}

impl Board {
    pub fn watch(&self) -> watch::Receiver<Transfers> {
        self.tx.subscribe()
    }

    /// A new transfer of `files`, told at once.
    pub fn begin(self: &Arc<Self>, direction: Direction, files: Vec<Planned>) -> Handle {
        let now = Instant::now();
        let total = files.iter().map(|f| f.size).sum();
        let n = files.len();
        let files = files
            .into_iter()
            .map(|f| FileTransfer {
                item: f.item,
                version: f.version,
                title: f.title,
                name: f.name,
                size: f.size,
                done: 0,
                state: FileState::Waiting,
                pieces: vec![Piece::Waiting; f.pieces],
                moved: vec![0; f.pieces],
            })
            .collect();
        let running = {
            let mut inner = self.inner.lock().expect("transfers");
            inner.next += 1;
            let r = Arc::new(Mutex::new(Running {
                t: Transfer {
                    id: inner.next,
                    direction,
                    files,
                    total,
                    done: 0,
                    rate: None,
                    left: None,
                    started: now,
                    finished: None,
                    failed: None,
                },
                samples: VecDeque::from([(now, 0)]),
                begun: vec![None; n],
                waits: Vec::new(),
            }));
            inner.running.push(r.clone());
            r
        };
        self.tell(true);
        Handle {
            board: self.clone(),
            running,
        }
    }

    /// Tells the app the latest, at once when `now`, else at most every
    /// [`TELL_EVERY`].
    fn tell(&self, now: bool) {
        let snapshot = {
            let mut inner = self.inner.lock().expect("transfers");
            let at = Instant::now();
            if !now
                && inner
                    .told
                    .is_some_and(|t| at.duration_since(t) < TELL_EVERY)
            {
                return;
            }
            inner.told = Some(at);
            inner
                .finished
                .retain(|t| t.finished.is_some_and(|f| at.duration_since(f) < KEPT));
            let mut list: Vec<Transfer> = inner.finished.clone();
            list.extend(
                inner
                    .running
                    .iter()
                    .map(|r| r.lock().expect("a transfer").t.clone()),
            );
            list.sort_by_key(|t| t.id);
            Transfers { list }
        };
        self.tx.send_replace(snapshot);
    }

    fn finish(&self, running: &Arc<Mutex<Running>>) {
        let done = running.lock().expect("a transfer").t.clone();
        {
            let mut inner = self.inner.lock().expect("transfers");
            inner.running.retain(|r| !Arc::ptr_eq(r, running));
            inner.finished.push(done);
        }
        self.tell(true);
    }

    /// `running` goes from the list, where it still goes: neither done nor
    /// failed.
    fn let_go(&self, running: &Arc<Mutex<Running>>) {
        let gone = {
            // dropped while something panics: nothing to tell
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            let had = inner.running.len();
            inner.running.retain(|r| !Arc::ptr_eq(r, running));
            inner.running.len() < had
        };
        if gone {
            self.tell(true);
        }
    }
}

/// Says a download is waited for no more: whoever asks for
/// one keeps it and calls [`Stop::stop`], before the download has begun or
/// while it goes. Its copies are one, and equal only to each other.
#[derive(Clone, Debug)]
pub struct Stop(Arc<watch::Sender<bool>>);

impl Default for Stop {
    fn default() -> Stop {
        Stop(Arc::new(watch::Sender::new(false)))
    }
}

impl PartialEq for Stop {
    fn eq(&self, other: &Stop) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Stop {
    pub fn stop(&self) {
        self.0.send_replace(true);
    }

    /// Waits until [`Stop::stop`] is called; at once where it has been.
    pub async fn stopped(&self) {
        let mut said = self.0.subscribe();
        let _ = said.wait_for(|s| *s).await;
    }
}

/// Takes a transfer off the board when dropped before [`Handle::end`]: a
/// download stopped half-way is dropped where it stands, never reaching its
/// end, and nobody is told of it as failed.
#[derive(Debug)]
pub struct Unended(Handle);

impl Drop for Unended {
    fn drop(&mut self) {
        self.0.board.let_go(&self.0.running);
    }
}

/// One transfer, as its files move: cheap to clone into each stream.
#[derive(Clone, Debug)]
pub struct Handle {
    board: Arc<Board>,
    running: Arc<Mutex<Running>>,
}

impl Handle {
    /// Kept by whoever runs the transfer, until it has ended.
    pub fn unended(&self) -> Unended {
        Unended(self.clone())
    }

    /// File `i` has started moving.
    pub fn start(&self, i: usize) {
        {
            let mut r = self.running.lock().expect("a transfer");
            r.begun[i] = Some(Instant::now());
            r.t.files[i].state = FileState::Moving;
        }
        self.board.tell(true);
    }

    /// `n` more bytes of file `i` have come (or gone).
    pub fn bytes(&self, i: usize, n: u64) {
        {
            let mut r = self.running.lock().expect("a transfer");
            if r.t.files[i].done == 0
                && let Some(b) = r.begun[i]
            {
                r.waits.push(b.elapsed().as_secs_f64());
            }
            r.t.files[i].done += n;
            r.t.done += n;
            r.measure();
        }
        self.board.tell(false);
    }

    /// `n` more bytes of piece `p` of file `i` have come (or gone); a file
    /// moving whole has no pieces, and counts them as [`Handle::bytes`].
    pub fn piece_bytes(&self, i: usize, p: usize, n: u64) {
        if let Some(m) = self.running.lock().expect("a transfer").t.files[i]
            .moved
            .get_mut(p)
        {
            *m += n;
        }
        self.bytes(i, n);
    }

    /// `n` bytes of piece `p` of file `i` counted and to go again: a try
    /// that stopped part way, the rest of the file still counted.
    pub fn piece_back(&self, i: usize, p: usize, n: u64) {
        {
            let mut r = self.running.lock().expect("a transfer");
            let f = &mut r.t.files[i];
            if let Some(m) = f.moved.get_mut(p) {
                *m = m.saturating_sub(n);
            }
            let n = n.min(f.done);
            f.done -= n;
            r.t.done = r.t.done.saturating_sub(n);
        }
        self.board.tell(true);
    }

    /// File `i` starts again from nothing: a try that stopped part way.
    pub fn restart(&self, i: usize) {
        {
            let mut r = self.running.lock().expect("a transfer");
            let had = std::mem::take(&mut r.t.files[i].done);
            r.t.files[i].moved.iter_mut().for_each(|m| *m = 0);
            r.t.done = r.t.done.saturating_sub(had);
        }
        self.board.tell(true);
    }

    /// Piece `p` of file `i` is now `state`.
    pub fn piece(&self, i: usize, p: usize, state: Piece) {
        {
            let mut r = self.running.lock().expect("a transfer");
            if let Some(slot) = r.t.files[i].pieces.get_mut(p) {
                *slot = state;
            }
        }
        self.board.tell(state != Piece::Moving);
    }

    /// File `i` is now `state`. A file that ends done counts all its bytes
    /// (one already held moves none).
    pub fn file(&self, i: usize, state: FileState) {
        {
            let mut r = self.running.lock().expect("a transfer");
            if state == FileState::Done {
                let f = &mut r.t.files[i];
                let rest = f.size.saturating_sub(f.done);
                f.done = f.size;
                f.pieces.iter_mut().for_each(|p| *p = Piece::Checked);
                r.t.done += rest;
            }
            r.t.files[i].state = state;
            r.measure();
        }
        self.board.tell(true);
    }

    /// The transfer is over: done, or stopped by `failed`.
    pub fn end(&self, failed: Option<String>) {
        {
            let mut r = self.running.lock().expect("a transfer");
            r.t.finished = Some(Instant::now());
            r.t.left = Some(Duration::ZERO);
            r.t.failed = failed;
        }
        self.board.finish(&self.running);
    }
}

impl Running {
    /// The rate over the last [`WINDOW`], and the time left from it.
    fn measure(&mut self) {
        let now = Instant::now();
        let up = self.t.direction == Direction::Up;
        if up && now.duration_since(self.t.started) < SETTLE {
            return;
        }
        self.samples.push_back((now, self.t.done));
        while up
            && self
                .samples
                .front()
                .is_some_and(|(at, _)| at.duration_since(self.t.started) < SETTLE)
        {
            self.samples.pop_front();
        }
        while self
            .samples
            .front()
            .is_some_and(|(at, _)| now.duration_since(*at) > WINDOW)
            && self.samples.len() > 2
        {
            self.samples.pop_front();
        }
        let (at, was) = *self.samples.front().expect("a sample");
        let secs = now.duration_since(at).as_secs_f64();
        // under a quarter of a second says nothing yet
        let least = if up && self.t.rate.is_none() {
            FIRST.as_secs_f64()
        } else {
            0.25
        };
        if secs < least || self.t.done <= was {
            return;
        }
        let rate = (self.t.done - was) as f64 / secs;
        // smoothed, so the estimate does not jump with each file
        let rate = match self.t.rate {
            Some(r) => r * 0.7 + rate * 0.3,
            None => rate,
        };
        self.t.rate = Some(rate);
        let left_bytes = self.t.total.saturating_sub(self.t.done) as f64;
        let waiting = self
            .t
            .files
            .iter()
            .filter(|f| f.state == FileState::Waiting)
            .count() as f64;
        let wait = if self.waits.is_empty() {
            0.0
        } else {
            self.waits.iter().sum::<f64>() / self.waits.len() as f64
        };
        let secs = left_bytes / rate + waiting * wait / STREAMS as f64;
        self.t.left = Some(Duration::from_secs_f64(secs.max(0.0)));
    }
}
