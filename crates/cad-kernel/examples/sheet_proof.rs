//! Builds the sheet metal proof part on the app's engine and writes
//! what a shop needs into a folder: the part to open and its flat as a DXF to cut.
//! `make sheet-proof`, or
//! `cargo run -p cad-kernel --example sheet_proof -- <folder>` (the engine built: make engine).

use cad_kernel::{KernelLauncher, showcase};
use cad_protocol::methods::part;
use std::path::PathBuf;

fn main() {
    let folder = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("usage: sheet_proof <folder>"),
    );
    std::fs::create_dir_all(&folder).expect("make the folder");
    let spawned = KernelLauncher::discover()
        .expect("find the engine (make engine)")
        .spawn()
        .expect("start the engine");
    let k = spawned.client.clone();
    futures::executor::block_on(async {
        let tree = showcase::sheet::build(&k)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let file = folder.join(format!(
            "{}.{}",
            showcase::sheet::LABEL,
            cad_brand::PART_EXT
        ));
        k.doc_save(tree.id, Some(&file))
            .await
            .expect("save the part");
        let dxf = folder.join(format!("{} flat.dxf", showcase::sheet::LABEL));
        k.part_export(part::ExportParams {
            doc: tree.id,
            path: dxf.clone(),
            format: part::ExportFormat::FlatDxf,
            bodies: vec![],
            tolerance: None,
            per_body: false,
            looks: vec![],
            replace: true,
        })
        .await
        .expect("write the flat");
        println!("{}\n{}", file.display(), dxf.display());
    });
}
