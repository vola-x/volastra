//! `part.geometry`: the part at the rollback bar as numbers, for the geometry
//! tests (`tests/geometry/README.md`). Each body measured as it
//! is, and its mesh by the keys the app's own `shape.tessellate` uses, so a
//! mesh kept past its shape's change shows here as a mesh that is not its
//! shape's. An assembly's bodies are measured where its
//! components put them, their meshes the view's, in their parts' frames.

use crate::part::Upto;
use crate::shapes::MeshKey;
use crate::{Answer, Engine, not_built, plain};
use cad_core::assembly::{Assembly, Definition, MateRef, MateStatus};
use cad_core::document::{BodyKind, ObjectStatus};
use cad_features::{BodyMesh, Feature};
use cad_protocol::RpcError;
use cad_protocol::envelope::ErrorCode;
use cad_protocol::geometry::{
    AxisGeometry, BodyGeometry, ComponentGeometry, CurveGeometry, FeatureGeometry,
    FlatBendGeometry, FlatGeometry, GeometryParams, MESH_DEFLECTION, MateGeometry, MeshGeometry,
    PartGeometry, PlaneGeometry, PointGeometry, SketchGeometry,
};
use cad_topo::NamedShape;
use cad_words::engine::geometry as words;
use std::collections::{BTreeMap, HashMap};

/// OCCT's surface types (`FaceInfo::surface`), as a person says them.
fn surface_word(code: u8) -> &'static str {
    match code {
        0 => "plane",
        1 => "cylinder",
        2 => "cone",
        3 => "sphere",
        4 => "torus",
        5 => "bezier",
        6 => "bspline",
        7 => "revolution",
        8 => "extrusion",
        9 => "offset",
        _ => "other",
    }
}

fn failed(what: &str, raw: impl ToString) -> RpcError {
    RpcError {
        data: Some(serde_json::json!({ "raw": raw.to_string() })),
        ..RpcError::new(
            ErrorCode::KernelError,
            words::the_part_could_not_be_what(what),
        )
    }
}

/// What a mesh encloses and how it closes: its triangles are every corner on
/// its own, so corners are the same corner by their bits, as the faces either
/// side of an edge take them from the edge's one polyline. Next to nothing is
/// nothing: a body turned about an axis has a corner at 1e-15 on one face and
/// at 0 on the other, the same corner, which by bits alone reads as a crack
/// in a plain revolve.
fn measure_mesh(m: &BodyMesh) -> MeshGeometry {
    let at = |k: usize| -> [f64; 3] {
        [
            f64::from(m.positions[3 * k]),
            f64::from(m.positions[3 * k + 1]),
            f64::from(m.positions[3 * k + 2]),
        ]
    };
    let bit = |v: f32| -> u32 { if v.abs() < 1e-6 { 0 } else { v.to_bits() } };
    let bits = |k: usize| -> [u32; 3] {
        [
            bit(m.positions[3 * k]),
            bit(m.positions[3 * k + 1]),
            bit(m.positions[3 * k + 2]),
        ]
    };
    let (mut area, mut volume) = (0.0, 0.0);
    // each side once, the lower corner first: how many triangles it has
    let mut sides: HashMap<([u32; 3], [u32; 3]), u32> = HashMap::new();
    for t in 0..m.triangles() {
        let (a, b, c) = (at(3 * t), at(3 * t + 1), at(3 * t + 2));
        let (u, v) = (sub(b, a), sub(c, a));
        let n = cross(u, v);
        area += 0.5 * dot(n, n).sqrt();
        volume += dot(a, cross(b, c)) / 6.0;
        let corners = [bits(3 * t), bits(3 * t + 1), bits(3 * t + 2)];
        for i in 0..3 {
            let (p, q) = (corners[i], corners[(i + 1) % 3]);
            if p != q {
                *sides
                    .entry(if p < q { (p, q) } else { (q, p) })
                    .or_default() += 1;
            }
        }
    }
    MeshGeometry {
        area,
        volume,
        open_edges: sides.values().filter(|n| **n == 1).count() as u32,
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn measure_body(
    name: String,
    kind: BodyKind,
    shape: &NamedShape,
    mesh: &BodyMesh,
) -> Result<BodyGeometry, RpcError> {
    let weighed = shape.shape.weigh().map_err(|e| failed("weighed", e))?;
    // its exact box: `weigh` gives what it is, `mass_properties` where
    let exact = shape
        .shape
        .mass_properties()
        .map_err(|e| failed("measured", e))?;
    let t = &shape.topology;
    let mut surfaces = BTreeMap::new();
    for f in &t.faces {
        *surfaces
            .entry(surface_word(f.surface).to_owned())
            .or_default() += 1;
    }
    let i = weighed.inertia;
    Ok(BodyGeometry {
        name,
        solid: kind == BodyKind::Solid,
        valid: shape.shape.is_valid().unwrap_or(false),
        shells: t.shells,
        faces: t.faces.len() as u32,
        edges: t.edges.len() as u32,
        vertices: t.vertices.len() as u32,
        surfaces,
        volume: if kind == BodyKind::Solid {
            weighed.volume
        } else {
            0.0
        },
        area: weighed.area,
        centre: weighed.centre,
        inertia: [[i[0], i[1], i[2]], [i[3], i[4], i[5]], [i[6], i[7], i[8]]],
        bbox: [exact.low, exact.high],
        mesh: measure_mesh(mesh),
    })
}

/// A row's state in one word. A failure's sentence is the app's to reword.
fn state_of(status: &ObjectStatus, built: bool) -> &'static str {
    match status {
        ObjectStatus::Error { .. } => "failed",
        ObjectStatus::Suppressed { .. } => "suppressed",
        _ if !built => "rolled_back",
        _ => "ok",
    }
}

/// A sheet body's flat before it is measured: its mesh comes from the store too.
struct FlatRow {
    name: String,
    thickness: f64,
    /// The key its mesh is known by, and the flat solid; none where it does not lie flat.
    shape: Option<(MeshKey, NamedShape)>,
    bends: Vec<FlatBendGeometry>,
}

/// What a mate's side takes, as a person says it.
fn side_of(a: &Assembly, r: &MateRef) -> String {
    let whose = a
        .component(&r.component)
        .map_or_else(|| r.component.to_string(), |c| c.display_name());
    let what = r.datum.map_or_else(
        || r.element.as_str().to_owned(),
        |d| d.kept_name().to_owned(),
    );
    format!("{whose} › {what}")
}

/// An assembly as numbers: its components and mates as they stand, and every
/// body shown where its component puts it.
fn assembly_geometry(e: &mut Engine, p: &GeometryParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc(p.doc)?;
    let a = crate::assembly::view(d);
    let (placed, _) = crate::assembly::placed_parts(d);
    let components = a
        .components
        .iter()
        .map(|c| {
            let m = crate::assembly::matrix_of(&c.placement);
            ComponentGeometry {
                name: c.display_name(),
                fixed: c.fixed,
                visible: c.visible,
                missing: c.part.missing,
                dof: c.dof,
                over: c.over,
                at: [
                    [m[0], m[1], m[2], m[3]],
                    [m[4], m[5], m[6], m[7]],
                    [m[8], m[9], m[10], m[11]],
                ],
                hidden: c
                    .hidden
                    .iter()
                    .map(|h| {
                        h.path
                            .iter()
                            .chain(h.body.iter())
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join(" › ")
                    })
                    .collect(),
                left_out: c.left_out,
                configuration: a
                    .parts
                    .get(&c.part.key())
                    .and_then(|l| l.configuration_name())
                    .map(str::to_owned),
            }
        })
        .collect();
    let mates = a
        .mates
        .iter()
        .map(|m| MateGeometry {
            name: m.label.clone(),
            kind: m.kind.display_name().into(),
            first: side_of(&a, &m.first),
            second: side_of(&a, &m.second),
            align: m.align.display_name().into(),
            value: m.value,
            flip: m.flip,
            suppressed: m.suppressed,
            state: match m.status {
                MateStatus::Ok => "ok",
                MateStatus::Redundant => "redundant",
                MateStatus::Conflicting => "conflicting",
                MateStatus::Broken { .. } => "broken",
            }
            .into(),
        })
        .collect();
    let definition = match &a.definition {
        Definition::Empty => "empty".to_owned(),
        Definition::Fully => "fully".to_owned(),
        Definition::Under { dof } => format!("under {dof}"),
        Definition::Over { .. } => "over".to_owned(),
        Definition::Failed { .. } => "failed".to_owned(),
    };
    let d = e.doc(p.doc)?;
    let mut keyed: Vec<(String, BodyKind, NamedShape)> = vec![];
    let mut own: Vec<(MeshKey, NamedShape)> = vec![];
    for c in &placed {
        for (b, name) in c
            .part
            .bodies
            .iter()
            .zip(crate::assembly::body_names(&c.part))
        {
            let kind = if b.kind == "solid" {
                BodyKind::Solid
            } else {
                BodyKind::Surface
            };
            let here =
                cad_topo::moved(0, "", &b.shape, c.at, false).map_err(|e| failed("placed", e))?;
            let key = crate::shapes::published_key(e, d, b, MESH_DEFLECTION);
            own.push((key, b.shape.clone()));
            keyed.push((format!("{} › {name}", c.label), kind, here));
        }
    }
    let meshes = crate::shapes::meshes_for(
        e,
        own.iter().map(|(k, s)| (k.clone(), s)),
        MESH_DEFLECTION,
        &cancel,
    )?;
    let mut bodies = Vec::with_capacity(keyed.len());
    for ((name, kind, shape), mesh) in keyed.into_iter().zip(meshes) {
        bodies.push(measure_body(name, kind, &shape, &mesh.apart())?);
    }
    plain(PartGeometry {
        bodies,
        components,
        mates,
        definition: Some(definition),
        ..PartGeometry::default()
    })
}

pub fn part_geometry(e: &mut Engine, p: GeometryParams) -> Answer {
    if e.doc(p.doc)?.assembly.is_some() {
        return assembly_geometry(e, &p);
    }
    let cancel = e.cancel.clone();
    crate::sheets::flats_ready(e, p.doc)?;
    // the bodies owned, the meshes coming from the store this `e` holds
    let (keyed, flat_rows, mut answer) = {
        let d = e.doc(p.doc)?;
        let state = crate::tree::tree(d);
        let Some(part) = &state.part else {
            return Err(not_built(words::THE_GEOMETRY_OF_A_DOCUMENT_WITH));
        };
        let at_bar = d.bodies(Upto::Bar);
        let keyed: Vec<(String, BodyKind, MeshKey, NamedShape)> = at_bar
            .iter()
            .zip(&part.bodies)
            .map(|(b, row)| {
                (
                    row.label.clone(),
                    row.kind,
                    crate::shapes::body_key(e, d, b, MESH_DEFLECTION),
                    b.shape.clone(),
                )
            })
            .collect();
        let flat_rows: Vec<FlatRow> = at_bar
            .iter()
            .zip(&part.bodies)
            .filter(|(b, _)| b.sheet.is_some())
            .map(|(b, row)| {
                let kept = crate::sheets::flat_of(e, d, b);
                let shift = kept.map_or([0.0; 3], |k| k.shift);
                let flat = kept.and_then(|kept| kept.result.as_ref().as_ref().ok());
                FlatRow {
                    name: row.label.clone(),
                    thickness: b.sheet.as_ref().map_or(0.0, |s| s.thickness),
                    // as `shapes::pieces` keys it, so this is the mesh the view draws
                    shape: flat.map(|f| {
                        (
                            crate::shapes::body_key(e, d, b, MESH_DEFLECTION)
                                .flat(crate::sheets::flat_mesh_key(d, b, shift)),
                            f.shape.clone(),
                        )
                    }),
                    bends: flat.map_or(vec![], |f| {
                        f.bends
                            .iter()
                            .map(|l| FlatBendGeometry {
                                from: l.from,
                                to: l.to,
                                up: l.up,
                                angle: l.angle,
                                radius: l.radius,
                                allowance: l.allowance,
                                deduction: l.deduction,
                                k: l.k,
                            })
                            .collect()
                    }),
                }
            })
            .collect();
        let built = d.model.doc.built();
        let features = part
            .features
            .iter()
            .map(|row| {
                let is_built = d
                    .model
                    .doc
                    .by_name(row.name.as_str())
                    .is_some_and(|o| built.contains(&o.id));
                FeatureGeometry {
                    name: row.label.clone(),
                    state: state_of(&row.status, is_built).into(),
                }
            })
            .collect();
        let planes = part
            .planes
            .iter()
            .filter(|x| x.standard.is_none())
            .map(|x| PlaneGeometry {
                name: x.kept_label.clone(),
                frame: x.frame,
            })
            .collect();
        let axes = part
            .axes
            .iter()
            .filter(|x| !x.standard)
            .map(|x| AxisGeometry {
                name: x.kept_label.clone(),
                origin: x.origin,
                direction: x.direction,
            })
            .collect();
        let points = part
            .points
            .iter()
            .filter(|x| !x.standard)
            .map(|x| PointGeometry {
                name: x.kept_label.clone(),
                at: x.at,
            })
            .collect();
        let mut curves = vec![];
        for row in &part.curves {
            let Some(o) = d.model.doc.by_name(row.name.as_str()) else {
                continue;
            };
            let Some(shape) = crate::surfaces::curve_shape(d, o.id) else {
                continue;
            };
            let exact = shape
                .shape
                .mass_properties()
                .map_err(|e| failed("measured", e))?;
            curves.push(CurveGeometry {
                name: row.label.clone(),
                edges: shape.topology.edges.len() as u32,
                length: shape.topology.edges.iter().map(|x| x.length).sum(),
                bbox: [exact.low, exact.high],
            });
        }
        let mut sketches = vec![];
        let mut folds = crate::sketch_model::Throughs::default();
        for id in d.model.doc.order() {
            let Some(o) = d.model.doc.get(*id) else {
                continue;
            };
            if !matches!(o.data, Feature::Sketch(_)) {
                continue;
            }
            let Some((s, plane)) = crate::sketch_model::read_with(d, *id, &mut folds) else {
                continue;
            };
            sketches.push(SketchGeometry {
                name: o.label.clone(),
                placement: crate::sketches::placement(&plane),
                status: s.solve.status,
                dof: s.solve.dof,
                curves: s.geometry,
                external: s.external,
                space: s.space,
            });
        }
        (
            keyed,
            flat_rows,
            PartGeometry {
                bodies: vec![],
                features,
                planes,
                axes,
                points,
                curves,
                sketches,
                ..PartGeometry::default()
            },
        )
    };
    let meshes = crate::shapes::meshes_for(
        e,
        keyed.iter().map(|(_, _, k, s)| (k.clone(), s)),
        MESH_DEFLECTION,
        &cancel,
    )?;
    for ((name, kind, _, shape), mesh) in keyed.into_iter().zip(meshes) {
        answer
            .bodies
            .push(measure_body(name, kind, &shape, &mesh.apart())?);
    }
    let flat_meshes = crate::shapes::meshes_for(
        e,
        flat_rows
            .iter()
            .filter_map(|r| r.shape.as_ref().map(|(k, s)| (k.clone(), s))),
        MESH_DEFLECTION,
        &cancel,
    )?;
    let mut flat_meshes = flat_meshes.into_iter().peekable();
    for r in flat_rows {
        let lies_flat = r.shape.is_some();
        // one mesh for each that has a shape, in their order
        let shape = match (r.shape, flat_meshes.next_if(|_| lies_flat)) {
            (Some((_, s)), Some(mesh)) => Some(measure_body(
                r.name.clone(),
                BodyKind::Solid,
                &s,
                &mesh.apart(),
            )?),
            _ => None,
        };
        answer.flats.push(FlatGeometry {
            name: r.name,
            lies_flat,
            thickness: r.thickness,
            shape,
            bends: r.bends,
        });
    }
    plain(answer)
}
