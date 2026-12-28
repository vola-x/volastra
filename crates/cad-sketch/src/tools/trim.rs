//! Trim (Trim Entities), in four modes, each
//! a tool of its own in Trim's group of the sketch's tool dock, Power Trim
//! first:
//!
//! - Power Trim: drag across curves and each one crossed loses the piece
//!   between the crossings round where the stroke crossed it; or click a
//!   curve and that piece goes. A curve nothing crosses goes whole.
//! - Corner: click two curves and each is carried on or cut back to where
//!   they meet, keeping the side it was clicked on.
//! - Trim Away Inside: click two bounding curves, then each curve to trim
//!   loses what lies between them.
//! - Trim Away Outside: the same, each losing what lies beyond them.
//!
//! What goes shows struck out before the click. The tool stays for the
//! next; Esc lets go of the curves picked, then leaves.

use super::{Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, curve_at};
use crate::edit;
use cad_protocol::sketch::{GeoId, Geometry, Point2, SketchOp};
use cad_words::sketch::tools_trim as words;

/// What a click of Trim does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TrimMode {
    #[default]
    Power,
    Corner,
    Inside,
    Outside,
}

impl TrimMode {
    pub const ALL: [TrimMode; 4] = [
        TrimMode::Power,
        TrimMode::Corner,
        TrimMode::Inside,
        TrimMode::Outside,
    ];

    /// The command that starts Trim in this mode: Power Trim is Trim's
    /// own, T.
    pub fn command(self) -> &'static str {
        match self {
            TrimMode::Power => "sketch.trim",
            TrimMode::Corner => "sketch.trim_corner",
            TrimMode::Inside => "sketch.trim_inside",
            TrimMode::Outside => "sketch.trim_outside",
        }
    }

    pub fn from_command(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.command() == id)
    }

    /// Its name in commands (`sketch.trim_mode`).
    pub fn arg(self) -> &'static str {
        match self {
            TrimMode::Power => "power",
            TrimMode::Corner => "corner",
            TrimMode::Inside => "inside",
            TrimMode::Outside => "outside",
        }
    }

    pub fn from_arg(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.arg() == s)
    }

    /// The names, Corner's with Trim as Power Trim's has it: a
    /// tool's name in the palette and the dock, where "Corner" alone says
    /// nothing.
    pub fn title(self) -> &'static str {
        match self {
            TrimMode::Power => words::POWER_TRIM.text(),
            TrimMode::Corner => words::CORNER_TRIM.text(),
            TrimMode::Inside => words::TRIM_AWAY_INSIDE.text(),
            TrimMode::Outside => words::TRIM_AWAY_OUTSIDE.text(),
        }
    }
}

#[derive(Debug, Default)]
pub struct TrimTool {
    mode: TrimMode,
    cursor: Option<Point2>,
    /// The stroke so far: where it last was, and whether it has been
    /// dragged (a release then trims what it crossed).
    stroke: Option<(Point2, bool)>,
    /// Curves the stroke has crossed, and where.
    crossed: Vec<(GeoId, Point2)>,
    /// Corner: the first curve clicked, and where; Inside and Outside: the
    /// bounding curves.
    picks: Vec<(GeoId, Point2)>,
}

/// A curve the bounded modes and Corner take: any (one with ends for Corner).
fn takes(ctx: &ToolContext<'_>, geo: GeoId, corner: bool) -> bool {
    match ctx.model.geometry(geo).map(|g| &g.geometry) {
        Some(Geometry::Point { .. }) | None => false,
        Some(g) => !corner || edit::has_ends(g),
    }
}

impl TrimTool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Trim started in `mode` (its command's).
    pub fn with_mode(mode: TrimMode) -> Self {
        Self {
            mode,
            ..Self::default()
        }
    }

    pub fn mode(&self) -> TrimMode {
        self.mode
    }

    fn picked(&self, ctx: &ToolContext<'_>) -> Vec<Preview> {
        self.picks
            .iter()
            .filter_map(|(g, _)| ctx.model.geometry(*g))
            .map(|g| Preview::Geometry {
                geometry: g.geometry.clone(),
                construction: g.construction,
            })
            .collect()
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        match self.mode {
            TrimMode::Power => self.power_output(ctx),
            TrimMode::Corner => self.corner_output(ctx),
            TrimMode::Inside | TrimMode::Outside => self.bounded_output(ctx),
        }
    }

    fn corner_output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let mut preview = self.picked(ctx);
        let hint = match (self.picks.first(), self.cursor) {
            (None, _) => words::CLICK_THE_FIRST_OF_TWO_CURVES,
            (Some(&(a, pa)), Some(p)) => match curve_at(ctx, p).filter(|b| *b != a) {
                Some(b) => match edit::corner(ctx.model, a, pa, b, p) {
                    Some(c) => {
                        let own = |g| ctx.model.geometry(g).is_some_and(|i| i.construction);
                        preview.extend([
                            Preview::Geometry {
                                geometry: c.a_new,
                                construction: own(c.a.geo),
                            },
                            Preview::Geometry {
                                geometry: c.b_new,
                                construction: own(c.b.geo),
                            },
                            Preview::Vertex(c.at),
                        ]);
                        words::CLICK_TO_MAKE_THE_CORNER_KEEPING
                    }
                    None => words::THOSE_TWO_NEVER_MEET,
                },
                None => words::CLICK_THE_SECOND_CURVE,
            },
            (Some(_), None) => words::CLICK_THE_SECOND_CURVE,
        };
        ToolOutput {
            preview,
            hint: hint.into(),
            ..Default::default()
        }
    }

    fn bounded(
        &self,
        ctx: &ToolContext<'_>,
        p: Point2,
    ) -> Option<(GeoId, Vec<Point2>, Vec<Geometry>)> {
        let [(a, _), (b, _)] = self.picks[..] else {
            return None;
        };
        let geo = curve_at(ctx, p)?;
        let (points, removed) =
            edit::trim_bounded(ctx.model, geo, p, [a, b], self.mode == TrimMode::Inside)?;
        Some((geo, points, removed))
    }

    fn bounded_output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let mut preview = self.picked(ctx);
        // the tool's name is the status bar's, before this
        let hint = match self.picks.len() {
            0 => words::CLICK_THE_FIRST_BOUNDING_CURVE,
            1 => words::CLICK_THE_SECOND_BOUNDING_CURVE,
            _ => match self.cursor.and_then(|p| self.bounded(ctx, p)) {
                Some((_, _, removed)) => {
                    preview.extend(removed.into_iter().map(Preview::Remove));
                    words::CLICK_TO_TRIM_IT_ESC_FOR
                }
                None => words::CLICK_A_CURVE_BOTH_BOUNDS_CROSS,
            },
        };
        ToolOutput {
            preview,
            hint: hint.into(),
            ..Default::default()
        }
    }

    fn power_output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let mut preview = vec![];
        let dragged = self.stroke.is_some_and(|s| s.1);
        let mut gone = |t: edit::Trim| {
            preview.push(Preview::Remove(t.removed));
            preview.extend(t.removed_too.map(Preview::Remove));
        };
        if dragged {
            for (geo, at) in &self.crossed {
                if let Some(t) = edit::trim_at(ctx.model, *geo, *at) {
                    gone(t);
                }
            }
        } else if let Some(p) = self.cursor
            && let Some(geo) = curve_at(ctx, p)
            && let Some(t) = edit::trim_at(ctx.model, geo, p)
        {
            gone(t);
        }
        ToolOutput {
            preview,
            hint: if dragged {
                words::RELEASE_TO_TRIM_WHAT_THE_STROKE.into()
            } else {
                words::CLICK_A_CURVE_TO_TRIM_IT.into()
            },
            ..Default::default()
        }
    }

    /// Trims in one batch, the highest ids first (a trim that removes a
    /// curve renumbers those after it; a split adds after them all).
    fn commit(&mut self, mut picks: Vec<(GeoId, Point2)>, ctx: &ToolContext<'_>) -> ToolOutput {
        picks.sort_by_key(|p| std::cmp::Reverse(p.0));
        picks.dedup_by(|a, b| a.0 == b.0);
        let commit: Vec<SketchOp> = picks
            .into_iter()
            .filter(|(geo, at)| edit::trim_at(ctx.model, *geo, *at).is_some())
            .map(|(geo, at)| SketchOp::Trim { geo, at })
            .collect();
        let mut out = self.output(ctx);
        out.commit = commit;
        out.commit_name = words::TRIM;
        out
    }
}

impl TrimTool {
    /// The curve a click at `p` acts on, as the click tests it: Power,
    /// the one whose piece goes; Corner, the first, then the second when
    /// they make a corner; Inside and Outside, a bound not picked, then
    /// a curve both bounds cross. Its hover too (`takes_at`).
    fn pick_at(&self, ctx: &ToolContext<'_>, p: Point2) -> Option<GeoId> {
        if self.stroke.is_some_and(|s| s.1) {
            return None;
        }
        let geo = curve_at(ctx, p)?;
        let corner = self.mode == TrimMode::Corner;
        match self.mode {
            TrimMode::Power => edit::trim_at(ctx.model, geo, p).map(|_| geo),
            _ if corner && let Some(&(a, pa)) = self.picks.first() => {
                (geo != a && edit::corner(ctx.model, a, pa, geo, p).is_some()).then_some(geo)
            }
            _ if self.picks.len() < if corner { 1 } else { 2 } => (takes(ctx, geo, corner)
                && !self.picks.iter().any(|(g, _)| *g == geo))
            .then_some(geo),
            _ => self.bounded(ctx, p).map(|(geo, _, _)| geo),
        }
    }

    /// A click in Corner, Inside or Outside.
    fn pick(&mut self, p: Point2, ctx: &ToolContext<'_>) -> ToolOutput {
        let corner = self.mode == TrimMode::Corner;
        let Some(geo) = curve_at(ctx, p) else {
            return self.output(ctx);
        };
        if corner && let Some(&(a, pa)) = self.picks.first() {
            if geo == a {
                return self.output(ctx);
            }
            let mut out = self.output(ctx);
            if let Some(c) = edit::corner(ctx.model, a, pa, geo, p) {
                self.picks.clear();
                out = self.output(ctx);
                out.commit = crate::ops::corner_batch(ctx.model, &c, None);
                out.commit_name = words::CORNER;
            }
            return out;
        }
        if self.picks.len() < if corner { 1 } else { 2 } {
            if takes(ctx, geo, corner) && !self.picks.iter().any(|(g, _)| *g == geo) {
                self.picks.push((geo, p));
            }
            return self.output(ctx);
        }
        // the bounds picked: trim what was clicked between or beyond them
        let mut out = self.output(ctx);
        if let Some((geo, points, _)) = self.bounded(ctx, p) {
            out.commit = points
                .into_iter()
                .map(|at| SketchOp::Trim { geo, at })
                .collect();
            out.commit_name = words::TRIM;
        }
        out
    }
}

impl SketchTool for TrimTool {
    fn id(&self) -> &'static str {
        "sketch.trim"
    }

    fn busy(&self) -> bool {
        self.stroke.is_some_and(|s| s.1) || !self.picks.is_empty()
    }

    fn takes_at(&self, p: Point2, ctx: &ToolContext<'_>) -> Option<crate::items::SketchItem> {
        self.pick_at(ctx, p)
            .map(|geo| crate::items::SketchItem::Edge { geo })
    }

    fn strokes(&self) -> bool {
        self.mode == TrimMode::Power
    }

    fn option(&mut self, name: &str, value: &str) -> bool {
        match (name, TrimMode::from_arg(value)) {
            ("mode", Some(mode)) => {
                self.mode = mode;
                self.picks.clear();
                self.stroke = None;
                self.crossed.clear();
                true
            }
            _ => false,
        }
    }

    fn press_drag(&mut self, p: Point2, ctx: &ToolContext<'_>) -> ToolOutput {
        if self.mode != TrimMode::Power {
            return self.handle(ToolEvent::Move(p), ctx);
        }
        // a host that clicks on release only (a drawing's sheet): the
        // stroke starts where the pointer was when pressed
        if self.stroke.is_none() {
            self.stroke = self.cursor.map(|c| (c, false));
            self.crossed.clear();
        }
        self.cursor = Some(p);
        if let Some((last, _)) = self.stroke {
            for (geo, at) in edit::stroke_crossings(ctx.model, last, p) {
                if !self.crossed.iter().any(|(g, _)| *g == geo) {
                    self.crossed.push((geo, at));
                }
            }
            self.stroke = Some((p, true));
        }
        self.output(ctx)
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Move(p) => {
                // the button is up: no stroke goes on from an earlier press
                self.cursor = Some(p);
                self.stroke = None;
                self.crossed.clear();
                self.output(ctx)
            }
            ToolEvent::Click(p) if self.mode != TrimMode::Power => {
                self.cursor = Some(p);
                self.pick(p, ctx)
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                // the release of a stroke: what it crossed goes
                if self.stroke.is_some_and(|s| s.1) {
                    let picks = std::mem::take(&mut self.crossed);
                    self.stroke = None;
                    return self.commit(picks, ctx);
                }
                // a click: the piece under it goes; a drag may follow
                self.stroke = Some((p, false));
                self.crossed.clear();
                match curve_at(ctx, p) {
                    Some(geo) => self.commit(vec![(geo, p)], ctx),
                    None => self.output(ctx),
                }
            }
            ToolEvent::Cancel | ToolEvent::Finish => {
                let was = self.busy();
                self.stroke = None;
                self.crossed.clear();
                self.picks.clear();
                let mut out = self.output(ctx);
                out.done = matches!(event, ToolEvent::Cancel) && !was;
                out
            }
            ToolEvent::SetField { .. } | ToolEvent::Confirm => self.output(ctx),
        }
    }
}

#[cfg(test)]
mod cv_tests {
    use super::*;
    use crate::model::SketchModel;
    use crate::tools::test_support::ctx;
    use cad_protocol::sketch::{GeometryItem, SketchState};

    /// A curve by control points trims against a line, keeping its shape on the
    /// side that stays, its control points shown.
    #[test]
    fn a_curve_by_control_points_trims_with_a_line() {
        let curve =
            crate::spline::by_poles(&[[0.0, 0.0], [10.0, 20.0], [25.0, -10.0], [40.0, 10.0]])
                .unwrap();
        let mut state = SketchState {
            geometry: vec![
                GeometryItem {
                    id: GeoId(0),
                    geometry: curve.clone(),
                    construction: false,
                },
                GeometryItem {
                    id: GeoId(1),
                    geometry: Geometry::Line {
                        start: [20.0, -30.0],
                        end: [20.0, 30.0],
                    },
                    construction: false,
                },
            ],
            ..Default::default()
        };
        let mut journal = crate::ops::NoJournal;
        let mut bind =
            |_: &mut SketchState, _: cad_protocol::sketch::ConstraintId, _: Option<String>| Ok(());
        let mut opc = crate::ops::Ctx {
            journal: &mut journal,
            expression: &mut bind,
            links: crate::ops::Refusal::NotBuilt(cad_words::Text::verbatim("links")),
            picked: vec![],
            plane: None,
        };
        crate::ops::apply(
            &mut state,
            vec![SketchOp::ShowControlPoints { geo: GeoId(0) }],
            &mut opc,
        )
        .unwrap();
        let m = SketchModel::new(state.clone());
        let c = ctx(&m);
        let mut t = TrimTool::new();
        // past the line, on the curve
        let far = crate::spline::Nurbs::of(&curve).unwrap().point(0.9);
        t.handle(ToolEvent::Move(far), &c);
        let out = t.handle(ToolEvent::Click(far), &c);
        assert_eq!(out.commit_name, "Trim");
        crate::ops::apply(&mut state, out.commit, &mut opc).unwrap();
        let m = SketchModel::new(state.clone());
        // it stops at the line, what stayed where it was
        let end = m
            .point(GeoId(0), cad_protocol::sketch::PointPos::End)
            .unwrap();
        assert!((end[0] - 20.0).abs() < 1e-6, "{end:?}");
        let near = crate::spline::Nurbs::of(&curve).unwrap().point(0.2);
        let now = &m.geometry(GeoId(0)).unwrap().geometry;
        assert!(crate::geometry::distance_to_curve(near, now) < 0.05);
        // its control points shown again, as many as it has now
        let (poles, _) = crate::control_points::handles(&state, GeoId(0));
        let Geometry::BSpline { poles: p, .. } = now else {
            panic!()
        };
        assert_eq!(poles.len(), p.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SketchModel;
    use crate::tools::test_support::ctx;
    use cad_protocol::sketch::{Geometry, GeometryItem, SketchState};

    fn model() -> SketchModel {
        let line = |id, a, b| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start: a, end: b },
            construction: false,
        };
        SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [30.0, 0.0]),
                line(1, [10.0, -5.0], [10.0, 5.0]),
                line(2, [20.0, -5.0], [20.0, 5.0]),
            ],
            ..Default::default()
        })
    }

    #[test]
    fn a_click_trims_the_piece_under_it() {
        let m = model();
        let c = ctx(&m);
        let mut t = TrimTool::new();
        let out = t.handle(ToolEvent::Move([15.0, 0.2]), &c);
        assert_eq!(
            out.preview,
            vec![Preview::Remove(Geometry::Line {
                start: [10.0, 0.0],
                end: [20.0, 0.0]
            })]
        );
        let out = t.handle(ToolEvent::Click([15.0, 0.2]), &c);
        assert_eq!(
            out.commit,
            vec![SketchOp::Trim {
                geo: GeoId(0),
                at: [15.0, 0.2]
            }]
        );
        assert!(!out.done);
    }

    #[test]
    fn a_stroke_starts_where_it_is_pressed_not_at_the_last_click() {
        let m = model();
        let c = ctx(&m);
        let mut t = TrimTool::new();
        // a click off every curve, then the pointer moves away (button up)
        t.handle(ToolEvent::Click([15.0, 3.0]), &c);
        t.handle(ToolEvent::Move([25.0, 3.0]), &c);
        // a host that clicks on release only: the stroke starts here, so
        // the upright at 20 (between the click and here) is not crossed
        t.press_drag([25.0, -3.0], &c);
        let out = t.handle(ToolEvent::Click([25.0, -3.0]), &c);
        assert_eq!(
            out.commit,
            vec![SketchOp::Trim {
                geo: GeoId(0),
                at: [25.0, 0.0]
            }]
        );
    }

    #[test]
    fn a_stroke_trims_what_it_crosses_highest_first() {
        let m = model();
        let c = ctx(&m);
        let mut t = TrimTool::new();
        // pressed off every curve, dragged across both uprights' tops
        assert!(t.handle(ToolEvent::Click([5.0, 3.0]), &c).commit.is_empty());
        t.press_drag([15.0, 3.0], &c);
        let out = t.press_drag([25.0, 3.0], &c);
        assert_eq!(out.preview.len(), 2, "both tops struck out");
        let out = t.handle(ToolEvent::Click([25.0, 3.0]), &c);
        assert_eq!(
            out.commit,
            vec![
                SketchOp::Trim {
                    geo: GeoId(2),
                    at: [20.0, 3.0]
                },
                SketchOp::Trim {
                    geo: GeoId(1),
                    at: [10.0, 3.0]
                },
            ]
        );
    }

    #[test]
    fn corner_mode_meets_two_curves_and_inside_trims_between_bounds() {
        let m = model();
        let c = ctx(&m);
        let mut t = TrimTool::new();
        assert!(t.option("mode", "corner"));
        assert!(!t.strokes(), "a click picks, no stroke");
        // the first upright, low; the long line, left: they cross at
        // (10, 0), so each is cut back to there
        assert!(
            t.handle(ToolEvent::Click([10.0, -4.0]), &c)
                .commit
                .is_empty()
        );
        assert!(t.busy());
        let out = t.handle(ToolEvent::Click([3.0, 0.0]), &c);
        assert_eq!(out.commit_name, "Corner");
        assert!(out.commit.iter().any(|op| matches!(
            op,
            SketchOp::SetGeometry { geo, geometry: Geometry::Line { end, .. } } if *geo == GeoId(1) && *end == [10.0, 0.0]
        )), "{:?}", out.commit);
        assert!(!t.busy(), "ready for the next corner");
        // inside: the two uprights bound it, the long line loses between
        assert!(t.option("mode", "inside"));
        t.handle(ToolEvent::Click([10.0, 3.0]), &c);
        t.handle(ToolEvent::Click([20.0, 3.0]), &c);
        let out = t.handle(ToolEvent::Move([15.0, 0.1]), &c);
        assert!(out.preview.contains(&Preview::Remove(Geometry::Line {
            start: [10.0, 0.0],
            end: [20.0, 0.0]
        })));
        let out = t.handle(ToolEvent::Click([15.0, 0.1]), &c);
        assert_eq!(
            out.commit,
            vec![SketchOp::Trim {
                geo: GeoId(0),
                at: [15.0, 0.0]
            }]
        );
        // Esc lets go of the bounds, then leaves
        assert!(!t.handle(ToolEvent::Cancel, &c).done);
        assert!(t.handle(ToolEvent::Cancel, &c).done);
    }
}
