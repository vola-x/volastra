//! Parts whose copies of another part's interface are no longer where that
//! part is in an assembly (draft): once something has moved there, the parts
//! it leaves out of place are listed and updated together if the user says so,
//! without GPUI.
//!
//! A part keeps its copies where they were (the rule that nothing
//! changes unless the user changed it), so a move changes no part by itself.
//! What is compared is each copy's place in its own part with where the part
//! it is from sits now, the nearest of its uses; a move that leaves every copy
//! where it was asks nothing.
//!
//! View: `interface_view.rs` (`moved_question`).

use super::interface::NEAR;
use crate::app_state::{AppState, FINISH_FIRST, KernelReply, Mode, OpenDocument, block};
use crate::assembly_state::is_linked;
use crate::busy::Task;
use cad_core::assembly::{Assembly, InnerComponent, LinkedPart, PartLink, Placement};
use cad_core::ids::{DocId, ObjectName};
use cad_core::interface::{
    InterfaceRow, InterfaceSource, InterfaceUse, PartSources, update_refused, way_back,
};
use cad_protocol::interface as pi;
use cad_words::ui::app_interface as words;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// One copy out of place in a part.
#[derive(Clone, Debug)]
pub struct MovedItem {
    /// The copy, in the part that has it.
    pub object: ObjectName,
    pub source: InterfaceSource,
    /// The item as the part it is from offers it now; none, it offers it no
    /// more, and the copy stays as it is.
    pub row: Option<InterfaceRow>,
    /// What it was called when copied.
    pub label: String,
    pub from: Placement,
    pub to: Placement,
}

/// A part with copies out of place.
#[derive(Clone, Debug)]
pub struct MovedPart {
    pub part: PartLink,
    pub items: Vec<MovedItem>,
    /// Why it cannot be updated now.
    pub refused: Option<cad_words::Text>,
    /// Open in a tab already.
    pub open: bool,
}

/// "Update all items with references to this part?"
#[derive(Clone, Debug)]
pub struct MovedQuestion {
    pub assembly: DocId,
    pub parts: Vec<MovedPart>,
}

/// What an assembly was when nothing was moving in it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Settled {
    placements: Vec<(ObjectName, Placement)>,
    /// Where each copy's part is, seen from the part with the copy.
    copies: BTreeMap<(String, ObjectName), Placement>,
}

/// A part to update once it is open and its items are read.
#[derive(Clone, Debug)]
pub(crate) struct Update {
    assembly: DocId,
    part: PartLink,
    items: Vec<MovedItem>,
    /// Its file asked to open.
    asked: bool,
}

/// A part in the assembly, at any depth, and where.
struct Placed<'a> {
    link: &'a PartLink,
    part: &'a LinkedPart,
    at: Placement,
}

fn inner<'a>(
    list: &'a [InnerComponent],
    parts: &'a BTreeMap<String, LinkedPart>,
    at: Placement,
    out: &mut Vec<Placed<'a>>,
) {
    for i in list {
        let Some(l) = parts.get(&i.part.key()) else {
            continue;
        };
        let at = at.then(&i.placement);
        match &i.sub {
            Some(sub) => inner(sub, &l.parts, at, out),
            None => out.push(Placed {
                link: &i.part,
                part: l,
                at,
            }),
        }
    }
}

/// Every part placed in the assembly that uses or offers an interface item.
fn placed(a: &Assembly) -> Vec<Placed<'_>> {
    let mut out = vec![];
    for c in a.components.iter().filter(|c| !c.out() && !c.part.missing) {
        let Some(l) = a.parts.get(&c.part.key()) else {
            continue;
        };
        match &c.sub {
            Some(sub) => inner(sub, &l.parts, c.placement, &mut out),
            None => out.push(Placed {
                link: &c.part,
                part: l,
                at: c.placement,
            }),
        }
    }
    out.retain(|p| !p.part.interface.is_empty() || !p.part.interface_uses.is_empty());
    out
}

fn any_uses(parts: &BTreeMap<String, LinkedPart>) -> bool {
    parts
        .values()
        .any(|l| !l.interface_uses.is_empty() || any_uses(&l.parts))
}

/// Where the part `u` is from sits, seen from the part with the copy: the use
/// of either nearest to where the copy has it. None: it is not in the assembly.
fn nearest(
    all: &[Placed<'_>],
    part: &str,
    u: &InterfaceUse,
) -> Option<(Placement, Option<InterfaceRow>)> {
    let far = |p: &Placement| {
        p.translation().distance(u.from.placement.translation())
            + p.rotation().angle_between(u.from.placement.rotation())
    };
    let mut best: Option<(f64, Placement, &Placed<'_>)> = None;
    for user in all.iter().filter(|p| p.link.key() == part) {
        let into = user.at.inverse();
        for s in all.iter().filter(|p| {
            u.from.source.same(&InterfaceSource {
                uid: p.link.uid.clone(),
                path: p.link.path.clone(),
                label: String::new(),
                configuration: p.link.configuration,
            })
        }) {
            let at = into.then(&s.at);
            let d = far(&at);
            if best.as_ref().is_none_or(|b| d < b.0) {
                best = Some((d, at, s));
            }
        }
    }
    let (_, at, s) = best?;
    let row = s.part.interface.iter().find(|r| r.id == u.from.item.id);
    Some((at, row.cloned()))
}

/// Each copy in the parts of `a` whose part is in it: where that part is now.
fn copies(a: &Assembly) -> Vec<(PartLink, InterfaceUse, Placement, Option<InterfaceRow>)> {
    if !any_uses(&a.parts) {
        return vec![];
    }
    let all = placed(a);
    let mut seen = std::collections::BTreeSet::new();
    let mut out = vec![];
    for p in &all {
        if p.part.interface_uses.is_empty() || !seen.insert(p.link.key()) {
            continue;
        }
        for u in &p.part.interface_uses {
            if let Some((at, row)) = nearest(&all, &p.link.key(), u) {
                out.push((p.link.clone(), u.clone(), at, row));
            }
        }
    }
    out
}

/// Why `part` is not updated: a part that one of `items` is from uses it, by
/// what each has copies of as `known` says.
fn in_a_loop(
    part: &PartLink,
    items: &[MovedItem],
    known: &[PartSources],
) -> Option<cad_words::Text> {
    let part = InterfaceSource {
        uid: part.uid.clone(),
        path: part.path.clone(),
        ..InterfaceSource::default()
    };
    items.iter().find_map(|i| {
        let way = way_back(&part, &i.source, |s| {
            let of = known.iter().find(|p| p.part.same_part(s));
            of.map_or_else(Vec::new, |p| p.from.clone())
        })?;
        Some(update_refused(&way))
    })
}

impl AppState {
    /// Every part of `assembly` with copies out of place, those `only` names
    /// where it names some.
    fn out_of_place(
        &self,
        assembly: DocId,
        only: Option<&dyn Fn(&str, &ObjectName, &Placement) -> bool>,
    ) -> Vec<MovedPart> {
        let Some(a) = self.doc(assembly).and_then(|d| d.state.assembly.as_ref()) else {
            return vec![];
        };
        let mut out: Vec<MovedPart> = vec![];
        for (link, u, at, row) in copies(a) {
            if at.near(&u.from.placement, NEAR)
                || only.is_some_and(|only| !only(&link.key(), &u.object, &at))
            {
                continue;
            }
            let item = MovedItem {
                object: u.object,
                label: u.from.item.label.clone(),
                source: u.from.source,
                row,
                from: u.from.placement,
                to: at,
            };
            match out.iter_mut().find(|p| p.part.key() == link.key()) {
                Some(p) => p.items.push(item),
                None => {
                    let open = self.open_as_linked(&link);
                    out.push(MovedPart {
                        refused: open.and_then(|d| self.moved_refusal(d)),
                        open: open.is_some(),
                        part: link,
                        items: vec![item],
                    });
                }
            }
        }
        let known = match out.is_empty() {
            true => vec![],
            false => self.sources_in(assembly),
        };
        for p in &mut out {
            if p.refused.is_none() && p.items.iter().all(|i| i.row.is_none()) {
                p.refused = Some(words::NOTHING_OF_IT_IS_OFFERED.into());
            }
            if p.refused.is_none() {
                p.refused = in_a_loop(&p.part, &p.items, &known);
            }
        }
        out
    }

    /// What the parts open and those of `assembly`, at any depth, have copies
    /// of.
    pub(super) fn sources_in(&self, assembly: DocId) -> Vec<PartSources> {
        let a = self.doc(assembly).and_then(|d| d.state.assembly.as_ref());
        let all = a
            .filter(|a| any_uses(&a.parts))
            .map(placed)
            .unwrap_or_default();
        self.sources_among(all.iter().map(|p| (p.link, p.part)))
    }

    fn open_as_linked(&self, link: &PartLink) -> Option<&OpenDocument> {
        self.documents.iter().find(|d| {
            !d.background && d.state.part.is_some() && is_linked(&d.state.path, &d.state.uid, link)
        })
    }

    /// Why the part open as `d` cannot be updated now.
    fn moved_refusal(&self, d: &OpenDocument) -> Option<cad_words::Text> {
        if d.opening.is_none() && (d.feature_tool.is_some() || !matches!(d.mode, Mode::Model)) {
            return Some(FINISH_FIRST.into());
        }
        self.pdm_change_refused(d.id)
    }

    /// Each tick: once nothing moves in the assembly showing, whether what
    /// moved left copies out of place, asked; and the updates asked for, each
    /// as its part is ready. Whether anything changed.
    pub(crate) fn moved_tick(&mut self) -> bool {
        let updated = self.run_moved_updates();
        updated | self.ask_moved()
    }

    fn ask_moved(&mut self) -> bool {
        let Some(d) = self.active_assembly().filter(|d| d.opening.is_none()) else {
            return false;
        };
        let doc = d.id;
        let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_ref()) else {
            return false;
        };
        if self.assembly_tool_open() || self.assembly_grabbing() || v.drag.is_some() {
            return false;
        }
        let same = self.moved_settled.get(&doc).is_some_and(|s| {
            s.placements.len() == a.components.len()
                && s.placements
                    .iter()
                    .zip(&a.components)
                    .all(|((n, p), c)| *n == c.name && p.near(&c.placement, NEAR))
        });
        if same {
            return false;
        }
        let now = Settled {
            placements: a
                .components
                .iter()
                .map(|c| (c.name.clone(), c.placement))
                .collect(),
            copies: copies(a)
                .into_iter()
                .map(|(l, u, at, _)| ((l.key(), u.object), at))
                .collect(),
        };
        let Some(was) = self.moved_settled.insert(doc, now) else {
            // just opened: nothing has moved
            return false;
        };
        // those this move put out of place or moved again, with those asked
        // about already; never one that stood out before it and stayed as it
        // was. One not known then was copied since.
        let asked = self.moved_question.take().filter(|q| q.assembly == doc);
        let had = asked.is_some();
        let parts = self.out_of_place(
            doc,
            Some(&|part, object, at| {
                was.copies
                    .get(&(part.to_owned(), object.clone()))
                    .is_none_or(|p| !p.near(at, NEAR))
                    || asked.iter().flat_map(|q| &q.parts).any(|p| {
                        p.part.key() == part && p.items.iter().any(|i| i.object == *object)
                    })
            }),
        );
        self.moved_question = (!parts.is_empty()).then_some(MovedQuestion {
            assembly: doc,
            parts,
        });
        had || self.moved_question.is_some()
    }

    /// The question, in the window its assembly shows in.
    pub fn moved_question(&self) -> Option<&MovedQuestion> {
        let shown = self.active_assembly()?.id;
        self.moved_question.as_ref().filter(|q| q.assembly == shown)
    }

    /// `interface.update_moved` {"update"?}: none, asks about every part of
    /// the assembly with copies out of place; true updates those listed; false
    /// leaves them as they are.
    pub(crate) fn update_moved(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        match args.get("update").and_then(Value::as_bool) {
            Some(false) => {
                self.moved_question = None;
                Ok(())
            }
            Some(true) => {
                let Some(q) = self.moved_question.take() else {
                    return Ok(());
                };
                self.moved_updates
                    .extend(
                        q.parts
                            .into_iter()
                            .filter(|p| p.refused.is_none())
                            .map(|p| Update {
                                assembly: q.assembly,
                                part: p.part,
                                items: p.items.into_iter().filter(|i| i.row.is_some()).collect(),
                                asked: false,
                            }),
                    );
                self.run_moved_updates();
                Ok(())
            }
            None => {
                let doc = self
                    .active_assembly()
                    .map(|d| d.id)
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                if self.assembly_tool_open() {
                    return Err(FINISH_FIRST.into());
                }
                let parts = self.out_of_place(doc, None);
                if parts.is_empty() {
                    return Err(words::EVERY_REFERENCE_IS_IN_PLACE.into());
                }
                self.moved_question = Some(MovedQuestion {
                    assembly: doc,
                    parts,
                });
                Ok(())
            }
        }
    }

    pub(crate) fn moved_question_key(&mut self, key: &str, chord: &str) -> Option<bool> {
        self.moved_question()?;
        match key {
            "escape" => self.run("interface.update_moved", json!({ "update": false })),
            "enter" => self.run("interface.update_moved", json!({ "update": true })),
            _ if chord.starts_with("cmd-") => return Some(false),
            _ => {}
        }
        Some(true)
    }

    fn run_moved_updates(&mut self) -> bool {
        if self.moved_updates.is_empty() {
            return false;
        }
        let mut waiting = vec![];
        for mut u in std::mem::take(&mut self.moved_updates) {
            // what the items are now, read from the assembly's engine
            let keys: Vec<String> = u
                .items
                .iter()
                .filter_map(|i| Some(i.row.as_ref()?.key.clone()))
                .collect();
            self.read_interface_items(u.assembly, &keys);
            let found = self
                .open_as_linked(&u.part)
                .map(|d| (d.id, d.opening.is_some(), self.moved_refusal(d)));
            match found {
                None if !u.asked => {
                    u.asked = true;
                    let opened = match u.part.path.clone() {
                        Some(path) => self.open_path_behind(path),
                        None => Err(words::label_has_no_file(&u.part.label)),
                    };
                    match opened {
                        Ok(()) => waiting.push(u),
                        Err(why) => self.moved_not_updated(&u, why),
                    }
                }
                // its file still being read
                None if u
                    .part
                    .path
                    .as_ref()
                    .is_some_and(|p| self.files.opening.contains(p)) =>
                {
                    waiting.push(u);
                }
                // it did not open, which its own card said, or was closed
                None => {}
                Some((_, true, _)) => waiting.push(u),
                Some((_, false, Some(why))) => self.moved_not_updated(&u, why),
                Some((doc, false, None)) => {
                    let items: Option<Vec<pi::UseItem>> = u
                        .items
                        .iter()
                        .map(|i| {
                            let row = i.row.as_ref()?;
                            let item = self.interface_items.get(&row.key)?;
                            Some(pi::UseItem {
                                name: i.object.clone(),
                                source: i.source.clone(),
                                item: pi::InterfaceItem {
                                    row: row.clone(),
                                    ..(**item).clone()
                                },
                                object: Some(i.object.clone()),
                                placement: Some(i.to),
                            })
                        })
                        .collect();
                    let Some(items) = items else {
                        waiting.push(u);
                        continue;
                    };
                    let task = Task::named(words::updating_label(&u.part.label).to_string());
                    let parts = self.sources_in(u.assembly);
                    let was = self.worker.lane;
                    self.worker.lane = crate::engines::engine_of(doc);
                    self.worker.submit_as(task, move |k| {
                        let got = block(async {
                            k.interface_use(pi::UseParams { doc, items, parts }).await?;
                            k.doc_tree(doc).await
                        });
                        match got {
                            Ok(tree) => KernelReply::Tree { doc, tree },
                            Err(e) => KernelReply::Failed {
                                doc: Some(doc),
                                what: words::UPDATE.into(),
                                message: crate::app_state::human_text(&e),
                                leave_sketch: false,
                            },
                        }
                    });
                    self.worker.lane = was;
                }
            }
        }
        self.moved_updates = waiting;
        true
    }

    fn moved_not_updated(&mut self, u: &Update, why: cad_words::Text) {
        self.toast(
            false,
            words::unable_to_update_label(&u.part.label),
            Some(why),
            None,
        );
    }
}
