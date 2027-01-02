//! References through an assembly's components, for a drawing of the
//! assembly: an element of a component's part, kept by the component, the
//! body of the part it is on and the element's lasting id, found again on
//! the part as the assembly holds it now (as a mate finds its sides:
//! `assembly::refind`), its geometry where the component is placed, as the
//! view draws it.
//!
//! Apart from `drawings.rs` on purpose: every kept projection's revision is
//! taken over that file (`drawings::projector`), so a change there makes
//! every saved drawing project again; nothing here does.

use crate::doc::Doc;
use crate::published::{Published, PublishedBody};
use crate::{Answer, Engine, fail, plain, refuse};
use cad_core::ids::{ConfigurationId, DocId, ElementKind, ElementName, ObjectName};
use cad_occt::hlr;
use cad_protocol::RpcError;
use cad_protocol::envelope::ErrorCode;
use cad_protocol::methods::drawing as pd;
use cad_topo::{ElementId, Kind, Reference, Verdict};
use cad_words::engine::drawing_components as words;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

/// What each reference through a component was when it was taken, so one
/// whose id is gone is found where it was. By the component too: two
/// components of one part have the same ids.
#[derive(Default)]
pub struct Store {
    held: HashMap<(DocId, ObjectName, ElementId), Reference>,
    /// The holes of parts whose files are from before they were kept, as of
    /// each file's last save: read once one is asked of.
    older: HashMap<(PathBuf, Option<ConfigurationId>), (SystemTime, Vec<pd::PublishedHole>)>,
}

impl Store {
    /// A document closed: what was kept of its references goes.
    pub fn forget(&mut self, doc: DocId) {
        self.held.retain(|(d, _, _), _| *d != doc);
    }

    /// What is said of the hole element `local` of `kind` of `b`, a body of
    /// `part`, is on.
    fn hole(
        &mut self,
        part: &Published,
        b: &PublishedBody,
        kind: Kind,
        local: u32,
    ) -> Option<pd::HoleCallout> {
        let known = part.holes.as_deref().unwrap_or_default();
        let found = crate::hole_callouts::on(known, b.id, &b.shape, kind, local);
        if found.is_some() || !crate::hole_callouts::round(&b.shape, kind, local) {
            return found;
        }
        // on none, or the file its part was read from does not say
        let (path, used, through) = match &part.inner {
            Some(_) => {
                let (link, through) = crate::assembly::placed_by(part, b.id)?;
                (link.path.clone()?, link.configuration, through)
            }
            None if part.holes.is_some() => return None,
            None => (part.path.clone()?, part.configuration, vec![]),
        };
        let saved = path.metadata().and_then(|m| m.modified()).ok()?;
        let older = self.older.entry((path, used));
        let older = match older {
            std::collections::hash_map::Entry::Occupied(o) if o.get().0 == saved => o.into_mut(),
            at => {
                let holes = crate::published::older_holes(&at.key().0, used);
                at.insert_entry((saved, holes.unwrap_or_default()))
                    .into_mut()
            }
        };
        let here: Vec<pd::PublishedHole> = (older.1.iter())
            .map(|h| pd::PublishedHole {
                body: crate::assembly::body_through(&through, h.body),
                ..h.clone()
            })
            .collect();
        crate::hole_callouts::on(&here, b.id, &b.shape, kind, local)
    }
}

/// Whether a request is about references through components.
pub fn is_through(r: &str) -> bool {
    r.starts_with(pd::THROUGH_COMPONENT)
}

/// The assembly as the view is drawn: a copy of it as another of its
/// configurations, else itself.
fn drawn(
    e: &mut Engine,
    doc: DocId,
    configuration: Option<ConfigurationId>,
) -> Result<&Doc, RpcError> {
    let shown_as = crate::assembly::drawn_as(
        &e.docs,
        &crate::algo::Reads::of(e),
        doc,
        configuration,
        &mut e.drawings.assemblies,
    );
    if let Some(c) = shown_as
        && e.drawings.assemblies.contains_key(&(doc, c))
    {
        return Ok(&e.drawings.assemblies[&(doc, c)].1);
    }
    let d = e.doc(doc)?;
    if d.assembly.is_none() {
        return Err(refuse(words::ONLY_AN_ASSEMBLYS_LINES_ARE_REFERENCED));
    }
    Ok(d)
}

fn kind_of(k: ElementKind) -> Kind {
    match k {
        ElementKind::Vertex => Kind::Vertex,
        ElementKind::Edge => Kind::Edge,
        ElementKind::Face => Kind::Face,
    }
}

fn name_of(kind: Kind, index: u32) -> ElementName {
    ElementName::new(
        match kind {
            Kind::Vertex => ElementKind::Vertex,
            Kind::Edge => ElementKind::Edge,
            Kind::Face => ElementKind::Face,
        },
        index,
    )
}

/// What is kept after the component's name: the body of its part the element
/// is on, then its lasting id (`<body>/id:<hex>`).
fn inner(body: u64, id: ElementId) -> String {
    format!("{body}/id:{}", id.hex())
}

fn parse_inner(inner: &str) -> Option<(u64, ElementId)> {
    let (body, id) = inner.split_once('/')?;
    Some((
        body.parse().ok()?,
        ElementId::from_hex(id.strip_prefix("id:")?)?,
    ))
}

/// `drawing.reference.add` with `component`: each element of the component's
/// part, as the view names it, kept by its lasting id; nothing is written.
pub fn reference_add(e: &mut Engine, p: pd::ReferenceAddParams) -> Answer {
    let Some(component) = p.component.clone() else {
        return Err(fail(ErrorCode::InvalidParams, words::A_COMPONENT_IS_NEEDED));
    };
    let taken: Vec<(u64, Reference)> = {
        let d = drawn(e, p.doc, p.configuration)?;
        let part = crate::assembly::result_of(d, &component)?
            .ok_or_else(|| refuse(words::THAT_PART_IS_NOT_IN_THE))?;
        p.elements
            .iter()
            .map(|el| {
                let gone = || refuse(words::el_is_not_on_the_part(el.as_str()));
                let (k, index) = el.parse().ok_or_else(gone)?;
                let kind = kind_of(k);
                let (body, local) = part.locate(kind, index).ok_or_else(gone)?;
                let r = Reference::to(&body.shape, kind, local)
                    .ok_or_else(|| refuse(words::THAT_ELEMENT_HAS_NO_LASTING_ID))?;
                Ok((body.id, r))
            })
            .collect::<Result<_, RpcError>>()?
    };
    let refs = taken
        .into_iter()
        .map(|(body, r)| {
            let reference = pd::through_component(&component, &inner(body, r.id));
            e.drawing_components
                .held
                .insert((p.doc, component.clone(), r.id), r);
            reference
        })
        .collect();
    plain(pd::ReferenceAddResult {
        refs,
        written: false,
    })
}

/// `drawing.reference.remove` of references through components: forgets what
/// was kept of them; the others go on to `drawings`.
pub fn forget(e: &mut Engine, p: &pd::ReferencesParams) {
    for r in &p.refs {
        if let Some((component, inner)) = pd::component_of(r)
            && let Some((_, id)) = parse_inner(inner)
        {
            e.drawing_components.held.remove(&(p.doc, component, id));
        }
    }
}

/// What one reference finds on its component's part.
enum Found {
    One(u64, Kind, u32),
    Several(Vec<(u64, Kind, u32)>),
    Lost,
}

/// Its own body first, as it was when taken; else, by its id alone, among
/// the bodies of the same part of a sub-assembly (two parts made alike have
/// alike ids: `assembly::refind`): kept, or what it was split or merged into.
fn find(part: &Published, body: u64, id: ElementId, held: Option<&Reference>) -> Found {
    if let Some(r) = held
        && let Some(b) = part.bodies.iter().find(|b| b.id == body)
    {
        match resolve(r, b) {
            Found::Lost => {}
            found => return found,
        }
    }
    // a sub-assembly's body ids carry its component in their upper half
    let own = |b: &&PublishedBody| part.inner.is_none() || b.id >> 32 == body >> 32;
    let mut pieces = vec![];
    for b in part.bodies.iter().filter(own) {
        match cad_topo::resolve_id(id, &b.shape) {
            Some((kind, Verdict::Kept(i))) => return Found::One(b.id, kind, i),
            Some((kind, v)) => pieces.extend(v.all().into_iter().map(|i| (b.id, kind, i))),
            None => {}
        }
    }
    match pieces.as_slice() {
        [] => Found::Lost,
        [(b, k, i)] => Found::One(*b, *k, *i),
        _ => Found::Several(pieces),
    }
}

/// Every piece descended from `id` in the part's bodies (those of the same
/// part of a sub-assembly), the one keeping it too
/// (`ReferencesParams::pieces`).
fn find_pieces(part: &Published, body: u64, id: ElementId) -> Found {
    let own = |b: &&PublishedBody| part.inner.is_none() || b.id >> 32 == body >> 32;
    let mut pieces = vec![];
    for b in part.bodies.iter().filter(own) {
        if let Some((kind, v)) = cad_topo::pieces_of(id, &b.shape) {
            pieces.extend(v.into_iter().map(|i| (b.id, kind, i)));
        }
    }
    match pieces.as_slice() {
        [] => Found::Lost,
        [(b, k, i)] => Found::One(*b, *k, *i),
        _ => Found::Several(pieces),
    }
}

/// Verdict on one body, as `drawings::judged` gives it.
fn resolve(r: &Reference, b: &PublishedBody) -> Found {
    match cad_topo::resolve(r, &b.shape) {
        Verdict::Kept(i) | Verdict::Found(i) | Verdict::Changed(i) => Found::One(b.id, r.kind, i),
        Verdict::Followed(v) | Verdict::Ambiguous(v) if v.len() == 1 => {
            Found::One(b.id, r.kind, v[0])
        }
        Verdict::Followed(v) | Verdict::Ambiguous(v) if !v.is_empty() => {
            Found::Several(v.into_iter().map(|i| (b.id, r.kind, i)).collect())
        }
        _ => Found::Lost,
    }
}

/// `drawings::geometry`'s, which is private to a file kept as it is (above).
fn geometry(g: hlr::Geometry) -> pd::ElementGeometry {
    match g {
        hlr::Geometry::Point { at } => pd::ElementGeometry::Point { at },
        hlr::Geometry::Line { start, end } => pd::ElementGeometry::Line { start, end },
        hlr::Geometry::Circle {
            center,
            axis,
            radius,
            ends,
        } => pd::ElementGeometry::Circle {
            center,
            axis,
            radius,
            start: ends.map(|e| e.0),
            end: ends.map(|e| e.1),
        },
        hlr::Geometry::Curve { points } => pd::ElementGeometry::Curve { points },
        hlr::Geometry::Plane { origin, normal } => pd::ElementGeometry::Plane { origin, normal },
        hlr::Geometry::Cylinder {
            origin,
            axis,
            radius,
        } => pd::ElementGeometry::Cylinder {
            origin,
            axis,
            radius,
        },
        hlr::Geometry::Surface { center } => pd::ElementGeometry::Surface { center },
    }
}

fn lost(reference: &str) -> pd::Resolved {
    pd::Resolved {
        reference: reference.to_owned(),
        state: pd::RefState::Lost,
        element: None,
        geometry: None,
        candidates: vec![],
        body: None,
        hole: None,
    }
}

/// `drawing.reference.resolve`: references through components found on the
/// assembly as the view is drawn, their geometry placed as the component is;
/// the others as `drawings` resolves them; every answer in the order asked.
pub fn reference_resolve(e: &mut Engine, p: pd::ReferencesParams) -> Answer {
    let mut results: Vec<Option<pd::Resolved>> = vec![None; p.refs.len()];
    let others: Vec<usize> = (0..p.refs.len())
        .filter(|i| !is_through(&p.refs[*i]))
        .collect();
    if !others.is_empty() {
        let (value, _) = crate::drawings::reference_resolve(
            e,
            pd::ReferencesParams {
                doc: p.doc,
                refs: others.iter().map(|i| p.refs[*i].clone()).collect(),
                part: p.part.clone(),
                configuration: p.configuration,
                pieces: p.pieces,
            },
        )?;
        let answered: pd::ResolveResult = serde_json::from_value(value).map_err(|e| {
            fail(
                ErrorCode::Internal,
                cad_words::Text::verbatim(e.to_string()),
            )
        })?;
        for (i, r) in others.iter().zip(answered.results) {
            results[*i] = Some(r);
        }
    }
    let mut store = std::mem::take(&mut e.drawing_components);
    let answer = through(e, &p, &mut store, &mut results);
    e.drawing_components = store;
    answer?;
    plain(pd::ResolveResult {
        results: results
            .into_iter()
            .enumerate()
            .map(|(i, r)| r.unwrap_or_else(|| lost(&p.refs[i])))
            .collect(),
    })
}

/// The references through components among `p.refs`, into `results`.
fn through(
    e: &mut Engine,
    p: &pd::ReferencesParams,
    store: &mut Store,
    results: &mut [Option<pd::Resolved>],
) -> Result<(), RpcError> {
    let wanted: Vec<usize> = (0..p.refs.len())
        .filter(|i| is_through(&p.refs[*i]))
        .collect();
    if wanted.is_empty() {
        return Ok(());
    }
    let d = drawn(e, p.doc, p.configuration)?;
    let assembly = crate::assembly::view(d);
    // each body asked for its elements' geometry once, placed as its
    // component is: (component, body) -> (its shape placed, elements, answers)
    let mut asks: Vec<(ObjectName, u64, Vec<(Kind, u32)>, Vec<usize>)> = vec![];
    for i in wanted {
        let r = &p.refs[i];
        let Some((component, inner)) = pd::component_of(r) else {
            continue;
        };
        let Some((body, id)) = parse_inner(inner) else {
            continue;
        };
        let part = match assembly.component(&component) {
            Some(c) if !c.part.missing => crate::assembly::result_of(d, &component)?,
            _ => None,
        };
        let Some(part) = part else {
            continue;
        };
        let name = |b: u64, kind: Kind, local: u32| {
            part.index_in_all(b, kind, local).map(|n| name_of(kind, n))
        };
        let found = if p.pieces {
            find_pieces(part, body, id)
        } else {
            find(
                part,
                body,
                id,
                store.held.get(&(p.doc, component.clone(), id)),
            )
        };
        match found {
            Found::One(b, kind, local) => {
                let Some(element) = name(b, kind, local) else {
                    continue;
                };
                let on = part.bodies.iter().find(|x| x.id == b);
                results[i] = Some(pd::Resolved {
                    reference: r.clone(),
                    state: pd::RefState::Ok,
                    element: Some(element),
                    geometry: None,
                    candidates: vec![],
                    body: on.map(crate::assembly::mesh_body),
                    hole: on.and_then(|x| store.hole(part, x, kind, local)),
                });
                match asks.iter_mut().find(|a| a.0 == component && a.1 == b) {
                    Some(a) => {
                        a.2.push((kind, local));
                        a.3.push(i);
                    }
                    None => asks.push((component, b, vec![(kind, local)], vec![i])),
                }
            }
            Found::Several(all) => {
                results[i] = Some(pd::Resolved {
                    reference: r.clone(),
                    state: pd::RefState::Ambiguous,
                    element: None,
                    geometry: None,
                    candidates: all
                        .into_iter()
                        .filter_map(|(b, k, l)| name(b, k, l))
                        .collect(),
                    body: None,
                    hole: None,
                })
            }
            Found::Lost => {}
        }
    }
    for (component, body, elements, answers) in asks {
        let (Some(c), Ok(Some(part))) = (
            assembly.component(&component),
            crate::assembly::result_of(d, &component),
        ) else {
            continue;
        };
        let Some(b) = part.bodies.iter().find(|b| b.id == body) else {
            continue;
        };
        let at = crate::assembly::matrix_of(&c.placement);
        let placed = cad_occt::solids::moved(&b.shape.shape, at)
            .map_err(|e| fail(ErrorCode::KernelError, e.text()))?;
        let found = hlr::geometry(&placed, &elements)
            .map_err(|e| fail(ErrorCode::KernelError, e.text()))?;
        for (i, g) in answers.into_iter().zip(found) {
            if let Some(r) = results[i].as_mut() {
                r.geometry = g.map(geometry);
            }
        }
    }
    Ok(())
}
