//! The system's panels for choosing files and folders, with hidden folders
//! shown: a part, a PDM store or a
//! cache can be under a folder whose name starts with a dot (`~/.local`,
//! a git worktree's `.worktrees`), and gpui-ce's `prompt_for_paths` and
//! `prompt_for_new_path` have no option to show those. On a Mac the panels
//! are opened here, as gpui-ce opens them but with `showsHiddenFiles` on;
//! elsewhere they are gpui's. Every panel the app opens is one of these:
//! `scripts/check-panels.sh` (`make check`) refuses gpui's anywhere else.
//!
//! A Save panel names the kind of file it saves: "Volastra
//! Part (*.volapart)" in Windows' Save as type and Linux's filter, the
//! extension added to a name typed without one; on a Mac, whose panel lists
//! no types for one kind, the extension is added and kept. gpui-ce's
//! Windows panel says "All files (*.*)" whatever is saved and its Linux one
//! says nothing, so on those two the Save panel is opened here too, as the
//! Mac's is, the kind told from the extension of the name it opens with
//! ([`save_kind`]).
//!
//! A panel macOS cannot show (its service gone) makes AppKit throw an
//! Objective-C exception; through gpui's dispatch, which cannot unwind,
//! that aborted the app on ⌘S with nothing said. Here it is caught:
//! logged, the pick ends as a cancel, and the Save panel's caller is told
//! why ([`Picked`]); an Open panel's why waits for the window to say it
//! ([`take_failure`]).

use cad_words::ui::path_pick as words;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Why an Open panel could not open, for the window to say: its many
/// callers take no answer as a cancel.
static FAILED: Mutex<Option<String>> = Mutex::new(None);

/// Why an Open panel could not open since last asked: the window's tick
/// says it (`file.panel_failed`), as a Save panel's caller does.
pub fn take_failure() -> Option<String> {
    FAILED.lock().ok().and_then(|mut f| f.take())
}

/// What the Save panel answered: the path chosen, `None` when cancelled,
/// or why it could not open.
pub type Picked = Result<Option<PathBuf>, String>;

/// Opens the panel to choose one folder, its button saying `prompt`;
/// the folder chosen, or None when cancelled.
pub fn choose_folder(
    cx: &mut gpui::App,
    prompt: &str,
) -> impl Future<Output = Option<PathBuf>> + use<> {
    let pick = choose(cx, prompt, true, false);
    async move { pick.await?.into_iter().next() }
}

/// Opens the panel to choose a file, or several where `multiple`, its
/// button saying `prompt`; the files chosen, or None when cancelled.
pub fn choose_files(
    cx: &mut gpui::App,
    prompt: &str,
    multiple: bool,
) -> impl Future<Output = Option<Vec<PathBuf>>> + use<> {
    let pick = choose(cx, prompt, false, multiple);
    async move { pick.await.filter(|paths| !paths.is_empty()) }
}

/// The kind of file a Save panel saves: its name as the panel lists it
/// and its extensions, without their dot, the first the one added to a
/// name typed without one.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveKind {
    pub name: String,
    pub extensions: &'static [&'static str],
}

impl SaveKind {
    /// As Windows lists a type: "Volastra Part (*.volapart)".
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    fn listed(&self) -> String {
        cad_words::app::with_aside(&self.patterns().join(";"), &self.name).to_string()
    }

    /// `*.volapart`, one per extension.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    fn patterns(&self) -> Vec<String> {
        self.extensions.iter().map(|e| format!("*.{e}")).collect()
    }
}

/// What a file named `name` is saved as, by its extension: a document of
/// the app's (cad-brand's names and extensions), or an export. None
/// for an extension the app does not save, whose panel lists every file.
pub fn save_kind(name: &str) -> Option<SaveKind> {
    use cad_brand::{APP, ASSEMBLY_EXT, DRAWING_EXT, ENTITY_TEMPLATE_EXT, PART_EXT, TEMPLATE_EXT};
    static PART: [&str; 1] = [PART_EXT];
    static ASSEMBLY: [&str; 1] = [ASSEMBLY_EXT];
    static DRAWING: [&str; 1] = [DRAWING_EXT];
    static SHEET: [&str; 1] = [TEMPLATE_EXT];
    static ENTITIES: [&str; 1] = [ENTITY_TEMPLATE_EXT];
    let ext = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    let own = |what: &str, extensions: &'static [&'static str]| SaveKind {
        name: format!("{APP} {what}"),
        extensions,
    };
    let other = |what: &str, extensions: &'static [&'static str]| SaveKind {
        name: what.to_owned(),
        extensions,
    };
    Some(match ext.as_str() {
        e if e == PART_EXT => own(words::PART.text(), &PART),
        e if e == ASSEMBLY_EXT => own(words::ASSEMBLY.text(), &ASSEMBLY),
        e if e == DRAWING_EXT => own(words::DRAWING.text(), &DRAWING),
        e if e == TEMPLATE_EXT => own(words::SHEET_TEMPLATE.text(), &SHEET),
        e if e == ENTITY_TEMPLATE_EXT => own(words::SKETCH_ENTITY_TEMPLATE.text(), &ENTITIES),
        "step" | "stp" => other(words::STEP.text(), &["step", "stp"]),
        "stl" => other(words::STL.text(), &["stl"]),
        "3mf" => other("3MF", &["3mf"]),
        "pdf" => other(words::PDF.text(), &["pdf"]),
        "svg" => other(words::SVG.text(), &["svg"]),
        "dxf" => other(words::DXF.text(), &["dxf"]),
        _ => return None,
    })
}

/// Opens the panel to save a file, in `directory` and named `name` to
/// begin with, listing the kind of file `name`'s extension says
/// ([`save_kind`]); the path chosen, None when cancelled, or why the panel
/// could not open.
pub fn choose_new_path(
    cx: &mut gpui::App,
    directory: &Path,
    name: Option<&str>,
) -> impl Future<Output = Picked> + use<> {
    let kind = name.and_then(save_kind);
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = futures::channel::oneshot::channel();
        let (directory, name) = (directory.to_owned(), name.map(str::to_owned));
        // opened from the executor, not inside the click that asked (as
        // gpui-ce does): AppKit may run events while it shows the panel
        cx.foreground_executor()
            .spawn(async move { mac::save(&directory, name.as_deref(), kind.as_ref(), tx) })
            .detach();
        async move { rx.await.unwrap_or(Ok(None)) }
    }
    // Windows' own panel, its type the kind's (gpui-ce's says All files),
    // on the main thread, where gpui-ce started COM
    #[cfg(target_os = "windows")]
    {
        let (tx, rx) = futures::channel::oneshot::channel();
        let (directory, name) = (directory.to_owned(), name.map(str::to_owned));
        cx.foreground_executor()
            .spawn(async move {
                let _ = tx.send(win::save(&directory, name.as_deref(), kind.as_ref()));
            })
            .detach();
        async move { rx.await.unwrap_or(Ok(None)) }
    }
    // the desktop portal's, with the kind's filter (gpui-ce's has none)
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        let (directory, name) = (directory.to_owned(), name.map(str::to_owned));
        let pick = cx
            .foreground_executor()
            .spawn(async move { linux::save(&directory, name.as_deref(), kind.as_ref()).await });
        async move { pick.await }
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "windows",
        target_os = "linux",
        target_os = "freebsd"
    )))]
    {
        let _ = kind;
        let pick = cx.prompt_for_new_path(directory, name);
        async move {
            match pick.await {
                Ok(Ok(path)) => Ok(path),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Ok(None),
            }
        }
    }
}

fn choose(
    cx: &mut gpui::App,
    prompt: &str,
    folders: bool,
    multiple: bool,
) -> impl Future<Output = Option<Vec<PathBuf>>> + use<> {
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = futures::channel::oneshot::channel();
        let prompt = prompt.to_owned();
        cx.foreground_executor()
            .spawn(async move { mac::open(&prompt, folders, multiple, tx) })
            .detach();
        async move { rx.await.ok().flatten() }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: !folders,
            directories: folders,
            multiple,
            prompt: Some(prompt.to_owned().into()),
        });
        async move { pick.await.ok()?.ok()? }
    }
}

/// The name macOS 15 and later can give a saved file, an extension too
/// many (`a.sql` saved as `a.sql.s`, `a.txtx` as `a.txtx.txt`), put
/// back as gpui-ce puts it back (zed-industries/zed#16969).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn without_extra_extension(mut path: PathBuf) -> PathBuf {
    let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
        return path;
    };
    let chunks: Vec<&str> = name.split('.').collect();
    if chunks.len() == 3 && chunks[1].starts_with(chunks[2]) {
        path.set_file_name(format!("{}.{}", chunks[0], chunks[1]));
    }
    path
}

#[cfg(target_os = "macos")]
mod mac {
    use block2::RcBlock;
    use futures::channel::oneshot;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSOpenPanel, NSSavePanel};
    use objc2_foundation::{NSArray, NSProcessInfo, NSString, NSURL};
    use std::cell::Cell;
    use std::panic::AssertUnwindSafe;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;

    /// Runs `open` (making a panel, setting it up, beginning it) with
    /// AppKit's exceptions caught: what was thrown, in words, logged.
    /// One thrown never reaches gpui's dispatch, which cannot unwind and
    /// aborts the app.
    fn caught(what: &str, open: impl FnOnce()) -> Result<(), cad_words::Text> {
        objc2::exception::catch(AssertUnwindSafe(open)).map_err(|exception| {
            let why = exception.map_or_else(
                || cad_words::ui::path_pick::AN_EXCEPTION.into(),
                |e| cad_words::Text::verbatim(e.to_string()),
            );
            log::error!("the {what} panel could not open: {why}");
            why
        })
    }

    pub(super) fn open(
        prompt: &str,
        folders: bool,
        multiple: bool,
        tx: oneshot::Sender<Option<Vec<PathBuf>>>,
    ) {
        // the foreground executor runs on the main thread; were it not,
        // the panel cannot open and the pick ends as a cancel (tx dropped)
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        // shared with the panel's answer: a panel that throws never
        // answers, and its block may never be freed
        let tx = Rc::new(Cell::new(Some(tx)));
        let answer_tx = tx.clone();
        let shown = caught(cad_words::ui::path_pick::OPEN.text(), || {
            let panel = NSOpenPanel::openPanel(mtm);
            panel.setCanChooseDirectories(folders);
            panel.setCanChooseFiles(!folders);
            panel.setAllowsMultipleSelection(multiple);
            panel.setCanCreateDirectories(true);
            panel.setResolvesAliases(false);
            panel.setShowsHiddenFiles(true);
            panel.setPrompt(Some(&NSString::from_str(prompt)));
            let answer = panel.clone();
            let done = RcBlock::new(move |response: NSModalResponse| {
                let paths = (response == NSModalResponseOK).then(|| {
                    let urls = answer.URLs();
                    (0..urls.count())
                        .map(|i| urls.objectAtIndex(i))
                        .filter(|url| url.isFileURL())
                        .filter_map(|url| url.path())
                        .map(|p| PathBuf::from(p.to_string()))
                        .collect()
                });
                if let Some(tx) = answer_tx.take() {
                    let _ = tx.send(paths);
                }
            });
            panel.beginWithCompletionHandler(&done);
        });
        if let Err(why) = shown {
            // said in the window, not only logged
            if let Ok(mut f) = super::FAILED.lock() {
                *f = Some(why.render().into_owned());
            }
            if let Some(tx) = tx.take() {
                let _ = tx.send(None);
            }
        }
    }

    pub(super) fn save(
        directory: &Path,
        name: Option<&str>,
        kind: Option<&super::SaveKind>,
        tx: oneshot::Sender<super::Picked>,
    ) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let sequoia = NSProcessInfo::processInfo()
            .operatingSystemVersion()
            .majorVersion
            >= 15;
        let tx = Rc::new(Cell::new(Some(tx)));
        let answer_tx = tx.clone();
        let shown = caught(cad_words::ui::path_pick::SAVE.text(), || {
            let panel = NSSavePanel::savePanel(mtm);
            // a folder that is not one (a bare name's parent is ""): the
            // panel's last, not a nil URL, which objc2 refuses with a
            // panic
            if directory.is_absolute() && directory.is_dir() {
                let directory = NSString::from_str(&directory.to_string_lossy());
                panel.setDirectoryURL(Some(&NSURL::fileURLWithPath_isDirectory(&directory, true)));
            }
            panel.setShowsHiddenFiles(true);
            // the kind's extension added to a name typed without one, and
            // kept: a Mac's Save panel lists no types for one kind. The
            // extensions as the panel takes them (allowedContentTypes'
            // UTTypes need a crate more for the same). Set before the
            // name: an extension macOS does not know (`volapart`, a
            // dynamic UTI) set after it is added again, the panel offering
            // `Part1.volapart.volapart`
            if let Some(kind) = kind {
                let types: Vec<objc2::rc::Retained<NSString>> = kind
                    .extensions
                    .iter()
                    .map(|e| NSString::from_str(e))
                    .collect();
                let types = NSArray::from_retained_slice(&types);
                #[allow(deprecated)]
                panel.setAllowedFileTypes(Some(&types));
            }
            if let Some(name) = name {
                panel.setNameFieldStringValue(&NSString::from_str(name));
            }
            let answer = panel.clone();
            let done = RcBlock::new(move |response: NSModalResponse| {
                let path = (response == NSModalResponseOK)
                    .then(|| answer.URL())
                    .flatten()
                    .filter(|url| url.isFileURL())
                    .and_then(|url| url.path())
                    .map(|p| PathBuf::from(p.to_string()))
                    .map(|p| {
                        if sequoia {
                            super::without_extra_extension(p)
                        } else {
                            p
                        }
                    });
                if let Some(tx) = answer_tx.take() {
                    let _ = tx.send(Ok(path));
                }
            });
            panel.beginWithCompletionHandler(&done);
        });
        if let Err(why) = shown
            && let Some(tx) = tx.take()
        {
            let _ = tx.send(Err(why.render().into_owned()));
        }
    }
}

/// The path a `file://` URI names (the portal's answer), its `%XX`
/// escapes undone; none for any other URI.
#[cfg_attr(not(any(target_os = "linux", target_os = "freebsd")), allow(dead_code))]
fn file_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // "file://host/path": the path from its first slash
    let path = &rest[rest.find('/')?..];
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = path
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt as _;
        Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
    }
    #[cfg(not(unix))]
    {
        String::from_utf8(out).ok().map(PathBuf::from)
    }
}

/// Windows' Save panel (`IFileSaveDialog`), as gpui-ce opens it but with
/// the kind's type in place of All files, and its extension added to a
/// name typed without one.
#[cfg(target_os = "windows")]
mod win {
    use std::path::{Path, PathBuf};
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FileSaveDialog, IFileSaveDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };
    use windows::core::{HSTRING, PCWSTR};

    pub(super) fn save(
        directory: &Path,
        name: Option<&str>,
        kind: Option<&super::SaveKind>,
    ) -> super::Picked {
        let shown = || -> windows::core::Result<Option<PathBuf>> {
            let dialog: IFileSaveDialog =
                unsafe { CoCreateInstance(&FileSaveDialog, None, CLSCTX_ALL)? };
            if directory.is_absolute() && directory.is_dir() {
                let folder: windows::core::Result<IShellItem> = unsafe {
                    SHCreateItemFromParsingName(&HSTRING::from(directory.as_os_str()), None)
                };
                // a folder it cannot take: the panel's last
                if let Ok(folder) = folder {
                    let _ = unsafe { dialog.SetFolder(&folder) };
                }
            }
            if let Some(name) = name {
                let _ = unsafe { dialog.SetFileName(&HSTRING::from(name)) };
            }
            // the strings the filter points at live until the panel closes
            let (listed, patterns) = match kind {
                Some(k) => (
                    HSTRING::from(k.listed()),
                    HSTRING::from(k.patterns().join(";")),
                ),
                None => (
                    HSTRING::from(cad_words::ui::path_pick::ALL_FILES.text()),
                    HSTRING::from("*.*"),
                ),
            };
            let types = [COMDLG_FILTERSPEC {
                pszName: PCWSTR(listed.as_ptr()),
                pszSpec: PCWSTR(patterns.as_ptr()),
            }];
            unsafe {
                dialog.SetFileTypes(&types)?;
                dialog.SetFileTypeIndex(1)?;
            }
            if let Some(ext) = kind.and_then(|k| k.extensions.first()) {
                let _ = unsafe { dialog.SetDefaultExtension(&HSTRING::from(*ext)) };
            }
            // over the window in front, as gpui-ce's
            let owner = unsafe { GetActiveWindow() };
            let owner = (!owner.is_invalid()).then_some(owner);
            if unsafe { dialog.Show(owner) }.is_err() {
                // cancelled
                return Ok(None);
            }
            let item = unsafe { dialog.GetResult()? };
            let path = unsafe {
                let text = item.GetDisplayName(SIGDN_FILESYSPATH)?;
                let path = text.to_string();
                CoTaskMemFree(Some(text.0 as _));
                path
            };
            Ok(path.ok().map(PathBuf::from))
        };
        shown().map_err(|e| {
            log::error!("the Save panel could not open: {e}");
            e.message()
        })
    }
}

/// The desktop portal's Save panel (`org.freedesktop.portal.FileChooser`),
/// as gpui-ce asks for it but with the kind's filter.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod linux {
    use ashpd::desktop::file_chooser::{FileFilter, SaveFileRequest};
    use std::path::Path;

    pub(super) async fn save(
        directory: &Path,
        name: Option<&str>,
        kind: Option<&super::SaveKind>,
    ) -> super::Picked {
        let mut request = SaveFileRequest::default()
            .modal(true)
            .title(cad_words::ui::path_pick::SAVE.text())
            .current_name(name);
        if directory.is_absolute() && directory.is_dir() {
            request = request
                .current_folder(directory)
                .map_err(|e| e.to_string())?;
        }
        if let Some(kind) = kind {
            let filter = kind
                .patterns()
                .iter()
                .fold(FileFilter::new(&kind.listed()), |f, p| f.glob(p));
            request = request.filter(filter.clone()).current_filter(filter);
        }
        let request = match request.send().await {
            Ok(r) => r,
            Err(ashpd::Error::PortalNotFound(_)) => {
                return Err(cad_words::ui::path_pick::THE_SAVE_PANEL_NEEDS_XDG_DESKTOP
                    .text()
                    .into());
            }
            Err(e) => return Err(e.to_string()),
        };
        match request.response() {
            Ok(files) => Ok(files
                .uris()
                .first()
                .and_then(|u| super::file_path(u.as_str()))),
            Err(ashpd::Error::Response(_)) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_name_loses_the_extension_macos_added() {
        let back = |p: &str| without_extra_extension(PathBuf::from(p));
        assert_eq!(back("/a/part.sql.s"), PathBuf::from("/a/part.sql"));
        assert_eq!(back("/a/notes.txtx.txt"), PathBuf::from("/a/notes.txtx"));
        // two extensions of its own stay
        assert_eq!(back("/a/part.vola"), PathBuf::from("/a/part.vola"));
        assert_eq!(back("/a/sheet.dxf.pdf"), PathBuf::from("/a/sheet.dxf.pdf"));
    }
}
