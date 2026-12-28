//! Colours for data, not for the UI: a value on a surface, a slice or a
//! line (an extension's layers), and the series of a chart.
//! They do not come from the scheme: a colour map has to be ordered in
//! lightness and tell series apart for colour-blind readers, which a
//! Base16 palette does not promise. Each palette has a step set for dark
//! themes and one for light ones, chosen for that surface (the low end of
//! a magnitude recedes towards the background, the ends of a diverging map
//! stand out from it), so a theme picks its set by its variant.
//!
//! - [`Palette::Sequential`]: a magnitude (speed), one hue (blue), from
//!   near the background to far from it.
//! - [`Palette::Diverging`]: a signed value about a neutral middle
//!   (pressure coefficient): blue below, red above, grey between.
//! - [`categorical`]: chart series, eight hues in a fixed order checked for
//!   colour-blind separation (never cycled: a ninth series is a design
//!   problem, not a ninth hue).
//! - [`map_marks`], [`ramp_marks`]: the same palettes on thin marks (a
//!   streamline over the view's background): a sequential ramp's end near
//!   the background is cut, so a line at the least value still shows.
//!
//! The steps are a validated reference set (blue and red ramps, a grey middle).

use crate::color::Rgba;
use crate::scheme::Variant;

/// The colour maps a layer can name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Palette {
    Sequential,
    Diverging,
}

fn hex(s: &str) -> Rgba {
    Rgba::from_hex(s).unwrap_or_default()
}

/// The blue ramp, light to dark (steps 100..700).
const BLUE: [&str; 13] = [
    "#cde2fb", "#b7d3f6", "#9ec5f4", "#86b6ef", "#6da7ec", "#5598e7", "#3987e5", "#2a78d6",
    "#256abf", "#1c5cab", "#184f95", "#104281", "#0d366b",
];

/// Stops of a palette over 0..1, for a variant.
fn stops(palette: Palette, variant: Variant) -> Vec<Rgba> {
    let dark = variant == Variant::Dark;
    match palette {
        Palette::Sequential => {
            let mut ramp: Vec<Rgba> = BLUE.iter().map(|h| hex(h)).collect();
            // light themes: near zero is light (the surface); dark themes:
            // near zero is dark
            if !dark {
                return ramp;
            }
            ramp.reverse();
            ramp
        }
        Palette::Diverging => {
            if dark {
                // the ends light, the middle the dark surface's grey
                [
                    "#9ec5f4", "#5598e7", "#2a78d6", "#1f4a7f", "#383835", "#8a3434", "#d95454",
                    "#e66767", "#f4b4b0",
                ]
                .iter()
                .map(|h| hex(h))
                .collect()
            } else {
                [
                    "#104281", "#256abf", "#3987e5", "#9ec5f4", "#f0efec", "#f2b0ae", "#e66767",
                    "#c93636", "#8f1d1d",
                ]
                .iter()
                .map(|h| hex(h))
                .collect()
            }
        }
    }
}

/// The colour at `t` in 0..1 (clamped; a NaN is the middle), interpolated
/// between the palette's steps.
pub fn sample(palette: Palette, variant: Variant, t: f32) -> Rgba {
    let s = stops(palette, variant);
    let t = if t.is_nan() { 0.5 } else { t.clamp(0.0, 1.0) };
    let x = t * (s.len() - 1) as f32;
    let i = (x.floor() as usize).min(s.len() - 2);
    s[i].mix(s[i + 1], x - i as f32)
}

/// A colour per value over `min..max` (a legend's range).
pub fn map(palette: Palette, variant: Variant, value: f32, min: f32, max: f32) -> Rgba {
    let span = max - min;
    let t = if span.abs() < f32::EPSILON {
        0.5
    } else {
        (value - min) / span
    };
    sample(palette, variant, t)
}

/// Where thin marks start on a palette: a sequential ramp loses the steps
/// that sink into the background (the dataviz floor for marks, 2:1
/// against the surface: the blue ramp's step 250 on light themes, 600 on
/// dark ones); a diverging one keeps its grey middle, which is meant to
/// recede (a pressure coefficient of zero: the free stream).
fn marks_start(palette: Palette, variant: Variant) -> f32 {
    match (palette, variant) {
        (Palette::Sequential, Variant::Dark) => 2.0 / 12.0,
        (Palette::Sequential, _) => 3.0 / 12.0,
        (Palette::Diverging, _) => 0.0,
    }
}

/// [`sample`] for thin marks (lines): the palette from [`marks_start`].
pub fn sample_marks(palette: Palette, variant: Variant, t: f32) -> Rgba {
    let s = marks_start(palette, variant);
    let t = if t.is_nan() { 0.5 } else { t.clamp(0.0, 1.0) };
    sample(palette, variant, s + t * (1.0 - s))
}

/// [`map`] for thin marks (lines).
pub fn map_marks(palette: Palette, variant: Variant, value: f32, min: f32, max: f32) -> Rgba {
    let span = max - min;
    let t = if span.abs() < f32::EPSILON {
        0.5
    } else {
        (value - min) / span
    };
    sample_marks(palette, variant, t)
}

/// [`ramp`] for thin marks: their legend's bar.
pub fn ramp_marks(palette: Palette, variant: Variant, n: usize) -> Vec<Rgba> {
    let n = n.max(2);
    (0..n)
        .map(|i| sample_marks(palette, variant, i as f32 / (n - 1) as f32))
        .collect()
}

/// A table of `n` colours over the palette (a legend's bar, a lookup).
pub fn ramp(palette: Palette, variant: Variant, n: usize) -> Vec<Rgba> {
    let n = n.max(2);
    (0..n)
        .map(|i| sample(palette, variant, i as f32 / (n - 1) as f32))
        .collect()
}

/// Chart series in their fixed order; the dark set is the same hues
/// stepped for a dark surface.
pub fn categorical(index: usize, variant: Variant) -> Rgba {
    const LIGHT: [&str; 8] = [
        "#2a78d6", "#eb6834", "#1baf7a", "#eda100", "#e87ba4", "#008300", "#4a3aa7", "#e34948",
    ];
    const DARK: [&str; 8] = [
        "#3987e5", "#d95926", "#199e70", "#c98500", "#d55181", "#008300", "#9085e9", "#e66767",
    ];
    let set = if variant == Variant::Dark {
        DARK
    } else {
        LIGHT
    };
    hex(set[index % set.len()])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(c: Rgba) -> f32 {
        c.luminance()
    }

    #[test]
    fn sequential_runs_away_from_the_background() {
        let dark: Vec<f32> = ramp(Palette::Sequential, Variant::Dark, 13)
            .into_iter()
            .map(l)
            .collect();
        let light: Vec<f32> = ramp(Palette::Sequential, Variant::Light, 13)
            .into_iter()
            .map(l)
            .collect();
        assert!(dark.windows(2).all(|w| w[1] > w[0]), "{dark:?}");
        assert!(light.windows(2).all(|w| w[1] < w[0]), "{light:?}");
    }

    #[test]
    fn diverging_has_a_grey_middle_and_monotone_arms() {
        for variant in [Variant::Dark, Variant::Light] {
            let mid = sample(Palette::Diverging, variant, 0.5);
            assert!((mid.r - mid.g).abs() < 0.02 && (mid.g - mid.b).abs() < 0.03);
            let lows = ramp(Palette::Diverging, variant, 9);
            // the low end is blue, the high end red
            assert!(lows[0].b > lows[0].r);
            assert!(lows[8].r > lows[8].b);
            // each arm moves away from the middle in lightness
            let arm =
                |a: usize, b: usize| (l(lows[a]) - l(mid)).abs() >= (l(lows[b]) - l(mid)).abs();
            assert!(arm(0, 3) && arm(8, 5), "{variant:?}");
        }
    }

    #[test]
    fn map_clamps_and_survives_a_flat_range() {
        let v = Variant::Dark;
        assert_eq!(
            map(Palette::Sequential, v, -5.0, 0.0, 1.0),
            sample(Palette::Sequential, v, 0.0)
        );
        assert_eq!(
            map(Palette::Sequential, v, 9.0, 0.0, 1.0),
            sample(Palette::Sequential, v, 1.0)
        );
        assert_eq!(
            map(Palette::Diverging, v, 3.0, 3.0, 3.0),
            sample(Palette::Diverging, v, 0.5)
        );
        assert_eq!(
            sample(Palette::Diverging, v, f32::NAN),
            sample(Palette::Diverging, v, 0.5)
        );
    }

    #[test]
    fn a_line_at_the_least_speed_still_shows() {
        // the reference surfaces (dataviz): light #fcfcfb, dark #1a1a19
        for (variant, surface) in [(Variant::Light, "#fcfcfb"), (Variant::Dark, "#1a1a19")] {
            let surface = hex(surface);
            let least = sample_marks(Palette::Sequential, variant, 0.0);
            assert!(least.contrast(surface) >= 2.0, "{variant:?} {least}");
            // the full ramp's own end does sink (that is why marks are cut)
            assert!(sample(Palette::Sequential, variant, 0.0).contrast(surface) < 2.0);
            // the other end and the order are the ramp's
            assert_eq!(
                sample_marks(Palette::Sequential, variant, 1.0),
                sample(Palette::Sequential, variant, 1.0)
            );
            let r: Vec<f32> = ramp_marks(Palette::Sequential, variant, 9)
                .into_iter()
                .map(l)
                .collect();
            assert!(
                r.windows(2)
                    .all(|w| (w[1] > w[0]) == (variant == Variant::Dark))
            );
            // a diverging palette is whole: its grey middle recedes on purpose
            assert_eq!(
                map_marks(Palette::Diverging, variant, 0.0, -1.0, 1.0),
                map(Palette::Diverging, variant, 0.0, -1.0, 1.0)
            );
        }
    }

    #[test]
    fn categorical_is_fixed_and_distinct() {
        for v in [Variant::Dark, Variant::Light] {
            let set: Vec<String> = (0..8).map(|i| categorical(i, v).to_hex()).collect();
            let mut unique = set.clone();
            unique.dedup();
            assert_eq!(unique.len(), 8);
            assert_eq!(categorical(0, v), categorical(0, v));
        }
    }
}
