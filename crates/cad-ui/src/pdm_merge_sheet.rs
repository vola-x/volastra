//! One sheet of a drawing over a merge's column: a branch's, the merge's or the
//! one before both, drawn from its layout as the drawing's canvas draws it,
//! with what asks for the eye tinted. To look at only: the wheel zooms and a
//! drag moves all three together.

use crate::app_state::AppState;
use crate::drawing_canvas::{ink_color, push_content};
use crate::kit::c;
use crate::pdm_merge::Which;
use crate::pdm_merge_drawing::Laid;
use crate::pdm_merge_models::ground;
use cad_drawing::display::{Ink, Item};
use cad_drawing::model::{SheetId, ViewId};
use cad_protocol::merge::Side;
use cad_render::{LineWeights, SheetCamera, SheetLayer, SheetLine, SheetRenderer, SheetScene};
use cad_theme::{Rgba, Theme};
use gpui::{
    Bounds, Context, DevicePixels, Entity, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Point, Render, ScrollDelta, Styled, Window, canvas, div, size,
};
use gpui_ce_wgpu::{WgpuContextHandle, WgpuRenderTarget};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The room round a sheet shown whole.
const MARGIN: f64 = 14.;
/// How far a view's tint stands out from its lines, sheet millimetres.
const AROUND: f64 = 4.;

/// What a picture was made of: the layout, the sheet, the theme, what is
/// tinted.
type Built = (u64, SheetId, String, [Vec<ViewId>; 3]);

pub struct SheetPicture {
    state: Entity<AppState>,
    /// The branch it is of; none: the merge.
    side: Option<Side>,
    context: Option<WgpuContextHandle>,
    target: Option<WgpuRenderTarget>,
    renderer: Option<SheetRenderer>,
    scene: SheetScene,
    built: Option<Built>,
    builds: u64,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    shown: Rc<RefCell<Option<gpui::SurfaceSource>>>,
    /// Where a drag was last.
    drag: Option<Point<Pixels>>,
}

impl SheetPicture {
    pub fn new(state: Entity<AppState>, side: Option<Side>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        SheetPicture {
            state,
            side,
            context: None,
            target: None,
            renderer: None,
            scene: SheetScene {
                layers: vec![SheetLayer::new(0), SheetLayer::new(0)],
            },
            built: None,
            builds: 0,
            bounds: Default::default(),
            shown: Default::default(),
            drag: None,
        }
    }

    /// What it shows now.
    fn laid<'a>(&self, state: &'a AppState) -> Option<(&'a Laid, SheetId)> {
        let m = state.merging()?;
        let which = match self.side {
            Some(side) => Some(Which::Side(side)),
            None => m.before.then_some(Which::Base),
        };
        let laid = m.drawing.as_ref()?.laid(which)?;
        let sheet = m.sheet()?;
        laid.drawing.sheet(sheet)?;
        Some((laid, sheet))
    }

    fn size(&self) -> (f64, f64) {
        let b = self.bounds.get().size;
        (f64::from(b.width), f64::from(b.height))
    }

    /// The sheet whole, unless the three are seen from elsewhere.
    fn camera(&self, state: &AppState) -> Option<SheetCamera> {
        let (laid, sheet) = self.laid(state)?;
        if let Some(c) = state.merging()?.drawing.as_ref()?.camera.get() {
            return Some(c);
        }
        let (w, h) = self.size();
        let mut c = SheetCamera::default();
        c.fit([[0., 0.], laid.drawing.sheet(sheet)?.size()], w, h, MARGIN);
        Some(c)
    }

    fn build(&mut self, laid: &Laid, sheet: SheetId, marks: [Vec<ViewId>; 3], t: &Theme, id: &str) {
        let key: Built = (laid.number, sheet, id.to_owned(), marks);
        if self.built.as_ref() == Some(&key) {
            return;
        }
        let col = |c: Rgba| -> [f32; 4] { c.to_array() };
        self.builds += 1;
        let v = self.builds * 2;
        let size = laid.drawing.sheet(sheet).map_or([0.; 2], |s| s.size());
        let (a, b) = ([0., 0.], [size[0] as f32, size[1] as f32]);
        let paper = &mut self.scene.layers[0];
        paper.clear(v);
        paper.push_rect(a, b, col(t.drawing.paper));
        paper.push_polyline(
            &[a, [b[0], a[1]], b, [a[0], b[1]], a],
            false,
            1.0,
            col(t.drawing.paper_edge),
            SheetLine::PIXEL_WIDTH,
        );
        let tints = [
            t.ui.warning.with_alpha(0.32),
            t.ui.warning.with_alpha(0.16),
            t.ui.success.with_alpha(0.16),
        ];
        for (views, tint) in key.3.iter().zip(tints) {
            for v in views {
                let Some(info) = laid.layout.views.get(v).filter(|i| i.sheet == sheet) else {
                    continue;
                };
                let b = info.bounds;
                paper.push_rect(
                    [(b.min[0] - AROUND) as f32, (b.min[1] - AROUND) as f32],
                    [(b.max[0] + AROUND) as f32, (b.max[1] + AROUND) as f32],
                    col(tint),
                );
            }
        }
        let content = &mut self.scene.layers[1];
        content.clear(v + 1);
        let color = |item: &Item| match item.color() {
            Some([r, g, b]) if item.ink() != Ink::Lost => {
                Some([r, g, b, 255].map(|x| f32::from(x) / 255.))
            }
            _ => Some(col(ink_color(t, item.ink()))),
        };
        if let Some(sd) = laid.layout.sheet(sheet) {
            push_content(content, &sd.items, [0., 0.], &color);
        }
        self.built = Some(key);
    }

    fn draw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (w, h) = self.size();
        let Some(context) = WgpuContextHandle::from_window(window) else {
            self.target = None;
            *self.shown.borrow_mut() = None;
            return;
        };
        if self
            .context
            .as_ref()
            .is_some_and(|c| !context.is_same_device(c))
            || context.device_lost()
        {
            (self.target, self.renderer, self.built) = (None, None, None);
            *self.shown.borrow_mut() = None;
            if context.device_lost() {
                return;
            }
        }
        self.context = Some(context.clone());
        // not before it is laid out: its size is not known
        if w < 1. || h < 1. {
            return;
        }
        let scale = window.scale_factor();
        let pixels = |v: f64| DevicePixels(((v as f32 * scale).round() as i32).max(1));
        let wanted = size(pixels(w), pixels(h));
        if self.target.as_ref().is_none_or(|t| t.size() != wanted) {
            let target = WgpuRenderTarget::new(&context, wanted);
            *self.shown.borrow_mut() = Some(target.source());
            self.target = Some(target);
        }
        if self.renderer.is_none() {
            self.renderer = Some(SheetRenderer::new(
                context.device().clone(),
                context.queue().clone(),
                context.texture_format(),
            ));
            self.built = None;
        }
        let entity = self.state.clone();
        let state = entity.read(cx);
        let theme = state.theme.clone();
        let theme_id = format!("{}#{}", state.theme_id, state.theme_gen);
        let (camera, marks) = match (self.camera(state), self.laid(state)) {
            (Some(camera), Some((laid, sheet))) => {
                let base = self.side.is_none() && state.merging().is_some_and(|m| m.before);
                let marks = (state.merging().filter(|_| !base))
                    .map(|m| m.marked_views())
                    .unwrap_or_default();
                self.build(laid, sheet, marks, &theme, &theme_id);
                (camera, true)
            }
            _ => (SheetCamera::default(), false),
        };
        if !marks {
            // nothing to show here yet
            for l in &mut self.scene.layers {
                self.builds += 1;
                l.clear(self.builds * 2);
            }
            self.built = None;
        }
        if let (Some(target), Some(r)) = (&self.target, self.renderer.as_mut()) {
            r.render(
                target.view(),
                target.size().width.0 as u32,
                target.size().height.0 as u32,
                scale,
                &self.scene,
                &camera,
                ground(&theme, self.side.is_none()),
                LineWeights::SCREEN,
            );
        }
    }

    /// Moves the three together.
    fn moves(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut SheetCamera, (f64, f64))) {
        let size = self.size();
        let state = self.state.clone();
        let Some(mut camera) = self.camera(state.read(cx)) else {
            return;
        };
        f(&mut camera, size);
        state.update(cx, |s, cx| {
            if let Some(d) = s.merging().and_then(|m| m.drawing.as_ref()) {
                d.camera.set(Some(camera));
            }
            cx.notify();
        });
    }
}

impl Render for SheetPicture {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.draw(window, cx);
        let state = self.state.read(cx);
        let wheel = |l: f32| state.wheel_zoom(f64::from(l));
        let step = wheel(1.0);
        let name = match self.side {
            Some(Side::Ours) => "merge/ours",
            None => "merge/merged",
            Some(Side::Theirs) => "merge/theirs",
        };
        let corner = ground(&state.theme, self.side.is_none());
        let bounds = self.bounds.clone();
        let this = cx.entity().downgrade();
        let shown = self.shown.clone();
        let view = div()
            .id(name)
            .relative()
            .size_full()
            .bg(c(corner))
            .child(
                canvas(
                    move |b, window, cx| {
                        if bounds.replace(b).size != b.size {
                            // at its new size in this very frame, as the
                            // drawing's canvas does
                            let _ = this.update(cx, |v, cx| v.draw(window, cx));
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    },
                    move |b, _, window, _| {
                        if let Some(source) = shown.borrow().clone() {
                            window.paint_surface(b, source);
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .on_scroll_wheel(cx.listener(move |v, ev: &gpui::ScrollWheelEvent, _, cx| {
                let o = v.bounds.get().origin;
                let at = [
                    f64::from(ev.position.x - o.x),
                    f64::from(ev.position.y - o.y),
                ];
                let zooms = ev.modifiers.platform || ev.modifiers.control;
                v.moves(cx, |c, (w, h)| match ev.delta {
                    ScrollDelta::Lines(l) => {
                        c.zoom_at(step.powf(f64::from(l.y)), at[0], at[1], w, h)
                    }
                    ScrollDelta::Pixels(p) if zooms => {
                        c.zoom_at((f64::from(p.y) * 0.01).exp(), at[0], at[1], w, h)
                    }
                    ScrollDelta::Pixels(p) => c.pan_by_pixels(f64::from(p.x), f64::from(p.y)),
                });
                cx.stop_propagation();
            }))
            .on_mouse_move(cx.listener(|v, ev: &gpui::MouseMoveEvent, _, cx| {
                let Some(was) = v.drag.filter(|_| ev.pressed_button.is_some()) else {
                    v.drag = None;
                    return;
                };
                v.drag = Some(ev.position);
                let by = ev.position - was;
                v.moves(cx, |c, _| {
                    c.pan_by_pixels(f64::from(by.x), f64::from(by.y));
                });
            }));
        let view = [MouseButton::Left, MouseButton::Middle, MouseButton::Right]
            .into_iter()
            .fold(view, |view, button| {
                view.on_mouse_down(
                    button,
                    cx.listener(|v, ev: &gpui::MouseDownEvent, _, cx| {
                        v.drag = Some(ev.position);
                        // a double-click: each sheet whole again
                        if ev.click_count >= 2 {
                            v.state.update(cx, |s, cx| {
                                if let Some(d) = s.merging().and_then(|m| m.drawing.as_ref()) {
                                    d.camera.set(None);
                                }
                                cx.notify();
                            });
                        }
                    }),
                )
                .on_mouse_up(button, cx.listener(|v, _, _, _| v.drag = None))
            });
        crate::targets::Named::region(view, move || name.into())
    }
}
