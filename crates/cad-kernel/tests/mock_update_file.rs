//! Update from File on an Import over the wire against the
//! mock kernel, as the app drives it: the file the Import remembers
//! changed, read anew in one undo step; bodies found again by their names,
//! keeping their objects and ticks; a new one ticked; a gone one fails the
//! Delete Body that named it; the answer says what happened; a missing
//! file is refused and changes nothing.

use cad_core::document::ObjectStatus;
use cad_core::ids::{DocId, ObjectName};
use cad_kernel::KernelClient;
use cad_kernel::mock::MockKernel;
use cad_protocol::methods::feature;
use std::path::Path;

/// A STEP file of the parts named, as the mock reads one (a product a
/// part, under one assembly).
fn step(path: &Path, parts: &[&str]) {
    let mut text = String::from(
        "ISO-10303-21;\nDATA;\n#1 = PRODUCT('Kit','Kit','',(#9));\n\
         #2 = PRODUCT_DEFINITION_FORMATION('','',#1);\n#3 = PRODUCT_DEFINITION('design','',#2,#8);\n",
    );
    for (i, name) in parts.iter().enumerate() {
        let n = 10 + i * 10;
        text.push_str(&format!(
            "#{} = PRODUCT('{name}','{name}','',(#9));\n#{} = PRODUCT_DEFINITION_FORMATION('','',#{});\n\
             #{} = PRODUCT_DEFINITION('design','',#{},#8);\n\
             #{} = NEXT_ASSEMBLY_USAGE_OCCURRENCE('{i}','{name}','',#3,#{},$);\n",
            n,
            n + 1,
            n,
            n + 2,
            n + 1,
            n + 3,
            n + 2
        ));
    }
    text.push_str("ENDSEC;\n");
    std::fs::write(path, text).unwrap();
}

async fn call_of(k: &KernelClient, doc: DocId, feature: &ObjectName) -> feature::ToolCall {
    k.feature_get(feature::GetParams {
        doc,
        feature: feature.clone(),
    })
    .await
    .unwrap()
    .call
    .expect("its call")
}

async fn update_from_file(
    k: &KernelClient,
    doc: DocId,
    feature: &ObjectName,
) -> Result<feature::FeatureResult, cad_kernel::KernelError> {
    let call = call_of(k, doc, feature)
        .await
        .with_switch("update_from_file", true);
    k.transaction_begin(doc, cad_words::StepName::plain("Update Import1 from File"))
        .await
        .unwrap();
    let r = k
        .feature_update(feature::UpdateParams {
            doc,
            feature: feature.clone(),
            call,
            scope: feature::Scope::All,
            expressions: Default::default(),
            progress: None,
        })
        .await;
    match &r {
        Ok(_) => k.transaction_commit(doc).await.unwrap(),
        Err(_) => k.transaction_abort(doc).await.unwrap(),
    }
    r
}

fn labels(tree: &cad_core::document::DocumentState) -> Vec<String> {
    tree.part
        .as_ref()
        .unwrap()
        .bodies
        .iter()
        .map(|b| b.label.clone())
        .collect()
}

#[test]
fn update_from_file_through_the_mock() {
    let mock = MockKernel::spawn().unwrap();
    let k = mock.client.clone();
    let dir = std::env::temp_dir().join(format!("cad-mock-olo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("kit.step");
    step(&path, &["Wing", "Fin", "Tail"]);
    futures::executor::block_on(async {
        let doc = k.import_part(&path).await.unwrap().id;
        let tree = k.doc_tree(doc).await.unwrap();
        let import = tree.part.as_ref().unwrap().features[0].name.clone();
        let fin = tree.part.as_ref().unwrap().bodies[1].id.clone();
        let tail = tree.part.as_ref().unwrap().bodies[2].id.clone();
        // Fin unticked (out of the Import's box), Tail taken out by a
        // Delete Body
        let mut call = call_of(&k, doc, &import).await;
        if let Some(bodies) = call.inputs.get_mut("bodies") {
            bodies.retain(|p| p.object != fin);
        }
        k.feature_update(feature::UpdateParams {
            doc,
            feature: import.clone(),
            call,
            scope: feature::Scope::All,
            expressions: Default::default(),
            progress: None,
        })
        .await
        .unwrap();
        let delete = k
            .feature_create(feature::CreateParams {
                doc,
                call: feature::ToolCall::of(&cad_tools::DELETE_BODY)
                    .with_picks("bodies", [feature::PickRef::whole(tail.clone())]),
                label: None,
                scope: feature::Scope::All,
                expressions: Default::default(),
                progress: None,
            })
            .await
            .unwrap()
            .feature;

        // the file changed: Tail gone, Rudder new
        step(&path, &["Wing", "Fin", "Rudder"]);
        let r = update_from_file(&k, doc, &import).await.unwrap();
        let u = r.updated.clone().expect("what happened");
        assert_eq!(
            (
                u.bodies,
                u.new.clone(),
                u.gone.clone(),
                u.found,
                u.lost.len()
            ),
            (3, vec!["Rudder".to_owned()], vec!["Tail".to_owned()], 0, 0)
        );
        let found: Vec<(&str, bool)> = r
            .found
            .iter()
            .map(|b| (b.name.as_str(), b.ticked))
            .collect();
        assert_eq!(
            found,
            [("Wing", true), ("Fin", false), ("Rudder", true)],
            "ticks kept, the new one ticked"
        );
        assert_eq!(
            r.found[1].object, fin,
            "Fin found by its name: the same object"
        );
        let tree = k.doc_tree(doc).await.unwrap();
        assert_eq!(labels(&tree), ["Wing", "Rudder"]);
        assert!(
            matches!(
                tree.objects.get(&delete).map(|o| &o.status),
                Some(ObjectStatus::Error { .. })
            ),
            "the Delete Body of the gone body fails"
        );
        let call = call_of(&k, doc, &import).await;
        assert_eq!(
            (
                call.text("file").map(std::path::PathBuf::from),
                call.is_on(&cad_tools::IMPORT, "update_from_file")
            ),
            (Some(path.clone()), false)
        );

        // undone: all of it, one step
        let tree = k.doc_undo(doc).await.unwrap();
        assert_eq!(
            labels(&tree),
            ["Wing"],
            "Tail taken out again, Fin unticked"
        );
        assert!(matches!(
            tree.objects.get(&delete).map(|o| &o.status),
            Some(ObjectStatus::Ok)
        ));

        // the file gone: refused, nothing changed
        std::fs::remove_file(&path).unwrap();
        let undo = k.doc_tree(doc).await.unwrap().undo.len();
        let e = update_from_file(&k, doc, &import).await.unwrap_err();
        assert!(e.to_string().contains("kit.step is no longer in"), "{e}");
        assert_eq!(k.doc_tree(doc).await.unwrap().undo.len(), undo);
    });
    let _ = std::fs::remove_dir_all(dir);
}
