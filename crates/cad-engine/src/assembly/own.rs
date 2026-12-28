//! The parts and sub-assemblies an assembly keeps in its own file (virtual
//! ones), as the user makes, names and moves them: New Part
//! in the assembly, Make Virtual, Save to Its Own File. How they are kept is
//! `crate::inside`'s; Make Sub-assembly, which makes one of components, is
//! `sub`'s.
//!
//! Each is one undo step on the assembly. The files are never undone: one a
//! step made stays in the assembly's folder until it closes, so Redo finds it,
//! and one saved out stays where the user put it. Undo and Redo take what was
//! changed in one with it, as its own file would ([`carry`]).

use super::sub::{in_place, named};
use super::*;
use crate::inside;
use cad_files::AsNew;
use cad_words::Text;

/// The links of `d` that name one of its own parts where it no longer lies
/// (replayed from a journal, which names the folder of the engine before),
/// made to name it where it does.
pub(super) fn settle(d: &mut Doc) {
    let Some(own) = d.inside.clone() else {
        return;
    };
    let moved: Vec<(ObjectId, PathBuf)> = components(d)
        .filter_map(|(id, c)| {
            let path = c.part.path.as_deref()?;
            if !asm::kept_inside(path) || path.parent() == Some(own.path()) {
                return None;
            }
            let at = own.path().join(path.file_name()?);
            at.is_file().then_some((id, at))
        })
        .collect();
    if moved.is_empty() {
        return;
    }
    d.model.outside(|m| {
        for (id, at) in moved {
            let _ = m.set(id, |o| {
                if let Feature::Component(c) = &mut o.data {
                    c.part.path = Some(at);
                }
            });
        }
    });
}

/// `assembly.new_inside`: a blank part, kept in the assembly's file, put in it
/// at its origin and fixed there: it is drawn in place, on what is round it.
pub fn new_part(e: &mut Engine, p: pa::NewInsideParams) -> Answer {
    let name = p.name.trim().to_owned();
    if name.is_empty() {
        return Err(refuse(words::GIVE_THE_PART_A_NAME));
    }
    in_place(e, p.doc, "New Part", p.library_step, |d, _, _| {
        let mut part = Doc::new(DocId(0), &name);
        part.data = named(&p.data, &name);
        let path = inside::folder_of(d).file(&part.uid, false);
        crate::files::write_apart(&part, &path).map_err(refuse)?;
        let made = fresh_name(d, &name, "Component");
        let at = d.model.doc.order().len();
        d.model.add(
            &made,
            &name,
            Feature::Component(Component {
                part: PartLink {
                    label: name.clone(),
                    path: Some(path),
                    uid: Some(part.uid.clone()),
                    ..Default::default()
                },
                instance: 1,
                placement: Placement::default(),
                fixed: true,
                hidden: vec![],
                mesh: Default::default(),
                pattern: None,
                body: None,
                kept: None,
            }),
            Some(at),
        );
        Ok(vec![ObjectName(made)])
    })
}

/// The components that use the document at `path`.
fn uses(d: &Doc, path: &Path) -> Vec<ObjectId> {
    components(d)
        .filter(|(_, c)| c.part.path.as_deref() == Some(path))
        .map(|(id, _)| id)
        .collect()
}

/// Points each of `ids` at the document at `to`, `uid`, called `label`: a name
/// the user gave a component stays.
fn point(d: &mut Doc, ids: &[ObjectId], to: &Path, uid: &str, label: &str) -> Result<(), RpcError> {
    for id in ids {
        d.model
            .set(*id, |o| {
                if let Feature::Component(c) = &mut o.data {
                    if o.label == c.part.label {
                        o.label = label.to_owned();
                    }
                    c.part.label = label.to_owned();
                    c.part.path = Some(to.to_owned());
                    c.part.uid = Some(uid.to_owned());
                }
            })
            .map_err(|e| refuse(e.text()))?;
    }
    Ok(())
}

/// `sections` as [`AsNew`] takes them: null takes one out.
fn sections(
    data: &BTreeMap<String, serde_json::Value>,
) -> BTreeMap<String, Option<serde_json::Value>> {
    data.iter()
        .map(|(k, v)| (k.clone(), (!v.is_null()).then(|| v.clone())))
        .collect()
}

/// `assembly.save_out` (Save to Its Own File): one of the assembly's own
/// written at `to` as a file of its own, every use of it here that file's.
/// One open in a tab was saved there by its own engine already: its file of
/// that uid is there, and only the uses change.
pub fn save_out(e: &mut Engine, p: pa::SaveOutParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    if !inside::is_own(d, Some(&p.path)) || uses(d, &p.path).is_empty() {
        return Err(refuse(words::IT_IS_NOT_KEPT_IN_THIS));
    }
    let to = absolute(&p.to);
    if d.path.as_deref().is_some_and(|at| same_file(at, &to)) {
        return Err(refuse(words::THAT_IS_THE_ASSEMBLYS_OWN_FILE));
    }
    let label = to
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let there = cad_files::read_meta(&to).is_ok_and(|(m, _)| m.uid == p.uid);
    if !there {
        let new = AsNew {
            uid: &p.uid,
            label: Some(&label),
            sections: &sections(&p.data),
        };
        inside::copy_to(&p.path, &to, Some(&new)).map_err(refuse)?;
    }
    in_place(e, p.doc, "Save to Its Own File", None, |d, _, _| {
        let ids = uses(d, &p.path);
        point(d, &ids, &to, &p.uid, &label)?;
        Ok(ids.first().map(|id| name_of(d, *id)).into_iter().collect())
    })
}

/// `assembly.take_in` (Make Virtual): what a component is, copied into the
/// assembly's own file, every use of it here that copy. Its file stays as it
/// is, and nothing links the two.
pub fn take_in(e: &mut Engine, p: pa::TakeInParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    let id = component_id(d, &p.component).ok_or_else(gone)?;
    let Some(Feature::Component(c)) = d.model.doc.get(id).map(|o| &o.data) else {
        return Err(gone());
    };
    let link = c.part.clone();
    let from = link
        .path
        .clone()
        .filter(|p| p.is_file())
        .ok_or_else(|| refuse(words::label_is_missing(&link.label)))?;
    if inside::is_own(d, Some(&from)) {
        return Err(refuse(words::IT_IS_KEPT_IN_THIS_ASSEMBLY));
    }
    if algo_file(&from).is_some() {
        return Err(refuse(words::AN_ALGORITHMIC_PART_KEEPS_ITS_FILE));
    }
    let (meta, _) = cad_files::read_meta(&from).map_err(|e| refuse(e.text()))?;
    let assembly = meta.kind == "assembly";
    let uid = uuid::Uuid::now_v7().to_string();
    let label = link.label.clone();
    in_place(e, p.doc, "Make Virtual", None, |d, _, _| {
        let to = inside::folder_of(d).file(&uid, assembly);
        let new = AsNew {
            uid: &uid,
            label: Some(&label),
            sections: &sections(&named(&p.data, &label)),
        };
        inside::copy_to(&from, &to, Some(&new)).map_err(refuse)?;
        let ids: Vec<ObjectId> = components(d)
            .filter(|(_, x)| same_part(&x.part, &link))
            .map(|(id, _)| id)
            .collect();
        point(d, &ids, &to, &uid, &label)?;
        Ok(vec![p.component.clone()])
    })
}

/// `assembly.rename_inside`: one of the assembly's own called something else,
/// in its document and wherever the assembly names it.
pub fn rename(e: &mut Engine, p: pa::RenameInsideParams) -> Answer {
    let name = p.name.trim().to_owned();
    if name.is_empty() {
        return Err(refuse(words::GIVE_THE_PART_A_NAME));
    }
    let d = asm_of(e, p.doc)?;
    if !inside::is_own(d, Some(&p.path)) {
        return Err(refuse(words::IT_IS_NOT_KEPT_IN_THIS));
    }
    let uid = call(&p.path, &name).map_err(refuse)?;
    in_place(e, p.doc, "Rename", None, |d, _, _| {
        called(d, &p.path, &name);
        let ids = uses(d, &p.path);
        point(d, &ids, &p.path, &uid, &name)?;
        Ok(vec![])
    })
}

/// Writes `name` in the document at `path`; its uid.
fn call(path: &Path, name: &str) -> Result<String, Text> {
    let bytes = std::fs::read(path).map_err(cad_files::said)?;
    let meta = cad_files::meta_of(&bytes)?;
    let file = cad_files::bodies_and_section(&bytes, "file").and_then(|(_, s)| s);
    let data = named(
        &file.map(|f| ("file".to_owned(), f)).into_iter().collect(),
        name,
    );
    let new = AsNew {
        uid: &meta.uid,
        label: Some(name),
        sections: &sections(&data),
    };
    inside::copy_to(path, path, Some(&new))?;
    Ok(meta.uid)
}

/// What `d` holds of the document at `path`, called `name` now: it is the same
/// save of it, so nothing reads it again.
fn called(d: &mut Doc, path: &Path, name: &str) {
    let held: Vec<Arc<Published>> = state(d)
        .parts
        .values()
        .filter(|h| h.path.as_deref() == Some(path))
        .cloned()
        .collect();
    for h in held {
        let mut h = (*h).clone();
        h.label = name.to_owned();
        state_mut(d).put(link_of(&h).key(), Arc::new(h));
    }
    for sub in state_mut(d).subs.values_mut() {
        if sub.path.as_deref() == Some(path) {
            sub.label = name.to_owned();
            sub.data = named(&sub.data, name);
        }
    }
}

/// The assembly's own documents it uses, each with what it calls it.
pub type Used = BTreeMap<PathBuf, String>;

pub fn used(d: &Doc) -> Used {
    components(d)
        .filter(|(_, c)| inside::is_own(d, c.part.path.as_deref()))
        .filter_map(|(_, c)| Some((c.part.path.clone()?, c.part.label.clone())))
        .collect()
}

/// After an Undo or a Redo, `before` what `d` used of its own until then: Make
/// and Dissolve Sub-assembly put a part of the assembly's own in the
/// sub-assembly's file or take it out, and a step back finds it as it was then.
/// What was changed in it since goes with it, as it would were it a file of its
/// own; and one whose rename this took back or did again has its name.
pub fn carry(d: &mut Doc, before: &Used) {
    let now = used(d);
    let said = |r: Result<(), Text>| {
        if let Err(e) = r {
            log::warn!("a virtual part was not brought up to date by an undo: {e}");
        }
    };
    let gone: Vec<&PathBuf> = before.keys().filter(|p| !now.contains_key(*p)).collect();
    let came: Vec<&PathBuf> = now.keys().filter(|p| !before.contains_key(*p)).collect();
    for sub in gone.iter().filter(|p| asm_file(p)) {
        said(inside::out_of(sub, &came));
    }
    for sub in came.iter().filter(|p| asm_file(p)) {
        said(inside::into(sub, &gone));
    }
    for (path, name) in &now {
        if before.get(path).is_some_and(|was| was != name) {
            said(call(path, name).map(|_| ()));
            called(d, path, name);
        }
    }
}

/// `assembly.relink`: the sub-assemblies `d` keeps in its own file, and those
/// kept in them, read each of `files` where it is now. Their files are changed
/// in place, as a save of one's own tab changes it, and never undone.
pub fn relink(e: &mut Engine, p: pa::RelinkParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    let subs: Vec<PathBuf> = used(d).into_keys().filter(|p| asm_file(p)).collect();
    let files = p.files.into_iter().collect();
    let change = |v: &mut serde_json::Value| cad_files::paths::moved(v, &files);
    for sub in subs {
        let was = std::fs::read(&sub).map_err(|e| refuse(cad_files::said(e)))?;
        let now = cad_files::relinked(&was, &change, None).map_err(refuse)?;
        if now != was {
            inside::write(&sub, &now).map_err(refuse)?;
            let d = e.doc_mut(p.doc)?;
            // its save's stamp is as it was: read again all the same
            let read = state_mut(d).subs.values_mut();
            read.filter(|s| s.path.as_ref() == Some(&sub))
                .for_each(|s| s.stamp = None);
            close_held(d, &Some(sub), &None);
        }
    }
    update(e, pdoc::DocParams { doc: p.doc })
}

fn asm_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|x| x == cad_brand::ASSEMBLY_EXT)
}

fn name_of(d: &Doc, id: ObjectId) -> ObjectName {
    ObjectName(
        d.model
            .doc
            .get(id)
            .map(|o| o.name.clone())
            .unwrap_or_default(),
    )
}
