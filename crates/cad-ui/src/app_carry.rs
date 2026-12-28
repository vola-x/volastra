//! Bodies and the Curves' curves moved together: bodies selected with curves or
//! points of Freeform's Curves (a group holding both, as the Group filter takes
//! it) move, turn and duplicate as one. Move/Copy Bodies runs on the bodies as
//! ever; the curves and points selected with them are carried the same way,
//! shown in the Curves' editor as its values change (`show`), and at OK their
//! change goes to the engine inside the tool's own transaction, before its
//! commit (`flush_feature`), so one step of the part's Undo takes both, back
//! and forth, as a curve a tool holds is. Its copies copy them too, each moved
//! again from the one before, as the bodies are; Duplicate is a copy where they
//! are. Scale scales bodies about their own centres, which curves have none of:
//! it takes one kind at a time. A child module of `app_state`.

use super::*;
use crate::curves_move::{CurvesMove, How};
use crate::feature_ops::OpKind;
use cad_protocol::sketch::{GeoId, GeoRef, SketchOp, SketchState};
use cad_sketch::SketchModel;
use cad_sketch::space_transform::{self as space, SpaceTransform};
use cad_words::ui::app_carry as words;
use glam::{DAffine3, DQuat, DVec3};

/// The Curves' curves and points Move/Copy Bodies carries.
#[derive(Clone, Debug)]
pub struct Carried {
    /// The Curves.
    pub curves: ObjectName,
    /// As they were when it began.
    pub before: SketchState,
    /// Moved: the curves whole, and the points of curves not whole.
    whole: Vec<GeoId>,
    points: Vec<GeoRef>,
    /// Copied: each curve whole, a point standing for its curve.
    whole_copy: Vec<GeoId>,
    /// The tool's steps and Copy as last shown.
    shown: Option<(Vec<DAffine3>, bool)>,
    /// The Curves' items taken out of the selection as it began, put back
    /// should it be cancelled.
    taken: Vec<cad_core::selection::SelectionItem>,
    /// The box round what it carries, which Rotate's pivot stands among
    /// with the bodies' boxes (`move_preview`'s `refresh_frame`).
    pub bounds: Option<(DVec3, DVec3)>,
}

/// A body's placement as the 3D sketch's transform: turned about the
/// origin, then moved (Move/Copy Bodies is rigid).
fn space_of(a: &DAffine3) -> SpaceTransform {
    let (axis, angle) = DQuat::from_mat3(&a.matrix3).normalize().to_axis_angle();
    SpaceTransform {
        axis: axis.to_array(),
        angle,
        shift: a.translation.to_array(),
        ..SpaceTransform::default()
    }
}

impl Carried {
    /// The batches that carry them by `steps` (each copy's placement, or
    /// the one move's): moved in one, or a copy each, every copy worked
    /// out from the Curves with the copies before it, as the engine will
    /// have them. None when nothing moves.
    pub fn batches(&self, steps: &[DAffine3], copy: bool) -> Vec<Vec<SketchOp>> {
        if !copy {
            let Some(t) = steps.first().map(space_of).filter(|t| !t.still()) else {
                return vec![];
            };
            let model = SketchModel::new(self.before.clone());
            return vec![space::change_ops(&model, &self.whole, &self.points, &t)];
        }
        let mut state = self.before.clone();
        let mut out = vec![];
        for a in steps {
            let model = SketchModel::new(state.clone());
            let Some((_, ops)) = space::copy_ops(&model, &self.whole_copy, &space_of(a)) else {
                break;
            };
            let Some(next) = space::applied(&state, &ops) else {
                break;
            };
            state = next;
            out.push(ops);
        }
        out
    }

    /// The Curves as `steps` leave them, before the engine solves them.
    fn preview(&self, steps: &[DAffine3], copy: bool) -> SketchState {
        let mut state = self.before.clone();
        for ops in self.batches(steps, copy) {
            match space::applied(&state, &ops) {
                Some(next) => state = next,
                None => break,
            }
        }
        state
    }
}

impl Carried {
    /// The curves to select once it is kept, as its bodies are: those it
    /// moved, or every copy it made.
    fn kept_curves(&self, steps: &[DAffine3], copy: bool) -> Vec<i32> {
        if !copy {
            return self.whole.iter().map(|g| g.0).collect();
        }
        let before = self.before.geometry.len();
        self.preview(steps, true)
            .geometry
            .iter()
            .skip(before)
            .filter(|g| !g.construction && g.id.0 >= 0)
            .map(|g| g.id.0)
            .collect()
    }
}

impl OpenDocument {
    /// The curves the running tool leaves to select once kept
    /// ([`Carried::kept_curves`]); none when it carries none.
    pub(super) fn carried_kept_curves(&self) -> Vec<i32> {
        let (Some(c), Some((steps, copy))) = (self.carried.as_ref(), self.carry_steps()) else {
            return vec![];
        };
        c.kept_curves(&steps, copy)
    }

    /// The running Move/Copy Bodies' placements (one per copy with Copy on,
    /// else the one move; where its references are not in yet, none moving)
    /// and whether it copies; `None` when no such tool runs on bodies.
    fn carry_steps(&self) -> Option<(Vec<DAffine3>, bool)> {
        let t = self.feature_tool.as_ref()?;
        let b = t.op.as_ref().and_then(crate::feature_ops::Op::bodies)?;
        if b.kind != OpKind::MoveBodies || b.on_faces {
            return None;
        }
        let m = &b.moving;
        let n = if m.copy { m.count.max(1) } else { 1 };
        let steps = (1..=n)
            .map(|k| crate::feature_move::placement(m, t.value, k).unwrap_or(DAffine3::IDENTITY))
            .collect();
        Some((steps, m.copy))
    }

    /// The line a Rotate carrying curves turns about, sent as its own
    /// ([`crate::feature_move::pivot_line`]); `None` when it carries none or
    /// turns some other way.
    pub(super) fn carried_line(&self) -> Option<[DVec3; 2]> {
        self.carried.as_ref()?;
        let t = self.feature_tool.as_ref()?;
        let b = t.op.as_ref().and_then(crate::feature_ops::Op::bodies)?;
        if b.kind != OpKind::MoveBodies || b.on_faces {
            return None;
        }
        crate::feature_move::pivot_line(&b.moving)
    }

    /// What goes to the engine inside the tool's transaction as it is kept:
    /// the Curves and the batches that carry them; `None` when nothing is
    /// carried or nothing moves.
    pub(super) fn carried_batches(&self) -> Option<(ObjectName, Vec<Vec<SketchOp>>)> {
        let c = self.carried.as_ref()?;
        let (steps, copy) = self.carry_steps()?;
        let batches = c.batches(&steps, copy);
        (!batches.is_empty()).then(|| (c.curves.clone(), batches))
    }

    /// The tool ended: the Curves as it leaves them, kept (the engine's to
    /// come; what it moved selected as its bodies are, `select_made`) or,
    /// cancelled, as they were and selected again with the bodies. Whether
    /// it put any back in the selection, for the Curves' editor to follow.
    pub(super) fn end_carry(&mut self, kept: bool) -> bool {
        let Some(c) = self.carried.take() else {
            return false;
        };
        if kept {
            return false;
        }
        if let Some(e) = self.editor.as_mut() {
            let selection = e.selection.clone();
            e.set_state(c.before);
            e.selection = selection;
        }
        for item in c.taken {
            if !self.selection.items.contains(&item) {
                self.selection.items.push(item);
            }
        }
        true
    }
}

/// A Move/Copy's call turned about `line` (from its first point to its
/// second), as Freestyle Rotate's two clicks send it.
pub fn turn_about(call: &mut cad_protocol::methods::feature::ToolCall, [a, b]: [DVec3; 2]) {
    use cad_protocol::methods::feature::OptValue;
    call.options
        .insert("about".into(), OptValue::Choice("line".into()));
    for (id, v) in [
        ("from_x", a.x),
        ("from_y", a.y),
        ("from_z", a.z),
        ("to_x", b.x),
        ("to_y", b.y),
        ("to_z", b.z),
    ] {
        call.params.insert(id.into(), v);
    }
}

/// Each frame, beside Move/Copy's preview of the bodies: the curves it
/// carries shown in the Curves' editor where its values put them, only when
/// those change.
pub fn show(d: &mut OpenDocument) {
    if d.carried.is_none() {
        return;
    }
    let Some(now) = d.carry_steps() else { return };
    let Some(c) = d.carried.as_ref() else { return };
    if c.shown.as_ref() == Some(&now) {
        return;
    }
    let state = c.preview(&now.0, now.1);
    if let Some(e) = d.editor.as_mut() {
        let selection = e.selection.clone();
        e.set_state(state);
        e.selection = selection;
    }
    if let Some(c) = d.carried.as_mut() {
        c.shown = Some(now);
    }
}

impl AppState {
    /// Before Move/Copy Bodies starts on what is selected: the Curves'
    /// curves and points selected with whole bodies, taken out of the
    /// selection (the tool takes the bodies) to be carried with them; `None`
    /// when there are not both.
    pub(super) fn carry_from_selection(&mut self) -> Result<Option<Carried>, cad_words::Text> {
        let Some(d) = self.active_mut() else {
            return Ok(None);
        };
        if !d.is_free() || d.body_rows_selected().is_empty() {
            return Ok(None);
        }
        let picked = d.curves_selected();
        if picked.is_empty() {
            return Ok(None);
        }
        if !d.curves_live() {
            return Err(FINISH_FIRST.into());
        }
        let curves = d
            .free_curves()
            .cloned()
            .ok_or(cad_words::Text::from(words::THE_CURVES_ARE_NOT_OPEN))?;
        let truth = d
            .editor
            .as_ref()
            .and_then(|e| e.space.as_ref())
            .map(|sp| sp.truth.clone())
            .ok_or(cad_words::Text::from(words::THE_CURVES_ARE_NOT_OPEN))?;
        let (choice, plane) = (d.transform_choice, d.construction_axes());
        let moving = CurvesMove::begin(How::Move, false, &truth, &picked, choice, plane)?;
        let copying = CurvesMove::begin(How::Move, true, &truth, &picked, choice, plane)?;
        let bounds = space::bounds(
            &SketchModel::new(truth.clone()),
            &moving.whole,
            &moving.points,
        )
        .map(|(lo, hi)| (DVec3::from_array(lo), DVec3::from_array(hi)));
        let (taken, kept) = std::mem::take(&mut d.selection.items)
            .into_iter()
            .partition(|i| i.object == curves);
        d.selection.items = kept;
        Ok(Some(Carried {
            taken,
            bounds,
            curves,
            before: truth,
            whole: moving.whole,
            points: moving.points,
            whole_copy: copying.whole,
            shown: None,
        }))
    }

    /// Move/Copy Bodies started by `start` on what is selected, the Curves'
    /// curves and points selected with the bodies carried with them; the
    /// selection as it was should it not start.
    pub(super) fn start_carrying(
        &mut self,
        start: impl FnOnce(&mut Self) -> Result<(), cad_words::Text>,
    ) -> Result<(), cad_words::Text> {
        let selection = self.active().map(|d| d.selection.items.clone());
        let carried = self.carry_from_selection()?;
        if let Err(e) = start(self) {
            if let (Some(d), Some(items)) = (self.active_mut(), selection) {
                d.selection.items = items;
            }
            return Err(e.into());
        }
        if let Some(d) = self.active_mut() {
            d.carried = carried;
        }
        Ok(())
    }
}
