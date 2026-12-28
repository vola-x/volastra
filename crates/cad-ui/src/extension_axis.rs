//! Picking an axis in an extension's view: a panel's `axis` control asks
//! for a line (a Flight Analysis's elevon hinge, always picked, an
//! edge or an axis). While one waits for a pick, the part's edges and its
//! reference axes light under the pointer, a click takes one, and it goes
//! to the extension as the control's input (`mode.input`): two points in
//! the part's frame and what was picked. A curved edge is refused with a
//! hint; Esc stops. Every step is a command: `extension.pick_axis` (a
//! row clicked), `extension.pick {edge}` or `{axis}` (a click in the
//! view), `extension.cancel_pick` (Esc).
//!
//! The edges are the part's own tessellated edges with their ids (the
//! part tab picks the same), kept per body when the part's shape comes in;
//! the axes are the part's Axis features (`Part.axes`), drawn as the part
//! tab draws them (`refgeom_view`), and the origin's X, Y and Z
//! (they pick too), drawn through the part in
//! the triad's colours, all over the part while a pick takes them. A
//! layer the extension marks `dash` (a hinge still to pick) is drawn here
//! too, its dashes cut for the camera each frame. GPUI-free.

use crate::app_state::{AppState, OpenDocument};
use crate::extension_state::ExtTab;
use cad_core::ids::{ElementKind, ElementName, ObjectName};
use cad_extension::geometry::LayerGeometry;
use cad_extension::protocol::{AxisControl, AxisInfo, AxisKind, AxisPick, Control, PartLook, View};
use cad_protocol::attachments::TessellatedShape;
use cad_render::scene::LineSet;
use cad_theme::Theme;
use cad_words::ui::extension_axis as words;
use glam::DVec3;
use serde_json::{Value, json};

/// How near the pointer must come to an edge or an axis to take it, px:
/// the part tab's edges take the same.
pub const PICK_PX: f64 = cad_render::raypick::EDGE_PX;

/// Dash and gap of a dashed line, px: the view's other dashed lines'
/// (`refgeom_view`).
const DASH_PX: (f64, f64) = (8.0, 4.0);

/// How far an edge's points may stray from the line through its ends and
/// it still be straight: a share of its length (a line's tessellation
/// lies on it; the flattest curve worth a hinge strays far more).
const STRAIGHT: f64 = 1e-3;

/// An edge of the part as an extension's view picks it.
#[derive(Clone, Debug, PartialEq)]
pub struct PartEdge {
    /// Its element in the part's shape ("Edge57").
    pub element: ElementName,
    /// The body it is of (`BodyInfo::id`); none for a shape without
    /// bodies.
    pub body: Option<String>,
    /// Its polyline, mm in the part's frame.
    pub points: Vec<DVec3>,
    /// Its points lie on the line through its ends.
    pub straight: bool,
}

impl PartEdge {
    pub fn ends(&self) -> (DVec3, DVec3) {
        let first = self.points.first().copied().unwrap_or_default();
        (first, self.points.last().copied().unwrap_or(first))
    }

    pub fn length(&self) -> f64 {
        self.points.windows(2).map(|w| w[0].distance(w[1])).sum()
    }
}

/// Whether a polyline is a straight line: two points or more, its ends
/// apart, every point within `STRAIGHT` of its length of the line
/// through its ends.
pub fn is_straight(points: &[DVec3]) -> bool {
    let (Some(a), Some(b)) = (points.first(), points.last()) else {
        return false;
    };
    let along = *b - *a;
    let len = along.length();
    if points.len() < 2 || len <= 1e-9 {
        return false;
    }
    let dir = along / len;
    let tol = STRAIGHT * len;
    points.iter().all(|p| {
        let v = *p - *a;
        (v - dir * v.dot(dir)).length() <= tol
    })
}

/// The part's edges, each with its body: the shapes' edge ranges, each
/// body's numbered in turn (`BodyElements`, as the part tab's scene
/// numbers them).
pub fn part_edges(shapes: &[(&ObjectName, &TessellatedShape)]) -> Vec<PartEdge> {
    let mut out = Vec::new();
    for (_, shape) in shapes {
        let bodies = &shape.result.bodies;
        let owner = |index: u32| -> Option<String> {
            let mut n = index;
            for b in bodies {
                if n >= 1 && n <= b.edges {
                    return b.body.as_ref().map(ToString::to_string);
                }
                n = n.saturating_sub(b.edges);
            }
            None
        };
        for e in &shape.result.edges {
            let Some(index) = e.element.index() else {
                continue;
            };
            let range = e.start as usize..(e.start + e.count) as usize;
            let Some(points) = shape.edge_positions.get(range) else {
                continue;
            };
            let points: Vec<DVec3> = points
                .iter()
                .map(|p| DVec3::from_array(p.map(f64::from)))
                .collect();
            if points.len() < 2 {
                continue;
            }
            out.push(PartEdge {
                element: ElementName::new(ElementKind::Edge, index),
                body: owner(index),
                straight: is_straight(&points),
                points,
            });
        }
    }
    out
}

/// The part's reference axes an extension may pick and is told of
/// (`PartInfo::axes`): the origin's X, Y and Z, then its Axis features,
/// as `Part.axes` lists them.
pub fn part_axes(d: &OpenDocument) -> Vec<AxisInfo> {
    d.state
        .part
        .iter()
        .flat_map(|p| p.axes.iter())
        .map(|a| AxisInfo {
            name: a.name.to_string(),
            label: a.kept_label.clone(),
            origin: a.origin,
            direction: a.direction,
        })
        .collect()
}

/// The colour an axis is drawn in while it picks: an Axis feature's the
/// datum colour, as the part tab draws it; the origin's the triad's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisTone {
    Datum,
    X,
    Y,
    Z,
}

/// A reference axis as the view picks it: what the extension is told of
/// it, how far it is drawn each side of its point (mm), and its colour.
#[derive(Clone, Debug, PartialEq)]
pub struct PickAxis {
    pub info: AxisInfo,
    pub half: f64,
    pub tone: AxisTone,
}

/// The axes as the view picks them: an Axis feature its stretch about its
/// point, as the part tab draws it; one of the origin's through the part,
/// from its origin past the farthest of the part's box along it (`bbox`,
/// mm), so it reads as the part's axis and picks anywhere along it.
pub fn pick_axes(d: &OpenDocument, bbox: Option<[[f64; 3]; 2]>) -> Vec<PickAxis> {
    let Some(part) = d.state.part.as_ref() else {
        return Vec::new();
    };
    part.axes
        .iter()
        .zip(part_axes(d))
        .map(|(a, info)| {
            let dir = DVec3::from_array(a.direction).normalize_or_zero();
            if !a.standard {
                return PickAxis {
                    info,
                    half: crate::refgeom_view::AXIS_HALF_LENGTH,
                    tone: AxisTone::Datum,
                };
            }
            let o = DVec3::from_array(a.origin);
            let reach = bbox.map_or(0.0, |[lo, hi]| {
                (0..8)
                    .map(|i| {
                        let c = DVec3::new(
                            if i & 1 == 0 { lo[0] } else { hi[0] },
                            if i & 2 == 0 { lo[1] } else { hi[1] },
                            if i & 4 == 0 { lo[2] } else { hi[2] },
                        );
                        (c - o).dot(dir).abs()
                    })
                    .fold(0.0, f64::max)
            });
            let along = dir.abs();
            let tone = if along.x >= along.y && along.x >= along.z {
                AxisTone::X
            } else if along.y >= along.z {
                AxisTone::Y
            } else {
                AxisTone::Z
            };
            PickAxis {
                info,
                half: (reach * ORIGIN_REACH).max(crate::refgeom_view::AXIS_HALF_LENGTH),
                tone,
            }
        })
        .collect()
}

/// How far past the part's box an origin axis runs: a share of its reach.
const ORIGIN_REACH: f64 = 1.15;

/// A fingerprint of the axes, for telling the extension when one moved
/// (`mode.part`).
pub fn axes_print(axes: &[AxisInfo]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for a in axes {
        a.name.hash(&mut h);
        a.label.hash(&mut h);
        for v in a.origin.iter().chain(&a.direction) {
            v.to_bits().hash(&mut h);
        }
    }
    h.finish()
}

/// An axis's stretch as the view draws it (an Axis feature's as
/// `refgeom_view::axis_line`): what a pick of it says.
pub fn axis_segment(a: &PickAxis) -> (DVec3, DVec3) {
    let o = DVec3::from_array(a.info.origin);
    let d = DVec3::from_array(a.info.direction).normalize_or_zero();
    (o - d * a.half, o + d * a.half)
}

/// What the pointer is on while an axis is picked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Candidate {
    /// `AxisPicking::edges[i]`.
    Edge(usize),
    /// `AxisPicking::axes[i]`.
    Axis(usize),
}

/// A tab's axis picking: the part's edges and axes, the row clicked, the
/// waiting row Esc put away, what the pointer is on.
#[derive(Clone, Debug, Default)]
pub struct AxisPicking {
    pub edges: Vec<PartEdge>,
    pub axes: Vec<PickAxis>,
    /// Each body's id and name, for what an edge is called.
    pub body_names: Vec<(String, String)>,
    /// A row clicked (its panel's node and id): the view picks for it.
    chosen: Option<(String, String)>,
    /// The row the extension waits for that Esc put away: not picked for
    /// again until another waits or the selection changes.
    dismissed: Option<(String, String)>,
    /// The selection these were for.
    selected: Option<String>,
    pub hover: Option<Candidate>,
}

impl AxisPicking {
    /// A new view came: a new selection starts afresh, and a row that is
    /// gone is not picked for.
    pub fn follow(&mut self, view: &View) {
        if view.selected != self.selected {
            self.selected = view.selected.clone();
            self.chosen = None;
            self.dismissed = None;
        }
        if let Some((node, id)) = &self.chosen
            && find(view, node, id).is_none()
        {
            self.chosen = None;
        }
        if self.dismissed.is_some() && waiting(view) != self.dismissed {
            self.dismissed = None;
        }
    }
}

/// The axis control `id` of the panel of `node`.
fn find<'a>(view: &'a View, node: &str, id: &str) -> Option<&'a AxisControl> {
    view.panels()
        .filter(|p| p.node == node)
        .flat_map(|p| p.controls())
        .find_map(|c| match c {
            Control::Axis(a) if a.id == id && !a.disabled => Some(a),
            _ => None,
        })
}

/// The axis control the extension waits for: its panel's node and id.
fn waiting(view: &View) -> Option<(String, String)> {
    view.panels().find_map(|p| {
        p.controls().find_map(|c| match c {
            Control::Axis(a) if a.waiting && !a.disabled => Some((p.node.clone(), a.id.clone())),
            _ => None,
        })
    })
}

impl ExtTab {
    /// The axis control a click in the view picks for now, and its
    /// panel's node: a row clicked, else the one the extension waits for
    /// unless Esc put it away. None while the extension is stopped.
    pub fn axis_field(&self) -> Option<(&str, &AxisControl)> {
        if self.stopped.is_some() || !self.opened {
            return None;
        }
        let p = &self.axis_pick;
        let (node, id) = p
            .chosen
            .clone()
            .or_else(|| waiting(&self.view).filter(|w| p.dismissed.as_ref() != Some(w)))?;
        let control = find(&self.view, &node, &id)?;
        let node = self
            .view
            .panels()
            .find(|q| q.node == node)
            .map(|q| q.node.as_str())?;
        Some((node, control))
    }

    /// Whether the row `id` of the panel of `node` is the one picked for.
    pub fn axis_picking(&self, node: &str, id: &str) -> bool {
        self.axis_field()
            .is_some_and(|(n, a)| n == node && a.id == id)
    }

    /// Whether a body's edges show (and so pick) in this view.
    fn body_shown(&self, body: Option<&str>) -> bool {
        let look = body
            .and_then(|b| self.view.bodies.get(b))
            .copied()
            .unwrap_or(self.view.part);
        look != PartLook::Hidden
    }

    /// The edge or axis under a point of the view, nearest first, for
    /// the control picked for (what it takes). Edges behind a face do not
    /// pick; a curved edge does, to be refused.
    pub fn axis_at(&self, px: f64, py: f64, w: f64, h: f64) -> Option<Candidate> {
        let (_, control) = self.axis_field()?;
        let cam = &self.camera;
        let mut best: Option<(f64, Candidate)> = None;
        if control.takes(AxisKind::Axis) {
            for (i, a) in self.axis_pick.axes.iter().enumerate() {
                let (from, to) = axis_segment(a);
                let (Some(sa), Some(sb)) = (cam.project(from, w, h), cam.project(to, w, h)) else {
                    continue;
                };
                let (dist, _) = segment_distance((px, py), sa, sb);
                if dist <= PICK_PX && best.is_none_or(|(b, _)| dist < b) {
                    best = Some((dist, Candidate::Axis(i)));
                }
            }
        }
        if control.takes(AxisKind::Edge) {
            for (i, e) in self.axis_pick.edges.iter().enumerate() {
                if !self.body_shown(e.body.as_deref()) {
                    continue;
                }
                for pair in e.points.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    let (Some(sa), Some(sb)) = (cam.project(a, w, h), cam.project(b, w, h)) else {
                        continue;
                    };
                    let (dist, u) = segment_distance((px, py), sa, sb);
                    // axes win a tie: thin, drawn over the part
                    if dist > PICK_PX || best.is_some_and(|(d, _)| dist >= d) {
                        continue;
                    }
                    if self.hidden(a.lerp(b, u), w, h) {
                        continue;
                    }
                    best = Some((dist, Candidate::Edge(i)));
                }
            }
        }
        best.map(|(_, c)| c)
    }

    /// Whether a face of the part is in front of `p`: seen along the ray
    /// through `p` itself, the faces an edge bounds meet it there. Every
    /// triangle of the tab's scene picks as its body (`upsert_body`), so
    /// any is a face here.
    fn hidden(&self, p: DVec3, w: f64, h: f64) -> bool {
        let cam = &self.camera;
        let Some((sx, sy)) = cam.project(p, w, h) else {
            return true;
        };
        let (o, d) = cam.ray(sx, sy, w, h);
        let along = (p - o).dot(d);
        let slack = 2.0 * cam.units_per_pixel(h);
        cad_render::raypick::pick_object(&self.scene, cam, sx, sy, w, h)
            .is_some_and(|hit| hit.depth < along - slack)
    }

    /// What the status bar says while an axis is picked: what the pointer
    /// is on and what a click does, or the control's hint.
    pub fn axis_hint(&self) -> Option<String> {
        let (_, control) = self.axis_field()?;
        let what = match self.axis_pick.hover {
            Some(Candidate::Edge(i)) => self.axis_pick.edges.get(i).map(|e| {
                if e.straight {
                    words::edge_label_click_to_pick_it(&self.edge_label(e)).to_string()
                } else {
                    curved(control).render().into_owned()
                }
            }),
            Some(Candidate::Axis(i)) => self
                .axis_pick
                .axes
                .get(i)
                .map(|a| words::label_click_to_pick_it(&a.info.label).to_string()),
            None => None,
        };
        Some(what.unwrap_or_else(|| {
            control.hint.clone().unwrap_or_else(|| {
                words::click_label_in_the_view_control(&takes(control), &control.label).to_string()
            })
        }))
    }

    /// An edge as the row and the status bar call it: its body and length.
    fn edge_label(&self, e: &PartEdge) -> String {
        let body = e
            .body
            .as_deref()
            .map(|b| {
                self.axis_pick
                    .body_names
                    .iter()
                    .find(|(id, _)| id == b)
                    .map_or(b, |(_, name)| name.as_str())
            })
            .map(|name| words::edge_of_name(&name).to_string())
            .unwrap_or_else(|| words::EDGE.text().into());
        cad_words::app::clauses(
            &body,
            self.units
                .show(e.length(), cad_core::units::Quantity::Length),
        )
        .to_string()
    }

    /// The pick of a candidate for `control`, or why it cannot be one.
    fn axis_pick_of(
        &self,
        control: &AxisControl,
        c: Candidate,
    ) -> Result<AxisPick, cad_words::Text> {
        match c {
            Candidate::Edge(i) => {
                let e = self.axis_pick.edges.get(i).ok_or(words::NO_SUCH_EDGE)?;
                if !control.takes(AxisKind::Edge) {
                    return Err(words::label_takes_an_axis_not_an(&control.label));
                }
                if !e.straight {
                    return Err(curved(control));
                }
                let (from, to) = e.ends();
                Ok(AxisPick {
                    from: from.to_array(),
                    to: to.to_array(),
                    edge: Some(e.element.to_string()),
                    body: e.body.clone(),
                    axis: None,
                    // the row names the body already; the status bar
                    // said whose it is
                    label: words::edge_units(
                        self.units
                            .show(e.length(), cad_core::units::Quantity::Length),
                    )
                    .to_string(),
                })
            }
            Candidate::Axis(i) => {
                let a = self.axis_pick.axes.get(i).ok_or(words::NO_SUCH_AXIS)?;
                if !control.takes(AxisKind::Axis) {
                    return Err(words::label_takes_an_edge_not_an(&control.label));
                }
                let (from, to) = axis_segment(a);
                Ok(AxisPick {
                    from: from.to_array(),
                    to: to.to_array(),
                    edge: None,
                    body: None,
                    axis: Some(a.info.name.clone()),
                    label: a.info.label.clone(),
                })
            }
        }
    }
}

/// What a control takes, in words.
fn takes(c: &AxisControl) -> &'static str {
    match (c.takes(AxisKind::Edge), c.takes(AxisKind::Axis)) {
        (true, true) => words::A_STRAIGHT_EDGE_OR_AN_AXIS.text(),
        (true, false) => words::A_STRAIGHT_EDGE.text(),
        _ => words::AN_AXIS.text(),
    }
}

/// Why a curved edge is no axis.
fn curved(c: &AxisControl) -> cad_words::Text {
    words::that_edge_is_curved_pick_c(&takes(c))
}

/// Distance from `c` to the segment `a`..`b` and where along it, px.
fn segment_distance(c: (f64, f64), a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let u = if len2 < 1e-12 {
        0.0
    } else {
        (((c.0 - a.0) * dx + (c.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    ((c.0 - (a.0 + dx * u)).hypot(c.1 - (a.1 + dy * u)), u)
}

/// A polyline cut into dashes of `DASH_PX` at `upp` units a pixel.
fn dashes(set: &mut LineSet, points: &[DVec3], upp: f64, color: cad_theme::Rgba) {
    let (on, off) = (DASH_PX.0 * upp, DASH_PX.1 * upp);
    if on <= 0.0 || !on.is_finite() {
        return;
    }
    // how far into a dash and its gap the polyline is where each piece
    // starts: the dashes run on over its corners
    let period = on + off;
    let mut into = 0.0;
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = a.distance(b);
        if len <= 0.0 {
            continue;
        }
        let dir = (b - a) / len;
        let mut s = -into;
        // bounded: a far zoom cannot make millions
        let mut n = 0;
        while s < len && n < 4096 {
            let (d0, d1) = (s.max(0.0), (s + on).min(len));
            if d1 > d0 {
                set.push(
                    (a + dir * d0).as_vec3().to_array(),
                    (a + dir * d1).as_vec3().to_array(),
                    color,
                );
            }
            s += period;
            n += 1;
        }
        into = (into + len).rem_euclid(period);
    }
}

/// This frame's lines of axis picking, after the handles'
/// (`extension_state::sync_handles`, which takes them away again next
/// frame): the dashed layers; while an axis is picked, the part's axes
/// (dashed, as the part tab draws them) and what the pointer is on, lit.
pub fn sync(t: &mut ExtTab, theme: &Theme, h: f64) {
    let upp = t.camera.units_per_pixel(h);
    let mut extra = Vec::new();
    for l in t.view.layers.iter().filter(|l| l.visible && l.dash) {
        let Some(LayerGeometry::Lines {
            positions, counts, ..
        }) = t.layers.get(&l.id)
        else {
            continue;
        };
        let colour = if l.handles.is_empty() {
            theme.ui.accent
        } else {
            theme.cad.manipulator
        };
        let mut set = LineSet::new(l.width.map(|w| w.clamp(0.5, 8.0)).unwrap_or(1.6));
        set.on_top = l.over;
        let mut at = 0usize;
        for n in counts {
            let n = *n as usize;
            let line: Vec<DVec3> = positions
                .get(at..at + n)
                .unwrap_or(&[])
                .iter()
                .map(|p| DVec3::from_array(p.map(f64::from)))
                .collect();
            dashes(&mut set, &line, upp, colour);
            at += n;
        }
        extra.push(set);
    }
    let field = t.axis_field().map(|(_, c)| c.takes(AxisKind::Axis));
    if let Some(axes) = field {
        let hover = t.axis_pick.hover;
        if axes {
            // over the part: an axis inside a wing picks, so it shows
            let mut set = LineSet::new(1.5);
            set.on_top = true;
            for (i, a) in t.axis_pick.axes.iter().enumerate() {
                let (from, to) = axis_segment(a);
                let lit = hover == Some(Candidate::Axis(i));
                let c = if lit {
                    theme.cad.edge_preselected
                } else {
                    match a.tone {
                        AxisTone::Datum => theme.cad.datum_axis,
                        AxisTone::X => theme.cad.axis_x,
                        AxisTone::Y => theme.cad.axis_y,
                        AxisTone::Z => theme.cad.axis_z,
                    }
                };
                if lit {
                    let mut solid = LineSet::new(3.0);
                    solid.on_top = true;
                    solid.push(from.as_vec3().to_array(), to.as_vec3().to_array(), c);
                    extra.push(solid);
                } else {
                    dashes(&mut set, &[from, to], upp, c);
                }
            }
            extra.push(set);
        }
        // the straight edge under the pointer, lit as the part tab lights
        // one; a curved one is not (its hint says why)
        if let Some(Candidate::Edge(i)) = hover
            && let Some(e) = t.axis_pick.edges.get(i).filter(|e| e.straight)
        {
            let mut set = LineSet::new(3.0);
            set.on_top = true;
            for w in e.points.windows(2) {
                set.push(
                    w[0].as_vec3().to_array(),
                    w[1].as_vec3().to_array(),
                    theme.cad.edge_preselected,
                );
            }
            extra.push(set);
        }
    }
    t.scene
        .overlays
        .extend(extra.into_iter().filter(|s| !s.segments.is_empty()));
}

impl AppState {
    /// Whether the showing tab's view picks an axis now.
    pub fn ext_axis_picking(&self) -> bool {
        self.ext_tab().is_some_and(|t| t.axis_field().is_some())
    }

    /// Hovers the edge or axis under a point while an axis is picked: lit,
    /// and the status bar says what a click does. True when that changed.
    pub fn ext_axis_hover_at(&mut self, px: f64, py: f64, w: f64, h: f64) -> bool {
        let Some(t) = self.ext_tab_mut() else {
            return false;
        };
        let hover = t.axis_at(px, py, w, h);
        let changed = t.axis_pick.hover != hover || t.hover_body.is_some();
        t.axis_pick.hover = hover;
        t.hover_body = None;
        t.hover_handle = None;
        changed
    }

    /// What a click at a point of the view picks, as `extension.pick`'s
    /// arguments (`{edge}` or `{axis}`), while an axis is picked.
    pub fn ext_axis_click(&self, px: f64, py: f64, w: f64, h: f64) -> Option<Value> {
        let t = self.ext_tab()?;
        Some(match t.axis_at(px, py, w, h)? {
            Candidate::Edge(i) => json!({ "edge": t.axis_pick.edges[i].element.to_string() }),
            Candidate::Axis(i) => json!({ "axis": t.axis_pick.axes[i].info.name }),
        })
    }

    /// The commands of axis picking; `None` for the others (and for
    /// `extension.pick` of a body).
    pub(crate) fn ext_axis_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let str_arg = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_owned);
        match id {
            // a row clicked: the view picks for it
            "extension.pick_axis" => {
                let Some(field) = str_arg("id") else {
                    return Some(Err(words::EXTENSION_PICK_AXIS_NEEDS_AN_ID.into()));
                };
                self.commit_typing();
                let t = self.ext_tab_mut()?;
                if t.stopped.is_some() {
                    return Some(Err(words::THE_EXTENSION_IS_NOT_RUNNING_START.into()));
                }
                let node = str_arg("node").or_else(|| {
                    t.view
                        .panels()
                        .find(|p| {
                            p.controls()
                                .any(|c| matches!(c, Control::Axis(a) if a.id == field))
                        })
                        .map(|p| p.node.clone())
                });
                let Some(node) = node.filter(|n| find(&t.view, n, &field).is_some()) else {
                    return Some(Err(words::no_axis_to_pick_for_field(&field)));
                };
                t.axis_pick.chosen = Some((node, field));
                t.axis_pick.dismissed = None;
                t.axis_pick.hover = None;
                Some(Ok(()))
            }
            // Esc: a refusal showing closes first;
            // else nothing picked, the view picks nothing
            "extension.cancel_pick" => {
                if self.close_ext_refusal() {
                    return Some(Ok(()));
                }
                let t = self.ext_tab_mut()?;
                // a row clicked and the one waiting alike: one Esc stops
                if t.axis_field().is_some() {
                    t.axis_pick.chosen = None;
                    t.axis_pick.dismissed = waiting(&t.view);
                    t.axis_pick.hover = None;
                }
                Some(Ok(()))
            }
            // a refusal's ×; a click anywhere and Esc close it too
            "extension.dismiss" => {
                self.close_ext_refusal();
                Some(Ok(()))
            }
            // a click in the view on an edge or an axis
            "extension.pick" if args.get("edge").is_some() || args.get("axis").is_some() => {
                Some(self.ext_pick_axis(args))
            }
            _ => None,
        }
    }

    /// Picks the edge (`{edge: "Edge57"}`) or the axis (`{axis}`) for the
    /// control waiting: sent as its input, two points and what it is. A
    /// curved edge is refused.
    fn ext_pick_axis(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let t = self
            .ext_tab()
            .ok_or(cad_words::Text::from(words::NO_EXTENSION_TAB_IS_SHOWING))?;
        let (node, control) = t
            .axis_field()
            .ok_or(cad_words::Text::from(words::NOTHING_HERE_WAITS_FOR_AN_EDGE))?;
        let candidate = if let Some(edge) = args.get("edge").and_then(Value::as_str) {
            let i = t
                .axis_pick
                .edges
                .iter()
                .position(|e| e.element.as_str() == edge)
                .ok_or_else(|| words::the_part_has_no_edge(&edge))?;
            Candidate::Edge(i)
        } else {
            let axis = args.get("axis").and_then(Value::as_str).unwrap_or_default();
            let i = t
                .axis_pick
                .axes
                .iter()
                .position(|a| a.info.name == axis || a.info.label == axis)
                .ok_or_else(|| words::the_part_has_no_axis_axis(&axis))?;
            Candidate::Axis(i)
        };
        let pick = t.axis_pick_of(control, candidate)?;
        let (node, id) = (node.to_owned(), control.id.clone());
        let value =
            serde_json::to_value(pick).map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
        if let Some(t) = self.ext_tab_mut() {
            t.axis_pick.chosen = None;
            t.axis_pick.hover = None;
        }
        self.commit_typing();
        self.run(
            "extension.input",
            json!({ "id": id, "value": value, "node": node }),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(points: &[[f64; 3]]) -> Vec<DVec3> {
        points.iter().map(|p| DVec3::from_array(*p)).collect()
    }

    #[test]
    fn straight_edges_are_lines_however_finely_cut() {
        assert!(is_straight(&line(&[[0.0, 0.0, 0.0], [300.0, 100.0, 10.0]])));
        // a line tessellated in many points, a hair off
        let many: Vec<[f64; 3]> = (0..=20)
            .map(|i| {
                let t = f64::from(i) / 20.0;
                [
                    300.0 * t,
                    100.0 * t,
                    10.0 * t + if i == 7 { 0.05 } else { 0.0 },
                ]
            })
            .collect();
        assert!(is_straight(&line(&many)));
        // an arc, even a flat one, is not
        let arc: Vec<[f64; 3]> = (0..=10)
            .map(|i| {
                let a = 0.2 * f64::from(i) / 10.0;
                [1000.0 * a.sin(), 1000.0 * (1.0 - a.cos()), 0.0]
            })
            .collect();
        assert!(!is_straight(&line(&arc)));
        // a point is not a line
        assert!(!is_straight(&line(&[[1.0, 1.0, 1.0], [1.0, 1.0, 1.0]])));
        assert!(!is_straight(&line(&[[1.0, 1.0, 1.0]])));
    }

    #[test]
    fn dashes_cover_a_line_with_gaps() {
        let mut set = LineSet::new(1.0);
        // 100 units at 1 unit a pixel: dashes of 8 every 12
        dashes(
            &mut set,
            &line(&[[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]]),
            1.0,
            cad_theme::Rgba::default(),
        );
        assert_eq!(set.segments.len(), 9);
        assert_eq!(set.segments[1][0][0], 12.0);
        let drawn: f32 = set.segments.iter().map(|s| s[1][0] - s[0][0]).sum();
        assert!((drawn - 68.0).abs() < 1e-4, "{drawn}");
        // carried over a corner: no dash starts afresh there
        let mut bent = LineSet::new(1.0);
        dashes(
            &mut bent,
            &line(&[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]]),
            1.0,
            cad_theme::Rgba::default(),
        );
        // 0..8 on the first leg; the gap runs 8..12, so 2 into the second
        assert_eq!(bent.segments.len(), 2);
        assert!((bent.segments[1][0][1] - 2.0).abs() < 1e-5, "{bent:?}");
    }
}
