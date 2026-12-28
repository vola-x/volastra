//! Saves the showcases as files, for the engine's examples to time and to
//! compare two builds on (`part_performance`, `shape_hashes`): Velarium's, every kind of Velar, Loft and Boundary; the
//! surfaces', the surface tools on an aircraft's shell; the main one, every
//! feature.
//!
//! `CAD_ENGINE_BIN=target/release/cad-engine cargo run --release \
//!   -p cad-kernel --example save_showcases -- out-dir`
use cad_kernel::{KernelLauncher, showcase};
use std::path::PathBuf;

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target".into()));
    std::fs::create_dir_all(&dir).expect("the folder made");
    let spawned = KernelLauncher::discover()
        .unwrap_or_else(|e| panic!("{e}"))
        .spawn()
        .expect("start the engine");
    let k = spawned.client.clone();
    futures::executor::block_on(async {
        k.hello().await.expect("the engine answers");
        for name in ["Velarium", "Surfaces", "Showcase"] {
            let made = match name {
                "Velarium" => showcase::velarium::build(&k).await,
                "Surfaces" => showcase::build_surfaces(&k).await,
                _ => showcase::build(&k).await,
            };
            // (a case that does not build is told in the error; the part is
            // there all the same, without it)
            match made {
                Ok(part) => {
                    let out = dir.join(format!("{name}.vola"));
                    k.doc_save(part.id, Some(&out))
                        .await
                        .expect("save the part");
                    println!(
                        "{name}: {} objects -> {}",
                        part.objects.len(),
                        out.display()
                    );
                }
                Err(e) => println!("{name}: {e:?}"),
            }
        }
    });
}
