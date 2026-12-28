//! A plane, an axis or a point of the part selected from the Features tree
//! or the Outliner while a sketch is open: taken as a click
//! on an edge of the model in the view is, to select, dimension, relate or
//! project, as the sketch sees it (`cad_sketch::datum`): a plane the
//! line where it crosses the sketch, an axis the line it projects to (a
//! point where it is square to the sketch), a point its projection. One seen
//! as the sketch's own origin is that origin, which the sketch has already.
//! A child module of `app_state` (declared there).

use super::*;
use cad_sketch::datum::{self, Datum, Unseen};
use cad_words::ui::app_datum_rows as words;

impl AppState {
    /// A plane's, an axis's or a point's row clicked while a 2D sketch is
    /// open, `extend` adding it to what is selected: taken by the sketch as
    /// [`Editor::take_row`] takes it, lit in the tree while the sketch has
    /// it selected. One made after the sketch, or a plane parallel to it,
    /// is refused with a sentence. `false` when `name` is no plane, axis or
    /// point, or the sketch is a 3D one, for the caller to try another way.
    pub(crate) fn pick_datum_row(&mut self, name: &ObjectName, extend: bool) -> bool {
        let Some(d) = self.active() else { return false };
        let Some(datum) = datum_of(d, name) else {
            return false;
        };
        let Some(s) = d.session() else { return false };
        let Some(open) = s.sketch.clone() else {
            return false;
        };
        if d.editor.as_ref().is_none_or(|e| e.space.is_some()) {
            return false;
        }
        let [o, x, y, n] = s.frame;
        let frame = datum::Frame {
            origin: o.to_array(),
            x: x.to_array(),
            y: y.to_array(),
            normal: n.to_array(),
        };
        // the part's own are before everything; a made one after the
        // sketch cannot be referred to, as the engine refuses it
        if let (Some(at), Some(here)) = (d.timeline_place(name), d.timeline_place(&open))
            && at > here
        {
            let label = d.label_of(name);
            self.say(words::label_is_made_after_this_sketch(&label), true);
            return true;
        }
        // one of the part's own axes lying in the sketch's plane is drawn
        // where the sketch sees it (`refgeom_view::draw`): lit there, short,
        // as a selected edge of the model is, not as the long line it is
        let lies_in = |at: [f64; 3], along: [f64; 3]| {
            let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            let off = [
                at[0] - frame.origin[0],
                at[1] - frame.origin[1],
                at[2] - frame.origin[2],
            ];
            dot(off, frame.normal).abs() < 1e-9 && dot(along, frame.normal).abs() < 1e-9
        };
        let drawn_here = crate::refgeom_view::is_standard_axis(d, name)
            && matches!(datum, Datum::Axis { origin, direction } if lies_in(origin, direction));
        let geometry = match datum::seen(datum, &frame) {
            Ok(g) => g,
            Err(Unseen::Parallel | Unseen::NotCrossing) => {
                self.say(words::THAT_PLANE_IS_PARALLEL_TO, true);
                return true;
            }
        };
        let at = point_on(&geometry);
        let Some(d) = self.active_mut() else {
            return true;
        };
        let Some(e) = d.editor.as_mut() else {
            return true;
        };
        let item = if datum::at_origin(&geometry) {
            Some(SketchItem::origin())
        } else {
            e.datum_item(name.clone(), geometry)
        };
        let Some(item) = item else { return true };
        let selecting = matches!(e.mode, crate::sketch_edit::EditMode::Select) && e.tool.is_none();
        let taken = e.take_row(item, at, extend);
        // the sketch's link to it where it has one is what it selected
        let item = cad_sketch::items::as_linked(&e.model, item);
        if taken && e.selection.contains(&item) {
            // the row lit while the sketch has it selected (`sync_lit`)
            if !e.seen.iter().any(|(i, ..)| *i == item) {
                e.seen
                    .push((item, name.clone(), ElementName(String::new())));
            }
            if drawn_here && !e.in_view.contains(&item) {
                e.in_view.push(item);
            }
            let row = SelectionItem {
                object: name.clone(),
                element: None,
            };
            // in place of what was picked when selecting; a dimension's or
            // a relation's first pick stays lit
            if selecting && !extend {
                d.selection.items.clear();
            }
            if !d.selection.items.contains(&row) {
                d.selection.items.push(row);
            }
        }
        self.after_sketch_input();
        true
    }
}

impl AppState {
    /// The part's own axis under the pointer in an open 2D sketch, drawn
    /// short at the origin (`refgeom_view::draw`), where `editor` has
    /// nothing under it (`free`: of the sketch, another sketch or the
    /// model): a click on it takes it as its row does
    /// ([`Self::pick_datum_row`]), to select it, dimension to it or relate
    /// to it, and it lights under the pointer. A tool's click places its
    /// point there as anywhere, and Automode Dimension with two picked
    /// places the dimension.
    pub(crate) fn sketch_axis_at(
        &self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        free: bool,
    ) -> Option<ObjectName> {
        let d = self
            .active()
            .filter(|d| free && matches!(d.mode, Mode::Sketch(_)))?;
        // a plane another part of the assembly offers, or the copy of one, by
        // its edge, an axis or a point; a point before the part's own axes,
        // which may run through it
        let theirs = self.theirs_at(x, y, w, h);
        if let Some((point, true)) = theirs {
            return Some(point);
        }
        crate::refgeom_view::at(d, x, y, w, h, false, true, &|| false)
            .filter(|name| crate::refgeom_view::is_standard_axis(d, name))
            .or_else(|| theirs.map(|(name, _)| name))
    }

    /// A row naming an element of the model (a curve in one of the
    /// Outliner's groups) clicked while a 2D sketch is open: the underlay's
    /// item for it, where the sketch sees it, taken as a click on it in the
    /// view takes it and lit where the view draws it. `false` when the
    /// sketch sees nothing of it, for the caller to try another way.
    pub(crate) fn pick_element_row(
        &mut self,
        name: &ObjectName,
        element: &ElementName,
        extend: bool,
    ) -> bool {
        let Some(d) = self.active_mut() else {
            return false;
        };
        let Some(e) = d.editor.as_mut().filter(|e| e.space.is_none()) else {
            return false;
        };
        let Some((k, u)) = e
            .model
            .underlay()
            .iter()
            .enumerate()
            .find(|(_, u)| &u.source.object == name && &u.source.element == element)
        else {
            return false;
        };
        let geo = cad_sketch::model::underlay_id(k);
        let at = point_on(&u.geometry);
        let item = match u.geometry {
            cad_sketch::Geometry::Point { .. } => SketchItem::Point {
                geo,
                pos: cad_sketch::PointPos::Start,
            },
            _ => SketchItem::Edge { geo },
        };
        e.take_row(item, at, extend);
        let item = cad_sketch::items::as_linked(&e.model, item);
        self.keep_lit(item, Some((name.clone(), element.clone())));
        self.after_sketch_input();
        true
    }
}

/// Whether a click of `editor` with nothing under it may take the part's own
/// axis drawn there ([`AppState::sketch_axis_at`]): selecting, a relation, or
/// Automode Dimension with fewer than two picked, in a 2D sketch.
pub(crate) fn takes_axis(editor: &Editor) -> bool {
    use crate::sketch_edit::EditMode;
    let picks = match &editor.mode {
        EditMode::Select | EditMode::Relation { .. } => true,
        EditMode::Dimension { picked } => picked.len() < 2,
        EditMode::Project | EditMode::Intersect { .. } => false,
    };
    picks && editor.space.is_none() && editor.tool.is_none()
}

/// The plane, axis or point of the part named `name`, where it is now: one
/// of the part's own or a made one; `None` for anything else.
pub(crate) fn datum_of(d: &OpenDocument, name: &ObjectName) -> Option<Datum> {
    let part = d.state.part.as_ref()?;
    // one another part of the assembly offers
    if super::interface::is_offered(name) {
        use cad_core::interface::InterfaceKind;
        let o = super::interface::in_view(d).find(|o| &o.name() == name)?;
        let [origin, _, _, normal] = o.frame()?.map(|v| v.to_array());
        return match o.row.kind {
            InterfaceKind::Plane => Some(Datum::Plane { origin, normal }),
            InterfaceKind::Axis => Some(Datum::Axis {
                origin,
                direction: normal,
            }),
            InterfaceKind::Point => Some(Datum::Point { at: origin }),
            InterfaceKind::Sketch | InterfaceKind::SpaceSketch | InterfaceKind::Surface => None,
        };
    }
    if let Some(p) = part.planes.iter().find(|p| &p.name == name) {
        return Some(Datum::Plane {
            origin: p.frame[0],
            normal: p.frame[3],
        });
    }
    if let Some(a) = part.axes.iter().find(|a| &a.name == name) {
        return Some(Datum::Axis {
            origin: a.origin,
            direction: a.direction,
        });
    }
    if let Some(p) = part.points.iter().find(|p| &p.name == name) {
        return Some(Datum::Point { at: p.at });
    }
    crate::refgeom_view::is_origin(d, name).then_some(Datum::Point { at: [0.0; 3] })
}

/// A point of what the sketch sees of a datum, for what a click there would
/// take: a third of the way along a line, clear of the middle, where the
/// sketch's own origin and the other axis cross the part's own axes.
fn point_on(g: &cad_sketch::Geometry) -> cad_sketch::Point2 {
    match g {
        cad_sketch::Geometry::Line { start, end } => [
            start[0] + (end[0] - start[0]) / 3.0,
            start[1] + (end[1] - start[1]) / 3.0,
        ],
        cad_sketch::Geometry::Point { at } => *at,
        _ => [0.0, 0.0],
    }
}
