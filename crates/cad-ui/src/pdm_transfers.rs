//! The transfers the client reports (`crate::pdm_link::Transfers`), as the
//! app shows them: each open's own tab with its progress (the tab its file
//! is then read in, `files::open_fetch_tab`), Imbrex's mark in the status
//! bar for all of them, and a popover with a mosaic per transfer. What the
//! client does is untouched: this only reads what it tells. No GPUI.

use crate::pdm_link::{Direction, FileState, Piece, Transfer, Transfers};
use crate::windows::TabKey;
use cad_core::ids::DocId;
use cad_words::ui::pdm_transfers as words;
use pdm_protocol::{ItemId, ItemKind};
use std::time::{Duration, Instant};

/// How long a finished transfer still shows, done, before it goes.
pub const DONE_FOR: Duration = Duration::from_secs(4);
/// The mosaic's rows in the popover.
pub const ROWS: usize = 3;
/// Its columns.
pub const COLS: usize = 48;

/// A tile of the mosaic, or of a file's pieces:
/// dark until its bytes start, light while they move with the share of
/// them moved in colour, all colour once moved, so the bar fills smoothly
/// as the bytes go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tile {
    /// All moved (here, or sent) and checked.
    Here,
    /// Moving now: the share of its bytes moved, 0 to 1.
    Coming(f32),
    /// Not started.
    Waiting,
    /// Came wrong, or failed.
    Bad,
}

/// The files of one run of transfers, from the first that began with nothing
/// else moving until all are done: those done stay counted as they leave the
/// list, so the count never goes back.
#[derive(Clone, Debug, Default)]
pub struct Files {
    since: Option<Instant>,
    /// Of each transfer, by its id: what it is of, and how many are here
    /// and checked, of all.
    of: std::collections::BTreeMap<u64, (Option<ItemId>, usize, usize)>,
}

impl Files {
    /// What the client told; `on`: the run goes on.
    fn told(&mut self, ts: &Transfers, on: bool) {
        let going = |x: &&Transfer| x.finished.is_none();
        // a download stopped goes from the list with files still to come,
        // and nobody waits for those
        self.of
            .retain(|id, (_, here, all)| here == all || ts.list.iter().any(|x| x.id == *id));
        if !on {
            self.of.clear();
            self.since = ts.list.iter().filter(going).map(|x| x.started).min();
        }
        for x in &ts.list {
            let ours = going(&x)
                || self.of.contains_key(&x.id)
                || self.since.is_some_and(|s| x.started >= s);
            if ours {
                let (here, all) = files_here(x);
                self.of
                    .insert(x.id, (x.files.first().map(|f| f.item), here, all));
            }
        }
    }
}

/// The transfers to show at `now`: those running, those finished in the
/// last few seconds, and those stopped until they are tried again or
/// dismissed, oldest first.
pub fn shown(ts: &Transfers, now: Instant) -> Vec<&Transfer> {
    ts.list.iter().filter(|t| shows(t, now)).collect()
}

fn shows(t: &Transfer, now: Instant) -> bool {
    t.failed.is_some()
        || t.finished
            .is_none_or(|f| now.saturating_duration_since(f) < DONE_FOR)
}

/// What the client told, over what the app had: a stopped transfer the
/// client has since let go of is kept, so its reason and Try Again stay
/// until the user acts on them.
pub fn told(had: &Transfers, mut new: Transfers) -> Transfers {
    let kept: Vec<Transfer> = had
        .list
        .iter()
        .filter(|t| t.failed.is_some() && !new.list.iter().any(|n| n.id == t.id))
        .cloned()
        .collect();
    new.list.extend(kept);
    new.list.sort_by_key(|t| t.id);
    new
}

/// A transfer still going this long after it began opens the Transfers
/// popover on its own: a quick commit never flashes it. What a tab with
/// nothing in it yet waits for opens it at once.
const OPENS_AFTER: Duration = Duration::from_secs(1);

impl crate::app_state::AppState {
    /// How many files of the transfers going are here and checked, of all.
    /// An Add's items still to go are in it from the start, so the whole is
    /// the whole Add's: how many files each has is known once it begins,
    /// and until then it counts as many as the most any other has, an
    /// Add's items each sending the same few, and a part its list of
    /// features too.
    pub(crate) fn pdm_files_transferred(&self) -> (usize, usize) {
        use crate::pdm_tree::State;
        let of = &self.pdm.transfers_files.of;
        let (here, all) = of
            .values()
            .fold((0, 0), |(h, a), (_, here, all)| (h + here, a + all));
        let Some(t) = self.pdm.tree.as_ref().filter(|t| t.running) else {
            return (here, all);
        };
        let part = |k: ItemKind| usize::from(k == ItemKind::Part);
        // the most any sends beside a part's list of features
        let each = (t.items.iter())
            .filter_map(|it| {
                let id = it.id?;
                let (.., all) = of.values().find(|(item, ..)| *item == Some(id))?;
                Some(all.saturating_sub(part(it.kind)))
            })
            .max();
        let yet: usize = (0..t.items.len())
            .filter(|&i| {
                let it = &t.items[i];
                t.goes_now(i)
                    && !matches!(it.state, State::Added | State::Refused(_))
                    && !of
                        .values()
                        .any(|(item, ..)| item.is_some() && *item == it.id)
            })
            .filter_map(|i| Some(each? + part(t.items[i].kind)))
            .sum();
        (here, all + yet)
    }

    /// The tabs transfer `x` is for: an open's, the tab
    /// waiting for it; an item of the Add's tree going, the tree's top; an
    /// Add's or a Commit's, the document it sends; any other, the document
    /// open of its item.
    pub(crate) fn pdm_transfer_tabs(&self, x: &Transfer) -> Vec<TabKey> {
        let p = &self.pdm;
        if x.direction == Direction::Down {
            let waiting = self.pdm_waiting_tabs(x);
            if !waiting.is_empty() {
                return waiting;
            }
            // none of it is an item being opened: an assembly here already
            // whose parts are not, so the open that began it, one with no
            // download of its own
            let begun: Vec<TabKey> = self
                .tabs_opening()
                .filter(|(_, o)| o.fetch().is_some_and(|f| f.asked <= x.started))
                .map(|(k, _)| k)
                .filter(|k| {
                    !p.transfers.list.iter().any(|y| {
                        y.direction == Direction::Down && self.pdm_waiting_tabs(y).contains(k)
                    })
                })
                .collect();
            if !begun.is_empty() {
                return begun;
            }
        }
        let tree = p.tree.as_ref().filter(|t| t.running);
        let mut docs = Vec::new();
        for f in &x.files {
            let doc = tree
                .filter(|t| t.items.iter().any(|i| i.id == Some(f.item)))
                .map(|t| t.top)
                .or_else(|| {
                    p.docs
                        .sending
                        .iter()
                        .find(|(_, s)| s.item == Some(f.item))
                        .map(|(d, _)| *d)
                })
                .or_else(|| {
                    p.docs
                        .links
                        .iter()
                        .find(|(_, l)| l.item == f.item)
                        .map(|(d, _)| *d)
                });
            if let Some(d) = doc.map(tab_of)
                && !docs.contains(&d)
            {
                docs.push(d);
            }
        }
        docs
    }

    /// The tabs opening an item that is among `x`'s files: waiting for
    /// Imbrex to send it, or its file being read.
    fn pdm_waiting_tabs(&self, x: &Transfer) -> Vec<TabKey> {
        use crate::files::Opening;
        self.tabs_opening()
            .filter(|(_, o)| {
                let item = match o {
                    Opening::Fetching(f) => Some(f.item),
                    Opening::Reading(p) => self.pdm.docs.opening_files.get(p).copied(),
                };
                item.is_some_and(|i| x.files.iter().any(|f| f.item == i))
            })
            .map(|(k, _)| k)
            .collect()
    }

    /// The download `tab` waits for, the newest of those showing; none
    /// before it has begun.
    pub(crate) fn pdm_fetch_transfer(&self, tab: TabKey) -> Option<&Transfer> {
        shown(&self.pdm.transfers, Instant::now())
            .into_iter()
            .rev()
            .find(|x| x.direction == Direction::Down && self.pdm_transfer_tabs(x).contains(&tab))
    }

    /// The Loading card's second line while `tab` waits for its file from
    /// Imbrex: how far the download is; none while there
    /// is no download, the server still asked or the file here already.
    pub(crate) fn pdm_fetch_step(&self, tab: TabKey) -> Option<String> {
        let x = self
            .pdm_fetch_transfer(tab)
            .filter(|x| x.finished.is_none())?;
        Some(match x.left {
            Some(l) => words::downloading_left(wait_words(l), percent(x)).to_string(),
            None => words::downloading(percent(x)).to_string(),
        })
    }

    /// Whether the Transfers popover shows on the tab showing now: opened from its mark in the status bar,
    /// on every tab; opened on its own, only on the tab of what it lists,
    /// and on any for an open with no tab of its own (one of an item open
    /// here already, `pdm_open`).
    pub(crate) fn pdm_transfers_visible(&self) -> bool {
        let p = &self.pdm;
        if !p.transfers_open {
            return false;
        }
        if !p.transfers_by_itself {
            return true;
        }
        let here = self.shown_tab();
        if p.tree
            .as_ref()
            .is_some_and(|t| t.running && Some(tab_of(t.top)) == here)
        {
            return true;
        }
        shown(&p.transfers, Instant::now()).iter().any(|x| {
            let tabs = self.pdm_transfer_tabs(x);
            match tabs.is_empty() {
                true => x.files.iter().any(|f| p.docs.opening.contains(&f.item)),
                false => here.is_some_and(|h| tabs.contains(&h)),
            }
        })
    }

    /// What the client told, taken in (`told`). The Transfers popover opens
    /// on its own for a transfer still going a moment after it began (an
    /// upload's progress was only in the status bar), and closes once the
    /// last one is done, however it opened (it stayed open saying "No
    /// transfers"): the status bar says so a moment longer. One that
    /// stopped keeps it open, with why and Try Again. Closed by the user,
    /// it opens again only for another transfer. The Add dialog open shows
    /// each item's progress itself, and the popover would cover it: it
    /// waits until the dialog is closed.
    pub(crate) fn pdm_transfers_told(&mut self, t: Transfers) {
        let p = &mut self.pdm;
        let going_before = p.transfers.list.iter().any(|x| x.finished.is_none());
        p.transfers = told(&p.transfers, t);
        // a tab waits for it, with nothing else to show
        let waited: Vec<u64> = (self.pdm.transfers.list.iter())
            .filter(|x| x.direction == Direction::Down)
            .filter(|x| {
                let tabs = self.pdm_transfer_tabs(x);
                tabs.iter().any(|k| self.fetch_of(*k).is_some())
            })
            .map(|x| x.id)
            .collect();
        let p = &mut self.pdm;
        // an Add's tree between two uploads is still the one run
        let on = going_before || p.tree.as_ref().is_some_and(|t| t.running);
        p.transfers_files.told(&p.transfers, on);
        let ids: std::collections::BTreeSet<u64> = p.transfers.list.iter().map(|x| x.id).collect();
        p.transfers_shown.retain(|id, _| ids.contains(id));
        let going: Vec<u64> = p
            .transfers
            .list
            .iter()
            .filter(|x| x.finished.is_none())
            .filter(|x| x.started.elapsed() >= OPENS_AFTER || waited.contains(&x.id))
            .filter(|x| {
                p.transfers_shown
                    .get(&x.id)
                    .is_none_or(|at| x.started > *at)
            })
            .map(|x| x.id)
            .collect();
        // the Add's dialog shown, not its tree: closed, the tree goes on
        let adding = matches!(p.view.dialog, Some(crate::pdm_dialogs::Dialog::Tree));
        if !going.is_empty() && !adding {
            let now = Instant::now();
            p.transfers_shown
                .extend(going.into_iter().map(|id| (id, now)));
            if !p.transfers_open {
                p.transfers_open = true;
                p.transfers_by_itself = true;
            }
        }
        let over = !p
            .transfers
            .list
            .iter()
            .any(|x| x.finished.is_none() || x.failed.is_some());
        if over && (going_before || p.transfers_by_itself) {
            self.pdm_transfers_close();
        }
    }

    /// The popover closes, nothing being left to show in it; an Add's tree
    /// going keeps it: its queue shows there.
    pub(crate) fn pdm_transfers_close(&mut self) {
        let p = &mut self.pdm;
        if !p.tree.as_ref().is_some_and(|t| t.running) {
            p.transfers_open = false;
            p.transfers_by_itself = false;
        }
    }

    /// Transfers done a while ago go from the list, which the client tells
    /// again only once something moves, and the popover with the last of
    /// them (opened as they were still listed). Whether any went.
    pub(crate) fn pdm_transfers_tick(&mut self) -> bool {
        let now = Instant::now();
        let ts = &self.pdm.transfers;
        let n = shown(ts, now).len();
        if n == ts.list.len() {
            return false;
        }
        self.pdm.transfers.list.retain(|t| shows(t, now));
        if n == 0 {
            self.pdm_transfers_close();
        }
        true
    }
}

/// The tab a document is in (a drawing's too, `pdm_docs::drawing_doc`).
fn tab_of(doc: DocId) -> TabKey {
    match crate::pdm_docs::as_drawing(doc) {
        Some(d) => TabKey::Drawing(d),
        None => TabKey::Part(doc),
    }
}

/// Whether anything is still moving.
pub fn moving(ts: &[&Transfer]) -> bool {
    ts.iter().any(|t| t.finished.is_none())
}

/// How far it is, 0 to 1.
pub fn fraction(t: &Transfer) -> f32 {
    if t.finished.is_some() && t.failed.is_none() || t.total == 0 {
        return 1.0;
    }
    (t.done as f64 / t.total as f64).clamp(0.0, 1.0) as f32
}

/// Its percentage, a whole number, 100 only once it is all here.
pub fn percent(t: &Transfer) -> u32 {
    if t.finished.is_some() && t.failed.is_none() {
        return 100;
    }
    ((fraction(t) * 100.0).floor() as u32).min(99)
}

/// Of several, together: by bytes.
pub fn percent_of(ts: &[&Transfer]) -> u32 {
    let total: u64 = ts.iter().map(|t| t.total).sum();
    if total == 0 || !moving(ts) {
        return 100;
    }
    let done: u64 = ts
        .iter()
        .map(|t| {
            if t.finished.is_some() {
                t.total
            } else {
                t.done
            }
        })
        .sum();
    ((done as f64 / total as f64 * 100.0).floor() as u32).min(99)
}

/// Its files here and checked, of all.
pub fn files_here(t: &Transfer) -> (usize, usize) {
    let here = t
        .files
        .iter()
        .filter(|f| f.state == FileState::Done)
        .count();
    (here, t.files.len())
}

/// The longest wait of several: until all are here.
pub fn left_of(ts: &[&Transfer]) -> Option<Duration> {
    ts.iter()
        .filter(|t| t.finished.is_none())
        .map(|t| t.left)
        .try_fold(Duration::ZERO, |m, l| l.map(|l| m.max(l)))
        .filter(|_| moving(ts))
}

/// A wait said coarsely, so it settles rather than flickers: "5 s",
/// "25 s", "1 min 10 s", "2 min", "1 h 5 min".
pub fn wait_words(left: Duration) -> String {
    let s = left.as_secs_f64().ceil() as u64;
    match s {
        0..=4 => words::A_FEW_S.text().into(),
        5..=59 => format!("{} s", s.div_ceil(5) * 5),
        60..=179 => {
            let r = s.div_ceil(10) * 10;
            match r % 60 {
                0 => format!("{} min", r / 60),
                x => format!("{} min {x} s", r / 60),
            }
        }
        180..=3599 => format!("{} min", s.div_ceil(60)),
        _ => {
            let m = s.div_ceil(60 * 5) * 5;
            match m % 60 {
                0 => format!("{} h", m / 60),
                x => format!("{} h {x} min", m / 60),
            }
        }
    }
}

/// Bytes said shortly: "205 MB", "1.37 GB".
pub fn bytes_words(n: u64) -> String {
    const K: f64 = 1000.0;
    let n = n as f64;
    if n < K * K {
        format!("{:.0} kB", (n / K).max(1.0))
    } else if n < K * K * K {
        let mb = n / (K * K);
        if mb < 100.0 {
            cad_words::Shown::new(format!("{mb:.1} MB")).to_string()
        } else {
            format!("{mb:.0} MB")
        }
    } else {
        cad_words::Shown::new(format!("{:.2} GB", n / (K * K * K))).to_string()
    }
}

/// The requests moving now, at most the client's streams: a piece of a big
/// file each, or a small file whole.
fn requests(t: &Transfer) -> usize {
    t.files
        .iter()
        .filter(|f| f.state == FileState::Moving)
        .map(|f| match f.pieces.len() {
            0 => 1,
            _ => f.pieces.iter().filter(|p| **p == Piece::Moving).count(),
        })
        .sum::<usize>()
        .min(crate::pdm_link::STREAMS)
}

/// How many requests move now, all transfers together: the mark's lit
/// coffers.
pub fn requests_of(ts: &[&Transfer]) -> usize {
    ts.iter()
        .map(|t| requests(t))
        .sum::<usize>()
        .min(crate::pdm_link::STREAMS)
}

/// The bytes piece `p` of `f` covers, laid as the client lays them: each
/// an equal share but the last.
fn piece_span(f: &crate::pdm_link::FileTransfer, p: usize) -> (u64, u64) {
    let each = f.size.div_ceil(f.pieces.len().max(1) as u64).max(1);
    let from = (each * p as u64).min(f.size);
    (from, (from + each).min(f.size.max(1)))
}

/// How much of piece `p` of `f` has moved, 0 to 1: none where the client
/// did not tell it.
pub fn piece_share(f: &crate::pdm_link::FileTransfer, p: usize) -> f32 {
    let (from, to) = piece_span(f, p);
    let moved = f.moved.get(p).copied().unwrap_or(0);
    (moved as f64 / (to - from).max(1) as f64).clamp(0.0, 1.0) as f32
}

/// A file's pieces as tiles.
pub fn piece_tiles(f: &crate::pdm_link::FileTransfer) -> Vec<Tile> {
    f.pieces
        .iter()
        .enumerate()
        .map(|(k, p)| match p {
            Piece::Checked => Tile::Here,
            Piece::Moving => Tile::Coming(piece_share(f, k)),
            Piece::Waiting => Tile::Waiting,
            Piece::Bad => Tile::Bad,
        })
        .collect()
}

/// The mosaic: `n` tiles, each an `n`th of the bytes, in the files' order, laid
/// column by column by the view. Each tile is the share of its bytes moved: all
/// colour once every byte under it has, light with that share in colour while
/// any byte under it moves, dark before (a piece just started lit whole, eight
/// of them half the bar).
pub fn mosaic(t: &Transfer, n: usize) -> Vec<Tile> {
    if n == 0 {
        return Vec::new();
    }
    if t.finished.is_some() && t.failed.is_none() {
        return vec![Tile::Here; n];
    }
    #[derive(Clone, Copy, PartialEq)]
    enum Run {
        Here,
        Moving,
        Waiting,
        Bad,
    }
    // each stretch of bytes and what it is: a piece's moved bytes, then
    // those still to move, or a file whole
    let mut stretches: Vec<(u64, u64, Run)> = Vec::new();
    let mut at = 0u64;
    let moving = |from: u64, to: u64, moved: u64, out: &mut Vec<(u64, u64, Run)>| {
        let mid = (from + moved).min(to);
        if mid > from {
            out.push((from, mid, Run::Here));
        }
        if to > mid {
            out.push((mid, to, Run::Moving));
        }
    };
    for f in &t.files {
        let size = f.size.max(1);
        if f.pieces.is_empty() || f.state == FileState::Done {
            match f.state {
                FileState::Done => stretches.push((at, at + size, Run::Here)),
                FileState::Moving | FileState::Checking => {
                    moving(at, at + size, f.done, &mut stretches)
                }
                FileState::Waiting => stretches.push((at, at + size, Run::Waiting)),
                FileState::Failed => stretches.push((at, at + size, Run::Bad)),
            }
        } else {
            for (k, p) in f.pieces.iter().enumerate() {
                let (a, b) = piece_span(f, k);
                let (from, to) = (at + a, at + b);
                match p {
                    Piece::Checked => stretches.push((from, to, Run::Here)),
                    Piece::Moving => moving(
                        from,
                        to,
                        f.moved.get(k).copied().unwrap_or(0),
                        &mut stretches,
                    ),
                    Piece::Waiting => stretches.push((from, to, Run::Waiting)),
                    Piece::Bad => stretches.push((from, to, Run::Bad)),
                }
            }
        }
        at += size;
    }
    let total = at.max(1);
    let mut out = Vec::with_capacity(n);
    let mut s = 0;
    for k in 0..n {
        let (from, to) = (
            total * k as u64 / n as u64,
            (total * (k as u64 + 1) / n as u64).max(total * k as u64 / n as u64 + 1),
        );
        let (mut here, mut flying, mut bad) = (0u64, false, false);
        let mut j = s;
        while j < stretches.len() && stretches[j].0 < to {
            let (a, b, run) = stretches[j];
            let over = b.min(to).saturating_sub(a.max(from));
            if over > 0 {
                match run {
                    Run::Here => here += over,
                    Run::Moving => flying = true,
                    Run::Waiting => {}
                    Run::Bad => bad = true,
                }
            }
            if b <= to {
                j += 1;
            } else {
                break;
            }
        }
        s = j;
        let share = here as f32 / (to - from) as f32;
        out.push(if bad {
            Tile::Bad
        } else if share >= 1.0 {
            Tile::Here
        } else if flying {
            Tile::Coming(share)
        } else if share >= 0.5 {
            Tile::Here
        } else {
            Tile::Waiting
        });
    }
    out
}

/// The transfer sending `item` (a commit's), the newest of those showing.
pub fn sending<'a>(ts: &[&'a Transfer], item: ItemId) -> Option<&'a Transfer> {
    ts.iter()
        .rev()
        .find(|t| t.direction == Direction::Up && t.files.iter().any(|f| f.item == item))
        .copied()
}

impl crate::app_state::AppState {
    /// `debug.pdm_transfers {"show"}` (scripts): transfers as the
    /// client would tell them, each open's item opening in its tab, to look at what
    /// the app draws mid-transfer, which a script waiting for the app to
    /// be idle never sees: "two" (two opens at once), "one_done" (one
    /// here while the other goes on), "stopped" (a piece bad every try),
    /// "tree" (the Add's tree's first items going up), "none" (cleared).
    pub(crate) fn harness_transfers(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<(), cad_words::Text> {
        use crate::pdm_link::{FileTransfer, Transfers};
        use pdm_protocol::VersionId;
        let show = args
            .get("show")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("two");
        let now = Instant::now();
        let id = |n: u128| uuid::Uuid::from_u128(0x7a5f_0000_0000_0000_0000_0000_0000_0000 + n);
        // an assembly: its own file, one big file in pieces, others whole
        let assembly = |base: u128,
                        name: &str,
                        big: (&str, u64, usize, usize),
                        small: usize,
                        small_done: usize,
                        small_moving: usize| {
            let item = ItemId(id(base));
            let mut files = vec![FileTransfer {
                item,
                version: VersionId(id(base + 1)),
                title: name.to_owned(),
                name: String::new(),
                size: 2 << 20,
                done: 2 << 20,
                state: FileState::Done,
                pieces: Vec::new(),
                moved: Vec::new(),
            }];
            let (title, mb, checked, moving) = big;
            let n = (mb as usize).div_ceil(8);
            let pieces: Vec<Piece> = (0..n)
                .map(|k| {
                    if k < checked {
                        Piece::Checked
                    } else if k < checked + moving {
                        Piece::Moving
                    } else {
                        Piece::Waiting
                    }
                })
                .collect();
            // each piece moving part way, a different share each
            let moved: Vec<u64> = pieces
                .iter()
                .enumerate()
                .map(|(k, p)| match p {
                    Piece::Checked => 8 << 20,
                    Piece::Moving => (8 << 20) * (15 + (k as u64 * 37) % 80) / 100,
                    _ => 0,
                })
                .collect();
            files.push(FileTransfer {
                item: ItemId(id(base + 2)),
                version: VersionId(id(base + 3)),
                title: title.to_owned(),
                name: String::new(),
                size: mb << 20,
                done: moved.iter().sum(),
                state: if moving > 0 {
                    FileState::Moving
                } else {
                    FileState::Waiting
                },
                pieces,
                moved,
            });
            for k in 0..small {
                let size = (300 + (k as u64 * 7919) % 2700) << 10;
                let state = if k < small_done {
                    FileState::Done
                } else if k < small_done + small_moving {
                    FileState::Moving
                } else {
                    FileState::Waiting
                };
                files.push(FileTransfer {
                    item: ItemId(id(base + 10 + k as u128)),
                    version: VersionId(id(base + 5000 + k as u128)),
                    title: [
                        words::M8_BOLT.text(),
                        words::WASHER.text(),
                        words::SEAL_RING.text(),
                        words::BEARING.text(),
                        words::SHAFT.text(),
                        words::BRACKET.text(),
                    ][k % 6]
                        .to_owned(),
                    name: String::new(),
                    size,
                    done: match state {
                        FileState::Done => size,
                        FileState::Moving => size * (1 + k as u64 % 4) / 5,
                        _ => 0,
                    },
                    state,
                    pieces: Vec::new(),
                    moved: Vec::new(),
                });
            }
            let total = files.iter().map(|f| f.size).sum();
            let done = files.iter().map(|f| f.done).sum();
            (
                item,
                Transfer {
                    id: base as u64,
                    direction: Direction::Down,
                    files,
                    total,
                    done,
                    rate: Some(14.2e6),
                    left: None,
                    // begun a while ago: told, it opens the popover as a
                    // real one going on would
                    started: now.checked_sub(Duration::from_secs(2)).unwrap_or(now),
                    finished: None,
                    failed: None,
                },
            )
        };
        let (pump, mut a) = assembly(
            1_000,
            words::PUMP_ASSEMBLY.text(),
            (words::VOLUTE_CASING.text(), 300, 20, 4),
            380,
            10,
            2,
        );
        let (gear, mut b) = assembly(
            100_000,
            words::GEARBOX_ASSEMBLY.text(),
            (words::GEAR_HOUSING.text(), 120, 6, 2),
            230,
            7,
            0,
        );
        a.left = Some(Duration::from_secs(118));
        b.left = Some(Duration::from_secs(80));
        // the Add's tree going: a few of its items part way
        // up, as no script waiting for the app to be idle would see them
        if show == "tree" {
            return self.harness_tree_transfers();
        }
        let list = match show {
            "none" => Vec::new(),
            "one_done" => {
                for f in &mut b.files {
                    f.done = f.size;
                    f.state = FileState::Done;
                    f.pieces.iter_mut().for_each(|p| *p = Piece::Checked);
                }
                b.done = b.total;
                b.finished = Some(now);
                b.left = Some(Duration::ZERO);
                a.left = Some(Duration::from_secs(25));
                vec![a, b]
            }
            "stopped" => {
                if let Some(f) = a.files.get_mut(1) {
                    f.state = FileState::Failed;
                    if let Some(p) = f.pieces.get_mut(21) {
                        *p = Piece::Bad;
                    }
                }
                a.failed = Some(words::A_PIECE_OF_VOLUTE_CASING_CAME.text().into());
                a.finished = Some(now);
                vec![a]
            }
            _ => vec![a, b],
        };
        self.drop_fetches();
        self.pdm.docs.opening.clear();
        for x in &list {
            if x.finished.is_none() || show == "one_done" {
                let item = if x.id == 1_000 { pump } else { gear };
                self.pdm.docs.opening.insert(item);
                let fetch = crate::files::Fetch {
                    item,
                    version: None,
                    line: None,
                    from: self.shown_tab(),
                    asked: x.started,
                    stop: Default::default(),
                };
                let title = x.files[0].title.clone();
                self.open_fetch_tab(fetch, title, pdm_protocol::ItemKind::Assembly);
            }
        }
        self.pdm_transfers_told(Transfers { list });
        Ok(())
    }
}
