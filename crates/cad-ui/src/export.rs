//! Export for manufacturing: the part's bodies as STEP,
//! STL or 3MF, through the kernel (`part.export`). No GPUI; the dialog is
//! `file_views::export_dialog`.
//!
//! As the drawing's Export: a dialog over the part says what is written
//! (format, all bodies or the picked ones, and for meshes how fine and
//! whether a file a body), Export writes it next to the part's file (or
//! to Documents/Cad for a part never saved), Save As… asks where.
//! The app keeps Save As for the part's own file.
//!
//! A file there already is never written over unasked:
//! the engine writes nothing and names the files (`ExportResult::exists`,
//! the files a body's too), and the question asks Replace, Save As… or
//! Cancel. A path the save panel gave was asked about by the panel.

use crate::app_state::{AppState, KernelReply, block, human_text};
use crate::busy::Task;
use crate::files::{FileDialog, FileReply, Over, ReplaceQuestion, Writing, file_name};
use cad_brand::app;
use cad_core::ids::{DocId, ObjectName};
use cad_core::materials::LookKind;
use cad_protocol::methods::part::{BodyLook, ExportFormat, ExportParams, ExportResult};
use cad_words::ui::export as words;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// How fine a mesh is: the most a facet strays from the surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    Coarse,
    #[default]
    Standard,
    Fine,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Coarse, Quality::Standard, Quality::Fine];

    /// mm.
    pub fn tolerance(self) -> f64 {
        match self {
            Quality::Coarse => 0.1,
            Quality::Standard => 0.02,
            Quality::Fine => 0.005,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Quality::Coarse => words::COARSE.text(),
            Quality::Standard => words::STANDARD.text(),
            Quality::Fine => words::FINE.text(),
        }
    }

    /// Its id: what `part.export_option` reads, in every language.
    pub fn arg(self) -> &'static str {
        match self {
            Quality::Coarse => "coarse",
            Quality::Standard => "standard",
            Quality::Fine => "fine",
        }
    }
}

/// The Export dialog over a part.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartExport {
    pub doc: DocId,
    pub format: ExportFormat,
    /// The picked bodies only (else every body).
    pub selected: bool,
    pub quality: Quality,
    /// STL: a file a body.
    pub per_body: bool,
    /// Writing.
    pub busy: bool,
    /// What was written last, for the confirmation.
    pub written: Option<cad_words::Text>,
}

fn format_arg(s: &str) -> Option<ExportFormat> {
    ExportFormat::ALL.into_iter().find(|f| f.ext() == s)
}

/// Why an assembly offers STEP only (the engine writes it its components
/// where they are; meshes are of a part's solid bodies): its Export's
/// STL and 3MF greyed with it, and the refusal.
pub const ASSEMBLY_STEP_ONLY: cad_words::Msg = words::AN_ASSEMBLY_EXPORTS_AS_STEP_OPEN;

/// Whether the format can be written for `d`: an assembly's is STEP.
/// A format as the dialog and the status bar name it: a format's own name
/// is never translated, a word beside it is.
pub fn format_label(f: ExportFormat) -> &'static str {
    match f {
        ExportFormat::FlatDxf => words::FLAT_DXF.text(),
        _ => f.name(),
    }
}

pub fn format_offered(d: &crate::app_state::OpenDocument, f: ExportFormat) -> bool {
    match f {
        ExportFormat::FlatDxf => d.state.assembly.is_none() && d.has_sheet(),
        ExportFormat::Step => true,
        _ => d.state.assembly.is_none(),
    }
}

/// Each body's look as an export of `format` carries it: 3MF colours its
/// objects by them, STEP its bodies' faces; the other formats
/// carry none. A body's finish in the display state showing, else its material, by name and colour; a body with
/// neither has none.
pub(crate) fn body_looks(
    d: &crate::app_state::OpenDocument,
    format: ExportFormat,
) -> Vec<BodyLook> {
    if !matches!(format, ExportFormat::ThreeMf | ExportFormat::Step) {
        return Vec::new();
    }
    d.bodies()
        .iter()
        .filter_map(|b| {
            let finish = d.finish_of(b);
            // by name, as a reader of the file knows it
            let name = finish
                .map(|f| d.look_name(LookKind::Finish, f))
                .or_else(|| {
                    b.material
                        .as_deref()
                        .map(|m| d.look_name(LookKind::Material, m))
                })?;
            let look = d.library.look(b.material.as_deref(), finish)?;
            Some(BodyLook {
                body: b.name.clone(),
                name,
                color: look.color.0,
            })
        })
        .collect()
}

impl AppState {
    /// The bodies an export writes: the picked ones, or all.
    pub fn export_bodies(&self, e: &PartExport) -> Vec<ObjectName> {
        let Some(d) = self.documents.iter().find(|d| d.id == e.doc) else {
            return Vec::new();
        };
        if e.selected {
            d.selected_bodies().iter().map(|b| b.name.clone()).collect()
        } else {
            d.bodies().iter().map(|b| b.name.clone()).collect()
        }
    }

    /// Where Export writes without being asked: next to the part's file,
    /// else (never saved, or an item's file in the PDM's own folders)
    /// Documents/Cad; named after the part.
    pub fn export_path(&self, e: &PartExport) -> PathBuf {
        let d = self.documents.iter().find(|d| d.id == e.doc);
        let dir = d
            .and_then(|d| d.state.path.as_ref()?.parent().map(Path::to_owned))
            .filter(|dir| !self.pdm_owns(dir))
            .unwrap_or_else(|| crate::files::documents_dir().join(app!()));
        let name = d.map(|d| d.state.label.clone()).unwrap_or_default();
        dir.join(format!("{name}.{}", e.format.ext()))
    }

    /// `file.export_part` (`file.export_assembly` in an assembly),
    /// `part.export_option`, `part.export_run`, `part.export_close`;
    /// `None` when `id` is not one.
    pub(crate) fn export_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            // an assembly's: STEP of its components
            "file.export_part" | "file.export_assembly" => {
                let Some(d) = self.active() else {
                    return Some(Err(words::OPEN_A_PART_TO_EXPORT_IT.into()));
                };
                // an assembly: its components, STEP only
                let assembly = d.state.assembly.is_some();
                if d.state
                    .assembly
                    .as_ref()
                    .is_some_and(|a| a.components.is_empty())
                {
                    return Some(Err(words::THE_ASSEMBLY_HAS_NO_COMPONENTS_TO.into()));
                }
                if !assembly && d.bodies().is_empty() {
                    return Some(Err(words::THE_PART_HAS_NO_BODIES_TO.into()));
                }
                let selected = !d.selected_bodies().is_empty();
                let doc = d.id;
                let flat = d.flat;
                let keep = self.files.export.take().filter(|e| e.doc == doc);
                let mut e = PartExport {
                    doc,
                    selected,
                    written: None,
                    busy: false,
                    ..keep.unwrap_or_default()
                };
                if assembly {
                    e.format = ExportFormat::Step;
                    e.selected = false;
                }
                // looking at the flat, the flat is what is exported
                if flat {
                    e.format = ExportFormat::FlatDxf;
                }
                self.files.export = Some(e);
                Ok(())
            }
            "part.export_close" => {
                self.files.export = None;
                Ok(())
            }
            "part.export_option" => {
                let of = self
                    .files
                    .export
                    .as_ref()
                    .and_then(|e| self.documents.iter().find(|d| d.id == e.doc));
                let selectable = of.is_some_and(|d| !d.selected_bodies().is_empty());
                let assembly = of.is_some_and(|d| d.state.assembly.is_some());
                let Some(e) = self.files.export.as_mut() else {
                    return Some(Err(words::NO_EXPORT_IS_OPEN.into()));
                };
                if let Some(f) = args.get("format").and_then(Value::as_str) {
                    match format_arg(f) {
                        Some(f) if assembly && f != ExportFormat::Step => {
                            return Some(Err(ASSEMBLY_STEP_ONLY.into()));
                        }
                        Some(f) => e.format = f,
                        None => return Some(Err(words::no_format_f_step_stl_3mf(&f))),
                    }
                }
                if let Some(s) = args.get("bodies").and_then(Value::as_str) {
                    e.selected = s == "selected";
                    if e.selected && !selectable {
                        e.selected = false;
                        return Some(Err(words::PICK_A_FACE_OF_EACH_BODY.into()));
                    }
                }
                if let Some(q) = args.get("quality").and_then(Value::as_str) {
                    match Quality::ALL.into_iter().find(|x| x.arg() == q) {
                        Some(q) => e.quality = q,
                        None => return Some(Err(words::no_quality_q(&q))),
                    }
                }
                if let Some(p) = args.get("per_body").and_then(Value::as_bool) {
                    e.per_body = p;
                }
                e.written = None;
                Ok(())
            }
            "part.export_run" => self.export_run(args),
            _ => return None,
        };
        Some(r)
    }

    /// `part.export_run`: `{"path"}` writes there (else beside the part),
    /// `{"save_as": true}` asks where first; a file there already is
    /// asked about unless `{"replace": true}` (the
    /// question's Replace) or `{"panel": true}` (the save panel asked).
    pub(crate) fn export_run(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let Some(e) = self.files.export.clone() else {
            return Err(words::NO_EXPORT_IS_OPEN.into());
        };
        let flag = |k: &str| args.get(k).and_then(Value::as_bool) == Some(true);
        if flag("save_as") {
            if !self.files.native {
                return Err(words::SAVE_AS_NEEDS_A_PATH_HERE.into());
            }
            let path = self.export_path(&e);
            self.files.dialogs.push(FileDialog::Export {
                dir: path.parent().map(Path::to_owned).unwrap_or_default(),
                name: file_name(&path),
            });
            return Ok(());
        }
        if e.busy {
            return Err(words::THE_EXPORT_BEFORE_IS_STILL_BEING.into());
        }
        let path = match args.get("path").and_then(Value::as_str) {
            Some(p) => {
                let mut p = crate::files::absolute(PathBuf::from(p));
                if p.extension().is_none() {
                    p.set_extension(e.format.ext());
                }
                p
            }
            None => self.export_path(&e),
        };
        // only the PDM writes in its folders
        if self.pdm_owns(&path) {
            return Err(words::ONLY_IMBREX_WRITES_IN_THAT_FOLDER.into());
        }
        let bodies = self.export_bodies(&e);
        // an assembly writes its components, as STEP
        let assembly = self
            .documents
            .iter()
            .find(|d| d.id == e.doc)
            .is_some_and(|d| d.state.assembly.is_some());
        if assembly && e.format != ExportFormat::Step {
            return Err(ASSEMBLY_STEP_ONLY.into());
        }
        if bodies.is_empty() && !assembly {
            return Err(words::NO_BODIES_TO_EXPORT.into());
        }
        // a file a body: the panel asked about the name given, not about
        // the files named after the bodies, which the engine asks about
        let solids = self
            .documents
            .iter()
            .find(|d| d.id == e.doc)
            .map_or(0, |d| {
                d.bodies()
                    .iter()
                    .filter(|b| {
                        bodies.contains(&b.name) && b.kind == cad_core::document::BodyKind::Solid
                    })
                    .count()
            });
        let each = e.per_body && e.format == ExportFormat::Stl && solids > 1;
        let replace = flag("replace") || (flag("panel") && !each);
        let looks = self
            .documents
            .iter()
            .find(|d| d.id == e.doc)
            .map(|d| body_looks(d, e.format))
            .unwrap_or_default();
        let asked = path.clone();
        let params = ExportParams {
            doc: e.doc,
            path,
            format: e.format,
            bodies,
            tolerance: e.format.is_mesh().then(|| e.quality.tolerance()),
            per_body: e.per_body && e.format == ExportFormat::Stl,
            looks,
            replace,
        };
        if let Some(x) = self.files.export.as_mut() {
            x.busy = true;
            x.written = None;
        }
        self.say_status(words::exporting_name(&format_label(e.format)), false);
        // the status bar and its dialog say it, then the toast where it
        // went: nothing holds the app, but Quit waits for the file to be
        // written, as for a save
        self.worker.submit_as(Task::Saving(None), move |k| {
            KernelReply::Files(match block(k.part_export(params)) {
                // files there already: nothing written, asked about
                Ok(result) if !result.exists.is_empty() => FileReply::ExportAsks {
                    path: asked,
                    exists: result.exists,
                },
                Ok(result) => FileReply::Exported { result },
                Err(e) => FileReply::ExportFailed {
                    message: human_text(&e),
                },
            })
        });
        Ok(())
    }

    /// An export found files there already and wrote nothing: the
    /// question asks whether to write over them.
    pub(crate) fn export_asks(&mut self, path: PathBuf, exists: Vec<PathBuf>) {
        if let Some(e) = self.files.export.as_mut() {
            e.busy = false;
        }
        self.say_status(
            words::exists_is_already_there(&file_name(&exists[0])),
            false,
        );
        self.files.replace = Some(ReplaceQuestion {
            over: Over::There(exists),
            writing: Writing::PartExport { path },
        });
    }

    pub(crate) fn exported(&mut self, result: ExportResult) {
        let names: Vec<String> = result.files.iter().map(|f| file_name(f)).collect();
        let shown = names.join(cad_words::app::LIST_SEPARATOR.text());
        if let Some(e) = self.files.export.as_mut() {
            e.busy = false;
            e.written = Some(
                result
                    .files
                    .first()
                    .map(|f| {
                        let dir = f
                            .parent()
                            .map(crate::file_views::home_relative)
                            .unwrap_or_default();
                        if result.files.len() > 1 {
                            words::count_files_in_dir(&result.files.len(), &dir)
                        } else {
                            words::shown_in_dir(&dir, &shown)
                        }
                    })
                    .unwrap_or_default(),
            );
        }
        // an assembly's are its components
        let assembly = self
            .files
            .export
            .as_ref()
            .and_then(|e| self.documents.iter().find(|d| d.id == e.doc))
            .is_some_and(|d| d.state.assembly.is_some());
        let (mut detail, why) = if assembly {
            (
                cad_words::app::n_components(result.bodies),
                words::THEIR_PARTS_WERE_NOT_FOUND,
            )
        } else {
            (
                cad_words::app::n_bodies(result.bodies),
                words::SURFACES_HAVE_NO_INSIDE_TO_PRINT,
            )
        };
        if let Some(t) = result.triangles {
            detail = words::said_n_triangles(t, detail);
        }
        if !result.skipped.is_empty() {
            detail = words::said_join_left_out_why(
                &result.skipped.join(cad_words::app::LIST_SEPARATOR.text()),
                detail,
                why,
            );
        }
        self.toast(
            true,
            words::exported_shown(&shown),
            Some(detail),
            result.files.first().cloned(),
        );
        self.say_status(words::exported_shown(&shown), false);
    }

    pub(crate) fn export_failed(&mut self, message: cad_words::Text) {
        if let Some(e) = self.files.export.as_mut() {
            e.busy = false;
        }
        // the kernel's sentence, whole: under the toast's title, and alone
        // in the status bar rather than after "Export failed: "
        self.toast(
            false,
            words::EXPORT_FAILED,
            Some(message.clone().into()),
            None,
        );
        self.say_status(message, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::{run, scratch, state};
    use cad_brand::app;
    use serde_json::json;

    #[test]
    fn the_export_dialog_keeps_its_choices_and_says_where() {
        let mut s = state();
        // no bodies on the mock: nothing to export
        assert!(run(&mut s, "file.export_part", Value::Null).is_err());
        let doc = s.active().unwrap().id;
        s.files.export = Some(PartExport {
            doc,
            ..Default::default()
        });
        run(&mut s, "part.export_option", json!({ "format": "3mf" })).unwrap();
        run(&mut s, "part.export_option", json!({ "quality": "fine" })).unwrap();
        let e = s.files.export.clone().unwrap();
        assert_eq!(
            (e.format, e.quality),
            (ExportFormat::ThreeMf, Quality::Fine)
        );
        assert!(
            run(
                &mut s,
                "part.export_option",
                json!({ "bodies": "selected" })
            )
            .is_err(),
            "nothing picked"
        );
        assert!(run(&mut s, "part.export_option", json!({ "format": "obj" })).is_err());
        // never saved: Documents/Cad; saved: next to the part
        assert!(
            s.export_path(&e)
                .ends_with(concat!("Documents/", app!(), "/Part1.3mf"))
        );
        let dir = scratch("export");
        run(
            &mut s,
            "file.save",
            json!({ "path": dir.join("Knob.vola") }),
        )
        .unwrap();
        assert_eq!(s.export_path(&e), dir.join("Knob.3mf"));
        run(&mut s, "part.export_close", Value::Null).unwrap();
        assert!(s.files.export.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// An export whose file is there already asks first
    /// (Replace, Save As…, Cancel) and writes nothing meanwhile; a path
    /// the save panel gave is not asked about again. An assembly exports
    /// as STEP only, of its components (the mock writes its STEP).
    #[test]
    fn an_export_asks_before_writing_over_a_file_and_an_assembly_is_step_only() {
        let mut s = state();
        let dir = scratch("export-replace");
        run(
            &mut s,
            "file.save",
            json!({ "path": dir.join("Plate.vola") }),
        )
        .unwrap();
        run(&mut s, "file.new_assembly", Value::Null).unwrap();
        assert!(
            run(&mut s, "file.export_assembly", Value::Null).is_err(),
            "This assembly is empty"
        );
        run(&mut s, "assembly.insert", json!({ "part": 0 })).unwrap();
        run(&mut s, "file.export_assembly", Value::Null).unwrap();
        assert_eq!(
            run(&mut s, "part.export_option", json!({ "format": "stl" })),
            Err(ASSEMBLY_STEP_ONLY.into())
        );
        assert_eq!(s.files.export.as_ref().unwrap().format, ExportFormat::Step);
        let path = dir.join("Rig.step");
        run(&mut s, "part.export_run", json!({ "path": path })).unwrap();
        assert!(path.is_file() && s.files.replace.is_none());
        // there already: asked, nothing written
        std::fs::write(&path, "mine").unwrap();
        run(&mut s, "part.export_run", json!({ "path": path })).unwrap();
        let q = s.files.replace.clone().expect("asked");
        assert_eq!(q.title(), "Rig.step already exists");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine");
        assert!(!s.files.export.as_ref().unwrap().busy);
        // Cancel writes nothing; Replace writes
        run(&mut s, "file.replace_answer", json!({ "answer": "cancel" })).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine");
        run(&mut s, "part.export_run", json!({ "path": path })).unwrap();
        run(
            &mut s,
            "file.replace_answer",
            json!({ "answer": "replace" }),
        )
        .unwrap();
        assert!(s.files.replace.is_none());
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .starts_with("ISO-10303-21")
        );
        // the save panel asked already
        std::fs::write(&path, "mine").unwrap();
        run(
            &mut s,
            "part.export_run",
            json!({ "path": path, "panel": true }),
        )
        .unwrap();
        assert!(s.files.replace.is_none());
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .starts_with("ISO-10303-21")
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
