//! Sketch entity templates in the engine: a template is a
//! part's document of one sketch on the top plane, its origin the point the
//! template is placed by, its dimensions following the variables a placed
//! copy takes. Its file is one of the engine's own, of its own kind
//! (`files::TEMPLATE_KIND`), so it is read, saved, journalled and recovered
//! as a part is; this module makes one from curves picked in another sketch
//! (`sketch.save_template`), kept in a file or in the part
//! (`part_templates`), and says what a template's document cannot hold.

use crate::doc::Doc;
use crate::{Answer, Engine, plain, refuse};
use cad_core::ids::DocId;
use cad_features::{Feature, Sketch};
use cad_model::Variables;
use cad_protocol::RpcError;
use cad_protocol::methods::sketch as ps;
use cad_protocol::sketch::{TemplateCopy, TemplateVariable};
use cad_words::engine::templates as words;
use std::path::Path;

/// `sketch.save_template`: the curves picked written as a template file, or
/// with no path kept in the part.
pub fn save(e: &mut Engine, p: ps::SaveTemplateParams) -> Answer {
    if let Some(path) = &p.path {
        clear(path)?;
    }
    let copy = made(e.doc(p.doc)?, &p)?;
    let variables = copy.variables.iter().map(|v| v.name.clone()).collect();
    let copy = match &p.path {
        Some(path) => {
            write(&copy, path)?;
            None
        }
        None => {
            let d = e.doc_mut(p.doc)?;
            Some(crate::part_templates::save(d, copy, &p.name)?)
        }
    };
    plain(ps::SaveTemplateResult {
        path: p.path,
        copy,
        variables,
    })
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Never over another file, saying so.
fn clear(path: &Path) -> Result<(), RpcError> {
    match path.exists() {
        true => Err(refuse(words::file_name_is_in_that_folder(file_name(path)))),
        false => Ok(()),
    }
}

/// The template the curves picked make, no file's and no part's yet.
fn made(d: &Doc, p: &ps::SaveTemplateParams) -> Result<TemplateCopy, RpcError> {
    let id = d.object_id(&p.sketch)?;
    let (state, _) =
        crate::sketch_model::read(d, id).ok_or_else(|| refuse(words::THAT_IS_NOT_A_SKETCH))?;
    let mut made = cad_sketch::template::extract(&state, &p.curves, p.origin).map_err(refuse)?;
    // the variables its dimensions follow, each with its value now as the
    // default a placed copy starts from
    let vars = d.model.doc.variables();
    let mut variables = vec![];
    for n in cad_sketch::template::names_used(&made, Variables::names_in) {
        let Some(v) = vars.get(&n) else {
            return Err(refuse(words::no_variable_is_called_n(&n)));
        };
        let text = if Variables::names_in(&v.text).is_empty() {
            v.text.clone()
        } else {
            let value = vars.evaluate(&v.text).map_err(|e| refuse(e.text()))?;
            format!("{value}")
        };
        variables.push(TemplateVariable { name: n, text });
    }
    // solved as it is kept, so it opens saying how defined it is
    cad_gcs::solve(&mut made);
    let tags = fresh_tags(made.geometry.len());
    Ok(TemplateCopy {
        name: p.name.clone(),
        state: made,
        variables,
        tags,
        ..Default::default()
    })
}

/// Tags for the `n` curves of a template just made, from a number no other
/// template starts at (the random end of an id), so a curve is never taken
/// for another template's.
fn fresh_tags(n: usize) -> Vec<u64> {
    let start = (uuid::Uuid::now_v7().as_u128() as u64 & 0xff_ffff_ffff) << 16;
    (1..=n as u64).map(|k| start + k).collect()
}

/// `copy` written as a template file of its own at `path`, never over
/// another file.
pub(crate) fn write(copy: &TemplateCopy, path: &Path) -> Result<(), RpcError> {
    clear(path)?;
    let file_name = file_name(path);
    let t = doc_of(DocId(0), &copy.name, copy)?;
    let stamp = uuid::Uuid::now_v7().to_string();
    let file =
        crate::files::to_file(&crate::files::Snapshot::of(&t, stamp, false)).map_err(refuse)?;
    if let Some(folder) = path.parent().filter(|f| !f.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder)
            .map_err(|err| refuse(words::file_name_could_not_be_written(&err, &file_name)))?;
    }
    cad_files::write(path, &file).map_err(|err| refuse(err.text()))?;
    Ok(())
}

/// `sketch.read_template`: a template file read into the copy a sketch keeps
/// of it, its one sketch solved and its variables; the document it was read
/// into is dropped, never one the engine has open.
pub fn read(_e: &mut Engine, p: ps::ReadTemplateParams) -> Answer {
    let file_name = file_name(&p.path);
    let f = cad_files::read(&p.path).map_err(|err| refuse(err.text()))?;
    if f.meta.kind != crate::files::TEMPLATE_KIND {
        return Err(refuse(words::file_name_is_not_a_sketch(&file_name)));
    }
    let (uid, stamp) = (f.meta.uid.clone(), f.meta.stamp.clone());
    let d = crate::files::from_file(DocId(0), f, &p.path).map_err(refuse)?;
    let copy = copy_of(&d).ok_or_else(|| refuse(words::file_name_holds_no_sketch(&file_name)))?;
    let name = p.path.file_stem().map(|n| n.to_string_lossy().into_owned());
    plain(TemplateCopy {
        name: name.unwrap_or(copy.name),
        uid,
        stamp,
        ..copy
    })
}

/// The template a template's document holds, of no file and no part; none
/// where it has no sketch.
pub(crate) fn copy_of(d: &Doc) -> Option<TemplateCopy> {
    let id = d.model.doc.objects().find(|o| o.data.is_sketch())?.id;
    let (state, _) = crate::sketch_model::read(d, id)?;
    let tags = crate::sketch_model::current(d, id)?.tags;
    let variables = d.model.doc.variables().list.iter();
    Some(TemplateCopy {
        name: d.label.clone(),
        // of an older file, which kept none
        tags: match tags.len() == state.geometry.len() {
            true => tags,
            false => vec![],
        },
        state,
        variables: variables
            .map(|v| TemplateVariable {
                name: v.name.clone(),
                text: v.text.clone(),
            })
            .collect(),
        ..Default::default()
    })
}

/// A template's document called `name`: `copy`'s sketch on the top plane and
/// its variables, nothing in its history (it opens as a file does, nothing
/// to undo).
pub(crate) fn doc_of(id: DocId, name: &str, copy: &TemplateCopy) -> Result<Doc, RpcError> {
    let state = copy.state.clone();
    let tags = match copy.tags.len() == state.geometry.len() {
        true => copy.tags.clone(),
        false => fresh_tags(state.geometry.len()),
    };
    let mut d = Doc::new(id, name);
    d.template = true;
    let support = ps::SketchSupport::BasePlane {
        plane: ps::BasePlane::Xy,
    };
    let (frame, on, on_plane) = crate::sketch_model::support(&d, &support, None)?;
    let support = serde_json::to_value(&support).unwrap_or_default();
    let at = d.at_bar();
    let exprs: Vec<(String, String)> = state
        .constraints
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            c.expression
                .clone()
                .map(|t| (format!("constraints.{i}"), t))
        })
        .collect();
    d.model.outside(|m| -> Result<(), RpcError> {
        for v in &copy.variables {
            m.set_variable(&v.name, Some(&v.text), None)
                .map_err(|e| refuse(e.0))?;
        }
        let sketch = m.add(
            "Sketch1",
            "Sketch1",
            Feature::Sketch(Sketch {
                on,
                on_plane,
                state,
                next_tag: tags.iter().max().map_or(1, |t| t + 1),
                tags,
                ..Sketch::new(frame, support)
            }),
            Some(at),
        );
        // its dimensions follow the variables, as a sketch's applied ops
        // bind them
        m.set(sketch, |o| o.bindings.exprs = exprs.into_iter().collect())
            .map_err(|e| refuse(e.text()))?;
        m.set_tip(Some(sketch));
        crate::sketch_model::rebase(m);
        Ok(())
    })?;
    let cancel = cad_occt::Cancel::default();
    d.rebuild(&cancel);
    Ok(d)
}

/// Why a template's document cannot be saved as one: it
/// holds one sketch, its reference planes and nothing more.
pub fn holds_not(d: &Doc) -> Option<cad_words::Text> {
    let mut sketches = 0;
    for o in d.model.doc.objects() {
        if o.data.is_sketch() {
            sketches += 1;
            // plain curves alone, as Save as Template takes them: a text or
            // a copy of a template in it, pasted or put in its place, is
            // refused however it came
            if let Some((state, _)) = crate::sketch_model::read(d, o.id)
                && let Some(e) = state.entities.first()
            {
                return Some(words::a_sketch_entity_template_holds_plain(e.name()));
            }
        } else if !o.data.is_datum() {
            return Some(words::a_sketch_entity_template_is_one(&o.label));
        }
    }
    match sketches {
        1 => None,
        0 => Some(words::A_SKETCH_ENTITY_TEMPLATE_IS_ONE_2.into()),
        _ => Some(words::A_SKETCH_ENTITY_TEMPLATE_IS_ONE_3.into()),
    }
}
