//! A wing cut into stations for Flow's flight engines (`part.sections`): each body
//! at the bar cut by planes across a span into outlines. Ported from the
//! kernel that ran on FreeCAD (`handlers/evaluate.py`: `sections`,
//! `default_stations`, `kinks_of` and what they use), its answers and
//! its words the same; the cutting itself is `cad_occt::sections`.
//!
//! Kinks: not every corner is one. A detailed wing's
//! holes, slots, bosses and ribs have hundreds of vertices; two cuts
//! round each passed the cap and the engine refused its own default. A
//! kink is a corner on its body's outline across the span: at the front
//! or the back of the body's cut through it, along the cut's chord (seen
//! from above, the planform's outline: a corner of its leading or
//! trailing edge, a root, a raked tip's start, a control surface's ends,
//! a bay's sides). Corners inside the outline are passed over, and the
//! default stays within the cap: past it, the kinks closest together are
//! cut as one run, either side of it. The answer says when either
//! happened (`simplified`).

use crate::part::Upto;
use crate::{Answer, Engine, plain, refuse};
use cad_occt::Shape;
use cad_occt::sections::{self as cut, Facts, Spacing};
use cad_protocol::RpcError;
use cad_protocol::envelope::ErrorCode;
use cad_protocol::evaluate as pe;
use cad_words::engine::sections as words;

/// Default stations: one every this share of the extent, ...
const STEP: f64 = 1.0 / 20.0;
/// ... a kink's two cuts this share of the extent apart (a cut exactly on
/// a face lying in the plane, as a control surface's bay's side, would
/// give that face's outline; just either side of it the step is sharp) ...
const GAP: f64 = 0.0005;
/// ... and corners closer than this share of the extent taken as one, cut
/// before the first and after the last (a small chamfer at a wing's
/// root: a cut between its ends reads neither the root nor the wing).
const MERGE: f64 = 0.002;
/// A corner on the outline: within this share of its body's cut there
/// (along the cut's chord) of the cut's front or back (a blunt trailing
/// edge's second corner stands just inside, a joint's further), ...
const OUTLINE: f64 = 0.005;
/// ... and the triangulation's deflection: the cut taken from the body's
/// triangulation, to within this share of the body's size.
const MESH: f64 = 1e-3;
/// An outline's points: its curves to within this share of its size ...
const DEFLECTION: f64 = 2e-4;
/// ... and turning at most this much (radians) from one point to the next.
const TURN: f64 = 0.05;

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(v: V3) -> Result<V3, RpcError> {
    let n = dot(v, v).sqrt();
    if n.is_nan() || n <= 0.0 {
        return Err(refuse(words::THE_SPAN_DIRECTION_HAS_NO_LENGTH));
    }
    Ok([v[0] / n, v[1] / n, v[2] / n])
}

/// A box's eight corners.
fn corners((lo, hi): (V3, V3)) -> impl Iterator<Item = V3> {
    (0..8).map(move |i| {
        [
            if i & 1 == 0 { lo[0] } else { hi[0] },
            if i & 2 == 0 { lo[1] } else { hi[1] },
            if i & 4 == 0 { lo[2] } else { hi[2] },
        ]
    })
}

/// The kernel's `_box`: the geometry's tight box, else OCCT's quick one.
fn tight(f: &Facts) -> Option<(V3, V3)> {
    f.tight.or(f.loose)
}

/// A body's extent along the span (mm): its tight box's corners.
fn extent(f: &Facts, span: V3) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for c in tight(f).into_iter().flat_map(corners) {
        let d = dot(span, c);
        lo = lo.min(d);
        hi = hi.max(d);
    }
    (lo, hi)
}

/// Where to cut a span from `lo` to `hi` (mm) with corners at `kinks`
/// (each a run of corners taken as one, its first and last along the
/// span, [`kinks_of`]): its middle (a symmetric wing's root), its ends
/// just inside, every twentieth of it, and either side of each kink;
/// never more than `most`: past it, the two kinks (or runs of them)
/// closest together are one run, cut either side of it, until within.
/// Returns the stations and whether runs were made.
pub(crate) fn default_stations(
    lo: f64,
    hi: f64,
    kinks: &[(f64, f64)],
    most: usize,
) -> (Vec<f64>, bool) {
    let size = hi - lo;
    if size.is_nan() || size <= 0.0 {
        return (vec![lo], false);
    }
    let gap = GAP * size;
    let n = (1.0 / STEP).round() as usize;
    let mut base = vec![0.5 * (lo + hi), lo + gap, hi - gap];
    base.extend((1..n).map(|i| lo + size * i as f64 / n as f64));
    let mut runs: Vec<(f64, f64)> = kinks.to_vec();
    runs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    loop {
        let mut out = base.clone();
        for &(a, b) in &runs {
            out.push(a - gap);
            out.push(b + gap);
        }
        out.retain(|&s| lo + 0.5 * gap <= s && s <= hi - 0.5 * gap);
        out.sort_by(f64::total_cmp);
        let mut merged: Vec<f64> = Vec::with_capacity(out.len());
        for s in out {
            if merged.last().is_some_and(|&m| s - m < 0.25 * gap) {
                continue;
            }
            merged.push(s);
        }
        if merged.len() <= most || runs.len() < 2 {
            return (merged, runs.len() < kinks.len());
        }
        let i = (0..runs.len() - 1)
            .min_by(|&a, &b| (runs[a + 1].0 - runs[a].1).total_cmp(&(runs[b + 1].0 - runs[b].1)))
            .expect("two runs at least");
        let joined = (runs[i].0, runs[i + 1].1);
        runs.splice(i..i + 2, [joined]);
    }
}

/// Two unit vectors square to `span` (a unit vector) and to each other:
/// a station's plane's coordinates.
fn across(span: V3) -> (V3, V3) {
    let a = if span[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let d = dot(a, span);
    let e1 = [a[0] - d * span[0], a[1] - d * span[1], a[2] - d * span[2]];
    let n = dot(e1, e1).sqrt();
    let e1 = [e1[0] / n, e1[1] / n, e1[2] / n];
    let e2 = [
        span[1] * e1[2] - span[2] * e1[1],
        span[2] * e1[0] - span[0] * e1[2],
        span[0] * e1[1] - span[1] * e1[0],
    ];
    (e1, e2)
}

/// A point as (along, u, w).
type Along = (f64, f64, f64);

fn at(span: V3, (e1, e2): (V3, V3), p: V3) -> Along {
    (dot(span, p), dot(e1, p), dot(e2, p))
}

/// The kernel's `_mesh` of one body: its corners strictly between `lo`
/// and `hi` along the span; its triangulation (a copy's), none when OCCT
/// cannot mesh it or there are no corners; its deflection; and how near
/// a plane a node lies to be in it.
struct BodyMesh {
    corners: Vec<Along>,
    nodes: Vec<Along>,
    triangles: Vec<[u32; 3]>,
    deflection: f64,
    flat: f64,
}

fn mesh_of(shape: &Shape, f: &Facts, span: V3, frame: (V3, V3), lo: f64, hi: f64) -> BodyMesh {
    let corners: Vec<Along> = f
        .vertices
        .iter()
        .map(|&p| at(span, frame, p))
        .filter(|c| lo < c.0 && c.0 < hi)
        .collect();
    let size = f
        .loose
        .map(|(a, b)| {
            let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            dot(d, d).sqrt()
        })
        .unwrap_or(0.0);
    let deflection = (MESH * size).max(1e-3);
    let flat = 1e-6 * size.max(1.0);
    let (nodes, triangles) = if corners.is_empty() {
        (vec![], vec![])
    } else {
        match cut::mesh(shape, deflection) {
            Ok(m) => (
                m.nodes.iter().map(|&p| at(span, frame, p)).collect(),
                m.triangles,
            ),
            // OCCT could not mesh it
            Err(_) => (vec![], vec![]),
        }
    };
    BodyMesh {
        corners,
        nodes,
        triangles,
        deflection,
        flat,
    }
}

/// A triangulation cut at each of `ks` (sorted, along the span): per k,
/// the points (the plane's two coordinates) where its triangles' edges
/// cross the plane, and its nodes within `flat` of it (a face lying in
/// the plane, a bay's side, gives its own).
fn mesh_cuts(
    nodes: &[Along],
    triangles: &[[u32; 3]],
    ks: &[f64],
    flat: f64,
) -> Vec<Vec<(f64, f64)>> {
    let mut out = vec![Vec::new(); ks.len()];
    for tri in triangles {
        let [a, b, c] = tri.map(|i| nodes[i as usize]);
        let low = a.0.min(b.0).min(c.0) - flat;
        let high = a.0.max(b.0).max(c.0) + flat;
        let i = ks.partition_point(|&k| k < low);
        let j = ks.partition_point(|&k| k <= high);
        for (n, &k) in ks.iter().enumerate().take(j).skip(i) {
            for (p, q) in [(a, b), (b, c), (c, a)] {
                let (dp, dq) = (p.0 - k, q.0 - k);
                if dp.abs() <= flat {
                    out[n].push((p.1, p.2));
                } else if (dp < -flat && dq > flat) || (dp > flat && dq < -flat) {
                    let t = dp / (dp - dq);
                    out[n].push((p.1 + t * (q.1 - p.1), p.2 + t * (q.2 - p.2)));
                }
            }
        }
    }
    out
}

/// The direction across the span a wing's chord runs along (the plane's
/// two coordinates): square to the way its skins face. Each triangle's
/// normal in the plane, weighed by its area; the skins, facing up and
/// down, outweigh the rest, and a chord runs along the flight whatever
/// the dihedral or twist.
fn chord(meshes: &[BodyMesh]) -> (f64, f64) {
    let (mut uu, mut uw, mut ww) = (0.0, 0.0, 0.0);
    for m in meshes {
        for tri in &m.triangles {
            let [a, b, c] = tri.map(|i| m.nodes[i as usize]);
            let p = (b.0 - a.0, b.1 - a.1, b.2 - a.2);
            let q = (c.0 - a.0, c.1 - a.1, c.2 - a.2);
            // the normal's two components across the span (twice the area)
            let nu = p.2 * q.0 - p.0 * q.2;
            let nw = p.0 * q.1 - p.1 * q.0;
            let ns = p.1 * q.2 - p.2 * q.1;
            let n = (nu * nu + nw * nw + ns * ns).sqrt();
            if n > 0.0 {
                uu += nu * nu / n;
                uw += nu * nw / n;
                ww += nw * nw / n;
            }
        }
    }
    let up = 0.5 * (2.0 * uw).atan2(uu - ww);
    (-up.sin(), up.cos())
}

/// A body's corners on its outline across the span, at the front or the
/// back of its cut there along `chord`, and those inside it: their
/// positions along the span. Without a triangulation every corner is on
/// it.
fn corners_on(m: &BodyMesh, chord: (f64, f64)) -> (Vec<f64>, Vec<f64>) {
    if m.triangles.is_empty() {
        return (m.corners.iter().map(|c| c.0).collect(), vec![]);
    }
    // the corners in one plane (a bay's side) cut once, at the first's
    let mut order: Vec<usize> = (0..m.corners.len()).collect();
    order.sort_by(|&a, &b| m.corners[a].0.total_cmp(&m.corners[b].0));
    let mut ks: Vec<f64> = vec![];
    let mut plane = vec![0usize; m.corners.len()];
    for &i in &order {
        let k = m.corners[i].0;
        if ks.last().is_none_or(|&last| k - last > m.flat) {
            ks.push(k);
        }
        plane[i] = ks.len() - 1;
    }
    let mut cuts = mesh_cuts(&m.nodes, &m.triangles, &ks, m.flat);
    for (i, c) in m.corners.iter().enumerate() {
        cuts[plane[i]].push((c.1, c.2));
    }
    let ends: Vec<(f64, f64)> = cuts
        .iter()
        .map(|cut| {
            cut.iter()
                .map(|&(u, w)| u * chord.0 + w * chord.1)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), t| {
                    (a.min(t), b.max(t))
                })
        })
        .collect();
    let (mut on, mut inside) = (vec![], vec![]);
    for (i, c) in m.corners.iter().enumerate() {
        let (t0, t1) = ends[plane[i]];
        let t = c.1 * chord.0 + c.2 * chord.1;
        let reach = OUTLINE * (t1 - t0) + m.deflection;
        if t <= t0 + reach || t >= t1 - reach {
            on.push(c.0);
        } else {
            inside.push(c.0);
        }
    }
    (on, inside)
}

/// Where along the span the bodies' outlines have corners (inside the
/// extent's ends): a planform's kinks, a control surface's ends, a bay's
/// sides, each the first and last of corners closer than MERGE of the
/// extent to the first. Each body's corners against its own cut, along
/// the chord all the bodies' skins give ([`chord`]). Returns them and
/// whether corners inside the outlines (holes, slots, ribs) were passed
/// over.
fn kinks_of(meshes: &[BodyMesh], near: f64) -> (Vec<(f64, f64)>, bool) {
    let chord = chord(meshes);
    let (mut on, mut inside) = (vec![], vec![]);
    for m in meshes {
        let (a, b) = corners_on(m, chord);
        on.extend(a);
        inside.extend(b);
    }
    on.sort_by(f64::total_cmp);
    let mut runs: Vec<(f64, f64)> = vec![];
    for k in on {
        match runs.last_mut() {
            Some(run) if k - run.0 < near => run.1 = k,
            _ => runs.push((k, k)),
        }
    }
    let kept = |k: f64| {
        let i = runs.partition_point(|r| r.0 <= k + near);
        i > 0 && runs[i - 1].1 >= k - near
    };
    let passed = !inside.iter().all(|&k| kept(k));
    (runs, passed)
}

fn round4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

fn kernel_error(message: cad_words::Msg, err: cad_occt::OcctError) -> RpcError {
    RpcError {
        data: Some(serde_json::json!({ "raw": err.to_string() })),
        ..RpcError::new(ErrorCode::KernelError, message)
    }
}

/// `part.sections`: each of `bodies` (every one at the bar when absent)
/// cut across `span` (a direction in the part's frame; the longest side
/// of the bodies' box when absent) at `stations` (mm along it from the
/// part's origin, at most [`pe::MAX_STATIONS`]; the default spacing when
/// absent, [`default_stations`], which is never refused): per station,
/// each body's outlines, closed (a solid's) or open (a surface's), and
/// whether the default passed corners over (`simplified`). Each body is
/// read, meshed and cut on the engine's pool, apart from the others.
pub fn sections(e: &mut Engine, p: pe::SectionsParams) -> Answer {
    let pool = e.pool.clone();
    let d = e.doc(p.doc)?;
    let at_bar = d.bodies(Upto::Bar);
    let names = crate::part::body_names(&d.model.doc, &at_bar);
    let shapes: Vec<(cad_core::ids::ObjectName, &Shape)> = at_bar
        .iter()
        .zip(names)
        .filter(|(b, _)| !b.shape.shape.is_null())
        .filter(|(_, name)| p.bodies.as_ref().is_none_or(|w| w.contains(name)))
        .map(|(b, name)| (name, &b.shape.shape))
        .collect();
    if shapes.is_empty() {
        return Err(refuse(words::NONE_OF_THOSE_BODIES_IS_IN));
    }
    let run = || -> Result<pe::SectionsResult, RpcError> {
        use rayon::prelude::*;
        let facts: Vec<Facts> = shapes
            .par_iter()
            .map(|(_, s)| cut::facts(s))
            .collect::<Result<_, _>>()
            .map_err(|err| kernel_error(words::THE_PART_COULD_NOT_BE_CUT, err))?;
        let span = match p.span {
            Some(s) => unit(s)?,
            None => {
                let mut lo = [f64::INFINITY; 3];
                let mut hi = [f64::NEG_INFINITY; 3];
                for (a, b) in facts.iter().filter_map(tight) {
                    for i in 0..3 {
                        lo[i] = lo[i].min(a[i]);
                        hi[i] = hi[i].max(b[i]);
                    }
                }
                let sizes = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
                // the first of the longest, as Python's max takes it
                let axis = (0..3).fold(0, |m, i| if sizes[i] > sizes[m] { i } else { m });
                let mut s = [0.0; 3];
                s[axis] = 1.0;
                s
            }
        };
        let extents: Vec<(f64, f64)> = facts.iter().map(|f| extent(f, span)).collect();
        let lo = extents.iter().map(|x| x.0).fold(f64::INFINITY, f64::min);
        let hi = extents
            .iter()
            .map(|x| x.1)
            .fold(f64::NEG_INFINITY, f64::max);
        let frame = across(span);
        let near = MERGE * (hi - lo);
        let meshes: Vec<BodyMesh> = shapes
            .par_iter()
            .zip(&facts)
            .map(|((_, s), f)| mesh_of(s, f, span, frame, lo + near, hi - near))
            .collect();
        let (runs, passed) = kinks_of(&meshes, near);
        drop(meshes);
        let (stations, simplified) = match &p.stations {
            Some(asked) => {
                if asked.len() > pe::MAX_STATIONS {
                    return Err(refuse(words::at_most_pe_stations_can_be(pe::MAX_STATIONS)));
                }
                let mut s = asked.clone();
                s.sort_by(f64::total_cmp);
                (s, false)
            }
            None => {
                let (s, merged) = default_stations(lo, hi, &runs, pe::MAX_STATIONS);
                (s, passed || merged)
            }
        };
        // a plane past a body's own extent cuts nothing of it (a wing's
        // other half): not asked, as cutting a detailed body takes the
        // most time
        let reach = 1e-6 * (hi - lo).max(1.0);
        let spacing = Spacing {
            share: DEFLECTION,
            turn: TURN,
        };
        let cuts: Vec<Vec<(usize, Vec<cut::Outline>)>> = shapes
            .par_iter()
            .zip(&facts)
            .zip(&extents)
            .map(|(((_, s), f), &(b0, b1))| {
                // where it has plane faces square to the span: a cut there
                // is sliced alone (`_faces_across`)
                let faces: Vec<f64> = f
                    .planes
                    .iter()
                    .filter(|(_, n)| (dot(*n, span).abs() - 1.0).abs() < 1e-9)
                    .map(|(o, _)| dot(*o, span))
                    .collect();
                let mine: Vec<usize> = (0..stations.len())
                    .filter(|&i| b0 - reach <= stations[i] && stations[i] <= b1 + reach)
                    .collect();
                let ats: Vec<f64> = mine.iter().map(|&i| stations[i]).collect();
                let sliced: Vec<bool> = ats
                    .iter()
                    .map(|at| faces.iter().any(|k| (at - k).abs() <= reach))
                    .collect();
                let made = cut::cuts(s, span, frame, &ats, &sliced, spacing)?;
                Ok(mine.into_iter().zip(made).collect())
            })
            .collect::<Result<_, cad_occt::OcctError>>()
            .map_err(|err| kernel_error(words::THE_PART_COULD_NOT_BE_CUT, err))?;
        let mut out: Vec<pe::StationCut> = stations
            .iter()
            .map(|&at| pe::StationCut {
                at,
                outlines: vec![],
            })
            .collect();
        for ((name, _), by_station) in shapes.iter().zip(cuts) {
            for (i, outlines) in by_station {
                out[i]
                    .outlines
                    .extend(outlines.into_iter().map(|o| pe::Outline {
                        body: name.clone(),
                        closed: o.closed,
                        points: o.points.iter().map(|p| p.map(round4)).collect(),
                    }));
            }
        }
        Ok(pe::SectionsResult {
            span,
            extent: [lo, hi],
            kinks: runs.iter().map(|r| r.0).collect(),
            simplified,
            stations: out,
        })
    };
    let result = match &pool {
        Some(pool) => pool.install(run),
        None => run(),
    }?;
    plain(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_spacing_cuts_either_side_of_each_kink() {
        let (s, merged) = default_stations(-450.0, 450.0, &[(110.0, 110.0)], 200);
        assert!(!merged);
        let gap = 900.0 * GAP;
        assert!(s.contains(&0.0) && s.contains(&(-450.0 + gap)) && s.contains(&(450.0 - gap)));
        assert!(s.contains(&(110.0 - gap)) && s.contains(&(110.0 + gap)));
        // the middle, the two ends, 19 steps (the middle one the middle) and the kink's two
        assert_eq!(s.len(), 1 + 2 + 18 + 2, "{s:?}");
        assert!(s.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn kinks_past_the_cap_are_cut_as_runs() {
        let kinks: Vec<(f64, f64)> = (0..300).map(|i| (i as f64, i as f64)).collect();
        let (s, merged) = default_stations(-10.0, 310.0, &kinks, 200);
        assert!(merged && s.len() <= 200, "{}", s.len());
    }

    #[test]
    fn a_frame_square_to_the_span() {
        for span in [[1.0, 0.0, 0.0], [0.0, 0.6, 0.8]] {
            let (e1, e2) = across(span);
            assert!(dot(e1, span).abs() < 1e-12 && dot(e2, span).abs() < 1e-12);
            assert!(dot(e1, e2).abs() < 1e-12 && (dot(e2, e2) - 1.0).abs() < 1e-12);
        }
    }
}
