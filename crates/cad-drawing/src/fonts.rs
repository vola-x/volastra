//! The fonts on this computer, for a sketch's text.
//!
//! Each font file in the system's and the user's font folders is read for its
//! names alone: its table directory, then its `name` and `fvar` tables, by
//! seeking, never the whole file (some are very large). Every face of a
//! collection (`.ttc`) is listed, and each named instance of a variable font is
//! a style of its own. A face's file is read whole only when it letters
//! ([`font_of`]), once, and kept.
//!
//! IBM Plex Sans, the drawings' own, is always listed, and its Regular is also
//! the style "": what every text placed before fonts could be picked carries.
//!
//! Listing is one function ([`list`]) over the folders: `fontique`, which gpui's
//! text layout already brings into the build, could stand in for it.

use crate::text::{self, FONT_FAMILY, Font};
use cad_words::drawing::fonts as words;
use skrifa::raw::tables::fvar::Fvar;
use skrifa::raw::tables::name::Name;
use skrifa::raw::{FontData, FontRead};
use skrifa::{FontRef, MetadataProvider};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// One face: a family's style, and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub family: String,
    pub style: String,
    /// Its file; none for the bundled IBM Plex Sans.
    path: Option<PathBuf>,
    /// Which font of a collection.
    index: u32,
    /// A variable font's named instance, by its style's name id.
    instance: Option<u16>,
}

/// A family and its styles, in the order a menu lists them.
#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    pub name: String,
    pub styles: Vec<String>,
}

static FACES: OnceLock<Vec<Face>> = OnceLock::new();

/// The fonts, once listed; none while they are being listed.
pub fn listed() -> Option<&'static [Face]> {
    FACES.get().map(Vec::as_slice)
}

/// The fonts, listed now if they are not yet (waits for a listing under way).
pub fn list() -> &'static [Face] {
    FACES.get_or_init(scan)
}

/// The fonts listed on a thread of their own, once: a window asks early so the
/// list is there when the Font menu opens.
pub fn list_in_background() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        std::thread::spawn(|| {
            list();
        });
    });
}

/// The families, by name, each with its styles.
pub fn families(faces: &[Face]) -> Vec<Family> {
    let mut out: Vec<Family> = vec![];
    for f in faces {
        match out.iter_mut().find(|x| x.name == f.family) {
            Some(x) if !x.styles.contains(&f.style) => x.styles.push(f.style.clone()),
            Some(_) => {}
            None => out.push(Family {
                name: f.family.clone(),
                styles: vec![f.style.clone()],
            }),
        }
    }
    for x in &mut out {
        x.styles.sort_by_key(|s| style_rank(s));
    }
    out.sort_by_key(|x| x.name.to_lowercase());
    out
}

/// The style a family's text gets when none is said: its Regular, else the
/// upright style nearest it in weight.
pub fn default_style<'a>(faces: &'a [Face], family: &str) -> Option<&'a str> {
    faces
        .iter()
        .filter(|f| f.family == family)
        .min_by_key(|f| {
            let (w, italic, other, name) = style_rank(&f.style);
            (italic, (i32::from(w) - 4).abs(), other, name)
        })
        .map(|f| f.style.as_str())
}

/// Where a style sorts: by weight, upright before italic, Regular before
/// another of its weight (Condensed).
fn style_rank(style: &str) -> (u8, u8, bool, String) {
    let s = style.to_lowercase().replace([' ', '-'], "");
    let weights = [
        ("hairline", 0),
        ("thin", 1),
        ("extralight", 2),
        ("ultralight", 2),
        ("light", 3),
        ("book", 4),
        ("regular", 4),
        ("roman", 4),
        ("normal", 4),
        ("medium", 5),
        ("semibold", 6),
        ("demibold", 6),
        ("extrabold", 8),
        ("ultrabold", 8),
        ("bold", 7),
        ("heavy", 9),
        ("black", 9),
    ];
    let w = weights
        .iter()
        .find(|(name, _)| s.contains(name))
        .map_or(4, |(_, w)| *w);
    let italic = u8::from(s.contains("italic") || s.contains("oblique"));
    let plain = matches!(
        s.as_str(),
        "regular" | "roman" | "normal" | "book" | "italic"
    );
    (w, italic, !plain, s)
}

/// The faces loaded so far, kept for the life of the app: a face is loaded
/// once, and a sketch's text letters from it whenever its words change.
static LOADED: Mutex<Vec<(String, String, &'static Font)>> = Mutex::new(vec![]);

fn cached(family: &str, style: &str) -> Option<&'static Font> {
    // a lock poisoned by a panic elsewhere still holds what was loaded
    let loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    loaded
        .iter()
        .find(|(a, b, _)| a == family && b == style)
        .map(|(.., f)| *f)
}

fn is_bundled(family: &str, style: &str) -> bool {
    family == FONT_FAMILY && (style.is_empty() || style == "Regular")
}

/// The face `family` `style` names, loaded: its file read
/// whole the first time and kept. "" is the family's Regular. An error says
/// what is wrong, in words for the pane.
pub fn font_of(family: &str, style: &str) -> Result<&'static Font, cad_words::Text> {
    if is_bundled(family, style) {
        return Ok(text::font());
    }
    let faces = list();
    let style = match style {
        "" => default_style(faces, family).unwrap_or(""),
        s => s,
    };
    if let Some(f) = cached(family, style) {
        return Ok(f);
    }
    let Some(face) = faces
        .iter()
        .find(|f| f.family == family && f.style == style)
    else {
        return Err(match faces.iter().any(|f| f.family == family) {
            true => words::family_has_no_style_on_this(family, style),
            false => words::family_is_not_on_this_computer(family),
        });
    };
    // read with no lock held: a preview asking meanwhile never waits on it
    let font = load(face)?;
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((.., f)) = loaded.iter().find(|(a, b, _)| a == family && b == style) {
        return Ok(f);
    }
    let font: &'static Font = Box::leak(Box::new(font));
    loaded.push((family.to_owned(), style.to_owned(), font));
    Ok(font)
}

/// The face `family` `style` names if it is loaded already, else none and
/// it is loaded on a thread of its own: a preview never waits for a file.
pub fn loaded(family: &str, style: &str) -> Option<&'static Font> {
    if is_bundled(family, style) {
        return Some(text::font());
    }
    let Some(faces) = listed() else {
        list_in_background();
        return None;
    };
    let style = match style {
        "" => default_style(faces, family).unwrap_or(""),
        s => s,
    };
    if let Some(f) = cached(family, style) {
        return Some(f);
    }
    static ASKED: Mutex<Vec<(String, String)>> = Mutex::new(vec![]);
    let key = (family.to_owned(), style.to_owned());
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    if !asked.contains(&key) {
        asked.push(key);
        let (family, style) = (family.to_owned(), style.to_owned());
        std::thread::spawn(move || {
            let _ = font_of(&family, &style);
        });
    }
    None
}

fn load(face: &Face) -> Result<Font, cad_words::Text> {
    let name = || format!("{} {}", face.family, face.style);
    let Some(path) = &face.path else {
        return Ok(Font::of(
            FontRef::new(text::FONT_DATA).map_err(|_| words::name_cannot_be_read(name()))?,
            text::FONT_DATA,
            Default::default(),
        ));
    };
    let data = std::fs::read(path).map_err(|_| words::name_cannot_be_read(name()))?;
    // the file is kept for the life of the app, as its face is
    let data: &'static [u8] = Box::leak(data.into_boxed_slice());
    let font =
        FontRef::from_index(data, face.index).map_err(|_| words::name_cannot_be_read(name()))?;
    let location = face
        .instance
        .and_then(|id| {
            font.named_instances()
                .iter()
                .find(|i| i.subfamily_name_id().to_u16() == id)
        })
        .map(|i| i.location())
        .unwrap_or_default();
    Ok(Font::of(font, data, location))
}

/// Every face in the font folders, the bundled IBM Plex Sans first; a family
/// and style found twice is listed once.
fn scan() -> Vec<Face> {
    let mut out = vec![Face {
        family: FONT_FAMILY.to_owned(),
        style: "Regular".to_owned(),
        path: None,
        index: 0,
        instance: None,
    }];
    let mut files = vec![];
    for dir in folders() {
        walk(&dir, 0, &mut files);
    }
    for path in files {
        for f in faces_in(&path) {
            if !out
                .iter()
                .any(|o| o.family == f.family && o.style == f.style)
            {
                out.push(f);
            }
        }
    }
    out
}

/// The system's and the user's font folders.
fn folders() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        out.push("/System/Library/Fonts".into());
        out.push("/Library/Fonts".into());
        out.extend(home.map(|h| h.join("Library/Fonts")));
    } else if cfg!(windows) {
        out.extend(std::env::var_os("WINDIR").map(|w| PathBuf::from(w).join("Fonts")));
        out.extend(std::env::var_os("LOCALAPPDATA").map(|l| {
            PathBuf::from(l)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts")
        }));
    } else {
        out.push("/usr/share/fonts".into());
        out.push("/usr/local/share/fonts".into());
        if let Some(h) = home {
            out.push(h.join(".local/share/fonts"));
            out.push(h.join(".fonts"));
        }
    }
    out
}

/// The font files under `dir`, a few folders deep.
fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            if depth < 4 {
                walk(&path, depth + 1, out);
            }
            continue;
        }
        let ext = path
            .extension()
            .and_then(|x| x.to_str())
            .map(str::to_ascii_lowercase);
        if matches!(ext.as_deref(), Some("ttf" | "otf" | "ttc" | "otc")) {
            out.push(path);
        }
    }
}

/// The faces of one font file, read by their names alone; none where it is
/// not a font with outlines (a bitmap or colour font is no use to a sketch).
fn faces_in(path: &Path) -> Vec<Face> {
    let Ok(mut file) = File::open(path) else {
        return vec![];
    };
    let Some(head) = read_at(&mut file, 0, 12) else {
        return vec![];
    };
    let offsets: Vec<u32> = if &head[0..4] == b"ttcf" {
        let n = be32(&head[8..12]).min(256) as usize;
        match read_at(&mut file, 12, 4 * n) {
            Some(b) => b.chunks(4).map(be32).collect(),
            None => return vec![],
        }
    } else {
        vec![0]
    };
    let mut out = vec![];
    for (index, at) in offsets.into_iter().enumerate() {
        out.extend(face_at(&mut file, path, index as u32, at));
    }
    out
}

/// The faces of the font starting at `at` in `file`.
fn face_at(file: &mut File, path: &Path, index: u32, at: u32) -> Vec<Face> {
    let Some(table) = read_at(file, at as u64, 12) else {
        return vec![];
    };
    let count = u16::from_be_bytes([table[4], table[5]]).min(256) as usize;
    let Some(records) = read_at(file, at as u64 + 12, 16 * count) else {
        return vec![];
    };
    let find = |tag: &[u8; 4]| {
        records
            .chunks(16)
            .find(|r| &r[0..4] == tag)
            .map(|r| (be32(&r[8..12]), be32(&r[12..16])))
    };
    // outlines, or no use to a sketch
    if find(b"glyf").is_none() && find(b"CFF ").is_none() && find(b"CFF2").is_none() {
        return vec![];
    }
    // a table larger than a name table ever is is a broken file
    let mut read_table = |tag: &[u8; 4]| {
        let (off, len) = find(tag)?;
        (len <= 1 << 20).then_some(())?;
        read_at(file, off as u64, len as usize)
    };
    let Some(name_bytes) = read_table(b"name") else {
        return vec![];
    };
    let fvar_bytes = read_table(b"fvar");
    let Ok(name) = Name::read(FontData::new(&name_bytes)) else {
        return vec![];
    };
    let Some(family) = string(&name, 16).or_else(|| string(&name, 1)) else {
        return vec![];
    };
    // the system's hidden faces (".SF NS") are not offered
    if family.is_empty() || family.starts_with('.') {
        return vec![];
    }
    let face = |style: String, instance: Option<u16>| Face {
        family: family.clone(),
        style,
        path: Some(path.to_owned()),
        index,
        instance,
    };
    let instances: Vec<u16> = fvar_bytes
        .as_deref()
        .and_then(|b| Fvar::read(FontData::new(b)).ok())
        .and_then(|f| f.instances().ok())
        .map(|list| {
            list.iter()
                .flatten()
                .map(|i| i.subfamily_name_id.to_u16())
                .collect()
        })
        .unwrap_or_default();
    if !instances.is_empty() {
        return instances
            .into_iter()
            .filter_map(|id| string(&name, id).map(|s| face(s, Some(id))))
            .collect();
    }
    let style = string(&name, 17)
        .or_else(|| string(&name, 2))
        .unwrap_or_else(|| "Regular".to_owned());
    vec![face(style, None)]
}

/// Name `id` of a name table, in English where it has it.
fn string(name: &Name, id: u16) -> Option<String> {
    let data = name.string_data();
    let records: Vec<_> = name
        .name_record()
        .iter()
        .filter(|r| r.name_id().to_u16() == id)
        .collect();
    let rank = |r: &&skrifa::raw::tables::name::NameRecord| match (r.platform_id(), r.language_id())
    {
        (3, 0x0409) => 0,
        (1, 0) => 1,
        (0, _) => 2,
        (3, _) => 3,
        _ => 4,
    };
    records
        .into_iter()
        .min_by_key(rank)
        .and_then(|r| r.string(data).ok())
        .map(|s| s.to_string().trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn read_at(file: &mut File, at: u64, len: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut buf = vec![0; len];
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}
