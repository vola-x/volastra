//! Drawing sketches hosted by the part sketcher's editor: the
//! same [`Editor`], tools, snapping, inference, relations and Automode
//! Dimension as a part sketch, on a view's or a sheet's sketch. Modeless:
//! a tool works on the sketch of the view under
//! the pointer, or of the sheet, until a gesture starts; then it stays on
//! that one until the gesture ends. The view's projection is the underlay,
//! so drawing snaps to and relates to the model; a relation to a model
//! edge links it as an external, held by a drawing reference.
//!
//! GPUI-free, like `drawing_edit.rs`: the canvas and panels are views of
//! it.

use crate::app_state::SketchTool;
use crate::drawing_edit::{DrawingEditor, Request};
use crate::sketch_edit::{AfterApply, Editor, Mods};
use cad_drawing::geom::{P2, ViewXform};
use cad_drawing::model::{Anchor, AnchorAt, Drawing, SheetId};
use cad_drawing::sketches::{self, SketchOf};
use cad_protocol::methods::drawing::Curve2;
use cad_protocol::methods::feature::ElementRef;
use cad_protocol::sketch::{
    ConstraintId, GeoId, GeoRef, Geometry, GeometryItem, SketchOp, SketchState, UnderlayItem,
};
use cad_sketch::items::SketchItem;
use cad_words::ui::drawing_sketch as words;

/// The sketch being worked on and its editor.
pub struct HostedSketch {
    pub of: SketchOf,
    pub sheet: SheetId,
    /// Sketch coordinates to the sheet's millimetres.
    pub x: ViewXform,
    pub editor: Editor,
    /// The drawing as a drag of its geometry began: the drag is one undo
    /// step.
    pub drag_before: Option<Drawing>,
}

impl HostedSketch {
    /// A gesture is under way: the tool has points, a drag or a typed
    /// value is open, or the solver has not answered. Not the tool's
    /// preview: before the first click it is the snap at the pointer, and
    /// the sketch would never move on to the view under it.
    pub fn engaged(&self) -> bool {
        let e = &self.editor;
        // a tool whose gesture holds nothing of this sketch is not held by
        // it (Insert Sketch Entity)
        e.busy()
            || e.dragging()
            || e.typing()
            || e.tool.as_ref().is_some_and(|t| t.busy() && !t.may_move())
    }
}

/// A projected model curve as sketch geometry (lines, circles and arcs;
/// ellipses and splines are left out, as in parts).
pub fn geometry_of(c: &Curve2) -> Option<Geometry> {
    Some(match c {
        Curve2::Line { start, end } => Geometry::Line {
            start: *start,
            end: *end,
        },
        Curve2::Circle { center, radius } => Geometry::Circle {
            center: *center,
            radius: *radius,
        },
        Curve2::Arc {
            center,
            radius,
            start,
            end,
        } => Geometry::Arc {
            center: *center,
            radius: *radius,
            start_angle: *start,
            end_angle: *end,
        },
        _ => return None,
    })
}

/// Rewrites `pending_external(i)` references in later ops to the ids the
/// app gave the externals (`first + i` counted down from -3).
fn rewrite_externals(ops: &mut [SketchOp], ids: &[GeoId]) {
    let fix = |r: &mut GeoRef| {
        if let Some(id) = r.geo.as_pending_external().and_then(|i| ids.get(i)) {
            r.geo = *id;
        }
    };
    for op in ops {
        if let SketchOp::AddConstraint {
            first,
            second,
            third,
            ..
        } = op
        {
            fix(first);
            if let Some(s) = second {
                fix(s);
            }
            if let Some(t) = third {
                fix(t);
            }
        }
    }
}

impl DrawingEditor {
    /// Whose sketch a canvas point is on: the view under it (its padded
    /// box, as the view's hover), else the sheet under it or nearest it.
    pub fn sketch_target(&self, p: P2) -> Option<(SketchOf, SheetId, ViewXform)> {
        if let Some(v) = self.view_near_pub(p)
            && let Some(info) = self.layout().views.get(&v)
        {
            return Some((SketchOf::View(v), info.sheet, info.xform));
        }
        // off the paper: the nearest sheet's sketch, which does not print
        // there (sketching in the void)
        let s = self.sheet_near(p)?;
        Some((SketchOf::Sheet(s), s, sketches::SHEET_XFORM))
    }

    /// A canvas point in the hosted sketch's coordinates.
    pub fn to_sketch(&self, p: P2) -> Option<P2> {
        let h = self.sketch.as_ref()?;
        let local = self.to_local(h.sheet, p);
        Some(h.x.to_view(local))
    }

    /// A hosted sketch point on the canvas.
    pub fn sketch_to_canvas(&self, q: P2) -> Option<P2> {
        let h = self.sketch.as_ref()?;
        Some(self.to_canvas(h.sheet, h.x.to_sheet(q)))
    }

    /// Sketch units a logical pixel, for the editor's reach and snaps.
    fn sketch_px(&self, x: &ViewXform) -> f64 {
        1.0 / (self.camera.px_per_mm * x.scale).max(1e-9)
    }

    /// The model under a view's sketch: its projection's lines, circles,
    /// arcs and points, in the view frame.
    pub fn sketch_underlay(&self, of: SketchOf) -> Vec<UnderlayItem> {
        let SketchOf::View(v) = of else {
            return vec![];
        };
        let Some(view) = self.drawing.view(v) else {
            return vec![];
        };
        let Some(m) = self.models.get(&view.model) else {
            return vec![];
        };
        let Some((model, frame, section)) = self.view_projection_params(v) else {
            return vec![];
        };
        let Some(r) = self.cached(model, &frame, section.as_ref()) else {
            return vec![];
        };
        let source = |e: &cad_core::ids::ElementName| ElementRef {
            object: m.object.clone(),
            element: e.clone(),
        };
        let mut out = Vec::new();
        for c in r.curves.iter().filter(|c| c.visible) {
            let (Some(e), Some(g)) = (&c.source, geometry_of(&c.curve)) else {
                continue;
            };
            out.push(UnderlayItem {
                source: source(e),
                geometry: g,
                in_plane: true,
                crosses: false,
                space: None,
            });
        }
        for p in r.points.iter().filter(|p| p.visible) {
            out.push(UnderlayItem {
                source: source(&p.source),
                geometry: Geometry::Point { at: p.at },
                in_plane: true,
                crosses: false,
                space: None,
            });
        }
        out
    }

    /// Hosts `of`'s sketch (made empty if it has none), the tool waiting
    /// for a target started on it. Keeps the current one while a gesture
    /// is under way.
    pub fn host_sketch(&mut self, of: SketchOf, sheet: SheetId, x: ViewXform) {
        if let Some(h) = &mut self.sketch {
            if h.of == of {
                h.x = x;
                h.editor.px = 1.0 / (self.camera.px_per_mm * x.scale).max(1e-9);
                return;
            }
            if h.engaged() {
                return;
            }
        }
        // what the tool was given goes with it
        let given = self.sketch.as_ref().map(|h| h.editor.given());
        let state = self
            .drawing
            .sketch(of)
            .map(|s| s.state.clone())
            .unwrap_or_default();
        let mut editor = Editor::new(state);
        editor.units = self.drawing.units();
        editor.px = self.sketch_px(&x);
        editor.snaps = self.sketch_snaps;
        editor.look = self.sketch_look;
        editor.set_underlay(self.sketch_underlay(of));
        if let Some(kind) = self.sketch_tool {
            let _ = editor.start_tool(kind);
            editor.construction = self.sketch_construction;
            if let Some(given) = given {
                editor.take_given(given);
            }
        }
        if let Some(r) = self.sketch_relation {
            editor.relation(r);
        }
        self.sketch = Some(HostedSketch {
            of,
            sheet,
            x,
            editor,
            drag_before: None,
        });
    }

    /// A sketch is at work: a tool or a mode (a
    /// relation picking) runs in it, or it has a selection (the part
    /// sketcher's commands then apply to it: Delete, the relations,
    /// Toggle Construction). Its keys are the drawing's still, unless a
    /// tool runs ([`Self::sketch_keys`]).
    pub fn sketch_active(&self) -> bool {
        self.sketching()
            || self
                .sketch
                .as_ref()
                .is_some_and(|h| !h.editor.selection.is_empty() || h.engaged())
    }

    /// The keys are the part sketcher's (keymap context `sketch`): only
    /// while a sketch tool, the sketch's Automode Dimension or a relation
    /// picks. A selection keeps the drawing's, so S, P, M
    /// and Enter do what they do in a drawing with a line selected
    /// (drawing sketches are modeless).
    pub fn sketch_keys(&self) -> bool {
        self.sketching()
    }

    /// A step of the hosted sketch is still with the engine, or a drag or a
    /// typed value is under way: a file written now would miss it.
    pub fn sketch_unsettled(&self) -> bool {
        self.sketch.as_ref().is_some_and(|h| {
            let e = &h.editor;
            e.busy() || e.dragging() || e.typing()
        })
    }

    /// Readies the drawing to be saved: its sketches are
    /// modeless, so a selection never stops a save, and a
    /// running sketch tool, Automode Dimension or relation ends first, what
    /// a tool holds kept as OK keeps it. `false` while
    /// [`Self::sketch_unsettled`]: the save waits.
    pub fn ready_to_save(&mut self) -> bool {
        if self.sketching() {
            self.finish_sketch_tool();
            if let Some(h) = &mut self.sketch
                && !h.editor.typing()
            {
                h.editor.mode = crate::sketch_edit::EditMode::Select;
            }
        }
        !self.sketch_unsettled()
    }

    /// OK for a sketch tool (the tray's, ↵): what it holds is kept (a
    /// spline's points), then it ends.
    pub fn finish_sketch_tool(&mut self) {
        if let Some(h) = &mut self.sketch {
            h.editor.finish();
        }
        self.end_sketch_tool();
        self.flush_sketch_requests();
    }

    /// Another tool chosen while one is at work: the one at work is kept as OK keeps it, a sketch tool's
    /// curve drawn and a dimension's value typed too, and put down, so the
    /// other starts (`second_tool` refused it).
    pub fn make_way(&mut self) {
        if self.sketching() {
            if let Some(h) = &mut self.sketch {
                h.editor.leave_all();
            }
            self.end_sketch_tool();
            self.flush_sketch_requests();
        }
        // the drawing's own, as a right-click puts it down: a grab put
        // where it is, a reattach to the candidate lit
        if self.tool.is_some() {
            self.right_click();
        }
        self.tool = None;
        self.hover_pick = None;
    }

    /// The sketch whose geometry or dimension is under a canvas point: a
    /// dimension's value as the sheet picks it, else each sketch's own
    /// geometry, the hosted one first. Tested in the sketch, so a line off
    /// the paper picks, and over the view's lines.
    pub fn sketch_under(&self, p: P2) -> Option<(SketchOf, SheetId, ViewXform)> {
        let placed = |of: SketchOf| self.sketch_placed(of);
        if let Some((of, _)) = self.sketch_dim_under(p) {
            return placed(of);
        }
        let hosted = self.sketch.as_ref().map(|h| h.of);
        let all = self
            .drawing
            .views
            .iter()
            .filter(|v| v.sketch.as_ref().is_some_and(|k| !k.is_empty()))
            .map(|v| SketchOf::View(v.id))
            .chain(
                self.drawing
                    .sheets
                    .iter()
                    .filter(|s| s.sketch.as_ref().is_some_and(|k| !k.is_empty()))
                    .map(|s| SketchOf::Sheet(s.id)),
            );
        hosted.into_iter().chain(all).find_map(|of| {
            let (of, sheet, x) = placed(of)?;
            let sk = self.drawing.sketch(of)?;
            let q = x.to_view(self.to_local(sheet, p));
            let model = cad_sketch::model::SketchModel::new(sk.state.clone());
            let tol = crate::sketch_edit::PICK_PX * self.sketch_px(&x);
            cad_sketch::items::hit(&model, q, tol).map(|_| (of, sheet, x))
        })
    }

    /// Where a sketch is: its sheet and its frame on it.
    fn sketch_placed(&self, of: SketchOf) -> Option<(SketchOf, SheetId, ViewXform)> {
        match of {
            SketchOf::View(v) => {
                let info = self.layout().views.get(&v)?;
                Some((of, info.sheet, info.xform))
            }
            SketchOf::Sheet(s) => Some((of, s, sketches::SHEET_XFORM)),
        }
    }

    /// The sketch dimension drawn under a canvas point, on the paper or
    /// off it (a sheet's sketch reaches past its edge). Picked on what
    /// the drawing draws, in its dimension style, not where the part
    /// sketcher would put the value.
    pub fn sketch_dim_under(&self, p: P2) -> Option<(SketchOf, ConstraintId)> {
        use cad_drawing::display::Owner;
        let tol = crate::drawing_edit::PICK_PX / self.camera.px_per_mm.max(1e-9);
        self.drawing.sheets.iter().find_map(|s| {
            let local = self.to_local(s.id, p);
            match cad_drawing::pick::hit(self.layout(), s.id, local, tol) {
                Some(Owner::SketchDim(of, id)) => Some((of, ConstraintId(id))),
                _ => None,
            }
        })
    }

    /// What of the hosted sketch is under a canvas point: a dimension as
    /// the drawing draws it, else the editor's own hit (lines, points).
    fn sketch_item_at(&self, p: P2) -> Option<SketchItem> {
        let h = self.sketch.as_ref()?;
        if let Some((of, id)) = self.sketch_dim_under(p) {
            return (of == h.of).then_some(SketchItem::Constraint { id });
        }
        let q = self.to_sketch(p)?;
        h.editor
            .hit(q)
            .filter(|i| !matches!(i, SketchItem::Constraint { .. }))
    }

    /// The editor's hover, with dimensions taken where the drawing draws
    /// them.
    fn fix_sketch_hover(&mut self, p: P2) {
        let item = self.sketch_item_at(p);
        if let Some(h) = &mut self.sketch {
            h.editor.hover = item;
        }
    }

    /// A press with no tool: on sketch geometry, its sketch is hosted and
    /// the press is the editor's (a click selects, a drag moves).
    pub fn sketch_press_at(&mut self, p: P2) -> bool {
        let Some((of, sheet, x)) = self.sketch_under(p) else {
            return false;
        };
        self.host_sketch(of, sheet, x);
        let Some(q) = self.to_sketch(p) else {
            return false;
        };
        let Some(item) = self.sketch_item_at(p) else {
            return false;
        };
        self.sketch_press = Some((item, q, false));
        true
    }

    /// The pointer moved with a sketch press held: past a few pixels the
    /// editor's drag begins; a hosted sketch hovers as in a part.
    pub fn sketch_press_move(&mut self, p: P2) -> bool {
        let Some(q) = self.to_sketch(p) else {
            return false;
        };
        let mods = self.sketch_mods();
        if let Some((item, start, began)) = self.sketch_press {
            let px = self.sketch.as_ref().map_or(1.0, |h| h.editor.px);
            // read-only (the PDM): sketch geometry selects, never moves
            if !began && !self.read_only && cad_drawing::geom::dist(q, start) > 3.0 * px {
                if let Some(h) = &mut self.sketch {
                    h.editor.begin_drag(item, start);
                }
                self.sketch_press = Some((item, start, true));
            }
            if let Some(h) = &mut self.sketch {
                h.editor.pointer_move(q, mods);
            }
            self.follow_dim_drag();
            self.flush_sketch_requests();
            self.cursor = Some(p);
            return true;
        }
        // hovering a hosted sketch with a selection: the part sketcher's
        // hover, so a press takes what is lit
        if let Some(h) = self
            .sketch
            .as_mut()
            .filter(|h| !h.editor.selection.is_empty())
        {
            h.editor.pointer_move(q, mods);
            self.fix_sketch_hover(p);
        }
        false
    }

    /// A dimension's value being dragged: the drawing draws it where it
    /// is now, in its own style (the part sketcher's overlay is not drawn
    /// on paper). Undone in one step when it is let go.
    fn follow_dim_drag(&mut self) {
        let Some(h) = &mut self.sketch else { return };
        let Some((id, label)) = h.editor.dim_dragged() else {
            return;
        };
        let of = h.of;
        if h.drag_before.is_none() {
            h.drag_before = Some(self.drawing.clone());
        }
        if let Some(sk) = self.drawing.sketch_mut(of)
            && let Some(c) = sk.state.constraints.iter_mut().find(|c| c.id == id)
        {
            c.label = Some(label);
        }
        self.relayout();
    }

    /// The pointer moved with no tool and no sketch at work: the sketch
    /// line under it lights as in a part, so a click is seen to take it. Whether that changed what shows.
    pub fn sketch_hover(&mut self, p: P2) -> bool {
        if self.sketch_active() {
            return false;
        }
        let Some((of, sheet, x)) = self.sketch_under(p) else {
            return self
                .sketch
                .as_mut()
                .and_then(|h| h.editor.hover.take())
                .is_some();
        };
        self.host_sketch(of, sheet, x);
        let mods = self.sketch_mods();
        let Some(q) = self.to_sketch(p) else {
            return false;
        };
        let Some(h) = &mut self.sketch else {
            return false;
        };
        let before = h.editor.hover;
        h.editor.pointer_move(q, mods);
        self.fix_sketch_hover(p);
        self.sketch
            .as_ref()
            .is_some_and(|h| h.editor.hover != before)
    }

    /// The press ends: a drag ends; a click selects (`sketch_click_select`).
    pub fn sketch_release(&mut self) -> bool {
        let Some((item, _, began)) = self.sketch_press else {
            return false;
        };
        if began {
            self.sketch_press = None;
            if let Some(h) = &mut self.sketch {
                h.editor.end_drag();
            }
            self.flush_sketch_requests();
            if let SketchItem::Constraint { .. } = item {
                self.dim_drag_done();
            }
        }
        true
    }

    /// A dimension's value was let go: the drawing already shows it there
    /// (`follow_dim_drag`), so the move is one undo step from where it
    /// began, and the engine's answer only confirms it.
    fn dim_drag_done(&mut self) {
        let Some(h) = &mut self.sketch else { return };
        let of = h.of;
        let Some(before) = h.drag_before.take() else {
            return;
        };
        if before == self.drawing {
            return;
        }
        self.push_undo(words::MOVE_DIMENSION.text(), before);
        if let Some(Request::SketchSolve { then, .. }) = self
            .requests
            .iter_mut()
            .rev()
            .find(|r| matches!(r, Request::SketchSolve { of: o, drag: None, .. } if *o == of))
        {
            *then = AfterApply::Amend;
        }
    }

    /// A click with no tool: on sketch geometry the editor selects it (the
    /// drawing's selection clears); elsewhere a sketch's selection clears.
    pub fn sketch_click_select(&mut self, p: P2) -> bool {
        if let Some((_, q, false)) = self.sketch_press.take() {
            let mods = self.sketch_mods();
            self.selection.clear();
            if let Some(h) = &mut self.sketch {
                h.editor.click(q, mods);
            }
            self.flush_sketch_requests();
            return true;
        }
        if let Some(h) = &mut self.sketch {
            h.editor.select(vec![], false);
        }
        let _ = p;
        false
    }

    /// A sketch tool (Line, Circle, ...): modeless, it draws into the view
    /// under the pointer or the sheet.
    pub fn start_sketch_tool(&mut self, kind: SketchTool) -> Result<(), cad_words::Text> {
        self.tool = None;
        self.selection.clear();
        self.sketch_tool = Some(kind);
        if let Some(h) = &mut self.sketch {
            h.editor.start_tool(kind)?;
        } else if let Some(p) = self.cursor
            && let Some((of, sheet, x)) = self.sketch_target(p)
        {
            self.host_sketch(of, sheet, x);
        }
        Ok(())
    }

    /// A relation chosen with nothing at work: it picks in
    /// the sketch under the pointer, which it follows until the first
    /// pick, as a sketch tool does. With a sketch at work, it goes to it.
    pub fn start_sketch_relation(&mut self, r: cad_sketch::relations::Relation) {
        self.tool = None;
        self.selection.clear();
        self.sketch_tool = None;
        self.sketch_relation = Some(r);
        if let Some(h) = &mut self.sketch {
            h.editor.end_tool();
            h.editor.relation(r);
        } else if let Some(p) = self.cursor
            && let Some((of, sheet, x)) = self.sketch_target(p)
        {
            self.host_sketch(of, sheet, x);
        }
    }

    /// The relation picking has nothing picked yet: it may move to another
    /// sketch.
    fn relation_waiting(&self) -> bool {
        self.sketch_relation.is_some()
            && self.sketch.as_ref().is_none_or(|h| {
                matches!(&h.editor.mode, crate::sketch_edit::EditMode::Relation { picked, .. } if picked.is_empty())
            })
    }

    /// The relation chosen with nothing selected is done once its picks
    /// applied it (the editor back to selecting).
    fn settle_relation(&mut self) {
        if self.sketch_relation.is_some()
            && self
                .sketch
                .as_ref()
                .is_some_and(|h| matches!(h.editor.mode, crate::sketch_edit::EditMode::Select))
        {
            self.sketch_relation = None;
        }
    }

    /// The sketch tool ends (Esc with nothing left to back out of).
    pub fn end_sketch_tool(&mut self) {
        self.sketch_relation = None;
        self.sketch_tool = None;
        if let Some(h) = &mut self.sketch {
            h.editor.end_tool();
        }
    }

    /// The pointer moved over the canvas while a sketch tool runs or a
    /// sketch is hosted: retarget between gestures, then the editor.
    pub fn sketch_pointer_move(&mut self, p: P2, mods: Mods) -> bool {
        if (self.sketch_tool.is_some() || self.relation_waiting())
            && !self.sketch.as_ref().is_some_and(HostedSketch::engaged)
            && let Some((of, sheet, x)) = self.sketch_target(p)
        {
            self.host_sketch(of, sheet, x);
        }
        let Some(q) = self.to_sketch(p) else {
            return false;
        };
        let Some(h) = &mut self.sketch else {
            return false;
        };
        h.editor.pointer_move(q, mods);
        self.flush_sketch_requests();
        true
    }

    /// The pointer moved with the button held while a tool runs: a
    /// stroking tool's gesture (Power Trim), a move to the others.
    pub fn sketch_pointer_drag(&mut self, p: P2) -> bool {
        let mods = self.sketch_mods();
        let Some(q) = self.to_sketch(p) else {
            return false;
        };
        let Some(h) = &mut self.sketch else {
            return false;
        };
        h.editor.pointer_drag(q, mods);
        self.flush_sketch_requests();
        true
    }

    /// A dragged press let go while a tool runs: a stroke's end.
    pub fn sketch_stroke_end(&mut self, p: P2) -> bool {
        let mods = self.sketch_mods();
        let Some(q) = self.to_sketch(p) else {
            return false;
        };
        let Some(h) = &mut self.sketch else {
            return false;
        };
        let done = h.editor.stroke_end(q, mods);
        self.flush_sketch_requests();
        done
    }

    pub fn sketch_click(&mut self, p: P2, mods: Mods) -> bool {
        let Some(q) = self.to_sketch(p) else {
            return false;
        };
        let Some(h) = &mut self.sketch else {
            return false;
        };
        h.editor.click(q, mods);
        self.flush_sketch_requests();
        true
    }

    /// The editor's requests become the drawing's: each a detached solve
    /// of the hosted sketch's state (`sketch.solve_state`). Links to the
    /// model become externals here, each held by a drawing reference.
    pub fn flush_sketch_requests(&mut self) {
        // whatever the editor did, a click, Enter, a command: the relation
        // chosen with nothing selected is done once it is back to selecting
        self.settle_relation();
        let Some(h) = &mut self.sketch else { return };
        let of = h.of;
        let reqs = h.editor.take_requests();
        let msgs = h.editor.take_messages();
        for (m, e) in msgs {
            self.messages.push((m, e));
        }
        if let Some(said) = h.editor.take_detail() {
            self.detail = Some(said);
        }
        for r in reqs {
            let Some(h) = &mut self.sketch else { return };
            let mut state = h.editor.model.state.clone();
            match r {
                crate::sketch_edit::Request::Apply { name, ops, then } => {
                    let mut kept = Vec::with_capacity(ops.len());
                    let mut new_externals = Vec::new();
                    let mut ids = Vec::new();
                    for op in ops {
                        match op {
                            SketchOp::AddExternal { element, .. } => {
                                let found = h
                                    .editor
                                    .model
                                    .underlay()
                                    .iter()
                                    .find(|u| u.source.element == element)
                                    .map(|u| u.geometry.clone());
                                let Some(g) = found else {
                                    continue;
                                };
                                let id = GeoId(-3 - state.external.len() as i32);
                                state.external.push(GeometryItem {
                                    id,
                                    geometry: g.clone(),
                                    construction: false,
                                });
                                new_externals.push(Anchor {
                                    reference: String::new(),
                                    element,
                                    at: AnchorAt::Whole,
                                    last: None,
                                    component: None,
                                    hole: None,
                                });
                                ids.push(id);
                            }
                            SketchOp::DeleteExternal { .. } => {}
                            other => kept.push(other),
                        }
                    }
                    rewrite_externals(&mut kept, &ids);
                    self.requests.push(Request::SketchSolve {
                        of,
                        name,
                        state,
                        ops: kept,
                        drag: None,
                        then,
                        new_externals,
                    });
                }
                // a drawing's sketch saves no template
                // a drawing's sketch is offered nothing by other parts
                crate::sketch_edit::Request::BringIn { .. } => {}
                crate::sketch_edit::Request::SaveTemplate { .. } => {
                    h.editor
                        .say(words::SAVE_A_SKETCH_ENTITY_TEMPLATE_FROM, true);
                }
                crate::sketch_edit::Request::Move {
                    geo,
                    pos,
                    to,
                    phase,
                    along,
                    ..
                } => {
                    if phase == cad_protocol::methods::sketch::DragPhase::Begin
                        && let Some(h) = &mut self.sketch
                    {
                        h.drag_before = Some(self.drawing.clone());
                    }
                    self.requests.push(Request::SketchSolve {
                        of,
                        name: words::DRAG.into(),
                        state,
                        ops: Vec::new(),
                        drag: Some(cad_protocol::methods::sketch::SolveDrag {
                            geo,
                            pos,
                            to,
                            phase,
                            along,
                        }),
                        then: AfterApply::Amend,
                        new_externals: Vec::new(),
                    });
                }
            }
        }
    }

    /// The engine solved a hosted sketch's request: the editor takes the
    /// state, and the drawing keeps it, one undo step a gesture (a drag's
    /// when it ends; an amendment joins the step before).
    #[allow(clippy::too_many_arguments)]
    pub fn on_sketch_solved(
        &mut self,
        of: SketchOf,
        name: cad_words::StepName,
        state: SketchState,
        new_geometry: Vec<GeoId>,
        new_constraints: Vec<cad_protocol::sketch::ConstraintId>,
        then: AfterApply,
        new_externals: Vec<Anchor>,
        drag: Option<cad_protocol::methods::sketch::DragPhase>,
    ) {
        use cad_protocol::methods::sketch::DragPhase;
        if let Some(h) = self.sketch.as_mut().filter(|h| h.of == of) {
            match drag {
                Some(_) => h.editor.moved(state.clone()),
                None => {
                    h.editor
                        .applied(state.clone(), &new_geometry, &new_constraints, then.clone())
                }
            }
        }
        let had = self
            .drawing
            .sketch(of)
            .map(|s| s.externals.len())
            .unwrap_or(0);
        let write = |d: &mut Drawing| {
            if let Some(sk) = d.sketch_mut(of) {
                sk.set_state(state.clone());
                sk.externals.extend(new_externals.iter().cloned());
            }
        };
        match (drag, &then) {
            // a drag: the drawing follows; one step when it ends
            (Some(phase), _) => {
                write(&mut self.drawing);
                if matches!(phase, DragPhase::End | DragPhase::Cancel)
                    && let Some(before) = self.sketch.as_mut().and_then(|h| h.drag_before.take())
                    && before != self.drawing
                {
                    self.push_undo(words::DRAG_SKETCH.text(), before);
                }
                self.relayout();
            }
            (None, AfterApply::Amend | AfterApply::Restore) => {
                write(&mut self.drawing);
                self.relayout();
            }
            (None, _) => self.change(&cad_words::shown_step(name.as_str()), write),
        }
        if !new_externals.is_empty() {
            self.queue_sketch_refs(of, had);
        }
        self.flush_sketch_requests();
    }

    /// The engine refused a hosted sketch's request. A failed drag step is
    /// the editor's `move_failed` (the drag carries on from the next
    /// step), not a failed change. `detail` is the engine's own words,
    /// behind the status bar's Details as the part sketcher's.
    pub fn on_sketch_failed(
        &mut self,
        of: SketchOf,
        name: &cad_words::StepName,
        message: &cad_words::Text,
        detail: Option<&str>,
        then: AfterApply,
        drag: Option<cad_protocol::methods::sketch::DragPhase>,
    ) {
        use cad_protocol::methods::sketch::DragPhase;
        if let Some(h) = self.sketch.as_mut().filter(|h| h.of == of) {
            match drag {
                Some(_) => h.editor.move_failed(message),
                None => h.editor.apply_failed(name, message, detail, then),
            }
        }
        // the steps that did solve are still one undo step
        if matches!(drag, Some(DragPhase::End | DragPhase::Cancel))
            && let Some(before) = self.sketch.as_mut().and_then(|h| h.drag_before.take())
            && before != self.drawing
        {
            self.push_undo(words::DRAG_SKETCH.text(), before);
        }
        self.flush_sketch_requests();
    }

    /// The drawing's undo moved: a hosted sketch takes the drawing's state
    /// back (its own history is the drawing's).
    pub fn sketch_after_history(&mut self) {
        let Some(h) = &mut self.sketch else { return };
        let state = self
            .drawing
            .sketch(h.of)
            .map(|s| s.state.clone())
            .unwrap_or_default();
        h.editor.set_state(state);
        h.editor.history = Default::default();
    }

    /// The engine made references for a sketch's externals: kept wherever
    /// that sketch is, in the history too.
    pub fn on_sketch_refs_added(&mut self, of: SketchOf, indices: Vec<usize>, refs: Vec<String>) {
        let set = |d: &mut Drawing| {
            if d.sketch(of).is_none() {
                return;
            }
            if let Some(sk) = d.sketch_mut(of) {
                for (i, r) in indices.iter().zip(&refs) {
                    if let Some(x) = sk.externals.get_mut(*i)
                        && x.reference.is_empty()
                    {
                        x.reference = r.clone();
                    }
                }
            }
        };
        set(&mut self.drawing);
        for (_, d) in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            set(d);
        }
        // what a save or a close prunes if unused
        let model = match of {
            SketchOf::View(v) => std::iter::once(&self.drawing)
                .chain(self.undo.iter().map(|u| &u.1))
                .find_map(|d| d.view(v).map(|v| v.model)),
            SketchOf::Sheet(_) => None,
        };
        self.note_made_refs(model, &refs);
        self.resolve_all();
    }

    /// The model moved: each view sketch's externals take their edges'
    /// new places (as the view sees them), and a sketch that changed is
    /// solved again so what is related to the model follows it. Lost ones
    /// keep their last place.
    pub fn refresh_sketch_externals(&mut self) {
        use cad_drawing::layout::{Seen, seen};
        let mut solves = Vec::new();
        for i in 0..self.drawing.views.len() {
            let v = self.drawing.views[i].id;
            let frame = self.drawing.view_frame(v);
            let exploded = self.drawing.exploded_of(v).cloned();
            let Some(sk) = self.drawing.views[i].sketch.as_mut() else {
                continue;
            };
            let mut changed = false;
            for (k, a) in sk.externals.iter_mut().enumerate() {
                let Some(info) = self.refs.get(&a.reference) else {
                    continue;
                };
                if info.state != cad_protocol::methods::drawing::RefState::Ok {
                    continue;
                }
                let Some(g3) = &info.geometry else { continue };
                a.last = Some(g3.clone());
                // where the view draws it, exploded or not
                let by = match (&exploded, &a.component) {
                    (Some(x), Some(c)) => x.by(c, &a.element),
                    _ => [0.0; 3],
                };
                let drawn = cad_drawing::model::moved_geometry(g3.clone(), by);
                let Some((s2, _)) = seen(&frame, &drawn, a.at) else {
                    continue;
                };
                let Some(item) = sk.state.external.get_mut(k) else {
                    continue;
                };
                let now = match (s2, &item.geometry) {
                    (Seen::Line(p, q), _) => Geometry::Line { start: p, end: q },
                    (
                        Seen::Circle { center, radius },
                        Geometry::Arc {
                            start_angle,
                            end_angle,
                            ..
                        },
                    ) => Geometry::Arc {
                        center,
                        radius,
                        start_angle: *start_angle,
                        end_angle: *end_angle,
                    },
                    (Seen::Circle { center, radius }, _) => Geometry::Circle { center, radius },
                    (Seen::Point(p), _) => Geometry::Point { at: p },
                };
                if now != item.geometry {
                    item.geometry = now;
                    changed = true;
                }
            }
            if changed {
                solves.push((SketchOf::View(v), sk.state.clone()));
            }
        }
        for (of, state) in solves {
            if let Some(h) = self.sketch.as_mut().filter(|h| h.of == of) {
                h.editor.set_state(state.clone());
            }
            self.requests.push(Request::SketchSolve {
                of,
                name: words::FOLLOW_THE_MODEL.into(),
                state,
                ops: Vec::new(),
                drag: None,
                then: AfterApply::Amend,
                new_externals: Vec::new(),
            });
        }
    }

    /// Drawing references for a sketch's new externals, from index `from`.
    pub(crate) fn queue_sketch_refs(&mut self, of: SketchOf, from: usize) {
        let SketchOf::View(v) = of else { return };
        let Some(view) = self.drawing.view(v) else {
            return;
        };
        let Some(m) = self.models.get(&view.model) else {
            return;
        };
        let Some(sk) = view.sketch.as_ref() else {
            return;
        };
        let elements: Vec<(usize, cad_core::ids::ElementName)> = sk
            .externals
            .iter()
            .enumerate()
            .skip(from)
            .filter(|(_, a)| a.reference.is_empty())
            .map(|(i, a)| (i, a.element.clone()))
            .collect();
        if elements.is_empty() || m.missing {
            return;
        }
        self.requests.push(Request::AddSketchRefs {
            doc: m.doc,
            configuration: self.configuration_of(view.model),
            object: m.object.clone(),
            holder: self.drawing.key.clone(),
            of,
            elements,
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::LaunchOptions;
    use crate::app_state::AppState;
    use cad_drawing::sketches::SketchOf;
    use serde_json::Value;

    fn drawing() -> AppState {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        s.settle();
        s.settle();
        s
    }

    #[test]
    fn a_drawing_variable_is_made_in_its_tab_name_first() {
        // As a part's Variables tab
        use crate::drawing_edit::{Field, LeftTab};
        let mut s = drawing();
        s.run(
            "drawing.set",
            serde_json::json!({ "target": "settings", "prop": "add_variable", "value": null }),
        );
        let d = s.drawing().unwrap();
        assert_eq!(d.left_tab, LeftTab::Variables);
        assert_eq!(
            d.editing.as_ref().map(|f| f.target.clone()),
            Some(Field::VariableName(0)),
            "its name typed first"
        );
        assert_eq!(d.undo_label(), Some("New Variable"));
        let type_in = |s: &mut AppState, text: &str| {
            for c in text.chars() {
                s.text_input_chord(&c.to_string(), Some(c), &c.to_string());
            }
        };
        type_in(&mut s, "gap");
        s.text_input_chord("enter", None, "enter");
        s.run(
            "drawing.edit",
            serde_json::json!({ "field": "variable_value", "index": 0 }),
        );
        type_in(&mut s, "=2*3");
        s.text_input_chord("enter", None, "enter");
        let d = s.drawing().unwrap();
        assert_eq!(d.drawing.variables[0].name, "gap");
        assert_eq!(d.drawing.variables[0].value, "=2*3");
        let r = cad_drawing::layout::sheet_resolver(&d.drawing, &d.drawing.sheets[0], &d.system);
        assert_eq!(r.render("{{gap}}").text, "6");
    }

    #[test]
    fn drawing_items_have_right_click_menus() {
        // An outliner row or the canvas, as a part's
        use crate::drawing_edit::Sel;
        let mut s = drawing();
        let d = s.drawing().unwrap();
        let v = d.drawing.views[0].id;
        let sheet = d.drawing.sheets[0].id;
        // on the canvas: what is under the pointer, selected
        let grip = d.view_grip_box(v).expect("a grip").center();
        let at = s
            .drawing()
            .unwrap()
            .menu_target(grip)
            .expect("something there");
        assert_eq!(
            crate::drawing_state::sel_node(at),
            Some(crate::drawing_edit::Node::View(v)),
            "{at:?}"
        );
        // a line or point of it: the view's menu, the view selected
        s.open_drawing_menu(at, (10.0, 10.0));
        let menu = s.menu.as_ref().expect("a view's menu");
        let labels = crate::menus::labels(&menu.entries);
        for l in ["Open", "Move", "Rename", "Hide", "Lock", "Delete"] {
            assert!(labels.contains(&l.to_owned()), "{l} in {labels:?}");
        }
        assert_eq!(s.drawing().unwrap().selection, vec![Sel::View(v)]);
        // Hide runs on it
        s.menu = None;
        s.run("outline.hide", serde_json::json!({ "view": v.0 }));
        assert!(
            s.drawing()
                .unwrap()
                .drawing
                .is_hidden(crate::drawing_edit::Node::View(v))
        );
        // the only sheet's Delete is greyed
        s.open_drawing_menu(Sel::Sheet(sheet), (10.0, 10.0));
        let menu = s.menu.as_ref().expect("a sheet's menu");
        let delete = menu.entries.iter().find_map(|e| match e {
            crate::menus::MenuEntry::Item(i) if i.label == "Delete" => Some(i.enabled),
            _ => None,
        });
        assert_eq!(delete, Some(false));
        // a tool at work: a right-click is OK, no menu
        s.menu = None;
        s.run("annotate.smart_dimension", Value::Null);
        assert!(s.drawing().unwrap().menu_target(grip).is_none());
    }

    #[test]
    fn a_typed_sketch_dimension_confirms_on_a_click_outside_the_canvas() {
        // As a part sketch's does (commit_typing)
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        s.settle();
        s.settle();
        let d = s.drawing_mut().unwrap();
        let sheet = d.drawing.sheets[0].id;
        let o = d.drawing.sheet_origin(sheet);
        let w = d.drawing.sheets[0].size()[0];
        let at = |x: f64, y: f64| [o[0] + w + x, o[1] + y];
        let click = |s: &mut AppState, p: [f64; 2]| {
            let d = s.drawing_mut().unwrap();
            d.pointer_move(p);
            d.click(p, false, 1);
            s.flush_drawings();
            s.settle();
            s.settle();
        };
        s.run("drawing.line", Value::Null);
        click(&mut s, at(15.0, 100.0));
        click(&mut s, at(55.0, 100.0));
        s.run("drawing.cancel", Value::Null);
        s.run("annotate.smart_dimension", Value::Null);
        click(&mut s, at(35.0, 100.0));
        click(&mut s, at(35.0, 110.0));
        let typing = |s: &AppState| {
            s.drawing()
                .and_then(|d| d.sketch.as_ref())
                .is_some_and(|h| h.editor.dim_edit.is_some())
        };
        assert!(typing(&s), "the new dimension's value is open");
        for c in "25".chars() {
            s.text_input_chord(&c.to_string(), Some(c), &c.to_string());
        }
        assert!(s.commit_typing_at(1.0, 1.0));
        s.flush_drawings();
        s.settle();
        s.settle();
        assert!(!typing(&s));
        let d = s.drawing().unwrap();
        let sk = d.drawing.sketch(SketchOf::Sheet(sheet)).unwrap();
        let v = sk
            .state
            .constraints
            .iter()
            .find(|c| c.kind.is_dimensional())
            .and_then(|c| c.value)
            .expect("a dimension");
        assert!((v.abs() - 25.0).abs() < 1e-6, "{v}");
    }

    /// A drawing sketch's failed change says it in
    /// the app's words, the engine's behind the status bar's Details, as
    /// the part sketcher's.
    #[test]
    fn a_drawing_sketchs_failure_keeps_the_engines_words_behind_details() {
        use crate::drawing_state::DrawingReply;
        use crate::sketch_edit::AfterApply;
        let mut s = drawing();
        let d = s.drawing_mut().unwrap();
        let sheet = d.drawing.sheets[0].id;
        let o = d.drawing.sheet_origin(sheet);
        let w = d.drawing.sheets[0].size()[0];
        let at = |x: f64, y: f64| [o[0] + w + x, o[1] + y];
        let click = |s: &mut AppState, p: [f64; 2]| {
            let d = s.drawing_mut().unwrap();
            d.pointer_move(p);
            d.click(p, false, 1);
            s.flush_drawings();
            s.settle();
            s.settle();
        };
        s.run("drawing.line", Value::Null);
        click(&mut s, at(15.0, 100.0));
        click(&mut s, at(55.0, 100.0));
        s.run("drawing.cancel", Value::Null);
        let id = s.drawing().unwrap().id;
        s.apply_drawing(
            id,
            DrawingReply::SketchSolveFailed {
                of: SketchOf::Sheet(sheet),
                name: cad_words::StepName::plain("Horizontal"),
                message: cad_words::Text::verbatim("The relation does not fit what it relates"),
                detail: Some("what the engine said".into()),
                then: AfterApply::Relation,
                drag: None,
            },
        );
        s.flush_drawings();
        assert_eq!(
            s.status_text().as_ref().map(|(m, e)| (m.as_str(), *e)),
            Some((
                "Horizontal failed: The relation does not fit what it relates",
                true
            ))
        );
        assert_eq!(s.status_detail(), Some("what the engine said"));
    }
}
