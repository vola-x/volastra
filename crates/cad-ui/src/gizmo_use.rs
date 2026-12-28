//! The transform gizmo in use: whose it is now (a Move/Copy's, a section
//! view's), the handle under the pointer and the one dragged, and what a
//! drag does to its values. The handles, the hit-testing, the drag maths
//! and what to paint are the shared component's (`cad_render::gizmo`); the
//! viewport sends the pointer here and paints `marks`. A drag is smooth to
//! hundredths (`gizmo::FINE`); Cmd rounds to steps that follow the zoom as
//! the feature handles' do (`gizmo::length_step`, whole degrees). A digit
//! typed starts the value of what is moved: the axis the handle or key went
//! along. GPUI-free.
//!
//! A key can drive a handle with no button held (X, Y, Z,
//! Shift and one, G and S in Move, Rotate, Scale and Duplicate): armed, it takes hold at the next pointer move, as a
//! press on that handle would; the pointer then drags it, a click leaves it
//! there with the tool still open, Esc puts it back, another of the keys
//! takes the drag over from where it began, and any other command leaves
//! it where it is before it runs.

use crate::app_state::{AppState, Mode, OpenDocument};
use cad_render::gizmo::{self, Gizmo, GizmoDrag, Handle, Mark, Style};
use cad_words::ui::gizmo_use as words;
use glam::DVec3;

/// Whose gizmo it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// A 3D sketch's point or curve, or several together.
    Sketch,
    /// A text or a copy of a template in a sketch.
    Entity,
    /// The Curves' Move, Rotate, Scale or Duplicate.
    Curves,
    Move,
    Section,
    /// Move or Rotate Component in an assembly.
    Component,
    /// The Reference Image tool's image, moved over its plane.
    RefImage,
}

/// The handle under the pointer, and the drag under way.
#[derive(Clone, Debug, Default)]
pub struct GizmoState {
    pub hover: Option<Handle>,
    pub drag: Option<Held>,
    /// A key's drive waiting for the pointer to move,
    /// and the ray to take hold with instead of the pointer's (another key
    /// taking a drive over from where it began).
    pub armed: Option<(Drive, Option<(DVec3, DVec3)>)>,
}

/// A handle held: what it moves, and its values when it was taken.
#[derive(Clone, Debug)]
pub struct Held {
    pub owner: Owner,
    pub drag: GizmoDrag,
    start: Start,
    /// Driven by a key, no button held: the ray it took
    /// hold with.
    driven: Option<(DVec3, DVec3)>,
}

/// What a key has the pointer drive while Move, Rotate, Scale or Duplicate
/// runs, along the orientation's axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drive {
    /// X, Y or Z: along the axis, about it (Rotate), or scaling along it
    /// alone (Scale).
    Along(usize),
    /// Shift and X, Y or Z: in the plane square to the axis, or scaling
    /// along the other two.
    Across(usize),
    /// G: in the screen's plane; Rotate about the axis facing the screen
    /// most; Scale every way.
    Free,
    /// S: Scale every way.
    Uniform,
}

impl Drive {
    /// The drive command `id` runs (`transform.drive_*`).
    pub fn of_command(id: &str) -> Option<Self> {
        Some(match id.strip_prefix("transform.drive_")? {
            "x" => Drive::Along(0),
            "y" => Drive::Along(1),
            "z" => Drive::Along(2),
            "yz" => Drive::Across(0),
            "xz" => Drive::Across(1),
            "xy" => Drive::Across(2),
            "free" => Drive::Free,
            "uniform" => Drive::Uniform,
            _ => return None,
        })
    }
}

/// What a transform does, as its keys read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Doing {
    Move,
    /// Along's one arrow (Move/Copy Bodies).
    Along,
    Rotate,
    Scale,
}

/// What a drive takes hold of on the gizmo: a handle, or a stretch along
/// some of the axes (Scale's X, Y, Z, Shift and one).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grip {
    Handle(Handle),
    Stretch([bool; 3]),
}

const AXES: [&str; 3] = ["X", "Y", "Z"];
const PLANES: [cad_words::Msg; 3] = [words::YZ, words::XZ, words::XY];

/// The grip `drive` takes on `g` while it does `doing`, `view` the way the
/// camera looks; why not, in words for the status bar.
fn grip(doing: Doing, drive: Drive, g: &Gizmo, view: DVec3) -> Result<Grip, cad_words::Text> {
    let facing = |shown: [bool; 3]| {
        (0..3).filter(|i| shown[*i]).max_by(|a, b| {
            let k = |i: usize| g.axes[i].dot(view).abs();
            k(*a).total_cmp(&k(*b))
        })
    };
    match (doing, drive) {
        (Doing::Along, _) => Err(words::ALONG_MOVES_ALONG_ITS_DIRECTION_ALONE.into()),
        (Doing::Move, Drive::Along(i)) if g.arrows[i] => Ok(Grip::Handle(Handle::Arrow(i))),
        (Doing::Move, Drive::Across(i)) => Ok(Grip::Handle(Handle::Plane(i))),
        (Doing::Move, Drive::Free) => Ok(Grip::Handle(Handle::Centre)),
        (Doing::Rotate, Drive::Along(i)) if g.rings[i] => Ok(Grip::Handle(Handle::Ring(i))),
        (Doing::Rotate, Drive::Along(_)) => Err(words::IT_TURNS_ABOUT_THE_AXIS_PICKED.into()),
        (Doing::Rotate, Drive::Free) => facing(g.rings)
            .map(|i| Grip::Handle(Handle::Ring(i)))
            .ok_or_else(|| words::NOTHING_TO_TURN_ABOUT_YET.into()),
        (Doing::Rotate, Drive::Across(_)) => Err(words::ROTATE_TURNS_ABOUT_AN_AXIS_PRESS.into()),
        (Doing::Scale, Drive::Uniform | Drive::Free) => Ok(Grip::Handle(Handle::Scale)),
        (Doing::Scale, Drive::Along(i)) => Ok(Grip::Stretch(std::array::from_fn(|k| k == i))),
        (Doing::Scale, Drive::Across(i)) => Ok(Grip::Stretch(std::array::from_fn(|k| k != i))),
        (_, Drive::Uniform) => Err(words::ONLY_SCALE_SCALES_S_IS_SCALES.into()),
        (Doing::Move, Drive::Along(_)) => Err(words::NOTHING_MOVES_ALONG_THAT_AXIS.into()),
    }
}

/// What the status bar says while `grip` is driven.
fn grip_words(grip: Grip) -> cad_words::Text {
    let what = match grip {
        Grip::Handle(Handle::Arrow(i)) => words::moving_along_i(&(AXES[i])),
        Grip::Handle(Handle::Plane(i)) => words::moving_in_the_i_plane(PLANES[i]),
        Grip::Handle(Handle::Centre) => words::MOVING_IN_THE_SCREENS_PLANE.into(),
        Grip::Handle(Handle::Ring(i)) => words::turning_about_i(&(AXES[i])),
        Grip::Handle(Handle::Scale) => words::SCALING_EVERY_WAY.into(),
        Grip::Stretch(along) => {
            let names: Vec<&str> = (0..3).filter(|k| along[*k]).map(|k| AXES[k]).collect();
            words::scaling_along_and(cad_words::and_list_text(&names))
        }
    };
    words::what_with_the_pointer_click_to(what)
}

#[derive(Clone, Copy, Debug)]
enum Start {
    Move(crate::feature_move::DragStart),
    Section(crate::evaluate::SectionStart),
    /// A 3D sketch's point: where it was when taken.
    Sketch(DVec3),
    /// A sketch entity: where its base point was when taken, in its sketch
    /// and in the part, and where on the sketch the pointer took hold.
    Entity {
        base: [f64; 2],
        at: DVec3,
        grab: [f64; 2],
    },
    /// The Curves' transform: its values, kept by the session.
    Curves,
    /// A Scale's factors when taken: X's (or the one), Y's, Z's.
    Scale([f64; 3]),
    /// The component's placement when taken (the first's, of several:
    /// `Transform::starts` holds each), and the gizmo's centre and axes
    /// then.
    Component {
        start: cad_core::assembly::Placement,
        centre: DVec3,
        axes: [DVec3; 3],
    },
    /// The reference image's edges when taken: x1, y1, x2, y2 on its plane.
    RefImage([f64; 4]),
}

/// The gizmo the document shows now, and whose: a running tool's whose
/// contract moves its values by it (Move/Copy's, `gizmos::transforms`),
/// else the section view's while its panel is open.
pub fn current(d: &OpenDocument) -> Option<(Owner, Gizmo)> {
    // the image the Reference Image tool places, first: the tool takes
    // the view's clicks alone, so a curve selected before it started has
    // none; its arrows and square move the image over its
    // plane, its size kept
    if let Some(g) = d.ref_image_gizmo() {
        return Some((Owner::RefImage, g));
    }
    // Fit Curve: nothing to drag on the fit shown
    if d.curves_fit.is_some() {
        return None;
    }
    // the Curves' Move, Rotate, Scale or Duplicate: its own handles
    if let Some(m) = &d.curves_move {
        return Some((Owner::Curves, m.gizmo()));
    }
    // a point or a curve of a 3D sketch selected, or several: along the
    // part's axes, at their middle; the sketch at work's, so the Curves' in
    // Freeform too
    if d.sketch_at_work().is_some() {
        // in Freeform, only while nothing but the Curves is selected: with
        // bodies (a group under 6) it would move the curves alone, where G,
        // Rotate and Duplicate take both, and bodies have
        // no gizmo until one of those runs
        let with_more = d.is_free()
            && d.free_curves()
                .is_some_and(|c| d.selection.items.iter().any(|i| &i.object != c));
        if let Some(on) = AppState::space_gizmo_item(d).filter(|_| !with_more) {
            return Some((
                Owner::Sketch,
                Gizmo::translate(on.middle, [DVec3::X, DVec3::Y, DVec3::Z]),
            ));
        }
        if matches!(d.mode, Mode::Sketch(_)) {
            return entity_gizmo(d).map(|(g, _)| (Owner::Entity, g));
        }
    }
    if !matches!(d.mode, Mode::Model) {
        return None;
    }
    // Move or Rotate Component on the floating one selected
    if let Some((g, _)) = crate::assembly_state::component_gizmo(d) {
        return Some((Owner::Component, g));
    }
    if let Some(t) = &d.feature_tool {
        // invoked through its contract, where it has such a value now
        if !crate::gizmos::transforms(t) || t.waiting() || t.viewing {
            return None;
        }
        let middle = crate::move_preview::middle(d)?;
        return crate::tool_bind::transform_of(t, middle).map(|g| (Owner::Move, g));
    }
    crate::evaluate::section_gizmo(d).map(|g| (Owner::Section, g))
}

/// The gizmo on the sketch entity selected, at its base point and along its
/// sketch's own axes: moved over the sketch, turned about the base point and
/// scaled from it; and where its base point is in the sketch.
fn entity_gizmo(d: &OpenDocument) -> Option<(Gizmo, [f64; 2])> {
    let (_, base) = d.editor.as_ref()?.gizmo_entity()?;
    let [o, x, y, n] = d.edit_frame()?;
    let at = o + x * base[0] + y * base[1];
    let g = Gizmo {
        arrows: [true, true, false],
        planes: [false; 3],
        rings: [false, false, true],
        scale: true,
        ..Gizmo::translate(at, [x, y, n])
    };
    Some((g, base))
}

/// The handle of `g` under (`x`, `y`) of a `w` x `h` view. A reference
/// image's corner under it is the corner's, which the viewport takes after
/// the gizmo: the gizmo keeps its size on screen, so on an image zoomed far
/// out it would cover them.
fn hit(
    d: &OpenDocument,
    owner: Owner,
    g: &Gizmo,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Option<Handle> {
    if owner == Owner::RefImage && d.ref_corner_at(x, y, w, h).is_some() {
        return None;
    }
    g.hit(&d.camera, w, h, x, y)
}

/// A running tool's values when its gizmo is taken: a Scale's factors, a
/// Move/Copy's values.
fn move_start(d: &OpenDocument) -> Option<Start> {
    let t = d.feature_tool.as_ref()?;
    if t.kind == crate::feature_edit::ToolKind::Op(crate::feature_ops::OpKind::Scale) {
        return crate::feature_bodyops::factors(t).map(Start::Scale);
    }
    crate::feature_move::drag_start(t).map(Start::Move)
}

/// What the transform running does, as the drive's keys read it: the
/// Curves' session's, else Move/Copy Bodies' way or Scale.
fn doing(d: &OpenDocument, owner: Owner) -> Option<Doing> {
    use crate::curves_move::How;
    use crate::tool_words::BodyMove;
    match owner {
        Owner::Curves => Some(match d.curves_move.as_ref()?.how {
            How::Move => Doing::Move,
            How::Rotate => Doing::Rotate,
            How::Scale => Doing::Scale,
        }),
        Owner::Move => {
            let b = d.feature_tool.as_ref()?.op.as_ref()?.bodies()?;
            if b.kind == crate::feature_ops::OpKind::Scale {
                return Some(Doing::Scale);
            }
            Some(match b.moving.how {
                BodyMove::Translate => Doing::Move,
                BodyMove::Rotate => Doing::Rotate,
                BodyMove::Along | BodyMove::PointToPoint => Doing::Along,
            })
        }
        _ => None,
    }
}

/// The navigator's colour of the part's axis nearest `a`: a gizmo's
/// arrows and rings in the colours of the axes they run along (exactly,
/// for the part's own; a section's on the Front Plane slides in Y's).
fn nearest_axis(a: DVec3) -> usize {
    let a = a.abs();
    if a.x >= a.y && a.x >= a.z {
        0
    } else if a.y >= a.z {
        1
    } else {
        2
    }
}

/// A handle as a script names it: one, or the first arrow or ring that
/// shows (Along's one arrow, a picked axis's one ring).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    Handle(Handle),
    FirstArrow,
    FirstRing,
}

/// `centre`, `arrow`, `ring` (the first that shows), `arrow-x` (or `-0`),
/// `ring-z`, `plane-xy` (square to Z; `plane-2`), `scale`.
pub fn parse_named(name: &str) -> Option<Named> {
    let axis = |w: &str| match w {
        "x" | "0" | "yz" | "zy" => Some(0),
        "y" | "1" | "zx" | "xz" => Some(1),
        "z" | "2" | "xy" | "yx" => Some(2),
        _ => None,
    };
    Some(match name.split_once('-') {
        None if name == "centre" => Named::Handle(Handle::Centre),
        None if name == "scale" => Named::Handle(Handle::Scale),
        None if name == "arrow" => Named::FirstArrow,
        None if name == "ring" => Named::FirstRing,
        Some(("arrow", w)) => Named::Handle(Handle::Arrow(axis(w)?)),
        Some(("plane", w)) => Named::Handle(Handle::Plane(axis(w)?)),
        Some(("ring", w)) => Named::Handle(Handle::Ring(axis(w)?)),
        _ => return None,
    })
}

/// The handle `named` is on `g`.
pub fn handle_named(named: Named, g: &Gizmo) -> Option<Handle> {
    let first = |shown: [bool; 3]| shown.iter().position(|s| *s);
    Some(match named {
        Named::Handle(h) => h,
        Named::FirstArrow => Handle::Arrow(first(g.arrows)?),
        Named::FirstRing => Handle::Ring(first(g.rings)?),
    })
}

impl AppState {
    /// Where the gizmo's handle `named` is in the view's pixels, for a
    /// script to point at.
    pub fn gizmo_handle_px(&self, named: Named, w: f64, h: f64) -> Option<(f64, f64)> {
        let d = self.active()?;
        let (_, g) = current(d)?;
        g.handle_px(handle_named(named, &g)?, &d.camera, w, h)
    }

    /// Its colours: each axis the colour of the part's axis nearest it, or,
    /// for `owner` the Curves', its own X, Y and Z's, as the card names the
    /// values along them (Orientation); a Move/Copy's or
    /// a Scale's too while they go along a plane's.
    fn gizmo_style(&self, owner: Owner, g: &Gizmo) -> Style {
        let cad = &self.theme.cad;
        let world = [cad.axis_x, cad.axis_y, cad.axis_z];
        let on_plane = || {
            let b = self
                .active()
                .and_then(|d| d.feature_tool.as_ref())
                .and_then(|t| t.op.as_ref())
                .and_then(|o| o.bodies());
            b.is_some_and(|b| match b.kind {
                crate::feature_ops::OpKind::Scale => b.scaling.on_plane && !b.scaling.uniform,
                // a turn about an axis picked has its own frame
                _ => {
                    b.moving.on_plane
                        && (b.moving.how == crate::tool_words::BodyMove::Translate
                            || b.moving.about.is_some())
                }
            })
        };
        let axes = match owner {
            Owner::Curves => world,
            Owner::Move if on_plane() => world,
            _ => g.axes.map(|a| world[nearest_axis(a)]),
        };
        Style {
            axes,
            hot: cad.manipulator,
            free: cad.gizmo_centre,
            halo: cad.viewport_bg_bottom.with_alpha(0.55),
        }
    }

    /// The pointer moved, no button down: the handle under it lights.
    /// Whether that changed.
    pub fn gizmo_hover(&mut self, x: f64, y: f64, w: f64, h: f64) -> bool {
        let Some(d) = self.active_mut() else {
            return false;
        };
        let hit = current(d).and_then(|(owner, g)| hit(d, owner, &g, x, y, w, h));
        if d.gizmo.hover != hit {
            d.gizmo.hover = hit;
            return true;
        }
        false
    }

    /// The handle under the pointer, if any.
    pub fn gizmo_hovered(&self) -> bool {
        self.active().is_some_and(|d| d.gizmo.hover.is_some())
    }

    /// A press: takes hold of the handle under it, if there is one.
    pub fn gizmo_press(&mut self, x: f64, y: f64, w: f64, h: f64) -> bool {
        let Some(d) = self.active_mut() else {
            return false;
        };
        let Some((owner, g)) = current(d) else {
            return false;
        };
        let Some(handle) = hit(d, owner, &g, x, y, w, h) else {
            return false;
        };
        let (o, dir) = d.camera.ray(x, y, w, h);
        let Some(drag) = GizmoDrag::begin(&g, handle, o, dir) else {
            return false;
        };
        let components = crate::assembly_state::component_gizmo(d)
            .map(|(_, c)| c)
            .unwrap_or_default();
        let start = match owner {
            Owner::Move => move_start(d),
            Owner::Section => crate::evaluate::section_start(d).map(Start::Section),
            Owner::Sketch => AppState::space_gizmo_item(d).and_then(|on| {
                let e = d.editor.as_mut()?;
                let seen = e.space.as_ref()?.lens.to_sketch(on.at.to_array());
                e.begin_drag(on.item, seen).then_some(Start::Sketch(on.at))
            }),
            Owner::Entity => {
                let from = entity_gizmo(d).zip(d.sketch_point(x, y, w, h));
                from.zip(d.editor.as_mut())
                    .and_then(|(((g, base), grab), e)| {
                        let item = cad_sketch::items::SketchItem::Point {
                            geo: e.gizmo_entity()?.0.base,
                            pos: cad_sketch::PointPos::Start,
                        };
                        let took = match handle {
                            Handle::Ring(_) | Handle::Scale => e.begin_reshape(),
                            _ => e.begin_drag(item, base),
                        };
                        let at = g.centre;
                        took.then_some(Start::Entity { base, at, grab })
                    })
            }
            Owner::Curves => d.curves_move.as_mut().map(|m| {
                m.grab(handle);
                Start::Curves
            }),
            Owner::Component => d
                .state
                .assembly
                .as_ref()
                .zip(components.first())
                .and_then(|(a, c)| match crate::flexible::handled(d) {
                    Some((_, _, at)) => Some(at),
                    None => Some(a.component(c)?.placement),
                })
                .map(|at| Start::Component {
                    start: at,
                    centre: g.centre,
                    axes: g.axes,
                }),
            Owner::RefImage => d.ref_image_tool.as_ref().map(|t| Start::RefImage(t.rect)),
        };
        let Some(start) = start else {
            return false;
        };
        d.gizmo.drag = Some(Held {
            owner,
            drag,
            start,
            driven: None,
        });
        d.gizmo.hover = Some(handle);
        // the component's drag begins: its mates hold it as it goes;
        // several go together, their mates solved on release
        if owner == Owner::Component {
            match components.as_slice() {
                [one] => self.assembly_gizmo_begin(one.clone(), handle),
                _ => self.assembly_group_begin(handle),
            }
        }
        true
    }

    /// The held handle dragged to `(x, y)`, smooth to hundredths
    /// (`gizmo::FINE`); `coarse` (Cmd held) rounds to the zoom's steps and
    /// whole degrees.
    pub fn gizmo_drag_to(&mut self, x: f64, y: f64, w: f64, h: f64, coarse: bool) {
        let Some(d) = self.active_mut() else { return };
        let (o, dir) = d.camera.ray(x, y, w, h);
        let (step, turn) = if coarse {
            (
                gizmo::length_step(d.camera.units_per_pixel(h)),
                gizmo::ANGLE_STEP,
            )
        } else {
            (gizmo::FINE, gizmo::FINE)
        };
        let Some(held) = d.gizmo.drag.as_mut() else {
            return;
        };
        let Some(motion) = held.drag.motion(o, dir) else {
            return;
        };
        let handle = held.drag.handle;
        match held.start {
            Start::Sketch(from) => {
                if let (gizmo::Motion::Shift(by), Some(e)) = (motion, d.editor.as_mut()) {
                    let to = from + by;
                    if let Some(sp) = e.space.as_mut() {
                        sp.to3 = Some(to.to_array());
                        let seen = sp.lens.to_sketch(to.to_array());
                        e.pointer_drag(seen, crate::sketch_edit::Mods::default());
                    }
                }
                self.after_sketch_input();
            }
            Start::Entity { base, grab, .. } => {
                let now = d.sketch_point(x, y, w, h);
                let frame = d.edit_frame();
                let Some(e) = d.editor.as_mut() else { return };
                match motion {
                    gizmo::Motion::Shift(by) => {
                        // along an arrow it lands on nothing; let go of the
                        // arrows (the centre) it snaps as its base point does
                        let along = matches!(handle, Handle::Arrow(_));
                        let by = match (along, now, frame) {
                            (true, _, Some([_, fx, fy, _])) => {
                                [by.dot(fx), by.dot(fy)].map(|v| gizmo::snap(v, step))
                            }
                            (false, Some(p), _) => [p[0] - grab[0], p[1] - grab[1]],
                            _ => return,
                        };
                        let mods = crate::sketch_edit::Mods {
                            cmd: along || coarse,
                            ..Default::default()
                        };
                        e.pointer_drag([base[0] + by[0], base[1] + by[1]], mods);
                    }
                    gizmo::Motion::Turn(by) => e.reshape(gizmo::snap(by, turn), 1.0),
                    gizmo::Motion::Scale(k) => {
                        let step = if coarse { 0.1 } else { gizmo::FINE };
                        e.reshape(0.0, gizmo::snap(k, step).max(gizmo::FINE));
                    }
                    gizmo::Motion::Stretch(_) => {}
                }
                self.after_sketch_input();
            }
            Start::Curves => {
                if let Some(m) = d.curves_move.as_mut() {
                    m.dragged(handle, motion, step, turn);
                }
                self.curves_move_shown();
            }
            Start::Move(start) => {
                if let Some(t) = d.feature_tool.as_mut() {
                    crate::feature_move::drag(t, &start, handle, motion, step, turn);
                }
                // what it goes by now (a ring of another axis), asked
                self.flush_feature();
            }
            Start::Scale(start) => {
                if let Some(t) = d.feature_tool.as_mut() {
                    // to hundredths either way
                    crate::feature_bodyops::drag(t, start, motion, false);
                }
                self.flush_feature();
            }
            Start::Section(start) => {
                crate::evaluate::section_drag(d, &start, handle, motion, step, turn)
            }
            Start::Component {
                start,
                centre,
                axes,
            } => {
                if !self.assembly_group_drag(centre, axes, handle, motion, step, turn) {
                    let (to, amount) = crate::assembly_edit::gizmo_moved(
                        &start, centre, axes, handle, motion, step, turn,
                    );
                    self.assembly_drag_place(to, amount);
                }
            }
            Start::RefImage(from) => {
                if let gizmo::Motion::Shift(by) = motion {
                    self.ref_image_moved(from, by, step);
                }
            }
        }
    }

    /// The handle let go: it stays where it was put.
    pub fn gizmo_release(&mut self) {
        let component = self
            .active()
            .and_then(|d| d.gizmo.drag.as_ref())
            .is_some_and(|h| h.owner == Owner::Component);
        let sketch = self
            .active()
            .and_then(|d| d.gizmo.drag.as_ref())
            .is_some_and(|h| matches!(h.owner, Owner::Sketch | Owner::Entity));
        if let Some(d) = self.active_mut() {
            d.gizmo.drag = None;
        }
        if sketch {
            if let Some(e) = self.active_mut().and_then(|d| d.editor.as_mut()) {
                e.end_drag();
                if let Some(sp) = e.space.as_mut() {
                    sp.to3 = None;
                }
            }
            self.after_sketch_input();
        }
        // where its mates let it be goes to the engine, one undo step
        if component {
            self.assembly_drag_end();
            self.assembly_group_end();
        }
    }

    pub fn gizmo_dragging(&self) -> bool {
        self.active().is_some_and(|d| d.gizmo.drag.is_some())
    }

    /// What the value beside the pointer says while a handle is dragged.
    pub fn gizmo_label(&self) -> Option<String> {
        // G or R on an assembly's selection
        if let Some(label) = self.grab_label() {
            return Some(label);
        }
        if self.freestyle_running() {
            return self.freestyle_label();
        }
        let d = self.active()?;
        let held = d.gizmo.drag.as_ref()?;
        match held.owner {
            Owner::Move => {
                let t = d.feature_tool.as_ref()?;
                if let Start::Scale(_) = held.start {
                    let [x, y, z] = crate::feature_bodyops::factors(t)?;
                    let n = |k: f64| t.units.number(k, cad_core::units::Quantity::Number);
                    return Some(match held.drag.handle {
                        Handle::Arrow(i) => format!("{} ×{}", AXES[i], n([x, y, z][i])),
                        Handle::Plane(i) => {
                            let k = [x, y, z][(i + 1) % 3];
                            format!("{} ×{}", PLANES[i], n(k))
                        }
                        _ => format!("×{}", n(x)),
                    });
                }
                crate::feature_move::drag_label(t, held.drag.handle)
            }
            Owner::Section => crate::evaluate::section_label(d, held.drag.handle),
            Owner::Sketch => None,
            Owner::Entity => {
                use cad_core::units::Quantity;
                let Start::Entity { at, .. } = held.start else {
                    return None;
                };
                let e = d.editor.as_ref()?;
                let (g, _) = entity_gizmo(d)?;
                let len = |i: usize| {
                    let v = (g.centre - at).dot(g.axes[i]);
                    d.units.show(v, Quantity::Length)
                };
                Some(match held.drag.handle {
                    Handle::Arrow(i) => len(i).to_string(),
                    Handle::Ring(_) => d.units.show(e.reshaped()?.0, Quantity::Angle).to_string(),
                    Handle::Scale => {
                        format!("×{}", d.units.number(e.reshaped()?.1, Quantity::Number))
                    }
                    _ => format!("{}, {}", len(0), len(1)),
                })
            }
            Owner::RefImage => {
                let Start::RefImage(from) = held.start else {
                    return None;
                };
                let to = d.ref_image_tool.as_ref()?.rect;
                let len = |v: f64| d.units.show(v, cad_core::units::Quantity::Length);
                let (du, dv) = (to[0] - from[0], to[1] - from[1]);
                Some(match held.drag.handle {
                    Handle::Arrow(0) => len(du).to_string(),
                    Handle::Arrow(_) => len(dv).to_string(),
                    _ => format!("{}, {}", len(du), len(dv)),
                })
            }
            Owner::Curves => {
                use cad_core::units::Quantity;
                let m = d.curves_move.as_ref()?;
                Some(match m.how {
                    crate::curves_move::How::Move => {
                        d.units.show(m.amount, Quantity::Length).to_string()
                    }
                    crate::curves_move::How::Rotate => {
                        d.units.show(m.amount, Quantity::Angle).to_string()
                    }
                    crate::curves_move::How::Scale => {
                        format!("×{}", d.units.number(m.amount, Quantity::Number))
                    }
                })
            }
            Owner::Component => {
                let t = d.assembly.as_ref()?.transform.as_ref()?;
                Some(
                    d.units
                        .show(
                            t.amount,
                            match t.motion {
                                crate::assembly_edit::Motion::Move => {
                                    cad_core::units::Quantity::Length
                                }
                                crate::assembly_edit::Motion::Rotate => {
                                    cad_core::units::Quantity::Angle
                                }
                            },
                        )
                        .to_string(),
                )
            }
        }
    }

    /// What to paint over the view for the gizmo, in its pixels.
    pub fn gizmo_marks(&self, w: f64, h: f64) -> Vec<Mark> {
        // Freestyle's points and lines stand in for it
        if let Some(marks) = self.freestyle_marks(w, h) {
            return marks;
        }
        let Some(d) = self.active() else {
            return vec![];
        };
        let Some((owner, g)) = current(d) else {
            return vec![];
        };
        let style = self.gizmo_style(owner, &g);
        let mut marks = g.marks(
            &d.camera,
            w,
            h,
            &style,
            d.gizmo.hover,
            d.gizmo.drag.as_ref().map(|h| &h.drag),
        );
        // where a pivot being placed (V) would land
        marks.extend(self.pivot_landing_marks(w, h));
        marks
    }
}

impl AppState {
    /// Whether a key's drive is armed or under way.
    pub fn gizmo_driving(&self) -> bool {
        self.active().is_some_and(|d| {
            d.gizmo.armed.is_some() || d.gizmo.drag.as_ref().is_some_and(|h| h.driven.is_some())
        })
    }

    /// `transform.drive_*`: the pointer drives what the
    /// key names from its next move. `None` for any other command.
    pub(crate) fn drive_command(&mut self, id: &str) -> Option<Result<(), cad_words::Text>> {
        Drive::of_command(id).map(|drive| self.gizmo_drive(drive))
    }

    fn gizmo_drive(&mut self, drive: Drive) -> Result<(), cad_words::Text> {
        // another key takes a drive under way over, from where it began
        let from = self
            .active()
            .and_then(|d| d.gizmo.drag.as_ref())
            .and_then(|h| h.driven);
        if from.is_some() {
            self.gizmo_drive_cancel();
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let (owner, g) = current(d).ok_or(cad_words::Text::from(
            words::START_MOVE_ROTATE_SCALE_OR_DUPLICATE,
        ))?;
        let doing = doing(d, owner).ok_or(cad_words::Text::from(
            words::ONLY_MOVE_ROTATE_SCALE_AND_DUPLICATE,
        ))?;
        let grip = grip(doing, drive, &g, d.camera.direction())?;
        // a stretch scales X, Y and Z apart
        if let Grip::Stretch(_) = grip {
            self.scale_apart(owner == Owner::Curves)?;
        }
        if let Some(d) = self.active_mut() {
            d.gizmo.armed = Some((drive, from));
            // a value typed now goes along the key's axis (X, then 0: X's
            // factor 0)
            if let Drive::Along(i) = drive {
                if let Some(m) = d.curves_move.as_mut() {
                    m.type_along(i);
                }
                if let Some(t) = d.feature_tool.as_mut() {
                    t.type_at = crate::feature_move::axis_path(t, i);
                }
            }
        }
        self.say(grip_words(grip), false);
        Ok(())
    }

    /// The pointer moved, no button down, while a key drives a handle:
    /// the drive takes hold at the first move, as a press there on its
    /// handle would, then drags it; `coarse` (Cmd) to the zoom's steps.
    pub fn gizmo_drive_to(&mut self, x: f64, y: f64, w: f64, h: f64, coarse: bool) {
        let Some(d) = self.active_mut() else { return };
        let Some((owner, g)) = current(d) else {
            // the tool went: nothing to drive
            d.gizmo.armed = None;
            d.gizmo.drag.take_if(|h| h.driven.is_some());
            return;
        };
        if let Some((drive, from)) = d.gizmo.armed {
            let (o, dir) = from.unwrap_or_else(|| d.camera.ray(x, y, w, h));
            let grip = doing(d, owner)
                .ok_or_else(cad_words::Text::default)
                .and_then(|doing| grip(doing, drive, &g, d.camera.direction()));
            let Ok(grip) = grip else {
                d.gizmo.armed = None;
                return;
            };
            let drag = match grip {
                Grip::Handle(handle) => GizmoDrag::begin(&g, handle, o, dir),
                Grip::Stretch(along) => GizmoDrag::stretch(&g, along, o, dir),
            };
            // the ray gives nothing to go by (along an arrow, at the
            // centre): the next move tries again, from where it is
            let Some(drag) = drag else {
                d.gizmo.armed = Some((drive, None));
                return;
            };
            let start = match owner {
                Owner::Curves => d.curves_move.as_mut().map(|m| {
                    m.grab(drag.handle);
                    Start::Curves
                }),
                Owner::Move => move_start(d),
                _ => None,
            };
            d.gizmo.armed = None;
            let Some(start) = start else { return };
            d.gizmo.hover = Some(drag.handle);
            d.gizmo.drag = Some(Held {
                owner,
                drag,
                start,
                driven: Some((o, dir)),
            });
            // taken over from where the last began: on to the pointer now
            if from.is_none() {
                return;
            }
        }
        let driven = self
            .active()
            .and_then(|d| d.gizmo.drag.as_ref())
            .is_some_and(|h| h.driven.is_some());
        if driven {
            self.gizmo_drag_to(x, y, w, h, coarse);
        }
    }

    /// A click while a key drives a handle, or any command but the view's
    /// and the drive's own: it stays where the pointer put it, the tool
    /// still open. Whether there was one.
    pub fn gizmo_drive_click(&mut self) -> bool {
        let Some(d) = self.active_mut() else {
            return false;
        };
        let armed = d.gizmo.armed.take().is_some();
        let held = d.gizmo.drag.take_if(|h| h.driven.is_some()).is_some();
        if held {
            d.gizmo.hover = None;
        }
        // "… with the pointer: click to set it there" is over
        if armed || held {
            self.status = None;
        }
        armed || held
    }

    /// Esc while a key drives a handle: back to where it was when the
    /// drive took hold. Whether there was one.
    pub fn gizmo_drive_cancel(&mut self) -> bool {
        let Some(d) = self.active_mut() else {
            return false;
        };
        let armed = d.gizmo.armed.take().is_some();
        let Some(held) = d.gizmo.drag.take_if(|h| h.driven.is_some()) else {
            return armed;
        };
        d.gizmo.hover = None;
        match held.start {
            Start::Curves => {
                if let Some(m) = d.curves_move.as_mut() {
                    m.values = m.start;
                    m.amount = 0.0;
                }
                self.curves_move_shown();
            }
            Start::Move(start) => {
                if let Some(t) = d.feature_tool.as_mut() {
                    crate::feature_move::restore(t, &start);
                }
                self.flush_feature();
            }
            Start::Scale(start) => {
                if let Some(t) = d.feature_tool.as_mut() {
                    crate::feature_bodyops::restore(t, start);
                }
                self.flush_feature();
            }
            // no key drives these
            Start::Section(_)
            | Start::Sketch(_)
            | Start::Entity { .. }
            | Start::Component { .. }
            | Start::RefImage(_) => {}
        }
        true
    }

    /// Before command `id` runs while a key drives a handle: Esc's puts it back and runs no further
    /// (`Some`); the drive's own keys, the view's and a script's pass; any
    /// other leaves it where it is first.
    pub(crate) fn drive_before(&mut self, id: &str) -> Option<Result<(), cad_words::Text>> {
        if !self.gizmo_driving() {
            return None;
        }
        let passes = Drive::of_command(id).is_some()
            || id.starts_with("view.")
            // the guide's card but Do This Step for Me
            || (id.starts_with("guide.") && id != "guide.do_step")
            || self
                .commands
                .get(id)
                .is_some_and(|s| s.category == cad_commands::Category::Debug);
        match id {
            "feature.cancel" | "curves.transform_cancel" | "selection.clear" => {
                self.gizmo_drive_cancel();
                return Some(Ok(()));
            }
            _ if passes => {}
            _ => {
                self.gizmo_drive_click();
            }
        }
        None
    }

    /// The keys card's rows for the drive's keys while Move, Rotate, Scale
    /// or Duplicate runs, each from the keymap.
    pub(crate) fn drive_keys(&self) -> Vec<(&'static str, Option<String>)> {
        let Some(doing) = self.active().and_then(|d| {
            let (owner, _) = current(d)?;
            doing(d, owner)
        }) else {
            return vec![];
        };
        let keys = |ids: &[&str]| {
            let k: Vec<String> = ids.iter().filter_map(|id| self.key_label(id)).collect();
            (!k.is_empty()).then(|| k.join(" "))
        };
        let axes = keys(&[
            "transform.drive_x",
            "transform.drive_y",
            "transform.drive_z",
        ]);
        let planes = keys(&[
            "transform.drive_yz",
            "transform.drive_xz",
            "transform.drive_xy",
        ]);
        let free = keys(&["transform.drive_free"]);
        let freestyle = (words::FREESTYLE.text(), keys(&["transform.freestyle"]));
        // Freestyle Scale's Ratio, Length or Uniform
        if self
            .active()
            .and_then(|d| d.freestyle.as_ref())
            .is_some_and(|f| f.kind == crate::freestyle::Kind::Scale)
        {
            return vec![
                (
                    words::RATIO_LENGTH_UNIFORM.text(),
                    Some(words::TAB.text().to_owned()),
                ),
                (words::TYPE_THE_VALUE.text(), Some("0\u{2013}9".to_owned())),
            ];
        }
        match doing {
            Doing::Move => vec![
                freestyle,
                (words::ALONG_AN_AXIS.text(), axes),
                (words::IN_A_PLANE.text(), planes),
                (words::IN_THE_VIEW.text(), free),
            ],
            Doing::Rotate => vec![
                freestyle,
                (words::ABOUT_AN_AXIS.text(), axes),
                (words::ABOUT_THE_ONE_FACING_YOU.text(), free),
            ],
            Doing::Scale => vec![
                freestyle,
                (words::EVERY_WAY.text(), keys(&["transform.drive_uniform"])),
                (words::ALONG_AN_AXIS.text(), axes),
                (words::ALONG_TWO.text(), planes),
            ],
            Doing::Along => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_go_by_name() {
        let named = |n: &str, g: &Gizmo| parse_named(n).and_then(|n| handle_named(n, g));
        let g = Gizmo::translate(DVec3::ZERO, Gizmo::WORLD);
        assert_eq!(named("arrow-y", &g), Some(Handle::Arrow(1)));
        assert_eq!(named("plane-xy", &g), Some(Handle::Plane(2)));
        assert_eq!(named("centre", &g), Some(Handle::Centre));
        let g = Gizmo::arrow(DVec3::ZERO, DVec3::X);
        assert_eq!(named("arrow", &g), Some(Handle::Arrow(2)));
        assert_eq!(named("ring", &g), None);
        assert_eq!(parse_named("wheel-x"), None);
    }

    #[test]
    fn each_axis_takes_the_colour_of_the_part_axis_it_runs_nearest() {
        assert_eq!(nearest_axis(DVec3::new(0.1, -0.9, 0.2)), 1);
        assert_eq!(nearest_axis(DVec3::new(-0.7, 0.1, 0.6)), 0);
        assert_eq!(nearest_axis(DVec3::Z), 2);
    }
}
