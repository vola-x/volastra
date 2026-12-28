//! How fast the kernel answers: a measurement, not a check.
//! `make kernel-bench` runs it on the app's engine and prints, for the
//! showcase, the surface showcase and a generated big part, how long each
//! takes to build through the protocol, and how long a full rebuild takes
//! after an edit of the first feature. The big part is built as the app
//! builds while someone models: each feature followed by the tree and the
//! part's mesh, so what grows with the part shows as the later features
//! taking longer than the first. A change made for speed quotes these
//! numbers before and after.

use std::time::{Duration, Instant};

use cad_core::document::DocumentState;
use cad_core::ids::{DocId, ObjectName};
use cad_kernel::{EngineLocator, KernelClient, KernelLauncher, showcase};
use cad_protocol::methods::{feature, shape, sketch};
use cad_protocol::sketch::{
    ConstraintKind, GeoRef, Geometry, Point2, PointPos, SketchOp, pending_geo,
};

/// The app's own tolerances (`cad-ui` `TESSELLATION_MM`, `_DEG`).
const LINEAR_MM: f64 = 0.05;
const ANGULAR_DEG: f64 = 12.0;

/// Holes in the big part, one Cut-Extrude each.
const HOLES: usize = 48;

#[test]
#[ignore = "a measurement; make kernel-bench"]
fn kernel_speed() {
    if EngineLocator::find().is_none() {
        eprintln!("kernel_speed: the engine is not built (cargo build -p cad-engine)");
        return;
    }
    let mut lines = vec![];
    {
        let spawned = KernelLauncher::discover().unwrap().spawn().unwrap();
        let k = spawned.client.clone();
        futures::executor::block_on(async {
            let t = Instant::now();
            let tree = showcase::build(&k).await.unwrap_or_else(|e| panic!("{e}"));
            lines.push(format!("showcase: built in {}", ms(t.elapsed())));
            let rebuild = rebuild_first(&k, &tree).await;
            lines.push(format!("showcase: full rebuild {}", rebuild));
            lines.push(format!("showcase: {}", cancel(&k, &tree).await));
        });
    }
    {
        let spawned = KernelLauncher::discover().unwrap().spawn().unwrap();
        let k = spawned.client.clone();
        futures::executor::block_on(async {
            let t = Instant::now();
            showcase::build_surfaces(&k)
                .await
                .unwrap_or_else(|e| panic!("{e}"));
            lines.push(format!("surface showcase: built in {}", ms(t.elapsed())));
        });
    }
    {
        let spawned = KernelLauncher::discover().unwrap().spawn().unwrap();
        let k = spawned.client.clone();
        futures::executor::block_on(async {
            let (tree, steps) = big_part(&k).await;
            let total: Duration = steps.iter().sum();
            let first: Duration = steps[1..9].iter().sum::<Duration>() / 8;
            let last: Duration = steps[steps.len() - 8..].iter().sum::<Duration>() / 8;
            lines.push(format!(
                "big part ({HOLES} cuts): built in {}; a cut with its tree and mesh: first {}, last {}",
                ms(total),
                ms(first),
                ms(last)
            ));
            let rebuild = rebuild_first(&k, &tree).await;
            lines.push(format!("big part: full rebuild {}", rebuild));
            lines.push(format!("big part: {}", cancel(&k, &tree).await));
        });
    }
    for l in lines {
        eprintln!("kernel_speed: {l}");
    }
}

/// The best of three full rebuilds after an edit of the part's first
/// feature, and the slowest.
async fn rebuild_first(k: &KernelClient, tree: &DocumentState) -> String {
    let first = tree.part.as_ref().unwrap().features[0].name.clone();
    let got = k
        .feature_get(feature::GetParams {
            doc: tree.id,
            feature: first.clone(),
        })
        .await
        .unwrap();
    let mut times = vec![];
    for _ in 0..3 {
        let t = Instant::now();
        k.feature_update(feature::UpdateParams {
            doc: tree.id,
            feature: first.clone(),
            call: got.call.clone().expect("an extrude's call"),
            scope: feature::Scope::All,
            expressions: Default::default(),
            progress: None,
        })
        .await
        .unwrap();
        times.push(t.elapsed());
    }
    times.sort();
    format!("{} (slowest {})", ms(times[0]), ms(times[2]))
}

/// A tool cancelled before it built anything, as the app cancelled it
/// before that changed: an empty transaction opened and aborted, the
/// tree, then the model again (the tree, every sketch, the part's mesh).
async fn cancel(k: &KernelClient, tree: &DocumentState) -> String {
    let doc = tree.id;
    let t = Instant::now();
    k.transaction_begin(doc, cad_words::StepName::plain("Combine"))
        .await
        .unwrap();
    k.transaction_abort(doc).await.unwrap();
    k.doc_tree(doc).await.unwrap();
    let abort = t.elapsed();
    let t = Instant::now();
    let again = k.doc_tree(doc).await.unwrap();
    for (name, object) in &again.objects {
        if object.kind.is_sketch() {
            k.sketch_get(doc, name).await.unwrap();
        }
    }
    look_only_mesh(k, doc, &again.part.as_ref().unwrap().name).await;
    format!(
        "Esc on an untouched tool, as before: abort {}, the model again {}",
        ms(abort),
        ms(t.elapsed())
    )
}

async fn look_only_mesh(k: &KernelClient, doc: DocId, part: &ObjectName) {
    k.shape_tessellate(shape::TessellateParams {
        fineness: None,
        fast: None,
        doc,
        object: part.clone(),
        linear_deflection: LINEAR_MM,
        angular_deflection: ANGULAR_DEG,
        part: shape::ShapePart::Result,
        have: None,
    })
    .await
    .unwrap();
}

/// A 300 x 300 x 10 mm plate on the Top Plane, then [`HOLES`] holes in a
/// grid, each its own sketch and Cut-Extrude through all, each followed by
/// the tree and the part's mesh as the app asks for them. Returns the
/// tree and each step's time (the plate's first).
async fn big_part(k: &KernelClient) -> (DocumentState, Vec<Duration>) {
    let doc = k.doc_new("Big", true).await.unwrap().id;
    let part = k.doc_tree(doc).await.unwrap().part.unwrap().name;
    let mut steps = vec![];
    let t = Instant::now();
    let s = sketch_on_top(k, doc).await;
    let corners = [[0.0, 0.0], [300.0, 0.0], [300.0, 300.0], [0.0, 300.0]];
    let mut ops: Vec<SketchOp> = (0..4)
        .map(|i| {
            add(Geometry::Line {
                start: corners[i],
                end: corners[(i + 1) % 4],
            })
        })
        .collect();
    for i in 0..4 {
        ops.push(SketchOp::AddConstraint {
            kind: ConstraintKind::Coincident,
            first: at(i, PointPos::End),
            second: Some(at((i + 1) % 4, PointPos::Start)),
            third: None,
            value: None,
            driving: true,
            picked_first: None,
        });
    }
    apply(k, doc, &s, ops).await;
    extrude(k, doc, &s, vec![], feature::Operation::Add, blind(10.0)).await;
    look(k, doc, &part).await;
    steps.push(t.elapsed());
    for i in 0..HOLES {
        let t = Instant::now();
        let s = sketch_on_top(k, doc).await;
        let c = [20.0 + 37.0 * (i % 8) as f64, 20.0 + 45.0 * (i / 8) as f64];
        apply(
            k,
            doc,
            &s,
            vec![add(Geometry::Circle {
                center: c,
                radius: 6.0,
            })],
        )
        .await;
        extrude(
            k,
            doc,
            &s,
            vec![c],
            feature::Operation::Cut,
            ("through_all", 10.0),
        )
        .await;
        look(k, doc, &part).await;
        steps.push(t.elapsed());
    }
    (k.doc_tree(doc).await.unwrap(), steps)
}

/// What the app asks for after a feature: the tree and the part's mesh.
async fn look(k: &KernelClient, doc: DocId, part: &ObjectName) {
    k.doc_tree(doc).await.unwrap();
    k.shape_tessellate(shape::TessellateParams {
        fineness: None,
        fast: None,
        doc,
        object: part.clone(),
        linear_deflection: LINEAR_MM,
        angular_deflection: ANGULAR_DEG,
        part: shape::ShapePart::Result,
        have: None,
    })
    .await
    .unwrap();
}

async fn sketch_on_top(k: &KernelClient, doc: DocId) -> ObjectName {
    k.sketch_create(sketch::CreateParams {
        doc,
        support: sketch::SketchSupport::BasePlane {
            plane: sketch::BasePlane::Xy,
        },
        label: None,
    })
    .await
    .unwrap()
    .sketch
}

async fn apply(k: &KernelClient, doc: DocId, s: &ObjectName, ops: Vec<SketchOp>) {
    k.sketch_apply(sketch::ApplyParams {
        doc,
        sketch: s.clone(),
        name: cad_words::StepName::plain("Draw"),
        ops,
        scope: Default::default(),
    })
    .await
    .unwrap();
}

async fn extrude(
    k: &KernelClient,
    doc: DocId,
    s: &ObjectName,
    regions: Vec<Point2>,
    operation: feature::Operation,
    end: (&str, f64),
) {
    let profile: Vec<feature::PickRef> = if regions.is_empty() {
        vec![feature::PickRef::whole(s.clone())]
    } else {
        regions
            .iter()
            .enumerate()
            .map(|(i, at)| feature::PickRef {
                inside: Some(*at),
                ..feature::PickRef::of(s.clone(), &format!("Region{}", i + 1))
            })
            .collect()
    };
    let call = feature::ToolCall::of(&cad_tools::EXTRUDE)
        .with_picks("profile", profile)
        .with_choice("end", end.0)
        .with_param("distance", end.1);
    let call = match operation {
        feature::Operation::Add => call.with_choice("operation", "add"),
        feature::Operation::Cut => call.with_choice("operation", "cut"),
        feature::Operation::Auto => call,
    };
    let made = k
        .feature_create(feature::CreateParams {
            doc,
            call,
            label: None,
            scope: feature::Scope::All,
            expressions: Default::default(),
            progress: None,
        })
        .await
        .unwrap();
    assert!(
        made.recompute.failures.is_empty(),
        "{:?}",
        made.recompute.failures
    );
}

fn add(geometry: Geometry) -> SketchOp {
    SketchOp::AddGeometry {
        geometry,
        construction: false,
    }
}

fn at(index: usize, pos: PointPos) -> GeoRef {
    GeoRef {
        geo: pending_geo(index),
        pos,
    }
}

/// A Blind end `mm` long, as an extrude's call has it.
fn blind(mm: f64) -> (&'static str, f64) {
    ("blind", mm)
}

fn ms(d: Duration) -> String {
    format!("{} ms", d.as_millis())
}
