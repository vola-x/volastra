//! Sheet templates: one kind of file, `.vola-template`, holding what
//! a drawing starts from and what its sheets look like.
//!
//! A template is a drawing with no model in it ([`DrawingTemplate`]): its
//! settings (standard, projection angle, units, precision, dimension
//! text), styles and variables, and its sheets. Each sheet is drawn for one
//! paper, one way up, and one place in a drawing ([`SheetRole`]): a
//! drawing's first sheet, or every sheet after it (ISO 7200's first and
//! continuation sheets). On a sheet are its border, zones, fields
//! (the title block's cells a drawing fills in), pictures and projection
//! symbol ([`crate::model::Sheet::own`]); its lines, drawn with the sheet's
//! sketch, held by dimensions and relations; and its fixed words, notes. A
//! template is edited only in its own file, opened in a tab as a drawing
//! is.
//!
//! A drawing's sheet uses a template by key; it draws the template's sheet
//! for its paper and place, made one definition ([`flatten`]). The drawing
//! keeps a copy of every sheet of each template it uses ([`TemplateCopy`]),
//! so it draws the same on any computer, with the file or without it, and
//! a template saved again moves no drawing until Reload
//! ([`TemplateStatus::Newer`]). The app's own (ISO, ANSI) are code, fit
//! every paper, and need no copy.

use crate::format::def::{FormatDef, MarkKind};
use crate::format::file::{FileError, TEMPLATE_KIND, fnv, read_doc, write_doc};
use crate::format::resolve::Format;
use crate::geom::P2;
use crate::model::{AnnKind, Drawing, Placement, Sheet, SheetId};
use crate::standard::{Orientation, Paper, Standard};
use cad_brand::app;
use cad_words::drawing::template as words;
use serde::{Deserialize, Serialize};

/// Which of a drawing's sheets a template's sheet is drawn for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetRole {
    /// The drawing's first sheet, with the whole title block.
    #[default]
    First,
    /// Every sheet after the first (a continuation sheet's smaller title
    /// block); a template with none draws its first sheet there too.
    Following,
}

impl SheetRole {
    /// "First", "Following": the outliner's tag.
    pub fn label(self) -> &'static str {
        match self {
            SheetRole::First => words::FIRST.text(),
            SheetRole::Following => words::FOLLOWING.text(),
        }
    }

    /// "first sheet", "following sheets": as a sentence says it.
    pub fn words(self) -> &'static str {
        match self {
            SheetRole::First => words::FIRST_SHEET.text(),
            SheetRole::Following => words::FOLLOWING_SHEETS.text(),
        }
    }
}

/// A paper, which way up, and a place: what a template's sheet is drawn
/// for, and what a drawing's sheet asks of its template.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub paper: Paper,
    pub orientation: Orientation,
    /// `Custom` paper's size, landscape, millimetres.
    pub custom: Option<P2>,
    pub role: SheetRole,
}

impl Fit {
    pub fn new(paper: Paper, orientation: Orientation, role: SheetRole) -> Fit {
        Fit {
            paper,
            orientation,
            custom: None,
            role,
        }
    }

    /// A sheet's paper and way up, in `role`.
    pub fn of(sheet: &Sheet, role: SheetRole) -> Fit {
        Fit {
            paper: sheet.paper,
            orientation: sheet.orientation,
            custom: (sheet.paper == Paper::Custom)
                .then_some(sheet.custom)
                .flatten(),
            role,
        }
    }

    /// The same paper the same way up, whatever the place.
    pub fn same_paper(&self, other: &Fit) -> bool {
        self.paper == other.paper
            && self.orientation == other.orientation
            && (self.paper != Paper::Custom || {
                let a = self.custom.unwrap_or(Paper::Custom.landscape());
                let b = other.custom.unwrap_or(Paper::Custom.landscape());
                (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01
            })
    }

    /// Paper and place both.
    pub fn same(&self, other: &Fit) -> bool {
        self.same_paper(other) && self.role == other.role
    }

    /// Width and height as drawn, millimetres.
    pub fn size(&self) -> P2 {
        let l = match self.paper {
            Paper::Custom => self.custom.unwrap_or(Paper::Custom.landscape()),
            p => p.landscape(),
        };
        match self.orientation {
            Orientation::Landscape => [l[0].max(l[1]), l[0].min(l[1])],
            Orientation::Portrait => [l[0].min(l[1]), l[0].max(l[1])],
        }
    }

    /// "A3 landscape", "Custom 500 × 350 landscape".
    pub fn paper_label(&self) -> String {
        let way = self.orientation.id();
        match self.paper {
            Paper::Custom => {
                let s = self.size();
                words::custom_trim_trim2_way(trim(s[0]), trim(s[1]), way).to_string()
            }
            p => cad_words::drawing::standard::paper_way(p.name(), way).to_string(),
        }
    }
}

fn trim(v: f64) -> cad_words::Shown {
    let s = format!("{v:.1}");
    cad_words::Shown::new(s.trim_end_matches('0').trim_end_matches('.'))
}

/// Where a template came from.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "from")]
pub enum Source {
    /// One of the app's own (`iso`, `ansi`).
    Builtin { id: String },
    /// A file in the sheet templates folder: its path as last found, and
    /// its name there (`Acme/Machined`), by which it is found again when
    /// the folder has moved or the drawing is opened on another computer.
    File { path: String, name: String },
    /// The organisation's, kept in the PDM as write-once revisions.
    // cad_brand::older::PDM, in an older drawing
    #[serde(alias = "pantheon")]
    Pdm {
        id: String,
        revision: u32,
        name: String,
    },
}

impl Source {
    /// The key a library lists it under, and a sheet uses it by.
    pub fn key(&self) -> String {
        match self {
            Source::Builtin { id } => id.clone(),
            Source::File { name, .. } => format!("file:{name}"),
            Source::Pdm { id, .. } => format!("pdm:{id}"),
        }
    }

    /// Where it is from, in words.
    pub fn place(&self) -> &'static str {
        match self {
            Source::Builtin { .. } => app!(),
            Source::File { .. } => words::YOURS.text(),
            Source::Pdm { .. } => words::YOUR_ORGANISATION.text(),
        }
    }
}

/// A template's key ([`Source::key`]) as a drawing's file has it: an older
/// one has an organisation's under the PDM's older name.
fn key_now(key: String) -> String {
    match key
        .strip_prefix(cad_brand::older::PDM)
        .and_then(|k| k.strip_prefix(':'))
    {
        Some(id) => format!("pdm:{id}"),
        None => key,
    }
}

/// A sheet's template's key, read ([`key_now`]).
pub(crate) fn read_key<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.map(key_now))
}

/// A drawing's templates by their keys, read ([`key_now`]).
pub(crate) fn read_keyed<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<std::collections::BTreeMap<String, TemplateCopy>, D::Error> {
    let read = std::collections::BTreeMap::<String, TemplateCopy>::deserialize(d)?;
    Ok(read.into_iter().map(|(k, v)| (key_now(k), v)).collect())
}

/// One of a template's sheets as a drawing keeps it: what it is for, and
/// what is drawn on it made one definition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemplateSheet {
    pub paper: Paper,
    pub orientation: Orientation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<P2>,
    pub role: SheetRole,
    pub def: FormatDef,
    /// The template was saved without it since: the drawing keeps drawing
    /// what it had (the sheet panel says so).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

impl TemplateSheet {
    pub fn fit(&self) -> Fit {
        Fit {
            paper: self.paper,
            orientation: self.orientation,
            custom: self.custom,
            role: self.role,
        }
    }
}

/// The sheet of `sheets` drawn for `want`: the one for its paper and
/// place, else the first sheet for its paper (a template with no
/// following sheets).
fn sheet_for<'a>(sheets: &'a [TemplateSheet], want: &Fit) -> Option<&'a TemplateSheet> {
    sheets.iter().find(|t| t.fit().same(want)).or_else(|| {
        sheets
            .iter()
            .find(|t| t.role == SheetRole::First && t.fit().same_paper(want))
    })
}

/// A sheet template as a drawing keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemplateCopy {
    pub source: Source,
    pub title: String,
    /// The template's fingerprint when the drawing took it
    /// ([`TemplateEntry::fingerprint`]); a PDM template's revision is
    /// in its source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken: Option<String>,
    pub sheets: Vec<TemplateSheet>,
}

impl TemplateCopy {
    pub fn sheet_for(&self, want: &Fit) -> Option<&TemplateSheet> {
        sheet_for(&self.sheets, want)
    }
}

/// How a sheet's template stands against where it came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TemplateStatus {
    /// The app's own, as the app draws it: nothing to say.
    Builtin,
    /// As the template is now: nothing to say.
    Current,
    /// Saved again since the drawing took it (a file changed, a newer
    /// revision in the PDM): Reload takes it.
    Newer,
    /// Not to be found (a file moved or deleted, deleted from the PDM):
    /// the drawing's copy is drawn.
    Missing,
    /// The organisation's, not checked while the PDM is signed out: the
    /// drawing's copy is drawn, and nothing is wrong.
    Unchecked,
    /// The template has no sheet for this sheet's paper (any more): the
    /// drawing's copy is drawn until another paper or template is picked.
    NoSheet,
}

/// What [`Drawing::sheet_status`] says and the sheet panel shows.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetStatus {
    pub status: TemplateStatus,
    /// The words of the panel's one line ("Newer version available"); none
    /// when there is nothing to say.
    pub line: Option<String>,
}

impl Drawing {
    /// A sheet's place: the drawing's first sheet, or one after it.
    pub fn role_of(&self, id: SheetId) -> SheetRole {
        if self.sheets.first().map(|s| s.id) == Some(id) {
            SheetRole::First
        } else {
            SheetRole::Following
        }
    }

    /// What a sheet asks of its template: its paper, way up and place.
    pub fn fit_of(&self, id: SheetId) -> Option<Fit> {
        let sheet = self.sheet(id)?;
        Some(Fit::of(sheet, self.role_of(id)))
    }

    /// The border and title block a sheet draws, as a definition. In a
    /// template's own document, the sheet's own (its sketch and notes are
    /// drawn as they are); in a drawing, its template's sheet for it.
    pub fn sheet_def(&self, id: SheetId) -> Option<FormatDef> {
        let sheet = self.sheet(id)?;
        if let Some(own) = &sheet.own {
            return Some((**own).clone());
        }
        let key = sheet.template.as_deref()?;
        match self.templates.get(key) {
            Some(copy) => copy.sheet_for(&self.fit_of(id)?).map(|t| t.def.clone()),
            None => {
                let mut def = crate::format::builtin(key)?;
                // field edits made before templates, to the app's own
                if let Some(e) = self.format_edits.get(key) {
                    def.apply_field_edits(e);
                }
                Some(def)
            }
        }
    }

    /// What REV says while the drawing is a draft: the word its sheet's
    /// template gives (`sheet`), or the first sheet's.
    pub fn draft_word(&self, sheet: Option<SheetId>) -> String {
        sheet
            .or_else(|| self.sheets.first().map(|s| s.id))
            .and_then(|s| self.sheet_def(s))
            .and_then(|d| d.draft.clone())
            .unwrap_or_else(|| crate::revisions::DRAFT.to_owned())
    }

    /// A sheet's border and title block laid on its paper.
    pub fn sheet_format(&self, id: SheetId) -> Option<Format> {
        let sheet = self.sheet(id)?;
        let def = self.sheet_def(id)?;
        let key = sheet.template.as_deref().unwrap_or("sheet");
        Some(def.resolve(key, sheet.size(), self.settings.projection))
    }

    /// "Acme", "ISO", "None": a sheet's template as lists name it.
    pub fn template_title(&self, id: SheetId) -> String {
        let Some(sheet) = self.sheet(id) else {
            return String::new();
        };
        if sheet.own.is_some() {
            return sheet.name.clone();
        }
        match sheet.template.as_deref() {
            None => words::NONE.text().into(),
            Some(key) => self.template_title_of(key),
        }
    }

    /// A template's title by its key.
    pub fn template_title_of(&self, key: &str) -> String {
        match self.templates.get(key) {
            Some(c) => c.title.clone(),
            None => crate::format::BUILTIN
                .iter()
                .find(|(i, _)| *i == key)
                .map(|(_, t)| (*t).to_owned())
                .unwrap_or_else(|| key.to_owned()),
        }
    }

    /// The sheets using a template.
    pub fn template_users(&self, key: &str) -> Vec<SheetId> {
        self.sheets
            .iter()
            .filter(|s| s.template.as_deref() == Some(key))
            .map(|s| s.id)
            .collect()
    }

    /// The papers a sheet using `key` can be: the template's, each way up
    /// it has; none for the app's own, which fit any.
    pub fn papers_of(&self, key: &str) -> Option<Vec<Fit>> {
        let copy = self.templates.get(key)?;
        let mut out: Vec<Fit> = Vec::new();
        for t in copy.sheets.iter().filter(|t| !t.gone) {
            let f = Fit {
                role: SheetRole::First,
                ..t.fit()
            };
            if !out.iter().any(|o| o.same_paper(&f)) {
                out.push(f);
            }
        }
        Some(out)
    }

    /// A sheet uses a template from the library: the drawing takes a copy
    /// of all its sheets (unless it has one already), and the variables its
    /// words name that the drawing has not. The values typed in the
    /// sheet's title block stay, by field name. False when the template has
    /// no sheet for the sheet's paper.
    pub fn use_template(&mut self, id: SheetId, entry: &crate::library::TemplateEntry) -> bool {
        let Some(fit) = self.fit_of(id) else {
            return false;
        };
        if !entry.fits(&fit) {
            return false;
        }
        self.take_template(entry);
        if let Some(s) = self.sheet_mut(id) {
            s.template = Some(entry.key.clone());
        }
        self.prune_templates();
        true
    }

    /// Every sheet uses a template, each its own sheet of it; the sheets
    /// whose paper it has not are left as they are and returned.
    pub fn use_template_everywhere(
        &mut self,
        entry: &crate::library::TemplateEntry,
    ) -> Vec<SheetId> {
        let ids: Vec<SheetId> = self.sheets.iter().map(|s| s.id).collect();
        let mut left = Vec::new();
        for id in ids {
            if !self.use_template(id, entry) {
                left.push(id);
            }
        }
        left
    }

    /// The copy of a template the drawing keeps, taken unless it has one.
    fn take_template(&mut self, entry: &crate::library::TemplateEntry) {
        if entry.template.is_none() || self.templates.contains_key(&entry.key) {
            return;
        }
        self.templates.insert(entry.key.clone(), entry.copy());
        self.add_missing_variables(entry);
    }

    /// The template's variables the drawing has not, added: its words name
    /// them (the company's name, typed once).
    fn add_missing_variables(&mut self, entry: &crate::library::TemplateEntry) {
        let Some(t) = &entry.template else { return };
        for v in &t.drawing.variables {
            if !self.variables.iter().any(|x| x.name == v.name) {
                self.variables.push(v.clone());
            }
        }
    }

    /// Reload: the drawing takes the template as the library has it now.
    /// A sheet of it that a sheet here draws and the template no longer
    /// has is kept, marked gone. False when the drawing has no copy of it.
    pub fn reload_template(&mut self, key: &str, entry: &crate::library::TemplateEntry) -> bool {
        if !self.templates.contains_key(key) || entry.template.is_none() {
            return false;
        }
        let used: Vec<Fit> = self
            .template_users(key)
            .into_iter()
            .filter_map(|id| self.fit_of(id))
            .collect();
        let old = self.templates.remove(key).expect("checked above");
        let mut copy = entry.copy();
        for want in used {
            if copy.sheet_for(&want).is_none()
                && let Some(t) = old.sheet_for(&want)
            {
                copy.sheets.push(TemplateSheet {
                    gone: true,
                    ..t.clone()
                });
            }
        }
        self.templates.insert(entry.key.clone(), copy);
        if entry.key != key {
            for s in &mut self.sheets {
                if s.template.as_deref() == Some(key) {
                    s.template = Some(entry.key.clone());
                }
            }
        }
        self.add_missing_variables(entry);
        true
    }

    /// How a template stands against the library.
    pub fn template_status(&self, key: &str, library: &crate::library::Library) -> TemplateStatus {
        let Some(copy) = self.templates.get(key) else {
            return TemplateStatus::Builtin;
        };
        let Some(now) = library.find(&copy.source) else {
            if matches!(copy.source, Source::Pdm { .. }) && !library.pdm_listed {
                return TemplateStatus::Unchecked;
            }
            return TemplateStatus::Missing;
        };
        let newer = match (&copy.source, &now.source) {
            (Source::Pdm { revision: a, .. }, Source::Pdm { revision: b, .. }) => b > a,
            _ => copy.taken.as_deref() != Some(now.fingerprint.as_str()),
        };
        if newer {
            TemplateStatus::Newer
        } else {
            TemplateStatus::Current
        }
    }

    /// How a sheet's template stands, and the line the sheet panel shows.
    pub fn sheet_status(&self, id: SheetId, library: &crate::library::Library) -> SheetStatus {
        let none = SheetStatus {
            status: TemplateStatus::Current,
            line: None,
        };
        let Some(sheet) = self.sheet(id) else {
            return none;
        };
        let Some(key) = sheet.template.as_deref() else {
            return none;
        };
        let Some(copy) = self.templates.get(key) else {
            return SheetStatus {
                status: TemplateStatus::Builtin,
                line: None,
            };
        };
        let fit = self.fit_of(id).expect("the sheet is there");
        let drawn = copy.sheet_for(&fit);
        if drawn.is_none_or(|t| t.gone) {
            return SheetStatus {
                status: TemplateStatus::NoSheet,
                line: Some(
                    words::no_paper_label_sheet_in_title(fit.paper_label(), &copy.title)
                        .to_string(),
                ),
            };
        }
        let status = self.template_status(key, library);
        let line = match status {
            TemplateStatus::Newer => Some(match &copy.source {
                Source::Pdm { .. } => match library.find(&copy.source).map(|e| &e.source) {
                    Some(Source::Pdm { revision, .. }) => {
                        words::revision_revision_available(revision).to_string()
                    }
                    _ => words::NEWER_VERSION_AVAILABLE.text().to_owned(),
                },
                _ => words::NEWER_VERSION_AVAILABLE.text().to_owned(),
            }),
            TemplateStatus::Missing => Some(words::TEMPLATE_NOT_FOUND.text().to_owned()),
            TemplateStatus::Unchecked => {
                Some(words::NOT_CHECKED_SIGNED_OUT_OF_IMBREX.text().to_owned())
            }
            _ => None,
        };
        SheetStatus { status, line }
    }

    /// The copies no sheet uses, dropped.
    pub fn prune_templates(&mut self) {
        let used: Vec<String> = self
            .sheets
            .iter()
            .filter_map(|s| s.template.clone())
            .collect();
        self.templates.retain(|k, _| used.contains(k));
    }

    /// A template's first paper and place it has no sheet for, to offer
    /// New Sheet: `near`'s following sheet, then its paper the other way
    /// up, then the papers in order, landscape first; A3 landscape's first
    /// when it has them all.
    pub fn free_fit(&self, near: Option<SheetId>) -> Fit {
        let has = |f: &Fit| {
            self.sheets
                .iter()
                .any(|s| Fit::of(s, s.role.unwrap_or_default()).same(f))
        };
        let mut tries: Vec<Fit> = Vec::new();
        if let Some(s) = near.and_then(|n| self.sheet(n)) {
            tries.push(Fit::new(s.paper, s.orientation, SheetRole::Following));
            tries.push(Fit::new(s.paper, s.orientation.flipped(), SheetRole::First));
        }
        for p in Paper::ALL.into_iter().filter(|p| *p != Paper::Custom) {
            for o in [Orientation::Landscape, Orientation::Portrait] {
                tries.push(Fit::new(p, o, SheetRole::First));
            }
        }
        tries.into_iter().find(|f| !has(f)).unwrap_or(Fit::new(
            Paper::A3,
            Orientation::Landscape,
            SheetRole::First,
        ))
    }

    /// Whether this is a sheet template's own document: its sheets are
    /// drawn for papers and places, each with its own border and fields.
    pub fn is_template(&self) -> bool {
        !self.sheets.is_empty() && self.sheets.iter().all(|s| s.own.is_some())
    }
}

/// A sheet of a template's own document as a drawing draws it: the sheet's
/// own border, zones, fields, pictures and symbol, its sketch's curves
/// (construction left out) and its notes with no leader, one definition,
/// each mark where it is on this sheet's paper.
pub fn flatten(d: &Drawing, sheet: &Sheet) -> FormatDef {
    let mut def = match &sheet.own {
        Some(own) => (**own).clone(),
        None => FormatDef::blank(&sheet.name),
    };
    let size = sheet.size();
    let mut kinds: Vec<MarkKind> = d
        .annotations
        .iter()
        .filter(|a| a.placement == Placement::Sheet(sheet.id) && !a.hidden)
        .flat_map(|a| d.note_as_format_text(a.id))
        .collect();
    if let Some(sk) = &sheet.sketch {
        for g in &sk.state.geometry {
            if !g.construction
                && let Some(k) = crate::format::convert::mark_from_curve(&g.geometry)
            {
                kinds.push(k);
            }
        }
    }
    for k in kinds {
        // a curve too small to be a mark (a zero-length line) is no loss
        let _ = def.add(size, k, None);
    }
    def
}

/// A sheet template: what a drawing starts from, and its sheets' looks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DrawingTemplate {
    /// "Acme": what the pickers list.
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Its settings, styles, variables and sheets; no models or views.
    pub drawing: Drawing,
}

/// What a new template starts from (New Sheet Template…).
#[derive(Clone, Copy, Debug)]
pub enum Start<'a> {
    /// The app's own: its border, zones and title block on each paper.
    Builtin(&'a str),
    /// A copy of another template: its settings and all its sheets.
    Template(&'a DrawingTemplate),
    /// A border and zones, nothing else.
    Border,
}

/// What New Sheet in a template starts the sheet from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetFrom {
    /// A copy of another of the template's sheets.
    Sheet(SheetId),
    /// The app's own (`iso`, `ansi`): its border, zones and title block.
    Builtin(String),
    /// A border and zones, nothing else.
    Border,
}

/// What Save as Sheet Template left out, because it names a model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    pub models: usize,
    pub views: usize,
    /// Dimensions, centre marks, notes with model leaders, BOMs, balloons,
    /// bend tables.
    pub annotations: usize,
    /// Sheet sketches held to model edges.
    pub sketches: usize,
    /// Sheets of a paper and place another sheet took first.
    pub sheets: usize,
}

impl LeftOut {
    pub fn is_empty(&self) -> bool {
        *self == LeftOut::default()
    }

    /// "1 model, 3 views and 12 annotations": what the user is told.
    pub fn said(&self) -> String {
        let n = |k: usize, one: &str, many: &str| {
            if k == 1 {
                format!("1 {one}")
            } else {
                format!("{k} {many}")
            }
        };
        let mut parts = Vec::new();
        if self.models > 0 {
            parts.push(n(self.models, "model", "models"));
        }
        if self.views > 0 {
            parts.push(n(self.views, "view", "views"));
        }
        if self.annotations > 0 {
            parts.push(n(self.annotations, "annotation", "annotations"));
        }
        if self.sketches > 0 {
            parts.push(n(
                self.sketches,
                words::SHEET_SKETCH_HELD_TO_THE_MODEL.text(),
                words::SHEET_SKETCHES_HELD_TO_THE_MODEL.text(),
            ));
        }
        if self.sheets > 0 {
            parts.push(n(
                self.sheets,
                words::SHEET_OF_A_PAPER_ANOTHER_HAD.text(),
                words::SHEETS_OF_PAPERS_OTHERS_HAD_TAKEN.text(),
            ));
        }
        match parts.len() {
            0 => String::new(),
            1 => parts.remove(0),
            _ => {
                let last = parts.pop().unwrap_or_default();
                words::join_and_last(parts.join(cad_words::app::LIST_SEPARATOR.text()), &last)
                    .to_string()
            }
        }
    }
}

impl DrawingTemplate {
    /// An empty template under a standard: its settings, styles, no sheet.
    pub fn new(title: &str, standard: Standard) -> DrawingTemplate {
        DrawingTemplate {
            title: title.trim().into(),
            description: String::new(),
            drawing: Drawing::new(title.trim(), "", standard),
        }
    }

    /// New Sheet Template…: a template started from the app's own, another
    /// template or a border alone, with a first sheet for each of `papers`
    /// and, when `following`, a following sheet for each too. A copy of
    /// another template keeps all its sheets and takes no papers.
    pub fn start(
        title: &str,
        from: Start<'_>,
        papers: &[(Paper, Orientation)],
        following: bool,
    ) -> DrawingTemplate {
        if let Start::Template(t) = from {
            let mut copy = t.clone();
            copy.title = title.trim().into();
            copy.drawing.name = copy.title.clone();
            return copy;
        }
        let standard = match from {
            Start::Builtin("ansi") => Standard::Ansi,
            _ => Standard::Iso,
        };
        let mut t = DrawingTemplate::new(title, standard);
        let roles: &[SheetRole] = if following {
            &[SheetRole::First, SheetRole::Following]
        } else {
            &[SheetRole::First]
        };
        for (paper, orientation) in papers {
            for role in roles {
                let own = match (from, role) {
                    (Start::Builtin(id), SheetRole::First) => crate::format::builtin(id),
                    (Start::Builtin(id), SheetRole::Following) => {
                        crate::format::builtin_following(id)
                    }
                    _ => None,
                }
                .unwrap_or_else(|| border_alone(standard));
                t.push_sheet(Fit::new(*paper, *orientation, *role), own);
            }
        }
        t
    }

    fn push_sheet(&mut self, fit: Fit, own: FormatDef) -> SheetId {
        let d = &mut self.drawing;
        let id = d.add_sheet(fit.paper, fit.orientation, None);
        if let Some(s) = d.sheet_mut(id) {
            s.custom = fit.custom;
            s.role = Some(fit.role);
            s.own = Some(Box::new(own));
            s.name = fit_name(&fit);
        }
        id
    }

    /// Its sheets, each with what it is for.
    pub fn sheets(&self) -> impl Iterator<Item = (&Sheet, Fit)> {
        self.drawing
            .sheets
            .iter()
            .map(|s| (s, Fit::of(s, s.role.unwrap_or_default())))
    }

    /// The sheet drawn for `fit`, if it has one.
    pub fn sheet_for(&self, fit: &Fit) -> Option<SheetId> {
        self.sheets().find(|(_, f)| f.same(fit)).map(|(s, _)| s.id)
    }

    /// New Sheet in a template: a sheet for `fit`, a copy of another sheet
    /// (its border, fields, pictures, lines and words, moved for the new
    /// paper as [`keep_sheet_to_corners`] moves them), the app's own (its
    /// following sheet's one-row block for a following sheet) or a border
    /// alone. The sheet already drawn for `fit` when there is one.
    pub fn add_sheet(&mut self, fit: Fit, from: &SheetFrom) -> SheetId {
        if let Some(id) = self.sheet_for(&fit) {
            return id;
        }
        let src = match from {
            SheetFrom::Sheet(f) => self.drawing.sheet(*f).cloned(),
            SheetFrom::Builtin(key) => {
                let own = match fit.role {
                    SheetRole::First => crate::format::builtin(key),
                    SheetRole::Following => crate::format::builtin_following(key),
                };
                let own = own.unwrap_or_else(|| border_alone(self.standard()));
                return self.push_sheet(fit, own);
            }
            SheetFrom::Border => None,
        };
        let Some(src) = src else {
            return self.push_sheet(fit, border_alone(self.standard()));
        };
        let own = src
            .own
            .as_deref()
            .cloned()
            .unwrap_or_else(|| FormatDef::blank("Sheet"));
        let id = self.push_sheet(fit, own);
        // a copy where it is, then moved for the new paper as a change of
        // paper moves it
        let notes: Vec<crate::model::Annotation> = self
            .drawing
            .annotations
            .iter()
            .filter(|a| a.placement == Placement::Sheet(src.id))
            .cloned()
            .collect();
        for mut a in notes {
            a.id = self.drawing.new_ann_id();
            a.placement = Placement::Sheet(id);
            self.drawing.annotations.push(a);
        }
        if let Some(s) = self.drawing.sheet_mut(id) {
            s.sketch = src.sketch.clone();
        }
        keep_sheet_to_corners(&mut self.drawing, id, src.size());
        id
    }

    /// Save as Sheet Template: a drawing made a template, each of its
    /// sheets (in order) one of the template's for its paper and the place
    /// `roles` gives it (the first sheet first, the rest following, when
    /// none), with what it draws now as its own; sheets of a paper and
    /// place one before them took are left out. Values typed in the title
    /// blocks stay only when `keep_values`.
    pub fn from_drawing(
        d: &Drawing,
        title: &str,
        roles: &[(SheetId, SheetRole)],
        keep_values: bool,
    ) -> (DrawingTemplate, LeftOut) {
        let mut left = LeftOut {
            models: d.models.len(),
            views: d.views.len(),
            ..LeftOut::default()
        };
        let mut t = DrawingTemplate::new(title, d.settings.standard);
        t.drawing.settings = d.settings.clone();
        t.drawing.styles = d.styles.clone();
        t.drawing.variables = d.variables.clone();
        for (i, s) in d.sheets.iter().enumerate() {
            let role = roles
                .iter()
                .find(|(id, _)| *id == s.id)
                .map(|(_, r)| *r)
                .unwrap_or(if i == 0 {
                    SheetRole::First
                } else {
                    SheetRole::Following
                });
            let fit = Fit::of(s, role);
            if t.sheet_for(&fit).is_some() {
                left.sheets += 1;
                continue;
            }
            let own = d
                .sheet_def(s.id)
                .unwrap_or_else(|| FormatDef::blank("Sheet"));
            let id = t.push_sheet(fit, own);
            for a in &d.annotations {
                if a.placement != Placement::Sheet(s.id) {
                    continue;
                }
                if !(matches!(a.kind, AnnKind::Note(_)) && a.anchors().is_empty()) {
                    continue;
                }
                let mut a = a.clone();
                a.id = t.drawing.new_ann_id();
                a.placement = Placement::Sheet(id);
                t.drawing.annotations.push(a);
            }
            let sketch = s.sketch.clone().filter(|k| {
                if !k.externals.is_empty() {
                    left.sketches += 1;
                    false
                } else {
                    !k.is_empty()
                }
            });
            if let Some(sh) = t.drawing.sheet_mut(id) {
                sh.sketch = sketch;
                sh.scale = s.scale;
                if keep_values {
                    sh.fields = s.fields.clone();
                }
            }
        }
        let kept: usize = t.drawing.annotations.len();
        left.annotations = d.annotations.len().saturating_sub(kept);
        (t, left)
    }

    pub fn standard(&self) -> Standard {
        self.drawing.settings.standard
    }

    /// Its sheets as a drawing takes them, each made one definition.
    pub fn flattened(&self) -> Vec<TemplateSheet> {
        self.sheets()
            .map(|(s, fit)| TemplateSheet {
                paper: fit.paper,
                orientation: fit.orientation,
                custom: fit.custom,
                role: fit.role,
                def: flatten(&self.drawing, s),
                gone: false,
            })
            .collect()
    }

    /// What is wrong with it, each said as the user reads it.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.title.trim().is_empty() {
            out.push(words::THE_TEMPLATE_HAS_NO_TITLE.text().to_owned());
        }
        if self.drawing.sheets.is_empty() {
            out.push(words::THE_TEMPLATE_HAS_NO_SHEET.text().to_owned());
        }
        let mut seen: Vec<Fit> = Vec::new();
        for (s, fit) in self.sheets() {
            if seen.iter().any(|f| f.same(&fit)) {
                out.push(
                    words::two_sheets_are_drawn_for_paper(fit.paper_label(), fit.role.words())
                        .to_string(),
                );
            }
            seen.push(fit);
            if let Some(own) = &s.own {
                for p in own.problems() {
                    out.push(cad_words::app::label_value(fit_name(&fit), &p).to_string());
                }
            }
        }
        if !self.drawing.models.is_empty() || !self.drawing.views.is_empty() {
            out.push(words::THE_TEMPLATE_NAMES_A_MODEL_A.text().to_owned());
        }
        out
    }

    /// Its text in its file, as the PDM keeps it too.
    pub fn text(&self) -> String {
        write_template(self)
    }

    /// Its fingerprint: two the same are the same template.
    pub fn fingerprint(&self) -> String {
        fnv(self.text().as_bytes())
    }
}

/// The name of a template sheet's own block of marks placed where they
/// are on the sheet.
const ON_THE_SHEET: &str = "On the sheet";

/// A mark a template's tools place (a field, a picture, the projection
/// symbol), given as the sheet has it: into the title block of the app's
/// it lies in, if one, so it keeps to that block's corner; else where it
/// is on the sheet, in a block of the sheet's own held to the paper's
/// top-left corner, which New Sheet keeps to the nearest corner as it
/// does the sheet's lines and notes ([`DrawingTemplate::add_sheet`]).
pub fn place_mark(
    def: &mut FormatDef,
    size: P2,
    kind: MarkKind,
) -> Result<crate::format::MarkId, crate::format::edit::EditError> {
    let pts = kind.points();
    let n = pts.len().max(1) as f64;
    let c = pts
        .iter()
        .fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
    let held = def
        .blocks
        .iter()
        .find(|b| b.keep_clear && def.block_bounds(size, b.id).inflate(0.5).contains(c))
        .map(|b| b.id);
    let block = match held {
        Some(b) => b,
        None => sheet_block(def),
    };
    def.add(size, kind, Some(block))
}

/// A template sheet's own block of marks where they are on the sheet.
fn sheet_block(def: &mut FormatDef) -> crate::format::MarkId {
    if let Some(b) = def.blocks.iter().find(|b| is_sheet_block(b)) {
        return b.id;
    }
    def.add_block(
        ON_THE_SHEET,
        crate::format::Frame::Paper,
        crate::format::Anchor::TopLeft,
        false,
    )
}

fn is_sheet_block(b: &crate::format::Block) -> bool {
    b.frame == crate::format::Frame::Paper
        && b.anchor == crate::format::Anchor::TopLeft
        && b.offset == [0.0, 0.0]
        && !b.keep_clear
        && !b.loose
}

/// A template sheet's lines, words and marks moved for its paper, which
/// was `old`: the sketch's groups each keep to the corner they are nearest
/// ([`crate::sketches::corner_groups`]); a field, picture or note inside a
/// group's box goes with it, so a title block stays whole; one outside
/// every group keeps to its own nearest corner. Marks in a title block of
/// the app's go with the block already.
pub fn keep_sheet_to_corners(d: &mut Drawing, id: SheetId, old: P2) {
    let Some(sheet) = d.sheet(id) else { return };
    let new = sheet.size();
    let (dw, dh) = (new[0] - old[0], new[1] - old[1]);
    if dw == 0.0 && dh == 0.0 {
        return;
    }
    let groups = sheet
        .sketch
        .as_ref()
        .map(|k| crate::sketches::corner_groups(&k.state, old, dw, dh))
        .unwrap_or_default();
    let shift = |p: P2| -> P2 {
        crate::sketches::shift_with(&groups, p).unwrap_or_else(|| {
            let to = keep_to_corner(p, old, dw, dh);
            [to[0] - p[0], to[1] - p[1]]
        })
    };
    if let Some(s) = d.sheet_mut(id) {
        if let Some(own) = s.own.as_deref_mut() {
            for b in own.blocks.iter_mut().filter(|b| is_sheet_block(b)) {
                for m in &mut b.marks {
                    let pts = m.kind.points();
                    let n = pts.len().max(1) as f64;
                    let c = pts
                        .iter()
                        .fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
                    let by = shift(c);
                    for p in m.kind.points_mut() {
                        *p = [p[0] + by[0], p[1] + by[1]];
                    }
                }
            }
        }
        if let Some(k) = &mut s.sketch {
            crate::sketches::move_groups(&mut k.state, &groups);
        }
    }
    for a in d
        .annotations
        .iter_mut()
        .filter(|a| a.placement == Placement::Sheet(id))
    {
        if let AnnKind::Note(n) = &mut a.kind {
            let by = shift(n.at);
            n.at = [n.at[0] + by[0], n.at[1] + by[1]];
        }
    }
}

/// "A3 landscape · First": a template sheet's name.
pub fn fit_name(fit: &Fit) -> String {
    cad_words::app::clauses(fit.paper_label(), fit.role.label()).to_string()
}

/// A point on a sheet of `old` size kept as far from the corner it is
/// nearest on a sheet `dw` wider and `dh` taller: sheet millimetres, y down.
pub fn keep_to_corner(p: P2, old: P2, dw: f64, dh: f64) -> P2 {
    let x = if p[0] > old[0] / 2.0 { p[0] + dw } else { p[0] };
    let y = if p[1] > old[1] / 2.0 { p[1] + dh } else { p[1] };
    [x, y]
}

/// A border and zones alone, as the app's own for `standard` has them.
fn border_alone(standard: Standard) -> FormatDef {
    let mut def = crate::format::builtin(crate::format::default_for(standard))
        .unwrap_or_else(|| FormatDef::blank("Sheet"));
    def.title = "Sheet".into();
    def.blocks.clear();
    def
}

/// Reads a template file.
pub fn read_template(text: &str) -> Result<DrawingTemplate, FileError> {
    let mut t: DrawingTemplate = read_doc(text, TEMPLATE_KIND, "template")?;
    // whatever the file says, a template names no model, and its sheets
    // are template sheets
    t.drawing.models.clear();
    t.drawing.views.clear();
    t.drawing
        .annotations
        .retain(|a| matches!(a.placement, Placement::Sheet(_)) && a.anchors().is_empty());
    t.drawing.templates.clear();
    for s in &mut t.drawing.sheets {
        s.template = None;
        if s.own.is_none() {
            s.own = Some(Box::new(FormatDef::blank("Sheet")));
        }
        if s.role.is_none() {
            s.role = Some(SheetRole::First);
        }
    }
    Ok(t)
}

/// A template file's text.
pub fn write_template(t: &DrawingTemplate) -> String {
    write_doc(t, TEMPLATE_KIND, "template")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Library, TemplateEntry};
    use crate::model::{Annotation, Note};
    use crate::standard::{LengthUnit, Projection};
    use cad_brand::pdm;

    pub(crate) fn note(d: &mut Drawing, sheet: SheetId, at: P2, text: &str) {
        let id = d.new_ann_id();
        d.annotations.push(Annotation {
            id,
            placement: Placement::Sheet(sheet),
            kind: AnnKind::Note(Note {
                at,
                text: text.into(),
                leaders: Vec::new(),
                border: false,
                style: None,
                align: Default::default(),
                height: None,
                corner: None,
                hide_leaders: false,
            }),
            line: None,
            name: None,
            hidden: false,
            locked: false,
        });
    }

    fn acme() -> DrawingTemplate {
        let mut t = DrawingTemplate::start(
            "Acme",
            Start::Builtin("iso"),
            &[
                (Paper::A3, Orientation::Landscape),
                (Paper::A2, Orientation::Landscape),
            ],
            true,
        );
        t.drawing.variables.push(crate::model::Variable {
            name: "company".into(),
            value: "Acme Ltd".into(),
            description: String::new(),
        });
        let first = t
            .sheet_for(&Fit::new(
                Paper::A3,
                Orientation::Landscape,
                SheetRole::First,
            ))
            .unwrap();
        note(&mut t.drawing, first, [28.0, 270.0], "{{company}}");
        t
    }

    fn file_entry(t: &DrawingTemplate) -> TemplateEntry {
        TemplateEntry::new(
            t.clone(),
            Source::File {
                path: "/x/Acme.vola-template".into(),
                name: "Acme".into(),
            },
        )
    }

    #[test]
    fn a_template_has_a_sheet_per_paper_and_place() {
        let t = acme();
        assert_eq!(t.drawing.sheets.len(), 4);
        assert!(t.drawing.is_template());
        assert!(t.problems().is_empty(), "{:?}", t.problems());
        let names: Vec<&str> = t.drawing.sheets.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "A3 landscape · First",
                "A3 landscape · Following",
                "A2 landscape · First",
                "A2 landscape · Following"
            ]
        );
        // a following sheet of the app's own keeps the first row alone
        let f = t
            .sheet_for(&Fit::new(
                Paper::A3,
                Orientation::Landscape,
                SheetRole::Following,
            ))
            .unwrap();
        let fields: Vec<String> = t
            .drawing
            .sheet(f)
            .unwrap()
            .own
            .as_ref()
            .unwrap()
            .fields()
            .map(|x| x.name.clone())
            .collect();
        assert_eq!(fields, ["title", "part_number", "sheet", "revision"]);
        // through its file and back
        let text = write_template(&t);
        assert!(
            text.contains("\"kind\": \"sheet_template\""),
            "{}",
            &text[..120]
        );
        assert_eq!(read_template(&text).unwrap(), t);
    }

    #[test]
    fn a_drawing_draws_the_templates_sheet_for_each_of_its_sheets() {
        let t = acme();
        let e = file_entry(&t);
        let mut d = e.make("Bracket", "k1", Paper::A3, Orientation::Landscape);
        assert_eq!(d.settings.standard, Standard::Iso);
        assert_eq!(
            d.variables.len(),
            1,
            "the template's variables come with it"
        );
        let s1 = d.sheets[0].id;
        assert_eq!(d.sheets[0].template.as_deref(), Some("file:Acme"));
        // the first sheet's look has the note made format text, and the
        // whole title block
        let def1 = d.sheet_def(s1).unwrap();
        assert!(def1.fields().any(|f| f.name == "material"));
        let f1 = d.sheet_format(s1).unwrap();
        assert!(f1.pieces.iter().any(|p| matches!(&p.shape, crate::format::resolve::Shape::Text { text, .. } if text.contains("{{company}}"))));
        // a second sheet draws the following sheet
        let s2 = d.add_sheet(Paper::A3, Orientation::Landscape, Some("file:Acme".into()));
        let def2 = d.sheet_def(s2).unwrap();
        assert!(!def2.fields().any(|f| f.name == "material"));
        // the papers it can be are the template's
        let papers = d.papers_of("file:Acme").unwrap();
        assert_eq!(papers.len(), 2);
        // an A4 sheet has none: Use Template says no
        let s3 = d.add_sheet(Paper::A4, Orientation::Landscape, None);
        assert!(!d.use_template(s3, &e));
        assert!(d.sheet(s3).unwrap().template.is_none());
    }

    #[test]
    fn a_template_saved_again_says_so_and_reload_takes_it() {
        let mut t = acme();
        let e = file_entry(&t);
        let mut d = e.make("Bracket", "k1", Paper::A2, Orientation::Landscape);
        let s1 = d.sheets[0].id;
        let mut lib = crate::library::Library::builtin();
        lib.templates.push(e.clone());
        assert_eq!(d.sheet_status(s1, &lib).status, TemplateStatus::Current);
        assert_eq!(d.sheet_status(s1, &lib).line, None);
        // saved again without its A2 sheets
        t.drawing.sheets.retain(|s| s.paper != Paper::A2);
        t.description = "changed".into();
        let e2 = file_entry(&t);
        lib.templates = vec![e2.clone()];
        let st = d.sheet_status(s1, &lib);
        assert_eq!(st.status, TemplateStatus::Newer);
        assert_eq!(st.line.as_deref(), Some("Newer version available"));
        assert!(d.reload_template("file:Acme", &e2));
        // the A2 sheet keeps what it drew, said so
        let st = d.sheet_status(s1, &lib);
        assert_eq!(st.status, TemplateStatus::NoSheet);
        assert_eq!(st.line.as_deref(), Some("No A2 landscape sheet in Acme"));
        assert!(d.sheet_def(s1).is_some());
        // the file gone
        lib.templates.clear();
        let mut d2 = e.make("B", "k", Paper::A3, Orientation::Landscape);
        let s = d2.sheets[0].id;
        assert_eq!(
            d2.sheet_status(s, &lib).line.as_deref(),
            Some("Template not found")
        );
        d2.prune_templates();
        assert!(d2.templates.contains_key("file:Acme"));
    }

    #[test]
    fn typed_values_stay_by_name_through_a_change_of_template() {
        let e = file_entry(&acme());
        let mut d = Drawing::new("D", "k", Standard::Iso);
        let s = d.add_sheet(Paper::A3, Orientation::Landscape, Some("iso".into()));
        d.sheets[0]
            .fields
            .insert("drawn_by".into(), "J. Park".into());
        d.sheets[0].fields.insert("checked_by".into(), "K".into());
        assert!(d.use_template(s, &e));
        assert_eq!(d.sheets[0].fields["checked_by"], "K", "kept aside");
        assert_eq!(d.template_title(s), "Acme");
        // back to the app's own
        assert!(d.use_template(s, &TemplateEntry::builtin(Standard::Iso)));
        assert!(d.templates.is_empty(), "the copy no sheet uses goes");
        assert_eq!(d.template_title(s), "ISO");
    }

    #[test]
    fn a_new_sheet_starts_from_another_keeping_to_its_corners() {
        let mut t = acme();
        let a3 = t
            .sheet_for(&Fit::new(
                Paper::A3,
                Orientation::Landscape,
                SheetRole::First,
            ))
            .unwrap();
        note(&mut t.drawing, a3, [380.0, 280.0], "NEAR THE BOTTOM RIGHT");
        let a1 = t.add_sheet(
            Fit::new(Paper::A1, Orientation::Landscape, SheetRole::First),
            &SheetFrom::Sheet(a3),
        );
        let moved: Vec<P2> = t
            .drawing
            .annotations
            .iter()
            .filter(|a| a.placement == Placement::Sheet(a1))
            .filter_map(|a| match &a.kind {
                AnnKind::Note(n) => Some(n.at),
                _ => None,
            })
            .collect();
        assert_eq!(moved.len(), 2);
        assert!(
            moved.contains(&[28.0, 270.0 + (594.0 - 297.0)]),
            "{moved:?}"
        );
        assert!(moved.contains(&[380.0 + (841.0 - 420.0), 280.0 + (594.0 - 297.0)]));
        // asked for a paper it has, it is that sheet
        assert_eq!(
            t.add_sheet(
                Fit::new(Paper::A1, Orientation::Landscape, SheetRole::First),
                &SheetFrom::Border
            ),
            a1
        );
        // a field placed where it is keeps to its corner too
        let mut b = DrawingTemplate::start(
            "B",
            Start::Border,
            &[(Paper::A3, Orientation::Landscape)],
            false,
        );
        let s3 = b.drawing.sheets[0].id;
        let def = b.drawing.sheet_mut(s3).unwrap().own.as_mut().unwrap();
        place_mark(
            def,
            [420.0, 297.0],
            MarkKind::Field(crate::format::FieldDef {
                name: "title".into(),
                label: "TITLE".into(),
                default: String::new(),
                min: [300.0, 270.0],
                max: [400.0, 280.0],
                height: 2.5,
                label_height: 1.8,
                align: crate::format::HAlign::Left,
                show_label: true,
            }),
        )
        .unwrap();
        let s1 = b.add_sheet(
            Fit::new(Paper::A1, Orientation::Landscape, SheetRole::First),
            &SheetFrom::Sheet(s3),
        );
        let f = b.drawing.sheet_format(s1).unwrap();
        let cell = f.fields.iter().find(|x| x.name == "title").unwrap().cell;
        assert_eq!(cell.min, [300.0 + 421.0, 270.0 + 297.0], "{cell:?}");
    }

    /// A sheet sketch of lines alone, no relation among them (sheet mm, y
    /// down, as given; the sketch has y up).
    fn lines(segs: &[(P2, P2)]) -> crate::sketches::DrawingSketch {
        use cad_protocol::sketch::{GeoId, Geometry, GeometryItem};
        let mut sk = crate::sketches::DrawingSketch::default();
        for (i, (a, b)) in segs.iter().enumerate() {
            sk.state.geometry.push(GeometryItem {
                id: GeoId(i as i32),
                geometry: Geometry::Line {
                    start: [a[0], -a[1]],
                    end: [b[0], -b[1]],
                },
                construction: false,
            });
        }
        sk
    }

    #[test]
    fn a_title_block_of_lines_alone_moves_whole_with_what_is_in_it() {
        // a block across the middle of an A3 (x 180 to 410), its first
        // cell left of the middle: its divider, the field and the note in
        // that cell would each have kept to the left on their own
        let mut t = DrawingTemplate::start(
            "B",
            Start::Border,
            &[(Paper::A3, Orientation::Landscape)],
            false,
        );
        let s3 = t.drawing.sheets[0].id;
        t.drawing.sheet_mut(s3).unwrap().sketch = Some(lines(&[
            ([180.0, 260.0], [410.0, 260.0]),
            ([410.0, 260.0], [410.0, 287.0]),
            ([410.0, 287.0], [180.0, 287.0]),
            ([180.0, 287.0], [180.0, 260.0]),
            // the cell's divider, its ends on the frame
            ([206.0, 260.0], [206.0, 287.0]),
        ]));
        let def = t.drawing.sheet_mut(s3).unwrap().own.as_mut().unwrap();
        place_mark(
            def,
            [420.0, 297.0],
            MarkKind::Field(crate::format::FieldDef {
                name: "rev".into(),
                label: "REV".into(),
                default: String::new(),
                min: [182.0, 262.0],
                max: [204.0, 285.0],
                height: 2.5,
                label_height: 1.8,
                align: crate::format::HAlign::Left,
                show_label: true,
            }),
        )
        .unwrap();
        note(&mut t.drawing, s3, [183.0, 270.0], "REV");
        let a1 = t.add_sheet(
            Fit::new(Paper::A1, Orientation::Landscape, SheetRole::First),
            &SheetFrom::Sheet(s3),
        );
        let (dw, dh) = (841.0 - 420.0, 594.0 - 297.0);
        let f = t.drawing.sheet_format(a1).unwrap();
        let cell = f.fields.iter().find(|x| x.name == "rev").unwrap().cell;
        assert_eq!(
            cell.min,
            [182.0 + dw, 262.0 + dh],
            "the field went with its block"
        );
        let at = t
            .drawing
            .annotations
            .iter()
            .find(|a| a.placement == Placement::Sheet(a1))
            .and_then(|a| match &a.kind {
                AnnKind::Note(n) => Some(n.at),
                _ => None,
            })
            .unwrap();
        assert_eq!(at, [183.0 + dw, 270.0 + dh], "the note too");
        let divider = &t
            .drawing
            .sheet(a1)
            .unwrap()
            .sketch
            .as_ref()
            .unwrap()
            .state
            .geometry[4];
        assert_eq!(
            divider.geometry,
            cad_protocol::sketch::Geometry::Line {
                start: [206.0 + dw, -(260.0 + dh)],
                end: [206.0 + dw, -(287.0 + dh)],
            },
            "and the divider, its block's"
        );
    }

    #[test]
    fn a_template_sheet_given_another_paper_takes_what_is_on_it_along() {
        let mut t = DrawingTemplate::start(
            "B",
            Start::Border,
            &[(Paper::A3, Orientation::Landscape)],
            false,
        );
        let s = t.drawing.sheets[0].id;
        note(&mut t.drawing, s, [400.0, 290.0], "BOTTOM RIGHT");
        let old = t.drawing.sheet(s).unwrap().size();
        t.drawing.sheet_mut(s).unwrap().paper = Paper::A2;
        keep_sheet_to_corners(&mut t.drawing, s, old);
        let at = match &t.drawing.annotations[0].kind {
            AnnKind::Note(n) => n.at,
            _ => unreachable!(),
        };
        assert_eq!(at, [400.0 + 174.0, 290.0 + 123.0]);
    }

    #[test]
    fn new_sheet_offers_the_first_paper_and_place_the_template_lacks() {
        let t = acme();
        let a3 = t
            .sheet_for(&Fit::new(
                Paper::A3,
                Orientation::Landscape,
                SheetRole::First,
            ))
            .unwrap();
        // it has A3 and A2 landscape, first and following
        let f = t.drawing.free_fit(Some(a3));
        assert_eq!(
            (f.paper, f.orientation, f.role),
            (Paper::A3, Orientation::Portrait, SheetRole::First)
        );
        let f = t.drawing.free_fit(None);
        assert_eq!(
            (f.paper, f.orientation),
            (Paper::A4, Orientation::Landscape)
        );
        // the app's own as a start: its title block, or the following one
        let mut t = t;
        let s = t.add_sheet(
            Fit::new(Paper::A4, Orientation::Portrait, SheetRole::Following),
            &SheetFrom::Builtin("iso".into()),
        );
        let fields: Vec<String> = t
            .drawing
            .sheet_format(s)
            .unwrap()
            .fields
            .iter()
            .map(|f| f.name.clone())
            .collect();
        assert!(fields.contains(&"sheet".to_owned()), "{fields:?}");
        assert_eq!(fit_name(&f), "A4 landscape · First");
    }

    #[test]
    fn the_organisations_copy_is_not_checked_while_signed_out() {
        let e = TemplateEntry::from_pdm("7f1c", 3, "Acme", &acme().text()).unwrap();
        let d = e.make("D", "k", Paper::A3, Orientation::Landscape);
        let s = d.sheets[0].id;
        let mut lib = Library::builtin();
        let st = d.sheet_status(s, &lib);
        assert_eq!(st.status, TemplateStatus::Unchecked);
        assert_eq!(
            st.line.as_deref(),
            Some(concat!("Not checked, because ", pdm!(), " is signed out"))
        );
        // signed in, and gone from the list: missing
        lib.set_pdm(Vec::new());
        assert_eq!(d.sheet_status(s, &lib).status, TemplateStatus::Missing);
        lib.set_pdm(vec![e.clone()]);
        assert_eq!(d.sheet_status(s, &lib).status, TemplateStatus::Current);
        lib.clear_pdm();
        assert_eq!(d.sheet_status(s, &lib).status, TemplateStatus::Unchecked);
        // the drawing's copy, to pick again
        let own = TemplateEntry::from_copy("pdm:7f1c", &d.templates["pdm:7f1c"], &d);
        assert!(own.fits(&Fit::new(
            Paper::A3,
            Orientation::Landscape,
            SheetRole::First
        )));
        assert!(!own.is_builtin());
    }

    #[test]
    fn a_drawing_made_a_template_keeps_what_names_no_model() {
        let mut d = Drawing::new("Plate", "k", Standard::Iso);
        d.settings.units = LengthUnit::In;
        d.settings.projection = Projection::Third;
        d.settings.precision = 3;
        let s1 = d.add_sheet(Paper::A3, Orientation::Landscape, Some("iso".into()));
        let s2 = d.add_sheet(Paper::A3, Orientation::Landscape, Some("iso".into()));
        let s3 = d.add_sheet(Paper::A3, Orientation::Landscape, Some("iso".into()));
        d.sheets[0].fields.insert("drawn_by".into(), "JS".into());
        note(&mut d, s1, [30.0, 250.0], "UNLESS OTHERWISE SPECIFIED");
        let _ = d.add_model("Plate", cad_core::ids::ObjectName("Body".into()));
        let (t, left) = DrawingTemplate::from_drawing(&d, " Acme plate ", &[], false);
        assert_eq!(t.title, "Acme plate");
        assert_eq!(left.models, 1);
        assert_eq!(left.sheets, 1, "Sheet3 is A3 following too: Sheet2 took it");
        assert_eq!(
            left.said(),
            "1 model and 1 sheet whose size is already used"
        );
        assert_eq!(t.drawing.sheets.len(), 2);
        assert!(t.drawing.sheets.iter().all(|s| s.fields.is_empty()));
        assert_eq!(t.drawing.annotations.len(), 1);
        let _ = (s2, s3);
        let made = file_entry(&t).make("Next", "k2", Paper::A3, Orientation::Landscape);
        assert_eq!(made.settings.units, LengthUnit::In);
        assert_eq!(made.settings.projection, Projection::Third);
        assert!(
            made.annotations.is_empty(),
            "its note is the template's, drawn in the title block"
        );
        // kept, on request
        let (k, _) = DrawingTemplate::from_drawing(&d, "K", &[], true);
        assert_eq!(k.drawing.sheets[0].fields["drawn_by"], "JS");
    }

    #[test]
    fn what_was_left_out_is_said_plainly() {
        let l = LeftOut {
            models: 1,
            views: 3,
            annotations: 12,
            ..LeftOut::default()
        };
        assert_eq!(l.said(), "1 model, 3 views and 12 annotations");
        assert!(LeftOut::default().is_empty());
        assert_eq!(LeftOut::default().said(), "");
    }
}
