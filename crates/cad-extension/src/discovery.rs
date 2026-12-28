//! Finding extensions: every `<dir>/<name>/extension.json` under the given
//! `extensions/` folders, in name order so the registry's order does not
//! depend on the file system's.

use crate::manifest::{MANIFEST, Manifest};
use std::path::PathBuf;

/// The manifests under `dirs` that load and check; the others are logged.
pub fn manifests(dirs: &[PathBuf]) -> Vec<Manifest> {
    let mut found = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut folders: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join(MANIFEST).is_file())
            .collect();
        folders.sort();
        for folder in folders {
            match Manifest::load(&folder) {
                Ok(m) => found.push(m),
                Err(e) => log::warn!("extension skipped: {e}"),
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cad-ext-discovery-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn finds_good_manifests_and_skips_bad_ones() {
        let root = scratch("mixed");
        let write = |name: &str, text: &str| {
            let d = root.join(name);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join(MANIFEST), text).unwrap();
        };
        write(
            "b-good",
            r#"{"id": "bee", "name": "Bee", "protocol": 2, "program": ["true"]}"#,
        );
        write(
            "a-good",
            r#"{"id": "ay", "name": "Ay", "protocol": 2, "program": ["true"]}"#,
        );
        write("c-bad", r#"{"id": "c", "name": "C"}"#);
        std::fs::create_dir_all(root.join("d-no-manifest")).unwrap();
        let found = manifests(&[root.clone(), root.join("missing")]);
        let ids: Vec<&str> = found.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["ay", "bee"]);
        assert_eq!(found[0].dir, root.join("a-good"));
    }
}
