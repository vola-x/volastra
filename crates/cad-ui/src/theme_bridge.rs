//! `cad_theme::Rgba` to GPUI colour types. GPUI CE uses the `palette`
//! crate: `gpui::Rgba` is `palette::rgb::Rgba` and every styling method takes
//! `impl IntoColor<Hsla>`, so an `Rgba` can be passed straight to `.bg()`,
//! `.text_color()` and friends.

use cad_theme::Rgba;

fn channel(v: f32) -> u32 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u32
}

pub fn to_gpui(c: Rgba) -> gpui::Rgba {
    gpui::rgba((channel(c.r) << 24) | (channel(c.g) << 16) | (channel(c.b) << 8) | channel(c.a))
}

pub fn hsla(c: Rgba) -> gpui::Hsla {
    gpui::rgb_to_hsla(to_gpui(c))
}
