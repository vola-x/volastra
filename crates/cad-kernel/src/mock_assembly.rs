//! The mock kernel's assemblies: components of parts with placements,
//! mates solved with `cad_core::assembly`, as FreeCAD's adapter keeps them
//! but in memory. The mock builds no solids, so every part is a box (one
//! named like a pin, a shaft, a bolt, a rod or an axle a cylinder), the
//! same box for every instance, sized by its name so different parts
//! differ.

use super::{Attachment, DispatchResult, MockDoc, MockState, meta, refuse};
use crate::assembly_api::MateAsk;
use cad_core::assembly::{
    self as asm, Assembly, Component, Constraint, Definition, Entity, InnerComponent, LinkedPart,
    Mate, MateAlign, MateKind, MateParams, MateRef, MateStatus, PartLink, Placement, visit_inner,
};
use cad_core::document::{FeatureKind, ObjectStatus, ObjectSummary};
use cad_core::ids::{DocId, ElementKind, ElementName, ObjectName};
use cad_protocol::assembly as pa;
use cad_protocol::envelope::{DType, ErrorCode};
use cad_protocol::methods::{doc, shape};
use cad_tools::{EdgeKind, FaceKind};
use cad_words::kernel::mock_assembly as words;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;
use std::path::{Path, PathBuf};

use glam::DVec3;

type Fail = (ErrorCode, cad_words::Text);

/// Where a component's part was found: its component, file, uid, and
/// whether it is missing.
type Found = (ObjectName, Option<PathBuf>, Option<String>, bool);

/// What a part is in the mock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum MockShape {
    /// From the origin to `size`, as FreeCAD's `Part::Box`: Face1 at x = 0,
    /// Face2 at x = L, Face3 y = 0, Face4 y = W, Face5 z = 0, Face6 z = H.
    Box { size: DVec3 },
    /// Standing on the origin along +z, as FreeCAD's `Part::Cylinder`:
    /// Face1 round, Face2 the bottom, Face3 the top.
    Cylinder { radius: f64, height: f64 },
}

/// The shape the mock gives a part, by its name.
pub(super) fn part_shape(label: &str) -> MockShape {
    let l = label.to_lowercase();
    if ["pin", "shaft", "bolt", "rod", "axle", "dowel"]
        .iter()
        .any(|w| l.contains(w))
    {
        return MockShape::Cylinder {
            radius: 5.0,
            height: 40.0,
        };
    }
    let size = if ["plate", "base", "floor"].iter().any(|w| l.contains(w)) {
        DVec3::new(100.0, 60.0, 10.0)
    } else if ["block", "bracket", "cube"].iter().any(|w| l.contains(w)) {
        DVec3::new(40.0, 30.0, 20.0)
    } else {
        DVec3::new(30.0, 30.0, 30.0)
    };
    MockShape::Box { size }
}

const SEGMENTS: usize = 32;

/// What an element of the mock's shape is, as mates take it.
pub(super) fn entity(shape: MockShape, element: &ElementName) -> Option<Entity> {
    let name = element.as_str();
    if name.is_empty() {
        return Some(Entity::Whole);
    }
    let (kind, index) = split(name)?;
    match shape {
        MockShape::Box { size } => {
            let c = size / 2.0;
            match kind {
                "Face" => {
                    let (axis, high) = (((index - 1) / 2) as usize, (index - 1) % 2 == 1);
                    if axis > 2 {
                        return None;
                    }
                    let mut normal = DVec3::ZERO;
                    normal[axis] = if high { 1.0 } else { -1.0 };
                    let mut origin = c;
                    origin[axis] = if high { size[axis] } else { 0.0 };
                    Some(Entity::Plane { origin, normal })
                }
                "Edge" => {
                    let (a, b) = box_edge(size, index)?;
                    Some(Entity::Line {
                        origin: a,
                        direction: (b - a).normalize(),
                    })
                }
                "Vertex" => Some(Entity::Point {
                    at: *box_corners(size).get(index as usize - 1)?,
                }),
                _ => None,
            }
        }
        MockShape::Cylinder { radius, height } => match (kind, index) {
            ("Face", 1) => Some(Entity::Cylinder {
                origin: DVec3::ZERO,
                axis: DVec3::Z,
                radius,
            }),
            ("Face", 2) => Some(Entity::Plane {
                origin: DVec3::ZERO,
                normal: -DVec3::Z,
            }),
            ("Face", 3) => Some(Entity::Plane {
                origin: DVec3::new(0.0, 0.0, height),
                normal: DVec3::Z,
            }),
            ("Edge", 1) => Some(Entity::Circle {
                centre: DVec3::new(0.0, 0.0, height),
                normal: DVec3::Z,
                radius,
            }),
            ("Edge", 2) => Some(Entity::Line {
                origin: DVec3::new(radius, 0.0, 0.0),
                direction: DVec3::Z,
            }),
            ("Edge", 3) => Some(Entity::Circle {
                centre: DVec3::ZERO,
                normal: DVec3::Z,
                radius,
            }),
            ("Vertex", 1) => Some(Entity::Point {
                at: DVec3::new(radius, 0.0, height),
            }),
            ("Vertex", 2) => Some(Entity::Point {
                at: DVec3::new(radius, 0.0, 0.0),
            }),
            _ => None,
        },
    }
}

fn split(name: &str) -> Option<(&str, u32)> {
    let at = name.find(|c: char| c.is_ascii_digit())?;
    let (kind, n) = name.split_at(at);
    Some((kind, n.parse().ok().filter(|n| *n > 0)?))
}

fn box_corners(s: DVec3) -> [DVec3; 8] {
    [
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(s.x, 0.0, 0.0),
        DVec3::new(s.x, s.y, 0.0),
        DVec3::new(0.0, s.y, 0.0),
        DVec3::new(0.0, 0.0, s.z),
        DVec3::new(s.x, 0.0, s.z),
        DVec3::new(s.x, s.y, s.z),
        DVec3::new(0.0, s.y, s.z),
    ]
}

const BOX_EDGES: [(usize, usize); 12] = [
    (0, 1),
    (1, 2),
    (2, 3),
    (3, 0),
    (4, 5),
    (5, 6),
    (6, 7),
    (7, 4),
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
];

fn box_edge(size: DVec3, index: u32) -> Option<(DVec3, DVec3)> {
    let (a, b) = *BOX_EDGES.get(index as usize - 1)?;
    let c = box_corners(size);
    Some((c[a], c[b]))
}

/// Triangles, edges and vertices of the mock's shape, with FreeCAD's
/// element names, in the part's own frame.
pub(super) fn tessellate(shape: MockShape, hash: &str) -> (Value, Vec<Attachment>) {
    let mut positions: Vec<f32> = Vec::new();
    let mut normals: Vec<f32> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut faces = Vec::new();
    let mut edge_positions: Vec<f32> = Vec::new();
    let mut edges = Vec::new();
    let mut vertices: Vec<DVec3> = Vec::new();
    let push = |v: &mut Vec<f32>, p: DVec3| v.extend_from_slice(&p.as_vec3().to_array());
    let mut face = |index: u32,
                    kind: FaceKind,
                    tris: Vec<[(DVec3, DVec3); 3]>,
                    positions: &mut Vec<f32>,
                    normals: &mut Vec<f32>,
                    indices: &mut Vec<u32>| {
        let start = indices.len() as u32;
        for t in tris {
            for (p, n) in t {
                let i = (positions.len() / 3) as u32;
                push(positions, p);
                push(normals, n);
                indices.push(i);
            }
        }
        faces.push(shape::FaceRange {
            element: ElementName::new(ElementKind::Face, index),
            start,
            count: indices.len() as u32 - start,
            made_by: None,
            opens: None,
            body: None,
            kind: Some(kind),
        });
    };
    let mut edge = |index: u32, kind: EdgeKind, pts: Vec<DVec3>, edge_positions: &mut Vec<f32>| {
        let start = (edge_positions.len() / 3) as u32;
        for p in &pts {
            push(edge_positions, *p);
        }
        edges.push(shape::EdgeRange {
            element: ElementName::new(ElementKind::Edge, index),
            start,
            count: pts.len() as u32,
            made_by: None,
            kind: Some(kind),
        });
    };
    let (min, max);
    match shape {
        MockShape::Box { size } => {
            let c = box_corners(size);
            // each face as two triangles, outward
            let quads: [([usize; 4], DVec3); 6] = [
                ([0, 4, 7, 3], -DVec3::X),
                ([1, 2, 6, 5], DVec3::X),
                ([0, 1, 5, 4], -DVec3::Y),
                ([3, 7, 6, 2], DVec3::Y),
                ([0, 3, 2, 1], -DVec3::Z),
                ([4, 5, 6, 7], DVec3::Z),
            ];
            for (i, (q, n)) in quads.iter().enumerate() {
                let v = |k: usize| (c[q[k]], *n);
                face(
                    i as u32 + 1,
                    FaceKind::Flat,
                    vec![[v(0), v(1), v(2)], [v(0), v(2), v(3)]],
                    &mut positions,
                    &mut normals,
                    &mut indices,
                );
            }
            for (i, (a, b)) in BOX_EDGES.iter().enumerate() {
                edge(
                    i as u32 + 1,
                    EdgeKind::Straight,
                    vec![c[*a], c[*b]],
                    &mut edge_positions,
                );
            }
            vertices.extend_from_slice(&c);
            (min, max) = (DVec3::ZERO, size);
        }
        MockShape::Cylinder { radius, height } => {
            let ring = |z: f64| -> Vec<DVec3> {
                (0..=SEGMENTS)
                    .map(|k| {
                        let a = TAU * k as f64 / SEGMENTS as f64;
                        DVec3::new(radius * a.cos(), radius * a.sin(), z)
                    })
                    .collect()
            };
            let (bottom, top) = (ring(0.0), ring(height));
            let radial = |p: DVec3| DVec3::new(p.x, p.y, 0.0).normalize();
            let mut side = Vec::new();
            for k in 0..SEGMENTS {
                let (a, b, c2, d) = (bottom[k], bottom[k + 1], top[k + 1], top[k]);
                side.push([(a, radial(a)), (b, radial(b)), (c2, radial(c2))]);
                side.push([(a, radial(a)), (c2, radial(c2)), (d, radial(d))]);
            }
            face(
                1,
                FaceKind::Round,
                side,
                &mut positions,
                &mut normals,
                &mut indices,
            );
            let centre_b = DVec3::ZERO;
            let centre_t = DVec3::new(0.0, 0.0, height);
            let cap = |ring: &[DVec3], centre: DVec3, n: DVec3, up: bool| {
                (0..SEGMENTS)
                    .map(|k| {
                        if up {
                            [(centre, n), (ring[k], n), (ring[k + 1], n)]
                        } else {
                            [(centre, n), (ring[k + 1], n), (ring[k], n)]
                        }
                    })
                    .collect::<Vec<_>>()
            };
            face(
                2,
                FaceKind::Flat,
                cap(&bottom, centre_b, -DVec3::Z, false),
                &mut positions,
                &mut normals,
                &mut indices,
            );
            face(
                3,
                FaceKind::Flat,
                cap(&top, centre_t, DVec3::Z, true),
                &mut positions,
                &mut normals,
                &mut indices,
            );
            edge(1, EdgeKind::Circular, top.clone(), &mut edge_positions);
            edge(
                2,
                EdgeKind::Straight,
                vec![
                    DVec3::new(radius, 0.0, 0.0),
                    DVec3::new(radius, 0.0, height),
                ],
                &mut edge_positions,
            );
            edge(3, EdgeKind::Circular, bottom.clone(), &mut edge_positions);
            vertices.push(DVec3::new(radius, 0.0, height));
            vertices.push(DVec3::new(radius, 0.0, 0.0));
            (min, max) = (
                DVec3::new(-radius, -radius, 0.0),
                DVec3::new(radius, radius, height),
            );
        }
    }
    let vertex_positions: Vec<f32> = vertices
        .iter()
        .flat_map(|v| v.as_vec3().to_array())
        .collect();
    let n_pos = (positions.len() / 3) as u64;
    let n_edge = (edge_positions.len() / 3) as u64;
    let p = bytemuck::cast_slice::<f32, u8>(&positions).to_vec();
    let n = bytemuck::cast_slice::<f32, u8>(&normals).to_vec();
    let i = bytemuck::cast_slice::<u32, u8>(&indices).to_vec();
    let e = bytemuck::cast_slice::<f32, u8>(&edge_positions).to_vec();
    let v = bytemuck::cast_slice::<f32, u8>(&vertex_positions).to_vec();
    let attachments = vec![
        (meta("positions", DType::F32, vec![n_pos, 3], &p), p.clone()),
        (meta("normals", DType::F32, vec![n_pos, 3], &n), n.clone()),
        (
            meta("indices", DType::U32, vec![indices.len() as u64], &i),
            i.clone(),
        ),
        (
            meta("edge_positions", DType::F32, vec![n_edge, 3], &e),
            e.clone(),
        ),
        (
            meta(
                "vertex_positions",
                DType::F32,
                vec![vertices.len() as u64, 3],
                &v,
            ),
            v.clone(),
        ),
    ];
    let result = shape::TessellateResult {
        faces,
        edges,
        vertex_count: vertices.len() as u32,
        bbox: [min.to_array(), max.to_array()],
        shape_hash: Some(hash.to_owned()),
        bodies: vec![],
        attachments: attachments.iter().map(|(m, _)| m.clone()).collect(),
        pieces: vec![],
    };
    (json!(result), attachments)
}

/// A name for a new object, FreeCAD's way: the base, then `001`, `002`.
fn unique(d: &MockDoc, base: &str) -> ObjectName {
    let base: String = base
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let base = if base.is_empty() {
        "Component".into()
    } else {
        base
    };
    if !d.tree.objects.contains_key(&ObjectName::new(&base)) {
        return ObjectName::new(base);
    }
    (1..)
        .map(|n| ObjectName(format!("{base}{n:03}")))
        .find(|n| !d.tree.objects.contains_key(n))
        .unwrap_or_default()
}

fn summary(name: &ObjectName, label: &str, kind: FeatureKind, shape: bool) -> ObjectSummary {
    ObjectSummary {
        name: name.clone(),
        label: label.to_owned(),
        kind,
        visible: true,
        status: ObjectStatus::Ok,
        feature: None,
        shape,
    }
}

fn no_assembly() -> Fail {
    (
        ErrorCode::InvalidParams,
        cad_words::Text::from(words::THE_DOCUMENT_IS_NOT_AN_ASSEMBLY),
    )
}

/// Makes `d` an empty assembly.
pub(super) fn make_assembly(d: &mut MockDoc, label: &str) {
    d.tree.assembly = Some(Assembly {
        name: "Assembly".into(),
        label: label.to_owned(),
        // the core ones every model has, as the engine lists them
        properties: d
            .configs
            .property_listing(&cad_core::document::Part::default()),
        ..Default::default()
    });
}

/// The entity a mate's side names, in its component's frame.
fn entity_of(a: &Assembly, r: &MateRef) -> Result<Entity, cad_words::Text> {
    // a component's planes, axes and origin, or the assembly's own: the
    // same in every part's frame
    if let Some(datum) = r.datum {
        if !a.holds(&r.component) {
            return Err(cad_words::Text::from(words::THAT_COMPONENT_IS_NO_LONGER_IN));
        }
        return Ok(datum.entity());
    }
    let c = a
        .component(&r.component)
        .ok_or_else(|| cad_words::Text::from(words::THAT_COMPONENT_IS_NO_LONGER_IN))?;
    if c.part.missing {
        return Err(words::label_is_missing(&c.part.label));
    }
    // the pick by its kind, never the engine's numbering
    entity(part_shape(&c.part.label), &r.element).ok_or_else(|| {
        // the message's choice
        let kind = match r.element.as_str() {
            e if e.starts_with("Face") => "face",
            e if e.starts_with("Edge") => "edge",
            e if e.starts_with("Vertex") => "vertex",
            _ => "item",
        };
        words::the_kind_picked_on_display_name(c.display_name(), kind)
    })
}

/// The equations of `m` on the assembly's components, or why not.
fn constraint_of(
    a: &Assembly,
    locks: &BTreeMap<ObjectName, Placement>,
    m: &Mate,
) -> Result<Constraint, cad_words::Text> {
    // the mock's own sentences are still typed
    let ea = entity_of(a, &m.first)?;
    let eb = entity_of(a, &m.second)?;
    let relative = locks.get(&m.name).copied().unwrap_or_default();
    asm::constraint_of(a, m, &ea, &eb, relative)
}

/// A drag's pull (`assembly.move` with `pull`): the grabbed point brought
/// as near the pointer's ray as the mates allow (`asm::pull`), as the
/// kernel's adapter does (`mates.pull`).
fn pull_component(d: &mut MockDoc, component: &ObjectName, pull: pa::Pull) {
    let Some(a) = d.tree.assembly.as_mut() else {
        return;
    };
    let Some(which) = a.components.iter().position(|c| &c.name == component) else {
        return;
    };
    let constraints: Vec<Constraint> = a
        .mates
        .iter()
        .filter(|m| !waits(a, m))
        .filter_map(|m| constraint_of(a, &d.locks, m).ok())
        .collect();
    // the assembly's own frame last, fixed (`Assembly::solver_bodies`)
    let (placements, fixed) = a.solver_bodies();
    let moved = asm::pull(
        &placements,
        &fixed,
        &constraints,
        which,
        DVec3::from_array(pull.point),
        DVec3::from_array(pull.origin),
        DVec3::from_array(pull.direction),
    );
    for (c, p) in a.components.iter_mut().zip(moved) {
        c.placement = p;
    }
}

/// A component put at `to` (Rotate Component, a gizmo, a typed move): driven
/// there within its mates, what floats with it taking it along only where it
/// cannot go alone (`asm::place`), as the engine does.
fn place_component(d: &mut MockDoc, component: &ObjectName, to: Placement) {
    let Some(a) = d.tree.assembly.as_mut() else {
        return;
    };
    let Some(which) = a.components.iter().position(|c| &c.name == component) else {
        return;
    };
    let constraints: Vec<Constraint> = a
        .mates
        .iter()
        .filter(|m| !waits(a, m))
        .filter_map(|m| constraint_of(a, &d.locks, m).ok())
        .collect();
    let (placements, fixed) = a.solver_bodies();
    let moved = asm::place(&placements, &fixed, &constraints, which, to);
    for (c, p) in a.components.iter_mut().zip(moved) {
        c.placement = p;
    }
}

/// Solves the assembly and counts how defined it is, as the kernel's
/// adapter does after every change (`assembly.solve`).
pub(super) fn solve(d: &mut MockDoc) {
    solve_preferring(d, None);
}

/// Each pattern's copies made, kept or taken as its seeds and count say,
/// as the engine's `sync_copies`; a pattern with no seed
/// left goes.
fn sync_copies(d: &mut MockDoc) {
    let Some(a) = d.tree.assembly.as_ref() else {
        return;
    };
    let seeds: BTreeMap<ObjectName, Component> = a
        .components
        .iter()
        .filter(|c| c.pattern.is_none())
        .map(|c| (c.name.clone(), c.clone()))
        .collect();
    let mut wanted: BTreeSet<(ObjectName, ObjectName, u32)> = BTreeSet::new();
    let mut empty = vec![];
    for p in &a.patterns {
        let here: Vec<&ObjectName> = p.seeds.iter().filter(|s| seeds.contains_key(*s)).collect();
        if here.is_empty() {
            empty.push(p.name.clone());
        }
        for s in here {
            for i in p.how.copies(&p.skip) {
                wanted.insert((p.name.clone(), s.clone(), i));
            }
        }
    }
    let gone: Vec<ObjectName> = a
        .components
        .iter()
        .filter(|c| {
            c.pattern
                .as_ref()
                .is_some_and(|x| !wanted.contains(&(x.pattern.clone(), x.seed.clone(), x.index)))
        })
        .map(|c| c.name.clone())
        .collect();
    let have: BTreeSet<(ObjectName, ObjectName, u32)> = a
        .components
        .iter()
        .filter_map(|c| c.pattern.as_ref())
        .map(|x| (x.pattern.clone(), x.seed.clone(), x.index))
        .collect();
    let missing: Vec<(ObjectName, ObjectName, u32)> = wanted.difference(&have).cloned().collect();
    for g in gone.iter().chain(&empty) {
        d.tree.objects.remove(g);
    }
    if let Some(a) = d.tree.assembly.as_mut() {
        a.components.retain(|c| !gone.contains(&c.name));
        a.mates
            .retain(|m| !gone.contains(&m.first.component) && !gone.contains(&m.second.component));
        a.patterns.retain(|p| !empty.contains(&p.name));
        for c in a.components.iter_mut() {
            if let Some(x) = &c.pattern
                && let Some(s) = seeds.get(&x.seed)
            {
                c.part = s.part.clone();
            }
        }
    }
    for (pattern, seed, index) in missing {
        let Some(s) = seeds.get(&seed) else {
            continue;
        };
        let name = unique(d, &s.label);
        d.tree.objects.insert(
            name.clone(),
            summary(&name, &s.label, FeatureKind::Component, true),
        );
        if let Some(a) = d.tree.assembly.as_mut() {
            let instance = a.instances(&s.part).map(|c| c.instance).max().unwrap_or(0) + 1;
            a.components.push(Component {
                name,
                instance,
                fixed: true,
                visible: true,
                dof: 0,
                over: false,
                pattern: Some(asm::PatternCopy {
                    pattern,
                    seed,
                    index,
                }),
                ..s.clone()
            });
        }
    }
}

/// Each copy where its pattern puts it after its seed, and why a pattern
/// places none, as the engine's `place_copies`.
fn place_copies(a: &mut Assembly) {
    // each pattern's name, how it places, and its first step or why none
    type Frame = (
        ObjectName,
        asm::PatternHow,
        Result<asm::PatternWay, cad_words::Text>,
    );
    let frames: Vec<Frame> = a
        .patterns
        .iter()
        .map(|p| {
            let circular = matches!(p.how, asm::PatternHow::Circular { .. });
            let side = |r: &MateRef, flip: bool| {
                let (o, dir) = asm::pattern_axis(&entity_of(a, r)?, circular)
                    .ok_or_else(|| cad_words::Text::from(words::ITS_DIRECTION_READS_AS_NONE))?;
                let at = a.placement_of(&r.component).unwrap_or_default();
                let dir = at.vector(dir);
                Ok((at.point(o), if flip { -dir } else { dir }))
            };
            let frame = side(&p.along, p.flip).and_then(|(origin, direction)| {
                let across = match &p.across {
                    Some(r) => side(r, p.flip_across)?.1,
                    None => DVec3::ZERO,
                };
                Ok(asm::PatternWay {
                    origin,
                    direction,
                    across,
                })
            });
            (p.name.clone(), p.how, frame)
        })
        .collect();
    for (name, _, frame) in &frames {
        if let Some(p) = a.patterns.iter_mut().find(|p| &p.name == name) {
            p.problem = frame.as_ref().err().cloned();
        }
    }
    let seats: BTreeMap<ObjectName, Placement> = a
        .components
        .iter()
        .map(|c| (c.name.clone(), c.placement))
        .collect();
    for c in a.components.iter_mut() {
        let Some(x) = &c.pattern else {
            continue;
        };
        let Some((_, how, Ok(way))) = frames.iter().find(|(n, ..)| n == &x.pattern) else {
            continue;
        };
        if let Some(seed) = seats.get(&x.seed) {
            c.placement = how.step(way, x.index).then(seed);
        }
    }
}

/// As [`solve`], `mover` going first (`asm::solve_preferring`): a new mate's
/// first pick, a component moved, as the engine does.
fn solve_preferring(d: &mut MockDoc, mover: Option<&ObjectName>) {
    let Some(a) = d.tree.assembly.as_mut() else {
        return;
    };
    let mover = mover.and_then(|m| a.components.iter().position(|c| &c.name == m));
    let mut live = Vec::new();
    let mut constraints = Vec::new();
    let built: Vec<(usize, Result<Constraint, cad_words::Text>)> = a
        .mates
        .iter()
        .enumerate()
        .filter(|(_, m)| !waits(a, m))
        .map(|(i, m)| (i, constraint_of(a, &d.locks, m)))
        .collect();
    for (i, built) in built {
        match built {
            Ok(c) => {
                live.push(i);
                constraints.push(c);
            }
            Err(message) => a.mates[i].status = MateStatus::Broken { message },
        }
    }
    let waiting: Vec<bool> = a.mates.iter().map(|m| waits(a, m)).collect();
    for (m, _) in a.mates.iter_mut().zip(waiting).filter(|(_, w)| *w) {
        m.status = MateStatus::Ok;
    }
    // the assembly's own frame last, fixed: what a mate to its planes,
    // axes or origin holds a component to
    let (placements, fixed) = a.solver_bodies();
    let (solved, analysis) =
        asm::solve_and_analyse_preferring(&placements, &fixed, &constraints, mover);
    for (c, p) in a.components.iter_mut().zip(&solved.placements) {
        c.placement = *p;
    }
    for c in a.components.iter_mut() {
        c.over = false;
    }
    for (k, &i) in live.iter().enumerate() {
        a.mates[i].status = if analysis.conflicting.contains(&k) {
            MateStatus::Conflicting
        } else if analysis.redundant.contains(&k) {
            MateStatus::Redundant
        } else {
            MateStatus::Ok
        };
    }
    for i in &analysis.conflicting {
        let m = &a.mates[live[*i]];
        let (x, y) = (m.first.component.clone(), m.second.component.clone());
        // a fixed one is (f) whatever its mates do
        for c in a.components.iter_mut() {
            if (c.name == x || c.name == y) && !c.fixed {
                c.over = true;
            }
        }
    }
    for (c, dof) in a.components.iter_mut().zip(&analysis.dof) {
        c.dof = *dof;
    }
    place_copies(a);
    let names: Vec<ObjectName> = live.iter().map(|&i| a.mates[i].name.clone()).collect();
    a.definition = if a.components.is_empty() {
        Definition::Empty
    } else {
        analysis.definition(&names, a.components.len())
    };
}

/// What inserting an assembly into itself, at any depth, is told, as the
/// engine does.
const INSIDE_ITSELF: cad_words::Msg = words::AN_ASSEMBLY_CANNOT_GO_INSIDE_ITSELF;

/// What an assembly has in it, as what uses it reads it (the engine's
/// `assembly::publish`). The mock's shapes come from names, so a
/// sub-assembly draws as any part of its name does (`part_shape`): one body
/// a component here, the mock sending no bodies.
fn inner_of(a: &Assembly) -> Vec<InnerComponent> {
    a.components
        .iter()
        .map(|c| InnerComponent {
            name: c.name.clone(),
            label: c.label.clone(),
            instance: c.instance,
            part: c.part.clone(),
            placement: c.placement,
            // suppressed: listed, no bodies
            bodies: u32::from(!c.part.missing && !c.suppressed),
            sub: match &c.sub {
                Some(inner) if c.suppressed => Some(cad_core::assembly::emptied(inner)),
                sub => sub.clone(),
            },
            own_bodies: vec![],
            visible: c.visible,
            hidden: c.hidden.clone(),
            suppressed: c.suppressed,
            seed: c.seed().cloned(),
        })
        .collect()
}

/// What is in the assembly a link names, read as it is now: as its own
/// engine sent it to `doc`, open here, else its file. None: it is a part, or
/// cannot be read.
fn sub_of(state: &MockState, doc: DocId, part: &PartLink) -> Option<Vec<InnerComponent>> {
    if let Some(sent) = state
        .part_inner
        .get(&(doc, held_key(&part.path, &part.uid)))
    {
        return Some(sent.clone());
    }
    let path = part.path.as_deref()?;
    if let Some(open) = state
        .docs
        .values()
        .find(|d| d.tree.path.as_deref() == Some(path))
    {
        return open.tree.assembly.as_ref().map(inner_of);
    }
    let file = super::mock_files::read(path).ok().flatten()?;
    let mut inner = file.tree.assembly.as_ref().map(inner_of)?;
    say_missing(state, &mut inner);
    Some(inner)
}

/// What a sub-assembly's file lists, as it is found now.
fn say_missing(state: &MockState, inner: &mut [InnerComponent]) {
    for c in inner {
        c.part.missing = c.part.path.as_ref().is_some_and(|p| {
            !p.exists() && !state.docs.values().any(|o| o.tree.path.as_ref() == Some(p))
        });
        c.bodies = u32::from(!c.part.missing);
        if let Some(sub) = &mut c.sub {
            say_missing(state, sub);
        }
    }
}

/// A source's link and what is in it, refused where the engine refuses it:
/// an assembly that would hold `doc`, at any depth.
fn source_of(
    state: &MockState,
    doc: DocId,
    source: &pa::PartSource,
) -> Result<(PartLink, Option<Vec<InnerComponent>>), Fail> {
    if matches!(source, pa::PartSource::Open { part } if *part == doc) {
        return Err((
            ErrorCode::InvalidParams,
            cad_words::Text::from(INSIDE_ITSELF),
        ));
    }
    let part = part_link(state, source)?;
    let sub = sub_of(state, doc, &part);
    let Some(inner) = &sub else {
        return Ok((part, None));
    };
    let me = state.doc(doc)?;
    let is_me = |l: &PartLink| match (&me.tree.path, &l.path) {
        (Some(a), Some(b)) => a == b,
        _ => me.tree.uid.is_some() && me.tree.uid == l.uid,
    };
    let mut loops = is_me(&part);
    visit_inner(inner, &mut |c| loops |= is_me(&c.part));
    if loops {
        return Err((
            ErrorCode::InvalidParams,
            cad_words::Text::from(INSIDE_ITSELF),
        ));
    }
    Ok((part, sub))
}

/// The part a component's source names: its name, file and uid.
fn part_link(state: &MockState, source: &pa::PartSource) -> Result<PartLink, Fail> {
    match source {
        pa::PartSource::Open { part } => {
            let p = state.doc(*part)?;
            let path = p.tree.path.clone().ok_or((
                ErrorCode::InvalidParams,
                words::label_has_no_file_yet_save(&p.tree.label),
            ))?;
            Ok(PartLink {
                label: p.tree.label.clone(),
                path: Some(path),
                uid: p.tree.uid.clone(),
                missing: false,
                configuration: None,
                arguments: Default::default(),
                inside: false,
                flexible: None,
            })
        }
        pa::PartSource::File { path, .. } => {
            // a part open in the mock, or the mock's file of it; a file
            // that names itself (the PDM's `item.vola`) goes by that name
            let open = state
                .docs
                .values()
                .find(|d| d.tree.path.as_deref() == Some(path.as_path()));
            let file = super::mock_files::read(path).ok().flatten();
            let named = file
                .as_ref()
                .and_then(|f| f.data.get("file")?.get("name")?.as_str().map(str::to_owned));
            let label = open
                .map(|d| d.tree.label.clone())
                .or(named)
                .unwrap_or_else(|| {
                    path.file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Part".into())
                });
            let uid = open
                .and_then(|d| d.tree.uid.clone())
                .or_else(|| file.and_then(|f| f.tree.uid));
            if !path.exists() && uid.is_none() {
                return Err((
                    ErrorCode::InvalidParams,
                    words::path_was_not_found(&path.display()),
                ));
            }
            Ok(PartLink {
                label,
                path: Some(path.clone()),
                uid,
                missing: false,
                configuration: None,
                arguments: Default::default(),
                inside: false,
                flexible: None,
            })
        }
    }
}

/// Whether something in an assembly can move against the rest of it, near
/// enough: nothing fixed, it has six ways to go as one piece.
fn moves(a: &Assembly) -> bool {
    let whole = if a.components.iter().any(|c| c.fixed) {
        0
    } else {
        6
    };
    matches!(a.definition, Definition::Under { dof } if dof > whole)
}

/// The mates a mate that conflicts cannot be met with, each alone, as the
/// engine says them.
fn against(d: &MockDoc, mate: &ObjectName) -> Vec<ObjectName> {
    let Some(a) = d.tree.assembly.as_ref() else {
        return vec![];
    };
    let built: Vec<(&ObjectName, Constraint)> = a
        .mates
        .iter()
        .filter(|m| !waits(a, m))
        .filter_map(|m| Some((&m.name, constraint_of(a, &d.locks, m).ok()?)))
        .collect();
    let conflicts = a
        .mate(mate)
        .is_some_and(|m| m.status == MateStatus::Conflicting);
    let (true, Some(which)) = (conflicts, built.iter().position(|(n, _)| *n == mate)) else {
        return vec![];
    };
    let (placements, fixed) = a.solver_bodies();
    let constraints: Vec<Constraint> = built.iter().map(|(_, c)| c.clone()).collect();
    asm::disagrees_with(&placements, &fixed, &constraints, which)
        .into_iter()
        .map(|k| built[k].0.clone())
        .collect()
}

/// No verdicts yet: what is not a mate's has none.
fn pa_verdicts() -> cad_protocol::methods::feature::Verdicts {
    Default::default()
}

/// A mate that waits: suppressed, left out of the configuration showing, or
/// on a component suppressed, as the engine's do.
fn waits(a: &Assembly, m: &Mate) -> bool {
    m.suppressed
        || m.left_out
        || [&m.first, &m.second]
            .iter()
            .any(|r| a.component(&r.component).is_some_and(|c| c.suppressed))
}

fn result(d: &MockDoc, made: Option<ObjectName>) -> DispatchResult {
    Ok((
        json!(pa::AssemblyResult {
            tree: d.tree(),
            made,
            copies: vec![],
            verdicts: pa_verdicts(),
            against: vec![],
        }),
        vec![],
    ))
}

/// The first side's component is the one a new mate moves, onto the
/// second's, unless it is fixed and the second floats.
fn moving_side(a: &Assembly, spec: &MateAsk) -> Option<(ObjectName, MateRef)> {
    let free = |r: &MateRef| a.component(&r.component).is_some_and(|c| !c.fixed);
    if free(&spec.first) {
        Some((spec.first.component.clone(), spec.first.clone()))
    } else if free(&spec.second) {
        Some((spec.second.component.clone(), spec.second.clone()))
    } else {
        None
    }
}

/// Starts the mate on the alignment asked for: turns the moving component
/// over when the entities point the other way now (FreeCAD's "reverse").
fn start_aligned(a: &mut Assembly, spec: &MateAsk, want: MateAlign) {
    let (Ok(ea), Ok(eb)) = (entity_of(a, &spec.first), entity_of(a, &spec.second)) else {
        return;
    };
    let place = |r: &MateRef| a.placement_of(&r.component);
    let (Some(pa_), Some(pb)) = (place(&spec.first), place(&spec.second)) else {
        return;
    };
    if !asm::starts_turned(spec.kind, &ea.placed(&pa_), &eb.placed(&pb), want) {
        return;
    }
    if let Some((name, r)) = moving_side(a, spec) {
        let e = if r == spec.first { ea } else { eb };
        if let Some(c) = a.components.iter_mut().find(|c| c.name == name) {
            c.placement = asm::flip_over(&c.placement, &e);
        }
    }
}

fn check_spec(a: &Assembly, spec: &MateAsk) -> Result<(), Fail> {
    let bad = |m: cad_words::Text| (ErrorCode::InvalidParams, m);
    if spec.first.component == spec.second.component {
        return Err(bad(words::A_MATE_IS_BETWEEN_TWO_COMPONENTS.into()));
    }
    for r in [&spec.first, &spec.second] {
        // the assembly's own planes, axes and origin too
        if !a.holds(&r.component) {
            return Err((
                ErrorCode::ObjectNotFound,
                cad_words::Text::verbatim(r.component.to_string()),
            ));
        }
    }
    // the axes lined up are an origin's on an origin's
    if spec.align_axes
        && [&spec.first, &spec.second]
            .iter()
            .any(|r| r.datum != Some(asm::Datum::Origin))
    {
        return Err(bad(words::ALIGN_AXES_TAKES_AN_ORIGIN_ON.into()));
    }
    let ea = entity_of(a, &spec.first).map_err(bad)?;
    let eb = entity_of(a, &spec.second).map_err(bad)?;
    let params = MateParams {
        value: spec.value.unwrap_or(0.0),
        align_axes: spec.align_axes,
        ..Default::default()
    };
    if let Some(l) = &spec.limits {
        l.check(spec.kind).map_err(|e| bad(e.text()))?;
        return asm::limited(spec.kind, &ea, &eb, &params, l)
            .map(|_| ())
            .map_err(|e| bad(e.text()));
    }
    asm::equations(spec.kind, &ea, &eb, &params)
        .map(|_| ())
        .map_err(|e| bad(e.text()))
}

fn next_label(a: &Assembly, kind: MateKind) -> String {
    let base = kind.display_name();
    let n = a
        .mates
        .iter()
        .filter_map(|m| m.label.strip_prefix(base)?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("{base}{}", n + 1)
}

/// A `{path, uid}` as the mock keeps what an assembly holds of a part.
fn held_key(path: &Option<PathBuf>, uid: &Option<String>) -> String {
    path.as_ref()
        .map(|p| p.display().to_string())
        .or_else(|| uid.clone())
        .unwrap_or_default()
}

impl MockState {
    /// `part.result`: one body, its version the part's undo count: the mock
    /// sends no shape, its parts' shapes coming from their names
    /// (`part_shape`), but who holds what as the engine does.
    pub(super) fn part_result(&mut self, params: Value) -> DispatchResult {
        use cad_protocol::methods::part as pp;
        let p: pp::ResultParams = serde_json::from_value(params).map_err(|e| {
            (
                ErrorCode::InvalidParams,
                cad_words::Text::verbatim(e.to_string()),
            )
        })?;
        let d = self.doc(p.doc)?;
        let version = format!(
            "{}-{}",
            d.tree.uid.as_deref().unwrap_or_default(),
            d.tree().undo.len()
        );
        Ok((
            json!(pp::PartResult {
                label: d.tree.label.clone(),
                path: d.tree.path.clone(),
                uid: d.tree.uid.clone(),
                bodies: vec![pp::ResultBody {
                    role: Default::default(),
                    id: 1,
                    name: "Body".into(),
                    label: "Body".into(),
                    sent: !p.have.contains(&version),
                    version,
                    kind: "solid".into(),
                    flat: None,
                    mesh_of: None,
                }],
                inner: d.tree.assembly.as_ref().map(inner_of),
                configuration: p.configuration,
                configurations: vec![],
                used: None,
                properties: Default::default(),
                numbers: Default::default(),
                arguments: None,
                interface: Default::default(),
                holes: vec![],
                moves: d.tree.assembly.as_ref().is_some_and(moves),
                joints: None,
            }),
            vec![],
        ))
    }

    pub(super) fn assembly(&mut self, method: &str, params: Value) -> DispatchResult {
        let bad = |e: serde_json::Error| {
            (
                ErrorCode::InvalidParams,
                cad_words::Text::verbatim(e.to_string()),
            )
        };
        match method {
            pa::PART_RESULT => {
                let p: pa::PartResultParams = serde_json::from_value(params).map_err(bad)?;
                self.doc(p.doc)?;
                let key = held_key(&p.result.path, &p.result.uid);
                if let Some(inner) = p.result.inner {
                    self.part_inner.insert((p.doc, key.clone()), inner);
                }
                self.part_results.insert(
                    (p.doc, key),
                    p.result.bodies.into_iter().map(|b| b.version).collect(),
                );
                Ok((json!(null), vec![]))
            }
            pa::PART_HELD => {
                let p: pa::PartHeldParams = serde_json::from_value(params).map_err(bad)?;
                let versions = self
                    .part_results
                    .get(&(p.doc, held_key(&p.path, &p.uid)))
                    .cloned()
                    .unwrap_or_default();
                Ok((
                    json!(pa::PartHeldResult {
                        versions,
                        uses: vec![],
                        sheets: vec![],
                        sets: vec![],
                        flexible: false,
                    }),
                    vec![],
                ))
            }
            pa::PART_CLOSED => {
                let p: pa::PartHeldParams = serde_json::from_value(params).map_err(bad)?;
                let key = (p.doc, held_key(&p.path, &p.uid));
                self.part_results.remove(&key);
                self.part_inner.remove(&key);
                Ok((json!(null), vec![]))
            }
            // as the engine: kept, read by the next update
            pa::FOUND_PARTS => {
                let p: pa::FoundPartsParams = serde_json::from_value(params).map_err(bad)?;
                self.doc(p.doc)?;
                self.found.extend(p.found);
                Ok((json!(null), vec![]))
            }
            // the mock's parts are one body each: nothing to split
            pa::SPLIT | pa::SPLIT_PLAN => Err((
                ErrorCode::InvalidParams,
                cad_words::Text::from(words::THE_MOCKS_PARTS_HAVE_ONE_BODY),
            )),
            // the mock's assemblies hold parts alone, each
            // in a file of its own
            pa::MAKE_SUB
            | pa::MAKE_SUB_PLAN
            | pa::DISSOLVE_SUB
            | pa::DISSOLVE_SUB_PLAN
            | pa::NEW_INSIDE
            | pa::SAVE_OUT
            | pa::TAKE_IN
            | pa::RENAME_INSIDE => Err((
                ErrorCode::InvalidParams,
                cad_words::Text::from(words::THE_MOCK_MAKES_NO_SUB_ASSEMBLIES),
            )),
            pa::INSERT => {
                let p: pa::InsertParams = serde_json::from_value(params).map_err(bad)?;
                // the mock's parts are one body each: none to split
                if !p.bodies.is_empty() {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::THE_MOCKS_PARTS_HAVE_ONE_BODY),
                    ));
                }
                let (part, sub) = source_of(self, p.doc, &p.source)?;
                // as the engine starts it: what is hidden in it now, no link
                // after. The mock's parts are one body each.
                let hidden = sub.as_deref().map(asm::hidden_inside).unwrap_or_default();
                let visible = sub.is_some() || p.hidden.as_ref().is_none_or(Vec::is_empty);
                let d = self.doc_mut(p.doc)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                let instance = a.instances(&part).map(|c| c.instance).max().unwrap_or(0) + 1;
                let first = a.components.is_empty();
                let name = unique(d, &part.label);
                let before = d.step();
                d.tree.objects.insert(
                    name.clone(),
                    summary(&name, &part.label, FeatureKind::Component, visible),
                );
                let label = part.label.clone();
                if let Some(a) = d.tree.assembly.as_mut() {
                    a.components.push(Component {
                        name: name.clone(),
                        label: label.clone(),
                        instance,
                        part,
                        placement: p.placement.unwrap_or_default(),
                        fixed: first,
                        visible,
                        dof: 0,
                        over: false,
                        sub,
                        own_bodies: vec![],
                        hidden,
                        // the mock's mesh of it is one shape: nothing to leave out
                        hidden_bodies: vec![],
                        left_out: false,
                        suppressed: false,
                        mesh: Default::default(),
                        missing_configuration: None,
                        pattern: None,
                        body: None,
                        missing_body: None,
                        piece: false,
                        argument_expressions: Default::default(),
                        arguments_elsewhere: vec![],
                        uses_elsewhere: vec![],
                    });
                }
                solve(d);
                d.end_step(before, &format!("Insert {label}"));
                self.parts_again(p.doc);
                result(self.doc(p.doc)?, Some(name))
            }
            // as the engine copies: what each is, as held
            pa::COPY => {
                let p: pa::CopyParams = serde_json::from_value(params).map_err(bad)?;
                if p.components.is_empty() {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::COPY_TAKES_THE_COMPONENTS_TO_COPY),
                    ));
                }
                if !p.placements.is_empty() && p.placements.len() != p.components.len() {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::COPY_TAKES_ONE_PLACEMENT_FOR_EACH),
                    ));
                }
                let d = self.doc_mut(p.doc)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                let mut from = vec![];
                for (i, n) in p.components.iter().enumerate() {
                    let mut c = a
                        .component(n)
                        .ok_or((
                            ErrorCode::ObjectNotFound,
                            cad_words::Text::verbatim(n.to_string()),
                        ))?
                        .clone();
                    if let Some(at) = p.placements.get(i) {
                        c.placement = *at;
                    }
                    from.push(c);
                }
                let step = match from.as_slice() {
                    [c] => format!("Paste {}", c.label),
                    _ => format!("Paste {} Components", from.len()),
                };
                let before = d.step();
                let mut copies = vec![];
                for c in from {
                    let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                    let instance = a.instances(&c.part).map(|c| c.instance).max().unwrap_or(0) + 1;
                    let name = unique(d, &c.label);
                    d.tree.objects.insert(
                        name.clone(),
                        summary(&name, &c.label, FeatureKind::Component, true),
                    );
                    if let Some(a) = d.tree.assembly.as_mut() {
                        a.components.push(Component {
                            name: name.clone(),
                            instance,
                            fixed: false,
                            visible: true,
                            dof: 0,
                            over: false,
                            ..c
                        });
                    }
                    copies.push(name);
                }
                solve(d);
                d.end_step(before, &step);
                Ok((
                    json!(pa::AssemblyResult {
                        tree: d.tree(),
                        made: copies.first().cloned(),
                        copies,
                        verdicts: pa_verdicts(),
                        against: vec![],
                    }),
                    vec![],
                ))
            }
            pa::SET_HIDDEN => {
                let p: pa::SetHiddenParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let a = d.tree.assembly.as_mut().ok_or_else(no_assembly)?;
                let c = a
                    .components
                    .iter_mut()
                    .find(|c| c.name == p.component)
                    .ok_or((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(p.component.to_string()),
                    ))?;
                if c.hidden.contains(&p.item) == p.hidden {
                    return result(d, None);
                }
                let before = d.step();
                let a = d.tree.assembly.as_mut().ok_or_else(no_assembly)?;
                let c = a
                    .components
                    .iter_mut()
                    .find(|c| c.name == p.component)
                    .ok_or((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(p.component.to_string()),
                    ))?;
                c.hidden.retain(|h| *h != p.item);
                if p.hidden {
                    c.hidden.push(p.item);
                    c.hidden.sort();
                }
                let step = if p.hidden {
                    asm::HIDE_STEP
                } else {
                    asm::SHOW_STEP
                };
                d.end_step(before, step);
                result(d, None)
            }
            pa::SET_VISIBLE => {
                let p: pa::SetVisibleParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                let mut changing = vec![];
                for n in &p.components {
                    let c = a.component(n).ok_or((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(n.to_string()),
                    ))?;
                    if c.visible != p.visible {
                        changing.push(n.clone());
                    }
                }
                if changing.is_empty() {
                    return result(d, None);
                }
                let before = d.step();
                for n in &changing {
                    if let Some(o) = d.tree.objects.get_mut(n) {
                        o.visible = p.visible;
                    }
                    follow(d, n, Some(p.visible), None);
                }
                let step = if p.visible {
                    asm::SHOW_STEP
                } else {
                    asm::HIDE_STEP
                };
                d.end_step(before, step);
                result(d, None)
            }
            // Copies of components along or round
            pa::PATTERN => {
                let p: pa::PatternParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                if p.seeds.is_empty() {
                    return Err(refuse(cad_words::Text::from(
                        words::PICK_THE_COMPONENTS_TO_COPY,
                    )));
                }
                for s in &p.seeds {
                    let c = a.component(s).ok_or((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(s.to_string()),
                    ))?;
                    if c.pattern.is_some() {
                        return Err(refuse(cad_words::Text::from(
                            words::A_PATTERNS_COPY_IS_PLACED_BY,
                        )));
                    }
                }
                if p.how.count() < 2 || p.how.rows().is_some_and(|r| r.count < 2) {
                    return Err(refuse(cad_words::Text::from(
                        words::A_PATTERN_MAKES_2_INSTANCES_OR,
                    )));
                }
                let skip = p.how.skipped(&p.skip);
                if p.how.copies(&skip).next().is_none() {
                    return Err(refuse(cad_words::Text::from(
                        words::SKIP_FEWER_INSTANCES_EVERY_COPY_IS,
                    )));
                }
                if p.how.total() * p.seeds.len() as u64 > 1000 {
                    return Err(refuse(cad_words::Text::from(
                        words::A_PATTERN_CAN_MAKE_AT_MOST,
                    )));
                }
                let circular = matches!(p.how, asm::PatternHow::Circular { .. });
                let e = entity_of(a, &p.along).map_err(refuse)?;
                if asm::pattern_axis(&e, circular).is_none() {
                    return Err(refuse(cad_words::Text::from(if circular {
                        words::PICK_AN_AXIS_A_STRAIGHT_EDGE
                    } else {
                        words::PICK_A_STRAIGHT_EDGE_A_FLAT
                    })));
                }
                // its second direction, with its rows and only with them
                let across = p.across.clone().filter(|_| p.how.rows().is_some());
                if p.how.rows().is_some() {
                    let found = across.as_ref().map(|r| entity_of(a, r)).transpose();
                    let found = found.map_err(refuse)?;
                    if found.and_then(|e| asm::pattern_axis(&e, false)).is_none() {
                        return Err(refuse(cad_words::Text::from(
                            words::PICK_ITS_SECOND_DIRECTION,
                        )));
                    }
                }
                let base = if circular { "CirPattern" } else { "LPattern" };
                let name = match &p.pattern {
                    Some(n) if a.patterns.iter().any(|x| &x.name == n) => n.clone(),
                    Some(_) => {
                        return Err(refuse(cad_words::Text::from(
                            words::THAT_PATTERN_IS_NO_LONGER_IN,
                        )));
                    }
                    None => (1..)
                        .map(|n| ObjectName(format!("{base}{n}")))
                        .find(|n| !d.tree.objects.contains_key(n))
                        .unwrap_or_default(),
                };
                let before = d.step();
                let view = asm::ComponentPattern {
                    name: name.clone(),
                    label: name.to_string(),
                    seeds: p.seeds.clone(),
                    how: p.how,
                    along: p.along.clone(),
                    flip: p.flip,
                    flip_across: p.flip_across && across.is_some(),
                    across,
                    problem: None,
                    skip,
                    // as typed: the mock binds nothing, the numbers sent are
                    // what they come to
                    expressions: p
                        .expressions
                        .iter()
                        .filter(|(k, _)| {
                            k.as_str() == "count"
                                || k.as_str() == if circular { "angle" } else { "spacing" }
                                || (p.how.rows().is_some()
                                    && matches!(k.as_str(), "count2" | "spacing2"))
                        })
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect(),
                };
                let step = if p.pattern.is_some() {
                    format!("Edit {name}")
                } else {
                    name.to_string()
                };
                d.tree.objects.insert(
                    name.clone(),
                    summary(&name, name.as_str(), FeatureKind::ComponentPattern, false),
                );
                if let Some(a) = d.tree.assembly.as_mut() {
                    a.patterns.retain(|x| x.name != name);
                    a.patterns.push(view);
                }
                sync_copies(d);
                solve(d);
                d.end_step(before, &step);
                result(d, Some(name))
            }
            // The mock's boxes are drawn alike at either
            // Components put after another, or first
            pa::REORDER if !params["mates"].as_array().is_none_or(Vec::is_empty) => {
                // mates
                let p: pa::ReorderParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                for n in p.mates.iter().chain(p.after.iter()) {
                    a.mate(n).ok_or((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(n.to_string()),
                    ))?;
                }
                let names: Vec<ObjectName> = a.mates.iter().map(|m| m.name.clone()).collect();
                let order = asm::moved(&names, &p.mates, p.after.as_ref());
                if order == names || p.after.as_ref().is_some_and(|x| p.mates.contains(x)) {
                    return result(d, None);
                }
                let before = d.step();
                if let Some(a) = d.tree.assembly.as_mut() {
                    let mut list = std::mem::take(&mut a.mates);
                    for n in &order {
                        if let Some(i) = list.iter().position(|m| &m.name == n) {
                            a.mates.push(list.remove(i));
                        }
                    }
                }
                solve(d);
                d.end_step(before, asm::MATE_REORDER_STEP);
                result(d, None)
            }
            pa::REORDER => {
                let p: pa::ReorderParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                for n in p.components.iter().chain(p.after.iter()) {
                    a.component(n).ok_or((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(n.to_string()),
                    ))?;
                }
                let names: Vec<ObjectName> = a.components.iter().map(|c| c.name.clone()).collect();
                let order = asm::moved(&names, &p.components, p.after.as_ref());
                if order == names || p.after.as_ref().is_some_and(|x| p.components.contains(x)) {
                    return result(d, None);
                }
                let before = d.step();
                if let Some(a) = d.tree.assembly.as_mut() {
                    let mut list = std::mem::take(&mut a.components);
                    for n in &order {
                        if let Some(i) = list.iter().position(|c| &c.name == n) {
                            a.components.push(list.remove(i));
                        }
                    }
                }
                d.end_step(before, asm::REORDER_STEP);
                result(d, None)
            }
            pa::SET_MESH => {
                let p: pa::SetMeshParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                let mut changing = vec![];
                for n in &p.components {
                    let c = a.component(n).ok_or((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(n.to_string()),
                    ))?;
                    if c.mesh != p.level {
                        changing.push(n.clone());
                    }
                }
                if changing.is_empty() {
                    return result(d, None);
                }
                let before = d.step();
                if let Some(a) = d.tree.assembly.as_mut() {
                    for c in a
                        .components
                        .iter_mut()
                        .filter(|c| changing.contains(&c.name))
                    {
                        c.mesh = p.level;
                    }
                }
                d.end_step(before, asm::MESH_STEP);
                result(d, None)
            }
            // the mock keeps no file inside another
            pa::RELINK => {
                let p: pa::RelinkParams = serde_json::from_value(params).map_err(bad)?;
                result(self.doc_mut(p.doc)?, None)
            }
            pa::REPLACE => {
                let p: pa::ReplaceParams = serde_json::from_value(params).map_err(bad)?;
                let (part, sub) = source_of(self, p.doc, &p.source)?;
                let d = self.doc_mut(p.doc)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                if p.components.is_empty() {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::REPLACE_TAKES_THE_COMPONENTS_TO_POINT),
                    ));
                }
                for n in &p.components {
                    if a.component(n).is_none() {
                        return Err((
                            ErrorCode::ObjectNotFound,
                            cad_words::Text::verbatim(n.to_string()),
                        ));
                    }
                }
                let before = d.step();
                let label = part.label.clone();
                if let Some(a) = d.tree.assembly.as_mut() {
                    for c in a
                        .components
                        .iter_mut()
                        .filter(|c| p.components.contains(&c.name))
                    {
                        // a label the user gave stays; the part's follows it
                        if c.label == c.part.label {
                            c.label = label.clone();
                        }
                        let was = std::mem::replace(&mut c.part, part.clone());
                        // another version of the same part: the use it was
                        if was.uid.is_some() && was.uid == c.part.uid {
                            c.part.configuration = was.configuration;
                            c.part.arguments = was.arguments;
                        }
                        c.sub = sub.clone();
                    }
                }
                solve(d);
                d.end_step(before, &format!("Replace with {label}"));
                result(d, None)
            }
            pa::MOVE => {
                let p: pa::MoveParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                let c = a.component(&p.component).ok_or((
                    ErrorCode::ObjectNotFound,
                    cad_words::Text::verbatim(p.component.to_string()),
                ))?;
                let fixed = c.fixed;
                let place = |d: &mut MockDoc| {
                    match p.pull {
                        // inside a flexible sub-assembly, where it was asked:
                        // the mock solves nothing in there
                        _ if !p.within.is_empty() => {
                            if let Some(a) = d.tree.assembly.as_mut()
                                && let Some(c) =
                                    a.components.iter_mut().find(|c| c.name == p.component)
                                && p.pull.is_none()
                            {
                                let up = &p.within[..p.within.len() - 1];
                                let at = asm::inner_placement(c, up).unwrap_or_default();
                                if let Some(inner) = c.sub.as_deref_mut() {
                                    let to = at.inverse().then(&p.placement);
                                    asm::put_inner(inner, &p.within, to);
                                }
                            }
                        }
                        _ if fixed => {}
                        Some(pull) => pull_component(d, &p.component, pull),
                        // where the app's own solve put everything: as it showed
                        None if !p.others.is_empty() => {
                            if let Some(a) = d.tree.assembly.as_mut() {
                                for c in a.components.iter_mut().filter(|c| !c.fixed) {
                                    if c.name == p.component {
                                        c.placement = p.placement;
                                    } else if let Some(o) =
                                        p.others.iter().find(|o| o.component == c.name)
                                    {
                                        c.placement = o.placement;
                                    }
                                }
                            }
                        }
                        None => place_component(d, &p.component, p.placement),
                    }
                    solve_preferring(d, Some(&p.component));
                };
                let name = if p.rotate {
                    "Rotate Component"
                } else {
                    "Move Component"
                };
                match p.phase {
                    None => {
                        let before = d.step();
                        place(d);
                        d.end_step(before, name);
                    }
                    Some(pa::MovePhase::Begin) => {
                        d.drag = d.step();
                        place(d);
                    }
                    Some(pa::MovePhase::Update) => place(d),
                    Some(pa::MovePhase::End) => {
                        let before = d.drag.take();
                        d.end_step(before, name);
                    }
                    Some(pa::MovePhase::Cancel) => {
                        if let Some(snap) = d.drag.take() {
                            d.restore(snap);
                        }
                    }
                }
                result(d, None)
            }
            pa::FIX => {
                let p: pa::FixParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                for n in &p.components {
                    if a.component(n).is_none() {
                        return Err((
                            ErrorCode::ObjectNotFound,
                            cad_words::Text::verbatim(n.to_string()),
                        ));
                    }
                }
                let before = d.step();
                if let Some(a) = d.tree.assembly.as_mut() {
                    for c in a.components.iter_mut() {
                        if p.components.contains(&c.name) {
                            c.fixed = p.fixed;
                        }
                    }
                }
                solve(d);
                d.end_step(before, if p.fixed { "Fix" } else { "Float" });
                result(d, None)
            }
            pa::SET_FLEXIBLE => {
                let p: pa::FlexibleParams = serde_json::from_value(params).map_err(bad)?;
                self.parts_again(p.doc);
                let d = self.doc_mut(p.doc)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                let moves = |c: &Component| a.parts.get(&c.part.key()).is_some_and(|l| l.moves);
                for n in p.components.iter().filter(|_| p.flexible) {
                    let c = a.component(n).filter(|c| c.part.flexible.is_none());
                    if let Some(c) = c.filter(|c| !moves(c)) {
                        use cad_words::engine::assembly as words;
                        return Err((
                            ErrorCode::InvalidParams,
                            words::nothing_inside_name_can_move(c.display_name()),
                        ));
                    }
                }
                let before = d.step();
                if let Some(a) = d.tree.assembly.as_mut() {
                    for c in a.components.iter_mut().filter(|c| c.sub.is_some()) {
                        if p.components.contains(&c.name) {
                            c.part.flexible = p.flexible.then(|| c.name.clone());
                        }
                    }
                }
                let step = if p.flexible {
                    "Make Flexible"
                } else {
                    "Make Rigid"
                };
                d.end_step(before, step);
                // its insides as its sub-assembly has them again
                self.subs_again(p.doc);
                self.parts_again(p.doc);
                let d = self.doc_mut(p.doc)?;
                solve(d);
                result(d, None)
            }
            pa::MATE_CREATE | pa::MATE_UPDATE => {
                // the mate its tool's call asks for (protocol 4)
                let (spec, existing, doc_id) = if method == pa::MATE_CREATE {
                    let p: pa::MateCreateParams = serde_json::from_value(params).map_err(bad)?;
                    (
                        MateAsk::of_call(&p.call, &p.expressions).map_err(|m| {
                            (ErrorCode::InvalidParams, cad_words::Text::verbatim(m))
                        })?,
                        None,
                        p.doc,
                    )
                } else {
                    let p: pa::MateUpdateParams = serde_json::from_value(params).map_err(bad)?;
                    (
                        MateAsk::of_call(&p.call, &p.expressions).map_err(|m| {
                            (ErrorCode::InvalidParams, cad_words::Text::verbatim(m))
                        })?,
                        Some(p.mate),
                        p.doc,
                    )
                };
                let d = self.doc_mut(doc_id)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                check_spec(a, &spec)?;
                if let Some(m) = &existing
                    && a.mate(m).is_none()
                {
                    return Err((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(m.to_string()),
                    ));
                }
                let before = d.step();
                let a = d.tree.assembly.as_mut().ok_or_else(no_assembly)?;
                let old = existing.as_ref().and_then(|m| a.mate(m)).cloned();
                // the alignment: as asked, else as they point now
                let now = match (entity_of(a, &spec.first), entity_of(a, &spec.second)) {
                    (Ok(ea), Ok(eb)) => {
                        let pl = |r: &MateRef| a.placement_of(&r.component);
                        asm::alignment_now(
                            &ea.placed(&pl(&spec.first).unwrap_or_default()),
                            &eb.placed(&pl(&spec.second).unwrap_or_default()),
                        )
                    }
                    _ => MateAlign::Aligned,
                };
                let align = spec.align.unwrap_or(now);
                start_aligned(a, &spec, align);
                let flip = spec.flip;
                let name = match &existing {
                    Some(n) => n.clone(),
                    None => {
                        let n = unique(d, "Mate");
                        d.next_object += 1;
                        n
                    }
                };
                let a = d.tree.assembly.as_mut().ok_or_else(no_assembly)?;
                let label = match &old {
                    // a mate named for its kind follows a change of kind
                    Some(o)
                        if o.kind != spec.kind && o.label.starts_with(o.kind.display_name()) =>
                    {
                        next_label(a, spec.kind)
                    }
                    Some(o) => o.label.clone(),
                    None => next_label(a, spec.kind),
                };
                let mate = Mate {
                    name: name.clone(),
                    label: label.clone(),
                    kind: spec.kind,
                    first: spec.first.clone(),
                    second: spec.second.clone(),
                    align,
                    // with limits, where it was put (the engine reads where
                    // it is)
                    value: (spec.kind.has_value())
                        .then(|| spec.value.or_else(|| old.as_ref()?.value))
                        .flatten()
                        .or(spec.kind.has_value().then_some(0.0)),
                    flip,
                    limits: spec.limits.clone(),
                    align_axes: spec.align_axes,
                    expression: spec.expression.clone(),
                    suppressed: old.as_ref().is_some_and(|o| o.suppressed),
                    left_out: old.as_ref().is_some_and(|o| o.left_out),
                    status: MateStatus::Ok,
                };
                // Lock holds them where they are now
                if spec.kind == MateKind::Lock {
                    let pl = |r: &MateRef| a.placement_of(&r.component);
                    let rel = pl(&spec.first)
                        .unwrap_or_default()
                        .inverse()
                        .then(&pl(&spec.second).unwrap_or_default());
                    d.locks.insert(name.clone(), rel);
                }
                let a = d.tree.assembly.as_mut().ok_or_else(no_assembly)?;
                match a.mates.iter_mut().find(|m| m.name == name) {
                    Some(m) => *m = mate,
                    None => a.mates.push(mate),
                }
                d.tree.objects.insert(
                    name.clone(),
                    summary(&name, &label, FeatureKind::Mate, false),
                );
                if let Some(o) = d.tree.objects.get_mut(&name) {
                    o.label = label.clone();
                }
                // the first pick's component goes to the second's, the
                // second's to a plane or axis of the assembly itself
                let of = |n: &ObjectName| {
                    d.tree
                        .assembly
                        .as_ref()
                        .is_some_and(|a| a.component(n).is_some())
                };
                let mover = match of(&spec.first.component) {
                    true => spec.first.component.clone(),
                    false => spec.second.component.clone(),
                };
                solve_preferring(d, Some(&mover));
                let step = match &existing {
                    Some(_) => format!("Edit {label}"),
                    None => label,
                };
                d.end_step(before, &step);
                // both entities used
                let mut verdicts = pa_verdicts();
                verdicts.insert(
                    "entities".into(),
                    vec![cad_tools::Verdict::Ok, cad_tools::Verdict::Ok],
                );
                let against = against(d, &name);
                Ok((
                    json!(pa::AssemblyResult {
                        tree: d.tree(),
                        made: Some(name),
                        copies: vec![],
                        verdicts,
                        against,
                    }),
                    vec![],
                ))
            }
            pa::COMPONENT_SUPPRESS => {
                let p: pa::ComponentSuppressParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                for n in &p.components {
                    match a.component(n) {
                        None => {
                            return Err((
                                ErrorCode::ObjectNotFound,
                                cad_words::Text::verbatim(n.to_string()),
                            ));
                        }
                        Some(c) if c.pattern.is_some() => {
                            return Err((
                                ErrorCode::InvalidParams,
                                words::a_pattern_places_display_name_change(c.display_name()),
                            ));
                        }
                        Some(_) => {}
                    }
                }
                let before = d.step();
                // always in the configuration showing, as the
                // engine's `Model::suppress_here`
                let own: Vec<ObjectName> = d
                    .tree
                    .assembly
                    .as_ref()
                    .map(|a| {
                        a.components
                            .iter()
                            .filter(|c| p.components.contains(&c.name) && c.suppressed)
                            .map(|c| c.name.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                let here = d.configs.suppress_here(&p.components, p.suppressed, &own);
                if let Some(a) = d.tree.assembly.as_mut() {
                    // a seed's copies go with it
                    let seeds = p.components.clone();
                    for c in a.components.iter_mut() {
                        let copy_of = c.pattern.as_ref().is_some_and(|x| seeds.contains(&x.seed));
                        if !here && (seeds.contains(&c.name) || copy_of) {
                            c.suppressed = p.suppressed;
                        } else if here && !p.suppressed && seeds.contains(&c.name) {
                            c.suppressed = false;
                        }
                    }
                    if here {
                        let proxy = crate::mock_configurations::proxy(a);
                        crate::mock_configurations::settle(&d.configs, a, proxy);
                    }
                }
                solve(d);
                d.end_step(
                    before,
                    if p.suppressed {
                        "Suppress"
                    } else {
                        "Unsuppress"
                    },
                );
                result(d, None)
            }
            pa::MATE_SUPPRESS => {
                let p: pa::SuppressParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                for m in &p.mates {
                    if a.mate(m).is_none() {
                        return Err((
                            ErrorCode::ObjectNotFound,
                            cad_words::Text::verbatim(m.to_string()),
                        ));
                    }
                }
                let before = d.step();
                // always in the configuration showing
                let own: Vec<ObjectName> = d
                    .tree
                    .assembly
                    .as_ref()
                    .map(|a| {
                        a.mates
                            .iter()
                            .filter(|m| p.mates.contains(&m.name) && m.suppressed)
                            .map(|m| m.name.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                let here = d.configs.suppress_here(&p.mates, p.suppressed, &own);
                if let Some(a) = d.tree.assembly.as_mut() {
                    for m in a.mates.iter_mut() {
                        if p.mates.contains(&m.name) && (!here || !p.suppressed) {
                            m.suppressed = p.suppressed && !here;
                        }
                    }
                    if here {
                        let proxy = crate::mock_configurations::proxy(a);
                        crate::mock_configurations::settle(&d.configs, a, proxy);
                    }
                }
                solve(d);
                d.end_step(
                    before,
                    if p.suppressed {
                        "Suppress"
                    } else {
                        "Unsuppress"
                    },
                );
                result(d, None)
            }
            pa::UPDATE => {
                let p: doc::DocParams = serde_json::from_value(params).map_err(bad)?;
                let found = self.find_parts(p.doc)?;
                let d = self.doc_mut(p.doc)?;
                if let Some(a) = d.tree.assembly.as_mut() {
                    for (name, path, uid, missing) in found {
                        if let Some(c) = a.components.iter_mut().find(|c| c.name == name) {
                            c.part.path = path;
                            if uid.is_some() {
                                c.part.uid = uid;
                            }
                            c.part.missing = missing;
                        }
                    }
                }
                self.subs_again(p.doc);
                let d = self.doc_mut(p.doc)?;
                solve(d);
                result(d, None)
            }
            pa::ENTITIES => {
                let p: pa::EntitiesParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc(p.doc)?;
                let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
                let entities: Vec<Option<Entity>> =
                    p.refs.iter().map(|r| entity_of(a, r).ok()).collect();
                Ok((
                    json!(pa::EntitiesResult {
                        entities,
                        ..Default::default()
                    }),
                    vec![],
                ))
            }
            _ => Err((
                ErrorCode::MethodNotFound,
                cad_words::Text::verbatim(method.to_owned()),
            )),
        }
    }

    /// Where each component's part is now: its file (open or on disk,
    /// as FreeCAD links it), else an open part with its uid, else a file
    /// of its name next to the assembly. The file first: versions of one
    /// part share its uid (the PDM's).
    fn find_parts(&self, doc: DocId) -> Result<Vec<Found>, Fail> {
        let d = self.doc(doc)?;
        let Some(a) = &d.tree.assembly else {
            return Ok(vec![]);
        };
        let here = d.tree.path.as_deref().and_then(Path::parent);
        Ok(a.components
            .iter()
            .map(|c| {
                if c.part.path.as_ref().is_some_and(|p| {
                    p.exists() || self.docs.values().any(|o| o.tree.path.as_ref() == Some(p))
                }) {
                    return (c.name.clone(), c.part.path.clone(), None, false);
                }
                // where its file went, by its uid
                if let Some(to) = c.part.uid.as_ref().and_then(|u| self.found.get(u)) {
                    return (c.name.clone(), Some(to.clone()), None, false);
                }
                let by_uid = c.part.uid.as_ref().and_then(|u| {
                    self.docs
                        .values()
                        .find(|o| o.tree.uid.as_ref() == Some(u))
                        .map(|o| (o.tree.path.clone(), o.tree.uid.clone()))
                });
                if let Some((path, uid)) = by_uid {
                    return (c.name.clone(), path.or(c.part.path.clone()), uid, false);
                }
                // beside the assembly by its name, as the engine finds it: a
                // part's file, an assembly's, or one named before each kind
                // had its own extension
                let beside = here.and_then(|h| {
                    [
                        cad_brand::PART_EXT,
                        cad_brand::ASSEMBLY_EXT,
                        cad_brand::STORE_EXT,
                    ]
                    .into_iter()
                    .map(|x| h.join(format!("{}.{x}", c.part.label)))
                    .find(|b| b.exists())
                });
                if let Some(b) = beside {
                    return (c.name.clone(), Some(b), None, false);
                }
                (c.name.clone(), c.part.path.clone(), None, true)
            })
            .collect())
    }

    /// What each sub-assembly in `doc` has in it now.
    fn subs_again(&mut self, doc: DocId) {
        let Ok(d) = self.doc(doc) else {
            return;
        };
        let Some(a) = &d.tree.assembly else {
            return;
        };
        let found: Vec<(ObjectName, Option<Vec<InnerComponent>>)> = a
            .components
            .iter()
            .filter(|c| !c.part.missing)
            .map(|c| (c.name.clone(), sub_of(self, doc, &c.part)))
            .collect();
        if let Ok(d) = self.doc_mut(doc)
            && let Some(a) = d.tree.assembly.as_mut()
        {
            for (name, sub) in found {
                if let Some(c) = a.components.iter_mut().find(|c| c.name == name) {
                    c.sub = sub;
                }
            }
        }
    }

    /// The parts of an assembly just opened: found again, or missing.
    pub(super) fn assembly_opened(&mut self, doc: DocId) {
        if let Ok(found) = self.find_parts(doc)
            && let Ok(d) = self.doc_mut(doc)
        {
            if let Some(a) = d.tree.assembly.as_mut() {
                for (name, path, uid, missing) in found {
                    if let Some(c) = a.components.iter_mut().find(|c| c.name == name) {
                        c.part.path = path;
                        if uid.is_some() {
                            c.part.uid = uid;
                        }
                        c.part.missing = missing;
                    }
                }
            }
            self.subs_again(doc);
            self.parts_again(doc);
            if let Ok(d) = self.doc_mut(doc) {
                solve(d);
            }
        }
    }

    /// What the app shows of each part the components use (the engine's
    /// `linked_parts`): the mock's parts are one shape
    /// each, so only their display states and own materials, from the part
    /// open here, else its file.
    pub(super) fn parts_again(&mut self, doc: DocId) {
        let Ok(d) = self.doc(doc) else {
            return;
        };
        let Some(a) = &d.tree.assembly else {
            return;
        };
        let mut parts = BTreeMap::new();
        for c in a.components.iter().filter(|c| !c.part.missing) {
            let key = c.part.key();
            if parts.contains_key(&key) {
                continue;
            }
            let open = self.docs.values().find(|o| {
                (c.part.path.is_some() && o.tree.path == c.part.path)
                    || (c.part.uid.is_some() && o.tree.uid == c.part.uid)
            });
            let read = match open {
                Some(o) => Some((
                    o.data.clone(),
                    o.configs.clone(),
                    o.tree.part.clone(),
                    o.tree.assembly.as_ref().is_some_and(moves),
                )),
                None => c
                    .part
                    .path
                    .as_deref()
                    .and_then(|p| super::mock_files::read(p).ok().flatten())
                    .map(|f| {
                        let moves = f.tree.assembly.as_ref().is_some_and(moves);
                        (f.data, f.configs, f.tree.part, moves)
                    }),
            };
            let Some((data, configs, part, moves)) = read else {
                continue;
            };
            // its configurations, and the one this use is: the one it
            // names where the part has it, else the part's default
            let configurations: Vec<cad_core::assembly::PartConfiguration> = configs
                .list
                .iter()
                .map(|x| cad_core::assembly::PartConfiguration {
                    id: x.id,
                    name: x.name.clone(),
                    default: x.id == configs.default,
                    status: (configs.list.len() > 1).then(|| configs.status(x.id)),
                    // the mock adds nothing to Imbrex
                    part_number: None,
                    numbers: Default::default(),
                    display_only: x.display_only,
                })
                .collect();
            let configuration = c
                .part
                .configuration
                .filter(|id| configurations.iter().any(|x| x.id == *id))
                .or_else(|| configurations.iter().find(|x| x.default).map(|x| x.id));
            // what its properties come to as that configuration
            let properties = part
                .as_ref()
                .map(|p| configs.property_values(p, configuration))
                .unwrap_or_default();
            parts.insert(
                key,
                LinkedPart {
                    bodies: vec![],
                    display_states: data.get("display_states").cloned(),
                    exploded: None,
                    materials: data.get("materials").cloned(),
                    // the mock puts no assembly inside another
                    parts: Default::default(),
                    configurations,
                    configuration,
                    properties,
                    numbers: Default::default(),
                    body_checks: None,
                    algo: None,
                    interface: vec![],
                    interface_uses: vec![],
                    moves,
                    joints: None,
                },
            );
        }
        if let Ok(d) = self.doc_mut(doc) {
            let configs = d.configs.clone();
            if let Some(a) = d.tree.assembly.as_mut() {
                a.parts = parts;
                again(&configs, a);
            }
        }
    }

    /// `configuration.build` of an assembly's configuration: the
    /// configuration of each part it uses stands built in the part open
    /// here (the engine's `assembly::build`).
    pub(super) fn build_used(&mut self, doc: DocId, id: cad_core::ids::ConfigurationId) {
        let Ok(d) = self.doc(doc) else {
            return;
        };
        let Some(a) = &d.tree.assembly else {
            return;
        };
        let Some(there) = d.configs.list.iter().find(|c| c.id == id) else {
            return;
        };
        let uses: Vec<(PartLink, Option<cad_core::ids::ConfigurationId>)> = a
            .components
            .iter()
            .filter(|c| !c.part.missing && !there.left_out.contains(&c.name))
            .map(|c| {
                let asked = there
                    .uses
                    .get(&c.name)
                    .copied()
                    .unwrap_or(c.part.configuration);
                (c.part.clone(), asked)
            })
            .collect();
        for (part, asked) in uses {
            let open = self.docs.values_mut().find(|o| {
                (part.path.is_some() && o.tree.path == part.path)
                    || (part.uid.is_some() && o.tree.uid == part.uid)
            });
            let Some(o) = open else {
                continue;
            };
            let want = asked
                .filter(|id| o.configs.list.iter().any(|x| x.id == *id))
                .unwrap_or(o.configs.default);
            o.configs.built.insert(want);
            if let Some(p) = o.tree.part.as_mut() {
                o.configs.sync(p);
            }
        }
        self.parts_again(doc);
    }
}

/// After an assembly's parts were found again: a component whose link names
/// a configuration its part no longer has says so, and each of the
/// assembly's configurations stands as the parts it uses do (the engine's
/// `assembly::statuses`).
fn again(configs: &crate::mock_configurations::Configs, a: &mut Assembly) {
    use cad_core::document::ConfigurationStatus as S;
    let Assembly {
        parts,
        components,
        configurations,
        ..
    } = a;
    for c in components.iter_mut() {
        c.missing_configuration = c
            .part
            .configuration
            .filter(|id| {
                parts
                    .get(&c.part.key())
                    .is_some_and(|p| !p.configurations.iter().any(|x| x.id == *id))
            })
            .map(|_| String::new());
    }
    if configs.list.len() < 2 {
        return;
    }
    for listed in configurations.iter_mut() {
        let Some(there) = configs.list.iter().find(|c| c.id == listed.id) else {
            continue;
        };
        let mut worst = S::Built;
        for c in components.iter() {
            if there.left_out.contains(&c.name) || listed.id == configs.showing {
                continue;
            }
            let Some(p) = parts.get(&c.part.key()) else {
                continue;
            };
            let asked = there
                .uses
                .get(&c.name)
                .copied()
                .unwrap_or(c.part.configuration);
            let want = asked
                .filter(|id| p.configurations.iter().any(|x| x.id == *id))
                .or_else(|| p.configurations.iter().find(|x| x.default).map(|x| x.id));
            let said = p
                .configurations
                .iter()
                .find(|x| Some(x.id) == want)
                .and_then(|x| x.status);
            if said == Some(S::OutOfDate) {
                worst = S::OutOfDate;
            }
        }
        listed.status = Some(worst);
    }
}

/// `variable.*` in an assembly: the part variables'
/// rules (`mock_variables`), and the mates bound to them follow (their
/// values from their expressions, solved again); a variable a mate uses is
/// not deleted. The undo step's name.
pub(super) fn variables(
    d: &mut MockDoc,
    method: &str,
    params: &Value,
) -> Result<&'static str, Fail> {
    use cad_protocol::methods::variable;
    let bad = |e: serde_json::Error| {
        (
            ErrorCode::InvalidParams,
            cad_words::Text::verbatim(e.to_string()),
        )
    };
    let a = d.tree.assembly.as_ref().ok_or_else(no_assembly)?;
    let mut part = cad_core::document::Part {
        variables: a.variables.clone(),
        ..Default::default()
    };
    let mut sketches = BTreeMap::new();
    let labels = BTreeMap::new();
    let mut renamed: Option<(String, String)> = None;
    let step = match method {
        variable::SET => {
            let p: variable::SetParams = serde_json::from_value(params.clone()).map_err(bad)?;
            super::mock_variables::set(
                &mut part,
                &mut sketches,
                &labels,
                p.name.trim(),
                p.expression.as_deref(),
                p.comment.as_deref(),
            )
            .map_err(refuse)?
        }
        variable::RENAME => {
            let p: variable::RenameParams = serde_json::from_value(params.clone()).map_err(bad)?;
            super::mock_variables::rename(&mut part, &mut sketches, &labels, &p.from, p.to.trim())
                .map_err(refuse)?;
            renamed = Some((p.from, p.to.trim().to_owned()));
            "Rename Variable"
        }
        _ => {
            let p: variable::DeleteParams = serde_json::from_value(params.clone()).map_err(bad)?;
            let users: Vec<String> = a
                .mates
                .iter()
                .filter(|m| {
                    m.expression
                        .as_deref()
                        .is_some_and(|e| cad_core::expr::uses(e, &p.name))
                })
                .map(|m| m.label.clone())
                .collect();
            if !users.is_empty() {
                return Err(refuse(words::name_is_used_by_join_change(
                    users.join(cad_words::app::LIST_SEPARATOR.text()),
                    &p.name,
                )));
            }
            super::mock_variables::delete(&mut part, &mut sketches, &labels, &p.name)
                .map_err(refuse)?;
            "Delete Variable"
        }
    };
    if let Some(a) = d.tree.assembly.as_mut() {
        a.variables = part.variables;
        if let Some((from, to)) = &renamed {
            for m in a.mates.iter_mut() {
                if let Some(e) = &mut m.expression {
                    *e = cad_core::expr::rename(e, from, to);
                }
            }
        }
    }
    follow_variables(d);
    Ok(step)
}

/// Mates bound to variables take their values again, what uses each
/// variable is said again, and the assembly solves.
pub(super) fn follow_variables(d: &mut MockDoc) {
    let Some(a) = d.tree.assembly.as_mut() else {
        return;
    };
    let vars = a.variables.clone();
    let lookup = |n: &str| {
        vars.iter()
            .find(|v| v.name == n && v.error.is_none())
            .map(|v| v.value)
    };
    for m in a.mates.iter_mut() {
        if let Some(e) = &m.expression
            && let Ok(v) = cad_core::expr::parse(e).and_then(|x| x.eval(&lookup))
        {
            m.value = Some(v);
        }
    }
    for v in a.variables.iter_mut() {
        for m in &a.mates {
            if m.expression
                .as_deref()
                .is_some_and(|e| cad_core::expr::uses(e, &v.name))
                && !v.used_by.contains(&m.label)
            {
                v.used_by.push(m.label.clone());
            }
        }
    }
    solve(d);
}

/// A part's edges (sampled) and vertices, each named.
type Wire = (Vec<(ElementName, Vec<DVec3>)>, Vec<(ElementName, DVec3)>);

/// The mock part's edges (its name, points) and vertices, in its own frame.
fn shape_wire(shape: MockShape) -> Wire {
    let edge = |i: u32| ElementName::new(ElementKind::Edge, i);
    let vertex = |i: u32| ElementName::new(ElementKind::Vertex, i);
    match shape {
        MockShape::Box { size } => {
            let c = box_corners(size);
            let edges = BOX_EDGES
                .iter()
                .enumerate()
                .map(|(i, (a, b))| (edge(i as u32 + 1), vec![c[*a], c[*b]]))
                .collect();
            let vertices = c
                .iter()
                .enumerate()
                .map(|(i, p)| (vertex(i as u32 + 1), *p))
                .collect();
            (edges, vertices)
        }
        MockShape::Cylinder { radius, height } => {
            let ring = |z: f64| -> Vec<DVec3> {
                (0..=SEGMENTS)
                    .map(|k| {
                        let a = TAU * k as f64 / SEGMENTS as f64;
                        DVec3::new(radius * a.cos(), radius * a.sin(), z)
                    })
                    .collect()
            };
            let mut edges = vec![
                (edge(1), ring(height)),
                (
                    edge(2),
                    vec![
                        DVec3::new(radius, 0.0, 0.0),
                        DVec3::new(radius, 0.0, height),
                    ],
                ),
                (edge(3), ring(0.0)),
            ];
            // its outline from the side: lines along the round face a
            // quarter turn apart, named for the face (a silhouette)
            for k in 1..4 {
                let a = std::f64::consts::FRAC_PI_2 * k as f64;
                let (x, y) = (radius * a.cos(), radius * a.sin());
                edges.push((
                    ElementName::new(ElementKind::Face, 1),
                    vec![DVec3::new(x, y, 0.0), DVec3::new(x, y, height)],
                ));
            }
            let vertices = vec![
                (vertex(1), DVec3::new(radius, 0.0, height)),
                (vertex(2), DVec3::new(radius, 0.0, 0.0)),
            ];
            (edges, vertices)
        }
    }
}

/// What a drawing view of the assembly shows: the shown
/// components' edges and vertices placed, leaving out `hide`, or only
/// `only` (a view's ghosts).
pub(super) fn placed_wire(
    d: &MockDoc,
    hide: &[ObjectName],
    only: &[ObjectName],
    state: Option<&cad_protocol::methods::drawing::StateHides>,
    moves: &[cad_protocol::methods::drawing::ExplodedMove],
) -> (
    Vec<super::mock_drawing::PlacedEdge>,
    Vec<super::mock_drawing::PlacedVertex>,
) {
    let (mut edges, mut vertices) = (Vec::new(), Vec::new());
    let Some(a) = &d.tree.assembly else {
        return (edges, vertices);
    };
    for c in &a.components {
        if hide.contains(&c.name) || (!only.is_empty() && !only.contains(&c.name)) {
            continue;
        }
        let shown = state.map_or(c.visible, |s| !s.components.contains(&c.name));
        if c.part.missing || (only.is_empty() && !shown) {
            continue;
        }
        // drawn exploded: a mock component is one body
        let by = glam::DVec3::from_array(cad_protocol::methods::drawing::moved_by(
            moves, &c.name, None,
        ));
        let at = |p| (c.placement.point(p) + by).to_array();
        let (es, vs) = shape_wire(part_shape(&c.part.label));
        for (name, pts) in es {
            let placed = pts.iter().map(|p| at(*p)).collect();
            edges.push((c.name.clone(), name, placed));
        }
        for (name, p) in vs {
            vertices.push((c.name.clone(), name, at(p)));
        }
    }
    (edges, vertices)
}

/// A component's element as a drawing of the assembly references it: where the view draws it, placed as the component is; a
/// cylinder's round face its axis and radius. None: no such component or
/// element.
pub(super) fn component_element(
    d: &MockDoc,
    component: &ObjectName,
    element: &ElementName,
) -> Option<cad_protocol::methods::drawing::ElementGeometry> {
    use cad_protocol::methods::drawing::ElementGeometry;
    let c = d.tree.assembly.as_ref()?.component(component)?;
    if c.part.missing {
        return None;
    }
    let shape = part_shape(&c.part.label);
    if let (MockShape::Cylinder { radius, .. }, Some((ElementKind::Face, 1))) =
        (shape, element.parse())
    {
        return Some(ElementGeometry::Cylinder {
            origin: c.placement.point(DVec3::ZERO).to_array(),
            axis: c.placement.vector(DVec3::Z).to_array(),
            radius,
        });
    }
    let (edges, vertices) = shape_wire(shape);
    if let Some((_, p)) = vertices.iter().find(|(n, _)| n == element) {
        return Some(ElementGeometry::Point {
            at: c.placement.point(*p).to_array(),
        });
    }
    let (_, pts) = edges.iter().find(|(n, _)| n == element)?;
    let placed: Vec<[f64; 3]> = pts
        .iter()
        .map(|p| c.placement.point(*p).to_array())
        .collect();
    Some(match placed.as_slice() {
        [start, end] => ElementGeometry::Line {
            start: *start,
            end: *end,
        },
        _ => ElementGeometry::Curve { points: placed },
    })
}

/// `shape.tessellate` of a component: its part's shape, in its own frame.
pub(super) fn tessellate_component(
    d: &MockDoc,
    object: &ObjectName,
) -> Option<(Value, Vec<Attachment>)> {
    let c = d.tree.assembly.as_ref()?.component(object)?;
    let shape = part_shape(&c.part.label);
    Some(tessellate(shape, &format!("mock-part-{}", c.part.key())))
}

/// `object.delete` in an assembly: a component goes with its mates; a
/// mate alone. Whether it was one.
pub(super) fn delete(d: &mut MockDoc, object: &ObjectName) -> bool {
    let Some(a) = d.tree.assembly.as_mut() else {
        return false;
    };
    let was_component = a.component(object).is_some();
    let was_mate = a.mate(object).is_some();
    // a pattern goes with its copies
    if a.patterns.iter().any(|p| &p.name == object) {
        a.patterns.retain(|p| &p.name != object);
        d.tree.objects.remove(object);
        sync_copies(d);
        solve(d);
        return true;
    }
    if !was_component && !was_mate {
        return false;
    }
    let mut gone = vec![object.clone()];
    if was_component {
        a.components.retain(|c| &c.name != object);
        gone.extend(
            a.mates
                .iter()
                .filter(|m| &m.first.component == object || &m.second.component == object)
                .map(|m| m.name.clone()),
        );
    }
    a.mates.retain(|m| !gone.contains(&m.name));
    for g in &gone {
        d.tree.objects.remove(g);
        d.locks.remove(g);
    }
    sync_copies(d);
    solve(d);
    true
}

/// `object.set_visible` and `object.set_label` on a component or mate.
pub(super) fn follow(
    d: &mut MockDoc,
    object: &ObjectName,
    visible: Option<bool>,
    label: Option<&str>,
) {
    if let Some(a) = d.tree.assembly.as_mut() {
        if let Some(c) = a.components.iter_mut().find(|c| &c.name == object) {
            if let Some(v) = visible {
                c.visible = v;
            }
            if let Some(l) = label {
                c.label = l.to_owned();
            }
        }
        if let Some(m) = a.mates.iter_mut().find(|m| &m.name == object)
            && let Some(l) = label
        {
            m.label = l.to_owned();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockKernel;
    use cad_protocol::assembly::PartSource;
    use futures::executor::block_on;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cad-mock-assembly-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn entities_of_a_box_and_a_pin() {
        let plate = part_shape("Plate");
        assert_eq!(
            entity(plate, &ElementName("Face6".into())),
            Some(Entity::Plane {
                origin: DVec3::new(50.0, 30.0, 10.0),
                normal: DVec3::Z
            })
        );
        let pin = part_shape("Pin");
        assert!(matches!(
            entity(pin, &ElementName("Face1".into())),
            Some(Entity::Cylinder { radius, .. }) if radius == 5.0
        ));
        assert_eq!(entity(pin, &ElementName::default()), Some(Entity::Whole));
        assert_eq!(entity(plate, &ElementName("Face9".into())), None);
    }

    /// A component pattern over the wire, as the engine
    /// makes it: copies of the seed along the assembly's X axis, placed
    /// after it, following it moved; a count lowered takes the last; the
    /// pattern deleted takes them all.
    #[test]
    fn a_component_pattern_over_the_wire() {
        let dir = scratch("pattern-wire");
        let k = MockKernel::spawn().unwrap();
        let c = &k.client;
        let plate = block_on(c.doc_new("Plate", true)).unwrap();
        block_on(c.doc_save(plate.id, Some(&dir.join("Plate.vola")))).unwrap();
        let asm = block_on(c.doc_new_assembly("Row")).unwrap();
        let r =
            block_on(c.assembly_insert(asm.id, PartSource::Open { part: plate.id }, None)).unwrap();
        block_on(c.assembly_insert(asm.id, PartSource::Open { part: plate.id }, None)).unwrap();
        let seed = r.made.unwrap();
        let own = r.tree.assembly.as_ref().unwrap().name.clone();
        let ask = |count: u32, pattern: Option<ObjectName>| pa::PatternParams {
            doc: asm.id,
            pattern,
            seeds: vec![seed.clone()],
            how: asm::PatternHow::Linear {
                spacing: 120.0,
                count,
                rows: None,
            },
            along: MateRef::datum(own.as_str(), asm::Datum::XAxis),
            flip: false,
            across: None,
            flip_across: false,
            skip: vec![],
            expressions: Default::default(),
        };
        let r = block_on(c.assembly_pattern(ask(4, None))).unwrap();
        let made = r.made.clone().unwrap();
        let copies = |t: &cad_core::document::DocumentState| -> Vec<(u32, DVec3)> {
            let mut v: Vec<(u32, DVec3)> = t
                .assembly
                .as_ref()
                .unwrap()
                .components
                .iter()
                .filter_map(|c| Some((c.pattern.as_ref()?.index, c.placement.translation())))
                .collect();
            v.sort_by_key(|x| x.0);
            v
        };
        let row = copies(&r.tree);
        assert_eq!(row.len(), 3);
        for (i, at) in &row {
            assert!(
                at.distance(DVec3::new(120.0 * f64::from(*i), 0.0, 0.0)) < 1e-9,
                "{at}"
            );
        }
        let r = block_on(c.assembly_pattern(ask(2, Some(made.clone())))).unwrap();
        assert_eq!(copies(&r.tree).len(), 1);
        let t = block_on(c.object_delete(asm.id, &made)).unwrap();
        assert!(copies(&t).is_empty());
        assert!(t.assembly.as_ref().unwrap().patterns.is_empty());
    }

    /// Copies over the wire, as the engine makes them: of
    /// the same part, numbered on, floating, unmated, where their originals
    /// are or where they are told; one undo step.
    #[test]
    fn copies_over_the_wire() {
        let dir = scratch("copy-wire");
        let k = MockKernel::spawn().unwrap();
        let c = &k.client;
        let plate = block_on(c.doc_new("Plate", true)).unwrap();
        block_on(c.doc_save(plate.id, Some(&dir.join("Plate.vola")))).unwrap();
        let asm = block_on(c.doc_new_assembly("Copies")).unwrap();
        let start = Placement::translated(DVec3::new(5.0, 0.0, 0.0));
        let r =
            block_on(c.assembly_insert(asm.id, PartSource::Open { part: plate.id }, Some(start)))
                .unwrap();
        let first = r.made.unwrap();
        let to = Placement::translated(DVec3::new(0.0, 200.0, 0.0));
        let r =
            block_on(c.assembly_copy(asm.id, vec![first.clone(), first.clone()], vec![start, to]))
                .unwrap();
        assert_eq!(r.copies.len(), 2);
        assert_eq!(r.made.as_ref(), r.copies.first());
        let a = r.tree.assembly.unwrap();
        let copy = a.component(&r.copies[0]).unwrap();
        assert!(copy.part.same(&a.components[0].part));
        assert_eq!(copy.instance, 2);
        assert!(!copy.fixed, "the fixed one's copy floats");
        assert_eq!(copy.placement, start);
        assert_eq!(a.component(&r.copies[1]).unwrap().placement, to);
        assert_eq!(a.component(&r.copies[1]).unwrap().instance, 3);
        assert_eq!(r.tree.undo[0], "Paste 2 Components");
        assert!(block_on(c.assembly_copy(asm.id, vec![], vec![])).is_err());
        let t = block_on(c.doc_undo(asm.id)).unwrap();
        assert_eq!(t.assembly.unwrap().components.len(), 1);
    }

    /// A sub-assembly made flexible and rigid over the wire, as the engine has
    /// it: each use apart, one undo step each, and refused where nothing in it
    /// moves.
    #[test]
    fn a_flexible_sub_assembly_over_the_wire() {
        let dir = scratch("flexible-wire");
        let k = MockKernel::spawn().unwrap();
        let c = &k.client;
        let plate = block_on(c.doc_new("Plate", true)).unwrap();
        block_on(c.doc_save(plate.id, Some(&dir.join("Plate.vola")))).unwrap();
        let sub = block_on(c.doc_new_assembly("Sub")).unwrap();
        let put = |doc, part| block_on(c.assembly_insert(doc, PartSource::Open { part }, None));
        put(sub.id, plate.id).unwrap();
        let loose = put(sub.id, plate.id).unwrap().made.unwrap();
        block_on(c.doc_save(sub.id, Some(&dir.join("Sub.vola")))).unwrap();
        let top = block_on(c.doc_new_assembly("Top")).unwrap();
        let first = put(top.id, sub.id).unwrap().made.unwrap();
        let r = put(top.id, sub.id).unwrap();
        let second = r.made.unwrap();

        let of = |a: &Option<Assembly>, name: &ObjectName| {
            let c = a.as_ref().unwrap().component(name).unwrap().clone();
            let at = asm::inner_placement(&c, std::slice::from_ref(&loose)).unwrap();
            (c.part.flexible.is_some(), at)
        };
        let (_, was) = of(&r.tree.assembly, &second);
        let set = |on| block_on(c.assembly_set_flexible(top.id, vec![first.clone()], on));
        let r = set(true).unwrap();
        assert_eq!(r.tree.undo[0], "Make Flexible");
        assert!(of(&r.tree.assembly, &first).0);
        assert!(!of(&r.tree.assembly, &second).0);
        let to = Placement::translated(DVec3::new(0.0, 0.0, 300.0));
        let r = block_on(c.assembly_move_within(
            top.id,
            &first,
            vec![loose.clone()],
            to,
            None,
            None,
            false,
            vec![],
        ))
        .unwrap();
        assert!(of(&r.tree.assembly, &first).1.near(&to, 1e-9));
        assert_eq!(of(&r.tree.assembly, &second).1, was);
        let r = set(false).unwrap();
        assert_eq!(r.tree.undo[0], "Make Rigid");
        assert!(!of(&r.tree.assembly, &first).0);
        let t = block_on(c.doc_undo(top.id)).unwrap();
        assert!(of(&t.assembly, &first).0);
        block_on(c.doc_undo(top.id)).unwrap();
        let t = block_on(c.doc_undo(top.id)).unwrap();
        assert!(!of(&t.assembly, &first).0);

        // everything in it fixed: nothing moves
        block_on(c.assembly_fix(sub.id, vec![loose.clone()], true)).unwrap();
        block_on(c.assembly_update(top.id)).unwrap();
        let why = set(true).unwrap_err().to_string();
        assert!(why.contains("Nothing inside it can move"), "{why}");
    }

    #[test]
    fn insert_mate_move_fix_over_the_wire() {
        let dir = scratch("wire");
        let k = MockKernel::spawn().unwrap();
        let c = &k.client;
        // two parts with files
        let plate = block_on(c.doc_new("Plate", true)).unwrap();
        block_on(c.doc_save(plate.id, Some(&dir.join("Plate.vola")))).unwrap();
        let pin = block_on(c.doc_new("Pin", true)).unwrap();
        block_on(c.doc_save(pin.id, Some(&dir.join("Pin.vola")))).unwrap();
        let asm = block_on(c.doc_new_assembly("Hinge")).unwrap();

        let r =
            block_on(c.assembly_insert(asm.id, PartSource::Open { part: plate.id }, None)).unwrap();
        let plate_c = r.made.unwrap();
        let start = Placement::translated(DVec3::new(70.0, 10.0, 30.0));
        let r = block_on(c.assembly_insert(asm.id, PartSource::Open { part: pin.id }, Some(start)))
            .unwrap();
        let pin_c = r.made.unwrap();
        let a = r.tree.assembly.unwrap();
        assert!(a.components[0].fixed && !a.components[1].fixed);
        assert_eq!(a.components[1].dof, 6);
        assert_eq!(a.definition, Definition::Under { dof: 6 });
        assert_eq!(r.tree.undo[0], "Insert Pin");

        // pin's bottom on the plate's top
        let spec = MateAsk {
            kind: MateKind::Coincident,
            first: MateRef::new(plate_c.as_str(), "Face6"),
            second: MateRef::new(pin_c.as_str(), "Face2"),
            align: None,
            value: None,
            flip: false,
            limits: None,
            align_axes: false,
            expression: None,
        };
        let r = block_on(c.mate_create(asm.id, &spec)).unwrap();
        let a = r.tree.assembly.unwrap();
        assert_eq!(a.mates[0].label, "Coincident1");
        assert_eq!(a.mates[0].align, MateAlign::AntiAligned);
        let pin_at = a.components[1].placement.translation();
        assert!((pin_at.z - 10.0).abs() < 1e-5, "{pin_at}");
        assert_eq!(a.components[1].dof, 3);

        // dragging slides it in the plane, never off it
        let to = Placement::translated(DVec3::new(20.0, 20.0, 50.0));
        let r = block_on(c.assembly_move(asm.id, &pin_c, to, None, None, false, vec![])).unwrap();
        assert_eq!(r.tree.undo[0], "Move Component");
        let p = r.tree.assembly.unwrap().components[1]
            .placement
            .translation();
        assert!((p - DVec3::new(20.0, 20.0, 10.0)).length() < 1e-4, "{p}");
        // a turn is named so
        let r = block_on(c.assembly_move(asm.id, &pin_c, to, None, None, true, vec![])).unwrap();
        assert_eq!(r.tree.undo[0], "Rotate Component");

        // a second, contradicting mate over-defines
        let spec = MateAsk {
            kind: MateKind::Distance,
            first: MateRef::new(plate_c.as_str(), "Face6"),
            second: MateRef::new(pin_c.as_str(), "Face2"),
            align: None,
            value: Some(3.0),
            flip: false,
            limits: None,
            align_axes: false,
            expression: None,
        };
        let r = block_on(c.mate_create(asm.id, &spec)).unwrap();
        let a = r.tree.assembly.unwrap();
        assert!(matches!(a.definition, Definition::Over { .. }));
        assert!(a.components[1].over);
        let distance = r.made.unwrap();
        let r = block_on(c.object_delete(asm.id, &distance)).unwrap();
        assert!(matches!(
            r.assembly.unwrap().definition,
            Definition::Under { dof: 3 }
        ));

        // fixing the pin fully defines it
        let r = block_on(c.assembly_fix(asm.id, vec![pin_c.clone()], true)).unwrap();
        assert_eq!(r.tree.assembly.unwrap().definition, Definition::Fully);

        // the assembly saves and opens as it was
        let file = dir.join("Hinge.vola");
        block_on(c.doc_save(asm.id, Some(&file))).unwrap();
        block_on(c.doc_close(asm.id)).unwrap();
        let info = block_on(c.doc_open(&file)).unwrap();
        let tree = block_on(c.doc_tree(info.id)).unwrap();
        let a = tree.assembly.unwrap();
        assert_eq!(a.components.len(), 2);
        assert_eq!(a.components[1].display_name(), "Pin<1>");
        assert!(!a.components[1].part.missing);
    }

    /// A floating component's Front Plane on the
    /// assembly's centres it on the assembly's XZ plane, and its origin on
    /// the fixed one's origin puts them together; the datums are asked
    /// like any pick and deleting the component takes its mates.
    #[test]
    fn components_mate_by_their_planes_and_the_assembly_s() {
        use cad_core::assembly::Datum;
        let dir = scratch("datums");
        let k = MockKernel::spawn().unwrap();
        let c = &k.client;
        let plate = block_on(c.doc_new("Plate", true)).unwrap();
        block_on(c.doc_save(plate.id, Some(&dir.join("Plate.vola")))).unwrap();
        let block_part = block_on(c.doc_new("Block", true)).unwrap();
        block_on(c.doc_save(block_part.id, Some(&dir.join("Block.vola")))).unwrap();
        let asm = block_on(c.doc_new_assembly("Centred")).unwrap();
        let plate_c =
            block_on(c.assembly_insert(asm.id, PartSource::Open { part: plate.id }, None))
                .unwrap()
                .made
                .unwrap();
        let r = block_on(c.assembly_insert(
            asm.id,
            PartSource::Open {
                part: block_part.id,
            },
            Some(Placement::translated(DVec3::new(70.0, 25.0, 30.0))),
        ))
        .unwrap();
        let block_c = r.made.unwrap();
        let own = r.tree.assembly.unwrap().name;
        let es = block_on(c.assembly_entities(
            asm.id,
            vec![
                MateRef::datum(own.as_str(), Datum::TopPlane),
                MateRef::datum(block_c.as_str(), Datum::XAxis),
            ],
        ))
        .unwrap();
        assert_eq!(es[0], Some(Datum::TopPlane.entity()));
        assert_eq!(es[1], Some(Datum::XAxis.entity()));
        let mate = |first: MateRef, second: MateRef| MateAsk {
            kind: MateKind::Coincident,
            first,
            second,
            align: None,
            value: None,
            flip: false,
            limits: None,
            align_axes: false,
            expression: None,
        };
        let r = block_on(c.mate_create(
            asm.id,
            &mate(
                MateRef::datum(own.as_str(), Datum::FrontPlane),
                MateRef::datum(block_c.as_str(), Datum::FrontPlane),
            ),
        ))
        .unwrap();
        let a = r.tree.assembly.unwrap();
        assert_eq!(a.mates[0].first.datum, Some(Datum::FrontPlane));
        let at = a.components[1].placement.translation();
        assert!(at.y.abs() < 1e-5, "on the assembly's Front Plane: {at}");
        assert_eq!(a.components[1].dof, 3);
        let r = block_on(c.mate_create(
            asm.id,
            &mate(
                MateRef::datum(plate_c.as_str(), Datum::Origin),
                MateRef::datum(block_c.as_str(), Datum::Origin),
            ),
        ))
        .unwrap();
        let a = r.tree.assembly.unwrap();
        let at = a.components[1].placement.translation();
        assert!(at.length() < 1e-4, "origin on origin: {at}");
        assert_eq!(a.mates.len(), 2);
        // a pick of the assembly's own with nothing else of it refused
        let err = block_on(c.mate_create(
            asm.id,
            &mate(
                MateRef::datum(own.as_str(), Datum::FrontPlane),
                MateRef::datum(own.as_str(), Datum::TopPlane),
            ),
        ));
        assert!(err.is_err());
        let r = block_on(c.object_delete(asm.id, &block_c)).unwrap();
        assert!(r.assembly.unwrap().mates.is_empty());
    }

    #[test]
    fn a_distance_follows_its_variable() {
        let dir = scratch("vars");
        let k = MockKernel::spawn().unwrap();
        let c = &k.client;
        let plate = block_on(c.doc_new("Plate", true)).unwrap();
        block_on(c.doc_save(plate.id, Some(&dir.join("Plate.vola")))).unwrap();
        let block_part = block_on(c.doc_new("Block", true)).unwrap();
        block_on(c.doc_save(block_part.id, Some(&dir.join("Block.vola")))).unwrap();
        let asm = block_on(c.doc_new_assembly("Stack")).unwrap();
        let a = block_on(c.assembly_insert(asm.id, PartSource::Open { part: plate.id }, None))
            .unwrap()
            .made
            .unwrap();
        let b = block_on(c.assembly_insert(
            asm.id,
            PartSource::Open {
                part: block_part.id,
            },
            Some(Placement::translated(DVec3::new(0.0, 0.0, 40.0))),
        ))
        .unwrap()
        .made
        .unwrap();
        let set = |name: &str, text: &str| {
            block_on(c.call(
                cad_protocol::methods::variable::SET,
                serde_json::json!({"doc": asm.id, "name": name, "expression": text}),
            ))
            .unwrap()
        };
        set("gap", "5");
        let spec = MateAsk {
            kind: MateKind::Distance,
            first: MateRef::new(a.as_str(), "Face6"),
            second: MateRef::new(b.as_str(), "Face5"),
            align: None,
            value: Some(5.0),
            flip: false,
            limits: None,
            align_axes: false,
            expression: Some("=gap".into()),
        };
        let r = block_on(c.mate_create(asm.id, &spec)).unwrap();
        let z = |t: &cad_core::document::DocumentState| {
            t.assembly.as_ref().unwrap().components[1]
                .placement
                .translation()
                .z
        };
        assert!((z(&r.tree) - 15.0).abs() < 1e-5, "{}", z(&r.tree));
        set("gap", "8");
        let tree = block_on(c.doc_tree(asm.id)).unwrap();
        let mate = &tree.assembly.as_ref().unwrap().mates[0];
        assert_eq!(mate.value, Some(8.0));
        assert!((z(&tree) - 18.0).abs() < 1e-5);
        assert_eq!(tree.variables()[0].used_by, vec!["Distance1".to_owned()]);
        let refused = block_on(c.call(
            cad_protocol::methods::variable::DELETE,
            serde_json::json!({"doc": asm.id, "name": "gap"}),
        ));
        assert!(refused.is_err());
    }

    /// Pointing a component at another version of its part keeps its
    /// name, its placement and its mates; one undo step puts it back.
    #[test]
    fn a_component_points_at_another_version() {
        let dir = scratch("replace");
        let k = MockKernel::spawn().unwrap();
        let c = &k.client;
        let plate = block_on(c.doc_new("Plate", true)).unwrap();
        block_on(c.doc_save(plate.id, Some(&dir.join("Plate.vola")))).unwrap();
        let pin = block_on(c.doc_new("Pin", true)).unwrap();
        let v1 = dir.join("v1").join("item.vola");
        let v2 = dir.join("v2").join("item.vola");
        for path in [&v1, &v2] {
            let p = cad_protocol::methods::doc::SaveParams {
                doc: pin.id,
                path: Some(path.to_path_buf()),
                keep_name: true,
                data: [("file".to_owned(), serde_json::json!({"name": "Pin"}))].into(),
                ..Default::default()
            };
            block_on(c.doc_save_with(p)).unwrap();
        }
        block_on(c.doc_close(pin.id)).unwrap();
        let asm = block_on(c.doc_new_assembly("Hinge")).unwrap();
        block_on(c.assembly_insert(asm.id, PartSource::Open { part: plate.id }, None)).unwrap();
        let r = block_on(c.assembly_insert(asm.id, PartSource::file(v1.clone()), None)).unwrap();
        let name = r.made.unwrap();
        let spec = MateAsk {
            kind: MateKind::Concentric,
            first: MateRef::new("Plate", "Face7"),
            second: MateRef::new(name.as_str(), "Face1"),
            align: None,
            value: None,
            flip: false,
            limits: None,
            align_axes: false,
            expression: None,
        };
        let _ = block_on(c.mate_create(asm.id, &spec));
        let before = block_on(c.doc_tree(asm.id)).unwrap();
        let comp = |t: &cad_core::document::DocumentState| {
            t.assembly
                .as_ref()
                .unwrap()
                .component(&name)
                .unwrap()
                .clone()
        };
        assert_eq!(
            comp(&before).label,
            "Pin",
            "a file that names itself goes by it"
        );
        let r =
            block_on(c.assembly_replace(asm.id, vec![name.clone()], PartSource::file(v2.clone())))
                .unwrap();
        let after = comp(&r.tree);
        assert_eq!(after.part.path.as_deref(), Some(v2.as_path()));
        assert_eq!(after.placement, comp(&before).placement);
        assert_eq!(
            r.tree.assembly.as_ref().unwrap().mates.len(),
            before.assembly.as_ref().unwrap().mates.len()
        );
        assert_eq!(
            r.tree.undo.first().map(String::as_str),
            Some("Replace with Pin")
        );
        block_on(c.doc_undo(asm.id)).unwrap();
        let back = block_on(c.doc_tree(asm.id)).unwrap();
        assert_eq!(comp(&back).part.path.as_deref(), Some(v1.as_path()));
        let none = block_on(c.assembly_replace(asm.id, vec![], PartSource::file(v2)));
        assert!(none.is_err());
    }

    #[test]
    fn a_part_that_is_gone_is_missing() {
        let dir = scratch("missing");
        let k = MockKernel::spawn().unwrap();
        let c = &k.client;
        let part = block_on(c.doc_new("Bracket", true)).unwrap();
        let part_file = dir.join("parts").join("Bracket.vola");
        block_on(c.doc_save(part.id, Some(&part_file))).unwrap();
        let asm = block_on(c.doc_new_assembly("Frame")).unwrap();
        block_on(c.assembly_insert(asm.id, PartSource::Open { part: part.id }, None)).unwrap();
        let file = dir.join("Frame.vola");
        block_on(c.doc_save(asm.id, Some(&file))).unwrap();
        block_on(c.doc_close(asm.id)).unwrap();
        block_on(c.doc_close(part.id)).unwrap();
        std::fs::remove_file(&part_file).unwrap();
        let info = block_on(c.doc_open(&file)).unwrap();
        let tree = block_on(c.doc_tree(info.id)).unwrap();
        assert!(tree.assembly.unwrap().components[0].part.missing);
    }
}
