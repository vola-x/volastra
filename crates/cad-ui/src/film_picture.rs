//! One picture of a film (`film`): the windows on its screen,
//! back to front, each at its place with its shadow, round corners and
//! traffic lights, which the system draws and a window read back is without.
//! A window that fills the screen is the picture as it is.

use crate::tab_drag::Rect;
use image::RgbaImage;
use std::sync::Arc;

/// A window's corner, its shadow's reach and how far it falls, logical pixels.
const CORNER: f32 = 14.0;
const REACH: f32 = 46.0;
const FALL: f32 = 14.0;
/// How dark the shadow is at the window's edge.
const DARK: f32 = 0.34;

/// The traffic lights: across, apart, the first one's middle, as macOS has
/// them, and the colours macOS gives them, the front window's and another's.
const LIGHT: f32 = 14.0;
const LIGHTS_APART: f32 = 23.0;
const LIGHTS_X: f32 = 21.0;
const LIGHTS: [[f32; 3]; 3] = [[255., 95., 87.], [254., 188., 46.], [40., 200., 64.]];
const LIGHTS_OFF: [[f32; 3]; 3] = [[206., 204., 200.]; 3];

pub(crate) struct Layer {
    pub(crate) picture: Arc<RgbaImage>,
    /// Logical pixels.
    pub(crate) at: Rect,
    pub(crate) alpha: f32,
    pub(crate) front: bool,
    /// How much of its corners and traffic lights shows: none where it fills
    /// what the camera sees, as a window does full screen.
    pub(crate) dress: f32,
}

/// How far (px) a point is outside a box with round corners; below 0 inside.
fn outside(x: f32, y: f32, at: Rect, round: f32) -> f32 {
    let (hw, hh) = (at.w / 2.0, at.h / 2.0);
    let dx = (x - at.x - hw).abs() - hw + round;
    let dy = (y - at.y - hh).abs() - hh + round;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - round
}

fn mix(under: &mut [u8], over: [f32; 3], a: f32) {
    for (u, o) in under.iter_mut().zip(over) {
        *u = (f32::from(*u) + (o - f32::from(*u)) * a).round() as u8;
    }
}

/// The picture of `size` device pixels, `scale` of them a logical one;
/// `lights` is how far down a window their middle is.
pub(crate) fn compose(
    size: (u32, u32),
    scale: f32,
    ground: [u8; 3],
    lights: f32,
    layers: &[Layer],
) -> Arc<Vec<u8>> {
    // the last to fill the screen hides what is behind it
    if let Some(l) = layers.last()
        && l.alpha >= 1.0
        && (l.at.x, l.at.y) == (0.0, 0.0)
        && l.picture.dimensions() == size
    {
        return Arc::new(l.picture.as_raw().clone());
    }
    let wide = size.0 as usize * 4;
    let mut out = vec![255u8; wide * size.1 as usize];
    let jobs = 8;
    let rows = (size.1 as usize).div_ceil(jobs);
    std::thread::scope(|s| {
        for (i, band) in out.chunks_mut(rows * wide).enumerate() {
            s.spawn(move || {
                for (j, row) in band.chunks_exact_mut(wide).enumerate() {
                    for p in row.chunks_exact_mut(4) {
                        p[..3].copy_from_slice(&ground);
                    }
                    for l in layers {
                        lay(row, i * rows + j, scale, lights, l);
                    }
                }
            });
        }
    });
    Arc::new(out)
}

/// Row `y` of one window over what is behind it.
fn lay(row: &mut [u8], y: usize, scale: f32, lights: f32, l: &Layer) {
    let at = Rect::new(
        (l.at.x * scale).round(),
        (l.at.y * scale).round(),
        l.picture.width() as f32,
        l.picture.height() as f32,
    );
    let (corner, reach, fall) = (CORNER * scale * l.dress, REACH * scale, FALL * scale);
    let n = (row.len() / 4) as f32;
    let fy = y as f32 + 0.5;
    if fy < at.y - reach || fy > at.y + at.h + reach + fall {
        return;
    }
    let inside = fy > at.y && fy < at.y + at.h;
    // between the corners' rows the window is whole from edge to edge
    let whole = fy > at.y + corner && fy < at.y + at.h - corner;
    let shadow = Rect::new(at.x, at.y + fall, at.w, at.h);
    let mut shade = |from: f32, to: f32| {
        for x in from.clamp(0.0, n) as usize..to.clamp(0.0, n) as usize {
            let d = outside(x as f32 + 0.5, fy, shadow, corner).max(0.0);
            let a = DARK * (1.0 - (d / reach).min(1.0)).powi(3);
            if a > 0.0 {
                mix(&mut row[x * 4..x * 4 + 3], [0.0; 3], a * l.alpha);
            }
        }
    };
    if whole {
        shade(at.x - reach, at.x);
        shade(at.x + at.w, at.x + at.w + reach);
    } else {
        shade(at.x - reach, at.x + at.w + reach);
    }
    if !inside {
        return;
    }
    let py = (fy - at.y) as usize;
    let from = at.x.clamp(0.0, n) as usize;
    let to = (at.x + at.w).clamp(0.0, n) as usize;
    if from >= to {
        return;
    }
    let skip = (from as f32 - at.x) as usize;
    let wide = l.picture.width() as usize * 4;
    let own = &l.picture.as_raw()[py * wide..(py + 1) * wide];
    let own = &own[skip * 4..(skip + to - from) * 4];
    if whole && l.alpha >= 1.0 {
        row[from * 4..to * 4].copy_from_slice(own);
    } else {
        for (k, p) in own.chunks_exact(4).enumerate() {
            let x = from + k;
            let d = outside(x as f32 + 0.5, fy, at, corner);
            let a = (0.5 - d).clamp(0.0, 1.0) * l.alpha;
            let own = [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])];
            mix(&mut row[x * 4..x * 4 + 3], own, a);
        }
    }
    let r = LIGHT * scale / 2.0;
    let cy = at.y + lights * scale;
    if l.dress <= 0.0 || (fy - cy).abs() > r + 1.0 {
        return;
    }
    for (k, colour) in (if l.front { LIGHTS } else { LIGHTS_OFF })
        .into_iter()
        .enumerate()
    {
        let cx = at.x + (LIGHTS_X + LIGHTS_APART * k as f32) * scale;
        for x in (cx - r - 1.0).clamp(0.0, n) as usize..(cx + r + 1.0).clamp(0.0, n) as usize {
            let a = (r + 0.5 - (x as f32 + 0.5 - cx).hypot(fy - cy)).clamp(0.0, 1.0);
            mix(&mut row[x * 4..x * 4 + 3], colour, a * l.alpha * l.dress);
        }
    }
}
