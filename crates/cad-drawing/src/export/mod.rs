//! Files from the display list: SVG, PDF and DXF
//! are written from the same [`SheetDisplay`] the screen draws, so the
//! files and the screen agree. The display list carries no UI state
//! (hover, selection, guides), so neither can an export.
//!
//! Paper is black on white whatever the theme (the default), or a fixed
//! paper palette per [`Ink`]; never theme colours, which are for screens.
//! Every writer is hand-written against its format's specification: the
//! formats are small, the subsets we need smaller, and owning the bytes
//! is how Ø, ° and ± come out right.

pub mod dxf;
pub mod pdf;
pub mod svg;

pub use dxf::dxf;
pub use pdf::pdf;
pub use svg::svg;

use crate::display::{Exact, Ink, Stroke};
use crate::geom::{self, P2};

/// How text is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextMode {
    /// Real text with the font embedded (SVG, PDF) or named (DXF):
    /// selectable, searchable, editable downstream.
    #[default]
    Embedded,
    /// Glyph outlines as filled paths: looks the same everywhere, with no
    /// font needed by the reader, but is no longer text.
    Outlines,
}

/// The Export dialog's choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExportOptions {
    /// Everything black on white (the default); otherwise a fixed paper
    /// palette by ink role (see [`paper_rgb`]).
    pub monochrome: bool,
    pub text: TextMode,
    /// The stroke widths as given (ISO 128 millimetres); otherwise every
    /// line is a [`HAIRLINE`], for plotters and CAM that apply their own.
    pub line_weights: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            monochrome: true,
            text: TextMode::Embedded,
            line_weights: true,
        }
    }
}

/// The width of every line when [`ExportOptions::line_weights`] is off.
pub const HAIRLINE: f64 = 0.1;

/// How closely glyph outlines follow the font's curves when text is
/// written as outlines, millimetres: far below what a printer resolves.
pub(crate) const OUTLINE_TOL: f64 = 0.002;

/// An item's colour on paper: its style's colour if it has one, else its
/// ink's. Monochrome is black whatever the style says.
pub fn item_rgb(color: Option<[u8; 3]>, ink: Ink, monochrome: bool) -> [u8; 3] {
    match color {
        Some(c) if !monochrome => c,
        _ => paper_rgb(ink, monochrome),
    }
}

/// An ink's colour on paper. Monochrome is black for every role. The
/// colour palette is fixed, not themed, so a file looks the same whoever
/// exported it: model lines black, annotations dark blue, the sheet format
/// dark grey, sketch geometry dark green, lost references red (so a
/// dangling dimension is as obvious on paper as on screen).
pub fn paper_rgb(ink: Ink, monochrome: bool) -> [u8; 3] {
    if monochrome {
        return [0, 0, 0];
    }
    match ink {
        Ink::Visible | Ink::Hidden | Ink::Thin | Ink::Callout | Ink::ExplodeLine => [0, 0, 0],
        Ink::Format | Ink::FormatText | Ink::DraftText => [0x40, 0x40, 0x40],
        Ink::Annotation | Ink::AnnotationText | Ink::Revision => [0x12, 0x3a, 0x8c],
        Ink::Sketch => [0x1b, 0x5e, 0x20],
        Ink::Lost => [0xc6, 0x28, 0x28],
        // never written: `paper` leaves ghosts out
        Ink::Ghost => [0x90, 0x90, 0x90],
    }
}

/// What goes on paper: a sheet without what only the screen shows (an
/// assembly view's ghosts).
pub fn paper(
    sheet: &crate::display::SheetDisplay,
) -> std::borrow::Cow<'_, crate::display::SheetDisplay> {
    if sheet.items.iter().all(|i| i.ink() != Ink::Ghost) {
        return std::borrow::Cow::Borrowed(sheet);
    }
    let mut s = sheet.clone();
    s.items.retain(|i| i.ink() != Ink::Ghost);
    std::borrow::Cow::Owned(s)
}

/// The width a stroke is written at, millimetres.
pub(crate) fn stroke_width(s: &Stroke, opts: &ExportOptions) -> f64 {
    if opts.line_weights { s.width } else { HAIRLINE }
}

/// A stroke's dash pattern, when it has a usable one (two or more
/// elements, some length): anything else draws continuous, as
/// [`crate::display::dashes`] does on screen.
pub(crate) fn dash_pattern(s: &Stroke) -> Option<&[f64]> {
    let d = s.dash.as_deref()?;
    (d.len() >= 2 && d.iter().sum::<f64>() > 1e-9 && d.iter().all(|v| *v >= 0.0)).then_some(d)
}

/// A number for a text format: at most `decimals` places, trailing zeros
/// trimmed, never `-0` and never an exponent (PDF has no exponents).
pub(crate) fn num(x: f64, decimals: usize) -> String {
    let x = if x.is_finite() { x } else { 0.0 };
    let mut s = format!("{x:.decimals$}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { "0".into() } else { s }
}

/// Standard base64 with padding (RFC 4648), for the SVG font data URI
/// (the encoder a format's pictures go through too).
pub(crate) fn base64(data: &[u8]) -> String {
    crate::picture::base64_encode(data)
}

/// An exact shape as cubic Béziers: the start point, then (control,
/// control, end) per piece, each piece at most a quarter turn so the
/// error stays below 0.03 % of the radius. Sheet frame; circles start at
/// angle 0 and run with increasing angle.
pub(crate) fn exact_beziers(exact: &Exact) -> (P2, Vec<[P2; 3]>) {
    let (center, radius, start, sweep) = match *exact {
        Exact::Circle { center, radius } => (center, radius, 0.0, std::f64::consts::TAU),
        Exact::Arc {
            center,
            radius,
            start,
            sweep,
        } => (center, radius, start, sweep),
    };
    let n = ((sweep.abs() / std::f64::consts::FRAC_PI_2) - 1e-9)
        .ceil()
        .max(1.0) as usize;
    let step = sweep / n as f64;
    let k = 4.0 / 3.0 * (step / 4.0).tan() * radius;
    let mut pieces = Vec::with_capacity(n);
    for i in 0..n {
        let a0 = start + step * i as f64;
        let a1 = a0 + step;
        let p0 = geom::polar(center, radius, a0);
        let p1 = geom::polar(center, radius, a1);
        // tangents along increasing angle, scaled by k (k carries the sign
        // of the step, so a negative sweep runs the other way)
        let t0 = [-a0.sin(), a0.cos()];
        let t1 = [-a1.sin(), a1.cos()];
        pieces.push([
            geom::add(p0, geom::mul(t0, k)),
            geom::sub(p1, geom::mul(t1, k)),
            p1,
        ]);
    }
    (geom::polar(center, radius, start), pieces)
}

/// Whether a polyline closes on itself (last point back on the first).
pub(crate) fn is_closed(points: &[P2]) -> bool {
    points.len() > 2 && geom::dist(points[0], points[points.len() - 1]) < 1e-9
}

/// The sample sheet the writers' tests export: a line, a dashed line, an
/// exact circle and quarter arc, an even-odd fill with a hole, and text
/// with Ø, ± and ° both horizontal and turned to read upwards.
#[cfg(test)]
pub(crate) mod sample {
    use crate::display::{Exact, Fill, FillRule, Ink, Item, Owner, SheetDisplay, Stroke, Text};
    use crate::geom;
    use crate::model::SheetId;

    pub const ARC_CENTER: [f64; 2] = [150.0, 100.0];

    fn stroke(points: Vec<[f64; 2]>, ink: Ink, width: f64, dash: Option<Vec<f64>>) -> Item {
        Item::Stroke(Stroke {
            points,
            exact: None,
            width,
            dash,
            ink,
            owner: Owner::None,
            color: None,
        })
    }

    pub fn sheet() -> SheetDisplay {
        let mut items = vec![
            // the format's border
            Item::Stroke(Stroke {
                points: vec![
                    [10.0, 10.0],
                    [287.0, 10.0],
                    [287.0, 200.0],
                    [10.0, 200.0],
                    [10.0, 10.0],
                ],
                exact: None,
                width: 0.7,
                dash: None,
                ink: Ink::Format,
                owner: Owner::None,
                color: None,
            }),
            stroke(vec![[20.0, 30.0], [120.0, 30.0]], Ink::Visible, 0.5, None),
            stroke(
                vec![[20.0, 40.0], [120.0, 40.0]],
                Ink::Hidden,
                0.35,
                Some(vec![4.2, 1.05]),
            ),
            stroke(
                vec![[20.0, 50.0], [120.0, 50.0]],
                Ink::Thin,
                0.25,
                Some(vec![6.0, 0.75, 0.125, 0.75]),
            ),
        ];
        let circle = Exact::Circle {
            center: [80.0, 100.0],
            radius: 20.0,
        };
        items.push(Item::Stroke(Stroke {
            points: geom::arc_points([80.0, 100.0], 20.0, 0.0, std::f64::consts::TAU, 0.01),
            exact: Some(circle),
            width: 0.5,
            dash: None,
            ink: Ink::Visible,
            owner: Owner::None,
            color: None,
        }));
        // a quarter from east to south as the sheet is seen (y down:
        // increasing angle is clockwise)
        let (start, sweep) = (0.0, std::f64::consts::FRAC_PI_2);
        items.push(Item::Stroke(Stroke {
            points: geom::arc_points(ARC_CENTER, 30.0, start, sweep, 0.01),
            exact: Some(Exact::Arc {
                center: ARC_CENTER,
                radius: 30.0,
                start,
                sweep,
            }),
            width: 0.5,
            dash: None,
            ink: Ink::Visible,
            owner: Owner::None,
            color: None,
        }));
        items.push(Item::Fill(Fill {
            rings: vec![
                vec![[200.0, 60.0], [260.0, 60.0], [260.0, 120.0], [200.0, 120.0]],
                vec![[215.0, 75.0], [245.0, 75.0], [245.0, 105.0], [215.0, 105.0]],
            ],
            rule: FillRule::EvenOdd,
            ink: Ink::Lost,
            owner: Owner::None,
            color: None,
        }));
        // an arrowhead
        items.push(Item::Fill(Fill {
            rings: vec![vec![[120.0, 30.0], [114.0, 28.5], [114.0, 31.5]]],
            rule: FillRule::NonZero,
            ink: Ink::Annotation,
            owner: Owner::None,
            color: None,
        }));
        items.push(Item::Text(Text {
            text: "Ø20 ±0.1° & <R5>".into(),
            origin: [20.0, 160.0],
            dir: [1.0, 0.0],
            size: 7.0,
            ink: Ink::AnnotationText,
            owner: Owner::None,
            color: None,
        }));
        items.push(Item::Text(Text {
            text: "Ø20 ±0.1°".into(),
            origin: [180.0, 190.0],
            dir: [0.0, -1.0],
            size: 5.0,
            ink: Ink::AnnotationText,
            owner: Owner::None,
            color: None,
        }));
        items.push(Item::Text(Text {
            text: "PART 1 × 2".into(),
            origin: [200.0, 190.0],
            dir: [1.0, 0.0],
            size: 4.0,
            ink: Ink::FormatText,
            owner: Owner::None,
            color: None,
        }));
        SheetDisplay {
            sheet: SheetId(1),
            name: "Sheet 1".into(),
            size: [297.0, 210.0],
            items,
        }
    }

    /// A second, smaller sheet, for multi-sheet files.
    pub fn second() -> SheetDisplay {
        SheetDisplay {
            sheet: SheetId(2),
            name: "Sheet 2".into(),
            size: [210.0, 148.0],
            items: vec![stroke(
                vec![[10.0, 10.0], [200.0, 138.0]],
                Ink::Visible,
                0.5,
                None,
            )],
        }
    }

    /// Where the tests leave files to look at.
    pub fn out_dir() -> std::path::PathBuf {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/drawing-export");
        std::fs::create_dir_all(&dir).expect("create target/drawing-export");
        dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe]), "//4=");
    }

    #[test]
    fn numbers_are_short_and_plain() {
        assert_eq!(num(1.0, 4), "1");
        assert_eq!(num(0.35, 4), "0.35");
        assert_eq!(num(-0.00001, 4), "0");
        assert_eq!(num(1e-12, 4), "0");
        assert_eq!(num(123456789.0, 2), "123456789");
    }

    #[test]
    fn beziers_stay_on_the_circle() {
        for exact in [
            Exact::Circle {
                center: [5.0, 5.0],
                radius: 10.0,
            },
            Exact::Arc {
                center: [0.0, 0.0],
                radius: 3.0,
                start: 1.0,
                sweep: -2.5,
            },
        ] {
            let (start, pieces) = exact_beziers(&exact);
            let (c, r) = match exact {
                Exact::Circle { center, radius } | Exact::Arc { center, radius, .. } => {
                    (center, radius)
                }
            };
            let mut p0 = start;
            for [c0, c1, p1] in pieces {
                for i in 0..=10 {
                    let t = i as f64 / 10.0;
                    let u = 1.0 - t;
                    let p = [
                        u * u * u * p0[0]
                            + 3.0 * u * u * t * c0[0]
                            + 3.0 * u * t * t * c1[0]
                            + t * t * t * p1[0],
                        u * u * u * p0[1]
                            + 3.0 * u * u * t * c0[1]
                            + 3.0 * u * t * t * c1[1]
                            + t * t * t * p1[1],
                    ];
                    assert!((geom::dist(p, c) - r).abs() < r * 3e-4, "{p:?}");
                }
                p0 = p1;
            }
        }
    }
}
