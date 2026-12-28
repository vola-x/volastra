//! `property.*` over the wire against the mock kernel, as
//! the app's engine answers them (crates/cad-engine/tests/
//! model_properties.rs): the core ones listed, a property added, renamed,
//! set, checked by its kind and deleted, a configuration's own value, a
//! text naming a variable that varies, a variable's rename and delete,
//! Undo, a save and an open, and a file from before.

use cad_core::document::DocumentState;
use cad_core::ids::ConfigurationId;
use cad_core::properties::{Kind, PropertyState};
use cad_kernel::mock::MockKernel;
use cad_protocol::methods::{configuration, doc, property, variable};

fn props(tree: &DocumentState) -> &[PropertyState] {
    &tree.part.as_ref().unwrap().properties
}

fn prop<'a>(tree: &'a DocumentState, key: &str) -> &'a PropertyState {
    props(tree)
        .iter()
        .find(|p| p.property.key == key)
        .unwrap_or_else(|| panic!("no property {key}"))
}

fn keys(tree: &DocumentState) -> Vec<&str> {
    props(tree)
        .iter()
        .map(|p| p.property.key.as_str())
        .collect()
}

fn id(tree: &DocumentState, name: &str) -> ConfigurationId {
    tree.part
        .as_ref()
        .unwrap()
        .configurations
        .iter()
        .find(|c| c.name == name)
        .unwrap()
        .id
}

#[test]
fn properties_through_the_mock() {
    let mock = MockKernel::spawn().unwrap();
    let k = mock.client.clone();
    let dir = std::env::temp_dir().join(format!("cad-mock-k96h-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    futures::executor::block_on(async {
        let hello = k.hello().await.unwrap();
        assert!(hello.capabilities.iter().any(|c| c == property::CAPABILITY));
        let doc = k.doc_open(&dir.join("sample.vola")).await.unwrap().id;
        for (name, text) in [("d", "4"), ("length", "15")] {
            k.variable_set(variable::SetParams {
                doc,
                name: name.into(),
                expression: Some(text.into()),
                comment: None,
            })
            .await
            .unwrap();
        }
        // the core ones, always listed
        let tree = k.doc_tree(doc).await.unwrap();
        assert_eq!(keys(&tree), ["part_number", "description"]);

        let tree = k
            .property_add(property::AddParams {
                doc,
                name: "Lead time".into(),
                kind: Kind::Number { unit: "d".into() },
                required: true,
                starts: "10".into(),
            })
            .await
            .unwrap();
        assert_eq!(tree.undo[0], "Add Property");
        assert_eq!(keys(&tree), ["part_number", "description", "lead_time"]);
        assert_eq!(prop(&tree, "lead_time").shown, "10 d");
        assert!(prop(&tree, "lead_time").property.required);

        // refused, as the engine refuses them
        for (params, says) in [
            ("Lead TIME", "Another property"),
            ("D", "variable d"),
            ("Mass", "already"),
        ] {
            let why = k
                .property_add(property::AddParams {
                    doc,
                    name: params.into(),
                    kind: Kind::Text,
                    required: false,
                    starts: String::new(),
                })
                .await
                .unwrap_err();
            assert!(why.to_string().contains(says), "{params}: {why}");
        }
        let why = k
            .property_set(property::SetParams {
                doc,
                key: "lead_time".into(),
                value: "soon".into(),
            })
            .await
            .unwrap_err();
        assert!(why.to_string().contains("must be"), "{why}");
        let why = k
            .variable_set(variable::SetParams {
                doc,
                name: "lead_time".into(),
                expression: Some("2".into()),
                comment: None,
            })
            .await
            .unwrap_err();
        assert!(why.to_string().contains("property Lead time"), "{why}");

        // a text naming variables, in two configurations
        k.property_set(property::SetParams {
            doc,
            key: "description".into(),
            value: "Hex standoff M{{d}} × {{length}}".into(),
        })
        .await
        .unwrap();
        let tree = k
            .configuration_add(configuration::AddParams {
                doc,
                name: "M6".into(),
            })
            .await
            .unwrap();
        let (four, six) = (id(&tree, "Default"), id(&tree, "M6"));
        let tree = k
            .configuration_set_value(configuration::SetValueParams {
                doc,
                id: six,
                variable: "d".into(),
                expression: "6".into(),
            })
            .await
            .unwrap();
        assert_eq!(prop(&tree, "description").shown, "Hex standoff M6 × 15");
        let tree = k
            .configuration_set_property(configuration::SetPropertyParams {
                doc,
                id: six,
                property: "part_number".into(),
                value: "SO-6".into(),
            })
            .await
            .unwrap();
        assert!(prop(&tree, "part_number").varies);
        let table = k
            .configuration_table(configuration::TableParams {
                doc,
                configurations: vec![],
            })
            .await
            .unwrap();
        let row = |key: &str| {
            table
                .properties
                .iter()
                .find(|r| r.property == key)
                .unwrap()
                .clone()
        };
        assert_eq!(row("part_number").cells, ["", "SO-6"]);
        assert_eq!(
            row("description").shown,
            ["Hex standoff M4 × 15", "Hex standoff M6 × 15"]
        );
        assert_eq!(row("lead_time").shown, ["10 d", "10 d"]);
        let tree = k
            .configuration_show(configuration::IdParams { doc, id: four })
            .await
            .unwrap();
        assert_eq!(prop(&tree, "description").shown, "Hex standoff M4 × 15");
        assert_eq!(prop(&tree, "part_number").here, "");

        // a variable's rename follows; its delete is refused while named
        let tree = k
            .variable_rename(variable::RenameParams {
                doc,
                from: "d".into(),
                to: "thread".into(),
            })
            .await
            .unwrap();
        assert_eq!(
            prop(&tree, "description").property.value,
            "Hex standoff M{{thread}} × {{length}}"
        );
        let why = k
            .variable_delete(variable::DeleteParams {
                doc,
                name: "thread".into(),
            })
            .await
            .unwrap_err();
        assert!(why.to_string().contains("Description"), "{why}");

        // renamed, its configuration's value with it; undone
        let tree = k
            .configuration_set_property(configuration::SetPropertyParams {
                doc,
                id: six,
                property: "lead_time".into(),
                value: "12".into(),
            })
            .await
            .unwrap();
        assert!(prop(&tree, "lead_time").varies);
        let tree = k
            .property_rename(property::RenameParams {
                doc,
                key: "lead_time".into(),
                name: "Delivery".into(),
            })
            .await
            .unwrap();
        assert_eq!(prop(&tree, "delivery").property.former, ["lead_time"]);
        assert!(prop(&tree, "delivery").varies);
        let tree = k.doc_undo(doc).await.unwrap();
        assert!(keys(&tree).contains(&"lead_time"));

        // saved and opened: as it was
        let want = props(&tree).to_vec();
        let file = dir.join("standoff.vola");
        k.doc_save(doc, Some(&file)).await.unwrap();
        let again = k.doc_open(&file).await.unwrap().id;
        let opened = k.doc_tree(again).await.unwrap();
        assert_eq!(props(&opened), want.as_slice());

        // a file from before: the PDM's section is the model's
        let older = dir.join("older.vola");
        let fresh = k.doc_open(&dir.join("sample.vola")).await.unwrap().id;
        k.doc_save_with(doc::SaveParams {
            doc: fresh,
            path: Some(older.clone()),
            copy: true,
            keep_name: false,
            uid: None,
            data: [(
                "pdm".to_owned(),
                serde_json::json!({"part_number": "BR-7", "description": "A bracket"}),
            )]
            .into(),
        })
        .await
        .unwrap();
        let read = k.doc_open(&older).await.unwrap().id;
        let tree = k.doc_tree(read).await.unwrap();
        assert_eq!(prop(&tree, "part_number").property.value, "BR-7");
        assert_eq!(prop(&tree, "description").shown, "A bracket");
        assert!(!tree.modified);
    });
    let _ = std::fs::remove_dir_all(&dir);
}
