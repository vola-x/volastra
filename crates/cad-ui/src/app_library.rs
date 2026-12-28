//! The Library: property templates, sheet templates, bend tables and sketch
//! entity templates, the organisation's and the user's own, listed on one
//! screen. In the PDM tab it is the sidebar's Library section
//! (`Page::Library`); with the PDM off it is a Library tab of its own, the
//! user's alone. GPUI-free: what each page lists, the row picked and the
//! commands; the views are `library_views.rs`.
//!
//! Nothing is edited here. A property template opens in the Property
//! Templates dialog (its Save the one way a change is kept), a sheet
//! template as a drawing, and a bend table is changed in a part's Bend Data
//! and kept or shared from there. A member sees the organisation's read
//! only: Duplicate, Save a Copy to Your Library and Save to My Tables make one of
//! their own.

use crate::app_state::AppState;
use crate::app_state::property_templates::{Draft, from_shared, template_key};
use cad_core::materials::{Library, LookKind, Shelf};
use cad_drawing::library::Source;
use cad_words::ui::app_library as words;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

/// A page of the Library.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LibraryKind {
    #[default]
    Property,
    Sheet,
    Bend,
    /// Sketch entity templates: the organisation's in
    /// Imbrex, each with its versions, over the files in the templates
    /// folder.
    Entity,
    /// Materials and finishes.
    Material,
}

impl LibraryKind {
    pub const ALL: [LibraryKind; 5] = [
        LibraryKind::Material,
        LibraryKind::Property,
        LibraryKind::Sheet,
        LibraryKind::Bend,
        LibraryKind::Entity,
    ];

    /// As a command names it.
    pub fn word(self) -> &'static str {
        match self {
            LibraryKind::Property => "property",
            LibraryKind::Sheet => "sheet",
            LibraryKind::Bend => "bend",
            LibraryKind::Entity => "entity",
            LibraryKind::Material => "material",
        }
    }

    pub fn parse(word: &str) -> Option<LibraryKind> {
        LibraryKind::ALL.into_iter().find(|k| k.word() == word)
    }

    /// The sidebar's row and the page's heading.
    pub fn title(self) -> &'static str {
        match self {
            LibraryKind::Property => words::PROPERTY_TEMPLATES.text(),
            LibraryKind::Sheet => words::SHEET_TEMPLATES.text(),
            LibraryKind::Bend => words::BEND_TABLES.text(),
            LibraryKind::Entity => words::SKETCH_ENTITY_TEMPLATES.text(),
            LibraryKind::Material => words::MATERIALS_AND_FINISHES.text(),
        }
    }
}

/// Whose a row is: the organisation's (in the PDM), the user's own (on
/// this computer), or the app's own sheet templates (in the app).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Organisation,
    Yours,
    Cad,
}

/// The materials page's search field.
pub const LOOK_SEARCH: &str = "library.find";

/// One row of a page.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryRow {
    /// What the commands name it by: a property template's key
    /// (`template_key`), a sheet template's library key, a bend table's
    /// `shared:<id>` or `mine:<id>`.
    pub key: String,
    pub owner: Owner,
    pub name: String,
    /// What it holds, in a few words.
    pub summary: String,
    /// The organisation's: its revision, who saved it and when (ms).
    pub revision: Option<u32>,
    pub by: Option<String>,
    pub at: Option<i64>,
}

/// The Library's own state, the PDM on or off.
#[derive(Clone, Debug, Default)]
pub struct LibraryView {
    /// The row picked on each page, by key; the first listed when none is.
    pub picked: HashMap<LibraryKind, String>,
    /// The picked sheet template's sheet drawn (its tab).
    pub sheet: usize,
    /// The Library tab is open (the PDM off), and the page
    /// it shows.
    pub tab_open: bool,
    pub kind: LibraryKind,
    /// New Template… asking an admin whose the template is, the
    /// organisation's or theirs (each time).
    pub asking: bool,
    /// The shape a material is shown on.
    pub sample: cad_render::samples::Sample,
    /// The row picked was asked for from elsewhere (a part's Open in Library):
    /// its list scrolls to it as it is next drawn, once.
    pub reveal: Rc<Cell<bool>>,
    /// The material or finish being changed on its page (`look_edit`).
    pub edit: Option<Box<crate::look_edit::LookEdit>>,
}

/// A number as a table says it: no trailing zeros.
fn figure(x: f64) -> String {
    let s = format!("{x:.3}");
    cad_words::Shown::new(s.trim_end_matches('0').trim_end_matches('.')).to_string()
}

/// A bend table in a few words: which thicknesses and radii its rows cover.
pub fn table_said(
    table: &cad_core::sheet_metal::BendTable,
    units: cad_core::units::Units,
) -> String {
    let rows = table.rows();
    if rows.len() == 1 {
        return words::ONE_K_AT_ANY_RADIUS.text().into();
    }
    let mut thick: Vec<f64> = rows.iter().map(|r| r.thickness).collect();
    thick.dedup();
    let thickness = match thick.as_slice() {
        [t] if *t == 0.0 => words::ANY_THICKNESS.text().to_owned(),
        [t] => units
            .show(*t, cad_core::units::Quantity::Length)
            .to_string(),
        many => words::count_thicknesses(&many.len()).to_string(),
    };
    let lo = rows
        .iter()
        .map(|r| r.r_over_t)
        .fold(f64::INFINITY, f64::min);
    let hi = rows
        .iter()
        .map(|r| r.r_over_t)
        .fold(f64::NEG_INFINITY, f64::max);
    words::thickness_r_t_lo_to_hi(&figure(hi), &figure(lo), &thickness).to_string()
}

/// A property template in a few words: its own properties and how many of
/// all are required.
pub fn template_said(t: &cad_core::properties::Template) -> String {
    let d = Draft::of(t);
    let required = d.properties.iter().filter(|p| p.required).count()
        + d.core.iter().filter(|c| c.required).count();
    let n = d.properties.len();
    let mut s = words::n_properties(&n).to_string();
    if required > 0 {
        s.push_str(&words::required_required(&required).to_string());
    }
    s
}

/// Sorted by name, as a person reads a list.
fn by_name(rows: &mut [LibraryRow]) {
    rows.sort_by_key(|r| r.name.to_lowercase());
}

/// A material in a few words: what it weighs, or that a print's weight is its
/// shape's.
pub fn look_said(lib: &Library, kind: LookKind, id: &str, units: cad_core::units::Units) -> String {
    let Some(m) = lib.material(id).filter(|_| kind == LookKind::Material) else {
        return words::FINISH.text().to_owned();
    };
    let show = |d: f64| units.show(d, cad_core::units::Quantity::Density);
    match m.bulk() {
        Some(d) => show(d).to_string(),
        None => words::printed_in_3d_solid(show(m.density)).to_string(),
    }
}

/// A material's or finish's key on its page, `material:<id>`.
pub fn look_of_key(key: &str) -> Option<(LookKind, &str)> {
    let (kind, id) = key.split_once(':')?;
    Some((LookKind::parse(kind)?, id))
}

impl AppState {
    /// Whether the Library lists the organisation's: the PDM on (its lists
    /// as last read while it is away).
    pub fn library_shows_org(&self) -> bool {
        self.pdm.on()
    }

    /// A page's rows: the organisation's, then the user's, then the app's
    /// own (sheet templates), each group by name.
    pub fn library_rows(&self, kind: LibraryKind) -> Vec<LibraryRow> {
        // the Library is no document's: it reads in Settings' units
        let units = self.default_units();
        let org = self.library_shows_org();
        let mut shared = vec![];
        let mut mine = vec![];
        let mut cad = vec![];
        match kind {
            LibraryKind::Property => {
                if org {
                    for t in &self.pdm.property_templates {
                        let tpl = from_shared(t);
                        shared.push(LibraryRow {
                            key: t.id.0.to_string(),
                            owner: Owner::Organisation,
                            name: tpl.name.clone(),
                            summary: template_said(&tpl),
                            revision: Some(t.revision),
                            by: t.by.as_ref().map(|u| u.name.clone()),
                            at: Some(t.at),
                        });
                    }
                }
                for t in &self.library.property_templates {
                    let Some(key) = template_key(t) else { continue };
                    mine.push(LibraryRow {
                        key: key.to_owned(),
                        owner: Owner::Yours,
                        name: t.name.clone(),
                        summary: template_said(t),
                        revision: None,
                        by: None,
                        at: None,
                    });
                }
            }
            LibraryKind::Sheet => {
                for e in &self.templates.library.templates {
                    // its papers; a built-in one takes every paper, which
                    // goes without saying
                    let summary = if e.is_builtin() {
                        String::new()
                    } else {
                        e.papers_said()
                    };
                    let row = |owner| LibraryRow {
                        key: e.key.clone(),
                        owner,
                        name: e.title.clone(),
                        summary: summary.clone(),
                        revision: None,
                        by: None,
                        at: None,
                    };
                    match &e.source {
                        Source::Pdm { id, revision, .. } if org => {
                            let p = self
                                .templates
                                .pdm
                                .iter()
                                .find(|p| p.id.0.to_string() == *id);
                            shared.push(LibraryRow {
                                revision: Some(*revision),
                                by: p.and_then(|p| p.by.as_ref()).map(|u| u.name.clone()),
                                at: p.map(|p| p.at),
                                ..row(Owner::Organisation)
                            });
                        }
                        Source::Pdm { .. } => {}
                        Source::File { .. } => mine.push(row(Owner::Yours)),
                        Source::Builtin { .. } => cad.push(row(Owner::Cad)),
                    }
                }
            }
            LibraryKind::Bend => {
                if org {
                    for t in &self.pdm.bend_tables {
                        let summary = crate::sheet_tables::table_of_shared(t)
                            .map(|table| table_said(&table, units))
                            .unwrap_or_else(|e| e.to_string());
                        shared.push(LibraryRow {
                            key: format!("shared:{}", t.id.0),
                            owner: Owner::Organisation,
                            name: t.body.name.clone(),
                            summary,
                            revision: Some(t.revision),
                            by: t.by.as_ref().map(|u| u.name.clone()),
                            at: Some(t.at),
                        });
                    }
                }
                for t in &self.library.bend_tables {
                    mine.push(LibraryRow {
                        key: format!("mine:{}", t.id),
                        owner: Owner::Yours,
                        name: t.name.clone(),
                        summary: table_said(&t.table, units),
                        revision: None,
                        by: None,
                        at: None,
                    });
                }
            }
            // the app's own too, but where another stands in for one: what a
            // version is made of, or a copy
            LibraryKind::Material => {
                for k in LookKind::ALL {
                    let stood_in = self.library.stood_in(k);
                    let from = cad.len();
                    for id in self.library.ids(k) {
                        let Some(shelf) = self.library.shelf_of(k, &id) else {
                            if !stood_in.contains(&id) {
                                cad.push(LibraryRow {
                                    key: format!("{}:{id}", k.arg()),
                                    owner: Owner::Cad,
                                    name: self.library.name_of(k, &id).unwrap_or_default().into(),
                                    summary: look_said(&self.library, k, &id, units),
                                    revision: None,
                                    by: None,
                                    at: None,
                                });
                            }
                            continue;
                        };
                        let said = self
                            .pdm
                            .materials
                            .iter()
                            .find(|m| m.id.0.to_string() == id)
                            .filter(|_| shelf == Shelf::Organisation);
                        let row = LibraryRow {
                            key: format!("{}:{id}", k.arg()),
                            owner: match shelf {
                                Shelf::Mine => Owner::Yours,
                                Shelf::Organisation => Owner::Organisation,
                            },
                            name: self.library.name_of(k, &id).unwrap_or_default().to_owned(),
                            summary: match self.library_view.edit.as_deref() {
                                Some(e) if e.id == id && e.changed(&self.library) => {
                                    cad_words::ui::look_edit::CHANGES_NOT_SAVED.text().into()
                                }
                                _ => look_said(&self.library, k, &id, units),
                            },
                            revision: self.library.revision_of(k, &id),
                            by: said.and_then(|m| m.by.as_ref()).map(|u| u.name.clone()),
                            at: said.map(|m| m.at),
                        };
                        match shelf {
                            Shelf::Mine => mine.push(row),
                            Shelf::Organisation => shared.push(row),
                        }
                    }
                    // its materials, then its finishes
                    by_name(&mut cad[from..]);
                }
                // one not saved yet
                if let Some(e) = self.library_view.edit.as_ref().filter(|e| e.new) {
                    let (to, owner) = match e.to {
                        Shelf::Mine => (&mut mine, Owner::Yours),
                        Shelf::Organisation => (&mut shared, Owner::Organisation),
                    };
                    to.push(LibraryRow {
                        key: e.key(),
                        owner,
                        name: e.name().to_owned(),
                        summary: cad_words::ui::look_edit::NOT_SAVED.text().into(),
                        revision: None,
                        by: None,
                        at: None,
                    });
                }
            }
            // the organisation's at their latest version, then the files in
            // the templates folder as last read (`list_templates`)
            LibraryKind::Entity => {
                if org {
                    for t in &self.pdm.entity_templates {
                        shared.push(LibraryRow {
                            key: format!("shared:{}", t.id.0),
                            owner: Owner::Organisation,
                            name: t.body.name.clone(),
                            // its version is the column beside it
                            summary: t.body.description.clone(),
                            revision: Some(t.revision),
                            by: t.by.as_ref().map(|u| u.name.clone()),
                            at: Some(t.at),
                        });
                    }
                }
                for path in &self.insert_files {
                    let file = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    mine.push(LibraryRow {
                        key: format!("file:{}", path.display()),
                        owner: Owner::Yours,
                        name: path
                            .file_stem()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        summary: words::file_on_this_computer(&file).to_string(),
                        revision: None,
                        by: None,
                        at: None,
                    });
                }
            }
        }
        by_name(&mut shared);
        by_name(&mut mine);
        shared.extend(mine);
        shared.extend(cad);
        shared
    }

    /// What is searched for on a page; nothing on one with no search.
    pub fn library_search(&self, kind: LibraryKind) -> &str {
        match kind {
            LibraryKind::Material => self.pdm.view.text(LOOK_SEARCH).trim(),
            _ => "",
        }
    }

    /// A page's rows as it lists them: those with every word searched for in
    /// their name or a category's, and one being changed.
    pub fn library_listed(&self, kind: LibraryKind) -> Vec<LibraryRow> {
        let mut rows = self.library_rows(kind);
        let said = self.library_search(kind).to_lowercase();
        if said.is_empty() {
            return rows;
        }
        let editing = self.library_view.edit.as_ref().map(|e| e.key());
        rows.retain(|r| {
            let Some((kind, id)) = look_of_key(&r.key) else {
                return false;
            };
            let of = self.library.categories_of(kind, id);
            let all = (of.into_iter().flatten()).fold(r.name.to_lowercase(), |all, c| {
                all + "\n" + &self.library.category_path_shown(c).to_lowercase()
            });
            said.split_whitespace().all(|word| all.contains(word))
                || editing.as_deref() == Some(&r.key)
        });
        rows
    }

    /// The search field left: Enter picks the nearest it found.
    pub(crate) fn library_searched(&mut self, enter: bool) {
        let query = self.library_search(LibraryKind::Material).to_owned();
        if !enter || query.is_empty() {
            return;
        }
        let found = self.library_listed(LibraryKind::Material);
        let near = |r: &&LibraryRow| crate::look_tree::nearness(&r.name, &query);
        if let Some(nearest) = found.iter().min_by_key(near) {
            let args = json!({ "kind": LibraryKind::Material.word(), "key": nearest.key });
            self.run("library.pick", args);
        }
    }

    /// The row picked on a page: the one asked for while it is listed, else
    /// the first.
    pub fn library_picked(&self, kind: LibraryKind) -> Option<LibraryRow> {
        let rows = self.library_rows(kind);
        let want = self.library_view.picked.get(&kind);
        rows.iter()
            .find(|r| Some(&r.key) == want)
            .or(rows.first())
            .cloned()
    }

    /// Whether a row may only be looked at here: the organisation's for one
    /// not an admin, and the app's own.
    pub fn library_read_only(&self, row: &LibraryRow) -> bool {
        match row.owner {
            Owner::Organisation => !self.pdm.org_admin(),
            Owner::Yours => false,
            Owner::Cad => true,
        }
    }

    /// The Library's commands, each `{"kind", "key"}`, the key the row
    /// picked on that page when none is given; `None` for anything else.
    pub(crate) fn library_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        if !id.starts_with("library.") {
            return None;
        }
        let page = args
            .get("kind")
            .and_then(Value::as_str)
            .and_then(LibraryKind::parse);
        let kind = || page.ok_or_else(|| cad_words::Text::from(words::WHICH_PAGE_OF_THE_LIBRARY));
        // the row named, else the one picked on its page
        let named = args
            .get("key")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| page.and_then(|k| self.library_picked(k)).map(|r| r.key));
        let key = || {
            named
                .clone()
                .ok_or_else(|| cad_words::Text::from(words::WHICH_ONE))
        };
        let r = match id {
            // {"kind"?}: the Library (the start page's, the palette's): the
            // PDM tab at its Library with the PDM on, else a Library
            // tab of its own, the user's alone
            "library.show" => {
                let kind = page.unwrap_or(self.library_view.kind);
                // {"key"?}: with that one picked
                if let Some(key) = args.get("key").and_then(Value::as_str) {
                    self.library_view.picked.insert(kind, key.to_owned());
                    self.library_view.reveal.set(true);
                    // and not hidden by what was searched for before
                    self.pdm.view.texts.remove(LOOK_SEARCH);
                }
                self.library_show(kind);
                Ok(())
            }
            // {"kind", "key"}: a row picked
            "library.pick" => (|| {
                let (kind, key) = (kind()?, key()?);
                // one of the organisation's templates: its versions read
                if kind == LibraryKind::Entity
                    && let Some(id) = key.strip_prefix("shared:")
                    && let Ok(id) = uuid::Uuid::parse_str(id)
                {
                    self.pdm_load_entity_versions(pdm_protocol::EntityTemplateId(id));
                }
                self.library_view.picked.insert(kind, key);
                self.library_view.sheet = 0;
                Ok(())
            })(),
            // {"key"}: a file of the user's shared with the organisation, the
            // next version of its template of that name
            "library.version" | "library.set" | "library.save" | "library.cancel" => {
                self.look_edit_command(id, args, named.clone())
            }
            "library.share" => (|| {
                let key = key()?;
                // or a material or finish of the user's moved there
                if let Some((kind, id)) = look_of_key(&key) {
                    return self.share_look(kind, id);
                }
                let path = key
                    .strip_prefix("file:")
                    .ok_or(cad_words::Text::from(words::ONLY_A_FILE_OF_YOURS_IS))?;
                self.share_entity_template(std::path::Path::new(path))
            })(),
            // {"key"}: a file of the user's shown in Finder
            "library.reveal" => (|| {
                let key = key()?;
                let path = key
                    .strip_prefix("file:")
                    .ok_or(cad_words::Text::from(words::THAT_IS_NOT_A_FILE))?;
                self.files.dialogs.push(crate::files::FileDialog::Reveal {
                    path: std::path::PathBuf::from(path),
                });
                Ok(())
            })(),
            // {"shape": "sphere" | "cube" | "pyramid"}: what the material
            // picked is shown on
            "library.shape" => {
                let shape = args
                    .get("shape")
                    .and_then(Value::as_str)
                    .and_then(cad_render::samples::Sample::parse);
                match shape {
                    Some(x) => {
                        self.library_view.sample = x;
                        Ok(())
                    }
                    None => Err(cad_words::ui::look_preview::WHICH_SHAPE.into()),
                }
            }
            // {"index"}: the picked sheet template's sheet drawn
            "library.sheet" => match args.get("index").and_then(Value::as_u64) {
                Some(i) => {
                    self.library_view.sheet = i as usize;
                    Ok(())
                }
                None => Err(words::WHICH_SHEET.into()),
            },
            // {"kind", "key"}: Edit… (a property template, in its dialog) or
            // Open Template (a sheet template, as a drawing)
            "library.open" => (|| match kind()? {
                LibraryKind::Property => {
                    self.open_templates(Some(&key()?));
                    Ok(())
                }
                LibraryKind::Sheet => self.run_result("template.open", json!({ "key": key()? })),
                LibraryKind::Bend => Err(words::A_BEND_TABLE_IS_CHANGED_IN.into()),
                LibraryKind::Material => self.look_edit_command(id, args, named.clone()),
                // a file of the user's in its tab; one of the organisation's
                // is changed as a copy of the user's, shared again
                LibraryKind::Entity => match key()?.split_once(':') {
                    Some(("file", path)) => {
                        self.run_result("file.open", json!({ "paths": [path] }))
                    }
                    _ => Err(words::SAVE_A_COPY_TO_YOURS_TO.into()),
                },
            })(),
            // {"kind", "key"}: one of the user's own made from it
            "library.duplicate" => (|| match kind()? {
                LibraryKind::Property => {
                    self.open_templates(Some(&key()?));
                    self.run_result("property_template.duplicate", Value::Null)
                }
                LibraryKind::Sheet => {
                    self.run_result("template.copy_to_mine", json!({ "key": key()? }))
                }
                LibraryKind::Bend => self.library_keep_table(&key()?),
                LibraryKind::Material => {
                    let key = key()?;
                    let (kind, id) = look_of_key(&key).ok_or(words::WHICH_ONE)?;
                    self.copy_look_to_mine(kind, id)
                }
                LibraryKind::Entity => {
                    let key = key()?;
                    let id = key.strip_prefix("shared:").ok_or(cad_words::Text::from(
                        words::ONLY_THE_ORGANISATIONS_ARE_SAVED_TO,
                    ))?;
                    self.keep_entity_template(id)?;
                    self.list_templates();
                    Ok(())
                }
            })(),
            // {"kind", "key"}: a property template deleted in its dialog,
            // whose Save is the say-so; a sheet template or bend table of
            // the organisation's after asking, as it goes for everyone; one
            // of the user's tables at once, as the Bend Data panel's × does
            // (each part keeps its copy)
            "library.delete" => (|| match kind()? {
                LibraryKind::Property => {
                    self.open_templates(Some(&key()?));
                    self.run_result("property_template.delete", Value::Null)
                }
                LibraryKind::Sheet => {
                    self.run_result("template.delete_shared", json!({ "key": key()? }))
                }
                LibraryKind::Material => {
                    let key = key()?;
                    let (kind, id) = look_of_key(&key).ok_or(words::WHICH_ONE)?;
                    if self.library.shelf_of(kind, id) != Some(Shelf::Organisation) {
                        return self.forget_look(kind, id);
                    }
                    if !self.pdm.org_admin() {
                        return Err(words::ONLY_AN_ADMIN_DELETES_THE_ORGANISATIONS_3.into());
                    }
                    let name = self
                        .library
                        .name_of(kind, id)
                        .unwrap_or_default()
                        .to_owned();
                    self.pdm.view.dialog = Some(crate::pdm_dialogs::Dialog::Admin(
                        crate::pdm_admin::AdminDialog::DeleteMaterial {
                            id: id.to_owned(),
                            name,
                        },
                    ));
                    Ok(())
                }
                LibraryKind::Bend => {
                    let key = key()?;
                    match key.split_once(':') {
                        Some(("shared", id)) => {
                            if !self.pdm.org_admin() {
                                return Err(words::ONLY_AN_ADMIN_DELETES_THE_ORGANISATIONS.into());
                            }
                            let t = self
                                .pdm
                                .bend_tables
                                .iter()
                                .find(|t| t.id.0.to_string() == id)
                                .ok_or_else(|| words::no_bend_table_key(&key))?;
                            self.pdm.view.dialog = Some(crate::pdm_dialogs::Dialog::Admin(
                                crate::pdm_admin::AdminDialog::DeleteBendTable {
                                    id: id.to_owned(),
                                    name: t.body.name.clone(),
                                },
                            ));
                            Ok(())
                        }
                        Some(("mine", id)) => {
                            self.run_result("evaluate.table_forget", json!({ "mine": id }))
                        }
                        _ => Err(words::no_bend_table_key(&key)),
                    }
                }
                // the organisation's after asking, as it goes for everyone; a
                // file of the user's is the folder's (Show in Finder)
                LibraryKind::Entity => {
                    let key = key()?;
                    let id = key
                        .strip_prefix("shared:")
                        .ok_or(cad_words::Text::from(words::A_FILE_OF_YOURS_IS_DELETED))?;
                    if !self.pdm.org_admin() {
                        return Err(words::ONLY_AN_ADMIN_DELETES_THE_ORGANISATIONS_2.into());
                    }
                    let t = self
                        .pdm
                        .entity_templates
                        .iter()
                        .find(|t| t.id.0.to_string() == id)
                        .ok_or_else(|| words::no_sketch_entity_template_key(&key))?;
                    self.pdm.view.dialog = Some(crate::pdm_dialogs::Dialog::Admin(
                        crate::pdm_admin::AdminDialog::DeleteEntityTemplate {
                            id: id.to_owned(),
                            name: t.body.name.clone(),
                        },
                    ));
                    Ok(())
                }
            })(),
            // {"kind", "shared"?}: New Template… or New Sheet Template…;
            // an admin's New Template… with the PDM on asks whose it is
            // each time, `"cancel": true` dropping
            // the question
            "library.new" => (|| {
                match kind()? {
                    LibraryKind::Property => {
                        if args.get("cancel").and_then(Value::as_bool) == Some(true) {
                            self.library_view.asking = false;
                            return Ok(());
                        }
                        let shared = match args.get("shared").and_then(Value::as_bool) {
                            Some(shared) => shared,
                            None if self.pdm.org_admin() && self.library_shows_org() => {
                                self.library_view.asking = true;
                                return Ok(());
                            }
                            None => false,
                        };
                        self.library_view.asking = false;
                        self.open_templates(None);
                        self.run_result("property_template.new", json!({ "shared": shared }))
                    }
                    // `"shared": true` (an empty organisation's button) opens it
                    // with Where set to the organisation
                    LibraryKind::Sheet => {
                        self.run_result("template.new", Value::Null)?;
                        if args.get("shared").and_then(Value::as_bool) == Some(true) {
                            self.run_result("template.new_dialog", json!({ "org": true }))?;
                        }
                        Ok(())
                    }
                    LibraryKind::Bend => Err(words::A_BEND_TABLE_IS_MADE_IN.into()),
                    LibraryKind::Material => self.look_edit_command(id, args, named.clone()),
                    // a template's tab, empty: yours, shared
                    // from the Library once saved
                    LibraryKind::Entity => self.new_entity_template(),
                }
            })(),
            _ => return None,
        };
        Some(r)
    }

    /// Shows the Library at `kind`: in the PDM tab while the PDM is on,
    /// else in a Library tab of its own.
    pub(crate) fn library_show(&mut self, kind: LibraryKind) {
        self.library_view.kind = kind;
        // the templates folder as it is now, the shown one's versions
        if kind == LibraryKind::Entity {
            self.list_templates();
            self.entity_versions_shown();
        }
        if self.pdm.on() {
            self.pdm_show_tab(Some(crate::pdm_view::Page::Library { kind }));
            return;
        }
        self.commit_typing();
        self.library_view.tab_open = true;
        self.start_page = true;
        self.page_tab = crate::app_state::PageTab::Library;
    }

    /// New Template…'s question takes every key while it is open: Esc drops
    /// it, the rest wait for a click.
    pub(crate) fn library_question_key(&mut self, key: &str) -> Option<bool> {
        if !self.library_view.asking {
            return None;
        }
        if key == "escape" {
            self.library_view.asking = false;
        }
        Some(true)
    }

    /// One of the organisation's bend tables into My Tables, under a name
    /// none there has. No part changes.
    fn library_keep_table(&mut self, key: &str) -> Result<(), cad_words::Text> {
        let id = key.strip_prefix("shared:").ok_or(cad_words::Text::from(
            words::ONLY_THE_ORGANISATIONS_ARE_SAVED_TO_2,
        ))?;
        let t = self
            .pdm
            .bend_tables
            .iter()
            .find(|t| t.id.0.to_string() == id)
            .ok_or_else(|| words::no_bend_table_key(&key))?;
        let table = crate::sheet_tables::table_of_shared(t).map_err(|e| e.text())?;
        let base = t.body.name.trim().to_owned();
        let taken = |n: &str| {
            self.library
                .bend_tables
                .iter()
                .any(|k| k.name.eq_ignore_ascii_case(n))
        };
        let name = if taken(&base) {
            (1..)
                .map(|k| {
                    if k == 1 {
                        words::base_copy(&base).to_string()
                    } else {
                        words::base_copy_k(&base, &k).to_string()
                    }
                })
                .find(|n| !taken(n))
                .expect("a name is free")
        } else {
            base
        };
        let mut lib = (*self.library).clone();
        lib.keep_bend_table(None, &name, table)?;
        self.set_library(lib);
        self.say_status(words::name_is_in_my_tables(&name), false);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::sheet_metal::{BendRow, BendTable};

    #[test]
    fn a_table_is_said_by_what_its_rows_cover() {
        let row = |thickness, r_over_t, k| BendRow {
            thickness,
            r_over_t,
            k,
        };
        let one = BendTable::new(vec![row(0.0, 1.0, 0.447)]).unwrap();
        assert_eq!(
            table_said(&one, cad_core::units::Units::MM),
            "the same K-factor at any radius"
        );
        let any = BendTable::new(vec![row(0.0, 0.65, 0.278), row(0.0, 5.0, 0.5)]).unwrap();
        assert_eq!(
            table_said(&any, cad_core::units::Units::MM),
            "any thickness · r/t 0.65 to 5"
        );
        let two = BendTable::new(vec![
            row(1.0, 1.0, 0.3),
            row(1.0, 3.0, 0.4),
            row(2.0, 1.0, 0.32),
        ])
        .unwrap();
        assert_eq!(
            table_said(&two, cad_core::units::Units::MM),
            "2 thicknesses · r/t 1 to 3"
        );
    }

    fn run(s: &mut AppState, id: &str, args: Value) -> Result<(), cad_words::Text> {
        let spec = s.commands.get(id).unwrap().id;
        let r = cad_commands::CommandHandler::execute(s, spec, args);
        s.tick(std::time::Instant::now());
        r
    }

    /// With no part open and the PDM off, the Library lists the user's own
    /// templates alone; its Edit… and Duplicate open the Property Templates
    /// dialog at the one picked, the copy waiting for Save.
    #[test]
    fn the_library_lists_yours_and_opens_the_dialog_at_one() {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        assert!(!s.library_shows_org());
        assert!(s.library_rows(LibraryKind::Property).is_empty());
        // made in the dialog, which needs no part
        run(&mut s, "property.templates", Value::Null).unwrap();
        run(&mut s, "property_template.new", Value::Null).unwrap();
        for c in "Prototype".chars() {
            assert!(s.text_input(&c.to_string(), Some(c), false));
        }
        assert!(s.text_input("enter", None, false));
        run(&mut s, "property_template.add_property", Value::Null).unwrap();
        for c in "Iteration".chars() {
            assert!(s.text_input(&c.to_string(), Some(c), false));
        }
        assert!(s.text_input("enter", None, false));
        run(&mut s, "property_template.save", Value::Null).unwrap();
        assert!(s.property_templates.is_none());
        let rows = s.library_rows(LibraryKind::Property);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].owner, Owner::Yours);
        assert_eq!(rows[0].summary, "1 property");
        assert!(!s.library_read_only(&rows[0]));
        // the picked row is the first; Duplicate opens the dialog on a copy
        assert_eq!(
            s.library_picked(LibraryKind::Property).unwrap().key,
            rows[0].key
        );
        run(&mut s, "library.duplicate", json!({ "kind": "property" })).unwrap();
        let dlg = s.property_templates.as_ref().unwrap();
        assert_eq!(dlg.template().unwrap().name, "Prototype copy");
        run(&mut s, "property_template.cancel", Value::Null).unwrap();
        // Edit… at it by its key
        run(
            &mut s,
            "library.open",
            json!({ "kind": "property", "key": rows[0].key }),
        )
        .unwrap();
        let dlg = s.property_templates.as_ref().unwrap();
        assert_eq!(dlg.template().unwrap().name, "Prototype");
        run(&mut s, "property_template.cancel", Value::Null).unwrap();
        // with the PDM off New Template… never asks whose: it is the user's
        run(&mut s, "library.new", json!({ "kind": "property" })).unwrap();
        assert!(!s.library_view.asking);
        let dlg = s.property_templates.as_ref().unwrap();
        assert!(dlg.template().unwrap().shared().is_none());
        run(&mut s, "property_template.cancel", Value::Null).unwrap();
        // a bend table is never made or opened here
        assert!(run(&mut s, "library.new", json!({ "kind": "bend" })).is_err());
        // the PDM off: Library is a tab of its own, closed as the others
        run(&mut s, "library.show", json!({ "kind": "sheet" })).unwrap();
        assert!(s.library_view.tab_open);
        assert_eq!(s.page_tab, crate::app_state::PageTab::Library);
        assert_eq!(s.library_view.kind, LibraryKind::Sheet);
        run(&mut s, "window.close_start", json!({ "page": "library" })).unwrap();
        assert!(!s.library_view.tab_open);
        assert_ne!(s.page_tab, crate::app_state::PageTab::Library);
    }

    #[test]
    fn the_kinds_read_back() {
        for k in LibraryKind::ALL {
            assert_eq!(LibraryKind::parse(k.word()), Some(k));
        }
        assert_eq!(LibraryKind::parse("bracket"), None);
    }
}
