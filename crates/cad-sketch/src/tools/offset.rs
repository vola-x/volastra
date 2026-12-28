//! Offset Entities: the curves selected before it starts, or
//! clicked once it runs (a click takes the whole chain the curve is in:
//! "select chain"), offset to the side the pointer is on by
//! the distance it is away, or by a typed Distance; a click away from them
//! places it. Any curve offsets, as [`crate::offset`] makes it (a spline to
//! one of its degree), and the copies meet as the curves
//! met: cut back inside a corner, carried on or rounded outside it. They
//! are held to the curves by one Offset relation, its distance the one dimension: a tie from
//! each curve to its offset (a corner's round from the corner), so a
//! spline's or an ellipse's offset follows it all along as a line's or an
//! arc's does, and a coincident where offsets cross at a corner. The
//! model's edges under the sketch offset too
//! (Offset Entities on model edges), and the
//! sketch's own projected and intersection curves: a click takes one (with
//! none of the sketch's picked: then a click off them places), those
//! picked that meet end to end offset as one chain, and the copies are
//! held to the model, which the offset projects ([`crate::underlay`]).
//! What cannot be offset (an arc past its centre, a curve past its
//! tightest bend) is said in the hint. The tool ends when the offset is
//! made.

use super::{Field, FieldKind, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, curve_at};
use crate::autoconstrain::{at, constraint, edge};
use crate::edit;
use crate::geometry as g;
use crate::items::SketchItem;
use crate::offset::{Offset, Piece, Refused, Source};
use cad_protocol::sketch::{
    ConstraintKind, GeoId, Geometry, Point2, PointPos, SketchOp, pending_geo,
};
use cad_words::sketch::tools_offset as words;

/// A chain of curves in travel order, each with whether it runs backwards.
type Chain = Vec<(GeoId, bool)>;

#[derive(Debug, Default)]
pub struct OffsetTool {
    /// Each chain picked, in travel order with direction.
    chains: Vec<Chain>,
    /// Curves selected before the tool started, made into chains once the
    /// model is at hand.
    selected: Vec<GeoId>,
    /// The model's edges picked (or another sketch's), in picking order.
    model_picks: Vec<GeoId>,
    cursor: Option<Point2>,
    distance: Option<f64>,
}

impl OffsetTool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `geo`, or a curve the same as it (drawn twice over), is in a chain picked already: a copy is not offset
    /// again.
    fn picked(&self, ctx: &ToolContext<'_>, geo: GeoId) -> bool {
        self.chains
            .iter()
            .flatten()
            .any(|(g, _)| *g == geo || same(ctx, *g, geo))
    }

    /// The curve a click at `p` adds with its chain: one not picked yet.
    /// Its hover too (`takes_at`); elsewhere a click places the offset.
    fn pick_at(&self, ctx: &ToolContext<'_>, p: Point2) -> Option<GeoId> {
        curve_at(ctx, p).filter(|geo| !self.picked(ctx, *geo))
    }

    /// Every chain: the sketch's own picked, then the model's edges picked,
    /// each with those it meets end to end.
    fn all_chains(&self, ctx: &ToolContext<'_>) -> Vec<Chain> {
        let mut out = self.chains.clone();
        let mut done: Vec<GeoId> = vec![];
        for geo in &self.model_picks {
            if done.iter().any(|d| d == geo || same(ctx, *d, *geo)) {
                continue;
            }
            let ch = edit::chain_among(ctx.model, *geo, &self.model_picks);
            done.extend(ch.iter().map(|(g, _)| *g));
            out.push(ch);
        }
        out
    }

    /// A curve under `p` to offset that is not the sketch's own: one of
    /// its projected or intersection curves, else one of the model's (or
    /// another sketch's), any curve but a point.
    fn model_curve_at(ctx: &ToolContext<'_>, p: Point2) -> Option<GeoId> {
        let external = ctx
            .model
            .state
            .external
            .iter()
            .filter(|i| !matches!(i.geometry, Geometry::Point { .. }))
            .filter_map(|i| {
                g::distance_within(p, &i.geometry, ctx.snap.tolerance).map(|d| (i.id, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(geo, _)| geo);
        // the model's or another sketch's: curves that become geometry
        // (`CURVES`, never construction), through the one picker
        external.or_else(|| {
            ctx.take(p, cad_tools::Picks::CURVES, |item| {
                item.geo()
                    .is_some_and(|g| crate::model::underlay_index(g).is_some())
            })
            .and_then(|item| item.geo())
        })
    }

    /// The selection, as chains of what was selected (each curve with the
    /// selected others it joins end to end).
    fn take_selected(&mut self, ctx: &ToolContext<'_>) {
        let selected = std::mem::take(&mut self.selected);
        for geo in &selected {
            if self.picked(ctx, *geo) {
                continue;
            }
            // along the selected curves only: through others it would leave
            // gaps, or run on through a copy that is not selected
            let among: Vec<GeoId> = selected
                .iter()
                .copied()
                .filter(|g| !ctx.model.is_curve_part(*g))
                .collect();
            self.chains.push(edit::chain_among(ctx.model, *geo, &among));
        }
    }

    /// The distance: typed, else how far the pointer is from the curves.
    fn distance(&self, ctx: &ToolContext<'_>) -> Option<f64> {
        if let Some(d) = self.distance {
            return Some(d);
        }
        let p = self.cursor?;
        self.all_chains(ctx)
            .iter()
            .flatten()
            .filter_map(|(geo, _)| ctx.model.geometry(*geo))
            .map(|item| g::distance_to_curve(p, &item.geometry))
            .min_by(f64::total_cmp)
            .filter(|d| *d > 1e-6)
    }

    /// Each chain's offset, or why it cannot be made.
    fn offsets(&self, ctx: &ToolContext<'_>) -> Vec<(Chain, Result<Offset, Refused>)> {
        let (Some(d), Some(side)) = (self.distance(ctx), self.cursor) else {
            return vec![];
        };
        self.all_chains(ctx)
            .into_iter()
            .map(|ch| {
                let made = edit::offset(ctx.model, &ch, d, side);
                (ch, made)
            })
            .collect()
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        // the model's edges picked, lit, and the one a click would take
        let mut preview: Vec<Preview> = self
            .model_picks
            .iter()
            .filter_map(|g| ctx.model.geometry(*g))
            .map(|g| Preview::Lit {
                geometry: g.geometry.clone(),
                picked: true,
            })
            .collect();
        if self.chains.is_empty()
            && let Some(p) = self.cursor
            && curve_at(ctx, p).is_none()
            && let Some(g) = Self::model_curve_at(ctx, p)
                .filter(|g| !self.model_picks.contains(g))
                .and_then(|g| ctx.model.geometry(g))
        {
            preview.push(Preview::Lit {
                geometry: g.geometry.clone(),
                picked: false,
            });
        }
        if !self.busy() {
            // its Distance takes a value typed before the curves are
            // picked (`fields_idle`), as a fillet's radius does: the keys
            // were dropped before
            return ToolOutput {
                preview,
                fields: vec![Field {
                    label: words::DISTANCE,
                    kind: FieldKind::Length,
                    value: self.distance.unwrap_or(0.0),
                    locked: self.distance.is_some(),
                    at: self.cursor.unwrap_or([0.0, 0.0]),
                }],
                hint: words::CLICK_THE_CURVES_TO_OFFSET_A.into(),
                ..Default::default()
            };
        }
        let mut refused: Option<Refused> = None;
        for (_, made) in self.offsets(ctx) {
            match made {
                Ok(o) => preview.extend(o.pieces.into_iter().filter(|p| !p.geometry.is_dot()).map(
                    |p| Preview::Geometry {
                        geometry: p.geometry,
                        construction: ctx.construction,
                    },
                )),
                Err(r) => refused = refused.or(Some(r)),
            }
        }
        ToolOutput {
            preview,
            fields: vec![Field {
                label: words::DISTANCE,
                kind: FieldKind::Length,
                value: self.distance(ctx).unwrap_or(0.0),
                locked: self.distance.is_some(),
                at: self.cursor.unwrap_or([0.0, 0.0]),
            }],
            hint: match refused {
                Some(Refused(why)) => why.into(),
                None => words::MOVE_TO_THE_SIDE_TO_OFFSET.into(),
            },
            ..Default::default()
        }
    }

    fn place(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        if self.distance(ctx).is_none() {
            return self.output(ctx);
        }
        let mut commit = vec![];
        let mut n = 0usize;
        for (chain, made) in self.offsets(ctx) {
            // one that cannot be made is left out; the hint says why
            let Ok(offset) = made else {
                continue;
            };
            commit.extend(offset.pieces.iter().map(|p| SketchOp::AddGeometry {
                geometry: p.geometry.clone(),
                construction: ctx.construction,
            }));
            commit.extend(relations(ctx, &chain, &offset, n));
            n += offset.pieces.len();
        }
        let mut out = self.output(ctx);
        if !commit.is_empty() {
            out.commit = commit;
            out.commit_name = words::OFFSET;
            out.done = true;
        }
        out
    }
}

/// Whether `a` and `b` are the same curve (`same_curve`), the sketch's or
/// the model's under it: a curve drawn twice over offsets once.
fn same(ctx: &ToolContext<'_>, a: GeoId, b: GeoId) -> bool {
    a != b
        && ctx
            .model
            .geometry(a)
            .zip(ctx.model.geometry(b))
            .is_some_and(|(x, y)| g::same_curve(&x.geometry, &y.geometry, 1e-6))
}

/// Where a piece starts and ends as its chain runs it.
fn travel_start(p: &Piece) -> PointPos {
    if p.reversed {
        PointPos::End
    } else {
        PointPos::Start
    }
}

fn travel_end(p: &Piece) -> PointPos {
    if p.reversed {
        PointPos::Start
    } else {
        PointPos::End
    }
}

/// The relations an offset's pieces (added as pending geometry from
/// `first` on) are held by: one Offset relation, a tie
/// from each curve offset to its offset, its distance signed by the side
/// of the curve the offset lies on (a corner's round tied to the corner,
/// with the curve that ends there too), every tie's third the first
/// curve's offset, which makes them one; and a coincident where two
/// offsets cross, cut back inside a corner or carried on outside it.
/// Where curves meet smoothly, or a round meets them, the ties hold the
/// offsets' ends abreast of the curves' own, which meet: a coincident
/// there would hold them twice, and where two curves touch smoothly it is
/// a point the solver finds twice over, which it calls redundant. An arc the
/// distance uses up is tied as any other: the engine holds it at the corner it
/// is absorbed into, and the curves either side of it together there
/// (`cad_gcs`'s `absorb`).
/// A piece the solver has no tie for (a degree-1 spline's spans, offset as
/// lines) is left free rather than tied wrong.
fn relations(ctx: &ToolContext<'_>, chain: &Chain, offset: &Offset, first: usize) -> Vec<SketchOp> {
    let new = |i: usize| pending_geo(first + i);
    let pieces = &offset.pieces;
    let count = pieces.len();
    let round = |k: usize| !matches!(pieces[k].source, Source::Curve(_));
    // a degree-1 spline's spans offset as lines: no tie the solver has
    let untied = |k: usize| match pieces[k].source {
        Source::Curve(i) => matches!(
            (
                ctx.model.geometry(chain[i].0).map(|g| &g.geometry),
                &pieces[k].geometry
            ),
            (Some(Geometry::BSpline { .. }), Geometry::Line { .. })
        ),
        Source::Corner { .. } => false,
    };
    // nor one absorbed into a corner, which shows no dimension of its own
    let dot = |k: usize| pieces[k].geometry.is_dot();
    let lead = (0..count).find(|&k| !round(k) && !untied(k) && !dot(k));
    let joins: Vec<(usize, usize)> = (0..count.saturating_sub(1))
        .map(|i| (i, i + 1))
        .chain((offset.closed && count > 1).then_some((count - 1, 0)))
        .collect();
    let mut out = vec![];
    for &(i, j) in &joins {
        if round(i) || round(j) || pieces[i].smooth_after {
            continue;
        }
        out.push(constraint(
            ConstraintKind::Coincident,
            &[
                at(new(i), travel_end(&pieces[i])),
                at(new(j), travel_start(&pieces[j])),
            ],
            None,
        ));
    }
    let Some(lead) = lead else {
        return out;
    };
    let key = edge(new(lead));
    for (k, p) in pieces.iter().enumerate() {
        let tie = match p.source {
            Source::Curve(_) if untied(k) => continue,
            Source::Curve(i) => {
                // its own side: the chain's, the other way where the chain
                // runs against the curve
                let own = if p.reversed {
                    -offset.distance
                } else {
                    offset.distance
                };
                constraint(
                    ConstraintKind::Offset,
                    &[edge(chain[i].0), edge(new(k)), key],
                    Some(own),
                )
            }
            // a sharp knot's round: about the spline's point there
            Source::Corner {
                after,
                inside: true,
            } => constraint(
                ConstraintKind::Offset,
                &[edge(chain[after].0), edge(new(k)), key],
                Some(offset.distance.abs()),
            ),
            Source::Corner {
                after,
                inside: false,
            } => {
                let (a, a_back) = chain[after];
                let (b, b_back) = chain[(after + 1) % chain.len()];
                let a_end = if a_back {
                    PointPos::Start
                } else {
                    PointPos::End
                };
                let b_start = if b_back {
                    PointPos::End
                } else {
                    PointPos::Start
                };
                constraint(
                    ConstraintKind::Offset,
                    &[at(a, a_end), edge(new(k)), at(b, b_start)],
                    Some(offset.distance.abs()),
                )
            }
        };
        out.push(tie);
    }
    out
}

impl SketchTool for OffsetTool {
    fn id(&self) -> &'static str {
        "sketch.offset"
    }

    fn busy(&self) -> bool {
        !self.chains.is_empty() || !self.model_picks.is_empty()
    }

    /// Its Distance can be typed before the curves are picked.
    fn fields_idle(&self) -> bool {
        true
    }

    fn takes_selection(&self) -> bool {
        true
    }

    fn takes_at(&self, p: Point2, ctx: &ToolContext<'_>) -> Option<SketchItem> {
        // the model's edge a click picks or lets go, none of the sketch's
        // own picked
        self.pick_at(ctx, p)
            .or_else(|| {
                self.chains
                    .is_empty()
                    .then(|| Self::model_curve_at(ctx, p))
                    .flatten()
            })
            .map(|geo| SketchItem::Edge { geo })
    }

    fn begin_with(&mut self, selection: &[SketchItem]) {
        self.selected = selection
            .iter()
            .filter_map(|i| match i {
                SketchItem::Edge { geo } if geo.0 >= 0 => Some(*geo),
                _ => None,
            })
            .collect();
        // the model's edges picked with the model key
        self.model_picks = selection
            .iter()
            .filter_map(|i| match i {
                SketchItem::Edge { geo } if geo.0 < 0 && !geo.is_axis() => Some(*geo),
                _ => None,
            })
            .collect();
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        self.take_selected(ctx);
        match event {
            ToolEvent::Move(p) => {
                self.cursor = Some(p);
                self.output(ctx)
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                match self.pick_at(ctx, p) {
                    Some(geo) => {
                        self.chains.push(edit::chain(ctx.model, geo));
                        self.output(ctx)
                    }
                    // with the sketch's own picked, a click elsewhere places
                    // (on one picked, over the model, as anywhere)
                    None if !self.chains.is_empty() => self.place(ctx),
                    None => match Self::model_curve_at(ctx, p) {
                        // one edge a click, again to let it go
                        Some(geo) => {
                            match self.model_picks.iter().position(|g| *g == geo) {
                                Some(i) => {
                                    self.model_picks.remove(i);
                                }
                                None => self.model_picks.push(geo),
                            }
                            self.output(ctx)
                        }
                        None if !self.busy() => self.output(ctx),
                        None => self.place(ctx),
                    },
                }
            }
            ToolEvent::SetField { index: 0, value } => {
                self.distance = value.filter(|v| *v > 0.0);
                self.output(ctx)
            }
            // Enter is OK: the offset the preview shows,
            // at the typed distance or the pointer's, as a click places it
            ToolEvent::Confirm if self.busy() => self.place(ctx),
            ToolEvent::Cancel => {
                let was = self.busy();
                *self = Self {
                    cursor: self.cursor,
                    ..Self::default()
                };
                let mut out = self.output(ctx);
                out.done = !was;
                out
            }
            _ => self.output(ctx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SketchModel;
    use crate::tools::test_support::{added, ctx, kinds};
    use cad_protocol::sketch::{GeoRef, GeometryItem, SketchState};

    #[test]
    fn a_selected_l_offsets_outward_held_to_it() {
        let line = |id, a, b| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start: a, end: b },
            construction: false,
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(1, [10.0, 0.0], [10.0, 10.0]),
            ],
            ..Default::default()
        });
        let c = ctx(&m);
        let mut t = OffsetTool::new();
        t.begin_with(&[
            SketchItem::Edge { geo: GeoId(0) },
            SketchItem::Edge { geo: GeoId(1) },
        ]);
        t.handle(ToolEvent::Move([5.0, -3.0]), &c);
        t.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(2.0),
            },
            &c,
        );
        let out = t.handle(ToolEvent::Click([5.0, -3.0]), &c);
        assert_eq!(
            added(&out.commit),
            vec![
                Geometry::Line {
                    start: [0.0, -2.0],
                    end: [12.0, -2.0]
                },
                Geometry::Line {
                    start: [12.0, -2.0],
                    end: [12.0, 10.0]
                },
            ],
            "the selected lines, as a chain"
        );
        // carried on to meet at the corner, a coincident there; a tie a line
        let k = kinds(&out.commit);
        let count = |x| k.iter().filter(|y| **y == x).count();
        assert_eq!(count(ConstraintKind::Coincident), 1, "{k:?}");
        assert_eq!(count(ConstraintKind::Offset), 2, "{k:?}");
        assert_eq!(k.len(), 3, "{k:?}");
        assert!(out.done);
    }

    /// A rectangle drawn twice over offsets once, its copy
    /// selected with it or a click taking its chain: four lines, never a
    /// chain round it twice or a second offset over the first.
    #[test]
    fn an_outline_drawn_twice_offsets_once() {
        let corners = [[0.0, 0.0], [30.0, 0.0], [30.0, 12.0], [0.0, 12.0]];
        let geometry = (0..8)
            .map(|i| GeometryItem {
                id: GeoId(i),
                geometry: Geometry::Line {
                    start: corners[i as usize % 4],
                    end: corners[(i as usize + 1) % 4],
                },
                construction: true,
            })
            .collect();
        let m = SketchModel::new(SketchState {
            geometry,
            ..Default::default()
        });
        let c = ctx(&m);
        let typed = |t: &mut OffsetTool| {
            t.handle(
                ToolEvent::SetField {
                    index: 0,
                    value: Some(2.0),
                },
                &c,
            );
        };
        let mut t = OffsetTool::new();
        t.begin_with(
            &(0..8)
                .map(|i| SketchItem::Edge { geo: GeoId(i) })
                .collect::<Vec<_>>(),
        );
        t.handle(ToolEvent::Move([15.0, 6.0]), &c);
        typed(&mut t);
        let out = t.handle(ToolEvent::Confirm, &c);
        assert_eq!(added(&out.commit).len(), 4, "selected: {:?}", out.commit);
        let mut t = OffsetTool::new();
        typed(&mut t);
        t.handle(ToolEvent::Click([15.0, 0.0]), &c);
        let out = t.handle(ToolEvent::Click([15.0, 6.0]), &c);
        assert_eq!(added(&out.commit).len(), 4, "clicked: {:?}", out.commit);
    }

    /// A Distance typed before any curve is picked is kept (`fields_idle`,
    /// as a fillet's radius): the curve picked then offsets by it, not by
    /// where the pointer is (the keys were dropped).
    #[test]
    fn a_distance_typed_before_the_pick_is_kept() {
        let m = SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [10.0, 0.0],
                },
                construction: false,
            }],
            ..Default::default()
        });
        let c = ctx(&m);
        let mut t = OffsetTool::new();
        assert!(t.fields_idle());
        let out = t.handle(ToolEvent::Move([5.0, -6.0]), &c);
        assert_eq!(out.fields.len(), 1, "its Distance, before a pick");
        let out = t.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(3.0),
            },
            &c,
        );
        assert!(out.fields[0].locked);
        t.handle(ToolEvent::Click([5.0, 0.05]), &c);
        t.handle(ToolEvent::Move([5.0, -6.0]), &c);
        let out = t.handle(ToolEvent::Click([5.0, -6.0]), &c);
        assert_eq!(
            added(&out.commit),
            vec![Geometry::Line {
                start: [0.0, -3.0],
                end: [10.0, -3.0]
            }],
            "3 to the pointer's side, not 6"
        );
    }

    /// Enter places the offset the preview shows, at the
    /// pointer's distance with nothing typed; with nothing picked it does
    /// nothing.
    #[test]
    fn enter_places_the_offset_at_the_pointers_distance() {
        let m = SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [10.0, 0.0],
                },
                construction: false,
            }],
            ..Default::default()
        });
        let c = ctx(&m);
        let mut t = OffsetTool::new();
        let out = t.handle(ToolEvent::Confirm, &c);
        assert!(out.commit.is_empty() && !out.done, "nothing picked");
        t.handle(ToolEvent::Click([5.0, 0.05]), &c);
        t.handle(ToolEvent::Move([5.0, 3.0]), &c);
        let out = t.handle(ToolEvent::Confirm, &c);
        assert_eq!(
            added(&out.commit),
            vec![Geometry::Line {
                start: [0.0, 3.0],
                end: [10.0, 3.0]
            }]
        );
        assert!(out.done);
    }

    /// (A curve by control points would not
    /// offset): one of degree 4, clicked and offset by a typed distance, is
    /// offset to a spline of degree 4, held to nothing (a spline's offset
    /// is held at its ends only); a slot's offset is held once each, its
    /// joins tangent end to end, its arcs about their centres at the
    /// distance, its lines by their tangents.
    #[test]
    fn every_curve_offsets_a_spline_to_its_degree_held_by_one_offset() {
        let curve = crate::spline::by_poles_of_degree(
            &[
                [0.0, 0.0],
                [10.0, 10.0],
                [20.0, -5.0],
                [30.0, 8.0],
                [40.0, 0.0],
            ],
            4,
        )
        .unwrap();
        let m = SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: curve,
                construction: false,
            }],
            ..Default::default()
        });
        let c = ctx(&m);
        let mut t = OffsetTool::new();
        t.handle(ToolEvent::Click([0.0, 0.0]), &c);
        t.handle(ToolEvent::Move([20.0, -12.0]), &c);
        t.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(2.0),
            },
            &c,
        );
        let out = t.handle(ToolEvent::Click([20.0, -12.0]), &c);
        let made = added(&out.commit);
        assert!(
            matches!(made.as_slice(), [Geometry::BSpline { degree: 4, .. }]),
            "{made:?}"
        );
        assert_eq!(
            kinds(&out.commit),
            vec![ConstraintKind::Offset],
            "held to its curve all along"
        );
        assert!(out.done);
        // a slot: two lines, two half circles, end to end and tangent
        let line = |a: [f64; 2], b: [f64; 2]| Geometry::Line { start: a, end: b };
        let half = |cx: f64, from: f64| Geometry::Arc {
            center: [cx, 0.0],
            radius: 5.0,
            start_angle: from,
            end_angle: from + std::f64::consts::PI,
        };
        let items = [
            line([0.0, -5.0], [20.0, -5.0]),
            half(20.0, -std::f64::consts::FRAC_PI_2),
            line([20.0, 5.0], [0.0, 5.0]),
            half(0.0, std::f64::consts::FRAC_PI_2),
        ];
        let m = SketchModel::new(SketchState {
            geometry: items
                .into_iter()
                .enumerate()
                .map(|(i, geometry)| GeometryItem {
                    id: GeoId(i as i32),
                    geometry,
                    construction: false,
                })
                .collect(),
            ..Default::default()
        });
        let c = ctx(&m);
        let mut t = OffsetTool::new();
        t.handle(ToolEvent::Click([10.0, 5.0]), &c);
        t.handle(ToolEvent::Move([10.0, 9.0]), &c);
        let out = t.handle(ToolEvent::Click([10.0, 9.0]), &c);
        assert_eq!(added(&out.commit).len(), 4);
        // one Offset relation, a tie a curve, nothing joined where the
        // slot is smooth (the ties hold the ends abreast of the slot's)
        let k = kinds(&out.commit);
        assert_eq!(k, vec![ConstraintKind::Offset; 4], "{k:?}");
        let ties: Vec<(Option<GeoRef>, Option<f64>)> = out
            .commit
            .iter()
            .filter_map(|op| match op {
                SketchOp::AddConstraint { third, value, .. } => Some((*third, *value)),
                _ => None,
            })
            .collect();
        let key = ties[0].0;
        assert!(key.is_some());
        for (third, value) in &ties {
            assert_eq!(*third, key, "one offset");
            assert!((value.unwrap().abs() - 4.0).abs() < 1e-9, "{value:?}");
            assert_eq!(value.unwrap().signum(), ties[0].1.unwrap().signum());
        }
    }

    /// The model's edges offset, one a click, those that
    /// meet joined; the copies held to the model's edges (parallel at the
    /// distance), which the offset projects. With the sketch's own picked,
    /// a click over the model places.
    #[test]
    fn the_models_edges_offset_held_to_it() {
        use crate::model::underlay_id;
        use cad_core::ids::{ElementKind, ElementName};
        use cad_protocol::methods::feature::ElementRef;
        use cad_protocol::sketch::UnderlayItem;
        let mut m = SketchModel::new(SketchState::default());
        let edge_of = |i, start, end| UnderlayItem {
            source: ElementRef {
                object: "Pad".into(),
                element: ElementName::new(ElementKind::Edge, i),
            },
            geometry: Geometry::Line { start, end },
            in_plane: true,
            crosses: false,
            space: None,
        };
        m.set_underlay(vec![
            edge_of(1, [0.0, 0.0], [10.0, 0.0]),
            edge_of(2, [10.0, 0.0], [10.0, 10.0]),
        ]);
        let c = ctx(&m);
        let mut t = OffsetTool::new();
        t.handle(ToolEvent::Click([5.0, 0.05]), &c);
        // by its end: the edge still (its end is no curve to offset)
        let out = t.handle(ToolEvent::Click([10.05, 9.8]), &c);
        assert!(t.busy());
        assert_eq!(
            out.preview
                .iter()
                .filter(|p| matches!(p, Preview::Lit { picked: true, .. }))
                .count(),
            2,
            "the picked edges lit"
        );
        t.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(2.0),
            },
            &c,
        );
        let out = t.handle(ToolEvent::Click([5.0, -3.0]), &c);
        assert_eq!(
            added(&out.commit),
            vec![
                Geometry::Line {
                    start: [0.0, -2.0],
                    end: [12.0, -2.0]
                },
                Geometry::Line {
                    start: [12.0, -2.0],
                    end: [12.0, 10.0]
                },
            ],
            "one chain, met at the corner"
        );
        let to_model = out.commit.iter().any(|op| {
            matches!(op, SketchOp::AddConstraint { kind: ConstraintKind::Offset, first, .. } if first.geo == underlay_id(0))
        });
        assert!(to_model && out.done, "{:?}", out.commit);
        // the sketch's own picked: a click over the model places
        m.set_state(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 5.0],
                    end: [10.0, 5.0],
                },
                construction: false,
            }],
            ..Default::default()
        });
        let c = ctx(&m);
        let mut t = OffsetTool::new();
        t.handle(ToolEvent::Click([5.0, 5.05]), &c);
        let out = t.handle(ToolEvent::Click([5.0, 0.05]), &c);
        let placed = added(&out.commit);
        assert!(
            matches!(placed.as_slice(), [Geometry::Line { start, end }]
                if (start[1] - 0.05).abs() < 1e-9 && (end[1] - 0.05).abs() < 1e-9),
            "placed where clicked: {placed:?}"
        );
    }
}
