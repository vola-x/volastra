//! Sketched Bend and Jog: a flat panel bent along a line drawn on
//! it. The flat stays as it was: the bend takes its length out of the panel, and
//! whatever lies past it, holes, flanges and other bends, is turned about the bend as
//! one rigid piece.
//!
//! The strip of panel the bend takes is cut out, whatever its outline, and wrapped
//! round the bend (`normal_cut`'s walls: true planes and cylinders where it is square
//! to the line). The sheet then falls in pieces, told apart by which of the strip's two
//! long sides each has. One piece with both is joined round the bend's end, by a flange
//! across it, and cannot fold.
//!
//! A Jog is two of them, the second the other way from where the first one's wall ends.

use super::normal_cut::{aligned, common, loops_of, panel_of, polygon_face, sector};
use super::unfold::bend_of;
use super::{
    BendRules, Sheet, SheetBend, add, compose, cross, dot, norm, point, scaled, sub, unit,
};
use crate::bodies::{
    Bodies, Body, boolean_unchecked, naming_failure, occt_failure, refined, solids_apart,
};
use crate::extrude::Profile;
use crate::sketch::Plane;
use cad_core::sheet_metal::BendShape;
use cad_model::{BuildError, ObjectId};
use cad_occt::{Boolean, Cancel, Kind, Matrix, Shape, prism, rotation_matrix, translation};
use cad_topo::{IdHasher, NamedShape, moved};
use cad_words::features::sheet_fold as words;
use serde::{Deserialize, Serialize};

/// Where a bend sits to its line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinePosition {
    /// The line is the middle of the bend in the flat.
    #[default]
    Centred,
    /// The folded wall's outer face is at the line.
    MaterialInside,
    /// The folded wall's inner face is at the line.
    MaterialOutside,
}

/// A panel bent along a sketched line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SketchedBend {
    /// The features it builds on.
    pub bases: Vec<ObjectId>,
    /// A sketch of one straight line on a panel.
    pub profile: Profile,
    /// Degrees from flat.
    pub angle: f64,
    /// Its inner radius, mm; none: the sheet's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    #[serde(default)]
    pub position: LinePosition,
    /// Away from the side its line is drawn on, not towards it.
    #[serde(default)]
    pub flip: bool,
    /// The side with the sheet's first panel folds, and the other stays.
    #[serde(default)]
    pub other_side: bool,
    /// The rules of bends that have their own, as they stood at the last change: how
    /// much of the panel its bend takes depends on its own (`BendRules`).
    #[serde(default, skip_serializing_if = "BendRules::is_empty")]
    pub own: BendRules,
}

/// Two opposite bends that step a panel up or down.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Jog {
    pub bases: Vec<ObjectId>,
    pub profile: Profile,
    /// How far the panel steps, one face to the same face past it, mm.
    pub offset: f64,
    pub angle: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    #[serde(default)]
    pub position: LinePosition,
    #[serde(default)]
    pub flip: bool,
    #[serde(default)]
    pub other_side: bool,
    #[serde(default, skip_serializing_if = "BendRules::is_empty")]
    pub own: BendRules,
}

/// Smaller than anything a part means, larger than arithmetic's noise.
const TINY: f64 = 1e-7;
/// A point lies on a line or a face to this.
const ON: f64 = 1e-5;
/// What a fold may fuse away unnoticed, mm³: less than a part can mean.
const CLASH: f64 = 1e-3;
/// The furthest a bend goes round here, degrees: past it is a hem's.
const MOST: f64 = 179.0;

fn refuse(summary: impl Into<cad_words::Text>, message: impl Into<cad_words::Text>) -> BuildError {
    BuildError::new(summary, message)
}

fn occt(e: cad_occt::OcctError) -> BuildError {
    occt_failure(e, words::DOES_NOT_BUILD, words::THE_BEND_COULD_NOT_BE_BUILT)
}

/// One bend to make: where, on which face, which way and how far.
struct Fold {
    /// Which of its feature's bends it is.
    k: usize,
    /// The panel's faces the line is on: arms of it past a first bend are one each.
    faces: Vec<u32>,
    /// Places along the drawn line: of a panel in arms, those it reaches fold. None:
    /// all it crosses.
    reach: Vec<[f64; 3]>,
    /// Where the bend starts: a point on that line and its way.
    start: [f64; 3],
    along: [f64; 3],
    /// Square to it in the panel, to what folds.
    out: [f64; 3],
    /// Out of the face the line is on.
    normal: [f64; 3],
    /// Towards `normal`, not away from it.
    up: bool,
    radius: f64,
    /// Radians.
    angle: f64,
    /// What it takes of the flat, mm.
    length: f64,
}

/// What a fold makes: the shape, the sheet's record, the motion of what folded and
/// whether the sheet's first panel was in it.
struct Folded {
    shape: NamedShape,
    sheet: Sheet,
    motion: Matrix,
    root_moved: bool,
}

fn id_of(what: &str, feature: u64, k: usize, n: usize) -> u64 {
    IdHasher::new(what)
        .number(feature)
        .number(k as u64)
        .number(n as u64)
        .finish()
        .0 as u64
}

/// The id of a feature's `k`th bend: what its own rule is kept by.
fn bend_id(feature: u64, k: usize) -> u64 {
    IdHasher::new("sheet.bend.sketched")
        .number(feature)
        .number(k as u64)
        .finish()
        .0 as u64
}

/// The strip's part wrapped round the bend: `location` and `axis` the bend's, `entry`
/// from the axis to the line it starts at.
#[allow(clippy::too_many_arguments)]
fn wrapped(
    feature: u64,
    f: &Fold,
    n: usize,
    part: &Shape,
    location: [f64; 3],
    axis: [f64; 3],
    entry: [f64; 3],
    thickness: f64,
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let to_uv = |p: [f64; 3]| {
        let q = sub(p, f.start);
        [dot(q, f.out) * f.angle / f.length, dot(q, axis)]
    };
    // each loop anticlockwise in (angle, height), the outline the largest
    let mut loops: Vec<(f64, Vec<Vec<[f64; 2]>>)> = loops_of(part)?
        .iter()
        .map(|l| {
            let mut uv: Vec<Vec<[f64; 2]>> = l
                .iter()
                .map(|c| c.iter().map(|p| to_uv(*p)).collect())
                .collect();
            let area: f64 = uv
                .iter()
                .flat_map(|c| c.windows(2))
                .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
                .sum();
            if area < 0.0 {
                uv.reverse();
                uv.iter_mut().for_each(|c| c.reverse());
            }
            (area.abs(), uv)
        })
        .collect();
    loops.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (inner, outer) = (f.radius, f.radius + thickness);
    let mut made: Option<NamedShape> = None;
    for (m, (_, uv)) in loops.iter().enumerate() {
        // a hole is cut clean through
        let clear = if m == 0 {
            0.0
        } else {
            (f.radius / 2.0).min(thickness / 2.0)
        };
        let id = id_of("sheet.fold.wrap", feature, f.k, n * 1000 + m);
        let solid = match aligned(uv) {
            Some(over) => sector(
                id,
                &location,
                axis,
                entry,
                over,
                inner - clear,
                outer + clear,
                cancel,
            )?,
            None => cad_occt::solids::wrapped_solid(
                location,
                axis,
                entry,
                inner - clear,
                outer + clear,
                uv,
                true,
            )
            .map_err(occt)?,
        };
        let solid = NamedShape::roots(id, solid)
            .map_err(naming_failure)?
            .owned_by(feature);
        made = Some(match made {
            None => solid,
            Some(whole) => boolean_unchecked(
                feature,
                Boolean::Cut,
                &format!("fold.{}.hole.{n}.{m}", f.k),
                words::BEND,
                &[&whole],
                &[&solid],
                cancel,
            )?,
        });
    }
    made.ok_or_else(|| refuse(words::DOES_NOT_BUILD, words::THE_BEND_COULD_NOT_BE_BUILT))
}

/// Folds `shape` at `f`.
fn fold(
    feature: u64,
    f: &Fold,
    shape: &NamedShape,
    sheet: &Sheet,
    cancel: &Cancel,
) -> Result<Folded, BuildError> {
    let t = sheet.thickness;
    // the strip the bend takes, right across the panel
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for face in &f.faces {
        let info = &shape.topology.faces[*face as usize - 1];
        for i in 0..8 {
            let c = std::array::from_fn(|k| {
                if i >> k & 1 == 0 {
                    info.low[k]
                } else {
                    info.high[k]
                }
            });
            let v = dot(sub(c, f.start), f.along);
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    let (lo, hi) = (lo - 1.0, hi + 1.0);
    let at = |x: f64, v: f64| add(add(f.start, scaled(f.out, x)), scaled(f.along, v));
    let strip = polygon_face(&[at(0.0, lo), at(f.length, lo), at(f.length, hi), at(0.0, hi)])?;
    let not_across = || refuse(words::NOT_ACROSS, words::THE_LINE_MUST_CROSS_A_FLAT);
    let mut parts: Vec<Shape> = vec![];
    for face in &f.faces {
        let panel = shape
            .shape
            .sub_shape(Kind::Face, *face)
            .and_then(|s| s.deep_copy())
            .map_err(occt)?;
        let Some(on) = common(&strip, &panel, cancel)? else {
            continue;
        };
        if on.shape_type() == 4 {
            parts.push(on);
        } else {
            parts.extend(on.children().map_err(occt)?);
        }
    }
    parts.retain(|p| p.count(Kind::Face) > 0);
    if !f.reach.is_empty() {
        // level with the line, in the middle of the strip, wherever it sits to it
        let probes: Vec<[f64; 3]> = f
            .reach
            .iter()
            .map(|p| {
                let x = dot(sub(*p, f.start), f.out);
                add(*p, scaled(f.out, f.length / 2.0 - x))
            })
            .collect();
        let mut reached = vec![];
        for p in &parts {
            let d = p.distances_of(&probes).map_err(occt)?;
            reached.push(d.iter().any(|d| *d < ON));
        }
        if reached.contains(&true) {
            let mut reached = reached.into_iter();
            parts.retain(|_| reached.next().unwrap_or(true));
        }
    }
    if parts.is_empty() {
        return Err(not_across());
    }
    let region = Shape::compound(&parts).map_err(occt)?;
    let through = prism(&region, scaled(f.normal, -t), cancel).map_err(occt)?;
    let through = NamedShape::roots(id_of("sheet.fold.strip", feature, f.k, 0), through.shape)
        .map_err(naming_failure)?
        .owned_by(feature);
    let was = shape.shape.volume().unwrap_or(0.0);
    let cut = boolean_unchecked(
        feature,
        Boolean::Cut,
        &format!("fold.{}.strip", f.k),
        words::BEND,
        &[shape],
        &[&through],
        cancel,
    )?;
    let pieces = match solids_apart(&cut)? {
        Some(pieces) => pieces,
        None => vec![cut],
    };

    // which side of the strip each piece is on
    let (mut still, mut folds): (Vec<NamedShape>, Vec<NamedShape>) = (vec![], vec![]);
    for piece in pieces {
        let mut has = [false; 2];
        for e in &piece.topology.edges {
            if e.degenerated || dot(sub(e.middle, f.start), f.normal).abs() > ON {
                continue;
            }
            for (side, x) in [(0, 0.0), (1, f.length)] {
                if !has[side]
                    && [e.start, e.middle, e.end]
                        .iter()
                        .all(|p| (dot(sub(*p, f.start), f.out) - x).abs() < ON)
                    && region
                        .distances_of(&[e.middle])
                        .is_ok_and(|d| d.first().is_some_and(|d| *d < ON))
                {
                    has[side] = true;
                }
            }
        }
        match has {
            [true, true] => {
                return Err(refuse(words::JOINED, words::BOTH_SIDES_OF_THE_LINE_ARE));
            }
            [true, false] => still.push(piece),
            [false, true] => folds.push(piece),
            [false, false] => return Err(not_across()),
        }
    }
    if still.is_empty() || folds.is_empty() {
        return Err(refuse(
            words::NOTHING_BEYOND,
            words::THE_BEND_WOULD_REACH_THE_PANELS,
        ));
    }

    // the bend's axis, and the motion of what lies past it
    let towards = scaled(f.normal, if f.up { 1.0 } else { -1.0 });
    let to_axis = if f.up { f.radius } else { f.radius + t };
    let centre = add(f.start, scaled(towards, to_axis));
    let axis = unit(cross(f.out, towards)).ok_or_else(not_across)?;
    let turn = rotation_matrix(centre, axis, f.angle).ok_or_else(not_across)?;
    let motion = compose(&turn, &translation(scaled(f.out, -f.length)));
    let entry = scaled(towards, -1.0);

    let mut made: Vec<NamedShape> = vec![];
    for (n, part) in parts.iter().enumerate() {
        made.push(wrapped(
            feature, f, n, part, centre, axis, entry, t, cancel,
        )?);
    }
    for (n, piece) in folds.iter().enumerate() {
        let to = moved(
            feature,
            &format!("fold.{}.moved.{n}", f.k),
            piece,
            motion,
            false,
        )
        .map_err(naming_failure)?;
        made.push(to);
    }
    let whole: f64 = still
        .iter()
        .chain(&made)
        .map(|s| s.shape.volume().unwrap_or(0.0))
        .sum();
    let fused = boolean_unchecked(
        feature,
        Boolean::Fuse,
        &format!("fold.{}.join", f.k),
        words::BEND,
        &still.iter().collect::<Vec<_>>(),
        &made.iter().collect::<Vec<_>>(),
        cancel,
    )?;
    if whole - fused.shape.volume().unwrap_or(0.0) > CLASH.max(was * 1e-9) {
        return Err(refuse(
            words::RUNS_INTO_THE_SHEET,
            words::WHAT_FOLDS_WOULD_RUN_INTO_THE,
        ));
    }
    let out = refined(
        feature,
        &format!("fold.{}.refine", f.k),
        &fused,
        words::BEND,
    )?;
    if out.shape.solids() != 1 {
        return Err(refuse(
            words::DOES_NOT_BUILD,
            words::THE_BEND_COULD_NOT_BE_BUILT,
        ));
    }

    // the record: what folded goes with it, and the new bend is added
    let bends_of = |pieces: &[NamedShape]| -> Vec<u64> {
        pieces
            .iter()
            .flat_map(|p| p.topology.faces.iter())
            .filter(|i| i.surface == 1)
            .filter_map(|i| bend_of(sheet, i).map(|b| b.id))
            .collect()
    };
    let (stay, go) = (bends_of(&still), bends_of(&folds));
    let mut record = sheet.clone();
    let gone = sheet.moved(&motion);
    let mut both = vec![];
    for (b, to) in record.bends.iter_mut().zip(&gone.bends) {
        if !go.contains(&b.id) {
            continue;
        }
        if stay.contains(&b.id) {
            // a slot let one bend's line across another: from here it is two
            let mut other = to.clone();
            other.id = IdHasher::new("sheet.bend.parted")
                .number(b.id)
                .number(bend_id(feature, f.k))
                .finish()
                .0 as u64;
            both.push(other);
        } else {
            *b = to.clone();
        }
    }
    record.bends.extend(both);
    let near = |pieces: &[NamedShape]| {
        pieces.iter().any(|p| {
            p.shape
                .distances_of(&[sheet.root])
                .is_ok_and(|d| d.first().is_some_and(|d| *d < ON))
        })
    };
    let root_moved = !near(&still) && near(&folds);
    if root_moved {
        record.root = gone.root;
    } else if !near(&still) {
        // it was in the strip: a place on the panel beside it
        let beside = still
            .iter()
            .flat_map(|p| p.topology.edges.iter())
            .filter(|e| !e.degenerated)
            .find(|e| {
                [e.start, e.middle, e.end].iter().all(|p| {
                    let q = sub(*p, f.start);
                    dot(q, f.out).abs() < ON && dot(q, f.normal).abs() < ON
                })
            });
        if let Some(e) = beside {
            record.root = e.middle;
        }
    }
    let mut span = [f64::INFINITY, f64::NEG_INFINITY];
    for e in &region.describe().map_err(occt)?.edges {
        for p in [e.start, e.middle, e.end] {
            let v = dot(sub(p, centre), axis);
            span = [span[0].min(v), span[1].max(v)];
        }
    }
    record.bends.push(SheetBend {
        id: bend_id(feature, f.k),
        origin: centre,
        axis,
        radius: f.radius,
        angle: f.angle.to_degrees(),
        span: Some(span),
        made_by: feature,
        reliefs: vec![],
    });
    Ok(Folded {
        shape: out,
        sheet: record,
        motion,
        root_moved,
    })
}

/// A line drawn on a sheet's panel, and the panel.
struct Drawn<'b> {
    body: &'b Body,
    face: u32,
    /// Places along it, close enough together to miss no arm of a panel.
    reach: Vec<[f64; 3]>,
    at: [f64; 3],
    along: [f64; 3],
    normal: [f64; 3],
}

fn drawn<'b>(
    plane: &Plane,
    wires: &NamedShape,
    before: &'b Bodies,
    own: &BendRules,
) -> Result<Drawn<'b>, BuildError> {
    let edges: Vec<_> = wires
        .topology
        .edges
        .iter()
        .filter(|e| !e.degenerated)
        .collect();
    let line = match edges[..] {
        [e] if e.curve == 0 => e,
        _ => {
            return Err(refuse(
                words::NOT_ONE_LINE,
                words::ITS_SKETCH_MUST_HOLD_ONE_STRAIGHT,
            ));
        }
    };
    let (body, face) = panel_of(before, plane, wires, own)?;
    let info = &body.shape.topology.faces[face as usize - 1];
    let normal = info.direction;
    let onto = |p: [f64; 3]| add(p, scaled(normal, dot(sub(info.location, p), normal)));
    let (a, b) = (onto(line.start), onto(line.end));
    let along = unit(sub(b, a)).ok_or_else(|| {
        refuse(
            words::NOT_ONE_LINE,
            words::ITS_SKETCH_MUST_HOLD_ONE_STRAIGHT,
        )
    })?;
    // the line itself has to be on the panel, somewhere along it
    let thickness = body.sheet.as_deref().map_or(1.0, |s| s.thickness);
    let n = (norm(sub(b, a)) / thickness).ceil().clamp(32.0, 1024.0) as u32;
    let reach: Vec<[f64; 3]> = (0..=n)
        .map(|i| add(a, scaled(sub(b, a), f64::from(i) / f64::from(n))))
        .collect();
    let on = body
        .shape
        .shape
        .sub_shape(Kind::Face, face)
        .and_then(|s| s.distances_of(&reach))
        .map_err(occt)?;
    if !on.iter().any(|d| *d < ON) {
        return Err(refuse(words::NOT_ACROSS, words::THE_LINE_MUST_CROSS_A_FLAT));
    }
    Ok(Drawn {
        body,
        face,
        reach,
        at: a,
        along,
        normal,
    })
}

/// What both tools read of themselves.
struct Given<'a> {
    angle: f64,
    radius: Option<f64>,
    position: LinePosition,
    flip: bool,
    other_side: bool,
    own: &'a BendRules,
}

/// The first bend's sizes, and its fold on whichever side its tool says.
fn first_fold(
    feature: u64,
    g: &Given<'_>,
    line: &Drawn<'_>,
    cancel: &Cancel,
) -> Result<(Folded, Fold), BuildError> {
    if !g.angle.is_finite() || g.angle <= 0.0 || g.angle > MOST {
        return Err(refuse(words::NO_ANGLE, words::A_BENDS_ANGLE_IS_MORE_THAN));
    }
    let sheet = line
        .body
        .sheet
        .as_deref()
        .ok_or_else(|| refuse(words::NOT_SHEET_METAL, words::IT_WORKS_ON_A_SHEET_METAL))?;
    let radius = g.radius.unwrap_or(sheet.radius);
    if !radius.is_finite() || radius <= 0.0 {
        return Err(refuse(words::NO_RADIUS, words::A_BEND_RADIUS_MUST_BE_MORE));
    }
    let length = length_of(feature, 0, g, radius, sheet)?;
    let angle = g.angle.to_radians();
    let half = (angle / 2.0).tan();
    let back = match g.position {
        LinePosition::Centred => length / 2.0,
        LinePosition::MaterialInside => (radius + sheet.thickness) * half,
        LinePosition::MaterialOutside => radius * half,
    };
    let on = |out: [f64; 3], reach: &[[f64; 3]]| Fold {
        k: 0,
        faces: vec![line.face],
        reach: reach.to_vec(),
        start: add(line.at, scaled(out, -back)),
        along: line.along,
        out,
        normal: line.normal,
        up: !g.flip,
        radius,
        angle,
        length,
    };
    // the side with the sheet's first panel stays unless its tool says otherwise
    let ways = |reach: &[[f64; 3]]| {
        let out = cross(line.normal, line.along);
        let f = on(out, reach);
        let made = fold(feature, &f, &line.body.shape, sheet, cancel)?;
        if made.root_moved == g.other_side {
            return Ok((made, f));
        }
        let f = on(scaled(out, -1.0), reach);
        Ok((fold(feature, &f, &line.body.shape, sheet, cancel)?, f))
    };
    // the arms the line reaches, or all it would cross carried on, where those alone
    // are held by the rest (a hole the line stops at)
    ways(&line.reach).or_else(|why| ways(&[]).map_err(|_| why))
}

fn length_of(
    feature: u64,
    k: usize,
    g: &Given<'_>,
    radius: f64,
    sheet: &Sheet,
) -> Result<f64, BuildError> {
    BendShape::new(g.angle, radius, sheet.thickness)
        .and_then(|s| s.length(g.own.get(&bend_id(feature, k)).unwrap_or(&sheet.rule)))
        .map(|l| l.allowance)
        .map_err(|e| refuse(words::BEND_RULE, e.text()))
}

fn with_sheet(before: &Bodies, body: ObjectId, feature: u64, made: Folded) -> Bodies {
    let mut out = before.with(body, feature, made.shape);
    for b in &mut out.0 {
        if b.id == body {
            b.sheet = Some(std::sync::Arc::new(made.sheet.clone()));
        }
    }
    out
}

/// A panel bent along the line in `wires`, a sketch's on `plane`.
pub fn sketched_bend(
    feature: u64,
    x: &SketchedBend,
    plane: &Plane,
    wires: &NamedShape,
    before: &Bodies,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    let line = drawn(plane, wires, before, &x.own)?;
    let given = Given {
        angle: x.angle,
        radius: x.radius,
        position: x.position,
        flip: x.flip,
        other_side: x.other_side,
        own: &x.own,
    };
    let (made, _) = first_fold(feature, &given, &line, cancel)?;
    Ok(with_sheet(before, line.body.id, feature, made))
}

/// A panel stepped by two opposite bends, the first along the line in `wires`.
pub fn jog(
    feature: u64,
    x: &Jog,
    plane: &Plane,
    wires: &NamedShape,
    before: &Bodies,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    if !x.offset.is_finite() || x.offset <= 0.0 {
        return Err(refuse(words::NO_OFFSET, words::A_JOGS_OFFSET_MUST_BE_MORE));
    }
    let line = drawn(plane, wires, before, &x.own)?;
    let given = Given {
        angle: x.angle,
        radius: x.radius,
        position: x.position,
        flip: x.flip,
        other_side: x.other_side,
        own: &x.own,
    };
    let (one, f) = first_fold(feature, &given, &line, cancel)?;
    // the two bends alone step it by their rounds, and the wall between by its slope
    let rounds = (2.0 * f.radius + one.sheet.thickness) * (1.0 - f.angle.cos());
    let wall = (x.offset - rounds) / f.angle.sin();
    if wall <= TINY {
        return Err(refuse(
            words::OFFSET_TOO_SMALL,
            words::its_two_bends_alone_step_it(super::trimmed(rounds)),
        ));
    }
    let start = point(&one.motion, add(f.start, scaled(f.out, f.length + wall)));
    let turned = |d: [f64; 3]| super::direction(&one.motion, d);
    let (along, out, normal) = (turned(f.along), turned(f.out), turned(f.normal));
    // the wall's face on the line's side of the sheet, found where the first bend ends
    let mut faces = vec![];
    for (i, info) in one.shape.topology.faces.iter().enumerate() {
        if info.surface != 0
            || norm(sub(info.direction, normal)) > ON
            || dot(sub(info.location, start), normal).abs() > ON
        {
            continue;
        }
        let i = i as u32 + 1;
        let shape = one.shape.shape.sub_shape(Kind::Face, i).map_err(occt)?;
        let probes: Vec<[f64; 3]> = one
            .sheet
            .bends
            .last()
            .and_then(|b| b.span)
            .map(|[a, b]| {
                (0..=32)
                    .map(|k| a + (b - a) * f64::from(k) / 32.0)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
            .iter()
            .map(|v| {
                let axis = one.sheet.bends.last().map_or(along, |b| b.axis);
                let origin = one.sheet.bends.last().map_or(start, |b| b.origin);
                // level with that place along the bend, on the second one's line
                let along_axis = dot(sub(start, origin), axis);
                add(start, scaled(axis, v - along_axis))
            })
            .collect();
        if shape
            .distances_of(&probes)
            .is_ok_and(|d| d.iter().any(|d| *d < ON))
        {
            faces.push(i);
        }
    }
    if faces.is_empty() {
        return Err(refuse(
            words::NOTHING_BEYOND,
            words::THE_BEND_WOULD_REACH_THE_PANELS,
        ));
    }
    let second = Fold {
        k: 1,
        faces,
        reach: vec![],
        start,
        along,
        out,
        normal,
        up: !f.up,
        radius: f.radius,
        angle: f.angle,
        length: length_of(feature, 1, &given, f.radius, &one.sheet)?,
    };
    let two = fold(feature, &second, &one.shape, &one.sheet, cancel)?;
    Ok(with_sheet(before, line.body.id, feature, two))
}
