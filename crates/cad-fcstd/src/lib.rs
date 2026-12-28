//! # cad-fcstd
//!
//! Reads FreeCAD's document files (`.FCStd`) as plain data, for the engine to
//! make a part of: a zip whose `Document.xml` lists objects and their
//! properties, with the shape each object came to beside it, an entry each.
//!
//! - [`File::read`]: the zip opened and `Document.xml` read whole; the shapes
//!   stay packed until they are asked for ([`File::entry`]).
//! - [`Object`]: a name, a label, what it is ([`Kind`]) and its properties
//!   ([`Value`]), typed by how each is written, not by its declared type, so a
//!   property renamed or retyped between versions still reads.
//! - [`sketch`]: a sketch's curves and relations.
//!
//! Nothing here is geometry (that is the engine's) and nothing in a file is
//! ever run: a property holding a program's state (pickled or JSON) is passed
//! by unread. A file is taken for hostile: every entry, count and nesting has a
//! limit, a number that is not one is refused where it is read, and a link to
//! an object that is not there is a link to nothing.
//!
//! Versions 0.14 to 26.x write one format, schema 4; what changed between them
//! (a sketch's support renamed, a pad's two sides) is read where it is used,
//! by the properties that are there.

pub mod sketch;
mod value;

pub use value::{Cell, Link, Placement, Value};

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::io::Read;

/// The largest `Document.xml` read: the largest seen in ordinary parts is
/// some tens of megabytes.
const XML_LIMIT: u64 = 256 << 20;
/// The largest shape read.
const SHAPE_LIMIT: u64 = 512 << 20;
/// All that is unpacked of one file, together.
const TOTAL_LIMIT: u64 = 2 << 30;
const ENTRY_COUNT_LIMIT: usize = 200_000;
const NODE_LIMIT: u32 = 20_000_000;
/// How deep elements may nest: the format's own go some ten deep. The parser
/// and what walks its tree recurse no deeper than this.
const DEPTH_LIMIT: usize = 64;

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("it is not a zip: {0}")]
    NotZip(String),
    #[error("it has no Document.xml")]
    NoDocument,
    #[error("its Document.xml cannot be read: {0}")]
    Xml(String),
    #[error("{0} is larger than a part's can be")]
    TooLarge(String),
    #[error("it could not be read: {0}")]
    Io(#[from] std::io::Error),
}

/// What an object is, of the kinds a part is made of; anything else by its
/// type's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A container of one body's steps, its result the last one's.
    Body,
    /// A container that places what is in it.
    Group,
    /// The origin's holder, and its planes, axes and point.
    Origin,
    OriginPlane,
    OriginAxis,
    OriginPoint,
    Sketch,
    Spreadsheet,
    VarSet,
    // a body's steps
    Pad,
    Pocket,
    Revolution,
    Groove,
    Fillet,
    Chamfer,
    Draft,
    Thickness,
    Hole,
    Loft {
        cut: bool,
    },
    Pipe {
        cut: bool,
    },
    Helix {
        cut: bool,
    },
    Primitive {
        shape: Primitive,
        cut: bool,
    },
    Mirrored,
    LinearPattern,
    PolarPattern,
    Scaled,
    MultiTransform,
    /// Whole bodies combined into one.
    BodyBoolean,
    /// What a body starts from: another object's shape.
    BaseFeature,
    DatumPlane,
    DatumLine,
    DatumPoint,
    DatumFrame,
    /// A copy of faces, edges or bodies from elsewhere in the file.
    ShapeBinder,
    SubShapeBinder,
    // solids on their own
    Solid(Primitive),
    Extrusion,
    Revolve,
    Cut,
    Fuse,
    Common,
    /// Several shapes fused or held in common at once.
    MultiFuse,
    MultiCommon,
    PartFillet,
    PartChamfer,
    PartMirroring,
    PartOffset,
    PartThickness,
    PartLoft,
    PartSweep,
    Compound,
    Refine,
    /// A shape with no history: an imported one, or a copy.
    Shape,
    /// A shape a script in FreeCAD made: never run, its shape alone read.
    Scripted,
    /// A link to another object.
    ObjectLink,
    /// One of a row of links to one object, and a holder of links that places
    /// them all.
    LinkElement,
    LinkGroup,
    /// A container that only sorts: what is in it is not placed by it.
    Folder,
    /// An assembly, and one used in another.
    Assembly,
    AssemblyLink,
    /// Of a drawing, a mesh, a simulation, a building or a machining job.
    Drawing,
    Simulation,
    Machining,
    Mesh,
    /// Any other, holding or not a shape.
    Other,
}

/// A solid by its sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Primitive {
    Box,
    Cylinder,
    Cone,
    Sphere,
    Ellipsoid,
    Torus,
    Prism,
    Wedge,
}

impl Kind {
    /// From the type's name as the file writes it, `Module::Type`.
    fn of(name: &str) -> Kind {
        let Some((module, what)) = name.split_once("::") else {
            return Kind::Other;
        };
        let what = what.strip_suffix("Python").unwrap_or(what);
        match module {
            "App" => match what {
                "Part" => Kind::Group,
                "Origin" => Kind::Origin,
                "Plane" => Kind::OriginPlane,
                "Line" => Kind::OriginAxis,
                "Point" => Kind::OriginPoint,
                "VarSet" => Kind::VarSet,
                "Link" => Kind::ObjectLink,
                "LinkElement" => Kind::LinkElement,
                "LinkGroup" => Kind::LinkGroup,
                "DocumentObjectGroup" => Kind::Folder,
                _ => Kind::Other,
            },
            "Sketcher" => Kind::Sketch,
            "Spreadsheet" => Kind::Spreadsheet,
            "PartDesign" => Kind::of_step(what),
            "Part" => Kind::of_solid(what, name),
            "Assembly" => match what {
                "AssemblyObject" => Kind::Assembly,
                "AssemblyLink" => Kind::AssemblyLink,
                _ => Kind::Other,
            },
            "TechDraw" | "Drawing" => Kind::Drawing,
            "Fem" => Kind::Simulation,
            "Path" | "CAM" => Kind::Machining,
            "Mesh" | "Points" => Kind::Mesh,
            _ => Kind::Other,
        }
    }

    fn primitive(what: &str) -> Option<Primitive> {
        Some(match what {
            "Box" => Primitive::Box,
            "Cylinder" => Primitive::Cylinder,
            "Cone" => Primitive::Cone,
            "Sphere" => Primitive::Sphere,
            "Ellipsoid" => Primitive::Ellipsoid,
            "Torus" => Primitive::Torus,
            "Prism" => Primitive::Prism,
            "Wedge" => Primitive::Wedge,
            _ => return None,
        })
    }

    fn of_step(what: &str) -> Kind {
        for (word, cut) in [("Additive", false), ("Subtractive", true)] {
            if let Some(rest) = what.strip_prefix(word) {
                return match rest {
                    "Loft" => Kind::Loft { cut },
                    "Pipe" => Kind::Pipe { cut },
                    "Helix" => Kind::Helix { cut },
                    s => Kind::primitive(s)
                        .map_or(Kind::Other, |shape| Kind::Primitive { shape, cut }),
                };
            }
        }
        match what {
            "Body" => Kind::Body,
            "Pad" => Kind::Pad,
            "Pocket" => Kind::Pocket,
            "Revolution" => Kind::Revolution,
            "Groove" => Kind::Groove,
            "Fillet" => Kind::Fillet,
            "Chamfer" => Kind::Chamfer,
            "Draft" => Kind::Draft,
            "Thickness" => Kind::Thickness,
            "Hole" => Kind::Hole,
            "Mirrored" => Kind::Mirrored,
            "LinearPattern" => Kind::LinearPattern,
            "PolarPattern" => Kind::PolarPattern,
            "Scaled" => Kind::Scaled,
            "MultiTransform" => Kind::MultiTransform,
            "Boolean" => Kind::BodyBoolean,
            "FeatureBase" => Kind::BaseFeature,
            "Plane" => Kind::DatumPlane,
            "Line" => Kind::DatumLine,
            "Point" => Kind::DatumPoint,
            "CoordinateSystem" => Kind::DatumFrame,
            "ShapeBinder" => Kind::ShapeBinder,
            "SubShapeBinder" => Kind::SubShapeBinder,
            w if w.starts_with("Feature") => Kind::Scripted,
            _ => Kind::Other,
        }
    }

    fn of_solid(what: &str, name: &str) -> Kind {
        if let Some(p) = Kind::primitive(what) {
            return Kind::Solid(p);
        }
        match what {
            "Extrusion" => Kind::Extrusion,
            "Revolution" => Kind::Revolve,
            "Cut" => Kind::Cut,
            "Fuse" => Kind::Fuse,
            "Common" => Kind::Common,
            "MultiFuse" => Kind::MultiFuse,
            "MultiCommon" => Kind::MultiCommon,
            "Fillet" => Kind::PartFillet,
            "Chamfer" => Kind::PartChamfer,
            "Mirroring" => Kind::PartMirroring,
            "Offset" => Kind::PartOffset,
            "Thickness" => Kind::PartThickness,
            "Loft" => Kind::PartLoft,
            "Sweep" => Kind::PartSweep,
            "Compound" | "Compound2" => Kind::Compound,
            "Refine" => Kind::Refine,
            "DatumPlane" => Kind::DatumPlane,
            "DatumLine" => Kind::DatumLine,
            "DatumPoint" => Kind::DatumPoint,
            "Feature" if name.ends_with("Python") => Kind::Scripted,
            "Feature" => Kind::Shape,
            _ if name.ends_with("Python") => Kind::Scripted,
            _ => Kind::Other,
        }
    }

    /// Whether it is a step of a body: its shape the body as it leaves it.
    pub fn is_step(self) -> bool {
        matches!(
            self,
            Kind::Pad
                | Kind::Pocket
                | Kind::Revolution
                | Kind::Groove
                | Kind::Fillet
                | Kind::Chamfer
                | Kind::Draft
                | Kind::Thickness
                | Kind::Hole
                | Kind::Loft { .. }
                | Kind::Pipe { .. }
                | Kind::Helix { .. }
                | Kind::Primitive { .. }
                | Kind::Mirrored
                | Kind::LinearPattern
                | Kind::PolarPattern
                | Kind::Scaled
                | Kind::MultiTransform
                | Kind::BodyBoolean
                | Kind::BaseFeature
        )
    }

    /// Whether it places other things and has no shape of its own steps.
    pub fn is_datum(self) -> bool {
        matches!(
            self,
            Kind::DatumPlane | Kind::DatumLine | Kind::DatumPoint | Kind::DatumFrame
        )
    }
}

/// One object of the file.
#[derive(Clone, Debug)]
pub struct Object {
    /// Its lasting name, which links name it by.
    pub name: String,
    /// What the user called it.
    pub label: String,
    pub kind: Kind,
    /// The type's name as the file writes it, for a report.
    pub type_name: String,
    /// Whether it was showing when it was saved, where the file says.
    pub shown: Option<bool>,
    props: BTreeMap<String, Value>,
}

impl Object {
    /// Whether a script there makes it as a solid of its own, no step of a body
    /// and no flat drawing.
    pub fn scripted_alone(&self) -> bool {
        self.type_name.split_once("::") == Some(("Part", "FeaturePython"))
    }

    /// Whether a script there makes it, not a shape one left with no steps.
    pub fn is_script(&self) -> bool {
        self.type_name.ends_with("Python")
    }

    /// Whether it is a flat drawing that is no sketch.
    pub fn drawn_flat(&self) -> bool {
        self.type_name.contains("Part2DObject")
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.props.get(name)
    }

    pub fn has(&self, name: &str) -> bool {
        self.props.contains_key(name)
    }

    pub fn properties(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.props.iter().map(|(k, v)| (k.as_str(), v))
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        match self.get(name)? {
            Value::Number(v) => Some(*v),
            Value::Whole(v) => Some(*v as f64),
            _ => None,
        }
    }

    pub fn whole(&self, name: &str) -> Option<i64> {
        match self.get(name)? {
            Value::Whole(v) => Some(*v),
            Value::Choice { index, .. } => Some(*index),
            _ => None,
        }
    }

    pub fn is_on(&self, name: &str) -> bool {
        matches!(self.get(name), Some(Value::Switch(true)))
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        match self.get(name)? {
            Value::Text(t) => Some(t),
            _ => None,
        }
    }

    /// The links property `name` holds, in order; none where it has none.
    pub fn links(&self, name: &str) -> &[Link] {
        match self.get(name) {
            Some(Value::Links(l)) => l,
            _ => &[],
        }
    }

    /// The one object property `name` links, if it links one.
    pub fn link(&self, name: &str) -> Option<&Link> {
        self.links(name).first().filter(|l| !l.object.is_empty())
    }

    pub fn placement(&self, name: &str) -> Option<Placement> {
        match self.get(name)? {
            Value::Placement(p) => Some(*p),
            _ => None,
        }
    }

    pub fn vector(&self, name: &str) -> Option<[f64; 3]> {
        match self.get(name)? {
            Value::Vector(v) => Some(*v),
            _ => None,
        }
    }

    /// The word chosen of those property `name` offers; none where the file
    /// does not list them.
    pub fn choice(&self, name: &str) -> Option<&str> {
        match self.get(name)? {
            Value::Choice { index, list } => {
                list.get(usize::try_from(*index).ok()?).map(String::as_str)
            }
            _ => None,
        }
    }

    /// Whether it is a link: to an object of this file or another's.
    pub fn is_link(&self) -> bool {
        matches!(
            self.kind,
            Kind::ObjectLink | Kind::LinkElement | Kind::LinkGroup
        )
    }

    /// The curves property `name` holds (a sketch's `Geometry`, and its
    /// `ExternalGeo`, the two axes first).
    pub fn curves(&self, name: &str) -> &[sketch::Curve] {
        match self.get(name) {
            Some(Value::Curves(c)) => c,
            _ => &[],
        }
    }

    /// A sketch's relations.
    pub fn relations(&self, name: &str) -> &[sketch::Relation] {
        match self.get(name) {
            Some(Value::Relations(r)) => r,
            _ => &[],
        }
    }

    /// The entry its shape is in.
    pub fn shape_entry(&self) -> Option<&str> {
        self.shape_of("Shape")
    }

    pub fn shape_of(&self, name: &str) -> Option<&str> {
        match self.get(name)? {
            Value::Entry(e) if !e.is_empty() => Some(e),
            _ => None,
        }
    }

    /// What works its values out: each a property's path and its formula.
    pub fn formulas(&self) -> &[(String, String)] {
        match self.get("ExpressionEngine") {
            Some(Value::Formulas(f)) => f,
            _ => &[],
        }
    }
}

/// The edges of a fillet or a chamfer whose edges are in an entry of their
/// own: each by its number, with its size at its start and its end, mm. None
/// where the entry is not that.
pub fn edge_sizes(bytes: &[u8]) -> Option<Vec<(u32, f64, f64)>> {
    const ROW: usize = 20;
    let (count, rows) = bytes.split_first_chunk::<4>()?;
    let count = u32::from_le_bytes(*count) as usize;
    if count == 0 || rows.len() < count.checked_mul(ROW)? {
        return None;
    }
    rows.chunks_exact(ROW)
        .take(count)
        .map(|r| {
            let edge = i32::from_le_bytes(r[..4].try_into().ok()?);
            let size = |at: usize| {
                let v = f64::from_le_bytes(r.get(at..at + 8)?.try_into().ok()?);
                (v.is_finite() && v >= 0.0).then_some(v)
            };
            Some((u32::try_from(edge).ok()?, size(4)?, size(12)?))
        })
        .collect()
}

/// The places a row of links puts each of its elements: a count, then a point
/// and a quaternion each, in doubles or in floats. None where the entry is not
/// that.
pub fn places(bytes: &[u8]) -> Option<Vec<Placement>> {
    let (count, rows) = bytes.split_first_chunk::<4>()?;
    let count = u32::from_le_bytes(*count) as usize;
    let doubles = rows.len() == count.checked_mul(7 * 8)?;
    if !doubles && rows.len() != count.checked_mul(7 * 4)? {
        return None;
    }
    let number = |at: usize| -> Option<f64> {
        let v = if doubles {
            f64::from_le_bytes(rows.get(at * 8..at * 8 + 8)?.try_into().ok()?)
        } else {
            f32::from_le_bytes(rows.get(at * 4..at * 4 + 4)?.try_into().ok()?).into()
        };
        v.is_finite().then_some(v)
    };
    (0..count)
        .map(|i| {
            let at = |k: usize| number(i * 7 + k);
            let turn = [at(3)?, at(4)?, at(5)?, at(6)?];
            let n = turn.iter().map(|v| v * v).sum::<f64>().sqrt();
            Some(Placement {
                at: [at(0)?, at(1)?, at(2)?],
                turn: if n < 1e-12 {
                    Placement::NONE.turn
                } else {
                    turn.map(|v| v / n)
                },
            })
        })
        .collect()
}

type Zip = zip::ZipArchive<std::io::Cursor<Vec<u8>>>;

/// A file read: its objects in the order it lists them.
pub struct File {
    /// The program's version that saved it, as it says ("0.19R24291 (Git)").
    pub program: String,
    pub label: String,
    objects: Vec<Object>,
    by_name: HashMap<String, usize>,
    zip: std::sync::Mutex<Zip>,
    /// What has been unpacked so far, held to [`TOTAL_LIMIT`].
    unpacked: std::sync::atomic::AtomicU64,
}

impl std::fmt::Debug for File {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "File({} objects)", self.objects.len())
    }
}

/// An entry unpacked, no more than `most` bytes of it, whatever size it says
/// it is.
fn unpack(zip: &mut Zip, name: &str, most: u64) -> Result<Option<Vec<u8>>, ReadError> {
    let entry = match zip.by_name(name) {
        Ok(e) => e,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(ReadError::NotZip(e.to_string())),
    };
    if entry.size() > most {
        return Err(ReadError::TooLarge(name.to_owned()));
    }
    let mut out = Vec::with_capacity(entry.size().min(1 << 20) as usize);
    entry.take(most + 1).read_to_end(&mut out)?;
    if out.len() as u64 > most {
        return Err(ReadError::TooLarge(name.to_owned()));
    }
    Ok(Some(out))
}

/// Whether `text`'s elements nest deeper than [`DEPTH_LIMIT`]: looked at
/// before the parser, which takes a frame of the stack an element. Tags
/// inside a comment or an attribute only make it say so too early, which no
/// file FreeCAD writes comes near.
fn too_deep(text: &str) -> bool {
    let b = text.as_bytes();
    let (mut depth, mut i) = (0usize, 0usize);
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        match b.get(i + 1) {
            Some(b'/') => depth = depth.saturating_sub(1),
            Some(b'!' | b'?') => {}
            _ => {
                // to the tag's end, past quoted values
                let mut quote = 0u8;
                let mut j = i + 1;
                while j < b.len() {
                    match b[j] {
                        q @ (b'"' | b'\'') if quote == 0 => quote = q,
                        q if q == quote => quote = 0,
                        b'>' if quote == 0 => break,
                        _ => {}
                    }
                    j += 1;
                }
                if b.get(j.wrapping_sub(1)) != Some(&b'/') {
                    depth += 1;
                    if depth > DEPTH_LIMIT {
                        return true;
                    }
                }
                i = j;
            }
        }
        i += 1;
    }
    false
}

/// Characters XML does not allow, which older versions wrote as they were in
/// a label or a comment, taken out.
fn legal(text: String) -> String {
    let bad = |c: char| {
        (c < ' ' && !matches!(c, '\t' | '\n' | '\r')) || c == '\u{fffe}' || c == '\u{ffff}'
    };
    if text.contains(bad) {
        text.replace(bad, "")
    } else {
        text
    }
}

/// An entry's XML, its elements no deeper and no more than the limits.
fn parsed(text: &str) -> Result<roxmltree::Document<'_>, ReadError> {
    if too_deep(text) {
        return Err(ReadError::Xml("its elements nest too deep".into()));
    }
    let options = roxmltree::ParsingOptions {
        nodes_limit: NODE_LIMIT,
        ..Default::default()
    };
    roxmltree::Document::parse_with_options(text, options)
        .map_err(|e| ReadError::Xml(e.to_string()))
}

/// What was showing, from the entry the program's window wrote; a file saved
/// without a window, or one whose entry does not read, says nothing.
fn shown(zip: &mut Zip, unpacked: &mut u64) -> HashMap<String, bool> {
    let Ok(Some(xml)) = unpack(zip, "GuiDocument.xml", XML_LIMIT) else {
        return HashMap::new();
    };
    *unpacked += xml.len() as u64;
    let text = legal(String::from_utf8_lossy(&xml).into_owned());
    let Ok(doc) = parsed(&text) else {
        return HashMap::new();
    };
    doc.descendants()
        .filter(|n| n.has_tag_name("ViewProvider"))
        .filter_map(|n| {
            let name = n.attribute("name")?.to_owned();
            match value::properties(n).get("Visibility") {
                Some(Value::Switch(on)) => Some((name, *on)),
                _ => None,
            }
        })
        .collect()
}

/// The extension its files have.
pub const EXTENSION: &str = "FCStd";

/// Whether the file at `path` is one of these: by how it starts, a zip whose
/// first entry is the document, else, a zip of another order, by its name.
pub fn is_one(path: &std::path::Path) -> bool {
    const FIRST: &[u8] = b"Document.xml";
    let mut head = [0u8; 30 + FIRST.len()];
    let started = std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head));
    let zip = started.is_ok() && head.starts_with(b"PK\x03\x04");
    let named = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION));
    zip && (head.ends_with(FIRST) || named)
}

impl File {
    pub fn read(bytes: Vec<u8>) -> Result<File, ReadError> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|e| ReadError::NotZip(e.to_string()))?;
        if zip.len() > ENTRY_COUNT_LIMIT {
            return Err(ReadError::TooLarge("its list of entries".into()));
        }
        let xml = unpack(&mut zip, "Document.xml", XML_LIMIT)?.ok_or(ReadError::NoDocument)?;
        let mut unpacked = xml.len() as u64;
        let text = legal(String::from_utf8_lossy(&xml).into_owned());
        let doc = parsed(&text)?;
        let root = doc.root_element();
        if !root.has_tag_name("Document") {
            return Err(ReadError::Xml("it is not a document's".into()));
        }
        let mut objects: Vec<Object> = vec![];
        let mut by_name = HashMap::new();
        let child = |name: &str| root.children().find(|c| c.has_tag_name(name));
        for o in child("Objects")
            .into_iter()
            .flat_map(|n| n.children())
            .filter(|n| n.has_tag_name("Object"))
        {
            let (Some(name), Some(ty)) = (o.attribute("name"), o.attribute("type")) else {
                continue;
            };
            if by_name.contains_key(name) {
                continue;
            }
            by_name.insert(name.to_owned(), objects.len());
            objects.push(Object {
                name: name.to_owned(),
                label: name.to_owned(),
                kind: Kind::of(ty),
                type_name: ty.to_owned(),
                shown: None,
                props: BTreeMap::new(),
            });
        }
        for o in child("ObjectData")
            .into_iter()
            .flat_map(|n| n.children())
            .filter(|n| n.has_tag_name("Object"))
        {
            let Some(at) = o.attribute("name").and_then(|n| by_name.get(n)) else {
                continue;
            };
            let props = value::properties(o);
            let object = &mut objects[*at];
            if let Some(Value::Text(l)) = props.get("Label")
                && !l.is_empty()
            {
                object.label = l.clone();
            }
            // a script's link to another object, or to an element of one: an
            // assembly add-on's
            if object.kind == Kind::Scripted && props.contains_key("LinkedObject") {
                object.kind = Kind::ObjectLink;
            }
            object.props = props;
        }
        let label = match value::properties(root).get("Label") {
            Some(Value::Text(t)) => t.clone(),
            _ => String::new(),
        };
        let program = root
            .attribute("ProgramVersion")
            .unwrap_or_default()
            .to_owned();
        drop(doc);
        let shown = shown(&mut zip, &mut unpacked);
        for o in &mut objects {
            o.shown = shown.get(&o.name).copied().or(match o.get("Visibility") {
                Some(Value::Switch(on)) => Some(*on),
                _ => None,
            });
        }
        Ok(File {
            program,
            label,
            objects,
            by_name,
            zip: std::sync::Mutex::new(zip),
            unpacked: unpacked.into(),
        })
    }

    pub fn objects(&self) -> &[Object] {
        &self.objects
    }

    pub fn object(&self, name: &str) -> Option<&Object> {
        self.by_name.get(name).map(|i| &self.objects[*i])
    }

    /// An entry of the zip (a saved shape), unpacked; none where the file has
    /// no such entry or it is empty, as a shape that is none is saved.
    pub fn entry(&self, name: &str) -> Result<Option<Vec<u8>>, ReadError> {
        use std::sync::atomic::Ordering;
        let left = TOTAL_LIMIT.saturating_sub(self.unpacked.load(Ordering::Relaxed));
        let mut zip = self.zip.lock().unwrap_or_else(|e| e.into_inner());
        let out = unpack(&mut zip, name, SHAPE_LIMIT.min(left))?;
        if let Some(b) = &out {
            self.unpacked.fetch_add(b.len() as u64, Ordering::Relaxed);
        }
        Ok(out.filter(|b| !b.is_empty()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn packed(xml: &str) -> Vec<u8> {
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let options = zip::write::SimpleFileOptions::default();
        out.start_file("Document.xml", options).unwrap();
        out.write_all(xml.as_bytes()).unwrap();
        out.start_file("Pad.Shape.brp", options).unwrap();
        out.write_all(b"a shape").unwrap();
        out.finish().unwrap().into_inner()
    }

    #[test]
    fn a_pads_numbers_links_and_shape_are_read() {
        let file = File::read(packed(include_str!("../tests/files/pad.xml"))).unwrap();
        let pad = file.object("Pad").unwrap();
        assert_eq!(pad.kind, Kind::Pad);
        assert_eq!(pad.number("Length"), Some(12.5));
        assert!(pad.is_on("Midplane"));
        assert_eq!(pad.link("UpToFace").unwrap().elements, ["Face3"]);
        let shape = file.entry(pad.shape_entry().unwrap()).unwrap().unwrap();
        assert_eq!(shape, b"a shape");
        assert!(file.entry("Gone.brp").unwrap().is_none());
    }

    #[test]
    fn what_is_no_such_file_is_refused_not_a_crash() {
        assert!(matches!(
            File::read(b"not a zip".to_vec()),
            Err(ReadError::NotZip(_))
        ));
        assert!(matches!(
            File::read(packed("<Document>")),
            Err(ReadError::Xml(_))
        ));
        assert!(matches!(
            File::read(packed("<Other/>")),
            Err(ReadError::Xml(_))
        ));
        let deep = format!("{}{}", "<a>".repeat(100_000), "</a>".repeat(100_000));
        assert!(matches!(File::read(packed(&deep)), Err(ReadError::Xml(_))));
    }

    #[test]
    fn a_number_that_is_none_is_not_read() {
        let file = File::read(packed(include_str!("../tests/files/no-numbers.xml"))).unwrap();
        let pad = file.object("Pad").unwrap();
        assert_eq!((pad.number("Length"), pad.number("Length2")), (None, None));
    }
}
