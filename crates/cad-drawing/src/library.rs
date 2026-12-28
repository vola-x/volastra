//! The sheet templates there are to choose from:
//! the app's own (ISO, ANSI, which fit every paper), the user's in the
//! folder Settings names (subfolders group them: `Acme/Machined`), and the
//! organisation's from the PDM when it is on.
//!
//! Reading the folder never fails as a whole: a file that cannot be read is
//! listed among the problems with why, and the rest are there. It reads
//! files, so the app reads it off the UI thread.

use crate::format::def::FormatDef;
use crate::format::file::{FileError, TEMPLATE_EXTENSION};
use crate::model::Drawing;
use crate::standard::{Orientation, Paper, Standard};
use crate::template::{
    DrawingTemplate, Fit, SheetRole, TemplateCopy, TemplateSheet, read_template, write_template,
};
use cad_words::drawing::library as words;
use std::path::{Path, PathBuf};

pub use crate::template::Source;

/// How deep a folder's subfolders are read.
const DEPTH_MAX: usize = 6;
/// How many files a folder is read for at most.
const FILES_MAX: usize = 2000;
/// A file this large is not read, bytes: a template with logos is tens of
/// kilobytes; more is something else.
const FILE_BYTES_MAX: u64 = 8 * 1024 * 1024;
/// A name's length at most, characters, each part of it.
const NAME_MAX: usize = 120;

/// A sheet template to choose from.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateEntry {
    /// What a sheet uses it by: `iso`, `file:Acme`, `pdm:<id>`.
    pub key: String,
    pub title: String,
    pub description: String,
    pub source: Source,
    pub standard: Standard,
    /// The template; none for the app's own, which are code.
    pub template: Option<DrawingTemplate>,
    /// Its sheets as a drawing takes them (worked out once).
    pub sheets: Vec<TemplateSheet>,
    /// Two the same are the same template ([`DrawingTemplate::fingerprint`]).
    pub fingerprint: String,
    /// The subfolder it is in (`Acme`); none at the top.
    pub folder: Option<String>,
    /// What is wrong with it; it is listed and drawn as far as it can be.
    pub problems: Vec<String>,
}

impl TemplateEntry {
    pub fn new(template: DrawingTemplate, source: Source) -> TemplateEntry {
        let folder = match &source {
            Source::File { name, .. } => name.rsplit_once('/').map(|(f, _)| f.to_owned()),
            _ => None,
        };
        TemplateEntry {
            key: source.key(),
            title: template.title.clone(),
            description: template.description.clone(),
            standard: template.standard(),
            sheets: template.flattened(),
            fingerprint: template.fingerprint(),
            problems: template.problems(),
            template: Some(template),
            source,
            folder,
        }
    }

    /// The app's own for a standard. What it says is what it always
    /// brings, its border and title block: the units and angle a drawing
    /// from it takes are Settings › Drawings', which New Drawing says.
    pub fn builtin(standard: Standard) -> TemplateEntry {
        let id = crate::format::default_for(standard);
        TemplateEntry {
            key: id.into(),
            title: standard.label().into(),
            description: match standard {
                Standard::Iso => words::ISO_BUILTIN_DESCRIPTION.text(),
                Standard::Ansi => words::ANSI_BUILTIN_DESCRIPTION.text(),
            }
            .into(),
            source: Source::Builtin { id: id.into() },
            standard,
            template: None,
            sheets: Vec::new(),
            fingerprint: id.into(),
            folder: None,
            problems: Vec::new(),
        }
    }

    /// The organisation's as the PDM keeps it (`sheet_library.list`): its
    /// id, revision and name, and the file's text, read as a file is.
    pub fn from_pdm(
        id: &str,
        revision: u32,
        name: &str,
        content: &str,
    ) -> Result<TemplateEntry, FileError> {
        Ok(TemplateEntry::new(
            read_template(content)?,
            Source::Pdm {
                id: id.into(),
                revision,
                name: name.into(),
            },
        ))
    }

    /// A drawing's own copy of a template, to pick again (Sheet
    /// Template…'s In this drawing) when the library has it not: its
    /// sheets as the drawing keeps them, the drawing's settings standing in
    /// for the template's, which a copy does not keep.
    pub fn from_copy(key: &str, copy: &TemplateCopy, d: &Drawing) -> TemplateEntry {
        let mut t = DrawingTemplate::new(&copy.title, d.settings.standard);
        t.drawing.settings = d.settings.clone();
        TemplateEntry {
            key: key.into(),
            title: copy.title.clone(),
            description: String::new(),
            source: copy.source.clone(),
            standard: d.settings.standard,
            template: Some(t),
            sheets: copy.sheets.iter().filter(|s| !s.gone).cloned().collect(),
            fingerprint: copy.taken.clone().unwrap_or_default(),
            folder: None,
            problems: Vec::new(),
        }
    }

    pub fn is_builtin(&self) -> bool {
        self.template.is_none()
    }

    /// Whether it has a sheet for a paper, that way up.
    pub fn fits(&self, fit: &Fit) -> bool {
        self.is_builtin() || self.sheets.iter().any(|t| t.fit().same_paper(fit))
    }

    /// The sheet it draws for `fit`, as a definition.
    pub fn sheet_def(&self, fit: &Fit) -> Option<FormatDef> {
        match &self.template {
            None => crate::format::builtin(&self.key),
            Some(_) => self
                .sheets
                .iter()
                .find(|t| t.fit().same(fit))
                .or_else(|| {
                    self.sheets
                        .iter()
                        .find(|t| t.role == SheetRole::First && t.fit().same_paper(fit))
                })
                .map(|t| t.def.clone()),
        }
    }

    /// Whether it has a sheet drawn for `fit`'s place itself (a following
    /// sheet of its own), not the first sheet standing in.
    pub fn has_role(&self, fit: &Fit) -> bool {
        self.is_builtin() || self.sheets.iter().any(|t| t.fit().same(fit))
    }

    /// The papers it has sheets for, each way up once.
    pub fn papers(&self) -> Vec<Fit> {
        let mut out: Vec<Fit> = Vec::new();
        for t in &self.sheets {
            let f = Fit {
                role: SheetRole::First,
                ..t.fit()
            };
            if !out.iter().any(|o| o.same_paper(&f)) {
                out.push(f);
            }
        }
        out
    }

    /// "A4 portrait, A3 and A2 landscape"; "every paper" for the app's own.
    pub fn papers_said(&self) -> String {
        if self.is_builtin() {
            return words::EVERY_PAPER.text().into();
        }
        let mut by_way: Vec<(Orientation, Vec<String>)> = Vec::new();
        for f in self.papers() {
            let name = match f.paper {
                Paper::Custom => {
                    let s = f.size();
                    format!("{:.0} × {:.0}", s[0], s[1])
                }
                p => p.label().to_owned(),
            };
            match by_way.iter_mut().find(|(o, _)| *o == f.orientation) {
                Some((_, v)) => v.push(name),
                None => by_way.push((f.orientation, vec![name])),
            }
        }
        by_way
            .into_iter()
            .map(|(o, names)| {
                // the message's choice
                let way = o.id();
                words::names_way(cad_words::and_list(&names), way).to_string()
            })
            .collect::<Vec<_>>()
            .join(cad_words::app::LIST_SEPARATOR.text())
    }

    /// "first and following sheets", "first sheets": the places it draws.
    pub fn roles_said(&self) -> &'static str {
        if self.is_builtin() || self.sheets.iter().any(|t| t.role == SheetRole::Following) {
            words::FIRST_AND_FOLLOWING_SHEETS.text()
        } else {
            words::FIRST_SHEETS.text()
        }
    }

    /// The copy a drawing keeps of it.
    pub fn copy(&self) -> TemplateCopy {
        TemplateCopy {
            source: self.source.clone(),
            title: self.title.clone(),
            taken: Some(self.fingerprint.clone()),
            sheets: self.sheets.clone(),
        }
    }

    /// A new drawing from it: its settings, styles and variables, one sheet
    /// of `paper` that way up using it. Named `name`, its references held
    /// under `key` (unique per drawing).
    pub fn make(&self, name: &str, key: &str, paper: Paper, orientation: Orientation) -> Drawing {
        self.make_for(name, key, &Fit::new(paper, orientation, SheetRole::First))
    }

    /// [`TemplateEntry::make`] on a paper as a picker has it, a custom
    /// paper's size too.
    pub fn make_for(&self, name: &str, key: &str, fit: &Fit) -> Drawing {
        let (paper, orientation) = (fit.paper, fit.orientation);
        let mut d = Drawing::new(name, key, self.standard);
        if let Some(t) = &self.template {
            d.settings = t.drawing.settings.clone();
            d.styles = t.drawing.styles.clone();
            d.variables = t.drawing.variables.clone();
        }
        let s = d.add_sheet(paper, orientation, None);
        if let Some(x) = d.sheet_mut(s) {
            x.custom = fit.custom;
        }
        if !d.use_template(s, self) {
            // a paper it has not: the sheet starts with no template
            d.sheet_mut(s).expect("just added").template = None;
        }
        d
    }
}

/// A file that could not be read, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryProblem {
    pub path: PathBuf,
    pub message: String,
}

/// Why a template could not be saved; the message is what the user reads.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LibraryError {
    #[error("{0}")]
    BadName(String),
    #[error("{}", cad_words::drawing::library::there_is_already_one_called_value(.0))]
    Taken(String),
    #[error("{}", cad_words::drawing::library::it_could_not_be_written_value(.0))]
    Io(String),
}

impl LibraryError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            // worded otherwise: as it says itself
            Self::BadName(..) => cad_words::Text::verbatim(self.to_string()),
            Self::Taken(what) => {
                cad_words::drawing::library::there_is_already_one_called_value(what)
            }
            Self::Io(what) => cad_words::drawing::library::it_could_not_be_written_value(what),
        }
    }
}

/// Everything there is to choose from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub templates: Vec<TemplateEntry>,
    pub problems: Vec<LibraryProblem>,
    /// Whether the organisation's list was read from the PDM (signed in):
    /// until it is, a drawing's copy of one of them is not missing, only
    /// not checked.
    pub pdm_listed: bool,
}

impl Library {
    /// The app's own: ISO and ANSI.
    pub fn builtin() -> Library {
        Library {
            templates: vec![
                TemplateEntry::builtin(Standard::Iso),
                TemplateEntry::builtin(Standard::Ansi),
            ],
            problems: Vec::new(),
            pdm_listed: false,
        }
    }

    /// The app's own and the files in a folder (it may be missing: then
    /// there are none of those).
    pub fn read(dir: &Path) -> Library {
        let mut lib = Library::builtin();
        for (path, name) in files(dir, TEMPLATE_EXTENSION, &mut lib.problems) {
            match read_file(&path).and_then(|t| read_template(&t)) {
                Ok(t) => lib.templates.push(TemplateEntry::new(
                    t,
                    Source::File {
                        path: path.to_string_lossy().into_owned(),
                        name,
                    },
                )),
                Err(e) => lib.problems.push(LibraryProblem {
                    path,
                    message: e.to_string(),
                }),
            }
        }
        lib
    }

    /// The organisation's from the PDM, in place of those it had.
    pub fn set_pdm(&mut self, templates: Vec<TemplateEntry>) {
        self.templates
            .retain(|e| !matches!(e.source, Source::Pdm { .. }));
        self.templates.extend(templates);
        self.pdm_listed = true;
    }

    /// Signed out of the PDM: the organisation's are not listed, and
    /// drawings' copies of them are not checked.
    pub fn clear_pdm(&mut self) {
        self.templates
            .retain(|e| !matches!(e.source, Source::Pdm { .. }));
        self.pdm_listed = false;
    }

    pub fn template(&self, key: &str) -> Option<&TemplateEntry> {
        self.templates.iter().find(|e| e.key == key)
    }

    /// The templates with a sheet for a paper, that way up.
    pub fn for_paper(&self, fit: &Fit) -> Vec<&TemplateEntry> {
        self.templates.iter().filter(|e| e.fits(fit)).collect()
    }

    /// How many templates have a sheet for a paper, that way up.
    pub fn count_for(&self, fit: &Fit) -> usize {
        self.templates.iter().filter(|e| e.fits(fit)).count()
    }

    /// Where a drawing's copy came from, as the library has it now: the
    /// same file, else a file of the same name (the folder moved, another
    /// computer), the same PDM template, the built-in.
    pub fn find(&self, source: &Source) -> Option<&TemplateEntry> {
        match source {
            Source::Builtin { id } => self.template(id),
            Source::File { path, name } => self
                .templates
                .iter()
                .find(|e| matches!(&e.source, Source::File { path: p, .. } if p == path))
                .or_else(|| self.template(&format!("file:{name}"))),
            Source::Pdm { id, .. } => self.template(&format!("pdm:{id}")),
        }
    }
}

fn read_file(path: &Path) -> Result<String, FileError> {
    let meta = std::fs::metadata(path).map_err(|e| FileError::Io(e.to_string()))?;
    if meta.len() > FILE_BYTES_MAX {
        return Err(FileError::Io(words::IT_IS_LARGER_THAN_8_MB.text().into()));
    }
    std::fs::read_to_string(path).map_err(|e| FileError::Io(e.to_string()))
}

/// The files of `ext` under `dir`, each with its name there (`Acme/A3`),
/// in name order; hidden files and folders are left out.
fn files(dir: &Path, ext: &str, problems: &mut Vec<LibraryProblem>) -> Vec<(PathBuf, String)> {
    fn walk(
        dir: &Path,
        rel: &str,
        ext: &str,
        depth: usize,
        out: &mut Vec<(PathBuf, String)>,
        problems: &mut Vec<LibraryProblem>,
    ) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            if depth > 0 {
                problems.push(LibraryProblem {
                    path: dir.to_path_buf(),
                    message: words::THE_FOLDER_COULD_NOT_BE_READ.text().into(),
                });
            }
            return;
        };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            if out.len() >= FILES_MAX {
                return;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let path = e.path();
            let Ok(kind) = e.file_type() else { continue };
            let here = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if kind.is_dir() {
                if depth + 1 < DEPTH_MAX {
                    walk(&path, &here, ext, depth + 1, out, problems);
                }
            } else if let Some(stem) = name.strip_suffix(&format!(".{ext}")) {
                let named = if rel.is_empty() {
                    stem.to_owned()
                } else {
                    format!("{rel}/{stem}")
                };
                out.push((path, named));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, "", ext, 0, &mut out, problems);
    out
}

/// Whether `name` can be a file's name in a library folder (`Acme/A3`:
/// slashes make subfolders); why not when it cannot.
pub fn check_name(name: &str) -> Result<(), LibraryError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(LibraryError::BadName(words::IT_NEEDS_A_NAME.text().into()));
    }
    for part in name.split('/') {
        let part = part.trim();
        if part.is_empty() || part == "." || part == ".." || part.starts_with('.') {
            return Err(LibraryError::BadName(
                words::name_cannot_be_a_name_a(name).to_string(),
            ));
        }
        if part.chars().count() > NAME_MAX {
            return Err(LibraryError::BadName(
                words::name_is_too_long_name_max(name, NAME_MAX).to_string(),
            ));
        }
        if let Some(c) = part
            .chars()
            .find(|c| c.is_control() || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        {
            return Err(LibraryError::BadName(
                words::name_cannot_be_a_name_it(format!("{c:?}"), name).to_string(),
            ));
        }
    }
    Ok(())
}

/// Writes `text` to `dir/name.ext` (its subfolders made), whole or not at
/// all: written beside it, then moved over it.
fn save(
    dir: &Path,
    name: &str,
    ext: &str,
    text: &str,
    overwrite: bool,
) -> Result<PathBuf, LibraryError> {
    check_name(name)?;
    let rel: PathBuf = name.trim().split('/').map(str::trim).collect();
    let path = dir.join(rel).with_extension(ext);
    if !overwrite && path.exists() {
        return Err(LibraryError::Taken(name.trim().into()));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| LibraryError::Io(e.to_string()))?;
    }
    let tmp = path.with_extension(format!("{ext}.saving"));
    std::fs::write(&tmp, text).map_err(|e| LibraryError::Io(e.to_string()))?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        LibraryError::Io(e.to_string())
    })?;
    Ok(path)
}

fn clean(name: &str) -> String {
    name.trim()
        .split('/')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("/")
}

/// New Sheet Template…, Save as Sheet Template… and a template's own Save
/// (`overwrite`): writes a template into the sheet templates folder; the
/// entry the library will list it as.
pub fn save_template(
    dir: &Path,
    name: &str,
    template: &DrawingTemplate,
    overwrite: bool,
) -> Result<TemplateEntry, LibraryError> {
    let path = save(
        dir,
        name,
        TEMPLATE_EXTENSION,
        &write_template(template),
        overwrite,
    )?;
    Ok(TemplateEntry::new(
        template.clone(),
        Source::File {
            path: path.to_string_lossy().into_owned(),
            name: clean(name),
        },
    ))
}

/// Writes a template over the file it was read from (a template open in
/// its tab, saved): whole or not at all.
pub fn save_template_to(path: &Path, template: &DrawingTemplate) -> Result<(), LibraryError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| LibraryError::Io(e.to_string()))?;
    }
    let tmp = path.with_extension(format!("{TEMPLATE_EXTENSION}.saving"));
    std::fs::write(&tmp, write_template(template)).map_err(|e| LibraryError::Io(e.to_string()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        LibraryError::Io(e.to_string())
    })
}

/// The name a file in `dir` has there (`Acme/Machined`), none when it is
/// not in it.
pub fn name_in(dir: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(dir).ok()?;
    let mut parts: Vec<String> = rel
        .iter()
        .map(|c| c.to_string_lossy().into_owned())
        .collect();
    let last = parts.pop()?;
    let stem = last.strip_suffix(&format!(".{TEMPLATE_EXTENSION}"))?;
    parts.push(stem.to_owned());
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::Start;

    /// A folder of its own in the system's temporary one, emptied first.
    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir()
            .join("cad-drawing-library-tests")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn acme(title: &str) -> DrawingTemplate {
        DrawingTemplate::start(
            title,
            Start::Builtin("iso"),
            &[
                (Paper::A3, Orientation::Landscape),
                (Paper::A4, Orientation::Portrait),
            ],
            true,
        )
    }

    #[test]
    fn cad_s_own_are_always_there_and_fit_every_paper() {
        let lib = Library::read(Path::new("/nowhere/at/all"));
        assert_eq!(lib.templates.len(), 2);
        assert!(lib.problems.is_empty());
        let a1 = Fit::new(Paper::A1, Orientation::Portrait, SheetRole::Following);
        assert_eq!(lib.count_for(&a1), 2);
        let iso = lib.template("iso").unwrap();
        assert_eq!(iso.papers_said(), "every paper");
        assert!(iso.sheet_def(&a1).is_some());
        let d = iso.make("Bracket", "k", Paper::A3, Orientation::Landscape);
        assert_eq!(d.sheets[0].template.as_deref(), Some("iso"));
        assert!(d.templates.is_empty(), "The app's own needs no copy");
    }

    #[test]
    fn the_folder_s_templates_are_read_with_their_subfolders_and_problems() {
        let dir = folder("read");
        let e = save_template(&dir, "Acme/Machined", &acme("Acme machined"), false).unwrap();
        assert_eq!(e.key, "file:Acme/Machined");
        assert_eq!(e.folder.as_deref(), Some("Acme"));
        assert_eq!(e.papers_said(), "A3 landscape, A4 portrait");
        assert_eq!(e.roles_said(), "first and following sheets");
        std::fs::write(dir.join("Broken.vola-template"), "{\n  \"kind\": 1\n").unwrap();
        std::fs::write(dir.join(".hidden.vola-template"), "nope").unwrap();
        let lib = Library::read(&dir);
        assert_eq!(lib.templates.len(), 3);
        let t = lib.template("file:Acme/Machined").unwrap();
        assert_eq!(t.fingerprint, e.fingerprint);
        assert_eq!(lib.problems.len(), 1);
        assert!(lib.problems[0].path.ends_with("Broken.vola-template"));
        let a3 = Fit::new(Paper::A3, Orientation::Landscape, SheetRole::First);
        assert_eq!(lib.for_paper(&a3).len(), 3);
        let a2 = Fit::new(Paper::A2, Orientation::Landscape, SheetRole::First);
        assert_eq!(lib.for_paper(&a2).len(), 2, "Acme has no A2");
        assert_eq!(
            name_in(
                &dir,
                Path::new(&match &t.source {
                    Source::File { path, .. } => path.clone(),
                    _ => unreachable!(),
                })
            )
            .as_deref(),
            Some("Acme/Machined")
        );
    }

    #[test]
    fn saving_refuses_bad_names_and_does_not_write_over_unasked() {
        let dir = folder("save");
        let t = acme("A");
        assert!(matches!(
            save_template(&dir, "  ", &t, false),
            Err(LibraryError::BadName(_))
        ));
        assert!(matches!(
            save_template(&dir, "a/../b", &t, false),
            Err(LibraryError::BadName(_))
        ));
        assert!(matches!(
            save_template(&dir, "a:b", &t, false),
            Err(LibraryError::BadName(_))
        ));
        save_template(&dir, "A", &t, false).unwrap();
        assert_eq!(
            save_template(&dir, "A", &t, false),
            Err(LibraryError::Taken("A".into()))
        );
        assert!(save_template(&dir, "A", &t, true).is_ok());
    }

    #[test]
    fn the_organisation_s_entries_read_as_files_do_and_a_newer_revision_is_newer() {
        let t = acme("Company standard");
        let e4 = TemplateEntry::from_pdm("u1", 4, "Company standard", &t.text()).unwrap();
        assert_eq!(e4.key, "pdm:u1");
        let mut lib = Library::builtin();
        lib.set_pdm(vec![e4.clone()]);
        let d = e4.make("D", "k", Paper::A3, Orientation::Landscape);
        let s = d.sheets[0].id;
        assert_eq!(d.sheet_status(s, &lib).line, None);
        let e5 = TemplateEntry::from_pdm("u1", 5, "Company standard", &t.text()).unwrap();
        lib.set_pdm(vec![e5]);
        assert_eq!(lib.templates.len(), 3);
        assert_eq!(
            d.sheet_status(s, &lib).line.as_deref(),
            Some("Revision 5 available")
        );
        assert!(TemplateEntry::from_pdm("u1", 1, "x", "not json").is_err());
    }
}
