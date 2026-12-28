//! Freestyle Move, Rotate and Scale in the app (`crate::freestyle`): begun with F inside the Curves' Move, Rotate or
//! Scale or the bodies' Move/Copy, or from the palette; the pointer's
//! landing, its clicks, Esc, a value typed, what it draws, and the transform
//! it sets. What it comes to goes into the running transform as its values,
//! so OK, Cancel, the card and the preview are the transform's own.

use super::*;
use crate::feature_ops::{Op, OpKind};
use crate::freestyle::{Freestyle, Kind, Motion, ScaleBy};
use cad_render::gizmo::Mark;
use cad_theme::Rgba;
use cad_words::ui::app_freestyle as words;
use glam::DQuat;

/// The values of Move/Copy and Scale Freestyle sets.
const FREESTYLE_SETS: [&str; 8] = ["dx", "dy", "dz", "angle", "factor", "x", "y", "z"];

/// The running transform as Freestyle began in it, put back when Freestyle
/// is left with Esc, and what each landing is worked from.
#[derive(Clone, Debug)]
pub(crate) enum FreeStart {
    Curves {
        values: crate::curves_move::Values,
        axes: [DVec3; 3],
        uniform: bool,
        amount: f64,
    },
    /// Move/Copy Bodies or Scale: its value, all it holds, what is bound.
    Bodies {
        value: f64,
        op: Box<crate::feature_bodyops::BodyOp>,
        expressions: cad_protocol::methods::feature::Expressions,
    },
}

/// Where a click on what the view draws landed ([`AppState::view_land`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Landed {
    pub at: DVec3,
    /// On a point, an edge or a curve the view draws, within reach: lit so.
    pub snapped: bool,
    /// On the face under the pointer.
    pub on_face: bool,
}

impl AppState {
    /// Freestyle's commands: `transform.freestyle` (F, inside a transform),
    /// `transform.freestyle_move`, `_rotate`, `_scale` (the palette's: the
    /// transform started on the selection, then Freestyle), and
    /// `transform.freestyle_by` (`{"to": "ratio"|"length"|"uniform"}`).
    /// `None` for any other command.
    pub(super) fn freestyle_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let (start, with) = match id {
            "transform.freestyle" => return Some(self.freestyle_begin()),
            "transform.freestyle_by" => return Some(self.freestyle_by(args)),
            "transform.freestyle_move" => ("transform.move", Value::Null),
            "transform.freestyle_rotate" => ("transform.rotate", Value::Null),
            // Scale has the one command: said here to start on the faces
            // selected, as Move and Rotate's keys do in either mode
            "transform.freestyle_scale" => ("feature.scale", serde_json::json!({ "faces": true })),
            _ => return None,
        };
        let running = self
            .active()
            .is_some_and(|d| d.curves_move.is_some() || d.feature_tool.is_some());
        if !running && let Err(e) = self.run_result(start, with) {
            return Some(Err(e));
        }
        Some(self.freestyle_begin())
    }

    /// F: Freestyle of what the transform running does, from the transform
    /// as it stands (Move adds to it; Rotate and Scale start it afresh).
    fn freestyle_begin(&mut self) -> Result<(), cad_words::Text> {
        use crate::curves_move::How;
        use crate::tool_words::BodyMove;
        self.gizmo_drive_click();
        // F again: the one running is kept as it is, another begins
        self.freestyle_end();
        let d = self.active_mut().ok_or(cad_words::Text::from(
            words::START_MOVE_ROTATE_OR_SCALE_FIRST,
        ))?;
        let (kind, start) = if let Some(m) = d.curves_move.as_mut() {
            let kind = match m.how {
                How::Move => Kind::Move,
                How::Rotate => Kind::Rotate,
                How::Scale => Kind::Scale,
            };
            m.entry = None;
            m.placing = false;
            m.landing = None;
            if kind != Kind::Move {
                m.values = crate::curves_move::Values::default();
            }
            let start = FreeStart::Curves {
                values: m.values,
                axes: m.axes,
                uniform: m.uniform,
                amount: m.amount,
            };
            (kind, start)
        } else {
            let t = d.feature_tool.as_mut().ok_or(cad_words::Text::from(
                words::START_MOVE_ROTATE_OR_SCALE_FIRST,
            ))?;
            let value = t.value;
            let expressions = t.expressions.clone();
            let Some(Op::Bodies(b)) = t.op.as_mut() else {
                return Err(words::FREESTYLE_MOVES_TURNS_AND_SCALES_START.into());
            };
            let kind = match b.kind {
                OpKind::MoveBodies if b.moving.how == BodyMove::Rotate => Kind::Rotate,
                OpKind::MoveBodies => Kind::Move,
                OpKind::Scale => Kind::Scale,
                _ => {
                    return Err(words::FREESTYLE_MOVES_TURNS_AND_SCALES_START.into());
                }
            };
            match kind {
                // Translate along the part's axes, what moved so far kept
                Kind::Move => {
                    let m = &mut b.moving;
                    let was = if m.how == BodyMove::Translate {
                        let v = [value, m.delta[1], m.delta[2]];
                        m.axes[0] * v[0] + m.axes[1] * v[1] + m.axes[2] * v[2]
                    } else {
                        DVec3::ZERO
                    };
                    m.how = BodyMove::Translate;
                    m.on_plane = false;
                    m.axes = cad_render::gizmo::Gizmo::WORLD;
                    m.delta = [was.x, was.y, was.z];
                    t.value = was.x;
                }
                // a turn and a scale start afresh
                Kind::Rotate => t.value = 0.0,
                Kind::Scale => {
                    t.value = 1.0;
                    b.scaling.y = 1.0;
                    b.scaling.z = 1.0;
                }
            }
            for p in FREESTYLE_SETS {
                t.expressions.remove(p);
            }
            let Some(Op::Bodies(b)) = t.op.as_ref() else {
                return Err(words::START_MOVE_FIRST.into());
            };
            let start = FreeStart::Bodies {
                value: t.value,
                op: Box::new(b.clone()),
                expressions,
            };
            (kind, start)
        };
        let mut f = Freestyle::new(kind);
        // an arc scales the same every way
        if kind == Kind::Scale && d.curves_move.as_ref().is_some_and(|m| m.arcs) {
            f.by = ScaleBy::Uniform;
        }
        let prompt = f.prompt();
        d.freestyle = Some(f);
        d.freestyle_start = Some(start);
        self.freestyle_apply();
        self.say(prompt, false);
        Ok(())
    }

    /// Freestyle Scale's Ratio, Length or Uniform.
    fn freestyle_by(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let arcs = d.curves_move.as_ref().is_some_and(|m| m.arcs);
        let f = d
            .freestyle
            .as_mut()
            .filter(|f| f.kind == Kind::Scale)
            .ok_or(cad_words::Text::from(
                words::ONLY_FREESTYLE_SCALE_SCALES_BY_A,
            ))?;
        let to = match args.get("to").and_then(Value::as_str) {
            Some(w) => ScaleBy::parse(w)
                .ok_or(cad_words::Text::from(words::TO_IS_RATIO_LENGTH_OR_UNIFORM))?,
            None => {
                let i = ScaleBy::ALL.iter().position(|b| *b == f.by).unwrap_or(0);
                ScaleBy::ALL[(i + 1) % ScaleBy::ALL.len()]
            }
        };
        if arcs && to != ScaleBy::Uniform {
            return Err(words::AN_ARC_OR_A_CIRCLE_SCALES.into());
        }
        f.by = to;
        f.typed = None;
        let prompt = f.prompt();
        self.freestyle_apply();
        self.say(prompt, false);
        Ok(())
    }

    /// Whether Freestyle runs.
    pub fn freestyle_running(&self) -> bool {
        self.active().is_some_and(|d| d.freestyle.is_some())
    }

    /// Freestyle ends, the transform as it set it (its last click, a value
    /// typed, or any other command run).
    pub(crate) fn freestyle_end(&mut self) {
        if let Some(d) = self.active_mut() {
            d.freestyle = None;
            d.freestyle_start = None;
            if let Some(e) = d.editor.as_mut() {
                e.snap = None;
            }
        }
    }

    /// Where Freestyle's click at pixel `(x, y)` lands, and whether it
    /// snapped (lit so): as every click on what the view draws lands
    /// ([`Self::view_land`]), level with its last point (else the pivot)
    /// where there is nothing under it, ⌘ held snapping to nothing. While
    /// the pointer drives, what moves with it is never landed on.
    fn freestyle_land(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        mods: Mods,
    ) -> Option<(DVec3, bool)> {
        let driven = self
            .active()
            .and_then(|d| d.freestyle.as_ref())
            .is_some_and(|f| f.driven());
        if let Some(e) = self.active_mut().and_then(|d| d.editor.as_mut()) {
            e.snap = None;
        }
        // 3D sketches as the view sees them now, before it is asked
        self.relens();
        let d = self.active()?;
        let anchor = d
            .freestyle
            .as_ref()
            .and_then(|f| f.points.last().copied())
            .or_else(|| crate::gizmo_use::current(d).map(|(_, g)| g.centre))
            .unwrap_or(DVec3::ZERO);
        let landed = self.view_land(x, y, w, h, !mods.cmd, driven, anchor)?;
        Some((landed.at, landed.snapped))
    }

    /// Where a click at pixel `(x, y)` lands on what the view draws, in
    /// either mode, whatever runs: on a point, an edge or a curve within
    /// reach (`view_seen`: a point first), unless `snaps` is off; else on
    /// the face under the pointer; else level with `anchor` in the screen's
    /// plane. One landing for Freestyle's clicks and the pivot placed with V
    /// (the pivot had the Curves' editor's, Freestyle its
    /// own). With `driven`, what follows the pointer is never landed on: the
    /// bodies Move/Copy draws moved, a face of which under the pointer took
    /// each step nearer the eye.
    ///
    /// Not as a 3D sketch's click lands (`sketch_space`'s `land`): that is
    /// the rule for a new point of a curve, on the plane the view faces or
    /// as deep as what is nearest, with the relations it then holds; it put
    /// Freestyle's clicks off the model's corners clicked.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn view_land(
        &self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        snaps: bool,
        driven: bool,
        anchor: DVec3,
    ) -> Option<Landed> {
        use cad_render::PickKind;
        if snaps && let Some(at) = self.view_seen(x, y, w, h, driven) {
            return Some(Landed {
                at,
                snapped: true,
                on_face: false,
            });
        }
        let d = self.active()?;
        let moving = |slot: u16| {
            driven
                && d.scene
                    .name_for(slot)
                    .is_some_and(crate::move_preview::is_preview)
        };
        let face = cad_render::raypick::pick_among(&d.scene, &d.camera, x, y, w, h, &|id| {
            id.kind == PickKind::Face && !moving(id.slot)
        });
        let (o, dir) = d.camera.ray(x, y, w, h);
        if let Some(hit) = face {
            return Some(Landed {
                at: o + dir * hit.depth,
                snapped: false,
                on_face: true,
            });
        }
        Some(Landed {
            at: cad_render::manipulator::view_plane_point(o, dir, anchor, None),
            snapped: false,
            on_face: false,
        })
    }

    /// What a click snaps to under pixel `(x, y)`, as the view draws it, in
    /// either mode, whatever transform runs (it snapped only through the
    /// Curves' editor, which answers only while no tool runs, so Move of
    /// bodies or faces, and every transform in Features mode, snapped to
    /// nothing): a model's vertex, the middle of an open edge, a sketch's or
    /// the Curves' point, each within `VERTEX_PX`, the nearest first; else
    /// the nearest point on a model's edge or a sketch's or the Curves'
    /// curve. Each where it is in space: a 3D sketch's and the Curves' are
    /// drawn on the view's lens, and are taken where they are, not where the
    /// lens shows them (`drawn_in_space`). While the pointer drives
    /// (`driven`), what follows it is left out: the bodies Move/Copy draws
    /// moved, and the curves a Move of the Curves moves (not a Duplicate's,
    /// whose copies move).
    fn view_seen(&self, x: f64, y: f64, w: f64, h: f64, driven: bool) -> Option<DVec3> {
        use cad_render::PickKind;
        use cad_render::raypick::{self, EDGE_PX, VERTEX_PX, segment_distance};
        let d = self.active()?;
        let view = d.camera.projector(w, h);
        let screen = |p: DVec3| view.project(p).map(|(sx, sy)| (sx - x).hypot(sy - y));
        let moving = |slot: u16| {
            driven
                && d.scene
                    .name_for(slot)
                    .is_some_and(crate::move_preview::is_preview)
        };
        let mut points: Vec<(f64, DVec3)> = vec![];
        let mut curves: Vec<(f64, DVec3)> = vec![];
        let hit = raypick::pick_among(&d.scene, &d.camera, x, y, w, h, &|id| !moving(id.slot));
        if let Some(hit) = hit
            && matches!(hit.id.kind, PickKind::Vertex | PickKind::Edge)
            && let Some(obj) = d.scene.name_for(hit.id.slot).and_then(|n| d.scene.get(n))
        {
            let m = glam::Mat4::from_cols_array_2d(&obj.transform).as_dmat4();
            let place =
                |p: [f32; 3]| m.transform_point3(DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64));
            let is_hit = |id: u32| obj.pick(id) == Some(hit.id);
            if hit.id.kind == PickKind::Vertex {
                if let Some((p, _)) = obj.mesh.vertices.iter().find(|(_, id)| is_hit(*id)) {
                    let p = place(*p);
                    if let Some(far) = screen(p) {
                        points.push((far, p));
                    }
                }
            } else {
                let edges = &obj.mesh.edges;
                let segs: Vec<(DVec3, DVec3)> = edges
                    .segments
                    .iter()
                    .zip(&edges.pick_ids)
                    .filter(|(_, id)| is_hit(**id))
                    .map(|(s, _)| (place(s[0]), place(s[1])))
                    .collect();
                let mut best: Option<(f64, DVec3)> = None;
                for &(a, b) in &segs {
                    let (Some(sa), Some(sb)) = (view.project(a), view.project(b)) else {
                        continue;
                    };
                    let (far, u) = segment_distance((x, y), sa, sb);
                    if best.is_none_or(|(f, _)| far < f) {
                        best = Some((far, a.lerp(b, u)));
                    }
                }
                curves.extend(best.filter(|(far, _)| *far <= EDGE_PX));
                if let Some(mid) = middle_of(&segs)
                    && let Some(far) = screen(mid)
                    && far <= VERTEX_PX
                {
                    points.push((far, mid));
                }
            }
        }
        let among: BTreeSet<ObjectName> = d.sketches.keys().cloned().collect();
        let curves_moved: Vec<cad_sketch::GeoId> = d
            .curves_move
            .as_ref()
            .filter(|m| driven && !m.copy)
            .map(|m| {
                m.whole
                    .iter()
                    .copied()
                    .chain(m.points.iter().map(|r| r.geo))
                    .collect()
            })
            .unwrap_or_default();
        let free = d.free_curves();
        let skip =
            |n: &ObjectName, g: cad_sketch::GeoId| Some(n) == free && curves_moved.contains(&g);
        if let Some((p, name, geo, pos, _)) = d.sketch_drawn_where(&among, x, y, w, h, &skip)
            && let Some(far) = screen(p)
        {
            let p = d.drawn_in_space(&name, geo, pos, p);
            if pos.is_some() {
                points.push((far, p));
            } else {
                curves.push((far, p));
            }
        }
        let nearest = |v: Vec<(f64, DVec3)>| {
            v.into_iter()
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, p)| p)
        };
        nearest(points).or_else(|| nearest(curves))
    }

    /// The pointer moved, no button down, while Freestyle runs: where a
    /// click would land lights, and what the pointer drives follows it.
    pub fn freestyle_hover(&mut self, x: f64, y: f64, w: f64, h: f64, mods: Mods) {
        let at = self.freestyle_land(x, y, w, h, mods);
        let Some(f) = self.active_mut().and_then(|d| d.freestyle.as_mut()) else {
            return;
        };
        f.at = at.map(|(p, _)| p);
        f.snapped = at.is_some_and(|(_, s)| s);
        if f.driven() {
            self.freestyle_apply();
        }
    }

    /// A click while Freestyle runs: the next point, where it lands.
    pub fn freestyle_click(&mut self, x: f64, y: f64, w: f64, h: f64, mods: Mods) {
        let Some((p, _)) = self.freestyle_land(x, y, w, h, mods) else {
            return;
        };
        self.freestyle_point(p);
    }

    /// Point `p` taken as the next click.
    fn freestyle_point(&mut self, p: DVec3) {
        let Some(f) = self.active_mut().and_then(|d| d.freestyle.as_mut()) else {
            return;
        };
        f.at = Some(p);
        let set = f.click(p);
        let prompt = f.prompt();
        self.freestyle_apply();
        if set {
            self.freestyle_end();
        }
        self.say(prompt, false);
    }

    /// A right-click while Freestyle runs: the pivot as its first point; for
    /// Move, the origin as where to (G, F, right-click,
    /// right-click). Whether it took it (else it is OK, as anywhere).
    pub fn freestyle_right_click(&mut self) -> bool {
        let Some(d) = self.active() else {
            return false;
        };
        let Some(f) = d.freestyle.as_ref() else {
            return false;
        };
        let p = match (f.kind, f.points.len()) {
            (_, 0) => {
                // the pivot as the transform stood when Freestyle began
                let Some(at) = d
                    .curves_move
                    .as_ref()
                    .map(|m| m.centre)
                    .or_else(|| crate::move_preview::middle(d))
                else {
                    return false;
                };
                at
            }
            (Kind::Move, 1) => DVec3::ZERO,
            _ => return false,
        };
        self.freestyle_point(p);
        true
    }

    /// Esc while Freestyle runs: the value typed, then a click back; with
    /// none, Freestyle is left, the transform as it began. Whether it ran.
    pub(crate) fn freestyle_back(&mut self) -> bool {
        let Some(f) = self.active_mut().and_then(|d| d.freestyle.as_mut()) else {
            return false;
        };
        if f.back() {
            let prompt = f.prompt();
            self.freestyle_apply();
            self.say(prompt, false);
            return true;
        }
        // nothing clicked: as it was when Freestyle began
        if let Some(f) = self.active_mut().and_then(|d| d.freestyle.as_mut()) {
            f.points.clear();
            f.at = None;
        }
        self.freestyle_apply();
        self.freestyle_end();
        self.say(words::FREESTYLE_LEFT_ESC_AGAIN_CANCELS, false);
        true
    }

    /// The keys while the pointer drives Freestyle: a digit starts its value
    /// (Move's distance, Rotate's angle, Scale's ratio or length), the field
    /// takes the keys typed, ↵ or Tab sets it, Esc drops it. Whether it took
    /// the key.
    pub(crate) fn freestyle_key(&mut self, key: &str, ch: Option<char>) -> bool {
        let vars = self
            .active()
            .map(|d| d.state.variables().to_vec())
            .unwrap_or_default();
        let units = self.units();
        let Some(f) = self.active_mut().and_then(|d| d.freestyle.as_mut()) else {
            return false;
        };
        let Some(field) = f.typed.as_mut() else {
            // Scale's Ratio, Length or Uniform in turn
            if key == "tab" && f.kind == Kind::Scale {
                let _ = self.freestyle_by(&Value::Null);
                return true;
            }
            if f.driven()
                && let Some(c) = ch
                && crate::value_field::starts_value(c)
            {
                f.typed = Some(crate::value_field::ValueField::starting(
                    c,
                    f.field_kind(),
                    units,
                ));
                return true;
            }
            return false;
        };
        match key {
            "enter" | "tab" => {
                match field.read(&cad_core::units::Vars(&vars)) {
                    Ok(t) => {
                        f.value = Some(t.value());
                        f.typed = None;
                        self.freestyle_apply();
                        self.freestyle_end();
                        self.say(words::SET_OR_A_RIGHT_CLICK_KEEPS, false);
                    }
                    Err(e) => field.error = Some(e),
                }
                true
            }
            "escape" => {
                f.typed = None;
                true
            }
            "backspace" => {
                field.backspace();
                true
            }
            "delete" => {
                field.delete_forward();
                true
            }
            _ => match ch {
                Some(c) if !c.is_control() => {
                    field.type_char(c);
                    true
                }
                _ => false,
            },
        }
    }

    /// Before command `id` runs while Freestyle runs: Esc's goes back a
    /// step (`Some`); Freestyle's own, the view's and a script's pass; any
    /// other ends it, the transform as it set it.
    pub(crate) fn freestyle_before(&mut self, id: &str) -> Option<Result<(), cad_words::Text>> {
        if !self.freestyle_running() {
            return None;
        }
        let passes = id.starts_with("transform.freestyle")
            || id.starts_with("view.")
            // the guide's card but Do This Step for Me
            || (id.starts_with("guide.") && id != "guide.do_step")
            || self
                .commands
                .get(id)
                .is_some_and(|s| s.category == cad_commands::Category::Debug);
        match id {
            "feature.cancel" | "curves.transform_cancel" | "selection.clear" => {
                self.freestyle_back();
                return Some(Ok(()));
            }
            _ if passes => {}
            _ => self.freestyle_end(),
        }
        None
    }

    /// The running transform set to what Freestyle comes to, from where it
    /// began.
    fn freestyle_apply(&mut self) {
        let Some(d) = self.active_mut() else { return };
        let (Some(f), Some(start)) = (d.freestyle.as_ref(), d.freestyle_start.as_ref()) else {
            return;
        };
        let motion = f.motion();
        let second = f.points.get(1).copied();
        match start.clone() {
            FreeStart::Curves {
                values,
                axes,
                uniform,
                amount,
            } => {
                let Some(m) = d.curves_move.as_mut() else {
                    return;
                };
                m.values = values;
                m.start = values;
                m.axes = axes;
                m.uniform = uniform;
                m.amount = amount;
                // about `at`: the shift that keeps it where it is
                let about = |m: &mut crate::curves_move::CurvesMove, at: DVec3| {
                    let c = m.centre;
                    m.values.shift = DVec3::ZERO;
                    let l = DVec3::from_array(m.transform().linear((at - c).to_array()));
                    m.values.shift = (at - c) - l;
                };
                match motion {
                    Some(Motion::Shift(v)) => {
                        m.values.shift = values.shift + v;
                        m.amount = v.length();
                    }
                    Some(Motion::Turn { at, axis, deg }) => {
                        m.values.turn = DQuat::from_axis_angle(axis, deg.to_radians());
                        m.amount = deg;
                        about(m, at);
                    }
                    Some(Motion::Scale { at, axis, k }) => {
                        match axis {
                            Some(d) => {
                                let [u, v, n] = cad_render::gizmo::frame_along(d);
                                m.axes = [n, u, v];
                                m.uniform = false;
                                m.values.scale = DVec3::new(k, 1.0, 1.0);
                            }
                            None => {
                                m.uniform = true;
                                m.values.scale = DVec3::splat(k);
                            }
                        }
                        m.amount = k;
                        about(m, at);
                    }
                    None => {}
                }
                m.start = m.values;
                self.curves_move_shown();
            }
            FreeStart::Bodies {
                value,
                op,
                expressions,
            } => {
                use crate::tool_words::BodyMove;
                let Some(t) = d.feature_tool.as_mut() else {
                    return;
                };
                t.value = value;
                t.expressions = expressions;
                // what it moves by is Freestyle's once it moves: a value bound
                // before (kept for Esc) would stand in for the clicks
                if motion.is_some() {
                    for p in FREESTYLE_SETS {
                        t.expressions.remove(p);
                    }
                }
                let Some(Op::Bodies(b)) = t.op.as_mut() else {
                    return;
                };
                *b = *op;
                match motion {
                    Some(Motion::Shift(v)) => {
                        let m = &mut b.moving;
                        let at = DVec3::new(value, m.delta[1], m.delta[2]) + v;
                        m.delta = [at.x, at.y, at.z];
                        t.value = at.x;
                    }
                    // about the line the clicks make (`Moving::line`)
                    Some(Motion::Turn { at, axis, deg }) => {
                        let m = &mut b.moving;
                        m.how = BodyMove::Rotate;
                        m.about = None;
                        m.axis = None;
                        m.centre = None;
                        m.line = Some([at, at + axis]);
                        t.value = deg;
                    }
                    // about the first click, X along the line to the second
                    // (`ScaleAbout::Line`)
                    Some(Motion::Scale { at, axis, k }) => {
                        let s = &mut b.scaling;
                        s.about = crate::feature_bodyops::ScaleAbout::Line;
                        s.line = Some([at, second.unwrap_or(at + DVec3::X)]);
                        s.uniform = axis.is_none();
                        t.value = k;
                        if axis.is_some() {
                            s.y = 1.0;
                            s.z = 1.0;
                        }
                    }
                    None => {}
                }
                t.rebuild();
                self.flush_feature();
            }
        }
    }

    /// What Freestyle draws over the view, in its pixels: the points
    /// clicked, and the lines they and the pointer make. `None` while it
    /// does not run (the gizmo is drawn then).
    pub(crate) fn freestyle_marks(&self, w: f64, h: f64) -> Option<Vec<Mark>> {
        let d = self.active()?;
        let f = d.freestyle.as_ref()?;
        let hot = self.theme.cad.manipulator;
        let faint = hot.with_alpha(hot.a * 0.55);
        let halo = self.theme.cad.viewport_bg_bottom.with_alpha(0.55);
        let px = |p: DVec3| d.camera.project(p, w, h).map(|(x, y)| [x, y]);
        let mut out = vec![];
        let mut line = |a: DVec3, b: DVec3, width: f64, color| {
            if let (Some(a), Some(b)) = (px(a), px(b)) {
                out.push(Mark::Line {
                    points: vec![a, b],
                    width: width + 2.0,
                    color: halo,
                });
                out.push(Mark::Line {
                    points: vec![a, b],
                    width,
                    color,
                });
            }
        };
        let p = &f.points;
        let to = p.get(f.driving_after()).copied().or(f.at);
        // the foot on the axis a point turns about
        let foot = |q: DVec3| {
            let a = p[0];
            let axis = (p[1] - a).normalize_or_zero();
            a + axis * (q - a).dot(axis)
        };
        match (f.kind, p.len()) {
            (_, 0) => {}
            (Kind::Move, _) => {
                if let Some(to) = to {
                    line(p[0], to, 2.0, hot);
                }
            }
            (Kind::Rotate | Kind::Scale, 1) => {
                if let Some(to) = f.at {
                    line(p[0], to, 2.0, hot);
                }
            }
            (Kind::Rotate, n) => {
                line(p[0], p[1], 2.0, faint);
                if n >= 3 {
                    line(foot(p[2]), p[2], 1.5, faint);
                }
                let last = if n >= 3 { to } else { f.at };
                if let Some(q) = last {
                    line(foot(q), q, 2.0, hot);
                }
            }
            (Kind::Scale, _) => {
                line(p[0], p[1], 2.0, faint);
                if let Some(Motion::Scale { k, .. }) = f.motion() {
                    line(p[0], p[0] + (p[1] - p[0]) * k, 2.0, hot);
                }
            }
        }
        // where the click snaps, ringed (a vertex, an edge, a sketch's point
        // or curve)
        if let Some(at) = f.at.filter(|_| f.snapped && !f.set()).and_then(px) {
            out.extend(snap_ring(at, hot, halo));
        }
        for q in p.iter().copied().chain(f.at.filter(|_| !f.set())) {
            if let Some(at) = px(q) {
                out.push(landing_dot(at, hot, halo));
            }
        }
        Some(out)
    }

    /// Where the pivot of the Curves' Move, Rotate, Scale or Duplicate would
    /// land after V, marked as Freestyle's next point is: a dot, ringed
    /// where it snaps.
    pub(crate) fn pivot_landing_marks(&self, w: f64, h: f64) -> Vec<Mark> {
        let Some(d) = self.active() else {
            return vec![];
        };
        let Some((at, snapped)) = d
            .curves_move
            .as_ref()
            .filter(|m| m.placing)
            .and_then(|m| m.landing)
        else {
            return vec![];
        };
        let Some(at) = d.camera.project(at, w, h).map(|(x, y)| [x, y]) else {
            return vec![];
        };
        let hot = self.theme.cad.manipulator;
        let halo = self.theme.cad.viewport_bg_bottom.with_alpha(0.55);
        let mut out = vec![];
        if snapped {
            out.extend(snap_ring(at, hot, halo));
        }
        out.push(landing_dot(at, hot, halo));
        out
    }

    /// The label beside the pointer while Freestyle runs: the value typed,
    /// else what it comes to.
    pub(crate) fn freestyle_label(&self) -> Option<String> {
        let d = self.active()?;
        d.freestyle.as_ref()?.label(d.units)
    }
}

/// The ring round where a click snaps, at pixel `at`.
fn snap_ring(at: [f64; 2], hot: Rgba, halo: Rgba) -> [Mark; 2] {
    [
        Mark::Circle {
            at,
            radius: 8.0,
            fill: None,
            outline: Some((3.5, halo)),
        },
        Mark::Circle {
            at,
            radius: 8.0,
            fill: None,
            outline: Some((2.0, hot)),
        },
    ]
}

/// The dot where a click landed or would land, at pixel `at`.
fn landing_dot(at: [f64; 2], hot: Rgba, halo: Rgba) -> Mark {
    Mark::Circle {
        at,
        radius: 4.0,
        fill: Some(hot),
        outline: Some((1.5, halo)),
    }
}

/// The middle of an open edge by its length, drawn as `segs` in order: none
/// for a closed one, whose middle is nowhere in particular.
fn middle_of(segs: &[(DVec3, DVec3)]) -> Option<DVec3> {
    let (first, last) = (segs.first()?, segs.last()?);
    let total: f64 = segs.iter().map(|(a, b)| (*b - *a).length()).sum();
    if total <= 0.0 || (last.1 - first.0).length() <= 1e-6 * total {
        return None;
    }
    let mut left = total / 2.0;
    for &(a, b) in segs {
        let l = (b - a).length();
        if l >= left {
            return Some(a.lerp(b, if l > 0.0 { left / l } else { 0.0 }));
        }
        left -= l;
    }
    Some(last.1)
}
