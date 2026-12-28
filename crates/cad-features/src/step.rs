//! STEP: a file's bodies as the Import feature makes them, named as the
//! file names them, and a part's bodies written a product each.
//!
//! The bridge reads the file through OCCT's XCAF into its placed products
//! and their bodies (`cad_occt::step`); this names them, the rules the
//! protocol states:
//!
//! - a body is named after the product its shape belongs to; one whose
//!   name says nothing (none, a bare number: HOOPS Exchange names every
//!   product "0") by its placement's, else the assembly it is in, else
//!   the file's own name;
//! - a product placed several times gives a body per placement, named by
//!   its placements when the file names them apart, else numbered;
//! - a product of several solids or surface models names each by the
//!   file's name for it when it has them all, apart, else numbers them;
//!   one of a single body takes its own name only where its product's says
//!   nothing;
//! - every name is unique in the file (a clash gets " (2)"): each is its
//!   body's key in the Import.
//!
//! Where FreeCAD's importer differs, on purpose: the solids' names are the reader's
//! own (FreeCAD's importer drops them and the kernel reads them again from
//! the file's text, matching them to products by name, so a product "0"
//! takes another product "0"'s solid's name), and a sub-assembly placed
//! once under a name of its own is walked into (FreeCAD's importer wraps
//! it whole in a compound, which the kernel takes for one part).

use crate::import::ImportMake;
use cad_core::document::BodyKind;
use cad_occt::step::{PieceKind, ReadOptions, StepFile, StepLeaf, StepWriter};
use cad_occt::{Cancel, Matrix, OcctError, Shape};
use cad_topo::NamedShape;
use cad_words::features::step as words;
use std::collections::{BTreeMap, BTreeSet};

/// A body the file holds: its name (unique in the file), what it is and
/// its shape, placed.
#[derive(Clone, Debug)]
pub struct FoundShape {
    pub name: String,
    pub kind: BodyKind,
    pub shape: Shape,
    /// Its elements as what made it named them: an algorithmic part's set,
    /// whose ids last from one set of arguments to the next,
    /// so a later feature's reference holds by id first. None from a file.
    pub named: Option<NamedShape>,
    /// A CAD part's body: the material it is made of there (its own,
    /// else the body's it came from, else the part's), and its lasting id
    /// there, by which its typed mass is found in that part's model. None
    /// from STEP and a script.
    pub material: Option<String>,
    /// A CAD part's body: its own finish there (what
    /// it shows there is its part's display state's, read from the whole
    /// file, `cad-engine`'s `finishes_in_file`). None from STEP and a
    /// script.
    pub finish: Option<String>,
    pub source: Option<u64>,
}

/// What a file holds: its bodies in the file's order, and what makes no
/// body, in words (`["12 curves", "3 points"]`).
#[derive(Clone, Debug, Default)]
pub struct Found {
    pub bodies: Vec<FoundShape>,
    pub skipped: Vec<cad_words::Text>,
}

/// Why a file gives no bodies, in the app's words.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    /// It is not a STEP file that reads ("x.step could not be read as
    /// STEP"); OCCT's words beside it.
    #[error("{message}")]
    NotStep {
        message: cad_words::Text,
        raw: String,
    },
    /// It reads, and holds no solid or surface.
    #[error("{0}")]
    Empty(cad_words::Text),
    #[error("{}", cad_words::features::step::STOPPED)]
    Stopped,
}

impl ReadError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::NotStep { message, .. } => message.clone(),
            Self::Empty(text) => text.clone(),
            Self::Stopped => cad_words::features::step::STOPPED.into(),
        }
    }
}

/// Names the kernel treats as no name: OCCT's own for what a file leaves
/// unnamed (XCAF's auto-naming), and its translator's name.
const AUTO: [&str; 10] = [
    "ASSEMBLY",
    "COMPOUND",
    "COMPSOLID",
    "SOLID",
    "SHELL",
    "FACE",
    "WIRE",
    "EDGE",
    "VERTEX",
    "SHAPE",
];

/// A name as the file gives it, or "" for none: no name, OCCT's own words
/// for what a file leaves unnamed, its translator's name.
pub fn clean(name: &str) -> &str {
    let t = name.trim();
    let translator = name
        .strip_prefix("Open CASCADE STEP translator")
        .is_some_and(|rest| {
            // the kernel's `\b`: a word ends there
            !rest
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        });
    if t.is_empty() || translator || AUTO.contains(&t) {
        return "";
    }
    t
}

/// A product name that names nothing: none, or a bare number (HOOPS
/// Exchange names every product "0").
pub fn says_nothing(name: &str) -> bool {
    let c = clean(name);
    c.is_empty() || name.trim().chars().all(|ch| ch.is_ascii_digit())
}

/// The last word on clashes: a name already taken gets " (2)", "
/// (3)".
fn distinct(names: Vec<String>) -> Vec<String> {
    let mut taken: BTreeSet<String> = BTreeSet::new();
    names
        .into_iter()
        .map(|n| {
            let (mut name, mut k) = (n.clone(), 1);
            while taken.contains(&name) {
                k += 1;
                name = format!("{n} ({k})");
            }
            taken.insert(name.clone());
            name
        })
        .collect()
}

/// What was left out, in the app's words.
pub fn skipped_words(curves: u32, points: u32) -> Vec<cad_words::Text> {
    let mut out = vec![];
    if curves > 0 {
        out.push(words::count_curves(curves));
    }
    if points > 0 {
        out.push(words::count_points(points));
    }
    out
}

fn kind_of(k: PieceKind) -> BodyKind {
    match k {
        PieceKind::Solid => BodyKind::Solid,
        PieceKind::Surface => BodyKind::Surface,
    }
}

/// The nearest assembly above a leaf with a name.
fn within(leaf: &StepLeaf) -> &str {
    leaf.within
        .iter()
        .map(|n| clean(n))
        .find(|n| !n.is_empty())
        .unwrap_or("")
}

/// The file's own names for a leaf's bodies, one each in order, or none:
/// the names the file gives its solids and surface models, by place, where
/// it names every one, apart, and there are as many bodies (a surface
/// model of closed shells that makes several has one name for them all:
/// none then); none with loose faces; a single body takes its own name
/// only where its product's says nothing. From the reader's own names,
/// never the file's text read again.
fn own_names(leaf: &StepLeaf) -> Option<Vec<String>> {
    let parts = &leaf.pieces;
    if parts.is_empty() || leaf.faces > 0 || (parts.len() < 2 && !says_nothing(&leaf.product)) {
        return None;
    }
    // as the file names them (the kernel's `.strip()`, not `_clean`)
    let names: Vec<String> = leaf.items.iter().map(|n| n.trim().to_owned()).collect();
    let apart: BTreeSet<&String> = names.iter().collect();
    (names.len() == parts.len()
        && names.iter().all(|n| !n.is_empty())
        && apart.len() == names.len())
    .then_some(names)
}

/// A leaf of `make == part`: all it holds as one body, a solid body when
/// it holds a solid.
fn one_body(leaf: &StepLeaf) -> Result<(BodyKind, Shape), OcctError> {
    if leaf.pieces.len() == 1 {
        let p = &leaf.pieces[0];
        return Ok((kind_of(p.kind), p.shape.clone()));
    }
    let kind = if leaf.pieces.iter().any(|p| p.kind == PieceKind::Solid) {
        BodyKind::Solid
    } else {
        BodyKind::Surface
    };
    Ok((kind, Shape::compound(leaf.pieces.iter().map(|p| &p.shape))?))
}

/// The bodies to make, in order, named; `stem` names what the file
/// names nothing (the name of the file read).
pub fn bodies_of(file: &StepFile, stem: &str, make: ImportMake) -> Result<Found, OcctError> {
    struct Named<'a> {
        leaf: &'a StepLeaf,
        product: String,
        parts: Vec<(BodyKind, Shape)>,
        own: Option<Vec<String>>,
    }
    let mut named: Vec<Named> = vec![];
    for leaf in &file.leaves {
        if leaf.pieces.is_empty() {
            continue;
        }
        let first = [clean(&leaf.product), clean(&leaf.instance), within(leaf)]
            .into_iter()
            .find(|n| !n.is_empty())
            .unwrap_or(stem)
            .to_owned();
        match make {
            ImportMake::Part => {
                // a part is named by its placement where it has its own name
                let product = match clean(&leaf.instance) {
                    "" => first,
                    n => n.to_owned(),
                };
                named.push(Named {
                    leaf,
                    product,
                    parts: vec![one_body(leaf)?],
                    own: None,
                });
            }
            ImportMake::Solid => {
                let product = if says_nothing(&leaf.product) {
                    [clean(&leaf.instance), within(leaf)]
                        .into_iter()
                        .find(|n| !n.is_empty())
                        .unwrap_or(stem)
                        .to_owned()
                } else {
                    first
                };
                named.push(Named {
                    leaf,
                    product,
                    parts: leaf
                        .pieces
                        .iter()
                        .map(|p| (kind_of(p.kind), p.shape.clone()))
                        .collect(),
                    own: own_names(leaf),
                });
            }
        }
    }
    // a product placed several times is named by its placements when the
    // file names them apart
    let mut base: Vec<String> = named.iter().map(|n| n.product.clone()).collect();
    let products: BTreeSet<String> = base.iter().cloned().collect();
    for product in products {
        let at: Vec<usize> = (0..base.len()).filter(|&i| base[i] == product).collect();
        if at.len() < 2 {
            continue;
        }
        let own: Vec<&str> = at.iter().map(|&i| clean(&named[i].leaf.instance)).collect();
        let apart: BTreeSet<&&str> = own.iter().collect();
        if own.iter().all(|n| !n.is_empty())
            && apart.len() == own.len()
            && !own.contains(&product.as_str())
        {
            for (&i, n) in at.iter().zip(own) {
                base[i] = n.to_owned();
            }
        }
    }
    // each body: the file's own name for a product's solid where it has
    // them all, else its product's (or placement's), numbered where shared
    let mut out: Vec<(String, bool, BodyKind, Shape)> = vec![];
    for (n, name) in named.into_iter().zip(base) {
        for (j, (kind, shape)) in n.parts.into_iter().enumerate() {
            match &n.own {
                Some(own) => out.push((own[j].clone(), false, kind, shape)),
                None => out.push((name.clone(), true, kind, shape)),
            }
        }
    }
    let mut shared: BTreeMap<String, usize> = BTreeMap::new();
    for (name, numbered, _, _) in &out {
        if *numbered {
            *shared.entry(name.clone()).or_default() += 1;
        }
    }
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let names: Vec<String> = out
        .iter()
        .map(|(name, numbered, _, _)| {
            if *numbered && shared[name] > 1 {
                let k = seen.entry(name.clone()).or_default();
                *k += 1;
                format!("{name} {k}")
            } else {
                name.clone()
            }
        })
        .collect();
    let names = distinct(names);
    Ok(Found {
        bodies: out
            .into_iter()
            .zip(names)
            .map(|((_, _, kind, shape), name)| FoundShape {
                name,
                kind,
                shape,
                named: None,
                material: None,
                finish: None,
                source: None,
            })
            .collect(),
        skipped: skipped_words(file.curves, file.points),
    })
}

/// A file's bodies as the Import makes them: read (`progress` hears how
/// far, `cancel` stops it) and named. `file_name` names the file in what
/// it says; `stem` names what the file names nothing.
pub fn read(
    bytes: &[u8],
    file_name: &str,
    stem: &str,
    make: ImportMake,
    options: ReadOptions,
    cancel: &Cancel,
    progress: Option<&mut dyn FnMut(f64)>,
) -> Result<Found, ReadError> {
    let not_step = |raw: String| ReadError::NotStep {
        message: words::file_name_could_not_be_read(file_name),
        raw,
    };
    if bytes.is_empty() {
        // OCCT's words go behind Details, in English as OCCT's are
        return Err(not_step(words::THE_FILE_IS_EMPTY.text().to_owned()));
    }
    let file = match cad_occt::step::read_step(bytes, options, cancel, progress) {
        Ok(f) => f,
        Err(OcctError::Cancelled) => return Err(ReadError::Stopped),
        Err(OcctError::Failed(raw)) => return Err(not_step(raw)),
    };
    if cancel.is_cancelled() {
        return Err(ReadError::Stopped);
    }
    let found = match bodies_of(&file, stem, make) {
        Ok(f) => f,
        Err(OcctError::Cancelled) => return Err(ReadError::Stopped),
        Err(OcctError::Failed(raw)) => return Err(not_step(raw)),
    };
    if found.bodies.is_empty() {
        let what = skipped_words(file.curves, file.points);
        return Err(ReadError::Empty(if what.is_empty() {
            words::file_name_has_no_solids_or(file_name)
        } else {
            words::file_name_contains_only(cad_words::and_list_of(&what), file_name)
        }));
    }
    Ok(found)
}

/// One product of a STEP file being written: a body (its name, its shape)
/// placed in the file's assembly, or an assembly of its own.
#[derive(Clone, Debug)]
pub enum Product<'a> {
    /// A body: a product of its own, placed once where it is, in its
    /// colour (sRGB) where it has one.
    Body {
        name: &'a str,
        shape: &'a Shape,
        colour: Option<[u8; 3]>,
    },
    /// An assembly of products, each placed (a 3x4 matrix) and named.
    Assembly {
        name: &'a str,
        parts: Vec<(Product<'a>, Matrix, &'a str)>,
    },
}

/// Writes a part's bodies to STEP (`export.py`'s `_step_by_body`, FreeCAD's
/// Import module): a product a body named after it, each placed once under
/// one product named after the part (`title`), every placement named after
/// its body; AP214, millimetres; a body with a colour (sRGB) carries it as
/// the colour of its faces. FreeCAD's own writer names its one product
/// after itself (the kernel rewrites the file); the engine names every
/// product as it writes. `progress` hears how far it is; `cancel` stops it.
pub fn write_bodies(
    title: &str,
    bodies: &[(&str, &Shape, Option<[u8; 3]>)],
    cancel: &Cancel,
    progress: Option<&mut dyn FnMut(f64)>,
) -> Result<Vec<u8>, OcctError> {
    write_products(
        &Product::Assembly {
            name: title,
            parts: bodies
                .iter()
                .map(|(name, shape, colour)| {
                    (
                        Product::Body {
                            name,
                            shape,
                            colour: *colour,
                        },
                        cad_occt::IDENTITY,
                        *name,
                    )
                })
                .collect(),
        },
        cancel,
        progress,
    )
}

/// Writes a tree of products (an assembly of bodies and assemblies, any
/// depth) to STEP.
pub fn write_products(
    root: &Product<'_>,
    cancel: &Cancel,
    progress: Option<&mut dyn FnMut(f64)>,
) -> Result<Vec<u8>, OcctError> {
    fn add(w: &mut StepWriter, p: &Product<'_>, cancel: &Cancel) -> Result<usize, OcctError> {
        if cancel.is_cancelled() {
            return Err(OcctError::Cancelled);
        }
        match p {
            Product::Body {
                name,
                shape,
                colour,
            } => {
                let me = w.add_part(name, shape)?;
                if let Some(rgb) = colour {
                    w.set_colour(me, *rgb)?;
                }
                Ok(me)
            }
            Product::Assembly { name, parts } => {
                let me = w.add_assembly(name)?;
                for (child, at, instance) in parts {
                    let c = add(w, child, cancel)?;
                    w.add_component(me, c, instance, *at)?;
                }
                Ok(me)
            }
        }
    }
    let mut w = StepWriter::new()?;
    add(&mut w, root, cancel)?;
    w.write(cad_brand::APP, cancel, progress)
}
