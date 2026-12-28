//! Schemes bundled into the binary from `themes/base16/`.

use crate::color::Rgba;
use crate::scheme::{Scheme, SchemeError};
use crate::tokens::Theme;

pub const TOKYO_NIGHT: &str = include_str!("../../../themes/base16/tokyo-night-dark.yaml");
pub const ZENBURN: &str = include_str!("../../../themes/base16/zenburn.yaml");
pub const EVERFOREST: &str = include_str!("../../../themes/base16/everforest.yaml");
pub const MONOKAI: &str = include_str!("../../../themes/base16/monokai.yaml");
pub const STUDIO_LIGHT: &str = include_str!("../../../themes/base16/studio-light.yaml");
pub const CLASSIC_CAD: &str = include_str!("../../../themes/base16/classic-cad.yaml");
pub const ROME: &str = include_str!("../../../themes/base16/rome.yaml");
pub const ROME_DARK: &str = include_str!("../../../themes/base16/rome-dark.yaml");

pub const ALL: &[(&str, &str)] = &[
    ("tokyo-night", TOKYO_NIGHT),
    ("zenburn", ZENBURN),
    ("everforest", EVERFOREST),
    ("monokai", MONOKAI),
    ("studio-light", STUDIO_LIGHT),
    ("classic-cad", CLASSIC_CAD),
    ("rome", ROME),
    ("rome-dark", ROME_DARK),
];

pub const DEFAULT: &str = "tokyo-night";

/// Per-scheme corrections for slots a scheme fills against the Base16 roles.
/// Tokyo Night's file puts a foreground lavender in base08, base05 again in
/// base09 and cyan in base0A, so errors read as body text and warnings as the
/// accent; these are its own palette's red, orange and yellow.
const OVERRIDES: &[(&str, &[(usize, &str)])] = &[(
    "tokyo-night",
    &[(0x08, "#F7768E"), (0x09, "#FF9E64"), (0x0A, "#E0AF68")],
)];

/// Parses a bundled scheme and applies its overrides.
fn scheme(id: &str, text: &str) -> Result<Scheme, SchemeError> {
    let mut scheme = Scheme::parse(text)?;
    if let Some((_, fixes)) = OVERRIDES.iter().find(|(name, _)| *name == id) {
        for (index, hex) in *fixes {
            // The table above is static and its hex values are valid.
            scheme.palette[*index] = Rgba::from_hex(hex).expect("valid override colour");
        }
    }
    Ok(scheme)
}

pub fn schemes() -> Result<Vec<(String, Scheme)>, SchemeError> {
    ALL.iter()
        .map(|(id, text)| scheme(id, text).map(|s| ((*id).to_owned(), s)))
        .collect()
}

/// Show Me How's colour per bundled theme, each apart from its theme's accent, hover, errors and
/// selection. An orange where the theme has one free; Classic CAD's hover
/// is orange, so its guide is a magenta. A scheme of the
/// user's takes its base09.
pub const SHOW_ME: &[(&str, &str)] = &[
    ("tokyo-night", "#FF9E64"),
    ("zenburn", "#F0A070"),
    ("everforest", "#E69875"),
    ("monokai", "#FD971F"),
    ("studio-light", "#C45D0C"),
    ("classic-cad", "#C2188F"),
    ("rome", "#D9650B"),
    ("rome-dark", "#F5862A"),
];

/// Token-level corrections for what Base16 cannot say. Classic CAD is
/// the classic CAD look: the viewport a gradient from light steel blue
/// at the top to white, grey parts, pure blue under-defined sketch
/// geometry with selection a lighter sky blue, and drawing annotations in
/// black ink like the lines they dimension.
fn tune(id: &str, theme: &mut Theme) {
    let c = |hex: &str| Rgba::from_hex(hex).expect("valid tuned colour");
    if let Some((_, hex)) = SHOW_ME.iter().find(|(theme, _)| *theme == id) {
        let mark = c(hex);
        theme.ui.show_me = mark;
        theme.ui.show_me_bg = mark.with_alpha(0.14);
    }
    if id == "classic-cad" {
        let cad = &mut theme.cad;
        cad.viewport_bg_top = c("#b9c9db");
        cad.viewport_bg_bottom = c("#ffffff");
        cad.face = c("#c4c9d0");
        cad.sketch_under_constrained = c("#1f3fe0");
        cad.sketch_selected = c("#159be8");
        theme.drawing.annotation = c("#16191d");
    }
    if id == "rome" {
        let red = c("#9b1c26");
        let ui = &mut theme.ui;
        ui.accent = red;
        ui.accent_bg = red.with_alpha(0.14);
        ui.text_selection = red.with_alpha(0.3);
        ui.border_focus = red;
        let cad = &mut theme.cad;
        cad.face = c("#dad3c6");
        cad.section_cap = cad.face.mix(c("#a2622c"), 0.45);
    }
    // Rome by lamplight: Roman red lifted to
    // read on a dark ground, Rome's own #9b1c26 being too dark there, and
    // marble on it rather than the island's ink (5.1:1)
    if id == "rome-dark" {
        let red = c("#b8414a");
        let ui = &mut theme.ui;
        ui.accent = red;
        ui.accent_fg = c("#fbf9f4");
        ui.accent_bg = red.with_alpha(0.18);
        ui.text_selection = red.with_alpha(0.45);
        ui.border_focus = red;
    }
}

fn themed(id: &str, s: &Scheme) -> Theme {
    let mut t = Theme::from_scheme(s);
    tune(id, &mut t);
    t
}

pub fn themes() -> Result<Vec<(String, Theme)>, SchemeError> {
    Ok(schemes()?
        .into_iter()
        .map(|(id, s)| {
            let t = themed(&id, &s);
            (id, t)
        })
        .collect())
}

/// Looks a bundled theme up by id (`tokyo-night`, `zenburn`, ...).
pub fn theme(id: &str) -> Option<Theme> {
    ALL.iter()
        .find(|(name, _)| *name == id)
        .and_then(|(name, text)| scheme(name, text).ok().map(|s| themed(name, &s)))
}

/// The look the PDM's thumbnails are drawn in, whatever theme the one
/// committing uses: a part's versions alike side
/// by side, and neutral, so a picture on its clear background reads in
/// light themes and dark. Classic CAD, its faces a mid grey and its edges
/// a dark one.
pub fn thumbnail() -> Theme {
    let c = |hex: &str| Rgba::from_hex(hex).expect("valid thumbnail colour");
    // Classic CAD is bundled and maps (`all_bundled_schemes_parse_and_map`)
    let mut t = theme("classic-cad").expect("Classic CAD is bundled");
    t.cad.face = c("#9fa6b0");
    t.cad.edge = c("#2c3138");
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_bundled_schemes_parse_and_map() {
        let themes = themes().unwrap();
        assert_eq!(themes.len(), 8);
        for (id, theme) in &themes {
            assert!(!theme.name.is_empty(), "{id} has a name");
            let dark = theme.variant == crate::scheme::Variant::Dark;
            // the viewport is the variant's: dark or light
            assert_eq!(theme.cad.viewport_bg_bottom.luminance() < 0.5, dark, "{id}");
            // text legible on its ground
            assert_eq!(
                theme.ui.text.luminance() > theme.ui.bg_base.luminance(),
                dark,
                "{id}"
            );
            // edges stand out from faces, whichever way round
            assert!(
                (theme.cad.edge.luminance() - theme.cad.face.luminance()).abs() > 0.2,
                "{id}: edges on faces"
            );
        }
        assert_eq!(theme(DEFAULT).unwrap().name, "Tokyo Night Dark");
        assert!(theme("nope").is_none());
    }

    #[test]
    fn thumbnails_are_drawn_in_one_mid_grey_look() {
        let t = thumbnail();
        let face = t.cad.face.luminance();
        // apart from a white ground and from a near-black one
        assert!(face > 0.4 && face < 0.75, "{face}");
        assert!(face - t.cad.edge.luminance() > 0.3, "edges on faces");
    }

    #[test]
    fn islands_sit_on_a_darker_window() {
        for (id, t) in themes().unwrap() {
            let ui = &t.ui;
            assert!(ui.bg_window.luminance() < ui.bg_base.luminance(), "{id}");
            assert!(ui.bg_base.luminance() <= ui.bg_surface.luminance(), "{id}");
        }
    }

    #[test]
    fn rome_accent_is_roman_red_apart_from_errors_and_selection() {
        let t = theme("rome").unwrap();
        assert_eq!(t.ui.accent.to_hex(), "#9b1c26");
        // the accent reads as neither an error nor the view's selection
        assert!((t.ui.accent.g - t.ui.error.g).abs() > 0.05);
        assert_ne!(t.ui.accent, t.cad.face_selected.with_alpha(1.0));
        // gold for what a click would take and the rollback bar
        assert_eq!(t.ui.rollback_bar.to_hex(), "#c4900f");
    }

    #[test]
    fn tokyo_night_errors_are_red() {
        let t = theme("tokyo-night").unwrap();
        assert_eq!(t.ui.error.to_hex(), "#f7768e");
        assert_eq!(t.ui.warning.to_hex(), "#e0af68");
        // Error text must not read as body text.
        assert!((t.ui.error.r - t.ui.text.r).abs() > 0.2);
    }
}
