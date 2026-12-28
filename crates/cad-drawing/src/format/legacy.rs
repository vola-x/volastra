//! The built-in formats as they were drawn before they were definitions, kept only as the oracle the definitions are held
//! to: every paper, either way up, the same lines, cells and labels.

use super::builtin::field_names;
use crate::geom::{Bounds, P2};
use crate::standard::Projection;

pub struct Label {
    pub at: P2,
    pub text: String,
    pub height: f64,
}

pub struct Field {
    pub name: String,
    pub label: String,
    pub default: String,
    pub cell: Bounds,
    pub height: f64,
}

pub struct Format {
    pub border: Bounds,
    pub lines: Vec<[P2; 2]>,
    pub thick: Vec<[P2; 2]>,
    pub labels: Vec<Label>,
    pub fields: Vec<Field>,
    pub symbol: Option<(Bounds, Projection)>,
    pub title_block: Bounds,
}

/// Builds a built-in format for a sheet `size` (millimetres).
pub fn build(id: &str, size: P2, projection: Projection) -> Option<Format> {
    let ansi = match id {
        "iso" => false,
        "ansi" => true,
        _ => return None,
    };
    let [w, h] = size;
    // ISO 5457: a 20 mm filing margin on the left, 10 elsewhere; ANSI
    // Y14.1: half an inch all round.
    let (ml, m) = if ansi { (12.7, 12.7) } else { (20.0, 10.0) };
    let border = Bounds::new([ml, m], [w - m, h - m]);
    let mut lines = Vec::new();
    let mut labels = Vec::new();

    // Zones: about 50 mm each, numbers along the top and bottom, letters
    // down the sides, ticks from the border into the margin.
    let zw = border.size()[0];
    let zh = border.size()[1];
    let nx = ((zw / 50.0).round() as usize).max(2);
    let ny = ((zh / 50.0).round() as usize).max(2);
    let letters = b"ABCDEFGHJKLMNPRSTUVWXYZ";
    for i in 0..=nx {
        let x = border.min[0] + zw * i as f64 / nx as f64;
        if i > 0 && i < nx {
            lines.push([[x, border.min[1]], [x, border.min[1] - m * 0.5]]);
            lines.push([[x, border.max[1]], [x, border.max[1] + m * 0.5]]);
        }
        if i < nx {
            let cx = x + zw / nx as f64 / 2.0;
            for y in [border.min[1] - m * 0.5, border.max[1] + m * 0.5] {
                labels.push(Label {
                    at: [cx, y],
                    text: (i + 1).to_string(),
                    height: 2.5,
                });
            }
        }
    }
    for j in 0..=ny {
        let y = border.min[1] + zh * j as f64 / ny as f64;
        if j > 0 && j < ny {
            lines.push([[border.min[0], y], [border.min[0] - m * 0.5, y]]);
            lines.push([[border.max[0], y], [border.max[0] + m * 0.5, y]]);
        }
        if j < ny {
            let cy = y + zh / ny as f64 / 2.0;
            let l = (letters[j % letters.len()] as char).to_string();
            labels.push(Label {
                at: [border.min[0] - m * 0.5, cy],
                text: l.clone(),
                height: 2.5,
            });
            labels.push(Label {
                at: [border.max[0] + m * 0.5, cy],
                text: l,
                height: 2.5,
            });
        }
    }

    // The title block, bottom right: three rows, 180 mm wide (narrower
    // on small paper).
    let tw = 180.0f64.min(zw);
    let rows = [12.0, 10.0, 10.0];
    let th: f64 = rows.iter().sum();
    let x0 = border.max[0] - tw;
    let y0 = border.max[1] - th;
    let tb = Bounds::new([x0, y0], border.max);
    let thick = vec![
        [[x0, y0], [border.max[0], y0]],
        [[x0, y0], [x0, border.max[1]]],
    ];
    let names = field_names(id);
    let field = |i: usize| names[i];
    // (field index or symbol, width share of 180)
    let layout: [&[(Option<usize>, f64)]; 3] = [
        &[(Some(0), 110.0), (Some(1), 70.0)],
        &[
            (Some(2), 55.0),
            (Some(3), 25.0),
            (Some(4), 25.0),
            (Some(5), 25.0),
            (Some(6), 25.0),
            (None, 25.0),
        ],
        &[
            (Some(7), 35.0),
            (Some(8), 35.0),
            (Some(9), 35.0),
            (Some(10), 30.0),
            (Some(11), 45.0),
        ],
    ];
    let mut fields = Vec::new();
    let mut symbol = None;
    let k = tw / 180.0;
    let mut y = y0;
    for (r, row) in layout.iter().enumerate() {
        let rh = rows[r];
        if r > 0 {
            lines.push([[x0, y], [border.max[0], y]]);
        }
        let mut x = x0;
        for (c, (f, share)) in row.iter().enumerate() {
            let cw = share * k;
            if c > 0 {
                lines.push([[x, y], [x, y + rh]]);
            }
            let cell = Bounds::new([x, y], [x + cw, y + rh]);
            match f {
                Some(i) => {
                    let (name, label, default) = field(*i);
                    fields.push(Field {
                        name: name.into(),
                        label: label.into(),
                        default: default.into(),
                        cell,
                        height: if r == 0 { 3.5 } else { 2.5 },
                    });
                }
                None => symbol = Some((cell, projection)),
            }
            x += cw;
        }
        y += rh;
    }
    Some(Format {
        border,
        lines,
        thick,
        labels,
        fields,
        symbol,
        title_block: tb,
    })
}
