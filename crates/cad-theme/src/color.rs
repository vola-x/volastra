use serde::{Deserialize, Serialize};
use std::fmt;

/// Linear-ish sRGB colour with straight alpha, components in `0.0..=1.0`.
/// (No colour management yet: values are treated as sRGB everywhere, which is
/// what every renderer in the stack expects.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    /// Parses `#rrggbb`, `rrggbb`, `#rrggbbaa`.
    pub fn from_hex(text: &str) -> Option<Self> {
        let hex = text.trim().trim_start_matches('#');
        let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
        match hex.len() {
            6 => Some(Self::new(
                byte(0)? as f32 / 255.0,
                byte(2)? as f32 / 255.0,
                byte(4)? as f32 / 255.0,
                1.0,
            )),
            8 => Some(Self::new(
                byte(0)? as f32 / 255.0,
                byte(2)? as f32 / 255.0,
                byte(4)? as f32 / 255.0,
                byte(6)? as f32 / 255.0,
            )),
            _ => None,
        }
    }

    pub fn to_hex(self) -> String {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        if (self.a - 1.0).abs() < f32::EPSILON {
            format!("#{:02x}{:02x}{:02x}", c(self.r), c(self.g), c(self.b))
        } else {
            format!(
                "#{:02x}{:02x}{:02x}{:02x}",
                c(self.r),
                c(self.g),
                c(self.b),
                c(self.a)
            )
        }
    }

    pub fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    /// Linear interpolation towards `other` by `t` in `0..=1`.
    pub fn mix(self, other: Rgba, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }

    pub fn lighten(self, t: f32) -> Self {
        self.mix(Rgba::rgb(1.0, 1.0, 1.0), t)
    }

    pub fn darken(self, t: f32) -> Self {
        self.mix(Rgba::rgb(0.0, 0.0, 0.0), t)
    }

    /// Relative luminance (Rec. 709 weights), good enough to decide whether a
    /// colour counts as light or dark.
    pub fn luminance(self) -> f32 {
        0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b
    }

    /// How well one of two opaque colours reads on the other, as WCAG counts
    /// contrast: 1 for the same colour, 21 for black on white.
    pub fn contrast(self, other: Rgba) -> f32 {
        let lin = |c: f32| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let y = |c: Rgba| 0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b);
        let (a, b) = (y(self), y(other));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    pub fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

impl fmt::Display for Rgba {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        let c = Rgba::from_hex("#1A1B26").unwrap();
        assert_eq!(c.to_hex(), "#1a1b26");
        assert_eq!(Rgba::from_hex("ff000080").unwrap().a, 128.0 / 255.0);
        assert!(Rgba::from_hex("#12345").is_none());
    }

    #[test]
    fn mix_and_luminance() {
        let black = Rgba::rgb(0.0, 0.0, 0.0);
        let white = Rgba::rgb(1.0, 1.0, 1.0);
        assert_eq!(black.mix(white, 0.5).r, 0.5);
        assert!(white.luminance() > black.luminance());
    }
}
