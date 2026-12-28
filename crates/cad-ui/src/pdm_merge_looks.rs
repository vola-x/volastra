//! The materials and finishes a merge brings with it. A part
//! keeps its own in the app's sections of its file, which the engine's merge
//! does not read: a body taken from the other branch named a material the part
//! did not have, so it had no name and no mass. What the other branch's file
//! keeps is taken by the merge's rule: what only that branch changed or added,
//! and what the merge uses that the part has nothing for; where both changed
//! one, the part's own stays. And what each model beside the merge is drawn in: its own version's.

use crate::app_state::{AppState, OpenDocument};
use crate::files::{own_from_file, section};
use crate::part_state::{AppStep, sync_scene};
use crate::pdm_merge::{Merging, Which};
use crate::pdm_merge_models::Look;
use cad_core::display_states::{DisplayState, DisplayStates};
use cad_core::ids::DocId;
use cad_core::materials::{Entry, Library, LookKind};
use cad_protocol::merge::{Looks, Side};
use serde_json::Value;
use std::collections::BTreeMap;
use std::rc::Rc;

/// What a version's part had of its own, from its file's sections.
fn own_of(app: &Library, sections: &BTreeMap<String, Value>) -> Library {
    let read = |key: &str| {
        let v = sections.get(key)?;
        serde_json::from_value::<Library>(v.clone()).ok()
    };
    let used = read(section::MATERIALS);
    own_from_file(app, read(section::OWN_LOOKS), used.as_ref())
}

/// The part's own, `ours` before the merge, with what the other branch brings.
fn merged(
    app: &Library,
    ours: &Library,
    [base, theirs]: [&Library; 2],
    used: &[(LookKind, String)],
) -> Library {
    let has = |own: &Library, kind, id: &str| -> Option<Entry> {
        let from = if own.holds(kind, id) { own } else { app };
        from.holds(kind, id).then(|| from.entry(kind, id)).flatten()
    };
    let mut out = ours.clone();
    let take = |out: &mut Library, kind, id: &str| {
        if out.holds(kind, id) {
            out.take_out(kind, id);
        }
        out.take_copy(theirs, kind, id);
    };
    for kind in [LookKind::Material, LookKind::Finish] {
        for id in theirs.ids(kind) {
            let (o, b) = (has(ours, kind, &id), has(base, kind, &id));
            let is_used = || {
                (used.iter()).any(|(k, r)| *k == kind && theirs.id_of(kind, r) == Some(id.as_str()))
            };
            let wanted = match &o {
                None => b.is_none() || is_used(),
                Some(_) => o != has(theirs, kind, &id) && o == b,
            };
            if !wanted {
                continue;
            }
            take(&mut out, kind, &id);
            // and what it is a version of
            if let Some(Entry::Material(m)) = theirs.entry(kind, &id)
                && let Some(of) = &m.of
                && has(&out, kind, of).is_none()
            {
                take(&mut out, kind, of);
            }
        }
    }
    out
}

/// What a version is drawn in: the materials and finishes it sees, and the
/// finishes its default display state gives its bodies.
#[derive(Clone)]
pub(crate) struct Seen {
    pub(crate) library: Rc<Library>,
    pub(crate) state: DisplayState,
}

impl Seen {
    /// A version's, from its file's sections; its states as the part's here
    /// where it kept none.
    fn of(d: &OpenDocument, app: &Library, own: &Library, file: &BTreeMap<String, Value>) -> Seen {
        let states = (file.get(section::DISPLAY_STATES))
            .and_then(|v| serde_json::from_value::<DisplayStates>(v.clone()).ok())
            .map(DisplayStates::tidy);
        Seen {
            library: Rc::new(app.with_own(own)),
            state: states
                .as_ref()
                .unwrap_or(&d.display)
                .default_state()
                .clone(),
        }
    }

    /// What `which` of the merge in `d` is drawn in: the branch merged into as
    /// it shows, with its own from before the merge.
    fn in_merge(d: &OpenDocument, which: Which) -> Seen {
        let m = d.merging.as_ref();
        let read = m.and_then(|m| m.seen.as_deref());
        match (which, read) {
            (Which::Base, Some([base, _])) => base.clone(),
            (Which::Side(Side::Theirs), Some([_, theirs])) => theirs.clone(),
            _ => Seen {
                library: match m.and_then(|m| m.own_was.as_ref()) {
                    Some(own) => Rc::new(d.app_library.with_own(own)),
                    None => d.library.clone(),
                },
                state: d.state_showing().clone(),
            },
        }
    }
}

impl Look {
    /// Its bodies in their materials and finishes.
    pub(crate) fn paint(&mut self, d: &OpenDocument, which: Which) {
        // the part as it showed has them already
        if self.bodies.is_empty() {
            return;
        }
        let seen = Seen::in_merge(d, which);
        let looks = if d.state.assembly.is_some() {
            crate::pdm_merge_assembly::version_looks(d, which, &self.bodies, &seen)
        } else {
            let (state, library) = (&seen.state, &*seen.library);
            crate::app_state::display_states::version_looks(&self.bodies, state, library)
        };
        crate::part_state::set_looks(&mut self.scene.objects, &looks);
    }
}

fn show(d: &mut OpenDocument, app: &std::rc::Rc<Library>, own: Library) {
    d.own_looks = own;
    d.take_library(app);
    sync_scene(d);
}

impl AppState {
    /// The merge in `doc` was answered: the part shows with what the other
    /// branch's bodies are made of.
    pub(crate) fn merge_take_looks(&mut self, doc: DocId, files: &Looks) {
        let app = self.library.clone();
        let Some(d) = self.doc_mut(doc) else { return };
        let used = d.looks_used();
        let now = d.own_looks.clone();
        let Some(m) = d.merging.as_mut() else { return };
        let was = m.own_was.get_or_insert(now).clone();
        let versions = [own_of(&app, &files.base), own_of(&app, &files.theirs)];
        let own = merged(&app, &was, [&versions[0], &versions[1]], &used);
        if own != d.own_looks {
            show(d, &app, own);
        }
        // the models beside it that came before what they are drawn in, or
        // before the parts an assembly's are
        let parts = d.assembly.as_ref().map(|v| v.linked_generation);
        let seen = d.merging.as_ref().is_some_and(|m| m.seen.is_some());
        if seen && parts == d.merging.as_ref().and_then(|m| m.painted) {
            return;
        }
        let read = [(&versions[0], &files.base), (&versions[1], &files.theirs)]
            .map(|(own, file)| Seen::of(d, &app, own, file));
        let Some(m) = d.merging.as_mut() else { return };
        (m.seen, m.painted) = (Some(Box::new(read)), parts);
        let mut looks = std::mem::take(&mut m.looks);
        for ((which, _), look) in &mut looks {
            look.paint(d, *which);
        }
        if let Some(m) = d.merging.as_mut() {
            m.looks = looks;
        }
    }

    /// The merge is left (`keep`: finished): what it brought is part of its
    /// one step of Undo, asked in the engine's open transaction, or goes.
    pub(crate) fn merge_settle_looks(&mut self, doc: DocId, m: &Merging, keep: bool) {
        let Some(was) = m.own_was.clone() else { return };
        let app = self.library.clone();
        let Some(d) = self.doc_mut(doc) else { return };
        if d.own_looks == was {
            return;
        }
        if !keep {
            show(d, &app, was);
            return;
        }
        let own = d.own_looks.clone();
        let number = self.next_library_step;
        self.next_library_step += 1;
        self.library_steps
            .insert(number, AppStep::Own(was, own, None));
        let step = cad_words::StepName::plain(format!("Merge {}", m.theirs.branch));
        self.send_library_step(doc, step, number, vec![]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::materials::Material;

    fn with(entries: &[(&str, f64)]) -> Library {
        let mut l = Library::default();
        for (id, density) in entries {
            let mut m = Library::builtin().material("PLA").unwrap().clone();
            (m.id, m.name, m.density) = ((*id).into(), format!("Mine {id}"), *density);
            l.put(Entry::Material(Material { ..m }));
        }
        l
    }

    fn density(l: &Library, id: &str) -> Option<f64> {
        l.holds(LookKind::Material, id)
            .then(|| l.material(id).unwrap().density)
    }

    /// By the merge's rule, an entry at a time.
    #[test]
    fn a_merge_brings_what_the_other_branch_changed_or_uses() {
        let app = Library::builtin();
        let base = with(&[("a", 1.0), ("b", 1.0), ("c", 1.0), ("d", 1.0), ("e", 1.0)]);
        // a: changed there; b: here; c: in both; d, e: deleted here; f: new
        let theirs = with(&[
            ("a", 2.0),
            ("b", 1.0),
            ("c", 3.0),
            ("d", 1.0),
            ("e", 1.0),
            ("f", 4.0),
        ]);
        let ours = with(&[("a", 1.0), ("b", 5.0), ("c", 6.0), ("g", 7.0)]);
        let used = [(LookKind::Material, "e".to_owned())];
        let got = merged(&app, &ours, [&base, &theirs], &used);
        let d: Vec<_> = ["a", "b", "c", "d", "e", "f", "g"]
            .map(|id| density(&got, id))
            .into();
        assert_eq!(
            d,
            [
                Some(2.0),
                Some(5.0),
                Some(6.0),
                None,
                Some(1.0),
                Some(4.0),
                Some(7.0)
            ]
        );
    }
}
