//! A part opened and cut by six section planes, through the middle and a third
//! of its box along X, Y and Z, each projected with hidden and tangent edges as
//! a section view is, and written to a folder, so two builds' sections can be
//! compared to the byte. With `project_view`'s six views, that
//! is what shows a patch belongs in `cad-occt`'s `PROJECTS_ALIKE`; compare
//! all but `revision`, which names the OCCT that projected.
//!
//! `cargo run --release -p cad-engine --example project_sections -- part.vola out-dir`
use cad_engine::Engine;
use serde_json::{Value, json};
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a part");
    let out = args.next().expect("a folder");
    std::fs::create_dir_all(&out).expect("the folder made");
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let info = e
        .handle("doc.open", json!({ "path": path }))
        .unwrap_or_else(|err| panic!("{}", err.message))
        .0;
    let doc = info["id"].clone();
    let tree = e
        .handle("doc.tree", json!({ "doc": doc }))
        .unwrap_or_else(|err| panic!("{}", err.message))
        .0;
    let object = tree["part"]["name"].clone();
    let project = |e: &mut Engine, toward: [f64; 3], right: [f64; 3], section: Option<Value>| {
        let mut params = json!({
            "doc": doc, "object": object,
            "frame": {"toward_viewer": toward, "right": right},
            "hidden": section.is_some(), "tangent": section.is_some(),
        });
        if let Some(s) = section {
            params["section"] = s;
        }
        e.handle("drawing.project", params).map(|(v, _)| v)
    };
    // the box: Top gives X and Y, Front gives Z (its up is +Z)
    let top = project(&mut e, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], None).expect("top");
    let front = project(&mut e, [0.0, -1.0, 0.0], [1.0, 0.0, 0.0], None).expect("front");
    let b = |v: &Value, i: usize, k: usize| v["bounds"][i][k].as_f64().expect("bounds");
    let lo = [b(&top, 0, 0), b(&top, 0, 1), b(&front, 0, 1)];
    let hi = [b(&top, 1, 0), b(&top, 1, 1), b(&front, 1, 1)];
    // looking down each axis toward its minus side, the plane cutting the near side away
    let views: [(&str, usize, [f64; 3], [f64; 3]); 3] = [
        ("x", 0, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ("y", 1, [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]),
        ("z", 2, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
    ];
    for (name, axis, toward, right) in views {
        for (at, f) in [("half", 0.5), ("third", 1.0 / 3.0)] {
            let mut origin = [
                (lo[0] + hi[0]) / 2.0,
                (lo[1] + hi[1]) / 2.0,
                (lo[2] + hi[2]) / 2.0,
            ];
            origin[axis] = lo[axis] + f * (hi[axis] - lo[axis]);
            let t = Instant::now();
            let got = project(
                &mut e,
                toward,
                right,
                Some(json!({"origin": origin, "normal": toward})),
            );
            let ms = t.elapsed().as_secs_f64() * 1e3;
            match got {
                Ok(v) => {
                    println!(
                        "{name}-{at}: {ms:.1} ms, {} curves, {} regions",
                        v["curves"].as_array().map_or(0, Vec::len),
                        v["regions"].as_array().map_or(0, Vec::len)
                    );
                    std::fs::write(
                        format!("{out}/{name}-{at}.json"),
                        serde_json::to_vec(&v).unwrap(),
                    )
                    .unwrap();
                }
                Err(err) => println!("{name}-{at}: {ms:.1} ms, refused: {}", err.message),
            }
        }
    }
}
