//! Normal Cut: an outline drawn on a panel is
//! the flat as it should come out, cut square to the sheet wherever the sheet goes.
//!
//! The sketch's plane is the flat's, its panel the one that stays where it is
//! (`unfold::walk`). So an outline reaching over a bend carries on round it and along
//! the next panel by the bend's own length in the flat: what is drawn is what lies
//! flat. A panel's part of it is a prism, moved back to where that panel is. A
//! bend's part is walled by radial surfaces: planes where its sides run along or
//! round the bend, ruled surfaces over helices otherwise.
//!
//! The bend's length is its rule's, so where a cut lands past a bend depends on K,
//! as it does on the brake. A K changed rebuilds the part, as any edit does.

use super::base::{Cv, closed_wire};
use super::unfold::{Laid, Round, panels, walk};
use super::{BendRules, Sheet, add, cross, dot, norm, point, scaled, sub, undone};
use crate::bodies::{Bodies, Body, boolean_unchecked, naming_failure, occt_failure, refined};
use crate::extrude::Profile;
use crate::profile::faces_of;
use crate::sketch::Plane;
use cad_model::{BuildError, ObjectId};
use cad_occt::geom::Curve;
use cad_occt::{Boolean, Cancel, Kind, Shape, boolean, make_faces, prism, transform, translation};
use cad_topo::{IdHasher, NamedShape};
use cad_words::features::sheet_normal_cut as words;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NormalCut {
    /// The features it builds on.
    pub bases: Vec<ObjectId>,
    /// A closed outline on a sketch parallel to a panel.
    pub profile: Profile,
    /// The rules of bends that have their own, as they stood at the last change:
    /// where the cut lands past a bend depends on them (`BendRules`).
    #[serde(default, skip_serializing_if = "BendRules::is_empty")]
    pub own: BendRules,
}

/// A wall runs along or round a bend, to this, in radians or mm.
const ALIGNED: f64 = 1e-7;
/// Points a curve across a bend is read by.
const CURVE_POINTS: u32 = 33;

fn refuse(summary: impl Into<cad_words::Text>, message: impl Into<cad_words::Text>) -> BuildError {
    BuildError::new(summary, message)
}

fn occt(words: impl Into<cad_words::Text>) -> impl FnOnce(cad_occt::OcctError) -> BuildError {
    let words = words.into();
    move |e| occt_failure(e, words::DOES_NOT_BUILD, words)
}

/// The sheet body and panel an outline is drawn on: of the panels parallel to its
/// plane that its box falls on, the nearest; of those on one plane, the largest. One
/// drawn past every panel, over a bend or what lies beyond it in the flat, is on the
/// panel nearest it: it took the end of a wall standing there, and
/// cut that.
pub(super) fn panel_of<'b>(
    bodies: &'b Bodies,
    plane: &Plane,
    outline: &NamedShape,
    own: &BendRules,
) -> Result<(&'b Body, u32), BuildError> {
    let n = plane.normal;
    let m = outline
        .shape
        .mass_properties()
        .map_err(occt(words::ITS_OUTLINE_COULD_NOT_BE_READ))?;
    let in_plane = |p: [f64; 3]| {
        let d = sub(p, plane.origin);
        [dot(d, plane.x_axis), dot(d, plane.y_axis)]
    };
    let box_of = |low: [f64; 3], high: [f64; 3]| {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for i in 0..8 {
            let c = [
                if i & 1 == 0 { low[0] } else { high[0] },
                if i & 2 == 0 { low[1] } else { high[1] },
                if i & 4 == 0 { low[2] } else { high[2] },
            ];
            let q = in_plane(c);
            for k in 0..2 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        (lo, hi)
    };
    let (olo, ohi) = box_of(m.low, m.high);
    let mut best: Option<([f64; 3], f64, &Body, u32)> = None;
    for b in bodies.iter() {
        let Some(sheet) = b.sheet.as_deref() else {
            continue;
        };
        let t = &b.shape.topology;
        let faces = lengths_of(sheet, own)
            .ok()
            .and_then(|l| panels(&b.shape, sheet, &l))
            .unwrap_or_else(|| (1..=t.faces.len() as u32).collect());
        for i in faces {
            let f = &t.faces[i as usize - 1];
            if f.surface != 0 || dot(f.direction, n).abs() < 1.0 - 1e-6 {
                continue;
            }
            let (lo, hi) = box_of(f.low, f.high);
            // how far its box is past the panel's: 0, it falls on it
            let past = |k: usize| (lo[k] - ohi[k]).max(olo[k] - hi[k]).max(0.0);
            let gap = past(0).hypot(past(1));
            let away = dot(sub(f.location, plane.origin), n).abs();
            let area = b.shape.shape.face_props(i).map_or(0.0, |(a, _)| a);
            // one it falls on before one it does not, then the nearest plane, then
            // the nearest on it
            let rank = [if gap > 0.0 { 1.0 } else { 0.0 }, away, gap];
            let better = best.as_ref().is_none_or(|(was, a, ..)| {
                match (0..3).find(|&k| (rank[k] - was[k]).abs() > 1e-6) {
                    Some(k) => rank[k] < was[k],
                    None => area > *a,
                }
            });
            if better {
                best = Some((rank, area, b, i));
            }
        }
    }
    match best {
        Some((_, _, b, i)) => Ok((b, i)),
        None => Err(refuse(
            words::NOT_ON_A_PANEL,
            words::DRAW_THE_OUTLINE_ON_A_SKETCH,
        )),
    }
}

/// A rectangle in `plane`-free space as a face, its corners in order.
pub(super) fn polygon_face(corners: &[[f64; 3]]) -> Result<Shape, BuildError> {
    let mut edges = vec![];
    for (i, a) in corners.iter().enumerate() {
        let b = corners[(i + 1) % corners.len()];
        let Some(line) = Curve::segment(*a, b) else {
            continue;
        };
        let handle = line
            .to_occt()
            .map_err(|_| refuse(words::DOES_NOT_BUILD, words::A_BENDS_STRIP_COULD_NOT_BE))?;
        let (first, last, _, _) = handle
            .range()
            .map_err(occt(words::A_BENDS_STRIP_COULD_NOT_BE))?;
        edges.push(
            handle
                .edge(first, last)
                .map_err(occt(words::A_BENDS_STRIP_COULD_NOT_BE))?,
        );
    }
    let wire = cad_occt::join_wires(&edges).map_err(occt(words::A_BENDS_STRIP_COULD_NOT_BE))?;
    Ok(make_faces(&wire.shape)
        .map_err(occt(words::A_BENDS_STRIP_COULD_NOT_BE))?
        .shape)
}

/// What of `region` there is, as faces.
pub(super) fn common(
    region: &Shape,
    with: &Shape,
    cancel: &Cancel,
) -> Result<Option<Shape>, BuildError> {
    let made = boolean(Boolean::Common, &[region], &[with], cancel)
        .map_err(occt(words::THE_OUTLINE_COULD_NOT_BE_LAID))?;
    if made.shape.count(Kind::Face) == 0 {
        return Ok(None);
    }
    Ok(Some(made.shape))
}

/// One curve of a face's outer loop, its points in order round the loop.
pub(super) type Piece = Vec<[f64; 3]>;

/// The face's single loop in order, each edge's points. A face with an island in
/// it has more than one: refused where it would cross a bend.
fn loop_of(shape: &Shape) -> Result<Vec<Piece>, BuildError> {
    let mut loops = loops_of(shape)?;
    if loops.len() > 1 {
        return Err(refuse(
            words::ISLAND_ON_A_BEND,
            words::AN_OUTLINE_WITH_AN_ISLAND_IN,
        ));
    }
    Ok(loops.pop().unwrap_or_default())
}

/// The face's loops, each its edges' points in order round it.
pub(super) fn loops_of(shape: &Shape) -> Result<Vec<Vec<Piece>>, BuildError> {
    let t = shape
        .describe()
        .map_err(occt(words::THE_OUTLINE_COULD_NOT_BE_READ))?;
    let edges: Vec<u32> = (1..=t.edges.len() as u32)
        .filter(|i| !t.edges[*i as usize - 1].degenerated)
        .collect();
    let read = |i: u32, forward: bool| -> Result<Piece, BuildError> {
        let e = &t.edges[i as usize - 1];
        let mut pts = if e.curve == 0 {
            vec![e.start, e.end]
        } else {
            shape
                .edge_points(i, CURVE_POINTS)
                .map_err(occt(words::THE_OUTLINE_COULD_NOT_BE_READ))?
        };
        if !forward {
            pts.reverse();
        }
        Ok(pts)
    };
    let mut loops = vec![];
    let mut used: Vec<u32> = vec![];
    while let Some(&start) = edges.iter().find(|i| !used.contains(i)) {
        let first = &t.edges[start as usize - 1];
        used.push(start);
        let mut pieces = vec![read(start, true)?];
        let (begin, mut at) = (first.first_vertex, first.last_vertex);
        while at != begin {
            let next = edges.iter().copied().find(|i| {
                !used.contains(i) && {
                    let e = &t.edges[*i as usize - 1];
                    e.first_vertex == at || e.last_vertex == at
                }
            });
            let Some(next) = next else {
                return Err(refuse(
                    words::DOES_NOT_BUILD,
                    words::THE_PART_OF_THE_OUTLINE_ON,
                ));
            };
            used.push(next);
            let e = &t.edges[next as usize - 1];
            let forward = e.first_vertex == at;
            pieces.push(read(next, forward)?);
            at = if forward {
                e.last_vertex
            } else {
                e.first_vertex
            };
        }
        loops.push(pieces);
    }
    Ok(loops)
}

/// How far a bend's face runs along its axis, and how far round.
fn extent_of(shape: &NamedShape, f: u32, r: &Round) -> Option<(f64, f64, f64)> {
    let t = &shape.topology;
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    let mut reach = 0.0f64;
    for &edge in t.edges_of_face(f) {
        let e = &t.edges[edge as usize - 1];
        for p in [e.start, e.end, e.middle] {
            let v = dot(sub(p, r.entry), r.w);
            low = low.min(v);
            high = high.max(v);
            reach = reach.max(r.angle_of(p));
        }
    }
    low.is_finite().then_some((low, high, reach))
}

/// The tools one cut takes away, each under an id of its own.
struct Cutter<'a> {
    feature: u64,
    made: u64,
    shape: NamedShape,
    cancel: &'a Cancel,
    took: bool,
    /// Its tools kept for one cut at the end (`finish`), rather than one cut each.
    together: Option<Vec<NamedShape>>,
    /// Every tool that took something, kept where asked: what a pattern or a mirror
    /// of the cut copies.
    taken: Option<Vec<NamedShape>>,
}

/// How the sheet is cut: a cut for each panel and bend the outline lies on, or one for
/// them all, which names what it leaves otherwise and is far quicker where there are
/// many (a Bend Notch's).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Cuts {
    Each,
    Together,
}

impl Cutter<'_> {
    fn next_id(&mut self) -> u64 {
        self.made += 1;
        IdHasher::new("sheet.normal_cut.tool")
            .number(self.feature)
            .number(self.made)
            .finish()
            .0 as u64
    }

    fn take(&mut self, tool: Shape) -> Result<(), BuildError> {
        let id = self.next_id();
        let tool = NamedShape::roots(id, tool)
            .map_err(naming_failure)?
            .owned_by(self.feature);
        match &mut self.together {
            Some(kept) => {
                kept.push(tool);
                Ok(())
            }
            None => self.cut(&[&tool]),
        }
    }

    /// The cut its tools were kept for.
    fn finish(&mut self) -> Result<(), BuildError> {
        match self.together.take() {
            Some(tools) if !tools.is_empty() => self.cut(&tools.iter().collect::<Vec<_>>()),
            _ => Ok(()),
        }
    }

    fn cut(&mut self, tools: &[&NamedShape]) -> Result<(), BuildError> {
        let was = self.shape.shape.volume().unwrap_or(0.0);
        let cut = boolean_unchecked(
            self.feature,
            Boolean::Cut,
            &format!("normal_cut.{}", self.made),
            words::NORMAL_CUT,
            &[&self.shape],
            tools,
            self.cancel,
        )?;
        let now = cut.shape.volume().unwrap_or(0.0);
        if was - now > 1e-9 {
            self.took = true;
            self.shape = cut;
            if let Some(taken) = &mut self.taken {
                taken.extend(tools.iter().map(|t| (*t).clone()));
            }
        }
        Ok(())
    }
}

/// The part of the outline on one bend, as (angle, height) on it.
fn on_bend(
    faces: &Shape,
    lay: &Laid,
    r: &Round,
    extent: (f64, f64, f64),
    sheet: &Sheet,
    cutter: &mut Cutter<'_>,
    cancel: &Cancel,
) -> Result<(), BuildError> {
    let (low, high, reach) = extent;
    let run = reach * r.scale;
    if run <= 1e-9 || high - low <= 1e-9 {
        return Ok(());
    }
    // the bend's strip in the flat, a little longer along its axis than the bend,
    // so the outline's ends on it are its own; its sides are the tangent lines
    let at = |s: f64, v: f64| {
        point(
            &lay.motion,
            add(add(r.entry, scaled(r.w, v)), scaled(r.along, s)),
        )
    };
    let strip = polygon_face(&[at(0.0, low), at(run, low), at(run, high), at(0.0, high)])?;
    let Some(region) = common(faces, &strip, cancel)? else {
        return Ok(());
    };
    let back = undone(&lay.motion);
    let to_uv = |p: [f64; 3]| {
        let q = sub(point(&back, p), r.entry);
        [dot(q, r.along) / r.scale, dot(q, r.w)]
    };
    let solids = region
        .children()
        .map_err(occt(words::THE_OUTLINE_COULD_NOT_BE_READ))?;
    let parts: Vec<Shape> = if region.shape_type() == 4 {
        vec![region]
    } else {
        solids
    };
    let t = sheet.thickness;
    let clear = (sheet_radius(r, sheet) / 2.0).min(t / 2.0);
    // the cylinders' own axis point level with where the walk came in
    let d = sub(r.entry, r.centre);
    let location = add(r.centre, scaled(r.w, dot(d, r.w)));
    let radius = norm(sub(r.entry, location));
    // whichever side the walk is on, the sheet between the inner and outer radii
    let inner = if (radius - sheet_radius(r, sheet)).abs() < 1e-3 {
        radius
    } else {
        radius - t
    };
    for part in parts {
        if part.count(Kind::Face) == 0 {
            continue;
        }
        let pieces = loop_of(&part)?;
        if pieces.is_empty() {
            continue;
        }
        let mut uv: Vec<Vec<[f64; 2]>> = pieces
            .iter()
            .map(|c| c.iter().map(|p| to_uv(*p)).collect())
            .collect();
        // anticlockwise in (angle, height): the walls' way round
        let mut area = 0.0;
        for c in &uv {
            for w in c.windows(2) {
                area += w[0][0] * w[1][1] - w[1][0] * w[0][1];
            }
        }
        if area < 0.0 {
            uv.reverse();
            for c in &mut uv {
                c.reverse();
            }
        }
        let tool = match aligned(&uv) {
            Some(over) => sector(
                cutter.next_id(),
                &location,
                r.w,
                r.entry_radial,
                over,
                inner - clear,
                inner + t + clear,
                cancel,
            )?,
            None => cad_occt::solids::wrapped_solid(
                location,
                r.w,
                r.entry_radial,
                inner - clear,
                inner + t + clear,
                &uv,
                false,
            )
            .map_err(occt(words::A_CUT_ACROSS_A_BEND_COULD))?,
        };
        cutter.take(tool)?;
    }
    Ok(())
}

/// A bend's inner radius by its record: found again by what the walk laid.
fn sheet_radius(r: &Round, sheet: &Sheet) -> f64 {
    sheet
        .bends
        .iter()
        .find(|b| b.id == r.bend)
        .map_or(sheet.radius, |b| b.radius)
}

/// The loop is a rectangle lined up with the bend: its box in (angle, height).
pub(super) fn aligned(uv: &[Vec<[f64; 2]>]) -> Option<(f64, f64, f64, f64)> {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for c in uv {
        if c.len() != 2 {
            return None;
        }
        let (a, b) = (c[0], c[1]);
        if (a[0] - b[0]).abs() > ALIGNED && (a[1] - b[1]).abs() > ALIGNED {
            return None;
        }
        for p in [a, b] {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    (hi[0] - lo[0] > ALIGNED && hi[1] - lo[1] > ALIGNED).then_some((lo[0], hi[0], lo[1], hi[1]))
}

/// A wedge of a bend: true planes and cylinders, so its cut leaves lines and arcs.
#[allow(clippy::too_many_arguments)]
pub(super) fn sector(
    id: u64,
    location: &[f64; 3],
    axis: [f64; 3],
    entry: [f64; 3],
    (u0, u1, v0, v1): (f64, f64, f64, f64),
    inner: f64,
    outer: f64,
    cancel: &Cancel,
) -> Result<Shape, BuildError> {
    let plane = Plane {
        origin: add(*location, scaled(axis, v0)),
        x_axis: entry,
        y_axis: cross(axis, entry),
        normal: axis,
    };
    let at = |rad: f64, a: f64| [rad * a.cos(), rad * a.sin()];
    let curves = [
        Cv::Arc {
            c: [0.0, 0.0],
            r: outer,
            a0: u0,
            sweep: u1 - u0,
        },
        Cv::Line(at(outer, u1), at(inner, u1)),
        Cv::Arc {
            c: [0.0, 0.0],
            r: inner,
            a0: u1,
            sweep: u0 - u1,
        },
        Cv::Line(at(inner, u0), at(outer, u0)),
    ];
    let wire = closed_wire(id, &curves, &plane, [0.0; 3])?;
    let faces = faces_of(id, &plane, &wire, cancel)?;
    let swept = prism(&faces.shape, scaled(axis, v1 - v0), cancel)
        .map_err(occt(words::A_CUT_ACROSS_A_BEND_COULD))?;
    Ok(swept.shape)
}

/// What a cut took away as one shape: its tools, a panel's meeting a bend's end to
/// end, joined where they meet, so a copy cuts as one.
fn joined(
    feature: u64,
    tools: Vec<NamedShape>,
    cancel: &Cancel,
) -> Result<Option<NamedShape>, BuildError> {
    let Some((first, rest)) = tools.split_first() else {
        return Ok(None);
    };
    if rest.is_empty() {
        return Ok(Some(first.clone()));
    }
    let fused = boolean_unchecked(
        feature,
        Boolean::Fuse,
        "normal_cut.taken",
        words::NORMAL_CUT,
        &[first],
        &rest.iter().collect::<Vec<_>>(),
        cancel,
    );
    match fused {
        Ok(one) => Ok(Some(one)),
        Err(e) if cancel.is_cancelled() => Err(e),
        // the cut is made: a join that fails is no reason to refuse it
        Err(_) => {
            let all: Vec<&NamedShape> = tools.iter().collect();
            crate::pattern::compound(feature, "normal_cut.taken", &all).map(Some)
        }
    }
}

/// The cut, on whichever sheet its outline is drawn over: the bodies after it, and
/// what it took away, for what copies it.
pub fn normal_cut(
    feature: u64,
    plane: &Plane,
    wires: &NamedShape,
    before: &Bodies,
    own: &BendRules,
    cancel: &Cancel,
) -> Result<(Bodies, Option<NamedShape>), BuildError> {
    let outline = faces_of(feature, plane, wires, cancel)?;
    if outline.faces.is_empty() {
        return Err(refuse(
            words::NO_OUTLINE,
            words::ITS_SKETCH_HAS_NO_CLOSED_OUTLINE,
        ));
    }
    let (body, root) = panel_of(before, plane, &outline, own)?;
    // the outline in the plane of its panel: the flat's
    let info = &body.shape.topology.faces[root as usize - 1];
    let n = info.direction;
    let lift = scaled(n, dot(sub(info.location, plane.origin), n));
    let flat = transform(&outline.shape, translation(lift), false)
        .map_err(occt(words::ITS_OUTLINE_COULD_NOT_BE_PLACED))?
        .shape;
    let mut taken = Some(vec![]);
    let cut = cut_flat_taking(
        feature,
        body,
        root,
        &flat,
        own,
        Cuts::Each,
        &mut taken,
        cancel,
    )?;
    let tool = joined(feature, taken.unwrap_or_default(), cancel)?;
    Ok((before.with(body.id, feature, cut), tool))
}

/// How long each bend of a sheet comes to.
pub(super) fn lengths_of(sheet: &Sheet, own: &BendRules) -> Result<HashMap<u64, f64>, BuildError> {
    let mut lengths: HashMap<u64, f64> = HashMap::new();
    for b in &sheet.bends {
        let l = sheet
            .length_of(b, own.get(&b.id))
            .map_err(|e| refuse(words::BEND_RULE, e.text()))?;
        lengths.insert(b.id, l.allowance);
    }
    Ok(lengths)
}

/// `flat`, faces in the plane of panel `root`, cut out of the sheet wherever it
/// lies once flat: the shape it leaves, one solid, refined.
pub(super) fn cut_flat(
    feature: u64,
    body: &Body,
    root: u32,
    flat: &Shape,
    own: &BendRules,
    cuts: Cuts,
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    cut_flat_taking(feature, body, root, flat, own, cuts, &mut None, cancel)
}

/// [`cut_flat`], what it took away put in `taken` where that is asked for.
#[allow(clippy::too_many_arguments)]
fn cut_flat_taking(
    feature: u64,
    body: &Body,
    root: u32,
    flat: &Shape,
    own: &BendRules,
    cuts: Cuts,
    taken: &mut Option<Vec<NamedShape>>,
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let sheet = body
        .sheet
        .as_deref()
        .ok_or_else(|| refuse(words::NOT_SHEET_METAL, words::IT_WORKS_ON_A_SHEET_METAL))?;
    let shape = &body.shape;
    let t = &shape.topology;
    let lengths = lengths_of(sheet, own)?;
    let laid = walk(shape, sheet, &lengths, root).map_err(|e| refuse(words::NOT_FLAT, e.text()))?;
    let box_of = flat
        .mass_properties()
        .map_err(occt(words::ITS_OUTLINE_COULD_NOT_BE_READ))?;
    let meets = |points: &[[f64; 3]]| {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in points {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (0..3).all(|k| lo[k] <= box_of.high[k] + 1e-6 && hi[k] >= box_of.low[k] - 1e-6)
    };

    let thickness = sheet.thickness;
    let mut cutter = Cutter {
        feature,
        made: 0,
        shape: shape.clone(),
        cancel,
        took: false,
        together: (cuts == Cuts::Together).then(Vec::new),
        taken: taken.take(),
    };
    let mut faces: Vec<u32> = laid.keys().copied().collect();
    faces.sort_unstable();
    for f in faces {
        if cancel.is_cancelled() {
            return Err(BuildError::cancelled());
        }
        let lay = &laid[&f];
        let edge_points: Vec<[f64; 3]> = t
            .edges_of_face(f)
            .iter()
            .flat_map(|e| {
                let i = &t.edges[*e as usize - 1];
                [i.start, i.end, i.middle]
            })
            .map(|p| lay.place(p))
            .collect();
        if !meets(&edge_points) {
            continue;
        }
        match &lay.round {
            None => {
                // this panel's part of the outline, moved back to where it is
                let own = shape
                    .shape
                    .sub_shape(Kind::Face, f)
                    .and_then(|s| s.deep_copy())
                    .map_err(occt(words::A_PANEL_COULD_NOT_BE_READ))?;
                let down = transform(&own, lay.motion, false)
                    .map_err(occt(words::A_PANEL_COULD_NOT_BE_LAID))?
                    .shape;
                let Some(region) = common(flat, &down, cancel)? else {
                    continue;
                };
                let back = undone(&lay.motion);
                let up = transform(&region, back, false)
                    .map_err(occt(words::THE_OUTLINE_COULD_NOT_BE_PLACED))?
                    .shape;
                // exactly through the sheet and no further: anything more clips what
                // lies just beyond, the next wall across a corner's gap
                let out = t.faces[f as usize - 1].direction;
                let tool = prism(&up, scaled(out, -thickness), cancel)
                    .map_err(occt(words::THE_CUT_COULD_NOT_BE_MADE))?;
                cutter.take(tool.shape)?;
            }
            Some(r) => {
                let Some(extent) = extent_of(shape, f, r) else {
                    continue;
                };
                on_bend(flat, lay, r, extent, sheet, &mut cutter, cancel)?;
            }
        }
    }
    cutter.finish()?;
    *taken = cutter.taken.take();
    if !cutter.took {
        return Err(refuse(
            words::DOES_NOT_TOUCH,
            words::THE_OUTLINE_DOES_NOT_TOUCH_THE,
        ));
    }
    let cut = refined(
        feature,
        "normal_cut.refine",
        &cutter.shape,
        words::NORMAL_CUT,
    )?;
    if cut.shape.solids() != 1 {
        return Err(refuse(words::IN_TWO, words::IT_WOULD_CUT_THE_SHEET_IN));
    }
    Ok(cut)
}
