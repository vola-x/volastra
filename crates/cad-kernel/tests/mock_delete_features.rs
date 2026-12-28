//! `part.delete_features` over the wire against the mock
//! kernel, as the app drives it: asked first, a delete that breaks
//! anything is taken back and names what; one that breaks nothing is
//! made at once; Delete All and Delete Only This, one undo step each.

use cad_core::document::{DocumentState, ObjectStatus};
use cad_core::ids::{DocId, ObjectName};
use cad_kernel::KernelClient;
use cad_kernel::mock::MockKernel;
use cad_protocol::methods::{feature, part};

fn rows(tree: &DocumentState) -> Vec<String> {
    tree.part
        .as_ref()
        .unwrap()
        .features
        .iter()
        .map(|f| f.name.to_string())
        .collect()
}

fn broken(r: &part::DeleteFeaturesResult) -> Vec<String> {
    r.breaks.iter().map(|b| b.name.to_string()).collect()
}

async fn delete(
    k: &KernelClient,
    doc: DocId,
    objects: &[&str],
    ask: bool,
) -> part::DeleteFeaturesResult {
    k.part_delete_features(part::DeleteFeaturesParams {
        doc,
        objects: objects.iter().map(|o| ObjectName::from(*o)).collect(),
        ask,
        name: None,
    })
    .await
    .unwrap()
}

#[test]
fn deleting_what_others_use_through_the_mock() {
    let mock = MockKernel::spawn().unwrap();
    let k = mock.client.clone();
    let dir = std::env::temp_dir().join(format!("cad-mock-opyv-{}", std::process::id()));
    futures::executor::block_on(async {
        // the sample part: Boss-Extrude1 (Pad) from Sketch, and a Delete
        // Body of its body after it
        let doc = k.doc_open(&dir.join("sample.vola")).await.unwrap().id;
        k.transaction_begin(doc, cad_words::StepName::plain("Delete Body"))
            .await
            .unwrap();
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
        k.transaction_commit(doc).await.unwrap();
        let before = k.doc_tree(doc).await.unwrap();
        assert_eq!(rows(&before), ["Pad", made.as_str()]);

        // asked: the extrude's body goes with it, which the Delete Body
        // deletes; taken back, nothing changed
        let r = delete(&k, doc, &["Pad"], true).await;
        assert!(r.tree.is_none());
        assert_eq!(broken(&r), [made.as_str()]);
        assert_eq!(r.breaks[0].label, "Delete Body1");
        assert_eq!(k.doc_tree(doc).await.unwrap(), before);
        // its sketch: the extrude fails, and so the Delete Body
        let r = delete(&k, doc, &["Sketch"], true).await;
        assert_eq!(broken(&r), ["Pad", made.as_str()]);
        assert_eq!(k.doc_tree(doc).await.unwrap(), before);

        // nothing uses it: deleted at once, one step
        let r = delete(&k, doc, &[made.as_str()], true).await;
        assert!(r.breaks.is_empty());
        let tree = r.tree.unwrap();
        assert_eq!(rows(&tree), ["Pad"]);
        assert_eq!(tree.undo[0], "Delete Delete Body1");
        k.doc_undo(doc).await.unwrap();

        // Delete All: with what it breaks, named; its sketch a row again
        let r = k
            .part_delete_features(part::DeleteFeaturesParams {
                doc,
                objects: vec!["Pad".into(), made.clone()],
                ask: false,
                name: Some(cad_words::StepName::plain("Delete 2 items")),
            })
            .await
            .unwrap();
        let tree = r.tree.unwrap();
        assert_eq!(rows(&tree), ["Sketch"]);
        assert!(tree.objects[&ObjectName::from("Sketch")].visible);
        assert!(tree.part.as_ref().unwrap().bodies.is_empty());
        assert_eq!(tree.undo[0], "Delete 2 items");
        let tree = k.doc_undo(doc).await.unwrap();
        assert_eq!((&tree.part, &tree.objects), (&before.part, &before.objects));
        assert_eq!(tree.redo, ["Delete 2 items"]);

        // Delete Only This: what it breaks fails, and is said
        let r = delete(&k, doc, &["Pad"], false).await;
        assert_eq!(broken(&r), [made.as_str()]);
        let tree = r.tree.unwrap();
        assert_eq!(rows(&tree), ["Sketch", made.as_str()]);
        assert!(matches!(
            tree.objects[&made].status,
            ObjectStatus::Error { .. }
        ));

        // asked while the app has a step open: refused
        k.transaction_begin(doc, cad_words::StepName::plain("Extrude"))
            .await
            .unwrap();
        assert!(
            k.part_delete_features(part::DeleteFeaturesParams {
                doc,
                objects: vec!["Sketch".into()],
                ask: true,
                name: None,
            })
            .await
            .is_err()
        );
        k.transaction_abort(doc).await.unwrap();
    });
}
