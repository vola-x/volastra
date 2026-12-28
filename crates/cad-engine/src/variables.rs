//! `variable.set`, `variable.rename`, `variable.delete`:
//! each one undo step answering the part's new state (or joining the
//! app's open transaction). The variables and their bound fields are the
//! model's (`cad_model::Variables`, `Bindings`); here, the protocol's
//! rule for what a new value does to the part: it is taken whatever comes
//! of it, and a feature bound to it that does not build at it is built as
//! it was and fails, saying why and naming the variable, until a later
//! value or an undo mends it.

use crate::doc::FINISH_FIRST;
use crate::{Answer, Engine, plain, refuse};
use cad_features::Feature;
use cad_model::ObjectId;
use cad_protocol::methods::variable as pv;
use cad_words::engine::variables as words;
use std::collections::BTreeMap;

/// Runs `f` as one undo step called `name` (or inside the app's open
/// transaction, taken back alone when refused).
pub(crate) fn in_step(
    e: &mut Engine,
    doc: cad_core::ids::DocId,
    name: &str,
    f: impl FnOnce(&mut crate::Doc, &cad_occt::Cancel) -> Result<(), cad_protocol::RpcError>,
) -> Answer {
    let cancel = e.cancel.clone();
    step_on(e.doc_mut(doc)?, &cancel, name, f)
}

/// [`in_step`] for a step that reads the engine's other documents (an
/// assembly finding its parts as another configuration has them): the
/// document is taken out while it runs.
pub(crate) fn in_step_apart(
    e: &mut Engine,
    doc: cad_core::ids::DocId,
    name: &str,
    f: impl FnOnce(
        &mut crate::Doc,
        &BTreeMap<cad_core::ids::DocId, crate::Doc>,
        &cad_occt::Cancel,
    ) -> Result<(), cad_protocol::RpcError>,
) -> Answer {
    let cancel = e.cancel.clone();
    e.doc(doc)?;
    let Some(mut d) = e.docs.remove(&doc) else {
        return Err(refuse(words::THAT_DOCUMENT_IS_NO_LONGER_OPEN));
    };
    let answer = step_on(&mut d, &cancel, name, |d, cancel| f(d, &e.docs, cancel));
    e.docs.insert(doc, d);
    answer
}

fn step_on(
    d: &mut crate::Doc,
    cancel: &cad_occt::Cancel,
    name: &str,
    f: impl FnOnce(&mut crate::Doc, &cad_occt::Cancel) -> Result<(), cad_protocol::RpcError>,
) -> Answer {
    let session = d.app_open;
    let at = d.model.savepoint();
    if !session {
        d.model.begin(name).map_err(|_| refuse(FINISH_FIRST))?;
    }
    match f(d, cancel) {
        Ok(()) => {
            if !session {
                let kept = d.model.history.open.as_ref().is_some_and(|s| !s.is_empty());
                d.model.commit().map_err(|e| refuse(e.text()))?;
                d.modified |= kept;
            } else {
                d.modified = true;
            }
            d.rebuild(cancel);
            plain(crate::tree::tree(d))
        }
        Err(err) => {
            if session {
                d.model.rollback(at);
            } else {
                let _ = d.model.abort();
            }
            d.rebuild(cancel);
            Err(err)
        }
    }
}

pub fn set(e: &mut Engine, p: pv::SetParams) -> Answer {
    let name = p.name.trim().to_owned();
    let exists = e.doc(p.doc)?.model.doc.variables().get(&name).is_some();
    let step = if exists {
        "Edit Variable"
    } else {
        "Add Variable"
    };
    let reads = crate::algo::Reads::of(e);
    in_step_apart(e, p.doc, step, |d, docs, cancel| {
        let before = bound(d);
        let followed = d
            .model
            .set_variable(&name, p.expression.as_deref(), p.comment.as_deref())
            .map_err(|e| refuse(e.0))?;
        settle(d, cancel, &before, &followed.changed);
        // a component's arguments that followed: its new set
        crate::assembly::follow_arguments(docs, &reads, d, &before, !followed.changed.is_empty())
    })
}

/// What each bound feature is, to build it as it was if it does not build
/// at its variables' new values.
pub(crate) fn bound(d: &crate::Doc) -> BTreeMap<ObjectId, Feature> {
    d.model
        .doc
        .objects()
        .filter(|o| !o.bindings.exprs.is_empty())
        .map(|o| (o.id, o.data.clone()))
        .collect()
}

/// After the variables changed (a new text, another configuration
/// showing): the part built at the values `changed` took, and a bound
/// feature that does not build at them built as `before` had it, failing
/// and saying why; an assembly's mates take theirs and it solves.
pub(crate) fn settle(
    d: &mut crate::Doc,
    cancel: &cad_occt::Cancel,
    before: &BTreeMap<ObjectId, Feature>,
    changed: &[ObjectId],
) {
    if changed.is_empty() {
        return;
    }
    if d.assembly.is_some() {
        // a pattern's count may have followed: its copies made or taken
        // first
        if let Err(e) = crate::assembly::sync_copies(d) {
            log::warn!("a pattern's copies after its values changed: {}", e.message);
        }
        crate::assembly::solve(d, false);
        return;
    }
    d.rebuild(cancel);
    let mut again = false;
    for id in changed {
        let said = match d.results.get(*id).map(|b| &b.result) {
            Some(Err(e)) if e.is_failure() => e.message.clone(),
            _ => continue,
        };
        if let Some(was) = before.get(id) {
            d.model.bound_failed(*id, was, &said);
            again = true;
        }
    }
    if again {
        d.rebuild(cancel);
    }
}

pub fn rename(e: &mut Engine, p: pv::RenameParams) -> Answer {
    in_step(e, p.doc, "Rename Variable", |d, _| {
        d.model
            .rename_variable(&p.from, &p.to)
            .map_err(|e| refuse(e.0))
    })
}

pub fn delete(e: &mut Engine, p: pv::DeleteParams) -> Answer {
    in_step(e, p.doc, "Delete Variable", |d, _| {
        d.model.delete_variable(&p.name).map_err(|e| refuse(e.0))
    })
}
