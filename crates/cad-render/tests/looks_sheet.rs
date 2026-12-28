//! Every built-in material and finish, and every matcap, as their chips,
//! on one sheet: `CAD_LOOKS_SHEET=out.png cargo test -p
//! cad-render --test looks_sheet` writes it, to look at when the
//! shading changes. Without the variable it only checks
//! the sheet can be made.

use cad_core::materials::Library;
use cad_render::looks::{LookParams, Matcap, sphere_rgba};

#[test]
fn look_sheet() {
    let size = 96u32;
    let lib = Library::builtin();
    let mut rows: Vec<Vec<Vec<u8>>> = vec![
        lib.materials
            .iter()
            .map(|m| sphere_rgba(&LookParams::from_look(&m.look), size))
            .collect(),
        lib.finishes
            .iter()
            .map(|f| sphere_rgba(&LookParams::from_look(&f.look), size))
            .collect(),
    ];
    rows.push(
        Matcap::ALL
            .iter()
            .map(|m| cad_render::looks::sphere_with(size, |n| m.color(n)))
            .collect(),
    );
    let cols = rows.iter().map(Vec::len).max().unwrap_or(1) as u32;
    let (w, h) = (cols * (size + 8) + 8, rows.len() as u32 * (size + 8) + 8);
    let mut sheet = image::RgbaImage::from_pixel(w, h, image::Rgba([0x1e, 0x1f, 0x24, 255]));
    for (r, row) in rows.iter().enumerate() {
        for (c, px) in row.iter().enumerate() {
            let (ox, oy) = (8 + c as u32 * (size + 8), 8 + r as u32 * (size + 8));
            for y in 0..size {
                for x in 0..size {
                    let i = ((y * size + x) * 4) as usize;
                    let a = px[i + 3] as f32 / 255.0;
                    let dst = sheet.get_pixel_mut(ox + x, oy + y);
                    for k in 0..3 {
                        dst[k] = (px[i + k] as f32 * a + dst[k] as f32 * (1.0 - a)) as u8;
                    }
                }
            }
        }
    }
    if let Ok(path) = std::env::var("CAD_LOOKS_SHEET") {
        sheet.save(path).unwrap();
    }
}
