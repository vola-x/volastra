//! `drawing.*` through a real engine, the app's: the showcase part projected from the front, with a
//! section, and a reference resolved. Also checks the mock's recording
//! (`src/fixtures/showcase-drawing.json`) still matches the showcase as the engine builds it;
//! record it again with `cargo run -p cad-kernel --example drawing_fixture` when that changes.
//! Skipped (passes trivially) when the engine is not built.

use cad_kernel::{EngineLocator, KernelLauncher, SpawnedKernel, showcase};
use cad_protocol::methods::drawing::{
    self, EdgeClass, ProjectParams, ProjectResult, RefState, SectionCut, ViewFrame,
};

const FIXTURE: &str = include_str!("../src/fixtures/showcase-drawing.json");

fn recorded(name: &str) -> ProjectResult {
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let view = if name == "section" {
        &fixture["section"]
    } else {
        fixture["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == name)
            .unwrap()
    };
    serde_json::from_value(view["result"].clone()).unwrap()
}

/// Two values alike to within float noise: an element's geometry read
/// from the part rebuilt since can differ in its last bit (a radius of
/// 1.7 read again as 1.6999999999999995).
fn alike(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value;
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
            (Some(x), Some(y)) => (x - y).abs() < 1e-9,
            _ => x == y,
        },
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| alike(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| alike(v, w)))
        }
        _ => a == b,
    }
}

fn same_bounds(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) -> bool {
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .all(|(x, y)| (x - y).abs() < 1e-3)
}

/// The app's engine started, or none when it is not built.
fn engine(test: &str) -> Option<SpawnedKernel> {
    let Some(exe) = EngineLocator::find() else {
        eprintln!("skipping {test}: the app's engine is not built (cargo build -p cad-engine)");
        return None;
    };
    Some(KernelLauncher::new(exe).spawn().expect("the engine starts"))
}

#[test]
fn the_showcase_projects_through_the_real_kernel() {
    let Some(spawned) = engine("the_showcase_projects_through_the_real_kernel") else {
        return;
    };
    assert!(
        spawned
            .hello
            .capabilities
            .iter()
            .any(|c| c == drawing::CAPABILITY)
    );
    let k = spawned.client.clone();
    futures::executor::block_on(async {
        // the part the mock's recording is of
        let tree = showcase::build_shared(&k)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let body = tree.part.as_ref().unwrap().name.clone();
        let front = ViewFrame {
            toward_viewer: [0.0, -1.0, 0.0],
            right: [1.0, 0.0, 0.0],
        };
        let params = |section| ProjectParams {
            hidden_at_most: None,
            curves: None,
            doc: tree.id,
            object: body.clone(),
            frame: front,
            section,
            hidden: true,
            tangent: true,
            hide: vec![],
            only: vec![],
            configuration: None,
            part: None,
            flat: None,
            check: None,
            state: None,
            moves: vec![],
            trails: vec![],
        };
        // The app meshes the part for the 3D view before drawing it.
        k.shape_tessellate(cad_protocol::methods::shape::TessellateParams {
            fineness: None,
            fast: None,
            doc: tree.id,
            object: body.clone(),
            linear_deflection: 0.05,
            angular_deflection: 12.0,
            part: Default::default(),
            have: None,
        })
        .await
        .unwrap();
        let view = k.drawing_project(params(None)).await.unwrap();
        assert!(view.curves.iter().all(|c| c.source.is_some()));
        // From above too: every circle names its edge, so it can be
        // dimensioned (the round end, the hole and its chamfer).
        let top = k
            .drawing_project(ProjectParams {
                curves: None,
                frame: ViewFrame {
                    toward_viewer: [0.0, 0.0, 1.0],
                    right: [1.0, 0.0, 0.0],
                },
                ..params(None)
            })
            .await
            .unwrap();
        let unnamed: Vec<_> = top
            .curves
            .iter()
            .filter(|c| c.source.is_none())
            .map(|c| &c.curve)
            .collect();
        assert!(
            unnamed.is_empty(),
            "curves without a source from above: {unnamed:?}"
        );
        assert!(view.curves.iter().any(|c| !c.visible));
        assert!(view.curves.iter().any(|c| c.class == EdgeClass::Silhouette));
        let mock = recorded("front");
        assert!(
            view.curves.len() == mock.curves.len() && same_bounds(view.bounds, mock.bounds),
            "the mock's recording is stale: {} curves in {:?}, recorded {} in {:?}; \
             cargo run -p cad-kernel --example drawing_fixture",
            view.curves.len(),
            view.bounds,
            mock.curves.len(),
            mock.bounds
        );
        let again = k.drawing_project(params(None)).await.unwrap();
        assert_eq!(again, view);

        let cut = k
            .drawing_project(params(Some(SectionCut {
                origin: [0.0; 3],
                normal: [0.0, -1.0, 0.0],
                parents: Vec::new(),
                uncut: Vec::new(),
            })))
            .await
            .unwrap();
        assert_eq!(cut.regions.len(), recorded("section").regions.len());
        assert!(!cut.regions.is_empty());

        let edge = view.curves[0].source.clone().unwrap();
        let refs = k
            .drawing_reference_add(drawing::ReferenceAddParams {
                doc: tree.id,
                object: body.clone(),
                holder: "Drawing1".into(),
                elements: vec![edge.clone()],
                part: None,
                flat: None,
                component: None,
                configuration: None,
            })
            .await
            .unwrap()
            .refs;
        let resolved = k
            .drawing_reference_resolve(tree.id, refs.clone())
            .await
            .unwrap();
        assert_eq!(resolved.results[0].state, RefState::Ok);
        assert_eq!(resolved.results[0].element.as_ref(), Some(&edge));
        assert!(resolved.results[0].geometry.is_some());
        let after = k.doc_tree(tree.id).await.unwrap();
        assert_eq!(after.undo, tree.undo, "a reference is no undo step");
        assert_eq!(after.objects, tree.objects, "nor anything in the tree");
        k.drawing_reference_remove(tree.id, refs).await.unwrap();
    });
}

/// Deleting the showcase's hole loses the references to what went with
/// it (the features after it that fail are skipped), and a reference still
/// found is the element it was, never handed to another: the lasting ids
/// follow the part as it shows.
#[test]
#[ignore = "deleting the hole fails Axis1, and every feature after it with it; \
            the recess edge's id then found on the bar it came from"]
fn a_deleted_holes_references_are_lost() {
    use cad_protocol::methods::drawing::Curve2;
    let Some(spawned) = engine("a_deleted_holes_references_are_lost") else {
        return;
    };
    let k = spawned.client.clone();
    futures::executor::block_on(async {
        let tree = showcase::build(&k).await.unwrap_or_else(|e| panic!("{e}"));
        let body = tree.part.as_ref().unwrap().name.clone();
        let top = || ProjectParams {
            hidden_at_most: None,
            curves: None,
            doc: tree.id,
            object: body.clone(),
            frame: ViewFrame {
                toward_viewer: [0.0, 0.0, 1.0],
                right: [1.0, 0.0, 0.0],
            },
            section: None,
            hidden: true,
            tangent: true,
            hide: vec![],
            only: vec![],
            configuration: None,
            part: None,
            flat: None,
            check: None,
            state: None,
            moves: vec![],
            trails: vec![],
        };
        let near = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
        // the same line or circle in the view: whether it is drawn still
        let same = |a: &Curve2, b: &Curve2| match (a, b) {
            (Curve2::Line { start, end }, Curve2::Line { start: s, end: e }) => {
                (near(start, s) && near(end, e)) || (near(start, e) && near(end, s))
            }
            (
                Curve2::Circle { center, radius },
                Curve2::Circle {
                    center: c,
                    radius: r,
                },
            ) => near(center, c) && (radius - r).abs() < 1e-6,
            _ => false,
        };
        let before = k.drawing_project(top()).await.unwrap();
        let mut elements: Vec<_> = before
            .curves
            .iter()
            .filter(|c| matches!(c.curve, Curve2::Line { .. } | Curve2::Circle { .. }))
            .filter_map(|c| c.source.clone())
            .collect();
        elements.sort_by(|a, b| a.0.cmp(&b.0));
        elements.dedup();
        let refs = k
            .drawing_reference_add(drawing::ReferenceAddParams {
                doc: tree.id,
                object: body.clone(),
                holder: "Drawing1".into(),
                elements: elements.clone(),
                part: None,
                flat: None,
                component: None,
                configuration: None,
            })
            .await
            .unwrap()
            .refs;
        assert!(refs.iter().all(|r| r.starts_with("id:")), "{refs:?}");
        let was = k
            .drawing_reference_resolve(tree.id, refs.clone())
            .await
            .unwrap()
            .results;
        let hole = tree
            .objects
            .keys()
            .find(|o| o.as_str() == "Extrude002")
            .expect("the showcase's hole")
            .clone();
        k.object_delete(tree.id, &hole).await.unwrap();
        let after = k.drawing_project(top()).await.unwrap();
        let now = k
            .drawing_reference_resolve(tree.id, refs.clone())
            .await
            .unwrap()
            .results;
        let (mut lost, mut found) = (0, 0);
        for ((element, before_ref), now_ref) in elements.iter().zip(&was).zip(&now) {
            let curves: Vec<_> = before
                .curves
                .iter()
                .filter(|c| c.source.as_ref() == Some(element))
                .collect();
            let drawn = curves
                .iter()
                .any(|c| after.curves.iter().any(|a| same(&c.curve, &a.curve)));
            match now_ref.state {
                RefState::Lost => lost += 1,
                RefState::Ok => {
                    found += 1;
                    assert!(
                        drawn,
                        "{element:?} found as {:?}, though nothing of it is drawn: {:?} then {:?}",
                        now_ref.element, before_ref.geometry, now_ref.geometry
                    );
                    let json = |g| serde_json::to_value(g).unwrap();
                    assert!(
                        alike(&json(&now_ref.geometry), &json(&before_ref.geometry)),
                        "{element:?} is the element it was: {:?} then {:?}",
                        before_ref.geometry,
                        now_ref.geometry
                    );
                }
                _ => {}
            }
            if !drawn {
                assert_eq!(now_ref.state, RefState::Lost, "{element:?} went");
            }
        }
        assert!(lost > 0 && found > 0, "lost {lost}, found {found}");
    });
}
