//! Parser for tinted-theming scheme files (Base16 and Base24, spec 0.11) and
//! the older flat Base16 layout. The format is a handful of `key: "value"`
//! lines, so a tiny line parser avoids a YAML dependency.
//!
//! ```yaml
//! system: "base16"
//! name: "Monokai"
//! author: "Wimer Hazenberg"
//! variant: "dark"
//! palette:
//!   base00: "#272822"
//!   ...
//! ```

use crate::color::Rgba;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scheme {
    pub name: String,
    pub author: String,
    pub variant: Variant,
    /// `base00`..`base0F` (16 entries), plus `base10`..`base17` for Base24.
    pub palette: Vec<Rgba>,
}

#[derive(Debug, Error, PartialEq)]
pub enum SchemeError {
    #[error("{}", cad_words::theme::scheme::line_line_expected_key_value(.line))]
    Syntax { line: usize },
    #[error("{}", cad_words::theme::scheme::missing_colour_value(.0))]
    MissingColor(String),
    #[error("{}", cad_words::theme::scheme::bad_colour_value_for_key_value(.key, .value))]
    BadColor { key: String, value: String },
    #[error("{}", cad_words::theme::scheme::SCHEME_HAS_NO_NAME)]
    MissingName,
}

impl SchemeError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::Syntax { line } => cad_words::theme::scheme::line_line_expected_key_value(line),
            Self::MissingColor(what) => cad_words::theme::scheme::missing_colour_value(what),
            Self::BadColor { key, value } => {
                cad_words::theme::scheme::bad_colour_value_for_key_value(key, value)
            }
            Self::MissingName => cad_words::theme::scheme::SCHEME_HAS_NO_NAME.into(),
        }
    }
}

impl Scheme {
    pub fn parse(text: &str) -> Result<Self, SchemeError> {
        let mut name = None;
        let mut author = String::new();
        let mut variant = None;
        let mut colors: Vec<(String, String)> = Vec::new();

        for (idx, raw) in text.lines().enumerate() {
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once(':') else {
                return Err(SchemeError::Syntax { line: idx + 1 });
            };
            let key = key.trim();
            let value = strip_quotes(value.trim());
            match key {
                "name" | "scheme" => name = Some(value.to_owned()),
                "author" => author = value.to_owned(),
                "variant" => variant = Some(value.to_owned()),
                "system" | "slug" | "description" | "palette" => {}
                k if k.starts_with("base") => colors.push((k.to_owned(), value.to_owned())),
                _ => {}
            }
        }

        let name = name.ok_or(SchemeError::MissingName)?;
        let mut palette = Vec::with_capacity(24);
        for i in 0..24u32 {
            let key = format!("base{i:02X}");
            match colors.iter().find(|(k, _)| k.eq_ignore_ascii_case(&key)) {
                Some((_, value)) => {
                    let color = Rgba::from_hex(value).ok_or_else(|| SchemeError::BadColor {
                        key: key.clone(),
                        value: value.clone(),
                    })?;
                    palette.push(color);
                }
                None if i < 16 => return Err(SchemeError::MissingColor(key)),
                None => break,
            }
        }

        let variant = match variant.as_deref() {
            Some("light") => Variant::Light,
            Some("dark") => Variant::Dark,
            // Older files have no variant; infer from the background.
            _ => {
                if palette[0].luminance() > 0.5 {
                    Variant::Light
                } else {
                    Variant::Dark
                }
            }
        };

        Ok(Self {
            name,
            author,
            variant,
            palette,
        })
    }

    /// `base00`..`base0F` by index.
    pub fn base(&self, index: usize) -> Rgba {
        self.palette[index]
    }

    pub fn is_base24(&self) -> bool {
        self.palette.len() >= 24
    }
}

/// Cuts a `#` comment, ignoring `#` inside double quotes (colour values).
fn strip_comment(raw: &str) -> &str {
    let mut in_quotes = false;
    for (i, c) in raw.char_indices() {
        match c {
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return &raw[..i],
            _ => {}
        }
    }
    raw
}

fn strip_quotes(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINI: &str = r##"
system: "base16"
name: "Mini"
author: "someone"
variant: "dark"
palette:
  base00: "#101010" # bg
  base01: "#202020"
  base02: "#303030"
  base03: "#404040"
  base04: "#505050"
  base05: "#d0d0d0"
  base06: "#e0e0e0"
  base07: "#f0f0f0"
  base08: "#ff0000"
  base09: "#ff8800"
  base0A: "#ffff00"
  base0B: "#00ff00"
  base0C: "#00ffff"
  base0D: "#0000ff"
  base0E: "#ff00ff"
  base0F: "#884400"
"##;

    #[test]
    fn parses_modern_layout() {
        let s = Scheme::parse(MINI).unwrap();
        assert_eq!(s.name, "Mini");
        assert_eq!(s.variant, Variant::Dark);
        assert_eq!(s.palette.len(), 16);
        assert_eq!(s.base(0x0D).to_hex(), "#0000ff");
    }

    #[test]
    fn parses_legacy_flat_layout_and_infers_variant() {
        let legacy = r#"scheme: "Old"
author: "x"
base00: "ffffff"
base01: "eeeeee"
base02: "dddddd"
base03: "cccccc"
base04: "bbbbbb"
base05: "222222"
base06: "111111"
base07: "000000"
base08: "ff0000"
base09: "ff8800"
base0A: "ffff00"
base0B: "00ff00"
base0C: "00ffff"
base0D: "0000ff"
base0E: "ff00ff"
base0F: "884400"
"#;
        let s = Scheme::parse(legacy).unwrap();
        assert_eq!(s.name, "Old");
        assert_eq!(s.variant, Variant::Light);
    }

    #[test]
    fn reports_missing_colors() {
        let short = MINI.replace("  base0F: \"#884400\"\n", "");
        assert_eq!(
            Scheme::parse(&short),
            Err(SchemeError::MissingColor("base0F".into()))
        );
    }
}
