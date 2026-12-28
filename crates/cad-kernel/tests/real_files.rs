//! Saving and opening on the app's engine: the showcase part,
//! a body named and in a material, the rollback bar moved, saved with
//! the app's data, closed and opened again, comes back the same.
//! Skipped (passes trivially) when the engine is not built.

use cad_core::document::{BodyKind, DocumentState, FeatureKind};
use cad_kernel::{EngineLocator, KernelLauncher, showcase};
use cad_protocol::methods::{doc, feature, part, shape};
use serde_json::json;
use std::collections::BTreeMap;

/// The tree as a file keeps it: without the session's id and history,
/// numbers to a nanometre (a placement written in full may read back a
/// rounding off).
fn comparable(tree: &DocumentState) -> serde_json::Value {
    fn round(v: serde_json::Value) -> serde_json::Value {
        match v {
            serde_json::Value::Number(n) if n.is_f64() => {
                json!((n.as_f64().unwrap() * 1e9).round() / 1e9 + 0.0)
            }
            serde_json::Value::Array(a) => a.into_iter().map(round).collect(),
            serde_json::Value::Object(o) => o.into_iter().map(|(k, v)| (k, round(v))).collect(),
            v => v,
        }
    }
    let mut v = serde_json::to_value(tree).unwrap();
    for key in ["id", "undo", "undo_steps", "redo", "modified"] {
        v.as_object_mut().unwrap().remove(key);
    }
    round(v)
}

#[test]
fn the_showcase_saves_and_opens_the_same() {
    if EngineLocator::find().is_none() {
        eprintln!(
            "skipping the_showcase_saves_and_opens_the_same: the engine is not built (cargo build -p cad-engine)"
        );
        return;
    }
    let spawned = KernelLauncher::discover()
        .expect("discover the engine")
        .spawn()
        .expect("spawn kernel");
    let k = spawned.client.clone();
    let dir = std::env::temp_dir().join(format!(
        "cad-real-files-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    futures::executor::block_on(async {
        let tree = showcase::build(&k).await.unwrap_or_else(|e| panic!("{e}"));
        let id = tree.id;
        let part = tree.part.clone().expect("a part");
        let body = part.bodies[0].name.clone();
        k.part_set_bodies(part::SetBodiesParams {
            doc: id,
            bodies: vec![body.clone()],
            change: part::BodyChange::Label(Some("Housing".into())),
            part: false,
            step: None,
        })
        .await
        .unwrap();
        k.part_set_bodies(part::SetBodiesParams {
            doc: id,
            bodies: vec![body],
            change: part::BodyChange::Material(Some("Aluminium".into())),
            part: false,
            step: None,
        })
        .await
        .unwrap();
        // the bar above the last feature
        let tip = part.features[part.features.len() - 2].name.clone();
        k.feature_set_tip(feature::SetTipParams {
            doc: id,
            feature: Some(tip.clone()),
            before: false,
        })
        .await
        .unwrap();
        let path = dir.join("Showcase.vola");
        let mut data = BTreeMap::new();
        data.insert(
            "materials".to_owned(),
            json!({"materials": [{"name": "Aluminium"}]}),
        );
        let saved = k
            .doc_save_with(doc::SaveParams {
                doc: id,
                path: Some(path.clone()),
                data: data.clone(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(saved.label, "Showcase");
        let before = k.doc_tree(id).await.unwrap();
        k.doc_close(id).await.unwrap();

        let opened = k.doc_open(&path).await.unwrap();
        assert_eq!(opened.uid, saved.uid);
        let after = k.doc_tree(opened.id).await.unwrap();
        assert!(after.undo.is_empty());
        assert_eq!(comparable(&after), comparable(&before));
        let p = after.part.as_ref().unwrap();
        assert_eq!(p.tip.as_ref(), Some(&tip));
        let housing = p.bodies.iter().find(|b| b.label == "Housing").unwrap();
        assert_eq!(housing.material.as_deref(), Some("Aluminium"));
        assert_eq!(k.doc_data(opened.id).await.unwrap().sections, data);

        // exported for manufacturing: every body at the bar (with the bar
        // above the last feature, the showcase's Combine, the recesses'
        // bar halves are bodies still), STEP's header, a binary STL's size
        // for the triangles it says it has
        let step = dir.join("Showcase.step");
        let r = k
            .part_export(part::ExportParams {
                doc: opened.id,
                path: step.clone(),
                format: part::ExportFormat::Step,
                bodies: vec![],
                tolerance: None,
                per_body: false,
                looks: vec![],
                replace: false,
            })
            .await
            .unwrap();
        assert_eq!((r.files, r.bodies), (vec![step.clone()], p.bodies.len()));
        let text = std::fs::read_to_string(&step).unwrap();
        assert!(text.starts_with("ISO-10303-21;"));
        assert!(text.contains("PRODUCT('Showcase'"));
        let stl = dir.join("Showcase.stl");
        let r = k
            .part_export(part::ExportParams {
                doc: opened.id,
                path: stl.clone(),
                format: part::ExportFormat::Stl,
                bodies: vec![],
                tolerance: Some(0.05),
                per_body: false,
                looks: vec![],
                replace: false,
            })
            .await
            .unwrap();
        let n = r.triangles.unwrap();
        assert!(n > 100);
        assert_eq!(std::fs::metadata(&stl).unwrap().len(), 84 + 50 * n);
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// Import STEP on the app's engine: an assembly's file is a
/// part with a body per solid or surface, named as the file names them
/// and placed by the assembly; it shows (every body's faces in the part's
/// tessellation), saves as a part and exports again.
#[test]
fn a_step_assembly_imports_as_a_multi_body_part() {
    if EngineLocator::find().is_none() {
        eprintln!(
            "skipping a_step_assembly_imports_as_a_multi_body_part: the engine is not built (cargo build -p cad-engine)"
        );
        return;
    }
    let spawned = KernelLauncher::discover()
        .expect("discover the engine")
        .spawn()
        .expect("spawn kernel");
    let k = spawned.client.clone();
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/step/glider.step");
    let dir = std::env::temp_dir().join(format!(
        "cad-real-step-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    futures::executor::block_on(async {
        let hello = k.hello().await.unwrap();
        assert!(
            hello
                .capabilities
                .iter()
                .any(|c| c == doc::IMPORT_STEP_CAPABILITY)
        );
        // File > Open's: a new part named after the file, Import1 in it
        let opened = k.import_part(&fixture).await.unwrap();
        assert_eq!(
            (opened.label.as_str(), opened.path.as_ref()),
            ("glider", None)
        );
        let tree = k.doc_tree(opened.id).await.unwrap();
        assert_eq!(tree.undo, ["Import"]);
        let p = tree.part.clone().expect("a part");
        let bodies: Vec<(&str, BodyKind)> = p
            .bodies
            .iter()
            .map(|b| (b.label.as_str(), b.kind))
            .collect();
        assert_eq!(
            bodies,
            [
                ("Right Wing", BodyKind::Solid),
                ("Left Wing", BodyKind::Solid),
                ("Fuselage", BodyKind::Solid),
                ("Canopy", BodyKind::Surface),
                ("Fin", BodyKind::Solid),
            ]
        );
        assert_eq!(p.features.len(), 1);
        assert_eq!(
            (p.features[0].label.as_str(), &p.features[0].kind),
            ("Import1", &FeatureKind::Import)
        );
        assert_eq!(p.features[0].bodies.len(), 5, "listed under its row");
        // the part as the view shows it: every body's faces, each saying
        // its body
        let mesh = k
            .shape_tessellate(shape::TessellateParams {
                fineness: None,
                fast: None,
                doc: opened.id,
                object: p.name.clone(),
                linear_deflection: 0.5,
                angular_deflection: 15.0,
                part: Default::default(),
                have: None,
            })
            .await
            .unwrap();
        let shown: std::collections::BTreeSet<_> = mesh
            .result
            .faces
            .iter()
            .filter_map(|f| f.body.clone())
            .collect();
        let made: std::collections::BTreeSet<_> = p.bodies.iter().map(|b| b.name.clone()).collect();
        assert_eq!(shown, made);
        // saved as a part, named after its file; exported, every body
        let path = dir.join("Glider.vola");
        let saved = k
            .doc_save_with(doc::SaveParams {
                doc: opened.id,
                path: Some(path.clone()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(saved.label, "Glider");
        let step = dir.join("Glider.step");
        let out = k
            .part_export(part::ExportParams {
                doc: opened.id,
                path: step.clone(),
                format: part::ExportFormat::Step,
                bodies: vec![],
                tolerance: None,
                per_body: false,
                looks: vec![],
                replace: false,
            })
            .await
            .unwrap();
        assert_eq!(out.bodies, 5);
        let again = k.import_part(&step).await.unwrap();
        let tree = k.doc_tree(again.id).await.unwrap();
        let kinds: Vec<BodyKind> = tree.part.unwrap().bodies.iter().map(|b| b.kind).collect();
        assert_eq!(kinds.iter().filter(|k| **k == BodyKind::Solid).count(), 4);
        assert_eq!(kinds.len(), 5);
    });
    let _ = std::fs::remove_dir_all(&dir);
}
