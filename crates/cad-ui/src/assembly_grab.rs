//! G and R in an assembly: the
//! components selected follow the pointer, moved (G) or turned about their
//! middle (R), several at once. R alone turns them as a trackball, as
//! a right-drag on a component does: the pointer going across turns them about the screen's
//! vertical, up and down about its horizontal. X, Y or Z holds them to the
//! assembly's axis (the same key again lets them go free), a value typed
//! moves or turns them exactly along or about it (X where none is held when
//! moving, the line of sight when turning), `-` turns the value's sign, G
//! and R
//! swap between moving and turning, and Enter or a click keeps where they
//! are, one step of Undo; Esc puts them back. Lighter than Move and Rotate
//! Component, their formal versions: no panel and no gizmo. What the
//! pointer does is the shared gizmo's drag (`cad_render::gizmo`); what
//! shows is placed here, the mates solved by the engine once it is kept.
//! Move and Rotate Component's gizmo on several components goes the same
//! way (`assembly_group_*`): shown here, kept together on release.
//! GPUI-free.

use crate::app_state::{AppState, OpenDocument, block};
use crate::value_field::ValueField;
use cad_core::assembly::Placement;
use cad_core::expr::Kind;
use cad_core::ids::ObjectName;
use cad_core::units::{Quantity, Units, Vars};
use cad_render::gizmo::{Gizmo, GizmoDrag, Handle, Motion};
use cad_words::ui::assembly_grab as words;
use glam::{DQuat, DVec3};
use serde_json::Value;

const AXES: [&str; 3] = ["X", "Y", "Z"];

/// How far free R turns for each pixel the pointer goes: as far as the
/// view orbits for it, so a drag turns a component as it would the view.
const SPIN_DEG_PER_PX: f64 = crate::app_state::ORBIT_DEG_PER_PX;

/// G or R under way.
#[derive(Clone, Debug)]
pub struct Grab {
    /// R: turning; G: moving.
    pub turns: bool,
    /// Each component it moves, and where it was when it began.
    pub moving: Vec<(ObjectName, Placement)>,
    /// Their middle: what R turns them about.
    pub centre: DVec3,
    /// The assembly's axis X, Y or Z held to; none, free.
    pub axis: Option<usize>,
    /// The pointer's ray when it first moved, which every drag measures
    /// from (an axis held takes the drag over from where it began), and its
    /// last.
    first: Option<(DVec3, DVec3)>,
    last: Option<(DVec3, DVec3)>,
    /// The screen's right, up and towards the viewer as R began: free R's
    /// trackball turns about the first two, a value typed while free about
    /// the third.
    right: DVec3,
    up: DVec3,
    view: DVec3,
    /// How far free R's trackball has turned them, each step of the pointer
    /// adding its turn, so the pointer going round in a circle spins them
    /// as a trackball does.
    spun: DQuat,
    /// The pointer's last place in the view, in pixels.
    at: Option<(f64, f64)>,
    drag: Option<GizmoDrag>,
    /// How far the pointer has them, while nothing is typed.
    motion: Option<Motion>,
    /// A value typed, which wins over the pointer.
    pub entry: Option<ValueField>,
    /// Why each of those selected that stays where it is stays (fixed, a
    /// pattern's copy, its part missing), as the status bar says it.
    pub stay: Vec<cad_words::Text>,
}

impl Grab {
    /// `screen` the camera's right, up and back.
    pub fn new(
        turns: bool,
        moving: Vec<(ObjectName, Placement)>,
        centre: DVec3,
        screen: (DVec3, DVec3, DVec3),
    ) -> Self {
        Self {
            turns,
            moving,
            centre,
            axis: None,
            first: None,
            last: None,
            right: screen.0,
            up: screen.1,
            view: screen.2,
            spun: DQuat::IDENTITY,
            at: None,
            drag: None,
            motion: None,
            entry: None,
            stay: vec![],
        }
    }

    /// The axes the drag goes by: the assembly's, else, turning free, a
    /// frame whose third axis comes out of the screen.
    fn frame(&self) -> [DVec3; 3] {
        match (self.turns, self.axis) {
            (true, None) => cad_render::gizmo::frame_along(self.view),
            _ => Gizmo::WORLD,
        }
    }

    fn gizmo(&self) -> Gizmo {
        if self.turns {
            Gizmo::rotate(self.centre, self.frame(), [true; 3])
        } else {
            Gizmo::translate(self.centre, Gizmo::WORLD)
        }
    }

    /// What a turn by a value goes about: the axis held, else the line of
    /// sight.
    fn turn_dir(&self) -> DVec3 {
        self.frame()[self.axis.unwrap_or(2)]
    }

    fn handle(&self) -> Handle {
        match (self.turns, self.axis) {
            (true, held) => Handle::Ring(held.unwrap_or(2)),
            (false, Some(i)) => Handle::Arrow(i),
            (false, None) => Handle::Centre,
        }
    }

    /// The drag taken again from where the pointer first was, and where it
    /// is now.
    fn retake(&mut self) {
        self.drag = self
            .first
            .and_then(|(o, d)| GizmoDrag::begin(&self.gizmo(), self.handle(), o, d));
        self.motion = match (self.drag.as_mut(), self.last) {
            (Some(g), Some((o, d))) => g.motion(o, d),
            _ => None,
        };
    }

    /// The pointer's ray now and where it is in the view, in pixels
    /// (`screen` the camera's right, up and back).
    pub fn pointer(&mut self, o: DVec3, d: DVec3, screen: (DVec3, DVec3, DVec3), at: (f64, f64)) {
        self.last = Some((o, d));
        let before = self.at.replace(at);
        if self.first.is_none() {
            self.first = Some((o, d));
            (self.right, self.up, self.view) = screen;
            self.retake();
            return;
        }
        if self.turns
            && self.axis.is_none()
            && let Some((x, y)) = before
        {
            self.spin(at.0 - x, at.1 - y);
        }
        if let Some(g) = self.drag.as_mut()
            && let Some(m) = g.motion(o, d)
        {
            self.motion = Some(m);
        }
    }

    /// Free R's trackball: the pointer gone `dx` across and `dy` down turns
    /// them about the screen's axis square to that, through their middle,
    /// the side facing the viewer going the way the pointer went.
    fn spin(&mut self, dx: f64, dy: f64) {
        let px = dx.hypot(dy);
        if px < 1e-9 {
            return;
        }
        let axis = (self.up * dx + self.right * dy).normalize();
        let step = DQuat::from_axis_angle(axis, (px * SPIN_DEG_PER_PX).to_radians());
        self.spun = (step * self.spun).normalize();
    }

    /// X, Y or Z: held to that axis, or free again where it was held, the
    /// trackball going on from where the axis had them.
    pub fn hold(&mut self, axis: usize) {
        let freed = self.axis == Some(axis);
        if freed
            && self.turns
            && let Some(Motion::Turn(a)) = self.motion
        {
            self.spun = DQuat::from_axis_angle(Gizmo::WORLD[axis], a.to_radians());
        }
        self.axis = if freed { None } else { Some(axis) };
        self.retake();
    }

    /// G or R: moving or turning, from where it began.
    pub fn turning(&mut self, turns: bool) {
        if self.turns != turns {
            self.turns = turns;
            self.entry = None;
            self.spun = DQuat::IDENTITY;
            self.retake();
        }
    }

    pub fn value_kind(&self) -> Kind {
        if self.turns {
            Kind::Angle
        } else {
            Kind::Length
        }
    }

    /// `-`: the value typed turns its sign (one begins at `-`).
    pub fn negate(&mut self, units: Units) {
        let kind = self.value_kind();
        let text = self
            .entry
            .as_ref()
            .map(|f| f.text().to_owned())
            .unwrap_or_default();
        let flipped = match text.strip_prefix('-') {
            Some(rest) => rest.to_owned(),
            None => format!("-{text}"),
        };
        let mut f = ValueField::empty(kind, units);
        if !flipped.is_empty() {
            f.paste(&flipped);
        }
        self.entry = Some(f);
    }

    /// The value typed, where it reads.
    fn typed(&self, vars: &[cad_core::document::Variable]) -> Option<f64> {
        let f = self.entry.as_ref()?;
        crate::value_field::read(f.text(), f.kind, f.units, &Vars(vars))
            .ok()
            .map(|t| t.value())
    }

    /// Where each component it moves goes now: as a value typed says, else
    /// as the pointer has it.
    pub fn placements(
        &self,
        vars: &[cad_core::document::Variable],
    ) -> Vec<(ObjectName, Placement)> {
        let typed = self.typed(vars);
        let place = |p: &Placement| -> Placement {
            if self.turns && typed.is_none() && self.axis.is_none() {
                let q = self.spun;
                return Placement::new(
                    q * p.rotation(),
                    q * (p.translation() - self.centre) + self.centre,
                );
            }
            if self.turns {
                let angle = match (typed, self.motion) {
                    (Some(v), _) => v,
                    (None, Some(Motion::Turn(a))) => a,
                    _ => 0.0,
                };
                crate::assembly_edit::turned(p, self.centre, self.turn_dir(), angle)
            } else {
                let shift = match (typed, self.motion) {
                    (Some(v), _) => Gizmo::WORLD[self.axis.unwrap_or(0)] * v,
                    (None, Some(Motion::Shift(s))) => s,
                    _ => DVec3::ZERO,
                };
                Placement::new(p.rotation(), p.translation() + shift)
            }
        };
        self.moving
            .iter()
            .map(|(name, at)| (name.clone(), place(at)))
            .collect()
    }

    /// What the label by the pointer says: the axis and how far, or what is
    /// typed.
    pub fn label(&self, units: Units) -> String {
        let axis = if self.turns {
            self.axis
                .map_or_else(|| words::FREE.text().into(), |i| AXES[i].to_owned())
        } else {
            self.axis.map_or_else(
                || {
                    if self.entry.is_some() {
                        "X".into()
                    } else {
                        words::FREE.text().into()
                    }
                },
                |i| AXES[i].to_owned(),
            )
        };
        if let Some(f) = &self.entry {
            // a number typed reads in the document's unit, which it says
            let text = f.text();
            let bare = text.ends_with(|c: char| c.is_ascii_digit() || c == '.');
            let q = if self.turns {
                Quantity::Angle
            } else {
                Quantity::Length
            };
            let unit = units.suffix(q);
            return match (bare, unit.starts_with('°')) {
                (false, _) => format!("{axis} {text}"),
                (true, true) => format!("{axis} {text}{unit}"),
                (true, false) => format!("{axis} {text} {unit}"),
            };
        }
        if self.turns && self.axis.is_none() {
            // how far the trackball has them, the shorter way round
            let a = self.spun.angle_between(DQuat::IDENTITY).to_degrees();
            return format!("{axis} {}", units.show(a, Quantity::Angle));
        }
        match self.motion {
            Some(Motion::Turn(a)) => format!("{axis} {}", units.show(a, Quantity::Angle)),
            Some(Motion::Shift(s)) if self.axis.is_some() => {
                let i = self.axis.unwrap_or(0);
                format!(
                    "{axis} {}",
                    units.show(s.dot(Gizmo::WORLD[i]), Quantity::Length)
                )
            }
            Some(Motion::Shift(s)) => {
                format!("{axis} {}", units.show(s.length(), Quantity::Length))
            }
            _ => axis,
        }
    }
}

/// The components G or R would take: those selected that move, each with
/// where it is, and those that stay (fixed, a pattern's copy, held by
/// their mates); why there are
/// none.
type Movable = (Vec<(ObjectName, Placement)>, Vec<cad_words::Text>);

pub(crate) fn movable(d: &OpenDocument) -> Result<Movable, cad_words::Text> {
    let a = d
        .state
        .assembly
        .as_ref()
        .ok_or(words::OPEN_AN_ASSEMBLY_FIRST)?;
    let picked = crate::assembly_state::selected_components(d);
    if picked.is_empty() {
        return Err(words::SELECT_THE_COMPONENTS_TO_MOVE.into());
    }
    let mut out = vec![];
    let mut stay = vec![];
    for name in picked {
        let Some(c) = a.component(&name) else {
            continue;
        };
        let name = c.display_name();
        let why = if c.part.missing {
            Some(words::name_s_part_is_missing(&name))
        } else if c.pattern.is_some() {
            // fixed as its original is, which Float does not change
            Some(words::name_is_a_patterns_copy_move(&name))
        } else if c.fixed {
            Some(words::name_is_fixed_float_it_to(&name))
        } else if c.held_by_mates(a) {
            Some(words::name_is_held_by_its_mates(&name))
        } else {
            None
        };
        match why {
            Some(why) => stay.push(why),
            None => out.push((c.name.clone(), c.placement)),
        }
    }
    if out.is_empty() {
        return Err(stay
            .into_iter()
            .reduce(cad_words::app::clauses)
            .unwrap_or_default());
    }
    Ok((out, stay))
}

/// The components shown where `placed` puts them, before the engine hears.
fn show_at(d: &mut OpenDocument, placed: &[(ObjectName, Placement)]) {
    if let Some(a) = d.state.assembly.as_mut() {
        for (name, at) in placed {
            if let Some(c) = a.components.iter_mut().find(|c| &c.name == name) {
                c.placement = *at;
            }
        }
    }
    crate::assembly_state::sync_scene(d);
}

impl AppState {
    /// Whether G or R runs in the assembly showing.
    pub fn assembly_grabbing(&self) -> bool {
        self.active_assembly()
            .and_then(|d| d.assembly.as_ref())
            .is_some_and(|v| v.grab.is_some())
    }

    /// `assembly.grab_move` (G) and `assembly.grab_rotate` (R): the
    /// selection follows the pointer, moved or turned; pressed while it
    /// runs, it swaps between them.
    pub(crate) fn grab_start(&mut self, turns: bool) -> Result<(), cad_words::Text> {
        if let Some(g) = self.view_mut().and_then(|v| v.grab.as_mut()) {
            g.turning(turns);
            self.grab_show();
            return Ok(());
        }
        if self.assembly_tool_running() {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let d = self
            .active_assembly()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let (moving, stay) = movable(d)?;
        let [lo, hi] =
            crate::assembly_state::group_bounds(d, &moving).unwrap_or([DVec3::ZERO, DVec3::ZERO]);
        let mut grab = Grab::new(turns, moving, (lo + hi) / 2.0, d.camera.basis());
        grab.stay = stay;
        if let Some(v) = self.view_mut() {
            v.grab = Some(grab);
        }
        Ok(())
    }

    /// The pointer at `(x, y)` of a `w` by `h` view while G or R runs.
    pub fn assembly_grab_to(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let Some(d) = self.active_assembly() else {
            return;
        };
        let (o, dir) = d.camera.ray(x, y, w, h);
        let screen = d.camera.basis();
        let Some(g) = self.view_mut().and_then(|v| v.grab.as_mut()) else {
            return;
        };
        g.pointer(o, dir, screen, (x, y));
        self.grab_show();
    }

    /// What G or R has the components at, shown (the engine hears on OK).
    fn grab_show(&mut self) {
        let vars = self
            .active()
            .map(|d| d.state.variables().to_vec())
            .unwrap_or_default();
        let Some(d) = self.active_assembly().map(|d| d.id) else {
            return;
        };
        let Some(d) = self.doc_mut(d) else {
            return;
        };
        let Some(placed) = d
            .assembly
            .as_ref()
            .and_then(|v| v.grab.as_ref())
            .map(|g| g.placements(&vars))
        else {
            return;
        };
        show_at(d, &placed);
    }

    /// The label by the pointer while G or R runs.
    pub fn grab_label(&self) -> Option<String> {
        let d = self.active_assembly()?;
        let g = d.assembly.as_ref()?.grab.as_ref()?;
        Some(g.label(self.units()))
    }

    /// The axis G or R is held to, and the middle it goes through: the line
    /// the view draws.
    pub fn grab_axis(d: &OpenDocument) -> Option<(usize, DVec3)> {
        let g = d.assembly.as_ref()?.grab.as_ref()?;
        Some((g.axis?, g.centre))
    }

    /// OK: the components stay where they show, one move of the first with
    /// the rest set beside it, the mates solved (one step of Undo).
    pub(crate) fn grab_accept(&mut self) -> Result<(), cad_words::Text> {
        let vars = self
            .active()
            .map(|d| d.state.variables().to_vec())
            .unwrap_or_default();
        let doc = self.assembly_doc()?;
        let Some(g) = self.view_mut().and_then(|v| v.grab.take()) else {
            return Ok(());
        };
        if let Some(f) = &g.entry
            && !f.text().trim().is_empty()
            && !matches!(f.text().trim(), "-")
            && g.typed(&vars).is_none()
        {
            let mut g = g;
            if let Some(f) = g.entry.as_mut() {
                f.error = Some(words::NOT_A_VALUE.into());
            }
            if let Some(v) = self.view_mut() {
                v.grab = Some(g);
            }
            return Err(words::FIX_THE_VALUE_FIRST.into());
        }
        let placed = g.placements(&vars);
        let moved = placed
            .iter()
            .zip(&g.moving)
            .any(|((_, to), (_, from))| !to.near(from, 1e-12));
        if !moved {
            self.grab_restore(&g);
            return Ok(());
        }
        self.move_together(doc, placed, g.turns);
        Ok(())
    }

    /// Components kept where `placed` puts them: one move of the first,
    /// the rest set beside it, the mates solved by the engine (one step of
    /// Undo). G and R's OK, and Move and Rotate Component's.
    pub(crate) fn move_together(
        &mut self,
        doc: cad_core::ids::DocId,
        placed: Vec<(ObjectName, Placement)>,
        turns: bool,
    ) {
        let several = placed.len() > 1;
        let mut placed = placed.into_iter();
        let Some((first, at)) = placed.next() else {
            return;
        };
        let others = placed
            .map(|(component, placement)| cad_protocol::assembly::Placed {
                component,
                within: vec![],
                placement,
            })
            .collect();
        let (what, doing) = match (turns, several) {
            (true, true) => (words::ROTATE_COMPONENT, words::TURNING_THE_COMPONENTS),
            (true, false) => (words::ROTATE_COMPONENT, words::TURNING_THE_COMPONENT),
            (false, true) => (words::MOVE_COMPONENT, words::MOVING_THE_COMPONENTS),
            (false, false) => (words::MOVE_COMPONENT, words::MOVING_THE_COMPONENT),
        };
        self.assembly_job(doc, what, doing.text(), move |k| {
            block(k.assembly_move(doc, &first, at, None, None, turns, others))
        });
    }

    /// Esc: the components back where they were.
    pub(crate) fn grab_cancel(&mut self) {
        if let Some(g) = self.view_mut().and_then(|v| v.grab.take()) {
            self.grab_restore(&g);
        }
    }

    fn grab_restore(&mut self, g: &Grab) {
        let Some(id) = self.active_assembly().map(|d| d.id) else {
            return;
        };
        let Some(d) = self.doc_mut(id) else {
            return;
        };
        show_at(d, &g.moving);
    }

    /// A gizmo handle taken while Move or Rotate Component has several
    /// components (`component_gizmo`): where each is, which the drag goes
    /// from; the axis it is along or about is the one a value typed takes.
    pub(crate) fn assembly_group_begin(&mut self, handle: Handle) {
        let Some(Ok((moving, _))) = self.active_assembly().map(movable) else {
            return;
        };
        if let Some(t) = self.view_mut().and_then(|v| v.transform.as_mut()) {
            if let Some(i) = handle.axis() {
                t.axis = i;
            }
            t.amount = 0.0;
            t.entry = None;
            t.starts = moving;
        }
    }

    /// Move or Rotate Component's gizmo dragged on several components: each
    /// goes as the handle does from where it was, turned about the
    /// gizmo's centre, shown (the engine hears on release). Whether it had
    /// several.
    pub(crate) fn assembly_group_drag(
        &mut self,
        centre: DVec3,
        axes: [DVec3; 3],
        handle: Handle,
        motion: Motion,
        step: f64,
        turn: f64,
    ) -> bool {
        let Some(d) = self
            .active_assembly()
            .map(|d| d.id)
            .and_then(|id| self.doc_mut(id))
        else {
            return false;
        };
        let Some(t) = d.assembly.as_mut().and_then(|v| v.transform.as_mut()) else {
            return false;
        };
        if t.starts.is_empty() {
            return false;
        }
        let mut amount = 0.0;
        let placed: Vec<(ObjectName, Placement)> = t
            .starts
            .iter()
            .map(|(name, from)| {
                let (to, by) = crate::assembly_edit::gizmo_moved(
                    from, centre, axes, handle, motion, step, turn,
                );
                amount = by;
                (name.clone(), to)
            })
            .collect();
        t.amount = amount;
        show_at(d, &placed);
        true
    }

    /// Several components back where a drag of Move or Rotate Component's
    /// gizmo took them (its Cancel while the handle is held).
    pub(crate) fn assembly_group_restore(&mut self, starts: &[(ObjectName, Placement)]) {
        if starts.is_empty() {
            return;
        }
        if let Some(d) = self
            .active_assembly()
            .map(|d| d.id)
            .and_then(|id| self.doc_mut(id))
        {
            show_at(d, starts);
        }
    }

    /// Move or Rotate Component's handle let go on several components:
    /// they stay where they show, one step of Undo; nothing moved, nothing
    /// is sent.
    pub(crate) fn assembly_group_end(&mut self) {
        let Ok(doc) = self.assembly_doc() else {
            return;
        };
        let Some((starts, turns)) = self.view_mut().and_then(|v| v.transform.as_mut()).map(|t| {
            (
                std::mem::take(&mut t.starts),
                t.motion == crate::assembly_edit::Motion::Rotate,
            )
        }) else {
            return;
        };
        let Some(a) = self
            .active_assembly()
            .and_then(|d| d.state.assembly.as_ref())
        else {
            return;
        };
        let placed: Vec<(ObjectName, Placement)> = starts
            .iter()
            .filter_map(|(name, _)| a.component(name))
            .map(|c| (c.name.clone(), c.placement))
            .collect();
        let moved = placed
            .iter()
            .zip(&starts)
            .any(|((_, to), (_, from))| !to.near(from, 1e-12));
        if moved {
            self.move_together(doc, placed, turns);
        }
    }

    /// The keys while G or R runs: X, Y and Z hold an axis, G and R swap, a
    /// digit starts the value and the value takes what is typed, `-` turns
    /// its sign, Enter keeps it, Esc puts it all back (a value typed first).
    pub(crate) fn grab_key(&mut self, key: &str, ch: Option<char>) -> bool {
        if !self.assembly_grabbing() {
            return false;
        }
        let units = self.units();
        let typing = self
            .active_assembly()
            .and_then(|d| d.assembly.as_ref())
            .and_then(|v| v.grab.as_ref())
            .is_some_and(|g| g.entry.is_some());
        match (key, ch) {
            ("enter", _) => {
                self.run("assembly.grab_accept", Value::Null);
                return true;
            }
            ("escape", _) if !typing => {
                self.run("assembly.grab_cancel", Value::Null);
                return true;
            }
            (_, Some('-')) => {
                if let Some(g) = self.view_mut().and_then(|v| v.grab.as_mut()) {
                    g.negate(units);
                }
                self.grab_show();
                return true;
            }
            // C is Y's too, for the left hand, as in a part's Move
            (_, Some(c @ ('x' | 'y' | 'z' | 'c'))) => {
                let axis = if c == 'c' {
                    1
                } else {
                    (c as u8 - b'x') as usize
                };
                if let Some(g) = self.view_mut().and_then(|v| v.grab.as_mut()) {
                    g.hold(axis);
                }
                self.grab_show();
                return true;
            }
            (_, Some(c @ ('g' | 'r'))) => {
                let _ = self.grab_start(c == 'r');
                return true;
            }
            _ => {}
        }
        let Some(g) = self.view_mut().and_then(|v| v.grab.as_mut()) else {
            return false;
        };
        if g.entry.is_none() {
            if let Some(c) = ch
                && crate::value_field::starts_value(c)
            {
                g.entry = Some(ValueField::starting(c, g.value_kind(), units));
                self.grab_show();
                return true;
            }
            return false;
        }
        let used = !matches!(
            crate::value_field::field_key(&mut g.entry, key, ch),
            crate::value_field::Keyed::Not
        );
        self.grab_show();
        used
    }
}
