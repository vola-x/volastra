//! A part opened (or a STEP file imported into a new one) and projected from
//! one direction, hidden and tangent edges on, timed: what one drawing view
//! costs, without the app. `PROJECT_OUT=file.json` keeps the projection, so two
//! builds' views can be compared to the byte.
//! `PROJECT_SECTION=x=1200` cuts it there, square to the axis. Several views
//! (`front,top,front-Cleat`: the last without the component Cleat) are
//! projected one after another by one engine, as a drawing's are, each kept
//! in `PROJECT_OUT` with its name for the file's `{}`.
//!
//! `cargo run --release -p cad-engine --example project_view -- part.vola top|bottom|front|back|right|left|iso [curves]`
use cad_engine::Engine;
use serde_json::json;
use std::time::Instant;

/// Toward the viewer and to the right, of a view by its name.
fn frame(view: &str) -> ([f64; 3], [f64; 3]) {
    match view {
        "top" => ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        "bottom" => ([0.0, 0.0, -1.0], [1.0, 0.0, 0.0]),
        "front" => ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0]),
        "back" => ([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]),
        "right" => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        "left" => ([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        "iso" => ([1.0, -1.0, 1.0], [1.0, 1.0, 0.0]),
        other => panic!("no view {other}"),
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a part");
    let views = args.next().unwrap_or_else(|| "top".into());
    let curves = args.next();
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let t = Instant::now();
    let step = path.to_lowercase().ends_with(".stp") || path.to_lowercase().ends_with(".step");
    let info = if step {
        // a STEP file: a new part with it imported, as File > Open makes one
        let info = e
            .handle("doc.new", json!({"label": "P", "part": true}))
            .unwrap()
            .0;
        e.handle(
            "doc.transaction_begin",
            json!({"doc": info["id"], "name": "Import"}),
        )
        .unwrap();
        e.handle(
            "feature.create",
            json!({"doc": info["id"], "call": {"tool": "feature.import", "version": 1, "options": {"file": path}}}),
        )
        .unwrap_or_else(|err| panic!("{}", err.message));
        e.handle("doc.transaction_commit", json!({"doc": info["id"]}))
            .unwrap_or_else(|err| panic!("{}", err.message));
        info
    } else {
        e.handle("doc.open", json!({ "path": path }))
            .unwrap_or_else(|err| panic!("{}", err.message))
            .0
    };
    println!("open: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let doc = info["id"].clone();
    let tree = e
        .handle("doc.tree", json!({ "doc": doc }))
        .unwrap_or_else(|err| panic!("{}", err.message))
        .0;
    // an assembly's components together, else the part
    let object = match tree["part"]["name"].is_string() {
        true => tree["part"]["name"].clone(),
        false => tree["assembly"]["name"].clone(),
    };
    let mut params = json!({
        "doc": doc, "object": object, "hidden": true, "tangent": true,
    });
    if let Some(c) = curves.filter(|c| c != "-") {
        params["curves"] = serde_json::from_str(&c).expect("curves as JSON");
    }
    if let Some(only) = args.next() {
        params["only"] = serde_json::from_str(&only).expect("only as JSON");
    }
    // as a view that shows no hidden lines asks
    if let Ok(most) = std::env::var("PROJECT_HIDDEN_AT_MOST") {
        params["hidden_at_most"] = json!(most.parse::<usize>().expect("a number"));
    }
    let hide: Vec<String> = std::env::var("PROJECT_HIDE").map_or(vec![], |h| {
        serde_json::from_str(&h).expect("components as a JSON list")
    });
    for view in views.split(',') {
        let (from, without) = view.split_once('-').unwrap_or((view, ""));
        let (toward, right) = frame(from);
        let mut params = params.clone();
        params["frame"] = json!({"toward_viewer": toward, "right": right});
        let mut hide = hide.clone();
        hide.extend(
            without
                .split('-')
                .filter(|c| !c.is_empty())
                .map(str::to_string),
        );
        params["hide"] = json!(hide);
        // a section across the model: the axis cut and where, its near side
        // taken away
        if let Ok(cut) = std::env::var("PROJECT_SECTION") {
            let (axis, at) = cut.split_once('=').expect("x=100, y=-20 or z=5");
            let k = ["x", "y", "z"].iter().position(|a| *a == axis);
            let k = k.expect("x, y or z");
            let mut origin = [0.0; 3];
            origin[k] = at.parse::<f64>().expect("a number");
            params["section"] = json!({"origin": origin, "normal": toward});
        }
        let t = Instant::now();
        let got = e.handle("drawing.project", params);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        match got {
            Ok((v, _)) => {
                println!(
                    "{view}: {ms:.1} ms, {} curves, {} regions",
                    v["curves"].as_array().map_or(0, Vec::len),
                    v["regions"].as_array().map_or(0, Vec::len)
                );
                if let Ok(out) = std::env::var("PROJECT_OUT") {
                    std::fs::write(out.replace("{}", view), serde_json::to_vec(&v).unwrap())
                        .unwrap();
                }
            }
            Err(err) => println!("{view}: {ms:.1} ms, refused: {}", err.message),
        }
    }
}
