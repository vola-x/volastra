//! What a merge of two branches (`merge.rs`) asks of an
//! assembly: another version of it read and solved apart, the merge itself
//! settled in the step open, and what its mates come to.

use super::*;
use crate::algo::Reads;
use crate::inside;
use cad_core::ids::ConfigurationId;
use cad_model::Document;
use std::collections::HashMap;

/// Another version of `like` just read from its file, its parts found (those
/// `like` holds not read again) and its mates solved, outside its history.
pub(crate) fn read_apart(docs: &BTreeMap<DocId, Doc>, reads: &Reads, d: &mut Doc, like: &Doc) {
    if d.assembly.is_none() {
        return;
    }
    if let Some(held) = &like.assembly {
        state_mut(d).parts = held.parts.clone();
    }
    load_parts(docs, reads, d);
    solve(d, true);
}

/// `d`, read apart, as its configuration `id`.
pub(crate) fn show(
    docs: &BTreeMap<DocId, Doc>,
    reads: &Reads,
    d: &mut Doc,
    id: Option<ConfigurationId>,
) {
    if let Some(id) = id {
        show_apart(d, id);
        load_parts(docs, reads, d);
    }
    solve(d, true);
}

/// The merge made of the assembly's model, in the step open: its patterns'
/// copies, each part's result, every instance's number, and solved.
pub(crate) fn settle(
    docs: &BTreeMap<DocId, Doc>,
    reads: &Reads,
    d: &mut Doc,
    before: &Document<Feature>,
) -> Result<(), RpcError> {
    apply_uses(&mut d.model);
    regular_arguments(docs, reads, d);
    sync_copies(d)?;
    load_parts(docs, reads, d);
    number(d, before);
    solve(d, false);
    Ok(())
}

/// Each component of the other branch whose `<n>` another use of its part has
/// here gets the next one.
fn number(d: &mut Doc, before: &Document<Feature>) {
    let mut taken: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    let mut new = vec![];
    for (id, c) in components(d) {
        if before.get(id).is_some() {
            taken.entry(use_key(c)).or_default().insert(c.instance);
        } else {
            new.push((id, use_key(c), c.instance));
        }
    }
    for (id, key, n) in new {
        let of = taken.entry(key).or_default();
        if of.insert(n) {
            continue;
        }
        let next = of.last().map_or(1, |n| n + 1);
        of.insert(next);
        let _ = d.model.set(id, |o| {
            if let Feature::Component(c) = &mut o.data {
                c.instance = next;
            }
        });
    }
}

/// The mates that do not hold as the assembly was last solved, and why.
pub(crate) fn problems(d: &Doc) -> BTreeMap<ObjectId, cad_words::Text> {
    let Some(st) = &d.assembly else {
        return BTreeMap::new();
    };
    st.analysis
        .status
        .iter()
        .filter_map(|(id, s)| match s {
            MateStatus::Conflicting => Some((
                *id,
                cad_words::engine::merge::IT_CONFLICTS_WITH_OTHER_MATES.into(),
            )),
            MateStatus::Broken { message } => Some((*id, message.clone())),
            MateStatus::Ok | MateStatus::Redundant => None,
        })
        .collect()
}

/// The mates that do not hold in `doc`, a version of `like`, as configuration
/// `id`.
pub(crate) fn problems_as(
    docs: &BTreeMap<DocId, Doc>,
    reads: &Reads,
    doc: &Document<Feature>,
    like: &Doc,
    id: ConfigurationId,
) -> BTreeSet<ObjectId> {
    let mut d = Doc::new(DocId(0), &like.label);
    d.path = like.path.clone();
    d.model = Model::of(doc.clone());
    d.assembly = Some(State {
        parts: state(like).parts.clone(),
        ..State::default()
    });
    show(docs, reads, &mut d, Some(id));
    problems(&d).into_keys().collect()
}

/// What each configuration of a part some component uses is called, as `d`
/// last saw it, by [`name_key`].
pub(crate) fn configuration_names(d: &Doc) -> BTreeMap<String, String> {
    names_kept(d)
}

/// What the configuration `part`'s link names is called; empty for the part's
/// default.
pub(crate) fn called(names: &BTreeMap<String, String>, part: &PartLink) -> String {
    part.configuration
        .and_then(|id| names.get(&name_key(part, id)).cloned())
        .unwrap_or_default()
}

/// What the script of each algorithmic part a component uses declares.
pub(crate) fn declared(d: &Doc) -> Vec<(PartLink, Vec<cad_core::algo::Declared>)> {
    let Some(st) = &d.assembly else {
        return vec![];
    };
    components(d)
        .filter_map(|(_, c)| {
            let algo = st.parts.get(&c.part.key())?.algo.as_ref()?;
            Some((c.part.clone(), algo.set.declared.clone()))
        })
        .collect()
}

/// The components that are sub-assemblies.
pub(crate) fn subs(d: &Doc) -> BTreeSet<ObjectId> {
    let Some(st) = &d.assembly else {
        return BTreeSet::new();
    };
    components(d)
        .filter(|(_, c)| {
            st.parts
                .get(&c.part.key())
                .is_some_and(|p| p.inner.is_some())
        })
        .map(|(id, _)| id)
        .collect()
}

/// The component each body `d` publishes is of, by the body's name in its mesh
/// ([`mesh_body`]): of those that show.
pub(crate) fn bodies_shown(d: &Doc) -> HashMap<ObjectName, ObjectName> {
    named_bodies(d, false)
}

/// [`bodies_shown`], the hidden components' too.
pub(crate) fn bodies_of(d: &Doc) -> HashMap<ObjectName, ObjectName> {
    named_bodies(d, true)
}

fn named_bodies(d: &Doc, hidden: bool) -> HashMap<ObjectName, ObjectName> {
    let Some(st) = &d.assembly else {
        return HashMap::new();
    };
    components(d)
        .filter_map(|(id, c)| {
            let o = d.model.doc.get(id).filter(|o| hidden || o.visible)?;
            Some((o, st.parts.get(&c.part.key())?))
        })
        .flat_map(|(o, p)| {
            p.bodies.iter().map(move |b| {
                let id = body_id(&o.name, b.id, p.inner.is_some());
                (ObjectName(format!("{id:x}")), ObjectName(o.name.clone()))
            })
        })
        .collect()
}

/// The parts the versions `others` keep in their own files, those their files
/// hold alike with one of `d`'s linked to that one, the rest copied to `d`'s
/// folder: a link that differs is then a part that does.
pub(crate) fn one_folder(d: &mut Doc, others: [&mut Doc; 2]) -> Result<(), RpcError> {
    let kept = |d: &Doc| -> BTreeSet<PathBuf> {
        components(d)
            .filter_map(|(_, c)| c.part.path.clone())
            .filter(|p| asm::kept_inside(p))
            .collect()
    };
    let mut held: Vec<(PathBuf, Vec<u8>)> = kept(d)
        .into_iter()
        .filter_map(|p| Some((p.clone(), std::fs::read(&p).ok()?)))
        .collect();
    for other in others {
        let mut to: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
        for from in kept(other) {
            let Ok(bytes) = std::fs::read(&from) else {
                continue;
            };
            let same = held
                .iter()
                .find(|(p, b)| p.file_name() == from.file_name() && *b == bytes);
            if let Some((p, _)) = same {
                to.insert(from, p.clone());
                continue;
            }
            let folder = inside::folder_of(d);
            let stem = from.file_stem().unwrap_or_default().to_string_lossy();
            let ext = from.extension().unwrap_or_default().to_string_lossy();
            let at = std::iter::once(format!("{stem}.{ext}"))
                .chain((2..).map(|n| format!("{stem}-{n}.{ext}")))
                .map(|n| folder.path().join(n))
                .find(|p| !p.exists())
                .expect("a name not taken");
            inside::copy_to(&from, &at, None).map_err(refuse)?;
            held.push((at.clone(), bytes));
            to.insert(from, at);
        }
        if to.is_empty() {
            continue;
        }
        let links: Vec<(ObjectId, PathBuf)> = components(other)
            .filter_map(|(id, c)| Some((id, to.get(c.part.path.as_ref()?)?.clone())))
            .collect();
        other.model.outside(|m| {
            for (id, at) in links {
                let _ = m.set(id, |o| {
                    if let Feature::Component(c) = &mut o.data {
                        c.part.path = Some(at);
                    }
                });
            }
        });
    }
    Ok(())
}
