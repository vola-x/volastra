//! Delete Body over the wire against the mock kernel, as
//! the app drives it: made in a transaction, the bar moved over it,
//! undone and redone, described for editing, saved and opened, deleted.

use cad_core::document::ObjectStatus;
use cad_core::ids::DocId;
use cad_kernel::KernelClient;
use cad_kernel::mock::MockKernel;
use cad_protocol::methods::feature;

fn ids(tree: &cad_core::document::DocumentState) -> Vec<String> {
    tree.part
        .as_ref()
        .unwrap()
        .bodies
        .iter()
        .map(|b| b.id.to_string())
        .collect()
}

async fn delete(k: &KernelClient, doc: DocId, bodies: &[&str]) -> feature::FeatureResult {
    k.transaction_begin(doc, cad_words::StepName::plain("Delete Body"))
        .await
        .unwrap();
    let r = k
        .feature_create(feature::CreateParams {
            doc,
            call: feature::ToolCall::of(&cad_tools::DELETE_BODY)
                .with_picks("bodies", bodies.iter().map(|b| feature::PickRef::whole(*b))),
            label: None,
            scope: feature::Scope::All,
            expressions: Default::default(),
            progress: None,
        })
        .await
        .unwrap();
    k.transaction_commit(doc).await.unwrap();
    r
}

#[test]
fn a_delete_body_through_the_mock() {
    let mock = MockKernel::spawn().unwrap();
    let k = mock.client.clone();
    let dir = std::env::temp_dir().join(format!("cad-mock-vik-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    futures::executor::block_on(async {
        // the sample part: Boss-Extrude1 and its body
        let doc = k.doc_open(&dir.join("sample.vola")).await.unwrap().id;
        assert_eq!(ids(&k.doc_tree(doc).await.unwrap()), ["Pad"]);
        let r = delete(&k, doc, &["Pad"]).await;
        assert!(r.recompute.ok);
        assert_eq!(r.refs[0].label.as_deref(), Some("Boss-Extrude1"));
        let tree = k.doc_tree(doc).await.unwrap();
        let part = tree.part.as_ref().unwrap();
        assert!(part.bodies.is_empty());
        assert_eq!(part.features.last().unwrap().label, "Delete Body1");
        assert_eq!(part.tip.as_ref(), Some(&r.feature));
        assert_eq!(part.removed_by(&"Pad".into()), Some(&r.feature));
        assert_eq!(tree.undo[0], "Delete Body");

        // undone and redone
        let tree = k.doc_undo(doc).await.unwrap();
        assert_eq!(ids(&tree), ["Pad"]);
        assert!(tree.part.as_ref().unwrap().removed.is_empty());
        let tree = k.doc_redo(doc).await.unwrap();
        assert!(ids(&tree).is_empty());

        // the bar above it, and back
        let tree = k
            .feature_set_tip(feature::SetTipParams {
                doc,
                feature: Some("Pad".into()),
                before: false,
            })
            .await
            .unwrap();
        assert_eq!(ids(&tree), ["Pad"]);
        let tree = k
            .feature_set_tip(feature::SetTipParams {
                doc,
                feature: Some(r.feature.clone()),
                before: false,
            })
            .await
            .unwrap();
        assert!(ids(&tree).is_empty());

        // described for editing: its body named as the part before it has it
        let got = k
            .feature_get(feature::GetParams {
                doc,
                feature: r.feature.clone(),
            })
            .await
            .unwrap();
        assert_eq!(
            got.call.as_ref().map(|c| c
                .input("bodies")
                .iter()
                .map(|p| p.object.as_str())
                .collect::<Vec<_>>()),
            Some(vec!["Pad"])
        );
        assert!(
            k.feature_update(feature::UpdateParams {
                doc,
                feature: r.feature.clone(),
                call: feature::ToolCall::of(&cad_tools::DELETE_BODY),
                scope: feature::Scope::All,
                expressions: Default::default(),
                progress: None,
            })
            .await
            .is_err()
        );

        // saved and opened: still removed, still OK
        let path = dir.join("deleted.vola");
        k.doc_save(doc, Some(&path)).await.unwrap();
        k.doc_close(doc).await.unwrap();
        let doc = k.doc_open(&path).await.unwrap().id;
        let tree = k.doc_tree(doc).await.unwrap();
        assert!(ids(&tree).is_empty());
        assert_eq!(tree.objects[&r.feature].status, ObjectStatus::Ok);
        assert_eq!(
            tree.part.as_ref().unwrap().removed_by(&"Pad".into()),
            Some(&r.feature)
        );

        // deleted, the body is back
        let tree = k.object_delete(doc, &r.feature).await.unwrap();
        assert_eq!(ids(&tree), ["Pad"]);
        assert!(tree.part.as_ref().unwrap().removed.is_empty());
    });
    let _ = std::fs::remove_dir_all(&dir);
}
