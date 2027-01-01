//! `configuration.*`: a document's configurations, each
//! change one undo step answering its new state (or joining the app's
//! open transaction).
//!
//! The list, what each variable is in each and what each leaves out are
//! the model's (`cad_model::Configurations`), and the document is
//! always the configuration showing. So nothing here builds a
//! configuration that is not showing: a change to another is a change to
//! the table alone, and showing one builds what differs from the one
//! before, the rebuild sharing every result the two have in common by its
//! fingerprint.

use crate::variables::{bound, in_step, in_step_apart, settle};
use crate::{Answer, Engine, plain, refuse};
use cad_core::document::ConfigurationStatus;
use cad_model::{ConfigurationError, ObjectId};
use cad_protocol::RpcError;
use cad_protocol::methods::configuration as pc;
use cad_words::engine::configurations as words;
use std::collections::BTreeMap;
use std::sync::Arc;

/// What a configuration was last built from, how it came out, and where
/// its results are.
#[derive(Clone)]
pub struct Kept {
    /// The fingerprint of the document as that configuration, before it
    /// was built (`Model::configuration_fresh`).
    pub fingerprint: u128,
    /// How many of its features failed.
    pub failed: usize,
    pub stored: Stored,
}

/// Every object's result as a configuration built.
pub type BuiltAs = BTreeMap<ObjectId, cad_model::Built<cad_features::Built>>;

/// Where a configuration's results are: what a save
/// writes of it, what showing it finds instead of building, and what
/// something using the part takes of it.
#[derive(Clone)]
pub enum Stored {
    /// Nowhere: how it stood is all that is known.
    None,
    /// Here, shared with the results cache: built or shown since the
    /// document was opened.
    Here(Arc<BuiltAs>),
    /// In the file at `path` as saved with `stamp`, not read: its bodies as
    /// the manifest lists them.
    File {
        path: std::path::PathBuf,
        stamp: String,
        bodies: Arc<Vec<cad_files::BodyEntry>>,
    },
}

/// How many configurations a document's state says the status of: each
/// costs a copy of the document and its bound fields, so a list of
/// thousands says it for those the table asks about.
pub(crate) const STATUSES: usize = 64;

/// How many objects of `doc` failed in the results as they stand.
fn failures(d: &crate::Doc, doc: &cad_model::Document<cad_features::Feature>) -> usize {
    doc.order()
        .iter()
        .filter(
            |id| matches!(d.results.get(**id).map(|b| &b.result), Some(Err(e)) if e.is_failure()),
        )
        .count()
}

/// After a rebuild of the document: the configuration showing is built as
/// the document now is. Nothing for a document with one configuration.
pub(crate) fn note_built(d: &mut crate::Doc, cancel: &cad_occt::Cancel) {
    let all = d.model.configurations();
    // an assembly builds nothing: how its configurations stand is not kept
    if !all.many() || cancel.is_cancelled() || d.assembly.is_some() {
        return;
    }
    let showing = all.showing;
    let Some(fresh) = d.model.configuration_fresh(None) else {
        return;
    };
    let failed = failures(d, &d.model.doc);
    let ids: Vec<_> = all.list.iter().map(|c| c.id).collect();
    d.built.retain(|id, _| ids.contains(id));
    let stored = Stored::Here(Arc::new(d.results.built.clone()));
    d.built.insert(
        showing,
        Kept {
            fingerprint: fresh.fingerprint(),
            failed,
            stored,
        },
    );
}

/// Each configuration that is not showing and stands built as the document
/// now is, for a save to keep.
pub(crate) fn to_save(d: &crate::Doc) -> Vec<crate::files::KeptConfiguration> {
    let all = d.model.configurations();
    if !all.many() {
        return vec![];
    }
    let mut out = vec![];
    for c in all.list.iter().filter(|c| c.id != all.showing) {
        let Some(kept) = d.built.get(&c.id) else {
            continue;
        };
        if matches!(kept.stored, Stored::None) {
            continue;
        }
        let Some(fresh) = d.model.configuration_fresh(Some(c.id)) else {
            continue;
        };
        if fresh.fingerprint() != kept.fingerprint {
            continue;
        }
        let from = match &kept.stored {
            Stored::None => continue,
            Stored::Here(built) => crate::files::KeptFrom::Built {
                doc: fresh,
                built: built.clone(),
                materials: c.materials.clone(),
            },
            Stored::File {
                path,
                stamp,
                bodies,
            } => crate::files::KeptFrom::File {
                path: path.clone(),
                stamp: stamp.clone(),
                bodies: bodies.clone(),
            },
        };
        out.push(crate::files::KeptConfiguration {
            id: c.id.0,
            name: c.name.clone(),
            fingerprint: kept.fingerprint,
            failed: kept.failed,
            from,
        });
    }
    out
}

/// After a save put its file at `path`: what it carried over unread is in
/// that file now, under its stamp; what it could not carry is nowhere.
pub(crate) fn saved(d: &mut crate::Doc, path: &std::path::Path, stamp: &str, kept: &[u64]) {
    for (id, k) in d.built.iter_mut() {
        if let Stored::File {
            path: at,
            stamp: of,
            ..
        } = &mut k.stored
        {
            if kept.contains(&id.0) {
                *at = path.to_owned();
                *of = stamp.to_owned();
            } else {
                k.stored = Stored::None;
            }
        }
    }
}

/// Before configuration `id` is shown: its results put where the rebuild
/// finds them, from where they are kept (read from the file now, if they
/// are there), so showing one that is built builds nothing.
pub(crate) fn warm(d: &mut crate::Doc, id: cad_core::ids::ConfigurationId) {
    let Some(kept) = d.built.get(&id).cloned() else {
        return;
    };
    match kept.stored {
        Stored::None => {}
        Stored::Here(built) => {
            for (object, b) in built.iter() {
                d.results.warm(*object, b);
            }
        }
        Stored::File { path, stamp, .. } => {
            let Ok(read) = cad_files::read_configuration(&path, id.0, Some(&stamp), &|n| {
                n.starts_with("features.")
            }) else {
                return;
            };
            let (Some(shapes), Some(index)) = (read.get("features.bin"), read.get("features.json"))
            else {
                return;
            };
            let Ok(results) = crate::files::read_features(shapes, &cad_files::Json(index.clone()))
            else {
                return;
            };
            for (object, fingerprint, built) in results {
                d.results.warm(
                    object,
                    &cad_model::Built {
                        fingerprint,
                        result: Ok(Arc::new(built)),
                        passed: None,
                    },
                );
            }
        }
    }
}

/// How configuration `id` stands, without building it.
pub(crate) fn status(d: &crate::Doc, id: cad_core::ids::ConfigurationId) -> ConfigurationStatus {
    // the one showing is the document, which is always built: read off
    // its results (a part just opened has built nothing and kept nothing)
    if d.model.configurations().showing == id {
        return if failures(d, &d.model.doc) > 0 {
            ConfigurationStatus::Fails
        } else {
            ConfigurationStatus::Built
        };
    }
    let Some(kept) = d.built.get(&id) else {
        return ConfigurationStatus::OutOfDate;
    };
    let now = d
        .model
        .configuration_fresh(Some(id))
        .map(|doc| doc.fingerprint());
    match now {
        Some(f) if f == kept.fingerprint && kept.failed > 0 => ConfigurationStatus::Fails,
        Some(f) if f == kept.fingerprint => ConfigurationStatus::Built,
        _ => ConfigurationStatus::OutOfDate,
    }
}

/// The document's configurations as its state lists them, the first
/// [`STATUSES`] with how they stand and what their properties come to.
pub(crate) fn listing(d: &crate::Doc) -> Vec<cad_core::document::Configuration> {
    let mut out = d.model.configurations().listing();
    let many = out.len() > 1;
    for c in out.iter_mut().take(STATUSES) {
        c.status = Some(status(d, c.id));
        if many {
            c.shown = d.model.doc.variables().property_values(Some(c.id));
        }
    }
    out
}

/// `configuration.build`: a configuration that is not showing built in a
/// copy of the document, into the document's results, so what it shares
/// with the one showing is not built again and showing it afterwards finds
/// everything kept. The document's own results are then put back, each one
/// kept by its fingerprint. Nothing of the document changes.
pub fn build(e: &mut Engine, p: pc::IdParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    // a merge has the app's step open all along, and nothing changes in it
    if d.merge.is_none() {
        d.no_session()?;
    }
    if d.assembly.is_some() {
        // itself it builds nothing: what it uses of its parts is built
        if d.model.configurations().get(p.id).is_none() {
            return Err(refuse(words::THAT_CONFIGURATION_IS_NO_LONGER_IN));
        }
        crate::assembly::build(e, p.doc, p.id);
        return plain(crate::tree::tree(e.doc(p.doc)?));
    }
    let all = d.model.configurations();
    if all.get(p.id).is_none() {
        return Err(refuse(words::THAT_CONFIGURATION_IS_NO_LONGER_IN));
    }
    if all.showing == p.id {
        d.rebuild(&cancel);
        return plain(crate::tree::tree(d));
    }
    // built as the document now is: nothing to do
    if status(d, p.id) != ConfigurationStatus::OutOfDate {
        return plain(crate::tree::tree(d));
    }
    let Some(fresh) = d.model.configuration_fresh(Some(p.id)) else {
        return Err(refuse(words::THAT_CONFIGURATION_IS_NO_LONGER_IN));
    };
    d.run_on(&fresh, &cancel, false, None);
    if !cancel.is_cancelled() {
        let failed = failures(d, &fresh);
        let stored = Stored::Here(Arc::new(d.results.built.clone()));
        d.built.insert(
            p.id,
            Kept {
                fingerprint: fresh.fingerprint(),
                failed,
                stored,
            },
        );
    }
    // the part as it shows again
    d.rebuild(&cancel);
    plain(crate::tree::tree(d))
}

/// The features that fail in configuration `id` as it was last built.
fn failing(d: &crate::Doc, id: cad_core::ids::ConfigurationId) -> Vec<pc::BakeFailure> {
    let said = |doc: &cad_model::Document<cad_features::Feature>,
                built: &BuiltAs|
     -> Vec<pc::BakeFailure> {
        doc.order()
            .iter()
            .filter_map(|o| {
                let why = match built.get(o).map(|b| &b.result) {
                    Some(Err(e)) if e.is_failure() => e.message.english(),
                    _ => return None,
                };
                let x = doc.get(*o)?;
                Some(pc::BakeFailure {
                    feature: cad_core::ids::ObjectName(x.name.clone()),
                    label: x.label.clone(),
                    message: why,
                })
            })
            .collect()
    };
    if d.model.configurations().showing == id {
        return said(&d.model.doc, &d.results.built);
    }
    match (
        d.model.configuration_fresh(Some(id)),
        d.built.get(&id).map(|k| &k.stored),
    ) {
        (Some(fresh), Some(Stored::Here(built))) => said(&fresh, built),
        _ => vec![],
    }
}

/// `configuration.bake`: one of a part's configurations built where it is
/// out of date and written to a file of its own, its bodies whole (none
/// shared with the one showing's), for whatever uses that configuration of
/// this save to read (`published::of_file_as`). One that fails is not
/// written. Nothing of the document changes.
pub fn bake(e: &mut Engine, p: pc::BakeParams) -> Answer {
    let cancel = e.cancel.clone();
    let showing = {
        let d = e.doc(p.doc)?;
        if d.assembly.is_some() {
            return Err(refuse(words::AN_ASSEMBLY_BUILDS_NOTHING_ITS_PARTS));
        }
        let all = d.model.configurations();
        if all.get(p.id).is_none() {
            return Err(refuse(words::THAT_CONFIGURATION_IS_NO_LONGER_IN));
        }
        all.showing == p.id
    };
    if !showing {
        // one that failed with how not at hand (kept in the file) is built
        // again to say which features and why
        let d = e.doc_mut(p.doc)?;
        if matches!(d.built.get(&p.id), Some(k) if k.failed > 0 && !matches!(k.stored, Stored::Here(_)))
        {
            d.built.remove(&p.id);
        }
        build(
            e,
            pc::IdParams {
                doc: p.doc,
                id: p.id,
            },
        )?;
    }
    if cancel.is_cancelled() {
        return Err(crate::fail(
            cad_protocol::envelope::ErrorCode::Stopped,
            cad_words::engine::lib::STOPPED,
        ));
    }
    let d = e.doc(p.doc)?;
    let failures = failing(d, p.id);
    if !failures.is_empty() || status(d, p.id) == ConfigurationStatus::Fails {
        return plain(pc::BakeResult {
            failures,
            bodies: 0,
        });
    }
    let all = d.model.configurations();
    let fingerprint = d
        .model
        .configuration_fresh(Some(p.id))
        .map(|doc| doc.fingerprint())
        .unwrap_or_default();
    let published = crate::published::of_doc_as(d, Some(p.id), None, true);
    let mut entries = BTreeMap::new();
    let mut bodies = vec![];
    let unwritten = |why: String| RpcError {
        data: Some(serde_json::json!({ "raw": why })),
        ..RpcError::new(
            cad_protocol::envelope::ErrorCode::KernelError,
            words::THE_CONFIGURATION_COULD_NOT_BE_WRITTEN,
        )
    };
    for b in &published.bodies {
        let name = b.name.0.clone();
        entries.insert(
            format!("{name}.bin"),
            b.shape
                .shape
                .to_binary()
                .map_err(|e| unwritten(e.to_string()))?,
        );
        entries.insert(format!("{name}.ids"), crate::files::ids_json(&b.shape));
        if let Some(flat) = &b.flat {
            entries.insert(format!("{name}.flat"), cad_files::Json::of(&**flat).0);
        }
        bodies.push(cad_files::BodyEntry {
            id: b.id,
            name,
            label: b.label.clone(),
            kind: b.kind.clone(),
            version: b.version.clone(),
            from: b.from.as_ref().map(|n| n.0.clone()),
            material: b.material.clone(),
            finish: b.finish.clone(),
        });
    }
    let count = bodies.len() as u32;
    let file = cad_files::CadFile {
        roles: Some(crate::published::roles_written(&published.roles)),
        meta: cad_files::Meta {
            format: cad_files::FORMAT,
            engine: format!("{} {}", crate::NAME, cad_brand::VERSION),
            uid: d.uid.clone(),
            kind: "baked".into(),
            // the save it is of: read only beside that very file
            stamp: d.stamp.clone().unwrap_or_default(),
            geometry: Some(cad_features::GEOMETRY_ENGINE),
        },
        document: cad_files::Json::of(&serde_json::Value::Null),
        results: vec![],
        features: None,
        app: BTreeMap::new(),
        thumbnail: None,
        files: BTreeMap::new(),
        configurations: vec![cad_files::ConfigurationResults {
            id: p.id.0,
            name: all.get(p.id).map(|c| c.name.clone()).unwrap_or_default(),
            default: all.default == p.id,
            showing: false,
            fingerprint: format!("{fingerprint:032x}"),
            failed: 0,
            bodies,
            entries: Some(entries),
            properties: d.model.doc.variables().property_values(Some(p.id)),
            numbers: crate::body_numbers::numbers_as(d, Some(p.id)),
            display_only: all.get(p.id).is_some_and(|c| c.display_only),
            interface: crate::interface::written(&published.interface),
            holes: serde_json::to_value(&published.holes).unwrap_or_default(),
        }],
        properties: Default::default(),
        numbers: Default::default(),
        body_checks: None,
        interface: Default::default(),
        holes: Default::default(),
        script: None,
        inside: Default::default(),
    };
    cad_files::write(&p.path, &file).map_err(|e| unwritten(e.to_string()))?;
    plain(pc::BakeResult {
        failures: vec![],
        bodies: count,
    })
}

/// `configuration.mesh`: a part's bodies as one of its
/// configurations, meshed whole, named by their lasting ids, each with its
/// material there and its own finish: what the app draws the default
/// configuration's thumbnail from while another shows. One that is not
/// showing comes as `part.result` takes it (kept here, in the file, else
/// built apart), so nothing of the document changes; each body's mesh is
/// kept by its version, as a component's is. An assembly's bodies are its
/// components', each with its component's name, those hidden there too: which
/// show is a display state's to say.
pub fn mesh(e: &mut Engine, p: pc::MeshParams) -> Answer {
    let d = e.doc(p.doc)?;
    let all = d.model.configurations();
    if all.many() && all.get(p.id).is_none() {
        return Err(refuse(words::THAT_CONFIGURATION_IS_NO_LONGER_IN));
    }
    if d.assembly.is_some() {
        // solved as it in a copy, as a drawing shows it
        let reads = crate::algo::Reads::of(e);
        let apart = crate::assembly::apart_as(&e.docs, &reads, d, p.id);
        let (linear, fineness) = (p.linear_deflection, p.fineness);
        return match apart {
            Some(copy) => {
                let published = crate::published::of_doc(&copy);
                meshed(e, Ok(&copy), published, linear, fineness)
            }
            None => {
                let published = crate::published::of_doc(d);
                meshed(e, Err(p.doc), published, linear, fineness)
            }
        };
    }
    let published = crate::published::of_doc_as(d, Some(p.id), None, false);
    meshed(e, Err(p.doc), published, p.linear_deflection, p.fineness)
}

/// A part no tab has (`merge.look`) meshed whole as it is built, as
/// [`mesh`] is.
pub(crate) fn mesh_apart(
    e: &mut Engine,
    d: &crate::doc::Doc,
    linear: f64,
    fineness: Option<cad_protocol::methods::shape::Fineness>,
) -> Answer {
    let mut published = crate::published::of_doc(d);
    if d.assembly.is_some() {
        // as its tab draws it, without what is hidden
        let shown = crate::assembly::merged::bodies_shown(d);
        published
            .bodies
            .retain(|b| shown.contains_key(&crate::assembly::mesh_body(b)));
    }
    meshed(e, Ok(d), published, linear, fineness)
}

/// `published`, the bodies of a document: one given, or the engine's own by
/// its id.
fn meshed(
    e: &mut Engine,
    of: Result<&crate::doc::Doc, cad_core::ids::DocId>,
    published: crate::published::Published,
    linear: f64,
    fineness: Option<cad_protocol::methods::shape::Fineness>,
) -> Answer {
    if linear <= 0.0 || !linear.is_finite() {
        return Err(refuse(words::A_MESH_NEEDS_A_DEFLECTION_OVER));
    }
    let cancel = e.cancel.clone();
    let fine = crate::shapes::fineness_of(linear, fineness);
    let keyed: Vec<(crate::shapes::MeshKey, &cad_topo::NamedShape)> = {
        let d = match of {
            Ok(d) => d,
            Err(id) => e.doc(id)?,
        };
        let key = |b| crate::shapes::published_key(e, d, b, fine);
        (published.bodies.iter())
            .map(|b| (key(b), &b.shape))
            .collect()
    };
    let meshes = crate::shapes::meshes_for(e, keyed.into_iter(), fine, &cancel)?;
    let d = match of {
        Ok(d) => d,
        Err(id) => e.doc(id)?,
    };
    // an assembly's bodies by a name of each its own: two uses of one part
    // have the same bodies
    let of = crate::assembly::merged::bodies_of(d);
    let name = |b: &crate::published::PublishedBody| match d.assembly {
        Some(_) => crate::assembly::mesh_body(b),
        None => b.name.clone(),
    };
    let whole: Vec<crate::shapes::WholeMesh<'_>> = published
        .bodies
        .iter()
        .zip(&meshes)
        .map(|(b, m)| crate::shapes::WholeMesh {
            body: Some(name(b)),
            mesh: m,
            // a configuration not showing: nothing opens on it
            opens: vec![],
        })
        .collect();
    let (mut result, attachments) = crate::shapes::whole_answer(d, &whole);
    // whose each edge is: a body left out of a picture takes its edges with it
    result.bodies = whole.iter().map(|w| w.elements()).collect();
    let bodies = published
        .bodies
        .iter()
        .map(|b| pc::MeshBody {
            component: of.get(&name(b)).cloned(),
            id: name(b),
            label: b.label.clone(),
            material: b.material.clone(),
            finish: b.finish.clone(),
            from: b.from.clone(),
        })
        .collect();
    Ok((
        serde_json::json!(pc::MeshResult {
            lines: crate::algo::lines_of(d),
            mesh: result,
            bodies
        }),
        attachments,
    ))
}

fn no(e: ConfigurationError) -> RpcError {
    refuse(e.0)
}

pub fn add(e: &mut Engine, p: pc::AddParams) -> Answer {
    let doc = p.doc;
    let was = e.doc(doc)?.model.configurations().showing().map(|c| c.id);
    let answer = in_step(e, doc, "Add Configuration", |d, _| {
        d.model.add_configuration(&p.name).map(|_| ()).map_err(no)
    })?;
    // the one it is a copy of was showing, built as the document is: it
    // stands as its copy does (the first made names that one `Default`)
    let d = e.doc_mut(doc)?;
    let all = d.model.configurations();
    let source = was.unwrap_or(all.default);
    if let Some(kept) = d.built.get(&all.showing).cloned() {
        d.built.insert(source, kept);
    }
    let _ = answer;
    plain(crate::tree::tree(d))
}

pub fn rename(e: &mut Engine, p: pc::RenameParams) -> Answer {
    in_step(e, p.doc, "Rename Configuration", |d, _| {
        d.model.rename_configuration(p.id, &p.name).map_err(no)
    })
}

pub fn delete(e: &mut Engine, p: pc::IdParams) -> Answer {
    let reads = crate::algo::Reads::of(e);
    in_step_apart(e, p.doc, "Delete Configuration", |d, docs, cancel| {
        let before = bound(d);
        let was = d.model.configurations().showing;
        let followed = d.model.delete_configuration(p.id).map_err(no)?;
        apply_materials(&mut d.model);
        settle(d, cancel, &before, &followed.changed);
        if was == p.id {
            crate::assembly::follow_configuration(docs, &reads, d, &before);
        }
        Ok(())
    })
}

pub fn set_default(e: &mut Engine, p: pc::IdParams) -> Answer {
    in_step(e, p.doc, "Set Default Configuration", |d, _| {
        d.model.set_default_configuration(p.id).map_err(no)
    })
}

/// A configuration made to show something, or a product again: nothing builds.
pub fn set_display_only(e: &mut Engine, p: pc::DisplayOnlyParams) -> Answer {
    let step = if p.display_only {
        "Mark Display Only"
    } else {
        "Unmark Display Only"
    };
    in_step(e, p.doc, step, |d, _| {
        d.model
            .set_configuration_display_only(p.id, p.display_only)
            .map_err(no)
    })
}

pub fn move_to(e: &mut Engine, p: pc::MoveParams) -> Answer {
    in_step(e, p.doc, "Move Configuration", |d, _| {
        d.model.move_configuration(p.id, p.to).map_err(no)
    })
}

/// The step's name is the one the app counts as what shows
/// (`part_state::SHOWN_STEPS`): looking at another configuration is no
/// change to the part.
pub const SHOW: &str = "Show Configuration";

pub fn show(e: &mut Engine, p: pc::IdParams) -> Answer {
    if e.doc(p.doc)?.model.configurations().showing == p.id {
        return plain(crate::tree::tree(e.doc(p.doc)?));
    }
    warm(e.doc_mut(p.doc)?, p.id);
    crate::assembly::build_used(e, p.doc, Some(p.id));
    let reads = crate::algo::Reads::of(e);
    in_step_apart(e, p.doc, SHOW, |d, docs, cancel| {
        let before = bound(d);
        let followed = d.model.show_configuration(p.id).map_err(no)?;
        apply_materials(&mut d.model);
        settle(d, cancel, &before, &followed.changed);
        crate::assembly::follow_configuration(docs, &reads, d, &before);
        Ok(())
    })
}

/// A configuration's own value of a property the document defines (or
/// its `title`), checked by the property's kind.
pub fn set_property(e: &mut Engine, p: pc::SetPropertyParams) -> Answer {
    in_step(e, p.doc, "Edit Configuration Properties", |d, _| {
        d.model
            .set_configuration_property(p.id, p.property.trim(), &p.value)
            .map_err(no)
    })
}

/// A variable made to vary where there is one configuration makes the second,
/// in the same undo step.
pub fn vary(e: &mut Engine, p: pc::VaryParams) -> Answer {
    let step = if p.varies {
        "Vary by Configuration"
    } else {
        "Same in Every Configuration"
    };
    let mut made = None;
    in_step(e, p.doc, step, |d, _| {
        if p.varies {
            made = d.model.second_configuration().map_err(no)?;
        }
        d.model
            .vary_variable(p.variable.trim(), p.varies)
            .map_err(no)
    })?;
    // the one made is built as the one it is a copy of is
    let d = e.doc_mut(p.doc)?;
    let showing = d.model.configurations().showing;
    if let Some(id) = made
        && let Some(kept) = d.built.get(&showing).cloned()
    {
        d.built.insert(id, kept);
    }
    plain(crate::tree::tree(d))
}

pub fn set_value(e: &mut Engine, p: pc::SetValueParams) -> Answer {
    let reads = crate::algo::Reads::of(e);
    in_step_apart(e, p.doc, "Edit Variable", |d, docs, cancel| {
        let before = bound(d);
        let followed = d
            .model
            .set_configuration_value(p.id, p.variable.trim(), &p.expression)
            .map_err(no)?;
        settle(d, cancel, &before, &followed.changed);
        // a component's arguments that followed: its new set, and no two
        // sets of one part at one part number in that configuration either
        crate::assembly::follow_arguments(docs, &reads, d, &before, !followed.changed.is_empty())
    })
}

pub fn leave_out(e: &mut Engine, p: pc::LeaveOutParams) -> Answer {
    if p.features.is_empty() {
        return Err(refuse(words::WHICH_FEATURES));
    }
    let step = if p.left_out { "Suppress" } else { "Unsuppress" };
    in_step(e, p.doc, step, |d, _| {
        let mut ids: Vec<ObjectId> = vec![];
        for name in &p.features {
            if crate::features::is_own(name) {
                return Err(refuse(words::THE_STANDARD_PLANES_AXES_AND_ORIGIN));
            }
            let id = d.object_id(name)?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        // the step's rebuild builds what changed in the one showing
        let changed = d.model.leave_out(p.id, &ids, p.left_out).map_err(no)?;
        // an assembly's components and mates: solved without them
        if d.assembly.is_some() && !changed.is_empty() {
            crate::assembly::solve(d, false);
        }
        Ok(())
    })
}

/// Each body whose material varies takes the one the configuration
/// showing says, in the open step: after another is
/// shown, or one is deleted and the default shows in its place.
pub(crate) fn apply_materials(m: &mut cad_model::Model<cad_features::Feature>) {
    let here: Vec<(ObjectId, Option<String>)> = m
        .configurations()
        .showing()
        .map(|c| c.materials.iter().map(|(b, x)| (*b, x.clone())).collect())
        .unwrap_or_default();
    for (body, material) in here {
        crate::bodies::set_material(m, body, material);
    }
}

/// Every material the configurations give a body, or the part itself, each
/// once: the app keeps what the ones not showing use as it
/// was, in the part and in its file, by this alone.
pub fn materials_named(d: &crate::Doc) -> Vec<String> {
    let all = &d.model.configurations().list;
    let named: std::collections::BTreeSet<&String> = all
        .iter()
        .flat_map(|c| c.materials.values().flatten())
        .collect();
    named.into_iter().cloned().collect()
}

/// The body whose lasting id is named `name` (`Body::id`): one of the
/// part's at the bar, or one whose material already varies (its feature
/// may be left out of the configuration showing).
fn body_named(d: &crate::Doc, name: &cad_core::ids::ObjectName) -> Result<ObjectId, RpcError> {
    // the part itself
    if name.as_str() == crate::doc::PART {
        return Ok(crate::bodies::PART_KEY);
    }
    let doc = &d.model.doc;
    let at_bar: Vec<ObjectId> = d
        .bodies(crate::part::Upto::Bar)
        .iter()
        .map(|b| b.id)
        .collect();
    let varying = d
        .model
        .configurations()
        .list
        .first()
        .map(|c| {
            c.materials
                .keys()
                .copied()
                .filter(|b| !crate::bodies::maker_gone(doc, *b))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    at_bar
        .into_iter()
        .chain(varying)
        .find(|id| &crate::part::body_id_name(doc, *id) == name)
        .ok_or_else(|| refuse(words::THAT_BODY_IS_NO_LONGER_IN))
}

pub fn vary_material(e: &mut Engine, p: pc::VaryMaterialParams) -> Answer {
    let d = e.doc(p.doc)?;
    let body = body_named(d, &p.body)?;
    let now = crate::bodies::own_material(&d.model.doc, body);
    let step = if p.varies {
        "Vary by Configuration"
    } else {
        "Same in Every Configuration"
    };
    in_step(e, p.doc, step, |d, _| {
        d.model
            .vary_material(body, now.as_deref(), p.varies)
            .map_err(no)
    })
}

pub fn set_material(e: &mut Engine, p: pc::SetMaterialParams) -> Answer {
    let d = e.doc(p.doc)?;
    let body = body_named(d, &p.body)?;
    let now = crate::bodies::own_material(&d.model.doc, body);
    // as `part.set_bodies` names a material applied or taken away
    let step = match (&p.step, &p.material) {
        (Some(s), _) => s.as_str().to_owned(),
        (None, Some(m)) => format!("Apply {m}"),
        (None, None) => "Remove Material".to_owned(),
    };
    in_step(e, p.doc, &step, |d, _| {
        let showing = d
            .model
            .set_configuration_material(p.id, body, p.material.as_deref(), now.as_deref())
            .map_err(no)?;
        if showing {
            crate::bodies::set_material(&mut d.model, body, p.material.clone());
        }
        Ok(())
    })
}

/// The table: what varies, in each configuration asked for.
pub fn table(e: &mut Engine, p: pc::TableParams) -> Answer {
    let d = e.doc(p.doc)?;
    let vars = d.model.doc.variables();
    let all = &vars.configurations;
    let ids = if p.configurations.is_empty() {
        all.list.iter().map(|c| c.id).collect()
    } else {
        p.configurations
    };
    let mut out = pc::Table {
        configurations: ids.clone(),
        // an assembly's stand as the parts they use do
        statuses: if d.assembly.is_some() {
            let said = crate::assembly::statuses(d);
            ids.iter()
                .map(|id| {
                    said.get(id)
                        .copied()
                        .unwrap_or(ConfigurationStatus::OutOfDate)
                })
                .collect()
        } else {
            ids.iter().map(|id| status(d, *id)).collect()
        },
        ..Default::default()
    };
    let varied: Vec<&str> = vars
        .list
        .iter()
        .map(|v| v.name.as_str())
        .filter(|n| all.varies(n))
        .collect();
    out.variables = varied
        .iter()
        .map(|n| pc::VariableRow {
            name: (*n).to_owned(),
            cells: Vec::with_capacity(ids.len()),
        })
        .collect();
    let mut left: std::collections::BTreeSet<ObjectId> = Default::default();
    for id in &ids {
        let Some(c) = all.get(*id) else {
            return Err(refuse(words::THAT_CONFIGURATION_IS_NO_LONGER_IN));
        };
        left.extend(c.left_out.iter().copied());
        // each variable worked out once in this configuration
        let there = vars.in_configuration(*id).unwrap_or_else(|| vars.clone());
        let values = if varied.is_empty() {
            Default::default()
        } else {
            there.values()
        };
        for row in &mut out.variables {
            let (value, error) = match values.get(&row.name) {
                Some(Ok(v)) => (*v, None),
                Some(Err(e)) => (0.0, Some(e.text())),
                None => (0.0, None),
            };
            row.cells.push(pc::Cell {
                expression: c.values.get(&row.name).cloned().unwrap_or_default(),
                value,
                error,
            });
        }
    }
    // a feature some configuration leaves out, whichever were asked for:
    // a row does not come and go as the table scrolls
    for c in &all.list {
        left.extend(c.left_out.iter().copied());
    }
    for o in d.model.doc.order() {
        if !left.contains(o) {
            continue;
        }
        let Some(x) = d.model.doc.get(*o) else {
            continue;
        };
        out.features.push(pc::FeatureRow {
            name: cad_core::ids::ObjectName(x.name.clone()),
            // a component as its row names it
            label: match &x.data {
                cad_features::Feature::Component(c) => {
                    format!("{}<{}>", x.label, c.instance)
                }
                _ => x.label.clone(),
            },
            left_out: ids
                .iter()
                .map(|id| all.get(*id).is_some_and(|c| c.left_out.contains(o)))
                .collect(),
        });
    }
    // each body whose material varies, by its lasting id; one whose feature
    // was deleted before that forgot it is no row
    let bodies: Vec<ObjectId> = all
        .list
        .first()
        .map(|c| {
            c.materials
                .keys()
                .copied()
                .filter(|b| !crate::bodies::maker_gone(&d.model.doc, *b))
                .collect()
        })
        .unwrap_or_default();
    let at_bar = d.bodies(crate::part::Upto::Bar);
    let namer = crate::bodies::Namer::new(d);
    // the part's first: the table's first material column
    let mut bodies = bodies;
    bodies.sort_by_key(|b| *b != crate::bodies::PART_KEY);
    for body in bodies {
        let part = body == crate::bodies::PART_KEY;
        let label = match at_bar.get(body) {
            _ if part => d.label.clone(),
            Some(b) => namer.label(b),
            // its feature is left out of the configuration showing
            None => crate::part::body_id_name(&d.model.doc, body).0,
        };
        out.materials.push(pc::MaterialRow {
            body: if part {
                cad_core::ids::ObjectName(crate::doc::PART.into())
            } else {
                crate::part::body_id_name(&d.model.doc, body)
            },
            label,
            cells: ids
                .iter()
                .map(|id| {
                    all.get(*id)
                        .and_then(|c| c.materials.get(&body).cloned().flatten())
                })
                .collect(),
        });
    }
    out.uses = crate::assembly::use_rows(d, &ids);
    out.properties = property_rows(vars, &ids);
    // a part's: an assembly's components are parts already
    if d.assembly.is_none() {
        out.bodies = crate::body_numbers::rows(d, &ids);
    }
    plain(out)
}

/// The table's rows of properties: every one the document defines, in its
/// order, then a `title` some configuration has of its own (the
/// protocol's, which nothing in the app sets).
pub(crate) fn property_rows(
    vars: &cad_model::Variables,
    ids: &[cad_core::ids::ConfigurationId],
) -> Vec<pc::PropertyRow> {
    let all = &vars.configurations;
    let mut out: Vec<pc::PropertyRow> = vars
        .properties
        .list()
        .iter()
        .map(|p| pc::PropertyRow {
            property: p.key.clone(),
            cells: Vec::with_capacity(ids.len()),
            shown: Vec::with_capacity(ids.len()),
        })
        .collect();
    // each configuration's variables worked out once for all its texts
    for id in ids {
        for (row, here) in out.iter_mut().zip(vars.properties_in(Some(*id))) {
            row.cells
                .push(if here.own { here.value } else { String::new() });
            row.shown.push(here.shown);
        }
    }
    if all.list.iter().any(|c| c.properties.contains_key("title")) {
        let cells: Vec<String> = ids
            .iter()
            .map(|id| {
                all.get(*id)
                    .and_then(|c| c.properties.get("title").cloned())
                    .unwrap_or_default()
            })
            .collect();
        out.push(pc::PropertyRow {
            property: "title".into(),
            shown: cells.clone(),
            cells,
        });
    }
    out
}
