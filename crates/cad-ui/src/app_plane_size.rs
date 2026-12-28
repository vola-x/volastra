//! A reference plane's size. A plane nobody sized is drawn
//! round what the part shows, seen along its normal, and never smaller
//! than the standard square (`overlays::fitted_rect`), so a part metres
//! tall has planes that cover it; one whose corners were dragged keeps
//! where they were left (`OpenDocument::plane_rects`), view state as Hide
//! and Show's are: saved with the part's view, a step of its Undo.
//!
//! Its corners show as handles on the plane hovered or selected, in the
//! part with nothing open. A press on one drags
//! that corner over the plane, the opposite one held; each move is a live
//! `plane.resize` and the release one more, the step. A click on a handle
//! selects its plane; a double-click puts its size back to suit the part.
//! Every place a plane is drawn, picked, labelled or zoomed to asks its
//! size here (`plane_rect`, `plane_quad`). A child module of `app_state`
//! (declared there).

use super::*;
use cad_render::overlays as ov;
use cad_words::ui::app_plane_size as words;
use serde_json::json;

/// How near a plane's corner handle the pointer takes it, px.
pub const PLANE_HANDLE_PX: f64 = 8.0;

/// The farthest a plane reaches from its origin, mm (10 km): a corner
/// dragged toward the horizon of a plane seen nearly edge-on stops there.
const FARTHEST: f64 = 1.0e7;

/// A plane's corner being dragged (`AppState::plane_corner_press`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlaneDrag {
    pub plane: ObjectName,
    /// The corner it is dragged by now (`overlays::rect_quad`'s order).
    pub corner: usize,
    /// The opposite corner, held where it was, in the plane's axes.
    pub fixed: [f64; 2],
}

/// Whether a size read from a file or a script is one a plane can be
/// drawn at: finite, within reach, its corners in order.
pub fn sound(r: &PlaneRect) -> bool {
    r.iter().all(|v| v.is_finite() && v.abs() <= FARTHEST) && r[0] < r[2] && r[1] < r[3]
}

impl OpenDocument {
    /// What a plane nobody sized is drawn round: the part's box as it
    /// shows.
    pub fn plane_fit_bounds(&self) -> Option<(DVec3, DVec3)> {
        self.scene.bounds().map(|[lo, hi]| {
            (
                DVec3::from_array(lo.map(f64::from)),
                DVec3::from_array(hi.map(f64::from)),
            )
        })
    }

    /// Where a plane is drawn in its own axes, mm: where its corners were
    /// dragged, else round the part (`overlays::fitted_rect`).
    pub fn plane_rect(&self, plane: &RefPlane) -> PlaneRect {
        self.plane_rect_in(plane, self.plane_fit_bounds())
    }

    /// [`Self::plane_rect`] with the part's box found once for every
    /// plane.
    pub fn plane_rect_in(&self, plane: &RefPlane, bounds: Option<(DVec3, DVec3)>) -> PlaneRect {
        match self.plane_rects.get(&plane.name) {
            Some(r) => *r,
            None => ov::fitted_rect(&plane.frame.map(DVec3::from_array), bounds),
        }
    }

    /// A plane's rectangle in the world, corners counter-clockwise in its
    /// own axes (`overlays::rect_quad`).
    pub fn plane_quad(&self, plane: &RefPlane) -> [DVec3; 4] {
        self.plane_quad_in(plane, self.plane_fit_bounds())
    }

    pub fn plane_quad_in(&self, plane: &RefPlane, bounds: Option<(DVec3, DVec3)>) -> [DVec3; 4] {
        ov::rect_quad(
            &plane.frame.map(DVec3::from_array),
            &self.plane_rect_in(plane, bounds),
        )
    }

    /// Round the planes drawn, else the standard square: what Zoom to Fit
    /// shows of a part with nothing in it yet.
    pub fn planes_bounds(&self) -> (DVec3, DVec3) {
        let corners: Vec<DVec3> = self
            .drawn_planes()
            .into_iter()
            .flat_map(|(_, quad)| quad)
            .collect();
        match corners.first() {
            Some(&first) => corners
                .iter()
                .fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p))),
            None => {
                let h = ov::PLANE_HALF_SIZE;
                (DVec3::splat(-h), DVec3::splat(h))
            }
        }
    }

    /// The planes whose corners drag to size them now: the one hovered
    /// and those selected, in the part with nothing open; and the one being dragged.
    pub fn sizable_planes(&self) -> Vec<&RefPlane> {
        if !matches!(self.mode, Mode::Model)
            || self.session().is_some()
            || self.feature_tool.is_some()
            || self.assembly.is_some()
            // the Reference Image tool's corners are the image's
            || self.ref_image_tool.is_some()
        {
            return vec![];
        }
        self.all_planes()
            .iter()
            .filter(|p| {
                let name = &p.name;
                self.plane_drawn(name)
                    && (self.hover.as_ref() == Some(name)
                        || self
                            .selection
                            .items
                            .iter()
                            .any(|i| i.element.is_none() && &i.object == name)
                        || self.plane_drag.as_ref().is_some_and(|g| &g.plane == name))
            })
            .collect()
    }

    /// The corner handle under (`px`, `py`) of a `w` x `h` view, of a plane
    /// whose handles show (`sizable_planes`): the plane and which corner,
    /// the nearest.
    pub fn plane_corner_at(&self, px: f64, py: f64, w: f64, h: f64) -> Option<(ObjectName, usize)> {
        let bounds = self.plane_fit_bounds();
        let mut best: Option<(f64, &ObjectName, usize)> = None;
        for plane in self.sizable_planes() {
            for (k, p) in self.plane_quad_in(plane, bounds).into_iter().enumerate() {
                let Some((x, y)) = self.camera.project(p, w, h) else {
                    continue;
                };
                let far = (x - px).hypot(y - py);
                if far <= PLANE_HANDLE_PX && best.is_none_or(|b| far < b.0) {
                    best = Some((far, &plane.name, k));
                }
            }
        }
        best.map(|(_, name, k)| (name.clone(), k))
    }
}

impl AppState {
    /// A press on a plane's corner handle: its drag begins, nothing
    /// changed yet. False where the press is on none.
    pub fn plane_corner_press(&mut self, px: f64, py: f64, w: f64, h: f64) -> bool {
        let Some(d) = self.active_mut() else {
            return false;
        };
        let Some((plane, corner)) = d.plane_corner_at(px, py, w, h) else {
            return false;
        };
        let Some(rect) = d.plane_of(&plane).map(|p| d.plane_rect(p)) else {
            return false;
        };
        let fixed = ov::opposite_corner(&rect, corner);
        d.plane_drag = Some(PlaneDrag {
            plane,
            corner,
            fixed,
        });
        true
    }

    /// The pointer moved with a corner held: the corner follows it over
    /// the plane, the opposite one held (`overlays::rect_dragged`), the
    /// plane never narrower than two handles side by side.
    pub fn plane_corner_drag_to(&mut self, px: f64, py: f64, w: f64, h: f64) {
        let Some(d) = self.active_mut() else {
            return;
        };
        let Some(g) = d.plane_drag.clone() else {
            return;
        };
        let Some([o, x, y, n]) = d.plane_frame(&g.plane) else {
            return;
        };
        let Some(hit) = d.camera.pick_plane(px, py, w, h, o, n) else {
            return;
        };
        let to = [(hit - o).dot(x), (hit - o).dot(y)].map(|v| v.clamp(-FARTHEST, FARTHEST));
        let min = 2.0 * PLANE_HANDLE_PX * d.camera.units_per_pixel(h);
        let (rect, corner) = ov::rect_dragged(g.fixed, to, min);
        if let Some(g) = &mut d.plane_drag {
            g.corner = corner;
        }
        self.run(
            "plane.resize",
            json!({ "plane": g.plane.to_string(), "rect": rect, "live": true }),
        );
    }

    /// The corner let go: the size it was dragged to kept, one step of the
    /// part's Undo. Not moved, a click on its plane, which selects it; the
    /// second of a double-click puts its size back to suit the part.
    pub fn plane_corner_release(&mut self, moved: bool, clicks: usize, extend: bool) {
        let Some(g) = self.active_mut().and_then(|d| d.plane_drag.take()) else {
            return;
        };
        let plane = g.plane.to_string();
        if moved {
            let rect = self
                .active()
                .and_then(|d| d.plane_rects.get(&g.plane).copied());
            if let Some(rect) = rect {
                self.run("plane.resize", json!({ "plane": plane, "rect": rect }));
            }
            // nothing left waiting for a step that will not come (the
            // last refused, the drag never meeting its plane)
            if let Some(d) = self.active_mut() {
                d.plane_resize_before = None;
            }
        } else if clicks >= 2 {
            self.run("plane.resize", json!({ "plane": plane, "rect": null }));
        } else {
            self.run(
                "selection.set",
                json!({ "object": plane, "extend": extend }),
            );
        }
    }

    /// `plane.resize {plane, rect: [x0, y0, x1, y1] | null, live?}`: where
    /// a plane is drawn in its own axes, mm, or (null) back to suit the
    /// part. Live (a drag's move) it shows at once and the step waits for
    /// the last, which is one step of the part's Undo from before the
    /// first, as Hide's is (`keep_shown`).
    pub(crate) fn plane_resize(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        let name = args
            .get("plane")
            .and_then(Value::as_str)
            .map(ObjectName::from)
            .ok_or(cad_words::Text::from(words::SAY_WHICH_PLANE_TO_RESIZE))?;
        if d.plane_of(&name).is_none() {
            return Err(words::there_is_no_plane_name(&name));
        }
        let rect = match args.get("rect") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                serde_json::from_value::<PlaneRect>(v.clone())
                    .ok()
                    .filter(sound)
                    .ok_or(cad_words::Text::from(words::A_PLANES_SIZE_IS_X0_Y0))?,
            ),
        };
        if d.plane_resize_before.is_none() {
            d.plane_resize_before = Some(d.shown_now());
        }
        match rect {
            Some(r) => d.plane_rects.insert(name, r),
            None => d.plane_rects.remove(&name),
        };
        let live = args.get("live").and_then(Value::as_bool) == Some(true);
        if !live && let Some(before) = d.plane_resize_before.take() {
            self.keep_shown(before, words::RESIZE_PLANE);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> AppState {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s
    }

    fn run(s: &mut AppState, id: &str, args: Value) {
        let spec = s.commands.get(id).unwrap().id;
        s.execute(spec, args).unwrap();
    }

    fn top(s: &AppState) -> RefPlane {
        let d = s.active().unwrap();
        d.plane_of(d.plane_object(OriginPlane::Top).unwrap())
            .unwrap()
            .clone()
    }

    /// A plane nobody sized is the standard square on an
    /// empty part, and grows to cover a part metres tall when it shows.
    #[test]
    fn a_plane_nobody_sized_suits_the_part() {
        let mut s = state();
        let plane = top(&s);
        assert_eq!(s.active().unwrap().plane_rect(&plane), ov::STANDARD_RECT);
        let mut shape = TessellatedShape::default();
        shape.positions = vec![[0.0, 0.0, 0.0], [2000.0, 0.0, 0.0], [0.0, 800.0, 3000.0]].into();
        shape.normals = vec![[0.0, 0.0, 1.0]; 3].into();
        shape.indices = vec![0, 1, 2];
        shape.result.faces = vec![cad_protocol::methods::shape::FaceRange {
            element: cad_core::ElementName("Face1".into()),
            start: 0,
            count: 3,
            made_by: None,
            opens: None,
            body: None,
            kind: None,
        }];
        // the engine's box of it, which the view's bounds read
        shape.result.bbox = [[0.0, 0.0, 0.0], [2000.0, 800.0, 3000.0]];
        let d = s.active_mut().unwrap();
        d.scene.upsert(&ObjectName::from("Big"), &shape);
        let r = d.plane_rect(&plane);
        assert!(r[2] >= 2000.0 && r[3] >= 800.0, "covers it: {r:?}");
        assert!(r[0] <= -50.0 && r[1] <= -50.0, "and its origin: {r:?}");
    }

    /// A corner dragged in the view: shown under the pointer, the opposite
    /// held; one step of Undo, which puts the plane back as it suited the
    /// part; a click inside the new size still picks the plane; a saved
    /// view takes the size, and an older one none.
    #[test]
    fn a_corner_dragged_resizes_the_plane_and_undoes() {
        let mut s = state();
        let (w, h) = (1200.0, 900.0);
        let plane = top(&s);
        let name = plane.name.clone();
        let at = |s: &AppState, p: DVec3| s.active().unwrap().camera.project(p, w, h).unwrap();
        // no handles until it is hovered or selected
        let (cx, cy) = at(&s, DVec3::new(50.0, 50.0, 0.0));
        assert!(!s.plane_corner_press(cx, cy, w, h));
        run(
            &mut s,
            "selection.set",
            json!({ "object": name.to_string() }),
        );
        assert_eq!(
            s.active().unwrap().plane_corner_at(cx + 3.0, cy, w, h),
            Some((name.clone(), 2))
        );
        assert!(s.plane_corner_press(cx, cy, w, h));
        let (tx, ty) = at(&s, DVec3::new(300.0, 120.0, 0.0));
        s.plane_corner_drag_to(tx, ty, w, h);
        let r = s.active().unwrap().plane_rect(&plane);
        assert!(
            (r[2] - 300.0).abs() < 1e-6 && (r[3] - 120.0).abs() < 1e-6,
            "{r:?}"
        );
        assert_eq!([r[0], r[1]], [-50.0, -50.0], "the opposite corner held");
        assert!(
            s.active().unwrap().plane_resize_before.is_some(),
            "live: no step yet"
        );
        s.plane_corner_release(true, 1, false);
        s.settle();
        let d = s.active().unwrap();
        assert!(d.plane_drag.is_none() && d.plane_resize_before.is_none());
        assert_eq!(
            d.state.undo.first().map(String::as_str),
            Some("Resize Plane")
        );
        assert!(
            !crate::app_state::AppState::part_unsaved(d),
            "what shows is display-only"
        );
        // picked where it reaches now, past the old square
        let (px, py) = at(&s, DVec3::new(250.0, 100.0, 0.0));
        assert_eq!(s.plane_at(px, py, w, h), Some(name.clone()));
        // saved with the view, and put back by it
        let view = crate::files::PartView::of(s.active().unwrap());
        assert_eq!(view.plane_sizes.get(name.as_str()), Some(&r));
        run(&mut s, "edit.undo", Value::Null);
        s.settle();
        assert_eq!(
            s.active().unwrap().plane_rect(&plane),
            ov::STANDARD_RECT,
            "Undo: as it suited the part"
        );
        view.apply(s.active_mut().unwrap());
        assert_eq!(s.active().unwrap().plane_rect(&plane), r);
        // a double-click on a handle: back to suit the part, a step too
        run(
            &mut s,
            "plane.resize",
            json!({ "plane": name.to_string(), "rect": null }),
        );
        assert_eq!(s.active().unwrap().plane_rect(&plane), ov::STANDARD_RECT);
        let resize = s.commands.get("plane.resize").unwrap().id;
        let backwards = json!({ "plane": name.to_string(), "rect": [10, 0, -10, 5] });
        assert!(
            s.execute(resize, backwards).is_err(),
            "corners out of order"
        );
    }
}
