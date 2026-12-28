//! Records the mock kernel's drawing fixture
//! (`src/fixtures/showcase-drawing.json`) from the app's engine: the
//! showcase as the engine builds it (`showcase::build_shared`), projected
//! from the six standard views and the eight isometric corners with hidden
//! and tangent edges, and through one section (Front, through the origin);
//! every edge sampled in 3D for the mock's wireframe of other frames, every
//! vertex, and the geometry of every vertex, edge and face as a drawing
//! reference gives it. Numbers rounded to 1e-4 mm.
//!
//! `cargo run -p cad-kernel --example drawing_fixture [-- <out.json>]`,
//! the engine built first (`cargo build -p cad-engine`; the newest
//! found, or `CAD_ENGINE_BIN`). Made again whenever the showcase's
//! shared steps change (`real_drawing` says when the recording is stale).

use cad_core::ids::{ElementKind, ElementName};
use cad_kernel::{EngineLocator, KernelLauncher, showcase};
use cad_protocol::methods::drawing::{
    ElementGeometry, ProjectParams, ReferenceAddParams, SectionCut, ViewFrame,
};
use cad_protocol::methods::shape::TessellateParams;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Instant;

/// Curved edges are sampled for the mock's wireframe within this (mm), as
/// the recording always was.
const SAMPLE_DEFLECTION: f64 = 0.05;

/// The frames the mock answers with a recording: the six standard views,
/// then the eight isometric corners (right horizontal, up toward +Z), in
/// the recording's order and by its names.
fn views() -> Vec<(String, ViewFrame)> {
    let f = |t: [f64; 3], r: [f64; 3]| ViewFrame {
        toward_viewer: t,
        right: r,
    };
    let mut out: Vec<(String, ViewFrame)> = vec![
        ("front".into(), f([0.0, -1.0, 0.0], [1.0, 0.0, 0.0])),
        ("back".into(), f([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0])),
        ("top".into(), f([0.0, 0.0, 1.0], [1.0, 0.0, 0.0])),
        ("bottom".into(), f([0.0, 0.0, -1.0], [1.0, 0.0, 0.0])),
        ("left".into(), f([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0])),
        ("right".into(), f([1.0, 0.0, 0.0], [0.0, 1.0, 0.0])),
    ];
    let q = 1.0 / 3f64.sqrt();
    for sx in [1.0, -1.0] {
        for sy in [1.0, -1.0] {
            for sz in [1.0, -1.0] {
                let t = [sx * q, sy * q, sz * q];
                let n = t[0].hypot(t[1]);
                let sign = |s: f64| if s > 0.0 { 'p' } else { 'n' };
                let name = format!("iso_{}{}{}", sign(sx), sign(sy), sign(sz));
                out.push((name, f(t, [-t[1] / n, t[0] / n, 0.0])));
            }
        }
    }
    out
}

/// Every number to 1e-4, never -0.
fn rounded(v: Value) -> Value {
    match v {
        Value::Number(n) if n.is_f64() => {
            let x = (n.as_f64().unwrap_or(0.0) * 1e4).round() / 1e4;
            json!(if x == 0.0 { 0.0 } else { x })
        }
        Value::Array(a) => Value::Array(a.into_iter().map(rounded).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, rounded(v))).collect()),
        v => v,
    }
}

fn main() {
    let out = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/fixtures/showcase-drawing.json")
        });
    let exe = EngineLocator::locate().expect("The app's engine: cargo build -p cad-engine");
    eprintln!("The app's engine: {}", exe.display());
    let spawned = KernelLauncher::new(exe).spawn().expect("the engine starts");
    let k = spawned.client.clone();
    futures::executor::block_on(async {
        let tree = showcase::build_shared(&k)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let doc = tree.id;
        let part = tree
            .part
            .as_ref()
            .expect("the showcase's part")
            .name
            .clone();
        let params = |frame: ViewFrame, section: Option<SectionCut>| ProjectParams {
            hidden_at_most: None,
            curves: None,
            doc,
            object: part.clone(),
            frame,
            section,
            hidden: true,
            tangent: true,
            hide: vec![],
            only: vec![],
            part: None,
            flat: None,
            check: None,
            state: None,
            moves: vec![],
            trails: vec![],
            configuration: None,
        };
        let mut timings = serde_json::Map::new();
        let mut recorded = vec![];
        for (name, frame) in views() {
            let t = Instant::now();
            let result = k
                .drawing_project(params(frame, None))
                .await
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            timings.insert(
                name.clone(),
                json!((t.elapsed().as_secs_f64() * 1e4).round() / 10.0),
            );
            recorded.push(json!({"name": name, "frame": frame, "result": result}));
        }
        let front = views()[0].1;
        let section = SectionCut {
            origin: [0.0; 3],
            normal: [0.0, -1.0, 0.0],
            parents: vec![],
            uncut: Vec::new(),
        };
        let t = Instant::now();
        let cut = k
            .drawing_project(params(front, Some(section.clone())))
            .await
            .expect("the section");
        timings.insert(
            "section_front".into(),
            json!((t.elapsed().as_secs_f64() * 1e4).round() / 10.0),
        );

        // every element, by the part's numbering (the bodies' one after
        // another), its geometry as a reference resolves to it
        let mesh = k
            .shape_tessellate(TessellateParams {
                fineness: None,
                fast: None,
                doc,
                object: part.clone(),
                linear_deflection: SAMPLE_DEFLECTION,
                angular_deflection: 12.0,
                part: Default::default(),
                have: None,
            })
            .await
            .expect("the part's mesh");
        let (faces, edges, vertices) = mesh.result.bodies.iter().fold((0, 0, 0), |(f, e, v), b| {
            (f + b.faces, e + b.edges, v + b.vertices)
        });
        let mut names: Vec<ElementName> = vec![];
        for (kind, n) in [
            (ElementKind::Vertex, vertices),
            (ElementKind::Edge, edges),
            (ElementKind::Face, faces),
        ] {
            names.extend((1..=n).map(|i| ElementName::new(kind, i)));
        }
        let added = k
            .drawing_reference_add(ReferenceAddParams {
                doc,
                object: part.clone(),
                holder: "fixture".into(),
                elements: names.clone(),
                part: None,
                flat: None,
                component: None,
                configuration: None,
            })
            .await
            .expect("references to every element");
        let resolved = k
            .drawing_reference_resolve(doc, added.refs)
            .await
            .expect("every reference resolved")
            .results;
        let mut elements = serde_json::Map::new();
        let mut geometry = std::collections::BTreeMap::new();
        for (name, r) in names.iter().zip(&resolved) {
            let g = r
                .geometry
                .clone()
                .unwrap_or_else(|| panic!("{name:?} has no geometry: {r:?}"));
            elements.insert(
                name.to_string(),
                serde_json::to_value(&g).expect("geometry"),
            );
            geometry.insert(name.clone(), g);
        }

        // a straight edge is its two ends, any other as the mesher drew it
        let sampled: Vec<Value> = mesh
            .result
            .edges
            .iter()
            .map(|e| {
                let points: Vec<[f64; 3]> = match geometry.get(&e.element) {
                    Some(ElementGeometry::Line { start, end }) => vec![*start, *end],
                    _ => mesh.edge_positions[e.start as usize..(e.start + e.count) as usize]
                        .iter()
                        .map(|p| p.map(f64::from))
                        .collect(),
                };
                json!({"name": e.element, "points": points})
            })
            .collect();
        let at: Vec<Value> = (1..=vertices)
            .map(|i| {
                let name = ElementName::new(ElementKind::Vertex, i);
                let Some(ElementGeometry::Point { at }) = geometry.get(&name) else {
                    panic!("{name:?} is no point");
                };
                json!({"name": name, "at": at})
            })
            .collect();

        let fixture = json!({
            "object": part,
            "views": recorded,
            "section": {"frame": front, "section": section, "result": cut},
            "revision": cut.revision,
            "edges": sampled,
            "vertices": at,
            "elements": elements,
        });
        let text = serde_json::to_string(&rounded(fixture)).expect("the fixture") + "\n";
        std::fs::write(&out, &text).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
        eprintln!(
            "wrote {} ({} KiB): {} vertices, {} edges, {} faces; ms the first time: {}",
            out.display(),
            text.len() / 1024,
            vertices,
            edges,
            faces,
            Value::Object(timings)
        );
        let _ = k.shutdown().await;
    });
}
