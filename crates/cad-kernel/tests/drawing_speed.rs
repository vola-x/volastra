//! How fast drawings are on the app's engine: a generated big part (`make
//! big-part`, an aircraft of ~290 bodies) and the showcase, each projected
//! from every standard and isometric view and through a section, the first
//! time and again (from what the engine kept), and their references
//! resolved. A measurement, not a check: run with `cargo test -p cad-kernel
//! --test drawing_speed -- --ignored --nocapture`, the engine built in
//! release (`CAD_ENGINE_BIN`, else the newest found).

use cad_core::document::DocumentState;
use cad_core::ids::{DocId, ElementName, ObjectName};
use cad_kernel::{EngineLocator, KernelClient, KernelLauncher, showcase};
use cad_protocol::methods::drawing::{ProjectParams, ProjectResult, SectionCut, ViewFrame};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const S3: f64 = 0.577_350_269_189_625_8;

fn frames() -> Vec<(String, ViewFrame)> {
    let f = |t: [f64; 3], r: [f64; 3]| ViewFrame {
        toward_viewer: t,
        right: r,
    };
    let mut out = vec![
        ("front".into(), f([0.0, -1.0, 0.0], [1.0, 0.0, 0.0])),
        ("top".into(), f([0.0, 0.0, 1.0], [1.0, 0.0, 0.0])),
        ("right".into(), f([1.0, 0.0, 0.0], [0.0, 1.0, 0.0])),
    ];
    for (sx, sy) in [(1.0, -1.0), (-1.0, -1.0)] {
        let t = [sx * S3, sy * S3, S3];
        let n = (t[0] * t[0] + t[1] * t[1]).sqrt();
        out.push((format!("iso{sx:+}{sy:+}"), f(t, [-t[1] / n, t[0] / n, 0.0])));
    }
    out
}

async fn part_of(k: &KernelClient, doc: DocId) -> ObjectName {
    let tree: DocumentState = k
        .call_typed("doc.tree", serde_json::json!({"doc": doc}))
        .await
        .expect("the tree");
    tree.part.expect("a part").name
}

struct Timed {
    view: String,
    first: Duration,
    again: Duration,
    curves: usize,
}

async fn views(
    k: &KernelClient,
    doc: DocId,
    object: &ObjectName,
    section: SectionCut,
) -> (Vec<Timed>, Duration) {
    let mut asks: Vec<(String, ViewFrame, Option<SectionCut>)> =
        frames().into_iter().map(|(n, f)| (n, f, None)).collect();
    asks.push(("section".into(), frames()[0].1, Some(section)));
    let mut out = vec![];
    let mut sources: Vec<ElementName> = vec![];
    for (view, frame, section) in asks {
        let params = ProjectParams {
            hidden_at_most: None,
            curves: None,
            doc,
            object: object.clone(),
            frame,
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
        let t = Instant::now();
        let r: ProjectResult = k
            .drawing_project(params.clone())
            .await
            .unwrap_or_else(|e| panic!("{view}: {e}"));
        let first = t.elapsed();
        let t = Instant::now();
        let _ = k.drawing_project(params).await.unwrap();
        let again = t.elapsed();
        sources.extend(r.curves.iter().filter_map(|c| c.source.clone()).take(200));
        out.push(Timed {
            view,
            first,
            again,
            curves: r.curves.len(),
        });
    }
    sources.sort();
    sources.dedup();
    sources.truncate(500);
    let added = k
        .drawing_reference_add(cad_protocol::methods::drawing::ReferenceAddParams {
            doc,
            object: object.clone(),
            holder: "speed".into(),
            elements: sources,
            part: None,
            flat: None,
            component: None,
            configuration: None,
        })
        .await
        .expect("references");
    let t = Instant::now();
    let _ = k
        .drawing_reference_resolve(doc, added.refs)
        .await
        .expect("resolved");
    (out, t.elapsed())
}

fn report(engine: &str, part: &str, timed: &[Timed], resolve: Duration) {
    let total: Duration = timed.iter().map(|t| t.first).sum();
    eprintln!(
        "{engine} {part}: every view {:.0} ms the first time; 500 references resolved in {:.1} ms",
        total.as_secs_f64() * 1e3,
        resolve.as_secs_f64() * 1e3
    );
    for t in timed {
        eprintln!(
            "  {:<10} {:>8.1} ms first, {:>7.2} ms again, {} curves",
            t.view,
            t.first.as_secs_f64() * 1e3,
            t.again.as_secs_f64() * 1e3,
            t.curves
        );
    }
}

fn run(engine: &str, launcher: KernelLauncher) {
    let spawned = launcher.spawn().expect("the engine starts");
    let k = spawned.client.clone();
    futures::executor::block_on(async {
        let big = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/big-part.step");
        if big.is_file() {
            let t = Instant::now();
            let info = k.import_part(&big).await.expect("the big part read");
            eprintln!(
                "{engine}: the big part read in {:.1} s",
                t.elapsed().as_secs_f64()
            );
            let part = part_of(&k, info.id).await;
            let (timed, resolve) = views(
                &k,
                info.id,
                &part,
                SectionCut {
                    origin: [0.0, 0.0, 0.0],
                    normal: [0.0, -1.0, 0.0],
                    parents: vec![],
                    uncut: Vec::new(),
                },
            )
            .await;
            report(engine, "big part", &timed, resolve);
        } else {
            eprintln!("no big part: make big-part");
        }
        let tree = showcase::build(&k).await.unwrap_or_else(|e| panic!("{e}"));
        let part = part_of(&k, tree.id).await;
        let (timed, resolve) = views(
            &k,
            tree.id,
            &part,
            SectionCut {
                origin: [0.0, 0.0, 0.0],
                normal: [0.0, -1.0, 0.0],
                parents: vec![],
                uncut: Vec::new(),
            },
        )
        .await;
        report(engine, "showcase", &timed, resolve);
        let _ = k.shutdown().await;
    });
}

#[test]
#[ignore = "a measurement: run it by name"]
fn drawing_speed() {
    if let Some(exe) = EngineLocator::find() {
        eprintln!("The app's engine: {}", exe.display());
        run("engine", KernelLauncher::new(exe));
    }
}
