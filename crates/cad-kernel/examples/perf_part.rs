//! Writes a generated part of many features and sketches for the
//! performance suite, which the big part (one Import, no sketches) does
//! not exercise. Made through the protocol on the app's engine, as the
//! app makes features. Everything here is made up.
//!
//! ```sh
//! make perf-part     # target/perf-part.volapart
//! CAD_ENGINE_BIN=target/release/cad-engine \
//!   cargo run --release -p cad-kernel --example perf_part -- out.vola
//! ```
//!
//! What it holds, in this order (the names the perf scripts select are
//! checked at the end, so an engine that numbers otherwise fails here, not
//! in the suite):
//!
//! - Boss-Extrude1: a toothed plate 300 across and 10 thick from `Plate`,
//!   500 teeth, its outline one wire of 1,000 lines;
//! - Cut-Extrude1: 49 holes through all, one sketch of 49 circles; the
//!   plate then has some 3,100 edges (a fillet's tangent chain, relinking,
//!   ids and meshes on a body of thousands of elements). Not hundreds of
//!   holes: OCCT meshes a face with many holes slowly;
//! - 60 boxes beside it, each a sketch and a Boss-Extrude, each its body;
//! - 20 through-all cuts across the boxes, each its sketch of one circle
//!   (Through All measured again when a body before it changes);
//! - 10 fillets on the boxes' edges.
//!
//! 82 sketches, 92 features, 61 bodies.

use cad_core::document::DocumentState;
use cad_core::ids::{DocId, ObjectName};
use cad_kernel::{KernelClient, KernelLauncher};
use cad_protocol::methods::{feature, shape, sketch};
use cad_protocol::sketch::{Geometry, Point2, SketchOp, SolveStatus};
use std::f64::consts::PI;
use std::path::PathBuf;
use std::time::Instant;

/// What the perf scripts name (tests/perf/perf-part.json): an edge of the
/// plate's toothed top, as the part numbers it, and a box in the middle of
/// the timeline, to delete.
const PLATE_EDGE: &str = "Edge4";
const MIDDLE: &str = "Extrude040";

type Step<T> = Result<T, String>;

struct Maker {
    k: KernelClient,
    doc: DocId,
}

fn add(geometry: Geometry) -> SketchOp {
    SketchOp::AddGeometry {
        geometry,
        construction: false,
    }
}

fn line(start: Point2, end: Point2) -> SketchOp {
    add(Geometry::Line { start, end })
}

fn circle(x: f64, y: f64, radius: f64) -> SketchOp {
    add(Geometry::Circle {
        center: [x, y],
        radius,
    })
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<SketchOp> {
    let c = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    (0..4).map(|i| line(c[i], c[(i + 1) % 4])).collect()
}

enum End {
    Blind(f64),
    ThroughAll,
}

impl Maker {
    async fn sketch(&self, label: &str, ops: Vec<SketchOp>) -> Step<ObjectName> {
        let made = self
            .k
            .sketch_create(sketch::CreateParams {
                doc: self.doc,
                support: sketch::SketchSupport::BasePlane {
                    plane: sketch::BasePlane::Xy,
                },
                label: Some(label.into()),
            })
            .await
            .map_err(|e| e.to_string())?;
        let applied = self
            .k
            .sketch_apply(sketch::ApplyParams {
                doc: self.doc,
                sketch: made.sketch.clone(),
                name: cad_words::StepName::plain("Geometry"),
                ops,
                scope: Default::default(),
            })
            .await
            .map_err(|e| e.to_string())?;
        let solve = &applied.state.solve;
        if solve.status != SolveStatus::Ok {
            return Err(format!("{label}: the solver says {:?}", solve.status));
        }
        Ok(made.sketch)
    }

    async fn call(&self, call: feature::ToolCall) -> Step<ObjectName> {
        let made = self
            .k
            .feature_create(feature::CreateParams {
                doc: self.doc,
                call,
                label: None,
                scope: feature::Scope::All,
                expressions: Default::default(),
                progress: None,
            })
            .await
            .map_err(|e| e.to_string())?;
        if let Some(f) = made.recompute.failures.first() {
            return Err(f.message.english());
        }
        Ok(made.feature)
    }

    async fn extrude(&self, s: &ObjectName, cut: bool, end: End) -> Step<ObjectName> {
        let (word, distance) = match end {
            End::Blind(l) => ("blind", l),
            End::ThroughAll => ("through_all", 10.0),
        };
        self.call(
            feature::ToolCall::of(&cad_tools::EXTRUDE)
                .with_picks("profile", [feature::PickRef::whole(s.clone())])
                .with_choice("end", word)
                .with_param("distance", distance)
                .with_choice("operation", if cut { "cut" } else { "add" }),
        )
        .await
    }

    /// The part's edges, each its name and its polyline's points, in the
    /// part's numbering.
    async fn edges(&self) -> Step<Vec<(String, Vec<[f64; 3]>)>> {
        let t = self
            .k
            .shape_tessellate(shape::TessellateParams {
                fineness: None,
                fast: None,
                doc: self.doc,
                object: ObjectName::from("Part"),
                linear_deflection: 2.0,
                angular_deflection: 30.0,
                part: Default::default(),
                have: None,
            })
            .await
            .map_err(|e| e.to_string())?;
        Ok(t.result
            .edges
            .iter()
            .filter(|e| e.count > 0)
            .map(|e| {
                let points = t.edge_positions[e.start as usize..(e.start + e.count) as usize]
                    .iter()
                    .map(|p| p.map(f64::from))
                    .collect();
                (e.element.0.clone(), points)
            })
            .collect())
    }

    async fn tree(&self) -> Step<DocumentState> {
        self.k.doc_tree(self.doc).await.map_err(|e| e.to_string())
    }
}

fn number(name: &str) -> u32 {
    name.trim_start_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .unwrap_or(u32::MAX)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

async fn build(m: &Maker) -> Step<String> {
    let teeth: Vec<Point2> = (0..1000)
        .map(|k| {
            let a = 2.0 * PI * k as f64 / 1000.0;
            let r = if k % 2 == 0 { 150.0 } else { 146.0 };
            [150.0 + r * a.cos(), 150.0 + r * a.sin()]
        })
        .collect();
    let outline = (0..1000)
        .map(|k| line(teeth[k], teeth[(k + 1) % 1000]))
        .collect();
    let plate = m.sketch("Plate", outline).await?;
    m.extrude(&plate, false, End::Blind(10.0)).await?;
    let holes = (0..7)
        .flat_map(|i| {
            (0..7).map(move |j| circle(60.0 + 30.0 * i as f64, 60.0 + 30.0 * j as f64, 4.0))
        })
        .collect();
    let holes = m.sketch("Holes", holes).await?;
    m.extrude(&holes, true, End::ThroughAll).await?;
    for k in 0..60 {
        let (x, y) = (20.0 * (k % 15) as f64, -40.0 - 30.0 * (k / 15) as f64);
        let s = m
            .sketch(&format!("Box{}", k + 1), rect(x, y, x + 12.0, y + 20.0))
            .await?;
        m.extrude(&s, false, End::Blind(8.0 + (k % 5) as f64))
            .await?;
    }
    for k in 0..20 {
        let (x, y) = (6.0 + 20.0 * (k % 15) as f64, -30.0 - 30.0 * (k / 15) as f64);
        let s = m
            .sketch(&format!("Hole{}", k + 1), vec![circle(x, y, 2.5)])
            .await?;
        m.extrude(&s, true, End::ThroughAll).await?;
    }
    for k in 0..10 {
        // each box's top front edge, as the part numbers it now
        let (x, y) = (20.0 * (k % 15) as f64, -40.0 - 30.0 * (k / 15) as f64);
        let top = 8.0 + (k % 5) as f64;
        let edge = m
            .edges()
            .await?
            .into_iter()
            .find(|(_, p)| {
                p.len() == 2
                    && p.iter().all(|q| {
                        near(q[2], top)
                            && near(q[1], y)
                            && q[0] > x - 1e-3
                            && q[0] < x + 12.0 + 1e-3
                    })
            })
            .map(|(name, _)| name)
            .ok_or_else(|| format!("no top front edge on box {}", k + 1))?;
        m.call(
            feature::ToolCall::of(&cad_tools::FILLET)
                .with_picks("edges", [feature::PickRef::of("Part", &edge)])
                .with_choice("type", "fillet")
                .with_param("radius", 1.0),
        )
        .await?;
    }
    // the plate's first outer top edge, as the perf scripts select it
    let found = m
        .edges()
        .await?
        .into_iter()
        .filter(|(_, p)| {
            p.len() == 2
                && p.iter()
                    .all(|q| near(q[2], 10.0) && (q[0] - 150.0).hypot(q[1] - 150.0) > 145.0)
        })
        .map(|(name, _)| name)
        .min_by_key(|n| number(n))
        .ok_or("no outer top edge on the plate")?;
    if found != PLATE_EDGE {
        return Err(format!(
            "the plate's first outer top edge is {found}, not {PLATE_EDGE}: say so here and in tests/perf/perf-part.json"
        ));
    }
    let tree = m.tree().await?;
    let part = tree.part.as_ref().ok_or("no part")?;
    if !part.features.iter().any(|f| f.name.0 == MIDDLE) {
        return Err(format!(
            "no feature {MIDDLE} in the timeline: say what the middle box is here and in tests/perf/perf-part.json"
        ));
    }
    Ok(format!(
        "{} features, {} bodies",
        part.features.len(),
        part.bodies.len()
    ))
}

fn main() {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/perf-part.volapart".into()),
    );
    let started = Instant::now();
    let spawned = KernelLauncher::discover()
        .unwrap_or_else(|e| panic!("{e}"))
        .spawn()
        .expect("start the engine");
    let k = spawned.client.clone();
    futures::executor::block_on(async {
        k.hello().await.expect("the engine answers");
        let info = k.doc_new("Perf part", true).await.expect("a part");
        let m = Maker {
            k: k.clone(),
            doc: info.id,
        };
        let said = build(&m).await.unwrap_or_else(|e| panic!("perf-part: {e}"));
        if let Some(dir) = out.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        k.doc_save(info.id, Some(&out))
            .await
            .expect("save the part");
        println!(
            "perf-part: {said}, in {:.0} s -> {}",
            started.elapsed().as_secs_f64(),
            out.display()
        );
    });
}
