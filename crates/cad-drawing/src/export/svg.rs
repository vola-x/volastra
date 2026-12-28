//! SVG: one sheet per file at true size (width and height in mm, the
//! view box in mm, so one user unit is one paper millimetre and the
//! display list's coordinates go in unchanged, y down as SVG's is).
//!
//! Circles and arcs that are exact are written as `<circle>` and `A`
//! commands, so the file holds real curves; text is `<text>` with every
//! glyph's position given, so a reader that kerns or substitutes a font
//! still puts each glyph where the screen did.

use super::{ExportOptions, OUTLINE_TOL, TextMode, dash_pattern, item_rgb, num, stroke_width};
use crate::display::{Exact, Fill, FillRule, Item, SheetDisplay, Stroke, Text};
use crate::geom::{self, P2};
use crate::text::{FONT_FAMILY, font};
use std::fmt::Write;

/// Decimals of coordinates: a tenth of a micrometre.
const D: usize = 4;

/// One sheet as an SVG document.
pub fn svg(sheet: &SheetDisplay, opts: &ExportOptions) -> String {
    let paper = super::paper(sheet);
    let sheet = paper.as_ref();
    let [w, h] = sheet.size;
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    // `fmt::Write` for a String cannot fail; the results are ignored below.
    // a picture's href is xlink's in SVG 1.1
    let xlink = if sheet.items.iter().any(|i| matches!(i, Item::Picture(_))) {
        " xmlns:xlink=\"http://www.w3.org/1999/xlink\""
    } else {
        ""
    };
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\"{xlink} version=\"1.1\" width=\"{}mm\" height=\"{}mm\" viewBox=\"0 0 {} {}\">",
        num(w, D),
        num(h, D),
        num(w, D),
        num(h, D)
    );
    let _ = writeln!(out, "<title>{}</title>", escape(&sheet.name));
    let has_text = sheet.items.iter().any(|i| matches!(i, Item::Text(_)));
    if has_text && opts.text == TextMode::Embedded {
        // The whole font, not a subset: the file stays editable with any
        // glyph, and subsetting is a font tool we do not have.
        let _ = writeln!(
            out,
            "<defs><style>@font-face{{font-family:\"{FONT_FAMILY}\";src:url(data:font/ttf;base64,{}) format(\"truetype\");}}</style></defs>",
            super::base64(font().data())
        );
    }
    // The paper: a reader's background (often transparent or grey) must
    // not show through.
    let _ = writeln!(
        out,
        "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" fill=\"#ffffff\"/>",
        num(w, D),
        num(h, D)
    );
    for item in &sheet.items {
        match item {
            Item::Stroke(s) => stroke(&mut out, s, opts),
            Item::Fill(f) => fill(&mut out, f, opts),
            Item::Text(t) => text(&mut out, t, opts),
            Item::Picture(p) => {
                let r = p.rect;
                let _ = writeln!(
                    out,
                    "<image x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" xlink:href=\"data:image/png;base64,{}\"/>",
                    num(r.min[0], D),
                    num(r.min[1], D),
                    num(r.max[0] - r.min[0], D),
                    num(r.max[1] - r.min[1], D),
                    p.picture.to_base64()
                );
            }
        }
    }
    out.push_str("</svg>\n");
    out
}

fn color(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn pt(p: P2) -> String {
    format!("{} {}", num(p[0], D), num(p[1], D))
}

fn stroke(out: &mut String, s: &Stroke, opts: &ExportOptions) {
    if s.points.len() < 2 && s.exact.is_none() {
        return;
    }
    let dash = dash_pattern(s);
    // Dashes stop exactly where the pattern says (butt caps, as the screen
    // draws them); continuous lines end round, so polylines and arcs meet.
    let cap = if dash.is_some() { "butt" } else { "round" };
    let mut attrs = format!(
        "fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"round\"",
        color(item_rgb(s.color, s.ink, opts.monochrome)),
        num(stroke_width(s, opts), D)
    );
    if let Some(d) = dash {
        let list: Vec<String> = d.iter().map(|v| num(*v, D)).collect();
        let _ = write!(attrs, " stroke-dasharray=\"{}\"", list.join(" "));
    }
    match s.exact {
        Some(Exact::Circle { center, radius }) => {
            let _ = writeln!(
                out,
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" {attrs}/>",
                num(center[0], D),
                num(center[1], D),
                num(radius, D)
            );
        }
        Some(Exact::Arc {
            center,
            radius,
            start,
            sweep,
        }) => {
            let _ = writeln!(
                out,
                "<path d=\"{}\" {attrs}/>",
                arc_path(center, radius, start, sweep)
            );
        }
        None => {
            let mut d = String::new();
            for (i, p) in s.points.iter().enumerate() {
                let _ = write!(d, "{}{}", if i == 0 { "M" } else { " L" }, pt(*p));
            }
            if super::is_closed(&s.points) {
                // close the joint instead of leaving two caps there
                d.truncate(d.rfind(" L").unwrap_or(d.len()));
                d.push_str(" Z");
            }
            let _ = writeln!(out, "<path d=\"{d}\" {attrs}/>");
        }
    }
}

/// An arc as path commands. SVG's sweep flag 1 is "positive angle
/// direction", which in SVG's y-down frame is the display list's positive
/// sweep (clockwise as the sheet is seen). One `A` cannot draw a full
/// turn, so an arc of more than half a turn is split in two.
fn arc_path(center: P2, radius: f64, start: f64, sweep: f64) -> String {
    let flag = if sweep >= 0.0 { 1 } else { 0 };
    let r = num(radius, D);
    let mut d = format!("M{}", pt(geom::polar(center, radius, start)));
    let pieces = if sweep.abs() > std::f64::consts::PI {
        2
    } else {
        1
    };
    for i in 1..=pieces {
        let end = geom::polar(center, radius, start + sweep * i as f64 / pieces as f64);
        let _ = write!(d, " A{r} {r} 0 0 {flag} {}", pt(end));
    }
    d
}

fn rings_path(rings: &[Vec<P2>]) -> String {
    let mut d = String::new();
    for ring in rings.iter().filter(|r| r.len() >= 3) {
        for (i, p) in ring.iter().enumerate() {
            let _ = write!(d, "{}{}", if i == 0 { "M" } else { "L" }, pt(*p));
        }
        d.push('Z');
    }
    d
}

fn fill(out: &mut String, f: &Fill, opts: &ExportOptions) {
    let d = rings_path(&f.rings);
    if d.is_empty() {
        return;
    }
    let rule = match f.rule {
        FillRule::NonZero => "nonzero",
        FillRule::EvenOdd => "evenodd",
    };
    let _ = writeln!(
        out,
        "<path d=\"{d}\" fill=\"{}\" fill-rule=\"{rule}\"/>",
        color(item_rgb(f.color, f.ink, opts.monochrome))
    );
}

fn text(out: &mut String, t: &Text, opts: &ExportOptions) {
    if t.text.is_empty() {
        return;
    }
    let fill = color(item_rgb(t.color, t.ink, opts.monochrome));
    match opts.text {
        TextMode::Outlines => {
            let d = rings_path(&font().outline(t, OUTLINE_TOL));
            if !d.is_empty() {
                let _ = writeln!(
                    out,
                    "<path d=\"{d}\" fill=\"{fill}\" fill-rule=\"nonzero\"/>"
                );
            }
        }
        TextMode::Embedded => {
            // The run's own frame: x along the baseline, y down the
            // glyphs (SVG text's y is down), so a rotation alone places
            // it. Each character gets its x from the layout's advances.
            let angle = t.dir[1].atan2(t.dir[0]).to_degrees();
            let mut xs = Vec::new();
            let mut x = 0.0;
            for g in font().glyphs(&t.text) {
                xs.push(num(x * t.size, D));
                x += g.advance;
            }
            let _ = writeln!(
                out,
                "<text xml:space=\"preserve\" transform=\"translate({} {}) rotate({})\" x=\"{}\" y=\"0\" font-family=\"'{FONT_FAMILY}', sans-serif\" font-size=\"{}\" style=\"font-kerning:none\" fill=\"{fill}\">{}</text>",
                num(t.origin[0], D),
                num(t.origin[1], D),
                num(angle, 6),
                xs.join(" "),
                num(t.size, D),
                escape(&t.text)
            );
        }
    }
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // characters XML 1.0 cannot hold at all
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::sample;

    /// Element names in document order, checking that every tag closes in
    /// order (a tiny XML well-formedness check: no parser dependency).
    fn tags(xml: &str) -> Vec<String> {
        let mut stack: Vec<String> = Vec::new();
        let mut seen = Vec::new();
        let mut rest = xml;
        while let Some(i) = rest.find('<') {
            rest = &rest[i + 1..];
            let end = rest.find('>').expect("tag closes");
            let tag = &rest[..end];
            rest = &rest[end + 1..];
            if tag.starts_with('?') || tag.starts_with('!') {
                continue;
            }
            if let Some(name) = tag.strip_prefix('/') {
                assert_eq!(stack.pop().as_deref(), Some(name), "unbalanced </{name}>");
                continue;
            }
            let name = tag.split([' ', '/', '\n']).next().unwrap_or("").to_string();
            seen.push(name.clone());
            if !tag.ends_with('/') {
                stack.push(name);
            }
        }
        assert!(stack.is_empty(), "unclosed {stack:?}");
        seen
    }

    #[test]
    fn writes_the_sheet_at_true_size_with_real_curves() {
        let s = svg(&sample::sheet(), &ExportOptions::default());
        let names = tags(&s);
        assert_eq!(names[0], "svg");
        assert!(s.contains("width=\"297mm\" height=\"210mm\" viewBox=\"0 0 297 210\""));
        assert!(names.iter().filter(|n| *n == "text").count() == 3);
        assert!(s.contains("<circle cx=\"80\" cy=\"100\" r=\"20\""));
        // the quarter from east to south: sweep flag 1 (clockwise on paper)
        assert!(s.contains("M180 100 A30 30 0 0 1 150 130"), "{s}");
        assert!(s.contains("stroke-dasharray=\"4.2 1.05\""));
        assert!(s.contains("stroke-dasharray=\"6 0.75 0.125 0.75\""));
        assert!(s.contains("fill-rule=\"evenodd\""));
        assert!(
            s.contains("@font-face{font-family:\"IBM Plex Sans\";src:url(data:font/ttf;base64,")
        );
        assert!(s.contains(">Ø20 ±0.1° &amp; &lt;R5&gt;</text>"));
        assert!(
            s.contains("rotate(-90)"),
            "the upward run turns a quarter anticlockwise"
        );
        // monochrome: nothing but black ink on the white paper
        for c in ["#123a8c", "#c62828", "#404040"] {
            assert!(!s.contains(c));
        }
    }

    #[test]
    fn options_change_colour_weight_and_text() {
        let opts = ExportOptions {
            monochrome: false,
            text: TextMode::Outlines,
            line_weights: false,
        };
        let s = svg(&sample::sheet(), &opts);
        tags(&s);
        assert!(!s.contains("<text") && !s.contains("@font-face"));
        assert!(
            s.contains("fill=\"#c62828\" fill-rule=\"evenodd\""),
            "lost is red"
        );
        assert!(
            s.contains("fill=\"#123a8c\" fill-rule=\"nonzero\""),
            "annotations dark blue"
        );
        assert!(!s.contains("stroke-width=\"0.5\"") && s.contains("stroke-width=\"0.1\""));
    }

    #[test]
    fn large_arcs_split_and_negative_sweeps_flip() {
        let d = arc_path([0.0, 0.0], 1.0, 0.0, -1.5 * std::f64::consts::PI);
        assert_eq!(d.matches(" A").count(), 2);
        assert!(d.contains(" 0 0 0 "));
    }

    #[test]
    fn writes_sample_files_to_look_at() {
        let dir = sample::out_dir();
        let sheet = sample::sheet();
        std::fs::write(
            dir.join("sample.svg"),
            svg(&sheet, &ExportOptions::default()),
        )
        .expect("write");
        let opts = ExportOptions {
            monochrome: false,
            text: TextMode::Outlines,
            line_weights: true,
        };
        std::fs::write(dir.join("sample-outlines.svg"), svg(&sheet, &opts)).expect("write");
    }
}
