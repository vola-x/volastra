//! What upgrading a part changed: each body of the part as it was saved, held to
//! the one of the same id in the part built again (`rebuilt_copy`'s
//! `rebuilt.vola`). It says which are gone or new, and by how much each other's
//! volume, area or box moved. An upgrade may fail nothing and still change a
//! shape.
//!
//! `cargo run --release -p cad-engine --example upgrade_check -- saved.vola rebuilt.vola`
use cad_engine::published::of_file;
use std::path::Path;

/// How far a volume or an area may be apart, as a share of it, and a box (mm),
/// before it is said.
const SHARE: f64 = 1e-6;
const APART: f64 = 1e-3;

fn main() {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    let [saved, rebuilt] = paths.as_slice() else {
        panic!("the part saved and the one built again");
    };
    let read = |p: &str| match of_file(Path::new(p), None) {
        Ok(p) => p.bodies,
        Err(_) => panic!("{p} cannot be read"),
    };
    let (was, now) = (read(saved), read(rebuilt));
    let mut said = 0;
    for b in now.iter().filter(|b| !was.iter().any(|a| a.id == b.id)) {
        println!("new: {}", b.label);
        said += 1;
    }
    for a in &was {
        let Some(b) = now.iter().find(|b| b.id == a.id) else {
            println!("gone: {}", a.label);
            said += 1;
            continue;
        };
        let (Ok(x), Ok(y)) = (a.shape.shape.weigh_measured(), b.shape.shape.weigh()) else {
            println!("not weighed: {}", a.label);
            said += 1;
            continue;
        };
        let share = |p: f64, q: f64| (p - q).abs() / p.abs().max(q.abs()).max(1.0);
        let (volume, area) = (share(x.volume, y.volume), share(x.area, y.area));
        let moved = (0..3)
            .map(|k| ((x.low[k] - y.low[k]).abs()).max((x.high[k] - y.high[k]).abs()))
            .fold(0.0, f64::max);
        if volume > SHARE || area > SHARE || moved > APART {
            println!(
                "changed: {} volume {volume:.1e} area {area:.1e} box {moved:.1e} mm",
                a.label
            );
            said += 1;
        }
    }
    println!("{} bodies, {said} to look at", was.len());
}
