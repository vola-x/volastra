//! `feature.suppress` over the wire against the mock
//! kernel, as the app sends it from a row's menu: a feature left out, one
//! undo step, what uses it going with it and saying so; put back, what it
//! went with comes back too. (The app's engine's side:
//! crates/cad-engine/tests/suppress.rs.)

use cad_core::document::{DocumentState, ObjectStatus};
use cad_core::ids::{DocId, ObjectName};
use cad_kernel::mock::MockKernel;
use cad_kernel::{KernelClient, KernelError};
use cad_protocol::methods::{feature, sketch};

fn row<'a>(tree: &'a DocumentState, name: &str) -> &'a cad_core::document::Feature {
    tree.part
        .as_ref()
        .unwrap()
        .features
        .iter()
        .find(|f| f.name.as_str() == name)
        .unwrap()
}

async fn suppress(
    k: &KernelClient,
    doc: DocId,
    features: &[&str],
    on: bool,
) -> Result<DocumentState, KernelError> {
    k.feature_suppress(feature::SuppressParams {
        doc,
        features: features.iter().map(|f| ObjectName::from(*f)).collect(),
        suppressed: on,
    })
    .await
}

#[test]
fn suppressing_a_feature_through_the_mock() {
    let mock = MockKernel::spawn().unwrap();
    let k = mock.client.clone();
    let dir = std::env::temp_dir().join(format!("cad-mock-bmp4-{}", std::process::id()));
    futures::executor::block_on(async {
        // the sample part: Boss-Extrude1 (Pad) from Sketch; then a sketch
        // on the Top Plane and a Delete Body of the boss's body, which
        // uses the boss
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

        // the boss left out: the Delete Body that uses it goes with it,
        // the sketch beside them stays; one step, named for the boss
        let tree = suppress(&k, doc, &["Pad"], true).await.unwrap();
        assert!(row(&tree, "Pad").suppressed);
        assert_eq!(
            row(&tree, "Pad").status,
            ObjectStatus::Suppressed {
                with: None,
                here: false
            }
        );
        assert!(row(&tree, made.as_str()).suppressed);
        assert_eq!(
            row(&tree, made.as_str()).status,
            ObjectStatus::Suppressed {
                with: Some("Pad".into()),
                here: false
            }
        );
        assert_eq!(tree.objects[&made].status, row(&tree, made.as_str()).status);
        assert!(!row(&tree, top.as_str()).suppressed);
        assert_eq!(tree.undo[0], "Suppress Boss-Extrude1");
        assert!(!tree.has_errors());

        // the same again: nothing done, no step
        let again = suppress(&k, doc, &["Pad"], true).await.unwrap();
        assert_eq!(again.undo, tree.undo);

        // the Delete Body put back brings the boss back with it
        let tree = suppress(&k, doc, &[made.as_str()], false).await.unwrap();
        assert!(!row(&tree, "Pad").suppressed);
        assert!(!row(&tree, made.as_str()).suppressed);
        assert_eq!(row(&tree, "Pad").status, ObjectStatus::Ok);
        assert_eq!(tree.undo[0], "Unsuppress Delete Body1");

        // undone: out again, as the step before left it
        let tree = k.doc_undo(doc).await.unwrap();
        assert!(row(&tree, "Pad").suppressed);
        assert!(row(&tree, made.as_str()).suppressed);

        // what is no row of the tree is refused, nothing changed
        let e = suppress(&k, doc, &["XY_Plane"], true).await.unwrap_err();
        assert!(e.to_string().contains("is not a feature"), "{e}");
    });
}
