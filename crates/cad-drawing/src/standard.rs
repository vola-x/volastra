//! What drawing standards fix: paper sizes, preferred scales, projection
//! angles, units and the letters section and detail views take.

use cad_words::drawing::standard as words;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Standard {
    #[default]
    Iso,
    Ansi,
}

impl Standard {
    pub fn label(self) -> &'static str {
        match self {
            Standard::Iso => "ISO",
            Standard::Ansi => "ANSI",
        }
    }

    /// The projection angle the standard prefers.
    pub fn projection(self) -> Projection {
        match self {
            Standard::Iso => Projection::First,
            Standard::Ansi => Projection::Third,
        }
    }
}

/// Where a projected view goes relative to the view it projects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Projection {
    /// ISO: the view from the right is drawn on the left.
    #[default]
    First,
    /// ANSI: the view from the right is drawn on the right.
    Third,
}

impl Projection {
    pub fn label(self) -> &'static str {
        match self {
            Projection::First => "First angle",
            Projection::Third => "Third angle",
        }
    }
}

/// A drawing's units are a length unit as every document's are
/// (one list, `cad_core::units`).
pub use cad_core::units::LengthUnit;

/// A drawing scale, `num:den` (2:1 draws twice life size).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scale {
    pub num: f64,
    pub den: f64,
}

impl Default for Scale {
    fn default() -> Self {
        Scale::ONE
    }
}

impl Scale {
    pub const ONE: Scale = Scale { num: 1.0, den: 1.0 };

    /// The preferred scales (ISO 5455), smallest first: a building's too.
    pub const PRESETS: [Scale; 19] = [
        Scale {
            num: 1.0,
            den: 10000.0,
        },
        Scale {
            num: 1.0,
            den: 5000.0,
        },
        Scale {
            num: 1.0,
            den: 2000.0,
        },
        Scale {
            num: 1.0,
            den: 1000.0,
        },
        Scale {
            num: 1.0,
            den: 500.0,
        },
        Scale {
            num: 1.0,
            den: 200.0,
        },
        Scale {
            num: 1.0,
            den: 100.0,
        },
        Scale {
            num: 1.0,
            den: 50.0,
        },
        Scale {
            num: 1.0,
            den: 20.0,
        },
        Scale {
            num: 1.0,
            den: 10.0,
        },
        Scale { num: 1.0, den: 5.0 },
        Scale { num: 1.0, den: 2.0 },
        Scale { num: 1.0, den: 1.0 },
        Scale { num: 2.0, den: 1.0 },
        Scale { num: 5.0, den: 1.0 },
        Scale {
            num: 10.0,
            den: 1.0,
        },
        Scale {
            num: 20.0,
            den: 1.0,
        },
        Scale {
            num: 50.0,
            den: 1.0,
        },
        Scale {
            num: 100.0,
            den: 1.0,
        },
    ];

    pub fn new(num: f64, den: f64) -> Self {
        Scale { num, den }
    }

    /// Paper millimetres per model millimetre.
    pub fn value(&self) -> f64 {
        self.num / self.den
    }

    /// From `1:20`, `2:1`, `0.25` or `4`.
    pub fn parse(text: &str) -> Option<Scale> {
        let t = text.trim();
        if let Some((a, b)) = t.split_once(':') {
            let (n, d) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
            return (n > 0.0 && d > 0.0).then_some(Scale::new(n, d));
        }
        let v = t.parse::<f64>().ok()?;
        if v <= 0.0 {
            return None;
        }
        Some(if v >= 1.0 {
            Scale::new(v, 1.0)
        } else {
            Scale::new(1.0, 1.0 / v)
        })
    }

    /// The largest preset at which `extent` (model mm) fits in `room`
    /// (paper mm).
    pub fn fitting(extent: [f64; 2], room: [f64; 2]) -> Scale {
        let need = (room[0] / extent[0].max(1e-9)).min(room[1] / extent[1].max(1e-9));
        Scale::PRESETS
            .iter()
            .rev()
            .find(|s| s.value() <= need)
            .copied()
            .unwrap_or(Scale::PRESETS[0])
    }

    pub fn times(&self, k: f64) -> Scale {
        let v = self.value() * k;
        Scale::PRESETS
            .iter()
            .find(|s| (s.value() - v).abs() < 1e-9)
            .copied()
            .unwrap_or_else(|| {
                if v >= 1.0 {
                    Scale::new(v, 1.0)
                } else {
                    Scale::new(1.0, 1.0 / v)
                }
            })
    }
}

impl fmt::Display for Scale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = |v: f64| {
            if (v - v.round()).abs() < 1e-9 {
                format!("{}", v.round() as i64)
            } else {
                format!("{}", (v * 1000.0).round() / 1000.0)
            }
        };
        write!(f, "{}:{}", n(self.num), n(self.den))
    }
}

/// Paper sizes, stored landscape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Paper {
    A4,
    #[default]
    A3,
    A2,
    A1,
    A0,
    Letter,
    Tabloid,
    AnsiC,
    AnsiD,
    AnsiE,
    Custom,
}

impl Paper {
    pub const ALL: [Paper; 11] = [
        Paper::A4,
        Paper::A3,
        Paper::A2,
        Paper::A1,
        Paper::A0,
        Paper::Letter,
        Paper::Tabloid,
        Paper::AnsiC,
        Paper::AnsiD,
        Paper::AnsiE,
        Paper::Custom,
    ];

    /// Width and height in landscape, millimetres (`Custom`: A3's until
    /// set).
    pub fn landscape(self) -> [f64; 2] {
        match self {
            Paper::A4 => [297.0, 210.0],
            Paper::A3 | Paper::Custom => [420.0, 297.0],
            Paper::A2 => [594.0, 420.0],
            Paper::A1 => [841.0, 594.0],
            Paper::A0 => [1189.0, 841.0],
            Paper::Letter => [279.4, 215.9],
            Paper::Tabloid => [431.8, 279.4],
            Paper::AnsiC => [558.8, 431.8],
            Paper::AnsiD => [863.6, 558.8],
            Paper::AnsiE => [1117.6, 863.6],
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Paper::A4 => "A4",
            Paper::A3 => "A3",
            Paper::A2 => "A2",
            Paper::A1 => "A1",
            Paper::A0 => "A0",
            Paper::Letter => "Letter (ANSI A)",
            Paper::Tabloid => "Tabloid (ANSI B)",
            Paper::AnsiC => "ANSI C",
            Paper::AnsiD => "ANSI D",
            Paper::AnsiE => "ANSI E",
            Paper::Custom => "Custom",
        }
    }

    /// The paper's name as a list of papers shows it: its [`label`](Self::label)
    /// but Custom's, which is a word of the language showing. The label stays
    /// what commands send and a file names.
    pub fn name(self) -> &'static str {
        match self {
            Paper::Custom => words::CUSTOM.text(),
            p => p.label(),
        }
    }

    /// Short name for format ids and titles: `A3`, `ANSI B`.
    pub fn short(self) -> &'static str {
        match self {
            Paper::Letter => "ANSI A",
            Paper::Tabloid => "ANSI B",
            p => p.label(),
        }
    }

    /// [`short`](Self::short) as it is shown: Custom in the language showing.
    pub fn short_name(self) -> &'static str {
        match self {
            Paper::Custom => self.name(),
            p => p.short(),
        }
    }

    pub fn is_iso(self) -> bool {
        matches!(
            self,
            Paper::A4 | Paper::A3 | Paper::A2 | Paper::A1 | Paper::A0
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    #[default]
    Landscape,
    Portrait,
}

impl Orientation {
    /// "landscape" or "portrait": what commands send and a message chooses
    /// its word by, never shown as it is.
    pub fn id(self) -> &'static str {
        match self {
            Orientation::Landscape => "landscape",
            Orientation::Portrait => "portrait",
        }
    }

    /// Which way up it is, as words: "landscape".
    pub fn word(self) -> cad_words::Text {
        words::way(self.id())
    }

    /// The other way up.
    pub fn flipped(self) -> Orientation {
        match self {
            Orientation::Landscape => Orientation::Portrait,
            Orientation::Portrait => Orientation::Landscape,
        }
    }
}

/// The `n`th view letter (0 is `A`): I, O and Q are skipped (they read as
/// 1, 0 and O), then `AA`, `AB`, ...
pub fn letter(n: usize) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHJKLMNPRSTUVWXYZ";
    let k = LETTERS.len();
    if n < k {
        (LETTERS[n] as char).to_string()
    } else {
        let m = n - k;
        format!("{}{}", LETTERS[(m / k) % k] as char, LETTERS[m % k] as char)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_parse_and_print() {
        assert_eq!(Scale::parse("1:20"), Some(Scale::new(1.0, 20.0)));
        assert_eq!(Scale::parse("0.25"), Some(Scale::new(1.0, 4.0)));
        assert_eq!(Scale::parse("2"), Some(Scale::new(2.0, 1.0)));
        assert_eq!(Scale::parse("0:1"), None);
        assert_eq!(Scale::new(1.0, 2.0).to_string(), "1:2");
        assert_eq!(
            Scale::new(2.0, 1.0).times(2.0).to_string(),
            "5:1".replace('5', "4")
        );
        assert_eq!(
            Scale::fitting([200.0, 100.0], [150.0, 150.0]),
            Scale::new(1.0, 2.0)
        );
    }

    #[test]
    fn letters_skip_i_o_q() {
        let first: Vec<String> = (0..10).map(letter).collect();
        assert_eq!(first.join(""), "ABCDEFGHJK");
        assert!(
            !(0..23)
                .map(letter)
                .any(|l| l == "I" || l == "O" || l == "Q")
        );
        assert_eq!(letter(23), "AA");
    }
}
