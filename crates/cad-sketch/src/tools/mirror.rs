//! Mirror Entities: what is selected before it starts (or
//! clicked once it runs, Enter when done), then the line to mirror about.
//! A construction line among what was selected is taken as that line, as
//! a centreline is. The copies are held symmetric to their
//! originals about it (each end, a circle's centre with its radius
//! equal, a spline's every control point), so they follow. The tool ends
//! when the copies are made.

use super::{Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, curve_at};
use crate::autoconstrain::{at, constraint, edge};
use crate::edit;
use crate::items::SketchItem;
use cad_protocol::sketch::{
    ConstraintKind, GeoId, Geometry, Point2, PointPos, SketchOp, pending_geo,
};
use cad_words::sketch::tools_mirror as words;

#[derive(Debug, Default)]
pub struct MirrorTool {
    picked: Vec<GeoId>,
    /// What was selected, sorted into entities and the line once the model
    /// is at hand.
    selected: Vec<GeoId>,
    /// Done picking: the next click is the line to mirror about.
    axis_next: bool,
    cursor: Option<Point2>,
}

/// What holds an ellipse's copy (its place `i` among the batch's new curves,
/// its axes the two from place `parts`) to the original, as
/// [`crate::relations::mirror_relations`] holds two.
fn ellipse_ties(
    model: &crate::model::SketchModel,
    geo: GeoId,
    i: usize,
    parts: usize,
    axis: GeoId,
) -> Vec<SketchOp> {
    let lines: Vec<GeoId> = model
        .state
        .constraints
        .iter()
        .filter(|c| {
            c.kind == ConstraintKind::InternalAlignment
                && c.first.pos == PointPos::None
                && c.second.map(|s| s.geo) == Some(geo)
        })
        .map(|c| c.first.geo)
        .collect();
    let [own_major, own_minor, ..] = lines.as_slice() else {
        return vec![];
    };
    let (new, major, minor) = (pending_geo(i), pending_geo(parts), pending_geo(parts + 1));
    let sym = |p, q| constraint(ConstraintKind::Symmetric, &[p, q, edge(axis)], None);
    let mut out = vec![sym(at(geo, PointPos::Mid), at(new, PointPos::Mid))];
    if matches!(
        model.geometry(geo).map(|g| &g.geometry),
        Some(Geometry::Ellipse { .. })
    ) {
        out.push(sym(at(*own_major, PointPos::End), at(major, PointPos::End)));
        out.push(constraint(
            ConstraintKind::Equal,
            &[edge(*own_minor), edge(minor)],
            None,
        ));
    } else {
        // a mirrored arc runs the other way; its centre and ends hold it
        out.push(sym(at(geo, PointPos::Start), at(new, PointPos::End)));
        out.push(sym(at(geo, PointPos::End), at(new, PointPos::Start)));
    }
    out
}

impl MirrorTool {
    pub fn new() -> Self {
        Self::default()
    }

    /// What a click at `p` takes: while picking, a curve (in, or out
    /// again); then the line to mirror about ([`Self::axis_at`]: the
    /// model's too), one with something else to mirror. Its hover too
    /// (`takes_at`).
    fn pick_at(&self, ctx: &ToolContext<'_>, p: Point2) -> Option<GeoId> {
        if !self.axis_next {
            return curve_at(ctx, p);
        }
        let geo = Self::axis_at(ctx, p)?;
        (Self::line(ctx, geo).is_some() && self.picked.iter().any(|g| *g != geo)).then_some(geo)
    }

    fn line(ctx: &ToolContext<'_>, geo: GeoId) -> Option<(Point2, Point2)> {
        match crate::relations::shape(ctx.model, geo) {
            Some(Geometry::Line { start, end }) => Some((*start, *end)),
            _ => None,
        }
    }

    /// The line to mirror about under `p`: the sketch's own, else one of its
    /// axes, or a line of the model or of another sketch
    /// under it (a linear model edge), which the mirror then projects
    /// ([`crate::underlay`]) and holds its copies to.
    fn axis_at(ctx: &ToolContext<'_>, p: Point2) -> Option<GeoId> {
        if let Some(geo) = curve_at(ctx, p) {
            return Some(geo);
        }
        // an axis, or a line of the model or another sketch: what a line is
        // (`LINE`), through the one picker, as far as the pointer reaches
        ctx.take(p, cad_tools::Picks::LINE, |item| {
            item.geo()
                .is_some_and(|g| g.is_axis() || crate::model::underlay_index(g).is_some())
        })
        .and_then(|item| item.geo())
    }

    /// Sorts the selection: a construction line among it, an axis, or a line
    /// of the model (picked with the model key) or of another sketch, is the
    /// line to mirror about, and the mirror is made at once.
    fn take_selected(&mut self, ctx: &ToolContext<'_>) -> Option<GeoId> {
        let selected = std::mem::take(&mut self.selected);
        if selected.is_empty() {
            return None;
        }
        let axes: Vec<GeoId> = selected
            .iter()
            .copied()
            .filter(|g| {
                Self::line(ctx, *g).is_some()
                    && (g.0 < 0 || ctx.model.geometry(*g).is_some_and(|i| i.construction))
            })
            .collect();
        // what is not the sketch's own mirrors nothing
        self.picked = selected.into_iter().filter(|g| g.0 >= 0).collect();
        self.axis_next = !self.picked.is_empty();
        match axes.as_slice() {
            [axis] if self.picked.iter().any(|g| g != axis) => {
                self.picked.retain(|g| g != axis);
                Some(*axis)
            }
            _ => None,
        }
    }

    fn mirror(&self, ctx: &ToolContext<'_>, axis: GeoId) -> Option<ToolOutput> {
        // a text or a copy of a template is never mirrored a curve at a time
        let all: Vec<GeoId> = self.picked.iter().copied().chain([axis]).collect();
        if let Some(why) = super::whole_only(ctx.model, &all, words::MIRROR) {
            let mut out = self.output(ctx);
            out.hint = why;
            return Some(out);
        }
        let (a, b) = Self::line(ctx, axis)?;
        let mut commit = vec![];
        let mut relations = vec![];
        let mut ellipses: Vec<(GeoId, usize)> = vec![];
        for (i, geo) in self.picked.iter().filter(|g| **g != axis).enumerate() {
            let item = ctx.model.geometry(*geo)?;
            let copy = edit::mirror(&item.geometry, a, b)?;
            let new = pending_geo(i);
            let sym = |p, q| constraint(ConstraintKind::Symmetric, &[p, q, edge(axis)], None);
            match &item.geometry {
                Geometry::Point { .. } => {
                    relations.push(sym(at(*geo, PointPos::Start), at(new, PointPos::Start)))
                }
                Geometry::Line { .. } => {
                    relations.push(sym(at(*geo, PointPos::Start), at(new, PointPos::Start)));
                    relations.push(sym(at(*geo, PointPos::End), at(new, PointPos::End)));
                }
                // a mirrored arc runs the other way: its start is the
                // image of the old end
                Geometry::Arc { .. } => {
                    relations.push(sym(at(*geo, PointPos::Start), at(new, PointPos::End)));
                    relations.push(sym(at(*geo, PointPos::End), at(new, PointPos::Start)));
                    relations.push(constraint(
                        ConstraintKind::Equal,
                        &[edge(*geo), edge(new)],
                        None,
                    ));
                }
                Geometry::Circle { .. } => {
                    relations.push(sym(at(*geo, PointPos::Mid), at(new, PointPos::Mid)));
                    relations.push(constraint(
                        ConstraintKind::Equal,
                        &[edge(*geo), edge(new)],
                        None,
                    ));
                }
                // a B-spline: by its control points, shown on both, each
                // of the copy's symmetric to the original's
                Geometry::BSpline { .. } => relations.push(SketchOp::HoldMirror {
                    original: *geo,
                    copy: new,
                    axis,
                }),
                // an ellipse, or a piece of one: mirrored with its axes and
                // foci (below), and held as Symmetric holds two
                _ => ellipses.push((*geo, i)),
            }
            commit.push(SketchOp::AddGeometry {
                geometry: copy,
                construction: item.construction,
            });
        }
        if commit.is_empty() {
            return None;
        }
        // an ellipse's own geometry comes after every copy, four curves each
        let mut parts = commit.len();
        for (geo, i) in &ellipses {
            let Some(SketchOp::AddGeometry { geometry, .. }) = commit.get(*i) else {
                continue;
            };
            if let Some((f, _, _)) = crate::ellipse::Frame::of(geometry) {
                let axes = super::ellipse::axes_ops_at(&f, *i, parts);
                commit.extend(axes);
                relations.extend(ellipse_ties(ctx.model, *geo, *i, parts, axis));
                parts += 4;
            }
        }
        commit.extend(relations);
        Some(ToolOutput {
            commit,
            commit_name: words::MIRROR_2,
            done: true,
            ..Default::default()
        })
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let mut preview = vec![];
        if self.axis_next
            && let Some(p) = self.cursor
            && let Some(axis) = self.pick_at(ctx, p)
            && let Some((a, b)) = Self::line(ctx, axis)
        {
            // the model's line lit, what a click takes (an axis lights as
            // what is under the pointer does)
            if axis.0 < 0 && !axis.is_axis() {
                preview.push(Preview::Lit {
                    geometry: Geometry::Line { start: a, end: b },
                    picked: false,
                });
            }
            for geo in self.picked.iter().filter(|g| **g != axis) {
                // each copy as it is made: construction when its curve is
                if let Some((copy, construction)) = ctx.model.geometry(*geo).and_then(|i| {
                    edit::mirror(&i.geometry, a, b).map(|copy| (copy, i.construction))
                }) {
                    preview.push(Preview::Geometry {
                        geometry: copy,
                        construction,
                    });
                }
            }
        }
        ToolOutput {
            preview,
            hint: if self.axis_next {
                words::CLICK_THE_LINE_TO_MIRROR_ABOUT.into()
            } else if self.picked.is_empty() {
                words::CLICK_WHAT_TO_MIRROR_THEN_ENTER.into()
            } else {
                words::count_picked_enter_then_click_the(self.picked.len())
            },
            ..Default::default()
        }
    }
}

impl SketchTool for MirrorTool {
    fn id(&self) -> &'static str {
        "sketch.mirror"
    }

    fn busy(&self) -> bool {
        !self.picked.is_empty()
    }

    fn takes_at(&self, p: Point2, ctx: &ToolContext<'_>) -> Option<SketchItem> {
        self.pick_at(ctx, p).map(|geo| SketchItem::Edge { geo })
    }

    fn takes_selection(&self) -> bool {
        true
    }

    fn begin_with(&mut self, selection: &[SketchItem]) {
        self.selected = selection
            .iter()
            .filter_map(|i| match i {
                // the axes, the model's and other sketches' lines too: one
                // may be the line to mirror about
                SketchItem::Edge { geo } => Some(*geo),
                SketchItem::Point { geo, .. } if geo.0 >= 0 => Some(*geo),
                _ => None,
            })
            .collect();
        self.selected.dedup();
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        if let Some(axis) = self.take_selected(ctx)
            && let Some(out) = self.mirror(ctx, axis)
        {
            return out;
        }
        match event {
            ToolEvent::Move(p) => {
                self.cursor = Some(p);
                self.output(ctx)
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                let Some(geo) = self.pick_at(ctx, p) else {
                    let mut out = self.output(ctx);
                    if self.axis_next && curve_at(ctx, p).is_some() {
                        out.hint = words::MIRROR_ABOUT_A_LINE.into();
                    }
                    return out;
                };
                if self.axis_next {
                    return self.mirror(ctx, geo).unwrap_or_else(|| self.output(ctx));
                }
                if let Some(i) = self.picked.iter().position(|g| *g == geo) {
                    self.picked.remove(i);
                } else {
                    self.picked.push(geo);
                }
                self.output(ctx)
            }
            ToolEvent::Confirm | ToolEvent::Finish if !self.picked.is_empty() => {
                self.axis_next = true;
                self.output(ctx)
            }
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
    use cad_protocol::sketch::{GeometryItem, SketchState};

    #[test]
    fn a_line_and_a_circle_mirror_about_a_centerline() {
        let m = SketchModel::new(SketchState {
            geometry: vec![
                GeometryItem {
                    id: GeoId(0),
                    geometry: Geometry::Line {
                        start: [0.0, -10.0],
                        end: [0.0, 10.0],
                    },
                    construction: true,
                },
                GeometryItem {
                    id: GeoId(1),
                    geometry: Geometry::Line {
                        start: [3.0, 0.0],
                        end: [8.0, 5.0],
                    },
                    construction: false,
                },
                GeometryItem {
                    id: GeoId(2),
                    geometry: Geometry::Circle {
                        center: [6.0, -4.0],
                        radius: 2.0,
                    },
                    construction: false,
                },
            ],
            ..Default::default()
        });
        let c = ctx(&m);
        let mut t = MirrorTool::new();
        t.begin_with(&[
            SketchItem::Edge { geo: GeoId(1) },
            SketchItem::Edge { geo: GeoId(2) },
            SketchItem::Edge { geo: GeoId(0) },
        ]);
        let out = t.handle(ToolEvent::Move([20.0, 20.0]), &c);
        assert_eq!(
            added(&out.commit),
            vec![
                Geometry::Line {
                    start: [-3.0, 0.0],
                    end: [-8.0, 5.0]
                },
                Geometry::Circle {
                    center: [-6.0, -4.0],
                    radius: 2.0
                },
            ]
        );
        let k = kinds(&out.commit);
        assert_eq!(
            k,
            [
                ConstraintKind::Symmetric,
                ConstraintKind::Symmetric,
                ConstraintKind::Symmetric,
                ConstraintKind::Equal
            ]
        );
        assert!(out.done);
    }

    /// The sketch's axes are lines to mirror about, clicked or selected
    /// before the tool starts.
    #[test]
    fn a_point_mirrors_about_an_axis() {
        let m = SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Point { at: [-37.0, -22.0] },
                construction: false,
            }],
            ..Default::default()
        });
        let c = ctx(&m);
        let point = SketchItem::Point {
            geo: GeoId(0),
            pos: PointPos::Start,
        };
        let mut t = MirrorTool::new();
        t.begin_with(&[point]);
        let out = t.handle(ToolEvent::Click([0.0, 30.0]), &c);
        assert_eq!(added(&out.commit), [Geometry::Point { at: [37.0, -22.0] }]);
        assert_eq!(kinds(&out.commit), [ConstraintKind::Symmetric]);
        assert!(out.done);
        let mut t = MirrorTool::new();
        let across = SketchItem::Edge { geo: GeoId::H_AXIS };
        t.begin_with(&[point, across]);
        let out = t.handle(ToolEvent::Move([90.0, 90.0]), &c);
        assert_eq!(added(&out.commit), [Geometry::Point { at: [-37.0, 22.0] }]);
    }

    /// A spline's copy is held live by its control points:
    /// a `hold_mirror` of it, after it, about the line.
    #[test]
    fn a_splines_copy_is_held_by_its_control_points() {
        let m = SketchModel::new(SketchState {
            geometry: vec![
                GeometryItem {
                    id: GeoId(0),
                    geometry: crate::spline::by_poles(&[
                        [2.0, 0.0],
                        [4.0, 5.0],
                        [8.0, 5.0],
                        [10.0, 0.0],
                    ])
                    .unwrap(),
                    construction: false,
                },
                GeometryItem {
                    id: GeoId(1),
                    geometry: Geometry::Line {
                        start: [0.0, -10.0],
                        end: [0.0, 10.0],
                    },
                    construction: true,
                },
            ],
            ..Default::default()
        });
        let c = ctx(&m);
        let mut t = MirrorTool::new();
        t.begin_with(&[
            SketchItem::Edge { geo: GeoId(0) },
            SketchItem::Edge { geo: GeoId(1) },
        ]);
        let out = t.handle(ToolEvent::Move([20.0, 20.0]), &c);
        assert_eq!(added(&out.commit).len(), 1);
        assert_eq!(
            out.commit.last(),
            Some(&SketchOp::HoldMirror {
                original: GeoId(0),
                copy: pending_geo(0),
                axis: GeoId(1),
            })
        );
    }

    /// About a line of the model under the sketch, picked
    /// once the tool runs or selected with what to mirror (a linear
    /// model edge); the copies are held symmetric about it. (Off the sketch's
    /// axis: where a line lies on one, the axis is taken.)
    #[test]
    fn mirrors_about_a_line_of_the_model() {
        use crate::model::underlay_id;
        use cad_core::ids::{ElementKind, ElementName};
        use cad_protocol::methods::feature::ElementRef;
        use cad_protocol::sketch::UnderlayItem;
        let mut m = SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [3.0, 0.0],
                    end: [8.0, 5.0],
                },
                construction: false,
            }],
            ..Default::default()
        });
        m.set_underlay(vec![UnderlayItem {
            source: ElementRef {
                object: "Pad".into(),
                element: ElementName::new(ElementKind::Edge, 4),
            },
            geometry: Geometry::Line {
                start: [-1.0, -10.0],
                end: [-1.0, 10.0],
            },
            in_plane: true,
            crosses: false,
            space: None,
        }]);
        let c = ctx(&m);
        let axis = underlay_id(0);
        let mirrored = vec![Geometry::Line {
            start: [-5.0, 0.0],
            end: [-10.0, 5.0],
        }];
        // picked once it runs: lit while the pointer is on it
        let mut t = MirrorTool::new();
        t.handle(ToolEvent::Click([5.5, 2.5]), &c);
        t.handle(ToolEvent::Confirm, &c);
        let hover = t.handle(ToolEvent::Move([-0.95, 3.0]), &c);
        assert!(hover.preview.contains(&Preview::Lit {
            geometry: Geometry::Line {
                start: [-1.0, -10.0],
                end: [-1.0, 10.0]
            },
            picked: false
        }));
        // by its end, the line still
        let out = t.handle(ToolEvent::Click([-0.95, 9.8]), &c);
        assert_eq!(added(&out.commit), mirrored);
        let held_to_it = out.commit.iter().all(|op| match op {
            SketchOp::AddConstraint { third, .. } => third.is_some_and(|r| r.geo == axis),
            _ => true,
        });
        assert!(held_to_it && kinds(&out.commit).len() == 2);
        // selected with it (the model key): made at once
        let mut t = MirrorTool::new();
        t.begin_with(&[
            SketchItem::Edge { geo: GeoId(0) },
            SketchItem::Edge { geo: axis },
        ]);
        let out = t.handle(ToolEvent::Move([20.0, 20.0]), &c);
        assert_eq!(added(&out.commit), mirrored);
        // the model's line alone: nothing to mirror, nothing waits
        let mut t = MirrorTool::new();
        t.begin_with(&[SketchItem::Edge { geo: axis }]);
        let out = t.handle(ToolEvent::Move([20.0, 20.0]), &c);
        assert!(out.commit.is_empty() && !t.busy());
    }
}
