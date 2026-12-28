//! A Precise section view's cut: the faces a plane makes
//! across each solid body it crosses, a part's at its bar or an assembly's
//! components' where they are, each its own piece in its body's name so the
//! view draws it in the body's material, picks it and measures it.
//!
//! Each solid is cut apart (OCCT's common of the solid and a face on the
//! plane wider than it): a compound of solids that overlap gives a common
//! that loses some of them. One that cannot be cut is named in the answer
//! and drawn as the view cuts it; it fails none of the others. Nothing is
//! kept: `shape.measure` and `shape.distance` cut again at the plane the app
//! sends, so they measure the faces it drew (a millisecond or two a solid).

use crate::doc::Doc;
use crate::part::Upto;
use crate::{Answer, Engine, fail, refuse};
use cad_core::ids::{ElementKind, ElementName, ObjectName};
use cad_occt::{Boolean, Cancel, Kind, OcctError, Shape};
use cad_protocol::envelope::{ErrorCode, RpcError};
use cad_protocol::evaluate as pe;
use cad_protocol::methods::shape as psh;
use cad_topo::NamedShape;
use cad_words::engine::section_faces as words;
use std::sync::Arc;

/// What the cut's faces' elements are minted from: no object's, so no
/// feature is said to have made them.
const ROOT: u64 = u64::MAX;

/// One solid's cut.
pub(crate) struct Cap {
    /// Its body: as the part's tree names it, or in an assembly
    /// `<component>/<body>`, the body as the component's mesh names it
    /// (`assembly::mesh_body`).
    pub body: ObjectName,
    pub shape: NamedShape,
}

/// The cut across them all.
pub(crate) struct Cut {
    pub caps: Vec<Cap>,
    /// The bodies the plane crosses that could not be cut, named as
    /// `Cap::body` is.
    pub failed: Vec<ObjectName>,
}

impl Cut {
    /// Element `index` of `kind` of the cut as its mesh numbers them, one cap
    /// after another: its cap's shape and its number there.
    pub(crate) fn locate(&self, kind: Kind, index: u32) -> Option<(&NamedShape, u32)> {
        let mut at = index;
        for c in &self.caps {
            let n = c.shape.elements(kind).len() as u32;
            if at >= 1 && at <= n {
                return Some((&c.shape, at));
            }
            at = at.checked_sub(n)?;
        }
        None
    }
}

/// A solid to cut: whose it is, its shape where it is (moved lazily, only
/// when the plane crosses its box).
struct Solid {
    body: ObjectName,
    shape: Shape,
    at: Option<cad_occt::Matrix>,
    bounds: crate::interference::Box3,
}

/// The plane's unit normal, or why it has none.
fn unit(at: &psh::CutPlane) -> Result<[f64; 3], RpcError> {
    let n = at.normal;
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if !(len > 1e-12 && len.is_finite()) || at.origin.iter().any(|x| !x.is_finite()) {
        return Err(refuse(words::A_SECTION_NEEDS_A_PLANE));
    }
    Ok([n[0] / len, n[1] / len, n[2] / len])
}

/// The solid bodies of `d` as they are: a part's at its bar, an assembly's
/// components' (those not left out) where they are.
fn solids(d: &Doc) -> Vec<Solid> {
    let mut out = vec![];
    if d.assembly.is_some() {
        let (placed, _) = crate::assembly::placed_parts(d);
        for p in &placed {
            for b in &p.part.bodies {
                if b.shape.topology.solids > 0 {
                    out.push(Solid {
                        // the component's, then its part's body as the
                        // component's mesh names it: one name in the cut
                        body: ObjectName(format!("{}/{}", p.name, crate::assembly::mesh_body(b))),
                        shape: b.shape.shape.clone(),
                        at: Some(p.at),
                        bounds: crate::interference::moved_box(
                            &cad_features::box_of_shape(&b.shape),
                            &p.at,
                        ),
                    });
                }
            }
        }
        return out;
    }
    let all = d.bodies(Upto::Bar);
    let names = crate::part::body_names(&d.model.doc, &all);
    for (b, name) in all.iter().zip(names) {
        if b.shape.topology.solids > 0 {
            out.push(Solid {
                body: name,
                shape: b.shape.shape.clone(),
                at: None,
                bounds: cad_features::box_of_shape(&b.shape),
            });
        }
    }
    out
}

/// How far each corner of `b` is along `n` from `o`: the least and the most.
fn span(b: &crate::interference::Box3, o: [f64; 3], n: [f64; 3]) -> (f64, f64, f64) {
    let (mut lo, mut hi, mut far) = (f64::INFINITY, f64::NEG_INFINITY, 0.0f64);
    for corner in 0..8 {
        let p: [f64; 3] =
            std::array::from_fn(|k| if corner >> k & 1 == 0 { b.0[k] } else { b.1[k] });
        let v = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
        let along = v[0] * n[0] + v[1] * n[1] + v[2] * n[2];
        lo = lo.min(along);
        hi = hi.max(along);
        far = far.max((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt());
    }
    (lo, hi, far)
}

/// One solid cut by the plane: its faces there, none where the plane only
/// touches it; `Err` where OCCT could not.
fn cap_of(
    s: &Solid,
    o: [f64; 3],
    n: [f64; 3],
    far: f64,
    cancel: &Cancel,
) -> Result<Option<Shape>, OcctError> {
    let shape = match s.at {
        Some(m) => cad_occt::solids::moved(&s.shape, m)?,
        None => s.shape.clone(),
    };
    let face = Shape::plane_face(o, n, 2.0 * far + 1.0)?;
    let made = cad_occt::boolean(Boolean::Common, &[&shape], &[&face], cancel)?.shape;
    Ok((made.count(Kind::Face) > 0).then_some(made))
}

/// The cut of `d` at `at`: each solid its box says the plane crosses, cut
/// apart on the pool.
pub(crate) fn cut(e: &Engine, d: &Doc, at: &psh::CutPlane) -> Result<Cut, RpcError> {
    let n = unit(at)?;
    let o = at.origin;
    let cancel = e.cancel.clone();
    let crossed: Vec<(Solid, f64)> = solids(d)
        .into_iter()
        .filter_map(|s| {
            let (lo, hi, far) = span(&s.bounds, o, n);
            // a box's corners both sides: a tolerance's worth past the plane
            let tol = 1e-9 * far.max(1.0);
            (lo < -tol && hi > tol).then_some((s, far))
        })
        .collect();
    let go = || {
        use rayon::prelude::*;
        crossed
            .par_iter()
            .map(|(s, far)| cap_of(s, o, n, *far, &cancel))
            .collect::<Vec<_>>()
    };
    let made = match &e.pool {
        Some(pool) => pool.install(go),
        None => go(),
    };
    if cancel.is_cancelled() {
        return Err(fail(ErrorCode::Stopped, cad_words::engine::lib::STOPPED));
    }
    let mut out = Cut {
        caps: vec![],
        failed: vec![],
    };
    for ((s, _), m) in crossed.into_iter().zip(made) {
        match m.map(|m| m.map(|shape| NamedShape::roots(ROOT, shape))) {
            Ok(None) => {}
            Ok(Some(Ok(shape))) => out.caps.push(Cap {
                body: s.body,
                shape,
            }),
            Ok(Some(Err(_))) | Err(_) => out.failed.push(s.body),
        }
    }
    Ok(out)
}

/// Turns every triangle of `m` to face `n`, its normals `n`: a cap is flat,
/// and is seen from the side cut away.
fn turned_to(m: &mut cad_features::BodyMesh, n: [f64; 3]) {
    let n32 = [n[0] as f32, n[1] as f32, n[2] as f32];
    for (tri, normals) in m
        .positions
        .chunks_exact_mut(9)
        .zip(m.normals.chunks_exact_mut(9))
    {
        let p = |i: usize| [tri[3 * i], tri[3 * i + 1], tri[3 * i + 2]];
        let (a, b, c) = (p(0), p(1), p(2));
        let (u, v) = (
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
        );
        let cross = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        if cross[0] * n32[0] + cross[1] * n32[1] + cross[2] * n32[2] < 0.0 {
            for k in 0..3 {
                tri.swap(3 + k, 6 + k);
            }
        }
        for corner in normals.chunks_exact_mut(3) {
            corner.copy_from_slice(&n32);
        }
    }
}

/// `part.section_faces`: the cut, meshed, each solid's faces in its body's
/// name.
pub fn faces(e: &mut Engine, p: pe::SectionFacesParams) -> Answer {
    if p.linear_deflection <= 0.0 || !p.linear_deflection.is_finite() {
        return Err(refuse(
            cad_words::engine::shapes::A_MESH_NEEDS_A_DEFLECTION_OVER,
        ));
    }
    let n = unit(&p.at)?;
    let d = e.doc(p.doc)?;
    let cut = cut(e, d, &p.at)?;
    let cancel = e.cancel.clone();
    let shapes: Vec<&NamedShape> = cut.caps.iter().map(|c| &c.shape).collect();
    let fineness = crate::shapes::fineness_of(p.linear_deflection, None);
    let mut meshes = vec![];
    for m in cad_features::mesh_bodies(&shapes, fineness, &cancel) {
        let mut m = m.map_err(|err| match err {
            OcctError::Cancelled => fail(ErrorCode::Stopped, cad_words::engine::lib::STOPPED),
            OcctError::Failed(raw) => RpcError {
                data: Some(serde_json::json!({ "raw": raw })),
                ..RpcError::new(ErrorCode::KernelError, words::THE_CUT_COULD_NOT_BE_MESHED)
            },
        })?;
        turned_to(&mut m, n);
        meshes.push(crate::shared_mesh::SharedMesh::of(m));
    }
    let whole: Vec<crate::shapes::WholeMesh<'_>> = cut
        .caps
        .iter()
        .zip(&meshes)
        .map(|(c, m)| crate::shapes::WholeMesh {
            body: Some(c.body.clone()),
            mesh: m,
            opens: vec![],
        })
        .collect();
    let (mut mesh, attachments) = crate::shapes::whole_answer(d, &whole);
    mesh.bodies = whole.iter().map(|w| w.elements()).collect();
    let result = pe::SectionFacesResult {
        mesh,
        failed: cut.failed,
    };
    Ok((serde_json::json!(result), attachments))
}

/// An element of the cut at `at`, as `shape.measure` and `shape.distance`
/// read it: its cap and its number there.
pub(crate) fn element(
    e: &Engine,
    d: &Doc,
    at: Option<&psh::CutPlane>,
    el: &ElementName,
) -> Result<(Arc<NamedShape>, Kind, u32), RpcError> {
    let at = at.ok_or_else(|| refuse(words::A_SECTION_NEEDS_A_PLANE))?;
    let (kind, index) = el
        .parse()
        .ok_or_else(|| refuse(words::THAT_IS_NOT_ON_THE_CUT))?;
    let kind = match kind {
        ElementKind::Face => Kind::Face,
        ElementKind::Edge => Kind::Edge,
        ElementKind::Vertex => Kind::Vertex,
    };
    let cut = cut(e, d, at)?;
    let (shape, local) = cut
        .locate(kind, index)
        .ok_or_else(|| refuse(words::THAT_IS_NOT_ON_THE_CUT))?;
    Ok((Arc::new(shape.clone()), kind, local))
}

/// Whether `object` names the cut's faces.
pub(crate) fn is_cut(object: &ObjectName) -> bool {
    object.as_str() == pe::SECTION_OBJECT
}
