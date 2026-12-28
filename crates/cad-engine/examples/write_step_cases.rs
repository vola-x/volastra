//! The written STEP files among `cad-baselines`' cases: some of its files read by
//! the engine and written back by it (`part.export`), to be read again. Each file's
//! time stamp is fixed, so a file changes only where the writer does.
//!
//! `cargo run --release -p cad-engine --example write_step_cases`
use cad_engine::Engine;
use serde_json::json;
use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cases = root.join("crates/cad-baselines/cases/step");
    let out = cases.join("written");
    std::fs::create_dir_all(&out).expect("the written cases' folder");
    let files = [
        ("glider", root.join("tests/fixtures/step/glider.step")),
        ("names", cases.join("names.step")),
        ("nested", cases.join("nested.step")),
        ("voids", cases.join("voids.step")),
        ("gaps", cases.join("gaps.step")),
    ];
    let mut e = Engine::new(0);
    for (name, from) in files {
        let doc = e
            .handle("doc.new", json!({"label": name, "part": true}))
            .expect("a part")
            .0["id"]
            .clone();
        e.handle(
            "feature.create",
            json!({"doc": doc, "spec": {"kind": "import", "path": from}}),
        )
        .unwrap_or_else(|err| panic!("{name}: {err:?}"));
        let path = out.join(format!("{name}.step"));
        e.handle(
            "part.export",
            json!({"doc": doc, "path": path, "format": "step", "replace": true}),
        )
        .unwrap_or_else(|err| panic!("{name}: {err:?}"));
        // the time it was written, fixed
        let text = std::fs::read_to_string(&path).expect("written");
        let fixed: String = text
            .lines()
            .map(|l| match l.find("FILE_NAME(") {
                Some(_) => {
                    let mut parts: Vec<&str> = l.splitn(3, ',').collect();
                    if parts.len() == 3 {
                        parts[1] = "'2026-01-01T00:00:00'";
                    }
                    parts.join(",")
                }
                None => l.to_owned(),
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        std::fs::write(&path, fixed).expect("written");
        println!("{}", path.display());
    }
}
