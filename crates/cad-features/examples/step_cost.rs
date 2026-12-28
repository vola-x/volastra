//! Where an Import's time goes: the read, the naming of each body, the meshing. `cargo
//! run --release -p cad-features --example step_cost -- file.step`
use cad_features::ImportMake;
use cad_features::import::Read;
use cad_occt::Cancel;
use cad_occt::step::ReadOptions;
use std::time::Instant;

fn main() {
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).expect("the file");
        let t = Instant::now();
        let found = cad_features::step::read(
            &bytes,
            "f.step",
            "f",
            ImportMake::Solid,
            ReadOptions::default(),
            &Cancel::new(),
            None,
        )
        .expect("read");
        let read_ms = t.elapsed().as_secs_f64() * 1e3;
        let n = found.bodies.len();
        let r = Read::new(found);
        let t = Instant::now();
        use rayon::prelude::*;
        let named: Vec<_> = (0..n)
            .into_par_iter()
            .map(|i| r.named(7, i as u32 + 1, i).unwrap())
            .collect();
        let name_ms = t.elapsed().as_secs_f64() * 1e3;
        let t = Instant::now();
        let refs: Vec<&cad_topo::NamedShape> = named.iter().collect();
        let meshes = cad_features::mesh_bodies(&refs, 0.05, &Cancel::new());
        let mesh_ms = t.elapsed().as_secs_f64() * 1e3;
        let tris: usize = meshes
            .iter()
            .filter_map(|m| m.as_ref().ok())
            .map(|m| m.triangles())
            .sum();
        let bodies: Vec<(&str, &cad_occt::Shape, Option<[u8; 3]>)> = r
            .found
            .bodies
            .iter()
            .map(|b| (b.name.as_str(), &b.shape, None))
            .collect();
        let mut writes = vec![];
        let mut size = 0;
        for _ in 0..3 {
            let t = Instant::now();
            let bytes = cad_features::step::write_bodies("Part", &bodies, &Cancel::new(), None)
                .expect("written");
            writes.push(t.elapsed().as_secs_f64() * 1e3);
            size = bytes.len();
        }
        println!(
            "{path}: {n} bodies; read {read_ms:.1} ms, naming {name_ms:.1} ms, meshing {mesh_ms:.1} ms ({tris} triangles), writing {writes:.1?} ms ({size} bytes)"
        );
    }
}
