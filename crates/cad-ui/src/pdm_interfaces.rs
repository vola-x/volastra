//! Copies of other parts' sketches, planes, axes and points in Imbrex: a part with one is committed
//! once the part it is from is, with the same item, and released with it.
//!
//! Imbrex reads no part, so a commit's manifest says what a part offers in
//! each configuration ([`AppState::pdm_offers_ask`]) and which version
//! of each other part has the items its copies are of ([`committed`]), which
//! Imbrex is asked as the commit goes. It is asked before too, for the
//! dialog to say what must be committed first and a copy's row its version.

use crate::app_state::{AppState, KernelReply, block};
use crate::pdm_link::Error as ClientError;
use crate::pdm_link::Link;
use crate::pdm_worker::Apply;
use cad_brand::PDM;
use cad_core::ids::DocId;
use cad_core::interface::InterfaceUse as Used;
use cad_words::ui::pdm_interfaces as words;
use cad_words::{Text, few_names_text};
use pdm_protocol::methods::{CommittedItem, CommittedItems, CopiedItem, InterfacesCommitted};
use pdm_protocol::{InterfaceItem, InterfaceOffer, InterfaceUse, RefKind};
use std::collections::HashMap;
use std::time::Duration;

/// What Imbrex said of each document's copies, and what each offers.
#[derive(Clone, Debug, Default)]
pub struct Interfaces {
    /// Each document's copies as they were last asked about.
    asked: HashMap<DocId, Vec<Used>>,
    /// What Imbrex said of each.
    found: HashMap<DocId, Vec<(CopiedItem, CommittedItem)>>,
    /// What a part being committed offers, read once it is saved.
    offers: HashMap<DocId, Vec<InterfaceOffer>>,
}

/// How long a commit waits for a part it uses that is being committed too
/// (Commit All), and how often it asks.
const WAIT: Duration = Duration::from_secs(90);
const EACH: Duration = Duration::from_millis(500);

/// A copy as Imbrex is asked of it, and the name of the part it is from.
type Asked = (CopiedItem, String);

impl AppState {
    fn pdm_copies(&self, doc: DocId) -> Vec<Asked> {
        let Some(d) = self.doc(doc) else {
            return vec![];
        };
        let mut out: Vec<Asked> = vec![];
        for u in crate::app_state::interface::uses(d) {
            let a = self.pdm_copy(u);
            if !out.iter().any(|(o, _)| *o == a) {
                out.push((a, u.from.source.label.clone()));
            }
        }
        out
    }

    fn pdm_copy(&self, u: &Used) -> CopiedItem {
        let from = &u.from;
        CopiedItem {
            item: from
                .source
                .path
                .as_deref()
                .and_then(|p| self.pdm_file_link(p))
                .map(|l| l.item),
            uid: from.source.uid.clone(),
            configuration: from.source.configuration.map(|c| c.0),
            of: InterfaceItem {
                id: from.item.id,
                label: from.item.label.clone(),
                key: from.item.key.clone(),
            },
        }
    }

    /// Asks Imbrex where the items `doc` has copies of are, unless it has none.
    pub(crate) fn pdm_check_interfaces(&mut self, doc: DocId) {
        let copies = self.pdm_copies(doc);
        let now = self
            .doc(doc)
            .map(|d| crate::app_state::interface::uses(d).to_vec())
            .unwrap_or_default();
        if copies.is_empty() {
            self.pdm.docs.interfaces.asked.remove(&doc);
            self.pdm.docs.interfaces.found.remove(&doc);
            return;
        }
        if !self.pdm.online() {
            return;
        }
        self.pdm.docs.interfaces.asked.insert(doc, now);
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let items: Vec<CopiedItem> = copies.into_iter().map(|(a, _)| a).collect();
                    let r = c
                        .call::<InterfacesCommitted>(&CommittedItems {
                            items: items.clone(),
                        })
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(found) => {
                            let found = items.into_iter().zip(found).collect();
                            s.pdm.docs.interfaces.found.insert(doc, found);
                        }
                        Err(e) => log::warn!("{PDM}: a part's copies were not looked up: {e}"),
                    }) as Apply
                })
            },
            |_| {},
        );
    }

    /// Once replies are taken: the active part's copies asked about where
    /// they are not those asked last.
    pub(crate) fn pdm_watch_interfaces(&mut self) {
        let Some(d) = self.active() else {
            return;
        };
        let uses = crate::app_state::interface::uses(d);
        let last = self.pdm.docs.interfaces.asked.get(&d.id);
        if last.map_or(uses.is_empty(), |l| l == uses) || !self.pdm.online() {
            return;
        }
        let doc = d.id;
        self.pdm_check_interfaces(doc);
    }

    /// What must be added or committed before `doc` is, as Imbrex last said:
    /// a part it has a copy from, unless that part goes with it (`beside`).
    pub(crate) fn pdm_interface_blocker(
        &self,
        doc: DocId,
        beside: &std::collections::BTreeSet<DocId>,
    ) -> Option<Text> {
        let found = self.pdm.docs.interfaces.found.get(&doc)?;
        let going = |a: &CopiedItem| {
            beside
                .iter()
                .any(|d| a.item.is_some() && self.pdm_link(*d).map(|l| l.item) == a.item)
        };
        self.pdm_copies(doc).iter().find_map(|(a, part)| {
            let (_, f) = found.iter().find(|(x, _)| x == a)?;
            (!going(a)).then(|| first(a, f, part)).flatten()
        })
    }

    /// The version of the part `u` is from that has its item, by number.
    pub(crate) fn pdm_copy_version(&self, doc: DocId, u: &Used) -> Option<u32> {
        let found = self.pdm.docs.interfaces.found.get(&doc)?;
        let a = self.pdm_copy(u);
        found.iter().find(|(x, _)| *x == a)?.1.version.map(|v| v.1)
    }

    /// What `doc`'s commit asks Imbrex of its copies as it goes, and whether
    /// a part they are from is being committed now, to wait for.
    pub(crate) fn pdm_commit_copies(&self, doc: DocId) -> (Vec<Asked>, bool) {
        let copies = self.pdm_copies(doc);
        let wait = self.pdm.docs.committing.iter().any(|d| {
            *d != doc
                && self
                    .pdm_link(*d)
                    .is_some_and(|l| copies.iter().any(|(a, _)| a.item == Some(l.item)))
        });
        (copies, wait)
    }

    /// Asks the engine what `doc`, just saved to be committed, offers in each
    /// configuration, before it is weighed: a weighing given up on
    /// (`pdm_watch_sending`) does not lose it.
    pub(crate) fn pdm_offers_ask(&mut self, doc: DocId) {
        self.pdm.docs.interfaces.offers.remove(&doc);
        if !self.pdm_offering(doc) {
            return;
        }
        let at = self.pdm_undo(doc);
        self.worker
            .submit_as(crate::busy::Task::Background, move |k| {
                let offered =
                    block(k.interface_offered(cad_protocol::interface::OfferedParams { doc }))
                        .map_err(|e| {
                            log::warn!("what the part offers was not read for the commit: {e}")
                        })
                        .ok();
                KernelReply::PdmOffers { doc, at, offered }
            });
    }

    fn pdm_offering(&self, doc: DocId) -> bool {
        self.doc(doc)
            .is_some_and(|d| !crate::app_state::interface::offers(d).is_empty())
    }

    /// What the engine said `doc` offers: kept where the part is still as it
    /// was saved.
    pub(crate) fn pdm_offers_read(
        &mut self,
        doc: DocId,
        at: Vec<String>,
        offered: Option<cad_protocol::interface::OfferedResult>,
    ) {
        let Some(offered) = offered.filter(|_| at == self.pdm_undo(doc)) else {
            return;
        };
        let offers = offered
            .configurations
            .into_iter()
            .map(|c| InterfaceOffer {
                configuration: c.configuration.0,
                default: c.default,
                items: c
                    .items
                    .into_iter()
                    .map(|i| InterfaceItem {
                        id: i.id,
                        label: i.label,
                        key: i.key,
                    })
                    .collect(),
            })
            .collect();
        self.pdm.docs.interfaces.offers.insert(doc, offers);
    }

    /// What `doc`'s manifest says it offers; an error where that was not read
    /// of the file being committed: a version that said nothing would keep
    /// the parts using it from being committed.
    pub(crate) fn pdm_offers(&mut self, doc: DocId) -> Result<Vec<InterfaceOffer>, Text> {
        match self.pdm.docs.interfaces.offers.remove(&doc) {
            Some(o) => Ok(o),
            None if self.pdm_offering(doc) => Err(words::IT_CHANGED_COMMIT_AGAIN.into()),
            None => Ok(vec![]),
        }
    }
}

/// What must go before a part with the copy `a` of `part`'s item.
fn first(a: &CopiedItem, f: &CommittedItem, part: &str) -> Option<Text> {
    match (f.item, f.version) {
        (None, _) => Some(words::add_part_first(&a.of.label, part)),
        (_, None) => Some(words::commit_part_first(&a.of.label, part)),
        _ => None,
    }
}

/// A commit's copies, each at the version of the other part that has its
/// item, or what must be committed first. `wait`: for a part going now.
pub(crate) async fn committed(
    c: &Link,
    copies: Vec<Asked>,
    wait: bool,
) -> Result<Result<Vec<InterfaceUse>, Text>, ClientError> {
    if copies.is_empty() {
        return Ok(Ok(vec![]));
    }
    let items = CommittedItems {
        items: copies.iter().map(|(a, _)| a.clone()).collect(),
    };
    let started = std::time::Instant::now();
    loop {
        let found = c.call::<InterfacesCommitted>(&items).await?;
        let mut uses = vec![];
        let mut why = None;
        for ((a, part), f) in copies.iter().zip(&found) {
            match (f.item, f.version) {
                (Some(item), Some((version, _))) => uses.push(InterfaceUse {
                    item,
                    version,
                    configuration: a.configuration,
                    of: a.of.clone(),
                }),
                _ => why = why.or_else(|| first(a, f, part)),
            }
        }
        match why {
            None => return Ok(Ok(uses)),
            Some(_) if wait && started.elapsed() < WAIT => tokio::time::sleep(EACH).await,
            Some(why) => return Ok(Err(why)),
        }
    }
}

/// Where-used's words for a part with copies of this part's items: "uses
/// Sketch2 (v1, changed since) and Plane1"; none: it uses the part itself.
pub(crate) fn used_words(u: &pdm_protocol::Use) -> Option<String> {
    (u.reference.kind == RefKind::Interface).then(|| {
        let items: Vec<String> = u
            .interface
            .iter()
            .map(|i| match i.changed {
                true => words::item_changed_since(&i.label, i.number).to_string(),
                false => i.label.clone(),
            })
            .collect();
        words::uses_items(few_names_text(&items)).to_string()
    })
}
