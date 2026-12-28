//! Picking on the display list (what is under the cursor) and picking
//! model geometry in views (what a dimension or leader attaches to). Both
//! work in sheet millimetres; callers turn their pixel tolerance into
//! millimetres with the zoom.

use crate::display::{Item, Owner};
use crate::geom::{self, Bounds, P2};
use crate::layout::{AnnInfo, Layout, Projections, source_projection, view_xform};
use crate::model::{AnchorAt, Drawing, SheetId, ViewId, ViewKind, v3};
use cad_core::ids::ElementName;
use cad_protocol::methods::drawing::{Curve2, EdgeClass, ElementGeometry, ViewFrame};
use cad_words::drawing::pick as words;

/// What is under a point of a sheet, most specific first: annotations,
/// then a view's furniture (label, callouts), then its lines (each one
/// its own: `Owner::Curve`).
pub fn hit(layout: &Layout, sheet: SheetId, p: P2, tol: f64) -> Option<Owner> {
    let sd = layout.sheet(sheet)?;
    let mut best: Option<(u8, f64, Owner)> = None;
    for item in &sd.items {
        let owner = item.owner();
        let rank = match owner {
            Owner::Annotation(_) | Owner::SketchDim(..) | Owner::SketchGeo(..) => 0,
            Owner::View(_) | Owner::Label(_) | Owner::Callout(_) => 1,
            Owner::Curve { .. } | Owner::Ghost { .. } => 2,
            Owner::Format(_) | Owner::None => continue,
        };
        let d = match item {
            Item::Stroke(s) => geom::dist_to_polyline(p, &s.points) - s.width / 2.0,
            Item::Fill(f) => {
                if geom::inside_rings(p, &f.rings) {
                    0.0
                } else {
                    f.rings
                        .iter()
                        .map(|r| {
                            let mut closed = r.clone();
                            if let Some(first) = r.first() {
                                closed.push(*first);
                            }
                            geom::dist_to_polyline(p, &closed)
                        })
                        .fold(f64::INFINITY, f64::min)
                }
            }
            Item::Text(t) => {
                let b = t.bounds();
                if b.contains(p) { 0.0 } else { box_dist(&b, p) }
            }
            Item::Picture(x) => box_dist(&x.rect, p),
        };
        if d > tol {
            continue;
        }
        let better = match best {
            None => true,
            Some((r, bd, _)) => rank < r || (rank == r && d < bd),
        };
        if better {
            best = Some((rank, d, owner));
        }
    }
    // Blank space in a view is blank: the view is taken by its
    // grip, its lines one by one.
    // A table, a note or a tolerance frame is not: an empty cell of a table
    // is the table's, after any line drawn there.
    best.map(|(_, _, o)| o).or_else(|| {
        let on = |i: &AnnInfo| i.sheet == sheet && i.text_box.is_some_and(|b| b.contains(p));
        let (id, _) = layout.annotations.iter().rfind(|(_, i)| on(i))?;
        Some(Owner::Annotation(*id))
    })
}

fn box_dist(b: &Bounds, p: P2) -> f64 {
    let dx = (b.min[0] - p[0]).max(p[0] - b.max[0]).max(0.0);
    let dy = (b.min[1] - p[1]).max(p[1] - b.max[1]).max(0.0);
    dx.hypot(dy)
}

/// Which kind of model geometry was picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    Vertex,
    /// A circle's or arc's centre.
    Centre,
    Edge,
}

/// A view's line as model geometry, for a tool started with lines
/// selected (tools take their input before or after they start).
/// `None` for lines that are no model edge (a section's cut).
pub fn curve_pick(
    d: &Drawing,
    layout: &Layout,
    projections: &dyn Projections,
    view: ViewId,
    curve: u32,
) -> Option<ModelPick> {
    let v = d.view(view)?;
    let info = layout.views.get(&view)?;
    let c = source_projection(d, projections, v)?
        .curves
        .get(curve as usize)?;
    let source = c.source.clone()?;
    let outline = c.class == EdgeClass::Silhouette;
    if !outline && !source.as_str().starts_with("Edge") {
        return None;
    }
    let x = view_xform(d, v);
    let pts = geom::flatten(&c.curve, 0.02 / x.scale.max(1e-9));
    let mid = pts.get(pts.len() / 2).copied().unwrap_or([0.0, 0.0]);
    Some(as_assembled(
        d,
        ModelPick {
            component: c.component.clone(),
            view,
            kind: PickKind::Edge,
            element: source,
            at: if outline {
                AnchorAt::Silhouette
            } else {
                AnchorAt::Whole
            },
            point: x.to_sheet(mid),
            curve: Some(c.curve.clone()),
            provisional: provisional(&info.frame, &c.curve),
        },
    ))
}

/// A view's point (a model vertex projected, its index among the view's
/// points) as model geometry, for a tool started with it selected
/// (a dimension's vertices picked first).
pub fn point_pick(
    d: &Drawing,
    layout: &Layout,
    projections: &dyn Projections,
    view: ViewId,
    point: u32,
) -> Option<ModelPick> {
    let v = d.view(view)?;
    let info = layout.views.get(&view)?;
    let pt = source_projection(d, projections, v)?
        .points
        .get(point as usize)?;
    let x = view_xform(d, v);
    Some(as_assembled(
        d,
        ModelPick {
            component: pt.component.clone(),
            view,
            kind: PickKind::Vertex,
            element: pt.source.clone(),
            at: AnchorAt::Whole,
            point: x.to_sheet(pt.at),
            curve: None,
            provisional: ElementGeometry::Point {
                at: to3(&info.frame, pt.at),
            },
        },
    ))
}

/// Which of a view's points a vertex pick is (its index), to select it.
pub fn point_index(d: &Drawing, projections: &dyn Projections, m: &ModelPick) -> Option<u32> {
    if m.kind != PickKind::Vertex {
        return None;
    }
    let v = d.view(m.view)?;
    source_projection(d, projections, v)?
        .points
        .iter()
        .position(|pt| pt.source == m.element && pt.component == m.component)
        .map(|i| i as u32)
}

/// Model geometry under the cursor in a view.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelPick {
    pub view: ViewId,
    /// Of an assembly's view: the component it is on.
    pub component: Option<cad_core::ids::ObjectName>,
    pub kind: PickKind,
    pub element: ElementName,
    pub at: AnchorAt,
    /// Where it is on the sheet (the snapped point for vertices and
    /// centres, the nearest point for edges).
    pub point: P2,
    /// The curve picked (edges and centres), in the view frame.
    pub curve: Option<Curve2>,
    /// A first guess at its geometry, from the view, until the engine says.
    pub provisional: ElementGeometry,
}

/// Whether `a` and `b` are the same geometry picked twice. A curved face's two
/// outlines name one face and are two lines: a cylinder's diameter is between
/// them.
pub fn same(a: &ModelPick, b: &ModelPick) -> bool {
    if a.element != b.element || a.at != b.at || a.component != b.component {
        return false;
    }
    match (a.at, &a.curve, &b.curve) {
        (
            AnchorAt::Silhouette,
            Some(Curve2::Line { start, end }),
            Some(Curve2::Line { start: p, end: q }),
        ) => {
            // a piece of the same line is the same outline
            let along = geom::norm(geom::sub(*end, *start));
            geom::cross(along, geom::sub(geom::mid(*p, *q), *start)).abs() < 1e-3
        }
        _ => true,
    }
}

/// A pick read off an exploded view, its geometry guessed where the assembly
/// has it, as the engine will say it and an anchor keeps it.
pub fn as_assembled(d: &Drawing, mut m: ModelPick) -> ModelPick {
    let by = d.exploded_by(m.view, m.component.as_ref(), &m.element);
    m.provisional = crate::model::moved_geometry(m.provisional, by.map(|x| -x));
    m
}

fn to3(frame: &ViewFrame, p: P2) -> [f64; 3] {
    v3::add(v3::mul(frame.right, p[0]), v3::mul(frame.up(), p[1]))
}

/// The geometry a picked curve stands for, guessed from the view: right in
/// the view's plane, depth unknown. Replaced by the engine's answer.
pub fn provisional(frame: &ViewFrame, curve: &Curve2) -> ElementGeometry {
    match curve {
        Curve2::Line { start, end } => ElementGeometry::Line {
            start: to3(frame, *start),
            end: to3(frame, *end),
        },
        Curve2::Circle { center, radius } => ElementGeometry::Circle {
            center: to3(frame, *center),
            axis: frame.toward_viewer,
            radius: *radius,
            start: None,
            end: None,
        },
        Curve2::Arc {
            center,
            radius,
            start,
            end,
        } => ElementGeometry::Circle {
            center: to3(frame, *center),
            axis: frame.toward_viewer,
            radius: *radius,
            start: Some(to3(frame, geom::polar(*center, *radius, *start))),
            end: Some(to3(frame, geom::polar(*center, *radius, *end))),
        },
        other => ElementGeometry::Curve {
            points: geom::flatten(other, 0.05)
                .into_iter()
                .map(|p| to3(frame, p))
                .collect(),
        },
    }
}

/// Which end of an edge `at` is, once the engine says what the edge is
/// (`now`): an arc's ends were picked as its view draws it, anticlockwise, and
/// the edge may run the other way, its start the end picked. `was` is the
/// geometry guessed at the pick ([`provisional`]). Taken as it stood, the
/// dimension went to the edge's other end as it was placed, another value than
/// it had shown.
pub fn end_as_resolved(
    frame: &ViewFrame,
    was: &ElementGeometry,
    now: &ElementGeometry,
    at: AnchorAt,
) -> AnchorAt {
    let other = match at {
        AnchorAt::Start => AnchorAt::End,
        AnchorAt::End => AnchorAt::Start,
        _ => return at,
    };
    let ends = |g: &ElementGeometry| match g {
        ElementGeometry::Line { start, end }
        | ElementGeometry::Circle {
            start: Some(start),
            end: Some(end),
            ..
        } => Some((frame.map(*start), frame.map(*end))),
        ElementGeometry::Curve { points } => {
            Some((frame.map(*points.first()?), frame.map(*points.last()?)))
        }
        _ => None,
    };
    let (Some(was), Some(now)) = (ends(was), ends(now)) else {
        return at;
    };
    let picked = if at == AnchorAt::Start { was.0 } else { was.1 };
    let (same, turned) = if at == AnchorAt::Start {
        (now.0, now.1)
    } else {
        (now.1, now.0)
    };
    if geom::dist(picked, turned) < geom::dist(picked, same) {
        other
    } else {
        at
    }
}

/// Which circles' and arcs' extremes (and arcs' ends) a pick offers as
/// points (the arc condition).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extremes {
    /// None: tools that take whole edges.
    Off,
    /// An arc's, not a full circle's: a dimension's first pick, where a
    /// circle is taken whole for its diameter but an arc's extreme is a
    /// point to measure from (its radius picks anywhere else on it).
    Arcs,
    /// Circles' and arcs'.
    All,
}

/// What a pick in a view is, as a tool's set asks it
/// (`cad_tools::Element`): a vertex, a circle's or arc's centre (a
/// point), an edge by its shape in the view (a line straight, a circle or an
/// arc circular; a silhouette is straight).
pub fn element_of(m: &ModelPick) -> cad_tools::Element {
    use cad_tools::{EdgeKind, Element};
    match m.kind {
        PickKind::Vertex => Element::Vertex,
        PickKind::Centre => Element::Point,
        PickKind::Edge => Element::Edge(Some(match &m.curve {
            Some(Curve2::Line { .. }) => EdgeKind::Straight,
            Some(Curve2::Circle { .. } | Curve2::Arc { .. }) => EdgeKind::Circular,
            _ => EdgeKind::Other,
        })),
    }
}

/// The model geometry nearest `p` (sheet millimetres) within `tol` in any
/// view on `sheet` that `set` takes (the tool's named set): vertices and
/// centres first, then edges.
// every argument is one the callers have apart (29 of them)
#[allow(clippy::too_many_arguments)]
pub fn model_pick(
    d: &Drawing,
    layout: &Layout,
    projections: &dyn Projections,
    sheet: SheetId,
    p: P2,
    tol: f64,
    extremes: Extremes,
    set: cad_tools::Picks,
) -> Option<ModelPick> {
    // only what the tool's set takes is a candidate: what
    // it does not take is looked past, as if not there
    let takes = |m: &ModelPick| set.check(&element_of(m)).is_ok();
    let mut best_point: Option<(f64, ModelPick)> = None;
    let mut best_edge: Option<(f64, ModelPick)> = None;
    for v in d.views_on(sheet) {
        let Some(info) = layout.views.get(&v.id) else {
            continue;
        };
        if !info.bounds.inflate(tol).contains(p) {
            continue;
        }
        let Some(proj) = source_projection(d, projections, v) else {
            continue;
        };
        let x = view_xform(d, v);
        let frame = info.frame;
        let crop = match &v.kind {
            ViewKind::Detail { center, radius, .. } => Some((*center, *radius)),
            _ => None,
        };
        let shown = |q: P2| match crop {
            Some((c, r)) => geom::dist(q, c) <= r + 1e-9,
            None => true,
        };
        let q = x.to_view(p);
        // A vertex only a closed circle passes through is its seam: no
        // corner a user means to measure to (the circle picks instead).
        // Asked of the points near the pointer only, the curves' ends
        // gathered when one is: every point against every end was tens
        // of millions of distances a pointer move on a big part's view.
        let ends = std::cell::OnceCell::new();
        let seam = |at: P2| {
            let ends: &Vec<P2> = ends.get_or_init(|| {
                proj.curves
                    .iter()
                    .filter(|c| !matches!(c.curve, Curve2::Circle { .. } | Curve2::Ellipse { .. }))
                    .flat_map(|c| {
                        let (a, b) = geom::curve_ends(&c.curve);
                        [a, b]
                    })
                    .collect()
            });
            !ends.iter().any(|e| geom::dist(*e, at) < 1e-4)
        };
        for pt in &proj.points {
            if !shown(pt.at)
                || (!pt.visible && v.hidden_lines == crate::model::HiddenLines::Removed)
            {
                continue;
            }
            let s = x.to_sheet(pt.at);
            let dd = geom::dist(s, p);
            if dd <= tol && best_point.as_ref().is_none_or(|b| dd < b.0) && !seam(pt.at) {
                let m = ModelPick {
                    component: pt.component.clone(),
                    view: v.id,
                    kind: PickKind::Vertex,
                    element: pt.source.clone(),
                    at: AnchorAt::Whole,
                    point: s,
                    curve: None,
                    provisional: ElementGeometry::Point {
                        at: to3(&frame, pt.at),
                    },
                };
                if takes(&m) {
                    best_point = Some((dd, m));
                }
            }
        }
        // each face's outline runs, read once a pick, of its component alone
        let mut runs_of: std::collections::HashMap<
            (ElementName, Option<cad_core::ids::ObjectName>),
            Vec<[P2; 4]>,
        > = std::collections::HashMap::new();
        for c in &proj.curves {
            if !c.visible && v.hidden_lines == crate::model::HiddenLines::Removed {
                continue;
            }
            // what is not drawn is not picked: tangent edges taken away
            if c.class == EdgeClass::Tangent && v.tangent == crate::model::TangentEdges::Removed {
                continue;
            }
            let Some(source) = &c.source else { continue };
            // A silhouette names its face: it picks as the face's outline
            // in this view (a straight one; a sphere's circle is not one).
            let outline = c.class == EdgeClass::Silhouette;
            // a curved one offers its extremes in the view, the points a
            // dimension takes: the face's outline pieces
            // joined, each run's farthest right, up, left and down
            if outline && !matches!(c.curve, Curve2::Line { .. }) {
                if extremes == Extremes::Off {
                    continue;
                }
                let pts = geom::flatten(&c.curve, 0.02 / x.scale.max(1e-9));
                if geom::dist_to_polyline(q, &pts) * x.scale > tol {
                    continue;
                }
                let runs = runs_of
                    .entry((source.clone(), c.component.clone()))
                    .or_insert_with(|| {
                        crate::layout::outline_runs_of(
                            &proj.curves,
                            source,
                            Some(&c.component),
                            0.02 / x.scale.max(1e-9),
                        )
                        .into_iter()
                        .map(|r| r.extremes())
                        .collect()
                    });
                for four in runs.iter() {
                    for (k, at_view) in four.iter().enumerate() {
                        if !shown(*at_view) {
                            continue;
                        }
                        let s = x.to_sheet(*at_view);
                        let dd = geom::dist(s, p);
                        if dd <= tol && best_point.as_ref().is_none_or(|b| dd < b.0) {
                            let m = ModelPick {
                                component: c.component.clone(),
                                view: v.id,
                                kind: PickKind::Vertex,
                                element: source.clone(),
                                at: AnchorAt::Outline(k as u8),
                                point: s,
                                curve: Some(c.curve.clone()),
                                provisional: ElementGeometry::Point {
                                    at: to3(&frame, *at_view),
                                },
                            };
                            if takes(&m) {
                                best_point = Some((dd, m));
                            }
                        }
                    }
                }
                continue;
            }
            if !outline && !source.as_str().starts_with("Edge") {
                continue;
            }
            if !outline
                && let Curve2::Circle { center, .. } | Curve2::Arc { center, .. } = &c.curve
                && shown(*center)
            {
                let s = x.to_sheet(*center);
                let dd = geom::dist(s, p);
                if dd <= tol && best_point.as_ref().is_none_or(|b| dd < b.0) {
                    let m = ModelPick {
                        component: c.component.clone(),
                        view: v.id,
                        kind: PickKind::Centre,
                        element: source.clone(),
                        at: AnchorAt::Centre,
                        point: s,
                        curve: Some(c.curve.clone()),
                        provisional: provisional(&frame, &c.curve),
                    };
                    if takes(&m) {
                        best_point = Some((dd, m));
                    }
                }
            }
            // a circle's or arc's extremes in this view (the arc
            // condition: a dimension to the far side of a round end) and an
            // arc's ends, when asked for: a first click on a circle is the
            // circle (for its diameter), a second one may be its extreme
            let wanted = matches!(
                (extremes, &c.curve),
                (Extremes::All, _) | (Extremes::Arcs, Curve2::Arc { .. })
            );
            if !outline && wanted {
                let mut extra: Vec<(P2, AnchorAt)> = Vec::new();
                match &c.curve {
                    Curve2::Circle { center, radius } => {
                        for k in 0..4u8 {
                            let d = AnchorAt::quadrant_dir(k);
                            extra.push((
                                geom::add(*center, geom::mul(d, *radius)),
                                AnchorAt::Quadrant(k),
                            ));
                        }
                    }
                    Curve2::Arc {
                        center,
                        radius,
                        start,
                        end,
                    } => {
                        for k in 0..4u8 {
                            let a = f64::from(k) * std::f64::consts::FRAC_PI_2;
                            if geom::angle_on_arc(a, *start, *end) {
                                let d = AnchorAt::quadrant_dir(k);
                                extra.push((
                                    geom::add(*center, geom::mul(d, *radius)),
                                    AnchorAt::Quadrant(k),
                                ));
                            }
                        }
                        extra.push((geom::polar(*center, *radius, *start), AnchorAt::Start));
                        extra.push((geom::polar(*center, *radius, *end), AnchorAt::End));
                    }
                    _ => {}
                }
                for (at_view, at) in extra {
                    if !shown(at_view) {
                        continue;
                    }
                    let s = x.to_sheet(at_view);
                    let dd = geom::dist(s, p);
                    if dd <= tol && best_point.as_ref().is_none_or(|b| dd < b.0) {
                        let m = ModelPick {
                            component: c.component.clone(),
                            view: v.id,
                            kind: PickKind::Vertex,
                            element: source.clone(),
                            at,
                            point: s,
                            curve: Some(c.curve.clone()),
                            provisional: provisional(&frame, &c.curve),
                        };
                        if takes(&m) {
                            best_point = Some((dd, m));
                        }
                    }
                }
            }
            let pts = geom::flatten(&c.curve, 0.02 / x.scale.max(1e-9));
            let dv = geom::dist_to_polyline(q, &pts) * x.scale;
            if dv <= tol && best_edge.as_ref().is_none_or(|b| dv < b.0) {
                let (near, _) = pts
                    .windows(2)
                    .map(|w| geom::closest_on_segment(q, w[0], w[1]))
                    .min_by(|a, b| geom::dist(a.0, q).total_cmp(&geom::dist(b.0, q)))
                    .unwrap_or((q, 0.0));
                if !shown(near) {
                    continue;
                }
                let m = ModelPick {
                    component: c.component.clone(),
                    view: v.id,
                    kind: PickKind::Edge,
                    element: source.clone(),
                    at: if outline {
                        AnchorAt::Silhouette
                    } else {
                        AnchorAt::Whole
                    },
                    point: x.to_sheet(near),
                    curve: Some(c.curve.clone()),
                    provisional: provisional(&frame, &c.curve),
                };
                if takes(&m) {
                    best_edge = Some((dv, m));
                }
            }
        }
        // a flat's bend lines, numbered on after its outline's curves as the
        // engine names them: what a press brake works to
        if matches!(v.kind, ViewKind::Flat { .. }) {
            let n = proj.curves.len();
            for (k, b) in proj.bends.iter().enumerate() {
                let (near, _) = geom::closest_on_segment(q, b.from, b.to);
                let dv = geom::dist(near, q) * x.scale;
                if dv > tol || best_edge.as_ref().is_some_and(|e| dv >= e.0) {
                    continue;
                }
                let curve = Curve2::Line {
                    start: b.from,
                    end: b.to,
                };
                let m = ModelPick {
                    component: None,
                    view: v.id,
                    kind: PickKind::Edge,
                    element: ElementName::new(cad_core::ids::ElementKind::Edge, (n + k) as u32 + 1),
                    at: AnchorAt::Whole,
                    point: x.to_sheet(near),
                    provisional: provisional(&frame, &curve),
                    curve: Some(curve),
                };
                if takes(&m) {
                    best_edge = Some((dv, m));
                }
            }
        }
    }
    // the drawing's own sketch geometry in each view (it may lie outside
    // the projection's box)
    for v in d.views_on(sheet) {
        let Some(info) = layout.views.get(&v.id) else {
            continue;
        };
        let x = view_xform(d, v);
        let frame = info.frame;
        // the drawing's own points in this view (an Intersection's)
        for a in &d.annotations {
            if a.placement != crate::model::Placement::View(v.id)
                || d.is_hidden(crate::outline::Item::Ann(a.id))
            {
                continue;
            }
            // an intersection: its point
            if matches!(a.kind, crate::model::AnnKind::Intersection { .. }) {
                if let Some(s) = layout.annotations.get(&a.id).and_then(|i| i.point) {
                    let dd = geom::dist(s, p);
                    if dd <= tol && best_point.as_ref().is_none_or(|b| dd < b.0) {
                        let m = ModelPick {
                            component: None,
                            view: v.id,
                            kind: PickKind::Vertex,
                            element: crate::sketch_geo::element(a.id, false, 0),
                            at: AnchorAt::Whole,
                            point: s,
                            curve: None,
                            provisional: ElementGeometry::Point {
                                at: to3(&frame, x.to_view(s)),
                            },
                        };
                        if takes(&m) {
                            best_point = Some((dd, m));
                        }
                    }
                }
                continue;
            }
        }
    }
    // Points within 0.6 of the reach win outright, as does one about as
    // near as the edge it ends.
    match (best_point, best_edge) {
        (Some(pt), _) if pt.0 <= tol * 0.6 => Some(pt.1),
        (Some(pt), Some(e)) if pt.0 <= e.0 + tol * 0.6 => Some(pt.1),
        (Some(pt), None) => Some(pt.1),
        (_, Some(e)) => Some(e.1),
        (None, None) => None,
    }
    .map(|m| as_assembled(d, m))
}

/// What a lost reference measured, in words for its panel: "the centre of a Ø20
/// circle", "an edge 25 mm long". Never the engine's numbers.
/// Its lengths read in the drawing's `units`, as its dimensions do.
pub fn describe(g: &ElementGeometry, at: AnchorAt, units: cad_core::units::Units) -> String {
    let length = cad_core::units::Quantity::Length;
    let n = |v: f64| units.number(v, length);
    if let AnchorAt::Outline(_) = at {
        return words::THE_FAR_SIDE_OF_A_CURVED.text().into();
    }
    match g {
        ElementGeometry::Point { .. } => words::A_CORNER.text().into(),
        ElementGeometry::Line { start, end } => {
            let d = v3::add(*end, v3::mul(*start, -1.0));
            words::an_edge_length_long(units.show(v3::dot(d, d).sqrt(), length)).to_string()
        }
        ElementGeometry::Circle {
            radius, start: s, ..
        } => {
            let what = if s.is_some() {
                words::an_r_radius_arc(n(*radius)).to_string()
            } else {
                words::a_radius_circle(n(radius * 2.0)).to_string()
            };
            match at {
                AnchorAt::Centre => words::the_centre_of_what(&what).to_string(),
                AnchorAt::Quadrant(_) => words::the_far_side_of_what(&what).to_string(),
                AnchorAt::Start | AnchorAt::End => words::an_end_of_what(&what).to_string(),
                _ => what,
            }
        }
        ElementGeometry::Curve { .. } => words::A_CURVE.text().into(),
        ElementGeometry::Plane { .. }
        | ElementGeometry::Cylinder { .. }
        | ElementGeometry::Surface { .. } => words::A_FACE.text().into(),
    }
}

/// How many guesses a lost reference is offered, nearest first.
const GUESSES: usize = 8;

/// What a lost or split reference could be re-attached to in its view, best first: the pieces the engine says it was split into (`named`); with none,
/// the view's elements like the one lost (a corner, a straight edge, a circle or arc),
/// parallel or of its radius first, then nearest where it was (a circle nearest in
/// place and size). Only what a click there
/// would take: drawn, inside a detail's circle, of the component it was on in a view
/// of an assembly. A silhouette (a face's outline) is picked again,
/// never guessed.
pub fn reattach_candidates(
    d: &Drawing,
    layout: &Layout,
    projections: &dyn Projections,
    view: ViewId,
    was: &crate::model::Anchor,
    named: &[ElementName],
) -> Vec<ModelPick> {
    let (Some(v), Some(info)) = (d.view(view), layout.views.get(&view)) else {
        return vec![];
    };
    let Some(proj) = source_projection(d, projections, v) else {
        return vec![];
    };
    // it was where the assembly has it, and is looked for where it is drawn
    let by = d.exploded_by(view, was.component.as_ref(), &was.element);
    let Some(last) = &was
        .last
        .clone()
        .map(|g| crate::model::moved_geometry(g, by))
    else {
        return vec![];
    };
    // (a curved outline's extreme too, its last point is
    // no corner to guess near)
    if matches!(was.at, AnchorAt::Silhouette | AnchorAt::Outline(_)) {
        return vec![];
    }
    let x = view_xform(d, v);
    let frame = info.frame;
    let shown = |q: P2| match &v.kind {
        ViewKind::Detail { center, radius, .. } => geom::dist(q, *center) <= radius + 1e-9,
        _ => true,
    };
    let hidden_gone = v.hidden_lines == crate::model::HiddenLines::Removed;
    // what it was, and where, in the view
    enum Like {
        Point,
        Line(P2),
        Circle(f64),
    }
    let (place, like) = match last {
        ElementGeometry::Point { at } => (frame.map(*at), Like::Point),
        ElementGeometry::Line { start, end } => (
            geom::mid(frame.map(*start), frame.map(*end)),
            Like::Line(geom::norm(geom::sub(frame.map(*end), frame.map(*start)))),
        ),
        ElementGeometry::Circle { center, radius, .. } => {
            (frame.map(*center), Like::Circle(*radius))
        }
        _ if named.is_empty() => return vec![],
        _ => (frame.map([0.0; 3]), Like::Point),
    };
    let guessing = named.is_empty();
    let mut found: Vec<((bool, f64), ModelPick)> = vec![];
    for pt in &proj.points {
        if !shown(pt.at) || (!pt.visible && hidden_gone) || pt.component != was.component {
            continue;
        }
        let take = if guessing {
            matches!(like, Like::Point)
        } else {
            named.contains(&pt.source)
        };
        if take {
            found.push((
                (false, geom::dist(pt.at, place)),
                ModelPick {
                    component: was.component.clone(),
                    view,
                    kind: PickKind::Vertex,
                    element: pt.source.clone(),
                    at: AnchorAt::Whole,
                    point: x.to_sheet(pt.at),
                    curve: None,
                    provisional: ElementGeometry::Point {
                        at: to3(&frame, pt.at),
                    },
                },
            ));
        }
    }
    // a flat's bend lines are its edges too, named on after its outline
    let bends = matches!(v.kind, ViewKind::Flat { .. })
        .then(|| {
            proj.bends.iter().enumerate().map(|(k, b)| {
                (
                    ElementName::new(
                        cad_core::ids::ElementKind::Edge,
                        (proj.curves.len() + k) as u32 + 1,
                    ),
                    Curve2::Line {
                        start: b.from,
                        end: b.to,
                    },
                )
            })
        })
        .into_iter()
        .flatten();
    let curves = proj
        .curves
        .iter()
        .filter(|c| {
            (c.visible || !hidden_gone)
                && !(c.class == EdgeClass::Tangent
                    && v.tangent == crate::model::TangentEdges::Removed)
                && c.class != EdgeClass::Silhouette
                && c.component == was.component
        })
        .filter_map(|c| {
            let source = c.source.clone()?;
            source
                .as_str()
                .starts_with("Edge")
                .then(|| (source, c.curve.clone()))
        })
        .chain(bends);
    for (source, curve) in curves {
        let score = match (&like, &curve) {
            _ if !guessing => named.contains(&source).then_some(false),
            (Like::Line(dir), Curve2::Line { start, end }) => {
                let d2 = geom::norm(geom::sub(*end, *start));
                Some(geom::cross(*dir, d2).abs() > 1e-3)
            }
            (Like::Circle(r), Curve2::Circle { radius, .. } | Curve2::Arc { radius, .. }) => {
                Some((radius - r).abs() > 1e-6)
            }
            _ => None,
        };
        let Some(off) = score else {
            continue;
        };
        // where on it: its centre or side as the lost one was, else nearest where it was
        let (kind, at, q) = match (&curve, was.at) {
            (Curve2::Circle { center, .. } | Curve2::Arc { center, .. }, AnchorAt::Centre) => {
                (PickKind::Centre, AnchorAt::Centre, *center)
            }
            (Curve2::Circle { center, radius }, AnchorAt::Quadrant(k)) => (
                PickKind::Vertex,
                AnchorAt::Quadrant(k),
                geom::add(*center, geom::mul(AnchorAt::quadrant_dir(k), *radius)),
            ),
            _ => {
                let pts = geom::flatten(&curve, 0.05);
                let near = pts
                    .windows(2)
                    .map(|w| geom::closest_on_segment(place, w[0], w[1]).0)
                    .min_by(|a, b| geom::dist(*a, place).total_cmp(&geom::dist(*b, place)))
                    .unwrap_or(place);
                (PickKind::Edge, AnchorAt::Whole, near)
            }
        };
        if !shown(q) {
            continue;
        }
        // a circle by how far it is from the one lost as a circle: its centre's
        // distance and the difference in radius, so a hole of about its size
        // comes before a big round end whose centre happens to be near
        let reach = match (&curve, &like) {
            (
                Curve2::Circle { center, radius } | Curve2::Arc { center, radius, .. },
                Like::Circle(r),
            ) => geom::dist(*center, place) + (radius - r).abs(),
            (Curve2::Circle { center, .. } | Curve2::Arc { center, .. }, _) => {
                geom::dist(*center, place)
            }
            _ => geom::dist(q, place),
        };
        found.push((
            (off, reach),
            ModelPick {
                component: was.component.clone(),
                view,
                kind,
                element: source,
                at,
                point: x.to_sheet(q),
                provisional: provisional(&frame, &curve),
                curve: Some(curve),
            },
        ));
    }
    found.sort_by(|a, b| a.0.0.cmp(&b.0.0).then(a.0.1.total_cmp(&b.0.1)));
    let mut out: Vec<ModelPick> = vec![];
    for (_, m) in found {
        if !out
            .iter()
            .any(|o| o.element == m.element && o.at == m.at && o.component == m.component)
        {
            out.push(as_assembled(d, m));
        }
    }
    if guessing {
        out.truncate(GUESSES);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Input, System, layout};
    use crate::model::Orient;
    use crate::standard::{Orientation, Paper, Standard};
    use cad_protocol::methods::drawing::{
        EdgeClass, ProjectResult, ProjectedCurve, ProjectedPoint,
    };
    use std::collections::BTreeMap;

    fn setup() -> (Drawing, BTreeMap<ViewId, ProjectResult>, ViewId) {
        let mut d = Drawing::new("D", "D1", Standard::Iso);
        let m = d.add_model("P", "Body".into());
        let s = d.add_sheet(Paper::A3, Orientation::Landscape, None);
        let v = d.add_view(
            s,
            m,
            ViewKind::Model {
                orient: Orient::Front,
            },
            [100.0, 100.0],
        );
        let mut p = BTreeMap::new();
        p.insert(
            v,
            ProjectResult {
                hidden_left_out: false,
                revision: "1".into(),
                curves: vec![
                    ProjectedCurve {
                        curve: Curve2::Line {
                            start: [0.0, 0.0],
                            end: [40.0, 0.0],
                        },
                        visible: true,
                        class: EdgeClass::Sharp,
                        source: Some(ElementName("Edge1".into())),
                        component: None,
                        edge_on: false,
                    },
                    ProjectedCurve {
                        curve: Curve2::Circle {
                            center: [20.0, 10.0],
                            radius: 5.0,
                        },
                        visible: true,
                        class: EdgeClass::Sharp,
                        source: Some(ElementName("Edge7".into())),
                        component: None,
                        edge_on: false,
                    },
                ],
                points: vec![ProjectedPoint {
                    at: [40.0, 0.0],
                    visible: true,
                    source: ElementName("Vertex2".into()),
                    component: None,
                }],
                regions: vec![],
                bends: Vec::new(),
                bounds: [[0.0, 0.0], [40.0, 20.0]],
            },
        );
        (d, p, v)
    }

    /// A tool's set narrows what is picked: what it does
    /// not take is looked past, so what is behind or beside takes the click.
    #[test]
    fn a_tools_set_looks_past_what_it_does_not_take() {
        use cad_tools::Picks;
        let (d, p, _) = setup();
        let s = d.sheets[0].id;
        let l = layout(&Input {
            ghosts: &Default::default(),
            drawing: &d,
            projections: &p,
            refs: &BTreeMap::new(),
            system: System::default(),
        });
        let at = |q: P2, set: Picks| {
            model_pick(&d, &l, &p, s, q, 1.0, Extremes::Off, set)
                .map(|m| (m.kind, m.element.as_str().to_owned()))
        };
        // by the vertex at the line's end: Intersection Point takes the line,
        // a centre mark nothing there
        let by_vertex = [139.5, 100.2];
        assert_eq!(
            at(by_vertex, Picks::IN_VIEW),
            Some((PickKind::Vertex, "Vertex2".into()))
        );
        assert_eq!(
            at(by_vertex, Picks::LINE),
            Some((PickKind::Edge, "Edge1".into()))
        );
        assert_eq!(
            at(by_vertex, Picks::CENTRE).map(|m| m.0),
            Some(PickKind::Vertex)
        );
        // on the circle: a centre mark takes it, Intersection Point not
        let on_circle = [125.0, 90.0];
        assert_eq!(
            at(on_circle, Picks::CENTRE),
            Some((PickKind::Edge, "Edge7".into()))
        );
        assert_eq!(at(on_circle, Picks::LINE), None);
        // its centre: a point, which the centre mark takes and a line does not
        assert_eq!(
            at([120.2, 90.1], Picks::CENTRE).map(|m| m.0),
            Some(PickKind::Centre)
        );
        assert_eq!(at([120.2, 90.1], Picks::LINE), None);
        // the element as a set asks it: an edge by its shape in the view
        let m = model_pick(&d, &l, &p, s, on_circle, 1.0, Extremes::Off, Picks::IN_VIEW).unwrap();
        assert_eq!(
            element_of(&m),
            cad_tools::Element::Edge(Some(cad_tools::EdgeKind::Circular))
        );
    }

    /// A curved face's outline, cut in two where hidden-line removal cut it,
    /// offers its extremes to a dimension as points: a
    /// click by its top picks the face there, `AnchorAt::Outline(1)`; a tool
    /// that takes whole edges (`Extremes::Off`) is offered nothing of it.
    #[test]
    fn a_curved_outlines_extremes_are_points_a_dimension_picks() {
        let (d, p, v) = setup();
        let s = d.sheets[0].id;
        let l = layout(&Input {
            ghosts: &Default::default(),
            drawing: &d,
            projections: &p,
            refs: &BTreeMap::new(),
            system: System::default(),
        });
        let mut p2 = p.clone();
        let outline = |points: Vec<[f64; 2]>| ProjectedCurve {
            curve: Curve2::Polyline { points },
            visible: true,
            class: EdgeClass::Silhouette,
            source: Some(ElementName("Face3".into())),
            component: None,
            edge_on: false,
        };
        // a bulge from (28, 1) up to (33, 8) and down to (38, 1), in two
        let curves = &mut p2.get_mut(&v).unwrap().curves;
        curves.push(outline(vec![[33.0, 8.0], [36.0, 6.0], [38.0, 1.0]]));
        curves.push(outline(vec![[28.0, 1.0], [30.0, 6.0], [33.0, 8.0]]));
        // the view's (33, 8) on the sheet: x from 100, y down from 100
        let top = [133.2, 92.1];
        let m = model_pick(
            &d,
            &l,
            &p2,
            s,
            top,
            1.0,
            Extremes::All,
            cad_tools::Picks::IN_VIEW,
        )
        .unwrap();
        assert_eq!(
            (m.kind, m.element.as_str(), m.at),
            (PickKind::Vertex, "Face3", AnchorAt::Outline(1))
        );
        let off = model_pick(
            &d,
            &l,
            &p2,
            s,
            top,
            1.0,
            Extremes::Off,
            cad_tools::Picks::IN_VIEW,
        );
        assert!(
            off.as_ref().is_none_or(|m| m.element.as_str() != "Face3"),
            "{off:?}"
        );
    }

    #[test]
    fn picks_prefer_points_then_edges() {
        let (d, p, v) = setup();
        let s = d.sheets[0].id;
        let l = layout(&Input {
            ghosts: &Default::default(),
            drawing: &d,
            projections: &p,
            refs: &BTreeMap::new(),
            system: System::default(),
        });
        // near the vertex at (140, 100)
        let m = model_pick(
            &d,
            &l,
            &p,
            s,
            [139.5, 100.2],
            1.0,
            Extremes::Off,
            cad_tools::Picks::IN_VIEW,
        )
        .unwrap();
        assert_eq!(m.kind, PickKind::Vertex);
        assert_eq!(m.element.as_str(), "Vertex2");
        // on the bottom edge
        let m = model_pick(
            &d,
            &l,
            &p,
            s,
            [120.0, 100.3],
            1.0,
            Extremes::Off,
            cad_tools::Picks::IN_VIEW,
        )
        .unwrap();
        assert_eq!(m.kind, PickKind::Edge);
        assert_eq!(m.element.as_str(), "Edge1");
        // the circle's centre at (120, 90)
        let m = model_pick(
            &d,
            &l,
            &p,
            s,
            [120.2, 90.1],
            1.0,
            Extremes::Off,
            cad_tools::Picks::IN_VIEW,
        )
        .unwrap();
        assert_eq!((m.kind, m.at), (PickKind::Centre, AnchorAt::Centre));
        assert!(matches!(m.provisional, ElementGeometry::Circle { radius, .. } if radius == 5.0));
        // the line itself, not its whole view
        assert!(matches!(
            hit(&l, s, [120.0, 100.2], 1.0),
            Some(Owner::Curve { view, .. }) if view == v
        ));
        // the circle's seam vertex at its rightmost point picks the circle
        let mut p2 = p.clone();
        p2.get_mut(&v).unwrap().points.push(ProjectedPoint {
            at: [25.0, 10.0],
            visible: true,
            source: ElementName("Vertex9".into()),
            component: None,
        });
        let m = model_pick(
            &d,
            &l,
            &p2,
            s,
            [125.0, 90.0],
            1.0,
            Extremes::Off,
            cad_tools::Picks::IN_VIEW,
        )
        .unwrap();
        assert_eq!((m.kind, m.element.as_str()), (PickKind::Edge, "Edge7"));
        // asked for extremes (a dimension's second pick), that point is the
        // circle's rightmost one; between extremes it is still the circle
        let m = model_pick(
            &d,
            &l,
            &p2,
            s,
            [125.0, 90.0],
            1.0,
            Extremes::All,
            cad_tools::Picks::IN_VIEW,
        )
        .unwrap();
        assert_eq!(
            (m.kind, m.element.as_str(), m.at),
            (PickKind::Vertex, "Edge7", AnchorAt::Quadrant(0))
        );
        let a = std::f64::consts::FRAC_PI_4;
        let on = [120.0 + 5.0 * a.cos(), 90.0 - 5.0 * a.sin()];
        let m = model_pick(
            &d,
            &l,
            &p2,
            s,
            on,
            1.0,
            Extremes::All,
            cad_tools::Picks::IN_VIEW,
        )
        .unwrap();
        assert_eq!((m.kind, m.element.as_str()), (PickKind::Edge, "Edge7"));
        // a dimension's first pick: the circle's rightmost point is still
        // the circle (for its diameter), but an arc's is its extreme
        let m = model_pick(
            &d,
            &l,
            &p2,
            s,
            [125.0, 90.0],
            1.0,
            Extremes::Arcs,
            cad_tools::Picks::IN_VIEW,
        )
        .unwrap();
        assert_eq!((m.kind, m.element.as_str()), (PickKind::Edge, "Edge7"));
        p2.get_mut(&v).unwrap().curves.push(ProjectedCurve {
            curve: Curve2::Arc {
                center: [5.0, 10.0],
                radius: 3.0,
                start: -std::f64::consts::FRAC_PI_2,
                end: std::f64::consts::FRAC_PI_2,
            },
            visible: true,
            class: EdgeClass::Sharp,
            source: Some(ElementName("Edge9".into())),
            component: None,
            edge_on: false,
        });
        let m = model_pick(
            &d,
            &l,
            &p2,
            s,
            [108.0, 90.0],
            1.0,
            Extremes::Arcs,
            cad_tools::Picks::IN_VIEW,
        )
        .unwrap();
        assert_eq!(
            (m.kind, m.element.as_str(), m.at),
            (PickKind::Vertex, "Edge9", AnchorAt::Quadrant(0))
        );
        let m = model_pick(
            &d,
            &l,
            &p2,
            s,
            [108.0, 90.0],
            1.0,
            Extremes::Off,
            cad_tools::Picks::IN_VIEW,
        )
        .unwrap();
        assert_eq!((m.kind, m.element.as_str()), (PickKind::Edge, "Edge9"));
        // blank space inside a view is blank
        assert_eq!(hit(&l, s, [125.0, 95.0], 0.5), None);
        assert_eq!(hit(&l, s, [300.0, 250.0], 1.0), None);
    }
}
