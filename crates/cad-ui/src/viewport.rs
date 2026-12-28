//! The 3D viewport as a GPUI view. Each frame it renders the active
//! document's scene into a `WgpuRenderTarget` on GPUI's shared device and
//! returns that target's surface element, so the texture is composited by
//! GPUI with no CPU copy. On top
//! sit the GPUI overlays: plane labels and their context toolbar, the
//! picking prompt, the sketch docks (`sketch_docks`), the view HUD and the
//! clickable navigator. The render is a surface, which ignores rounded
//! clips, so its corners are painted over in the backdrop colour.
//!
//! Pointer input: left click picks, a left drag box-selects (left to
//! right: window, right to left: crossing; Shift adds); the camera's
//! buttons are Settings' (`navigation`: by default middle or right drag
//! orbits, Shift with it pans), the wheel zooms about the cursor; on a
//! trackpad two fingers orbit (stopping when they lift: the flick's
//! momentum is dropped), Shift pans, pinch or Cmd zooms. A right click
//! that does not drag opens the menu, whatever the right button does
//! dragged. Only the first button's release ends a drag: a second one
//! joining or let go while it is held changes what the drag does (a
//! chord). The navigator: click a ball to turn to that view,
//! drag it to orbit.
//!
//! In a sketch: with a tool, a press places a point (and the release of a
//! press-drag places the next, so a rectangle can be dragged out), a
//! right-click ends a chain, then puts the tool down. Without one, a click
//! selects, dragging an entity moves it (the kernel solves as it goes),
//! dragging from empty space box-selects (left to right: window, right to
//! left: crossing), and a right-click opens the menu of what is under the
//! pointer, or the sketch's own on empty space.
//! Cmd held turns off snapping and automatic relations.

use crate::app_state::{AppState, Mode, ModelPick, OpenDocument};
use crate::assets::MONO;
use crate::kit::{OverView as _, TextFit as _, Tooltip, c, command, float_shadow, ic, key_hint};
use crate::sketch_edit::Mods;
use crate::targets::Named as _;
use crate::viewport_scene;
use cad_render::camera::{ScrollGesture, ScrollPhase, StandardView};
use cad_render::overlays::navigator;
use cad_render::{Renderer, RendererConfig};
use cad_sketch::items::SketchItem;
use cad_tools::gesture;
use cad_words::ui::viewport as words;
use glam::DVec3;
use gpui::{
    App, Bounds, Context, CursorStyle, DevicePixels, Entity, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, PathBuilder, Pixels, Point, Render, ScrollDelta,
    StatefulInteractiveElement, Styled, Window, canvas, div, point, px, size,
};
use gpui_ce_wgpu::{WgpuContextHandle, WgpuRenderTarget};
use serde_json::{Value, json};
use std::cell::Cell;
use std::rc::Rc;

/// Navigator geometry, logical pixels.
const NAV_SIZE: f32 = 124.;

/// How far in from the view's right edge the navigator and the display
/// controls beside it reach: what stands at its top centre keeps clear of
/// them.
pub(crate) fn display_room() -> f32 {
    10. + NAV_SIZE + crate::kit::dense_f(crate::part_panels::DISPLAY_BAR_WIDTH) + 12.
}
const NAV_CENTRE: f64 = 62.;
const NAV_RADIUS: f64 = 40.;

#[derive(Clone, Copy, Debug, PartialEq)]
enum DragKind {
    /// Left button on the view: a click unless it moves.
    Click,
    Orbit,
    Pan,
    /// A drag that zooms (`navigation::Action::Zoom`).
    Zoom,
    /// A drag that rolls the picture about the line of sight.
    Roll,
    /// A press of a button that does nothing alone: a second button with
    /// it may make it the camera's, and the right button's click opens
    /// the menu.
    Waiting,
    /// On the navigator: a ball (snaps on release) or the disc.
    Navigator(Option<StandardView>),
    /// Left press in a sketch with a tool: the press placed a point; a
    /// release after moving places the next.
    ToolPress,
    /// Left press in a sketch without a tool, on an entity or not.
    SketchPress(Option<SketchItem>),
    /// Dragging sketch geometry.
    SketchDrag,
    /// Dragging a selection box.
    SketchBox,
    /// Dragging a selection box over the model: faces of
    /// a part, components of an assembly.
    ModelBox,
    /// Dragging a feature tool's handle (the extrude arrow's dot).
    FeatureHandle,
    /// Dragging a handle of the transform gizmo.
    Gizmo,
    /// Dragging a handle of an extension's layer (a seed box's face).
    ExtHandle,
    /// Left press on a floating component of an assembly: a click unless
    /// it moves, then a drag of the component within its mates.
    ComponentPress,
    ComponentDrag,
    /// Dragging a plane's corner handle: a click on its
    /// plane unless it moves.
    PlaneCorner,
    /// A corner of the image the Reference Image tool shows.
    ImageCorner,
    /// Left press on a point of a curve a running tool holds, in Freeform: a click as any (the curve under it picked or
    /// taken out) unless it moves, then a drag of the point.
    CurvePoint(SketchItem),
    /// Dragging that point, inside the tool's step.
    CurveDrag,
    /// Dragging one of Measure's Point to Point points over the model.
    MeasurePoint,
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    kind: DragKind,
    start: Point<Pixels>,
    last: Point<Pixels>,
    moved: bool,
    /// What an orbit turns about: where the press met the model
    /// (`AppState::orbit_pivot`), else the view's centre.
    pivot: Option<DVec3>,
}

/// What `debug.frame_times` asks for: how many frames, and whether the whole
/// window's, as a turn by the mouse draws them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TimeFrames {
    pub frames: u32,
    pub window: bool,
}

/// The window's frames being timed.
struct Turning {
    frames: usize,
    was: cad_render::camera::Camera,
    at: Option<std::time::Instant>,
    took: Vec<f64>,
    work: std::rc::Rc<std::cell::RefCell<Work>>,
}

/// The app's own work for each of the window's frames being timed, from its
/// camera moved to the frame given to the screen: how often the screen takes
/// one says less (a window that is not the front one gets 30 a second).
#[derive(Default)]
struct Work {
    began: Option<std::time::Instant>,
    each: Vec<f64>,
}

pub struct Viewport {
    state: Entity<AppState>,
    /// Which branch it shows beside a merge (`pdm_merge_models`); none:
    /// the view of what is open, and of the merge itself.
    side: Option<cad_protocol::merge::Side>,
    turning: Option<Turning>,
    context: Option<WgpuContextHandle>,
    target: Option<WgpuRenderTarget>,
    renderer: Option<Renderer>,
    /// The element's bounds as laid out last frame (window coordinates).
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The texture to composite, read at paint: a resize renders anew in
    /// prepaint, after the element tree took its children.
    shown: Rc<std::cell::RefCell<Option<gpui::SurfaceSource>>>,
    drag: Option<Drag>,
    /// Pointer position, local to the viewport, while it is inside.
    mouse: Option<Point<Pixels>>,
    /// Where the pointer last moved in the view, in the window's
    /// coordinates; none once it has left. A key pressed or let go is read
    /// there as a move (`modifiers_changed`).
    pointer: Option<Point<Pixels>>,
    /// What the last render lit by the pointer's nearness (a tool's
    /// handles, a pattern's dots): where, how near, and whether it was;
    /// a pointer move redraws when one of them changes, not at every
    /// move (each redrew the whole window).
    hot: Vec<(f64, f64, f64, bool)>,
    nav_ball: Option<(usize, bool)>,
    /// Modifier keys as of the last pointer or modifier event.
    mods: Mods,
    /// Whether a trackpad's fingers are on it: a flick's momentum after
    /// they lift turns nothing.
    scroll: ScrollGesture,
    /// What a two-finger turn turns about, from where the fingers touched
    /// (`AppState::orbit_centre`); none until they touch again.
    scroll_pivot: Option<DVec3>,
    /// The buttons down in the view, in the order pressed: what the
    /// camera's gestures are matched against (`navigation`).
    held: Vec<crate::navigation::Button>,
    /// A button pressed and let go while the first stayed down.
    clicked: Option<crate::navigation::Button>,
    /// The keys held as the first button went down.
    nav_keys: crate::navigation::Keys,
    /// Whether the Script panel's editor had the focus as the button went
    /// down: the press takes it, and the click then writes a query.
    query_click: bool,
    /// Each matcap's image once made (`looks::Matcap::image`).
    matcaps: std::collections::HashMap<cad_render::looks::Matcap, Vec<u8>>,
}

/// A matcap image's side, pixels: smooth at any size a part is drawn.
const MATCAP_SIZE: u32 = 256;

/// Whether `mouse` is within a spot's reach (x, y, reach).
fn is_near(mouse: Option<(f64, f64)>, (x, y, r): (f64, f64, f64)) -> bool {
    mouse.is_some_and(|m| (m.0 - x).hypot(m.1 - y) <= r)
}

/// Whether `mouse` is near a spot of `hot` it was not near when drawn, or
/// no longer near one it was (`Viewport::hot`).
fn hot_changed(hot: &[(f64, f64, f64, bool)], mouse: Option<(f64, f64)>) -> bool {
    hot.iter()
        .any(|&(x, y, r, was)| is_near(mouse, (x, y, r)) != was)
}

/// The standard view a navigator ball turns to.
fn ball_view(axis: usize, positive: bool) -> StandardView {
    match (axis, positive) {
        (0, true) => StandardView::Right,
        (0, false) => StandardView::Left,
        (1, true) => StandardView::Back,
        (1, false) => StandardView::Front,
        (2, true) => StandardView::Top,
        _ => StandardView::Bottom,
    }
}

/// The view a click on `view`'s ball turns to: that view, or, looking from
/// it already, the one opposite (the ball facing you flips the view).
fn ball_target(view: StandardView, now: Option<StandardView>) -> StandardView {
    use StandardView::*;
    if now != Some(view) {
        return view;
    }
    match view {
        Front => Back,
        Back => Front,
        Left => Right,
        Right => Left,
        Top => Bottom,
        Bottom => Top,
        Isometric => Isometric,
    }
}

/// A pointer's button as the camera's settings name it.
pub(crate) fn nav_button(button: MouseButton) -> Option<crate::navigation::Button> {
    use crate::navigation::Button;
    match button {
        MouseButton::Left => Some(Button::Left),
        MouseButton::Middle => Some(Button::Middle),
        MouseButton::Right => Some(Button::Right),
        _ => None,
    }
}

pub(crate) fn nav_keys(m: &gpui::Modifiers) -> crate::navigation::Keys {
    crate::navigation::Keys {
        shift: m.shift,
        ctrl: m.control,
        alt: m.alt,
        cmd: m.platform,
    }
}

/// The drag that does `action`.
fn camera_kind(action: crate::navigation::Action) -> DragKind {
    use crate::navigation::Action;
    match action {
        Action::Orbit => DragKind::Orbit,
        Action::Pan => DragKind::Pan,
        Action::Zoom => DragKind::Zoom,
        Action::Roll => DragKind::Roll,
    }
}

/// Whether a drag is the camera's, or waits to be.
fn is_camera(kind: DragKind) -> bool {
    matches!(
        kind,
        DragKind::Orbit | DragKind::Pan | DragKind::Zoom | DragKind::Roll | DragKind::Waiting
    )
}

fn view_command(view: StandardView) -> &'static str {
    match view {
        StandardView::Front => "view.front",
        StandardView::Back => "view.back",
        StandardView::Left => "view.left",
        StandardView::Right => "view.right",
        StandardView::Top => "view.top",
        StandardView::Bottom => "view.bottom",
        StandardView::Isometric => "view.isometric",
    }
}

/// The Render look's environment, read and made ready once
/// each.
fn light(renderer: &mut Renderer, env: Option<cad_render::environment::Preset>) {
    renderer.set_environment(
        env.map(|e| {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            e.hash(&mut h);
            h.finish()
        }),
        || {
            let e = env?;
            let started = std::time::Instant::now();
            let made = e.prepare();
            log::info!("environment {} made in {:?}", e.id(), started.elapsed());
            made.inspect_err(|err| log::warn!("environment {}: {err}", e.id()))
                .ok()
        },
    );
}

impl Viewport {
    pub fn new(state: Entity<AppState>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::showing(state, None, cx)
    }

    /// The view of a branch beside a merge into, or from, it: drawn while one
    /// runs, and holding nothing of the GPU's at any other time.
    pub fn beside(
        state: Entity<AppState>,
        side: cad_protocol::merge::Side,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::showing(state, Some(side), cx)
    }

    fn showing(
        state: Entity<AppState>,
        side: Option<cad_protocol::merge::Side>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&state, |v, state, cx| {
            if v.side.is_none() || state.read(cx).merging().is_some() {
                cx.notify();
            } else if v.renderer.is_some() {
                v.clear_gpu();
            }
        })
        .detach();
        Self {
            state,
            side,
            turning: None,
            context: None,
            target: None,
            renderer: None,
            bounds: Rc::new(Cell::new(Bounds::default())),
            shown: Default::default(),
            drag: None,
            mouse: None,
            pointer: None,
            hot: Vec::new(),
            nav_ball: None,
            mods: Mods::default(),
            scroll: ScrollGesture::default(),
            scroll_pivot: None,
            held: Vec::new(),
            clicked: None,
            nav_keys: Default::default(),
            query_click: false,
            matcaps: Default::default(),
        }
    }

    /// The element's bounds in the window as laid out last frame.
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.bounds.get()
    }

    fn clear_gpu(&mut self) {
        self.context = None;
        self.target = None;
        *self.shown.borrow_mut() = None;
        self.renderer = None;
    }

    /// Logical size of the viewport element.
    fn size(&self, window: &Window) -> (f64, f64) {
        let b = self.bounds.get();
        if b.size.width > px(1.) && b.size.height > px(1.) {
            (f64::from(b.size.width), f64::from(b.size.height))
        } else {
            let v = window.viewport_size();
            (f64::from(v.width), f64::from(v.height))
        }
    }

    fn local(&self, position: Point<Pixels>) -> Point<Pixels> {
        position - self.bounds.get().origin
    }

    fn render_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(context) = WgpuContextHandle::from_window(window) else {
            self.clear_gpu();
            return;
        };
        if self
            .context
            .as_ref()
            .is_some_and(|prev| !context.is_same_device(prev))
            || context.device_lost()
        {
            self.clear_gpu();
            if context.device_lost() {
                return;
            }
        }
        self.context = Some(context.clone());

        let (w, h) = self.size(window);
        let scale = window.scale_factor();
        let target_size = size(
            DevicePixels(((w as f32 * scale).round() as i32).max(1)),
            DevicePixels(((h as f32 * scale).round() as i32).max(1)),
        );
        if self.target.as_ref().is_none_or(|t| t.size() != target_size) {
            let target = WgpuRenderTarget::new(&context, target_size);
            // the target's texture, composited by the window with no copy (on
            // Windows a texture shared with its Direct3D 11 renderer)
            *self.shown.borrow_mut() = Some(target.source());
            self.target = Some(target);
        }
        let renderer = self.renderer.get_or_insert_with(|| {
            Renderer::new(
                context.device().clone(),
                context.queue().clone(),
                RendererConfig {
                    color_format: context.texture_format(),
                },
            )
        });

        if self.state.read(cx).merging().is_some() {
            self.draw_merge(cx, w, h, scale);
            return;
        }

        // Build this frame's furniture into the document's scene, then draw.
        self.state.update(cx, |state, _| {
            let theme = state.theme.clone();
            // an extension's tab: its part in its display's
            // look, and its layers
            state.sync_ext_looks();
            if let Some(t) = state.ext_tab_mut() {
                crate::extension_state::fit_once(t);
                crate::extension_state::sync_scene(t, &theme);
                crate::extension_state::sync_handles(t, &theme, h);
                crate::extension_axis::sync(t, &theme, h);
                // its motion played: the part posed, the trail, the camera
                crate::extension_motion::sync(t, &theme, std::time::Instant::now(), h);
            }
            // a part edited in an assembly's context: the assembly around it
            state.sync_context();
            if let Some(doc) = state.active_mut() {
                viewport_scene::sync_frame(doc, &theme, w, h);
            }
        });
        // `target` was set just above.
        let target = self.target.as_ref().unwrap();
        let state = self.state.read(cx);
        // the modelling look's image, made once per matcap
        if let Some(m) = state
            .active()
            .map(|d| d.matcap)
            .or_else(|| state.ext_tab().map(|t| t.matcap))
            .filter(|m| *m != cad_render::looks::Matcap::Studio)
        {
            let image = self
                .matcaps
                .entry(m)
                .or_insert_with(|| m.image(MATCAP_SIZE));
            renderer.set_matcap(m as u64, image, MATCAP_SIZE);
        }
        let (tw, th) = (target.size().width.0 as u32, target.size().height.0 as u32);
        // shadows' and AO's qualities (Settings › Appearance)
        renderer.set_quality(state.settings.effects_quality());
        // a still view refined: `view` asks for frames
        // while samples are to come
        renderer.set_refine(state.settings.refine_still);
        // an extension's tab's as its part's
        light(
            renderer,
            match state.ext_tab() {
                Some(t) => t.environment,
                None => state.active().and_then(|d| d.environment),
            },
        );
        if let Some(tab) = state.ext_tab() {
            renderer.render(
                target.view(),
                tw,
                th,
                scale,
                &tab.scene,
                &tab.camera,
                &state.theme,
            );
            return;
        }
        match state.active() {
            Some(doc) => renderer.render(
                target.view(),
                tw,
                th,
                scale,
                &doc.scene,
                &doc.camera,
                &state.theme,
            ),
            None => renderer.render(
                target.view(),
                tw,
                th,
                scale,
                &cad_render::Scene::new(),
                &cad_render::Camera::default(),
                &state.theme,
            ),
        }
    }

    /// A branch, or the merge, over its column.
    fn draw_merge(&mut self, cx: &mut Context<Self>, w: f64, h: f64, scale: f32) {
        use crate::pdm_merge::Which;
        use crate::pdm_merge_models as models;
        let which = match self.side {
            Some(s) => Some(Which::Side(s)),
            None => (self.state.read(cx).merging())
                .is_some_and(|m| m.before)
                .then_some(Which::Base),
        };
        self.state.update(cx, |state, _| {
            let theme = state.theme.clone();
            let Some(doc) = state.active_mut() else {
                return;
            };
            match (which, doc.merging.as_mut()) {
                (Some(which), Some(m)) => models::sync_side(m, which, &theme),
                _ => {
                    viewport_scene::sync_frame(doc, &theme, w, h);
                    models::sync_merged(doc, &theme);
                }
            }
        });
        let (Some(target), Some(renderer)) = (&self.target, &mut self.renderer) else {
            return;
        };
        let state = self.state.read(cx);
        renderer.set_quality(state.settings.effects_quality());
        renderer.set_refine(state.settings.refine_still);
        let Some(doc) = state.active() else { return };
        light(renderer, doc.environment);
        let empty = cad_render::Scene::new();
        let scene = match which {
            None => &doc.scene,
            Some(which) => (doc.merging.as_ref())
                .and_then(|m| m.look(which))
                .map_or(&empty, |l| &l.scene),
        };
        let theme = models::theme_on(
            &state.theme,
            models::ground(&state.theme, self.side.is_none()),
        );
        let (tw, th) = (target.size().width.0 as u32, target.size().height.0 as u32);
        // three models where one is: at their full width the edges are most of
        // what is seen of it, a planked deck all black
        const FINER: f32 = 0.55;
        let lines = scale * FINER;
        renderer.render(target.view(), tw, th, lines, scene, &doc.camera, &theme);
    }

    /// [`Self::view`] while a branch is merged: the model over its column,
    /// with nothing over it, turned as any view is.
    fn merge_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        self.render_frame(window, cx);
        self.hot.clear();
        if self.state.read(cx).view_animating()
            || self.drag.is_some_and(|d| d.moved)
            || self.renderer.as_ref().is_some_and(Renderer::refining)
        {
            window.request_animation_frame();
        }
        let bounds_cell = self.bounds.clone();
        let this = cx.entity().downgrade();
        let shown = self.shown.clone();
        let root = div()
            .id(match self.side {
                None => "merge-merged",
                Some(cad_protocol::merge::Side::Ours) => "merge-ours",
                Some(cad_protocol::merge::Side::Theirs) => "merge-theirs",
            })
            .relative()
            .size_full()
            .overflow_hidden()
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let old = bounds_cell.replace(bounds);
                        if old.size != bounds.size {
                            // at the new size in this very frame (`view`)
                            let _ = this.update(cx, |v, cx| v.render_frame(window, cx));
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    },
                    move |bounds, _, window, _| {
                        if let Some(source) = shown.borrow().clone() {
                            window.paint_surface(bounds, source);
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, window, cx| {
                if this.drag.is_some() {
                    this.on_move(e.position, window, cx)
                }
            }));
        Self::hears_camera(root, cx)
    }

    /// `debug.frame_times`: the open model drawn from all round in as many
    /// frames as asked, each waited for, and how long they took: what is made
    /// ready for each (the scene brought up to date, the calls encoded) and
    /// what the GPU drew. In the log and the status line.
    fn time_frames(&mut self, cx: &mut Context<Self>) {
        let asked = self.state.update(cx, |s, _| s.time_frames.take());
        if asked.is_some_and(|a| a.window) {
            let was = self.state.read(cx).active().map(|d| d.camera.clone());
            self.turning = was.zip(asked).map(|(was, a)| Turning {
                frames: a.frames as usize,
                was,
                at: None,
                took: vec![],
                work: Default::default(),
            });
            return;
        }
        let (Some(frames), Some(target), Some(renderer)) = (
            asked.map(|a| a.frames),
            self.target.as_ref(),
            self.renderer.as_mut(),
        ) else {
            return;
        };
        let (tw, th) = (target.size().width.0 as u32, target.size().height.0 as u32);
        self.state.update(cx, |s, _| {
            let theme = s.theme.clone();
            let Some(doc) = s.active_mut() else { return };
            let (w, h) = doc.view_size;
            let (was, scale) = (doc.camera.clone(), (tw as f64 / w.max(1.0)) as f32);
            let ms = |d: std::time::Duration| d.as_secs_f64() * 1e3;
            let mut took: [Vec<f64>; 4] = Default::default();
            renderer.wait();
            for i in 0..frames {
                doc.camera = was.turned(
                    std::f64::consts::TAU * f64::from(i + 1) / f64::from(frames),
                    0.0,
                    0.0,
                );
                let start = std::time::Instant::now();
                viewport_scene::sync_frame(doc, &theme, w, h);
                let synced = start.elapsed();
                renderer.render(
                    target.view(),
                    tw,
                    th,
                    scale,
                    &doc.scene,
                    &doc.camera,
                    &theme,
                );
                let given = start.elapsed();
                renderer.wait();
                let all = start.elapsed();
                for (list, d) in took
                    .iter_mut()
                    .zip([synced, given - synced, all - given, all])
                {
                    list.push(ms(d));
                }
            }
            // and flat out, none waited for but the last: what a turn by the
            // mouse can reach. A GPU given a frame and then left idle slows
            // its clock, so the times above say more than it needs
            let start = std::time::Instant::now();
            for i in 0..frames {
                doc.camera = was.turned(
                    std::f64::consts::TAU * f64::from(i + 1) / f64::from(frames),
                    0.0,
                    0.0,
                );
                viewport_scene::sync_frame(doc, &theme, w, h);
                renderer.render(
                    target.view(),
                    tw,
                    th,
                    scale,
                    &doc.scene,
                    &doc.camera,
                    &theme,
                );
            }
            let given = ms(start.elapsed()) / f64::from(frames);
            renderer.wait();
            let flat = ms(start.elapsed()) / f64::from(frames);
            doc.camera = was;
            let [runs, triangles, segments] = renderer.load_of(&doc.scene);
            let [scene, encode, gpu, all] = took.map(|mut list| {
                list.sort_by(f64::total_cmp);
                (
                    list[list.len() / 2],
                    list[(list.len() * 95 / 100).min(list.len() - 1)],
                )
            });
            let said = format!(
                "frames: {flat:.2} ms each flat out ({given:.2} of it ours); each waited for \
                 {:.2} ms, 95% under {:.2} ms: scene {:.2}, encode {:.2}, GPU {:.2} \
                 ({frames} at {tw}x{th}, medians); {runs} runs, {triangles} triangles, \
                 {segments} edge segments",
                all.0, all.1, scene.0, encode.0, gpu.0
            );
            log::info!("{said}");
            // a debug command's answer, in English as the Terminal's are
            s.say(cad_words::Text::verbatim(said), false);
        });
    }

    /// The next of the window's frames being timed: the camera turned a step
    /// as each begins, everything told of it as a turn by the mouse tells it.
    fn turn_window(&mut self, cx: &mut Context<Self>, window: &mut Window) {
        let Some(t) = self.turning.as_mut() else {
            return;
        };
        let now = std::time::Instant::now();
        if let Some(at) = t.at.replace(now) {
            t.took.push((now - at).as_secs_f64() * 1e3);
        }
        // the frame being drawn done with, once it has been given to the
        // screen: all of it since its camera moved is our own work
        let work = t.work.clone();
        cx.defer(move |_| {
            let mut work = work.borrow_mut();
            if let Some(began) = work.began.take() {
                work.each.push(began.elapsed().as_secs_f64() * 1e3);
            }
        });
        let done = t.took.len() >= t.frames;
        let step = std::f64::consts::TAU * (t.took.len() + 1) as f64 / t.frames as f64;
        let camera = match done {
            true => t.was,
            false => t.was.turned(step, 0.0, 0.0),
        };
        let mut took = std::mem::take(&mut t.took);
        let work = t.work.clone();
        if done {
            self.turning = None;
        } else {
            t.took = std::mem::take(&mut took);
        }
        let state = self.state.clone();
        window.on_next_frame(move |_, cx| {
            work.borrow_mut().began = Some(std::time::Instant::now());
            state.update(cx, |s, cx| {
                if let Some(d) = s.active_mut() {
                    d.camera = camera;
                }
                if !done {
                    s.view_moved(cx);
                    return;
                }
                let mut each = std::mem::take(&mut work.borrow_mut().each);
                let share = |all: &mut Vec<f64>, share: usize| {
                    all.sort_by(f64::total_cmp);
                    let at = all.len() * share / 100;
                    all.get(at).copied().unwrap_or_default()
                };
                let said = format!(
                    "window frames: {:.2} ms of work each, 95% under {:.2}; one every {:.2} \
                     ms ({}, medians)",
                    share(&mut each, 50),
                    share(&mut each, 95),
                    share(&mut took, 50),
                    took.len()
                );
                log::info!("{said}");
                // a debug command's answer, in English as the Terminal's are
                s.say(cad_words::Text::verbatim(said), false);
                cx.notify();
            })
        });
    }

    // ------------------------------------------------------------ pointer

    /// A modifier key pressed or let go, with the pointer still: what the
    /// pointer lights is found again with the keys now held, as a move
    /// there would, so a gesture's set lights the moment its key goes down
    /// and goes out when it comes up. The shell sends it:
    /// gpui gives a key's change only to the focused element and those
    /// round it, and the view takes no focus.
    pub fn modifiers_changed(
        &mut self,
        modifiers: gpui::Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = Mods::from_keys(
            crate::shell::primary(modifiers),
            modifiers.alt,
            modifiers.shift,
        );
        if mods == self.mods {
            return;
        }
        self.mods = mods;
        self.refind_hover(window, cx);
    }

    /// The pointer gone from the view, or onto what lies over it: nothing
    /// is lit in it, and a key's change is no longer read there.
    fn left(&mut self, cx: &mut Context<Self>) {
        if self.pointer.take().is_none() {
            return;
        }
        if self.drag.is_none() {
            self.state.update(cx, |s, cx| {
                if s.clear_view_hover() {
                    cx.notify();
                }
            });
        }
    }

    /// What the pointer lights found again where it rests, as a move there
    /// would: after a key changed what a click takes, a modifier or the
    /// selection filter's number. Nothing while a drag
    /// goes on or the pointer is out of the view.
    pub fn refind_hover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag.is_none()
            && let Some(at) = self.pointer
        {
            self.on_move(at, window, cx);
        }
    }

    /// Timed as commands are (`perf`): what the pointer is over is found
    /// on every move.
    fn on_move(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let start = std::time::Instant::now();
        self.moved(position, window, cx);
        self.state.update(cx, |s, _| {
            s.hover_stale = false;
            s.perf.record(words::POINTER_MOVE.text(), start.elapsed())
        });
    }

    fn moved(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let local = self.local(position);
        self.mouse = Some(local);
        let (w, h) = self.size(window);
        if let Some(mut drag) = self.drag {
            let delta = position - drag.last;
            let total = position - drag.start;
            if !drag.moved && f32::from(total.x.abs() + total.y.abs()) >= 4. {
                drag.moved = true;
            }
            drag.last = position;
            self.drag = Some(drag);
            let (lx, ly) = (f64::from(local.x), f64::from(local.y));
            if drag.kind == DragKind::ComponentPress && drag.moved {
                let start = self.local(drag.start);
                let (sx, sy) = (f64::from(start.x), f64::from(start.y));
                let began = self
                    .state
                    .update(cx, |s, _| match s.assembly_press(sx, sy, w, h) {
                        Some(c) => s.assembly_drag_begin(c, sx, sy, w, h),
                        None => false,
                    });
                drag.kind = if began {
                    DragKind::ComponentDrag
                } else {
                    DragKind::Click
                };
                self.drag = Some(drag);
            }
            if let DragKind::CurvePoint(item) = drag.kind
                && drag.moved
            {
                let start = self.local(drag.start);
                let (sx, sy) = (f64::from(start.x), f64::from(start.y));
                let began = self
                    .state
                    .update(cx, |s, _| s.curves_tweak_begin(item, sx, sy, w, h));
                drag.kind = if began {
                    DragKind::CurveDrag
                } else {
                    DragKind::Click
                };
                self.drag = Some(drag);
            }
            if let DragKind::SketchPress(hit) = drag.kind
                && drag.moved
            {
                let start = self.local(drag.start);
                let (sx, sy) = (f64::from(start.x), f64::from(start.y));
                let kind = self.state.update(cx, |s, _| match hit {
                    Some(item) if s.sketch_drag_begin(item, sx, sy, w, h) => DragKind::SketchDrag,
                    _ => DragKind::SketchBox,
                });
                drag.kind = kind;
                self.drag = Some(drag);
            }
            // a left drag where a click selects draws a selection box
            if drag.kind == DragKind::Click && drag.moved && self.state.read(cx).box_selects() {
                drag.kind = DragKind::ModelBox;
                self.drag = Some(drag);
                // what the press was over is not what the box takes
                self.state.update(cx, |s, _| s.clear_view_hover());
            }
            if drag.moved {
                let (dx, dy) = (f64::from(delta.x), f64::from(delta.y));
                self.state.update(cx, |s, cx| {
                    match drag.kind {
                        DragKind::Orbit | DragKind::Navigator(_) => {
                            s.orbit_by_pixels(dx, dy, drag.pivot)
                        }
                        DragKind::Pan => s.pan_by_pixels(dx, dy, h),
                        DragKind::Zoom => {
                            let at = self.local(drag.start);
                            let at = (f64::from(at.x), f64::from(at.y));
                            s.zoom_by_drag(dx, dy, at, w, h)
                        }
                        DragKind::Roll => s.roll_by_pixels(dx, dy),
                        DragKind::SketchDrag => s.sketch_pointer_move(lx, ly, w, h, self.mods),
                        DragKind::ToolPress => s.sketch_pointer_drag(lx, ly, w, h, self.mods),
                        DragKind::FeatureHandle => s.feature_drag_to(lx, ly, w, h, self.mods.cmd),
                        DragKind::Gizmo => s.gizmo_drag_to(lx, ly, w, h, self.mods.cmd),
                        DragKind::ExtHandle => s.ext_handle_drag_to(lx, ly, w, h),
                        DragKind::ComponentDrag => s.assembly_drag_to(lx, ly, w, h),
                        DragKind::PlaneCorner => s.plane_corner_drag_to(lx, ly, w, h),
                        DragKind::ImageCorner => s.ref_corner_drag_to(lx, ly, w, h),
                        DragKind::MeasurePoint => s.measure_point_drag_to(lx, ly, w, h),
                        DragKind::CurveDrag => s.curves_tweak_to(lx, ly, w, h, self.mods),
                        DragKind::CurvePoint(_)
                        | DragKind::Click
                        | DragKind::Waiting
                        | DragKind::SketchPress(_)
                        | DragKind::SketchBox
                        | DragKind::ModelBox
                        | DragKind::ComponentPress => {}
                    }
                    match drag.kind {
                        DragKind::Orbit
                        | DragKind::Navigator(_)
                        | DragKind::Pan
                        | DragKind::Zoom
                        | DragKind::Roll => s.view_moved(cx),
                        _ => cx.notify(),
                    }
                });
            }
            cx.notify();
            return;
        }
        // nothing lights under the pointer while a long task holds the
        // app: it could not be picked
        if self.state.read(cx).part_waits() {
            self.state.update(cx, |s, cx| {
                if s.clear_view_hover() {
                    cx.notify();
                }
            });
            return;
        }
        // Freestyle: where a click would land lights, and
        // what the pointer drives follows it
        if self.state.read(cx).freestyle_running() {
            let mods = self.mods;
            self.state.update(cx, |s, cx| {
                s.freestyle_hover(f64::from(local.x), f64::from(local.y), w, h, mods);
                cx.notify();
            });
            return;
        }
        // X, Y, Z, Shift and one, G or S pressed in Move, Rotate, Scale or
        // Duplicate: the pointer drags the handle, no button held
        if self.state.read(cx).gizmo_driving() {
            let free = self.mods.cmd;
            self.state.update(cx, |s, cx| {
                s.gizmo_drive_to(f64::from(local.x), f64::from(local.y), w, h, free);
                cx.notify();
            });
            return;
        }
        // V pressed in the Curves' Move, Rotate, Scale or Duplicate: what the
        // pivot would land on
        if self.state.read(cx).curves_pivot_placing() {
            let mods = self.mods;
            self.state.update(cx, |s, cx| {
                s.curves_pivot_hover(f64::from(local.x), f64::from(local.y), w, h, mods);
                cx.notify();
            });
            return;
        }
        // a component going in follows the pointer
        if self.state.read(cx).assembly_placing() {
            self.state.update(cx, |s, cx| {
                s.assembly_place_to(f64::from(local.x), f64::from(local.y), w, h);
                cx.notify();
            });
            return;
        }
        // G or R: the selection follows the pointer
        if self.state.read(cx).assembly_grabbing() {
            self.state.update(cx, |s, cx| {
                s.assembly_grab_to(f64::from(local.x), f64::from(local.y), w, h);
                cx.notify();
            });
            return;
        }
        // an extension's tab: the body a click there would pick
        if self.state.read(cx).ext_tab().is_some() {
            self.state.update(cx, |s, cx| {
                if s.ext_hover_at(f64::from(local.x), f64::from(local.y), w, h) {
                    cx.notify();
                }
            });
            return;
        }
        // Measure's Point to Point: the point under the pointer lit, to say
        // it drags; the face under it lights as ever
        if self.state.read(cx).measure_points_live() {
            self.state.update(cx, |s, cx| {
                if s.measure_point_hover(f64::from(local.x), f64::from(local.y), w, h) {
                    cx.notify();
                }
            });
        }
        // a tool, Automode Dimension or a relation armed on the Curves in
        // Freeform takes the pointer as in a sketch
        let in_sketch = self
            .state
            .read(cx)
            .active()
            .is_some_and(|d| matches!(d.mode, Mode::Sketch(_)) || d.curves_armed());
        if in_sketch {
            let mods = self.mods;
            self.state.update(cx, |s, cx| {
                s.sketch_pointer_move(f64::from(local.x), f64::from(local.y), w, h, mods);
                cx.notify();
            });
            cx.notify();
            return;
        }
        // on the running tool's panel nothing of the view is pointed at, not
        // what lies under it
        let on_panel = self
            .state
            .read(cx)
            .on_tool_panel(f32::from(position.x), f32::from(position.y));
        // the gizmo's handle under the pointer lights, and nothing under
        // it
        // (with Shift held a click adds what is under it, so no handle lights)
        let off = self.mods.shift || on_panel;
        let on_gizmo = self.state.update(cx, |s, cx| {
            let (gx, gy) = if off {
                (f64::MIN, f64::MIN)
            } else {
                (f64::from(local.x), f64::from(local.y))
            };
            if s.gizmo_hover(gx, gy, w, h) {
                cx.notify();
            }
            s.gizmo_hovered()
        });
        let (x, y) = (f64::from(local.x), f64::from(local.y));
        // on a plane's corner handle, that plane stays lit, its handles
        // shown, though the handle reaches past it
        let corner = self
            .state
            .read(cx)
            .active()
            .and_then(|d| d.plane_corner_at(x, y, w, h));
        // a tool running in Freeform: a held curve's point under the
        // pointer lights as a point to drag
        self.state.update(cx, |s, cx| {
            if s.curves_tweak_hover(x, y, w, h) {
                cx.notify();
            }
        });
        // Freeform: the Curves' curve or point under the pointer, before
        // the model. Only where the Curves take the
        // pointer: in Features mode a pointer move redraws only when what
        // it lights changes (the hover below, `hot_changed`), and a redraw
        // at every move is a big part's whole view drawn again
        let on_curves = !on_gizmo
            && self.state.update(cx, |s, cx| {
                let live = s.active().is_some_and(OpenDocument::curves_live);
                let on = s.curves_hover(x, y, w, h, self.mods);
                if live {
                    cx.notify();
                }
                on
            });
        let picked = if on_gizmo || on_curves || on_panel {
            None
        } else if let Some((plane, _)) = corner {
            Some(ModelPick::Object(plane))
        } else {
            self.state.read(cx).model_pick(x, y, w, h)
        };
        // where on a face, for a tool that takes what is clicked by where
        let at = self.state.read(cx).hover_point(picked.as_ref(), x, y, w, h);
        self.state.update(cx, |s, cx| {
            // the sketch under it, of those a feature edited uses
            let pane = Some((x, y, w, h)).filter(|_| !on_panel);
            if s.set_hover_pick_at(picked, at) | s.pane_point_at(pane) {
                cx.notify();
            }
            // what another part offers, drawn round the part
            let offered = pane.and_then(|(x, y, w, h)| s.offered_at(x, y, w, h));
            if s.light_offered(offered) {
                cx.notify();
            }
            // with keys held, the set the click would take lit with it
            if s.gesture_hover_at(self.mods.keys(), x, y, w, h) {
                cx.notify();
            }
        });
        // what lights by the pointer's nearness, if that changed: the
        // rest of the view is as it was (the hover above notifies)
        if self.hot_changed() {
            cx.notify();
        }
    }

    /// Whether the pointer is within `r` of `at`, which the view lights
    /// when it is (a tool's handle, a pattern's dot): noted, so a pointer
    /// move redraws only when it changes (`hot`).
    fn near(&mut self, at: (f64, f64), r: f64) -> bool {
        let near = is_near(self.mouse_at(), (at.0, at.1, r));
        self.hot.push((at.0, at.1, r, near));
        near
    }

    /// Whether the pointer is near another of what the last render lit
    /// by its nearness, or no longer near one it was.
    fn hot_changed(&self) -> bool {
        hot_changed(&self.hot, self.mouse_at())
    }

    fn mouse_at(&self) -> Option<(f64, f64)> {
        self.mouse.map(|m| (f64::from(m.x), f64::from(m.y)))
    }

    /// What the drag under way does now its buttons changed: the camera's
    /// gesture that fits what is held (`navigation::Navigation::action`),
    /// else what it did. A left press not yet moved becomes the camera's
    /// once one fits (Left + Middle).
    fn navigate_as(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut drag) = self.drag else { return };
        let action =
            self.state
                .read(cx)
                .settings
                .navigation
                .action(&self.held, self.clicked, self.nav_keys);
        // nothing fits what is held: the drag goes on as it was (both of
        // the default's buttons together still orbit)
        let Some(kind) = action.map(camera_kind) else {
            return;
        };
        if kind == drag.kind {
            return;
        }
        if drag.kind == DragKind::Click {
            // what the press was over is not what it takes
            self.state.update(cx, |s, _| s.clear_view_hover());
        }
        drag.kind = kind;
        if kind == DragKind::Orbit {
            let local = self.local(position);
            let (w, h) = self.size(window);
            drag.pivot =
                self.state
                    .read(cx)
                    .orbit_centre(f64::from(local.x), f64::from(local.y), w, h);
        }
        self.drag = Some(drag);
        cx.notify();
    }

    fn on_down(
        &mut self,
        button: MouseButton,
        position: Point<Pixels>,
        modifiers: gpui::Modifiers,
        clicks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(nb) = nav_button(button) else {
            return;
        };
        // a second button while a drag goes on: the camera's chord, if
        // the drag is the camera's or a left press not yet anything
        if let Some(drag) = self.drag {
            if !self.held.contains(&nb) {
                self.held.push(nb);
            }
            if is_camera(drag.kind) || (drag.kind == DragKind::Click && !drag.moved) {
                self.navigate_as(position, window, cx);
            }
            return;
        }
        self.held = vec![nb];
        self.clicked = None;
        self.nav_keys = nav_keys(&modifiers);
        // a camera gesture moves the view whatever is under the press (a
        // gizmo's handle, a sketch's curve: ⌥ Left among them)
        let alone = self
            .state
            .read(cx)
            .settings
            .navigation
            .action(&[nb], None, self.nav_keys);
        if let Some(action) = alone {
            let kind = camera_kind(action);
            let pivot = (kind == DragKind::Orbit)
                .then(|| {
                    let local = self.local(position);
                    let (w, h) = self.size(window);
                    self.state
                        .read(cx)
                        .orbit_centre(f64::from(local.x), f64::from(local.y), w, h)
                })
                .flatten();
            self.drag = Some(Drag {
                kind,
                start: position,
                last: position,
                moved: false,
                pivot,
            });
            cx.notify();
            return;
        }
        // the models of a merge are only looked at: the left button turns them
        if self.state.read(cx).merging().is_some() {
            if button == MouseButton::Left {
                self.drag = Some(Drag {
                    kind: DragKind::Orbit,
                    start: position,
                    last: position,
                    moved: false,
                    pivot: None,
                });
            }
            return;
        }
        // while a long task holds the app the camera still turns, pans and
        // zooms, but a click would pick from a model about to change: it
        // answers instead
        if button == MouseButton::Left && self.state.read(cx).part_waits() {
            self.state.update(cx, |s, cx| {
                s.held_click();
                cx.notify();
            });
            return;
        }
        if button == MouseButton::Left {
            self.query_click = self.state.read(cx).writes_query();
        }
        if button == MouseButton::Left {
            let local = self.local(position);
            let (x, y) = (f64::from(local.x), f64::from(local.y));
            let (w, h) = self.size(window);
            // a pattern copy's dot while Instances to Skip takes clicks wins
            // over a handle drawn where it is (the first copy sits under the
            // spacing's arrow): the press is its click
            let on_dot = self.state.read(cx).instance_at(x, y, w, h).is_some();
            // Freestyle's next point
            if self.state.read(cx).freestyle_running() {
                let mods = self.mods;
                self.state.update(cx, |s, cx| {
                    s.freestyle_click(x, y, w, h, mods);
                    cx.notify();
                });
                return;
            }
            // Fit Curve: a click changes nothing of the fit shown, a value
            // typed confirmed before it
            if self.state.read(cx).curves_fitting() {
                return;
            }
            // a handle a key drives: the click leaves it there, the tool
            // still open
            if self.state.update(cx, |s, _| s.gizmo_drive_click()) {
                cx.notify();
                return;
            }
            // the transform gizmo's handle; a Shift-click adds
            // to the selection whatever lies under it: the gizmo sits in the
            // selection's middle, over what is to be added
            // and a double-click's second press is the curve's under it,
            // whose first press selected it and put the gizmo there: Select
            // Chain
            let chain = clicks >= 2
                && self
                    .state
                    .read(cx)
                    .active()
                    .is_some_and(OpenDocument::curves_live)
                && self
                    .state
                    .update(cx, |s, _| s.sketch_hit(x, y, w, h).is_some());
            let grabbed = !on_dot
                && !self.mods.shift
                && !chain
                && self.state.update(cx, |s, _| s.gizmo_press(x, y, w, h));
            if grabbed {
                self.drag = Some(Drag {
                    kind: DragKind::Gizmo,
                    start: position,
                    last: position,
                    moved: false,
                    pivot: None,
                });
                cx.notify();
                return;
            }
            // the Curves' Move, Rotate, Scale or Duplicate takes its gizmo
            // alone: a click elsewhere changes nothing but where the pivot
            // goes after V, ↵ or a right-click keeps it
            if self.state.read(cx).curves_moving() {
                let mods = self.mods;
                self.state.update(cx, |s, cx| {
                    if s.curves_pivot_click(x, y, w, h, mods) {
                        cx.notify();
                    }
                });
                return;
            }
            let grabbed = !on_dot
                && self
                    .state
                    .update(cx, |s, _| s.feature_drag_begin(x, y, w, h));
            if grabbed {
                self.drag = Some(Drag {
                    kind: DragKind::FeatureHandle,
                    start: position,
                    last: position,
                    moved: false,
                    pivot: None,
                });
                cx.notify();
                return;
            }
            // an extension's handle (a seed box's face)
            let grabbed = self
                .state
                .update(cx, |s, _| s.ext_handle_drag_begin(x, y, w, h));
            if grabbed {
                self.drag = Some(Drag {
                    kind: DragKind::ExtHandle,
                    start: position,
                    last: position,
                    moved: false,
                    pivot: None,
                });
                cx.notify();
                return;
            }
            // a corner of the image the Reference Image tool shows
            let grabbed = self.state.update(cx, |s, _| s.ref_corner_press(x, y, w, h));
            if grabbed {
                self.drag = Some(Drag {
                    kind: DragKind::ImageCorner,
                    start: position,
                    last: position,
                    moved: false,
                    pivot: None,
                });
                cx.notify();
                return;
            }
            // a plane's corner handle
            let grabbed = self
                .state
                .update(cx, |s, _| s.plane_corner_press(x, y, w, h));
            if grabbed {
                self.drag = Some(Drag {
                    kind: DragKind::PlaneCorner,
                    start: position,
                    last: position,
                    moved: false,
                    pivot: None,
                });
                cx.notify();
                return;
            }
            // one of Measure's Point to Point points: before
            // a floating component under it, which the press would move
            let grabbed = self
                .state
                .update(cx, |s, _| s.measure_point_press(x, y, w, h));
            if grabbed {
                self.drag = Some(Drag {
                    kind: DragKind::MeasurePoint,
                    start: position,
                    last: position,
                    moved: false,
                    pivot: None,
                });
                cx.notify();
                return;
            }
            // a point of a curve the running tool holds, in Freeform: a
            // drag moves it, a click picks as before
            let point = self.state.update(cx, |s, _| s.curves_tweak_at(x, y, w, h));
            if let Some(item) = point {
                self.drag = Some(Drag {
                    kind: DragKind::CurvePoint(item),
                    start: position,
                    last: position,
                    moved: false,
                    pivot: None,
                });
                cx.notify();
                return;
            }
        }
        // Freeform: the Curves take a press as a 3D sketch does while
        // something of theirs is armed, or where a curve or point of
        // theirs is under it; elsewhere it is the model's
        let over_curves = button == MouseButton::Left && {
            let local = self.local(position);
            let (x, y) = (f64::from(local.x), f64::from(local.y));
            let (w, h) = self.size(window);
            self.state.update(cx, |s, _| {
                s.active().is_some_and(OpenDocument::curves_live)
                    && s.sketch_hit(x, y, w, h).is_some()
            })
        };
        let sketch = over_curves
            || self.state.read(cx).active().is_some_and(|d| {
                matches!(d.mode, Mode::Sketch(_)) && d.editor.is_some() || d.curves_armed()
            });
        if sketch && button == MouseButton::Left {
            let local = self.local(position);
            let (x, y) = (f64::from(local.x), f64::from(local.y));
            let (w, h) = self.size(window);
            let mods = self.mods;
            let kind = self.state.update(cx, |s, cx| {
                cx.notify();
                if s.sketch_clicks_go_to_tool() {
                    s.sketch_click(x, y, w, h, mods);
                    DragKind::ToolPress
                } else {
                    DragKind::SketchPress(s.sketch_hit(x, y, w, h))
                }
            });
            self.drag = Some(Drag {
                kind,
                start: position,
                last: position,
                moved: false,
                pivot: None,
            });
            cx.notify();
            return;
        }
        // a floating component under the press drags (an assembly)
        let component = button == MouseButton::Left && {
            let local = self.local(position);
            let (w, h) = self.size(window);
            self.state
                .read(cx)
                .assembly_press(f64::from(local.x), f64::from(local.y), w, h)
                .is_some()
        };
        let kind = match button {
            MouseButton::Left if component => DragKind::ComponentPress,
            MouseButton::Left => DragKind::Click,
            // a button the camera does not use alone: a second may make it
            // the camera's; the right one's click opens the menu
            _ => DragKind::Waiting,
        };
        self.drag = Some(Drag {
            kind,
            start: position,
            last: position,
            moved: false,
            pivot: None,
        });
        cx.notify();
    }

    fn on_up(
        &mut self,
        button: MouseButton,
        position: Point<Pixels>,
        extend: bool,
        clicks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(nb) = nav_button(button) else {
            return;
        };
        let first = self.held.first() == Some(&nb);
        self.held.retain(|&b| b != nb);
        if !self.held.is_empty() && self.drag.is_some_and(|d| is_camera(d.kind)) {
            // a button let go while another stays down: the second one,
            // a click; the camera's drag goes on as what is held now
            // does
            if !first {
                self.clicked = Some(nb);
            }
            self.navigate_as(position, window, cx);
            return;
        }
        // a button pressed during another drag (a gizmo's, a box) let go:
        // the drag goes on until its own button comes up
        if !self.held.is_empty() && !first {
            return;
        }
        self.clicked = None;
        let Some(mut drag) = self.drag.take() else {
            return;
        };
        // nothing in a merge's models is picked
        if self.state.read(cx).merging().is_some() {
            cx.notify();
            return;
        }
        // the camera's gesture on the left button, not dragged, clicks
        if !drag.moved && button == MouseButton::Left && is_camera(drag.kind) {
            drag.kind = DragKind::Click;
        }
        // a press on a held curve's point that did not move is a click
        if let DragKind::CurvePoint(_) = drag.kind {
            drag.kind = DragKind::Click;
        }
        let local = self.local(position);
        let (x, y) = (f64::from(local.x), f64::from(local.y));
        let (w, h) = self.size(window);
        let mods = Mods {
            shift: extend,
            ..self.mods
        };
        match drag.kind {
            DragKind::ToolPress if drag.moved => {
                // press-drag-release: the release places the next point
                self.state.update(cx, |s, cx| {
                    s.sketch_click(x, y, w, h, mods);
                    cx.notify();
                });
                return;
            }
            // a double-click on a curve is Alt and a click on it, the chain
            // gesture; a third click a
            // click again, as in the model (`gesture::read`)
            DragKind::SketchPress(Some(SketchItem::Edge { geo }))
                if !drag.moved && gesture::is_double(clicks) && geo.0 >= 0 =>
            {
                self.state.update(cx, |s, cx| {
                    s.run(
                        "sketch.select_chain",
                        json!({ "geo": geo.0, "extend": extend, "clicks": clicks }),
                    );
                    cx.notify();
                });
                return;
            }
            DragKind::SketchPress(_) if !drag.moved => {
                self.state.update(cx, |s, cx| {
                    s.sketch_click(x, y, w, h, mods);
                    cx.notify();
                });
                return;
            }
            DragKind::SketchDrag => {
                self.state.update(cx, |s, cx| {
                    s.sketch_drag_end();
                    cx.notify();
                });
                return;
            }
            DragKind::CurveDrag => {
                self.state.update(cx, |s, cx| {
                    s.curves_tweak_end();
                    cx.notify();
                });
                return;
            }
            DragKind::FeatureHandle => {
                self.state.update(cx, |s, cx| {
                    s.feature_drag_end();
                    cx.notify();
                });
                return;
            }
            DragKind::Gizmo => {
                self.state.update(cx, |s, cx| {
                    s.gizmo_release();
                    cx.notify();
                });
                return;
            }
            DragKind::ExtHandle => {
                self.state.update(cx, |s, cx| {
                    s.ext_handle_drag_end();
                    cx.notify();
                });
                return;
            }
            DragKind::ComponentDrag => {
                self.state.update(cx, |s, cx| {
                    s.assembly_drag_end();
                    cx.notify();
                });
                return;
            }
            DragKind::PlaneCorner => {
                self.state.update(cx, |s, cx| {
                    s.plane_corner_release(drag.moved, clicks, extend);
                    cx.notify();
                });
                return;
            }
            DragKind::ImageCorner => {
                self.state.update(cx, |s, cx| {
                    s.ref_corner_release();
                    cx.notify();
                });
                return;
            }
            DragKind::MeasurePoint => {
                self.state.update(cx, |s, cx| {
                    s.measure_point_release();
                    cx.notify();
                });
                return;
            }
            DragKind::SketchBox => {
                let start = self.local(drag.start);
                let a = (f64::from(start.x), f64::from(start.y));
                self.state.update(cx, |s, cx| {
                    s.sketch_box(a, (x, y), w, h, extend);
                    cx.notify();
                });
                cx.notify();
                return;
            }
            DragKind::ModelBox => {
                let start = self.local(drag.start);
                let a = (f64::from(start.x), f64::from(start.y));
                self.state.update(cx, |s, cx| {
                    let stays = s
                        .assembly_press(a.0, a.1, w, h)
                        .and_then(|c| s.assembly_stays(&c));
                    s.model_box(a, (x, y), w, h, extend);
                    // drawn from a component that would not move: why, once
                    // the button is let go too
                    if let Some(why) = stays {
                        s.say_status(why, false);
                    }
                    cx.notify();
                });
                cx.notify();
                return;
            }
            k if is_camera(k) && !drag.moved && button == MouseButton::Right => {
                let at = (f32::from(position.x), f32::from(position.y));
                self.state.update(cx, |s, cx| {
                    // its menu waits with the part
                    if s.part_waits() {
                        s.held_click();
                    } else {
                        s.view_right_click(x, y, w, h, at);
                    }
                    cx.notify();
                });
                return;
            }
            _ => {}
        }
        // a click puts down the component going in, there, however little the
        // hand moved on the way
        if button == MouseButton::Left
            && matches!(drag.kind, DragKind::Click)
            && self.state.read(cx).assembly_placing()
        {
            self.state.update(cx, |s, cx| {
                s.assembly_place_to(x, y, w, h);
                s.run("assembly.place_accept", serde_json::Value::Null);
                cx.notify();
            });
            return;
        }
        // G or R: a click keeps where it has them, however little the hand
        // moved on the way
        if button == MouseButton::Left
            && matches!(drag.kind, DragKind::Click)
            && self.state.read(cx).assembly_grabbing()
        {
            self.state.update(cx, |s, cx| {
                s.assembly_grab_to(x, y, w, h);
                s.run("assembly.grab_accept", serde_json::Value::Null);
                cx.notify();
            });
            return;
        }
        if drag.moved {
            cx.notify();
            return;
        }
        match drag.kind {
            // an extension's tab: a click on the edge or axis a row picks
            // (a hinge), else on a body the pane picks
            DragKind::Click if self.state.read(cx).ext_tab().is_some() => {
                if let Some(args) = self.state.read(cx).ext_axis_click(x, y, w, h) {
                    self.state.update(cx, |s, cx| {
                        s.run("extension.pick", args);
                        cx.notify();
                    });
                } else if let Some(body) = self.state.read(cx).ext_body_at(x, y, w, h) {
                    self.state.update(cx, |s, cx| {
                        s.run("extension.pick", json!({ "body": body }));
                        cx.notify();
                    });
                }
            }
            DragKind::Click | DragKind::ComponentPress => {
                let state = self.state.read(cx);
                let in_sketch = state
                    .active()
                    .is_some_and(|d| matches!(d.mode, Mode::Sketch(_)) || d.curves_armed());
                if in_sketch {
                    return;
                }
                // Measure's Point to Point: a point where the click lands on
                // the model
                if state.measure_points_live() {
                    self.state.update(cx, |s, cx| {
                        s.measure_point_click(x, y, w, h);
                        cx.notify();
                    });
                    return;
                }
                // a pattern copy's dot: left out or taken back
                if let Some(at) = state.instance_at(x, y, w, h) {
                    self.state.update(cx, |s, cx| {
                        s.run("feature.option", json!({ "skip": at }));
                        cx.notify();
                    });
                    return;
                }
                // an assembly's plane, axis or origin drawn under it
                if let Some(r) = state.assembly_datum_at(x, y, w, h) {
                    self.state.update(cx, |s, cx| {
                        s.run(
                            "assembly.pick_datum",
                            json!({
                                "component": r.component.to_string(),
                                "datum": r.datum,
                                "extend": extend,
                            }),
                        );
                        cx.notify();
                    });
                    return;
                }
                // a double-click on what another part offers uses it here, a click where a tool or a new sketch waits
                // for one
                let waits = state.active().is_some_and(|d| {
                    d.feature_tool.is_some() || matches!(d.mode, Mode::Picking { .. })
                });
                if (gesture::is_double(clicks) || waits)
                    && let Some(args) = state.offered_click(x, y, w, h)
                {
                    self.state.update(cx, |s, cx| {
                        s.run("interface.use", args);
                        cx.notify();
                    });
                    return;
                }
                let pick = state.model_pick(x, y, w, h);
                // what the click is to the selection grammar:
                // a double-click on a face, a sketch's curve or point, or a
                // plane opens it, on an edge takes its chain
                let thing = match &pick {
                    Some(ModelPick::Element(object, element)) => {
                        state.active().map_or(gesture::Thing::Other, |d| {
                            d.gesture_thing(&cad_core::selection::SelectionItem {
                                object: object.clone(),
                                element: Some(element.clone()),
                            })
                        })
                    }
                    _ => gesture::Thing::Other,
                };
                let opens = gesture::is_double(clicks)
                    && gesture::double_click(thing, gesture::Place::Model) == gesture::Double::Open;
                // an algorithmic part: a double-click on a face finds the
                // line that made it, a click while the Script panel's editor
                // had the focus writes the element's query where its cursor
                // is
                if state.active().is_some_and(|d| d.state.algo.is_some())
                    && let Some(ModelPick::Element(body, element)) = &pick
                    && !crate::app_state::is_sketch_element(element)
                {
                    let object = body.to_string();
                    let element = element.as_str().to_owned();
                    let face = element.starts_with("Face");
                    // the next click's query takes in the last one's
                    let current = state.active().is_some_and(|d| {
                        let text = d.script.text_now(&d.state);
                        crate::app_script_view::written_range(d, &text).is_some()
                            || d.script.asking.is_some()
                    });
                    if clicks >= 2 && face {
                        self.state.update(cx, |s, cx| {
                            // the double-click's first click wrote the face's
                            // query: taken back (one asked and not answered is
                            // dropped by going to the line)
                            s.run("algo.take_back_query", json!({ "element": element }));
                            s.run(
                                "algo.go_to_line",
                                json!({ "object": object, "element": element }),
                            );
                            cx.notify();
                        });
                        return;
                    }
                    if self.query_click {
                        self.state.update(cx, |s, cx| {
                            s.run(
                                "selection.set",
                                json!({
                                    "object": object,
                                    "element": element,
                                    "extend": current,
                                    "view": true,
                                }),
                            );
                            s.run("algo.write_query", json!({ "element": element }));
                            cx.notify();
                        });
                        return;
                    }
                }
                // A double-click on a reference image where nothing of the
                // model is under it, or only a plane, opens it to change
                if opens
                    && !matches!(&pick, Some(ModelPick::Element(..)))
                    && pick.as_ref().is_none_or(|p| match p {
                        ModelPick::Object(o) => {
                            state.active().is_some_and(|d| d.plane_of(o).is_some())
                        }
                        ModelPick::Element(..) => false,
                    })
                    && let Some(image) = state.active().and_then(|d| d.ref_image_at(x, y, w, h))
                {
                    self.state.update(cx, |s, cx| {
                        s.run("ref_image.edit", json!({ "image": image }));
                        cx.notify();
                    });
                    return;
                }
                // A double-click on a face edits the feature that made it, or
                // the one copied where its maker copied it.
                let applying = state.active().is_some_and(|d| d.pane.applying.is_some());
                if opens
                    && !applying
                    && let Some(ModelPick::Element(body, element)) = &pick
                    && let Some(mut args) = state
                        .active()
                        .and_then(|d| d.face_edit(body, element, None))
                {
                    // a double-click is no choice of a tool: while one runs
                    // it is refused, as it was (`make_way_for`)
                    args["implicit"] = true.into();
                    let opened = args
                        .get("feature")
                        .and_then(Value::as_str)
                        .map(cad_core::ids::ObjectName::from);
                    self.state.update(cx, |s, cx| {
                        s.run("feature.edit", args);
                        // the tree shows what opened
                        crate::feature_tree::follow_view(s, opened);
                        cx.notify();
                    });
                    return;
                }
                // on a component's face in an assembly, edits its part in
                // context, opening the feature that made the face
                if opens
                    && !applying
                    && let Some(ModelPick::Element(component, element)) = &pick
                    && element.as_str().starts_with("Face")
                    && state.edits_in_context(component)
                {
                    let args = json!({
                        "component": component.to_string(),
                        "face": element.as_str(),
                    });
                    self.state.update(cx, |s, cx| {
                        s.run("assembly.edit_in_context", args);
                        cx.notify();
                    });
                    return;
                }
                // on a sketch's curve or point, edits the sketch
                if opens
                    && !applying
                    && let Some(ModelPick::Element(sketch, element)) = &pick
                    && crate::app_state::is_sketch_element(element)
                    && state.active().is_some_and(|d| d.is_sketch(sketch))
                {
                    let opened = sketch.clone();
                    let sketch = sketch.to_string();
                    self.state.update(cx, |s, cx| {
                        s.run("sketch.edit", json!({ "sketch": sketch, "implicit": true }));
                        crate::feature_tree::follow_view(s, Some(opened));
                        cx.notify();
                    });
                    return;
                }
                // a curved face while New Sketch picks: given, so it says
                // why it is not taken
                let pick = pick.or_else(|| state.refused_pick(x, y, w, h));
                let mut args = match &pick {
                    Some(ModelPick::Object(name)) => {
                        json!({ "object": name.to_string(), "extend": extend })
                    }
                    Some(ModelPick::Element(body, element)) => json!({
                        "object": body.to_string(),
                        "element": element.as_str(),
                        "extend": extend,
                    }),
                    None => json!({}),
                };
                // on a face, where: a hole goes there
                if let Some(ModelPick::Element(_, element)) = &pick
                    && element.as_str().starts_with("Face")
                    && let Some(p) = state.pick_point(x, y, w, h)
                {
                    args["at"] = json!([p.x, p.y, p.z]);
                }
                // the view's own click: the Group filter takes groups for
                // it, never for a row of the tree
                args["view"] = json!(true);
                // the gesture the keys make, or a double-click's
                // (`cad_tools::gesture`), and the face
                // beside an edge, the one under the pointer, for a loop round it
                let keys = gesture::Keys {
                    shift: extend,
                    ..self.mods.keys()
                };
                let press = gesture::read(keys, clicks, thing, gesture::Place::Model)
                    .unwrap_or_else(|| gesture::press(keys));
                args["gesture"] = json!(press.gesture.id());
                args["clicks"] = json!(clicks);
                if thing == gesture::Thing::Edge
                    && let Some(ModelPick::Element(object, _)) = &pick
                    && let Some((o, face)) = state.face_under(x, y, w, h)
                    && &o == object
                {
                    args["beside"] = json!(face.as_str());
                }
                // the tree shows the feature behind what was picked
                let follow = match &pick {
                    Some(ModelPick::Object(name)) => Some((name.clone(), None)),
                    Some(ModelPick::Element(body, element)) => {
                        Some((body.clone(), Some(element.as_str().to_owned())))
                    }
                    None => None,
                };
                // nothing taken where the filter leaves out what is there
                let left_out = match &pick {
                    None => state.left_out(x, y, w, h),
                    Some(_) => None,
                };
                self.state.update(cx, |s, cx| {
                    s.run("selection.set", args);
                    if let Some(why) = left_out {
                        s.say(why, false);
                    }
                    if let Some((object, element)) = &follow {
                        crate::feature_tree::follow_pick(s, object, element.as_deref());
                    }
                    cx.notify();
                });
            }
            DragKind::Navigator(Some(view)) => {
                self.state.update(cx, |s, cx| {
                    s.run(view_command(view), Value::Null);
                    cx.notify();
                });
            }
            _ => {}
        }
        cx.notify();
    }

    fn on_scroll(
        &mut self,
        e: &gpui::ScrollWheelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (delta, position, modifiers) = (e.delta, e.position, e.modifiers);
        // a trackpad's flick coasts on after the fingers lift: the view
        // stops with them (a wheel's clicks have no phases)
        if let ScrollDelta::Pixels(_) = delta {
            let phase = match e.touch_phase {
                gpui::TouchPhase::Started => ScrollPhase::Started,
                gpui::TouchPhase::Moved => ScrollPhase::Moved,
                // the system took the touch: it ends there too
                gpui::TouchPhase::Ended | gpui::TouchPhase::Cancelled => ScrollPhase::Ended,
            };
            if !self.scroll.takes(phase) {
                return;
            }
            // a two-finger turn begun over the model turns about where
            // the fingers touched; one with no phases about the centre
            if phase == ScrollPhase::Started {
                let local = self.local(position);
                let (w, h) = self.size(window);
                self.scroll_pivot =
                    self.state
                        .read(cx)
                        .orbit_centre(f64::from(local.x), f64::from(local.y), w, h);
            }
        }
        let local = self.local(position);
        let (w, h) = self.size(window);
        let (mx, my) = (f64::from(local.x), f64::from(local.y));
        let pivot = self.scroll_pivot;
        self.state.update(cx, |s, cx| {
            match delta {
                // a mouse wheel zooms by Settings › General's step (zoom_at
                // steps by 1/0.9 a step)
                ScrollDelta::Lines(lines) => {
                    let f = s.wheel_zoom(f64::from(lines.y));
                    s.zoom_at(f.ln() / (1.0f64 / 0.9).ln(), mx, my, w, h)
                }
                ScrollDelta::Pixels(p) => {
                    let (dx, dy) = (f64::from(p.x), f64::from(p.y));
                    // two fingers orbit or pan as Settings says, Shift the
                    // other (`navigation::TwoFinger`)
                    let pan = s.settings.navigation.two_finger == crate::navigation::TwoFinger::Pan;
                    if modifiers.platform || modifiers.control {
                        s.zoom_at(dy / 40.0, mx, my, w, h);
                    } else if modifiers.shift != pan {
                        s.pan_by_pixels(dx, dy, h);
                    } else {
                        s.orbit_by_pixels(-dx * 0.5, -dy * 0.5, pivot);
                    }
                }
            }
            s.view_moved(cx);
        });
    }
}

impl Render for Viewport {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // timed as commands are (`perf`): a render holds the window too
        let start = std::time::Instant::now();
        if self.state.read(cx).merging().is_some() {
            let view = self.merge_view(window, cx);
            let name = match self.side {
                None => "view",
                Some(cad_protocol::merge::Side::Ours) => "merge/ours",
                Some(cad_protocol::merge::Side::Theirs) => "merge/theirs",
            };
            return crate::targets::Named::region(view, || name.into()).into_any_element();
        }
        // 3D sketches as the view looks now (they are seen along it)
        self.state.update(cx, |s, _| s.relens());
        let view = self.view(window, cx);
        self.state.update(cx, |s, _| {
            s.perf
                .record(words::VIEWPORT_RENDER.text(), start.elapsed())
        });
        // the harness's `{"on": "view"}`: points in it by its middle
        crate::targets::Named::region(view, || "view".into()).into_any_element()
    }
}

impl Viewport {
    /// Presses, the wheel and a pinch over the view: a click's, a tool's and
    /// the camera's.
    fn hears_camera(
        mut root: gpui::Stateful<gpui::Div>,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            root = root.on_mouse_down(
                button,
                cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                    this.mods = Mods::from_keys(
                        crate::shell::primary(e.modifiers),
                        e.modifiers.alt,
                        e.modifiers.shift,
                    );
                    this.on_down(button, e.position, e.modifiers, e.click_count, window, cx)
                }),
            );
        }
        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            root = root
                .on_mouse_up(
                    button,
                    cx.listener(move |this, e: &gpui::MouseUpEvent, window, cx| {
                        // Shift alone adds (⌘ takes the whole)
                        let extend = cad_tools::gesture::adds(cad_tools::gesture::Keys {
                            primary: crate::shell::primary(e.modifiers),
                            alt: e.modifiers.alt,
                            shift: e.modifiers.shift,
                        });
                        this.on_up(button, e.position, extend, e.click_count, window, cx)
                    }),
                )
                .on_mouse_up_out(
                    button,
                    cx.listener(move |this, e: &gpui::MouseUpEvent, window, cx| {
                        // a second button let go outside: the drag goes on
                        if let Some(nb) = nav_button(button)
                            && this.held.len() > 1
                            && this.held.first() != Some(&nb)
                            && this.drag.is_some_and(|d| is_camera(d.kind))
                        {
                            this.held.retain(|&b| b != nb);
                            this.clicked = Some(nb);
                            this.navigate_as(e.position, window, cx);
                            return;
                        }
                        this.held.clear();
                        this.clicked = None;
                        if this.drag.is_some_and(|d| d.kind == DragKind::SketchDrag) {
                            this.state.update(cx, |s, _| s.sketch_drag_end());
                        }
                        // a handle let go outside the view keeps its last place
                        if this.drag.is_some_and(|d| d.kind == DragKind::ExtHandle) {
                            this.state.update(cx, |s, _| s.ext_handle_drag_end());
                        }
                        // as do a feature's handle and a component: also a
                        // drag a long task's hold came over,
                        // whose release the view no longer sees
                        if this.drag.is_some_and(|d| d.kind == DragKind::FeatureHandle) {
                            this.state.update(cx, |s, _| s.feature_drag_end());
                        }
                        if this.drag.is_some_and(|d| d.kind == DragKind::Gizmo) {
                            this.state.update(cx, |s, _| s.gizmo_release());
                        }
                        if this.drag.is_some_and(|d| d.kind == DragKind::ComponentDrag) {
                            this.state.update(cx, |s, _| s.assembly_drag_end());
                        }
                        this.drag = None;
                        cx.notify();
                    }),
                );
        }
        root = root
            .on_scroll_wheel(cx.listener(|this, e: &gpui::ScrollWheelEvent, window, cx| {
                this.on_scroll(e, window, cx)
            }))
            .on_pinch(cx.listener(|this, e: &gpui::PinchEvent, window, cx| {
                let local = this.local(e.position);
                let (w, h) = this.size(window);
                let steps = f64::from(e.delta) * 10.0;
                this.state.update(cx, |s, cx| {
                    s.zoom_at(steps, f64::from(local.x), f64::from(local.y), w, h);
                    s.view_moved(cx);
                });
            }));
        root
    }

    fn view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.render_frame(window, cx);
        self.time_frames(cx);
        self.turn_window(cx, window);
        self.hot.clear();
        let state = self.state.read(cx);
        // frames while what is drawn goes by the clock; not while a kernel
        // job runs: its reply wakes the ticker, which redraws, and a long
        // Background one (a projection, an autosave) drew the whole window
        // at frame rate for nothing
        if state.view_animating()
            || state.ext_playing()
            || self.drag.is_some_and(|d| d.moved)
            || self.renderer.as_ref().is_some_and(Renderer::refining)
        {
            window.request_animation_frame();
        }
        let t = state.theme.clone();
        let (w, h) = self.size(window);
        let doc = state.active();
        let mode = doc.map(|d| d.mode.clone()).unwrap_or(Mode::Model);
        // the Curves in Freeform: a 3D sketch's editor with no session
        let curves = doc.is_some_and(|d| d.curves_live());
        let in_sketch = matches!(mode, Mode::Sketch(_)) || curves;
        let picking = matches!(mode, Mode::Picking { .. });
        let tool = doc.and_then(|d| d.sketch_at_work()).and_then(|s| s.tool);

        let bounds_cell = self.bounds.clone();
        let this = cx.entity().downgrade();
        let leaving = this.clone();
        let mut root = div()
            .id("viewport")
            .relative()
            .flex_1()
            .min_h_0()
            .rounded(crate::kit::radius(VIEW_RADIUS))
            .overflow_hidden()
            .bg(c(t.cad.viewport_bg_bottom))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let old = bounds_cell.replace(bounds);
                        if old.size != bounds.size {
                            // Render at the new size in this very frame: a
                            // refresh asked for while drawing is dropped, and
                            // the old texture would show stretched until
                            // something else redraws. Overlays laid out at
                            // the old size catch up on the next frame.
                            let _ = this.update(cx, |v, cx| v.render_frame(window, cx));
                            window.on_next_frame(|window, _| window.refresh());
                        }
                        window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal)
                    },
                    // the pointer gone from the view, or onto what lies over
                    // it, by any move in the window: after a key gpui counts
                    // nothing as hovered and says nothing more of the view's
                    // hover until it is hovered again
                    move |_, hitbox, window, _| {
                        window.on_mouse_event(
                            move |_: &gpui::MouseMoveEvent, phase, window, cx| {
                                if phase == gpui::DispatchPhase::Bubble
                                    && !hitbox.is_hovered(window)
                                {
                                    let _ = leaving.update(cx, |v, cx| v.left(cx));
                                }
                            },
                        );
                    },
                )
                .absolute()
                .size_full(),
            );
        if self.target.is_some() {
            // `Surface` has no intrinsic size; size it explicitly or it is dropped.
            let shown = self.shown.clone();
            root = root.child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        if let Some(source) = shown.borrow().clone() {
                            window.paint_surface(bounds, source);
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
            // A surface ignores the rounded clip: cover its corners with the
            // backdrop so the view is rounded like the islands around it.
            let backdrop = c(t.ui.bg_window);
            root = root.child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        corners(bounds, crate::kit::radius_f(VIEW_RADIUS), backdrop, window)
                    },
                )
                .absolute()
                .size_full(),
            );
        }
        let editor = doc.and_then(|d| d.editor.as_ref()).filter(|_| in_sketch);
        let sketch_picking =
            editor.is_some_and(|e| !matches!(e.mode, crate::sketch_edit::EditMode::Select));
        let applying = doc.is_some_and(|d| d.pane.applying.is_some());
        if state.gizmo_hovered() || state.gizmo_dragging() {
            root = root.cursor_pointer();
        } else if picking
            || tool.is_some()
            || sketch_picking
            || applying
            || state.ext_axis_picking()
        {
            root = root.cursor(CursorStyle::Crosshair);
        } else if editor.is_some_and(|e| e.hover.is_some())
            || (doc.is_some_and(|d| d.hover.is_some()) && !matches!(mode, Mode::Sketch(_)))
            // a face of the model an open sketch picks
            || (doc.is_some_and(|d| d.hover_element.is_some()) && matches!(mode, Mode::Sketch(_)))
            || state
                .ext_tab()
                .is_some_and(|t| t.pick_hint().is_some() || t.hover_handle.is_some())
        {
            root = root.cursor_pointer();
        }

        // a part or assembly dragged from the PDM's pane goes into the
        // assembly where it is let go, once it is open
        if doc.is_some_and(|d| d.state.assembly.is_some() && d.opening.is_none()) {
            let ring = t.ui.accent;
            root = root
                .drag_over::<crate::pdm_browse_views::ItemDrag>(move |s, _, _, _| {
                    s.border_2().border_color(c(ring))
                })
                .on_drop(
                    cx.listener(|this, d: &crate::pdm_browse_views::ItemDrag, window, cx| {
                        let at = this.local(window.mouse_position());
                        let (w, h) = this.size(window);
                        let (x, y) = (f64::from(at.x), f64::from(at.y));
                        let item = d.item;
                        this.state.update(cx, |s, cx| {
                            s.run(
                                "pdm.insert",
                                serde_json::json!({ "item": item, "drop": [x, y, w, h] }),
                            );
                            cx.notify();
                        });
                    }),
                );
        }
        root = root
            // Leaving the view leaves nothing lit in it: a region hovered on
            // the way out stayed filled, and under a see-through preview
            // reads as picked.
            .on_hover(cx.listener(|this, on: &bool, window, cx| {
                // a key pressed makes gpui count nothing as hovered until
                // the pointer moves: it is where it was, and so is what it
                // lights; leaving after it is `left`'s
                if !*on && !window.last_input_was_keyboard() {
                    this.left(cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, window, cx| {
                this.mods = Mods::from_keys(
                    crate::shell::primary(e.modifiers),
                    e.modifiers.alt,
                    e.modifiers.shift,
                );
                if this.drag.is_none() && crate::kit::on_what_is_over_the_view(e.position) {
                    this.left(cx);
                    return;
                }
                this.pointer = Some(e.position);
                this.on_move(e.position, window, cx)
            }));
        root = Self::hears_camera(root, cx);

        if let Some(tab) = state.ext_tab() {
            root = root.children(crate::extension_views::layer_marks(&t, tab, w, h));
            root = root.children(crate::extension_views::view_overlays(
                &self.state,
                state,
                tab,
            ));
            root = root.children(crate::extension_motion_views::overlays(
                &self.state,
                state,
                tab,
                w,
                h,
            ));
            root = root.children(crate::extension_views::handle_dots(&t, tab, w, h));
            // the part's display as a part's view has it, its motion's
            // chip (Exaggeration) under it
            root = root.child(crate::part_panels::display_controls(
                &self.state,
                state,
                10. + NAV_SIZE,
                crate::extension_motion_views::corner_chip(&self.state, state, tab),
            ));
            let camera = tab.camera;
            root = root.child(self.navigator(&t, &camera, cx));
            return root;
        }
        let Some(doc) = doc else {
            return root;
        };
        let camera = doc.camera;
        let project = |p: [f64; 3]| camera.project(glam::DVec3::from_array(p), w, h);

        // A plane's corners while it is hovered or selected, to drag its
        // size by: the one under the pointer or dragged
        // larger, the pointer a resize arrow along its diagonal
        let dragged = doc.plane_drag.as_ref().map(|g| (g.plane.clone(), g.corner));
        let mut resize = None;
        for plane in doc.sizable_planes() {
            let spots = doc.plane_quad(plane).map(|p| project(p.to_array()));
            for (k, spot) in spots.iter().enumerate() {
                let Some(spot) = *spot else {
                    continue;
                };
                let held = dragged
                    .as_ref()
                    .is_some_and(|(n, c)| n == &plane.name && *c == k);
                let near = self.near(spot, crate::app_state::plane_size::PLANE_HANDLE_PX);
                if (held || near)
                    && let Some(far) = spots[(k + 2) % 4]
                {
                    resize = Some(if (spot.0 - far.0) * (spot.1 - far.1) > 0.0 {
                        CursorStyle::ResizeUpLeftDownRight
                    } else {
                        CursorStyle::ResizeUpRightDownLeft
                    });
                }
                root = root.child(plane_handle(spot, held || near, &t));
            }
        }
        // the corners of the image the Reference Image tool shows, to drag
        // its edges by, drawn as a plane's are
        if let Some(quad) = doc
            .ref_tool_quad()
            .filter(|_| doc.ref_image_tool.as_ref().is_some_and(|t| !t.viewing))
        {
            let spots = quad.map(|p| project(p.to_array()));
            let held = doc.ref_drag.as_ref().map(|g| g.corner);
            for (k, spot) in spots.iter().enumerate() {
                let Some(spot) = *spot else {
                    continue;
                };
                let near = self.near(spot, crate::app_state::plane_size::PLANE_HANDLE_PX);
                if (held == Some(k) || near)
                    && let Some(far) = spots[(k + 2) % 4]
                {
                    resize = Some(if (spot.0 - far.0) * (spot.1 - far.1) > 0.0 {
                        CursorStyle::ResizeUpLeftDownRight
                    } else {
                        CursorStyle::ResizeUpRightDownLeft
                    });
                }
                root = root.child(plane_handle(spot, held == Some(k) || near, &t));
            }
        }
        if let Some(cursor) = resize {
            root = root.cursor(cursor);
        }

        // The selected plane's context toolbar, just outside the corner its
        // name lies in (`viewport_scene::plane_labels`: no badge, nothing
        // over the model)
        if matches!(mode, Mode::Model)
            && let Some(name) = doc.selected_plane()
            && doc.plane_drawn(name)
            && let Some(plane) = doc.all_planes().iter().find(|p| &p.name == name)
        {
            let corner = match crate::viewport_scene::plane_labels(doc, w, h)
                .into_iter()
                .find(|(n, _)| n == name)
            {
                Some((_, at)) => at.corner,
                None => doc.plane_quad(plane)[3],
            };
            if let Some((cx, cy)) = project(corner.to_array()) {
                root = root.child(context_toolbar(
                    &self.state,
                    state,
                    &t,
                    cx,
                    cy - 44.,
                    doc.plane_visible(&plane.name),
                ));
            }
        }

        // Origin point, unless a solid is in front of it; in a sketch one
        // of its points, as big as they are (Settings' Point size). In the
        // model it lights as a point does, hovered, selected or held by a
        // tool, larger then: it is clicked and hovered in
        // the view and from its tree row (`refgeom_view::at`)
        // hidden (its row's Hide, Toggle Origin), it is
        // drawn only while hovered or selected, and in a sketch, where it is
        // one of its points to draw from and relate to
        let origin_shows = doc.editor.is_some()
            || match (
                &doc.assembly,
                doc.state.part.as_ref().and_then(|p| p.origin.as_ref()),
            ) {
                (Some(v), _) => !v.origin_hidden,
                (None, Some(o)) => crate::refgeom_view::drawn(doc, &o.point),
                (None, None) => true,
            };
        if origin_shows
            && let Some((x, y)) = project([0.0; 3])
            && !cad_render::raypick::hides(&doc.scene, &camera, glam::DVec3::ZERO, x, y, w, h)
        {
            let lit = doc
                .state
                .part
                .as_ref()
                .and_then(|p| p.origin.as_ref())
                .filter(|_| doc.editor.is_none())
                .and_then(|o| crate::refgeom_view::lit(doc, &t, &o.point));
            let r = doc
                .editor
                .as_ref()
                .map_or(if lit.is_some() { 5.0 } else { 3.5 }, |e| {
                    e.look.point_radius(false) as f32
                });
            root = root.child(
                div()
                    .absolute()
                    .left(px(x as f32 - r))
                    .top(px(y as f32 - r))
                    .size(px(2. * r))
                    .rounded_full()
                    .bg(c(lit.unwrap_or(t.cad.sketch_origin))),
            );
        }

        // What stands at the top, one under another: what the view is in, then
        // what is under way there (picking, turning to face the plane, a
        // sketch's Snap bar).
        let mut banners: Vec<gpui::AnyElement> = vec![];
        // a read-only document's (the PDM)
        banners.extend(crate::pdm_doc_views::banner(&self.state, state));
        // a branch merged into it, not committed yet
        banners.extend(crate::pdm_merge_view::strip(&self.state, state));
        // a part edited in an assembly's context
        banners.extend(crate::in_context_view::banner(&self.state, state));
        banners.extend(crate::in_context_view::still_uses(&self.state, state));
        banners.extend(crate::assembly_panels::isolate_pill(&self.state, state));
        banners.extend(crate::exploded_view::pill(&self.state, state));
        banners.extend(crate::section_views::pill(&self.state, state));
        banners.extend(crate::evaluate_panels::folded_pill(&self.state, state));
        if picking {
            // Edit Sketch Plane's picking says whose plane it picks
            let replane = match &doc.mode {
                crate::app_state::Mode::Picking {
                    replane: Some(sketch),
                    ..
                } => Some(doc.label_of(sketch)),
                _ => None,
            };
            let (icon, title, asks) = match &replane {
                Some(label) => (
                    "plane",
                    words::EDIT_SKETCH_PLANE.text(),
                    words::pick_where_label_goes_a_plane(&label).to_string(),
                ),
                None => (
                    "sketch",
                    words::NEW_SKETCH.text(),
                    words::PICK_A_PLANE_OR_A_FLAT.text().to_owned(),
                ),
            };
            banners.push(IntoElement::into_any_element(
                prompt(&t, true)
                    .child(ic(icon, 16., t.ui.accent))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(title),
                    )
                    // what it takes; given something else (a curved
                    // face), said at once in the error colour
                    // (why, where more than that: Edit Sketch Plane's face
                    // refused)
                    .child(if doc.plane_refused {
                        div()
                            .text_color(c(t.ui.error))
                            .child(doc.plane_why.as_ref().map_or_else(
                                || crate::app_state::SKETCH_PLANE.text().into(),
                                |w| w.to_string(),
                            ))
                    } else {
                        div().text_color(c(t.ui.text_muted)).child(asks)
                    })
                    .child(
                        div()
                            .id("cancel-picking")
                            .h(px(24.))
                            .ml(px(4.))
                            .px(px(8.))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .rounded(crate::kit::radius(6.))
                            .border_1()
                            .border_color(c(t.ui.border))
                            .text_size(px(12.))
                            .text_color(c(t.ui.text))
                            .hover(|s| s.bg(c(t.ui.bg_hover)))
                            .child(cad_words::app::CANCEL.text())
                            // the keymap's key
                            .children(
                                state
                                    .key_label("selection.clear")
                                    .map(|k| key_hint(k, t.ui.text_faint, 12.)),
                            )
                            .on_mouse_down(MouseButton::Left, |_, _, cx: &mut App| {
                                cx.stop_propagation()
                            })
                            .on_click(command(&self.state, "selection.clear", Value::Null))
                            .named(|| "view/cancel-picking".into()),
                    ),
            ));
        }
        // Apply with nothing selected: clicks on bodies give them the look
        if let Some((kind, name)) = &doc.pane.applying {
            let lib = doc.library();
            let chip = match name.as_deref().and_then(|n| lib.look_of(*kind, n)) {
                Some(look) => crate::part_panels::look_chip(&look, 18.),
                None => ic(
                    match kind {
                        cad_core::materials::LookKind::Material => "chip-none",
                        cad_core::materials::LookKind::Finish => "chip-raw",
                    },
                    18.,
                    t.ui.text_faint,
                )
                .into_any_element(),
            };
            let what = name.as_deref().map_or_else(
                || cad_core::materials::fixed_row_shown(*kind).to_owned(),
                |n| doc.look_name(*kind, n),
            );
            // what a click takes: a face, its body or the part; a
            // material goes on a body or the part
            use crate::app_state::face_finishes::ApplyLevel;
            let level = doc.pane.apply_level.for_kind(*kind);
            // an assembly's third level is a component (prkn.3)
            let assembly = doc.state.assembly.is_some();
            let levels: &[(ApplyLevel, &str)] = match kind {
                cad_core::materials::LookKind::Finish if assembly => &[
                    (ApplyLevel::Face, words::FACE.text()),
                    (ApplyLevel::Body, words::BODY.text()),
                    (ApplyLevel::Part, words::COMPONENT.text()),
                ],
                cad_core::materials::LookKind::Finish => &[
                    (ApplyLevel::Face, words::FACE.text()),
                    (ApplyLevel::Body, words::BODY.text()),
                    (ApplyLevel::Part, words::PART.text()),
                ],
                cad_core::materials::LookKind::Material => &[
                    (ApplyLevel::Body, words::BODY.text()),
                    (ApplyLevel::Part, words::PART.text()),
                ],
            };
            let st = self.state.clone();
            let choice = crate::controls::segmented(
                "apply-level",
                &t,
                crate::controls::Tone::Subtle,
                levels
                    .iter()
                    .map(|(l, label)| crate::controls::Segment::new(*l, *label))
                    .collect(),
                Some(&level),
                move |l: ApplyLevel, _, cx| {
                    st.update(cx, |s, cx| {
                        s.run("look.apply_level", json!({ "level": l.arg() }));
                        cx.notify();
                    })
                },
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx: &mut App| {
                cx.stop_propagation()
            });
            banners.push(IntoElement::into_any_element(
                prompt(&t, true)
                    .child(chip)
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(words::apply_what(&what).to_string()),
                    )
                    .child(div().text_color(c(t.ui.text_muted)).child(words::TO.text()))
                    .child(choice)
                    .child(
                        div()
                            .text_color(c(t.ui.text_muted))
                            .child(level.hint(assembly)),
                    )
                    .child(
                        div()
                            .id("apply-done")
                            .h(px(24.))
                            .ml(px(4.))
                            .px(px(8.))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .rounded(crate::kit::radius(6.))
                            .border_1()
                            .border_color(c(t.ui.border))
                            .text_size(px(12.))
                            .text_color(c(t.ui.text))
                            .hover(|s| s.bg(c(t.ui.bg_hover)))
                            .child(words::DONE.text())
                            .children(
                                state
                                    .key_label("selection.clear")
                                    .map(|k| key_hint(k, t.ui.text_faint, 12.)),
                            )
                            .on_mouse_down(MouseButton::Left, |_, _, cx: &mut App| {
                                cx.stop_propagation()
                            })
                            .on_click(command(&self.state, "selection.clear", Value::Null))
                            .named(|| "view/apply-done".into()),
                    ),
            ));
        }
        // the dimensions of the sketches a feature being edited uses, under
        // the panels
        if !doc.pane_sketches.is_empty() {
            root = root.children(crate::sketch_overlay::pane_dimensions(
                &self.state,
                doc,
                &t,
                w,
                h,
            ));
        }
        // the transform gizmo, over the model, under the panels
        let marks = state.gizmo_marks(w, h);
        if !marks.is_empty() {
            root = root.child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| paint_marks(&marks, bounds.origin, window),
                )
                .absolute()
                .size_full(),
            );
        }
        if let Some(tool) = &doc.feature_tool {
            root = root.children(crate::feature_overlay::panel(&self.state, state, tool, &t));
            // to a sketch it uses, out of view
            root = root.children(crate::feature_overlay::go_to_sketch(
                &self.state,
                state,
                doc,
                &t,
                w,
                h,
            ));
        }
        // an assembly's Mate panel, Insert Components list and Isolate
        root = root
            .children(crate::assembly_panels::mate_panel(&self.state, state))
            .children(crate::assembly_panels::pattern_panel(&self.state, state))
            // the Reference Image tool's panel
            .children(crate::ref_image_view::panel(&self.state, state))
            .children(crate::assembly_panels::transform_panel(&self.state, state))
            .children(crate::curves_move_view::panel(&self.state, state))
            .children(crate::curves_fit_view::panel(&self.state, state))
            .children(crate::assembly_panels::insert_panel(&self.state, state))
            .children(crate::assembly_panels::paste_panel(&self.state, state))
            .children(crate::assembly_panels::split_panel(&self.state, state))
            .children(crate::sub_assembly_view::panel(&self.state, state))
            .children(crate::exploded_view::panel(&self.state, state))
            // the Section tool's card and keys
            .children(crate::evaluate_panels::section_tool(&self.state, state));
        // Show Me How's card, under the navigator, and the label beside
        // what its step says to click
        let spot = crate::show_me_view::spot(state, w as f32, h as f32);
        root = root.children(crate::show_me_view::label(state, &t, &spot));
        // an outline's relations and dimensions under the order to click in,
        // which a slot's or a polygon's own relations would cover
        if let Some(d) = state.active() {
            root = root.children(crate::sketch_overlay::outline_marks(d, &t, w, h));
        }
        root = root.children(crate::show_me_view::outline_clicks(
            state, &t, w as f32, h as f32,
        ));
        // clear of a sketch's docks at the view's right, where they show
        let docked = state.active().is_some_and(|d| {
            d.editor.is_some()
                && (d.session().is_some_and(|s| !s.orienting)
                    || (d.curves_docked() && d.curves_side_docks()))
        });
        let right = match docked {
            true => crate::sketch_docks::side_reach() + 10.,
            false => 10.,
        };
        root = root.children(crate::show_me_view::card(
            &self.state,
            state,
            &t,
            (8. + NAV_SIZE + 10., right),
            crate::show_me_view::away_label(state, &spot),
        ));
        // a boundary's curves numbered in their direction's colour, a
        // fill's edges in the accent, at their middles: the numbers their panels list them by
        // a tool on its contract's numbered picks, round in their mark's
        // colour (its guides' are square, below)
        let marked = doc
            .marked_picks()
            .into_iter()
            .filter_map(|(mark, i, _, points)| {
                let color = match mark {
                    cad_tools::Mark::First => t.cad.direction_first,
                    cad_tools::Mark::Second => t.cad.direction_second,
                    cad_tools::Mark::Numbered => t.ui.accent,
                    _ => return None,
                };
                Some((color, i, points))
            });
        for (color, i, points) in marked {
            let mid = halfway(&points);
            let Some((x, y)) = project(mid.to_array()) else {
                continue;
            };
            root = root.child(
                div()
                    .absolute()
                    .left(px(x as f32 - 9.))
                    .top(px(y as f32 - 9.))
                    .size(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(c(color))
                    .border_1()
                    .border_color(c(t.ui.bg_base))
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.bg_base))
                    .child((i + 1).to_string()),
            );
        }
        // a fill's guides numbered in their colour as
        // its panel lists them, square where its edges' are round: a
        // curve's at its middle, a point's beside it, not over its cross
        let guides = doc
            .marked_picks()
            .into_iter()
            .filter(|(mark, ..)| *mark == cad_tools::Mark::Guide)
            .map(|(_, i, _, points)| (i, points));
        for (i, points) in guides {
            let (at, (dx, dy)) = match points.as_slice() {
                [p] => (*p, (14.0, -14.0)),
                _ => (halfway(&points), (0.0, 0.0)),
            };
            let Some((x, y)) = project(at.to_array()) else {
                continue;
            };
            root = root.child(
                div()
                    .absolute()
                    .left(px((x + dx) as f32 - 9.))
                    .top(px((y + dy) as f32 - 9.))
                    .size(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(crate::kit::radius(4.))
                    .bg(c(t.cad.guide))
                    .border_1()
                    .border_color(c(t.ui.bg_base))
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.bg_base))
                    .child((i + 1).to_string()),
            );
        }
        if let Some(tool) = &doc.feature_tool
            && tool.has_handle()
            && let Some(at) = doc.camera.project(tool.tip(), w, h)
        {
            let dragging = matches!(
                self.drag,
                Some(Drag {
                    kind: DragKind::FeatureHandle,
                    ..
                })
            );
            let near = self.near(at, 14.0);
            root = root.children(crate::feature_overlay::handle(
                &self.state,
                tool,
                at,
                dragging || near,
                &t,
            ));
        }
        if let Some(tool) = &doc.feature_tool {
            // on its contract: its gizmos besides the main one's (`gizmos`),
            // each its dot and its value
            for (i, g) in crate::gizmos::of(tool)
                .into_iter()
                .filter(|g| !g.main)
                .enumerate()
            {
                let Some(at) = doc.camera.project(g.tip(), w, h) else {
                    continue;
                };
                let dragging = tool.gizmo_drag.is_some_and(|d| d.param == g.param);
                let near = self.near(at, 14.0);
                root = root.children(crate::feature_overlay::extra_handle(
                    100 + i,
                    g.label,
                    at,
                    dragging || near,
                    &t,
                ));
            }
        }
        // how far a mate with limits goes: its ends, and where it is
        for r in crate::mate_reach::of(doc) {
            let place = |p| doc.camera.project(p, w, h);
            root = root.children(crate::feature_overlay::reach_marks(&r, place, &t));
        }
        // a component pattern's, an exploded view's step's
        let of_patterns = crate::pattern_gizmo::of(doc);
        for (i, g) in (of_patterns.into_iter().chain(crate::exploded::gizmo(doc))).enumerate() {
            let Some(at) = doc.camera.project(g.tip(), w, h) else {
                continue;
            };
            let hot = matches!(
                self.drag,
                Some(Drag {
                    kind: DragKind::FeatureHandle,
                    ..
                })
            ) || self.near(at, 14.0);
            root = root.children(crate::feature_overlay::extra_handle(
                i, g.label, at, hot, &t,
            ));
        }
        // a pattern's copies, a dot each while its box of those to leave
        // out takes the clicks
        if let Some(tool) = &doc.feature_tool {
            let skipped = tool
                .op
                .as_ref()
                .and_then(crate::feature_ops::Op::pattern)
                .map(|p| p.skipped(tool.value))
                .unwrap_or_default();
            for (place, at) in crate::tool_bind::copies_shown(tool) {
                let Some(at) = doc.camera.project(at, w, h) else {
                    continue;
                };
                let near = self.near(at, crate::app_state::INSTANCE_PX);
                root = root.child(crate::feature_overlay::instance_dot(
                    at,
                    skipped.contains(&place),
                    near,
                    &t,
                ));
            }
        }
        // Measure's distances: a dot at each
        // end, each value beside its line, tagged where there are several
        // (Min, Centre, Max) and stacked where they would cover each other;
        // Point to Point's points to drag, one down already shown
        {
            use crate::evaluate::{Gauge, MeasureMode};
            let gauges = crate::evaluate::gauges(doc);
            let mut dots: Vec<(f64, f64)> = vec![];
            let mut dot = |at: (f64, f64)| {
                if !dots.iter().any(|d| (d.0 - at.0).hypot(d.1 - at.1) < 3.0) {
                    dots.push(at);
                }
            };
            for g in gauges.iter().filter(|g| g.length > 1e-9) {
                for end in g.ends {
                    if let Some(at) = doc.camera.project(end, w, h) {
                        dot(at);
                    }
                }
            }
            let points = doc.evaluate.panel == Some(crate::evaluate::EvalPanel::Measure)
                && doc.evaluate.measure_mode == MeasureMode::Points;
            if !points {
                root = root.children(
                    dots.iter()
                        .map(|&at| crate::feature_overlay::measure_dot(at, 8.0, &t)),
                );
            }
            let several = gauges.len() > 1;
            let mut anchors = vec![];
            let mut sizes = vec![];
            let mut texts = vec![];
            for g in gauges.iter().filter(|g| g.length > 1e-9) {
                let Some((x, y)) = doc.camera.project((g.ends[0] + g.ends[1]) / 2.0, w, h) else {
                    continue;
                };
                let value = doc.units.show(g.length, cad_core::units::Quantity::Length);
                let text = if several && g.gauge != Gauge::Points {
                    format!("{} {value}", g.gauge.tag())
                } else {
                    value.to_string()
                };
                // the chip's size as it draws: 12 px mono, its padding and
                // border
                sizes.push((text.chars().count() as f64 * 7.3 + 16.0, 20.0));
                anchors.push((x + 10.0, y - 12.0));
                texts.push(text);
            }
            let spots = crate::evaluate::stack_labels(&anchors, &sizes);
            for (text, (x, y)) in texts.into_iter().zip(spots) {
                root = root.child(crate::feature_overlay::value_chip(&t, text, x, y));
            }
            if points {
                for (i, p) in doc.evaluate.points.iter().enumerate() {
                    let Some(at) = p.and_then(|p| doc.camera.project(p, w, h)) else {
                        continue;
                    };
                    let hot = doc.evaluate.point_drag == Some(i)
                        || (doc.evaluate.point_drag.is_none()
                            && doc.evaluate.point_hover == Some(i));
                    let size = if hot { 15.0 } else { 11.0 };
                    root = root.child(crate::feature_overlay::measure_dot(at, size, &t));
                }
            }
        }
        // while the gizmo is dragged, its value beside the pointer
        if let (Some(label), Some(m)) = (state.gizmo_label(), self.mouse) {
            root = root.child(crate::feature_overlay::value_chip(
                &t,
                label,
                f64::from(m.x) + 18.0,
                f64::from(m.y) - 30.0,
            ));
        }
        // the sketch's marks (points, glyphs, dimension values), under the
        // docks as its curves are; what is typed and the toolbar by the
        // selection over them, below
        // a tool running in Freeform: the points of the curves it holds,
        // to drag
        if doc.curves_tweak()
            && let Some(e) = &doc.editor
        {
            let look = crate::viewport_scene::curves_look(doc, &t);
            root = root.children(crate::sketch_overlay::tweak_points(doc, e, &look, w, h));
        }
        let mut sketch_top = vec![];
        if doc.sketch_at_work().is_some()
            && let Some(e) = &doc.editor
        {
            // Freeform's Curves in their own look (`curves_look`)
            let look = crate::viewport_scene::curves_look(doc, &t);
            let layers =
                crate::sketch_overlay::overlay(&self.state, &state.keymap, doc, e, &look, w, h);
            root = root.children(layers.marks);
            sketch_top = layers.top;
        }
        if let Some(s) = doc.session() {
            if s.orienting {
                banners.push(IntoElement::into_any_element(
                    prompt(&t, false)
                        .child(
                            div()
                                .text_color(c(t.ui.text_muted))
                                .child(words::NORMAL_TO.text()),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(
                                    s.plane
                                        .as_ref()
                                        .and_then(|p| doc.plane_label(p))
                                        .unwrap_or(words::THE_SKETCH_PLANE.text())
                                        .to_owned(),
                                ),
                        ),
                ));
            } else if let Some(e) = &doc.editor {
                root = root.children(crate::sketch_docks::docks(&self.state, state, e, &t));
                banners.extend(crate::sketch_docks::snap_bar(&self.state, state, e, &t));
                banners.extend(crate::sketch_docks::template_pill(state, doc, &t));
            }
        } else if doc.curves_docked()
            && let Some(e) = &doc.editor
        {
            // Freeform: the Curves' docks, a 3D sketch's own, the side ones away while a tool's card
            // is up
            root = root.children(crate::sketch_docks::docks(&self.state, state, e, &t));
            banners.extend(crate::sketch_docks::snap_bar(&self.state, state, e, &t));
        }
        // clear of the display controls at the right and the selection pane at
        // the left
        let left = match crate::part_panels::free_select_pane_shows(state) {
            true => crate::kit::dense_f(crate::part_panels::FREE_SELECT_WIDTH),
            false => 0.,
        };
        let clear = (left, display_room());
        root = root.children(crate::view_banners::stack_in(banners, clear, w as f32));
        root = root.children(sketch_top);
        if doc.sketch_at_work().is_some()
            && let Some(e) = &doc.editor
        {
            // a sketch tool's pane, bottom left
            root = root.children(crate::sketch_pane::pane(&self.state, state, e));
            // The next step by the cursor until the tool has values to show.
            if let (Some(tool), Some(m)) = (&e.tool, self.mouse)
                && !tool.busy()
                && e.fields().is_empty()
                && self.drag.is_none()
            {
                root = root.child(
                    div()
                        .absolute()
                        .left(m.x + px(16.))
                        .top(m.y + px(16.))
                        .px(px(5.))
                        .py(px(1.))
                        .rounded(crate::kit::radius(4.))
                        .bg(c(t.cad.viewport_bg_bottom))
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_muted))
                        .grows_to_text()
                        .child(tool.out.hint.render().into_owned()),
                );
            }
        }
        if let Some(d) = self
            .drag
            .filter(|d| matches!(d.kind, DragKind::SketchBox | DragKind::ModelBox))
        {
            let (a, b) = (self.local(d.start), self.local(d.last));
            let window = b.x >= a.x;
            let (border, fill) = if window {
                (t.ui.accent, t.ui.accent_bg)
            } else {
                (t.ui.success, t.ui.success.with_alpha(0.12))
            };
            root = root.child(
                div()
                    .absolute()
                    .left(a.x.min(b.x))
                    .top(a.y.min(b.y))
                    .w((b.x - a.x).abs())
                    .h((b.y - a.y).abs())
                    .border_1()
                    .border_color(c(border))
                    .bg(c(fill)),
            );
        }

        // left of the navigator, against the top as the sketch's snapping
        // dock: Render, its looks, Edges, Perspective
        root = root.child(crate::part_panels::display_controls(
            &self.state,
            state,
            10. + NAV_SIZE,
            None,
        ));
        // the selection filter, and Freeform's Sketches switch, top left
        // (everywhere a click selects)
        root = root.children(crate::part_panels::free_select_pane(&self.state, state));
        // the material or finish picked in the Materials tab
        if let Some(panel) = crate::part_panels::material_panel(&self.state, state) {
            root = root.child(panel);
        }
        // Measure, Mass Properties, Section View
        if let Some(panel) = crate::evaluate_panels::panel(&self.state, state) {
            root = root.child(panel);
        }
        // a part opening, or its first build under way,
        // unless a long task's hold says it over the view;
        // Stop closes it, stopping its file's read: without
        // asking only while the file is read, else as its tab's × does (a
        // part reopened from its autosave loads with work not saved)
        let stop = state.active().filter(|d| d.loading).map(|d| {
            let close = match d.opening {
                Some(_) => serde_json::json!({ "doc": d.id.0, "force": true }),
                None => serde_json::json!({ "doc": d.id.0 }),
            };
            crate::kit::loading_stop(&self.state, &t, &d.state.label, close)
        });
        let loading = (state.loading() && state.held_task().is_none()).then(|| {
            crate::kit::loading_overlay(&t, state.loading_held(), state.loading_step(), stop)
        });
        root = root.child(self.navigator(&t, &camera, cx));
        root.children(loading)
    }
}

/// The pill at the top centre of the view (picking, turning face-on).
fn prompt(t: &cad_theme::Theme, focus: bool) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(38.))
        .pl(px(12.))
        .pr(px(if focus { 6. } else { 12. }))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(if focus {
            t.ui.border_focus
        } else {
            t.ui.border
        }))
        .shadow(float_shadow(t, 6., 20.))
        .grows_to_text()
}

/// The view's corner radius, the islands' (feature tree, command bar).
const VIEW_RADIUS: f32 = 10.;

/// Fills the four corners of `bounds` outside a quarter circle of radius
/// `r` (cubic arcs, κ = 0.5523).
pub(crate) fn corners(bounds: Bounds<Pixels>, r: f32, color: gpui::Hsla, window: &mut Window) {
    if r <= 0. {
        return;
    }
    let (x0, y0) = (bounds.origin.x, bounds.origin.y);
    let (x1, y1) = (x0 + bounds.size.width, y0 + bounds.size.height);
    let r = px(r);
    let k = r * 0.4477;
    // Each: the corner, then along one edge to where the arc starts, the
    // arc to the other edge, and back to the corner.
    let shapes = [
        (
            (x0, y0),
            (x0 + r, y0),
            (x0 + k, y0),
            (x0, y0 + k),
            (x0, y0 + r),
        ),
        (
            (x1, y0),
            (x1, y0 + r),
            (x1, y0 + k),
            (x1 - k, y0),
            (x1 - r, y0),
        ),
        (
            (x1, y1),
            (x1 - r, y1),
            (x1 - k, y1),
            (x1, y1 - k),
            (x1, y1 - r),
        ),
        (
            (x0, y1),
            (x0, y1 - r),
            (x0, y1 - k),
            (x0 + k, y1),
            (x0 + r, y1),
        ),
    ];
    for (corner, from, ca, cb, to) in shapes {
        let mut path = PathBuilder::fill();
        path.move_to(point(corner.0, corner.1));
        path.line_to(point(from.0, from.1));
        path.cubic_bezier_to(point(to.0, to.1), point(ca.0, ca.1), point(cb.0, cb.1));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}

/// Paints the gizmo's marks (`cad_render::gizmo`), given in the
/// view's pixels, from `origin`.
fn paint_marks(marks: &[cad_render::gizmo::Mark], origin: Point<Pixels>, window: &mut Window) {
    use cad_render::gizmo::Mark;
    let at = |p: [f64; 2]| origin + point(px(p[0] as f32), px(p[1] as f32));
    let ring = |centre: [f64; 2], r: f64| -> Vec<[f64; 2]> {
        (0..=40)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 40.0;
                [centre[0] + r * a.cos(), centre[1] + r * a.sin()]
            })
            .collect()
    };
    let stroke = |points: &[[f64; 2]], width: f64, color, window: &mut Window| {
        let [first, rest @ ..] = points else { return };
        if rest.is_empty() {
            return;
        }
        let mut path = PathBuilder::stroke(px(width as f32));
        path.move_to(at(*first));
        for p in rest {
            path.line_to(at(*p));
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, c(color));
        }
    };
    let fill = |points: &[[f64; 2]], color, window: &mut Window| {
        let [first, rest @ ..] = points else { return };
        if rest.len() < 2 {
            return;
        }
        let mut path = PathBuilder::fill();
        path.move_to(at(*first));
        for p in rest {
            path.line_to(at(*p));
        }
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, c(color));
        }
    };
    for m in marks {
        match m {
            Mark::Line {
                points,
                width,
                color,
            } => stroke(points, *width, *color, window),
            Mark::Shape { points, fill: f } => fill(points, *f, window),
            Mark::Circle {
                at: centre,
                radius,
                fill: f,
                outline,
            } => {
                let points = ring(*centre, *radius);
                if let Some(f) = f {
                    fill(&points, *f, window);
                }
                if let Some((width, color)) = outline {
                    stroke(&points, *width, *color, window);
                }
            }
        }
    }
}

/// The point half way along a polyline.
fn halfway(points: &[glam::DVec3]) -> glam::DVec3 {
    let total: f64 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = total * 0.5;
    for w in points.windows(2) {
        let d = w[0].distance(w[1]);
        if d >= left && d > 0.0 {
            return w[0].lerp(w[1], left / d);
        }
        left -= d;
    }
    points.first().copied().unwrap_or_default()
}

/// A plane's corner handle: a dot in the drag handles'
/// colour, as a tool's are, larger under the pointer or while dragged.
fn plane_handle(at: (f64, f64), hot: bool, t: &cad_theme::Theme) -> gpui::Div {
    let size = if hot { 13.0 } else { 9.0 };
    div()
        .absolute()
        .left(px(at.0 as f32 - size / 2.0))
        .top(px(at.1 as f32 - size / 2.0))
        .size(px(size))
        .rounded(px(size))
        .bg(c(t.cad.manipulator))
        .border_2()
        .border_color(c(t.cad.viewport_bg_bottom))
}

/// The selected plane's toolbar under its label: Sketch, Normal To, Hide
/// or Show, each with its key from the keymap (`AppState::key_label`), so
/// a remapped key shows its new chord and one that means something else
/// here shows none.
fn context_toolbar(
    state: &Entity<AppState>,
    app: &AppState,
    t: &cad_theme::Theme,
    x: f64,
    y: f64,
    visible: bool,
) -> impl IntoElement {
    let stop = |_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App| cx.stop_propagation();
    // `key_for`: the command whose key does it (H shows what is hidden,
    // as Hide's key toggles)
    let icon_button = |id: &'static str,
                       icon: &'static str,
                       cmd: &'static str,
                       title: &'static str,
                       key_for: &'static str| {
        let theme = t.clone();
        let keys = app.key_label(key_for);
        div()
            .id(id)
            .size(px(30.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(7.))
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .child(ic(icon, 17., t.ui.text))
            .on_mouse_down(MouseButton::Left, stop)
            .on_click(command(state, cmd, Value::Null))
            .tooltip(move |_, cx| Tooltip::view(title, keys.clone(), &theme, cx))
            .named(move || format!("ctx/{cmd}"))
    };
    div()
        .absolute()
        .left(px(x as f32))
        .top(px(y as f32))
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(3.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 20.))
        .child(
            crate::kit::unless_refused(
                "ctx-sketch",
                "sketch.new",
                div()
                    .id("ctx-sketch")
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(8.))
                    .pr(px(10.))
                    .rounded(crate::kit::radius(7.))
                    .bg(c(t.ui.accent))
                    .text_color(c(t.ui.accent_fg))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(ic("sketch", 16., t.ui.accent_fg))
                    .child(words::SKETCH.text())
                    .children(
                        app.key_label("sketch.new")
                            .map(|k| div().opacity(0.7).child(key_hint(k, t.ui.accent_fg, 12.))),
                    )
                    .on_mouse_down(MouseButton::Left, stop)
                    .on_click(command(state, "sketch.new", Value::Null)),
                t,
            )
            .named(|| "ctx/sketch.new".into()),
        )
        .child(icon_button(
            "ctx-normal",
            "normal",
            "view.normal_to",
            words::NORMAL_TO.text(),
            "view.normal_to",
        ))
        .child(if visible {
            icon_button(
                "ctx-hide",
                "hide",
                "selection.hide",
                words::HIDE.text(),
                "selection.hide",
            )
        } else {
            icon_button(
                "ctx-show",
                "eye",
                "selection.show",
                words::SHOW.text(),
                "selection.hide",
            )
        })
}

impl Viewport {
    /// Top right: the axis navigator. Click a
    /// ball to turn to that view, drag anywhere on it to orbit. (Isometric
    /// is the Home key and the View tab.)
    fn navigator(
        &self,
        t: &cad_theme::Theme,
        camera: &cad_render::Camera,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let balls = navigator(camera);
        let axis_color = |axis: usize| match axis {
            0 => t.cad.axis_x,
            1 => t.cad.axis_y,
            _ => t.cad.axis_z,
        };
        let at = |b: &cad_render::overlays::NavigatorBall| {
            (NAV_CENTRE + NAV_RADIUS * b.x, NAV_CENTRE + NAV_RADIUS * b.y)
        };
        // Each axis line stops at its ball's edge, so none shows through a
        // faded ball; one pointing away fades as its ball does, to the
        // same colour.
        let lines: Vec<((f64, f64), cad_theme::Rgba)> = balls
            .iter()
            .filter(|b| b.positive)
            .map(|b| {
                let (x, y) = at(b);
                let (dx, dy) = (x - NAV_CENTRE, y - NAV_CENTRE);
                let len = dx.hypot(dy);
                let k = if len > 11. { (len - 11.) / len } else { 0. };
                let mut color = axis_color(b.axis);
                if b.depth < -0.2 && self.nav_ball != Some((b.axis, true)) {
                    color.a *= 0.75;
                }
                ((NAV_CENTRE + dx * k, NAV_CENTRE + dy * k), color)
            })
            .collect();

        let mut nav = div()
            .id("navigator")
            // first: what it holds is over it (`targets`)
            .children(crate::targets::mark_region(|| "navigator".into()))
            .absolute()
            .right(px(10.))
            .top(px(8.))
            .w(px(NAV_SIZE))
            .h(px(NAV_SIZE))
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                if !on {
                    this.nav_ball = None;
                }
                cx.notify();
            }));
        nav = nav.child(
            div()
                .id("navigator-disc")
                .absolute()
                .left(px(6.))
                .top(px(6.))
                .size(px(112.))
                .rounded_full()
                .cursor(CursorStyle::OpenHand)
                .over_view()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.drag = Some(Drag {
                            kind: DragKind::Navigator(None),
                            start: e.position,
                            last: e.position,
                            moved: false,
                            pivot: None,
                        });
                    }),
                ),
        );
        nav = nav.child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let o = bounds.origin;
                    for ((x, y), color) in &lines {
                        let mut path = PathBuilder::stroke(px(2.4));
                        path.move_to(o + point(px(NAV_CENTRE as f32), px(NAV_CENTRE as f32)));
                        path.line_to(o + point(px(*x as f32), px(*y as f32)));
                        if let Ok(path) = path.build() {
                            window.paint_path(path, c(*color));
                        }
                    }
                },
            )
            .absolute()
            .left_0()
            .top_0()
            .size(px(NAV_SIZE)),
        );
        for b in &balls {
            let (x, y) = at(b);
            let r = if b.positive { 11. } else { 9. };
            let color = axis_color(b.axis);
            let hovered = self.nav_ball == Some((b.axis, b.positive));
            let letter = ["X", "Y", "Z"][b.axis];
            let label = if b.positive {
                letter.to_owned()
            } else if hovered {
                format!("−{letter}")
            } else {
                String::new()
            };
            let view = ball_view(b.axis, b.positive);
            let turns_to = ball_target(view, camera.standard_view());
            let key = (b.axis, b.positive);
            let theme = t.clone();
            let axis = format!("{}{letter}", if b.positive { "" } else { "−" });
            // the view's name as its command's title says it
            let shown = cad_words::command_title(&format!("view.{}", view.name().to_lowercase()))
                .unwrap_or_else(|| view.name());
            let title = cad_words::app::with_aside(&axis, shown).to_string();
            let mut ball = div()
                .id(("nav-ball", b.axis * 2 + b.positive as usize))
                .absolute()
                .left(px((x - r) as f32))
                .top(px((y - r) as f32))
                .size(px(2. * r as f32))
                .rounded(px(r as f32))
                .flex()
                .items_center()
                .justify_center()
                .font_family(MONO)
                .text_size(px(if b.positive { 10. } else { 8.5 }))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .child(label)
                .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                    this.nav_ball = if *on { Some(key) } else { None };
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.drag = Some(Drag {
                            kind: DragKind::Navigator(Some(turns_to)),
                            start: e.position,
                            last: e.position,
                            moved: false,
                            pivot: None,
                        });
                    }),
                )
                .tooltip(move |_, cx| Tooltip::view(title.clone(), None, &theme, cx));
            if b.positive {
                ball = ball.bg(c(color)).text_color(c(t.ui.bg_base));
            } else {
                ball = ball
                    .bg(c(t.ui.bg_elevated))
                    .border_2()
                    .border_color(c(color))
                    .text_color(c(color));
            }
            if hovered {
                ball = ball.shadow(vec![
                    gpui::BoxShadow::new(px(0.), px(0.), c(t.ui.text_strong)).spread_radius(px(2.)),
                ]);
            } else if b.depth < -0.2 {
                ball = ball.opacity(0.75);
            }
            let name = format!("navigator/{}{letter}", if b.positive { "+" } else { "-" });
            nav = nav.child(ball.named(|| name));
        }
        nav
    }
}

#[cfg(test)]
mod tests {
    use super::hot_changed;

    /// The ball for the view looked from flips it; any other turns to its
    /// own view.
    #[test]
    fn the_ball_facing_you_flips_the_view() {
        use super::{StandardView::*, ball_target};
        assert_eq!(ball_target(Right, None), Right);
        assert_eq!(ball_target(Right, Some(Front)), Right);
        assert_eq!(ball_target(Right, Some(Right)), Left);
        assert_eq!(ball_target(Left, Some(Left)), Right);
        assert_eq!(ball_target(Top, Some(Top)), Bottom);
        assert_eq!(ball_target(Front, Some(Front)), Back);
    }

    /// A pointer move redraws the view only when it
    /// comes near a handle it was not near, or leaves one it was.
    #[test]
    fn a_move_redraws_only_when_what_is_lit_by_nearness_changes() {
        // a handle at (100, 100) within 14, drawn with the pointer away
        let hot = [(100.0, 100.0, 14.0, false)];
        assert!(!hot_changed(&hot, Some((300.0, 300.0))), "still away");
        assert!(hot_changed(&hot, Some((110.0, 100.0))), "now near");
        // drawn near: leaving it redraws, moving about on it does not
        let hot = [(100.0, 100.0, 14.0, true)];
        assert!(!hot_changed(&hot, Some((105.0, 95.0))));
        assert!(hot_changed(&hot, Some((130.0, 100.0))));
        assert!(
            !hot_changed(&[], Some((0.0, 0.0))),
            "nothing lit by nearness"
        );
    }
}
