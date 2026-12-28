//! Raster pictures on a sheet: a logo in a sheet template's title block. A picture is kept as the PNG it was read from, so a
//! format file and a drawing carry the bytes the user gave, and decoded
//! once into RGBA for whatever draws it (the PDF writes its pixels, the
//! SVG its PNG). Shared behind an `Arc`: the editor's undo keeps whole
//! drawings, and a drawing holding a logo must stay cheap to copy.
//!
//! Only PNG: it is lossless, carries transparency, and its decoder is in
//! the tree already (`image`, the harness's). A JPEG is refused with what
//! to do instead.

use cad_words::drawing::picture as words;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;

/// A picture's file may be this large at most, bytes: a logo is a few
/// tens of kilobytes; more is a photograph pasted by mistake, and every
/// drawing linking the format would carry it.
pub const PICTURE_BYTES_MAX: usize = 4 * 1024 * 1024;

/// Its width and height may be this many pixels at most.
pub const PICTURE_SIDE_MAX: u32 = 4096;

/// Why a picture could not be taken; the message is what the user reads.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PictureError {
    #[error("{}", cad_words::drawing::picture::THE_PICTURE_IS_LARGER_THAN_4)]
    TooLarge,
    #[error("{}", cad_words::drawing::picture::the_picture_is_value_value2_pixels(.0, .1))]
    TooManyPixels(u32, u32),
    #[error("{}", cad_words::drawing::picture::ONLY_PNG_PICTURES_GO_ON_A)]
    NotPng,
    #[error("{}", cad_words::drawing::picture::the_picture_could_not_be_read(.0))]
    Unreadable(String),
    #[error("{}", cad_words::drawing::picture::the_pictures_text_is_not_base64(.0))]
    BadBase64(String),
}

impl PictureError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::TooLarge => cad_words::drawing::picture::THE_PICTURE_IS_LARGER_THAN_4.into(),
            Self::TooManyPixels(what, why) => {
                cad_words::drawing::picture::the_picture_is_value_value2_pixels(what, why)
            }
            Self::NotPng => cad_words::drawing::picture::ONLY_PNG_PICTURES_GO_ON_A.into(),
            Self::Unreadable(what) => {
                cad_words::drawing::picture::the_picture_could_not_be_read(what)
            }
            Self::BadBase64(what) => {
                cad_words::drawing::picture::the_pictures_text_is_not_base64(what)
            }
        }
    }
}

struct Data {
    png: Vec<u8>,
    /// FNV-1a of the PNG: what tells one picture from another.
    hash: u64,
    size: [u32; 2],
    /// Straight (not premultiplied) RGBA, rows top to bottom.
    rgba: Vec<u8>,
}

/// A PNG decoded once, shared.
#[derive(Clone)]
pub struct Picture(Arc<Data>);

impl Picture {
    /// Reads a PNG's bytes, refusing what is not one, or too large.
    pub fn from_png(png: Vec<u8>) -> Result<Picture, PictureError> {
        if png.len() > PICTURE_BYTES_MAX {
            return Err(PictureError::TooLarge);
        }
        const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
        if !png.starts_with(SIGNATURE) {
            return Err(PictureError::NotPng);
        }
        // the size first, from the header, so a huge one is refused before
        // it is decoded
        let decoder = image::codecs::png::PngDecoder::new(std::io::Cursor::new(&png))
            .map_err(|e| PictureError::Unreadable(e.to_string()))?;
        let (w, h) = image::ImageDecoder::dimensions(&decoder);
        if w == 0 || h == 0 || w > PICTURE_SIDE_MAX || h > PICTURE_SIDE_MAX {
            return Err(PictureError::TooManyPixels(w, h));
        }
        let hash = hash_of(&png);
        // a logo on every sheet of a template, and in every drawing using
        // it, is one picture: decoded once, held once
        if let Some(p) = shared(hash, &png) {
            return Ok(p);
        }
        let img = image::DynamicImage::from_decoder(decoder)
            .map_err(|e| PictureError::Unreadable(e.to_string()))?;
        let rgba = img.to_rgba8().into_raw();
        let p = Picture(Arc::new(Data {
            png,
            hash,
            size: [w, h],
            rgba,
        }));
        share(&p);
        Ok(p)
    }

    /// Reads a PNG written as base64 (a format file's).
    pub fn from_base64(text: &str) -> Result<Picture, PictureError> {
        Picture::from_png(base64_decode(text).map_err(PictureError::BadBase64)?)
    }

    /// The PNG as it was read.
    pub fn png(&self) -> &[u8] {
        &self.0.png
    }

    /// Width and height, pixels.
    pub fn size(&self) -> [u32; 2] {
        self.0.size
    }

    /// Straight RGBA, rows top to bottom.
    pub fn rgba(&self) -> &[u8] {
        &self.0.rgba
    }

    /// Width over height.
    pub fn aspect(&self) -> f64 {
        self.0.size[0] as f64 / self.0.size[1] as f64
    }

    /// The same for every picture of the same PNG, different for any
    /// other (a hash of its bytes): what a cache of its drawn image keys
    /// on, which a picture freed and another read cannot confuse.
    pub fn key(&self) -> u64 {
        self.0.hash
    }

    /// Whether any pixel is less than opaque (the PDF then writes a mask).
    pub fn has_alpha(&self) -> bool {
        self.0.rgba.chunks_exact(4).any(|p| p[3] != 255)
    }

    /// The PNG as base64, as a format file and an SVG carry it.
    pub fn to_base64(&self) -> String {
        base64_encode(&self.0.png)
    }
}

impl PartialEq for Picture {
    fn eq(&self, o: &Picture) -> bool {
        Arc::ptr_eq(&self.0, &o.0) || self.0.png == o.0.png
    }
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Picture({} × {}, {} bytes)",
            self.0.size[0],
            self.0.size[1],
            self.0.png.len()
        )
    }
}

impl Serialize for Picture {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_base64())
    }
}

impl<'de> Deserialize<'de> for Picture {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Picture, D::Error> {
        let text = String::deserialize(d)?;
        Picture::from_base64(&text).map_err(serde::de::Error::custom)
    }
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding (RFC 4648 section 4).
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        let sextet = |k: u32| ALPHABET[((n >> k) & 63) as usize] as char;
        out.push(sextet(18));
        out.push(sextet(12));
        out.push(if chunk.len() > 1 { sextet(6) } else { '=' });
        out.push(if chunk.len() > 2 { sextet(0) } else { '=' });
    }
    out
}

/// Reads base64, standard or URL-safe, padded or not; white space (a
/// wrapped line) is skipped.
pub fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut acc = 0u32;
    let mut bits = 0u32;
    let mut ended = false;
    for (i, ch) in text.bytes().enumerate() {
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => {
                ended = true;
                continue;
            }
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return Err(words::char_at_i(format!("{:?}", ch as char), i).to_string()),
        };
        if ended {
            return Err(words::text_after_the_padding_at_i(i).to_string());
        }
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

fn hash_of(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Pictures read, by hash, held weakly: each lives as long as something
/// holds it.
static SHARED: std::sync::Mutex<Vec<(u64, std::sync::Weak<Data>)>> =
    std::sync::Mutex::new(Vec::new());

fn shared(hash: u64, png: &[u8]) -> Option<Picture> {
    let held = SHARED.lock().ok()?;
    held.iter()
        .filter(|(h, _)| *h == hash)
        .filter_map(|(_, w)| w.upgrade())
        .find(|d| d.png == png)
        .map(Picture)
}

fn share(p: &Picture) {
    if let Ok(mut held) = SHARED.lock() {
        held.retain(|(_, w)| w.strong_count() > 0);
        held.push((p.0.hash, Arc::downgrade(&p.0)));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A small PNG made here: `w` by `h`, a red to blue ramp, the last row
    /// see-through when `alpha`.
    pub(crate) fn png(w: u32, h: u32, alpha: bool) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            let a = if alpha && y == h - 1 { 0 } else { 255 };
            image::Rgba([(255 * x / w.max(1)) as u8, 0, (255 * y / h.max(1)) as u8, a])
        });
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn base64_round_trips_every_length() {
        for n in 0..40usize {
            let bytes: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            let text = base64_encode(&bytes);
            assert_eq!(text.len() % 4, 0);
            assert_eq!(base64_decode(&text).unwrap(), bytes, "{n}");
        }
        // RFC 4648's own vectors
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_decode("Zm9v\nYmE=").unwrap(), b"fooba");
        assert_eq!(base64_decode("Zm8").unwrap(), b"fo");
        assert!(base64_decode("Zm9v*").is_err());
        assert!(base64_decode("Zm8=Zm8=").is_err());
    }

    #[test]
    fn a_png_is_read_once_and_shared() {
        let p = Picture::from_png(png(8, 4, true)).unwrap();
        assert_eq!(p.size(), [8, 4]);
        assert_eq!(p.rgba().len(), 8 * 4 * 4);
        assert!((p.aspect() - 2.0).abs() < 1e-12);
        assert!(p.has_alpha());
        assert!(!Picture::from_png(png(3, 3, false)).unwrap().has_alpha());
        let q = p.clone();
        assert_eq!(p, q);
        // through a file's base64 and back, the same bytes
        let back = Picture::from_base64(&p.to_base64()).unwrap();
        assert_eq!(back, p);
        assert_eq!(back.png(), p.png());
    }

    #[test]
    fn what_is_not_a_small_png_is_refused_with_a_reason() {
        assert_eq!(
            Picture::from_png(b"\xff\xd8\xff\xe0 a jpeg".to_vec()).unwrap_err(),
            PictureError::NotPng
        );
        assert_eq!(
            Picture::from_png(vec![0; PICTURE_BYTES_MAX + 1]).unwrap_err(),
            PictureError::TooLarge
        );
        let mut broken = png(4, 4, false);
        broken.truncate(30);
        assert!(matches!(
            Picture::from_png(broken),
            Err(PictureError::Unreadable(_))
        ));
        assert!(matches!(
            Picture::from_png(png(PICTURE_SIDE_MAX + 1, 1, false)),
            Err(PictureError::TooManyPixels(..))
        ));
    }

    #[test]
    fn the_same_png_read_twice_is_one_picture() {
        let bytes = png(3, 2, true);
        let a = Picture::from_png(bytes.clone()).unwrap();
        let b = Picture::from_png(bytes).unwrap();
        assert_eq!(a.key(), b.key());
        assert!(Arc::ptr_eq(&a.0, &b.0));
        let c = Picture::from_png(png(2, 3, true)).unwrap();
        assert_ne!(a.key(), c.key());
    }
}
