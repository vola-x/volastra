//! Which of a part's bodies, or of an assembly's components, overlap, touch or
//! come near (Interference Analysis, `part.interferences`):
//! nothing built, no step, nothing changed.
//!
//! In an assembly the two sides are components at its top level, every one that
//! is not left out of the configuration showing, hidden or not: a sub-assembly
//! is one, whole, and nothing inside a component is compared with the rest of
//! it. Each body of one is compared with each of another, so two components can
//! come in several answers.
//!
//! Bodies whose boxes do not meet are not compared, nor are two whose meshes
//! say they are apart (`near.rs`: a hull's box holds the whole ship). The
//! rest are compared by what they share, OCCT's common of them, which is sure of one
//! body inside another as a distance is not; how far apart the rest are is
//! measured only where it is asked for. The pairs go on the pool, some at a
//! time, until a second is up: a request never holds the part for long,
//! and the next goes on from where it stopped.

use crate::doc::Doc;
use crate::near::{self, Says};
use crate::part::Upto;
use crate::{Answer, Engine, fail, plain, refuse};
use cad_core::ids::ObjectName;
use cad_features::box_of_shape;
use cad_occt::{Boolean, Cancel, Matrix, OcctError, Shape};
use cad_protocol::envelope::ErrorCode;
use cad_protocol::envelope::RpcError;
use cad_protocol::evaluate as pe;
use cad_topo::NamedShape;
use cad_words::engine::interference as words;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// No more pairs are begun once a request has run this long.
const ROUND: Duration = Duration::from_secs(1);
/// How many pairs' meshes are looked at together, at first and at most.
const LOOK: usize = 256;
const LOOK_MOST: usize = 16_384;
/// A pair that takes longer is given up, and said so.
const PAIR: Duration = Duration::from_secs(15);
/// What is shared and no thicker than this, mm, is two faces that touch, not
/// an overlap.
const THIN: f64 = 1e-5;

pub(crate) type Box3 = ([f64; 3], [f64; 3]);

fn meet(a: &Box3, b: &Box3, near: f64) -> bool {
    (0..3).all(|k| a.0[k] - near <= b.1[k] && b.0[k] - near <= a.1[k])
}

/// The box round `b` once moved by `m`: of its eight corners, so as big or
/// bigger than the moved shape's own.
pub(crate) fn moved_box(b: &Box3, m: &Matrix) -> Box3 {
    let mut out = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for corner in 0..8 {
        let p: [f64; 3] =
            std::array::from_fn(|k| if corner >> k & 1 == 0 { b.0[k] } else { b.1[k] });
        for k in 0..3 {
            let x = m[4 * k] * p[0] + m[4 * k + 1] * p[1] + m[4 * k + 2] * p[2] + m[4 * k + 3];
            out.0[k] = out.0[k].min(x);
            out.1[k] = out.1[k].max(x);
        }
    }
    out
}

/// A solid body as it is compared: whose it is, and where an assembly has it.
struct Solid {
    /// The side it is of: an index into [`Sides::names`].
    of: usize,
    /// In an assembly, what its component calls it.
    called: Option<String>,
    shape: NamedShape,
    /// Where its component is; none, where the shape itself is.
    at: Option<Matrix>,
    bounds: Box3,
}

impl Solid {
    /// Its shape where it is.
    fn placed(&self) -> Result<Shape, OcctError> {
        match self.at {
            Some(m) => cad_occt::solids::moved(&self.shape.shape, m),
            None => Ok(self.shape.shape.clone()),
        }
    }
}

/// What is compared: a part's bodies, or an assembly's components.
struct Sides {
    names: Vec<ObjectName>,
    solids: Vec<Solid>,
    /// Whose each surface body is.
    surfaces: Vec<usize>,
    /// The components whose part is missing, as the tree names them.
    missing: Vec<String>,
}

impl Sides {
    /// How many sides have no solid, and so are not compared.
    fn surfaces_alone(&self) -> usize {
        let mut solid = vec![false; self.names.len()];
        for s in &self.solids {
            solid[s.of] = true;
        }
        solid.iter().filter(|s| !**s).count()
    }

    /// Which of them `name` is.
    fn named(&self, name: &ObjectName) -> Result<usize, RpcError> {
        let found = self.names.iter().position(|n| n == name);
        found.ok_or_else(|| refuse(words::name_is_not_here_to_compare(name)))
    }

    /// Pairs of solids of two sides whose boxes meet, each side among `among`
    /// and, with `one`, that one of them.
    fn pairs(&self, among: &[usize], one: Option<usize>, near: f64) -> Vec<(usize, usize)> {
        let mut asked = vec![false; self.names.len()];
        for i in among {
            asked[*i] = true;
        }
        // along x: a solid is tried against those its box reaches in x alone
        let mut order: Vec<usize> = (0..self.solids.len())
            .filter(|i| one.is_some() || asked[self.solids[*i].of])
            .collect();
        order.sort_by(|a, b| self.solids[*a].bounds.0[0].total_cmp(&self.solids[*b].bounds.0[0]));
        let mut open: Vec<usize> = vec![];
        let mut out = vec![];
        for i in order {
            let x = &self.solids[i];
            open.retain(|j| self.solids[*j].bounds.1[0] + near >= x.bounds.0[0]);
            for &j in &open {
                let y = &self.solids[j];
                if x.of != y.of
                    && one.is_none_or(|o| x.of == o || y.of == o)
                    && meet(&x.bounds, &y.bounds, near)
                {
                    out.push((i.min(j), i.max(j)));
                }
            }
            open.push(i);
        }
        out.sort_unstable();
        out
    }
}

/// A part's bodies at its bar.
fn of_part(d: &Doc) -> Sides {
    let all = d.bodies(Upto::Bar);
    let names = crate::part::body_names(&d.model.doc, &all);
    let mut out = Sides {
        names,
        solids: vec![],
        surfaces: vec![],
        missing: vec![],
    };
    for (of, b) in all.iter().enumerate() {
        if b.shape.topology.solids > 0 {
            out.solids.push(Solid {
                of,
                called: None,
                shape: b.shape.clone(),
                at: None,
                bounds: box_of_shape(&b.shape),
            });
        } else {
            out.surfaces.push(of);
        }
    }
    out
}

/// An assembly's components, hidden ones too, those left out not.
fn of_assembly(d: &Doc) -> Sides {
    let (placed, missing) = crate::assembly::placed_parts(d);
    let mut out = Sides {
        names: placed.iter().map(|p| p.name.clone()).collect(),
        solids: vec![],
        surfaces: vec![],
        missing,
    };
    for (of, p) in placed.iter().enumerate() {
        for (b, called) in p
            .part
            .bodies
            .iter()
            .zip(crate::assembly::body_names(&p.part))
        {
            if b.shape.topology.solids > 0 {
                out.solids.push(Solid {
                    of,
                    called: Some(called),
                    shape: b.shape.clone(),
                    at: Some(p.at),
                    bounds: moved_box(&box_of_shape(&b.shape), &p.at),
                });
            } else {
                out.surfaces.push(of);
            }
        }
    }
    out
}

fn sides(d: &Doc) -> Sides {
    match d.assembly.is_some() {
        true => of_assembly(d),
        false => of_part(d),
    }
}

/// What two bodies are to one another, where it is worth saying.
enum Found {
    Overlap(pe::Overlap),
    Apart(f64, [[f64; 3]; 2]),
}

fn slow() -> cad_words::Text {
    words::not_compared_it_took_more_than(PAIR.as_secs())
}

/// What two bodies share, where it is more than two faces touching, and how
/// much; `Err` why they could not be compared.
fn shared(
    a: &Shape,
    b: &Shape,
    stop: &Cancel,
) -> Result<Option<(Shape, pe::Overlap)>, cad_words::Text> {
    let shared = match cad_occt::boolean(Boolean::Common, &[a], &[b], stop) {
        Ok(made) => made.shape,
        Err(OcctError::Cancelled) => return Err(slow()),
        // OCCT's answer lost part of one of them
        Err(e) if cad_occt::unsound(&e) => {
            return Err(words::NOT_COMPARED_WHAT_THEY_SHARE_COULD.into());
        }
        Err(e) => return Err(words::not_compared_e(&e)),
    };
    let volume = shared.volume().unwrap_or(0.0).abs();
    if volume > 0.0
        && let Ok(m) = shared.mass_properties()
        && m.area > 0.0
        && 2.0 * volume / m.area > THIN
    {
        // the tight box: a trimmed freeform face's other one holds the whole of
        // what it was trimmed from
        let (low, high) = cad_occt::fills::shape_box(&shared, true)
            .ok()
            .flatten()
            .unwrap_or((m.centre, m.centre));
        return Ok(Some((shared, pe::Overlap { volume, low, high })));
    }
    Ok(None)
}

/// Two bodies compared; `Err` why they could not be.
fn compare(
    a: &Solid,
    b: &Solid,
    near: Option<f64>,
    stop: &Cancel,
) -> Result<Option<Found>, cad_words::Text> {
    let placed = |s: &Solid| s.placed().map_err(|e| words::not_compared_e(&e));
    let (a, b) = (placed(a)?, placed(b)?);
    if let Some((_, o)) = shared(&a, &b, stop)? {
        return Ok(Some(Found::Overlap(o)));
    }
    let Some(near) = near else {
        return Ok(None);
    };
    // a distance asks nothing on its way, so it is left running where the
    // request is stopped
    let (x, y) = (a.clone(), b.clone());
    match cad_features::apart(stop, "OCCT's nearest points", move || x.nearest_points(&y)) {
        None => Err(slow()),
        Some(Err(e)) => Err(words::not_compared_e(&e)),
        Some(Ok((d, p, q))) => {
            let d = if d < THIN { 0.0 } else { d };
            Ok((d <= near).then_some(Found::Apart(d, [p, q])))
        }
    }
}

/// `work` with a token of its own, cancelled as soon as `cancel` is, and after
/// [`PAIR`]: one slow pair stops no other.
fn in_time<T>(cancel: &Cancel, work: impl FnOnce(&Cancel) -> T) -> T {
    let stop = Cancel::new();
    let done = AtomicBool::new(false);
    std::thread::scope(|s| {
        let watch = s.spawn(|| {
            let began = Instant::now();
            while !done.load(Ordering::Acquire) {
                if cancel.is_cancelled() || began.elapsed() >= PAIR {
                    stop.cancel();
                    return;
                }
                std::thread::park_timeout(Duration::from_millis(20));
            }
        });
        let out = work(&stop);
        done.store(true, Ordering::Release);
        watch.thread().unpark();
        out
    })
}

/// `part.interferences`.
pub fn interferences(e: &mut Engine, p: pe::InterferencesParams) -> Answer {
    let cancel = e.cancel.clone();
    let pool = e.pool.clone();
    // a run's first request: what the last one meshed is let go of
    let mut skins = match p.from {
        0 => near::Skins::default(),
        _ => std::mem::take(&mut e.skins),
    };
    let d = e.doc(p.doc)?;
    if p.near.is_some_and(|n| !n.is_finite() || n < 0.0) {
        return Err(refuse(words::HOW_NEAR_IS_A_LENGTH));
    }
    let all = sides(d);
    let mut asked: Vec<usize> = vec![];
    for n in &p.bodies {
        let i = if d.assembly.is_some() {
            all.named(n)?
        } else {
            // a body by any name the part knows it by
            let bodies = d.bodies(Upto::Bar);
            let id = crate::features::body_named(d, &bodies, n)?;
            match bodies.iter().position(|b| b.id == id) {
                Some(i) => i,
                None => continue,
            }
        };
        if !asked.contains(&i) {
            asked.push(i);
        }
    }
    let one = if asked.len() == 1 { asked.pop() } else { None };
    let among: Vec<usize> = match asked.is_empty() {
        true => (0..all.names.len()).collect(),
        false => asked,
    };
    let surfaces: Vec<ObjectName> = all
        .surfaces
        .iter()
        .filter(|i| one.map_or_else(|| among.contains(i), |o| o == **i))
        .map(|i| all.names[*i].clone())
        .collect();
    let pairs = all.pairs(&among, one, p.near.unwrap_or(0.0) + THIN);
    let total = pairs.len();
    let began = Instant::now();
    let mut at = (p.from as usize).min(total);
    let mut out = vec![];
    let at_once = rayon::current_num_threads().max(1);
    let near = p.near.unwrap_or(0.0) + THIN;
    let mut look = LOOK;
    'round: while at < total && (at == p.from as usize || began.elapsed() < ROUND) {
        use rayon::prelude::*;
        // what the meshes say of the next pairs, then those they cannot tell
        // apart compared, some at a time
        let looked = Instant::now();
        let some = &pairs[at..(at + look).min(total)];
        let mut go = || {
            let shapes: Vec<&NamedShape> = some
                .iter()
                .flat_map(|&(i, j)| [&all.solids[i].shape, &all.solids[j].shape])
                .collect();
            skins.mesh(&shapes, &cancel);
            some.par_iter()
                .enumerate()
                .filter(|(_, (i, j))| {
                    let (a, b) = (&all.solids[*i], &all.solids[*j]);
                    let (Some(x), Some(y)) = (skins.get(&a.shape), skins.get(&b.shape)) else {
                        return true;
                    };
                    near::says((&x, a.at.as_ref()), (&y, b.at.as_ref()), near) == Says::Perhaps
                })
                .map(|(k, _)| k)
                .collect::<Vec<usize>>()
        };
        let perhaps = match &pool {
            Some(pool) => pool.install(&mut go),
            None => go(),
        };
        let quick = looked.elapsed() < ROUND / 8;
        for (n, these) in perhaps.chunks(at_once).enumerate() {
            if began.elapsed() >= ROUND && (n > 0 || at > p.from as usize) {
                at += these[0];
                break 'round;
            }
            let go = || {
                these
                    .par_iter()
                    .map(|&k| {
                        let (i, j) = some[k];
                        let (a, b) = (&all.solids[i], &all.solids[j]);
                        let f = in_time(&cancel, |stop| compare(a, b, p.near, stop));
                        (i, j, f)
                    })
                    .collect::<Vec<_>>()
            };
            let found = match &pool {
                Some(pool) => pool.install(go),
                None => go(),
            };
            if cancel.is_cancelled() {
                return Err(fail(ErrorCode::Stopped, cad_words::engine::lib::STOPPED));
            }
            for (i, j, f) in found {
                let (x, y) = (&all.solids[i], &all.solids[j]);
                let mut c = pe::Interference {
                    a: all.names[x.of].clone(),
                    b: all.names[y.of].clone(),
                    bodies: x.called.clone().zip(y.called.clone()).map(Into::into),
                    overlap: None,
                    distance: None,
                    points: None,
                    problem: None,
                };
                match f {
                    Ok(None) => continue,
                    Ok(Some(Found::Overlap(o))) => c.overlap = Some(o),
                    Ok(Some(Found::Apart(d, points))) => {
                        c.distance = Some(d);
                        c.points = Some(points);
                    }
                    Err(why) => c.problem = Some(why),
                }
                out.push(c);
            }
        }
        if cancel.is_cancelled() {
            return Err(fail(ErrorCode::Stopped, cad_words::engine::lib::STOPPED));
        }
        at += some.len();
        look = match quick {
            true => (look * 2).min(LOOK_MOST),
            false => (look / 2).max(LOOK),
        };
    }
    if at < total {
        e.skins = skins;
    }
    plain(pe::InterferencesResult {
        interferences: out,
        pairs: total as u32,
        next: (at < total).then_some(at as u32),
        surfaces,
        compared: (all.names.len() - all.surfaces_alone()) as u32,
        missing: all.missing,
    })
}

/// `part.interference_mesh`: what two bodies, or two components, share, to
/// show. Worked out again: the run that found it keeps no shapes.
pub fn mesh(e: &mut Engine, p: pe::InterferenceMeshParams) -> Answer {
    if p.linear_deflection <= 0.0 || !p.linear_deflection.is_finite() {
        return Err(refuse(words::A_MESH_NEEDS_A_DEFLECTION_OVER));
    }
    let cancel = e.cancel.clone();
    let pool = e.pool.clone();
    let d = e.doc(p.doc)?;
    let all = sides(d);
    let (a, b) = (all.named(&p.a)?, all.named(&p.b)?);
    let pairs = all.pairs(&[a, b], None, THIN);
    let go = || {
        use rayon::prelude::*;
        pairs
            .par_iter()
            .map(|&(i, j)| {
                in_time(&cancel, |stop| {
                    let placed = |k: usize| all.solids[k].placed().map_err(|e| e.text());
                    shared(&placed(i)?, &placed(j)?, stop)
                })
            })
            .collect::<Vec<_>>()
    };
    let found = match &pool {
        Some(pool) => pool.install(go),
        None => go(),
    };
    if cancel.is_cancelled() {
        return Err(fail(ErrorCode::Stopped, cad_words::engine::lib::STOPPED));
    }
    let shapes: Vec<Shape> = found
        .into_iter()
        .filter_map(|f| f.ok().flatten())
        .map(|(shape, _)| shape)
        .collect();
    let whole = Shape::compound(&shapes).map_err(|e| refuse(e.text()))?;
    // an overlap is often small: as fine as its own size asks
    let deflection = whole
        .bound_box()
        .map(|(lo, hi)| (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt())
        .ok()
        .filter(|size| *size > 0.0)
        .map_or(p.linear_deflection, |size| {
            p.linear_deflection.min(size / 200.0)
        });
    let m = cad_features::mesh_shape_for_drawing(&whole, deflection, &cancel)
        .map_err(|e| refuse(words::what_they_share_could_not_be(&e)))?;
    let (result, attachments) = crate::shapes::whole_answer(
        d,
        &[crate::shapes::WholeMesh {
            body: None,
            mesh: &crate::shared_mesh::SharedMesh::of(m),
            opens: vec![],
        }],
    );
    Ok((serde_json::json!(result), attachments))
}
