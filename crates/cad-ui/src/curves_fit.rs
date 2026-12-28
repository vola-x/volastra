//! Fit Curve on Freeform's Curves:
//! the curves selected that run end to end (an edge
//! duplicated into the Curves, a chain of them) made one control point
//! curve within a tolerance, of degree 3 or 5 (`cad_sketch::fit`). The
//! Curves show it in their place while the values change; ↵ or a
//! right-click keeps it as one step of the part's Undo, the curve selected;
//! Esc puts them back. What held the run's two ends to other curves holds the
//! new curve's. GPUI-free; its card `curves_fit_view.rs`, the app's side in
//! `app_transform.rs`.

use crate::value_field::ValueField;
use cad_protocol::sketch::{
    Constraint, GeoId, GeoRef, Point3, PointPos, SketchOp, SketchState, SpaceShape, pending_geo,
};
use cad_sketch::fit::{self, Fit};
use cad_sketch::items::SketchItem;
use cad_words::ui::curves_fit as words;

/// The tolerance it starts at, in millimetres.
pub const TOLERANCE: f64 = 0.01;
/// The degrees it offers, the first the one it starts at.
pub const DEGREES: [usize; 2] = [3, 5];
/// About how many points along the curves the fit goes through.
const SAMPLES: usize = 400;

/// The session, while it runs.
#[derive(Clone, Debug)]
pub struct CurvesFit {
    /// The Curves as the engine held them when it began.
    pub before: SketchState,
    /// The curves it replaces, in the order they run, each with whether it
    /// runs backwards there.
    pub run: Vec<(GeoId, bool)>,
    samples: Vec<Point3>,
    pub tolerance: f64,
    pub degree: usize,
    /// The curve as the values make it; `None` where they make none.
    pub fit: Option<Fit>,
    /// The tolerance typed.
    pub entry: Option<ValueField>,
}

impl CurvesFit {
    /// Begun on the curves of `selection` in the Curves `truth`; why not, in
    /// words, where they are no run of curves.
    pub fn begin(
        truth: &SketchState,
        selection: &[SketchItem],
        tolerance: f64,
        degree: usize,
    ) -> Result<Self, cad_words::Text> {
        let space = truth
            .space
            .as_deref()
            .ok_or(words::FIT_CURVE_WORKS_ON_THE_CURVES)?;
        let mut picked: Vec<GeoId> = selection
            .iter()
            .filter_map(|i| match *i {
                SketchItem::Edge { geo } if geo.0 >= 0 => Some(geo),
                _ => None,
            })
            .collect();
        picked.sort();
        picked.dedup();
        let shapes: Vec<SpaceShape> = picked
            .iter()
            .filter_map(|g| space.geometry.get(g.0 as usize))
            .filter(|s| {
                matches!(
                    s,
                    SpaceShape::Line { .. }
                        | SpaceShape::Arc { .. }
                        | SpaceShape::WholeCircle { .. }
                        | SpaceShape::BSpline { .. }
                )
            })
            .cloned()
            .collect();
        if shapes.is_empty() || shapes.len() != picked.len() {
            return Err(words::SELECT_CURVES_OF_THE_CURVES_TO.into());
        }
        let order = fit::chain(&shapes).ok_or(words::FIT_CURVE_TAKES_CURVES_THAT_RUN)?;
        let samples =
            fit::samples(&shapes, &order, SAMPLES).ok_or(words::THOSE_CURVES_HAVE_NO_LENGTH_TO)?;
        let mut f = Self {
            before: truth.clone(),
            run: order.iter().map(|(k, back)| (picked[*k], *back)).collect(),
            samples,
            tolerance,
            degree,
            fit: None,
            entry: None,
        };
        f.refit();
        Ok(f)
    }

    /// The curve again, for the values as they are now.
    pub fn refit(&mut self) {
        self.fit = fit::fit(&self.samples, self.degree, self.tolerance);
    }

    pub fn set_degree(&mut self, degree: usize) {
        self.degree = degree;
        self.refit();
    }

    /// A tolerance typed; why not where it cannot be one.
    pub fn set_tolerance(&mut self, tolerance: f64) -> Result<(), cad_words::Text> {
        if !(tolerance.is_finite() && tolerance > 0.0) {
            return Err(words::THE_TOLERANCE_IS_A_LENGTH_MORE.into());
        }
        self.tolerance = tolerance;
        self.refit();
        Ok(())
    }

    /// Its name, in the card and the part's Undo.
    pub fn title(&self) -> &'static str {
        self.name().text()
    }

    /// Its name, as a message.
    pub fn name(&self) -> cad_words::Msg {
        words::FIT_CURVE
    }

    /// The batch that makes it so: the run's curves deleted, the curve added,
    /// what held the run's ends to other curves holding its ends. Nothing
    /// where the values make no curve.
    pub fn ops(&self) -> Vec<SketchOp> {
        let Some(fit) = &self.fit else {
            return vec![];
        };
        let ids: Vec<GeoId> = self.run.iter().map(|(g, _)| *g).collect();
        // the run's own ends: where the first starts and the last ends
        let start = self.run.first().map(|&(g, back)| GeoRef {
            geo: g,
            pos: if back { PointPos::End } else { PointPos::Start },
        });
        let end = self.run.last().map(|&(g, back)| GeoRef {
            geo: g,
            pos: if back { PointPos::Start } else { PointPos::End },
        });
        let mut deleted = ids.clone();
        deleted.sort_by_key(|g| std::cmp::Reverse(*g));
        let renamed = |g: GeoId| -> GeoId {
            if g.0 < 0 {
                g
            } else {
                GeoId(g.0 - deleted.iter().filter(|d| d.0 < g.0).count() as i32)
            }
        };
        let new = pending_geo(0);
        let mut ops = vec![SketchOp::OnPlane { plane: None }];
        ops.extend(deleted.iter().map(|g| SketchOp::DeleteGeometry { geo: *g }));
        ops.push(SketchOp::AddSpace {
            shape: fit.shape.clone(),
            construction: false,
        });
        // drawn where the run's curves were, where they agree
        if let Some(n) = self.before.space.as_deref().and_then(|space| {
            cad_core::frame::drawn_together(ids.iter().map(|g| space.drawn_on(*g)))
        }) {
            ops.push(SketchOp::Drawn {
                geos: vec![new],
                normal: Some(n),
            });
        }
        let refs = |c: &Constraint| -> Vec<GeoRef> {
            std::iter::once(c.first)
                .chain(c.second)
                .chain(c.third)
                .collect()
        };
        // a run that closes round: its ends held together, as a closed
        // curve of the Curves' is
        let point = |r: Option<GeoRef>| -> Option<Point3> {
            let r = r?;
            let shape = self
                .before
                .space
                .as_deref()?
                .geometry
                .get(r.geo.0 as usize)?;
            let (s, e) = fit::ends(shape)?;
            Some(if r.pos == PointPos::Start { s } else { e })
        };
        if let (Some(a), Some(b)) = (point(start), point(end)) {
            let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
            if (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() <= 1e-6 {
                ops.push(SketchOp::AddConstraint {
                    kind: cad_protocol::sketch::ConstraintKind::Coincident,
                    first: GeoRef {
                        geo: new,
                        pos: PointPos::Start,
                    },
                    second: Some(GeoRef {
                        geo: new,
                        pos: PointPos::End,
                    }),
                    third: None,
                    value: None,
                    driving: true,
                    picked_first: None,
                });
            }
        }
        for c in &self.before.constraints {
            let rs = refs(c);
            let ends: Vec<&GeoRef> = rs
                .iter()
                .filter(|r| Some(**r) == start || Some(**r) == end)
                .collect();
            let inside = rs.iter().filter(|r| ids.contains(&r.geo)).count();
            // a hold of one end of the run to something else
            if ends.len() != 1 || inside != 1 {
                continue;
            }
            let moved = |r: GeoRef| -> GeoRef {
                if Some(r) == start {
                    GeoRef {
                        geo: new,
                        pos: PointPos::Start,
                    }
                } else if Some(r) == end {
                    GeoRef {
                        geo: new,
                        pos: PointPos::End,
                    }
                } else {
                    GeoRef {
                        geo: renamed(r.geo),
                        pos: r.pos,
                    }
                }
            };
            ops.push(SketchOp::AddConstraint {
                kind: c.kind,
                first: moved(c.first),
                second: c.second.map(moved),
                third: c.third.map(moved),
                value: c.value,
                driving: c.driving,
                picked_first: None,
            });
        }
        ops
    }

    /// The Curves as it leaves them, before the engine solves them.
    pub fn preview(&self) -> Option<SketchState> {
        let ops = self.ops();
        if ops.is_empty() {
            return None;
        }
        cad_sketch::space_transform::applied(&self.before, &ops)
    }
}
