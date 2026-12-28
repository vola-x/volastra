//! Windows on the screen: opening the primary and every
//! window a tab is pulled out into, carrying out what the state asks of
//! them ([`WinRequest`]), and where they are on the screen for a tab being
//! dragged ([`layout`]).
//!
//! Screen points here are global, top-left origin: AppKit's (bottom-left
//! origin) flipped by the first screen's height, so one point means one
//! place across every display. gpui places a window relative to a
//! display, so a window carried by a tab is moved through AppKit itself.

use crate::app_state::AppState;
use crate::shell::Workspace;
use crate::tab_drag::{Layout, Rect};
use crate::windows::{WinId, WinRequest};
use cad_brand::app;
use cad_words::ui::window_shell as words;
use gpui::{
    App, AppContext as _, Bounds, Entity, Pixels, TitlebarOptions, WindowBounds, WindowHandle,
    WindowOptions, point, px, size,
};
use std::cell::{Cell, RefCell};

/// A window open on the screen.
struct Open {
    id: WinId,
    handle: WindowHandle<Workspace>,
    #[cfg(target_os = "macos")]
    native: Option<objc2::rc::Retained<objc2_app_kit::NSWindow>>,
}

thread_local! {
    static OPEN: RefCell<Vec<Open>> = const { RefCell::new(Vec::new()) };
    /// Windows go where no screen is (the harness, `--offscreen`).
    static OFFSCREEN: Cell<bool> = const { Cell::new(false) };
}

/// Every window off the screens from now on (`--offscreen`).
pub fn set_offscreen(on: bool) {
    OFFSCREEN.with(|o| o.set(on));
}

fn offscreen() -> bool {
    OFFSCREEN.with(Cell::get)
}

/// Where the windows are while the harness films them off-screen (`film`): a screen of the film's own, so a tab dragged out carries
/// its window under the filmed pointer as it does on a real one.
#[cfg(feature = "harness")]
pub(crate) mod stage {
    use super::{Rect, RefCell, WinId};

    #[derive(Clone, Copy, Debug)]
    pub(crate) struct Placed {
        pub(crate) id: WinId,
        /// Its frame on the film's screen, logical pixels.
        pub(crate) at: Rect,
        pub(crate) alpha: f32,
    }

    thread_local! {
        /// Back to front; `None` while nothing is filmed.
        static STAGE: RefCell<Option<Vec<Placed>>> = const { RefCell::new(None) };
    }

    pub(crate) fn set(windows: Option<Vec<Placed>>) {
        STAGE.with(|s| *s.borrow_mut() = windows);
    }

    /// The windows on it, back to front.
    pub(crate) fn windows() -> Vec<Placed> {
        STAGE.with(|s| s.borrow().clone().unwrap_or_default())
    }

    pub(super) fn on() -> bool {
        STAGE.with(|s| s.borrow().is_some())
    }

    /// Changes window `id`, if it is on it.
    pub(crate) fn change(id: WinId, f: impl FnOnce(&mut Placed)) {
        STAGE.with(|s| {
            if let Some(p) = s.borrow_mut().iter_mut().flatten().find(|p| p.id == id) {
                f(p);
            }
        });
    }

    pub(super) fn add(id: WinId, at: Rect) {
        STAGE.with(|s| {
            if let Some(all) = s.borrow_mut().as_mut() {
                all.push(Placed { id, at, alpha: 1.0 });
            }
        });
    }

    pub(super) fn remove(id: WinId) {
        STAGE.with(|s| {
            if let Some(all) = s.borrow_mut().as_mut() {
                all.retain(|p| p.id != id);
            }
        });
    }

    /// In front of the others.
    pub(crate) fn raise(id: WinId) {
        STAGE.with(|s| {
            if let Some(all) = s.borrow_mut().as_mut()
                && let Some(i) = all.iter().position(|p| p.id == id)
            {
                let p = all.remove(i);
                all.push(p);
            }
        });
    }
}

/// The title bar's height at Regular density; `kit::dense` scales it.
pub const TITLE_BAR: f32 = 42.;

/// The traffic lights' left edge.
const LIGHTS_X: f32 = 14.;

/// The close button's height until the window's own is read (14 pt on
/// macOS 26, as AppKit reports it).
const LIGHT_H: f32 = 14.;

/// Where the traffic lights go: centred down the title bar at the density
/// in use. gpui puts the close button's top `y` below the
/// window's top (it makes AppKit's title bar `y` + button + `y` tall), so
/// `y` is half of what the bar has beyond the button, on the pixel grid.
fn lights_at(button: f32, scale: f32) -> gpui::Point<Pixels> {
    let y = ((crate::kit::dense_f(TITLE_BAR) - button) / 2.).max(0.);
    point(px(LIGHTS_X), px((y * scale).round() / scale))
}

/// Keeps the traffic lights centred in the title bar, in each window as it
/// draws: put on its first frame, by the close button's own height, and
/// again when Settings' Density changes the bar's. `placed` is the bar's
/// height they were last put for. The fixed y they had put them 4 pt below
/// the middle of a Compact bar.
pub fn follow_lights(window: &gpui::Window, cx: &mut App, placed: &mut Option<f32>) {
    #[cfg(target_os = "macos")]
    {
        let bar = crate::kit::dense_f(TITLE_BAR);
        if *placed == Some(bar) {
            return;
        }
        *placed = Some(bar);
        // after the draw: AppKit lays out its title bar's buttons again
        window.defer(cx, |window, _| {
            let button = native::light_height(window).unwrap_or(LIGHT_H);
            window.set_traffic_light_position(lights_at(button, window.scale_factor()));
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, cx, placed);
}

/// A window's options: its title bar ours (the tabs, the search), the
/// traffic lights in its left 76 px ([`follow_lights`] centres them once
/// it draws). Its drag too: AppKit's moved the window from a tab pressed,
/// which could then never be dragged out (`shell::moves_window` moves it
/// instead).
pub fn options(bounds: Bounds<Pixels>, focus: bool) -> WindowOptions {
    WindowOptions {
        focus,
        app_owns_titlebar_drag: true,
        // Linux finds the window's icon by this (app_icon.rs)
        app_id: Some(crate::app_icon::APP_ID.to_owned()),
        ..WindowOptions::new()
    }
    .titlebar(Some(TitlebarOptions {
        title: Some(app!().into()),
        appears_transparent: true,
        traffic_light_position: Some(lights_at(LIGHT_H, 2.)),
    }))
    .window_bounds(Some(WindowBounds::Windowed(bounds)))
}

/// Where a window of `window_size` opens: centred on the screen, or where
/// no screen is when off screen (gpui-ce's VisualTestAppContext's trick:
/// a real window the compositor still renders).
pub fn bounds(window_size: gpui::Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    if offscreen() {
        Bounds {
            origin: point(px(-10000.0), px(-10000.0)),
            size: window_size,
        }
    } else {
        Bounds::centered(None, window_size, cx)
    }
}

/// Keeps a window opened as `id`, its native window found for its place.
pub fn register(id: WinId, handle: WindowHandle<Workspace>, cx: &mut App) {
    #[cfg(target_os = "macos")]
    let native = handle
        .update(cx, |_, window, _| native_of(window))
        .ok()
        .flatten();
    #[cfg(not(target_os = "macos"))]
    let _ = cx;
    OPEN.with(|o| {
        o.borrow_mut().push(Open {
            id,
            handle,
            #[cfg(target_os = "macos")]
            native,
        })
    });
}

fn handle_of(id: WinId) -> Option<WindowHandle<Workspace>> {
    OPEN.with(|o| o.borrow().iter().find(|w| w.id == id).map(|w| w.handle))
}

/// The window open as `id`, for the harness.
pub fn handle(id: WinId) -> Option<WindowHandle<Workspace>> {
    handle_of(id)
}

/// Opens window `id` for `state`, as large as the window it came from,
/// its top left at `at` on the screen, else a little below and right of
/// that one.
fn open(
    state: &Entity<AppState>,
    id: WinId,
    at: Option<(f32, f32)>,
    like: Option<(f32, f32)>,
    cx: &mut App,
) {
    // as large as the window it came from, as that one last drew
    let from = state.read(cx).windows.front;
    let window_size = {
        let sizes = state.read(cx).windows.sizes.borrow();
        like.or_else(|| sizes.get(&WinId::PRIMARY).copied())
            .map_or(size(px(1400.0), px(900.0)), |(w, h)| size(px(w), px(h)))
    };
    let place = at.or_else(|| frame(from).map(|f| (f.x + 40.0, f.y + 40.0)));
    let bounds = bounds(window_size, cx);
    let state_for = state.clone();
    let made = cx.open_window(options(bounds, !offscreen()), move |window, cx| {
        cx.new(|cx| Workspace::new(state_for.clone(), id, window, cx))
    });
    match made {
        Ok(handle) => {
            register(id, handle, cx);
            #[cfg(feature = "harness")]
            if stage::on() {
                let (x, y) = place
                    .or_else(|| frame(WinId::PRIMARY).map(|f| (f.x + 40.0, f.y + 40.0)))
                    .unwrap_or_default();
                let (w, h) = (f32::from(window_size.width), f32::from(window_size.height));
                stage::add(id, Rect::new(x, y, w, h));
            }
            if let Some(at) = place.filter(|_| !offscreen()) {
                outside_update(cx, move || move_to(id, at));
            }
        }
        Err(e) => {
            log::error!("could not open a window: {e:#}");
            state.update(cx, |s, cx| {
                s.window_gone(id);
                s.say_status(words::THE_WINDOW_COULD_NOT_OPEN, true);
                cx.notify();
            });
        }
    }
}

/// Carries out what the state asked of the windows.
pub fn pump(state: &Entity<AppState>, cx: &mut App) {
    let requests = state.update(cx, |s, _| s.take_window_requests());
    for r in requests {
        match r {
            WinRequest::Open { id, at, size } => open(state, id, at, size, cx),
            WinRequest::Close(id) => {
                if id.is_primary() {
                    continue;
                }
                if let Some(h) = handle_of(id) {
                    let _ = h.update(cx, |_, window, _| window.remove_window());
                }
                OPEN.with(|o| o.borrow_mut().retain(|w| w.id != id));
                #[cfg(feature = "harness")]
                stage::remove(id);
                state.update(cx, |s, cx| {
                    s.window_gone(id);
                    cx.notify();
                });
            }
            WinRequest::Activate(id) => {
                #[cfg(feature = "harness")]
                stage::raise(id);
                if let Some(h) = handle_of(id) {
                    let _ = h.update(cx, |_, window, _| window.activate());
                }
            }
            WinRequest::ActivateWith { id, token } => {
                if let Some(h) = handle_of(id) {
                    let _ = h.update(cx, |_, window, _| {
                        // the token first, which a desktop that keeps to
                        // them needs; then the window asks as it would have,
                        // as a token refused is never said (gpui answers
                        // only that the request went: Hyprland ignored a
                        // stale one, and the window stayed behind)
                        window.activate_with_token(&token);
                        window.activate();
                    });
                }
            }
            WinRequest::MoveTo { id, at } => outside_update(cx, move || move_to(id, at)),
            WinRequest::Fade { id, alpha } => fade(id, alpha),
        }
    }
}

/// Runs `f` once the update running now is over. AppKit tells a window it
/// moved while it is moved (`windowDidMove`), and gpui, still in the update
/// that moved it, cannot take that: it logged "RefCell already borrowed"
/// and missed where the window had gone (its display, its scale).
fn outside_update(cx: &App, f: impl FnOnce() + 'static) {
    cx.foreground_executor().spawn(async move { f() }).detach();
}

/// Every window's frame on the screen and its strip as last drawn, front
/// to back: what a dragged tab is over.
pub fn layout(state: &AppState) -> Layout {
    let strips = state.windows.strips.borrow();
    // where no window's place on the screen is known (off the Mac), the
    // one dragged from is taken to be at the screen's corner, its own
    // points the screen's: a tab still goes along its strip and out into a
    // window of its own, if onto no other window's strip
    let from = state.windows.drag.as_ref().map(|d| d.from);
    let corner = |id: WinId| {
        let sizes = state.windows.sizes.borrow();
        let (w, h) = sizes.get(&id).copied()?;
        (Some(id) == from).then(|| Rect::new(0.0, 0.0, w, h))
    };
    let mut windows: Vec<(WinId, Rect, crate::tab_drag::Strip)> = state
        .windows
        .ids()
        .into_iter()
        .filter_map(|id| {
            let at = frame(id).or_else(|| corner(id))?;
            Some((id, at, strips.get(&id).cloned().unwrap_or_default()))
        })
        .collect();
    let order = &state.windows.z;
    windows.sort_by_key(|w| order.iter().position(|o| *o == w.0).unwrap_or(usize::MAX));
    Layout { windows }
}

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2_app_kit::{NSEvent, NSScreen, NSView, NSWindow, NSWindowButton};
    use objc2_foundation::NSPoint;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    /// How tall AppKit makes the close button, so the traffic lights centre
    /// in the title bar whatever the macOS (`follow_lights`).
    pub(super) fn light_height(window: &gpui::Window) -> Option<f32> {
        let close = native_of(window)?.standardWindowButton(NSWindowButton::CloseButton)?;
        Some(close.frame().size.height as f32)
    }

    /// The first screen's height: AppKit's y flips by it.
    fn top() -> f64 {
        let Some(mtm) = MainThreadMarker::new() else {
            return 0.0;
        };
        NSScreen::screens(mtm)
            .firstObject()
            .map_or(0.0, |s| s.frame().size.height)
    }

    pub(super) fn native_of(window: &gpui::Window) -> Option<Retained<NSWindow>> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::AppKit(h) = handle.as_raw() else {
            return None;
        };
        // SAFETY: an AppKit handle's view is an NSView, alive while the
        // window is, on the main thread this runs on
        let view: &NSView = unsafe { h.ns_view.cast::<NSView>().as_ref() };
        view.window()
    }

    fn with_native<T>(id: WinId, f: impl FnOnce(&NSWindow) -> T) -> Option<T> {
        OPEN.with(|o| {
            o.borrow()
                .iter()
                .find(|w| w.id == id)
                .and_then(|w| w.native.as_deref().map(f))
        })
    }

    /// The window's content at `size`. AppKit fits a titled window's
    /// height to the main screen's visible area as it opens it, wherever it
    /// is put: on a laptop's own screen (looking 1512 x 982) a 1920 x 1080
    /// window came out 886 high, and setting the size once it is open keeps
    /// it as asked.
    pub(super) fn hold_size(id: WinId, size: gpui::Size<Pixels>) {
        with_native(id, |w| {
            w.setContentSize(objc2_foundation::NSSize::new(
                f64::from(size.width),
                f64::from(size.height),
            ))
        });
    }

    pub(super) fn frame(id: WinId) -> Option<Rect> {
        let top = top();
        with_native(id, |w| {
            let f = w.frame();
            Rect::new(
                f.origin.x as f32,
                (top - f.origin.y - f.size.height) as f32,
                f.size.width as f32,
                f.size.height as f32,
            )
        })
    }

    pub(super) fn move_to(id: WinId, at: (f32, f32)) {
        // a window off the screens stays off them (the harness)
        if offscreen() {
            return;
        }
        let top = top();
        with_native(id, |w| {
            w.setFrameTopLeftPoint(NSPoint::new(at.0 as f64, top - at.1 as f64))
        });
    }

    pub(super) fn fade(id: WinId, alpha: f32) {
        with_native(id, |w| w.setAlphaValue(alpha as f64));
    }

    pub(super) fn pointer() -> (f32, f32) {
        let p = NSEvent::mouseLocation();
        (p.x as f32, (top() - p.y) as f32)
    }
}

#[cfg(target_os = "macos")]
use native::native_of;

/// A window's frame on the screen, or on the film's while one is recorded.
fn frame(id: WinId) -> Option<Rect> {
    #[cfg(feature = "harness")]
    if stage::on() {
        return stage::windows().iter().find(|p| p.id == id).map(|p| p.at);
    }
    #[cfg(target_os = "macos")]
    return native::frame(id);
    #[cfg(not(target_os = "macos"))]
    None
}

fn move_to(id: WinId, at: (f32, f32)) {
    #[cfg(feature = "harness")]
    stage::change(id, |p| (p.at.x, p.at.y) = at);
    #[cfg(target_os = "macos")]
    native::move_to(id, at);
    #[cfg(not(target_os = "macos"))]
    let _ = (id, at);
}

fn fade(id: WinId, alpha: f32) {
    #[cfg(feature = "harness")]
    stage::change(id, |p| p.alpha = alpha);
    #[cfg(target_os = "macos")]
    native::fade(id, alpha);
    #[cfg(not(target_os = "macos"))]
    let _ = (id, alpha);
}

/// An off-screen window (the harness, `--offscreen`) at the size asked for,
/// whatever screen is the main one: a script's clicks in sketch or model
/// coordinates land where the view's zoom puts them, and a snap's reach is
/// pixels, so the same script built other geometry in a window cut to a
/// smaller screen (geometry-flows' answers moved by a snap's reach).
#[cfg(target_os = "macos")]
pub fn hold_offscreen_size(id: WinId, size: gpui::Size<Pixels>) {
    if offscreen() {
        native::hold_size(id, size);
    }
}

/// Films are made on a Mac (`film`'s encoder is its), so nothing here.
#[cfg(all(feature = "harness", not(target_os = "macos")))]
pub fn hold_offscreen_size(_: WinId, _: gpui::Size<Pixels>) {}

#[cfg(target_os = "macos")]
/// The pointer on the screen.
pub fn pointer() -> (f32, f32) {
    native::pointer()
}

#[cfg(not(target_os = "macos"))]
pub fn pointer() -> (f32, f32) {
    (0.0, 0.0)
}

/// A window's frame on the screen, for the shell.
pub fn frame_of(id: WinId) -> Option<Rect> {
    frame(id)
}
