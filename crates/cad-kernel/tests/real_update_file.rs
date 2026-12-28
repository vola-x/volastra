//! Update from File on the app's engine, over the wire as the
//! app drives it: the bracket fixture imported, its plate's two top edges
//! rounded, then the Import updated from the version whose far end face
//! moved out, in one transaction. The answer parses into
//! `FeatureResult::updated`: one reference found, one lost; the fillet
//! fails with the usual card's words; undo takes it all back. Skipped
//! (passes trivially) when the engine is not built.

use cad_core::document::{FeatureKind, ObjectStatus};
use cad_kernel::{EngineLocator, KernelLauncher};
use cad_protocol::methods::feature;

/// A fixture by its path as the engine keeps it (absolute, no `..`).
fn fixture(name: &str) -> std::path::PathBuf {
    std::fs::canonicalize(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/rematch")
            .join(name),
    )
    .unwrap()
}

#[test]
fn update_from_file() {
    if EngineLocator::find().is_none() {
        eprintln!("skipping update_from_file: the engine is not built (cargo build -p cad-engine)");
        return;
    }
    let spawned = KernelLauncher::discover()
        .expect("discover the engine")
        .spawn()
        .expect("spawn kernel");
    let k = spawned.client.clone();
    let dir = std::env::temp_dir().join(format!(
        "cad-real-olo-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bracket.step");
    std::fs::copy(fixture("bracket.step"), &path).unwrap();
    futures::executor::block_on(async {
        let doc = k.import_part(&path).await.unwrap().id;
        let tree = k.doc_tree(doc).await.unwrap();
        let p = tree.part.clone().unwrap();
        let import = p.features[0].name.clone();
        assert_eq!(p.bodies.len(), 1, "the bracket is one body");
        // the near and far top edges of the plate, by their numbers on the
        // part (the protocol's; FreeCAD's engine took them on the body)
        let edge = |e: &str| feature::PickRef {
            object: cad_core::ids::ObjectName("Part".into()),
            element: cad_core::ids::ElementName(e.into()),
            ..feature::PickRef::default()
        };
        let fillet = k
            .feature_create(feature::CreateParams {
                doc,
                call: feature::ToolCall::of(&cad_tools::FILLET)
                    .with_picks("edges", [edge("Edge1"), edge("Edge8")])
                    .with_choice("type", "fillet")
                    .with_param("radius", 1.0),
                label: None,
                scope: feature::Scope::All,
                expressions: Default::default(),
                progress: None,
            })
            .await
            .unwrap();
        assert!(fillet.recompute.ok, "{:?}", fillet.recompute.failures);
        let call = k
            .feature_get(feature::GetParams {
                doc,
                feature: import.clone(),
            })
            .await
            .unwrap()
            .call
            .expect("an Import's call")
            .with_text("file", &fixture("bracket-moved.step").to_string_lossy())
            .with_switch("update_from_file", true);
        k.transaction_begin(doc, cad_words::StepName::plain("Update Import1 from File"))
            .await
            .unwrap();
        let r = k
            .feature_update(feature::UpdateParams {
                doc,
                feature: import.clone(),
                call,
                scope: feature::Scope::All,
                expressions: Default::default(),
                progress: None,
            })
            .await
            .unwrap();
        k.transaction_commit(doc).await.unwrap();
        let u = r.updated.expect("what happened");
        assert_eq!((u.bodies, u.found, u.lost.len()), (1, 1, 1));
        assert!(u.new.is_empty() && u.gone.is_empty() && u.renamed.is_empty());
        assert_eq!(
            (u.lost[0].label.as_str(), u.lost[0].what.as_str()),
            ("Fillet1", "edge")
        );
        let tree = k.doc_tree(doc).await.unwrap();
        assert_eq!(tree.undo[0], "Update Import1 from File");
        let f = tree
            .part
            .as_ref()
            .unwrap()
            .features
            .iter()
            .find(|f| f.kind == FeatureKind::Fillet)
            .unwrap();
        match &f.status {
            ObjectStatus::Error {
                summary, message, ..
            } => {
                assert_eq!(
                    summary.as_ref().map(|s| s.english()).as_deref(),
                    Some("a reference no longer exists")
                );
                assert!(message.contains("select the edge again"), "{message}");
            }
            s => panic!("Fillet1 should fail, not {s:?}"),
        }
        // the remembered path is where it was read
        let got = k
            .feature_get(feature::GetParams {
                doc,
                feature: import.clone(),
            })
            .await
            .unwrap();
        let call = got.call.expect("an Import's call");
        assert_eq!(
            (
                call.text("file").map(std::path::PathBuf::from),
                call.is_on(&cad_tools::IMPORT, "update_from_file")
            ),
            (Some(fixture("bracket-moved.step")), false)
        );
        // undone: the fillet builds again
        let tree = k.doc_undo(doc).await.unwrap();
        let f = tree
            .part
            .as_ref()
            .unwrap()
            .features
            .iter()
            .find(|f| f.kind == FeatureKind::Fillet)
            .unwrap();
        assert!(matches!(f.status, ObjectStatus::Ok), "{:?}", f.status);
    });
    let _ = std::fs::remove_dir_all(dir);
}
