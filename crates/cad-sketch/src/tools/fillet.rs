//! Sketch Fillet and Sketch Chamfer: point at a corner where two curves meet
//! and the round (or the cut) shows; click and it is made. A line, an arc, a
//! piece of an ellipse or a spline, any two. Or click two curves anywhere:
//! they are carried on or cut back to where they meet, keeping the sides
//! clicked, and it is rounded. The radius (a chamfer's distance back along
//! each) can be typed at any time and is kept for the next corner, 5 mm to
//! start. The arc joins each curve tangent, end to end.
//!
//! Every fillet one run of the tool makes shares one radius: the first is dimensioned, each after it Equal to it, and a
//! radius typed during the run is the first's, so the run's rounds change
//! together.

use super::{Field, FieldKind, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, curve_at};
use crate::edit::{self, Corner, CornerPlan};
use crate::items::SketchItem;
use crate::model::SketchModel;
use cad_protocol::sketch::{
    ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, Point2, SketchOp,
};
use cad_words::sketch::tools_fillet as words;

pub const DEFAULT_SIZE: f64 = 5.0;

/// The corner near `p` a click rounds: two curves' ends there.
fn corner_at(ctx: &ToolContext<'_>, p: Point2) -> Option<Corner> {
    edit::corner_near(ctx.model, p, ctx.snap.tolerance * 2.0)
}

#[derive(Debug)]
pub struct FilletTool {
    chamfer: bool,
    size: f64,
    cursor: Option<Point2>,
    /// The first of two curves clicked away from a corner, and where.
    first: Option<(GeoId, Point2)>,
    /// The first round this run made: the rounds after it
    /// are Equal to it.
    run: Option<GeoId>,
}

/// The sketch as it would be with corner `c` made: to show and check the
/// round on it before anything is sent.
fn with_corner(model: &SketchModel, c: &CornerPlan) -> SketchModel {
    let mut state = model.state.clone();
    for (r, g) in [(c.a, &c.a_new), (c.b, &c.b_new)] {
        if let Some(item) = state.geometry.iter_mut().find(|i| i.id == r.geo) {
            item.geometry = g.clone();
        }
    }
    let mut m = model.clone();
    m.set_state(state);
    m
}

impl FilletTool {
    pub fn new(chamfer: bool) -> Self {
        Self {
            chamfer,
            size: DEFAULT_SIZE,
            cursor: None,
            first: None,
            run: None,
        }
    }

    /// The run's first round, while the sketch still has it, and its radius
    /// dimension.
    fn run_radius(&self, ctx: &ToolContext<'_>) -> Option<(GeoId, ConstraintId)> {
        let arc = self.run?;
        ctx.model
            .geometry(arc)
            .filter(|g| matches!(g.geometry, Geometry::Arc { .. }))?;
        let c = ctx.model.state.constraints.iter().find(|c| {
            c.kind == ConstraintKind::Radius && c.first.geo == arc && c.second.is_none()
        })?;
        Some((arc, c.id))
    }

    /// `commit`, which makes a round, linked to the run: the
    /// first round of the run is kept as such; one after it loses its own
    /// radius for Equal to the first. The ops are tried on a copy of the
    /// sketch to know the ids the engine gives the round and its dimension
    /// (the same ops make them there).
    fn link_to_run(&mut self, ctx: &ToolContext<'_>, commit: &mut Vec<SketchOp>) {
        if self.chamfer {
            return;
        }
        let mut state = ctx.model.state.clone();
        let mut journal = crate::ops::NoJournal;
        let mut bind =
            |_: &mut cad_protocol::sketch::SketchState, _: ConstraintId, _: Option<String>| Ok(());
        let mut opc = crate::ops::Ctx {
            journal: &mut journal,
            expression: &mut bind,
            links: crate::ops::Refusal::NotBuilt(cad_words::Text::verbatim("links")),
            picked: vec![],
            plane: None,
        };
        if crate::ops::apply(&mut state, commit.clone(), &mut opc).is_err() {
            return;
        }
        let Some(arc) = state
            .geometry
            .last()
            .filter(|g| matches!(g.geometry, Geometry::Arc { .. }))
            .map(|g| g.id)
        else {
            return;
        };
        let Some(own) = state
            .constraints
            .iter()
            .rev()
            .find(|c| c.kind == ConstraintKind::Radius && c.first.geo == arc)
            .map(|c| c.id)
        else {
            return;
        };
        match self.run_radius(ctx) {
            Some((first, _)) if first != arc => {
                let whole = |geo| GeoRef {
                    geo,
                    pos: cad_protocol::sketch::PointPos::None,
                };
                commit.push(SketchOp::DeleteConstraint { constraint: own });
                commit.push(crate::autoconstrain::constraint(
                    ConstraintKind::Equal,
                    &[whole(first), whole(arc)],
                    None,
                ));
            }
            _ => self.run = Some(arc),
        }
    }

    /// The first curve clicked and the curve under the cursor: their corner,
    /// when they meet, carried on if need be.
    fn picked_corner(&self, ctx: &ToolContext<'_>) -> Option<CornerPlan> {
        self.picked_corner_at(ctx, self.cursor?)
    }

    fn picked_corner_at(&self, ctx: &ToolContext<'_>, p: Point2) -> Option<CornerPlan> {
        let (a, pa) = self.first?;
        let b = curve_at(ctx, p).filter(|b| *b != a && with_ends(ctx, *b))?;
        edit::corner(ctx.model, a, pa, b, p)
    }

    /// The round (or the cut) of a corner made of two curves picked.
    fn picked_shape(
        &self,
        ctx: &ToolContext<'_>,
        c: &CornerPlan,
    ) -> Option<(Geometry, Point2, Point2)> {
        let m = with_corner(ctx.model, c);
        let corner = Corner {
            a: c.a,
            b: c.b,
            at: c.at,
        };
        if self.chamfer {
            edit::chamfer(&m, &corner, self.size)
        } else {
            edit::fillet(&m, &corner, self.size)
        }
    }

    fn corner(&self, ctx: &ToolContext<'_>) -> Option<Corner> {
        corner_at(ctx, self.cursor?)
    }

    /// What a click at `p` takes, as its click tests it: with a first
    /// curve, the second, when the two make a corner that rounds; else a
    /// corner that rounds, by its point; else a curve, the first of two.
    fn pick_at(&self, ctx: &ToolContext<'_>, p: Point2) -> Option<SketchItem> {
        if self.first.is_some() {
            let c = self.picked_corner_at(ctx, p)?;
            self.picked_shape(ctx, &c)?;
            return Some(SketchItem::Edge { geo: c.b.geo });
        }
        match corner_at(ctx, p) {
            Some(c) => self.shape(ctx, &c).map(|_| SketchItem::Point {
                geo: c.a.geo,
                pos: c.a.pos,
            }),
            None => curve_at(ctx, p)
                .filter(|g| with_ends(ctx, *g))
                .map(|geo| SketchItem::Edge { geo }),
        }
    }

    fn shape(&self, ctx: &ToolContext<'_>, c: &Corner) -> Option<(Geometry, Point2, Point2)> {
        if self.chamfer {
            edit::chamfer(ctx.model, c, self.size)
        } else {
            edit::fillet(ctx.model, c, self.size)
        }
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let what = if self.chamfer {
            words::CHAMFER.text()
        } else {
            words::FILLET.text()
        };
        if let Some((a, _)) = self.first {
            return self.picked_output(ctx, a, what);
        }
        let mut preview = vec![];
        let corner = self.corner(ctx);
        let mut hint = words::point_at_a_corner_where_two(what);
        if let Some(c) = corner {
            match self.shape(ctx, &c) {
                Some((g, a, b)) => {
                    preview.push(Preview::Geometry {
                        geometry: g,
                        construction: reference(ctx, c.a.geo) && reference(ctx, c.b.geo),
                    });
                    for (r, to) in [(c.a, a), (c.b, b)] {
                        if let Some(gone) = ctx
                            .model
                            .geometry(r.geo)
                            .and_then(|g| edit::cut_off(&g.geometry, r.pos, to))
                        {
                            preview.push(Preview::Remove(gone));
                        }
                    }
                    hint = words::click_to_what_the_corner_type(what);
                }
                None => hint = words::TOO_BIG_FOR_THAT_CORNER_TYPE.into(),
            }
            preview.push(Preview::Vertex(c.at));
        }
        ToolOutput {
            preview,
            fields: vec![Field {
                label: if self.chamfer {
                    words::DISTANCE
                } else {
                    words::RADIUS
                },
                kind: FieldKind::Length,
                value: self.size,
                locked: true,
                at: corner.map(|c| c.at).or(self.cursor).unwrap_or([0.0, 0.0]),
            }],
            hint,
            ..Default::default()
        }
    }
}

/// Whether curve `geo` is construction: a corner of two is rounded in
/// construction, as the kernel makes it, and is drawn so.
fn reference(ctx: &ToolContext<'_>, geo: GeoId) -> bool {
    ctx.model.geometry(geo).is_some_and(|g| g.construction)
}

/// A curve with ends: what a corner is made of.
fn with_ends(ctx: &ToolContext<'_>, geo: GeoId) -> bool {
    ctx.model
        .geometry(geo)
        .is_some_and(|g| edit::has_ends(&g.geometry))
}

impl FilletTool {
    fn picked_output(&self, ctx: &ToolContext<'_>, a: GeoId, what: &str) -> ToolOutput {
        let mut preview: Vec<Preview> = ctx
            .model
            .geometry(a)
            .map(|g| Preview::Geometry {
                geometry: g.geometry.clone(),
                construction: g.construction,
            })
            .into_iter()
            .collect();
        let mut at = self.cursor;
        let hint = match self.picked_corner(ctx) {
            Some(c) => {
                at = Some(c.at);
                match self.picked_shape(ctx, &c) {
                    Some((g, ta, tb)) => {
                        preview.push(Preview::Geometry {
                            geometry: g,
                            construction: reference(ctx, c.a.geo) && reference(ctx, c.b.geo),
                        });
                        for (r, new, t) in [(c.a, &c.a_new, ta), (c.b, &c.b_new, tb)] {
                            if let Some(geometry) = edit::with_end_at(new, r.pos, t) {
                                preview.push(Preview::Geometry {
                                    geometry,
                                    construction: reference(ctx, r.geo),
                                });
                            }
                        }
                        words::click_to_what_where_they_meet(what)
                    }
                    None => words::TOO_BIG_FOR_THAT_CORNER_TYPE.into(),
                }
            }
            None => words::CLICK_THE_SECOND_LINE_ESC_LETS.into(),
        };
        ToolOutput {
            preview,
            fields: vec![Field {
                label: if self.chamfer {
                    words::DISTANCE
                } else {
                    words::RADIUS
                },
                kind: FieldKind::Length,
                value: self.size,
                locked: true,
                at: at.unwrap_or([0.0, 0.0]),
            }],
            hint,
            ..Default::default()
        }
    }
}

impl SketchTool for FilletTool {
    fn id(&self) -> &'static str {
        if self.chamfer {
            "sketch.chamfer"
        } else {
            "sketch.fillet"
        }
    }

    fn busy(&self) -> bool {
        self.first.is_some()
    }

    fn takes_at(&self, p: Point2, ctx: &ToolContext<'_>) -> Option<SketchItem> {
        self.pick_at(ctx, p)
    }

    fn fields_idle(&self) -> bool {
        true
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Move(p) => {
                self.cursor = Some(p);
                self.output(ctx)
            }
            ToolEvent::SetField {
                index: 0,
                value: Some(v),
            } if v > 0.0 => {
                self.size = v;
                let mut out = self.output(ctx);
                // the run's rounds take it, as the next one will
                if let Some((_, radius)) = self.run_radius(ctx).filter(|_| !self.chamfer) {
                    out.commit.push(SketchOp::SetDatum {
                        constraint: radius,
                        value: v,
                    });
                    out.commit_name = words::FILLET_2;
                }
                out
            }
            ToolEvent::Click(p) if self.first.is_some() => {
                self.cursor = Some(p);
                let mut out = self.output(ctx);
                if let Some(c) = self.picked_corner(ctx)
                    && self.picked_shape(ctx, &c).is_some()
                {
                    let mut commit =
                        crate::ops::corner_batch(ctx.model, &c, Some((self.size, self.chamfer)));
                    self.link_to_run(ctx, &mut commit);
                    self.first = None;
                    out = self.output(ctx);
                    out.commit = commit;
                    out.commit_name = if self.chamfer {
                        words::CHAMFER_2
                    } else {
                        words::FILLET_2
                    };
                }
                out
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                let mut out = self.output(ctx);
                if self.corner(ctx).is_none()
                    && let Some(geo) = curve_at(ctx, p).filter(|g| with_ends(ctx, *g))
                {
                    // away from a corner: the first of two curves
                    self.first = Some((geo, p));
                    return self.output(ctx);
                }
                if let Some(c) = self.corner(ctx)
                    && self.shape(ctx, &c).is_some()
                {
                    // two that only touch are joined first, as FreeCAD's
                    // fillet asks
                    if !edit::corner_joined(ctx.model, c.a, c.b) {
                        out.commit.push(crate::autoconstrain::constraint(
                            cad_protocol::sketch::ConstraintKind::Coincident,
                            &[c.a, c.b],
                            None,
                        ));
                    }
                    out.commit.push(SketchOp::Fillet {
                        first: c.a,
                        second: c.b,
                        radius: self.size,
                        chamfer: self.chamfer,
                    });
                    let mut commit = std::mem::take(&mut out.commit);
                    self.link_to_run(ctx, &mut commit);
                    out.commit = commit;
                    out.commit_name = if self.chamfer {
                        words::CHAMFER_2
                    } else {
                        words::FILLET_2
                    };
                }
                out
            }
            ToolEvent::Cancel if self.first.is_some() => {
                self.first = None;
                self.output(ctx)
            }
            ToolEvent::Cancel => ToolOutput {
                done: true,
                ..self.output(ctx)
            },
            _ => self.output(ctx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SketchModel;
    use crate::tools::test_support::ctx;
    use cad_protocol::sketch::{GeoId, GeometryItem, PointPos, SketchState};

    #[test]
    fn a_corner_takes_the_typed_radius() {
        let line = |id, a, b| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start: a, end: b },
            construction: false,
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [20.0, 0.0]),
                line(1, [20.0, 0.0], [20.0, 15.0]),
            ],
            constraints: vec![cad_protocol::sketch::Constraint {
                id: cad_protocol::sketch::ConstraintId(0),
                kind: cad_protocol::sketch::ConstraintKind::Coincident,
                first: crate::autoconstrain::at(GeoId(0), PointPos::End),
                second: Some(crate::autoconstrain::at(GeoId(1), PointPos::Start)),
                third: None,
                value: None,
                name: None,
                driving: true,
                active: true,
                label: None,
                expression: None,
            }],
            ..Default::default()
        });
        let c = ctx(&m);
        let mut t = FilletTool::new(false);
        t.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(3.0),
            },
            &c,
        );
        let out = t.handle(ToolEvent::Click([19.9, 0.1]), &c);
        match &out.commit[..] {
            [
                SketchOp::Fillet {
                    first,
                    second,
                    radius,
                    chamfer: false,
                },
            ] => {
                assert_eq!((first.geo, first.pos), (GeoId(0), PointPos::End));
                assert_eq!((second.geo, second.pos), (GeoId(1), PointPos::Start));
                assert_eq!(*radius, 3.0);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(out.fields[0].value, 3.0, "kept for the next corner");
    }

    /// Two curves that meet at a point take a fillet, not lines alone. The round
    /// is tangent to each where it meets it.
    #[test]
    fn two_splines_that_meet_at_a_point_are_rounded() {
        let curve = |id, poles: &[Point2]| GeometryItem {
            id: GeoId(id),
            geometry: crate::spline::by_poles(poles).unwrap(),
            construction: false,
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![
                curve(0, &[[-30.0, 5.0], [-20.0, 8.0], [-10.0, 6.0], [0.0, 0.0]]),
                curve(1, &[[0.0, 0.0], [8.0, 10.0], [12.0, 18.0], [14.0, 30.0]]),
            ],
            ..Default::default()
        });
        let c = ctx(&m);
        let mut t = FilletTool::new(false);
        t.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(2.0),
            },
            &c,
        );
        let out = t.handle(ToolEvent::Click([0.1, 0.1]), &c);
        assert_eq!(out.commit_name, "Fillet");
        let mut state = m.state.clone();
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
        crate::ops::apply(&mut state, out.commit, &mut opc).unwrap();
        let arc = state.geometry.last().unwrap();
        let Geometry::Arc { radius, .. } = arc.geometry else {
            panic!("{:?}", arc.geometry)
        };
        assert_eq!(radius, 2.0);
        for (geo, pos) in [(GeoId(0), PointPos::End), (GeoId(1), PointPos::Start)] {
            let e =
                crate::geometry::point_of(&state.geometry[geo.0 as usize].geometry, pos).unwrap();
            assert!(crate::geometry::distance_to_curve(e, &arc.geometry) < 1e-6);
        }
    }

    #[test]
    fn two_lines_that_do_not_meet_are_carried_to_their_corner_and_rounded() {
        let line = |id, a, b| cad_protocol::sketch::GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start: a, end: b },
            construction: false,
        };
        let m = SketchModel::new(cad_protocol::sketch::SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [20.0, 0.0]),
                line(1, [30.0, 5.0], [30.0, 30.0]),
            ],
            ..Default::default()
        });
        let c = crate::tools::test_support::ctx(&m);
        let mut t = FilletTool::new(false);
        assert!(
            t.handle(ToolEvent::Click([10.0, 0.0]), &c)
                .commit
                .is_empty()
        );
        assert!(t.busy());
        let out = t.handle(ToolEvent::Move([30.0, 20.0]), &c);
        assert!(out.preview.iter().any(|p| matches!(
            p,
            Preview::Geometry { geometry: Geometry::Arc { radius, .. }, .. } if (*radius - DEFAULT_SIZE).abs() < 1e-9
        )), "the round shows: {:?}", out.preview);
        let out = t.handle(ToolEvent::Click([30.0, 20.0]), &c);
        assert_eq!(out.commit_name, "Fillet");
        assert!(matches!(
            out.commit.last(),
            Some(SketchOp::Fillet { first, second, .. })
                if first.geo == GeoId(0) && second.geo == GeoId(1)
        ));
        assert!(out.commit.iter().any(|op| matches!(
            op,
            SketchOp::AddConstraint {
                kind: cad_protocol::sketch::ConstraintKind::Coincident,
                ..
            }
        )));
        assert!(!t.busy());
    }
}
