//! `feature.move` over the wire against the mock kernel,
//! as the app sends a row dropped in the tree: a feature goes after the
//! row it was dropped under, one undo step; one that would go above what
//! it uses, or below what uses it, is refused with why, nothing changed.

use cad_core::document::DocumentState;
use cad_core::ids::{DocId, ObjectName};
use cad_kernel::mock::MockKernel;
use cad_kernel::{KernelClient, KernelError};
use cad_protocol::methods::{feature, sketch};

fn rows(tree: &DocumentState) -> Vec<String> {
    tree.part
        .as_ref()
        .unwrap()
        .features
        .iter()
        .map(|f| f.name.to_string())
        .collect()
}

async fn move_after(
    k: &KernelClient,
    doc: DocId,
    feature: &str,
    after: Option<&str>,
) -> Result<DocumentState, KernelError> {
    k.feature_move(feature::MoveParams {
        doc,
        feature: feature.into(),
        after: after.map(ObjectName::from),
        library_step: None,
        through: None,
    })
    .await
}

#[test]
fn moving_a_feature_through_the_mock() {
    let mock = MockKernel::spawn().unwrap();
    let k = mock.client.clone();
    let dir = std::env::temp_dir().join(format!("cad-mock-3noh-{}", std::process::id()));
    futures::executor::block_on(async {
        // the sample part: Boss-Extrude1 (Pad) from Sketch; then a sketch
        // on the Top Plane and a Delete Body of the boss's body
        let doc = k.doc_open(&dir.join("sample.vola")).await.unwrap().id;
        let top = k
            .sketch_create(sketch::CreateParams {
                doc,
                support: sketch::SketchSupport::BasePlane {
                    plane: sketch::BasePlane::Xy,
                },
                label: Some("Sketch2".into()),
            })
            .await
            .unwrap()
            .sketch;
        let made = k
            .feature_create(feature::CreateParams {
                doc,
                call: feature::ToolCall::of(&cad_tools::DELETE_BODY)
                    .with_picks("bodies", [feature::PickRef::whole("Pad")]),
                label: None,
                scope: feature::Scope::All,
                expressions: Default::default(),
                progress: None,
            })
            .await
            .unwrap()
            .feature;
        let before = k.doc_tree(doc).await.unwrap();
        assert_eq!(rows(&before), ["Pad", top.as_str(), made.as_str()]);
        // what the Delete Body uses: the feature that made its body
        let part = before.part.as_ref().unwrap();
        assert_eq!(part.features[2].uses, [ObjectName::from("Pad")]);
        assert!(part.features[1].uses.is_empty(), "on a standard plane");

        // the sketch first, above the boss: one undo step
        let tree = move_after(&k, doc, top.as_str(), None).await.unwrap();
        assert_eq!(rows(&tree), [top.as_str(), "Pad", made.as_str()]);
        assert_eq!(tree.undo[0], "Reorder Sketch2");
        assert_eq!(tree.part.as_ref().unwrap().tip, Some(made.clone()));
        // and back under the boss
        let tree = move_after(&k, doc, top.as_str(), Some("Pad"))
            .await
            .unwrap();
        assert_eq!(rows(&tree), ["Pad", top.as_str(), made.as_str()]);

        // where it is: nothing done, no step
        let undo = tree.undo.clone();
        let tree = move_after(&k, doc, top.as_str(), Some("Pad"))
            .await
            .unwrap();
        assert_eq!(tree.undo, undo);

        // above what it uses, below what uses it: refused, saying why
        let why = |e: KernelError| e.to_string();
        let e = move_after(&k, doc, made.as_str(), None).await.unwrap_err();
        assert!(
            why(e).contains("Delete Body1 uses Boss-Extrude1, so it cannot be moved above it"),
            "refused above what it uses"
        );
        let e = move_after(&k, doc, "Pad", Some(made.as_str()))
            .await
            .unwrap_err();
        assert!(
            why(e).contains(
                "Delete Body1 uses Boss-Extrude1, so Boss-Extrude1 cannot be moved below it"
            ),
            "refused below what uses it"
        );
        assert_eq!(rows(&k.doc_tree(doc).await.unwrap()), rows(&tree));

        // undone, the sketch is first again
        let tree = k.doc_undo(doc).await.unwrap();
        assert_eq!(rows(&tree), [top.as_str(), "Pad", made.as_str()]);
    });
}
