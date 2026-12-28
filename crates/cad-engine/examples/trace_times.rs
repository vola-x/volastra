//! The app's requests, as `CAD_ENGINE_TRACE` recorded them, replayed
//! in this process and timed one by one: where an open's time goes in the
//! engine, and how big each answer is.
//!
//! `cargo run --release -p cad-engine --example trace_times -- engine-1234.jsonl [repeat] [out-dir]`
//!
//! With `out-dir`, the last round's answers are written there, one file a
//! request (its JSON, then its attachments), so two builds can be compared.
//!
//! Each `base` line starts an engine of its own, as the app's engines are.
//! A request with attachments cannot be replayed and is passed over.
use cad_engine::Engine;
use serde_json::Value;
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a trace");
    let repeat: usize = args.next().and_then(|n| n.parse().ok()).unwrap_or(1);
    let out = args.next();
    if let Some(out) = &out {
        std::fs::create_dir_all(out).expect("the folder made");
    }
    let text = std::fs::read_to_string(&path).expect("the trace read");
    for round in 0..repeat {
        let mut engine: Option<Engine> = None;
        let mut total = 0.0;
        let mut by_method: std::collections::BTreeMap<String, (usize, f64, usize)> =
            Default::default();
        for (n, line) in text.lines().enumerate() {
            let v: Value = serde_json::from_str(line).expect("a JSON line");
            if let Some(base) = v.get("base").and_then(Value::as_u64) {
                let mut e = Engine::new(base as u32);
                e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
                engine = Some(e);
                continue;
            }
            if v.get("attachments").is_some() {
                continue;
            }
            let Some(e) = engine.as_mut() else { continue };
            let method = v["method"].as_str().unwrap_or_default().to_owned();
            if method == "kernel.shutdown" {
                continue;
            }
            let t = Instant::now();
            let answer = e.handle(&method, v["params"].clone());
            let ms = t.elapsed().as_secs_f64() * 1e3;
            total += ms;
            let size = match &answer {
                Ok((value, attachments)) => {
                    value.to_string().len()
                        + attachments.iter().map(|(_, b)| b.len()).sum::<usize>()
                }
                Err(_) => 0,
            };
            if let (Some(out), true) = (&out, round + 1 == repeat) {
                let mut bytes = vec![];
                match &answer {
                    Ok((value, attachments)) => {
                        bytes.extend(value.to_string().into_bytes());
                        for (_, b) in attachments {
                            bytes.extend_from_slice(b);
                        }
                    }
                    Err(err) => bytes.extend(err.message.as_bytes()),
                }
                std::fs::write(format!("{out}/{n:04}-{method}"), bytes).expect("written");
            }
            let entry = by_method.entry(method.clone()).or_default();
            entry.0 += 1;
            entry.1 += ms;
            entry.2 += size;
            if round + 1 == repeat && ms >= 5.0 {
                let what = v["params"]["object"]
                    .as_str()
                    .or(v["params"]["component"].as_str())
                    .or(v["params"]["path"].as_str())
                    .unwrap_or("");
                let what = what.rsplit('/').next().unwrap_or(what);
                println!(
                    "{ms:9.1} ms  {method:28} {:>10} B  {}{}",
                    size,
                    what.chars().take(24).collect::<String>(),
                    match &answer {
                        Err(err) => format!("  refused: {}", err.message),
                        Ok(_) => String::new(),
                    }
                );
            }
        }
        println!("round {}: {total:.1} ms in all", round + 1);
        if round + 1 == repeat {
            for (m, (n, ms, size)) in &by_method {
                println!("  {m:28} x{n:<4} {ms:9.1} ms  {:>12} B", size);
            }
        }
    }
}
