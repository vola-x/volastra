//! Omarchy's theme: the palette Omarchy's theme switcher puts in place,
//! read as it is into a Base24 scheme, so the app follows the theme the
//! rest of the desktop is in.
//!
//! Omarchy keeps the theme showing in one file, `colors.toml`, flat
//! `key = "value"` lines: `mode`, `accent`, `selection`, `muted`, four
//! backgrounds, four foregrounds, eight hues and six bright ones. Omarchy 4
//! puts it in `~/.local/state/omarchy/current/theme/`, its name in
//! `theme.name` beside that folder; Omarchy 3 in
//! `~/.config/omarchy/current/theme/`, a link to the theme's own folder.
//! A switch deletes the folder and moves the next theme's in, so the file
//! is missing for a moment: the caller keeps the theme it had.
//!
//! Keys a theme leaves out are filled as Omarchy's own resolver fills them
//! (`omarchy-theme-color`'s `resolve_theme_colors`): the older short names
//! (`bg`, `fg`), the terminal's `color0`..`color15`, then shades mixed from
//! the background and the hues.
//!
//! The palette is taken as it is, whatever its colours: a theme whose
//! `green` is amber has amber where Base16's green goes. Two things are not.
//! The X, Y and Z axes keep set colours: Tokyo Night's on a dark theme, Studio
//! Light's on a light one. And the two greys for text are made to read
//! (`readable_greys`): Omarchy uses `muted` and `dark_foreground` for
//! borders and hints and most of its themes keep them close to the background,
//! where the app writes with them.

use crate::color::Rgba;
use crate::scheme::{Scheme, SchemeError, Variant};
use crate::tokens::Theme;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The id the app's settings name this theme by.
pub const ID: &str = "omarchy";

/// A `colors.toml` to read instead of Omarchy's, to try the theme where
/// Omarchy is not installed.
pub const ENV: &str = "CAD_OMARCHY_THEME";

/// The least contrast (`Rgba::contrast`) the greys for secondary and for faint
/// text have with any surface they are written on: what the bundled themes'
/// have, or a little more.
const MUTED_CONTRAST: f32 = 4.0;
const FAINT_CONTRAST: f32 = 2.6;

/// Omarchy's theme as last read.
#[derive(Clone, Debug)]
pub struct Omarchy {
    /// What it was read from: the file's text, the theme's name and its
    /// light mark. A switch changes it; a read that finds the same theme
    /// does not.
    pub stamp: String,
    /// The theme's name as Omarchy shows it: `tokyo-night` is Tokyo Night.
    pub name: String,
    pub theme: Theme,
}

/// Where Omarchy keeps the theme showing, or `None` where there is no
/// Omarchy. Omarchy 4's folder wins while it exists, its file gone or not:
/// during a switch Omarchy 3's, left behind by an upgrade, would be an old
/// theme.
pub fn colors_file() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(ENV) {
        return Some(PathBuf::from(path));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let state = home.join(".local/state/omarchy/current");
    if state.is_dir() {
        return Some(state.join("theme/colors.toml"));
    }
    let config = home.join(".config/omarchy/current/theme/colors.toml");
    config.is_file().then_some(config)
}

/// Reads the theme showing. `None` where there is no Omarchy or its file
/// cannot be read now (a switch in progress); an error where it is read
/// but cannot make a theme.
pub fn read() -> Option<Result<Omarchy, SchemeError>> {
    let path = colors_file()?;
    let text = std::fs::read_to_string(&path).ok()?;
    let name = theme_name(&path);
    let light_mark = path.with_file_name("light.mode").is_file();
    let stamp = format!("{text}\n{name}\n{light_mark}");
    Some(theme_from(&text, &name, light_mark).map(|theme| Omarchy { stamp, name, theme }))
}

/// The theme's name: Omarchy 4's `theme.name` beside the theme's folder,
/// else the folder Omarchy 3's link leads to, else a file's own name (one
/// named by [`ENV`]).
fn theme_name(path: &Path) -> String {
    let dir = path.parent().unwrap_or(Path::new("."));
    let id = if path.file_name().is_some_and(|n| n == "colors.toml") {
        dir.parent()
            .and_then(|current| std::fs::read_to_string(current.join("theme.name")).ok())
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                std::fs::canonicalize(dir)
                    .ok()
                    .and_then(|d| d.file_name().map(|n| n.to_string_lossy().into_owned()))
            })
    } else {
        path.file_stem().map(|n| n.to_string_lossy().into_owned())
    };
    words(&id.unwrap_or_else(|| ID.to_owned()))
}

/// `tokyo-night` as Omarchy shows it: Tokyo Night.
fn words(id: &str) -> String {
    id.split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The `key = value` pairs of a `colors.toml`: comments and blank lines
/// skipped, a quoted value read to its closing quote.
fn pairs(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().trim_matches(['"', '\'']).to_owned();
        let value = value.trim();
        let value = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split(q).next().unwrap_or(""),
            _ => value.split('#').next().unwrap_or("").trim(),
        };
        out.insert(key, value.to_owned());
    }
    out
}

/// `scheme` with its greys for text, Base16's 03 (faint) and 04 (secondary),
/// mixed towards the text's colour until they read on every surface. One that
/// reads already stays as it is.
fn readable_greys(mut scheme: Scheme) -> Scheme {
    let ui = Theme::from_scheme(&scheme).ui;
    let surfaces = [ui.bg_window, ui.bg_base, ui.bg_surface, ui.bg_elevated];
    let least = |c: Rgba| {
        surfaces
            .iter()
            .map(|s| c.contrast(*s))
            .fold(f32::INFINITY, f32::min)
    };
    let text = scheme.palette[0x05];
    let raised = |c: Rgba, to: f32| {
        (0..=20)
            .map(|k| c.mix(text, k as f32 / 20.0))
            .find(|c| least(*c) >= to)
            .unwrap_or(text)
    };
    let (mut faint, mut muted) = (scheme.palette[0x03], scheme.palette[0x04]);
    // some themes have the fainter of the two as `dark_foreground`
    if least(faint) > least(muted) {
        std::mem::swap(&mut faint, &mut muted);
    }
    scheme.palette[0x03] = raised(faint, FAINT_CONTRAST);
    scheme.palette[0x04] = raised(muted, MUTED_CONTRAST);
    scheme
}

/// The theme a `colors.toml` makes, named `name`; `light_mark` is a
/// `light.mode` file beside it, Omarchy's older way to say light.
pub fn theme_from(text: &str, name: &str, light_mark: bool) -> Result<Theme, SchemeError> {
    let raw = pairs(text);
    let mut colour: HashMap<&str, Rgba> = HashMap::new();
    for (key, value) in &raw {
        // values that are not colours (gradients, `rgba()`) are for
        // Omarchy's own templates
        if let Some(c) = Rgba::from_hex(value).filter(|_| value.trim_start().starts_with('#')) {
            colour.insert(key.as_str(), c);
        }
    }
    let get = |c: &HashMap<&str, Rgba>, k: &str| c.get(k).copied();

    // Omarchy's resolver, in its order: the short names, the terminal's
    // sixteen, then shades mixed from what there is
    for (long, short) in [
        ("background", "bg"),
        ("dark_background", "dark_bg"),
        ("darker_background", "darker_bg"),
        ("lighter_background", "lighter_bg"),
        ("foreground", "fg"),
        ("dark_foreground", "dark_fg"),
        ("light_foreground", "light_fg"),
        ("bright_foreground", "bright_fg"),
    ] {
        if let (None, Some(c)) = (get(&colour, long), get(&colour, short)) {
            colour.insert(long, c);
        }
    }
    let alias = |c: &mut HashMap<&str, Rgba>, key: &'static str, from: &[&str]| {
        if c.contains_key(key) {
            return;
        }
        if let Some(v) = from.iter().find_map(|k| c.get(k).copied()) {
            c.insert(key, v);
        }
    };
    alias(&mut colour, "background", &["color0"]);
    alias(&mut colour, "foreground", &["color7"]);
    for (key, ansi) in [
        ("red", "color1"),
        ("green", "color2"),
        ("yellow", "color3"),
        ("blue", "color4"),
        ("magenta", "color5"),
        ("cyan", "color6"),
        ("bright_red", "color9"),
        ("bright_green", "color10"),
        ("bright_yellow", "color11"),
        ("bright_blue", "color12"),
        ("bright_magenta", "color13"),
        ("bright_cyan", "color14"),
    ] {
        alias(&mut colour, key, &[ansi]);
    }
    alias(&mut colour, "magenta", &["purple"]);
    alias(&mut colour, "bright_magenta", &["bright_purple"]);
    for key in [
        "background",
        "foreground",
        "red",
        "green",
        "yellow",
        "blue",
        "magenta",
        "cyan",
    ] {
        if !colour.contains_key(key) {
            return Err(SchemeError::MissingColor(key.to_owned()));
        }
    }
    alias(&mut colour, "light_foreground", &["foreground"]);
    alias(&mut colour, "bright_foreground", &["color15", "foreground"]);
    alias(&mut colour, "lighter_background", &["background"]);
    alias(&mut colour, "dark_foreground", &["color8", "foreground"]);
    alias(&mut colour, "muted", &["color8", "dark_foreground"]);
    alias(
        &mut colour,
        "selection",
        &["selection_background", "color8", "background"],
    );
    alias(&mut colour, "orange", &["yellow"]);
    alias(&mut colour, "accent", &["blue"]);
    let black = Rgba::rgb(0.0, 0.0, 0.0);
    let white = Rgba::rgb(1.0, 1.0, 1.0);
    let mixed = |c: &HashMap<&str, Rgba>, from: &str, to: Rgba, t: f32| c[from].mix(to, t);
    let mut derive = |key: &'static str, from: &str, to: Rgba, t: f32| {
        if !colour.contains_key(key) {
            let v = mixed(&colour, from, to, t);
            colour.insert(key, v);
        }
    };
    derive("brown", "orange", black, 0.5);
    derive("dark_background", "background", black, 0.25);
    derive("darker_background", "background", black, 0.5);
    for hue in ["red", "yellow", "green", "cyan", "blue", "magenta"] {
        let bright: &'static str = match hue {
            "red" => "bright_red",
            "yellow" => "bright_yellow",
            "green" => "bright_green",
            "cyan" => "bright_cyan",
            "blue" => "bright_blue",
            _ => "bright_magenta",
        };
        derive(bright, hue, white, 0.2);
    }

    // Omarchy's order: the `mode` key, the older `theme_type`, a
    // `light.mode` file, then the background's brightness
    let mode = raw
        .get("mode")
        .or_else(|| raw.get("theme_type"))
        .map(|m| m.trim().to_lowercase());
    let variant = match mode.as_deref() {
        Some("light") => Variant::Light,
        Some("dark") => Variant::Dark,
        _ if light_mark => Variant::Light,
        _ => {
            let bg = colour["background"];
            if bg.r + bg.g + bg.b > 1.5 {
                Variant::Light
            } else {
                Variant::Dark
            }
        }
    };

    // Base24's slots: the grey ramp, the hues in Base16's order, then the
    // darker backgrounds and the bright hues
    let palette = [
        "background",
        "lighter_background",
        "selection",
        "muted",
        "dark_foreground",
        "foreground",
        "light_foreground",
        "bright_foreground",
        "red",
        "orange",
        "yellow",
        "green",
        "cyan",
        "blue",
        "magenta",
        "brown",
        "dark_background",
        "darker_background",
        "bright_red",
        "bright_yellow",
        "bright_green",
        "bright_cyan",
        "bright_blue",
        "bright_magenta",
    ]
    .iter()
    .map(|k| colour[k].with_alpha(1.0))
    .collect();
    let scheme = Scheme {
        name: name.to_owned(),
        author: String::new(),
        variant,
        palette,
    };
    let mut theme = Theme::from_scheme(&readable_greys(scheme));

    // Omarchy's accent, which Base16 has no slot for apart from blue (Rome's
    // way, `builtin::tune`)
    let accent = colour["accent"].with_alpha(1.0);
    let ui = &mut theme.ui;
    ui.accent = accent;
    ui.accent_bg = accent.with_alpha(0.16);
    ui.text_selection = accent.with_alpha(0.4);
    ui.border_focus = accent;

    // the axes in set colours, whatever the palette's hues
    let fixed = crate::builtin::theme(match variant {
        Variant::Dark => "tokyo-night",
        Variant::Light => "studio-light",
    });
    if let Some(fixed) = fixed {
        theme.cad.axis_x = fixed.cad.axis_x;
        theme.cad.axis_y = fixed.cad.axis_y;
        theme.cad.axis_z = fixed.cad.axis_z;
    }
    Ok(theme)
}
