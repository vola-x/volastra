//! `object.*`, `part.delete_features` and `part.library_step`: an
//! object's properties, deletes, and the app's own edits as steps of the
//! part's undo. A deleted feature goes with what it is made of; what used a
//! body it changed builds on the body before it (the model's relink
//! through the in-list, then the body chains derived again from the
//! timeline, `part::rechain`); a sketch it absorbed stays, a row of its
//! own again. Nothing is searched for: who used it is its in-list.

use crate::doc::Doc;
use crate::{Answer, Engine, plain, refuse};
use cad_core::property::{PropertyInfo, PropertyValue};
use cad_features::Feature;
use cad_model::ObjectId;
use cad_protocol::methods::{object, part as pp};
use cad_words::engine::objects as words;
use std::collections::BTreeSet;

fn number(name: &str, mm: f64) -> PropertyInfo {
    PropertyInfo {
        name: name.into(),
        group: "Feature".into(),
        type_id: "Length".into(),
        doc: String::new(),
        value: PropertyValue::Length { mm },
        expression: None,
        read_only: false,
        hidden: false,
    }
}

/// What an object's panel lists: its label and its numbers, each with the
/// expression it follows.
pub fn properties(e: &mut Engine, p: object::ObjectParams) -> Answer {
    let d = e.doc(p.doc)?;
    let id = d.object_id(&p.object)?;
    let o = d.model.doc.get(id).expect("found above");
    let mut out = vec![PropertyInfo {
        name: "Label".into(),
        group: "Base".into(),
        type_id: "String".into(),
        doc: String::new(),
        value: PropertyValue::String {
            value: o.label.clone(),
        },
        expression: None,
        read_only: false,
        hidden: false,
    }];
    let mut put = |name: &str, path: &str, mm: f64| {
        let mut x = number(name, mm);
        x.expression = o.bindings.exprs.get(path).cloned();
        out.push(x);
    };
    // the numbers a variable can drive (`Data::number`)
    use cad_model::Data;
    for (name, path) in [
        ("Length", "end.length"),
        ("Radius", "radius"),
        ("Size", "size"),
        ("Angle", "end.angle"),
    ] {
        if !matches!(o.data, Feature::Sketch(_))
            && let Some(v) = o.data.number(path)
        {
            put(name, path, v);
        }
    }
    plain(object::PropertiesResult { properties: out })
}

/// The features and sketches that fail now (not stopped), by id.
fn failing(d: &Doc) -> BTreeSet<ObjectId> {
    d.results.failed().map(|(id, _)| id).collect()
}

/// The bodies features now gone made leave what the configurations say of
/// bodies, as they leave the part: no column of a body gone.
pub(crate) fn forget_gone_bodies(m: &mut cad_model::Model<Feature>) {
    let vars = m.doc.variables();
    let gone: BTreeSet<ObjectId> = vars
        .configurations
        .list
        .iter()
        .flat_map(|c| c.materials.keys().chain(c.bodies.keys()))
        .chain(vars.bodies.own.keys())
        .copied()
        .filter(|b| crate::bodies::maker_gone(&m.doc, *b))
        .collect();
    if !gone.is_empty() {
        m.forget_bodies(|b| gone.contains(&b));
    }
}

/// Deletes `ids` in the open step: each relinked away from, then the body chains derived again. A
/// sketch a deleted feature absorbed that no feature left absorbs is a row of its own again, shown:
/// hidden when its feature took it, it is there to see and edit again.
fn delete_in_step(
    m: &mut cad_model::Model<Feature>,
    ids: &[ObjectId],
) -> Result<(), cad_protocol::RpcError> {
    // the Base goes only once nothing left uses a body of it
    if let Some((base, _)) = crate::base::base_of(&m.doc)
        && ids.contains(&base)
        && m.doc
            .users(base)
            .iter()
            .any(|u| u.id != base && !ids.contains(&u.id))
    {
        let label = m
            .doc
            .get(base)
            .map_or_else(String::new, |o| o.label.clone());
        return Err(crate::refuse(words::features_use_the_bodies_label_keeps(
            &label,
        )));
    }
    // a hole's own sketch of its places goes with it
    let ids: Vec<ObjectId> = ids
        .iter()
        .copied()
        .chain(crate::hole_positions::own_sketches(m, ids))
        .collect();
    let ids = &ids[..];
    let freed: Vec<ObjectId> = crate::part::absorbed_in(&m.doc)
        .into_iter()
        .filter(|(sketch, by)| ids.contains(by) && !ids.contains(sketch))
        .map(|(sketch, _)| sketch)
        .collect();
    for id in ids {
        if m.doc.get(*id).is_some() {
            m.delete(*id).map_err(|e| refuse(e.text()))?;
        }
    }
    crate::part::rechain(m);
    forget_gone_bodies(m);
    let still = crate::part::absorbed_in(&m.doc);
    for sketch in freed {
        if !still.contains_key(&sketch) && m.doc.get(sketch).is_some_and(|o| !o.visible) {
            m.set(sketch, |o| o.visible = true)
                .map_err(|e| refuse(e.text()))?;
        }
    }
    Ok(())
}

/// `object.delete`: one feature or sketch, one undo step.
pub fn delete(e: &mut Engine, p: object::ObjectParams) -> Answer {
    if e.doc(p.doc)?.assembly.is_some() {
        return crate::assembly::delete(e, p.doc, &p.object);
    }
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    d.no_session()?;
    let id = d.object_id(&p.object)?;
    let name = format!("Delete {}", d.label_of(id));
    d.step(&name, |m| delete_in_step(m, &[id]))?;
    d.rebuild(&cancel);
    plain(crate::tree::tree(d))
}

/// `part.delete_features`: features and sketches deleted together, one
/// undo step; asked (`ask`), taken back when it breaks anything that built
/// before, saying what.
pub fn delete_features(e: &mut Engine, p: pp::DeleteFeaturesParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    d.no_session()?;
    let ids = p
        .objects
        .iter()
        .map(|n| d.object_id(n))
        .collect::<Result<Vec<_>, _>>()?;
    if ids.is_empty() {
        return Err(refuse(words::PICK_WHAT_TO_DELETE));
    }
    let name = p
        .name
        .clone()
        .map(String::from)
        .unwrap_or_else(|| match ids.as_slice() {
            [one] => format!("Delete {}", d.label_of(*one)),
            many => format!("Delete {} items", many.len()),
        });
    let failed_before = failing(d);
    let built_before: BTreeSet<ObjectId> = d.model.doc.built().iter().copied().collect();
    d.model
        .begin(&name)
        .map_err(|_| refuse(crate::doc::FINISH_FIRST))?;
    if let Err(err) = delete_in_step(&mut d.model, &ids) {
        let _ = d.model.abort();
        return Err(err);
    }
    d.rebuild(&cancel);
    let gone: BTreeSet<ObjectId> = ids.iter().copied().collect();
    let now = failing(d);
    let breaks: Vec<pp::Broken> = d
        .model
        .doc
        .order()
        .iter()
        .filter(|id| {
            now.contains(id)
                && !failed_before.contains(id)
                && built_before.contains(id)
                && !gone.contains(id)
        })
        .map(|id| pp::Broken {
            name: d.name_of(*id),
            label: d.label_of(*id),
        })
        .collect();
    if p.ask && !breaks.is_empty() {
        let _ = d.model.abort();
        // back as it was: every result from the cache
        d.rebuild(&cancel);
        return plain(pp::DeleteFeaturesResult { tree: None, breaks });
    }
    let kept = d.model.history.open.as_ref().is_some_and(|s| !s.is_empty());
    d.model.commit().map_err(|e| refuse(e.text()))?;
    d.modified |= kept;
    plain(pp::DeleteFeaturesResult {
        tree: Some(crate::tree::tree(d)),
        breaks,
    })
}

/// The document attribute that keeps the app's last edit in the part's
/// undo (`Part::library_step`).
pub(crate) const LIBRARY_STEP: &str = "library_step";

/// `part.library_step`: an edit the app makes itself (its material
/// library, a Hide or a Show) as one step of the part's undo called
/// `name`, which keeps the app's number for it: an undo or redo that
/// changes the number tells the app which edit to take back or make
/// again. A library entry renamed or deleted follows on the bodies
/// naming it, in the same step (`bodies::rename_in_step`).
pub fn library_step(e: &mut Engine, p: pp::LibraryStepParams) -> Answer {
    let d = e.doc_mut(p.doc)?;
    let name = match p.name.as_str().trim() {
        "" => "Edit Materials",
        name => name,
    };
    d.step(name, |m| {
        m.set_attr(LIBRARY_STEP, Some(serde_json::json!(p.step)));
        crate::bodies::rename_in_step(m, &p.renames);
        Ok(())
    })?;
    plain(crate::tree::tree(d))
}
