//! A merge one configuration at a time: the tabs over the columns. A feature,
//! a sketch and a value that does not vary are the same thing in every
//! configuration, so their conflicts are one, resolved in all of them at once.
//! A value that varies is each configuration's own; where several ask the same
//! (as it was, and as each branch has it), the first one resolved resolves the
//! others too, and any of those can be changed by itself after. GPUI-free:
//! `pdm_merge_view` draws the tabs.

use crate::app_state::{AppState, KernelReply, block, human_text};
use crate::busy::Task;
use crate::pdm_merge::{Merging, Which, taken};
use crate::pdm_merge_rows::in_tree_order;
use cad_core::document::ConfigurationStatus;
use cad_core::ids::{ConfigurationId, DocId};
use cad_protocol::merge::{Answer, Configured, Row, Side, What};
use cad_protocol::methods::configuration::IdParams;
use cad_words::ui::pdm_merge as words;
use std::collections::BTreeSet;

/// The configuration a row is of, or a drawing's sheet; none for what all of
/// them share, and for a configuration or a sheet one branch added or deleted,
/// which is a change of the whole.
pub fn own_to(r: &Row) -> Option<ConfigurationId> {
    match &r.what {
        What::Configuration { id, field, .. } if field != "whole" => Some(*id),
        What::Sheet {
            sheet,
            whole: false,
        }
        | What::View { sheet, .. } => Some(ConfigurationId((*sheet).into())),
        _ => None,
    }
}

fn open(r: &Row) -> bool {
    r.conflict.as_ref().is_some_and(|c| !c.answered)
}

/// How a configuration's tab stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    /// The conflicts to resolve there, those it shares with the others too.
    pub left: usize,
    /// It has had some.
    pub asked: bool,
    /// Something does not build there, which did before the merge.
    pub fails: bool,
}

impl Merging {
    /// The configuration the columns show; none in a part with one.
    pub fn configuration(&self) -> Option<&Configured> {
        let id = self.tab.filter(|_| !self.configurations.is_empty())?;
        self.configurations.iter().find(|c| c.id == id)
    }

    /// Whether `which` has nothing for the configuration showing: a branch
    /// added it.
    pub fn lacks(&self, which: Which) -> bool {
        self.configuration().is_some_and(|c| match which {
            Which::Side(Side::Ours) => !c.ours,
            Which::Side(Side::Theirs) => c.theirs.is_none(),
            Which::Base => c.base.is_none(),
        })
    }

    /// The features as the columns list them; a drawing's sheet that shows, and
    /// its views.
    pub(crate) fn listed_here(&self) -> Vec<&Row> {
        let tab = self.tab.filter(|_| !self.configurations.is_empty());
        let mut out = in_tree_order(&self.rows);
        out.retain(|r| tab.is_none() || own_to(r).is_none_or(|id| Some(id) == tab));
        out
    }

    /// The rows of the configuration showing that are its own.
    pub(crate) fn own(&self) -> impl Iterator<Item = &Row> {
        let tab = self.tab;
        self.others
            .iter()
            .filter(move |r| own_to(r).is_some_and(|id| Some(id) == tab))
    }

    /// What is no feature and the same thing in every configuration.
    pub(crate) fn shared(&self) -> impl Iterator<Item = &Row> {
        self.others.iter().filter(|r| own_to(r).is_none())
    }

    /// Every row in the order the arrows go: the ones showing as they are
    /// listed, then what the other configurations have of their own, from the
    /// next tab round to the one before.
    pub(crate) fn in_order(&self) -> Vec<&Row> {
        let mut out = self.listed_here();
        out.extend(self.own());
        out.extend(self.shared());
        let all = &self.configurations;
        let at = all.iter().position(|c| Some(c.id) == self.tab);
        let from = at.map_or(0, |i| i + 1);
        for c in all.iter().cycle().skip(from).take(all.len()) {
            if Some(c.id) != self.tab {
                out.extend(self.all().filter(|r| own_to(r) == Some(c.id)));
            }
        }
        out
    }

    /// All that either branch changed, by its row's key, and the configuration
    /// or the sheet it shows in where that is not every one. In one order
    /// whichever shows, so stepping through it comes round to all of it.
    pub(crate) fn changes(&self) -> Vec<(&str, Option<ConfigurationId>)> {
        let all = &self.configurations;
        let place = |r: &Row| own_to(r).map(|id| all.iter().position(|c| c.id == id));
        let (mates, mut rows): (Vec<&Row>, Vec<&Row>) = in_tree_order(&self.rows)
            .into_iter()
            .partition(|r| crate::pdm_merge_assembly::is_mate(r));
        rows.extend(mates);
        // a drawing's rows are each a sheet's, or of a whole sheet, which are
        // listed after those; one sheet has no tabs
        rows.retain(|r| all.is_empty() || place(r) != Some(None));
        rows.sort_by_key(|r| place(r).flatten().unwrap_or(usize::MAX));
        let shown = |r: &&Row| place(r).flatten().is_some();
        let mut own: Vec<&Row> = self.others.iter().filter(shown).collect();
        own.sort_by_key(|r| place(r));
        rows.extend(own);
        rows.extend(self.shared());
        rows.into_iter()
            .filter(|r| !crate::pdm_merge_rows::unchanged(r))
            .map(|r| (r.key.as_str(), own_to(r).filter(|_| !all.is_empty())))
            .chain(self.not_merged.iter().map(|s| (s.as_str(), None)))
            .collect()
    }

    /// To the next change (`by` 1) or the one before, round to the first after
    /// the last; whether the part changes with it, shown as another
    /// configuration.
    pub(crate) fn step_change(&mut self, by: i64) -> bool {
        let all = self.changes();
        let n = all.len() as i64;
        let at = all
            .iter()
            .position(|(k, _)| Some(*k) == self.change.as_deref());
        let to = match at {
            Some(i) => i as i64 + by,
            None if by > 0 => 0,
            None => -1,
        };
        let Some((key, tab)) = (n > 0).then(|| all[to.rem_euclid(n) as usize]) else {
            return false;
        };
        let key = key.to_owned();
        if self.all().any(|r| r.key == key && open(r)) {
            self.current = Some(key.clone());
        }
        self.change = Some(key);
        self.reveal.set(true);
        tab.is_some_and(|id| self.show_tab(id))
    }

    /// The row the list scrolls to: the change stepped to, else the conflict.
    pub(crate) fn revealed(&self) -> Option<&str> {
        self.change.as_deref().or(self.current.as_deref())
    }

    /// The conflicts not resolved, in that order, one asked in several
    /// configurations once.
    pub(crate) fn open(&self) -> Vec<&Row> {
        let mut asked: BTreeSet<&str> = BTreeSet::new();
        self.in_order()
            .into_iter()
            .filter(|r| open(r))
            .filter(|r| r.same.as_deref().is_none_or(|s| asked.insert(s)))
            .collect()
    }

    /// The other configurations that ask what `r` asks.
    pub fn asked_in(&self, r: &Row) -> Vec<&Configured> {
        let Some(same) = &r.same else { return vec![] };
        self.configurations
            .iter()
            .filter(|c| own_to(r) != Some(c.id))
            .filter(|c| {
                self.others.iter().any(|x| {
                    own_to(x) == Some(c.id) && x.conflict.is_some() && x.same.as_ref() == Some(same)
                })
            })
            .collect()
    }

    pub fn standing(&self, id: ConfigurationId) -> Standing {
        let mut out = Standing {
            fails: self.fails_in.contains(&id)
                || self.tab == Some(id) && self.rows.iter().any(|r| r.fails.is_some()),
            ..Default::default()
        };
        let rows = self.all().filter(|r| own_to(r).is_none_or(|x| x == id));
        for r in rows.filter(|r| r.conflict.is_some()) {
            out.asked = true;
            out.left += usize::from(open(r));
        }
        out
    }

    /// The other configurations something does not build in.
    pub fn failing_elsewhere(&self) -> Vec<&Configured> {
        self.configurations
            .iter()
            .filter(|c| Some(c.id) != self.tab && self.fails_in.contains(&c.id))
            .collect()
    }

    /// Conflict `key` resolved, or not after all: said at once, before the
    /// engine has built it. The first of several configurations that ask the
    /// same answers for those not resolved, and they follow it until one is
    /// changed by itself.
    pub(crate) fn answer(&mut self, key: &str, answer: Option<Answer>) {
        let same = self
            .others
            .iter()
            .find(|r| r.key == key)
            .and_then(|r| r.same.clone());
        if self.with.remove(key).is_none()
            && let Some(same) = same
        {
            let follow: Vec<String> = self
                .others
                .iter()
                .filter(|r| r.key != key && r.same.as_ref() == Some(&same))
                .filter(|r| r.conflict.is_some())
                .filter(|r| match self.with.get(&r.key) {
                    Some(first) => first == key,
                    None => !self.answers.contains_key(&r.key),
                })
                .map(|r| r.key.clone())
                .collect();
            for k in follow {
                self.put(&k, answer.clone());
                match answer {
                    Some(_) => self.with.insert(k, key.to_owned()),
                    None => self.with.remove(&k),
                };
            }
        }
        self.put(key, answer);
        self.left = self.open().len();
    }

    fn put(&mut self, key: &str, answer: Option<Answer>) {
        match &answer {
            Some(a) => self.answers.insert(key.to_owned(), a.clone()),
            None => self.answers.remove(key),
        };
        let c = self
            .rows
            .iter_mut()
            .chain(&mut self.others)
            .find(|r| r.key == key)
            .and_then(|r| r.conflict.as_mut());
        if let Some(c) = c {
            c.answer = answer;
            c.answered = taken(c).iter().all(Option::is_some);
        }
    }
}

impl AppState {
    /// The first other configuration of the part showing that was built and
    /// has a feature that fails: the strip over a finished merge names it, for
    /// the one showing may be right.
    pub(crate) fn merge_part_fails_in(&self) -> Option<String> {
        use cad_core::document::ConfigurationStatus;
        let d = self.active()?;
        if d.state.assembly.is_some() {
            let fails = &d.merged.as_ref()?.fails_in;
            return fails.first().map(|(_, name)| name.clone());
        }
        d.configurations()
            .iter()
            .find(|c| !c.showing && c.status == Some(ConfigurationStatus::Fails))
            .map(|c| c.name.clone())
    }

    /// `pdm.merge_configuration {id}`: the merge and both branches as
    /// that configuration.
    pub(crate) fn merge_configuration(&mut self, id: Option<u64>) -> Result<(), cad_words::Text> {
        let id = id.map(ConfigurationId);
        let m = self
            .merging()
            .ok_or(cad_words::Text::from(words::NOTHING_IS_BEING_MERGED))?;
        let known = |c: &&Configured| Some(c.id) == id;
        let id = (m.configurations.iter().find(known))
            .map(|c| c.id)
            .ok_or(cad_words::Text::from(words::THERE_IS_NO_SUCH_CONFIGURATION))?;
        self.merge_change(|m| m.show_tab(id))
    }

    /// How each configuration of the merge stands as its tree says, and the
    /// next one out of date built behind it: once every conflict is resolved,
    /// so what does not build is known in all of them before Finish Merge.
    pub(crate) fn merge_builds(&mut self, doc: DocId) {
        let Some(d) = self.doc_mut(doc) else { return };
        let stands: Vec<(ConfigurationId, Option<ConfigurationStatus>)> =
            (d.configurations().iter())
                .map(|c| (c.id, c.status))
                .collect();
        let Some(m) = d.merging.as_mut() else { return };
        if m.assembly {
            // its mates in each, as the engine solved them; its parts are
            // built by themselves
            let fails = m.configurations.iter().filter(|c| c.fails);
            m.fails_in = fails.map(|c| c.id).collect();
            return;
        }
        for (id, status) in &stands {
            match status {
                Some(ConfigurationStatus::Fails) if !m.failed_before.contains(id) => {
                    m.fails_in.insert(*id);
                }
                Some(ConfigurationStatus::Fails | ConfigurationStatus::Built) => {
                    m.fails_in.remove(id);
                }
                // as it last was, until it is built again
                _ => {}
            }
        }
        m.fails_in
            .retain(|id| m.configurations.iter().any(|c| c.id == *id));
        if m.left > 0 || m.working() {
            return;
        }
        let next = stands
            .iter()
            .filter(|(id, _)| m.configurations.iter().any(|c| c.id == *id))
            .find(|(id, s)| *s == Some(ConfigurationStatus::OutOfDate) && !m.built.contains(id))
            .map(|(id, _)| *id);
        let Some(id) = next else { return };
        m.built.insert(id);
        let asked = m.asked;
        self.worker.submit_as(Task::Background, move |k| {
            let result =
                block(k.configuration_build(IdParams { doc, id })).map_err(|e| human_text(&e));
            KernelReply::MergeBuilt {
                doc,
                asked,
                result: result.map(Box::new),
            }
        });
    }

    pub(crate) fn merge_built(
        &mut self,
        doc: DocId,
        asked: u64,
        result: Result<Box<cad_core::document::DocumentState>, cad_words::Text>,
    ) {
        // answered again since, or ended: its tree is the one before
        let now = self.doc(doc).and_then(|d| d.merging.as_ref());
        if now.is_none_or(|m| m.asked != asked) {
            return;
        }
        match result {
            Ok(tree) => self.apply_reply(KernelReply::Tree { doc, tree: *tree }),
            Err(why) => log::warn!(
                "a configuration of a merge was not built: {}",
                why.english()
            ),
        }
        self.merge_builds(doc);
    }
}
