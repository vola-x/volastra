//! A part's reference images: a
//! picture laid on a plane of the part to model over, as a sketch traces a
//! drawing or a photo. It builds nothing and nothing depends on it, so it is
//! no feature: the Outliner lists it, the part's file keeps it (and a copy
//! of its picture) beside the engine's objects, and each change is a step of
//! the part's Undo. A drawing, an assembly, an export and mass properties
//! know nothing of it.
//!
//! Where it lies is given as two corners, not a scale: X1 and X2 its left
//! and right edges, Y1 and Y2 its bottom and top, in millimetres from the
//! plane's origin along the plane's own axes. It follows its plane by name;
//! a plane deleted or behind the rollback bar leaves it undrawn until the
//! plane comes back or another is picked.

use crate::ids::ObjectName;
use cad_words::core::ref_images as words;
use serde::{Deserialize, Serialize};

/// An image's lasting number in its part.
pub type ImageId = u32;

/// A picture's number in its part: the file an image shows, kept apart
/// from the image so a picture replaced is a change Undo puts back.
pub type PictureId = u32;

/// One reference image.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefImage {
    pub id: ImageId,
    /// As the Outliner names it: its file's name without the extension.
    pub name: String,
    /// The plane it lies on, by its lasting name.
    pub plane: ObjectName,
    /// `[x1, y1, x2, y2]`: its left, bottom, right and top edges, mm from
    /// the plane's origin along its axes; `x1 < x2`, `y1 < y2`.
    pub rect: [f64; 4],
    /// Changing its width changes its height to keep the picture's
    /// proportions, and the other way round (`keep_aspect`).
    #[serde(default = "yes")]
    pub keep_aspect: bool,
    /// How much of what is behind it shows through: 1 none.
    #[serde(default = "one")]
    pub opacity: f64,
    /// The picture it shows.
    pub picture: PictureId,
    /// The picture's size in pixels, width and height: its proportions,
    /// known before the picture is read again.
    pub pixels: [u32; 2],
}

fn yes() -> bool {
    true
}

fn one() -> f64 {
    1.0
}

/// The farthest an edge reaches from its plane's origin, mm (10 km), as a
/// plane's own size reaches.
pub const FARTHEST: f64 = 1.0e7;

impl RefImage {
    /// The picture's width over its height.
    pub fn aspect(&self) -> f64 {
        aspect_of(self.pixels)
    }
}

/// A picture's width over its height; a picture with no height, square.
pub fn aspect_of(pixels: [u32; 2]) -> f64 {
    if pixels[0] == 0 || pixels[1] == 0 {
        1.0
    } else {
        f64::from(pixels[0]) / f64::from(pixels[1])
    }
}

/// Whether `r` is a rectangle an image can be drawn in: finite, within
/// reach, its edges in order.
pub fn sound(r: &[f64; 4]) -> bool {
    r.iter().all(|v| v.is_finite() && v.abs() <= FARTHEST) && r[0] < r[2] && r[1] < r[3]
}

/// Which of the four edges a value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    X1,
    Y1,
    X2,
    Y2,
}

impl Edge {
    pub const ALL: [Edge; 4] = [Edge::X1, Edge::Y1, Edge::X2, Edge::Y2];

    /// Its place in a rectangle `[x1, y1, x2, y2]`.
    pub fn index(self) -> usize {
        match self {
            Edge::X1 => 0,
            Edge::Y1 => 1,
            Edge::X2 => 2,
            Edge::Y2 => 3,
        }
    }
}

/// `r` with `edge` at `value`. With `keep_aspect`, the picture keeps its
/// proportions: a change to X1 or X2 moves the top edge (Y2), and a change
/// to Y1 or Y2 moves the right edge (X2). Refused, saying why, where the
/// rectangle would be empty or turned inside out.
pub fn with_edge(
    r: [f64; 4],
    edge: Edge,
    value: f64,
    keep_aspect: bool,
    aspect: f64,
) -> Result<[f64; 4], cad_words::Text> {
    let mut out = r;
    out[edge.index()] = value;
    let (w, h) = (out[2] - out[0], out[3] - out[1]);
    match edge {
        Edge::X1 | Edge::X2 if w <= 0.0 => {
            return Err(words::X2_MUST_BE_GREATER_THAN_X1.into());
        }
        Edge::Y1 | Edge::Y2 if h <= 0.0 => {
            return Err(words::Y2_MUST_BE_GREATER_THAN_Y1.into());
        }
        _ => {}
    }
    if keep_aspect && aspect > 0.0 {
        match edge {
            Edge::X1 | Edge::X2 => out[3] = out[1] + w / aspect,
            Edge::Y1 | Edge::Y2 => out[2] = out[0] + h * aspect,
        }
    }
    if !sound(&out) {
        return Err(words::THAT_PUTS_AN_EDGE_TOO_FAR.into());
    }
    Ok(out)
}

/// `r` made to keep the picture's proportions, its bottom-left corner and
/// its width kept: Maintain aspect ratio turned on.
pub fn kept_to_aspect(r: [f64; 4], aspect: f64) -> [f64; 4] {
    if aspect <= 0.0 {
        return r;
    }
    [r[0], r[1], r[2], r[1] + (r[2] - r[0]) / aspect]
}

/// A rectangle from a corner held at `fixed` and one dragged to `to`, never
/// narrower or lower than `min`; with `aspect`, the picture's proportions
/// kept, the drag's larger move deciding the size. The corners may cross:
/// the one dragged then lies on the other side.
pub fn dragged(fixed: [f64; 2], to: [f64; 2], min: f64, aspect: Option<f64>) -> [f64; 4] {
    let (mut dx, mut dy) = (to[0] - fixed[0], to[1] - fixed[1]);
    let sign = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
    let (sx, sy) = (sign(dx), sign(dy));
    let (mut w, mut h) = (dx.abs().max(min), dy.abs().max(min));
    if let Some(a) = aspect.filter(|a| *a > 0.0) {
        if w / a >= h {
            h = w / a;
        } else {
            w = h * a;
        }
    }
    dx = sx * w;
    dy = sy * h;
    let (x0, x1) = (fixed[0].min(fixed[0] + dx), fixed[0].max(fixed[0] + dx));
    let (y0, y1) = (fixed[1].min(fixed[1] + dy), fixed[1].max(fixed[1] + dy));
    [x0, y0, x1, y1]
}

/// A rectangle's corners in the order a plane's are drawn
/// (`overlays::rect_quad`): bottom-left, bottom-right, top-right, top-left.
pub fn corners(r: &[f64; 4]) -> [[f64; 2]; 4] {
    [[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]]
}

/// A part's reference images, in the order they were made.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RefImages {
    #[serde(default)]
    pub images: Vec<RefImage>,
    /// The next image's number.
    #[serde(default)]
    pub next: ImageId,
    /// The next picture's number.
    #[serde(default)]
    pub next_picture: PictureId,
}

impl RefImages {
    pub fn is_empty(&self) -> bool {
        self.images.is_empty()
    }

    pub fn get(&self, id: ImageId) -> Option<&RefImage> {
        self.images.iter().find(|i| i.id == id)
    }

    pub fn get_mut(&mut self, id: ImageId) -> Option<&mut RefImage> {
        self.images.iter_mut().find(|i| i.id == id)
    }

    /// A number for a new image.
    pub fn take_id(&mut self) -> ImageId {
        let id = self.next;
        self.next += 1;
        id
    }

    /// A number for a new picture.
    pub fn take_picture(&mut self) -> PictureId {
        let id = self.next_picture;
        self.next_picture += 1;
        id
    }

    /// An image put in, or put in place of the one with its number.
    pub fn put(&mut self, image: RefImage) {
        self.next = self.next.max(image.id + 1);
        self.next_picture = self.next_picture.max(image.picture + 1);
        match self.get_mut(image.id) {
            Some(i) => *i = image,
            None => self.images.push(image),
        }
    }

    /// The image with number `id` taken out; whether there was one.
    pub fn remove(&mut self, id: ImageId) -> bool {
        let before = self.images.len();
        self.images.retain(|i| i.id != id);
        self.images.len() != before
    }

    /// The pictures its images show.
    pub fn pictures(&self) -> std::collections::BTreeSet<PictureId> {
        self.images.iter().map(|i| i.picture).collect()
    }

    /// As read from a file: images whose edges are out of order or out of
    /// reach left out, numbers past every one in use, opacity within 0 to 1.
    pub fn tidy(mut self) -> RefImages {
        self.images.retain(|i| sound(&i.rect));
        for i in &mut self.images {
            i.opacity = if i.opacity.is_finite() {
                i.opacity.clamp(0.0, 1.0)
            } else {
                1.0
            };
        }
        let next = self.images.iter().map(|i| i.id + 1).max().unwrap_or(0);
        let pic = self.images.iter().map(|i| i.picture + 1).max().unwrap_or(0);
        self.next = self.next.max(next);
        self.next_picture = self.next_picture.max(pic);
        self
    }
}
