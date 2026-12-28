//! How soon a rebuild of a whole part answers its stop: stopped at several
//! moments, each time how long until the engine answered.
//!
//! `cargo run --release -p cad-engine --example stop_times -- part.vola 1 5 9`
use cad_engine::Engine;
use serde_json::json;
use std::time::{Duration, Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a part");
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let info = e
        .handle("doc.open", json!({ "path": path }))
        .unwrap_or_else(|err| panic!("{}", err.message))
        .0;
    let doc = info["id"].clone();
    for after in args.filter_map(|a| a.parse::<f64>().ok()) {
        let cancel = cad_occt::Cancel::new();
        e.cancel = cancel.clone();
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs_f64(after));
            cancel.cancel();
            Instant::now()
        });
        let said = match e.handle("doc.recompute", json!({ "doc": doc })) {
            Ok((v, _)) => format!("ok: {}", v["ok"]),
            Err(err) => err.message,
        };
        let answered = Instant::now();
        let stopped = stopper.join().expect("the stopper");
        println!(
            "stopped at {after} s: answered {:.0} ms later ({said})",
            answered.saturating_duration_since(stopped).as_secs_f64() * 1e3
        );
    }
}
