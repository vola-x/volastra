//! Reference images in the app (the model is
//! `cad_core::ref_images`): the Reference Image tool while it runs, the
//! pictures a part holds, read from their files and drawn, and what the
//! part's file keeps of them. GPUI-free; the app's side is
//! `app_ref_images.rs`, the panel and the Outliner's rows
//! `ref_image_view.rs`.
//!
//! The tool works on a copy of the image: the view draws the copy while the
//! panel is open, and the part's images change only at OK, one step of its
//! Undo, so a save while the panel is open writes the image as it was and
//! Cancel has nothing to put back.

use crate::value_field::ValueField;
use base64::Engine as _;
use cad_core::ids::ObjectName;
use cad_core::ref_images::{self, Edge, ImageId, PictureId, RefImage};
use cad_render::{ImagePixels, SceneImage};
use cad_words::ui::ref_images as words;
use glam::DVec3;
use std::sync::Arc;

/// The largest picture file a part takes, bytes: its file holds the
/// picture as text, a third larger, and the engine reads no message over
/// 64 MB.
pub const LARGEST_FILE: usize = 16 * 1024 * 1024;

/// The most a part's pictures come to together, bytes, for the same reason.
pub const LARGEST_ALL: usize = 40 * 1024 * 1024;

/// A picture a part holds: its file's name and bytes, kept as the file
/// was (as text); and once read, its pixels to draw.
#[derive(Clone, Debug)]
pub struct Picture {
    pub file_name: String,
    /// The file's bytes as text, as the part's file keeps them, made once.
    pub text: Arc<String>,
    pub pixels: Option<Arc<ImagePixels>>,
    /// Why it could not be read.
    pub failed: Option<cad_words::Text>,
}

/// A picture's file read and made ready to draw, on a thread of its own.
#[derive(Debug)]
pub struct Read {
    pub file_name: String,
    pub text: Arc<String>,
    pub pixels: Arc<ImagePixels>,
    /// Its size in pixels as the file has it (before it is made smaller to
    /// draw): its proportions.
    pub size: [u32; 2],
}

/// The picture in `bytes` (PNG or JPEG) made ready to draw: no side over
/// `ImagePixels::LARGEST`, its smaller levels made. Slow for a large photo:
/// off the UI thread.
pub fn read_picture(file_name: String, bytes: Vec<u8>) -> Result<Read, cad_words::Text> {
    use image::ImageDecoder as _;
    let unread =
        |e: image::ImageError| words::file_name_could_not_be_read(&e.to_string(), &file_name);
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|e| words::file_name_could_not_be_read_2(&e, &file_name))?
        .into_decoder()
        .map_err(unread)?;
    // a phone's photo says which way up it was taken: turned so
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = image::DynamicImage::from_decoder(decoder).map_err(unread)?;
    picture.apply_orientation(orientation);
    let size = [picture.width(), picture.height()];
    let largest = ImagePixels::LARGEST;
    let picture = if size[0] > largest || size[1] > largest {
        picture.resize(largest, largest, image::imageops::FilterType::Triangle)
    } else {
        picture
    };
    let rgba = picture.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    let pixels = ImagePixels::from_rgba(w, h, rgba.into_raw())
        .ok_or_else(|| words::file_name_has_no_pixels(&file_name))?;
    let text = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(Read {
        file_name,
        text: Arc::new(text),
        pixels: Arc::new(pixels),
        size,
    })
}

/// A picture as the part's file keeps it, read back: its text made bytes
/// again, then read as [`read_picture`] does.
pub fn read_kept(file_name: String, text: &str) -> Result<Read, cad_words::Text> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .map_err(|e| words::file_name_in_this_part_could(&e, &file_name))?;
    read_picture(file_name, bytes)
}

/// A file's name without its folder or extension: what an image is called.
pub fn stem(file_name: &str) -> String {
    std::path::Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_name)
        .to_owned()
}

/// What a picture is kept as in the part's file (`files`'s
/// `reference_pictures` section, by its number).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct KeptPicture {
    pub name: String,
    /// Its file's bytes, as base64.
    pub data: String,
}

/// Which value of the panel is typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Edge(Edge),
    Opacity,
}

impl Field {
    pub const ALL: [Field; 5] = [
        Field::Edge(Edge::X1),
        Field::Edge(Edge::Y1),
        Field::Edge(Edge::X2),
        Field::Edge(Edge::Y2),
        Field::Opacity,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Field::Edge(Edge::X1) => "x1",
            Field::Edge(Edge::Y1) => "y1",
            Field::Edge(Edge::X2) => "x2",
            Field::Edge(Edge::Y2) => "y2",
            Field::Opacity => "opacity",
        }
    }

    pub fn from_word(w: &str) -> Option<Field> {
        Field::ALL.into_iter().find(|f| f.word() == w)
    }

    pub fn label(self) -> &'static str {
        match self {
            Field::Edge(Edge::X1) => "X1",
            Field::Edge(Edge::Y1) => "Y1",
            Field::Edge(Edge::X2) => "X2",
            Field::Edge(Edge::Y2) => "Y2",
            Field::Opacity => words::OPACITY.text(),
        }
    }

    /// What its value is: a length, or a percentage.
    pub fn kind(self) -> cad_core::expr::Kind {
        match self {
            Field::Edge(_) => cad_core::expr::Kind::Length,
            Field::Opacity => cad_core::expr::Kind::Number,
        }
    }

    /// The next field Tab goes to, round again after the last.
    pub fn next(self) -> Field {
        let i = Field::ALL.iter().position(|f| *f == self).unwrap_or(0);
        Field::ALL[(i + 1) % Field::ALL.len()]
    }
}

/// The Reference Image tool, while it runs.
#[derive(Clone, Debug)]
pub struct RefImageTool {
    /// The image opened to change, by its number; none for a new one.
    pub editing: Option<ImageId>,
    /// Open only to look at: its part cannot be changed here.
    pub viewing: bool,
    /// The plane it lies on; none until one is picked.
    pub plane: Option<ObjectName>,
    /// The picture it shows; none until one is chosen.
    pub picture: Option<PictureId>,
    pub pixels: [u32; 2],
    pub name: String,
    pub rect: [f64; 4],
    pub keep_aspect: bool,
    pub opacity: f64,
    /// Clicks on a plane go into the plane's box: while it has none, or a
    /// click on the box sent them there.
    pub picking_plane: bool,
    /// A picture's file being read: the picture's number and the file's
    /// name.
    pub reading: Option<(PictureId, String)>,
    /// The values the user entered, typed or dragged, by their ids (the
    /// contract's, `cad_tools::REFERENCE_IMAGE`): what Show Me How sees
    /// done, the edges the picture's coming moved not among them.
    pub entered: std::collections::BTreeSet<&'static str>,
    /// The value typed, and which.
    pub field: Field,
    pub entry: Option<ValueField>,
    pub error: Option<cad_words::Text>,
}

impl RefImageTool {
    /// A new image, on `plane` where one was selected.
    pub fn new(plane: Option<ObjectName>) -> Self {
        Self {
            editing: None,
            viewing: false,
            picking_plane: plane.is_none(),
            plane,
            picture: None,
            pixels: [0, 0],
            name: String::new(),
            rect: [-50.0, -50.0, 50.0, 50.0],
            keep_aspect: true,
            opacity: 1.0,
            reading: None,
            entered: Default::default(),
            field: Field::Edge(Edge::X1),
            entry: None,
            error: None,
        }
    }

    /// The tool opened on `image`, to change it.
    pub fn editing(image: &RefImage) -> Self {
        Self {
            editing: Some(image.id),
            viewing: false,
            plane: Some(image.plane.clone()),
            picture: Some(image.picture),
            pixels: image.pixels,
            name: image.name.clone(),
            rect: image.rect,
            keep_aspect: image.keep_aspect,
            opacity: image.opacity,
            picking_plane: false,
            reading: None,
            entered: Default::default(),
            field: Field::Edge(Edge::X1),
            entry: None,
            error: None,
        }
    }

    pub fn title(&self) -> String {
        match self.editing {
            Some(_) if !self.name.is_empty() => self.name.clone(),
            _ => words::REFERENCE_IMAGE.text().into(),
        }
    }

    pub fn aspect(&self) -> f64 {
        ref_images::aspect_of(self.pixels)
    }

    /// What OK waits for, in words; none once it has a plane and a picture.
    pub fn ok_waits(&self) -> Option<cad_words::Msg> {
        if self.reading.is_some() {
            return Some(words::THE_PICTURE_IS_STILL_BEING_READ);
        }
        match (&self.plane, self.picture) {
            (None, _) => Some(words::PICK_A_PLANE_FIRST),
            (_, None) => Some(words::CHOOSE_AN_IMAGE_FIRST),
            _ => None,
        }
    }

    /// A value of it as it reads now.
    pub fn value(&self, f: Field) -> f64 {
        match f {
            Field::Edge(e) => self.rect[e.index()],
            Field::Opacity => self.opacity * 100.0,
        }
    }

    /// A value typed made so; why not, in words.
    pub fn set(&mut self, f: Field, v: f64) -> Result<(), cad_words::Text> {
        match f {
            Field::Edge(e) => {
                self.rect =
                    ref_images::with_edge(self.rect, e, v, self.keep_aspect, self.aspect())?;
            }
            Field::Opacity => {
                if !(0.0..=100.0).contains(&v) {
                    return Err(words::OPACITY_IS_A_PERCENTAGE_FROM_0.into());
                }
                self.opacity = v / 100.0;
            }
        }
        self.entered.insert(f.word());
        Ok(())
    }

    /// Maintain aspect ratio turned on or off; turned on, its height made to
    /// suit its width.
    pub fn toggle_aspect(&mut self) {
        self.keep_aspect = !self.keep_aspect;
        if self.keep_aspect && self.picture.is_some() {
            self.rect = ref_images::kept_to_aspect(self.rect, self.aspect());
        }
    }

    /// A picture read for it: shown at its own proportions, as large as
    /// fits `room` (the plane as drawn, in its axes) and centred on the
    /// plane's origin, unless it had a picture already, whose place it
    /// takes, its proportions kept where Maintain aspect ratio says so.
    pub fn take_picture(&mut self, picture: PictureId, size: [u32; 2], name: &str, room: [f64; 4]) {
        let had = self.picture.is_some();
        self.picture = Some(picture);
        self.pixels = size;
        self.name = stem(name);
        let aspect = self.aspect();
        if had {
            if self.keep_aspect {
                self.rect = ref_images::kept_to_aspect(self.rect, aspect);
            }
            return;
        }
        let (rw, rh) = ((room[2] - room[0]).abs(), (room[3] - room[1]).abs());
        let (rw, rh) = (rw.max(1.0), rh.max(1.0));
        let (w, h) = if rw / rh > aspect {
            (rh * aspect, rh)
        } else {
            (rw, rw / aspect)
        };
        self.rect = [-w / 2.0, -h / 2.0, w / 2.0, h / 2.0];
    }

    /// The image it makes, numbered `id`; none while it waits for a plane
    /// or a picture.
    pub fn image(&self, id: ImageId) -> Option<RefImage> {
        Some(RefImage {
            id,
            name: if self.name.is_empty() {
                words::REFERENCE_IMAGE.text().into()
            } else {
                self.name.clone()
            },
            plane: self.plane.clone()?,
            rect: self.rect,
            keep_aspect: self.keep_aspect,
            opacity: self.opacity,
            picture: self.picture?,
            pixels: self.pixels,
        })
    }
}

impl RefImageTool {
    /// Its edges dragged to `rect`: those that moved are entered.
    pub fn drag_to(&mut self, rect: [f64; 4]) {
        for e in Edge::ALL {
            if (rect[e.index()] - self.rect[e.index()]).abs() > 1e-9 {
                self.entered.insert(Field::Edge(e).word());
            }
        }
        self.rect = rect;
    }
}

/// A corner of the image the tool shows, held in the view: the corner
/// dragged (`ref_images::corners`' order) and the opposite one, held, in the
/// plane's axes.
#[derive(Clone, Debug, PartialEq)]
pub struct CornerDrag {
    pub corner: usize,
    pub fixed: [f64; 2],
}

/// Where an image's rectangle lies in the model: its corners, bottom-left,
/// bottom-right, top-right, top-left, on a plane of frame
/// `[origin, x, y, normal]`.
pub fn quad(frame: &[DVec3; 4], rect: &[f64; 4]) -> [DVec3; 4] {
    ref_images::corners(rect).map(|[u, v]| frame[0] + frame[1] * u + frame[2] * v)
}

/// The view's picture of an image: `key` the image's, `picture` its
/// picture's, each for this document.
pub fn scene_image(
    key: u64,
    picture: u64,
    pixels: Arc<ImagePixels>,
    frame: &[DVec3; 4],
    rect: &[f64; 4],
    opacity: f64,
) -> SceneImage {
    SceneImage {
        key,
        picture,
        pixels,
        corners: quad(frame, rect).map(|p| p.as_vec3().to_array()),
        opacity: opacity as f32,
    }
}
