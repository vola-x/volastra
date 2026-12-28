//! A picture of a drawing's sheet for a script to look at: as it prints, at the size asked, whole or close up.

use super::app::{flag, may_write, path_arg};
use super::drawing::{drawing_of, sheet_arg, view_arg};
use super::*;
use crate::drawing_edit::DrawingId;
use cad_drawing::display::{Item, SheetDisplay};
use cad_drawing::export::{paper, paper_rgb};
use cad_drawing::geom::Bounds;
use cad_render::sheet::{SheetCamera, SheetLayer, SheetScene};

/// The sides of a picture, pixels: the longer asked, and the most it may be.
const SIZE: u64 = 2000;
const SIZES: std::ops::RangeInclusive<u64> = 64..=8192;

impl AppState {
    /// `sheet.picture`, its views drawn: written off the UI thread.
    pub(super) fn script_sheet_picture(
        &mut self,
        drawing: DrawingId,
        id: u64,
        args: &Value,
    ) -> Outcome {
        self.sheet_picture(drawing, id, args)
            .map_err(|why| (why.english(), None))
    }

    fn sheet_picture(
        &mut self,
        drawing: DrawingId,
        id: u64,
        args: &Value,
    ) -> Result<Value, super::Refusal> {
        let e = drawing_of(self, drawing).ok_or(super::Refusal::from("The drawing was closed"))?;
        let view = match args.get("view").filter(|v| !v.is_null()) {
            Some(_) => Some(view_arg(e, args, "view")?),
            None => None,
        };
        let sheet = match view.and_then(|v| e.drawing.view(v)) {
            Some(v) => v.sheet,
            None => sheet_arg(e, args, "sheet")?,
        };
        let s = e
            .drawing
            .sheet(sheet)
            .ok_or(super::Refusal::from("That sheet no longer exists"))?;
        let whole = Bounds::new([0.0, 0.0], s.size());
        let area = match (args.get("area").filter(|v| !v.is_null()), view) {
            (Some(v), _) => area_of(v)?,
            (None, Some(v)) => e
                .layout()
                .views
                .get(&v)
                .map(|i| i.bounds.inflate(20.0))
                .ok_or(super::Refusal::from("That view is not drawn yet"))?,
            (None, None) => whole,
        };
        let size = match args.get("size").filter(|v| !v.is_null()) {
            None => SIZE,
            Some(v) => v
                .as_u64()
                .filter(|n| SIZES.contains(n))
                .ok_or_else(|| format!("size is {} to {} pixels", SIZES.start(), SIZES.end()))?,
        };
        let path = match path_arg(args)? {
            Some(p) => {
                if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
                    return Err(super::Refusal::from("path ends .png"));
                }
                may_write(&p, args)?;
                p
            }
            None => {
                let dir = std::env::temp_dir().join(cad_brand::APP_ID);
                std::fs::create_dir_all(&dir)
                    .map_err(|e| format!("The picture has nowhere to go: {e}"))?;
                dir.join(format!("sheet-{}-{id}.png", std::process::id()))
            }
        };
        let monochrome = flag(args, "monochrome") == Some(true);
        let name = s.name.clone();
        let display = e
            .layout()
            .sheet(sheet)
            .cloned()
            .ok_or(super::Refusal::from(
                "That sheet is hidden, so it draws nothing: sheet.change hidden=false",
            ))?;
        let (pixels, dims) = {
            let z = area.size();
            let per_mm = size as f64 / z[0].max(z[1]).max(1e-6);
            let dims = [z[0], z[1]].map(|n| ((n * per_mm).round() as u32).max(1));
            (SheetCamera::new(area.center(), per_mm), dims)
        };
        // the GPU, off the window's thread
        let was = self.worker.script.replace(id);
        self.worker.submit_as(Task::Background, move |_| {
            let outcome = drawn(&display, &whole, &pixels, dims, monochrome)
                .and_then(|png| {
                    std::fs::write(&path, png)
                        .map_err(|e| format!("The picture could not be written: {e}"))
                })
                .map(|()| json!({ "path": path, "sheet": name, "size": dims }))
                .map_err(|why| (why, None));
            KernelReply::Script { id, outcome }
        });
        self.worker.script = was;
        Ok(Value::Null)
    }
}

fn area_of(v: &Value) -> Result<Bounds, String> {
    let n: Vec<f64> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_f64)
        .collect();
    match n.as_slice() {
        [a, b, c, d] if (a - c).abs() > 0.5 && (b - d).abs() > 0.5 => {
            Ok(Bounds::new([*a, *b], [*c, *d]))
        }
        _ => Err(
            "area is [x0, y0, x1, y1], two corners of it in mm from the sheet's top left".into(),
        ),
    }
}

/// The sheet's items as they print, drawn on white, as PNG.
fn drawn(
    sheet: &SheetDisplay,
    whole: &Bounds,
    camera: &SheetCamera,
    dims: [u32; 2],
    monochrome: bool,
) -> Result<Vec<u8>, String> {
    let sheet = paper(sheet);
    let mut layer = SheetLayer::new(1);
    // off the sheet is grey, the sheet white
    let white = [1.0, 1.0, 1.0, 1.0];
    let at = |p: [f64; 2]| p.map(|x| x as f32);
    layer.push_rect(at(whole.min), at(whole.max), white);
    let mut lines = SheetLayer::new(1);
    let color = |item: &Item| {
        let rgb = match item.color() {
            Some(c) if !monochrome => c,
            _ => paper_rgb(item.ink(), monochrome),
        };
        let [r, g, b] = rgb.map(|c| f32::from(c) / 255.0);
        Some([r, g, b, 1.0])
    };
    crate::drawing_canvas::push_items(&mut lines, sheet.items.iter(), [0.0, 0.0], &color, 0.0);
    let scene = SheetScene {
        layers: vec![layer, lines],
    };
    let off = cad_theme::Rgba::rgb(0.82, 0.82, 0.82);
    let mut px = cad_render::sheet_picture::sheet_pixels(&scene, camera, dims, off)
        .map_err(|e| e.to_string())?;
    // the templates' pictures, which the sheet renderer draws none of
    for item in &sheet.items {
        if let Item::Picture(p) = item {
            let (w, h) = (f64::from(dims[0]), f64::from(dims[1]));
            let a = camera.world_to_px(p.rect.min, w, h);
            let b = camera.world_to_px(p.rect.max, w, h);
            picture(&mut px, dims, a, b, &p.picture);
        }
    }
    let img = image::RgbaImage::from_raw(dims[0], dims[1], px)
        .ok_or("The picture of the sheet could not be created")?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// A picture into its box, each pixel the picture's nearest.
fn picture(
    px: &mut [u8],
    dims: [u32; 2],
    a: [f64; 2],
    b: [f64; 2],
    pic: &cad_drawing::picture::Picture,
) {
    let [pw, ph] = pic.size();
    let rgba = pic.rgba();
    let (w, h) = (b[0] - a[0], b[1] - a[1]);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let over = |from: f64, to: f64, most: u32| {
        (from.floor().max(0.0) as u32)..(to.ceil().clamp(0.0, f64::from(most)) as u32)
    };
    for y in over(a[1], b[1], dims[1]) {
        for x in over(a[0], b[0], dims[0]) {
            let u = ((f64::from(x) + 0.5 - a[0]) / w).clamp(0.0, 0.999_999);
            let v = ((f64::from(y) + 0.5 - a[1]) / h).clamp(0.0, 0.999_999);
            let (sx, sy) = ((u * f64::from(pw)) as usize, (v * f64::from(ph)) as usize);
            let from = (sy * pw as usize + sx) * 4;
            let to = ((y * dims[0] + x) * 4) as usize;
            let alpha = u32::from(rgba[from + 3]);
            for k in 0..3 {
                let (over, under) = (u32::from(rgba[from + k]), u32::from(px[to + k]));
                px[to + k] = ((over * alpha + under * (255 - alpha)) / 255) as u8;
            }
        }
    }
}
