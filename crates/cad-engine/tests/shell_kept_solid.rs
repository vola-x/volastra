//! Shell with faces kept solid: the hulls of the geometry
//! cases `tests/visual/shell-kept-*.json`, each with something standing on it
//! that stays solid, their walls measured here from the mesh, apart from what
//! the engine says of them. The geometry cases hold each answer to the one
//! accepted; these hold it to what is true of any: one closed solid, its walls
//! as thick as asked, and no thicker under what stands on it than that needs
//! (a fill that sagged through the hull was a valid solid of twice the metal).
//! And a build stopped inside the app's transaction leaves nothing behind.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_occt::Cancel;
use cad_protocol::envelope::ErrorCode;
use common::*;
use serde_json::{Value, json};

/// The least of their thickness the walls may come down to under what stays
/// solid (`cad_features`' shell, `THIN`).
const THIN: f64 = 0.9;
/// How far the mesh measured may lie off the shape, both sides of a wall.
const MESH: f64 = 0.05;
/// How far from the outside the inside may be, past the walls' thickness: the
/// middle of the widest thing standing on these hulls (the post, 8 in radius).
/// The fill that sagged was 21 past it.
const DEEPEST: f64 = 8.0;

/// The script of the geometry case `shell-kept-<name>`.
fn script(name: &str) -> String {
    let case = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../tests/visual/shell-kept-{name}.json"));
    let case: Value = serde_json::from_str(&std::fs::read_to_string(case).unwrap()).unwrap();
    case["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|s| s["args"]["args"]["script"].as_str())
        .expect("the case's script")
        .to_owned()
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The square of the distance from `p` to the segment `a` `b`.
fn to_segment(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let (ab, ap) = (sub(b, a), sub(p, a));
    let l = dot(ab, ab);
    let k = if l > 0.0 {
        (dot(ap, ab) / l).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let d = [0, 1, 2].map(|i| ap[i] - k * ab[i]);
    dot(d, d)
}

/// The square of the distance from `p` to a triangle: to its plane where it
/// stands over it, else to the nearest side.
fn to_triangle(p: [f64; 3], [a, b, c]: [[f64; 3]; 3]) -> f64 {
    let n = cross(sub(b, a), sub(c, a));
    let nn = dot(n, n);
    let inside = nn > 0.0
        && [(a, b), (b, c), (c, a)]
            .iter()
            .all(|(u, v)| dot(cross(sub(*v, *u), sub(p, *u)), n) >= 0.0);
    if inside {
        let h = dot(sub(p, a), n);
        return h * h / nn;
    }
    to_segment(p, a, b)
        .min(to_segment(p, b, c))
        .min(to_segment(p, c, a))
}

/// How near the inside of the part comes to its outside, and how far from it
/// it gets, from its mesh: the inside the faces Shell made, the outside every
/// other but those the hull is open at (`length` along Y).
fn walls(e: &mut Engine, doc: DocId, length: f64) -> (f64, f64) {
    let (v, att) = e
        .handle(
            "shape.tessellate",
            json!({"doc": doc, "object": "Part", "linear_deflection": 0.02, "angular_deflection": 5.7}),
        )
        .unwrap();
    let bytes = |name: &str| &att.iter().find(|a| a.0.name == name).unwrap().1;
    let at: Vec<f64> = bytes("positions")
        .chunks_exact(4)
        .map(|b| f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])))
        .collect();
    let index: Vec<usize> = bytes("indices")
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        .collect();
    let point = |i: usize| [at[3 * i], at[3 * i + 1], at[3 * i + 2]];
    let (mut inside, mut outside) = (vec![], vec![]);
    for f in v["faces"].as_array().unwrap() {
        let start = f["start"].as_u64().unwrap() as usize;
        let corners: Vec<[f64; 3]> = index[start..start + f["count"].as_u64().unwrap() as usize]
            .iter()
            .map(|i| point(*i))
            .collect();
        let open = [0.0, length]
            .iter()
            .any(|end| corners.iter().all(|p| (p[1] - end).abs() < 1e-3));
        if open {
            continue;
        }
        match f["made_by"].as_str() {
            Some("Shell") => inside.extend(corners),
            _ => outside.extend(corners.chunks_exact(3).map(|t| [t[0], t[1], t[2]])),
        }
    }
    assert!(!inside.is_empty(), "nothing hollow: {}", v["faces"]);
    let step = (inside.len() / 500).max(1);
    let off: Vec<f64> = inside
        .iter()
        .step_by(step)
        .map(|p| {
            outside
                .iter()
                .map(|t| to_triangle(*p, *t))
                .fold(f64::MAX, f64::min)
                .sqrt()
        })
        .collect();
    (
        off.iter().copied().fold(f64::MAX, f64::min),
        off.iter().copied().fold(0.0, f64::max),
    )
}

/// The hull `name`, `length` long, shelled with each of `sets` of its
/// arguments: one solid each, its walls as they should be.
fn hollow(name: &str, length: f64, sets: &[Value]) {
    let mut e = Engine::new(0);
    let made = call(
        &mut e,
        "doc.new",
        json!({"label": name, "algorithmic": true, "script": script(name)}),
    );
    let doc: DocId = serde_json::from_value(made["id"].clone()).unwrap();
    for set in sets {
        let tree = call(
            &mut e,
            "algo.set_arguments",
            json!({"doc": doc, "values": set}),
        );
        let run = &tree["algo"]["run"];
        assert_eq!(run["outcome"], "built", "{name} {set}: {run}");
        let t = set["wall"].as_f64().unwrap();
        let told = call(&mut e, "part.geometry", json!({"doc": doc}));
        let bodies = told["bodies"].as_array().expect("its bodies");
        assert_eq!(bodies.len(), 1, "{name} {set}: one body: {told}");
        assert_eq!(bodies[0]["solid"], true, "{name} {set}");
        assert_eq!(bodies[0]["valid"], true, "{name} {set}");
        let (near, far) = walls(&mut e, doc, length);
        assert!(
            near >= THIN * t - MESH,
            "{name} {set}: a wall of {near:.3} where {t} was asked"
        );
        assert!(
            far <= t + DEEPEST + MESH,
            "{name} {set}: the inside is {far:.1} from the outside, walls {t}"
        );
    }
}

/// Both ways of picking what stays solid, walls 2 thick.
fn both() -> [Value; 2] {
    ["kept", "followed"].map(|rounds| json!({"wall": 2.0, "rounds": rounds}))
}

#[test]
fn walls_run_on_under_a_fin_with_no_round() {
    hollow("fin-sharp", 200.0, &[json!({"wall": 2.0})]);
}

#[test]
fn walls_run_on_under_a_fin_in_the_middle() {
    hollow("fin-mid", 200.0, &both());
}

#[test]
fn walls_run_on_under_a_fin_over_two_faces() {
    hollow("fin-seam", 200.0, &both());
}

/// The skin is carried on past the open end before it is offset: thrown away
/// where its face count changed, the cut stopped short of the end.
#[test]
fn walls_run_on_under_a_fin_that_runs_out_through_the_end() {
    hollow("fin-through", 200.0, &both());
}

#[test]
fn walls_run_on_under_a_fin_through_the_end_over_two_faces() {
    let [kept, followed] = both();
    let thick = json!({"wall": 4.0, "rounds": "followed"});
    hollow("fin-through-seam", 200.0, &[kept, followed, thick]);
}

#[test]
fn walls_run_on_under_a_fin_with_a_wide_round() {
    hollow("fin-wide-round", 200.0, &both());
}

/// The corner of the round at the fin's foot misses the edge beside it by some
/// hundredths of a millimetre.
#[test]
fn walls_run_on_under_a_fin_and_a_wing() {
    hollow("fin-wing", 200.0, &both());
}

#[test]
fn walls_run_on_under_two_fins_close_together() {
    hollow("two-fins", 200.0, &both());
}

/// One edge goes all the way round the gap a post leaves.
#[test]
fn walls_run_on_under_a_round_post() {
    let [kept, followed] = both();
    let thick = json!({"wall": 4.0, "rounds": "followed"});
    hollow("post", 200.0, &[kept, followed, thick]);
}

#[test]
fn walls_run_on_under_a_long_keel_of_a_bent_hull() {
    hollow("keel", 210.0, &both());
}

/// A tool's preview stopped wherever it asks (`kernel.stop`, a changed pick):
/// answered stopped, the part as it was, and the build asked next makes one
/// Shell, not a second beside one half made.
#[test]
fn a_stopped_preview_leaves_nothing_and_the_next_build_makes_one_shell() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Stopped");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 12.0, 8.0);
    let shells = |e: &mut Engine| {
        let told = call(e, "part.geometry", json!({"doc": doc}));
        let rows = told["features"].as_array().expect("the timeline").clone();
        rows.iter()
            .filter(|f| f["name"].as_str().is_some_and(|n| n.starts_with("Shell")))
            .count()
    };
    let faces = json!([{"object": "Part", "element": "Face6"}]);
    let spec = tool_call(
        "feature.shell",
        json!({"faces": faces}),
        json!({"thickness": 1.0}),
        json!({"walls": "inward"}),
    );
    let ask = json!({"doc": doc, "call": spec, "scope": "feature"});
    let begin = json!({"doc": doc, "name": "Shell"});
    call(&mut e, "doc.transaction_begin", begin.clone());
    e.cancel = Cancel::new();
    e.handle("feature.create", ask.clone()).expect("it builds");
    let checks = e.cancel.checks();
    assert!(checks > 2, "{checks} checks");
    e.cancel = Cancel::new();
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    assert_eq!(shells(&mut e), 0);
    let mut stopped = 0;
    for k in (1..checks).step_by((checks as usize / 12).max(1)) {
        call(&mut e, "doc.transaction_begin", begin.clone());
        e.cancel = Cancel::new();
        e.cancel.cancel_after(k);
        if let Err(err) = e.handle("feature.create", ask.clone()) {
            assert_eq!(err.code, ErrorCode::Stopped, "at check {k}: {err:?}");
            stopped += 1;
            e.cancel = Cancel::new();
            assert_eq!(shells(&mut e), 0, "stopped at check {k} of {checks}");
            e.handle("feature.create", ask.clone())
                .expect("asked again");
        }
        e.cancel = Cancel::new();
        assert_eq!(shells(&mut e), 1, "asked again after check {k}");
        call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    }
    assert!(stopped > 2, "{stopped} of {checks} checks stopped it");
}
