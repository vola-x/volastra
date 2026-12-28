//! A release's outputs on this computer: their
//! files written once into the store beside the version's `item.vola`,
//! and read back for Save. They are made from the versions the release
//! holds, whatever the lines it follows did since ([`Client::open_released`]). Making them is the app's (the engine, the drawing's
//! export, the renderer); the queue's states are the server's.

use crate::client::{Client, blocking};
use crate::layout::{Layout, THUMBNAIL, file_name_for};
use crate::{Error, Result};
use cad_words::pdm_client::outputs as words;
use pdm_protocol::{ItemId, OutputFile, OutputKind, Release, VersionId};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The cache's folder of released versions laid out to make outputs from
/// (`<cache>/released/<release id>/`); not an id, so never taken for an
/// item.
pub const RELEASED: &str = "released";

/// Where released versions are laid out in the cache at `cache_root` (the
/// org's store's folder in it).
pub fn released_root(cache_root: &Path) -> PathBuf {
    cache_root.join(RELEASED)
}

/// An output's file name: the item's title and revision, as a person
/// would name it (`Pump Housing C.step`, `Pump Housing C.png` the large
/// picture, `Pump Housing C thumbnail.png`). Each release's are its own:
/// two releases of one version can hold different versions of what it
/// uses, so a picture of each.
pub fn output_name(kind: OutputKind, title: &str, revision: &str) -> String {
    output_name_of(kind, title, revision, None)
}

/// [`output_name`] of one configuration of the item: its
/// name after the revision (`Angle Bracket B 80 mm.step`); a
/// configuration's baked geometry is named by its id alone, the version's
/// whatever release bakes it ([`pdm_protocol::baked_name`]).
pub fn output_name_of(
    kind: OutputKind,
    title: &str,
    revision: &str,
    configuration: Option<&pdm_protocol::OutputConfiguration>,
) -> String {
    if kind == OutputKind::Geometry
        && let Some(c) = configuration
    {
        return pdm_protocol::baked_name(c.id);
    }
    let clean = clean_name(&match configuration {
        Some(c) => format!("{title} {revision} {}", c.name),
        None => format!("{title} {revision}"),
    });
    let stem = if clean.is_empty() {
        "output".to_owned()
    } else {
        clean
    };
    match kind {
        OutputKind::Thumbnail => format!("{stem} thumbnail.{}", kind.ext()),
        _ => format!("{stem}.{}", kind.ext()),
    }
}

/// `name` as a file's or a folder's name on any system: what one may not
/// hold made a dash, no dots or spaces at its ends; empty when nothing is
/// left.
pub fn clean_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    clean.trim().trim_matches('.').trim().to_owned()
}

/// Whether `name` may be an output's file, beside a version's own (the
/// protocol's one list, the server's too).
pub use pdm_protocol::output_name_ok;

impl Client {
    /// Writes `src` as an output of `version` into the store, once (the
    /// same file there already is fine: a thumbnail committed with the
    /// version is the release's too), and answers it for `outputs.set`.
    /// `unrecorded`: the server has no file for the output yet and this
    /// computer holds it, so a different file there (an attempt that
    /// stopped before `Done`) is replaced; a thumbnail never is (the
    /// version's own is recorded with it).
    pub async fn put_output(
        &self,
        item: ItemId,
        version: VersionId,
        name: &str,
        src: &Path,
        unrecorded: bool,
    ) -> Result<OutputFile> {
        if !output_name_ok(name) {
            return Err(Error::Protocol(
                words::name_cannot_be_an_outputs_name(name).to_string(),
            ));
        }
        if self.served() {
            return self.put_output_served(item, version, name, src).await;
        }
        let store = self.store().await?;
        let (n, s) = (name.to_owned(), src.to_path_buf());
        // a configuration's baked geometry is its version's, the same for
        // every release of it: never replaced either
        let replace = unrecorded && name != THUMBNAIL && !pdm_protocol::is_baked_name(name);
        let file = blocking(move || {
            if replace {
                store.put_unrecorded(item, version, &n, &s)
            } else {
                store.put_as(item, version, &n, &s)
            }
        })
        .await?;
        Ok(OutputFile {
            name: name.to_owned(),
            file,
        })
    }

    /// The store's copy of an output, if it is there (a committed
    /// version's thumbnail is, before any release asks for it).
    pub async fn output_in_store(
        &self,
        item: ItemId,
        version: VersionId,
        name: &str,
    ) -> Result<Option<PathBuf>> {
        // a served store's: fetched into this computer's cache first
        if self.served() {
            return self.fetch_named(item, version, name, None).await;
        }
        let store = self.store().await?;
        let p = store.layout().version(item, version).join(name);
        blocking(move || Ok(p.is_file().then_some(p))).await
    }

    /// Copies an output from the store to `dst` (Save in the queue),
    /// checking it is the file the server recorded.
    pub async fn save_output(
        &self,
        item: ItemId,
        version: VersionId,
        file: &OutputFile,
        dst: &Path,
    ) -> Result<()> {
        let src = self
            .output_in_store(item, version, &file.name)
            .await?
            .ok_or_else(|| {
                Error::Protocol(words::name_is_not_in_the_store(&file.name).to_string())
            })?;
        let (want, d) = (file.file.clone(), dst.to_path_buf());
        blocking(move || {
            let got = crate::files::hash(&src).map_err(Error::io(
                words::src_cannot_be_read(&src.display()).to_string(),
            ))?;
            if got != want {
                return Err(Error::BadFile {
                    item,
                    version,
                    path: src,
                });
            }
            if let Some(dir) = d.parent() {
                std::fs::create_dir_all(dir).map_err(Error::io(
                    words::dir_cannot_be_written(&dir.display()).to_string(),
                ))?;
            }
            std::fs::copy(&src, &d).map_err(Error::io(
                words::d_cannot_be_written(&d.display()).to_string(),
            ))?;
            // the store's copy is read-only; the user's is theirs to change,
            // and no one else's
            #[cfg(unix)]
            if let Ok(meta) = std::fs::metadata(&d) {
                use std::os::unix::fs::PermissionsExt as _;
                let mut perm = meta.permissions();
                perm.set_mode(perm.mode() | 0o200);
                let _ = std::fs::set_permissions(&d, perm);
            }
            Ok(())
        })
        .await
    }

    /// An output sent to a served store, which the
    /// server copies into place as `outputs.set` says it is done.
    async fn put_output_served(
        &self,
        item: ItemId,
        version: VersionId,
        name: &str,
        src: &Path,
    ) -> Result<OutputFile> {
        let s = src.to_path_buf();
        let file = blocking(move || {
            crate::files::hash(&s)
                .map_err(Error::io(words::s_cannot_be_read(&s.display()).to_string()))
        })
        .await?;
        // the store's own copy, fetched into the cache (a committed
        // thumbnail, a baked configuration): there already, nothing to send
        if src == self.cache().layout().version(item, version).join(name) {
            return Ok(OutputFile {
                name: name.to_owned(),
                file,
            });
        }
        let project = self
            .call::<pdm_protocol::methods::GetItem>(&pdm_protocol::methods::OnItem { item })
            .await?
            .summary
            .project;
        self.send_upload(
            pdm_protocol::methods::UploadAsk {
                project,
                item,
                version,
                purpose: pdm_protocol::methods::UploadPurpose::Output,
                files: vec![pdm_protocol::methods::UploadFile {
                    name: name.to_owned(),
                    file: file.clone(),
                    chunks: None,
                }],
            },
            vec![(name.to_owned(), src.to_path_buf())],
            name,
        )
        .await?;
        Ok(OutputFile {
            name: name.to_owned(),
            file,
        })
    }

    /// A released version's file as the release froze it, to make its
    /// outputs from: in a layout
    /// of its own, `<cache>/released/<release>/`, where everything it uses,
    /// pinned or following main or a branch, is the version the release
    /// holds (`Release::uses`), whatever that line did since. A helper
    /// late by a week makes exactly what was released. The files are hard
    /// links to the cache's (copies where a link cannot be made); the
    /// cache's own heads stay as they are.
    pub async fn open_released(
        &self,
        release: &Release,
        item: ItemId,
        version: VersionId,
    ) -> Result<PathBuf> {
        let _heads = self.heads.lock().await;
        let frozen: HashMap<(ItemId, ItemId), VersionId> = release
            .uses
            .iter()
            .map(|u| ((u.item, u.uses), u.version))
            .collect();
        let cache = self.cache.layout().clone();
        let scratch = Layout::new(released_root(cache.root()).join(release.id.0.to_string()));
        // each file where the one using it names it: its own version's
        // folder, or the head of the line it follows; named there as it is
        // in the cache, its engine's
        let mut place: HashMap<PathBuf, (ItemId, VersionId)> = HashMap::new();
        place.insert(scratch.version(item, version), (item, version));
        let mut todo = vec![(item, version)];
        let mut seen = HashSet::new();
        while let Some((i, v)) = todo.pop() {
            if !seen.insert((i, v)) {
                continue;
            }
            let held = self.held_or_fetch(i, v).await?;
            for r in &held.manifest.references {
                let at = frozen.get(&(i, r.item)).copied().unwrap_or(r.version);
                let named = match r.follows {
                    Some(line) => scratch.head(r.item, line),
                    None => scratch.version(r.item, r.version),
                };
                if let Some(was) = place.insert(named, (r.item, at))
                    && was != (r.item, at)
                {
                    return Err(Error::Protocol(
                        words::item_is_used_at_two_versions(&r.item).to_string(),
                    ));
                }
                todo.push((r.item, at));
            }
        }
        blocking(move || {
            for (folder, (i, v)) in place {
                let src = cache.file(i, v);
                let dst = folder.join(file_name_for(&src));
                if dst.is_file() {
                    continue;
                }
                if let Some(dir) = dst.parent() {
                    std::fs::create_dir_all(dir).map_err(Error::io(
                        words::dir_cannot_be_written(&dir.display()).to_string(),
                    ))?;
                }
                if std::fs::hard_link(&src, &dst).is_err() {
                    std::fs::copy(&src, &dst).map_err(Error::io(
                        words::dst_cannot_be_written(&dst.display()).to_string(),
                    ))?;
                }
            }
            Ok(())
        })
        .await?;
        Ok(scratch.file(item, version))
    }

    /// The released versions laid out for outputs gone (the helper done).
    pub fn forget_released(&self) {
        let _ = std::fs::remove_dir_all(released_root(self.cache.layout().root()));
    }

    /// What a version's commit kept beside its file (`features.json`), read
    /// from the store and checked against what its manifest recorded.
    pub async fn read_beside(
        &self,
        item: ItemId,
        version: VersionId,
        name: &str,
        file: &pdm_protocol::FileRef,
    ) -> Result<Vec<u8>> {
        let src = self
            .output_in_store(item, version, name)
            .await?
            .ok_or_else(|| Error::Protocol(words::name_is_not_in_the_store(name).to_string()))?;
        let want = file.clone();
        blocking(move || {
            let bytes = std::fs::read(&src).map_err(Error::io(
                words::src_cannot_be_read(&src.display()).to_string(),
            ))?;
            let got = crate::files::hash(&src).map_err(Error::io(
                words::src_cannot_be_read(&src.display()).to_string(),
            ))?;
            if got != want {
                return Err(Error::BadFile {
                    item,
                    version,
                    path: src,
                });
            }
            Ok(bytes)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_output_is_named_as_a_person_would() {
        assert_eq!(
            output_name(OutputKind::Step, "Pump Housing", "C"),
            "Pump Housing C.step"
        );
        assert_eq!(
            output_name(OutputKind::Pdf, "Cap: top/side", "1.2.0"),
            "Cap- top-side 1.2.0.pdf"
        );
        assert_eq!(
            output_name(OutputKind::Thumbnail, "Pump", "A"),
            "Pump A thumbnail.png"
        );
        assert_eq!(output_name(OutputKind::Picture, "Pump", "A"), "Pump A.png");
        // never one of the version's own files, the layout's and the
        // protocol's lists alike
        for k in [OutputKind::Thumbnail, OutputKind::Picture] {
            assert!(output_name_ok(&output_name(k, "", "")));
        }
        for own in crate::layout::FILES
            .into_iter()
            .chain([crate::layout::PICTURE, crate::layout::FEATURES])
        {
            assert!(!output_name_ok(own), "{own}");
        }
    }
}
