//! What is in FreeCAD's files, for whoever works on opening them:
//! `objects FILE` prints a file's objects and their properties, `objects FOLDER`
//! counts the kinds of object over a folder of files.

use std::collections::BTreeMap;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(std::env::args().nth(1).ok_or("a file or a folder")?);
    if path.is_dir() {
        let mut kinds: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        let (mut read, mut refused) = (0, 0);
        for entry in std::fs::read_dir(&path)? {
            let at = entry?.path();
            let file = match cad_fcstd::File::read(std::fs::read(&at)?) {
                Ok(file) => file,
                Err(e) => {
                    refused += 1;
                    println!("{}: {e}", at.display());
                    continue;
                }
            };
            read += 1;
            let mut here: BTreeMap<String, usize> = BTreeMap::new();
            for o in file.objects() {
                *here.entry(o.type_name.clone()).or_default() += 1;
            }
            for (kind, n) in here {
                let k = kinds.entry(kind).or_default();
                k.0 += n;
                k.1 += 1;
            }
        }
        println!("{read} read, {refused} refused");
        let mut rows: Vec<_> = kinds.into_iter().collect();
        rows.sort_by_key(|(_, (n, files))| std::cmp::Reverse((*files, *n)));
        for (kind, (n, files)) in rows {
            println!("{files:5} files {n:6}  {kind}");
        }
        return Ok(());
    }
    let file = cad_fcstd::File::read(std::fs::read(&path)?)?;
    println!("{:?} by {:?}", file.label, file.program);
    let only = std::env::args().nth(2);
    for o in file.objects() {
        if only.as_ref().is_some_and(|n| *n != o.name) {
            continue;
        }
        println!("{} {:?} {} ({:?})", o.name, o.label, o.type_name, o.kind);
        for (name, value) in o.properties() {
            let text = format!("{value:?}");
            println!(
                "    {name} = {}",
                text.chars().take(400).collect::<String>()
            );
        }
    }
    Ok(())
}
