//! A drawing's picture (the PDM's thumbnails): its first sheet as the export
//! sees it, drawn in ink on white,
//! fitted into a square, clear round it (as a part's, so it sits on any
//! theme). Drawn on the CPU from the sheet's display list
//! (strokes, and fills and text as their triangles): a thumbnail is small,
//! and so it draws with no window and no GPU (the outputs helper). No
//! GPUI.

use cad_drawing::display::{Item, SheetDisplay};
use cad_words::ui::sheet_thumbnail as words;

const PAPER: [u8; 4] = [255, 255, 255, 255];
const MARGIN: [u8; 4] = [0, 0, 0, 0];
const INK: [u8; 3] = [24, 24, 24];

struct Canvas {
    w: u32,
    h: u32,
    px: Vec<u8>,
}

impl Canvas {
    fn new(size: u32) -> Canvas {
        let mut px = Vec::with_capacity((size * size * 4) as usize);
        for _ in 0..size * size {
            px.extend_from_slice(&MARGIN);
        }
        Canvas {
            w: size,
            h: size,
            px,
        }
    }

    fn set(&mut self, x: i64, y: i64, c: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return;
        }
        let i = ((y as u32 * self.w + x as u32) * 4) as usize;
        self.px[i..i + 4].copy_from_slice(&c);
    }

    /// `c` laid over what is there, by its alpha.
    fn blend(&mut self, x: i64, y: i64, c: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 || c[3] == 0 {
            return;
        }
        let i = ((y as u32 * self.w + x as u32) * 4) as usize;
        let a = u32::from(c[3]);
        for (k, ck) in c.iter().take(3).enumerate() {
            let under = u32::from(self.px[i + k]);
            self.px[i + k] = ((u32::from(*ck) * a + under * (255 - a)) / 255) as u8;
        }
        self.px[i + 3] = self.px[i + 3].max(c[3]);
    }

    /// A picture into its box, each pixel the picture's nearest.
    fn picture(&mut self, a: [f64; 2], b: [f64; 2], pic: &cad_drawing::picture::Picture) {
        let [pw, ph] = pic.size();
        let rgba = pic.rgba();
        let (w, h) = (b[0] - a[0], b[1] - a[1]);
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        for y in a[1].floor() as i64..b[1].ceil() as i64 {
            for x in a[0].floor() as i64..b[0].ceil() as i64 {
                let u = ((x as f64 + 0.5 - a[0]) / w).clamp(0.0, 0.999_999);
                let v = ((y as f64 + 0.5 - a[1]) / h).clamp(0.0, 0.999_999);
                let (sx, sy) = ((u * pw as f64) as u32, (v * ph as f64) as u32);
                let i = ((sy * pw + sx) * 4) as usize;
                self.blend(x, y, [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]);
            }
        }
    }

    fn rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, c: [u8; 4]) {
        for y in y0.floor() as i64..y1.ceil() as i64 {
            for x in x0.floor() as i64..x1.ceil() as i64 {
                self.set(x, y, c);
            }
        }
    }

    /// A line `w` pixels thick, stamped along its length.
    fn line(&mut self, a: [f64; 2], b: [f64; 2], w: f64, c: [u8; 4]) {
        let d = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let steps = (d * 2.0).ceil().max(1.0) as usize;
        let r = (w / 2.0).max(0.5);
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let x = a[0] + (b[0] - a[0]) * t;
            let y = a[1] + (b[1] - a[1]) * t;
            self.rect(x - r + 0.5, y - r + 0.5, x + r + 0.5, y + r + 0.5, c);
        }
    }

    fn triangle(&mut self, p: [[f64; 2]; 3], c: [u8; 4]) {
        let minx = p.iter().map(|q| q[0]).fold(f64::MAX, f64::min).floor() as i64;
        let maxx = p.iter().map(|q| q[0]).fold(f64::MIN, f64::max).ceil() as i64;
        let miny = p.iter().map(|q| q[1]).fold(f64::MAX, f64::min).floor() as i64;
        let maxy = p.iter().map(|q| q[1]).fold(f64::MIN, f64::max).ceil() as i64;
        let edge = |a: [f64; 2], b: [f64; 2], x: f64, y: f64| {
            (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
        };
        let area = edge(p[0], p[1], p[2][0], p[2][1]);
        if area.abs() < 1e-12 {
            return;
        }
        for y in miny..=maxy {
            for x in minx..=maxx {
                let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
                let w0 = edge(p[1], p[2], cx, cy);
                let w1 = edge(p[2], p[0], cx, cy);
                let w2 = edge(p[0], p[1], cx, cy);
                let inside = if area > 0.0 {
                    w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0
                } else {
                    w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0
                };
                if inside {
                    self.set(x, y, c);
                }
            }
        }
    }
}

/// `sheet` fitted into `size` pixels square, as PNG.
pub fn sheet_png(sheet: &SheetDisplay, size: u32) -> Result<Vec<u8>, cad_words::Text> {
    let (w, h) = (sheet.size[0].max(1.0), sheet.size[1].max(1.0));
    if sheet.items.is_empty() {
        return Err(words::THE_DRAWINGS_SHEET_IS_EMPTY.into());
    }
    let mut cv = Canvas::new(size);
    let pad = size as f64 * 0.04;
    let scale = ((size as f64 - 2.0 * pad) / w).min((size as f64 - 2.0 * pad) / h);
    let ox = (size as f64 - w * scale) / 2.0;
    let oy = (size as f64 - h * scale) / 2.0;
    // paper millimetres to pixels (the display list is y down, as the page)
    let at = |p: [f64; 2]| [ox + p[0] * scale, oy + p[1] * scale];
    cv.rect(ox, oy, ox + w * scale, oy + h * scale, PAPER);
    let ink = |c: Option<[u8; 3]>| {
        let c = c.unwrap_or(INK);
        [c[0], c[1], c[2], 255]
    };
    for item in &sheet.items {
        match item {
            Item::Stroke(s) => {
                let c = ink(s.color);
                let width = (s.width * scale).max(1.0);
                for pair in s.points.windows(2) {
                    cv.line(at(pair[0]), at(pair[1]), width, c);
                }
            }
            Item::Fill(f) => {
                let c = ink(f.color);
                for t in cad_drawing::tess::fill(f) {
                    cv.triangle([at(t[0]), at(t[1]), at(t[2])], c);
                }
            }
            Item::Text(t) => {
                let c = ink(None);
                for tri in cad_drawing::tess::text(t) {
                    cv.triangle([at(tri[0]), at(tri[1]), at(tri[2])], c);
                }
            }
            // a format's logo, in its own colours
            Item::Picture(p) => cv.picture(at(p.rect.min), at(p.rect.max), &p.picture),
        }
    }
    let img =
        image::RgbaImage::from_raw(cv.w, cv.h, cv.px).ok_or(words::THE_PICTURE_DID_NOT_FIT)?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::{run, state};
    use serde_json::{Value, json};

    /// A drawing of the showcase's three views fills its sheet with ink on
    /// white, clear round it.
    #[test]
    fn a_sheet_is_drawn_fitted() {
        let mut s = state();
        run(&mut s, "drawing.new_from_part", Value::Null).unwrap();
        run(
            &mut s,
            "drawing.new_dialog",
            json!({ "views": "standard3" }),
        )
        .unwrap();
        run(&mut s, "drawing.create", Value::Null).unwrap();
        let sheet = s.drawing().unwrap().layout().sheets[0].clone();
        let png = sheet_png(&sheet, 256).unwrap();
        if let Ok(dir) = std::env::var("THUMBNAIL_OUT") {
            std::fs::write(std::path::Path::new(&dir).join("sheet.png"), &png).unwrap();
        }
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!((img.width(), img.height()), (256, 256));
        let count = |c: [u8; 4]| img.pixels().filter(|p| p.0 == c).count();
        assert!(count(PAPER) > 256 * 100, "the paper");
        assert_eq!(img.get_pixel(0, 0).0, MARGIN, "clear round the sheet");
        let inked = img
            .pixels()
            .filter(|p| p.0[0] < 128 && p.0[1] < 128 && p.0[2] < 128)
            .count();
        assert!(inked > 200, "lines drawn: {inked}");
    }
}
