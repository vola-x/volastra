//! Records the app to a film, off-screen, as a harness script plays: `{"film": "out.mkv"}` starts it, `{"film": false}` ends it.
//!
//! The app is stepped, not watched: its clock ([`crate::clock`]) moves on one
//! frame, the pointer moves along its way, the window draws and is read back at
//! device scale, and the next frame waits for that. So the picture never
//! stutters because capturing it is slow, and the time shown is still true:
//!
//! - a kernel's answer is taken once as much of the film has passed as the job
//!   really ran (`KernelWorker::next_answer`), and the film never runs ahead of
//!   a job not answered yet;
//! - a frame that held the window longer than a frame lasts (a command, a
//!   tick, its drawing) keeps the picture before it for as long.
//!
//! What it cannot show true is what a graphics card slower than a frame would
//! do; the time a frame took to draw and read back is in the notes.
//!
//! Its screen is as large as the first window unless the script says larger,
//! and every window open is on it (`window_shell::stage`, `film_picture`):
//! `place` moves and sizes them, a tab dragged out carries its window under
//! the pointer, `window` says which one the steps after it are in.
//!
//! The pointer is not in the picture. Where it is, and the zooms the script asks
//! for, are written beside the film (`out.film.json`), a line a frame, for what
//! puts them on.

use crate::app_state::AppState;
use crate::film_picture::{Layer, compose};
use crate::harness::runner::{WINDOW, mouse_events, named, resolve};
use crate::harness::{Context as _, FilmTo, HarnessError, Mouse, Result, Step, Target};
use crate::shell::Workspace;
use crate::tab_drag::Rect;
use crate::window_shell::{self, stage};
use crate::windows::WinId;
use cad_commands::CommandHandler;
use gpui::{
    AppContext, AsyncApp, Entity, KeyDownEvent, Keystroke, MouseExitEvent, MouseMoveEvent,
    PlatformInput, WindowHandle, point, px,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::{Duration, Instant};

/// Frames a second.
const RATE: u32 = 60;

/// How long a film waits for the app to come to rest before it gives up, in
/// frames (two minutes).
const PATIENCE: usize = 120 * RATE as usize;

macro_rules! fail {
    ($($t:tt)*) => { HarnessError::new(format!($($t)*)) };
}

/// A window on its way to a place and size.
struct Going {
    id: WinId,
    from: Rect,
    to: Rect,
    /// The frame it left on, and how many it takes.
    left: u64,
    takes: u64,
}

/// Slowly off, quickest halfway, slowly in.
fn ease(t: f32) -> f32 {
    t * t * t * (10.0 + t * (6.0 * t - 15.0))
}

pub(crate) struct Film {
    path: PathBuf,
    ffmpeg: Child,
    /// Pictures on their way to the encoder, each with how many frames it
    /// shows; a few at most, so a slow encoder holds the film, not the memory.
    frames: Option<SyncSender<(Arc<Vec<u8>>, u64)>>,
    writer: Option<std::thread::JoinHandle<std::io::Result<()>>>,
    size: (u32, u32),
    scale: f32,
    start: Instant,
    /// Frames shown so far: the film's time.
    shown: u64,
    last: Arc<Vec<u8>>,
    drawn_at: Instant,
    pointer: [f32; 2],
    pressed: bool,
    ground: [u8; 3],
    going: Vec<Going>,
    /// What the camera is going to show, and each window's corners and
    /// lights on their way (`Layer::dress`): from, to, the frame it left on,
    /// how many it takes.
    camera: Rect,
    dress: HashMap<WinId, (f32, f32, u64, u64)>,
    /// The size each window was last given.
    given: HashMap<WinId, (f32, f32)>,
    /// The window the pointer was last over, and the one a button went down
    /// in, which hears the pointer until it is let go.
    over: Option<WinId>,
    grabbed: Option<WinId>,
    /// Where that window was then: a script's points while it is held are
    /// measured from there, not from a window the pointer is carrying.
    grabbed_at: Rect,
    /// The pointer a frame: x, y, whether a button is down.
    track: Vec<Value>,
    zooms: Vec<Value>,
    holds: Vec<Value>,
    waits: Vec<Value>,
    /// What the script does with the pointer and the keys, for a page that
    /// stops the film at each and waits for its reader to do it: `from` the
    /// frame the app was at rest on before, `press` the one it hears it on.
    acts: Vec<Value>,
    /// How long each frame took to draw on the graphics card and read back.
    reads: Vec<f64>,
    pace: Option<u64>,
}

impl Film {
    pub(crate) fn start(cx: &mut AsyncApp, state: &Entity<AppState>, to: &FilmTo) -> Result<Self> {
        let path = &to.path;
        let window = window_shell::handle(WinId::PRIMARY).context("the first window")?;
        let (own, scale) = window
            .update(cx, |_, window, _| {
                (window.viewport_size(), window.scale_factor())
            })
            .context(WINDOW)?;
        let own = (f32::from(own.width), f32::from(own.height));
        let on = to.stage.map_or(own, |[w, h]| (w, h));
        // even, as an encoder needs them
        let even = |v: f32| ((v * scale / 2.0).round() * 2.0) as u32;
        let size = (even(on.0), even(on.1));
        let (ids, front, theme) = state.read_with(cx, |s, _| {
            (s.windows.ids(), s.windows.front, s.theme.ui.border_strong)
        });
        let ground = to
            .ground
            .unwrap_or_else(|| [theme.r, theme.g, theme.b].map(|v| (v * 255.0).round() as u8));
        // the first in the middle, any other already open a step from it
        let mut placed = vec![];
        for (i, id) in ids.into_iter().enumerate() {
            let Some(handle) = window_shell::handle(id) else {
                continue;
            };
            let its = handle
                .update(cx, |_, window, _| window.viewport_size())
                .context(WINDOW)?;
            let step = 40.0 * i as f32;
            placed.push(stage::Placed {
                id,
                at: Rect::new(
                    ((on.0 - own.0) / 2.0 + step).round(),
                    ((on.1 - own.1) / 2.0 + step).round(),
                    f32::from(its.width),
                    f32::from(its.height),
                ),
                alpha: 1.0,
            });
        }
        let given = placed.iter().map(|p| (p.id, (p.at.w, p.at.h))).collect();
        stage::set(Some(placed));
        stage::raise(front);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        }
        // no difference to see and in hardware, so the app has the processor
        // to itself while its frames are timed; lossless would be 100 times
        // the size, a gigabyte every 8 s
        let mut ffmpeg = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(["-f", "rawvideo", "-pix_fmt", "rgba"])
            .args(["-s", &format!("{}x{}", size.0, size.1)])
            .args(["-r", &RATE.to_string(), "-i", "-"])
            .args([
                "-vf",
                "scale=out_color_matrix=bt709:out_range=tv,format=p010le",
                "-c:v",
                "hevc_videotoolbox",
                "-q:v",
                "82",
                "-g",
                "60",
                "-tag:v",
                "hvc1",
            ])
            .args(["-colorspace", "bt709", "-color_primaries", "bt709"])
            .args(["-color_trc", "bt709"])
            .arg(path)
            .stdin(Stdio::piped())
            .spawn()
            .context("start ffmpeg")?;
        let mut pipe = ffmpeg.stdin.take().context("ffmpeg's input")?;
        let (tx, rx) = sync_channel::<(Arc<Vec<u8>>, u64)>(4);
        let writer = std::thread::spawn(move || {
            for (picture, times) in rx {
                for _ in 0..times {
                    pipe.write_all(&picture)?;
                }
            }
            pipe.flush()
        });
        let start = Instant::now();
        crate::clock::film(Some(start));
        let mut film = Self {
            path: path.clone(),
            ffmpeg,
            frames: Some(tx),
            writer: Some(writer),
            size,
            scale,
            start,
            shown: 0,
            last: Arc::new(vec![]),
            drawn_at: start,
            pointer: [on.0 * 0.5, on.1 * 0.6],
            pressed: false,
            ground,
            going: vec![],
            camera: Rect::new(0.0, 0.0, on.0, on.1),
            dress: HashMap::new(),
            given,
            over: None,
            grabbed: None,
            grabbed_at: Rect::default(),
            track: vec![],
            zooms: vec![],
            holds: vec![],
            waits: vec![],
            acts: vec![],
            reads: vec![],
            pace: None,
        };
        film.redress(0);
        film.last = film.picture(cx)?;
        Ok(film)
    }

    fn dressed(&self, id: WinId) -> f32 {
        self.dress.get(&id).map_or(1.0, |&(from, to, left, takes)| {
            let t = (self.shown.saturating_sub(left) as f32 / takes.max(1) as f32).min(1.0);
            from + (to - from) * if takes == 0 { 1.0 } else { ease(t) }
        })
    }

    /// Corners and lights off a window that will fill what the camera shows,
    /// on the others, over `takes` frames.
    fn redress(&mut self, takes: u64) {
        for p in stage::windows() {
            let to = self
                .going
                .iter()
                .find(|g| g.id == p.id)
                .map_or(p.at, |g| g.to);
            let c = self.camera;
            let fills = [to.x - c.x, to.y - c.y, to.w - c.w, to.h - c.h]
                .iter()
                .all(|d| d.abs() < 1.0);
            let want = if fills { 0.0 } else { 1.0 };
            if self.dress.get(&p.id).is_none_or(|d| d.1 != want) {
                let now = self.dressed(p.id);
                self.dress.insert(p.id, (now, want, self.shown, takes));
            }
        }
    }

    /// The film's screen as it is: every window on it read back.
    fn picture(&mut self, cx: &mut AsyncApp) -> Result<Arc<Vec<u8>>> {
        let read = Instant::now();
        let windows = stage::windows();
        let mut layers = vec![];
        for (i, p) in windows.iter().enumerate() {
            let Some(handle) = window_shell::handle(p.id) else {
                continue;
            };
            let image = handle
                .update(cx, |_, window, _| window.render_to_image())
                .context(WINDOW)?
                .with_context(|| format!("read window {}", p.id.0))?;
            // the system makes no window taller than the screen, and says
            // nothing: the gaps round it came out uneven
            let (w, h) = (p.at.w * self.scale, p.at.h * self.scale);
            if (image.width() as f32 - w).abs() > 2.0 || (image.height() as f32 - h).abs() > 2.0 {
                return Err(fail!(
                    "window {} came out {} x {}, not the {} x {} asked for: the screen has no room for it",
                    p.id.0,
                    image.width() as f32 / self.scale,
                    image.height() as f32 / self.scale,
                    p.at.w,
                    p.at.h
                ));
            }
            layers.push(Layer {
                picture: Arc::new(image),
                at: p.at,
                alpha: p.alpha,
                front: i + 1 == windows.len(),
                dress: self.dressed(p.id),
            });
        }
        let lights = crate::kit::dense_f(window_shell::TITLE_BAR) / 2.0;
        let out = compose(self.size, self.scale, self.ground, lights, &layers);
        self.reads.push(read.elapsed().as_secs_f64() * 1e3);
        Ok(out)
    }

    /// Where a window is on the film's screen.
    fn place_of(id: WinId) -> Result<Rect> {
        stage::windows()
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.at)
            .with_context(|| format!("window {} is not on the film", id.0))
    }

    /// The window in front where the pointer is.
    fn under(&self) -> Option<WinId> {
        stage::windows()
            .iter()
            .rev()
            .find(|p| p.at.contains((self.pointer[0], self.pointer[1])))
            .map(|p| p.id)
    }

    /// The pointer in window `id`'s own pixels.
    fn inside(&self, id: WinId) -> Result<gpui::Point<gpui::Pixels>> {
        let at = Self::place_of(id)?;
        Ok(point(
            px(self.pointer[0] - at.x),
            px(self.pointer[1] - at.y),
        ))
    }

    /// Moves the windows on their way on to where they are `ahead` frames
    /// from now, and gives each its size.
    fn go(&mut self, ahead: u64) {
        for g in &self.going {
            let t = match g.takes {
                0 => 1.0,
                n => ((self.shown + ahead - g.left) as f32 / n as f32).min(1.0),
            };
            let s = ease(t);
            let on = |a: f32, b: f32| a + (b - a) * s;
            let at = Rect::new(
                on(g.from.x, g.to.x),
                on(g.from.y, g.to.y),
                on(g.from.w, g.to.w).round(),
                on(g.from.h, g.to.h).round(),
            );
            stage::change(g.id, |p| p.at = at);
        }
        let now = self.shown + ahead;
        self.going.retain(|g| now < g.left + g.takes);
        self.give_sizes();
    }

    fn give_sizes(&mut self) {
        for p in stage::windows() {
            if self.given.insert(p.id, (p.at.w, p.at.h)) != Some((p.at.w, p.at.h)) {
                window_shell::hold_offscreen_size(p.id, gpui::size(px(p.at.w), px(p.at.h)));
            }
        }
    }

    /// Ends the film: the clock is the system's again, the encoder done, the
    /// notes written.
    pub(crate) fn finish(mut self) -> Result<String> {
        crate::clock::film(None);
        stage::set(None);
        drop(self.frames.take());
        if let Some(w) = self.writer.take() {
            w.join()
                .map_err(|_| fail!("the film's writer panicked"))?
                .context("write the film")?;
        }
        let done = self.ffmpeg.wait().context("ffmpeg")?;
        if !done.success() {
            return Err(fail!("ffmpeg ended with {done}"));
        }
        let mut reads = std::mem::take(&mut self.reads);
        reads.sort_by(f64::total_cmp);
        let at = |q: f64| {
            reads
                .get(((reads.len().max(1) - 1) as f64 * q) as usize)
                .copied()
                .unwrap_or_default()
        };
        let notes = json!({
            "rate": RATE,
            "size": [self.size.0, self.size.1],
            "scale": self.scale,
            "zooms": self.zooms,
            "holds": self.holds,
            "waits": self.waits,
            "acts": self.acts,
            "read_ms": {"median": at(0.5), "p95": at(0.95), "most": at(1.0)},
            "pointer": self.track,
        });
        let path = self.path.with_extension("film.json");
        std::fs::write(&path, notes.to_string())
            .with_context(|| format!("write {}", path.display()))?;
        Ok(format!(
            "{} ({:.1} s, {} frames, a frame drawn and read in {:.1} ms)",
            self.path.display(),
            self.shown as f64 / f64::from(RATE),
            self.shown,
            at(0.5)
        ))
    }

    fn time(&self) -> Instant {
        self.start + Duration::from_secs_f64(self.shown as f64 / f64::from(RATE))
    }

    /// One picture shown `times` frames, the pointer where it is.
    fn show(&mut self, picture: Arc<Vec<u8>>, times: u64) -> Result<()> {
        for _ in 0..times {
            self.track.push(json!([
                self.pointer[0],
                self.pointer[1],
                u8::from(self.pressed)
            ]));
        }
        self.shown += times;
        self.frames
            .as_ref()
            .context("the film's encoder")?
            .send((picture, times))
            .context("send a frame to the encoder")
    }

    /// The next frame: `events` reach their windows, the app moves on, draws
    /// and is captured.
    async fn frame(
        &mut self,
        cx: &mut AsyncApp,
        state: &Entity<AppState>,
        events: Vec<(WinId, PlatformInput)>,
    ) -> Result<()> {
        // the app's other tasks: dialogs, windows, what waits for a frame
        cx.background_executor()
            .timer(Duration::from_millis(1))
            .await;
        // never ahead of a job the engine is still at
        let lasts = Duration::from_secs(1) / RATE;
        if state.read_with(cx, |s, _| s.film_unanswered())
            && let Some(rest) = lasts.checked_sub(self.drawn_at.elapsed())
        {
            cx.background_executor().timer(rest).await;
        }
        self.drawn_at = Instant::now();
        crate::clock::film(Some(self.time() + lasts));
        let began = Instant::now();
        self.go(1);
        // one update, so one drawing: gpui's test-support, which the harness
        // is built with, draws a changed window at the end of every update,
        // where the app as shipped draws once a frame
        cx.update(|cx| -> Result<()> {
            for (id, mut event) in events {
                // where the pointer is in it now: a window being carried has
                // moved since the event was made
                let at = self.inside(id)?;
                match &mut event {
                    PlatformInput::MouseMove(e) => e.position = at,
                    PlatformInput::MouseDown(e) => e.position = at,
                    PlatformInput::MouseUp(e) => e.position = at,
                    PlatformInput::MouseExited(e) => e.position = at,
                    PlatformInput::ScrollWheel(e) => e.position = at,
                    _ => {}
                }
                let window = window_shell::handle(id).context(WINDOW)?;
                cx.update_window(window.into(), |_, window, cx| {
                    window.dispatch_event(event, cx);
                })
                .context(WINDOW)?;
            }
            state.update(cx, |s, cx| {
                if s.tick(crate::clock::now()) {
                    cx.notify();
                }
            });
            Ok(())
        })?;
        // one opened just now is as large as it was asked to be
        self.give_sizes();
        let held = began.elapsed();
        let late = (held.as_secs_f64() * f64::from(RATE)).ceil() as u64;
        if late > 1 {
            self.holds
                .push(json!([self.shown, held.as_secs_f64() * 1e3]));
            self.show(self.last.clone(), late - 1)?;
            crate::clock::film(Some(self.time() + lasts));
            self.go(1);
        }
        self.last = self.picture(cx)?;
        self.show(self.last.clone(), 1)
    }

    async fn frames(&mut self, cx: &mut AsyncApp, state: &Entity<AppState>, ms: u64) -> Result<()> {
        let end = self.shown + (ms * u64::from(RATE)).div_ceil(1000);
        while self.shown < end {
            self.frame(cx, state, vec![]).await?;
        }
        Ok(())
    }

    /// Frames until the app is at rest: what a person watches happen before
    /// they go on.
    async fn rest(
        &mut self,
        cx: &mut AsyncApp,
        state: &Entity<AppState>,
        step: usize,
    ) -> Result<()> {
        let from = self.shown;
        for _ in 0..PATIENCE {
            if self.going.is_empty() && !state.read_with(cx, |s, _| s.is_animating()) {
                if self.shown > from {
                    self.waits.push(json!([step, from, self.shown - from]));
                }
                return Ok(());
            }
            self.frame(cx, state, vec![]).await?;
        }
        Err(fail!("step {step}: the app did not come to rest"))
    }

    /// The pointer from where it is to `to` as a hand takes it: off slowly,
    /// quickest halfway, slowly in, on a slight bow. `to` is on the film's
    /// screen; the window under the pointer hears it, or the one it is
    /// pressed in.
    async fn travel(
        &mut self,
        cx: &mut AsyncApp,
        state: &Entity<AppState>,
        to: [f32; 2],
        ms: Option<u64>,
        pressed: Option<gpui::MouseButton>,
        shift: bool,
    ) -> Result<()> {
        let from = self.pointer;
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let far = dx.hypot(dy);
        if far < 0.5 {
            return Ok(());
        }
        let ms = ms.unwrap_or((200.0 + 120.0 * (far / 16.0 + 1.0).log2()) as u64);
        let n = (ms * u64::from(RATE)).div_ceil(1000).max(1);
        // a drag goes straight, so what it makes is what the script says
        let bow = if pressed.is_some() { 0.0 } else { 0.04 };
        // by the film's time, not by frames drawn: a hand does not wait for a
        // slow one
        let start = self.shown;
        loop {
            let t = ((self.shown + 1 - start) as f32 / n as f32).min(1.0);
            let s = ease(t);
            let b = bow * (std::f32::consts::PI * s).sin();
            self.pointer = [from[0] + dx * s - dy * b, from[1] + dy * s + dx * b];
            let modifiers = gpui::Modifiers {
                shift,
                ..Default::default()
            };
            let mut events = vec![];
            let over = self.grabbed.or_else(|| self.under());
            if over != self.over
                && let Some(left) = self.over.filter(|w| Self::place_of(*w).is_ok())
            {
                events.push((
                    left,
                    PlatformInput::MouseExited(MouseExitEvent {
                        position: Default::default(),
                        pressed_button: pressed,
                        modifiers,
                    }),
                ));
            }
            self.over = over;
            if let Some(over) = over {
                events.push((
                    over,
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: Default::default(),
                        pressed_button: pressed,
                        modifiers,
                    }),
                ));
            }
            self.frame(cx, state, events).await?;
            if t >= 1.0 {
                return Ok(());
            }
        }
    }

    /// A button's event where the pointer is now: a press goes to the window
    /// there and brings it to the front, a release to the one pressed.
    async fn button(
        &mut self,
        cx: &mut AsyncApp,
        state: &Entity<AppState>,
        target: WinId,
        event: PlatformInput,
    ) -> Result<()> {
        let id = self.grabbed.unwrap_or(target);
        match &event {
            PlatformInput::MouseDown(_) => {
                stage::raise(id);
                self.grabbed = Some(id);
                self.grabbed_at = Self::place_of(id)?;
                self.pressed = true;
            }
            PlatformInput::MouseUp(_) => {
                self.grabbed = None;
                self.pressed = false;
            }
            _ => {}
        }
        self.frame(cx, state, vec![(id, event)]).await
    }

    /// Plays one step of the script on film, in the window the script is in.
    pub(crate) async fn play(
        &mut self,
        cx: &mut AsyncApp,
        target: WinId,
        window: WindowHandle<Workspace>,
        state: &Entity<AppState>,
        n: usize,
        step: &Step,
    ) -> Result<()> {
        // a point of the script's window on the film's screen
        let held = self.grabbed.map(|_| self.grabbed_at);
        let xy = |t: &Target| match t {
            Target::Window(p) => {
                let at = held.map_or_else(|| Self::place_of(target), Ok)?;
                Ok([p[0] + at.x, p[1] + at.y])
            }
            other => Err(fail!("step {n}: {other:?} is nowhere in the window")),
        };
        match step {
            Step::Wait(ms) => self.frames(cx, state, *ms).await,
            Step::Pace(ms) => {
                self.pace = Some(*ms);
                Ok(())
            }
            Step::Place { windows, ms } => {
                for w in windows {
                    let id = WinId(w.window);
                    let from = Self::place_of(id)?;
                    let [x, y] = w.at.unwrap_or([from.x, from.y]);
                    let [wide, high] = w.size.unwrap_or([from.w, from.h]);
                    self.going.retain(|g| g.id != id);
                    self.going.push(Going {
                        id,
                        from,
                        to: Rect::new(x, y, wide, high),
                        left: self.shown,
                        takes: (ms * u64::from(RATE)).div_ceil(1000),
                    });
                }
                self.redress((ms * u64::from(RATE)).div_ceil(1000));
                if *ms == 0 {
                    self.go(0);
                    // laid out at its new size before anything is found in it
                    self.last = self.picture(cx)?;
                }
                Ok(())
            }
            Step::Zoom { at, scale, ms } => {
                let at = match at {
                    Some(at) => {
                        let moved = Mouse::Move {
                            at: *at,
                            keys: Default::default(),
                            held: false,
                        };
                        match resolve(cx, window, state, &moved)? {
                            Mouse::Move { at, .. } => json!(xy(&at)?),
                            _ => Value::Null,
                        }
                    }
                    None => Value::Null,
                };
                let (w, h) = (
                    self.size.0 as f32 / self.scale,
                    self.size.1 as f32 / self.scale,
                );
                let middle = |i: usize, half: f32| at[i].as_f64().map_or(half, |v| v as f32);
                let (cw, ch) = (w / *scale as f32, h / *scale as f32);
                self.camera = Rect::new(
                    (middle(0, w / 2.0) - cw / 2.0).clamp(0.0, (w - cw).max(0.0)),
                    (middle(1, h / 2.0) - ch / 2.0).clamp(0.0, (h - ch).max(0.0)),
                    cw,
                    ch,
                );
                self.redress((ms * u64::from(RATE)).div_ceil(1000));
                self.zooms
                    .push(json!({"frame": self.shown, "at": at, "scale": scale, "ms": ms}));
                Ok(())
            }
            Step::Command { id, args } => {
                self.rest(cx, state, n).await?;
                state
                    .update(cx, |s, cx| {
                        s.enter_used(target);
                        let spec = s
                            .commands
                            .get(id)
                            .map(|c| c.id)
                            .ok_or_else(|| format!("unknown command `{id}`"))?;
                        let done = s.execute(spec, args.clone()).map_err(|e| e.english());
                        cx.notify();
                        done
                    })
                    .map_err(|e| fail!("step {n} `{id}`: {e}"))?;
                self.frame(cx, state, vec![]).await
            }
            Step::Key(chord) | Step::KeyBusy(chord) => {
                if matches!(step, Step::Key(_)) {
                    self.rest(cx, state, n).await?;
                }
                let pressed = cad_commands::keymap::pressed_on(
                    chord,
                    cad_commands::keymap::Keyboard::current(),
                );
                let keystroke = Keystroke::parse(&pressed)
                    .with_context(|| format!("step {n} key `{chord}`"))?;
                self.acts.push(
                    json!({"do": "key", "key": chord, "from": self.shown, "press": self.shown}),
                );
                let down = PlatformInput::KeyDown(KeyDownEvent {
                    keystroke,
                    is_held: false,
                    prefer_character_input: false,
                });
                self.frame(cx, state, vec![(target, down)]).await
            }
            Step::Type(text) => {
                self.rest(cx, state, n).await?;
                let from = self.shown;
                let mut presses = vec![];
                for ch in text.chars() {
                    presses.push(self.shown);
                    let key = match ch {
                        ' ' => "space".to_owned(),
                        c => c.to_lowercase().to_string(),
                    };
                    let mut keystroke =
                        Keystroke::parse(&key).with_context(|| format!("step {n} type `{ch}`"))?;
                    keystroke.key_char = Some(ch.to_string());
                    keystroke.modifiers.shift = ch.is_uppercase();
                    cx.update_window(window.into(), |_, window, cx| {
                        window.dispatch_keystroke(keystroke, cx)
                    })
                    .context(WINDOW)?;
                    self.frames(cx, state, 110).await?;
                }
                self.acts
                    .push(json!({"do": "type", "text": text, "from": from, "presses": presses}));
                Ok(())
            }
            Step::Mouse(mouse) | Step::MouseBusy(mouse) => {
                if matches!(step, Step::Mouse(_)) {
                    self.rest(cx, state, n).await?;
                }
                let pace = self.pace.take();
                // the control it is on, whole: what a page rings
                let on = match mouse {
                    Mouse::Click { at, .. } => Some(*at),
                    Mouse::Drag { from, .. } => Some(*from),
                    _ => None,
                };
                let rect = match on {
                    Some(Target::On(name, [0.0, 0.0])) => {
                        let (r, at) = (named(cx, window, name)?, Self::place_of(target)?);
                        json!([r.x + at.x, r.y + at.y, r.w, r.h])
                    }
                    _ => Value::Null,
                };
                let from = self.shown;
                let mouse = resolve(cx, window, state, mouse)?;
                match &mouse {
                    Mouse::Move { at, held, .. } => {
                        let held = held.then_some(gpui::MouseButton::Left);
                        self.travel(cx, state, xy(at)?, pace, held, false).await
                    }
                    Mouse::Click {
                        at, button, count, ..
                    } => {
                        self.travel(cx, state, xy(at)?, pace, None, false).await?;
                        self.frames(cx, state, 90).await?;
                        self.acts.push(json!({
                            "do": "click", "at": xy(at)?, "rect": rect, "count": count,
                            "button": format!("{button:?}").to_lowercase(),
                            "from": from, "press": self.shown,
                        }));
                        if self.under() != Some(target) {
                            return Err(fail!("step {n}: another window covers what it clicks"));
                        }
                        for event in mouse_events(&mouse).into_iter().skip(1) {
                            self.button(cx, state, target, event).await?;
                            if self.pressed {
                                self.frames(cx, state, 60).await?;
                            }
                        }
                        Ok(())
                    }
                    Mouse::Drag {
                        from: grip,
                        to,
                        shift,
                        hold,
                        ..
                    } => {
                        self.travel(cx, state, xy(grip)?, None, None, false).await?;
                        self.frames(cx, state, 90).await?;
                        let mut events = mouse_events(&mouse);
                        let up = (!hold).then(|| events.pop()).flatten();
                        let down = events.swap_remove(1);
                        let button = match &down {
                            PlatformInput::MouseDown(e) => e.button,
                            _ => gpui::MouseButton::Left,
                        };
                        let (grip, to) = (xy(grip)?, xy(to)?);
                        let press = self.shown;
                        self.button(cx, state, target, down).await?;
                        self.frames(cx, state, 60).await?;
                        self.travel(cx, state, to, pace, Some(button), *shift)
                            .await?;
                        self.acts.push(json!({
                            "do": "drag", "at": grip, "to": to, "rect": rect,
                            "from": from, "press": press, "there": self.shown,
                        }));
                        if let Some(up) = up {
                            self.frames(cx, state, 60).await?;
                            self.button(cx, state, target, up).await?;
                        }
                        Ok(())
                    }
                    Mouse::Release { at, .. } => {
                        self.travel(
                            cx,
                            state,
                            xy(at)?,
                            pace,
                            Some(gpui::MouseButton::Left),
                            false,
                        )
                        .await?;
                        match mouse_events(&mouse).pop() {
                            Some(up) => self.button(cx, state, target, up).await,
                            None => Ok(()),
                        }
                    }
                    Mouse::Scroll { at, .. } => {
                        self.travel(cx, state, xy(at)?, pace, None, false).await?;
                        let turn = mouse_events(&mouse).pop();
                        let turn = turn.into_iter().map(|e| (target, e)).collect();
                        self.frame(cx, state, turn).await
                    }
                }
            }
            other => Err(fail!("step {n}: {other:?} cannot be filmed")),
        }
    }
}

impl Drop for Film {
    /// A script that failed half way leaves no clock standing still and no
    /// encoder behind.
    fn drop(&mut self) {
        crate::clock::film(None);
        stage::set(None);
        drop(self.frames.take());
        let _ = self.ffmpeg.wait();
    }
}
