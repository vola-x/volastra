//! The app's app icon: the column capital on travertine.
//! Each system finds an app's icon its own way, and the app runs as a
//! bare executable (`cargo run`, `make app`), not a packaged app:
//!
//! - **macOS** would show the generic executable's icon in the Dock and the
//!   app switcher. Setting the icon while the app runs is the only way such
//!   a binary gets its own ([`set`]). macOS draws the image as given, with
//!   no mask or margin added, so the PNG carries Apple's icon grid itself
//!   (an 824 px body centred on 1024, with the Dock's shadow).
//! - **Windows** shows the executable's first icon resource, and gpui-ce
//!   loads resource 1 for its windows: `cad-app/build.rs` embeds
//!   `resources/windows/cad.ico` as resource 1.
//! - **Linux** desktops look up the desktop file the window's app id names
//!   ([`APP_ID`]: Wayland's app_id, X11's WM_CLASS) and take its icon from
//!   the icon theme. A release's `install.sh` installs both
//!   (`scripts/release/linux.sh`), `scripts/install-linux-desktop.sh` for a
//!   build from source (`cad-app/resources/linux`, named there by the
//!   code name and installed under the app's id); without them the window has
//!   the desktop's generic icon.
//!
//! `scripts/render-brand.sh` makes every one of these images from
//! `brand/svg`.

/// The window's app id on Linux, the app's id (cad-brand): the desktop
/// file is `<app id>.desktop` and its icon `<app id>` in the hicolor theme.
pub const APP_ID: &str = cad_brand::APP_ID;

/// The icon, 1024 px, as macOS shows a running app's image.
pub const PNG: &[u8] = include_bytes!("../assets/app/cad-icon.png");

/// Gives the running app the app's icon in the Dock and the app switcher.
/// Once, at launch, on the main thread; elsewhere than a Mac it does
/// nothing, the icon coming from the executable (Windows) or the desktop
/// file (Linux).
pub fn set() {
    #[cfg(target_os = "macos")]
    mac::set(PNG);
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    pub(super) fn set(png: &[u8]) {
        // called from the app's run callback, on the main thread; were it
        // not, the Dock keeps the generic icon and nothing else changes
        let Some(mtm) = MainThreadMarker::new() else {
            log::warn!("app icon: not on the main thread; keeping the default icon");
            return;
        };
        let data = NSData::with_bytes(png);
        let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else {
            log::warn!("app icon: the bundled PNG did not decode; keeping the default icon");
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        // SAFETY: the setter takes nil or an image, and this is an image
        // that lives as long as the app retains it.
        unsafe { app.setApplicationIconImage(Some(&image)) };
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_bundled_icon_is_a_1024_px_png() {
        let png = super::PNG;
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "not a PNG");
        // IHDR is the first chunk: width and height, big-endian, at 16..24
        let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
        let height = u32::from_be_bytes(png[20..24].try_into().unwrap());
        assert_eq!((width, height), (1024, 1024));
    }

    #[test]
    fn the_windows_icon_has_every_size_the_shell_asks_for() {
        let ico: &[u8] = include_bytes!("../../cad-app/resources/windows/cad.ico");
        // ICONDIR: reserved 0, type 1 (icon), count; then 16-byte entries
        // whose first byte is the width, 0 meaning 256
        assert_eq!(&ico[..4], &[0, 0, 1, 0], "not an .ico");
        let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
        let mut sizes: Vec<u32> = (0..count)
            .map(|i| match ico[6 + 16 * i] {
                0 => 256,
                w => w as u32,
            })
            .collect();
        sizes.sort();
        assert_eq!(sizes, [16, 20, 24, 32, 40, 48, 64, 256]);
    }

    #[test]
    fn the_linux_desktop_file_names_the_app_id_and_its_icon() {
        let desktop = include_str!("../../cad-app/resources/linux/cad.desktop");
        let field = |key: &str| {
            desktop
                .lines()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
                .unwrap_or_else(|| panic!("{key} missing"))
        };
        // the installers put in the app's id, its name and the program's path
        assert_eq!(super::APP_ID, cad_brand::app_id!());
        assert_eq!(field("Icon"), "@APP_ID@");
        assert_eq!(field("StartupWMClass"), "@APP_ID@");
        assert_eq!(field("Name"), "@APP_NAME@");
        assert_eq!(field("Exec"), "@EXEC@ %u");
        // its links and its files start the app (`main`, `single_instance`):
        // the installers put in their types (file-types.sh linux-types)
        assert_eq!(field("MimeType"), "@MIME_TYPES@");
        let theme = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cad-app/resources/linux/icons/hicolor"
        );
        for size in [
            "16x16", "24x24", "32x32", "48x48", "64x64", "128x128", "256x256", "512x512",
        ] {
            let png = format!("{theme}/{size}/apps/cad.png");
            assert!(std::path::Path::new(&png).is_file(), "{png} missing");
        }
        let svg = format!("{theme}/scalable/apps/cad.svg");
        assert!(std::path::Path::new(&svg).is_file(), "{svg} missing");
    }
}
