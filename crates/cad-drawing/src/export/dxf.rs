//! DXF: every sheet side by side in model space at paper scale (1 unit =
//! 1 paper mm), y up, on layers by line role, with real lines, arcs,
//! circles and text.
//!
//! **Version: AutoCAD R12 (AC1009).** It is the DXF every CAD, CAM and
//! laser package still reads, and it needs no handles, classes or object
//! dictionaries, so a hand-written file stays small and valid. What R13+
//! would add is not worth that: LWPOLYLINE is only a compact POLYLINE,
//! HATCH is replaced by triangulated SOLIDs (filled the same on screen
//! and plot), and lineweights (group 370, R2000+) are what the layers are
//! for: each line role has its own layer (VISIBLE, THIN, ...), which is
//! how CAD users assign pen weights anyway, so ISO 128 weights are one
//! plot-style setting away. [`super::ExportOptions::line_weights`] has
//! nothing to change here.
//!
//! Dashes are kept as linetypes (CONTINUOUS, DASHED, DOT, CENTER,
//! PHANTOM) chosen by each stroke's pattern, with the lengths the sheet
//! uses most for each, so DXF dashes look like the screen's.

use super::{ExportOptions, TextMode, paper_rgb};
use crate::display::{Exact, FillRule, Ink, Item, SheetDisplay, Stroke, Text};
use crate::geom::P2;
use crate::style::LineType;
use crate::text::font;
use lyon_tessellation::math::{Point, point};
use lyon_tessellation::path::Path;
use lyon_tessellation::{BuffersBuilder, FillOptions, FillTessellator, FillVertex, VertexBuffers};
use std::collections::HashMap;
use std::f64::consts::TAU;
use std::fmt::Write as _;

/// Space between sheets laid side by side, millimetres.
pub const SHEET_GAP: f64 = 40.0;

/// The text style TEXT entities use, naming the drawing font's file so a
/// reader that has IBM Plex Sans shows the same text.
const TEXT_STYLE: &str = "PLEX";
const TEXT_FONT_FILE: &str = "IBMPlexSans-Regular.ttf";

/// Flattening of glyph outlines when text is written as outlines, mm.
const OUTLINE_TOL: f64 = 0.01;

/// Decimals of coordinates: a micrometre.
const D: usize = 6;

/// The layer an ink draws on.
pub fn layer(ink: Ink) -> &'static str {
    match ink {
        Ink::Visible => "VISIBLE",
        Ink::Hidden => "HIDDEN",
        Ink::Thin => "THIN",
        Ink::Callout => "CALLOUT",
        Ink::Format => "FORMAT",
        Ink::FormatText | Ink::DraftText => "FORMAT_TEXT",
        Ink::Revision => "REVISION",
        Ink::Annotation => "DIMENSIONS",
        Ink::AnnotationText => "DIM_TEXT",
        Ink::ExplodeLine => "EXPLODE",
        Ink::Sketch => "SKETCH",
        Ink::Lost => "LOST",
        Ink::Ghost => "GHOST",
    }
}

const INKS: [Ink; 12] = [
    Ink::Visible,
    Ink::Hidden,
    Ink::Thin,
    Ink::Callout,
    Ink::Format,
    Ink::FormatText,
    Ink::Annotation,
    Ink::AnnotationText,
    Ink::Revision,
    Ink::ExplodeLine,
    Ink::Sketch,
    Ink::Lost,
];

/// DXF linetypes, by the number of elements in a dash pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Linetype {
    Continuous,
    /// Two elements, dash longer than gap.
    Dashed,
    /// Two elements, dash shorter than gap.
    Dot,
    /// Four: long dash, gap, short dash, gap.
    Center,
    /// Six: long dash and two short ones.
    Phantom,
}

impl Linetype {
    const ALL: [Linetype; 5] = [
        Linetype::Continuous,
        Linetype::Dashed,
        Linetype::Dot,
        Linetype::Center,
        Linetype::Phantom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Linetype::Continuous => "CONTINUOUS",
            Linetype::Dashed => "DASHED",
            Linetype::Dot => "DOT",
            Linetype::Center => "CENTER",
            Linetype::Phantom => "PHANTOM",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Linetype::Continuous => "Solid line",
            Linetype::Dashed => "Dashed __ __ __",
            Linetype::Dot => "Dotted . . . .",
            Linetype::Center => "Chain ____ _ ____ _",
            Linetype::Phantom => "Double chain ____ _ _ ____",
        }
    }

    /// The ISO 128 pattern of a 0.35 mm line, for linetypes no stroke
    /// uses (they are still defined, for whoever edits the file).
    fn default_pattern(self) -> Vec<f64> {
        let t = match self {
            Linetype::Continuous => LineType::Continuous,
            Linetype::Dashed => LineType::Dashed,
            Linetype::Dot => LineType::Dotted,
            Linetype::Center => LineType::Chain,
            Linetype::Phantom => LineType::DoubleChain,
        };
        t.pattern(0.35, 1.0).unwrap_or_default()
    }

    /// The linetype a stroke's dash pattern is drawn with. Patterns of
    /// other lengths fall back to DASHED: still broken, as on screen.
    pub fn of(dash: Option<&[f64]>) -> Linetype {
        match dash {
            None => Linetype::Continuous,
            Some([on, off]) if on < off => Linetype::Dot,
            Some(d) if d.len() == 4 => Linetype::Center,
            Some(d) if d.len() == 6 => Linetype::Phantom,
            Some(_) => Linetype::Dashed,
        }
    }
}

/// The linetype a layer has, so most of its strokes need none of their
/// own.
fn layer_linetype(ink: Ink) -> Linetype {
    match ink {
        Ink::Hidden => Linetype::Dashed,
        _ => Linetype::Continuous,
    }
}

/// AutoCAD colour index for an ink: 7 is black on a white plot (white on
/// a dark screen), which is what monochrome means in CAD. The colour
/// palette's nearest indices otherwise.
fn aci(ink: Ink, monochrome: bool) -> u8 {
    match paper_rgb(ink, monochrome) {
        [0, 0, 0] => 7,
        [0x40, 0x40, 0x40] => 8,
        [0x12, 0x3a, 0x8c] => 5,
        [0x1b, 0x5e, 0x20] => 3,
        [0xc6, 0x28, 0x28] => 1,
        _ => 7,
    }
}

/// The colour index nearest a style's colour (R12 has no true colour):
/// the standard seven, the two greys, or 7 for black and white.
fn aci_of(rgb: [u8; 3]) -> u8 {
    const ACI: [(u8, [u8; 3]); 10] = [
        (1, [255, 0, 0]),
        (2, [255, 255, 0]),
        (3, [0, 255, 0]),
        (4, [0, 255, 255]),
        (5, [0, 0, 255]),
        (6, [255, 0, 255]),
        (7, [0, 0, 0]),
        (7, [255, 255, 255]),
        (8, [128, 128, 128]),
        (9, [192, 192, 192]),
    ];
    let d = |a: [u8; 3]| {
        (0..3)
            .map(|i| (f64::from(a[i]) - f64::from(rgb[i])).powi(2))
            .sum::<f64>()
    };
    ACI.iter()
        .min_by(|a, b| d(a.1).total_cmp(&d(b.1)))
        .map(|a| a.0)
        .unwrap_or(7)
}

/// All sheets as one ASCII DXF.
pub fn dxf(sheets: &[SheetDisplay], opts: &ExportOptions) -> String {
    let papers: Vec<SheetDisplay> = sheets
        .iter()
        .map(|s| super::paper(s).into_owned())
        .collect();
    let sheets = papers.as_slice();
    // where each sheet's left edge goes
    let mut x0s = Vec::with_capacity(sheets.len());
    let mut x = 0.0;
    for s in sheets {
        x0s.push(x);
        x += s.size[0] + SHEET_GAP;
    }
    let width = (x - SHEET_GAP).max(0.0);
    let height = sheets.iter().map(|s| s.size[1]).fold(0.0, f64::max);

    let mut out = Dxf::default();
    out.pair(0, "SECTION");
    out.pair(2, "HEADER");
    out.var("$ACADVER", 1, "AC1009");
    out.var_point("$INSBASE", [0.0, 0.0]);
    out.var_point("$EXTMIN", [0.0, 0.0]);
    out.var_point("$EXTMAX", [width, height]);
    out.var_point("$LIMMIN", [0.0, 0.0]);
    out.var_point("$LIMMAX", [width, height]);
    out.var("$LTSCALE", 40, "1");
    // Millimetres. R12 itself has no units variable; readers that know
    // this one (R2000+ and every current reader) use it, the rest skip it.
    out.var("$INSUNITS", 70, "4");
    out.pair(0, "ENDSEC");

    out.pair(0, "SECTION");
    out.pair(2, "TABLES");
    linetypes(&mut out, sheets);
    layers(&mut out, opts);
    out.pair(0, "TABLE");
    out.pair(2, "STYLE");
    out.pair(70, "1");
    out.pair(0, "STYLE");
    out.pair(2, TEXT_STYLE);
    out.pair(70, "0");
    out.pair(40, "0");
    out.pair(41, "1");
    out.pair(50, "0");
    out.pair(71, "0");
    out.pair(42, "2.5");
    out.pair(3, TEXT_FONT_FILE);
    out.pair(4, "");
    out.pair(0, "ENDTAB");
    out.pair(0, "ENDSEC");

    out.pair(0, "SECTION");
    out.pair(2, "BLOCKS");
    out.pair(0, "ENDSEC");

    out.pair(0, "SECTION");
    out.pair(2, "ENTITIES");
    for (sheet, x0) in sheets.iter().zip(x0s) {
        let place = Place {
            x0,
            h: sheet.size[1],
        };
        for item in &sheet.items {
            match item {
                Item::Stroke(s) => stroke(&mut out, &place, s, opts),
                Item::Fill(f) => solids(&mut out, &place, layer(f.ink), &f.rings, f.rule),
                Item::Text(t) => text(&mut out, &place, t, opts),
                // R12 has no pictures (IMAGE is R14's, and a file beside
                // the DXF): a logo is left out of what a shop cuts
                Item::Picture(_) => {}
            }
        }
    }
    out.pair(0, "ENDSEC");
    out.pair(0, "EOF");
    out.0
}

/// The file being written, as group code / value pairs.
#[derive(Default)]
struct Dxf(String);

impl Dxf {
    fn pair(&mut self, code: u16, value: &str) {
        // `fmt::Write` for a String cannot fail.
        let _ = write!(self.0, "{code:>3}\n{value}\n");
    }

    fn num(&mut self, code: u16, v: f64) {
        self.pair(code, &super::num(v, D));
    }

    /// A point's x, y and z (z = 0) under codes `base`, `base + 10`, ...
    fn point(&mut self, base: u16, p: P2) {
        self.num(base, p[0]);
        self.num(base + 10, p[1]);
        self.num(base + 20, 0.0);
    }

    fn var(&mut self, name: &str, code: u16, value: &str) {
        self.pair(9, name);
        self.pair(code, value);
    }

    fn var_point(&mut self, name: &str, p: P2) {
        self.pair(9, name);
        self.point(10, p);
    }

    fn entity(&mut self, kind: &str, layer: &str) {
        self.pair(0, kind);
        self.pair(8, layer);
    }
}

/// From a sheet's frame (y down, origin top left) to model space (y up,
/// the sheet's bottom-left corner at `x0`, 0).
struct Place {
    x0: f64,
    h: f64,
}

impl Place {
    fn map(&self, p: P2) -> P2 {
        [self.x0 + p[0], self.h - p[1]]
    }
}

/// DXF arc angles, degrees counter-clockwise from +x in the y-up frame
/// (start, end), for a display-list arc (radians in the y-down frame,
/// positive sweep clockwise on paper). Flipping y negates angles, so the
/// arc runs from −start through −sweep; DXF always runs counter-clockwise,
/// so a positive sweep (now clockwise) is written from its far end.
pub fn arc_angles(start: f64, sweep: f64) -> (f64, f64) {
    let a = -start;
    let b = -(start + sweep);
    let (s, e) = if sweep > 0.0 { (b, a) } else { (a, b) };
    (degrees(s), degrees(e))
}

/// An angle in degrees in `[0, 360)`, snapped to whole thousandths so a
/// quarter turn is written as 90, not 89.99999999.
fn degrees(rad: f64) -> f64 {
    let d = (rad.to_degrees() * 1000.0).round() / 1000.0;
    let d = d.rem_euclid(360.0);
    if d >= 360.0 { 0.0 } else { d }
}

fn stroke(out: &mut Dxf, place: &Place, s: &Stroke, opts: &ExportOptions) {
    let layer = layer(s.ink);
    let lt = Linetype::of(super::dash_pattern(s));
    // its own linetype and colour where they are not its layer's
    let colour = s.color.filter(|_| !opts.monochrome).map(aci_of);
    let own_linetype = |out: &mut Dxf| {
        if lt != layer_linetype(s.ink) {
            out.pair(6, lt.name());
        }
        if let Some(c) = colour {
            out.pair(62, &c.to_string());
        }
    };
    let circle = |out: &mut Dxf, center: P2, radius: f64| {
        out.entity("CIRCLE", layer);
        own_linetype(out);
        out.point(10, place.map(center));
        out.num(40, radius);
    };
    match s.exact {
        Some(Exact::Circle { center, radius }) => circle(out, center, radius),
        // a full turn written as an arc would have equal ends: nothing
        Some(Exact::Arc {
            center,
            radius,
            sweep,
            ..
        }) if sweep.abs() >= TAU - 1e-9 => circle(out, center, radius),
        Some(Exact::Arc {
            center,
            radius,
            start,
            sweep,
        }) => {
            let (a, b) = arc_angles(start, sweep);
            out.entity("ARC", layer);
            own_linetype(out);
            out.point(10, place.map(center));
            out.num(40, radius);
            out.num(50, a);
            out.num(51, b);
        }
        None if s.points.len() == 2 => {
            out.entity("LINE", layer);
            own_linetype(out);
            out.point(10, place.map(s.points[0]));
            out.point(11, place.map(s.points[1]));
        }
        None if s.points.len() > 2 => {
            let closed = super::is_closed(&s.points);
            let pts = if closed {
                &s.points[..s.points.len() - 1]
            } else {
                &s.points[..]
            };
            out.entity("POLYLINE", layer);
            own_linetype(out);
            out.pair(66, "1");
            out.point(10, [0.0, 0.0]);
            out.pair(70, if closed { "1" } else { "0" });
            for p in pts {
                out.entity("VERTEX", layer);
                out.point(10, place.map(*p));
            }
            out.entity("SEQEND", layer);
        }
        None => {}
    }
}

/// Filled rings as triangles (SOLID), the R12 way to fill: holes and the
/// fill rule are resolved by tessellating, so a reader needs no HATCH.
fn solids(out: &mut Dxf, place: &Place, layer: &str, rings: &[Vec<P2>], rule: FillRule) {
    for [a, b, c] in triangles(rings, rule) {
        out.entity("SOLID", layer);
        out.point(10, place.map(a));
        out.point(11, place.map(b));
        out.point(12, place.map(c));
        // a triangle repeats its third corner as the fourth
        out.point(13, place.map(c));
    }
}

/// The triangles covering filled rings; none if the rings cannot be
/// tessellated (degenerate input draws nothing rather than garbage).
fn triangles(rings: &[Vec<P2>], rule: FillRule) -> Vec<[P2; 3]> {
    let mut b = Path::builder();
    let mut any = false;
    for ring in rings.iter().filter(|r| r.len() >= 3) {
        b.begin(point(ring[0][0] as f32, ring[0][1] as f32));
        for p in &ring[1..] {
            b.line_to(point(p[0] as f32, p[1] as f32));
        }
        b.end(true);
        any = true;
    }
    if !any {
        return Vec::new();
    }
    let path = b.build();
    let mut buffers: VertexBuffers<Point, u32> = VertexBuffers::new();
    let options = FillOptions::default().with_fill_rule(match rule {
        FillRule::NonZero => lyon_tessellation::FillRule::NonZero,
        FillRule::EvenOdd => lyon_tessellation::FillRule::EvenOdd,
    });
    let result = FillTessellator::new().tessellate_path(
        &path,
        &options,
        &mut BuffersBuilder::new(&mut buffers, |v: FillVertex| v.position()),
    );
    if result.is_err() {
        return Vec::new();
    }
    let at = |i: u32| {
        let p = buffers.vertices[i as usize];
        [p.x as f64, p.y as f64]
    };
    buffers
        .indices
        .chunks_exact(3)
        .map(|t| [at(t[0]), at(t[1]), at(t[2])])
        .collect()
}

fn text(out: &mut Dxf, place: &Place, t: &Text, opts: &ExportOptions) {
    if t.text.is_empty() {
        return;
    }
    let layer = layer(t.ink);
    match opts.text {
        TextMode::Outlines => {
            solids(
                out,
                place,
                layer,
                &font().outline(t, OUTLINE_TOL),
                FillRule::NonZero,
            );
        }
        TextMode::Embedded => {
            // baseline direction in the y-down frame, negated for y up
            let rotation = degrees(-t.dir[1].atan2(t.dir[0]));
            out.entity("TEXT", layer);
            out.point(10, place.map(t.origin));
            // drawing standards and DXF both size text by its capitals
            out.num(40, font().cap_height(t.size));
            out.pair(1, &encode(&t.text));
            if rotation != 0.0 {
                out.num(50, rotation);
            }
            out.pair(7, TEXT_STYLE);
        }
    }
}

/// Text as R12 writes it: AutoCAD's control codes for the drawing
/// symbols (%%c diameter, %%d degree, %%p plus-minus), `\U+XXXX` for any
/// other non-ASCII character, so nothing depends on a code page.
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let percents = s.contains("%%");
    for c in s.chars() {
        match c {
            'Ø' | '⌀' => out.push_str("%%c"),
            '°' => out.push_str("%%d"),
            '±' => out.push_str("%%p"),
            // a literal %% would start a control code
            '%' if percents => out.push_str("%%%"),
            c if (c as u32) < 0x20 => {}
            c if c.is_ascii() => out.push(c),
            c => {
                let _ = write!(out, "\\U+{:04X}", c as u32);
            }
        }
    }
    out
}

fn linetypes(out: &mut Dxf, sheets: &[SheetDisplay]) {
    // the pattern each linetype is used with most often
    let mut seen: HashMap<(Linetype, String), (usize, Vec<f64>)> = HashMap::new();
    for item in sheets.iter().flat_map(|s| &s.items) {
        if let Item::Stroke(s) = item
            && let Some(d) = super::dash_pattern(s)
        {
            let key = d
                .iter()
                .map(|v| super::num(*v, 4))
                .collect::<Vec<_>>()
                .join(",");
            let e = seen
                .entry((Linetype::of(Some(d)), key))
                .or_insert((0, d.to_vec()));
            e.0 += 1;
        }
    }
    out.pair(0, "TABLE");
    out.pair(2, "LTYPE");
    out.pair(70, &Linetype::ALL.len().to_string());
    for lt in Linetype::ALL {
        let pattern = seen
            .iter()
            .filter(|((l, _), _)| *l == lt)
            .max_by(|a, b| a.1.0.cmp(&b.1.0).then_with(|| b.0.1.cmp(&a.0.1)))
            .map(|(_, (_, p))| p.clone())
            .unwrap_or_else(|| lt.default_pattern());
        out.pair(0, "LTYPE");
        out.pair(2, lt.name());
        out.pair(70, "0");
        out.pair(3, lt.description());
        out.pair(72, "65");
        out.pair(73, &pattern.len().to_string());
        out.num(40, pattern.iter().sum());
        for (i, v) in pattern.iter().enumerate() {
            // dashes positive, gaps negative
            out.num(49, if i % 2 == 0 { *v } else { -v });
        }
    }
    out.pair(0, "ENDTAB");
}

fn layers(out: &mut Dxf, opts: &ExportOptions) {
    out.pair(0, "TABLE");
    out.pair(2, "LAYER");
    out.pair(70, &(INKS.len() + 1).to_string());
    let mut one = |name: &str, color: u8, lt: Linetype| {
        out.pair(0, "LAYER");
        out.pair(2, name);
        out.pair(70, "0");
        out.pair(62, &color.to_string());
        out.pair(6, lt.name());
    };
    // layer 0 always exists in a drawing; readers expect it in the table
    one("0", 7, Linetype::Continuous);
    for ink in INKS {
        one(layer(ink), aci(ink, opts.monochrome), layer_linetype(ink));
    }
    out.pair(0, "ENDTAB");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::sample;
    use std::f64::consts::{FRAC_PI_2, PI};

    /// The file's entities as (kind, pairs) from the ENTITIES section.
    fn entities(dxf: &str) -> Vec<(String, Vec<(u16, String)>)> {
        let lines: Vec<&str> = dxf.lines().collect();
        assert_eq!(lines.len() % 2, 0, "pairs");
        let pairs: Vec<(u16, String)> = lines
            .chunks(2)
            .map(|p| (p[0].trim().parse().expect("group code"), p[1].to_string()))
            .collect();
        let start = pairs
            .iter()
            .position(|p| p == &(2, "ENTITIES".to_string()))
            .expect("entities");
        let mut out: Vec<(String, Vec<(u16, String)>)> = Vec::new();
        for (code, value) in &pairs[start + 1..] {
            if *code == 0 {
                if value == "ENDSEC" {
                    break;
                }
                out.push((value.clone(), Vec::new()));
            } else if let Some(last) = out.last_mut() {
                last.1.push((*code, value.clone()));
            }
        }
        out
    }

    fn get(e: &[(u16, String)], code: u16) -> Option<f64> {
        e.iter()
            .find(|p| p.0 == code)
            .and_then(|p| p.1.parse().ok())
    }

    fn get_str(e: &[(u16, String)], code: u16) -> Option<&str> {
        e.iter().find(|p| p.0 == code).map(|p| p.1.as_str())
    }

    #[test]
    fn arc_angles_convert_to_ccw_degrees_y_up() {
        // east to south on paper (clockwise there): in y up, from 270 to 0
        assert_eq!(arc_angles(0.0, FRAC_PI_2), (270.0, 0.0));
        // east to north on paper (anticlockwise there): 0 to 90 in y up
        assert_eq!(arc_angles(0.0, -FRAC_PI_2), (0.0, 90.0));
        // from west (π) clockwise on paper through north to east: the
        // upper half, which in y up runs counter-clockwise 0 → 180
        assert_eq!(arc_angles(PI, PI), (0.0, 180.0));
        // y-down angle π/2 is south on paper, 270 in y up
        assert_eq!(arc_angles(FRAC_PI_2, -0.1).0, 270.0);
    }

    #[test]
    fn linetypes_follow_the_pattern() {
        assert_eq!(Linetype::of(None), Linetype::Continuous);
        assert_eq!(Linetype::of(Some(&[4.2, 1.05])), Linetype::Dashed);
        assert_eq!(Linetype::of(Some(&[0.125, 0.75])), Linetype::Dot);
        assert_eq!(
            Linetype::of(Some(&[6.0, 0.75, 0.1, 0.75])),
            Linetype::Center
        );
        assert_eq!(
            Linetype::of(Some(&[6.0, 1.0, 0.1, 1.0, 0.1, 1.0])),
            Linetype::Phantom
        );
    }

    #[test]
    fn writes_r12_with_layers_linetypes_and_real_curves() {
        let dxf = dxf(
            &[sample::sheet(), sample::second()],
            &ExportOptions::default(),
        );
        assert!(dxf.contains("$ACADVER\n  1\nAC1009\n"));
        assert!(dxf.ends_with("  0\nEOF\n"));
        for l in [
            "VISIBLE",
            "HIDDEN",
            "THIN",
            "CALLOUT",
            "FORMAT",
            "FORMAT_TEXT",
            "DIMENSIONS",
            "DIM_TEXT",
            "SKETCH",
            "LOST",
        ] {
            assert!(dxf.contains(&format!("  0\nLAYER\n  2\n{l}\n")), "{l}");
        }
        for lt in ["CONTINUOUS", "DASHED", "DOT", "CENTER", "PHANTOM"] {
            assert!(dxf.contains(&format!("  0\nLTYPE\n  2\n{lt}\n")), "{lt}");
        }
        // DASHED takes the sheet's hidden-line pattern
        assert!(dxf.contains("DASHED\n 70\n0\n  3\nDashed __ __ __\n 72\n65\n 73\n2\n 40\n5.25\n 49\n4.2\n 49\n-1.05\n"));

        let es = entities(&dxf);
        let lines: Vec<_> = es.iter().filter(|e| e.0 == "LINE").collect();
        // the visible line, y flipped: 30 down a 210 sheet is 180 up
        let visible = lines
            .iter()
            .find(|e| get_str(&e.1, 8) == Some("VISIBLE"))
            .expect("visible line");
        assert_eq!(
            (get(&visible.1, 10), get(&visible.1, 20)),
            (Some(20.0), Some(180.0))
        );
        // the hidden line takes its layer's DASHED; the chain line names CENTER
        let hidden = lines
            .iter()
            .find(|e| get_str(&e.1, 8) == Some("HIDDEN"))
            .expect("hidden");
        assert_eq!(get_str(&hidden.1, 6), None);
        let chain = lines
            .iter()
            .find(|e| get_str(&e.1, 8) == Some("THIN"))
            .expect("chain");
        assert_eq!(get_str(&chain.1, 6), Some("CENTER"));
        // the second sheet sits to the right of the first, 40 mm apart
        let second = lines
            .iter()
            .find(|e| get(&e.1, 10) == Some(297.0 + 40.0 + 10.0))
            .expect("second sheet");
        assert_eq!(get(&second.1, 20), Some(148.0 - 10.0));

        let circle = es.iter().find(|e| e.0 == "CIRCLE").expect("circle");
        assert_eq!(
            (get(&circle.1, 10), get(&circle.1, 20), get(&circle.1, 40)),
            (Some(80.0), Some(110.0), Some(20.0))
        );
        let arc = es.iter().find(|e| e.0 == "ARC").expect("arc");
        let c = sample::ARC_CENTER;
        assert_eq!(
            (get(&arc.1, 10), get(&arc.1, 20)),
            (Some(c[0]), Some(210.0 - c[1]))
        );
        assert_eq!((get(&arc.1, 50), get(&arc.1, 51)), (Some(270.0), Some(0.0)));

        let texts: Vec<_> = es.iter().filter(|e| e.0 == "TEXT").collect();
        assert_eq!(texts.len(), 3);
        assert_eq!(get_str(&texts[0].1, 1), Some("%%c20 %%p0.1%%d & <R5>"));
        assert_eq!(get(&texts[0].1, 50), None);
        let cap = font().cap_height(7.0);
        assert!((get(&texts[0].1, 40).unwrap_or(0.0) - cap).abs() < 1e-5);
        assert_eq!(get(&texts[1].1, 50), Some(90.0), "reads upwards");
        assert_eq!(get_str(&texts[2].1, 1), Some("PART 1 \\U+00D7 2"));
        assert_eq!(get_str(&texts[2].1, 8), Some("FORMAT_TEXT"));

        // fills are triangles: the frame with a hole, the arrowhead; and
        // no glyph fills next to TEXT
        let solids: Vec<_> = es.iter().filter(|e| e.0 == "SOLID").collect();
        assert!(solids.iter().all(|e| get_str(&e.1, 8) != Some("DIM_TEXT")));
        assert_eq!(
            solids
                .iter()
                .filter(|e| get_str(&e.1, 8) == Some("DIMENSIONS"))
                .count(),
            1
        );
        let hole_tris: Vec<_> = solids
            .iter()
            .filter(|e| get_str(&e.1, 8) == Some("LOST"))
            .collect();
        assert!(hole_tris.len() >= 8);
        // none covers the hole's centre (230, 90 on paper; 230, 120 up)
        let area: f64 = hole_tris
            .iter()
            .map(|e| {
                let p = |k: u16| {
                    [
                        get(&e.1, k).unwrap_or(0.0),
                        get(&e.1, k + 10).unwrap_or(0.0),
                    ]
                };
                let (a, b, c) = (p(10), p(11), p(12));
                ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
            })
            .sum();
        assert!((area - (60.0 * 60.0 - 30.0 * 30.0)).abs() < 1e-3, "{area}");
    }

    #[test]
    fn outlines_and_colours() {
        let opts = ExportOptions {
            monochrome: false,
            text: TextMode::Outlines,
            line_weights: true,
        };
        let dxf = dxf(&[sample::sheet()], &opts);
        let es = entities(&dxf);
        assert!(!es.iter().any(|e| e.0 == "TEXT"));
        assert!(
            es.iter()
                .any(|e| e.0 == "SOLID" && get_str(&e.1, 8) == Some("DIM_TEXT"))
        );
        assert!(dxf.contains("  2\nLOST\n 70\n0\n 62\n1\n"));
        assert!(dxf.contains("  2\nDIMENSIONS\n 70\n0\n 62\n5\n"));
        let mono = super::dxf(&[sample::sheet()], &ExportOptions::default());
        assert!(mono.contains("  2\nLOST\n 70\n0\n 62\n7\n"));
    }

    #[test]
    fn writes_sample_files_to_look_at() {
        let dir = sample::out_dir();
        let sheets = [sample::sheet(), sample::second()];
        std::fs::write(
            dir.join("sample.dxf"),
            dxf(&sheets, &ExportOptions::default()),
        )
        .expect("write");
    }
}
