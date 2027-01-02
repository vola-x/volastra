//! What the app asks for: whether there is a release to offer ([`look`]) and
//! that release ready to install ([`ready`]), each on a thread of its own, and,
//! as the app starts, the one made ready earlier ([`waiting`]).

use crate::fetch::{Http, Stop};
use crate::install::Plan;
use crate::memory::Memory;
use crate::news::News;
use crate::{Offer, Result, Source, Version, Why, choose, install, stage, system};
use std::path::{Path, PathBuf};

/// Reads the list at `source` and chooses. `root` is the app's data folder,
/// `api` the Imbrex API this app speaks and `server` its server's, when it
/// has one and that is known. None: this is the newest.
pub fn look(source: &Source, root: &Path, api: u32, server: Option<u32>) -> Result<Option<Offer>> {
    let this = this()?;
    let seen = Memory::read(root).serial;
    let list = run(async { Http::default().list(source, seen).await })?;
    Memory::change(root, |m| {
        m.serial = m.serial.max(list.serial);
        if m.news.as_ref().is_none_or(|n| n.to != this) {
            m.news = News::of(&list, &this);
        }
    });
    Ok(choose(&list, &this, api, system(), server))
}

/// Downloads the offer, unpacks it and checks it: the plan that puts it in
/// the place of the app at `installed` once this process ends. What is there
/// already is used, checked again, so it is asked for a second time just
/// before the app quits, which may be days after the download.
pub fn ready(
    offer: &Offer,
    root: &Path,
    installed: &Path,
    stop: &Stop,
    moved: impl FnMut(u64),
) -> Result<Plan> {
    let from = this()?;
    let to = offer.release.version.clone();
    let dir = stage::folder(root, &to);
    std::fs::create_dir_all(&dir).map_err(Why::io(dir.display()))?;
    let archive: PathBuf = dir.join(stage::download_name());
    run(async {
        let http = Http::default();
        http.download(&offer.file, &archive, stop, moved).await
    })?;
    // Windows' is the installer itself
    #[cfg(windows)]
    let staged = archive;
    #[cfg(not(windows))]
    let staged = {
        let there = dir.join(stage::app_name());
        match stage::sound(&there, installed, &to) {
            true => there,
            false => stage::unpack(&archive)?,
        }
    };
    #[cfg(target_os = "macos")]
    stage::check_bundle(&staged, installed, &to)?;
    // an earlier version's, downloaded and never installed
    stage::tidy(root, |v| *v == to);
    // here and not as the app quits: it is hundreds of megabytes
    #[cfg(windows)]
    keep(root, installed)?;
    Memory::change(root, |m| m.ready = Some(offer.clone()));
    Ok(Plan {
        ends: std::process::id(),
        installed: installed.to_owned(),
        staged,
        from,
        to,
        open: Vec::new(),
    })
}

/// The release made ready earlier, to be installed as the app starts and
/// before it opens: for someone who has chosen that. None where there is
/// none, where it is to be asked about first (it stops sync) or has been tried
/// once already. Nothing is downloaded, and it takes a second or two.
pub fn waiting(root: &Path, installed: &Path) -> Option<Plan> {
    let memory = Memory::read(root);
    let offer = memory.ready?;
    let (from, to) = (Version::this()?, offer.release.version);
    let once = |v: &Option<Version>| v.as_ref() == Some(&to);
    if to <= from
        || offer.stops_sync
        || once(&memory.put_back)
        || once(&memory.tried)
        || install::under_way(root)
    {
        return None;
    }
    let dir = stage::folder(root, &to);
    #[cfg(windows)]
    let staged = {
        let installer = dir.join(stage::download_name());
        let same = run(crate::fetch::still(&installer, &offer.file));
        if !same.unwrap_or(false) || keep(root, installed).is_err() {
            return None;
        }
        installer
    };
    #[cfg(not(windows))]
    let staged = {
        let app = dir.join(stage::app_name());
        if !stage::sound(&app, installed, &to) {
            return None;
        }
        app
    };
    Some(Plan {
        ends: std::process::id(),
        installed: installed.to_owned(),
        staged,
        from,
        to,
        open: Vec::new(),
    })
}

#[cfg(windows)]
fn keep(root: &Path, installed: &Path) -> Result<()> {
    use crate::install::kept;
    kept::keep(installed, &kept::folder(&stage::updates(root)))
        .map_err(Why::io(installed.display()))
}

fn this() -> Result<Version> {
    Version::this().ok_or_else(|| Why::BadList("this build has no version to compare".into()))
}

/// Runs `work` to its end on this thread.
fn run<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(Why::io("the download's runtime"))?
        .block_on(work)
}
