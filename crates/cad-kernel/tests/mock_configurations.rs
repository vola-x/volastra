//! `configuration.*` over the wire against the mock
//! kernel, as the app sends them: a second configuration made and shown, a
//! variable's value in each, a feature left out of one and saying so, the
//! table, and Undo. (The app's engine's side:
//! crates/cad-engine/tests/configurations.rs.)

use cad_core::document::{ConfigurationStatus, DocumentState, ObjectStatus};
use cad_core::ids::{ConfigurationId, ObjectName};
use cad_kernel::mock::MockKernel;
use cad_protocol::methods::{configuration, variable};

fn listed(tree: &DocumentState) -> Vec<(&str, bool, bool)> {
    tree.part
        .as_ref()
        .unwrap()
        .configurations
        .iter()
        .map(|c| (c.name.as_str(), c.default, c.showing))
        .collect()
}

fn id(tree: &DocumentState, name: &str) -> ConfigurationId {
    let part = tree.part.as_ref().unwrap();
    part.configurations
        .iter()
        .find(|c| c.name == name)
        .unwrap()
        .id
}

#[test]
fn configurations_through_the_mock() {
    let mock = MockKernel::spawn().unwrap();
    let k = mock.client.clone();
    let dir = std::env::temp_dir().join(format!("cad-mock-9l0f-{}", std::process::id()));
    futures::executor::block_on(async {
        // the sample part: Boss-Extrude1 (Pad) from Sketch
        let doc = k.doc_open(&dir.join("sample.vola")).await.unwrap().id;
        k.variable_set(variable::SetParams {
            doc,
            name: "t".into(),
            expression: Some("5".into()),
            comment: None,
        })
        .await
        .unwrap();
        let why = k
            .configuration_add(configuration::AddParams {
                doc,
                name: " ".into(),
            })
            .await
            .unwrap_err();
        assert!(why.to_string().contains("needs a name"), "{why}");

        let tree = k
            .configuration_add(configuration::AddParams {
                doc,
                name: "Thick".into(),
            })
            .await
            .unwrap();
        assert_eq!(tree.undo[0], "Add Configuration");
        assert_eq!(
            listed(&tree),
            vec![("Default", true, false), ("Thick", false, true)]
        );
        let (default, thick) = (id(&tree, "Default"), id(&tree, "Thick"));

        // a value in the one showing is the part's; in the other, the table's
        let tree = k
            .configuration_set_value(configuration::SetValueParams {
                doc,
                id: thick,
                variable: "t".into(),
                expression: "8".into(),
            })
            .await
            .unwrap();
        let t = &tree.part.as_ref().unwrap().variables[0];
        assert!(t.varies);
        assert_eq!((t.expression.as_str(), t.value), ("8", 8.0));
        let tree = k
            .configuration_set_value(configuration::SetValueParams {
                doc,
                id: default,
                variable: "t".into(),
                expression: "6".into(),
            })
            .await
            .unwrap();
        assert_eq!(tree.part.as_ref().unwrap().variables[0].value, 8.0);
        // it is out of date until built apart, which is no undo step
        let status = |tree: &DocumentState, id: ConfigurationId| {
            let part = tree.part.as_ref().unwrap();
            part.configurations
                .iter()
                .find(|c| c.id == id)
                .unwrap()
                .status
        };
        assert_eq!(status(&tree, default), Some(ConfigurationStatus::OutOfDate));
        assert_eq!(status(&tree, thick), Some(ConfigurationStatus::Built));
        let steps = tree.undo.len();
        let tree = k
            .configuration_build(configuration::IdParams { doc, id: default })
            .await
            .unwrap();
        assert_eq!(status(&tree, default), Some(ConfigurationStatus::Built));
        assert_eq!(tree.undo.len(), steps);

        // left out of the one not showing: not suppressed now
        let tree = k
            .configuration_leave_out(configuration::LeaveOutParams {
                doc,
                id: default,
                features: vec![ObjectName::from("Pad")],
                left_out: true,
            })
            .await
            .unwrap();
        let pad = |tree: &DocumentState| {
            let part = tree.part.as_ref().unwrap();
            part.features
                .iter()
                .find(|f| f.name.as_str() == "Pad")
                .unwrap()
                .clone()
        };
        assert!(!pad(&tree).suppressed);

        let table = k
            .configuration_table(configuration::TableParams {
                doc,
                configurations: vec![],
            })
            .await
            .unwrap();
        assert_eq!(table.configurations, vec![default, thick]);
        let cells: Vec<(&str, f64)> = table.variables[0]
            .cells
            .iter()
            .map(|c| (c.expression.as_str(), c.value))
            .collect();
        assert_eq!(cells, vec![("6", 6.0), ("8", 8.0)]);
        assert_eq!(table.features[0].name.as_str(), "Pad");
        assert_eq!(table.features[0].left_out, vec![true, false]);

        // shown: its value, the feature left out here only
        let tree = k
            .configuration_show(configuration::IdParams { doc, id: default })
            .await
            .unwrap();
        assert_eq!(tree.undo[0], "Show Configuration");
        assert_eq!(tree.part.as_ref().unwrap().variables[0].value, 6.0);
        assert!(pad(&tree).suppressed);
        assert_eq!(
            pad(&tree).status,
            ObjectStatus::Suppressed {
                with: None,
                here: true
            }
        );
        assert!(pad(&tree).status.is_left_out_here());

        // Undo shows the one before
        let tree = k.doc_undo(doc).await.unwrap();
        assert_eq!(listed(&tree)[1], ("Thick", false, true));
        assert_eq!(tree.part.as_ref().unwrap().variables[0].value, 8.0);
        assert!(!pad(&tree).suppressed);

        // the default is never deleted; down to one nothing varies
        let why = k
            .configuration_delete(configuration::IdParams { doc, id: default })
            .await
            .unwrap_err();
        assert!(why.to_string().contains("default"), "{why}");
        let tree = k
            .configuration_delete(configuration::IdParams { doc, id: thick })
            .await
            .unwrap();
        assert_eq!(listed(&tree), vec![("Default", true, true)]);
        assert!(!tree.part.as_ref().unwrap().variables[0].varies);
        assert_eq!(
            pad(&tree).status,
            ObjectStatus::Suppressed {
                with: None,
                here: false
            }
        );
    });
}
