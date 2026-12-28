//! A material or finish in three dimensions, on the Library's page of them: on a sphere, a cube or a
//! rounded pyramid, turned, panned and zoomed as the model's view is
//! (`navigation`), the shape chosen at its bottom right. A double-click puts
//! it back as it was.
//!
//! A view of its own, one a window, drawn as the model's is (`viewport`) into a
//! texture the window composites. Making a renderer takes the graphics card
//! long enough to hold the window, so it is made beside it; the material's
//! picture shows until then.

use crate::app_state::library::LibraryKind;
use crate::app_state::{AppState, ORBIT_DEG_PER_PX};
use crate::controls::{Segment, Tone, segmented};
use crate::kit::c;
use crate::navigation::{Action, Button, Keys};
use crate::targets::Named as _;
use crate::viewport::{nav_button, nav_keys};
use cad_core::materials::Look;
use cad_render::camera::Camera;
use cad_render::looks::LookParams;
use cad_render::samples::{self, Sample};
use cad_render::{Renderer, RendererConfig, Scene};
use cad_words::ui::look_preview as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Bounds, Context, DevicePixels, Entity, InteractiveElement, IntoElement, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, ScrollDelta,
    ScrollWheelEvent, Styled, Window, canvas, div, px, size,
};
use gpui_ce_wgpu::{WgpuContextHandle, WgpuRenderTarget};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Kept clear of the texture, whose corners are square.
const INSET: f32 = 6.;

pub struct LookPreview {
    state: Entity<AppState>,
    context: Option<WgpuContextHandle>,
    target: Option<WgpuRenderTarget>,
    renderer: Option<Renderer>,
    /// A renderer is being made.
    making: bool,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The texture to composite, read as it is painted.
    shown: Rc<RefCell<Option<gpui::SurfaceSource>>>,
    camera: Camera,
    /// The scene drawn, and what of.
    scene: Option<(Sample, LookParams, Scene)>,
    /// The buttons down over it, in the order pressed; the second one pressed
    /// and let go meanwhile, and the keys held with the first.
    held: Vec<Button>,
    clicked: Option<Button>,
    keys: Keys,
    /// What the drag does, and where the pointer was as it last did.
    drag: Option<(Action, Point<Pixels>)>,
}

fn name_of(sample: Sample) -> &'static str {
    match sample {
        Sample::Sphere => words::SPHERE.text(),
        Sample::Cube => words::CUBE.text(),
        Sample::Pyramid => words::PYRAMID.text(),
    }
}

impl LookPreview {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            context: None,
            target: None,
            renderer: None,
            making: false,
            bounds: Default::default(),
            shown: Default::default(),
            camera: samples::camera(),
            scene: None,
            held: vec![],
            clicked: None,
            keys: Keys::NONE,
            drag: None,
        }
    }

    /// The look of the row picked on the Library's page.
    fn look(&self, cx: &Context<Self>) -> Option<Look> {
        let s = self.state.read(cx);
        let row = s.library_picked(LibraryKind::Material)?;
        let (kind, id) = crate::app_state::library::look_of_key(&row.key)?;
        s.look_library_of(&row.key).look_of(kind, id)
    }

    fn clear(&mut self) {
        self.context = None;
        self.target = None;
        self.renderer = None;
        *self.shown.borrow_mut() = None;
    }

    fn render_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(context) = WgpuContextHandle::from_window(window) else {
            self.clear();
            return;
        };
        let lost = context.device_lost();
        if lost
            || self
                .context
                .as_ref()
                .is_some_and(|was| !context.is_same_device(was))
        {
            self.clear();
        }
        if lost {
            return;
        }
        self.context = Some(context.clone());
        if self.renderer.is_none() {
            self.make_renderer(&context, cx);
        }
        let b = self.bounds.get().size;
        if b.width <= px(1.) || b.height <= px(1.) {
            return;
        }
        let Some(look) = self.look(cx) else { return };
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let scale = window.scale_factor();
        let pixels = |x: Pixels| DevicePixels(((f32::from(x) * scale).round() as i32).max(1));
        let wanted = size(pixels(b.width), pixels(b.height));
        if self.target.as_ref().is_none_or(|t| t.size() != wanted) {
            let target = WgpuRenderTarget::new(&context, wanted);
            *self.shown.borrow_mut() = Some(target.source());
            self.target = Some(target);
        }
        let Some(target) = self.target.as_ref() else {
            return;
        };
        let s = self.state.read(cx);
        let (sample, look) = (s.library_view.sample, LookParams::from_look(&look));
        if self
            .scene
            .as_ref()
            .is_none_or(|(was, l, _)| (*was, *l) != (sample, look))
        {
            self.scene = Some((sample, look, sample.scene(look)));
        }
        let Some((_, _, scene)) = &self.scene else {
            return;
        };
        // on the page, not in the model's view
        let mut theme = s.theme.clone();
        theme.cad.viewport_bg_top = theme.ui.bg_base;
        theme.cad.viewport_bg_bottom = theme.ui.bg_base;
        renderer.render(
            target.view(),
            wanted.width.0 as u32,
            wanted.height.0 as u32,
            scale,
            scene,
            &self.camera,
            &theme,
        );
    }

    fn make_renderer(&mut self, context: &WgpuContextHandle, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.making, true) {
            return;
        }
        let (device, queue) = (context.device().clone(), context.queue().clone());
        let config = RendererConfig {
            color_format: context.texture_format(),
        };
        let made = cx
            .background_executor()
            .spawn(async move { Renderer::new(device, queue, config) });
        cx.spawn(async move |this, cx| {
            let renderer = made.await;
            let _ = this.update(cx, |v, cx| {
                v.renderer = Some(renderer);
                v.making = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// A button pressed over it: the camera's gesture that fits, as in the
    /// model's view (Settings; `viewport`).
    fn pressed(&mut self, ev: &MouseDownEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some(button) = nav_button(ev.button) else {
            return;
        };
        // as it was at first
        if button == Button::Left && ev.click_count >= 2 {
            self.camera = samples::camera();
            cx.notify();
        }
        if self.held.is_empty() {
            (self.clicked, self.keys) = (None, nav_keys(&ev.modifiers));
        }
        if !self.held.contains(&button) {
            self.held.push(button);
        }
        self.fits(ev.position, cx);
    }

    /// What a drag does now the buttons held changed: as it did where nothing
    /// fits them.
    fn fits(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let nav = &self.state.read(cx).settings.navigation;
        let now = nav.action(&self.held, self.clicked, self.keys);
        if let Some(action) = now.or(self.drag.map(|d| d.0)) {
            self.drag = Some((action, at));
        }
    }

    fn released(&mut self, ev: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some(button) = nav_button(ev.button).filter(|b| self.held.contains(b)) else {
            return;
        };
        let first = self.held.first() == Some(&button);
        self.held.retain(|b| *b != button);
        if self.held.is_empty() {
            self.let_go();
            return;
        }
        if !first {
            self.clicked = Some(button);
        }
        self.fits(ev.position, cx);
    }

    fn let_go(&mut self) {
        self.held.clear();
        (self.clicked, self.drag) = (None, None);
    }

    /// The pointer moved during a drag.
    fn dragged(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((action, from)) = self.drag else {
            return;
        };
        self.drag = Some((action, to));
        let (dx, dy) = (f64::from(to.x - from.x), f64::from(to.y - from.y));
        match action {
            Action::Orbit => self.turn(dx, dy, cx),
            Action::Pan => self.pan(dx, dy),
            Action::Zoom => self.zoom((dx - dy) / 40.0, to, cx),
            Action::Roll => self.camera.roll(-(dx - dy) * 0.4f64.to_radians()),
        }
        cx.notify();
    }

    fn turn(&mut self, dx: f64, dy: f64, cx: &Context<Self>) {
        let k = ORBIT_DEG_PER_PX.to_radians();
        let style = self.state.read(cx).settings.navigation.style;
        match style == crate::navigation::OrbitStyle::Free {
            true => self.camera.tumble(-dx * k, dy * k, None),
            false => self.camera.orbit(-dx * k, dy * k),
        }
    }

    fn pan(&mut self, dx: f64, dy: f64) {
        let h = f64::from(self.bounds.get().size.height);
        self.camera.pan(dx, dy, h.max(1.));
        // never out of sight
        let reach = f64::from(samples::REACH);
        self.camera.target = self.camera.target.clamp_length_max(reach);
    }

    /// `steps` above 0 come nearer, about the pointer where Settings has it.
    fn zoom(&mut self, steps: f64, at: Point<Pixels>, cx: &Context<Self>) {
        let b = self.bounds.get();
        let (w, h) = (f64::from(b.size.width), f64::from(b.size.height));
        let (x, y) = match self.state.read(cx).settings.navigation.zoom_at_pointer {
            true => (at.x - b.origin.x, at.y - b.origin.y),
            false => (b.size.width * 0.5, b.size.height * 0.5),
        };
        let first = samples::camera().distance;
        let to = self.camera.distance * 0.9f64.powf(steps.clamp(-20.0, 20.0));
        let factor = to.clamp(first * 0.3, first * 3.0) / self.camera.distance;
        (self.camera).zoom_at(factor, f64::from(x), f64::from(y), w.max(1.), h.max(1.));
    }

    /// The wheel zooms and two fingers turn or pan, as over the model.
    fn scrolled(&mut self, ev: &ScrollWheelEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let s = self.state.read(cx);
        match ev.delta {
            ScrollDelta::Lines(lines) => {
                let f = s.wheel_zoom(f64::from(lines.y));
                self.zoom(f.ln() / (1.0f64 / 0.9).ln(), ev.position, cx)
            }
            ScrollDelta::Pixels(p) => {
                let (dx, dy) = (f64::from(p.x), f64::from(p.y));
                let pan = s.settings.navigation.two_finger == crate::navigation::TwoFinger::Pan;
                if ev.modifiers.platform || ev.modifiers.control {
                    self.zoom(dy / 40.0, ev.position, cx)
                } else if ev.modifiers.shift != pan {
                    self.pan(dx, dy)
                } else {
                    self.turn(-dx * 0.5, -dy * 0.5, cx)
                }
            }
        }
        cx.notify();
    }
}

impl Render for LookPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_frame(window, cx);
        let look = self.look(cx);
        let ready = self.renderer.is_some();
        let s = self.state.read(cx);
        let t = s.theme.clone();
        let (chosen, height) = (s.library_view.sample, s.settings.look_preview);
        let (cell, shown) = (self.bounds.clone(), self.shown.clone());
        let this = cx.entity().downgrade();
        let (sized, moved, let_go) = (this.clone(), this.clone(), this);
        let picture = canvas(
            move |bounds, window, cx| {
                if cell.replace(bounds).size != bounds.size {
                    // drawn at its new size in this very frame, as the
                    // model's view is
                    let _ = sized.update(cx, |v, cx| v.render_frame(window, cx));
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            move |bounds, _, window, _| {
                if let Some(source) = shown.borrow().clone() {
                    window.paint_surface(bounds, source);
                }
                // a drag goes on wherever the pointer goes
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        let (at, held) = (ev.position, ev.pressed_button.is_some());
                        let _ = moved.update(cx, |v, cx| match (v.held.is_empty(), held) {
                            (false, true) => v.dragged(at, cx),
                            (false, false) => v.let_go(),
                            _ => {}
                        });
                    }
                });
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        let _ = let_go.update(cx, |v, cx| v.released(ev, cx));
                    }
                });
            },
        )
        .absolute()
        .size_full();
        let st = self.state.clone();
        let shapes = Sample::ALL
            .into_iter()
            .map(|x| {
                Segment::new(x, name_of(x))
                    .icon(match x {
                        Sample::Sphere => "shape-sphere",
                        Sample::Cube => "shape-cube",
                        Sample::Pyramid => "shape-pyramid",
                    })
                    .tip(name_of(x))
            })
            .collect();
        let switcher = segmented(
            "look-shape",
            &t,
            Tone::Subtle,
            shapes,
            Some(&chosen),
            move |x, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("library.shape", json!({ "shape": x.word() }));
                    cx.notify();
                });
            },
        );
        div()
            .id("look-preview")
            .relative()
            .w_full()
            .h(px(height))
            .p(px(INSET))
            .rounded(crate::kit::radius(8.))
            .bg(c(t.ui.bg_base))
            .on_any_mouse_down(cx.listener(|v, ev, _, cx| v.pressed(ev, cx)))
            .on_scroll_wheel(cx.listener(|v, ev, _, cx| v.scrolled(ev, cx)))
            .child(div().relative().size_full().child(picture))
            .when(!ready, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .children(look.map(|l| crate::part_panels::look_chip(&l, 160.))),
                )
            })
            .child(
                div()
                    .absolute()
                    .right(px(8.))
                    .bottom(px(8.))
                    // not the picture's: a press here turns nothing
                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                    .child(switcher),
            )
            .named(|| "look-preview".into())
    }
}
