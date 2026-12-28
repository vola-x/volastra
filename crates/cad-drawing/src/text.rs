//! The one drawing font: IBM Plex Sans (SIL OFL 1.1, the UI's font),
//! measured and outlined here so text is the same shape on screen, in SVG
//! outlines, in PDF (where the font is embedded) and in DXF. Glyphs are
//! placed by their advances; Plex reads well without kerning at drawing
//! sizes, and one shaping path for every output matters more.

use crate::display::Text;
use crate::geom::{self, P2};
use skrifa::instance::{Location, LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::sync::OnceLock;

/// The font file, shared with the UI's assets.
pub const FONT_DATA: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../cad-ui/assets/fonts/IBMPlexSans-Regular.ttf"
));
/// The family name exports write.
pub const FONT_FAMILY: &str = "IBM Plex Sans";
/// The PostScript name PDF writes.
pub const FONT_POSTSCRIPT: &str = "IBMPlexSans";

pub struct Font {
    font: FontRef<'static>,
    /// Its file, whole: the bundled one, or one of this computer's read once
    /// (`fonts::font_of`).
    data: &'static [u8],
    /// Where in a variable font's design space this face is (a named
    /// instance's), the default for any other.
    location: Location,
    upem: f64,
    cap: f64,
    ascent: f64,
    descent: f64,
}

pub fn font() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(|| {
        // The bundled font parses; a broken build is the only way it cannot.
        let font = FontRef::new(FONT_DATA).expect("bundled font parses");
        Font::of(font, FONT_DATA, Location::default())
    })
}

impl Font {
    /// A face of a font file: `location` its place in a
    /// variable font's design space, the default for any other.
    pub fn of(font: FontRef<'static>, data: &'static [u8], location: Location) -> Font {
        let m = font.metrics(Size::unscaled(), LocationRef::from(&location));
        let upem = (m.units_per_em as f64).max(1.0);
        Font {
            font,
            data,
            location,
            upem,
            cap: m.cap_height.map(|c| c as f64).unwrap_or(upem * 0.7) / upem,
            ascent: m.ascent as f64 / upem,
            descent: -(m.descent as f64) / upem,
        }
    }

    fn loc(&self) -> LocationRef<'_> {
        LocationRef::from(&self.location)
    }

    /// The first of `text`'s letters this face has no glyph for: a sketch's text is refused it, never lettered with
    /// another glyph in its place.
    pub fn missing_letter(&self, text: &str) -> Option<char> {
        let map = self.font.charmap();
        text.chars()
            .filter(|c| !c.is_whitespace())
            .find(|c| map.map(*c).is_none())
    }
}

/// A glyph of a laid-out run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub id: u32,
    pub ch: char,
    /// Advance in ems.
    pub advance: f64,
}

impl Font {
    pub fn data(&self) -> &'static [u8] {
        self.data
    }

    pub fn units_per_em(&self) -> f64 {
        self.upem
    }

    /// Cap height for an em `size`.
    pub fn cap_height(&self, size: f64) -> f64 {
        self.cap * size
    }

    /// The em size whose capitals are `height` tall: drawing standards
    /// give text heights as cap heights (ISO 3098 "h").
    pub fn size_for_cap_height(&self, height: f64) -> f64 {
        height / self.cap
    }

    pub fn ascent(&self, size: f64) -> f64 {
        self.ascent * size
    }

    pub fn descent(&self, size: f64) -> f64 {
        self.descent * size
    }

    pub fn glyph_id(&self, ch: char) -> u32 {
        let map = self.font.charmap();
        // the diameter sign, typed or pasted, is drawn as dimensions draw
        // theirs: few faces have it
        map.map(ch)
            .or_else(|| (ch == '⌀').then(|| map.map('Ø')).flatten())
            .or_else(|| self.font.charmap().map('?'))
            .map(|g| g.to_u32())
            .unwrap_or(0)
    }

    /// Advance of a glyph, ems.
    pub fn advance(&self, id: u32) -> f64 {
        self.font
            .glyph_metrics(Size::unscaled(), self.loc())
            .advance_width(GlyphId::new(id))
            .unwrap_or(0.0) as f64
            / self.upem
    }

    pub fn glyphs(&self, text: &str) -> Vec<Glyph> {
        text.chars()
            .map(|ch| {
                let id = self.glyph_id(ch);
                Glyph {
                    id,
                    ch,
                    advance: self.advance(id),
                }
            })
            .collect()
    }

    /// Width of `text` at em `size`, millimetres.
    pub fn width(&self, text: &str, size: f64) -> f64 {
        self.glyphs(text).iter().map(|g| g.advance).sum::<f64>() * size
    }

    /// A glyph's outline as closed rings in ems (y up), flattened to `tol`
    /// ems.
    pub fn glyph_rings(&self, id: u32, tol: f64) -> Vec<Vec<P2>> {
        let Some(glyph) = self.font.outline_glyphs().get(GlyphId::new(id)) else {
            return Vec::new();
        };
        let mut pen = Flatten {
            rings: Vec::new(),
            cur: Vec::new(),
            tol: tol * self.upem,
        };
        let settings = DrawSettings::unhinted(Size::unscaled(), self.loc());
        if glyph.draw(settings, &mut pen).is_err() {
            return Vec::new();
        }
        pen.finish();
        pen.rings
            .into_iter()
            .map(|r| {
                r.into_iter()
                    .map(|p| geom::mul(p, 1.0 / self.upem))
                    .collect()
            })
            .collect()
    }

    /// A text run's glyph outlines on the sheet, flattened to `tol` mm.
    pub fn outline(&self, text: &Text, tol: f64) -> Vec<Vec<P2>> {
        let up = text.up();
        let mut x = 0.0;
        let mut out = Vec::new();
        for g in self.glyphs(&text.text) {
            for ring in self.glyph_rings(g.id, tol / text.size.max(1e-6)) {
                out.push(
                    ring.into_iter()
                        .map(|p| {
                            let along = (x + p[0]) * text.size;
                            let high = p[1] * text.size;
                            geom::add(
                                geom::add(text.origin, geom::mul(text.dir, along)),
                                geom::mul(up, high),
                            )
                        })
                        .collect(),
                );
            }
            x += g.advance;
        }
        out
    }
}

/// One piece of a letter's outline, mm: what a sketch's Text puts in the
/// sketch, each piece's last point the next one's first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    Line([P2; 2]),
    /// A quadratic Bézier: its ends and the control point between.
    Quad([P2; 3]),
    /// A cubic Bézier: its ends and the two control points between.
    Cubic([P2; 4]),
}

impl Piece {
    pub fn start(&self) -> P2 {
        match self {
            Piece::Line(p) => p[0],
            Piece::Quad(p) => p[0],
            Piece::Cubic(p) => p[0],
        }
    }

    pub fn end(&self) -> P2 {
        match self {
            Piece::Line(p) => p[1],
            Piece::Quad(p) => p[2],
            Piece::Cubic(p) => p[3],
        }
    }
}

impl Font {
    /// `text`'s letters as closed outlines of lines and Béziers, the font's
    /// own pieces (not flattened), mm: capitals `height` tall, the first
    /// letter's baseline starting at the origin, x along the line and y up. A letter with a hole (O, 8) is several outlines.
    pub fn lettering(&self, text: &str, height: f64) -> Vec<Vec<Piece>> {
        let size = self.size_for_cap_height(height);
        let mut out = Vec::new();
        let mut x = 0.0;
        for g in self.glyphs(text) {
            if let Some(glyph) = self.font.outline_glyphs().get(GlyphId::new(g.id)) {
                let mut pen = Pieces {
                    loops: Vec::new(),
                    cur: Vec::new(),
                    start: [0.0, 0.0],
                    at: [0.0, 0.0],
                    scale: size / self.upem,
                    dx: x * size,
                };
                let settings = DrawSettings::unhinted(Size::unscaled(), self.loc());
                if glyph.draw(settings, &mut pen).is_ok() {
                    pen.finish();
                    out.extend(pen.loops);
                }
            }
            x += g.advance;
        }
        out
    }
}

/// Collects a glyph's contours as pieces, mm.
struct Pieces {
    loops: Vec<Vec<Piece>>,
    cur: Vec<Piece>,
    start: P2,
    at: P2,
    /// mm a font unit.
    scale: f64,
    /// Where the glyph starts along the line, mm.
    dx: f64,
}

impl Pieces {
    fn p(&self, x: f32, y: f32) -> P2 {
        [self.dx + x as f64 * self.scale, y as f64 * self.scale]
    }

    /// The contour closed, back to where it started.
    fn finish(&mut self) {
        if geom::dist(self.at, self.start) > 1e-9 && !self.cur.is_empty() {
            self.cur.push(Piece::Line([self.at, self.start]));
        }
        // a piece ending a hair from where the contour started ends there
        if let Some(last) = self.cur.last_mut() {
            let start = self.start;
            match last {
                Piece::Line(p) => p[1] = start,
                Piece::Quad(p) => p[2] = start,
                Piece::Cubic(p) => p[3] = start,
            }
        }
        let ring = std::mem::take(&mut self.cur);
        if !ring.is_empty() {
            self.loops.push(ring);
        }
        self.at = self.start;
    }
}

impl OutlinePen for Pieces {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.start = self.p(x, y);
        self.at = self.start;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let b = self.p(x, y);
        if geom::dist(self.at, b) > 1e-9 {
            self.cur.push(Piece::Line([self.at, b]));
        }
        self.at = b;
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let (c, b) = (self.p(cx0, cy0), self.p(x, y));
        self.cur.push(Piece::Quad([self.at, c, b]));
        self.at = b;
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (c0, c1, b) = (self.p(cx0, cy0), self.p(cx1, cy1), self.p(x, y));
        self.cur.push(Piece::Cubic([self.at, c0, c1, b]));
        self.at = b;
    }

    fn close(&mut self) {
        self.finish();
    }
}

/// Collects a glyph's contours as flattened rings.
struct Flatten {
    rings: Vec<Vec<P2>>,
    cur: Vec<P2>,
    /// Font units.
    tol: f64,
}

impl Flatten {
    fn last(&self) -> P2 {
        self.cur.last().copied().unwrap_or([0.0, 0.0])
    }

    fn steps(&self, chord: f64) -> usize {
        ((chord / self.tol.max(1e-6)).sqrt().ceil() as usize).clamp(2, 32)
    }

    fn finish(&mut self) {
        let mut ring = std::mem::take(&mut self.cur);
        if let [first, .., last] = ring[..]
            && geom::dist(first, last) < 1e-9
        {
            ring.pop();
        }
        if ring.len() >= 3 {
            self.rings.push(ring);
        }
    }
}

impl OutlinePen for Flatten {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.cur.push([x as f64, y as f64]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.cur.push([x as f64, y as f64]);
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let p0 = self.last();
        let c = [cx0 as f64, cy0 as f64];
        let p1 = [x as f64, y as f64];
        let n = self.steps(geom::dist(p0, c) + geom::dist(c, p1));
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let a = geom::lerp(p0, c, t);
            let b = geom::lerp(c, p1, t);
            self.cur.push(geom::lerp(a, b, t));
        }
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let p0 = self.last();
        let c0 = [cx0 as f64, cy0 as f64];
        let c1 = [cx1 as f64, cy1 as f64];
        let p1 = [x as f64, y as f64];
        let n = self.steps(geom::dist(p0, c0) + geom::dist(c0, c1) + geom::dist(c1, p1));
        for i in 1..=n {
            let t = i as f64 / n as f64;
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
            self.cur.push(p);
        }
    }

    fn close(&mut self) {
        self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::{Ink, Owner};

    #[test]
    fn the_font_measures_and_outlines() {
        let f = font();
        assert!(f.units_per_em() >= 1000.0);
        assert!(f.cap_height(1.0) > 0.6 && f.cap_height(1.0) < 0.75);
        let w = f.width("Ø20", 5.0);
        assert!(w > 5.0 && w < 15.0, "{w}");
        // 'O' has an outer and an inner ring; '8' three
        assert_eq!(f.glyph_rings(f.glyph_id('O'), 0.001).len(), 2);
        assert_eq!(f.glyph_rings(f.glyph_id('8'), 0.001).len(), 3);
        // Ø, ° and ± are in the font; Plex has no ⌀ (U+2300), so diameters are
        // written with Ø
        for ch in ['Ø', '°', '±', '×'] {
            assert_ne!(f.glyph_id(ch), f.glyph_id('?'), "{ch}");
        }
    }

    #[test]
    fn runs_outline_on_the_sheet_with_y_down() {
        let t = Text {
            text: "I".into(),
            origin: [10.0, 20.0],
            dir: [1.0, 0.0],
            size: 10.0,
            ink: Ink::AnnotationText,
            owner: Owner::None,
            color: None,
        };
        let rings = font().outline(&t, 0.01);
        let b = crate::geom::Bounds::of(rings.into_iter().flatten());
        // the capital stands above the baseline, which is up the page
        assert!(b.max[1] <= 20.0 + 1e-6 && b.min[1] < 15.0, "{b:?}");
        assert!(b.min[0] >= 10.0);
    }
}
