//! `part.export`: the part's solid bodies as binary STL or 3MF, written:
//! the same bodies chosen and left out, the same files named, and each
//! file's bytes the kernel's (a 3MF's entries: its zip holds the time it
//! was written). The bodies are meshed in parallel, each on a private
//! copy. STEP is every body's exact geometry, a product a body named
//! after it under one named after the part, as the kernel writes it
//! through FreeCAD's Import module (`_step_by_body`), every product named
//! as it is written (FreeCAD's own writer names none: the kernel rewrites
//! its file, `_name_step`), every setting the write's own (FreeCAD sets
//! OCCT's process-wide `write.step.assembly` on every write), stopped by
//! `kernel.stop`. An assembly exports as STEP alone, its components where
//! they are.

use crate::part::Upto;
use crate::published::Published;
use crate::{Answer, Engine, fail, refuse};
use cad_core::ids::ObjectName;
use cad_features::export::{ExportMesh, ThreeMfObject, export_meshes, file_per_body, stl_bytes};
use cad_features::step::{Product, write_products};
use cad_protocol::RpcError;
use cad_protocol::envelope::ErrorCode;
use cad_protocol::methods::part::{ExportFormat, ExportParams, ExportResult};
use cad_words::engine::export as words;
use serde_json::json;
use std::path::{Component, Path, PathBuf};

/// The export's tolerance when none is asked: the kernel's.
pub const TOLERANCE: f64 = 0.02;

/// Python's `os.path.abspath(os.path.expanduser(path))`: `~` the home
/// folder, relative to the engine's own folder, `.` and `..` worked out.
/// On Windows the drive (`C:`, `\\server\share`) is kept, and `~\` is
/// home as `~/` is.
pub(crate) fn absolute(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    let expanded = match (text.strip_prefix('~'), std::env::home_dir()) {
        (Some(rest), Some(home))
            if rest.is_empty()
                || rest.starts_with('/')
                || rest.starts_with(std::path::MAIN_SEPARATOR) =>
        {
            home.join(rest.trim_start_matches(['/', std::path::MAIN_SEPARATOR]))
        }
        _ => path.to_path_buf(),
    };
    let joined = if expanded.is_absolute() {
        expanded
    } else {
        std::env::current_dir().unwrap_or_default().join(expanded)
    };
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::Normal(n) => out.push(n),
            Component::ParentDir => {
                // never above the root
                if out.parent().is_some() {
                    out.pop();
                }
            }
            Component::Prefix(_) | Component::RootDir => out.push(c.as_os_str()),
            Component::CurDir => {}
        }
    }
    if out.as_os_str().is_empty() {
        out.push(std::path::MAIN_SEPARATOR_STR);
    }
    out
}

/// The files of `outs` already there, unless asked to write over them.
fn there(outs: &[PathBuf], replace: bool) -> Option<ExportResult> {
    if replace {
        return None;
    }
    let exists: Vec<PathBuf> = outs.iter().filter(|f| f.exists()).cloned().collect();
    (!exists.is_empty()).then(|| ExportResult {
        files: vec![],
        bodies: 0,
        triangles: None,
        skipped: vec![],
        exists,
    })
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), RpcError> {
    cad_files::write_bytes(path, bytes)
        .map_err(|why| refuse(cad_files::written_not(path, cad_words::Text::verbatim(why)).text()))
}

/// Where a STEP file goes made ready: its folder there, what an earlier attempt
/// left taken away so it is not taken for this one's. The answer instead, when
/// the file is there and is not to be written over.
fn ready_for_step(path: &Path, replace: bool) -> Result<Option<ExportResult>, RpcError> {
    if let Some(answer) = there(&[path.to_path_buf()], replace) {
        return Ok(Some(answer));
    }
    if let Some(folder) = path.parent().filter(|f| !f.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder)
            .map_err(|err| refuse(cad_files::written_not(path, cad_files::said(err)).text()))?;
    }
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    Ok(None)
}

fn step_failed(err: cad_occt::OcctError) -> RpcError {
    match err {
        cad_occt::OcctError::Cancelled => fail(ErrorCode::Stopped, cad_words::engine::lib::STOPPED),
        cad_occt::OcctError::Failed(raw) => RpcError {
            data: Some(json!({ "raw": raw })),
            ..RpcError::new(ErrorCode::KernelError, words::THE_FILE_COULD_NOT_BE_WRITTEN)
        },
    }
}

/// An assembly as STEP (a release's output, `export.py`'s `export_assembly`): a
/// product named after the assembly, a placed product a component named as the
/// tree names it, each its part's bodies. A component whose part is missing is
/// said, never dropped unsaid.
fn export_assembly(e: &mut Engine, p: ExportParams) -> Answer {
    if p.format != ExportFormat::Step {
        return Err(refuse(words::AN_ASSEMBLY_EXPORTS_AS_STEP_CHOOSE));
    }
    let cancel = e.cancel.clone();
    let d = e.doc(p.doc)?;
    let (placed, missing) = crate::assembly::placed_parts(d);
    if placed.is_empty() {
        return Err(refuse(words::THE_ASSEMBLY_HAS_NO_COMPONENTS_TO));
    }
    let path = absolute(&p.path);
    let mut skipped = missing;
    let mut written = Vec::with_capacity(placed.len());
    for c in &placed {
        written
            .push(component_written(&c.part, c.at, &c.label, &mut skipped).map_err(step_failed)?);
    }
    // a sub-assembly with nothing in it writes no product either
    written.retain(|w| w.bodies() > 0);
    if written.is_empty() {
        return Err(refuse(words::THE_ASSEMBLY_HAS_NO_COMPONENTS_TO));
    }
    if let Some(answer) = ready_for_step(&path, p.replace)? {
        return Ok((json!(answer), vec![]));
    }
    let root = Product::Assembly {
        name: &d.label,
        parts: written
            .iter()
            .map(|w| (product(w), w.at, w.instance.as_str()))
            .collect(),
    };
    let bytes = write_products(&root, &cancel, None).map_err(step_failed)?;
    write(&path, &bytes)?;
    let answer = ExportResult {
        files: vec![path],
        bodies: written.iter().map(Written::bodies).sum(),
        triangles: None,
        skipped,
        exists: vec![],
    };
    Ok((json!(answer), vec![]))
}

/// A component as a STEP file writes it: the product it is an instance of,
/// where it is placed and under what name.
struct Written {
    name: String,
    at: cad_occt::Matrix,
    instance: String,
    what: What,
}

enum What {
    /// A part's bodies, each by its name, in the part's own frame.
    Bodies(Vec<(String, cad_occt::Shape)>),
    /// A sub-assembly's components: the file keeps the nesting.
    Inner(Vec<Written>),
}

impl Written {
    fn bodies(&self) -> usize {
        match &self.what {
            What::Bodies(b) => b.len(),
            What::Inner(w) => w.iter().map(Written::bodies).sum(),
        }
    }
}

/// A top-level component: its result's bodies as they are, or, a sub-assembly,
/// what is in it.
fn component_written(
    part: &Published,
    at: cad_occt::Matrix,
    instance: &str,
    skipped: &mut Vec<String>,
) -> Result<Written, cad_occt::OcctError> {
    let what = match &part.inner {
        Some(inner) => What::Inner(inner_written(
            inner,
            &mut part.bodies.iter(),
            &cad_core::assembly::Placement::default(),
            skipped,
        )?),
        None => What::Bodies(
            part.bodies
                .iter()
                .map(|b| (b.name.as_str().to_owned(), b.shape.shape.clone()))
                .collect(),
        ),
    };
    Ok(Written {
        name: part.label.clone(),
        at,
        instance: instance.to_owned(),
        what,
    })
}

/// What is in a sub-assembly, from its bodies as they sit in it: each part's
/// put back in its own frame (`frame` is where the level above sits), so each
/// product is the part and each placement says where. A part inside that is
/// missing, or an assembly with nothing in it, writes no product.
fn inner_written(
    inner: &[cad_core::assembly::InnerComponent],
    bodies: &mut std::slice::Iter<'_, crate::published::PublishedBody>,
    frame: &cad_core::assembly::Placement,
    skipped: &mut Vec<String>,
) -> Result<Vec<Written>, cad_occt::OcctError> {
    let mut out = Vec::with_capacity(inner.len());
    for c in inner {
        if c.part.missing {
            skipped.push(c.display_name());
            continue;
        }
        let here = frame.then(&c.placement);
        let what = match &c.sub {
            Some(sub) => What::Inner(inner_written(sub, bodies, &here, skipped)?),
            None => {
                let back = crate::assembly::matrix_of(&here.inverse());
                let mut own = Vec::with_capacity(c.bodies as usize);
                for b in bodies.by_ref().take(c.bodies as usize) {
                    own.push((
                        b.name.as_str().to_owned(),
                        cad_occt::solids::moved(&b.shape.shape, back)?,
                    ));
                }
                What::Bodies(own)
            }
        };
        let empty = match &what {
            What::Bodies(b) => b.is_empty(),
            What::Inner(w) => w.is_empty(),
        };
        if !empty {
            out.push(Written {
                name: c.part.label.clone(),
                at: crate::assembly::matrix_of(&c.placement),
                instance: c.display_name(),
                what,
            });
        }
    }
    Ok(out)
}

/// A component's product: a part of one body is that body's product, of
/// several an assembly of them, as an export of the part names them.
fn product(w: &Written) -> Product<'_> {
    match &w.what {
        What::Bodies(bodies) => match bodies.as_slice() {
            [(_, only)] => Product::Body {
                name: &w.name,
                shape: only,
                colour: None,
            },
            bodies => Product::Assembly {
                name: &w.name,
                parts: bodies
                    .iter()
                    .map(|(name, shape)| {
                        (
                            Product::Body {
                                name,
                                shape,
                                colour: None,
                            },
                            cad_occt::IDENTITY,
                            name.as_str(),
                        )
                    })
                    .collect(),
            },
        },
        What::Inner(inner) => Product::Assembly {
            name: &w.name,
            parts: inner
                .iter()
                .map(|c| (product(c), c.at, c.instance.as_str()))
                .collect(),
        },
    }
}

pub fn export(e: &mut Engine, p: ExportParams) -> Answer {
    if p.path.as_os_str().is_empty() {
        return Err(refuse(words::CHOOSE_WHERE_TO_EXPORT_TO));
    }
    if e.doc(p.doc)?.assembly.is_some() {
        return export_assembly(e, p);
    }
    let tolerance = p.tolerance.unwrap_or(TOLERANCE);
    if tolerance.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || !tolerance.is_finite() {
        return Err(refuse(words::TYPE_A_TOLERANCE_ABOVE_0_MM));
    }
    if p.format == ExportFormat::FlatDxf {
        crate::sheets::flats_ready(e, p.doc)?;
    }
    let cancel = e.cancel.clone();
    let d = e.doc(p.doc)?;
    // the bodies at the bar, in the part's order, each by the name the tree
    // gives it (`Body::name`, as every other request names a body: a body a
    // feature made beside others, a pattern's copy, is `Feature:Feature#id`); those named
    let at_bar = d.bodies(Upto::Bar);
    let named: Vec<(ObjectName, &cad_features::Body)> =
        crate::part::body_names(&d.model.doc, &at_bar)
            .into_iter()
            .zip(at_bar.iter())
            .collect();
    let chosen: Vec<&(ObjectName, &cad_features::Body)> = named
        .iter()
        // the whole part leaves its modelling helpers out;
        // one named goes
        .filter(|(name, b)| {
            if p.bodies.is_empty() {
                !crate::body_numbers::helper(d, b.id)
            } else {
                p.bodies.contains(name)
            }
        })
        .collect();
    if let Some(missing) = p
        .bodies
        .iter()
        .find(|n| !chosen.iter().any(|(name, _)| name == *n))
    {
        let mut err = fail(ErrorCode::ObjectNotFound, words::A_BODY_TO_EXPORT_IS_NO);
        err.data = Some(json!({ "object": missing }));
        return Err(err);
    }
    if chosen.is_empty() {
        return Err(refuse(words::THE_PART_HAS_NO_BODIES_TO));
    }
    let path = absolute(&p.path);
    let title = d.label.clone();
    let namer = crate::bodies::Namer::new(d);
    if p.format == ExportFormat::FlatDxf {
        let (sheets, others): (Vec<_>, Vec<_>) =
            chosen.into_iter().partition(|(_, b)| b.sheet.is_some());
        if sheets.is_empty() {
            return Err(refuse(words::NONE_OF_THESE_IS_SHEET_METAL));
        }
        let mut flats = vec![];
        for (_, b) in &sheets {
            match crate::sheets::flat_of(e, d, b).map(|k| &*k.result) {
                Some(Ok(flat)) => flats.push(flat),
                Some(Err((why, _))) => {
                    return Err(refuse(words::b_does_not_lie_flat_why(
                        namer.label(b),
                        why.clone(),
                    )));
                }
                None => return Err(refuse(words::ITS_FLAT_IS_NOT_WORKED_OUT)),
            }
        }
        let text = cad_features::flats_dxf(&flats).map_err(step_failed)?;
        if let Some(answer) = ready_for_step(&path, p.replace)? {
            return Ok((json!(answer), vec![]));
        }
        write(&path, text.as_bytes())?;
        let answer = ExportResult {
            files: vec![path],
            bodies: sheets.len(),
            triangles: None,
            skipped: others.iter().map(|(_, b)| namer.label(b)).collect(),
            exists: vec![],
        };
        return Ok((json!(answer), vec![]));
    }
    if p.format == ExportFormat::Step {
        if let Some(answer) = ready_for_step(&path, p.replace)? {
            return Ok((json!(answer), vec![]));
        }
        let labels: Vec<String> = chosen.iter().map(|(_, b)| namer.label(b)).collect();
        // each body in its look as the app sends it (its finish's colour,
        // else its material's), the last sent for a body the one kept
        let colour = |name: &ObjectName| {
            p.looks
                .iter()
                .rev()
                .find(|l| l.body == *name)
                .map(|l| l.color)
        };
        let bodies: Vec<(&str, &cad_occt::Shape, Option<[u8; 3]>)> = labels
            .iter()
            .zip(chosen.iter())
            .map(|(label, (name, b))| (label.as_str(), &b.shape.shape, colour(name)))
            .collect();
        let bytes = cad_features::step::write_bodies(&title, &bodies, &cancel, None)
            .map_err(step_failed)?;
        write(&path, &bytes)?;
        let answer = ExportResult {
            files: vec![path],
            bodies: chosen.len(),
            triangles: None,
            skipped: vec![],
            exists: vec![],
        };
        return Ok((json!(answer), vec![]));
    }
    let (solids, surfaces): (Vec<_>, Vec<_>) = chosen
        .into_iter()
        .partition(|(_, b)| b.shape.topology.solids > 0);
    let skipped: Vec<String> = surfaces.iter().map(|(_, b)| namer.label(b)).collect();
    if solids.is_empty() {
        return Err(refuse(words::STL_AND_3MF_TAKE_SOLID_BODIES));
    }
    // the files it writes, known before any mesh is made: asked about first
    let each = p.format == ExportFormat::Stl && p.per_body && solids.len() > 1;
    let outs: Vec<PathBuf> = if each {
        let mut taken = vec![];
        solids
            .iter()
            .map(|(_, b)| file_per_body(&path, &namer.label(b), &mut taken))
            .collect()
    } else {
        vec![path.clone()]
    };
    if let Some(answer) = there(&outs, p.replace) {
        return Ok((json!(answer), vec![]));
    }
    if let Some(folder) = path.parent().filter(|f| !f.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder)
            .map_err(|err| refuse(cad_files::written_not(&path, cad_files::said(err)).text()))?;
    }
    // every body meshed at once, in one pipeline, each a copy as the
    // kernel's export meshes it
    let shapes: Vec<&cad_occt::Shape> = solids.iter().map(|(_, b)| &b.shape.shape).collect();
    let meshes: Vec<ExportMesh> =
        export_meshes(&shapes, tolerance, &cancel).map_err(|err| match err {
            cad_occt::OcctError::Cancelled => {
                fail(ErrorCode::Stopped, cad_words::engine::lib::STOPPED)
            }
            cad_occt::OcctError::Failed(raw) => cad_protocol::RpcError {
                data: Some(json!({ "raw": raw })),
                ..RpcError::new(ErrorCode::KernelError, words::THE_FILE_COULD_NOT_BE_WRITTEN)
            },
        })?;
    let labels: Vec<String> = solids.iter().map(|(_, b)| namer.label(b)).collect();
    let mut files = vec![];
    let triangles: usize = meshes.iter().map(|m| m.triangles.len()).sum();
    match p.format {
        ExportFormat::Stl if each => {
            // every body's file or none
            let all = meshes
                .iter()
                .zip(&labels)
                .zip(&outs)
                .map(|((m, label), out)| {
                    (out.as_path(), stl_bytes(&[m], &format!("{title} {label}")))
                });
            cad_files::write_all(all).map_err(|(path, why)| {
                refuse(cad_files::written_not(&path, cad_words::Text::verbatim(why)).text())
            })?;
            files.extend(outs.iter().cloned());
        }
        ExportFormat::Stl => {
            let all: Vec<&ExportMesh> = meshes.iter().collect();
            write(&path, &stl_bytes(&all, &title))?;
            files.push(path.clone());
        }
        _ => {
            let objects: Vec<ThreeMfObject> = solids
                .iter()
                .zip(&meshes)
                .zip(&labels)
                .map(|(((name, _), m), label)| {
                    // the last look a body is given, as the kernel's dict keeps
                    // it, by the body's own name: a look given one copy of a
                    // pattern colours that copy alone
                    let look = p.looks.iter().rev().find(|l| l.body == *name);
                    ThreeMfObject {
                        name: label,
                        mesh: m,
                        rgb: look.map(|l| l.color),
                        material: look
                            .map(|l| l.name.as_str())
                            .filter(|n| !n.is_empty())
                            .unwrap_or(label),
                    }
                })
                .collect();
            let bytes = cad_features::export::three_mf_bytes(&objects, &title).map_err(|err| {
                refuse(cad_files::written_not(&path, cad_files::said(err)).text())
            })?;
            write(&path, &bytes)?;
            files.push(path.clone());
        }
    }
    let answer = ExportResult {
        files,
        bodies: meshes.len(),
        triangles: Some(triangles as u64),
        skipped,
        exists: vec![],
    };
    Ok((json!(answer), vec![]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `~` is home, `.` and `..` go, a relative path is the working
    /// folder's, and nothing climbs above the root; on Windows the drive
    /// stays.
    #[test]
    fn a_path_is_made_whole() {
        let home = std::env::home_dir().unwrap();
        assert_eq!(absolute(Path::new("~")), home);
        assert_eq!(
            absolute(Path::new("~/a/./b/../c.step")),
            home.join("a").join("c.step")
        );
        let here = std::env::current_dir().unwrap();
        assert_eq!(absolute(Path::new("x.step")), here.join("x.step"));
        let root = here.ancestors().last().unwrap().to_path_buf();
        let deep = "../".repeat(here.components().count() + 3);
        assert_eq!(
            absolute(Path::new(&format!("{deep}y.step"))),
            root.join("y.step")
        );
        #[cfg(windows)]
        {
            assert_eq!(
                absolute(Path::new(r"D:\a\..\b.step")),
                PathBuf::from(r"D:\b.step")
            );
            assert_eq!(absolute(Path::new(r"~\a.step")), home.join("a.step"));
        }
        #[cfg(unix)]
        assert_eq!(
            absolute(Path::new("/a/../../b.step")),
            PathBuf::from("/b.step")
        );
    }
}
