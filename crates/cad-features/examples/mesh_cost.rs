//! Where meshing the slice's filleted block spends its time (a
//! measurement for the speed gate, `cargo run --release --example`).
use cad_occt::{Cancel, Curve3, Kind, freecad_angular, tessellate};
use std::time::Instant;

fn main() {
    let line = |a: [f64; 2], b: [f64; 2]| Curve3 {
        kind: 0,
        start: [a[0], a[1], 0.0],
        end: [b[0], b[1], 0.0],
        ..Default::default()
    };
    let c = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];
    let curves: Vec<Curve3> = (0..4).map(|i| line(c[i], c[(i + 1) % 4])).collect();
    let (w, _) = cad_occt::sketch_wires(&curves).unwrap();
    let f = cad_occt::make_faces(&w).unwrap();
    let p = cad_occt::prism(&f.shape, [0.0, 0.0, 5.0], &Cancel::new()).unwrap();
    let t = p.shape.describe().unwrap();
    let e = (1..=12u32)
        .find(|&i| {
            let x = &t.edges[i as usize - 1];
            (x.start[0] - 20.0).abs() < 1e-9
                && x.start[1].abs() < 1e-9
                && (x.end[0] - 20.0).abs() < 1e-9
        })
        .unwrap();
    let s = cad_occt::fillet(&p.shape, &[e], &[2.0], &Cancel::new())
        .unwrap()
        .shape;
    let d = 0.01;
    let time = |label: &str, f: &dyn Fn()| {
        for _ in 0..50 {
            f();
        }
        let mut v: Vec<u128> = (0..1000)
            .map(|_| {
                let t0 = Instant::now();
                f();
                t0.elapsed().as_nanos()
            })
            .collect();
        v.sort();
        println!("{label:<28} {:>8.1} us", v[500] as f64 / 1000.0);
    };
    time("tessellate parallel", &|| {
        tessellate(&s, d, freecad_angular(d), true, &Cancel::new()).unwrap();
    });
    time("tessellate serial", &|| {
        tessellate(&s, d, freecad_angular(d), false, &Cancel::new()).unwrap();
    });
    time("deep copy", &|| {
        s.deep_copy().unwrap();
    });
    time("describe", &|| {
        s.describe().unwrap();
    });
    let _ = Kind::Face;
}
