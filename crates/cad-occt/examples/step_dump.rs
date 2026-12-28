//! Prints what a STEP file reads into: each placed product, its names and its
//! bodies. `cargo run -p cad-occt --example step_dump -- file.step`
use cad_occt::step::{ReadOptions, read_step};
use cad_occt::{Cancel, Kind};

fn main() {
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).expect("the file");
        let t = std::time::Instant::now();
        let mut last = 0.0;
        let mut seen = 0;
        let mut progress = |f: f64| {
            seen += 1;
            last = f;
        };
        let read = read_step(
            &bytes,
            ReadOptions::default(),
            &Cancel::new(),
            Some(&mut progress),
        );
        println!(
            "== {path} ({:.1} ms, {seen} reports, last {last:.3})",
            t.elapsed().as_secs_f64() * 1e3
        );
        match read {
            Err(e) => println!("  error: {e}"),
            Ok(f) => {
                println!("  curves {} points {}", f.curves, f.points);
                for l in &f.leaves {
                    println!(
                        "  leaf product={:?} instance={:?} within={:?} faces={}",
                        l.product, l.instance, l.within, l.faces
                    );
                    for p in &l.pieces {
                        let m = p.shape.mass_properties().unwrap();
                        println!(
                            "    {:?} name={:?} faces={} vol={:.4} area={:.4} box={:?}..{:?}",
                            p.kind,
                            p.name,
                            p.shape.count(Kind::Face),
                            m.volume,
                            m.area,
                            m.low,
                            m.high
                        );
                    }
                }
            }
        }
    }
}
