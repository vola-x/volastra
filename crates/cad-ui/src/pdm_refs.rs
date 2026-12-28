//! References between items in the app: what an assembly's components are
//! in the PDM, as their files' folders in the cache say: a version's
//! folder is pinned to that version, main's folder follows main, a
//! branch's head follows that branch. Switching one is pointing the
//! component at another folder of the same item, which links relative
//! within the cache, so nothing else is rewritten (decision 9). No GPUI.

use crate::app_state::{AppState, OpenDocument};
use crate::pdm_docs::{DocLink, FileLink, Line, LinkStamp, link_of};
use cad_core::ids::DocId;
use cad_core::units::Units;
use cad_words::ui::pdm_refs as words;
use futures::FutureExt as _;
use pdm_protocol::{Follow, ItemId, RefKind, Reference};
use serde_json::{Value, json};
use std::collections::BTreeMap;

impl AppState {
    /// What the file at `path` is in the cache, read once and checked
    /// again after anything comes back from the PDM or the engine
    /// (`Docs::file_links`): the tree and the Models tab ask it every
    /// frame.
    pub(crate) fn pdm_file_link(&self, path: &std::path::Path) -> Option<DocLink> {
        let docs = &self.pdm.docs;
        let now = docs.file_links_seen.get();
        let mut links = docs.file_links.borrow_mut();
        if let Some(f) = links.get_mut(path) {
            if f.seen == now {
                return f.link.clone();
            }
            let stamp = LinkStamp::of(path);
            if stamp == f.stamp {
                f.seen = now;
                return f.link.clone();
            }
        }
        let root = self.pdm_cache_root()?;
        let f = FileLink {
            stamp: LinkStamp::of(path),
            link: link_of(&root, path),
            seen: now,
        };
        let link = f.link.clone();
        links.insert(path.to_path_buf(), f);
        link
    }
}

/// One component's part in the PDM.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentRef {
    /// The components using it (each instance).
    pub names: Vec<cad_core::ids::ObjectName>,
    pub label: String,
    pub link: DocLink,
}

impl ComponentRef {
    /// What it follows, as a reference says it.
    pub fn follows(&self) -> Option<Follow> {
        match self.link.line {
            Line::Main => Some(Follow::Main),
            Line::Branch(b) => Some(Follow::Branch(b)),
            Line::Version => None,
        }
    }
}

/// An assembly's components that are the PDM items, one entry per item
/// and folder (instances counted), in the tree's order.
pub fn components(s: &AppState, d: &OpenDocument) -> Vec<ComponentRef> {
    let Some(a) = d.state.assembly.as_ref() else {
        return vec![];
    };
    let mut out: Vec<ComponentRef> = Vec::new();
    for c in &a.components {
        let Some(path) = c.part.path.as_ref() else {
            continue;
        };
        let Some(link) = s.pdm_file_link(path) else {
            continue;
        };
        match out.iter_mut().find(|r| {
            r.link.item == link.item && r.link.line == link.line && r.link.version == link.version
        }) {
            Some(r) => r.names.push(c.name.clone()),
            None => out.push(ComponentRef {
                names: vec![c.name.clone()],
                label: c.part.label.clone(),
                link,
            }),
        }
    }
    out
}

/// What an assembly uses that is not an item: each
/// component's part or sub-assembly whose file is not in the cache, or was
/// not found, or was never saved, once a file. The commit's manifest says
/// them and the server refuses a version using any: nobody else could open
/// it.
pub(crate) fn outside(s: &AppState, d: &OpenDocument) -> Vec<pdm_protocol::OutsideFile> {
    let Some(a) = d.state.assembly.as_ref() else {
        return vec![];
    };
    let mut seen: std::collections::BTreeSet<&std::path::Path> = Default::default();
    let mut out: Vec<pdm_protocol::OutsideFile> = Vec::new();
    for InFile { part, .. } in in_its_file(a) {
        if let Some(path) = part.path.as_deref() {
            if !seen.insert(path) || s.pdm_file_link(path).is_some() {
                continue;
            }
        } else if out.iter().any(|o| o.label == part.label) {
            continue;
        }
        out.push(pdm_protocol::OutsideFile {
            label: part.label.clone(),
            kind: RefKind::Component,
            missing: part.missing,
        });
    }
    out
}

/// A use of a file in an assembly's.
#[derive(Clone, Copy)]
struct InFile<'a> {
    part: &'a cad_core::assembly::PartLink,
    /// What the engine read of it; none: not read.
    linked: Option<&'a cad_core::assembly::LinkedPart>,
    /// The assembly's component it is, or is in.
    top: &'a cad_core::assembly::Component,
    /// It is that component, not one in a virtual sub-assembly.
    own: bool,
    /// Suppressed in the virtual sub-assembly it is in, or that one is.
    suppressed: bool,
}

/// What an assembly's file uses by other files: its components, and those of
/// the virtual sub-assemblies kept in it, at any depth. A
/// virtual one is no file of its own, so it is none of them.
fn in_its_file(a: &cad_core::assembly::Assembly) -> Vec<InFile<'_>> {
    use cad_core::assembly::{InnerComponent, LinkedPart};
    fn under<'a>(
        sub: &'a [InnerComponent],
        linked: Option<&'a LinkedPart>,
        of: InFile<'a>,
        out: &mut Vec<InFile<'a>>,
    ) {
        for c in sub {
            let linked = linked.and_then(|l| l.parts.get(&c.part.key()));
            let one = InFile {
                part: &c.part,
                linked,
                suppressed: of.suppressed || c.suppressed,
                own: false,
                ..of
            };
            match c.part.inside {
                true => under(c.sub.as_deref().unwrap_or_default(), linked, one, out),
                false => out.push(one),
            }
        }
    }
    let mut out = vec![];
    for c in &a.components {
        let linked = a.parts.get(&c.part.key());
        let one = InFile {
            part: &c.part,
            linked,
            top: c,
            suppressed: false,
            own: true,
        };
        match c.part.inside {
            true => under(c.sub.as_deref().unwrap_or_default(), linked, one, &mut out),
            false => out.push(one),
        }
    }
    out
}

/// The files used inside the virtual sub-assemblies of `a` that `now` says are
/// elsewhere, each as it is named there with where it is: what
/// `AppState::relink_inside` takes.
pub(crate) fn used_inside(
    a: &cad_core::assembly::Assembly,
    now: impl Fn(&std::path::Path) -> Option<std::path::PathBuf>,
) -> Vec<(std::path::PathBuf, std::path::PathBuf)> {
    let mut out: Vec<(std::path::PathBuf, std::path::PathBuf)> = vec![];
    for f in in_its_file(a).into_iter().filter(|f| !f.own) {
        let Some(path) = f.part.path.as_ref() else {
            continue;
        };
        if out.iter().all(|(was, _)| was != path)
            && let Some(to) = now(path)
        {
            out.push((path.clone(), to));
        }
    }
    out
}

/// What a drawing shows that is not an item: each model
/// whose file is not in the cache, or was not found, once a file.
pub(crate) fn drawing_outside(
    s: &AppState,
    e: &crate::drawing_edit::DrawingEditor,
) -> Vec<pdm_protocol::OutsideFile> {
    let mut seen: std::collections::BTreeSet<std::path::PathBuf> = Default::default();
    let mut out: Vec<pdm_protocol::OutsideFile> = Vec::new();
    for link in &e.drawing.models {
        let path = e
            .models
            .get(&link.id)
            .filter(|m| !m.missing)
            .and_then(|m| s.doc(m.doc))
            .and_then(|d| d.state.path.clone())
            .or_else(|| link.path.as_ref().map(std::path::PathBuf::from));
        if let Some(p) = &path
            && (!seen.insert(p.clone()) || s.pdm_file_link(p).is_some())
        {
            continue;
        }
        out.push(pdm_protocol::OutsideFile {
            missing: path.as_deref().is_none_or(|p| !p.is_file()),
            label: link.label.clone(),
            kind: RefKind::Model,
        });
    }
    out
}

/// One use of a part or a sub-assembly in one configuration of the assembly.
#[derive(Clone, Copy)]
struct UseIn {
    /// The assembly's configuration; none: it has no list.
    configuration: Option<u64>,
    suppressed: bool,
    /// Which of its part's configurations it is; none: the part has one.
    part: Option<u64>,
}

/// What component `c` is in each configuration of `d`, the one showing first.
fn in_each(d: &OpenDocument, c: &cad_core::assembly::Component) -> Vec<UseIn> {
    let linked = d.use_of(c).filter(|l| !l.configurations.is_empty());
    let named = |id: Option<cad_core::ids::ConfigurationId>| {
        let all = &linked?.configurations;
        let of = all.iter().find(|x| Some(x.id) == id);
        of.or(all.iter().find(|x| x.default)).map(|x| x.id.0)
    };
    let here = UseIn {
        configuration: None,
        suppressed: c.suppressed || c.left_out,
        part: linked.and_then(|l| l.configuration).map(|id| id.0),
    };
    let listed = d.configurations();
    if listed.len() < 2 {
        return vec![here];
    }
    let mut out: Vec<UseIn> = (listed.iter())
        .map(|x| {
            let there = c.uses_elsewhere.iter().find(|u| u.configuration == x.id);
            UseIn {
                configuration: Some(x.id.0),
                suppressed: there.map_or(here.suppressed, |u| u.suppressed),
                part: there.map_or(here.part, |u| named(u.uses)),
            }
        })
        .collect();
    let showing = listed.iter().position(|x| x.showing).unwrap_or(0);
    out.swap(0, showing);
    out
}

/// One item's reference as it is counted.
struct Counted {
    reference: Reference,
    /// How many are not suppressed in each of the assembly's configurations.
    used: BTreeMap<Option<u64>, u32>,
    /// Of each of the item's configurations, in the order first met, how many
    /// there are in each of the assembly's and how many not suppressed.
    configurations: Vec<(u64, BTreeMap<Option<u64>, (u32, u32)>)>,
    /// Its sets in each of the assembly's configurations,
    /// `in_default` of each how many are not suppressed there.
    sets: BTreeMap<Option<u64>, Vec<pdm_protocol::UsedSet>>,
}

impl Counted {
    fn new(link: &DocLink) -> Counted {
        let follows = match link.line {
            Line::Main => Some(Follow::Main),
            Line::Branch(b) => Some(Follow::Branch(b)),
            Line::Version => None,
        };
        Counted {
            reference: Reference {
                item: link.item,
                version: link.version,
                follows,
                kind: RefKind::Component,
                count: 0,
                in_default: None,
                configurations: vec![],
                sets: vec![],
            },
            used: BTreeMap::new(),
            configurations: vec![],
            sets: BTreeMap::new(),
        }
    }

    /// One more, as it is in each of the assembly's configurations.
    fn one(&mut self, each: &[UseIn]) {
        self.reference.count += 1;
        for u in each {
            let used = u32::from(!u.suppressed);
            *self.used.entry(u.configuration).or_default() += used;
            let Some(part) = u.part else {
                continue;
            };
            let at = match self.configurations.iter().position(|c| c.0 == part) {
                Some(i) => i,
                None => {
                    self.configurations.push((part, BTreeMap::new()));
                    self.configurations.len() - 1
                }
            };
            let n = self.configurations[at]
                .1
                .entry(u.configuration)
                .or_default();
            n.0 += 1;
            n.1 += used;
        }
    }

    /// The set of an algorithmic part's arguments one is in one of them.
    fn set(&mut self, u: &UseIn, set: &cad_core::algo::SetUse, units: Units) {
        let list = self.sets.entry(u.configuration).or_default();
        let key = cad_core::algo::key(&set.values);
        let used = u32::from(!u.suppressed);
        match list.iter_mut().find(|u| u.key == key) {
            Some(u) => {
                u.count += 1;
                u.in_default = Some(u.in_default.unwrap_or(0) + used);
            }
            None => list.push(pdm_protocol::UsedSet {
                key,
                values: set.values.clone(),
                part_number: set.part_number.clone(),
                label: crate::app_component_args::set_label(set, units),
                count: 1,
                in_default: Some(used),
            }),
        }
    }

    /// The reference: each count the most any one of the assembly's
    /// configurations has, and how many `default` uses, which a bill of
    /// materials lists.
    fn into_reference(self, default: Option<u64>) -> Reference {
        let mut r = self.reference;
        let said = |n: u32, of: u32| (n != of).then_some(n);
        r.in_default = said(self.used.get(&default).copied().unwrap_or(0), r.count);
        for (id, per) in self.configurations {
            let count = per.values().map(|n| n.0).max().unwrap_or(0);
            r.configurations.push(pdm_protocol::UsedConfiguration {
                id,
                count,
                in_default: said(per.get(&default).map_or(0, |n| n.1), count),
            });
        }
        for (config, u) in (self.sets.into_iter())
            .flat_map(|(config, sets)| sets.into_iter().map(move |u| (config, u)))
        {
            let here = u.in_default.filter(|_| config == default).unwrap_or(0);
            match r.sets.iter_mut().find(|x| x.key == u.key) {
                Some(x) => {
                    x.count = x.count.max(u.count);
                    x.in_default = x.in_default.max(Some(here));
                }
                None => r.sets.push(pdm_protocol::UsedSet {
                    in_default: Some(here),
                    ..u
                }),
            }
        }
        for s in &mut r.sets {
            s.in_default = s.in_default.filter(|n| *n != s.count);
        }
        r
    }
}

/// What `d` references in the PDM, for its commit's manifest: each
/// component's item at its version, what it follows, how many.
pub(crate) fn references(s: &AppState, d: &OpenDocument) -> Vec<Reference> {
    let mut by: BTreeMap<(ItemId, String), Counted> = BTreeMap::new();
    let key = |l: &DocLink| (l.item, format!("{:?}{}", l.line, l.version.0));
    for r in components(s, d) {
        let counted = by.entry(key(&r.link)).or_insert(Counted::new(&r.link));
        for name in &r.names {
            let Some(c) = d.state.assembly.as_ref().and_then(|a| a.component(name)) else {
                continue;
            };
            let each = in_each(d, c);
            counted.one(&each);
            // which set of an algorithmic part's arguments
            // in each configuration, where its arguments
            // follow variables that vary: what a release
            // bakes, and where-used says
            for (config, set) in crate::app_component_args::sets_by_configuration(d, name) {
                let config = config.map(|c| c.0);
                if let Some(u) = each.iter().find(|u| u.configuration == config) {
                    counted.set(u, &set, d.units);
                }
            }
        }
    }
    // and what its virtual sub-assemblies use, which its file holds: the same in every configuration of the assembly but
    // where the virtual one is suppressed
    for f in d.state.assembly.iter().flat_map(in_its_file) {
        let link = f.part.path.as_deref().filter(|_| !f.own);
        let Some(link) = link.and_then(|p| s.pdm_file_link(p)) else {
            continue;
        };
        let part = f
            .linked
            .filter(|l| !l.configurations.is_empty())
            .and_then(|l| l.configuration)
            .map(|id| id.0);
        let each: Vec<UseIn> = in_each(d, f.top)
            .into_iter()
            .map(|u| UseIn {
                suppressed: u.suppressed || f.suppressed,
                part,
                ..u
            })
            .collect();
        let counted = by.entry(key(&link)).or_insert(Counted::new(&link));
        counted.one(&each);
        if let Some(set) = f.linked.and_then(|l| l.algo.as_ref()) {
            for u in &each {
                counted.set(u, set, d.units);
            }
        }
    }
    let default = match d.configurations() {
        [] | [_] => None,
        many => many.iter().find(|c| c.default).map(|c| c.id.0),
    };
    by.into_values()
        .map(|c| c.into_reference(default))
        .collect()
}

/// The parts and sub-assemblies `d` keeps in its own file, for its commit's
/// manifest: each once, with how many the default
/// configuration uses, what it is made of and, as `weighed` measured it, what
/// it weighs.
pub(crate) fn virtual_parts(
    s: &AppState,
    d: &OpenDocument,
    weighed: Option<&cad_protocol::evaluate::MassPropertiesResult>,
) -> Vec<pdm_protocol::VirtualPart> {
    let Some(a) = d.state.assembly.as_ref() else {
        return vec![];
    };
    let default = match d.configurations() {
        [] | [_] => None,
        many => many.iter().find(|c| c.default).map(|c| c.id.0),
    };
    let mut out: Vec<pdm_protocol::VirtualPart> = Vec::new();
    for c in a.components.iter().filter(|c| c.part.inside) {
        let mut key = virtual_key(&c.part);
        // one body of it, a part of its own
        if let Some(b) = &c.body {
            key = format!("{key}/{b}");
        }
        let each = in_each(d, c);
        let here = each.iter().find(|u| u.configuration == default);
        let qty = u32::from(here.is_some_and(|u| !u.suppressed));
        if let Some(there) = out.iter_mut().find(|v| v.key == key) {
            there.qty += qty;
            continue;
        }
        let linked = a.parts.get(&c.part.key());
        let of_mesh = Mesh {
            drawn: d.drawn_of(c).map(|x| x.bodies).unwrap_or_default(),
            weighed: weighed.and_then(|w| w.parts.get(&c.part.key()).map(Vec::as_slice)),
        };
        let n = linked.map_or(0, |l| l.bodies.len());
        let its = |i: &usize| {
            let id = linked.and_then(|l| l.bodies.get(*i)).map(|b| &b.id);
            c.body.is_none() || c.body.as_ref() == id
        };
        let mut v = virtual_part(s, &c.part, linked, c.sub.as_deref(), &of_mesh, 0..n, &its);
        if let Some(b) = &c.body {
            v.title = c.label.clone();
            let numbers = linked.and_then(|l| l.numbers.get(b.as_str()));
            v.part_number = numbers.map(|n| n[0].clone()).filter(|n| !n.is_empty());
        }
        out.push(pdm_protocol::VirtualPart { key, qty, ..v });
    }
    out
}

/// What names a virtual part for good: its file's name in its assembly's own
/// folder, which is another place each time the assembly opens, with the
/// configuration of it used.
fn virtual_key(p: &cad_core::assembly::PartLink) -> String {
    let name = p.path.as_ref().and_then(|p| p.file_name());
    match (name, p.shared_key().strip_prefix(&p.part_key())) {
        (Some(n), Some(used)) => format!("{}{used}", n.to_string_lossy()),
        _ => p.shared_key(),
    }
}

/// A component's mesh, by which what is in it is said and weighed.
struct Mesh<'a> {
    drawn: Vec<crate::assembly_edit::DrawnBody>,
    weighed: Option<&'a [cad_protocol::evaluate::BodyMass]>,
}

/// One of a virtual part, its bodies `at` in the mesh of the component it is,
/// or is in, those that are `its`; how many there are is the caller's.
fn virtual_part(
    s: &AppState,
    part: &cad_core::assembly::PartLink,
    linked: Option<&cad_core::assembly::LinkedPart>,
    sub: Option<&[cad_core::assembly::InnerComponent]>,
    mesh: &Mesh,
    at: std::ops::Range<usize>,
    its: &dyn Fn(&usize) -> bool,
) -> pdm_protocol::VirtualPart {
    let mut properties = linked.map(|l| l.properties.clone()).unwrap_or_default();
    properties.retain(|_, v| !v.trim().is_empty());
    let mut part_number = properties.remove("part_number");
    // an algorithmic part's is its script's, for the arguments used
    if let Some(set) = linked.and_then(|l| l.algo.as_ref()) {
        part_number = set.part_number.clone();
    }
    let mut out = pdm_protocol::VirtualPart {
        key: virtual_key(part),
        title: part.label.clone(),
        kind: pdm_protocol::ItemKind::Part,
        qty: 0,
        part_number,
        properties,
        mass_kg: None,
        uses: vec![],
        virtual_parts: vec![],
    };
    let Some(sub) = sub else {
        let bodies = at.filter(its);
        let (made_of, kg) = crate::evaluate::made_of_and_mass(&mesh.drawn, mesh.weighed, bodies);
        if !made_of.is_empty() {
            (out.properties).insert("material".into(), made_of.join(", "));
        }
        out.mass_kg = kg;
        return out;
    };
    out.kind = pdm_protocol::ItemKind::Assembly;
    let mut from = at.start;
    for c in sub {
        let bodies = from..from + c.bodies as usize;
        from = bodies.end;
        if c.suppressed {
            continue;
        }
        let linked = linked.and_then(|l| l.parts.get(&c.part.key()));
        if c.part.inside {
            let v = virtual_part(s, &c.part, linked, c.sub.as_deref(), mesh, bodies, &|_| {
                true
            });
            match out.virtual_parts.iter_mut().find(|x| x.key == v.key) {
                Some(x) => x.qty += 1,
                None => (out.virtual_parts).push(pdm_protocol::VirtualPart { qty: 1, ..v }),
            }
            continue;
        }
        let Some(link) = (c.part.path.as_deref()).and_then(|p| s.pdm_file_link(p)) else {
            continue;
        };
        // as `references` counts it
        let u = pdm_protocol::VirtualUse {
            item: link.item,
            set: linked
                .and_then(|l| l.algo.as_ref())
                .map(|set| cad_core::algo::key(&set.values)),
            configuration: linked
                .filter(|l| !l.configurations.is_empty())
                .and_then(|l| l.configuration)
                .map(|id| id.0),
            qty: 1,
        };
        let same = |x: &&mut pdm_protocol::VirtualUse| {
            (x.item, &x.set, x.configuration) == (u.item, &u.set, u.configuration)
        };
        match out.uses.iter_mut().find(same) {
            Some(x) => x.qty += 1,
            None => out.uses.push(u),
        }
    }
    out
}

/// Which of the item's configurations a use is of, in words ("80 mm ×2,
/// 60 mm"), named as the item's shown version lists them; none where it
/// says none or the item is not known here.
pub fn used_configurations(s: &AppState, item: ItemId, u: &pdm_protocol::Use) -> Option<String> {
    // an algorithmic part's sets of arguments, each by its
    // part number and the values that are not its defaults: "SO-4-20 (M4,
    // 20 mm) ×4, SO-3-12"
    if !u.reference.sets.is_empty() {
        let words: Vec<String> = u
            .reference
            .sets
            .iter()
            .map(|x| {
                let name = match (&x.part_number, x.label.is_empty()) {
                    (Some(n), true) => n.clone(),
                    (Some(n), false) => cad_words::app::with_aside(&x.label, &n).to_string(),
                    (None, false) => x.label.clone(),
                    (None, true) => words::ITS_DEFAULTS.text().to_owned(),
                };
                match x.count {
                    0 | 1 => name,
                    n => format!("{name} ×{n}"),
                }
            })
            .collect();
        return Some(words.join(cad_words::app::LIST_SEPARATOR.text()));
    }
    if u.reference.configurations.is_empty() {
        return None;
    }
    let listed = &s.pdm.summary(item)?.configurations;
    let words: Vec<String> = u
        .reference
        .configurations
        .iter()
        .map(|c| {
            let name = listed.iter().find(|x| x.id == c.id).map_or_else(
                || words::A_CONFIGURATION_IT_NO_LONGER_HAS.text().to_owned(),
                |x| x.name.clone(),
            );
            match c.count {
                0 | 1 => name,
                n => format!("{name} ×{n}"),
            }
        })
        .collect();
    Some(words.join(cad_words::app::LIST_SEPARATOR.text()))
}

/// What uses configuration `id` of `item`, as where-used last said: each
/// user's title and how many times, for a delete to refuse by.
pub fn users_of_configuration(s: &AppState, item: ItemId, id: u64) -> Vec<String> {
    s.pdm
        .details
        .get(&item)
        .map(|d| {
            d.uses
                .iter()
                .filter_map(|u| {
                    let c = u.reference.configurations.iter().find(|c| c.id == id)?;
                    Some(match c.count {
                        0 | 1 => u.title.clone(),
                        n => format!("{} (×{n})", u.title),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A release of the item newer than the version `c` is pinned to (the
/// tree's ↑ mark); `None` when it follows a line or uses the newest.
pub fn newer_release(s: &AppState, c: &ComponentRef) -> Option<pdm_protocol::Revision> {
    if c.link.line != Line::Version {
        return None;
    }
    let main = s.pdm.summary(c.link.item)?.main.clone()?;
    if main.version == c.link.version {
        return None;
    }
    let detail = s.pdm.details.get(&c.link.item);
    let since = detail.and_then(|d| d.version(c.link.version)).map(|v| {
        v.revisions
            .iter()
            .map(|r| r.at)
            .max()
            .unwrap_or(v.created_at)
    });
    match since {
        Some(at) if at >= main.at => None,
        _ => Some(main),
    }
}

/// What a component uses, said short: `A · v5`, `v12`.
pub fn uses_words(s: &AppState, c: &ComponentRef) -> String {
    let v = s
        .pdm
        .details
        .get(&c.link.item)
        .and_then(|d| d.version(c.link.version));
    let rev = v.and_then(|v| v.revisions.iter().max_by_key(|r| r.at));
    match (rev, v) {
        (Some(r), Some(v)) => words::label_v_number(&r.label, &v.number).to_string(),
        (None, Some(v)) => format!("v{}", v.number),
        _ => String::new(),
    }
}

/// One way a component's reference can go, in its popover: what it
/// says, whether it is the one used, and the command.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub label: String,
    pub detail: String,
    pub current: bool,
    /// A release newer than the one pinned.
    pub newer: bool,
    /// Opens a list to pick from (a branch, a version).
    pub more: bool,
    pub command: &'static str,
    pub args: Value,
}

/// The ways `c` can go, the one used first; `assembly` is the assembly's
/// name, as the choices speak of it.
pub fn choices(s: &AppState, doc: DocId, c: &ComponentRef, assembly: &str) -> Vec<Choice> {
    let item = c.link.item;
    let names: Vec<String> = c.names.iter().map(|n| n.to_string()).collect();
    let args = |extra: Value| {
        let mut a = json!({ "doc": doc.0, "item": item, "components": names });
        if let (Some(m), Value::Object(e)) = (a.as_object_mut(), extra) {
            m.extend(e);
        }
        a
    };
    let detail = s.pdm.details.get(&item);
    let main = s.pdm.summary(item).and_then(|x| x.main.clone());
    let main_words = main.as_ref().map(|m| {
        let n = detail
            .and_then(|d| d.version(m.version))
            .map(|v| words::v_number(&v.number).to_string())
            .unwrap_or_default();
        (m.label.clone(), n)
    });
    let used = uses_words(s, c);
    let rev = detail
        .and_then(|d| d.version(c.link.version))
        .and_then(|v| v.revisions.iter().max_by_key(|r| r.at))
        .map(|r| r.label.clone());
    let mut out = Vec::new();
    let branch_name = |b: pdm_protocol::BranchId| {
        detail
            .and_then(|d| d.item.as_ref())
            .and_then(|i| i.branches.iter().find(|x| x.id == b))
            .map(|x| x.name.clone())
            .unwrap_or_else(|| words::ITS_BRANCH.text().into())
    };
    let work = s.pdm_work_of(item);
    let follow_main = |current: bool| Choice {
        label: match &main_words {
            Some((label, _)) => words::follow_main_label_now(&label).to_string(),
            None => words::FOLLOW_MAIN.text().into(),
        },
        detail: words::ALWAYS_THE_LATEST_PRODUCTION_RELEASE.text().into(),
        current,
        newer: false,
        more: false,
        command: "pdm.reference_follow",
        args: args(json!({ "line": "main" })),
    };
    match c.link.line {
        Line::Version => {
            out.push(Choice {
                label: match &rev {
                    Some(_) => words::revision_used(&used).to_string(),
                    None => used.clone(),
                },
                detail: match &rev {
                    Some(r) => words::pinned_to_r(&r).to_string(),
                    None => words::pinned_to_used(&used).to_string(),
                },
                current: true,
                newer: false,
                more: false,
                command: "pdm.dismiss",
                args: json!({}),
            });
            if let Some(m) = newer_release(s, c) {
                let n = detail
                    .and_then(|d| d.version(m.version))
                    .map(|v| words::v_number(&v.number).to_string())
                    .unwrap_or_default();
                out.push(Choice {
                    label: words::revision_label_n(&m.label, &n).to_string(),
                    detail: words::THE_NEWER_RELEASE_OTHER_ASSEMBLIES_KEEP.text().into(),
                    current: false,
                    newer: true,
                    more: false,
                    command: "pdm.reference_move_to_release",
                    args: args(json!({})),
                });
            }
            if main.is_some() {
                out.push(follow_main(false));
            }
        }
        Line::Main => {
            out.push(follow_main(true));
            out.push(Choice {
                label: words::pin_to_used(&used).to_string(),
                detail: words::NEWER_VERSIONS_DO_NOT_CHANGE_IT.text().into(),
                current: false,
                newer: false,
                more: false,
                command: "pdm.reference_pin",
                args: args(json!({})),
            });
        }
        Line::Branch(b) => {
            let name = branch_name(b);
            // a branch locked here: its head is the working copy, so it is
            // the work saved and not committed that shows
            let (label, said) = match work.iter().find(|w| w.branch == b) {
                Some(w) if c.link.editing => (
                    words::your_work_on_name_words(&name, &w.words).to_string(),
                    words::what_you_saved_and_have_not(&assembly).to_string(),
                ),
                _ => (
                    words::follow_name_used_now(&name, &used).to_string(),
                    words::its_latest_commit_released_or_not(&assembly).to_string(),
                ),
            };
            out.push(Choice {
                label,
                detail: said,
                current: true,
                newer: false,
                more: false,
                command: "pdm.dismiss",
                args: json!({}),
            });
            out.push(Choice {
                label: words::pin_to_used(&used).to_string(),
                detail: words::NEWER_VERSIONS_DO_NOT_CHANGE_IT.text().into(),
                current: false,
                newer: false,
                more: false,
                command: "pdm.reference_pin",
                args: args(json!({})),
            });
            if main.is_some() {
                out.push(follow_main(false));
            }
        }
    }
    // the work saved and not committed of a branch locked here, as the part's
    // tab has it (it could not be picked), unless it is used already
    for w in &work {
        if c.link.line == Line::Branch(w.branch) && c.link.editing {
            continue;
        }
        out.push(Choice {
            label: words::your_work_on_branch_words(&branch_name(w.branch), &w.words).to_string(),
            detail: words::what_you_saved_and_have_not_2(
                &assembly,
                &(if w.unsaved {
                    words::SAVE_THE_PART_TO_BRING_IN.text()
                } else {
                    ""
                }),
            )
            .to_string(),
            current: false,
            newer: false,
            more: false,
            command: "pdm.reference_follow",
            args: args(json!({ "line": { "branch": w.branch } })),
        });
    }
    out.push(Choice {
        label: words::FOLLOW_A_BRANCH.text().into(),
        detail: words::its_latest_commit_released_or_not(&assembly).to_string(),
        current: false,
        newer: false,
        more: true,
        command: "pdm.ui",
        args: args(json!({ "what": "menu", "which": "reference_branch" })),
    });
    out.push(Choice {
        label: words::A_VERSION.text().into(),
        detail: words::PIN_TO_ANY_COMMITTED_VERSION.text().into(),
        current: false,
        newer: false,
        more: true,
        command: "pdm.ui",
        args: args(json!({ "what": "menu", "which": "reference_version" })),
    });
    out
}

/// A branch of an item locked here, open in a tab: its head in the cache is
/// the working copy, the work saved and not committed.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkCopy {
    pub branch: pdm_protocol::BranchId,
    /// Its version said as the tab says it: `v4`, `v4→` changed since.
    pub words: String,
    /// The tab has work its file lacks yet.
    pub unsaved: bool,
}

impl AppState {
    /// The branches of `item` locked here and open in a tab, each once.
    pub fn pdm_work_of(&self, item: ItemId) -> Vec<WorkCopy> {
        let mut out: Vec<WorkCopy> = Vec::new();
        for d in &self.documents {
            let Some(l) = self.pdm_link(d.id) else {
                continue;
            };
            let Some(b) = l.branch().filter(|_| l.item == item && l.editing) else {
                continue;
            };
            if out.iter().any(|w| w.branch == b) {
                continue;
            }
            let words = match self.pdm_where(d.id).and_then(|w| w.version) {
                Some(v) => v,
                None => words::NOTHING_COMMITTED.text().into(),
            };
            out.push(WorkCopy {
                branch: b,
                words,
                unsaved: self.pdm_unsaved(d.id),
            });
        }
        out
    }
}

/// Where a reference is pointed: a version (pinned) or a line's head.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Target {
    Version(pdm_protocol::VersionId),
    Line(Follow),
}

impl AppState {
    /// The components a reference command names (`{"components"}`), else
    /// the selected ones of `item`'s part in the assembly `doc`.
    fn pdm_ref_components(
        &self,
        doc: DocId,
        item: Option<ItemId>,
        args: &Value,
    ) -> Result<(ItemId, Vec<cad_core::ids::ObjectName>), cad_words::Text> {
        let d = self.doc(doc).ok_or(words::OPEN_AN_ASSEMBLY_FIRST)?;
        if d.state.assembly.is_none() {
            return Err(words::OPEN_AN_ASSEMBLY_FIRST.into());
        }
        let refs = components(self, d);
        let named: Vec<cad_core::ids::ObjectName> = args
            .get("components")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(cad_core::ids::ObjectName::from)
                    .collect()
            })
            .unwrap_or_default();
        let named = if named.is_empty() {
            crate::assembly_state::selected_components(d)
        } else {
            named
        };
        let of = |n: &cad_core::ids::ObjectName| {
            refs.iter()
                .find(|r| r.names.contains(n))
                .map(|r| r.link.item)
        };
        let item = item
            .or_else(|| named.iter().find_map(of))
            .ok_or(words::SELECT_A_COMPONENT_FROM_IMBREX)?;
        let comps: Vec<_> = named.into_iter().filter(|n| of(n) == Some(item)).collect();
        if comps.is_empty() {
            return Err(words::SELECT_A_COMPONENT_FROM_IMBREX.into());
        }
        Ok((item, comps))
    }

    /// A menu closed by Esc (`at` `None`) or by a press outside it (`at`,
    /// window pixels) while a component's reference popover is up: the
    /// menu was the popover's own (its branches, its versions), since a
    /// press anywhere else closes the popover first, so the popover goes
    /// with it, a press only when it is outside the popover too. One Esc
    /// or click leaves the version picker as one thing (it closed on
    /// nothing but a pick).
    pub(crate) fn pdm_menu_closed(&mut self, at: Option<(f32, f32)>) {
        if !matches!(
            self.pdm.view.popover,
            Some(crate::pdm_dialogs::Popover::Reference { .. })
        ) {
            return;
        }
        let inside = at
            .zip(self.pdm.view.popover_box.get())
            .is_some_and(|((x, y), b)| {
                x >= b[0] && y >= b[1] && x <= b[0] + b[2] && y <= b[1] + b[3]
            });
        if !inside {
            self.run("pdm.dismiss", Value::Null);
        }
    }

    /// `pdm.reference_*`, `pdm.insert`: `None` when `id` is not
    /// one of them.
    pub(crate) fn pdm_refs_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            "pdm.reference_follow"
            | "pdm.reference_pin"
            | "pdm.reference_pin_version"
            | "pdm.reference_move_to_release" => self.pdm_reference(id, args),
            "pdm.newer_releases" => self.pdm_newer_releases(),
            "pdm.insert" => self.pdm_insert(args),
            "pdm.import" => self.pdm_import(args),
            _ => return None,
        };
        Some(r)
    }

    /// A drawing's model as a reference: its part's item, version and line.
    pub(crate) fn pdm_model_ref(&self, model: cad_drawing::model::ModelId) -> Option<ComponentRef> {
        let e = self.drawing()?;
        let link = e.drawing.models.iter().find(|l| l.id == model)?;
        let path = e
            .models
            .get(&model)
            .filter(|m| !m.missing)
            .and_then(|m| self.doc(m.doc))
            .and_then(|d| d.state.path.clone())?;
        let dl = self.pdm_file_link(&path)?;
        Some(ComponentRef {
            names: vec![],
            label: link.label.clone(),
            link: dl,
        })
    }

    /// A drawing's model pointed at another version (`{"model"}`): the
    /// version or head fetched, then the model found there (Locate), its
    /// views projected again; dimensions on elements it kept stay
    /// (element ids), any on ones it lost show as lost.
    fn pdm_reference_model(&mut self, id: &str, args: &Value) -> Result<(), cad_words::Text> {
        let model = args
            .get("model")
            .and_then(Value::as_u64)
            .map(|m| cad_drawing::model::ModelId(m as u32))
            .ok_or(cad_words::Text::from(words::WHICH_MODEL))?;
        let drawing = self
            .drawing()
            .map(|e| e.id)
            .ok_or(cad_words::Text::from(words::OPEN_THE_DRAWING_FIRST))?;
        let current = self
            .pdm_model_ref(model)
            .ok_or(cad_words::Text::from(words::ITS_PART_IS_NOT_FROM_IMBREX))?;
        let item = current.link.item;
        let target = match id {
            "pdm.reference_follow" => Target::Line(match args.get("line") {
                Some(v @ Value::Object(_)) => serde_json::from_value::<Follow>(v.clone())
                    .map_err(|e| cad_words::Text::verbatim(e.to_string()))?,
                _ => Follow::Main,
            }),
            "pdm.reference_pin" => Target::Version(current.link.version),
            "pdm.reference_move_to_release" => {
                Target::Version(newer_release(self, &current).map(|m| m.version).ok_or(
                    cad_words::Text::from(words::IT_USES_THE_NEWEST_RELEASE_ALREADY),
                )?)
            }
            _ => Target::Version(
                args.get("version")
                    .and_then(Value::as_str)
                    .and_then(|s| uuid::Uuid::parse_str(s).ok())
                    .map(pdm_protocol::VersionId)
                    .ok_or(cad_words::Text::from(words::WHICH_VERSION))?,
            ),
        };
        let doc = crate::pdm_docs::drawing_doc(drawing);
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why);
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client(
            move |c| {
                async move {
                    let r = match target {
                        Target::Version(v) => c.open(item, v).await,
                        Target::Line(l) => c.follow(item, l).await,
                    };
                    Box::new(move |s: &mut AppState| match r {
                        Ok(path) => {
                            // the drawing showing it: located there, and
                            // nowhere else if it closed meanwhile
                            let Some(i) = s.drawings.iter().position(|e| e.id == drawing) else {
                                return;
                            };
                            s.show_drawing(i);
                            let a = json!({
                                "drawing": drawing.0,
                                "model": model.0,
                                "path": path.display().to_string(),
                            });
                            if let Err(e) = s.run_result("drawing.locate_model", a) {
                                s.pdm_say_failed(e);
                            }
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(s.pdm.away()),
        );
        Ok(())
    }

    fn pdm_reference(&mut self, id: &str, args: &Value) -> Result<(), cad_words::Text> {
        if args.get("model").is_some() {
            return self.pdm_reference_model(id, args);
        }
        let doc = self.pdm_doc_arg(args)?;
        let item = self.pdm_item_arg(args);
        let (item, comps) = self.pdm_ref_components(doc, item, args)?;
        let current = {
            let d = self
                .doc(doc)
                .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
            components(self, d)
                .into_iter()
                .find(|r| r.link.item == item && comps.iter().any(|n| r.names.contains(n)))
                .ok_or(cad_words::Text::from(words::SELECT_A_COMPONENT_FROM_IMBREX))?
        };
        let target = match id {
            "pdm.reference_follow" => Target::Line(match args.get("line") {
                Some(v @ Value::Object(_)) => serde_json::from_value::<Follow>(v.clone())
                    .map_err(|e| cad_words::Text::verbatim(e.to_string()))?,
                _ => Follow::Main,
            }),
            "pdm.reference_pin" => Target::Version(current.link.version),
            "pdm.reference_move_to_release" => {
                Target::Version(newer_release(self, &current).map(|m| m.version).ok_or(
                    cad_words::Text::from(words::IT_USES_THE_NEWEST_RELEASE_ALREADY),
                )?)
            }
            _ => {
                let by_id = args
                    .get("version")
                    .and_then(Value::as_str)
                    .and_then(|s| uuid::Uuid::parse_str(s).ok())
                    .map(pdm_protocol::VersionId);
                let by_number = args.get("number").and_then(Value::as_u64).and_then(|n| {
                    self.pdm
                        .details
                        .get(&item)?
                        .versions
                        .iter()
                        .find(|v| u64::from(v.number) == n)
                        .map(|v| v.id)
                });
                Target::Version(by_id.or(by_number).ok_or(cad_words::Text::from(
                    words::PICK_THE_VERSION_FROM_THE_COMPONENTS,
                ))?)
            }
        };
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why);
        }
        self.pdm.view.popover = None;
        self.pdm_point(doc, comps, item, target);
        Ok(())
    }

    /// Brings the version or head into the cache, then points the
    /// components at it (one undo step of the assembly).
    pub(crate) fn pdm_point(
        &mut self,
        doc: DocId,
        comps: Vec<cad_core::ids::ObjectName>,
        item: ItemId,
        target: Target,
    ) {
        let title = self
            .pdm
            .summary(item)
            .map(|s| s.title.clone())
            .unwrap_or_else(|| words::THE_PART.text().into());
        self.say_status(words::bringing_title_in(&title), false);
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let r = match target {
                        Target::Version(v) => c.open(item, v).await,
                        Target::Line(l) => c.follow(item, l).await,
                    };
                    Box::new(move |s: &mut AppState| match r {
                        Ok(path) => s.replace_components(doc, comps, path),
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(s.pdm.away()),
        );
    }

    /// The items the active assembly's components are, their versions
    /// and releases asked for once (the tree's marks say them).
    pub(crate) fn pdm_load_used(&mut self) {
        if !self.pdm.online() {
            return;
        }
        let mut want: Vec<ItemId> = match self.active().filter(|d| d.state.assembly.is_some()) {
            Some(d) => components(self, d)
                .into_iter()
                .map(|c| c.link.item)
                .collect(),
            None => vec![],
        };
        // a drawing's models, as its Models tab marks them
        if let Some(e) = self.drawing() {
            let models: Vec<cad_drawing::model::ModelId> =
                e.drawing.models.iter().map(|l| l.id).collect();
            for m in models {
                if let Some(r) = self.pdm_model_ref(m) {
                    want.push(r.link.item);
                }
            }
        }
        want.retain(|i| !self.pdm.details.contains_key(i));
        want.dedup();
        for i in want {
            self.pdm_load_item(i);
        }
    }

    /// Review Newer Releases: the first component pinned to an older
    /// release opened in This Assembly, or that there is none.
    fn pdm_newer_releases(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        if d.state.assembly.is_none() {
            return Err(words::OPEN_AN_ASSEMBLY_FIRST.into());
        }
        let first = components(self, d)
            .into_iter()
            .find(|c| newer_release(self, c).is_some())
            .map(|c| c.link.item);
        match first {
            Some(item) => {
                self.show_properties = true;
                self.pdm.view.pane = crate::pdm_view::PaneTab::ThisPart;
                self.pdm.view.pane_reference = Some(item);
                Ok(())
            }
            None => {
                self.say_status(words::EVERY_COMPONENT_USES_ITS_NEWEST_RELEASE, false);
                Ok(())
            }
        }
    }

    /// Insert from the PDM into the open assembly (`{"item"}`): a released
    /// part or sub-assembly pinned to its newest release, a draft following its
    /// branch. `"place": true` has it follow the pointer until a click puts it
    /// down, as one from Insert Components' list does; `"drop": [x, y, w, h]`
    /// puts it down there, where it was let go in the view.
    /// No item: the dialog with the PDM's library to pick one from. Over a drawing the part becomes one of its models,
    /// as Add Model's list adds an open one.
    fn pdm_insert(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let drawing = self.drawing().map(|e| e.id);
        let doc = match drawing {
            Some(id) => crate::pdm_docs::drawing_doc(id),
            None => self
                .active()
                .filter(|d| d.state.assembly.is_some())
                .map(|d| d.id)
                .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_OR_A_DRAWING))?,
        };
        let into = if drawing.is_some() {
            words::A_DRAWING.text()
        } else {
            words::AN_ASSEMBLY.text()
        };
        let Some(item) = self.pdm_item_arg(args) else {
            if !self.pdm.on() {
                return Err(crate::pdm_state::TURN_ON.into());
            }
            if drawing.is_none() && self.mate_previewing(doc) {
                return Err(crate::app_state::FINISH_FIRST.into());
            }
            self.pdm_open_insert(doc);
            return Ok(());
        };
        // where it goes: following the pointer, or where it was let go
        let place = args.get("place").and_then(Value::as_bool).unwrap_or(false);
        let drop = args.get("drop").cloned().filter(|d| d.is_array());
        if self
            .pdm
            .summary(item)
            .is_some_and(|s| s.kind == pdm_protocol::ItemKind::Drawing)
        {
            return Err(words::only_parts_and_assemblies_go_into(&into));
        }
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why);
        }
        let title = self
            .pdm
            .summary(item)
            .map(|s| s.title.clone())
            .unwrap_or_else(|| words::THE_PART.text().into());
        self.say_status(words::bringing_title_in(&title), false);
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client(
            move |c| {
                async move {
                    let r = async {
                        let it = c
                            .call::<pdm_protocol::methods::GetItem>(
                                &pdm_protocol::methods::OnItem { item },
                            )
                            .await?;
                        match &it.summary.main {
                            Some(m) => c.open(item, m.version).await,
                            None => {
                                let b = it
                                    .branches
                                    .iter()
                                    .find(|b| b.head == it.summary.latest)
                                    .map(|b| b.id);
                                match b {
                                    Some(b) => c.follow(item, Follow::Branch(b)).await,
                                    None => c.open(item, it.summary.latest).await,
                                }
                            }
                        }
                    }
                    .await;
                    Box::new(move |s: &mut AppState| match r {
                        // a drawing's model: the part opened as the PDM has
                        // it, its file linking the model to its item, and
                        // added as one from a file is, to the drawing it was
                        // for even if another is in front by now
                        Ok(path) if drawing.is_some() => {
                            let Some(i) = s.drawings.iter().position(|e| Some(e.id) == drawing)
                            else {
                                return;
                            };
                            s.show_drawing(i);
                            let a = json!({ "path": path.display().to_string() });
                            if let Err(e) = s.run_result("drawing.add_model", a) {
                                s.pdm_say_failed(e);
                            }
                        }
                        Ok(path) => {
                            let mut a = json!({ "path": path.display().to_string() });
                            if place || drop.is_some() {
                                a["place"] = json!(true);
                            }
                            if let Some(d) = drop {
                                a["drop"] = d;
                            }
                            if let Err(e) = s.insert_component(doc, &a) {
                                s.pdm_say_failed(e);
                            }
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(s.pdm.away()),
        );
        Ok(())
    }

    /// Import from the PDM into the part `doc` (`{"item", "doc"?}`; the
    /// part showing without `doc`): the item's newest Production release,
    /// else its newest version, as the cache has it, imported as a CAD
    /// part's file is, its bodies to work against. Pinned to that version: Update from File reads it
    /// again. No item: the dialog with the PDM's library, parts alone.
    fn pdm_import(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let doc = match args.get("doc").and_then(Value::as_u64) {
            Some(n) => DocId(n as u32),
            None => self
                .active()
                .filter(|d| d.state.part.is_some())
                .map(|d| d.id)
                .ok_or(cad_words::Text::from(words::OPEN_A_PART_TO_IMPORT_INTO))?,
        };
        let Some(item) = self.pdm_item_arg(args) else {
            if let Some(why) = self.import_from_pdm_not() {
                return Err(why);
            }
            self.pdm_open_import(doc);
            return Ok(());
        };
        let summary = self.pdm.summary(item);
        let title = summary
            .map(|s| s.title.clone())
            .unwrap_or_else(|| words::THE_PART.text().into());
        if let Some(s) = summary.filter(|s| s.kind != pdm_protocol::ItemKind::Part) {
            let what = match s.kind {
                pdm_protocol::ItemKind::Assembly => words::AN_ASSEMBLY.text(),
                _ => words::A_DRAWING.text(),
            };
            return Err(words::title_is_what_import_takes_a(&title, &what));
        }
        self.say_status(words::bringing_title_in(&title), false);
        // its dialog done with: the Import's panel takes over
        if matches!(
            self.pdm.view.dialog,
            Some(crate::pdm_dialogs::Dialog::Insert { import: true, .. })
        ) {
            self.pdm.view.dialog = None;
            self.pdm.view.field = None;
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client(
            move |c| {
                async move {
                    let r = async {
                        let it = c
                            .call::<pdm_protocol::methods::GetItem>(
                                &pdm_protocol::methods::OnItem { item },
                            )
                            .await?;
                        let version = it
                            .summary
                            .main
                            .as_ref()
                            .map_or(it.summary.latest, |m| m.version);
                        c.open(item, version).await
                    }
                    .await;
                    Box::new(move |s: &mut AppState| match r {
                        // into the part it was asked for, still showing
                        Ok(path) => {
                            if s.active().map(|d| d.id) != Some(doc) {
                                s.pdm_say_failed(words::title_came_after_its_part_was(&title));
                            } else if let Err(e) = s.start_import(path, false) {
                                s.pdm_say_failed(e);
                            }
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(s.pdm.away()),
        );
        Ok(())
    }

    /// Import from the PDM's dialog over the part `doc`: Insert from
    /// the PDM's, taking parts alone.
    pub(crate) fn pdm_open_import(&mut self, doc: DocId) {
        self.pdm_open_library(doc, true);
    }

    /// Insert from the PDM's dialog over the assembly or drawing `doc`:
    /// the PDM's library as the pane's Browse lists it (its project),
    /// nothing picked.
    fn pdm_open_insert(&mut self, doc: DocId) {
        self.pdm_open_library(doc, false);
    }

    /// The dialog for Insert or Import (`import`), its search asked anew:
    /// what it takes differs between them.
    fn pdm_open_library(&mut self, doc: DocId, import: bool) {
        self.pdm.pane_found.remove(crate::pdm_pane::INSERT_SEARCH);
        let v = &mut self.pdm.view;
        v.dialog = Some(crate::pdm_dialogs::Dialog::Insert { doc, import });
        v.insert_selected = None;
        v.field = None;
        if let Some(p) = self.pdm.view.pane_project
            && !self.pdm.lists.contains_key(&p)
        {
            self.pdm_load_items(p);
        }
        // every project's list is the server's
        self.pdm_pane_search(crate::pdm_pane::INSERT_SEARCH);
    }

    /// A head moved on (`Notice::HeadMoved`): open assemblies that follow
    /// it and are saved show it at once, reopened with the part tabs on
    /// that head (nothing becomes unsaved); one with
    /// unsaved changes says so and offers to stay on what it shows.
    pub(crate) fn pdm_follow_moved(
        &mut self,
        item: ItemId,
        line: Follow,
        version: pdm_protocol::VersionId,
        was: pdm_protocol::VersionId,
        parts: Vec<DocId>,
    ) {
        let on_line = |l: &DocLink| {
            l.item == item
                && match (l.line, line) {
                    (Line::Main, Follow::Main) => true,
                    (Line::Branch(a), Follow::Branch(b)) => a == b,
                    _ => false,
                }
        };
        let mut clean = Vec::new();
        let mut dirty = Vec::new();
        for d in &self.documents {
            if d.state.assembly.is_none() {
                continue;
            }
            let uses: Vec<ComponentRef> = components(self, d)
                .into_iter()
                .filter(|c| on_line(&c.link))
                .collect();
            if uses.is_empty() {
                continue;
            }
            if self.part_changed(d) {
                dirty.push((d.id, d.state.label.clone(), uses));
            } else {
                clean.push(d.id);
            }
        }
        let title = self
            .pdm
            .summary(item)
            .map(|s| s.title.clone())
            .unwrap_or_else(|| words::A_PART.text().into());
        let n = self
            .pdm
            .details
            .get(&item)
            .and_then(|d| d.version(version))
            .map(|v| format!("v{}", v.number))
            .unwrap_or_else(|| words::A_NEWER_VERSION.text().into());
        let waiting = !dirty.is_empty();
        for (doc, label, uses) in dirty {
            let names: Vec<String> = uses
                .iter()
                .flat_map(|c| c.names.iter().map(|n| n.to_string()))
                .collect();
            // the version it showed before the head moved (the notice's:
            // the head's file already says the new one)
            let actions = vec![(
                words::PIN,
                "pdm.reference_pin_version",
                json!({ "doc": doc.0, "item": item, "components": names, "version": was }),
            )];
            self.pdm_toast_actions(
                words::title_moved_to_n(&n, &title),
                words::label_has_unsaved_changes_so_it(&label, &title),
                actions,
            );
        }
        if waiting {
            // the engine keeps the part loaded for the assembly with
            // unsaved changes: reopened now, the tabs would show the old
            // one under the new version's marks; after its save, they all
            // follow (`pdm_saved`)
            let entry = (item, line, version, was);
            if !self.pdm.docs.moved_waiting.contains(&entry) {
                self.pdm.docs.moved_waiting.push(entry);
            }
            return;
        }
        if clean.is_empty() && parts.is_empty() {
            return;
        }
        for d in &parts {
            self.pdm_relink(*d);
        }
        self.pdm_reopen_together(parts, clean);
    }

    /// Reopens part tabs and the assemblies using them in one job: the
    /// assemblies closed first so nothing holds the old file, the parts
    /// opened first so the assemblies link the new one.
    fn pdm_reopen_together(&mut self, parts: Vec<DocId>, assemblies: Vec<DocId>) {
        let path_of = |s: &AppState, d: DocId| s.doc(d).and_then(|x| x.state.path.clone());
        let parts: Vec<(DocId, std::path::PathBuf)> = parts
            .into_iter()
            .filter_map(|d| Some((d, path_of(self, d)?)))
            .collect();
        let assemblies: Vec<(DocId, std::path::PathBuf)> = assemblies
            .into_iter()
            .filter_map(|d| Some((d, path_of(self, d)?)))
            .collect();
        for (d, _) in parts.iter().chain(&assemblies) {
            if let Some(d) = self.doc_mut(*d) {
                d.let_go_open();
            }
        }
        let task = crate::busy::Task::named(words::OPENING_THE_DOCUMENTS_AGAIN.text());
        self.worker.submit_as(task, move |k| {
            use crate::app_state::{KernelReply, block, human_text};
            use crate::files::FileReply;
            for (d, _) in assemblies.iter().chain(parts.iter()) {
                let _ = block(k.doc_close(*d));
            }
            let mut out = Vec::new();
            for (old, path) in parts.into_iter().chain(assemblies) {
                let r = block(async {
                    let info = k.doc_open(&path).await?;
                    k.doc_tree(info.id).await
                });
                out.push(KernelReply::Files(match r {
                    Ok(tree) => FileReply::Reopened {
                        old,
                        tree: Box::new(tree),
                        changed: false,
                    },
                    Err(e) => FileReply::OpenFailed {
                        path,
                        message: human_text(&e),
                        gone: false,
                    },
                }));
            }
            KernelReply::Many(out)
        });
    }
}

/// What a drawing references in the PDM, for its commit's manifest: each
/// model's item at the version its file is, and what it follows.
pub(crate) fn drawing_references(
    s: &AppState,
    e: &crate::drawing_edit::DrawingEditor,
) -> Vec<Reference> {
    let mut out: Vec<Reference> = Vec::new();
    for link in &e.drawing.models {
        let path = e
            .models
            .get(&link.id)
            .filter(|m| !m.missing)
            .and_then(|m| s.doc(m.doc))
            .and_then(|d| d.state.path.clone())
            .or_else(|| link.path.as_ref().map(std::path::PathBuf::from));
        let Some(l) = path.and_then(|p| s.pdm_file_link(&p)) else {
            continue;
        };
        // the configuration its views show: one part
        // shown as two is one reference naming both
        let shown = link.configuration_used().map(|c| {
            let id = c.id.0;
            pdm_protocol::UsedConfiguration {
                id,
                count: 1,
                in_default: None,
            }
        });
        if let Some(r) = out
            .iter_mut()
            .find(|r| r.item == l.item && r.version == l.version)
        {
            if let Some(u) = shown
                && !r.configurations.iter().any(|x| x.id == u.id)
            {
                r.configurations.push(u);
            }
            continue;
        }
        out.push(Reference {
            kind: RefKind::Model,
            count: 1,
            configurations: shown.into_iter().collect(),
            ..Counted::new(&l).reference
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdm_dialogs::Popover;

    /// A component's versions up, the card drawn at x 100..430, y
    /// 100..500, and the list of versions it opened beside it.
    fn picking() -> AppState {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.pdm.view.popover = Some(Popover::Reference {
            doc: DocId(1),
            item: ItemId::new(),
            components: vec![],
            at: (90.0, 120.0),
        });
        s.pdm
            .view
            .popover_box
            .set(Some([100.0, 100.0, 330.0, 400.0]));
        s.menu = Some(crate::menus::OpenMenu::new((440.0, 300.0), vec![]));
        s
    }

    #[test]
    fn the_version_picker_closes_whole_on_esc_or_a_press_outside_it() {
        // Esc with its list open: the list and the card
        let mut s = picking();
        assert!(s.close_menu());
        s.pdm_menu_closed(None);
        assert_eq!(s.pdm.view.popover, None);
        // a press outside both: both
        let mut s = picking();
        s.close_menu();
        s.pdm_menu_closed(Some((900.0, 700.0)));
        assert_eq!(s.pdm.view.popover, None);
        // a press on the card outside its list: the list alone
        let mut s = picking();
        s.close_menu();
        s.pdm_menu_closed(Some((200.0, 300.0)));
        assert!(matches!(
            s.pdm.view.popover,
            Some(Popover::Reference { .. })
        ));
        // any other popover is left as it is
        let mut s = picking();
        let other = Some(Popover::Bookmarks {
            item: ItemId::new(),
            at: (0.0, 0.0),
        });
        s.pdm.view.popover = other.clone();
        s.close_menu();
        s.pdm_menu_closed(None);
        assert_eq!(s.pdm.view.popover, other);
    }
}
