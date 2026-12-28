//! What a part's bodies are made of and finished with: the Materials tab's two sections, materials (steel,
//! aluminium, plastics) and finishes (paint, powder coat, plating).
//!
//! A body has a material and a finish, either unset. What it looks like is
//! its finish's look, or with no finish (Raw, the default) its material's;
//! with neither, the modelling look. A material applied under a finish
//! leaves it on, so it does not show; a notice says so. The library lives outside the part,
//! in a file in the folder Settings names;
//! the part keeps each body's material and finish by the entry's id. A part
//! changes no library entry: one
//! changed in a part is the part's own, a copy standing in for the
//! library's there ([`Library::with_own`]), kept in the part's file. An
//! edit of the library itself (its categories) is still one step of the
//! part's Undo: `apply_change` brings an edit undone or redone back into
//! a library changed since. The built-ins are not renamed or deleted, as
//! a drawing's standard styles.
//!
//! Each section's entries are in categories: what an entry is, Metals or Foams, or what it is for,
//! 3D Printing or Model Aircraft ([`Category::by_use`]), in as many as fit (Balsa is a wood and a
//! model aircraft's), a category inside another if it likes (Metals › Ferrous). The tab shows them
//! as a tree, an entry under each of its categories. Categories took the place of folders (one
//! place a row, as the drawing's styles have): a library with folders has each made a category of
//! that name.
//!
//! The library file (`library.json`) says its format ([`FORMAT`]): 2 since
//! categories, 3 since folders became categories, 5 since bend tables were checked
//! against what they cite and the user can keep their own, 6 since stone and
//! plaster. One from before is
//! brought up to date when it is read ([`Library::upgrade`]): the app's
//! categories come in with the built-ins in them, its folders become
//! categories, and built-ins added since (the drone builder's foams, woods
//! and laminates) join it; nothing in it is lost.
//!
//! An entry is its id, a UUID, and its name only what the user reads and
//! edits, so a rename changes the
//! library alone and an entry can one day be kept in Imbrex. A built-in's
//! id is the same on every computer ([`derived_id`] of its kind and name),
//! and so is that of an entry from before ids, a library's, a part's own
//! or one its bodies use, which is given its id as it is read: nothing
//! from before is rewritten. A reference to an entry (a body's material, a
//! display state's finish) is its id; one from before ids, or a name typed
//! in a script or the Terminal, is its name, which [`Library::material`]
//! and the rest take too ([`find_ref`]). Names may repeat across a part's
//! sections: the panel tells them apart by section.

use crate::mass::{Empty, Fill, MassBody, Tensor};
use cad_words::core::materials as words;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The library file's format: 2 since categories, 3 since
/// folders became categories and categories say whether they are by use, 4 since a material has a bend table, 5 since those
/// tables were checked against what they cite and the user can keep their own, 6 since
/// the Stone and Plaster category, 7 since each entry has an id, 8 since a material has versions, 9 since the app's woods have a grain; a file that says none is from before (folders, no categories).
pub const FORMAT: u32 = 9;

/// The namespace an id derived from a name is made in: fixed,
/// so every computer derives the same.
const ID_SPACE: uuid::Uuid = uuid::Uuid::from_u128(0xd6b65d9d1841486b8689417ec5daf510);

/// The id of an entry named `name` that was given none: a
/// built-in's, and that of an entry from before ids (in a library, a part's
/// own, the entries a part's bodies use), the same on every computer, so a
/// part and the library it was made with agree without either rewritten.
pub fn derived_id(kind: LookKind, name: &str) -> String {
    uuid::Uuid::new_v5(&ID_SPACE, format!("{}/{name}", kind.arg()).as_bytes()).to_string()
}

/// A new entry's id: one no entry had before.
pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// Whether `r` is written as an id, not a name.
fn is_id(r: &str) -> bool {
    uuid::Uuid::try_parse(r).is_ok()
}

/// Where the entry `r` refers to is among `entries`: the one of that id;
/// else, `r` being a name, the one an entry of that name from before ids
/// was given ([`derived_id`]: renamed since, it is found still); else the
/// first of that name (one typed).
fn find_ref<T>(
    entries: &[T],
    kind: LookKind,
    r: &str,
    id: impl Fn(&T) -> &str,
    name: impl Fn(&T) -> &str,
) -> Option<usize> {
    if let Some(i) = entries.iter().position(|e| id(e) == r) {
        return Some(i);
    }
    if r.is_empty() || is_id(r) {
        return None;
    }
    let derived = derived_id(kind, r);
    entries
        .iter()
        .position(|e| id(e) == derived)
        .or_else(|| entries.iter().position(|e| name(e) == r))
}

/// Reads a section's entries, each without an id given the one its name
/// derives.
fn materials_with_ids<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Material>, D::Error> {
    let mut v = Vec::<Material>::deserialize(d)?;
    for m in v.iter_mut().filter(|m| m.id.is_empty()) {
        m.id = derived_id(LookKind::Material, &m.name);
    }
    Ok(v)
}

/// As [`materials_with_ids`].
fn finishes_with_ids<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Finish>, D::Error> {
    let mut v = Vec::<Finish>::deserialize(d)?;
    for f in v.iter_mut().filter(|f| f.id.is_empty()) {
        f.id = derived_id(LookKind::Finish, &f.name);
    }
    Ok(v)
}

/// Why the library refused an edit; its message is what the user reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryError {
    /// Saved to a library that has another of its name.
    InLibrary {
        kind: &'static str,
        name: String,
    },
    /// Nothing typed: what is renamed ("material", "category") needs a name.
    Blank(&'static str),
    BuiltinRenamed(String),
    BuiltinDeleted(String),
    Taken {
        kind: &'static str,
        name: String,
    },
    Missing {
        kind: &'static str,
        name: String,
    },
    NoCategory(String),
    CategoryTaken(String),
    OtherSection(String),
    InsideItself(String),
    WrongSection {
        category: String,
        of: &'static str,
        not: &'static str,
    },
}

impl LibraryError {
    /// Its words, in the language showing wherever they are drawn.
    pub fn text(&self) -> cad_words::Text {
        match self {
            LibraryError::InLibrary { kind, name } => {
                cad_words::core::materials::the_library_has_a_kind_called(kind, name)
            }
            LibraryError::Blank(v0) => cad_words::core::materials::a_value_needs_a_name(v0),
            LibraryError::BuiltinRenamed(v0) => {
                cad_words::core::materials::value_is_built_in_it_can(v0)
            }
            LibraryError::BuiltinDeleted(v0) => {
                cad_words::core::materials::value_is_built_in_it_can_2(v0)
            }
            LibraryError::Taken { kind, name } => {
                cad_words::core::materials::there_is_already_a_kind_called(kind, name)
            }
            LibraryError::Missing { kind, name } => {
                cad_words::core::materials::no_kind_called_name(kind, name)
            }
            LibraryError::NoCategory(v0) => cad_words::core::materials::no_category_value(v0),
            LibraryError::CategoryTaken(v0) => {
                cad_words::core::materials::there_is_already_a_category_called(v0)
            }
            LibraryError::OtherSection(v0) => {
                cad_words::core::materials::value_is_a_category_of_the(v0)
            }
            LibraryError::InsideItself(v0) => {
                cad_words::core::materials::value_cannot_go_inside_itself(v0)
            }
            LibraryError::WrongSection { category, of, not } => {
                cad_words::core::materials::category_is_a_category_of_of(category, not, of)
            }
        }
    }
}

impl std::fmt::Display for LibraryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text().render())
    }
}

impl std::error::Error for LibraryError {}

/// The Materials tab's sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LookKind {
    Material,
    Finish,
}

impl LookKind {
    pub const ALL: [LookKind; 2] = [LookKind::Material, LookKind::Finish];

    pub fn arg(self) -> &'static str {
        match self {
            LookKind::Material => "material",
            LookKind::Finish => "finish",
        }
    }

    pub fn parse(s: &str) -> Option<LookKind> {
        LookKind::ALL.into_iter().find(|k| k.arg() == s)
    }

    /// "material" or "finish": an id the messages choose their word by,
    /// never shown as it is ([`plural`](Self::plural) too).
    pub fn noun(self) -> &'static str {
        match self {
            LookKind::Material => "material",
            LookKind::Finish => "finish",
        }
    }

    pub fn plural(self) -> &'static str {
        match self {
            LookKind::Material => "materials",
            LookKind::Finish => "finishes",
        }
    }
}

/// A colour as the user picks it: 8-bit sRGB, `"#rrggbb"` in JSON.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    pub fn hex(self) -> String {
        let [r, g, b] = self.0;
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// `#rrggbb` or `rrggbb`, any case.
    pub fn parse(s: &str) -> Option<Rgb> {
        let s = s.trim().trim_start_matches('#');
        if s.len() != 6 || !s.is_ascii() {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
        Some(Rgb([byte(0)?, byte(2)?, byte(4)?]))
    }

    /// 0..1 per channel, still sRGB.
    pub fn unit(self) -> [f32; 3] {
        self.0.map(|v| v as f32 / 255.0)
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Rgb::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("not a colour: {s}")))
    }
}

/// How a surface looks, as physically based renderers describe it: its
/// colour (a metal's reflection colour, else its paint's), whether it is
/// a metal, how rough (0 mirror, 1 chalk), how clear (0 opaque, 1 as
/// clear as glass gets: what is behind shows through), and
/// how much clear lacquer is over it (0 none, 1 a full coat: car paint, a
/// coated plastic, its own glossy reflection over the base's).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub color: Rgb,
    pub metallic: f32,
    pub roughness: f32,
    #[serde(default, skip_serializing_if = "is_opaque")]
    pub clear: f32,
    #[serde(default, skip_serializing_if = "is_uncoated")]
    pub coat: f32,
    /// A wood's grain, its colour the wood's as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wood: Option<Wood>,
}

/// How a wood's grain is: drawn from where in its body each
/// point is (`cad-render`'s `grain.rs`), so it needs no picture. The grain
/// is lighter and darker about the look's colour: from afar it is that colour.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wood {
    /// From one year's ring to the next, mm.
    pub rings: f32,
    /// How much darker late wood is than early: 0 not at all, 1 a softwood's.
    pub contrast: f32,
    /// How far the rings wander: 0 straight, 1 wild.
    pub waves: f32,
    /// How open its pores are: 0 none to see, 1 an oak's.
    pub pores: f32,
    /// Made up of boards this wide, side by side, mm; 0 of one piece.
    #[serde(default)]
    pub boards: f32,
    /// Plywood, of layers this thick, mm, each one's grain across the next's;
    /// 0 solid wood.
    #[serde(default)]
    pub plies: f32,
}

impl Wood {
    /// Solid wood, of one piece.
    pub const fn of(rings: f32, contrast: f32, waves: f32, pores: f32) -> Wood {
        Wood {
            rings,
            contrast,
            waves,
            pores,
            boards: 0.0,
            plies: 0.0,
        }
    }
}

impl Default for Wood {
    fn default() -> Self {
        OAK
    }
}

fn is_opaque(clear: &f32) -> bool {
    *clear <= 0.0
}

fn is_uncoated(coat: &f32) -> bool {
    *coat <= 0.0
}

impl Look {
    pub const fn new(rgb: [u8; 3], metallic: f32, roughness: f32) -> Look {
        Look {
            color: Rgb(rgb),
            metallic,
            roughness,
            clear: 0.0,
            coat: 0.0,
            wood: None,
        }
    }

    /// The same, see-through.
    pub const fn clear(self, clear: f32) -> Look {
        Look { clear, ..self }
    }

    /// The same, lacquered.
    pub const fn coated(self, coat: f32) -> Look {
        Look { coat, ..self }
    }

    /// The same, a wood of this grain.
    pub const fn grained(self, wood: Wood) -> Look {
        Look {
            wood: Some(wood),
            ..self
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    /// What it is: a body names it by this, through renames.
    #[serde(default)]
    pub id: String,
    /// What the user reads and edits.
    pub name: String,
    /// A part's copy of a library entry: that entry's id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// A part's own entry that came with the bodies an Import brought from
    /// another part: listed under Imported Materials.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub imported: bool,
    /// The organisation's, kept in Imbrex: the revision this
    /// is. Of a part's copy, the one it was copied from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u32>,
    /// The folder it sat in, in a file from before format 3: made a
    /// category by [`Library::upgrade`], then gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    pub look: Look,
    /// kg/m³, solid.
    pub density: f64,
    /// The material it is a version of, by id: shown under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// How much of a body it fills: 3D printed, or a share all through; none,
    /// it is solid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Fill>,
    /// The categories it is in, by id, none or many.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    /// K by thickness and radius over thickness, for bending it as sheet metal;
    /// none: a sheet of it takes a K typed. A part takes its own copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bends: Option<crate::sheet_metal::BendTable>,
}

impl Material {
    /// What a body of it weighs, from the engine's measures of it at unit
    /// density; `empty` where a print of it has no plastic. None for a print
    /// whose empty part has not been worked out, never the solid's weight.
    pub fn weigh(
        &self,
        volume: f64,
        centre: [f64; 3],
        unit_inertia: &Tensor,
        empty: Option<&Empty>,
    ) -> Option<MassBody> {
        let of = |density: f64| MassBody::of(density, volume, centre, unit_inertia);
        match self.fill {
            None => Some(of(self.density)),
            Some(Fill::Share { share }) => Some(of(self.density * share)),
            Some(Fill::Printed(_)) => of(self.density).less(self.density, empty?),
        }
    }

    /// Its density as a body of it has it, kg/m³: none for a print, whose
    /// weight hangs on the body's shape.
    pub fn bulk(&self) -> Option<f64> {
        match self.fill {
            None => Some(self.density),
            Some(Fill::Share { share }) => Some(self.density * share),
            Some(Fill::Printed(_)) => None,
        }
    }

    /// How it is printed, when it is.
    pub fn printed(&self) -> Option<&crate::mass::Printed> {
        match &self.fill {
            Some(Fill::Printed(p)) => Some(p),
            _ => None,
        }
    }
}

/// A share as a person types it: 15 for 0.15, to a tenth.
pub fn percent(share: f64) -> cad_words::Shown {
    let p = (share * 1000.0).round() / 10.0;
    cad_words::Shown::new(p.to_string())
}

/// What a version filled so is called under its material.
fn version_words(fill: &Fill) -> cad_words::Text {
    match fill {
        Fill::Printed(p) => words::walls_and_infill(percent(p.infill), p.walls),
        Fill::Share { share } => words::percent_density(percent(*share)),
    }
}

/// The name a version filled so is given. Kept with it, so in English in every
/// language, as every name the app gives: a library or a part is the same
/// whatever language it was made in.
pub fn version_name(base: &str, fill: &Fill) -> String {
    let full = words::version_of(base, version_words(fill));
    full.english()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Finish {
    /// As [`Material::id`].
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// As [`Material::from`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// As [`Material::imported`]: listed under Imported Finishes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub imported: bool,
    /// As [`Material::revision`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u32>,
    /// As [`Material::folder`]: read from an old file only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    pub look: Look,
    /// The categories it is in, by id, none or many.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
}

/// A folder of one section, in a file from before format 3: entries named
/// their folder. [`Library::upgrade`] makes each a category.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub kind: LookKind,
    pub name: String,
}

/// A category of one section: entries name the ones they
/// are in, by id, and a category names its parent, so the section's
/// categories are a tree; its place in [`Library::categories`] is its
/// place among its siblings. The id lasts through renames and moves, and
/// a new category's is one no category had before (see
/// [`Library::add_category`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub id: String,
    pub kind: LookKind,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// What an entry is for (3D Printing, Model Aircraft), not what it is
    /// (Metals, Foams): the tab shows these below a line.
    /// Read of a top category; one inside another goes where its top one
    /// does.
    #[serde(default, skip_serializing_if = "is_false")]
    pub by_use: bool,
}

impl Category {
    /// Its name to draw: one the library started with, not renamed, in the
    /// language showing, any other as the user named it. `name` is what is
    /// kept, sent and answered to a script, and its id what refers to it.
    pub fn shown_name(&self) -> &str {
        let said = match self.id.as_str() {
            "metals" => words::CATEGORY_METALS,
            "ferrous" => words::CATEGORY_FERROUS,
            "non-ferrous" => words::CATEGORY_NON_FERROUS,
            "plastics" => words::CATEGORY_PLASTICS,
            "woods" => words::CATEGORY_WOODS,
            "foams" => words::CATEGORY_FOAMS,
            "composites" => words::CATEGORY_COMPOSITES,
            "stone" => words::CATEGORY_STONE,
            "other" => words::CATEGORY_OTHER,
            "printing" => words::CATEGORY_PRINTING,
            "aircraft" => words::CATEGORY_AIRCRAFT,
            "paints" => words::CATEGORY_PAINTS,
            "platings" => words::CATEGORY_PLATINGS,
            "conversion" => words::CATEGORY_CONVERSION,
            _ => return &self.name,
        };
        match self.name == said.english() {
            true => said.text(),
            false => &self.name,
        }
    }
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Library {
    /// The file's format ([`FORMAT`]); 0 in one written before formats
    /// were (and in the part file's section of the entries its bodies
    /// use, which is never upgraded).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub format: u32,
    #[serde(default, deserialize_with = "materials_with_ids")]
    pub materials: Vec<Material>,
    #[serde(default, deserialize_with = "finishes_with_ids")]
    pub finishes: Vec<Finish>,
    /// Folders, in a file from before format 3: made categories by
    /// [`Library::upgrade`], then gone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<Folder>,
    /// Both sections' categories, each section's in its order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<Category>,
    /// Bend tables of the user's own, by a name of theirs: shops keep
    /// them by machine and tool as much as by material. A part takes a copy.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bend_tables: Vec<crate::sheet_metal::NamedBendTable>,
    /// Property templates of the user's own (My templates):
    /// each `from` its own `Library { id }`, lasting through renames. A
    /// model using one keeps a copy.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub property_templates: Vec<crate::properties::Template>,
    /// Which of the organisation's sketch entity templates each file in the
    /// templates folder was saved from or shared as, by the file's name: sharing it again makes that template's next
    /// version, whatever the file is called.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub template_origins: std::collections::BTreeMap<String, String>,
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

/// The fixed first row of each section: no material, or Raw (the
/// material shows). What their Apply sets is `None`.
pub const NO_MATERIAL: &str = "None";
pub const RAW: &str = "Raw";

/// A wood's grain, as most have it.
const OAK: Wood = Wood::of(3.2, 0.42, 0.35, 1.0);

fn wood(
    name: &str,
    rgb: [u8; 3],
    roughness: f32,
    density: f64,
    wood: Wood,
    categories: &[&str],
) -> Material {
    let mut m = material(name, rgb, 0.0, roughness, density, categories);
    m.look = m.look.grained(wood);
    m
}

fn material(
    name: &str,
    rgb: [u8; 3],
    metallic: f32,
    roughness: f32,
    density: f64,
    categories: &[&str],
) -> Material {
    Material {
        id: derived_id(LookKind::Material, name),
        name: name.into(),
        from: None,
        imported: false,
        revision: None,
        folder: None,
        look: Look::new(rgb, metallic, roughness),
        density,
        of: None,
        fill: None,
        categories: categories.iter().map(|c| (*c).to_owned()).collect(),
        bends: bends_of(name, categories),
    }
}

/// A built-in's bend table, each from something published and saying what (the table's
/// `source`): DIN 6935 for cold bending steel, nobody bending cast iron; the FAA's for
/// aluminium, as no standard for aluminium gives a K. Any other metal takes a K typed:
/// no number is made up for it.
fn bends_of(name: &str, categories: &[&str]) -> Option<crate::sheet_metal::BendTable> {
    use crate::sheet_metal::BendTable;
    if categories.contains(&"ferrous") && !name.contains("Cast") {
        Some(BendTable::din_6935())
    } else if name == "Aluminium" {
        Some(BendTable::faa_aircraft())
    } else {
        None
    }
}

impl Library {
    /// A bend table of the user's own, by its id.
    pub fn bend_table(&self, id: &str) -> Option<&crate::sheet_metal::NamedBendTable> {
        self.bend_tables.iter().find(|t| t.id == id)
    }

    /// Keeps `table` under `name`: as a new one, or in place of the one with this id.
    /// Its id, which lasts through renames. A name once among them, whatever its case:
    /// two by one name could not be told apart in a list.
    pub fn keep_bend_table(
        &mut self,
        id: Option<&str>,
        name: &str,
        table: crate::sheet_metal::BendTable,
    ) -> Result<String, cad_words::Text> {
        let name = name.trim();
        if name.is_empty() {
            return Err(words::A_BEND_TABLE_NEEDS_A_NAME.into());
        }
        if self
            .bend_tables
            .iter()
            .any(|t| Some(t.id.as_str()) != id && t.name.eq_ignore_ascii_case(name))
        {
            return Err(words::there_is_a_bend_table_called(name));
        }
        if let Some(id) = id
            && let Some(t) = self.bend_tables.iter_mut().find(|t| t.id == id)
        {
            t.name = name.to_owned();
            t.table = table;
            return Ok(t.id.clone());
        }
        // a number no table has now
        let id = (1..)
            .map(|n| format!("t{n}"))
            .find(|c| !self.bend_tables.iter().any(|t| &t.id == c))
            .expect("there is always a free number");
        self.bend_tables.push(crate::sheet_metal::NamedBendTable {
            id: id.clone(),
            name: name.to_owned(),
            table,
        });
        Ok(id)
    }

    pub fn forget_bend_table(&mut self, id: &str) {
        self.bend_tables.retain(|t| t.id != id);
    }

    /// A property template of the user's own, by its id.
    pub fn property_template(&self, id: &str) -> Option<&crate::properties::Template> {
        self.property_templates
            .iter()
            .find(|t| template_id(t) == Some(id))
    }

    /// Keeps the user's property templates as `list` says them, in its
    /// order (the Property Templates dialog's Save): each
    /// tidied, named once whatever the case, a new one given an id no other
    /// has. Nothing changes when one is refused.
    pub fn keep_property_templates(
        &mut self,
        list: &[crate::properties::Template],
    ) -> Result<(), cad_words::Text> {
        use crate::properties::TemplateFrom;
        let mut out: Vec<crate::properties::Template> = Vec::with_capacity(list.len());
        for t in list {
            let mut t = t.tidied().map_err(|e| e.0)?;
            if out.iter().any(|o| o.name.eq_ignore_ascii_case(&t.name)) {
                return Err(words::there_is_a_template_called_name(&t.name));
            }
            if template_id(&t).is_none() {
                let id = (1..)
                    .map(|n| format!("p{n}"))
                    .find(|c| {
                        !list
                            .iter()
                            .chain(&out)
                            .any(|o| template_id(o) == Some(c.as_str()))
                    })
                    .expect("there is always a free number");
                t.from = Some(TemplateFrom::Library { id });
            }
            out.push(t);
        }
        self.property_templates = out;
        Ok(())
    }
}

/// A library template's id.
pub fn template_id(t: &crate::properties::Template) -> Option<&str> {
    match &t.from {
        Some(crate::properties::TemplateFrom::Library { id }) => Some(id),
        _ => None,
    }
}

fn clear_material(
    name: &str,
    rgb: [u8; 3],
    roughness: f32,
    clear: f32,
    density: f64,
    categories: &[&str],
) -> Material {
    Material {
        look: Look::new(rgb, 0.0, roughness).clear(clear),
        ..material(name, rgb, 0.0, roughness, density, categories)
    }
}

fn finish(name: &str, rgb: [u8; 3], metallic: f32, roughness: f32, categories: &[&str]) -> Finish {
    Finish {
        id: derived_id(LookKind::Finish, name),
        name: name.into(),
        from: None,
        imported: false,
        revision: None,
        folder: None,
        look: Look::new(rgb, metallic, roughness),
        categories: categories.iter().map(|c| (*c).to_owned()).collect(),
    }
}

fn category(id: &str, kind: LookKind, name: &str, parent: Option<&str>) -> Category {
    Category {
        id: id.into(),
        kind,
        name: name.into(),
        parent: parent.map(str::to_owned),
        by_use: false,
    }
}

/// A top category of what entries are for (below the tab's line).
fn use_category(id: &str, kind: LookKind, name: &str) -> Category {
    Category {
        by_use: true,
        ..category(id, kind, name, None)
    }
}

/// The built-ins with a version of each that is printed, after it, printed as
/// slicers start: what a part's own versions are made from.
fn with_versions(materials: Vec<Material>) -> Vec<Material> {
    let mut out = Vec::with_capacity(materials.len());
    for m in materials {
        let printed = m.categories.iter().any(|c| c == "printing").then(|| {
            // as `version_name` gives it, in the names' own language
            let name = format!("{}, 2 Walls, 15% Infill", m.name);
            Material {
                id: derived_id(LookKind::Material, &name),
                name,
                of: Some(m.id.clone()),
                fill: Some(Fill::Printed(Default::default())),
                categories: vec![],
                ..m.clone()
            }
        });
        out.push(m);
        out.extend(printed);
    }
    out
}

impl Library {
    /// What every part starts with. Densities are typical values (kg/m³);
    /// metals' colours are their reflectance, as renderers take it.
    ///
    /// The drone builder's materials (the flight research) take
    /// their densities from:
    /// - EPP Foam, 30: hobby EPP sheet for RC models, "1.9 lb/ft³
    ///   (approximately 30 g/L)" (STRIX flat EPP, readymaderc.com); JSP
    ///   makes ARPRO EPP from 16 to 200 g/L.
    /// - EPO Foam, 30: moulded RC airframes of Sekisui's Piocelan, listed
    ///   at 16, 22.5, 26 and 30 g/L by their maker (tradekorea.com,
    ///   "EPO foam RC airplane"); the densest, as wings that take knocks
    ///   are.
    /// - XPS Foam (Depron), 40: extruded polystyrene, 40 kg/m³ the 3 mm
    ///   sheet and 33 the 6 mm (DIN 53420; Depron data sheet, Danfoss
    ///   DEVI 09/2020).
    /// - Balsa, 160: "about 160 kg/m³ (10 lb/ft³) for balsa" (Wood
    ///   Handbook, USDA FPL-GTR-190, 2010, ch. 4); model sheet runs from
    ///   about 100 (light) to 250 (firm) (Forest Products Journal,
    ///   "Properties and uses of balsa": specific gravities 0.10, 0.18,
    ///   0.25), so 160 is a medium sheet.
    /// - Birch Plywood, 700: Finnish birch ply sold as aircraft and model
    ///   plywood (Koskisen KoskiPly, Plytech Birch Model Ply, EN 636-2:
    ///   700 kg/m³ average; Metsä Wood birch, 680 at 65 % RH).
    /// - Carbon Fibre Laminate, 1600, and Glass Fibre Laminate, 1900:
    ///   woven carbon and E-glass in epoxy, 50 % fibre by volume
    ///   (Performance Composites, "Mechanical properties of carbon fibre
    ///   composite materials": 1.60 and 1.90 g/cm³). Hand-laid with more
    ///   resin, both are lighter by a little.
    ///
    /// Their looks are the raw material's as builders see it, by eye (no
    /// one publishes a foam's reflectance): EPP's usual black beads, EPO
    /// and Depron white, balsa pale and birch a little warmer, carbon's
    /// black under glossy epoxy, glass laminate pale green-grey.
    ///
    /// Stone and plaster (a part rendered in a made-up
    /// marble), typical densities: Marble and Granite 2700, Limestone 2500
    /// (a building limestone; they run from about 2200 to 2700), Concrete
    /// 2400 (plain, normal weight, EN 1991-1-1's 24 kN/m³), Plaster 1100
    /// (a casting plaster set and dry, by its water). Marble polished, the
    /// rest as they come.
    pub fn builtin() -> Library {
        use LookKind::{Finish as F, Material as M};
        Library {
            format: FORMAT,
            bend_tables: vec![],
            property_templates: vec![],
            template_origins: Default::default(),
            materials: with_versions(vec![
                material("Steel", [0xb4, 0xb6, 0xb9], 1.0, 0.38, 7850.0, &["ferrous"]),
                material(
                    "Stainless Steel",
                    [0xc6, 0xc7, 0xca],
                    1.0,
                    0.24,
                    8000.0,
                    &["ferrous"],
                ),
                material(
                    "Aluminium",
                    [0xdc, 0xde, 0xe1],
                    1.0,
                    0.32,
                    2700.0,
                    &["non-ferrous"],
                ),
                material(
                    "Cast Iron",
                    [0x8e, 0x8f, 0x92],
                    1.0,
                    0.62,
                    7200.0,
                    &["ferrous"],
                ),
                material(
                    "Titanium",
                    [0xbd, 0xb6, 0xac],
                    1.0,
                    0.36,
                    4430.0,
                    &["non-ferrous"],
                ),
                material(
                    "Brass",
                    [0xe6, 0xc7, 0x7e],
                    1.0,
                    0.28,
                    8500.0,
                    &["non-ferrous"],
                ),
                material(
                    "Copper",
                    [0xea, 0xab, 0x8e],
                    1.0,
                    0.3,
                    8960.0,
                    &["non-ferrous"],
                ),
                material(
                    "ABS",
                    [0xe4, 0xe2, 0xdc],
                    0.0,
                    0.42,
                    1050.0,
                    &["plastics", "printing"],
                ),
                material(
                    "Nylon",
                    [0xec, 0xe8, 0xdc],
                    0.0,
                    0.58,
                    1140.0,
                    &["plastics", "printing"],
                ),
                material(
                    "PLA",
                    [0xf2, 0xf2, 0xef],
                    0.0,
                    0.48,
                    1240.0,
                    &["plastics", "printing"],
                ),
                clear_material(
                    "Polycarbonate",
                    [0xd9, 0xe4, 0xec],
                    0.12,
                    0.72,
                    1200.0,
                    &["plastics", "printing"],
                ),
                clear_material(
                    "Acrylic",
                    [0xec, 0xf1, 0xf3],
                    0.05,
                    0.86,
                    1180.0,
                    &["plastics"],
                ),
                clear_material("Glass", [0xc9, 0xe2, 0xdc], 0.03, 0.9, 2500.0, &["other"]),
                material(
                    "Acetal",
                    [0xf5, 0xf4, 0xf0],
                    0.0,
                    0.36,
                    1410.0,
                    &["plastics"],
                ),
                material("PEEK", [0xc9, 0xb2, 0x8a], 0.0, 0.42, 1300.0, &["plastics"]),
                material("Rubber", [0x1e, 0x1e, 0x20], 0.0, 0.86, 1100.0, &["other"]),
                wood("Oak", [0xa8, 0x7d, 0x50], 0.68, 750.0, OAK, &["woods"]),
                wood(
                    "Balsa",
                    [0xe2, 0xcd, 0xa6],
                    0.78,
                    160.0,
                    Wood::of(2.4, 0.16, 0.2, 0.3),
                    &["woods", "aircraft"],
                ),
                wood(
                    "Birch Plywood",
                    [0xd6, 0xb8, 0x86],
                    0.66,
                    700.0,
                    Wood {
                        plies: 1.5,
                        ..Wood::of(9.0, 0.3, 0.75, 0.1)
                    },
                    &["woods", "aircraft"],
                ),
                wood(
                    "Walnut",
                    [0x6b, 0x4a, 0x34],
                    0.6,
                    640.0,
                    Wood::of(4.2, 0.6, 0.6, 0.55),
                    &["woods"],
                ),
                wood(
                    "Teak",
                    [0xa8, 0x74, 0x42],
                    0.62,
                    655.0,
                    Wood::of(3.6, 0.5, 0.4, 0.5),
                    &["woods"],
                ),
                wood(
                    "Mahogany",
                    [0x8a, 0x47, 0x2c],
                    0.58,
                    600.0,
                    Wood::of(6.0, 0.3, 0.5, 0.6),
                    &["woods"],
                ),
                wood(
                    "Maple",
                    [0xd8, 0xbb, 0x90],
                    0.6,
                    700.0,
                    Wood::of(3.0, 0.22, 0.5, 0.06),
                    &["woods"],
                ),
                wood(
                    "Pine",
                    [0xd9, 0xb0, 0x7a],
                    0.66,
                    510.0,
                    Wood::of(5.0, 0.95, 0.35, 0.0),
                    &["woods"],
                ),
                material(
                    "EPP Foam",
                    [0x3a, 0x3c, 0x3f],
                    0.0,
                    0.92,
                    30.0,
                    &["foams", "aircraft"],
                ),
                material(
                    "EPO Foam",
                    [0xec, 0xe9, 0xe1],
                    0.0,
                    0.88,
                    30.0,
                    &["foams", "aircraft"],
                ),
                material(
                    "XPS Foam (Depron)",
                    [0xf1, 0xf1, 0xee],
                    0.0,
                    0.72,
                    40.0,
                    &["foams", "aircraft"],
                ),
                material(
                    "Carbon Fibre Laminate",
                    [0x1f, 0x20, 0x23],
                    0.0,
                    0.26,
                    1600.0,
                    &["composites", "aircraft"],
                ),
                material(
                    "Glass Fibre Laminate",
                    [0xd3, 0xdb, 0xcf],
                    0.0,
                    0.32,
                    1900.0,
                    &["composites", "aircraft"],
                ),
                material("Marble", [0xec, 0xe8, 0xe1], 0.0, 0.22, 2700.0, &["stone"]),
                material("Granite", [0x8d, 0x8b, 0x89], 0.0, 0.48, 2700.0, &["stone"]),
                material(
                    "Limestone",
                    [0xd9, 0xcf, 0xbb],
                    0.0,
                    0.82,
                    2500.0,
                    &["stone"],
                ),
                material(
                    "Concrete",
                    [0xa6, 0xa4, 0x9f],
                    0.0,
                    0.88,
                    2400.0,
                    &["stone"],
                ),
                material("Plaster", [0xf0, 0xee, 0xe8], 0.0, 0.9, 1100.0, &["stone"]),
            ]),
            finishes: vec![
                finish("Gloss Paint", [0xb5, 0x1d, 0x1a], 0.0, 0.12, &["paints"]),
                finish("Matte Paint", [0x3a, 0x3f, 0x44], 0.0, 0.82, &["paints"]),
                Finish {
                    look: Look::new([0x1c, 0x3a, 0x7a], 0.0, 0.45).coated(1.0),
                    ..finish("Car Paint", [0, 0, 0], 0.0, 0.0, &["paints"])
                },
                finish(
                    "Black Powder Coat",
                    [0x16, 0x16, 0x18],
                    0.0,
                    0.5,
                    &["paints"],
                ),
                finish(
                    "White Powder Coat",
                    [0xec, 0xec, 0xe8],
                    0.0,
                    0.5,
                    &["paints"],
                ),
                finish(
                    "Chrome Plated",
                    [0xf0, 0xf1, 0xf4],
                    1.0,
                    0.04,
                    &["platings"],
                ),
                finish(
                    "Nickel Plated",
                    [0xdc, 0xd3, 0xc0],
                    1.0,
                    0.14,
                    &["platings"],
                ),
                finish("Zinc Plated", [0xcd, 0xd1, 0xd6], 1.0, 0.3, &["platings"]),
                finish(
                    "Black Oxide",
                    [0x2c, 0x2c, 0x30],
                    1.0,
                    0.45,
                    &["conversion"],
                ),
                finish(
                    "Black Anodised",
                    [0x26, 0x27, 0x2b],
                    1.0,
                    0.34,
                    &["conversion"],
                ),
                finish(
                    "Clear Anodised",
                    [0xd3, 0xd5, 0xd8],
                    1.0,
                    0.42,
                    &["conversion"],
                ),
            ],
            folders: Vec::new(),
            // what a part is made of first, then what it is for: Balsa is
            // a wood and a model aircraft's, PLA a plastic and printable
            categories: vec![
                category("metals", M, "Metals", None),
                category("ferrous", M, "Ferrous", Some("metals")),
                category("non-ferrous", M, "Non-ferrous", Some("metals")),
                category("plastics", M, "Plastics", None),
                category("woods", M, "Woods", None),
                category("foams", M, "Foams", None),
                category("composites", M, "Composites", None),
                category("stone", M, "Stone and Plaster", None),
                category("other", M, "Other", None),
                use_category("printing", M, "3D Printing"),
                use_category("aircraft", M, "Model Aircraft"),
                category("paints", F, "Paints", None),
                category("platings", F, "Platings", None),
                category("conversion", F, "Anodising and Oxides", None),
            ],
        }
    }

    /// The built-ins can be changed but not renamed, moved out or
    /// deleted: they are every part's. `r` as [`Library::material`] takes it.
    pub fn is_builtin(kind: LookKind, r: &str) -> bool {
        builtins().has(kind, r)
    }

    /// A section's entries' names, in the library's order.
    pub fn names(&self, kind: LookKind) -> Vec<String> {
        match kind {
            LookKind::Material => self.materials.iter().map(|m| m.name.clone()).collect(),
            LookKind::Finish => self.finishes.iter().map(|f| f.name.clone()).collect(),
        }
    }

    /// A section's entries' ids, in the library's order.
    pub fn ids(&self, kind: LookKind) -> Vec<String> {
        match kind {
            LookKind::Material => self.materials.iter().map(|m| m.id.clone()).collect(),
            LookKind::Finish => self.finishes.iter().map(|f| f.id.clone()).collect(),
        }
    }

    /// Where the entry `r` refers to is in its section ([`find_ref`]).
    fn index(&self, kind: LookKind, r: &str) -> Option<usize> {
        match kind {
            LookKind::Material => find_ref(&self.materials, kind, r, |m| &m.id, |m| &m.name),
            LookKind::Finish => find_ref(&self.finishes, kind, r, |f| &f.id, |f| &f.name),
        }
    }

    /// Whether `r` (an id, or a name from before ids or typed) is one of
    /// its entries.
    pub fn has(&self, kind: LookKind, r: &str) -> bool {
        self.index(kind, r).is_some()
    }

    /// Whether an entry of the section is called `name`, its name alone.
    pub fn named(&self, kind: LookKind, name: &str) -> bool {
        match kind {
            LookKind::Material => self.materials.iter().any(|m| m.name == name),
            LookKind::Finish => self.finishes.iter().any(|f| f.name == name),
        }
    }

    /// The material `r` refers to: its id, or a name ([`find_ref`]).
    pub fn material(&self, r: &str) -> Option<&Material> {
        self.index(LookKind::Material, r)
            .map(|i| &self.materials[i])
    }

    /// The finish `r` refers to, as [`Library::material`].
    pub fn finish(&self, r: &str) -> Option<&Finish> {
        self.index(LookKind::Finish, r).map(|i| &self.finishes[i])
    }

    /// The id of the entry `r` refers to.
    pub fn id_of(&self, kind: LookKind, r: &str) -> Option<&str> {
        match kind {
            LookKind::Material => self.material(r).map(|m| m.id.as_str()),
            LookKind::Finish => self.finish(r).map(|f| f.id.as_str()),
        }
    }

    /// The name of the entry `r` refers to: what a user reads of it.
    pub fn name_of(&self, kind: LookKind, r: &str) -> Option<&str> {
        match kind {
            LookKind::Material => self.material(r).map(|m| m.name.as_str()),
            LookKind::Finish => self.finish(r).map(|f| f.name.as_str()),
        }
    }

    /// Whether `a` and `b` refer to the same entry; two it lacks are the
    /// same when written alike.
    pub fn same(&self, kind: LookKind, a: &str, b: &str) -> bool {
        a == b
            || match (self.id_of(kind, a), self.id_of(kind, b)) {
                (Some(x), Some(y)) => x == y,
                _ => false,
            }
    }

    pub fn look_of(&self, kind: LookKind, r: &str) -> Option<Look> {
        match kind {
            LookKind::Material => self.material(r).map(|m| m.look),
            LookKind::Finish => self.finish(r).map(|f| f.look),
        }
    }

    /// A look to change in place.
    pub fn look_mut(&mut self, kind: LookKind, r: &str) -> Option<&mut Look> {
        let i = self.index(kind, r)?;
        Some(match kind {
            LookKind::Material => &mut self.materials[i].look,
            LookKind::Finish => &mut self.finishes[i].look,
        })
    }

    /// What a body looks like: its finish, else (Raw) its material, else
    /// nothing (the modelling look). An entry the library lacks is unset.
    pub fn look(&self, material: Option<&str>, finish: Option<&str>) -> Option<Look> {
        finish
            .and_then(|f| self.look_of(LookKind::Finish, f))
            .or_else(|| material.and_then(|m| self.look_of(LookKind::Material, m)))
    }

    /// A free name: `stem`, else `stem 2`, `stem 3`… The fixed rows'
    /// names are taken.
    pub fn free_name(&self, kind: LookKind, stem: &str) -> String {
        let taken = |n: &str| self.named(kind, n) || n == fixed_row(kind);
        if !taken(stem) {
            return stem.to_owned();
        }
        (2..)
            .map(|i| format!("{stem} {i}"))
            .find(|n| !taken(n))
            .unwrap_or_default()
    }

    /// A new entry like `base` (or a plain one, in no category), at the
    /// end of its section, with an id of its own. A copy is in its base's
    /// categories. Returns its name.
    pub fn add(&mut self, kind: LookKind, base: Option<&str>) -> String {
        let stem = match (kind, base.and_then(|b| self.name_of(kind, b))) {
            (_, Some(b)) => b.to_owned(),
            (LookKind::Material, _) => "Material".to_owned(),
            (LookKind::Finish, _) => "Finish".to_owned(),
        };
        let name = self.free_name(kind, &stem);
        match kind {
            LookKind::Material => {
                let mut m = base
                    .and_then(|b| self.material(b).cloned())
                    .unwrap_or_else(|| material("", [0xb8, 0xbb, 0xbf], 0.0, 0.45, 1000.0, &[]));
                m.name = name.clone();
                m.id = new_id();
                m.from = None;
                m.imported = false;
                m.revision = None;
                self.materials.push(m);
            }
            LookKind::Finish => {
                let mut f = base
                    .and_then(|b| self.finish(b).cloned())
                    .unwrap_or_else(|| finish("", [0x2f, 0x6f, 0xb3], 0.0, 0.3, &[]));
                f.name = name.clone();
                f.id = new_id();
                f.from = None;
                f.imported = false;
                f.revision = None;
                self.finishes.push(f);
            }
        }
        name
    }

    /// Renames the entry `from` refers to. Bodies name it by its id, so
    /// nothing else changes. Two entries of the library are
    /// never named alike.
    pub fn rename(&mut self, kind: LookKind, from: &str, to: &str) -> Result<(), LibraryError> {
        let to = to.trim();
        if to.is_empty() {
            return Err(LibraryError::Blank(kind.noun()));
        }
        let Some(i) = self.index(kind, from) else {
            return Err(LibraryError::Missing {
                kind: kind.noun(),
                name: from.to_owned(),
            });
        };
        let now = self.name_at(kind, i).to_owned();
        if to == now {
            return Ok(());
        }
        if Library::is_builtin(kind, from) {
            return Err(LibraryError::BuiltinRenamed(now));
        }
        if self.named(kind, to) || to == fixed_row(kind) {
            return Err(LibraryError::Taken {
                kind: kind.noun(),
                name: to.to_owned(),
            });
        }
        self.set_name_at(kind, i, to);
        Ok(())
    }

    fn name_at(&self, kind: LookKind, i: usize) -> &str {
        match kind {
            LookKind::Material => &self.materials[i].name,
            LookKind::Finish => &self.finishes[i].name,
        }
    }

    fn set_name_at(&mut self, kind: LookKind, i: usize, to: &str) {
        match kind {
            LookKind::Material => self.materials[i].name = to.to_owned(),
            LookKind::Finish => self.finishes[i].name = to.to_owned(),
        }
    }

    /// Deletes the entry `r` refers to (not a built-in). Bodies that name
    /// it are left to the caller.
    pub fn delete(&mut self, kind: LookKind, r: &str) -> Result<(), LibraryError> {
        let Some(i) = self.index(kind, r) else {
            return Err(LibraryError::Missing {
                kind: kind.noun(),
                name: r.to_owned(),
            });
        };
        if Library::is_builtin(kind, r) {
            return Err(LibraryError::BuiltinDeleted(
                self.name_at(kind, i).to_owned(),
            ));
        }
        match kind {
            LookKind::Material => {
                self.materials.remove(i);
            }
            LookKind::Finish => {
                self.finishes.remove(i);
            }
        }
        Ok(())
    }
}

/// A part's own entries: a
/// material or finish changed in a part is the part's, kept in its file,
/// and the library stays as it was. Held as a `Library` of no categories;
/// one of a library entry's id stands in for it in that part.
impl Library {
    /// The library a part sees: this one with `own` (the part's entries)
    /// over it, each in the place of the entry it shares an id with (and
    /// its categories), the rest after.
    pub fn with_own(&self, own: &Library) -> Library {
        let mut out = self.clone();
        for m in &own.materials {
            match out.materials.iter_mut().find(|x| x.id == m.id) {
                Some(x) => {
                    x.name.clone_from(&m.name);
                    x.look = m.look;
                    x.density = m.density;
                    x.fill = m.fill;
                    x.revision = m.revision;
                }
                None => out.materials.push(m.clone()),
            }
        }
        for f in &own.finishes {
            match out.finishes.iter_mut().find(|x| x.id == f.id) {
                Some(x) => {
                    x.name.clone_from(&f.name);
                    x.look = f.look;
                    x.revision = f.revision;
                }
                None => out.finishes.push(f.clone()),
            }
        }
        out
    }

    /// The entries of `from` that `refs` refer to (as bodies name them: an
    /// id, or a name from before ids), each once, that `sees` has none of,
    /// marked imported, in no category and copied from nothing here: what an Import brings of another part's materials or
    /// finishes. One `sees` has by its id but with other values (a part from
    /// before ids kept its own copy of a library entry under the library's
    /// id) comes in under an id of its own, or that of one imported before
    /// with its values: the ids there and here are returned, for the bodies
    /// imported naming it to be pointed at it. One the part has as its own
    /// already, `self` before this, stays as it is.
    pub fn take_imported(
        &mut self,
        from: &Library,
        sees: &Library,
        kind: LookKind,
        refs: &[String],
    ) -> Vec<(String, String)> {
        let mut moved: Vec<(String, String)> = vec![];
        for r in refs {
            let Some(id) = from.id_of(kind, r).map(str::to_owned) else {
                continue;
            };
            if moved.iter().any(|(there, _)| there == &id) {
                continue;
            }
            let here = if sees.holds(kind, &id) {
                // the part's own already (imported before, perhaps changed
                // since), or alike
                if self.holds(kind, &id) || from.same_as(sees, kind, &id) {
                    continue;
                }
                // its values under another id: one imported before with them
                // (the same file imported again), else a new one
                let before = self
                    .ids(kind)
                    .into_iter()
                    .find(|h| self.imported(kind, h) && from.alike(self, kind, &id, h));
                let here = before.clone().unwrap_or_else(new_id);
                moved.push((id.clone(), here.clone()));
                if before.is_some() {
                    continue;
                }
                here
            } else if self.holds(kind, &id) {
                continue;
            } else {
                id.clone()
            };
            match kind {
                LookKind::Material => {
                    if let Some(m) = from.materials.iter().find(|m| m.id == id) {
                        self.materials.push(Material {
                            id: here,
                            from: None,
                            imported: true,
                            categories: vec![],
                            folder: None,
                            ..m.clone()
                        });
                    }
                }
                LookKind::Finish => {
                    if let Some(f) = from.finishes.iter().find(|f| f.id == id) {
                        self.finishes.push(Finish {
                            id: here,
                            from: None,
                            imported: true,
                            categories: vec![],
                            folder: None,
                            ..f.clone()
                        });
                    }
                }
            }
        }
        moved
    }

    /// Whether the entry `id` is one an Import brought.
    pub fn imported(&self, kind: LookKind, id: &str) -> bool {
        match kind {
            LookKind::Material => self.materials.iter().any(|m| m.id == id && m.imported),
            LookKind::Finish => self.finishes.iter().any(|f| f.id == id && f.imported),
        }
    }

    /// The entry the entry `r` refers to was copied from (`from`): a part's
    /// copy's library entry, by id.
    pub fn from_of(&self, kind: LookKind, r: &str) -> Option<&str> {
        match kind {
            LookKind::Material => self.material(r)?.from.as_deref(),
            LookKind::Finish => self.finish(r)?.from.as_deref(),
        }
    }

    /// The id of the entry here copied from the entry `id` (one whose `from`
    /// it is), if there is one.
    pub fn copy_of(&self, kind: LookKind, id: &str) -> Option<&str> {
        match kind {
            LookKind::Material => self
                .materials
                .iter()
                .find(|m| m.from.as_deref() == Some(id))
                .map(|m| m.id.as_str()),
            LookKind::Finish => self
                .finishes
                .iter()
                .find(|f| f.from.as_deref() == Some(id))
                .map(|f| f.id.as_str()),
        }
    }

    /// Whether this holds an entry of exactly the id `id` (no name taken
    /// for it).
    pub fn holds(&self, kind: LookKind, id: &str) -> bool {
        self.ids(kind).iter().any(|x| x == id)
    }

    /// Whether the entry `id` here says what `other`'s of that id says: its
    /// name, look, density and bend table, its categories aside.
    pub fn same_as(&self, other: &Library, kind: LookKind, id: &str) -> bool {
        self.alike(other, kind, id, id)
    }

    /// Whether the entry `id` here and the entry `theirs` of `other` are
    /// alike, as [`Library::same_as`] compares them, whatever their ids.
    pub fn alike(&self, other: &Library, kind: LookKind, id: &str, theirs: &str) -> bool {
        if !self.holds(kind, id) || !other.holds(kind, theirs) {
            return false;
        }
        match kind {
            LookKind::Material => match (self.material(id), other.material(theirs)) {
                (Some(a), Some(b)) => {
                    a.name == b.name
                        && a.look == b.look
                        && a.density == b.density
                        && a.fill == b.fill
                        && a.bends == b.bends
                }
                _ => false,
            },
            LookKind::Finish => match (self.finish(id), other.finish(theirs)) {
                (Some(a), Some(b)) => a.name == b.name && a.look == b.look,
                _ => false,
            },
        }
    }

    /// The entry `id` made an entry of its own: a new id,
    /// `from` the one it had, so it stands apart from the library's entry
    /// it was taken from yet says which that was. The new id; none where
    /// there is no entry of that id.
    pub fn fork(&mut self, kind: LookKind, id: &str) -> Option<String> {
        let new = new_id();
        match kind {
            LookKind::Material => {
                let m = self.materials.iter_mut().find(|m| m.id == id)?;
                m.from = Some(std::mem::replace(&mut m.id, new.clone()));
                // the part's versions of it are of the part's own from here on
                for v in &mut self.materials {
                    if v.of.as_deref() == Some(id) {
                        v.of = Some(new.clone());
                    }
                }
            }
            LookKind::Finish => {
                let f = self.finishes.iter_mut().find(|f| f.id == id)?;
                f.from = Some(std::mem::replace(&mut f.id, new.clone()));
            }
        }
        Some(new)
    }

    /// What Revert to Library takes the entry `r` here (a part's own) back
    /// to in `app`, by id: the entry it was copied from, or `app`'s of its
    /// own id (a copy from before ids, standing in for it). None where it
    /// is the part's alone, or `app` no longer has what it came from (a
    /// part from another computer): then it is deleted, not reverted.
    pub fn reverts_to(&self, app: &Library, kind: LookKind, r: &str) -> Option<String> {
        let id = self.id_of(kind, r)?;
        if app.holds(kind, id) {
            return Some(id.to_owned());
        }
        self.from_of(kind, id)
            .filter(|f| app.holds(kind, f))
            .map(str::to_owned)
    }

    /// Takes the entry `r` refers to in `from` in, in no category, unless
    /// it is here already; whether it is here now.
    pub fn take_copy(&mut self, from: &Library, kind: LookKind, r: &str) -> bool {
        let Some(id) = from.id_of(kind, r) else {
            return self.has(kind, r);
        };
        if self.has(kind, id) {
            return true;
        }
        match kind {
            LookKind::Material => match from.material(r) {
                Some(m) => self.materials.push(Material {
                    categories: vec![],
                    folder: None,
                    ..m.clone()
                }),
                None => return false,
            },
            LookKind::Finish => match from.finish(r) {
                Some(f) => self.finishes.push(Finish {
                    categories: vec![],
                    folder: None,
                    ..f.clone()
                }),
                None => return false,
            },
        }
        true
    }

    /// Renames one of a part's own entries: a copy of one of the app's
    /// renames as any other. Its name may be one the library has too (the
    /// panel tells them apart by section), not another of the part's own.
    pub fn rename_own(&mut self, kind: LookKind, from: &str, to: &str) -> Result<(), LibraryError> {
        let to = to.trim();
        if to.is_empty() {
            return Err(LibraryError::Blank(kind.noun()));
        }
        let Some(i) = self.index(kind, from) else {
            return Err(LibraryError::Missing {
                kind: kind.noun(),
                name: from.to_owned(),
            });
        };
        if to == self.name_at(kind, i) {
            return Ok(());
        }
        if self.named(kind, to) || to == fixed_row(kind) {
            return Err(LibraryError::Taken {
                kind: kind.noun(),
                name: to.to_owned(),
            });
        }
        self.set_name_at(kind, i, to);
        Ok(())
    }

    /// Takes one of a part's own entries out, any (a copy of the app's
    /// too: the part goes back to the library's).
    pub fn remove_own(&mut self, kind: LookKind, r: &str) -> bool {
        let Some(i) = self.index(kind, r) else {
            return false;
        };
        match kind {
            LookKind::Material => {
                let gone = self.materials.remove(i);
                // its versions are of what it was a copy of, else of nothing
                for v in &mut self.materials {
                    if v.of.as_deref() == Some(gone.id.as_str()) {
                        v.of.clone_from(&gone.from);
                    }
                }
            }
            LookKind::Finish => {
                self.finishes.remove(i);
            }
        }
        true
    }

    /// Whether it holds nothing.
    pub fn is_empty(&self) -> bool {
        self.materials.is_empty() && self.finishes.is_empty()
    }
}

/// An entry of either section, whole: what is saved to a library.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Material(Material),
    Finish(Finish),
}

impl Entry {
    pub fn kind(&self) -> LookKind {
        match self {
            Entry::Material(_) => LookKind::Material,
            Entry::Finish(_) => LookKind::Finish,
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Entry::Material(m) => &m.id,
            Entry::Finish(f) => &f.id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Entry::Material(m) => &m.name,
            Entry::Finish(f) => &f.name,
        }
    }
}

/// [`Library::builtin`], made once: the tab asks for every row on every frame.
fn builtins() -> &'static Library {
    static BUILTIN: std::sync::OnceLock<Library> = std::sync::OnceLock::new();
    BUILTIN.get_or_init(Library::builtin)
}

/// A name as another is compared with it: whatever its case.
fn folded(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Whose library an entry is saved to: the user's, on this
/// computer, or their organisation's, in Imbrex.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shelf {
    Mine,
    Organisation,
}

/// One entry to save ([`Library::saving`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Saving {
    /// As the library is to have it, under the id it has there.
    pub entry: Entry,
    /// The id it has now: another one where it updates the entry it was
    /// copied from.
    pub was: String,
    /// The organisation's: the revision it was changed from.
    pub based_on: Option<u32>,
}

/// Saving a part's own entries to a library, and what a part keeps as a
/// library changes. Saving never changes the part, so one
/// committed or released can be saved from: a new entry goes in under the id it
/// has, and one updated is the library's, the part keeping its copy.
/// A library changing moves no part: a part is opened with the entries it was
/// saved with, and one the library has since changed stays the part's own,
/// standing in for the library's, until someone takes the library's. So a
/// density corrected in one part never changes what another, perhaps released,
/// weighs. The app's own entries are the app's, and a part takes them as the
/// app has them.
impl Library {
    pub fn entry(&self, kind: LookKind, r: &str) -> Option<Entry> {
        match kind {
            LookKind::Material => self.material(r).cloned().map(Entry::Material),
            LookKind::Finish => self.finish(r).cloned().map(Entry::Finish),
        }
    }

    /// The revision the entry `r` is at, or was copied from; none, not the
    /// organisation's.
    pub fn revision_of(&self, kind: LookKind, r: &str) -> Option<u32> {
        match kind {
            LookKind::Material => self.material(r)?.revision,
            LookKind::Finish => self.finish(r)?.revision,
        }
    }

    /// Whose the library entry `id` is; none for the app's own, which are
    /// not saved over, and for one that is not here.
    pub fn shelf_of(&self, kind: LookKind, id: &str) -> Option<Shelf> {
        if !self.holds(kind, id) || Library::is_builtin(kind, id) {
            return None;
        }
        Some(match self.revision_of(kind, id) {
            Some(_) => Shelf::Organisation,
            None => Shelf::Mine,
        })
    }

    /// Puts `entry` in the place of the one of its id, else at the end.
    pub fn put(&mut self, entry: Entry) {
        fn place<T>(list: &mut Vec<T>, x: T, same: impl Fn(&T) -> bool) {
            match list.iter().position(same) {
                Some(i) => list[i] = x,
                None => list.push(x),
            }
        }
        match entry {
            Entry::Material(m) => {
                let id = m.id.clone();
                place(&mut self.materials, m, |x| x.id == id);
            }
            Entry::Finish(f) => {
                let id = f.id.clone();
                place(&mut self.finishes, f, |x| x.id == id);
            }
        }
    }

    /// Takes the entry `id` out, any but the app's own.
    pub fn take_out(&mut self, kind: LookKind, id: &str) -> bool {
        self.shelf_of(kind, id).is_some() && self.remove_own(kind, id)
    }

    /// This library with the organisation's entries as `shared` has them, and
    /// no others of the organisation's: one of the user's of the same id was
    /// moved there, and is the organisation's now. A category this library
    /// has none of is left off.
    pub fn with_shared(&self, shared: Vec<Entry>) -> Library {
        let mut out = self.clone();
        out.materials.retain(|m| m.revision.is_none());
        out.finishes.retain(|f| f.revision.is_none());
        for mut e in shared {
            let known = |c: &String| self.category(c).is_some();
            match &mut e {
                Entry::Material(m) => m.categories.retain(known),
                Entry::Finish(f) => f.categories.retain(known),
            }
            out.put(e);
        }
        out
    }

    /// Whether the entry `id`, as `was` has it, is no longer what this library
    /// has: changed since, or gone. Never one of the app's own.
    pub fn moved_on(&self, was: &Library, kind: LookKind, id: &str) -> bool {
        !Library::is_builtin(kind, id) && !self.same_as(was, kind, id)
    }

    /// Takes out of a part's own entries those the library `app` has as they
    /// are, and returns them, each at the revision `app` has.
    pub fn split_the_librarys(&mut self, app: &Library) -> Library {
        let mut out = Library::default();
        for kind in LookKind::ALL {
            for id in self.ids(kind) {
                if !self.same_as(app, kind, &id) {
                    continue;
                }
                out.take_copy(self, kind, &id);
                out.set_revision(kind, &id, app.revision_of(kind, &id));
                match kind {
                    LookKind::Material => self.materials.retain(|m| m.id != id),
                    LookKind::Finish => self.finishes.retain(|f| f.id != id),
                }
            }
        }
        out
    }

    /// Takes in every entry of `from` this has none of.
    pub fn take_all(&mut self, from: &Library) {
        for kind in LookKind::ALL {
            for id in from.ids(kind) {
                self.take_copy(from, kind, &id);
            }
        }
    }

    pub fn set_revision(&mut self, kind: LookKind, id: &str, to: Option<u32>) {
        match kind {
            LookKind::Material => {
                for m in self.materials.iter_mut().filter(|m| m.id == id) {
                    m.revision = to;
                }
            }
            LookKind::Finish => {
                for f in self.finishes.iter_mut().filter(|f| f.id == id) {
                    f.revision = to;
                }
            }
        }
    }

    /// Whether a part's own entry `id` says what the entry of `app` it was
    /// copied from says.
    pub fn as_copied(&self, app: &Library, kind: LookKind, id: &str) -> bool {
        self.from_of(kind, id)
            .is_some_and(|from| self.alike(app, kind, id, from))
    }

    /// The entry of this library that saving the part's own entry `id` to `to`
    /// updates: the one it was copied from, where that is there. The app's
    /// own are not changed, so a copy of one is saved as another.
    pub fn updates(&self, own: &Library, kind: LookKind, id: &str, to: Shelf) -> Option<String> {
        let from = own.from_of(kind, id)?;
        (self.shelf_of(kind, from) == Some(to)).then(|| from.to_owned())
    }

    /// The app's own entries that one in the user's library or the
    /// organisation's stands in for: the one of its name, so
    /// each is offered once. By name, so one the library renames or deletes
    /// gives the app's back, and what uses the app's goes on using it.
    pub fn stood_in(&self, kind: LookKind) -> std::collections::BTreeSet<String> {
        let ids = self.ids(kind);
        let names: std::collections::BTreeSet<String> = ids
            .iter()
            .zip(self.names(kind))
            .filter(|(id, _)| !Library::is_builtin(kind, id))
            .map(|(_, n)| folded(&n))
            .collect();
        if names.is_empty() {
            return std::collections::BTreeSet::new();
        }
        builtins()
            .ids(kind)
            .into_iter()
            .zip(builtins().names(kind))
            .filter(|(_, n)| names.contains(&folded(n)))
            .map(|(id, _)| id)
            .collect()
    }

    /// The entry of `shelf` called what the app's own entry `id` is.
    fn stand_in(&self, kind: LookKind, id: &str, shelf: Shelf) -> Option<String> {
        let name = folded(builtins().name_of(kind, id)?);
        self.ids(kind).into_iter().find(|x| {
            self.shelf_of(kind, x) == Some(shelf)
                && self.name_of(kind, x).is_some_and(|n| folded(n) == name)
        })
    }

    /// What saving the entry `id` to `to` saves: it, after the material it is
    /// a version of where `to` has none. `own` is the part's entries, `self`
    /// the library; an entry of the user's library is saved to the
    /// organisation's the same way. One of the app's own is saved as
    /// another, of its name, which stands in for it ([`Library::stood_in`]).
    pub fn saving(
        &self,
        own: &Library,
        kind: LookKind,
        id: &str,
        to: Shelf,
    ) -> Result<Vec<Saving>, LibraryError> {
        let missing = || LibraryError::Missing {
            kind: kind.noun(),
            name: id.to_owned(),
        };
        let mut entry = match own.holds(kind, id) {
            true => own.entry(kind, id),
            false => self.entry(kind, id),
        }
        .ok_or_else(missing)?;
        let over = self.updates(own, kind, id, to);
        let kept = match &over {
            Some(l) => l.clone(),
            None if Library::is_builtin(kind, id) => new_id(),
            None => id.to_owned(),
        };
        let name = folded(entry.name());
        let taken = self.ids(kind).into_iter().any(|x| {
            x != kept
                && x != id
                && !Library::is_builtin(kind, &x)
                && self.name_of(kind, &x).is_some_and(|n| folded(n) == name)
        });
        if taken {
            return Err(LibraryError::InLibrary {
                kind: kind.noun(),
                name: entry.name().to_owned(),
            });
        }
        // where the one it was copied from is, unless it has a place already
        let placed = [Some(kept.as_str()), Some(id), own.from_of(kind, id)]
            .into_iter()
            .flatten()
            .find_map(|x| self.categories_of(kind, x))
            .unwrap_or_default()
            .to_vec();
        let mut out = vec![];
        match &mut entry {
            Entry::Material(m) => {
                m.of = self.saved_under(own, m.of.as_deref(), to, &mut out)?;
                m.categories = if m.of.is_some() { vec![] } else { placed };
                m.id.clone_from(&kept);
                (m.from, m.revision, m.folder) = (None, None, None);
                m.imported = false;
            }
            Entry::Finish(f) => {
                f.categories = placed;
                f.id.clone_from(&kept);
                (f.from, f.revision, f.folder) = (None, None, None);
                f.imported = false;
            }
        }
        // its material, saved first, may have brought the app's of its name
        out.retain(|s| !Library::is_builtin(kind, &s.was) || folded(s.entry.name()) != name);
        out.push(Saving {
            entry,
            was: id.to_owned(),
            based_on: over
                .filter(|_| to == Shelf::Organisation)
                .and_then(|l| own.revision_of(kind, id).or(self.revision_of(kind, &l))),
        });
        if let Some(Saving {
            entry: Entry::Material(m),
            ..
        }) = out.last().cloned()
        {
            self.versions_of_builtin(&m, to, &mut out);
        }
        // the versions there that weighed and looked as it did still do
        if let (LookKind::Material, Some(was)) = (kind, self.material(&kept).cloned()) {
            let mut after = self.clone();
            if let Some(s) = out.last() {
                after.put(s.entry.clone());
            }
            after.versions_follow(&kept, &was);
            for v in after.versions_of(&kept) {
                if self.shelf_of(kind, &v.id) == Some(to) && self.moved_on(&after, kind, &v.id) {
                    out.push(Saving {
                        entry: Entry::Material(Material {
                            revision: None,
                            ..v.clone()
                        }),
                        was: v.id.clone(),
                        based_on: v.revision,
                    });
                }
            }
        }
        Ok(out)
    }

    /// `m`, being saved to `to`, is the first there called what one of
    /// the app's own is: the app's versions of that one are
    /// saved with it, and those already there go under it.
    fn versions_of_builtin(&self, m: &Material, to: Shelf, out: &mut Vec<Saving>) {
        let kind = LookKind::Material;
        let Some(was) = builtins()
            .materials
            .iter()
            .find(|b| m.of.is_none() && folded(&b.name) == folded(&m.name))
            .filter(|b| self.stand_in(kind, &b.id, to).is_none())
            .and_then(|b| self.material(&b.id))
        else {
            return;
        };
        let stood = self.stood_in(kind);
        for v in self.versions_of(&was.id) {
            let cads = Library::is_builtin(kind, &v.id);
            let goes = match cads {
                true => !stood.contains(&v.id),
                false => self.shelf_of(kind, &v.id) == Some(to),
            };
            if !goes {
                continue;
            }
            let mut entry = Material {
                of: Some(m.id.clone()),
                revision: None,
                ..v.clone()
            };
            if cads {
                entry.id = new_id();
            }
            // as `versions_follow`
            if v.density == was.density {
                entry.density = m.density;
            }
            if v.look == was.look {
                entry.look = m.look;
            }
            out.push(Saving {
                entry: Entry::Material(entry),
                was: v.id.clone(),
                based_on: v.revision,
            });
        }
    }

    /// The material in `to` that a version of the material `of` goes under:
    /// that one, the one the part's copy was made from, or that one saved too
    /// (onto `out`, before the version).
    fn saved_under(
        &self,
        own: &Library,
        of: Option<&str>,
        to: Shelf,
        out: &mut Vec<Saving>,
    ) -> Result<Option<String>, LibraryError> {
        let kind = LookKind::Material;
        let there = |id: &str| {
            Library::is_builtin(kind, id)
                || match to {
                    Shelf::Mine => self.holds(kind, id),
                    Shelf::Organisation => self.shelf_of(kind, id) == Some(to),
                }
        };
        let Some(of) = of else {
            return Ok(None);
        };
        if let Some(theirs) = self.stand_in(kind, of, to) {
            return Ok(Some(theirs));
        }
        if there(of) {
            return Ok(Some(of.to_owned()));
        }
        if let Some(from) = own.from_of(kind, of).filter(|f| there(f)) {
            return Ok(Some(from.to_owned()));
        }
        if !own.holds(kind, of) && !self.holds(kind, of) {
            return Ok(None);
        }
        out.extend(self.saving(own, kind, of, to)?);
        // under the id it has there
        Ok(out
            .iter()
            .find(|s| s.was == of)
            .map(|s| s.entry.id().to_owned()))
    }
}

/// Versions of a material: the same, 3D printed or filling a
/// share of the body, each an entry of its own shown under it.
impl Library {
    /// The material `r` is a version of, when this has it.
    pub fn base_of(&self, r: &str) -> Option<&Material> {
        let of = self.material(r)?.of.as_deref()?;
        self.materials.iter().find(|m| m.id == of)
    }

    /// Whether the entry `id` is a version this has the material of.
    fn under_its_material(&self, kind: LookKind, id: &str) -> bool {
        kind == LookKind::Material && self.base_of(id).is_some()
    }

    /// The versions of the material `id` that weighed and looked as it did
    /// (`was`) follow it.
    pub fn versions_follow(&mut self, id: &str, was: &Material) {
        let Some(now) = self.materials.iter().find(|m| m.id == id).cloned() else {
            return;
        };
        for v in &mut self.materials {
            if v.of.as_deref() != Some(id) {
                continue;
            }
            if v.density == was.density {
                v.density = now.density;
            }
            if v.look == was.look {
                v.look = now.look;
            }
        }
    }

    /// The versions of the material `id`, by id, those filling least first.
    pub fn versions_of(&self, id: &str) -> Vec<&Material> {
        let mut out: Vec<&Material> = self
            .materials
            .iter()
            .filter(|m| m.of.as_deref() == Some(id))
            .collect();
        let order = |m: &Material| match m.fill {
            Some(Fill::Printed(p)) => (0, p.walls, p.infill),
            Some(Fill::Share { share }) => (1, 0, share),
            None => (2, 0, 0.0),
        };
        out.sort_by(|a, b| {
            let (a, b) = (order(a), order(b));
            (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2))
        });
        out
    }

    /// What `r` is called under its material: its name without the
    /// material's, which its row is under.
    pub fn version_label(&self, r: &str) -> Option<String> {
        let m = self.material(r)?;
        let base = self.base_of(r)?;
        // by the name its filling gave it: said in the language showing
        if let Some(fill) = &m.fill
            && m.name == version_name(&base.name, fill)
        {
            return Some(version_words(fill).to_string());
        }
        let full = words::version_of(&base.name, "\u{0}").english();
        let lead = full.split('\u{0}').next().unwrap_or_default();
        Some(match m.name.strip_prefix(lead) {
            Some(short) if !lead.is_empty() && !short.is_empty() => short.to_owned(),
            _ => m.name.clone(),
        })
    }

    /// Adds a version of the material `base` filled as `fill` says, at the
    /// end; a version of a version is one of the same material. Its id.
    pub fn add_version(&mut self, base: &str, fill: Fill) -> Option<String> {
        let base = self.base_of(base).or_else(|| self.material(base))?.clone();
        let full = version_name(&base.name, &fill);
        let m = Material {
            id: new_id(),
            name: self.free_name(LookKind::Material, &full),
            from: None,
            imported: false,
            revision: None,
            of: Some(base.id.clone()),
            fill: Some(fill),
            // it is no sheet to bend
            bends: None,
            categories: vec![],
            folder: None,
            ..base
        };
        let id = m.id.clone();
        self.materials.push(m);
        Some(id)
    }

    /// Changes how the version `id` is filled; its name follows while it is
    /// the one its filling gave it.
    pub fn set_fill(&mut self, id: &str, base: &str, fill: Fill) -> bool {
        let Some(i) = self.materials.iter().position(|m| m.id == id) else {
            return false;
        };
        let was = self.materials[i].fill;
        // as its filling named it, perhaps numbered apart from another
        let named = was.is_some_and(|f| {
            let rest = self.materials[i].name.strip_prefix(&version_name(base, &f));
            rest.is_some_and(|r| r.is_empty() || r.trim().parse::<u32>().is_ok())
        });
        self.materials[i].fill = Some(fill);
        if named && was != Some(fill) {
            let full = version_name(base, &fill);
            self.materials[i].name = String::new();
            self.materials[i].name = self.free_name(LookKind::Material, &full);
        }
        true
    }
}

/// Categories: a tree a section, entries in any number.
impl Library {
    pub fn category(&self, id: &str) -> Option<&Category> {
        self.categories.iter().find(|c| c.id == id)
    }

    /// A category's subcategories in order, or (`None`) its section's top
    /// ones.
    pub fn subcategories(&self, kind: LookKind, parent: Option<&str>) -> Vec<&Category> {
        self.categories
            .iter()
            .filter(|c| c.kind == kind && c.parent.as_deref() == parent)
            .collect()
    }

    /// The categories an entry is in, by id.
    pub fn categories_of(&self, kind: LookKind, r: &str) -> Option<&[String]> {
        match kind {
            LookKind::Material => self.material(r).map(|m| m.categories.as_slice()),
            LookKind::Finish => self.finish(r).map(|f| f.categories.as_slice()),
        }
    }

    fn categories_of_mut(&mut self, kind: LookKind, r: &str) -> Option<&mut Vec<String>> {
        let i = self.index(kind, r)?;
        Some(match kind {
            LookKind::Material => &mut self.materials[i].categories,
            LookKind::Finish => &mut self.finishes[i].categories,
        })
    }

    fn each_categories_mut(&mut self, kind: LookKind, mut each: impl FnMut(&mut Vec<String>)) {
        match kind {
            LookKind::Material => self
                .materials
                .iter_mut()
                .for_each(|m| each(&mut m.categories)),
            LookKind::Finish => self
                .finishes
                .iter_mut()
                .for_each(|f| each(&mut f.categories)),
        }
    }

    /// Whether `id` is `ancestor` or inside it, however deep. A loop (a
    /// file edited by hand) ends the walk.
    pub fn is_within(&self, id: &str, ancestor: &str) -> bool {
        let mut at = Some(id);
        let mut seen = 0;
        while let Some(c) = at {
            if c == ancestor {
                return true;
            }
            seen += 1;
            if seen > self.categories.len() {
                return false;
            }
            at = self.category(c).and_then(|c| c.parent.as_deref());
        }
        false
    }

    /// The entries in a category by name, in their section's order; with
    /// `deep`, those in its subcategories too (what a tree shows under
    /// it, each once).
    pub fn members(&self, id: &str, deep: bool) -> Vec<String> {
        let Some(kind) = self.category(id).map(|c| c.kind) else {
            return Vec::new();
        };
        let inside = |c: &String| c == id || (deep && self.is_within(c, id));
        self.entries(kind)
            .filter(|(_, _, cs)| cs.iter().any(inside))
            .map(|(_, name, _)| name.to_owned())
            .collect()
    }

    /// The ids of the entries in a category, as [`Library::members`]: what a
    /// tree's rows are, names repeating.
    pub fn member_ids(&self, id: &str, deep: bool) -> Vec<String> {
        let Some(kind) = self.category(id).map(|c| c.kind) else {
            return Vec::new();
        };
        let inside = |c: &String| c == id || (deep && self.is_within(c, id));
        self.entries(kind)
            .filter(|(_, _, cs)| cs.iter().any(inside))
            .map(|(e, _, _)| e.to_owned())
            .collect()
    }

    /// The ids of the entries in no category, as [`Library::uncategorized`].
    pub fn uncategorized_ids(&self, kind: LookKind) -> Vec<String> {
        self.entries(kind)
            .filter(|(e, _, cs)| cs.is_empty() && !self.under_its_material(kind, e))
            .map(|(e, _, _)| e.to_owned())
            .collect()
    }

    /// A section's entries in order: each one's id, name and categories.
    fn entries(&self, kind: LookKind) -> Box<dyn Iterator<Item = (&str, &str, &[String])> + '_> {
        match kind {
            LookKind::Material => Box::new(
                self.materials
                    .iter()
                    .map(|m| (m.id.as_str(), m.name.as_str(), m.categories.as_slice())),
            ),
            LookKind::Finish => Box::new(
                self.finishes
                    .iter()
                    .map(|f| (f.id.as_str(), f.name.as_str(), f.categories.as_slice())),
            ),
        }
    }

    /// The entries in no category, in their section's order: the tab's
    /// "Not in a category".
    pub fn uncategorized(&self, kind: LookKind) -> Vec<String> {
        self.entries(kind)
            .filter(|(e, _, cs)| cs.is_empty() && !self.under_its_material(kind, e))
            .map(|(_, name, _)| name.to_owned())
            .collect()
    }

    /// A category's name with its parents', `Metals › Ferrous`, as it is kept
    /// and as a script reads it.
    pub fn category_path(&self, id: &str) -> String {
        self.path_of(id, |c| &c.name)
    }

    /// [`Self::category_path`] as it is drawn ([`Category::shown_name`]).
    pub fn category_path_shown(&self, id: &str) -> String {
        self.path_of(id, Category::shown_name)
    }

    fn path_of(&self, id: &str, called: impl Fn(&Category) -> &str) -> String {
        let mut names = Vec::new();
        let mut at = self.category(id);
        while let Some(c) = at {
            names.push(called(c));
            if names.len() > self.categories.len() {
                break;
            }
            at = c.parent.as_deref().and_then(|p| self.category(p));
        }
        names.reverse();
        names.join(" › ")
    }

    /// A top category is of what entries are for (below the tab's line)
    /// or of what they are (above it).
    pub fn set_category_by_use(&mut self, id: &str, by_use: bool) -> Result<(), LibraryError> {
        let c = self
            .categories
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| LibraryError::NoCategory(id.to_owned()))?;
        c.by_use = by_use;
        Ok(())
    }

    /// A name for a category under `parent` that none of its siblings
    /// has: `stem`, else `stem 2`, `stem 3`…
    fn free_category_name(
        &self,
        kind: LookKind,
        parent: Option<&str>,
        stem: &str,
        except: Option<&str>,
    ) -> String {
        let taken = |n: &str| {
            self.subcategories(kind, parent)
                .iter()
                .any(|c| c.name == n && Some(c.id.as_str()) != except)
        };
        if !taken(stem) {
            return stem.to_owned();
        }
        (2..)
            .map(|i| format!("{stem} {i}"))
            .find(|n| !taken(n))
            .unwrap_or_default()
    }

    /// An id no category has had: the clock's microseconds in base 36.
    /// Ids are never reused because the library is shared by every open
    /// part's Undo and merged by id (`apply_change`): a category made in
    /// one part, undone, then made again in another, must not be the one
    /// the first part's Redo brings back.
    fn new_category_id(&self) -> String {
        let mut n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_micros() as u64)
            .unwrap_or(0);
        loop {
            let id = format!("c{}", base36(n));
            if self.category(&id).is_none() {
                return id;
            }
            n += 1;
        }
    }

    /// A new category at the end of `parent`'s (or its section's top
    /// ones), named `name` or "Category" (then "Category 2"…). Returns its
    /// id.
    pub fn add_category(
        &mut self,
        kind: LookKind,
        name: Option<&str>,
        parent: Option<&str>,
    ) -> Result<String, LibraryError> {
        if let Some(p) = parent {
            match self.category(p) {
                Some(c) if c.kind == kind => {}
                Some(_) => return Err(LibraryError::OtherSection(p.to_owned())),
                None => return Err(LibraryError::NoCategory(p.to_owned())),
            }
        }
        let name = match name.map(str::trim) {
            Some("") => return Err(LibraryError::Blank("category")),
            Some(n) => {
                if self.free_category_name(kind, parent, n, None) != n {
                    return Err(LibraryError::CategoryTaken(n.to_owned()));
                }
                n.to_owned()
            }
            None => self.free_category_name(kind, parent, "Category", None),
        };
        let id = self.new_category_id();
        let at = self.end_of(kind, parent);
        self.categories.insert(
            at,
            Category {
                id: id.clone(),
                kind,
                name,
                parent: parent.map(str::to_owned),
                by_use: false,
            },
        );
        Ok(id)
    }

    /// Where a category goes to be the last of `parent`'s: after its last
    /// one, else after the parent, else at the end.
    fn end_of(&self, kind: LookKind, parent: Option<&str>) -> usize {
        self.categories
            .iter()
            .rposition(|c| c.kind == kind && c.parent.as_deref() == parent)
            .or_else(|| parent.and_then(|p| self.categories.iter().position(|c| c.id == p)))
            .map_or(self.categories.len(), |i| i + 1)
    }

    pub fn rename_category(&mut self, id: &str, to: &str) -> Result<(), LibraryError> {
        let to = to.trim();
        if to.is_empty() {
            return Err(LibraryError::Blank("category"));
        }
        let c = self
            .category(id)
            .ok_or_else(|| LibraryError::NoCategory(id.to_owned()))?;
        if c.name == to {
            return Ok(());
        }
        if self.free_category_name(c.kind, c.parent.as_deref(), to, Some(id)) != to {
            return Err(LibraryError::CategoryTaken(to.to_owned()));
        }
        if let Some(c) = self.categories.iter_mut().find(|c| c.id == id) {
            c.name = to.to_owned();
        }
        Ok(())
    }

    /// Puts a category under `parent` (`None`: its section's top), just
    /// before its sibling `before` when given, else after the last of
    /// them. What is in it, and its subcategories, go with it. Not into
    /// itself or anything inside it.
    pub fn move_category(
        &mut self,
        id: &str,
        parent: Option<&str>,
        before: Option<&str>,
    ) -> Result<(), LibraryError> {
        let c = self
            .category(id)
            .cloned()
            .ok_or_else(|| LibraryError::NoCategory(id.to_owned()))?;
        if let Some(p) = parent {
            let target = self
                .category(p)
                .ok_or_else(|| LibraryError::NoCategory(p.to_owned()))?;
            if target.kind != c.kind {
                return Err(LibraryError::OtherSection(target.name.clone()));
            }
            if self.is_within(p, id) {
                return Err(LibraryError::InsideItself(c.name));
            }
        }
        if c.parent.as_deref() != parent
            && self.free_category_name(c.kind, parent, &c.name, Some(id)) != c.name
        {
            return Err(LibraryError::CategoryTaken(c.name));
        }
        let i = self
            .categories
            .iter()
            .position(|x| x.id == id)
            .expect("found above");
        let mut c = self.categories.remove(i);
        c.parent = parent.map(str::to_owned);
        let at = before
            .filter(|b| *b != id)
            .and_then(|b| {
                self.categories
                    .iter()
                    .position(|x| x.id == b && x.kind == c.kind && x.parent.as_deref() == parent)
            })
            .unwrap_or_else(|| self.end_of(c.kind, parent));
        self.categories.insert(at, c);
        Ok(())
    }

    /// Deletes a category; what was in it, and its subcategories, move up
    /// to its parent (to the section, at the top: the entries stay in
    /// the library, as a folder's do). A subcategory whose name the
    /// parent has already takes a free one.
    pub fn delete_category(&mut self, id: &str) -> Result<(), LibraryError> {
        let i = self
            .categories
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| LibraryError::NoCategory(id.to_owned()))?;
        let gone = self.categories.remove(i);
        let up = gone.parent.clone();
        let children: Vec<String> = self
            .categories
            .iter()
            .filter(|c| c.parent.as_deref() == Some(id))
            .map(|c| c.id.clone())
            .collect();
        for child in children {
            let name = self
                .category(&child)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            let free = self.free_category_name(gone.kind, up.as_deref(), &name, Some(&child));
            if let Some(c) = self.categories.iter_mut().find(|c| c.id == child) {
                c.parent = up.clone();
                c.name = free;
                // at the top now: below the line if the one gone was
                if up.is_none() {
                    c.by_use = gone.by_use;
                }
            }
        }
        self.each_categories_mut(gone.kind, |cs| {
            if let Some(j) = cs.iter().position(|c| c == id) {
                match &up {
                    Some(p) if !cs.contains(p) => cs[j] = p.clone(),
                    _ => {
                        cs.remove(j);
                    }
                }
            }
        });
        Ok(())
    }

    /// Puts an entry in a category (`member`) or takes it out. Whether
    /// that changed anything.
    pub fn set_in_category(
        &mut self,
        kind: LookKind,
        entry: &str,
        id: &str,
        member: bool,
    ) -> Result<bool, LibraryError> {
        match self.category(id) {
            Some(c) if c.kind == kind => {}
            Some(c) => {
                return Err(LibraryError::WrongSection {
                    category: c.name.clone(),
                    of: c.kind.noun(),
                    not: kind.noun(),
                });
            }
            None => return Err(LibraryError::NoCategory(id.to_owned())),
        }
        let cs = self
            .categories_of_mut(kind, entry)
            .ok_or_else(|| LibraryError::Missing {
                kind: kind.noun(),
                name: entry.to_owned(),
            })?;
        let has = cs.iter().any(|c| c == id);
        match (member, has) {
            (true, false) => cs.push(id.to_owned()),
            (false, true) => cs.retain(|c| c != id),
            _ => return Ok(false),
        }
        Ok(true)
    }
}

fn base36(mut n: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// Reading a library file.
impl Library {
    /// Brings a library read from its file up to date, keeping all of it:
    /// a file from before categories (format 0) takes the app's
    /// categories with its built-ins in them; one from before format 3
    /// has its folders made categories and the app's
    /// categories of use marked so; built-ins added since the file was
    /// written join it (they cannot be deleted, so one it lacks is new),
    /// each after the built-in it follows; and what names a category the
    /// library lacks or a parent that is gone lets go of it. A category
    /// deleted from a file of this format stays deleted.
    pub fn upgrade(&mut self) {
        let builtin = Library::builtin();
        if self.format < 2 {
            for c in &builtin.categories {
                if self.category(&c.id).is_none() {
                    self.categories.push(c.clone());
                }
            }
            for m in &mut self.materials {
                if let Some(b) = builtin.material(&m.id) {
                    join(&mut m.categories, &b.categories);
                }
            }
            for f in &mut self.finishes {
                if let Some(b) = builtin.finish(&f.id) {
                    join(&mut f.categories, &b.categories);
                }
            }
        }
        if self.format < 3 {
            // format 2 had no `by_use`: the app's own say so now
            for c in &mut self.categories {
                if builtin.category(&c.id).is_some_and(|b| b.by_use) {
                    c.by_use = true;
                }
            }
            self.folders_to_categories();
        }
        if self.format < 5 {
            // a built-in's table, its rows checked against the standard from format 5; a
            // material of the user's says what it was given, and format 4 gave no way to
            // change a built-in's
            for m in &mut self.materials {
                if let Some(b) = builtin.material(&m.id)
                    && b.bends.is_some()
                {
                    m.bends.clone_from(&b.bends);
                }
            }
        }
        if self.format < 6
            && self.category("stone").is_none()
            && let Some(c) = builtin.category("stone")
        {
            // before Other, as the app's own are
            let at = self
                .categories
                .iter()
                .position(|o| o.id == "other")
                .unwrap_or(self.categories.len());
            self.categories.insert(at, c.clone());
        }
        if self.format < 9 {
            // the app's woods as they were made, but for a grain
            for m in &mut self.materials {
                if let Some(b) = builtin.material(&m.id)
                    && (Look {
                        wood: None,
                        ..b.look
                    }) == m.look
                {
                    m.look = b.look;
                }
            }
        }
        // by id: an entry read from before ids was given the one its name
        // derives, a built-in's when it is one
        insert_missing(&mut self.materials, &builtin.materials, |m| &m.id);
        insert_missing(&mut self.finishes, &builtin.finishes, |f| &f.id);
        self.tidy_categories();
        self.format = FORMAT;
    }

    /// Each folder becomes a top category of its section named as it
    /// was (the one of that name, if there is one: a folder "Woods" joins
    /// the app's), its entries in it; then no entry names a folder.
    fn folders_to_categories(&mut self) {
        for f in std::mem::take(&mut self.folders) {
            let found = self
                .subcategories(f.kind, None)
                .iter()
                .find(|c| c.name == f.name.trim())
                .map(|c| c.id.clone());
            let Some(id) = found.or_else(|| self.add_category(f.kind, Some(&f.name), None).ok())
            else {
                continue;
            };
            let name = Some(f.name.clone());
            match f.kind {
                LookKind::Material => {
                    for m in self.materials.iter_mut().filter(|m| m.folder == name) {
                        join(&mut m.categories, std::slice::from_ref(&id));
                    }
                }
                LookKind::Finish => {
                    for x in self.finishes.iter_mut().filter(|x| x.folder == name) {
                        join(&mut x.categories, std::slice::from_ref(&id));
                    }
                }
            }
        }
        self.materials.iter_mut().for_each(|m| m.folder = None);
        self.finishes.iter_mut().for_each(|f| f.folder = None);
    }

    /// Lets go of what points nowhere: a parent that is gone or of the
    /// other section, a parent loop, a membership of a category the
    /// library lacks or of the other section's.
    fn tidy_categories(&mut self) {
        let kinds: std::collections::HashMap<String, LookKind> = self
            .categories
            .iter()
            .map(|c| (c.id.clone(), c.kind))
            .collect();
        for i in 0..self.categories.len() {
            let (id, kind) = (self.categories[i].id.clone(), self.categories[i].kind);
            let bad = match self.categories[i].parent.as_deref() {
                Some(p) => kinds.get(p) != Some(&kind) || self.is_within(p, &id),
                None => false,
            };
            if bad {
                self.categories[i].parent = None;
            }
        }
        for kind in LookKind::ALL {
            self.each_categories_mut(kind, |cs| {
                cs.retain(|c| kinds.get(c) == Some(&kind));
                let mut seen = std::collections::HashSet::new();
                cs.retain(|c| seen.insert(c.clone()));
            });
        }
    }
}

fn join(here: &mut Vec<String>, more: &[String]) {
    for c in more {
        if !here.contains(c) {
            here.push(c.clone());
        }
    }
}

/// Puts each of `builtin` that `here` lacks after the one before it in
/// `builtin` (where that is here), else first.
fn insert_missing<T: Clone>(here: &mut Vec<T>, builtin: &[T], key: impl Fn(&T) -> &str) {
    for (j, b) in builtin.iter().enumerate() {
        if here.iter().any(|x| key(x) == key(b)) {
            continue;
        }
        let at = builtin[..j]
            .iter()
            .rev()
            .find_map(|p| here.iter().position(|x| key(x) == key(p)))
            .map_or(0, |i| i + 1);
        here.insert(at, b.clone());
    }
}

impl Library {
    /// Makes what differs between `from` and `to` (a library before and
    /// after one edit) as `to` has it, leaving the rest: an edit undone
    /// (`to` the library before it) or redone, kept by id, so edits made
    /// since in between stay. An entry that comes back goes in after the
    /// one `to` has before it; a reorder takes `to`'s order.
    pub fn apply_change(&mut self, from: &Library, to: &Library) {
        merge(&mut self.materials, &from.materials, &to.materials, |m| {
            m.id.clone()
        });
        merge(&mut self.finishes, &from.finishes, &to.finishes, |f| {
            f.id.clone()
        });
        merge(&mut self.folders, &from.folders, &to.folders, |f| {
            format!("{}/{}", f.kind.arg(), f.name)
        });
        merge(
            &mut self.categories,
            &from.categories,
            &to.categories,
            |c| c.id.clone(),
        );
    }
}

fn merge<T: Clone + PartialEq>(
    here: &mut Vec<T>,
    from: &[T],
    to: &[T],
    key: impl Fn(&T) -> String,
) {
    let find = |v: &[T], k: &str| v.iter().position(|x| key(x) == k);
    let mut keys: Vec<String> = from.iter().map(&key).collect();
    for k in to.iter().map(&key) {
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    for k in &keys {
        let (a, b) = (find(from, k), find(to, k));
        if a.map(|i| &from[i]) == b.map(|i| &to[i]) {
            continue;
        }
        match b {
            Some(j) => match find(here, k) {
                Some(i) => here[i] = to[j].clone(),
                None => {
                    // after what `to` has before it, where that is here
                    let at = to[..j]
                        .iter()
                        .rev()
                        .find_map(|p| find(here, &key(p)))
                        .map_or(0, |i| i + 1);
                    here.insert(at, to[j].clone());
                }
            },
            None => here.retain(|x| &key(x) != k),
        }
    }
    // a move: what both have, in `to`'s order
    let order = |v: &[T]| -> Vec<String> {
        v.iter()
            .map(&key)
            .filter(|k| find(from, k).is_some() && find(to, k).is_some())
            .collect()
    };
    if order(from) != order(to) {
        let rank = |x: &T| find(to, &key(x));
        let mut slots: Vec<usize> = (0..here.len())
            .filter(|&i| rank(&here[i]).is_some())
            .collect();
        let mut moved: Vec<T> = slots.iter().map(|&i| here[i].clone()).collect();
        moved.sort_by_key(|x| rank(x));
        for (slot, x) in slots.drain(..).zip(moved) {
            here[slot] = x;
        }
    }
}

/// The name of a section's fixed first row, as the library keeps it: no
/// entry may have it. [`fixed_row_shown`] is the one a user reads.
pub fn fixed_row(kind: LookKind) -> &'static str {
    match kind {
        LookKind::Material => NO_MATERIAL,
        LookKind::Finish => RAW,
    }
}

/// A section's fixed first row as a user reads it, in the language showing.
pub fn fixed_row_shown(kind: LookKind) -> &'static str {
    match kind {
        LookKind::Material => words::FIXED_NONE.text(),
        LookKind::Finish => words::FIXED_RAW.text(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file from before bend tables takes the built-ins' and keeps what is its own.
    #[test]
    fn a_library_from_before_tables_takes_the_builtins() {
        let mut old = Library::builtin();
        old.format = 3;
        let steel = |l: &Library| l.material("Steel").unwrap().bends.clone();
        assert!(steel(&old).is_some(), "steel has one");
        for m in &mut old.materials {
            m.bends = None;
        }
        old.upgrade();
        assert_eq!(old.format, FORMAT);
        assert_eq!(steel(&old), Some(crate::sheet_metal::BendTable::din_6935()));
        assert!(
            old.material("Cast Iron").is_some_and(|m| m.bends.is_none()),
            "none for what is not bent"
        );
        assert!(
            old.material("Titanium").is_some_and(|m| m.bends.is_none()),
            "none where nothing is published to take"
        );
        let alu = old.material("Aluminium").and_then(|m| m.bends.clone());
        assert_eq!(alu, Some(crate::sheet_metal::BendTable::faa_aircraft()));
        // and the file round: what it says it keeps
        let text = serde_json::to_string(&old).unwrap();
        let back: Library = serde_json::from_str(&text).unwrap();
        assert_eq!(steel(&back), steel(&old));
    }

    /// A file of format 4 holds the table as it was before it was checked against the
    /// standard, and gave no way to change it: it takes the checked one.
    #[test]
    fn a_library_of_format_4_takes_the_checked_tables() {
        use crate::sheet_metal::{BendRow, BendTable, NamedBendTable};
        let mut old = Library::builtin();
        old.format = 4;
        let before = BendTable::new(vec![BendRow {
            thickness: 0.0,
            r_over_t: 0.5,
            k: 0.25,
        }])
        .unwrap();
        for m in &mut old.materials {
            if m.bends.is_some() {
                m.bends = Some(before.clone());
            }
        }
        old.bend_tables.push(NamedBendTable {
            id: "t1".into(),
            name: "Mine".into(),
            table: before.clone(),
        });
        old.upgrade();
        assert_eq!(
            old.material("Steel").unwrap().bends,
            Some(BendTable::din_6935())
        );
        assert_eq!(old.bend_tables[0].table, before, "the user's own stay");
        let text = serde_json::to_string(&old).unwrap();
        assert_eq!(
            serde_json::from_str::<Library>(&text).unwrap().bend_tables,
            old.bend_tables
        );
    }

    #[test]
    fn the_users_own_tables_keep_their_id_and_a_name_once() {
        use crate::sheet_metal::{BendRow, BendTable};
        let t = |k| {
            BendTable::new(vec![BendRow {
                thickness: 0.0,
                r_over_t: 1.0,
                k,
            }])
            .unwrap()
        };
        let mut lib = Library::default();
        let a = lib.keep_bend_table(None, " Shop 5052 ", t(0.4)).unwrap();
        let b = lib.keep_bend_table(None, "Press 2", t(0.42)).unwrap();
        assert_ne!(a, b);
        assert_eq!(lib.bend_table(&a).unwrap().name, "Shop 5052", "trimmed");
        // a name once, whatever its case, but it may keep its own
        assert!(lib.keep_bend_table(None, "press 2", t(0.3)).is_err());
        assert!(lib.keep_bend_table(Some(&a), "PRESS 2", t(0.3)).is_err());
        assert!(lib.keep_bend_table(None, "  ", t(0.3)).is_err());
        assert_eq!(
            lib.keep_bend_table(Some(&a), "shop 5052", t(0.45)).unwrap(),
            a
        );
        assert_eq!(lib.bend_table(&a).unwrap().table, t(0.45));
        assert_eq!(lib.bend_tables.len(), 2);
        lib.forget_bend_table(&a);
        assert!(lib.bend_table(&a).is_none());
        assert!(lib.bend_table(&b).is_some());
    }

    #[test]
    fn colours_read_and_write_as_hex() {
        let c = Rgb::parse("#8C8E91").unwrap();
        assert_eq!(c, Rgb([0x8c, 0x8e, 0x91]));
        assert_eq!(c.hex(), "#8c8e91");
        assert_eq!(Rgb::parse("8c8e91"), Some(c));
        assert_eq!(Rgb::parse("#8c8e9"), None);
        assert_eq!(Rgb::parse("#zz8e91"), None);
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(json, "\"#8c8e91\"");
        assert_eq!(serde_json::from_str::<Rgb>(&json).unwrap(), c);
    }

    #[test]
    fn a_finish_shows_over_the_material_and_raw_shows_the_material() {
        let lib = Library::builtin();
        let steel = lib.look_of(LookKind::Material, "Steel").unwrap();
        let chrome = lib.look_of(LookKind::Finish, "Chrome Plated").unwrap();
        assert_eq!(lib.look(Some("Steel"), None), Some(steel));
        assert_eq!(lib.look(Some("Steel"), Some("Chrome Plated")), Some(chrome));
        assert_eq!(lib.look(None, Some("Chrome Plated")), Some(chrome));
        assert_eq!(lib.look(None, None), None);
        // a name the library lacks is unset
        assert_eq!(lib.look(Some("Unobtainium"), None), None);
        assert_eq!(lib.look(Some("Steel"), Some("Gone")), Some(steel));
    }

    #[test]
    fn new_entries_take_free_names_and_copy_their_base() {
        let mut lib = Library::builtin();
        let a = lib.add(LookKind::Material, None);
        let b = lib.add(LookKind::Material, None);
        assert_eq!((a.as_str(), b.as_str()), ("Material", "Material 2"));
        assert!(lib.material(&a).unwrap().categories.is_empty(), "in none");
        let c = lib.add(LookKind::Finish, Some("Gloss Paint"));
        assert_eq!(c, "Gloss Paint 2");
        assert_eq!(
            lib.look_of(LookKind::Finish, &c),
            lib.look_of(LookKind::Finish, "Gloss Paint")
        );
        // a copy is where its base is
        assert_eq!(lib.categories_of(LookKind::Finish, &c).unwrap(), ["paints"]);
        // the fixed rows' names are taken
        assert_eq!(lib.free_name(LookKind::Finish, RAW), "Raw 2");
        assert_eq!(lib.free_name(LookKind::Material, NO_MATERIAL), "None 2");
    }

    #[test]
    fn built_ins_change_but_keep_their_names() {
        let mut lib = Library::builtin();
        lib.look_mut(LookKind::Material, "Steel").unwrap().roughness = 0.9;
        assert!(Library::is_builtin(LookKind::Material, "Steel"));
        assert!(
            lib.rename(LookKind::Material, "Steel", "Mild Steel")
                .is_err()
        );
        assert!(lib.delete(LookKind::Material, "Steel").is_err());
        let mine = lib.add(LookKind::Material, Some("Steel"));
        assert!(lib.look_of(LookKind::Material, &mine).unwrap().roughness > 0.8);
        lib.rename(LookKind::Material, &mine, "Mild Steel").unwrap();
        assert!(lib.has(LookKind::Material, "Mild Steel"));
        assert!(
            lib.rename(LookKind::Material, "Mild Steel", "Brass")
                .is_err()
        );
        assert!(lib.rename(LookKind::Material, "Mild Steel", " ").is_err());
        lib.delete(LookKind::Material, "Mild Steel").unwrap();
        assert!(!lib.has(LookKind::Material, "Mild Steel"));
    }

    /// An edit undone or redone comes back by name: what was edited
    /// since stays.
    #[test]
    fn an_edit_undone_keeps_edits_made_since() {
        let before = Library::builtin();
        let mut after = before.clone();
        after
            .look_mut(LookKind::Material, "Steel")
            .unwrap()
            .roughness = 0.9;
        let walnut = after.add(LookKind::Material, None);
        // edited since, elsewhere
        let mut here = after.clone();
        here.look_mut(LookKind::Finish, "Gloss Paint")
            .unwrap()
            .roughness = 0.5;
        // undone
        here.apply_change(&after, &before);
        assert_eq!(
            here.look_of(LookKind::Material, "Steel"),
            before.look_of(LookKind::Material, "Steel")
        );
        assert!(!here.has(LookKind::Material, &walnut));
        assert_eq!(
            here.finish("Gloss Paint").unwrap().look.roughness,
            0.5,
            "kept"
        );
        // redone: the new one where it was
        here.apply_change(&before, &after);
        assert_eq!(here.materials.last().unwrap().name, walnut);
        assert_eq!(here.material("Steel").unwrap().look.roughness, 0.9);
        // a rename and a move come back too
        let mut renamed = after.clone();
        renamed
            .rename(LookKind::Material, &walnut, "Workshop Walnut")
            .unwrap();
        let w = renamed.materials.pop().unwrap();
        renamed.materials.insert(0, w);
        let mut here2 = renamed.clone();
        here2.apply_change(&renamed, &after);
        assert_eq!(
            here2.names(LookKind::Material),
            after.names(LookKind::Material)
        );
        here2.apply_change(&after, &renamed);
        assert_eq!(here2, renamed);
    }

    #[test]
    fn the_library_round_trips_through_json() {
        let mut lib = Library::builtin();
        let foams = lib
            .add_category(LookKind::Material, Some("Soft"), Some("foams"))
            .unwrap();
        lib.set_in_category(LookKind::Material, "EPP Foam", &foams, true)
            .unwrap();
        let json = serde_json::to_value(&lib).unwrap();
        assert_eq!(json["format"], FORMAT);
        assert_eq!(json["materials"][0]["look"]["color"], "#b4b6b9");
        assert_eq!(json["materials"][0]["categories"][0], "ferrous");
        assert_eq!(json["categories"][1]["parent"], "metals");
        let printing = json["categories"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == "printing")
            .unwrap();
        assert_eq!(printing["by_use"], true);
        assert!(
            json["categories"][0].get("by_use").is_none(),
            "only when so"
        );
        assert!(json.get("folders").is_none(), "no folders since format 3");
        assert_eq!(serde_json::from_value::<Library>(json).unwrap(), lib);
    }

    /// The app's categories: every entry in at least one, each named
    /// category there, of its own section, the tree without loops; names
    /// unique among siblings.
    #[test]
    fn the_built_ins_are_in_categories_that_are_there() {
        let lib = Library::builtin();
        for kind in LookKind::ALL {
            for name in lib.names(kind) {
                let mut cs = lib.categories_of(kind, &name).unwrap();
                // a version is listed under its material
                if let Some(of) = lib.base_of(&name).filter(|_| kind == LookKind::Material) {
                    assert!(cs.is_empty(), "{name} is under its material");
                    cs = lib.categories_of(kind, &of.id).unwrap();
                }
                assert!(!cs.is_empty(), "{name} is in no category");
                for c in cs {
                    assert_eq!(lib.category(c).map(|c| c.kind), Some(kind), "{name}: {c}");
                }
            }
        }
        for c in &lib.categories {
            if let Some(p) = &c.parent {
                assert_eq!(lib.category(p).unwrap().kind, c.kind);
                assert!(!lib.is_within(p, &c.id), "{} loops", c.id);
            }
            let same = lib
                .subcategories(c.kind, c.parent.as_deref())
                .iter()
                .filter(|s| s.name == c.name)
                .count();
            assert_eq!(same, 1, "{} twice", c.name);
        }
        let mut tidy = lib.clone();
        tidy.upgrade();
        assert_eq!(tidy, lib, "nothing to tidy");
    }

    /// The drone builder's materials: typical densities from the
    /// sources `Library::builtin` names, kg/m³.
    #[test]
    fn foams_woods_and_laminates_weigh_what_they_should() {
        let lib = Library::builtin();
        let density = |n: &str| lib.material(n).unwrap().density;
        assert_eq!(density("EPP Foam"), 30.0);
        assert_eq!(density("EPO Foam"), 30.0);
        assert_eq!(density("XPS Foam (Depron)"), 40.0);
        assert_eq!(density("Balsa"), 160.0);
        assert_eq!(density("Birch Plywood"), 700.0);
        assert_eq!(density("Carbon Fibre Laminate"), 1600.0);
        assert_eq!(density("Glass Fibre Laminate"), 1900.0);
        assert_eq!(
            lib.members("foams", false),
            ["EPP Foam", "EPO Foam", "XPS Foam (Depron)"]
        );
        assert_eq!(
            lib.members("aircraft", false),
            [
                "Balsa",
                "Birch Plywood",
                "EPP Foam",
                "EPO Foam",
                "XPS Foam (Depron)",
                "Carbon Fibre Laminate",
                "Glass Fibre Laminate"
            ]
        );
    }

    /// A material in many categories; a category's tree shows what is in
    /// its subcategories too.
    #[test]
    fn an_entry_is_in_many_categories_and_a_tree_holds_its_subcategories() {
        let lib = Library::builtin();
        assert_eq!(
            lib.categories_of(LookKind::Material, "PLA").unwrap(),
            ["plastics", "printing"]
        );
        assert!(lib.members("plastics", false).contains(&"PLA".to_owned()));
        assert!(lib.members("printing", false).contains(&"PLA".to_owned()));
        assert!(
            lib.members("metals", false).is_empty(),
            "only through Ferrous"
        );
        let metals = lib.members("metals", true);
        assert_eq!(metals.len(), 7);
        assert!(metals.contains(&"Steel".to_owned()) && metals.contains(&"Copper".to_owned()));
        let names = |cs: Vec<&Category>| cs.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
        assert_eq!(
            names(lib.subcategories(LookKind::Material, Some("metals"))),
            ["Ferrous", "Non-ferrous"]
        );
        assert_eq!(
            names(lib.subcategories(LookKind::Finish, None)),
            ["Paints", "Platings", "Anodising and Oxides"]
        );
    }

    #[test]
    fn categories_are_made_renamed_moved_and_deleted() {
        let mut lib = Library::builtin();
        let m = LookKind::Material;
        // made: a free name, at the end of its parent's
        let a = lib.add_category(m, None, Some("foams")).unwrap();
        let b = lib.add_category(m, None, Some("foams")).unwrap();
        assert_ne!(a, b);
        let names = |lib: &Library, p: Option<&str>| {
            lib.subcategories(m, p)
                .iter()
                .map(|c| c.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&lib, Some("foams")), ["Category", "Category 2"]);
        assert!(
            lib.add_category(m, Some("Category"), Some("foams"))
                .is_err()
        );
        assert!(lib.add_category(m, Some(" "), None).is_err());
        assert!(
            lib.add_category(m, None, Some("paints")).is_err(),
            "a finish's"
        );
        assert!(lib.add_category(m, None, Some("nowhere")).is_err());
        // renamed: unique among its siblings only
        lib.rename_category(&a, "Bead Foams").unwrap();
        assert!(lib.rename_category(&b, "Bead Foams").is_err());
        lib.rename_category(&b, "Woods").unwrap();
        assert!(lib.rename_category(&b, "").is_err());
        // moved: not into itself, not beside a sibling of its name
        assert!(lib.move_category(&b, None, None).is_err(), "Woods is there");
        lib.rename_category(&b, "Sheet Foams").unwrap();
        lib.move_category(&b, Some(&a), None).unwrap();
        assert!(lib.is_within(&b, "foams"));
        assert!(
            lib.move_category("foams", Some(&b), None).is_err(),
            "a loop"
        );
        assert!(lib.move_category("foams", Some("foams"), None).is_err());
        assert!(lib.move_category("foams", Some("paints"), None).is_err());
        lib.move_category(&b, Some("foams"), Some(&a)).unwrap();
        assert_eq!(names(&lib, Some("foams")), ["Sheet Foams", "Bead Foams"]);
        lib.move_category("aircraft", None, Some("metals")).unwrap();
        assert_eq!(names(&lib, None)[0], "Model Aircraft");
        // in and out
        assert!(lib.set_in_category(m, "EPP Foam", &a, true).unwrap());
        assert!(!lib.set_in_category(m, "EPP Foam", &a, true).unwrap());
        lib.set_in_category(m, "EPO Foam", &a, true).unwrap();
        lib.set_in_category(m, "EPO Foam", "foams", false).unwrap();
        lib.set_in_category(m, "XPS Foam (Depron)", &b, true)
            .unwrap();
        assert!(lib.set_in_category(m, "Unobtainium", &a, true).is_err());
        assert!(
            lib.set_in_category(LookKind::Finish, "Gloss Paint", &a, true)
                .is_err()
        );
        assert_eq!(lib.members(&a, false), ["EPP Foam", "EPO Foam"]);
        assert_eq!(lib.members("foams", true).len(), 3);
        // deleted: what was in it goes up to its parent, its
        // subcategories too
        let c = lib.add_category(m, Some("Closed Cell"), Some(&a)).unwrap();
        lib.set_in_category(m, "EPO Foam", &c, true).unwrap();
        lib.delete_category(&a).unwrap();
        assert!(lib.category(&a).is_none());
        assert_eq!(lib.category(&c).unwrap().parent.as_deref(), Some("foams"));
        assert_eq!(
            lib.categories_of(m, "EPP Foam").unwrap(),
            ["foams", "aircraft"],
            "already in Foams: once"
        );
        assert_eq!(
            lib.categories_of(m, "EPO Foam").unwrap(),
            ["aircraft", "foams", &c]
        );
        // a top one: its entries stay in the library, in no category of it
        lib.delete_category("foams").unwrap();
        assert!(lib.has(m, "EPP Foam"));
        assert_eq!(lib.categories_of(m, "EPP Foam").unwrap(), ["aircraft"]);
        assert_eq!(lib.category(&c).unwrap().parent, None);
        assert!(lib.delete_category("foams").is_err());
    }

    /// A subcategory moving up where its name is taken takes a free one.
    #[test]
    fn a_subcategory_moved_up_by_a_delete_keeps_names_apart() {
        let mut lib = Library::builtin();
        let m = LookKind::Material;
        let wrap = lib.add_category(m, Some("Wrap"), None).unwrap();
        let woods = lib.add_category(m, Some("Woods"), Some(&wrap)).unwrap();
        lib.delete_category(&wrap).unwrap();
        assert_eq!(lib.category(&woods).unwrap().name, "Woods 2");
        assert_eq!(lib.category(&woods).unwrap().parent, None);
    }

    /// A library file from before categories (folders, a
    /// built-in changed, one of the user's) loads with nothing lost:
    /// the app's categories come in with the built-ins in them, and the
    /// foams, woods and laminates join it after Oak.
    #[test]
    fn an_old_library_file_is_brought_up_to_date() {
        let old = r##"{
          "materials": [
            {"name": "Steel", "look": {"color": "#b4b6b9", "metallic": 1.0, "roughness": 0.9}, "density": 7850.0},
            {"name": "Oak", "look": {"color": "#a87d50", "metallic": 0.0, "roughness": 0.68}, "density": 750.0},
            {"name": "Mild Steel", "folder": "Shop", "look": {"color": "#b4b6b9", "metallic": 1.0, "roughness": 0.5}, "density": 7870.0},
            {"name": "ABS", "look": {"color": "#e4e2dc", "metallic": 0.0, "roughness": 0.42}, "density": 1050.0}
          ],
          "finishes": [
            {"name": "Gloss Paint", "look": {"color": "#204080", "metallic": 0.0, "roughness": 0.12}}
          ],
          "folders": [{"kind": "material", "name": "Shop"}, {"kind": "finish", "name": "Empty"}]
        }"##;
        let mut lib: Library = serde_json::from_str(old).unwrap();
        assert_eq!(lib.format, 0);
        lib.upgrade();
        assert_eq!(lib.format, FORMAT);
        // nothing lost: the user's entry, the edits; its folder is a
        // category of that name, the empty one too
        let mild = lib.material("Mild Steel").unwrap();
        assert_eq!(mild.folder, None);
        assert_eq!(mild.density, 7870.0);
        assert_eq!(mild.categories.len(), 1);
        assert_eq!(lib.category(&mild.categories[0]).unwrap().name, "Shop");
        assert_eq!(lib.material("Steel").unwrap().look.roughness, 0.9);
        assert_eq!(
            lib.finish("Gloss Paint").unwrap().look.color.hex(),
            "#204080"
        );
        assert!(lib.folders.is_empty());
        let empty = lib.subcategories(LookKind::Finish, None);
        assert_eq!(empty.last().unwrap().name, "Empty");
        // the built-ins in their categories
        assert_eq!(
            lib.categories_of(LookKind::Material, "Steel").unwrap(),
            ["ferrous"]
        );
        let cad: Vec<Category> = lib
            .categories
            .iter()
            .filter(|c| Library::builtin().category(&c.id).is_some())
            .cloned()
            .collect();
        assert_eq!(cad, Library::builtin().categories);
        assert_eq!(lib.categories.len(), cad.len() + 2, "Shop, Empty");
        // the built-ins it lacked, each after the one before it
        let names: Vec<String> = lib.materials.iter().map(|m| m.name.clone()).collect();
        let at = |n: &str| names.iter().position(|x| x == n).unwrap();
        assert_eq!(at("Stainless Steel"), at("Steel") + 1);
        assert_eq!(at("Balsa"), at("Oak") + 1);
        assert_eq!(at("Glass Fibre Laminate"), at("Carbon Fibre Laminate") + 1);
        assert!(at("Mild Steel") < at("ABS"), "the user's order stays");
        for b in Library::builtin().materials {
            assert!(lib.material(&b.name).is_some(), "{} came in", b.name);
        }
        assert_eq!(lib.finishes.len(), Library::builtin().finishes.len());
        assert_eq!(lib.members("aircraft", false).len(), 7);
        // again: nothing changes
        let once = lib.clone();
        lib.upgrade();
        assert_eq!(lib, once);
        // written and read again it is the same library
        let text = serde_json::to_string(&lib).unwrap();
        let mut again: Library = serde_json::from_str(&text).unwrap();
        again.upgrade();
        assert_eq!(again, lib);
    }

    /// A file of this format keeps what its user did with the app's
    /// categories; what points at nothing is let go.
    #[test]
    fn a_new_library_file_keeps_its_categories_as_they_are() {
        let mut lib = Library::builtin();
        lib.delete_category("printing").unwrap();
        lib.rename_category("other", "Glass and Rubber").unwrap();
        // a built-in the app adds later
        lib.materials.retain(|m| m.name != "Balsa");
        // a hand-edited file: a membership of nothing, a loop
        lib.materials[0].categories.push("gone".into());
        lib.categories[0].parent = Some("ferrous".into()); // Metals in Ferrous in Metals
        let text = serde_json::to_string(&lib).unwrap();
        let mut read: Library = serde_json::from_str(&text).unwrap();
        read.upgrade();
        assert!(read.category("printing").is_none(), "stays deleted");
        assert_eq!(read.category("other").unwrap().name, "Glass and Rubber");
        assert_eq!(
            read.categories_of(LookKind::Material, "Balsa").unwrap(),
            ["woods", "aircraft"]
        );
        assert_eq!(
            read.categories_of(LookKind::Material, "PLA").unwrap(),
            ["plastics"]
        );
        assert_eq!(read.materials[0].categories, ["ferrous"]);
        // the loop broken where it was found first
        assert_eq!(read.category("metals").unwrap().parent, None);
        assert_eq!(
            read.category("ferrous").unwrap().parent.as_deref(),
            Some("metals")
        );
    }

    /// Category edits undo and redo by id, as entries do by name, and
    /// leave edits made since.
    #[test]
    fn category_edits_undo_and_redo_by_id() {
        let m = LookKind::Material;
        let before = Library::builtin();
        let mut after = before.clone();
        let id = after
            .add_category(m, Some("Tail"), Some("aircraft"))
            .unwrap();
        // since, elsewhere: Balsa in Printing
        let mut here = after.clone();
        here.set_in_category(m, "Balsa", "printing", true).unwrap();
        here.apply_change(&after, &before);
        assert!(here.category(&id).is_none(), "undone");
        assert!(
            here.members("printing", false)
                .contains(&"Balsa".to_owned()),
            "kept"
        );
        here.apply_change(&before, &after);
        assert_eq!(here.category(&id), after.category(&id), "redone");
        // a membership and a move come back too
        let mut moved = after.clone();
        moved.set_in_category(m, "Balsa", &id, true).unwrap();
        moved.move_category(&id, None, Some("metals")).unwrap();
        let mut here = moved.clone();
        here.apply_change(&moved, &after);
        assert_eq!(here, after);
        here.apply_change(&after, &moved);
        assert_eq!(here, moved);
    }

    /// A file of format 2 (categories, folders still beside them): its
    /// folders become categories, one named as a category there joining
    /// it, and the app's categories of use say so.
    #[test]
    fn folders_become_categories_and_uses_are_marked() {
        let mut lib = Library::builtin();
        lib.format = 2;
        for c in &mut lib.categories {
            c.by_use = false;
        }
        lib.folders = vec![
            Folder {
                kind: LookKind::Material,
                name: "Woods".into(),
            },
            Folder {
                kind: LookKind::Material,
                name: "Bracket".into(),
            },
        ];
        let walnut = lib.add(LookKind::Material, None);
        lib.rename(LookKind::Material, &walnut, "Workshop Walnut")
            .unwrap();
        lib.materials.last_mut().unwrap().folder = Some("Woods".into());
        lib.materials[0].folder = Some("Bracket".into()); // Steel
        let text = serde_json::to_string(&lib).unwrap();
        let mut read: Library = serde_json::from_str(&text).unwrap();
        read.upgrade();
        assert_eq!(read.format, FORMAT);
        assert!(read.folders.is_empty());
        assert!(read.materials.iter().all(|m| m.folder.is_none()));
        assert_eq!(
            read.categories_of(LookKind::Material, "Workshop Walnut")
                .unwrap(),
            ["woods"],
            "The app's Woods, not a second one"
        );
        let bracket = read.subcategories(LookKind::Material, None);
        let bracket = bracket.iter().find(|c| c.name == "Bracket").unwrap();
        assert!(!bracket.by_use);
        assert_eq!(
            read.categories_of(LookKind::Material, "Steel").unwrap(),
            ["ferrous", bracket.id.as_str()]
        );
        assert!(read.category("printing").unwrap().by_use);
        assert!(read.category("aircraft").unwrap().by_use);
        assert!(!read.category("metals").unwrap().by_use);
        // written again: no folders, and read back the same
        let json = serde_json::to_value(&read).unwrap();
        assert!(json.get("folders").is_none());
        let mut again: Library = serde_json::from_value(json).unwrap();
        again.upgrade();
        assert_eq!(again, read);
    }

    /// What the tab needs of the tree: entries in no category, a
    /// category's path, by use or not; a top category's
    /// subcategories go below the line with it when it is deleted.
    #[test]
    fn the_tree_says_where_each_shows() {
        let mut lib = Library::builtin();
        let m = LookKind::Material;
        assert!(lib.uncategorized(m).is_empty());
        let mine = lib.add(m, None);
        assert_eq!(lib.uncategorized(m), std::slice::from_ref(&mine));
        assert_eq!(lib.category_path("ferrous"), "Metals › Ferrous");
        // drawn in the language showing, kept in English in every one; one
        // the user renamed is called what they call it
        cad_words::in_language(cad_words::Language::De, || {
            assert_eq!(lib.category_path("ferrous"), "Metals › Ferrous");
            assert_eq!(lib.category_path_shown("ferrous"), "Metalle › Eisenmetalle");
            let mut own = lib.clone();
            own.rename_category("metals", "Alloys").unwrap();
            assert_eq!(own.category("metals").unwrap().shown_name(), "Alloys");
        });
        let wing = lib.add_category(m, Some("Wing"), Some("aircraft")).unwrap();
        lib.set_category_by_use("metals", true).unwrap();
        assert!(lib.category("metals").unwrap().by_use);
        assert!(lib.set_category_by_use("nowhere", true).is_err());
        lib.delete_category("aircraft").unwrap();
        let w = lib.category(&wing).unwrap();
        assert_eq!((w.parent.as_deref(), w.by_use), (None, true));
        let sub = lib.add_category(m, Some("Sub"), Some("woods")).unwrap();
        lib.delete_category("woods").unwrap();
        assert!(!lib.category(&sub).unwrap().by_use, "Woods was not");
    }

    /// A part's own entries: a copy of a library entry
    /// stands in for it where it was, in its categories; one of its own
    /// comes after; the library is as it was.
    #[test]
    fn a_part_sees_its_own_entries_over_the_library() {
        let lib = Library::builtin();
        let f = LookKind::Finish;
        let mut own = Library::default();
        assert!(own.take_copy(&lib, f, "Gloss Paint"));
        assert!(own.take_copy(&lib, f, "Gloss Paint"), "here already");
        assert!(!own.take_copy(&lib, f, "Nowhere"));
        assert!(own.finish("Gloss Paint").unwrap().categories.is_empty());
        own.look_mut(f, "Gloss Paint").unwrap().roughness = 0.5;
        let mine = own.add(f, None);
        let sees = lib.with_own(&own);
        assert_eq!(sees.look_of(f, "Gloss Paint").unwrap().roughness, 0.5);
        assert_ne!(lib.look_of(f, "Gloss Paint").unwrap().roughness, 0.5);
        assert_eq!(sees.names(f), [lib.names(f), vec![mine.clone()]].concat());
        assert_eq!(
            sees.categories_of(f, "Gloss Paint"),
            lib.categories_of(f, "Gloss Paint")
        );
        // renamed as any, onto a library entry's name too,
        // but not onto another of the part's own; still the same entry
        let mut renamed = own.clone();
        let gloss = lib.id_of(f, "Gloss Paint").unwrap().to_owned();
        assert!(matches!(
            renamed.rename_own(f, &mine, "Gloss Paint"),
            Err(LibraryError::Taken { .. })
        ));
        renamed.rename_own(f, &mine, "Matte Paint").unwrap();
        renamed.rename_own(f, &gloss, "Red").unwrap();
        assert_eq!(renamed.name_of(f, &gloss), Some("Red"));
        assert!(renamed.named(f, "Red") && !renamed.named(f, "Gloss Paint"));
        // taken out, the library's shows again
        assert!(own.remove_own(f, "Gloss Paint"));
        assert!(!own.remove_own(f, "Gloss Paint"));
        assert_eq!(
            lib.with_own(&own).look_of(f, "Gloss Paint"),
            lib.look_of(f, "Gloss Paint")
        );
    }

    /// The user's property templates: kept in order, a
    /// new one given an id that lasts through a rename, a name once, and
    /// read back from library.json as written.
    #[test]
    fn property_templates_keep_and_read_back() {
        use crate::properties::{Kind, Template, TemplateProperty};
        let t = |name: &str| Template {
            name: name.into(),
            from: None,
            properties: vec![TemplateProperty {
                name: "Supplier".into(),
                kind: Kind::Text,
                required: true,
                starts: String::new(),
            }],
        };
        let mut lib = Library::default();
        lib.keep_property_templates(&[t("Machined"), t("Bought")])
            .unwrap();
        let id = template_id(&lib.property_templates[0]).unwrap().to_owned();
        assert_ne!(Some(id.as_str()), template_id(&lib.property_templates[1]));
        // renamed: the same id
        let mut list = lib.property_templates.clone();
        list[0].name = "Turned".into();
        lib.keep_property_templates(&list).unwrap();
        assert_eq!(lib.property_template(&id).unwrap().name, "Turned");
        // a name twice: refused, nothing changed
        let before = lib.clone();
        let mut twice = lib.property_templates.clone();
        twice.push(t("turned"));
        assert!(lib.keep_property_templates(&twice).is_err());
        assert_eq!(lib, before);
        let text = serde_json::to_string(&lib).unwrap();
        let back: Library = serde_json::from_str(&text).unwrap();
        assert_eq!(back.property_templates, lib.property_templates);
    }

    /// A version made in German is the version made in English, its name too;
    /// only the row under its material says it in German.
    #[test]
    fn a_version_is_named_alike_in_every_language() {
        use cad_words::{Language, in_language};
        let made = |l| {
            in_language(l, || {
                let mut lib = Library::builtin();
                let pla = lib
                    .materials
                    .iter()
                    .find(|m| m.name == "PLA")
                    .unwrap()
                    .id
                    .clone();
                let id = lib.add_version(&pla, Fill::Share { share: 0.155 }).unwrap();
                let first = lib.material(&id).unwrap().name.clone();
                lib.set_fill(&id, "PLA", Fill::Share { share: 0.225 });
                let after = lib.material(&id).unwrap().name.clone();
                (first, after, lib.version_label(&id).unwrap())
            })
        };
        let (first, after, label) = made(Language::EnGb);
        assert!(first.contains("15.5"), "{first}");
        assert!(after.contains(&label), "{after} has {label}");
        for l in [Language::De, Language::Fr, Language::It] {
            let (a, b, shown) = made(l);
            assert_eq!((a, b), (first.clone(), after.clone()));
            assert!(shown.contains("22,5"), "{shown}");
        }
    }
}
