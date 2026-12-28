//! The Curves edited in the model: in Freeform the part's curves are a 3D
//! sketch that is never opened or exited. The document holds the Curves'
//! session, the same `SketchSession` a 3D sketch open has, and their editor
//! in `OpenDocument::editor`, made by the same `OpenDocument::editor_for`;
//! the app's `Mode` stays `Model`. `OpenDocument::sketch_at_work` names the
//! session whose editor takes the pointer and the keys, the one open or the
//! Curves', so the sketch's own code serves both: the underlay snapped to,
//! sending what the editor queued (`flush_sketch`), the docks, hover, box
//! selection, the tools, relations and Automode Dimension, Esc.
//!
//! What Freeform switches is all here. Nothing exits: the tray is OK and
//! Cancel of what is armed. Every gesture is one step of the part's Undo
//! (`flush_sketch` opens a transaction with its first request and commits it
//! once it is done), aborted by Esc mid-drag; the sketch's own Undo is not
//! used. One selection: the document's is the truth and the editor's
//! follows it, a curve being `GeoN` of the Curves, a point `StartN` or
//! `EndN`. The view gives the Curves the pointer before the model only where
//! one of theirs is under it, or while something of theirs is armed. A
//! child module of `app_state`.

use super::*;
use cad_protocol::sketch::SketchOp;
use cad_protocol::sketch::{GeoId, GeoRef, PointPos};
use cad_sketch::items::SketchItem;
use cad_words::StepName;
use cad_words::ui::app_curves as words;

/// A curve or point of the Curves as the document's selection names it.
pub fn element_of(item: SketchItem) -> Option<ElementName> {
    match item {
        SketchItem::Edge { geo } if geo.0 >= 0 => Some(ElementName(format!("Geo{}", geo.0))),
        SketchItem::Point { geo, pos } if geo.0 >= 0 => GeoRef { geo, pos }.element(),
        // a relation, as its glyph's click selects it
        SketchItem::Constraint { id } => Some(ElementName(format!("{RELATION}{}", id.0))),
        _ => None,
    }
}

/// A relation of the Curves in the document's selection: its element's
/// prefix, the relation's number after it.
const RELATION: cad_words::Msg = words::RELATION;

/// [`element_of`]'s other way.
pub fn item_of(element: &ElementName) -> Option<SketchItem> {
    if let Some(n) = element.as_str().strip_prefix(RELATION.text()) {
        return Some(SketchItem::Constraint {
            id: cad_protocol::sketch::ConstraintId(n.parse().ok()?),
        });
    }
    if let Some(n) = element.as_str().strip_prefix("Geo") {
        return Some(SketchItem::Edge {
            geo: GeoId(n.parse().ok()?),
        });
    }
    let r = GeoRef::of_element(element)?;
    (r.pos != PointPos::None).then_some(SketchItem::Point {
        geo: r.geo,
        pos: r.pos,
    })
}

/// What a gesture is called in the part's Undo, from its first request.
/// Where curve `g` of the Curves went when they came anew (`old` to `new`,
/// where each is): where it was if it is still there, else where its shape
/// is now; one changed in place (moved) keeps its number; one gone, none.
/// A hidden curve and a grouped one follow it alike.
pub(crate) fn moved_curve(
    old: &[cad_protocol::sketch::SpaceShape],
    new: &[cad_protocol::sketch::SpaceShape],
    g: GeoId,
) -> Option<GeoId> {
    let shape = old.get(g.0 as usize)?;
    if new.get(g.0 as usize).is_some_and(|s| alike(s, shape)) {
        Some(g)
    } else if let Some(j) = new.iter().position(|s| alike(s, shape)) {
        Some(GeoId(j as i32))
    } else if old.len() == new.len() {
        Some(g)
    } else {
        None
    }
}

/// Whether two of the Curves' shapes are one curve where it was: the same
/// kind through the same points to a thousandth of a micron. Not equality:
/// the engine solves the Curves again as anything is added to them, and a
/// curve nobody touched comes back with its last digits moved (a whole
/// circle's seam where it likes), which left a grouped circle out of its
/// group when a Duplicate added its copy.
pub(crate) fn alike(
    a: &cad_protocol::sketch::SpaceShape,
    b: &cad_protocol::sketch::SpaceShape,
) -> bool {
    use cad_protocol::sketch::SpaceShape as S;
    const TOL: f64 = 1e-6;
    let near = |p: &[f64; 3], q: &[f64; 3]| (0..3).all(|k| (p[k] - q[k]).abs() < TOL);
    let radius = |s: &[f64; 3], c: &[f64; 3]| {
        ((s[0] - c[0]).powi(2) + (s[1] - c[1]).powi(2) + (s[2] - c[2]).powi(2)).sqrt()
    };
    match (a, b) {
        (
            S::WholeCircle {
                start: s1,
                center: c1,
                normal: n1,
            },
            S::WholeCircle {
                start: s2,
                center: c2,
                normal: n2,
            },
        ) => near(c1, c2) && near(n1, n2) && (radius(s1, c1) - radius(s2, c2)).abs() < TOL,
        (
            S::Circle {
                center: c1,
                radius: r1,
            },
            S::Circle {
                center: c2,
                radius: r2,
            },
        ) => near(c1, c2) && (r1 - r2).abs() < TOL,
        _ => {
            let (p, q) = (a.points(), b.points());
            std::mem::discriminant(a) == std::mem::discriminant(b)
                && p.len() == q.len()
                && p.iter().zip(&q).all(|(p, q)| near(p, q))
        }
    }
}

pub(super) fn gesture_name(r: &Request) -> StepName {
    match r {
        Request::Move { pos, along, .. } => match (pos, along.is_empty()) {
            (PointPos::None, true) => words::MOVE_CURVE.into(),
            (PointPos::None, false) => words::MOVE_CURVES.into(),
            (_, true) => words::MOVE_POINT.into(),
            (_, false) => words::MOVE_POINTS.into(),
        },
        Request::Apply { name, ops, .. } => {
            let deletes = ops
                .iter()
                .filter(|o| matches!(o, SketchOp::DeleteGeometry { .. }))
                .count();
            match deletes {
                0 => name.clone(),
                n => words::delete_curves(&n).into(),
            }
        }
        Request::BringIn { name, .. } => name.clone(),
        Request::SaveTemplate { .. } => words::SAVE_AS_SKETCH_ENTITY_TEMPLATE.into(),
    }
}

impl OpenDocument {
    /// The Curves' curves hidden one by one (`part_state::curve_key`).
    pub fn hidden_curves(&self) -> Vec<GeoId> {
        let Some(curves) = self.free_curves() else {
            return vec![];
        };
        let prefix = format!("curve:{curves}:Geo");
        self.hidden
            .iter()
            .filter_map(|k| k.as_str().strip_prefix(prefix.as_str())?.parse().ok())
            .map(GeoId)
            .collect()
    }

    /// What hides with them in `state`, the Curves: each curve hidden and all
    /// that is part of it, its control points and its control polygon, as its one row stands for them.
    pub fn hidden_whole(&self, state: &SketchState) -> std::collections::HashSet<GeoId> {
        cad_sketch::control_points::whole(state, &self.hidden_curves())
    }

    /// The Curves' curves joined with `geo` (it among them), none where it is
    /// joined to nothing.
    pub fn curves_joined_with(&self, geo: GeoId) -> Vec<GeoId> {
        self.free_curves()
            .and_then(|c| self.sketches.get(c))
            .and_then(|(s, _)| s.space.as_deref())
            .map(|sp| sp.joined_with(geo))
            .unwrap_or_default()
    }

    /// Whether the Curves' curve `geo` is joined to others.
    pub fn curve_joined(&self, geo: GeoId) -> bool {
        !self.curves_joined_with(geo).is_empty()
    }

    /// The Curves' curve an element of `object` names, where it is one of
    /// the Curves'.
    fn curves_geo(&self, object: &ObjectName, element: &ElementName) -> Option<GeoId> {
        if self.free_curves() != Some(object) {
            return None;
        }
        let n = element.as_str().strip_prefix("Geo")?.parse().ok()?;
        Some(GeoId(n))
    }

    /// What a curve of the Curves joined to others stands as, one curve,
    /// wherever it is taken whole: the first of them, so
    /// a box holds the set once whichever was clicked, selected first or
    /// held, the engine reading all of them from it, and their row in the
    /// Features panel is that one; anything else as it is.
    pub fn joined_as_one(&self, object: &ObjectName, element: &ElementName) -> ElementName {
        self.curves_geo(object, element)
            .and_then(|geo| self.curves_joined_with(geo).into_iter().min_by_key(|g| g.0))
            .map_or_else(|| element.clone(), |g| ElementName(format!("Geo{}", g.0)))
    }

    /// The elements [`OpenDocument::joined_as_one`] stands for: every curve
    /// of the set, to light and to hide; anything else itself.
    pub fn joined_elements(&self, object: &ObjectName, element: &ElementName) -> Vec<ElementName> {
        match self
            .curves_geo(object, element)
            .map(|g| self.curves_joined_with(g))
        {
            Some(all) if !all.is_empty() => all
                .into_iter()
                .map(|g| ElementName(format!("Geo{}", g.0)))
                .collect(),
            _ => vec![element.clone()],
        }
    }

    /// Whether a curve of the Curves joined to others is one straight line,
    /// all of them lines on one line: what a box and a
    /// tool's method take it as. None where it is joined to nothing.
    pub fn joined_straight(&self, object: &ObjectName, element: &ElementName) -> Option<bool> {
        let geo = self.curves_geo(object, element)?;
        let all = self.curves_joined_with(geo);
        if all.len() < 2 {
            return None;
        }
        let (s, _) = self.sketches.get(object)?;
        let space = s.space.as_deref()?;
        let mut ends = vec![];
        for g in &all {
            let i = s.geometry.iter().position(|x| x.id == *g)?;
            match space.geometry.get(i)? {
                cad_protocol::sketch::SpaceShape::Line { start, end } => {
                    ends.push(DVec3::from(*start));
                    ends.push(DVec3::from(*end));
                }
                _ => return Some(false),
            }
        }
        let (a, b) = (ends[0], ends[1]);
        let Some(way) = (b - a).try_normalize() else {
            return Some(false);
        };
        Some(ends.iter().all(|p| {
            let d = *p - a;
            (d - way * d.dot(way)).length() < 1e-6
        }))
    }

    /// Whether `a` and `b` of `object` are one curve: the same, or curves of
    /// the Curves joined together.
    pub fn same_curve(&self, object: &ObjectName, a: &ElementName, b: &ElementName) -> bool {
        a == b || self.joined_as_one(object, a) == self.joined_as_one(object, b)
    }

    /// Whether the Curves' curve `geo` is hidden.
    pub fn curve_hidden(&self, geo: GeoId) -> bool {
        self.free_curves()
            .is_some_and(|c| self.hidden.contains(&crate::part_state::curve_key(c, geo)))
    }

    /// The Curves' curves of the selection: a curve, or anything of one (an
    /// end, a control point, a line of its control polygon), each once, as
    /// their rows stand for them (a polygon's line was a curve
    /// of its own to Hide).
    pub fn selected_curves(&self) -> Vec<GeoId> {
        if !self.is_free() {
            return vec![];
        }
        let mut picked = self.curves_selected();
        // a control point or a centre has no name in the document's
        // selection: the editor alone has it selected
        if let Some(e) = self.editor.as_ref().filter(|_| self.curves_live()) {
            picked.extend(e.selection.iter().filter(|i| element_of(**i).is_none()));
        }
        if picked.is_empty() {
            return vec![];
        }
        let owners = self
            .editor
            .as_ref()
            .map(|e| cad_sketch::control_points::owners(&e.model.state))
            .unwrap_or_default();
        let mut out: Vec<GeoId> = vec![];
        for geo in picked.iter().filter_map(SketchItem::geo) {
            let geo = owners.get(&geo).copied().unwrap_or(geo);
            if geo.0 >= 0 && !out.contains(&geo) {
                out.push(geo);
            }
        }
        out
    }

    /// Hides or shows curves of the Curves, each by itself, a curve joined
    /// to others with them, one curve; what hides is not
    /// left selected.
    pub fn set_curves_visible(&mut self, geos: &[GeoId], show: bool) {
        let Some(curves) = self.free_curves().cloned() else {
            return;
        };
        let mut all: Vec<GeoId> = vec![];
        for g in geos {
            let joined = self.curves_joined_with(*g);
            for j in if joined.is_empty() { vec![*g] } else { joined } {
                if !all.contains(&j) {
                    all.push(j);
                }
            }
        }
        let geos = all.as_slice();
        for g in geos {
            let key = crate::part_state::curve_key(&curves, *g);
            if show {
                self.hidden.remove(&key);
            } else {
                self.hidden.insert(key);
            }
        }
        // what is hidden stays selected, so H shows it again
        self.sync_hidden_curves();
    }

    /// The Curves' editor told which curves hide, when that changed (a
    /// Hide, its Undo, Show All, a file opened).
    pub(crate) fn sync_hidden_curves(&mut self) {
        if self.free_curves().is_none() {
            return;
        }
        let hidden = self.hidden_curves();
        if let Some(e) = self.editor.as_mut()
            && e.model.hidden_curves() != hidden.as_slice()
        {
            e.model.set_hidden(hidden);
        }
    }

    /// The Curves came anew (`old` to `new`, where each is): a curve hidden
    /// stays hidden where its id moved (a delete before it, its Undo), found
    /// again by its shape; one changed in place (moved) keeps its id; one
    /// gone shows nothing.
    fn remap_hidden_curves(
        &mut self,
        old: &[cad_protocol::sketch::SpaceShape],
        new: &[cad_protocol::sketch::SpaceShape],
    ) {
        let hidden = self.hidden_curves();
        let Some(curves) = self.free_curves().cloned() else {
            return;
        };
        if hidden.is_empty() || old == new {
            return;
        }
        for g in &hidden {
            self.hidden
                .remove(&crate::part_state::curve_key(&curves, *g));
        }
        for g in hidden {
            if let Some(to) = moved_curve(old, new, g) {
                self.hidden
                    .insert(crate::part_state::curve_key(&curves, to));
            }
        }
    }

    /// Whether the Curves take the pointer now: a part in Freeform, no tool
    /// running, their session and editor made, the Curves shown (hidden, H,
    /// they are as any sketch hidden).
    pub fn curves_live(&self) -> bool {
        self.is_free()
            && matches!(self.mode, Mode::Model)
            && self.feature_tool.is_none()
            && self.curves_session.is_some()
            && self.editor.as_ref().is_some_and(|e| e.space.is_some())
            && self.free_curves().is_some_and(|c| self.sketch_shown(c))
    }

    /// Whether the view shows the Curves' docks: a part in Freeform in the
    /// model with their editor, a tool running or not (there for good); what floats at the left of the view keeps clear of
    /// them.
    pub fn curves_docked(&self) -> bool {
        self.is_free() && matches!(self.mode, Mode::Model) && self.editor.is_some()
    }

    /// A tool's card floats over the view in Freeform: a feature tool, the
    /// Curves' Move, Rotate, Scale or Duplicate, or Fit Curve. The Curves'
    /// side docks and the selection pane step aside for it, so its card and
    /// its keys stand at the view's edges (they stood awkwardly spaced away
    /// from the docks).
    pub fn tool_card_up(&self) -> bool {
        self.feature_tool.is_some()
            || self.curves_move.is_some()
            || self.curves_fit.is_some()
            || self.ref_image_tool.is_some()
            || self.section_tool_open()
    }

    /// Whether the view shows the Curves' side docks, the drawing tools at
    /// the left and the relations at the right: docked, and no tool's card
    /// up (`tool_card_up`). The snaps and the verdict stay.
    pub fn curves_side_docks(&self) -> bool {
        self.curves_docked() && !self.tool_card_up()
    }

    /// The session whose editor takes the pointer and the keys: the sketch
    /// open's, or in Freeform the Curves' while they are live. What only an
    /// open sketch has (Exit, Discard, its Undo, what waits for it to
    /// close) asks [`Self::session`].
    pub fn sketch_at_work(&self) -> Option<&SketchSession> {
        self.session()
            .or_else(|| self.curves_session.as_ref().filter(|_| self.curves_live()))
    }

    /// Something of the Curves' editor is armed (a tool, Automode Dimension, a
    /// relation): the pointer goes to it as in an open sketch, the model
    /// taking no clicks until it is put down.
    pub fn curves_armed(&self) -> bool {
        self.curves_live() && self.editor.as_ref().is_some_and(Editor::armed)
    }

    /// Whether the Curves' editor answers `id` in Freeform: a relation,
    /// Automode Dimension, a tool's pane and its OK, a glyph's click, the chain; Esc
    /// (`selection.clear`) while something is armed, one layer at a time.
    /// The rest of `sketch_command` is an open sketch's alone (its Undo,
    /// Exit, Project).
    pub(crate) fn curves_take(&self, id: &str) -> bool {
        // nothing of the Curves acts on a fit shown
        self.curves_live()
            && self.curves_fit.is_none()
            && (id.starts_with("constraint.")
                || matches!(
                    id,
                    "sketch.select"
                        | "sketch.select_chain"
                        | "sketch.construction"
                        | "sketch.tool_option"
                        | "sketch.type_field"
                        | "sketch.tool_ok"
                        | "sketch.cancel"
                )
                || (id == "selection.clear" && self.curves_armed()))
    }

    /// The frame the sketch at work is edited in: the open sketch's, or the
    /// Curves' (the plane square to the view, turning with it).
    pub fn edit_frame(&self) -> Option<[DVec3; 4]> {
        self.sketch_at_work()
            .or_else(|| self.tweak_session())
            .map(|s| s.frame)
    }

    /// While a feature tool runs in Freeform the curves its boxes hold show
    /// their points, and a drag on one moves it inside the tool's step: once the tool has begun (its first build opened
    /// that step), the Curves shown, their session and editor made. Nothing
    /// else of the Curves takes the pointer meanwhile.
    pub fn curves_tweak(&self) -> bool {
        self.is_free()
            && matches!(self.mode, Mode::Model)
            && self
                .feature_tool
                .as_ref()
                .is_some_and(|t| t.contract.is_some() && t.begun())
            && self.curves_session.is_some()
            && self.editor.as_ref().is_some_and(|e| e.space.is_some())
            && self.free_curves().is_some_and(|c| self.sketch_shown(c))
    }

    /// The Curves' session while a tool takes their points
    /// ([`Self::curves_tweak`]).
    pub(crate) fn tweak_session(&self) -> Option<&SketchSession> {
        self.curves_session.as_ref().filter(|_| self.curves_tweak())
    }

    /// The Curves' curves the running tool holds in its boxes, with each
    /// one's control points: whose points show while it runs.
    pub fn held_curves(&self) -> Vec<GeoId> {
        let (Some(curves), Some(t), Some(e)) = (
            self.free_curves(),
            self.feature_tool.as_ref(),
            self.editor.as_ref(),
        ) else {
            return vec![];
        };
        let Some(on) = &t.contract else {
            return vec![];
        };
        let o = crate::tool_bind::options_of(t);
        let mut out: Vec<GeoId> = vec![];
        for (_, p, _) in on.lit_in(&o) {
            let r = crate::tool_bind::wire(&p.at);
            if &r.object == curves
                && let Some(SketchItem::Edge { geo }) = item_of(&r.element)
                && !out.contains(&geo)
            {
                out.push(geo);
            }
        }
        for (curve, poles) in e.model.control_points() {
            if out.contains(&curve) {
                out.extend(poles);
            }
        }
        out
    }

    /// The points a drag takes while a tool runs ([`Self::curves_tweak`]):
    /// the held curves' ends and control points, where the editor sees them.
    pub fn tweak_points(&self) -> Vec<(SketchItem, Point2)> {
        if !self.curves_tweak() {
            return vec![];
        }
        let held = self.held_curves();
        let Some(e) = self.editor.as_ref() else {
            return vec![];
        };
        cad_sketch::items::pickable_points(&e.model)
            .into_iter()
            .filter(|(geo, ..)| held.contains(geo))
            .map(|(geo, pos, p)| (SketchItem::Point { geo, pos }, p))
            .collect()
    }

    /// The Curves' items in the document's selection.
    pub(crate) fn curves_selected(&self) -> Vec<SketchItem> {
        let Some(curves) = self.free_curves() else {
            return vec![];
        };
        self.selection
            .items
            .iter()
            .filter(|i| &i.object == curves)
            .filter_map(|i| i.element.as_ref().and_then(item_of))
            .collect()
    }

    /// The editor's selection into the document's: the Curves' items there
    /// are the editor's, the rest as they were.
    pub(super) fn curves_selection_out(&mut self) {
        let Some(curves) = self.free_curves().cloned() else {
            return;
        };
        let Some(e) = self.editor.as_ref() else {
            return;
        };
        let picked: Vec<SelectionItem> = e
            .selection
            .iter()
            .filter_map(|i| element_of(*i))
            .map(|element| SelectionItem {
                object: curves.clone(),
                element: Some(element),
            })
            .collect();
        self.selection.items.retain(|i| i.object != curves);
        self.selection.items.extend(picked);
    }

    /// The document's selection into the editor's.
    fn curves_selection_in(&mut self) {
        let picked = self.curves_selected();
        if let Some(e) = self.editor.as_mut()
            && e.selection != picked
        {
            e.selection = picked;
        }
    }

    /// The Curves' state in the document differs from the editor's: what
    /// is in space, the truth of a 3D sketch.
    fn curves_moved_on(&self, curves: &ObjectName) -> bool {
        let Some((state, _)) = self.sketches.get(curves) else {
            return false;
        };
        let Some(sp) = self.editor.as_ref().and_then(|e| e.space.as_ref()) else {
            return true;
        };
        // the curves where they are, which are for construction, and how
        // many relations: what an undo, a fold or a tool changes (the
        // engine's and the view's ways of writing the same relation differ);
        // an undone Toggle Construction moves nothing
        let geometry = |s: &SketchState| s.space.as_ref().map(|sp| sp.geometry.clone());
        let construction = |s: &SketchState| {
            s.geometry
                .iter()
                .map(|g| (g.id, g.construction))
                .collect::<Vec<_>>()
        };
        // which are joined: a Join's Undo moves nothing either
        let joined = |s: &SketchState| s.space.as_ref().map(|sp| sp.joined.clone());
        geometry(&sp.truth) != geometry(state)
            || construction(&sp.truth) != construction(state)
            || joined(&sp.truth) != joined(state)
            || sp.truth.constraints.len() != state.constraints.len()
    }
}

impl AppState {
    /// After the model came: the Curves' session and editor made, made
    /// again from what changed elsewhere (an undo, a fold), or let go
    /// (Features mode); never under a gesture of its own. Made as a sketch
    /// opening makes them (`editor_for`), and the underlay asked for as it
    /// does, again whenever the model comes, since a tool's OK changes what
    /// there is to snap to.
    pub(crate) fn sync_curves_editor(&mut self, doc: DocId) {
        let snaps = self.snaps;
        let Some(d) = self.doc_mut(doc) else { return };
        let curves = d.free_curves().cloned().filter(|_| d.is_free());
        let Some(curves) = curves else {
            // a sketch open keeps its own; in Freeform none opens
            if !matches!(d.mode, Mode::Sketch(_)) && d.editor.is_some() {
                d.editor = None;
                d.curves_gesture = None;
            }
            d.curves_session = None;
            return;
        };
        // while a tool runs the editor waits as it was: the Curves take
        // its picks, and its Cancel changes nothing of them
        if !matches!(d.mode, Mode::Model) || d.feature_tool.is_some() {
            return;
        }
        let held = d.curves_gesture.is_some() || d.editor.as_ref().is_some_and(Editor::dragging);
        if held {
            return;
        }
        if d.curves_moved_on(&curves) || d.editor.is_none() || d.curves_session.is_none() {
            // curves come or go (an undo or redo of a delete, a fold): what
            // was selected of them names other places now
            let count = |s: &SketchState| s.space.as_ref().map_or(0, |sp| sp.geometry.len());
            let before = d
                .editor
                .as_ref()
                .and_then(|e| e.space.as_ref())
                .map(|sp| count(&sp.truth));
            let Some((state, frame)) = d.sketches.get(&curves).cloned() else {
                return;
            };
            if before.is_some_and(|n| n != count(&state)) {
                d.selection.items.retain(|i| i.object != curves);
            }
            // a curve hidden by itself stays so where its id moved
            let shapes = |s: &SketchState| s.space.as_ref().map(|sp| sp.geometry.clone());
            let old = d
                .editor
                .as_ref()
                .and_then(|e| e.space.as_ref())
                .and_then(|sp| shapes(&sp.truth));
            if let (Some(old), Some(new)) = (old, shapes(&state)) {
                d.remap_hidden_curves(&old, &new);
            }
            let (mut editor, frame) = d.editor_for(&state, frame, snaps);
            // what the Curves' selection takes, as the model's
            editor.filter = d.filter_in_effect();
            let label = d
                .state
                .objects
                .get(&curves)
                .map_or_else(|| curves.to_string(), |o| o.label.clone());
            d.curves_session = Some(SketchSession {
                sketch: Some(curves),
                label,
                plane: None,
                frame,
                is_new: false,
                tool: None,
                orienting: false,
                closing: false,
                geometry_count: editor.model.state.geometry.len(),
                dof: editor.model.state.solve.dof,
                changed: false,
                viewing: false,
            });
            d.editor = Some(editor);
            d.curves_selection_in();
        }
        d.sync_hidden_curves();
        // the model under the Curves, to snap to, as a sketch opening asks
        self.request_underlay(doc);
    }

    /// Esc mid-drag of a curve or point: the drag dropped and its
    /// transaction aborted, the Curves as they were. Whether one was.
    pub(crate) fn curves_abort(&mut self) -> bool {
        let Some(d) = self.active_mut() else {
            return false;
        };
        if !d.curves_live() || d.curves_gesture.is_none() {
            return false;
        }
        let dropped = d.editor.as_mut().is_some_and(Editor::abandon_drag);
        if !dropped {
            return false;
        }
        d.curves_gesture = None;
        if let Some(e) = d.editor.as_mut() {
            e.take_requests();
        }
        let doc = d.id;
        // the editor made again from the state as it comes back
        d.editor = None;
        self.worker.lane = crate::engines::engine_of(doc);
        self.worker.submit_as(Task::Background, move |k| {
            match block(k.transaction_abort(doc)).and_then(|()| block(k.doc_tree(doc))) {
                Ok(tree) => KernelReply::Tree { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::THE_CURVES.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            }
        });
        true
    }

    /// The pointer over the view in Freeform with nothing of the Curves
    /// armed: over a curve or point of theirs it is the sketch's pointer
    /// (`sketch_pointer_move`), and the model under it lights nothing;
    /// elsewhere the model's. Whether one of theirs is under it.
    pub fn curves_hover(&mut self, x: f64, y: f64, w: f64, h: f64, mods: Mods) -> bool {
        if !self.active().is_some_and(OpenDocument::curves_live) {
            return false;
        }
        let under = self.sketch_hit(x, y, w, h);
        let hit = under.is_some();
        if hit {
            self.sketch_pointer_move(x, y, w, h, mods);
            if let Some(d) = self.active_mut() {
                d.hover = None;
                d.hover_element = None;
                // under the Group filter a curve stands for its group, its
                // bodies lit; with Groups alone one in none lights nothing
                let curves = d.free_curves().cloned();
                d.group_hover = under
                    .and_then(element_of)
                    .zip(curves)
                    .and_then(|(e, c)| d.hover_group(&c, Some(&e)));
                if d.groups_filter()
                    && d.group_hover.is_none()
                    && !d.filter_in_effect().any_kind()
                    && let Some(e) = d.editor.as_mut()
                {
                    e.hover = None;
                }
            }
        } else if let Some(e) = self.active_mut().and_then(|d| d.editor.as_mut()) {
            e.hover = None;
        }
        hit
    }

    /// The held curve's point under the pointer while a tool runs in
    /// Freeform: where a press may start a drag, within
    /// the reach a sketch's point has.
    pub fn curves_tweak_at(&mut self, x: f64, y: f64, w: f64, h: f64) -> Option<SketchItem> {
        if !self.active().is_some_and(OpenDocument::curves_tweak) {
            return None;
        }
        self.relens();
        let d = self.active()?;
        let reach = crate::sketch_edit::PICK_PX;
        d.tweak_points()
            .into_iter()
            .filter_map(|(item, p)| {
                let (sx, sy) = d.camera.project(d.sketch_to_world(p)?, w, h)?;
                let far = (sx - x).hypot(sy - y);
                (far <= reach).then_some((far, item))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, item)| item)
    }

    /// The pointer over the view while a tool runs in Freeform: the held
    /// curve's point under it lights as a point to drag, the curve under it
    /// as what a click takes (the model's hover, as before). Whether that
    /// changed.
    pub fn curves_tweak_hover(&mut self, x: f64, y: f64, w: f64, h: f64) -> bool {
        if !self.active().is_some_and(OpenDocument::curves_tweak) {
            return false;
        }
        let at = self.curves_tweak_at(x, y, w, h);
        let Some(e) = self.active_mut().and_then(|d| d.editor.as_mut()) else {
            return false;
        };
        let changed = e.hover != at;
        e.hover = at;
        changed
    }

    /// A press on a held curve's point moved past a click: its drag
    /// begins, inside the tool's step. Its point alone moves, whatever of
    /// the Curves was selected before the tool. Whether it began.
    pub fn curves_tweak_begin(&mut self, item: SketchItem, x: f64, y: f64, w: f64, h: f64) -> bool {
        if !self.active().is_some_and(OpenDocument::curves_tweak) {
            return false;
        }
        let Some((e, p)) = self.editor_at(x, y, w, h) else {
            return false;
        };
        e.selection.clear();
        e.begin_drag(item, p)
    }

    /// The drag goes on, snapping held off: only moving, as a relation a
    /// drop would add is no step of the tool's.
    pub fn curves_tweak_to(&mut self, x: f64, y: f64, w: f64, h: f64, mods: Mods) {
        let mods = Mods { cmd: true, ..mods };
        if let Some((e, p, _)) = self.editor_picking(x, y, w, h, mods) {
            e.pointer_move(p, mods);
        }
        self.flush_sketch();
    }

    /// The drag let go: its last step, the tool building through it.
    pub fn curves_tweak_end(&mut self) {
        if let Some(e) = self.active_mut().and_then(|d| d.editor.as_mut()) {
            e.end_drag();
        }
        self.flush_sketch();
    }

    /// The document's selection changed: the editor's follows it.
    pub(crate) fn curves_follow_selection(&mut self) {
        if let Some(d) = self.active_mut() {
            // which hide, whatever changed it (Hide, its Undo, Show All)
            d.sync_hidden_curves();
            if d.curves_live() {
                d.curves_selection_in();
            }
        }
    }

    /// Freeform's own answer to a command; `None` for the rest. The tray's
    /// OK (`sketch.tool_ok`) is what ↵ and a right-click are there: the
    /// gesture under way ends, else what is armed is put down, with no
    /// sketch to exit. Delete with curves of the Curves selected deletes
    /// them, one step; what else is selected goes after, each as its kind.
    pub(super) fn curves_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        match id {
            "curves.join" => return Some(self.curves_join(true)),
            "curves.unjoin" => return Some(self.curves_join(false)),
            "selection.set" => {
                if let Some(r) = self.curves_select_joined(args) {
                    return Some(r);
                }
            }
            _ => {}
        }
        if id == "sketch.tool_ok" {
            let e = self
                .active_mut()
                .filter(|d| d.curves_live())
                .and_then(|d| d.editor.as_mut())?;
            let _ = e.enter() || e.put_down();
            self.after_sketch_input();
            return Some(Ok(()));
        }
        if id != "edit.delete" || args.get("objects").is_some() {
            return None;
        }
        let d = self.active_mut().filter(|d| d.curves_live())?;
        let picked = d.curves_selected();
        if picked.is_empty() {
            return None;
        }
        let e = d.editor.as_mut()?;
        e.selection = picked;
        if let Err(why) = e.delete_selection() {
            return Some(Err(why.into()));
        }
        let curves = d.free_curves().cloned();
        d.selection
            .items
            .retain(|i| Some(&i.object) != curves.as_ref());
        if let Some(e) = d.editor.as_mut() {
            e.selection.clear();
        }
        let rest = !d.selection.items.is_empty();
        self.flush_sketch();
        if rest {
            // the rest of the selection, each as its kind
            return None;
        }
        Some(Ok(()))
    }

    /// A curve of the Curves joined to others picked by its row (or a
    /// script) with no tool running: all of them, as a click in the view
    /// takes them (`Editor::select`); shift or ⌘ takes them out together
    /// where the one picked was in. `None` for any other
    /// pick, which `selection.set` takes as it always has.
    fn curves_select_joined(&mut self, args: &Value) -> Option<Result<(), cad_words::Text>> {
        // another gesture takes its own set (`gesture_select`)
        if args
            .get("gesture")
            .and_then(Value::as_str)
            .is_some_and(|g| g != "one")
        {
            return None;
        }
        let d = self.active_mut()?;
        if !d.is_free() || d.feature_tool.is_some() || args.get("items").is_some() {
            return None;
        }
        let curves = d.free_curves().cloned()?;
        let object = args.get("object").and_then(Value::as_str)?;
        if object != curves.as_str() {
            return None;
        }
        let element = args.get("element").and_then(Value::as_str)?;
        let geo = GeoId(element.strip_prefix("Geo")?.parse().ok()?);
        let joined: Vec<GeoId> = d
            .curves_joined_with(geo)
            .into_iter()
            .filter(|g| *g == geo || !d.curve_hidden(*g))
            .collect();
        if joined.len() < 2 {
            return None;
        }
        let item = |g: GeoId| SelectionItem {
            object: curves.clone(),
            element: Some(ElementName(format!("Geo{}", g.0))),
        };
        let extend = args.get("extend").and_then(Value::as_bool).unwrap_or(false);
        d.why = None;
        if extend && d.selection.contains(&item(geo)) {
            d.selection
                .items
                .retain(|i| !joined.iter().any(|g| *i == item(*g)));
        } else {
            if !extend {
                d.selection.clear();
            }
            for g in joined {
                if !d.selection.contains(&item(g)) {
                    d.selection.items.push(item(g));
                }
            }
        }
        let doc = d.id;
        self.curves_follow_selection();
        self.measure_selection(doc);
        self.ask_element_ids(doc);
        Some(Ok(()))
    }

    /// Join Curves (`join`) or Unjoin Curves on the Curves' curves selected: joined, they select as
    /// one wherever one of them is clicked, hovered, boxed or its row
    /// clicked; one step of the part's Undo, nothing moved or solved.
    fn curves_join(&mut self, join: bool) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if !d.is_free() {
            return Err(words::JOIN_WORKS_ON_THE_CURVES_IN.into());
        }
        if !d.curves_live() {
            return Err(FINISH_FIRST.into());
        }
        let picked = d.selected_curves();
        let (title, op) = if join {
            if picked.len() < 2 {
                return Err(words::SELECT_TWO_OR_MORE_CURVES_TO.into());
            }
            // one curve end to end, with what each is joined to already:
            // a tool reads it as one
            let mut all: Vec<GeoId> = vec![];
            for g in &picked {
                let joined = d.curves_joined_with(*g);
                for j in if joined.is_empty() { vec![*g] } else { joined } {
                    if !all.contains(&j) {
                        all.push(j);
                    }
                }
            }
            let shapes: Option<Vec<cad_protocol::sketch::SpaceShape>> = d
                .free_curves()
                .and_then(|c| d.sketches.get(c))
                .and_then(|(s, _)| s.space.as_deref())
                .and_then(|sp| {
                    all.iter()
                        .map(|g| sp.geometry.get(usize::try_from(g.0).ok()?).cloned())
                        .collect()
                });
            if shapes.is_none_or(|s| cad_sketch::fit::chain(&s).is_none()) {
                return Err(words::JOIN_TAKES_CURVES_THAT_MEET_END.into());
            }
            (words::JOIN_CURVES, SketchOp::Join { geos: picked })
        } else {
            if !picked.iter().any(|g| d.curve_joined(*g)) {
                return Err(words::NONE_OF_THE_CURVES_SELECTED_IS.into());
            }
            (words::UNJOIN_CURVES, SketchOp::Unjoin { geos: picked })
        };
        let e = d
            .editor
            .as_mut()
            .ok_or(cad_words::Text::from(words::THE_CURVES_ARE_NOT_OPEN))?;
        e.send_batch(title, vec![op], None);
        self.after_sketch_input();
        Ok(())
    }

    /// The status bar's line while something of the Curves is armed: the
    /// 3D sketch's own (`editor_hint`), Esc's key the keymap's in the model.
    pub(super) fn curves_hint(&self, d: &OpenDocument) -> Option<String> {
        let e = d.editor.as_ref().filter(|_| d.curves_live())?;
        crate::app_state::editor_hint(e, self.key_label("selection.clear").as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sketch_edit::Mods;
    use cad_protocol::methods::sketch as psk;
    use cad_protocol::sketch::Geometry;
    use serde_json::json;

    /// A part with a box and a sketch of two lines that shows, converted to
    /// Freeform: the Curves hold the two lines.
    fn free_part() -> AppState {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s.worker.submit(|k| {
            let info = block(k.doc_open(std::path::Path::new("/tmp/o9yq9-sample.vola"))).unwrap();
            let made = block(k.sketch_create(psk::CreateParams {
                doc: info.id,
                support: psk::SketchSupport::BasePlane {
                    plane: psk::BasePlane::Xy,
                },
                label: None,
            }))
            .unwrap();
            let line = |a: [f64; 2], b: [f64; 2]| SketchOp::AddGeometry {
                geometry: Geometry::Line { start: a, end: b },
                construction: false,
            };
            block(k.sketch_apply(psk::ApplyParams {
                doc: info.id,
                sketch: made.sketch,
                name: cad_words::StepName::plain("Lines"),
                ops: vec![
                    line([0.0, 0.0], [40.0, 0.0]),
                    line([40.0, 0.0], [40.0, 20.0]),
                ],
                scope: Default::default(),
            }))
            .unwrap();
            KernelReply::ShowcaseBuilt {
                tree: block(k.doc_tree(info.id)).unwrap(),
                problem: None,
            }
        });
        s.settle();
        run(&mut s, "part.convert_free", Value::Null).unwrap();
        run(&mut s, "part.convert_answer", json!({"answer": "convert"})).unwrap();
        s.sticky_status = true;
        s
    }

    fn run(s: &mut AppState, id: &str, args: Value) -> Result<(), cad_words::Text> {
        let spec = s.commands.get(id).unwrap().id;
        let r = s.execute(spec, args);
        s.settle();
        r
    }

    fn doc(s: &AppState) -> &OpenDocument {
        s.active().unwrap()
    }

    /// The Curves' curves where they are, as the document has them.
    fn truth(s: &AppState) -> Vec<cad_protocol::sketch::SpaceShape> {
        let d = doc(s);
        let curves = d.free_curves().unwrap();
        d.sketches[curves]
            .0
            .space
            .as_ref()
            .unwrap()
            .geometry
            .clone()
    }

    fn first_undo(s: &AppState) -> String {
        doc(s).state.undo.first().cloned().unwrap_or_default()
    }

    /// A point of the first curve dragged 5 along the view's x, by the
    /// editor as the view drives it; `release`, let go after.
    fn drag_point(s: &mut AppState, release: bool) {
        let d = s.active_mut().unwrap();
        let e = d.editor.as_mut().unwrap();
        let g = e.model.state.geometry[0].clone();
        let item = SketchItem::Point {
            geo: g.id,
            pos: PointPos::Start,
        };
        let p = cad_sketch::geometry::point_of(&g.geometry, PointPos::Start).unwrap();
        assert!(e.begin_drag(item, p));
        e.pointer_move([p[0] + 5.0, p[1]], Mods::default());
        s.after_sketch_input();
        s.settle();
        if release {
            s.sketch_drag_end();
            s.settle();
        }
    }

    /// No session, one selection, each gesture one undo step: a curve
    /// selected in the document is the editor's; a point dragged is one
    /// step, Undo puts it back and the editor follows, Redo moves it again.
    #[test]
    fn a_point_dragged_is_one_step_of_the_parts_undo() {
        let mut s = free_part();
        let d = doc(&s);
        assert!(d.curves_live(), "the Curves take the pointer");
        assert!(matches!(d.mode, Mode::Model), "no session");
        let curves = d.free_curves().unwrap().to_string();
        let before = truth(&s);
        assert_eq!(before.len(), 2);
        let id = d.editor.as_ref().unwrap().model.state.geometry[1].id;
        run(
            &mut s,
            "selection.set",
            json!({"object": curves, "element": format!("Geo{}", id.0)}),
        )
        .unwrap();
        assert_eq!(
            doc(&s).editor.as_ref().unwrap().selection,
            [SketchItem::Edge { geo: id }]
        );
        drag_point(&mut s, true);
        assert_eq!(first_undo(&s), "Move Point");
        let d = doc(&s);
        assert!(
            !d.curves_selected().is_empty(),
            "the selection kept through the tree"
        );
        assert_eq!(
            d.curves_selected(),
            d.editor.as_ref().unwrap().selection,
            "one selection"
        );
        assert_eq!(doc(&s).curves_gesture, None, "nothing left open");
        let moved = truth(&s);
        assert_ne!(moved, before);
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert_eq!(truth(&s), before);
        assert_eq!(
            doc(&s)
                .editor
                .as_ref()
                .unwrap()
                .space
                .as_ref()
                .unwrap()
                .truth
                .space
                .as_ref()
                .unwrap()
                .geometry,
            before,
            "the editor made again from the Curves as they are"
        );
        run(&mut s, "edit.redo", Value::Null).unwrap();
        assert_eq!(truth(&s), moved);
        assert!(doc(&s).curves_live());
    }

    /// Esc mid-drag puts the Curves back: no step, nothing left open.
    #[test]
    fn esc_mid_drag_aborts() {
        let mut s = free_part();
        let before = (truth(&s), first_undo(&s));
        drag_point(&mut s, false);
        assert!(
            doc(&s).curves_gesture.is_some(),
            "the drag's transaction open"
        );
        assert_eq!(s.modal_key("escape", None, "escape"), Some(true));
        s.settle();
        assert_eq!((truth(&s), first_undo(&s)), before);
        assert_eq!(doc(&s).curves_gesture, None);
        assert!(doc(&s).curves_live(), "the editor made again");
    }

    /// Delete with a curve selected deletes it, one step; the selection
    /// says nothing of it after.
    #[test]
    fn delete_takes_the_curves_selected() {
        let mut s = free_part();
        let d = doc(&s);
        let curves = d.free_curves().unwrap().clone();
        let id = d.editor.as_ref().unwrap().model.state.geometry[1].id;
        run(
            &mut s,
            "selection.set",
            json!({"object": curves.to_string(), "element": format!("Geo{}", id.0)}),
        )
        .unwrap();
        run(&mut s, "edit.delete", Value::Null).unwrap();
        assert_eq!(first_undo(&s), "Delete Curve");
        assert_eq!(truth(&s).len(), 1);
        assert!(!doc(&s).selection.items.iter().any(|i| i.object == curves));
        // the Features panel lists what is left
        let rows: Vec<String> = crate::feature_tree::rows(&s)
            .into_iter()
            .filter(|r| r.element.is_some())
            .map(|r| r.label)
            .collect();
        assert_eq!(rows, ["Line1"]);
    }

    /// In Features mode none of it: the Curves are a 3D sketch that opens
    /// and exits as before.
    #[test]
    fn in_features_mode_the_curves_open_as_a_sketch() {
        let mut s = free_part();
        run(&mut s, "part.convert_features", Value::Null).unwrap();
        let d = doc(&s);
        assert!(!d.is_free());
        assert!(d.editor.is_none() && !d.curves_live());
        let curves = d.free_curves().unwrap().to_string();
        run(&mut s, "sketch.edit", json!({"sketch": curves})).unwrap();
        assert!(matches!(doc(&s).mode, Mode::Sketch(_)));
        assert!(s.sketch_editor().is_some());
    }

    /// A pointer move over 300 curves of the Curves answers within the
    /// click budget.
    #[test]
    fn a_pointer_move_over_three_hundred_curves_is_inside_the_budget() {
        use cad_protocol::sketch::SpaceShape;
        let mut s = free_part();
        let d = doc(&s);
        let (id, curves) = (d.id, d.free_curves().unwrap().clone());
        s.worker.submit(move |k| {
            let ops = (0..300)
                .map(|n| SketchOp::AddSpace {
                    shape: SpaceShape::Line {
                        start: [n as f64, 0.0, 0.0],
                        end: [n as f64, 30.0, 5.0],
                    },
                    construction: false,
                })
                .collect();
            block(k.transaction_begin(id, cad_words::StepName::plain("Lines"))).unwrap();
            block(k.sketch_apply(psk::ApplyParams {
                doc: id,
                sketch: curves,
                name: cad_words::StepName::plain("Lines"),
                ops,
                scope: Default::default(),
            }))
            .unwrap();
            block(k.transaction_commit(id)).unwrap();
            KernelReply::Tree {
                doc: id,
                tree: block(k.doc_tree(id)).unwrap(),
            }
        });
        s.settle();
        assert!(truth(&s).len() >= 300);
        assert!(doc(&s).curves_live());
        let (w, h) = (1600.0, 900.0);
        let mut slowest = std::time::Duration::ZERO;
        for k in 0..60 {
            let start = Instant::now();
            s.curves_hover(400.0 + 10.0 * k as f64, 450.0, w, h, Mods::default());
            slowest = slowest.max(start.elapsed());
        }
        assert!(
            slowest < crate::perf::TEST_BUDGET,
            "a pointer move took {slowest:?} over 300 curves"
        );
    }

    /// Where the middle of the Curves' curve `n` is on the screen.
    fn on_screen(s: &AppState, n: usize, w: f64, h: f64) -> (GeoId, (f64, f64)) {
        let d = doc(s);
        let g = &d.editor.as_ref().unwrap().model.state.geometry[n];
        let Geometry::Line { start, end } = g.geometry else {
            panic!("the fixture's curves are lines");
        };
        let [o, x, y, _] = d.edit_frame().unwrap();
        let at = o + x * (start[0] + end[0]) / 2.0 + y * (start[1] + end[1]) / 2.0;
        (g.id, d.camera.project(at, w, h).unwrap())
    }

    /// A click on a curve takes what was selected of the model out, and a box
    /// over curves does; with Shift both are selected.
    #[test]
    fn a_click_on_a_curve_drops_what_was_selected_of_the_model() {
        let mut s = free_part();
        let (w, h) = (1600.0, 900.0);
        let (a, (ax, ay)) = on_screen(&s, 0, w, h);
        // anything of the part that is not the Curves
        let curves = doc(&s).free_curves().unwrap().clone();
        let other = (doc(&s).state.objects.keys())
            .find(|o| **o != curves)
            .unwrap()
            .clone();
        let selected = |s: &AppState| {
            let of_model = (doc(s).selection.items.iter())
                .filter(|i| i.object == other)
                .count();
            (of_model, doc(s).curves_selected())
        };
        let of_other = json!({ "object": other.to_string() });
        let curve = vec![SketchItem::Edge { geo: a }];
        let shift = Mods {
            shift: true,
            ..Mods::default()
        };
        run(&mut s, "selection.set", of_other.clone()).unwrap();
        s.sketch_click(ax, ay, w, h, shift);
        s.settle();
        assert_eq!(selected(&s), (1, curve.clone()), "Shift adds");
        run(&mut s, "selection.set", of_other.clone()).unwrap();
        s.sketch_click(ax, ay, w, h, Mods::default());
        s.settle();
        assert_eq!(selected(&s), (0, curve.clone()), "a click replaces");
        run(&mut s, "selection.set", of_other).unwrap();
        s.sketch_box((ax + 6.0, ay + 6.0), (ax - 6.0, ay - 6.0), w, h, false);
        s.settle();
        assert_eq!(selected(&s), (0, curve), "a box does");
    }

    /// The pick basics with no tool: hover lights what a click takes, a
    /// click selects it in the document and the editor alike, Shift-click
    /// on it takes it out, a click on another replaces it, nothing is
    /// selected twice, and none of it is an undo step.
    #[test]
    #[ignore = "draft: a selection is a step of Undo in Freeform; this changes at its hardening"]
    fn a_click_selects_a_curve_and_shift_click_takes_it_out() {
        let mut s = free_part();
        let (w, h) = (1600.0, 900.0);
        let undo = first_undo(&s);
        let (a, (ax, ay)) = on_screen(&s, 0, w, h);
        let (b, (bx, by)) = on_screen(&s, 1, w, h);
        assert!(s.curves_hover(ax, ay, w, h, Mods::default()), "on a curve");
        assert_eq!(
            doc(&s).editor.as_ref().unwrap().hover,
            Some(SketchItem::Edge { geo: a })
        );
        assert_eq!(
            s.sketch_hit(ax, ay, w, h),
            Some(SketchItem::Edge { geo: a })
        );
        s.sketch_click(ax, ay, w, h, Mods::default());
        s.settle();
        assert_eq!(doc(&s).curves_selected(), [SketchItem::Edge { geo: a }]);
        assert_eq!(
            doc(&s).editor.as_ref().unwrap().selection,
            [SketchItem::Edge { geo: a }]
        );
        let shift = Mods {
            shift: true,
            ..Mods::default()
        };
        s.sketch_click(bx, by, w, h, shift);
        s.settle();
        assert_eq!(
            doc(&s).curves_selected(),
            [SketchItem::Edge { geo: a }, SketchItem::Edge { geo: b }],
            "Shift adds, each once"
        );
        s.sketch_click(ax, ay, w, h, shift);
        s.settle();
        assert_eq!(
            doc(&s).curves_selected(),
            [SketchItem::Edge { geo: b }],
            "and takes out"
        );
        s.sketch_click(ax, ay, w, h, Mods::default());
        s.settle();
        assert_eq!(
            doc(&s).curves_selected(),
            [SketchItem::Edge { geo: a }],
            "a click replaces"
        );
        assert_eq!(first_undo(&s), undo, "selecting is no step");
        assert!(
            !s.curves_hover(w - 2.0, 2.0, w, h, Mods::default()),
            "nothing there"
        );
    }

    /// The selection grammar on the Curves, through the
    /// click the view sends: Alt and a click takes the curves joined up to a
    /// fork, round the corner; again, every curve joined; ⌘ and a click every
    /// curve of the Curves; each into the part's selection, the editor
    /// following. The keys are the grammar's table's.
    #[test]
    fn alt_runs_the_curves_to_a_fork_and_again_through_it() {
        use cad_protocol::sketch::SpaceShape;
        use cad_tools::gesture::{BINDINGS, Gesture};
        let mut s = free_part();
        // a fork at the L's top: two more lines from (40, 20, 0)
        let d = doc(&s);
        let (id, curves) = (d.id, d.free_curves().unwrap().clone());
        s.worker.submit(move |k| {
            let line = |a: [f64; 3], b: [f64; 3]| SketchOp::AddSpace {
                shape: SpaceShape::Line { start: a, end: b },
                construction: false,
            };
            block(k.transaction_begin(id, cad_words::StepName::plain("Lines"))).unwrap();
            block(k.sketch_apply(psk::ApplyParams {
                doc: id,
                sketch: curves,
                name: cad_words::StepName::plain("Lines"),
                ops: vec![
                    line([40.0, 20.0, 0.0], [60.0, 20.0, 0.0]),
                    line([40.0, 20.0, 0.0], [40.0, 40.0, 0.0]),
                ],
                scope: Default::default(),
            }))
            .unwrap();
            block(k.transaction_commit(id)).unwrap();
            KernelReply::Tree {
                doc: id,
                tree: block(k.doc_tree(id)).unwrap(),
            }
        });
        s.settle();
        assert_eq!(truth(&s).len(), 4);
        let keys = |g: Gesture| {
            let (k, _) = BINDINGS.iter().find(|(_, x)| *x == g).copied().unwrap();
            Mods::from_keys(k.primary, k.alt, k.shift)
        };
        let (w, h) = (1600.0, 900.0);
        let (a, (ax, ay)) = on_screen(&s, 0, w, h);
        let ids: Vec<GeoId> = (0..4).map(|n| on_screen(&s, n, w, h).0).collect();
        let edges = |n: &[usize]| -> Vec<SketchItem> {
            let mut v: Vec<SketchItem> = n
                .iter()
                .map(|i| SketchItem::Edge { geo: ids[*i] })
                .collect();
            v.sort_by_key(|i| format!("{i:?}"));
            v
        };
        let picked = |s: &AppState| {
            let mut v = doc(s).curves_selected();
            v.sort_by_key(|i| format!("{i:?}"));
            v
        };
        s.sketch_click(ax, ay, w, h, keys(Gesture::Chain));
        s.settle();
        assert_eq!(picked(&s), edges(&[0, 1]), "to the fork");
        s.sketch_click(ax, ay, w, h, keys(Gesture::Chain));
        s.settle();
        assert_eq!(picked(&s), edges(&[0, 1, 2, 3]), "through it");
        let mut held = doc(&s).editor.as_ref().unwrap().selection.clone();
        held.sort_by_key(|i| format!("{i:?}"));
        assert_eq!(held, edges(&[0, 1, 2, 3]), "the editor follows");
        s.sketch_click(ax, ay, w, h, Mods::default());
        s.settle();
        assert_eq!(picked(&s), [SketchItem::Edge { geo: a }]);
        s.sketch_click(ax, ay, w, h, keys(Gesture::Whole));
        s.settle();
        assert_eq!(picked(&s), edges(&[0, 1, 2, 3]), "the Curves whole");
    }

    /// The selection filter holds for the Curves as for the model: with Points alone a curve's middle takes nothing
    /// and its end takes its point; with Faces alone nothing of theirs is
    /// under the pointer, so it is the model's; a box with Points alone
    /// takes their points and no curve; 5 every kind again. A tool armed
    /// takes what it snaps to, whatever the filter.
    #[test]
    fn the_selection_filter_holds_for_the_curves() {
        let mut s = free_part();
        let (w, h) = (1600.0, 900.0);
        let (a, (ax, ay)) = on_screen(&s, 0, w, h);
        run(&mut s, "selection.points_only", Value::Null).unwrap();
        assert_eq!(s.sketch_hit(ax, ay, w, h), None, "no curve by its middle");
        let d = doc(&s);
        let [o, x, y, _] = d.edit_frame().unwrap();
        let g = &d.editor.as_ref().unwrap().model.state.geometry[0];
        let Geometry::Line { start, .. } = g.geometry else {
            panic!("a line");
        };
        let (sx, sy) = d
            .camera
            .project(o + x * start[0] + y * start[1], w, h)
            .unwrap();
        assert!(
            matches!(s.sketch_hit(sx, sy, w, h), Some(SketchItem::Point { .. })),
            "its end, a point"
        );
        run(&mut s, "selection.faces_only", Value::Null).unwrap();
        assert_eq!(s.sketch_hit(ax, ay, w, h), None);
        assert!(!s.curves_hover(ax, ay, w, h, Mods::default()), "not theirs");
        // a box over them all with Points alone: points only
        run(&mut s, "selection.points_only", Value::Null).unwrap();
        s.sketch_box((1.0, 1.0), (w - 1.0, h - 1.0), w, h, false);
        s.settle();
        let picked = doc(&s).curves_selected();
        assert!(
            !picked.is_empty() && picked.iter().all(|i| matches!(i, SketchItem::Point { .. })),
            "{picked:?}"
        );
        // 5: every kind, the curve by its middle again
        run(&mut s, "selection.every_kind", Value::Null).unwrap();
        assert_eq!(
            s.sketch_hit(ax, ay, w, h),
            Some(SketchItem::Edge { geo: a })
        );
        // a tool armed with Faces alone still draws on the Curves' points
        run(&mut s, "selection.faces_only", Value::Null).unwrap();
        run(&mut s, "sketch.line", Value::Null).unwrap();
        assert!(s.sketch_hit(sx, sy, w, h).is_some(), "a tool snaps to it");
    }

    /// A tool started with a curve of the Curves selected takes it as its
    /// input, as one of a sketch's.
    #[test]
    fn a_tool_started_with_a_curve_selected_takes_it() {
        let mut s = free_part();
        let d = doc(&s);
        let curves = d.free_curves().unwrap().clone();
        let id = d.editor.as_ref().unwrap().model.state.geometry[1].id;
        let element = format!("Geo{}", id.0);
        run(
            &mut s,
            "selection.set",
            json!({"object": curves.to_string(), "element": element}),
        )
        .unwrap();
        s.kernel_solids = true;
        run(&mut s, "feature.boundary", Value::Null).unwrap();
        let t = doc(&s).feature_tool.as_ref().unwrap();
        match &t.target {
            crate::feature_edit::Target::Directions(d) => {
                assert_eq!(d.first.len(), 1);
                assert_eq!(d.first[0].curve.object, curves);
                assert_eq!(d.first[0].curve.element.as_str(), element);
            }
            other => panic!("a boundary's directions, not {other:?}"),
        }
        assert!(!doc(&s).curves_live(), "the tool takes the picks now");
    }

    const W: f64 = 1600.0;
    const H: f64 = 900.0;

    /// Where seen point `p` of the Curves' editor is on the screen.
    fn screen(s: &AppState, p: [f64; 2]) -> (f64, f64) {
        let d = doc(s);
        let [o, x, y, _] = d.edit_frame().unwrap();
        d.camera.project(o + x * p[0] + y * p[1], W, H).unwrap()
    }

    /// A click in the view as the viewport sends it while something is
    /// armed on the Curves: the press goes to the tool.
    fn tool_click(s: &mut AppState, p: [f64; 2]) {
        assert!(doc(s).curves_armed(), "something armed takes the click");
        let (x, y) = screen(s, p);
        s.sketch_pointer_move(x, y, W, H, Mods::default());
        s.sketch_click(x, y, W, H, Mods::default());
        s.settle();
    }

    fn curves_now(s: &AppState) -> usize {
        truth(s).len()
    }

    /// Spline from the model in Freeform: armed on the Curves, no plane asked
    /// and no sketch opened; its points placed and ↵ keep one curve, one step
    /// of the part's Undo. Esc is a 3D sketch's: mid-curve it keeps what was
    /// placed, one step, the tool still armed; again, it puts the tool down;
    /// ↵ with nothing armed does nothing.
    #[test]
    #[ignore = "draft: one Esc puts a sketch tool down; this changes at its hardening"]
    fn a_spline_drawn_in_the_model_is_one_step() {
        let mut s = free_part();
        let before = (curves_now(&s), first_undo(&s));
        run(&mut s, "sketch.spline", Value::Null).unwrap();
        let d = doc(&s);
        assert!(
            matches!(d.mode, Mode::Model),
            "nothing asked, no sketch: {:?}",
            d.mode
        );
        assert!(d.session().is_none());
        assert_eq!(
            d.editor.as_ref().unwrap().tool_kind(),
            Some(SketchTool::Spline)
        );
        assert!(s.hint().starts_with("Spline: "), "{}", s.hint());
        for p in [[0.0, 30.0], [15.0, 45.0], [30.0, 25.0], [45.0, 40.0]] {
            tool_click(&mut s, p);
        }
        assert_eq!(curves_now(&s), before.0, "nothing kept while it is drawn");
        assert!(s.hint().starts_with("Spline: "), "{}", s.hint());
        assert!(s.press("enter"));
        s.settle();
        assert_eq!(curves_now(&s), before.0 + 1, "one curve");
        assert_ne!(first_undo(&s), before.1, "one step");
        let steps = doc(&s).state.undo.len();
        assert_eq!(doc(&s).curves_gesture, None, "nothing left open");
        assert!(
            doc(&s).editor.as_ref().unwrap().tool.is_some(),
            "the tool stays armed"
        );
        // a second, ended by Esc with two points placed: kept, as in a 3D
        // sketch
        tool_click(&mut s, [0.0, -30.0]);
        tool_click(&mut s, [20.0, -40.0]);
        assert!(s.press("escape"));
        s.settle();
        assert_eq!(
            (curves_now(&s), doc(&s).state.undo.len()),
            (before.0 + 2, steps + 1)
        );
        assert!(
            doc(&s).editor.as_ref().unwrap().tool.is_some(),
            "Esc kept what was placed, the tool still armed"
        );
        s.press("escape");
        s.settle();
        assert!(!doc(&s).curves_armed(), "Esc again put the tool down");
        s.press("enter");
        s.settle();
        assert_eq!(
            doc(&s).state.undo.len(),
            steps + 1,
            "↵ with nothing armed: nothing"
        );
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert_eq!(curves_now(&s), before.0 + 1, "Undo takes a curve back");
    }

    /// A chain of lines is one step, however many it places as it goes.
    #[test]
    fn a_chain_of_lines_is_one_step() {
        let mut s = free_part();
        let (n, steps) = (curves_now(&s), doc(&s).state.undo.len());
        run(&mut s, "sketch.line", Value::Null).unwrap();
        for p in [[0.0, 40.0], [30.0, 40.0], [30.0, 70.0]] {
            tool_click(&mut s, p);
        }
        assert!(
            doc(&s).curves_gesture.is_some(),
            "the chain's step open while it runs"
        );
        assert_eq!(
            run(&mut s, "edit.undo", Value::Null).unwrap_err(),
            FINISH_FIRST,
            "no Undo under it"
        );
        // the tray's OK: what ↵ and a right-click do
        run(&mut s, "sketch.tool_ok", Value::Null).unwrap();
        assert_eq!(curves_now(&s), n + 2, "two lines");
        assert_eq!(doc(&s).state.undo.len(), steps + 1, "one step");
        run(&mut s, "sketch.tool_ok", Value::Null).unwrap();
        assert!(!doc(&s).curves_armed(), "OK again puts the tool down");
    }

    /// Coincident between two curves' ends, selected first or picked after,
    /// one step each, undone; Automode Dimension placed and typed, one step.
    #[test]
    #[ignore = "draft: a selection is a step of Undo in Freeform; this changes at its hardening"]
    fn relations_both_ways_and_a_dimension_are_a_step_each() {
        let mut s = free_part();
        let d = doc(&s);
        let curves = d.free_curves().unwrap().to_string();
        let g = d.editor.as_ref().unwrap().model.state.geometry.clone();
        let (a, b) = (g[0].id, g[1].id);
        let relations = |s: &AppState| truth_state(s).constraints.len();
        let n = relations(&s);
        // selected first
        run(
            &mut s,
            "selection.set",
            json!({"object": curves, "element": format!("End{}", a.0)}),
        )
        .unwrap();
        run(
            &mut s,
            "selection.set",
            json!({"object": curves, "element": format!("Start{}", b.0), "extend": true}),
        )
        .unwrap();
        assert_eq!(doc(&s).editor.as_ref().unwrap().selection.len(), 2);
        run(&mut s, "constraint.coincident", Value::Null).unwrap();
        assert_eq!(relations(&s), n + 1, "Coincident kept");
        let steps = doc(&s).state.undo.len();
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert_eq!(relations(&s), n, "undone");
        // picked after
        run(&mut s, "selection.clear", Value::Null).unwrap();
        run(&mut s, "constraint.coincident", Value::Null).unwrap();
        assert!(doc(&s).curves_armed(), "Coincident waits for its picks");
        let end = |s: &AppState, geo: GeoId, pos: PointPos| {
            let g = doc(s).editor.as_ref().unwrap().model.state.geometry.clone();
            let g = g.iter().find(|x| x.id == geo).unwrap();
            cad_sketch::geometry::point_of(&g.geometry, pos).unwrap()
        };
        // two ends apart (the lines meet at the other two)
        let pa = end(&s, a, PointPos::Start);
        let pb = end(&s, b, PointPos::End);
        tool_click(&mut s, pa);
        tool_click(&mut s, pb);
        assert_eq!(relations(&s), n + 1, "Coincident kept from its picks");
        assert_eq!(doc(&s).state.undo.len(), steps, "one step");
        run(&mut s, "sketch.tool_ok", Value::Null).unwrap();
        // Automode Dimension on the first line, placed and typed
        run(&mut s, "constraint.dimension", Value::Null).unwrap();
        let mid = |s: &AppState| {
            let p = end(s, a, PointPos::Start);
            let q = end(s, a, PointPos::End);
            [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]
        };
        let m = mid(&s);
        tool_click(&mut s, m);
        tool_click(&mut s, [m[0], m[1] - 12.0]);
        assert!(
            doc(&s).editor.as_ref().unwrap().dim_edit.is_some(),
            "placed, its value to type"
        );
        assert!(
            doc(&s).curves_gesture.is_some(),
            "one step until it is typed"
        );
        for c in ["5", "0"] {
            assert!(s.press(c));
        }
        assert!(s.press("enter"));
        s.settle();
        assert_eq!(doc(&s).curves_gesture, None);
        assert_eq!(
            doc(&s).state.undo.len(),
            steps + 1,
            "the dimension one step"
        );
        // its true length, in space (the editor's points are as the view
        // sees them)
        let state = truth_state(&s);
        let space = state.space.as_ref().unwrap();
        let at = state.geometry.iter().position(|g| g.id == a).unwrap();
        let cad_protocol::sketch::SpaceShape::Line { start, end } = space.geometry[at] else {
            panic!("a line");
        };
        let length = (glam::DVec3::from_array(end) - glam::DVec3::from_array(start)).length();
        assert!((length - 50.0).abs() < 1e-6, "the line is {length}");
    }

    /// The Curves' state as the document has it.
    fn truth_state(s: &AppState) -> SketchState {
        let d = doc(s);
        d.sketches[d.free_curves().unwrap()].0.clone()
    }

    /// Only a 3D sketch's tools are offered in Freeform, the rest in Features
    /// mode; the relations and Automode Dimension too, by the sketch's keys.
    #[test]
    fn freeform_offers_a_3d_sketchs_tools_and_its_keys() {
        let s = free_part();
        let ctx = s.command_context();
        let holds = |id: &str| s.commands.get(id).unwrap().when.holds(&ctx);
        for id in [
            "sketch.line",
            "sketch.spline",
            "sketch.bridge",
            "sketch.point",
            "sketch.circle",
            "sketch.trim",
        ] {
            assert!(holds(id), "{id} in Freeform");
        }
        for id in ["sketch.rectangle", "sketch.trim_corner", "sketch.offset"] {
            assert!(!holds(id), "{id} not in Freeform");
        }
        for id in [
            "constraint.coincident",
            "constraint.tangent",
            "constraint.dimension",
        ] {
            assert!(holds(id), "{id} in Freeform");
        }
        assert!(!holds("sketch.exit"), "nothing to exit");
        assert_eq!(
            s.key_command("shift-c").as_deref(),
            Some("constraint.coincident")
        );
        assert_eq!(s.key_command("d").as_deref(), Some("constraint.dimension"));
        assert_eq!(s.key_label("constraint.dimension").as_deref(), Some("D"));
        let mut s = s;
        run(&mut s, "part.convert_features", Value::Null).unwrap();
        let ctx = s.command_context();
        assert!(s.commands.get("sketch.rectangle").unwrap().when.holds(&ctx));
        assert!(
            !s.commands
                .get("constraint.coincident")
                .unwrap()
                .when
                .holds(&ctx)
        );
    }

    /// The commands of a dock's columns, a group's members in it.
    fn dock_commands(s: &AppState) -> Vec<&'static str> {
        let e = s.sketch_editor().expect("a sketch at work");
        let (left, right) = crate::sketch_docks::columns(s, e);
        left.iter()
            .chain(&right)
            .flatten()
            .flat_map(|c| {
                let mut ids = vec![c.command];
                ids.extend(c.group.iter().map(|m| m.command));
                ids
            })
            .collect()
    }

    /// Freeform's docks are a 3D sketch's own (`sketch_docks::columns`):
    /// the same tools and relations as the Curves opened as a 3D sketch in
    /// Features mode; the side ones away while a feature tool runs, and a start refused then.
    #[test]
    #[ignore = "draft: a start finishes what is armed; this changes at its hardening"]
    fn the_docks_are_the_3d_sketchs() {
        let mut s = free_part();
        let free = dock_commands(&s);
        assert!(free.contains(&"sketch.spline") && free.contains(&"constraint.parallel"));
        run(&mut s, "part.convert_features", Value::Null).unwrap();
        let curves = doc(&s).free_curves().unwrap().to_string();
        run(&mut s, "sketch.edit", json!({"sketch": curves})).unwrap();
        s.settle();
        assert!(doc(&s).session().is_some(), "opened as a sketch");
        assert_eq!(free, dock_commands(&s), "the same docks");
        let mut s = free_part();
        s.kernel_solids = true;
        assert!(doc(&s).curves_side_docks());
        run(&mut s, "feature.fillet", Value::Null).unwrap();
        assert!(
            doc(&s).curves_docked() && !doc(&s).curves_side_docks(),
            "the side docks away while the tool runs"
        );
        assert_eq!(
            run(&mut s, "sketch.spline", Value::Null).unwrap_err(),
            FINISH_FIRST
        );
    }

    /// The Curves ask for the model under them as a sketch opening does,
    /// and keep what comes back: a tool armed on them snaps to it (the
    /// developer's review: they snapped to nothing of the model).
    #[test]
    fn the_curves_snap_to_the_model_under_them() {
        use cad_protocol::methods::feature::ElementRef;
        use cad_protocol::sketch::{SpaceShape, UnderlayItem};
        let mut s = free_part();
        let d = doc(&s);
        let (id, curves) = (d.id, d.free_curves().unwrap().clone());
        assert!(
            d.editor.as_ref().unwrap().underlay_shown.is_some(),
            "the underlay asked for"
        );
        let at = [12.0, 30.0, 7.0];
        let vertex = UnderlayItem {
            source: ElementRef {
                object: ObjectName::from("Body"),
                element: ElementName("Vertex1".into()),
            },
            geometry: Geometry::Point { at: [at[0], at[1]] },
            // off the plane the view looks along, a vertex is taken only where
            // the view draws the model, and the mock draws none
            in_plane: true,
            crosses: false,
            space: Some(SpaceShape::Point { at }),
        };
        s.apply_reply(KernelReply::Underlay {
            doc: id,
            sketch: curves,
            items: Ok(vec![vertex]),
        });
        let e = doc(&s).editor.as_ref().unwrap();
        assert_eq!(e.model.underlay().len(), 1, "kept for the Curves");
        let seen = e.space.as_ref().unwrap().lens.to_sketch(at);
        run(&mut s, "sketch.line", Value::Null).unwrap();
        let (x, y) = screen(&s, [seen[0] + 0.05, seen[1] - 0.05]);
        s.sketch_pointer_move(x, y, W, H, Mods::default());
        let e = doc(&s).editor.as_ref().unwrap();
        assert!(
            e.snap.is_some_and(|snap| snap.is_underlay()),
            "snapped to the model's vertex: {:?}",
            e.snap
        );
    }

    #[test]
    fn a_curve_and_its_points_are_named_both_ways() {
        let curve = SketchItem::Edge { geo: GeoId(3) };
        assert_eq!(element_of(curve), Some(ElementName("Geo3".into())));
        assert_eq!(item_of(&ElementName("Geo3".into())), Some(curve));
        for pos in [PointPos::Start, PointPos::End] {
            let point = SketchItem::Point { geo: GeoId(2), pos };
            let named = element_of(point).unwrap();
            assert_eq!(item_of(&named), Some(point), "{named:?}");
        }
        // the model's, linked into a sketch: not the Curves' own
        assert_eq!(element_of(SketchItem::Edge { geo: GeoId(-3) }), None);
    }

    /// Curves selected before Sweep are all its profile's chain, its path
    /// picked once it runs: not the first the profile and
    /// the rest the path, as a sketch selected before a path's sketch is.
    #[test]
    fn curves_selected_before_sweep_are_all_its_profile() {
        let mut s = free_part();
        // as on an engine that builds: the mock builds no sweep, nothing is sent
        s.kernel_solids = true;
        let d = doc(&s);
        let curves = d.free_curves().unwrap().to_string();
        let ids: Vec<_> = d
            .editor
            .as_ref()
            .unwrap()
            .model
            .state
            .geometry
            .iter()
            .map(|g| g.id.0)
            .collect();
        assert_eq!(ids.len(), 2);
        for (k, id) in ids.iter().enumerate() {
            run(
                &mut s,
                "selection.set",
                json!({"object": curves, "element": format!("Geo{id}"), "extend": k > 0}),
            )
            .unwrap();
        }
        run(&mut s, "feature.sweep", Value::Null).unwrap();
        let on = doc(&s)
            .feature_tool
            .as_ref()
            .unwrap()
            .contract
            .as_ref()
            .unwrap();
        assert_eq!(on.inputs.of("profile").len(), 2, "{:?}", on.inputs);
        assert!(on.inputs.of("path").is_empty(), "{:?}", on.inputs);
        assert_eq!(on.active, Some("path"), "the path's box takes the clicks");
    }

    /// A curve of the Curves hides by itself, as a body does (hiding one hid
    /// them all): H on the curve selected hides it alone, not the Curves, and
    /// it is not drawn, picked or left selected; its row says so; H on its row
    /// shows it again; Undo and Show All bring it back.
    #[test]
    fn a_curve_of_the_curves_hides_by_itself() {
        let mut s = free_part();
        let d = doc(&s);
        let curves = d.free_curves().unwrap().clone();
        let ids: Vec<GeoId> = d
            .editor
            .as_ref()
            .unwrap()
            .model
            .state
            .geometry
            .iter()
            .map(|g| g.id)
            .collect();
        let (first, second) = (ids[0], ids[1]);
        let element = format!("Geo{}", second.0);
        run(
            &mut s,
            "selection.set",
            json!({"object": curves.as_str(), "element": element}),
        )
        .unwrap();
        run(&mut s, "selection.hide", Value::Null).unwrap();
        let d = doc(&s);
        assert!(d.curve_hidden(second) && !d.curve_hidden(first));
        assert!(d.visible(&curves), "the Curves themselves still show");
        assert!(
            !d.selection.items.is_empty(),
            "left selected, for H to show it"
        );
        let e = d.editor.as_ref().unwrap();
        assert!(e.model.is_hidden(second) && !e.model.is_hidden(first));
        assert_eq!(
            cad_sketch::items::pickable_points(&e.model)
                .iter()
                .filter(|(g, ..)| *g == second)
                .count(),
            0,
            "its points take no click"
        );
        let rows = crate::feature_tree::rows(&s);
        let row = |geo: GeoId| {
            rows.iter()
                .find(|r| r.element.as_ref().map(|e| e.as_str()) == Some(&format!("Geo{}", geo.0)))
                .unwrap()
                .clone()
        };
        assert!(row(second).hidden && !row(first).hidden);
        // Undo: it shows; Redo hides it again
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert!(!doc(&s).curve_hidden(second));
        assert!(!doc(&s).editor.as_ref().unwrap().model.is_hidden(second));
        run(&mut s, "edit.redo", Value::Null).unwrap();
        assert!(doc(&s).curve_hidden(second));
        // its row selected, H shows it again
        run(
            &mut s,
            "selection.set",
            json!({"object": curves.as_str(), "element": format!("Geo{}", second.0)}),
        )
        .unwrap();
        run(&mut s, "selection.hide", Value::Null).unwrap();
        assert!(!doc(&s).curve_hidden(second));
        // hidden again, Show All brings it back
        run(&mut s, "selection.hide", Value::Null).unwrap();
        assert!(doc(&s).curve_hidden(second));
        run(&mut s, "selection.show_all", Value::Null).unwrap();
        assert!(!doc(&s).curve_hidden(second));
    }

    /// A curve's row right-clicked selects that curve, not the Curves, and
    /// offers Hide and Delete for it alone.
    #[test]
    fn a_curves_row_menu_is_its_own() {
        let mut s = free_part();
        let d = doc(&s);
        let curves = d.free_curves().unwrap().clone();
        let geo = d.editor.as_ref().unwrap().model.state.geometry[0].id;
        let element = ElementName(format!("Geo{}", geo.0));
        s.open_curve_menu(curves.clone(), element.clone(), (10.0, 10.0));
        let d = doc(&s);
        assert_eq!(d.selection.items.len(), 1);
        assert_eq!(d.selection.items[0].element.as_ref(), Some(&element));
        let labels = crate::menus::labels(&crate::menus::curve_menu(d));
        assert_eq!(labels, ["Hide", "Fit Curve", "Group", "Delete"]);
    }

    /// A curve hidden stays hidden when its id moves: a curve before it
    /// deleted, it is found again by where it is.
    #[test]
    fn a_hidden_curve_keeps_hidden_when_its_id_moves() {
        let mut s = free_part();
        let d = doc(&s);
        let curves = d.free_curves().unwrap().clone();
        let before = truth(&s);
        assert_eq!(before.len(), 2);
        let d = s.active_mut().unwrap();
        d.set_curves_visible(&[GeoId(1)], false);
        // as the Curves come back with the first deleted
        d.remap_hidden_curves(&before, &before[1..]);
        assert!(d.curve_hidden(GeoId(0)), "the second is now the first");
        assert!(
            !d.hidden
                .contains(&crate::part_state::curve_key(&curves, GeoId(1)))
        );
        // moved where it is: its id holds
        let mut moved = before[1..].to_vec();
        if let cad_protocol::sketch::SpaceShape::Line { end, .. } = &mut moved[0] {
            end[0] += 5.0;
        }
        d.remap_hidden_curves(&before[1..], &moved);
        assert!(d.curve_hidden(GeoId(0)));
    }

    /// A tool running in Freeform shows the points of the curves it holds,
    /// and a drag on one moves it inside the tool's step:
    /// no transaction of its own, the tool asked to build again; a click on
    /// the point that does not move is still a click; Cancel puts the curve
    /// back and says so. In Features mode nothing of this.
    #[test]
    fn a_held_curve_drags_inside_its_tools_step() {
        let mut s = free_part();
        // as on an engine that builds: the mock builds no loft
        s.kernel_solids = true;
        let d = doc(&s);
        let curves = d.free_curves().unwrap().clone();
        let ids: Vec<GeoId> = d
            .editor
            .as_ref()
            .unwrap()
            .model
            .state
            .geometry
            .iter()
            .map(|g| g.id)
            .collect();
        for (k, id) in ids.iter().enumerate() {
            run(
                &mut s,
                "selection.set",
                json!({"object": curves.as_str(), "element": format!("Geo{}", id.0), "extend": k > 0}),
            )
            .unwrap();
        }
        let before = truth(&s);
        run(&mut s, "feature.loft", Value::Null).unwrap();
        let d = doc(&s);
        assert!(
            d.feature_tool.as_ref().is_some_and(|t| t.begun()),
            "its step open"
        );
        assert!(d.curves_tweak());
        // the held curves' points show: two lines, their ends
        let points = d.tweak_points();
        assert!(!points.is_empty());
        let (item, p) = points
            .iter()
            .find(|(i, _)| matches!(i, SketchItem::Point { geo, pos: PointPos::End } if *geo == ids[1]))
            .copied()
            .expect("the second line's end");
        let (x, y) = screen(&s, p);
        assert_eq!(s.curves_tweak_at(x, y, W, H), Some(item));
        assert!(s.curves_tweak_hover(x, y, W, H));
        assert_eq!(doc(&s).editor.as_ref().unwrap().hover, Some(item));
        // dragged: moves go out inside the tool's step
        assert!(s.curves_tweak_begin(item, x, y, W, H));
        s.curves_tweak_to(x + 40.0, y - 30.0, W, H, Mods::default());
        s.settle();
        s.curves_tweak_to(x + 60.0, y - 40.0, W, H, Mods::default());
        s.settle();
        s.curves_tweak_end();
        s.settle();
        let d = doc(&s);
        assert!(d.curves_gesture.is_none(), "no transaction of its own");
        assert!(d.curves_tweaked.is_some());
        assert!(d.feature_tool.is_some(), "the tool still open");
        assert_ne!(truth(&s), before, "the curve moved");
        // Cancel: the curve back, said
        run(&mut s, "feature.cancel", Value::Null).unwrap();
        s.settle();
        let d = doc(&s);
        assert!(d.feature_tool.is_none());
        assert!(d.curves_tweaked.is_none());
        assert_eq!(truth(&s), before, "the curve where it was");
        assert_eq!(
            s.status_text().as_ref().map(|(m, _)| m.as_str()),
            Some("Cancelled. The curve was not changed.")
        );
    }

    /// Every curve of the Curves selected, their ids.
    fn select_all_curves(s: &mut AppState) -> Vec<GeoId> {
        let d = doc(s);
        let curves = d.free_curves().unwrap().clone();
        let ids: Vec<GeoId> = d
            .editor
            .as_ref()
            .unwrap()
            .model
            .state
            .geometry
            .iter()
            .map(|g| g.id)
            .collect();
        for (k, id) in ids.iter().enumerate() {
            run(
                s,
                "selection.set",
                json!({"object": curves.as_str(), "element": format!("Geo{}", id.0), "extend": k > 0}),
            )
            .unwrap();
        }
        ids
    }

    fn line(shape: &cad_protocol::sketch::SpaceShape) -> ([f64; 3], [f64; 3]) {
        match shape {
            cad_protocol::sketch::SpaceShape::Line { start, end } => (*start, *end),
            other => panic!("{other:?}"),
        }
    }

    fn near3(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-6)
    }

    fn key(s: &mut AppState, text: &str) {
        for c in text.chars() {
            assert!(s.curves_move_key("", Some(c)), "{c}");
        }
    }

    #[test]
    #[ignore = "draft: a start finishes what is armed; this changes at its hardening"]
    fn several_curves_turn_about_their_middle_as_one_step() {
        let mut s = free_part();
        select_all_curves(&mut s);
        run(&mut s, "transform.rotate", Value::Null).unwrap();
        let d = doc(&s);
        let m = d.curves_move.as_ref().expect("Rotate Curves runs");
        assert_eq!(m.how, crate::curves_move::How::Rotate);
        assert_eq!(m.centre, glam::DVec3::new(20.0, 10.0, 0.0));
        let (owner, g) = crate::gizmo_use::current(d).unwrap();
        assert_eq!(owner, crate::gizmo_use::Owner::Curves);
        assert_eq!(g.rings, [true; 3]);
        // another tool waits for it
        assert_eq!(
            run(&mut s, "feature.loft", Value::Null),
            Err(crate::app_state::FINISH_FIRST.into())
        );
        // 90 about Z, typed, then Enter
        key(&mut s, "90");
        assert!(s.curves_move_key("enter", None));
        s.settle();
        let d = doc(&s);
        assert!(d.curves_move.is_none());
        let after = truth(&s);
        let (a, b) = line(&after[0]);
        assert!(
            near3(a, [30.0, -10.0, 0.0]) && near3(b, [30.0, 30.0, 0.0]),
            "{a:?} {b:?}"
        );
        assert_eq!(first_undo(&s), "Rotate Curves");
        // both still selected
        assert_eq!(doc(&s).curves_selected().len(), 2);
    }

    fn moving(s: &AppState) -> crate::curves_move::CurvesMove {
        doc(s).curves_move.clone().expect("it runs")
    }

    /// X, Y, Z, Shift and one, G and S:
    /// the pointer drives the Curves' gizmo with no button held, a click
    /// sets it there with the session open, Esc puts it back, another key
    /// takes it over from where it began.
    #[test]
    fn a_key_has_the_pointer_drive_the_curves_gizmo() {
        use glam::DVec3;
        let mut s = free_part();
        select_all_curves(&mut s);
        run(&mut s, "transform.move", Value::Null).unwrap();
        let c = moving(&s).centre;
        let px = |s: &AppState, p: DVec3| doc(s).camera.project(p, W, H).unwrap();
        let drive = |s: &mut AppState, from: DVec3, to: DVec3| {
            let (x, y) = px(s, from);
            s.gizmo_drive_to(x, y, W, H, false);
            let (x, y) = px(s, to);
            s.gizmo_drive_to(x, y, W, H, false);
        };
        // X: along X alone
        run(&mut s, "transform.drive_x", Value::Null).unwrap();
        assert!(s.gizmo_driving());
        drive(&mut s, c + DVec3::X * 5.0, c + DVec3::X * 15.0);
        let shift = moving(&s).values.shift;
        assert!((shift - DVec3::X * 10.0).length() < 1e-6, "{shift:?}");
        // Y takes it over from where X began: along Y alone
        run(&mut s, "transform.drive_y", Value::Null).unwrap();
        let (x, y) = px(&s, c + DVec3::new(5.0, 8.0, 0.0));
        s.gizmo_drive_to(x, y, W, H, false);
        let shift = moving(&s).values.shift;
        assert!(
            shift.x.abs() < 1e-6 && shift.z.abs() < 1e-6 && shift.y > 1.0,
            "{shift:?}"
        );
        // Esc: back where the drive began, the session open
        assert!(s.curves_move_key("escape", None));
        assert!(!s.gizmo_driving());
        assert_eq!(moving(&s).values.shift, DVec3::ZERO);
        // G, then a click: set there, still open
        run(&mut s, "transform.drive_free", Value::Null).unwrap();
        drive(&mut s, c, c + DVec3::new(4.0, 3.0, 0.0));
        assert!(s.gizmo_drive_click());
        let shift = moving(&s).values.shift;
        assert!(shift.length() > 1.0, "{shift:?}");
        let (x, y) = px(&s, c);
        s.gizmo_drive_to(x, y, W, H, false);
        assert_eq!(moving(&s).values.shift, shift, "set there");
        // S is Scale's; Enter keeps it
        assert!(run(&mut s, "transform.drive_uniform", Value::Null).is_err());
        assert!(s.curves_move_key("enter", None));
        s.settle();
        assert_eq!(first_undo(&s), "Move Curves");

        // Scale: X along X alone, Uniform off; Shift and X along Y and Z
        select_all_curves(&mut s);
        run(&mut s, "feature.scale", Value::Null).unwrap();
        let c = moving(&s).centre;
        run(&mut s, "transform.drive_x", Value::Null).unwrap();
        assert!(!moving(&s).uniform);
        drive(&mut s, c + DVec3::X * 2.0, c + DVec3::X * 5.0);
        let k = moving(&s).values.scale;
        assert!((k - DVec3::new(2.5, 1.0, 1.0)).length() < 1e-6, "{k:?}");
        // Esc, then Shift and X fresh
        assert!(s.curves_move_key("escape", None));
        assert_eq!(moving(&s).values.scale, DVec3::ONE);
        run(&mut s, "transform.drive_yz", Value::Null).unwrap();
        drive(&mut s, c + DVec3::Y, c + DVec3::Y * 3.0);
        let k = moving(&s).values.scale;
        assert!((k - DVec3::new(1.0, 3.0, 3.0)).length() < 1e-6, "{k:?}");
        // Rotate turns about an axis, never in a plane
        assert!(s.curves_move_key("escape", None));
        assert!(s.curves_move_key("escape", None));
        select_all_curves(&mut s);
        run(&mut s, "transform.rotate", Value::Null).unwrap();
        assert!(run(&mut s, "transform.drive_yz", Value::Null).is_err());
        run(&mut s, "transform.drive_free", Value::Null).unwrap();
        assert!(s.gizmo_driving());
    }

    #[test]
    fn orientation_and_pivot_say_where_it_turns_and_the_next_starts_so() {
        use crate::transform_frame::{Orientation, Pivot};
        use glam::DVec3;
        let mut s = free_part();
        select_all_curves(&mut s);
        run(&mut s, "transform.rotate", Value::Null).unwrap();
        // its own keys while it runs (W, V and Alt+V)
        assert_eq!(s.key_context(), cad_commands::TRANSFORM_TOOL);
        for (k, id) in [
            ("w", "transform.orientation"),
            ("v", "transform.place_pivot"),
            ("alt-v", "transform.clear_pivot"),
        ] {
            assert_eq!(s.key_command(k).as_deref(), Some(id), "{k}");
        }
        assert_eq!(moving(&s).centre, DVec3::new(20.0, 10.0, 0.0));
        run(&mut s, "transform.pivot", json!({"to": "median"})).unwrap();
        assert_eq!(moving(&s).centre, DVec3::new(30.0, 5.0, 0.0));
        run(&mut s, "transform.pivot", json!({"to": "active"})).unwrap();
        assert_eq!(moving(&s).centre, DVec3::new(40.0, 10.0, 0.0));
        // W: World to Normal, the last selected line's way
        run(&mut s, "transform.orientation", Value::Null).unwrap();
        let m = moving(&s);
        assert_eq!(m.choice.orientation, Orientation::Normal);
        assert!((m.axes[2] - DVec3::Y).length() < 1e-9);
        let (_, g) = crate::gizmo_use::current(doc(&s)).unwrap();
        assert!((g.axes[2] - DVec3::Y).length() < 1e-9);
        // a quarter turn about the line, typed
        key(&mut s, "90");
        assert!(s.curves_move_key("enter", None));
        s.settle();
        let (a, b) = line(&truth(&s)[0]);
        assert!(
            near3(a, [40.0, 0.0, 40.0]) && near3(b, [40.0, 0.0, 0.0]),
            "{a:?} {b:?}"
        );
        // the next starts as this one left them
        run(&mut s, "transform.rotate", Value::Null).unwrap();
        let m = moving(&s);
        assert_eq!(m.choice.orientation, Orientation::Normal);
        assert_eq!(m.choice.pivot, Pivot::Active);
        // Alt+V with nothing placed says so
        assert!(run(&mut s, "transform.clear_pivot", Value::Null).is_err());
        // V waits for a click; Esc stops waiting, then cancels
        run(&mut s, "transform.place_pivot", Value::Null).unwrap();
        assert!(s.curves_pivot_placing());
        assert!(s.curves_move_key("escape", None));
        assert!(!s.curves_pivot_placing() && s.curves_moving());
    }

    #[test]
    fn tab_goes_from_x_to_y_and_each_goes_along_its_axis() {
        let mut s = free_part();
        select_all_curves(&mut s);
        run(&mut s, "transform.move", Value::Null).unwrap();
        run(&mut s, "curves.transform_type", json!({"field": "x"})).unwrap();
        // the field opens on what it says now, typed over
        assert!(s.curves_move_key("backspace", None));
        key(&mut s, "5");
        assert!(s.curves_move_key("tab", None));
        let m = moving(&s);
        assert_eq!(m.field, crate::curves_move::Field::Axis(1));
        assert!(
            (m.values.shift.x - 5.0).abs() < 1e-9,
            "{:?}",
            m.values.shift
        );
        assert!(s.curves_move_key("backspace", None));
        key(&mut s, "2");
        assert!(s.curves_move_key("enter", None));
        s.settle();
        let (a, _) = line(&truth(&s)[0]);
        assert!(near3(a, [5.0, 2.0, 0.0]), "{a:?}");
    }

    #[test]
    #[ignore = "draft: a selection is a step of Undo in Freeform; this changes at its hardening"]
    fn esc_puts_them_back_and_sends_nothing() {
        let mut s = free_part();
        let before = truth(&s);
        let undo = first_undo(&s);
        select_all_curves(&mut s);
        run(&mut s, "transform.move", Value::Null).unwrap();
        // the arrow along Z dragged up
        let (x, y) = s
            .gizmo_handle_px(
                crate::gizmo_use::Named::Handle(cad_render::gizmo::Handle::Arrow(2)),
                W,
                H,
            )
            .unwrap();
        assert!(s.gizmo_press(x, y, W, H));
        s.gizmo_drag_to(x, y - 80.0, W, H, false);
        s.gizmo_release();
        let d = doc(&s);
        let m = d.curves_move.as_ref().unwrap();
        assert!(m.values.shift.z > 1.0, "{:?}", m.values.shift);
        // the editor shows them moved; the engine has heard nothing
        let shown = d
            .editor
            .as_ref()
            .unwrap()
            .space
            .as_ref()
            .unwrap()
            .truth
            .clone();
        let (a, _) = line(&shown.space.as_ref().unwrap().geometry[0]);
        assert!(a[2] > 1.0);
        assert!(s.gizmo_label().is_none(), "no drag under way");
        // a digit opens its field; Esc drops it, Esc again puts them back
        key(&mut s, "5");
        assert!(s.curves_move_key("escape", None));
        assert!(doc(&s).curves_move.is_some());
        assert!(s.curves_move_key("escape", None));
        s.settle();
        let d = doc(&s);
        assert!(d.curves_move.is_none());
        assert_eq!(truth(&s), before);
        let shown = d
            .editor
            .as_ref()
            .unwrap()
            .space
            .as_ref()
            .unwrap()
            .truth
            .clone();
        assert_eq!(shown.space.as_ref().unwrap().geometry, before);
        assert_eq!(first_undo(&s), undo, "no step");
    }

    #[test]
    fn duplicate_copies_in_place_and_selects_the_copies() {
        let mut s = free_part();
        let ids = select_all_curves(&mut s);
        run(&mut s, "transform.duplicate", Value::Null).unwrap();
        // nothing to drag or type
        assert!(doc(&s).curves_move.is_none());
        s.settle();
        let after = truth(&s);
        assert_eq!(after.len(), ids.len() * 2);
        // each copy where its original is
        for k in 0..ids.len() {
            let ((a, b), (c, d)) = (line(&after[k]), line(&after[ids.len() + k]));
            assert!(near3(a, c) && near3(b, d), "{k}");
        }
        assert_eq!(first_undo(&s), "Duplicate Curves");
        let picked = doc(&s).curves_selected();
        assert_eq!(picked.len(), ids.len());
        assert!(
            picked
                .iter()
                .all(|i| matches!(i, SketchItem::Edge { geo } if geo.0 >= ids.len() as i32)),
            "{picked:?}"
        );
    }

    #[test]
    fn scale_on_the_curves_scales_them_by_its_circle() {
        let mut s = free_part();
        select_all_curves(&mut s);
        run(&mut s, "feature.scale", Value::Null).unwrap();
        let d = doc(&s);
        assert!(d.feature_tool.is_none(), "not Scale Bodies");
        let (_, g) = crate::gizmo_use::current(d).unwrap();
        assert!(g.scale);
        let (x, y) = s
            .gizmo_handle_px(
                crate::gizmo_use::Named::Handle(cad_render::gizmo::Handle::Scale),
                W,
                H,
            )
            .unwrap();
        let (cx, cy) = doc(&s).camera.project(g.centre, W, H).unwrap();
        assert!(s.gizmo_press(x, y, W, H));
        // twice as far out
        s.gizmo_drag_to(cx + (x - cx) * 2.0, cy + (y - cy) * 2.0, W, H, false);
        assert_eq!(s.gizmo_label().as_deref(), Some("×2"));
        s.gizmo_release();
        // a right-click in the view is OK
        s.right_click();
        s.settle();
        let after = truth(&s);
        let (a, b) = line(&after[0]);
        assert!(
            near3(a, [-20.0, -10.0, 0.0]) && near3(b, [60.0, -10.0, 0.0]),
            "{a:?} {b:?}"
        );
        assert_eq!(first_undo(&s), "Scale Curves");
    }

    #[test]
    fn several_selected_drag_together_by_their_gizmo() {
        let mut s = free_part();
        select_all_curves(&mut s);
        let d = doc(&s);
        let (owner, g) = crate::gizmo_use::current(d).unwrap();
        assert_eq!(owner, crate::gizmo_use::Owner::Sketch);
        assert_eq!(g.centre, glam::DVec3::new(20.0, 10.0, 0.0));
        let (x, y) = s
            .gizmo_handle_px(
                crate::gizmo_use::Named::Handle(cad_render::gizmo::Handle::Arrow(2)),
                W,
                H,
            )
            .unwrap();
        assert!(s.gizmo_press(x, y, W, H));
        s.gizmo_drag_to(x, y - 60.0, W, H, false);
        s.settle();
        s.gizmo_release();
        s.settle();
        let after = truth(&s);
        let (a, b) = line(&after[0]);
        let (c, d) = line(&after[1]);
        // all of them up as far
        assert!(a[2] > 1.0, "{a:?}");
        for p in [b, c, d] {
            assert!((p[2] - a[2]).abs() < 1e-6, "{p:?} {a:?}");
        }
    }

    /// A relation of the Curves that cannot
    /// be read (a point on a control point's circle, which in space has no
    /// plane) froze them all, unseen and with no way out. Now the rest still
    /// moves, the verdict opens the Curves' details, and Delete What Cannot
    /// Hold takes it out as one step.
    #[test]
    fn a_relation_that_cannot_hold_freezes_nothing_and_goes_in_one_click() {
        use cad_protocol::sketch::{ConstraintKind, GeoRef, SolveStatus, SpaceShape, pending_geo};
        let mut s = free_part();
        let second = doc(&s).editor.as_ref().unwrap().model.state.geometry[1].id;
        let e = s.active_mut().unwrap().editor.as_mut().unwrap();
        e.send_batch(
            StepName::plain("Handle"),
            vec![
                SketchOp::OnPlane { plane: None },
                SketchOp::AddSpace {
                    shape: SpaceShape::Circle {
                        center: [80.0, 0.0, 0.0],
                        radius: 1.0,
                    },
                    construction: true,
                },
                SketchOp::AddConstraint {
                    kind: ConstraintKind::PointOnCurve,
                    first: GeoRef {
                        geo: second,
                        pos: PointPos::End,
                    },
                    second: Some(GeoRef {
                        geo: pending_geo(0),
                        pos: PointPos::None,
                    }),
                    third: None,
                    value: None,
                    driving: true,
                    picked_first: None,
                },
            ],
            None,
        );
        s.after_sketch_input();
        s.settle();
        let solve = |s: &AppState| doc(s).editor.as_ref().unwrap().model.state.solve.clone();
        assert_eq!(solve(&s).status, SolveStatus::Malformed, "{:?}", solve(&s));
        // the rest still drags
        let before = truth(&s);
        drag_point(&mut s, true);
        assert_ne!(truth(&s)[0], before[0], "the first line's start moved");
        // the verdict's click: the Curves' details, not a refusal
        run(&mut s, "sketch.details", Value::Null).unwrap();
        assert!(doc(&s).curves_details && s.show_properties);
        // Delete What Cannot Hold: one step, the Curves solve again
        run(&mut s, "sketch.delete_failing", Value::Null).unwrap();
        s.settle();
        assert_eq!(solve(&s).status, SolveStatus::Ok, "{:?}", solve(&s));
        assert_eq!(first_undo(&s), "Remove Conflicts");
    }
}
