//! PDF: one vector file, a page per sheet in the order given, each page
//! its sheet's size. Hand-written (PDF 1.7, ISO 32000-1): the subset a
//! drawing needs is paths, fills and one font, which is less code than a
//! PDF crate's API surface, and owning the font objects is how Ø, ° and ±
//! survive.
//!
//! Each page's content draws in paper millimetres, y down, exactly as the
//! display list has it: one `cm` at the top of the page scales to points
//! and flips y (y_pdf = height − y). Text uses IBM Plex Sans embedded
//! whole as a TrueType CID font (Type0, Identity-H, glyph ids as codes),
//! with the widths the layout used and a ToUnicode map, so text is
//! selectable and searchable and sits exactly where the screen put it.

use super::{ExportOptions, OUTLINE_TOL, TextMode, dash_pattern, item_rgb, num, stroke_width};
use crate::display::{Exact, Fill, FillRule, Item, SheetDisplay, Stroke, Text};
use crate::geom::P2;
use crate::text::{FONT_POSTSCRIPT, font};
use cad_brand::APP;
use flate2::Compression;
use flate2::write::ZlibEncoder;
use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef, MetadataProvider};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;

/// Points per millimetre.
pub const PT_PER_MM: f64 = 72.0 / 25.4;

/// Decimals of coordinates in millimetres.
const D: usize = 4;

/// All sheets as one PDF document titled `title`.
pub fn pdf(sheets: &[SheetDisplay], opts: &ExportOptions, title: &str) -> Vec<u8> {
    let papers: Vec<SheetDisplay> = sheets
        .iter()
        .map(|s| super::paper(s).into_owned())
        .collect();
    let sheets = papers.as_slice();
    let mut w = Writer::default();
    w.buf.extend_from_slice(b"%PDF-1.7\n");
    // A comment of high bytes, so transfer tools treat the file as binary.
    w.buf.extend_from_slice(b"%\xe2\xe3\xcf\xd3\n");

    let catalog = w.alloc();
    let pages = w.alloc();
    let info = w.alloc();

    // The glyphs used, by id, with the character each stands for.
    let mut used: BTreeMap<u16, char> = BTreeMap::new();
    if opts.text == TextMode::Embedded {
        let f = font();
        let unknown = f.glyph_id('?');
        for sheet in sheets {
            for item in &sheet.items {
                if let Item::Text(t) = item {
                    for g in f.glyphs(&t.text) {
                        // a character the font lacks is drawn as '?', and
                        // copies as '?'
                        let ch = if g.id == unknown { '?' } else { g.ch };
                        used.entry(gid(g.id)).or_insert(ch);
                    }
                }
            }
        }
    }
    let font_obj = (!used.is_empty()).then(|| write_font(&mut w, &used));

    // pictures (a format's logo), each written once however many sheets
    // show it
    let mut pictures: Vec<(crate::picture::Picture, usize)> = Vec::new();
    for sheet in sheets {
        for item in &sheet.items {
            if let Item::Picture(p) = item
                && !pictures.iter().any(|(q, _)| *q == p.picture)
            {
                let id = write_picture(&mut w, &p.picture);
                pictures.push((p.picture.clone(), id));
            }
        }
    }

    let mut kids = Vec::new();
    for sheet in sheets {
        let page = w.alloc();
        let content = w.alloc();
        kids.push(page);
        let [wmm, hmm] = sheet.size;
        let mut res = Vec::new();
        if let Some(f) = font_obj {
            res.push(format!("/Font << /F1 {f} 0 R >>"));
        }
        let shown: Vec<String> = pictures
            .iter()
            .enumerate()
            .filter(|(_, (pic, _))| {
                sheet
                    .items
                    .iter()
                    .any(|i| matches!(i, Item::Picture(p) if p.picture == *pic))
            })
            .map(|(i, (_, id))| format!("/Im{} {id} 0 R", i + 1))
            .collect();
        if !shown.is_empty() {
            res.push(format!("/XObject << {} >>", shown.join(" ")));
        }
        let resources = if res.is_empty() {
            "<< >>".to_owned()
        } else {
            format!("<< {} >>", res.join(" "))
        };
        w.obj(
            page,
            format!(
                "<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 {} {}] /Resources {resources} /Contents {content} 0 R >>",
                num(wmm * PT_PER_MM, 3),
                num(hmm * PT_PER_MM, 3)
            )
            .as_bytes(),
        );
        let body = page_content(sheet, opts, &pictures);
        w.stream(content, "", body.as_bytes(), true);
    }

    let kids_list: Vec<String> = kids.iter().map(|k| format!("{k} 0 R")).collect();
    w.obj(
        pages,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids_list.join(" "),
            kids.len()
        )
        .as_bytes(),
    );
    w.obj(
        catalog,
        format!("<< /Type /Catalog /Pages {pages} 0 R >>").as_bytes(),
    );
    w.obj(
        info,
        format!(
            "<< /Title {} /Producer ({APP}) /Creator ({APP}) >>",
            text_string(title)
        )
        .as_bytes(),
    );
    w.finish(catalog, info)
}

/// Glyph ids are two bytes in Identity-H; every TrueType font fits (its
/// glyph count is a u16).
fn gid(id: u32) -> u16 {
    id.min(u16::MAX as u32) as u16
}

/// Objects written so far and where each starts, for the xref table.
#[derive(Default)]
struct Writer {
    buf: Vec<u8>,
    /// Byte offset of object `i + 1`.
    offsets: Vec<usize>,
}

impl Writer {
    fn alloc(&mut self) -> usize {
        self.offsets.push(0);
        self.offsets.len()
    }

    fn obj(&mut self, id: usize, body: &[u8]) {
        self.offsets[id - 1] = self.buf.len();
        self.buf
            .extend_from_slice(format!("{id} 0 obj\n").as_bytes());
        self.buf.extend_from_slice(body);
        self.buf.extend_from_slice(b"\nendobj\n");
    }

    /// A stream object; `dict` holds entries besides /Length and /Filter.
    fn stream(&mut self, id: usize, dict: &str, data: &[u8], compress: bool) {
        let packed;
        let (data, filter) = if compress {
            packed = deflate(data);
            (&packed[..], " /Filter /FlateDecode")
        } else {
            (data, "")
        };
        let mut body = format!("<< /Length {}{filter}{dict} >>\nstream\n", data.len()).into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(b"\nendstream");
        self.obj(id, &body);
    }

    fn finish(mut self, root: usize, info: usize) -> Vec<u8> {
        let xref = self.buf.len();
        let mut t = format!("xref\n0 {}\n0000000000 65535 f \n", self.offsets.len() + 1);
        for off in &self.offsets {
            // each entry exactly 20 bytes, the end of line included
            let _ = writeln!(t, "{off:010} 00000 n ");
        }
        let _ = write!(
            t,
            "trailer\n<< /Size {} /Root {root} 0 R /Info {info} 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            self.offsets.len() + 1
        );
        self.buf.extend_from_slice(t.as_bytes());
        self.buf
    }
}

/// zlib (RFC 1950), which is what PDF's FlateDecode reads.
fn deflate(data: &[u8]) -> Vec<u8> {
    let mut e = ZlibEncoder::new(Vec::with_capacity(data.len() / 2), Compression::default());
    // Invariant: writing into a Vec cannot fail (it only grows).
    e.write_all(data).expect("deflate into memory");
    e.finish().expect("deflate into memory")
}

/// A PDF text string: literal when plain ASCII, else UTF-16BE with a BOM.
fn text_string(s: &str) -> String {
    if s.chars().all(|c| (' '..='~').contains(&c)) {
        let mut out = String::from("(");
        for c in s.chars() {
            if matches!(c, '(' | ')' | '\\') {
                out.push('\\');
            }
            out.push(c);
        }
        out.push(')');
        out
    } else {
        let mut out = String::from("<FEFF");
        for u in s.encode_utf16() {
            let _ = write!(out, "{u:04X}");
        }
        out.push('>');
        out
    }
}

/// The embedded font's objects; returns the Type0 font's object id.
fn write_font(w: &mut Writer, used: &BTreeMap<u16, char>) -> usize {
    let f = font();
    let type0 = w.alloc();
    let cid = w.alloc();
    let descriptor = w.alloc();
    let file = w.alloc();
    let to_unicode = w.alloc();
    // Font units scaled to PDF glyph space (1000 per em).
    let k = 1000.0 / f.units_per_em();
    // Invariant: the bundled font parses (crate::text::font relies on it).
    let fr = FontRef::new(f.data()).expect("bundled font parses");
    let m = fr.metrics(Size::unscaled(), LocationRef::default());
    let bbox = m
        .bounds
        .map(|b| [b.x_min, b.y_min, b.x_max, b.y_max].map(|v| (v as f64 * k).round()))
        .unwrap_or([-200.0, -300.0, 1200.0, 1000.0]);

    w.obj(
        type0,
        format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{FONT_POSTSCRIPT} /Encoding /Identity-H /DescendantFonts [{cid} 0 R] /ToUnicode {to_unicode} 0 R >>"
        )
        .as_bytes(),
    );
    // Widths of the glyphs used, as the layout measured them, in runs of
    // consecutive ids: `first [w w w]`.
    let mut widths = String::new();
    let mut run: Option<u16> = None;
    let mut prev = 0u16;
    for &g in used.keys() {
        let adv = num(f.advance(g as u32) * 1000.0, 3);
        match run {
            Some(_) if g == prev + 1 => {
                let _ = write!(widths, " {adv}");
            }
            _ => {
                if run.is_some() {
                    widths.push_str("] ");
                }
                let _ = write!(widths, "{g} [{adv}");
                run = Some(g);
            }
        }
        prev = g;
    }
    if run.is_some() {
        widths.push(']');
    }
    w.obj(
        cid,
        format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{FONT_POSTSCRIPT} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {descriptor} 0 R /DW 1000 /W [{widths}] /CIDToGIDMap /Identity >>"
        )
        .as_bytes(),
    );
    w.obj(
        descriptor,
        format!(
            "<< /Type /FontDescriptor /FontName /{FONT_POSTSCRIPT} /Flags 32 /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile2 {file} 0 R >>",
            bbox[0],
            bbox[1],
            bbox[2],
            bbox[3],
            num(f.ascent(1000.0), 0),
            num(-f.descent(1000.0), 0),
            num(f.cap_height(1000.0), 0)
        )
        .as_bytes(),
    );
    // The whole font: subsetting needs a font tool we do not have, and a
    // full font keeps the PDF editable with any glyph.
    w.stream(
        file,
        &format!(" /Length1 {}", f.data().len()),
        f.data(),
        true,
    );
    w.stream(to_unicode, "", to_unicode_cmap(used).as_bytes(), false);
    type0
}

/// The CMap from glyph ids back to Unicode, which is what copy, search
/// and screen readers use.
fn to_unicode_cmap(used: &BTreeMap<u16, char>) -> String {
    let mut s = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let entries: Vec<(&u16, &char)> = used.iter().collect();
    // at most 100 entries per block (PDF 1.7, 9.10.3)
    for block in entries.chunks(100) {
        let _ = writeln!(s, "{} beginbfchar", block.len());
        for (g, ch) in block {
            let mut u = String::new();
            for unit in ch.encode_utf16(&mut [0; 2]) {
                let _ = write!(u, "{unit:04X}");
            }
            let _ = writeln!(s, "<{g:04X}> <{u}>");
        }
        s.push_str("endbfchar\n");
    }
    s.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    s
}

/// A picture as an image XObject (8-bit RGB, deflated), its transparency
/// as a soft mask beside it; the image's object id.
fn write_picture(w: &mut Writer, pic: &crate::picture::Picture) -> usize {
    let [pw, ph] = pic.size();
    let image = w.alloc();
    let rgba = pic.rgba();
    let rgb: Vec<u8> = rgba
        .chunks_exact(4)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    let mask = pic.has_alpha().then(|| {
        let id = w.alloc();
        let alpha: Vec<u8> = rgba.chunks_exact(4).map(|p| p[3]).collect();
        w.stream(
            id,
            &format!(
                " /Type /XObject /Subtype /Image /Width {pw} /Height {ph} /ColorSpace /DeviceGray /BitsPerComponent 8"
            ),
            &alpha,
            true,
        );
        id
    });
    let smask = mask.map(|m| format!(" /SMask {m} 0 R")).unwrap_or_default();
    w.stream(
        image,
        &format!(
            " /Type /XObject /Subtype /Image /Width {pw} /Height {ph} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Interpolate true{smask}"
        ),
        &rgb,
        true,
    );
    image
}

/// One page's drawing operators.
fn page_content(
    sheet: &SheetDisplay,
    opts: &ExportOptions,
    pictures: &[(crate::picture::Picture, usize)],
) -> String {
    let mut c = String::new();
    let h = sheet.size[1] * PT_PER_MM;
    // millimetres, y down, from here on
    let _ = writeln!(
        c,
        "{} 0 0 {} 0 {} cm",
        num(PT_PER_MM, 6),
        num(-PT_PER_MM, 6),
        num(h, 4)
    );
    c.push_str("1 j\n");
    let mut state = State::default();
    for item in &sheet.items {
        match item {
            Item::Stroke(s) => stroke(&mut c, &mut state, s, opts),
            Item::Fill(f) => fill(&mut c, &mut state, f, opts),
            Item::Text(t) => text(&mut c, &mut state, t, opts),
            Item::Picture(p) => {
                let Some(i) = pictures.iter().position(|(q, _)| *q == p.picture) else {
                    continue;
                };
                // the image's unit square onto its box: its first row at
                // the top (y down here, so the square's top is the box's)
                let r = p.rect;
                let _ = writeln!(
                    c,
                    "q {} 0 0 {} {} {} cm /Im{} Do Q",
                    num(r.max[0] - r.min[0], D),
                    num(-(r.max[1] - r.min[1]), D),
                    num(r.min[0], D),
                    num(r.max[1], D),
                    i + 1
                );
            }
        }
    }
    c
}

/// Graphics state already set, so each item writes only what changes.
#[derive(Default)]
struct State {
    stroke_rgb: Option<[u8; 3]>,
    fill_rgb: Option<[u8; 3]>,
    width: Option<String>,
    dash: Option<String>,
    cap: Option<u8>,
}

fn rgb_ops(rgb: [u8; 3]) -> String {
    rgb.map(|v| num(v as f64 / 255.0, 3)).join(" ")
}

fn set_fill(c: &mut String, state: &mut State, rgb: [u8; 3]) {
    if state.fill_rgb != Some(rgb) {
        let _ = writeln!(c, "{} rg", rgb_ops(rgb));
        state.fill_rgb = Some(rgb);
    }
}

fn pt(p: P2) -> String {
    format!("{} {}", num(p[0], D), num(p[1], D))
}

fn stroke(c: &mut String, state: &mut State, s: &Stroke, opts: &ExportOptions) {
    if s.points.len() < 2 && s.exact.is_none() {
        return;
    }
    let rgb = item_rgb(s.color, s.ink, opts.monochrome);
    if state.stroke_rgb != Some(rgb) {
        let _ = writeln!(c, "{} RG", rgb_ops(rgb));
        state.stroke_rgb = Some(rgb);
    }
    let width = num(stroke_width(s, opts), D);
    if state.width.as_ref() != Some(&width) {
        let _ = writeln!(c, "{width} w");
        state.width = Some(width);
    }
    let pattern = dash_pattern(s);
    let dash = match pattern {
        Some(d) => format!(
            "[{}] 0 d",
            d.iter().map(|v| num(*v, D)).collect::<Vec<_>>().join(" ")
        ),
        None => "[] 0 d".into(),
    };
    if state.dash.as_ref() != Some(&dash) {
        let _ = writeln!(c, "{dash}");
        state.dash = Some(dash);
    }
    // butt caps for dashes, so they stop where the pattern says (as on
    // screen); round for continuous lines
    let cap = if pattern.is_some() { 0 } else { 1 };
    if state.cap != Some(cap) {
        let _ = writeln!(c, "{cap} J");
        state.cap = Some(cap);
    }
    match &s.exact {
        Some(exact) => {
            let (start, pieces) = super::exact_beziers(exact);
            let _ = write!(c, "{} m", pt(start));
            for [c0, c1, p] in pieces {
                let _ = write!(c, " {} {} {} c", pt(c0), pt(c1), pt(p));
            }
            if matches!(exact, Exact::Circle { .. }) {
                c.push_str(" h");
            }
        }
        None => {
            let closed = super::is_closed(&s.points);
            let pts = if closed {
                &s.points[..s.points.len() - 1]
            } else {
                &s.points[..]
            };
            for (i, p) in pts.iter().enumerate() {
                let _ = write!(
                    c,
                    "{}{} {}",
                    if i == 0 { "" } else { " " },
                    pt(*p),
                    if i == 0 { "m" } else { "l" }
                );
            }
            if closed {
                c.push_str(" h");
            }
        }
    }
    c.push_str(" S\n");
}

fn rings(c: &mut String, rings: &[Vec<P2>]) -> bool {
    let mut any = false;
    for ring in rings.iter().filter(|r| r.len() >= 3) {
        for (i, p) in ring.iter().enumerate() {
            let _ = write!(c, "{} {} ", pt(*p), if i == 0 { "m" } else { "l" });
        }
        c.push_str("h\n");
        any = true;
    }
    any
}

fn fill(c: &mut String, state: &mut State, f: &Fill, opts: &ExportOptions) {
    set_fill(c, state, item_rgb(f.color, f.ink, opts.monochrome));
    if rings(c, &f.rings) {
        c.push_str(match f.rule {
            FillRule::NonZero => "f\n",
            FillRule::EvenOdd => "f*\n",
        });
    }
}

fn text(c: &mut String, state: &mut State, t: &Text, opts: &ExportOptions) {
    if t.text.is_empty() {
        return;
    }
    set_fill(c, state, item_rgb(t.color, t.ink, opts.monochrome));
    match opts.text {
        TextMode::Outlines => {
            if rings(c, &font().outline(t, OUTLINE_TOL)) {
                c.push_str("f\n");
            }
        }
        TextMode::Embedded => {
            // The text matrix maps glyph space (x along the baseline, y up
            // the glyphs) onto the page's mm frame: the baseline direction
            // and the glyphs' up direction, each one em long.
            let up = t.up();
            let s = t.size;
            let mut codes = String::new();
            for g in font().glyphs(&t.text) {
                let _ = write!(codes, "{:04X}", gid(g.id));
            }
            let _ = writeln!(
                c,
                "BT /F1 1 Tf {} {} {} {} {} {} Tm <{codes}> Tj ET",
                num(t.dir[0] * s, 6),
                num(t.dir[1] * s, 6),
                num(up[0] * s, 6),
                num(up[1] * s, 6),
                num(t.origin[0], D),
                num(t.origin[1], D)
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::sample;
    use flate2::read::ZlibDecoder;
    use std::io::Read;

    fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
        hay.windows(needle.len()).position(|w| w == needle)
    }

    fn count(hay: &[u8], needle: &[u8]) -> usize {
        hay.windows(needle.len()).filter(|w| *w == needle).count()
    }

    /// Checks the xref table against the file: every offset starts its
    /// object. Returns the offsets.
    fn check_xref(pdf: &[u8]) -> Vec<usize> {
        let tail = std::str::from_utf8(&pdf[pdf.len() - 40..]).expect("ascii tail");
        let start: usize = tail
            .split("startxref\n")
            .nth(1)
            .and_then(|s| s.lines().next())
            .and_then(|s| s.trim().parse().ok())
            .expect("startxref");
        assert!(pdf[start..].starts_with(b"xref\n"));
        let table = std::str::from_utf8(&pdf[start..]).expect("ascii xref");
        let mut lines = table.lines().skip(1);
        let n: usize = lines
            .next()
            .and_then(|l| l.split(' ').nth(1))
            .and_then(|s| s.parse().ok())
            .expect("count");
        let mut offsets = Vec::new();
        for i in 0..n {
            let line = lines.next().expect("entry");
            assert_eq!(line.len() + 1, 20, "entry {i} is 20 bytes: {line:?}");
            if i == 0 {
                assert!(line.ends_with("f "));
                continue;
            }
            let off: usize = line[..10].parse().expect("offset");
            let head = format!("{i} 0 obj\n");
            assert!(
                pdf[off..].starts_with(head.as_bytes()),
                "object {i} at {off}"
            );
            offsets.push(off);
        }
        offsets
    }

    /// Every stream's data, inflated when compressed.
    fn streams(pdf: &[u8]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let mut at = 0;
        while let Some(i) = find(&pdf[at..], b">>\nstream\n") {
            let s = at + i + 10;
            let dict_start = pdf[..s].windows(2).rposition(|w| w == b"<<").expect("dict");
            let dict = String::from_utf8_lossy(&pdf[dict_start..s]);
            let len: usize = dict
                .split("/Length ")
                .nth(1)
                .and_then(|r| r.split([' ', '>']).next())
                .and_then(|v| v.parse().ok())
                .expect("length");
            let data = &pdf[s..s + len];
            assert!(pdf[s + len..].starts_with(b"\nendstream"));
            if dict.contains("/FlateDecode") {
                let mut v = Vec::new();
                ZlibDecoder::new(data)
                    .read_to_end(&mut v)
                    .expect("inflates");
                out.push(v);
            } else {
                out.push(data.to_vec());
            }
            at = s + len;
        }
        out
    }

    #[test]
    fn a_page_per_sheet_with_a_valid_xref() {
        let sheets = [sample::sheet(), sample::second()];
        let pdf = pdf(&sheets, &ExportOptions::default(), "Bracket (rev A)");
        assert!(pdf.starts_with(b"%PDF-1.7\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        assert_eq!(count(&pdf, b"/Type /Page /Parent"), 2);
        assert!(find(&pdf, b"/Count 2").is_some());
        assert!(find(&pdf, b"/Title (Bracket \\(rev A\\))").is_some());
        // A4 landscape in points, then the A5 sheet
        assert!(find(&pdf, b"/MediaBox [0 0 841.89 595.276]").is_some());
        assert!(find(&pdf, b"/MediaBox [0 0 595.276 419.528]").is_some());
        check_xref(&pdf);
    }

    #[test]
    fn text_is_embedded_and_maps_back_to_unicode() {
        let pdf = pdf(&[sample::sheet()], &ExportOptions::default(), "t");
        check_xref(&pdf);
        assert!(
            find(
                &pdf,
                b"/Subtype /Type0 /BaseFont /IBMPlexSans /Encoding /Identity-H"
            )
            .is_some()
        );
        assert!(find(&pdf, b"/CIDToGIDMap /Identity").is_some());
        let f = font();
        let all = streams(&pdf);
        let cmap = all
            .iter()
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .find(|s| s.contains("beginbfchar"))
            .expect("a ToUnicode CMap");
        for (ch, u) in [
            ('Ø', "00D8"),
            ('±', "00B1"),
            ('°', "00B0"),
            ('×', "00D7"),
            ('2', "0032"),
        ] {
            let entry = format!("<{:04X}> <{u}>", f.glyph_id(ch));
            assert!(cmap.contains(&entry), "{ch}: {entry} in\n{cmap}");
        }
        // the embedded font is the bundled one
        assert!(all.iter().any(|s| s.as_slice() == f.data()));
        let page = all
            .iter()
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .find(|s| s.contains(" cm\n"))
            .expect("page content");
        // horizontal, and turned to read upwards (still upright on paper
        // once the page's y flip applies)
        assert!(page.contains("BT /F1 1 Tf 7 0 0 -7 20 160 Tm <"), "{page}");
        assert!(
            page.contains("BT /F1 1 Tf 0 -5 -5 0 180 190 Tm <"),
            "{page}"
        );
        let o = format!("{:04X}", f.glyph_id('Ø'));
        assert!(page.contains(&format!("Tm <{o}")));
        // the widths are the layout's advances
        let o_width = num(f.advance(f.glyph_id('Ø')) * 1000.0, 3);
        let widths = String::from_utf8_lossy(&pdf)
            .split("/W [")
            .nth(1)
            .map(|s| s.to_string());
        assert!(
            widths.is_some_and(|w| w.contains(&o_width)),
            "Ø is {o_width} wide"
        );
        assert!(page.contains("[4.2 1.05] 0 d"));
        assert!(page.contains("f*\n"));
        assert!(
            page.contains(" c S\n") || page.contains(" c h S\n"),
            "arcs as Béziers"
        );
    }

    #[test]
    fn outlines_embed_no_font() {
        let opts = ExportOptions {
            text: TextMode::Outlines,
            monochrome: false,
            line_weights: false,
        };
        let pdf = pdf(&[sample::sheet()], &opts, "Ø");
        check_xref(&pdf);
        assert!(find(&pdf, b"/FontFile2").is_none());
        assert!(find(&pdf, b"/Title <FEFF00D8>").is_some());
        let page = String::from_utf8_lossy(&streams(&pdf)[0]).into_owned();
        assert!(!page.contains("Tj"));
        assert!(page.contains("0.776 0.157 0.157 rg"), "lost is red");
        assert!(page.contains("0.1 w") && !page.contains("0.5 w"));
    }

    #[test]
    fn writes_sample_files_to_look_at() {
        let dir = sample::out_dir();
        let sheets = [sample::sheet(), sample::second()];
        std::fs::write(
            dir.join("sample.pdf"),
            pdf(&sheets, &ExportOptions::default(), "Sample"),
        )
        .expect("write");
        let opts = ExportOptions {
            monochrome: false,
            text: TextMode::Outlines,
            line_weights: true,
        };
        std::fs::write(
            dir.join("sample-outlines.pdf"),
            pdf(&sheets, &opts, "Sample"),
        )
        .expect("write");
    }
}
