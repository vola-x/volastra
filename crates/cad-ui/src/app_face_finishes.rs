//! Finishes on single faces and on the whole part. A face's finish is kept
//! in the display state showing by the face's lasting id
//! (`part.element_ids`), as a feature keeps its picks: after every change to
//! the part it is looked up again (`drawing.reference.resolve`), a face
//! split in two keeping it on both pieces, a face gone keeping it as lost
//! under its body. Nothing is lost for good while the rollback bar is up: a
//! face found nowhere then is found again when the bar comes back.
//!
//! What a finish goes on is what is selected (`finish_target`): the part's
//! row, whole bodies, else the faces picked. A child module of `app_state`.

use super::*;
use cad_core::display_states::FaceFinish;
use cad_core::document::Body;
use cad_core::materials::{Library, LookKind};
use cad_protocol::methods::drawing::{RefState, Resolved};
use cad_words::ui::app_face_finishes as words;

/// Where the faces the part's display states give a finish are now.
#[derive(Clone, Debug, Default)]
pub struct FaceFinishes {
    /// Each face's elements now by its lasting id: none (lost, or the bar
    /// up), one, or the pieces it was split into. Of the part's object.
    pub at: HashMap<String, Vec<ElementName>>,
    /// Ids looked up and not answered yet.
    asked: HashSet<String>,
    /// The tree (`reselect::Ids::tree`) these are of.
    tree: u64,
}

impl FaceFinishes {
    /// Whether the face of lasting id `face` was looked up and found
    /// nowhere: lost (a face of a body whose finish shows as lost).
    pub fn lost(&self, face: &str) -> bool {
        self.at.get(face).is_some_and(Vec::is_empty)
    }
}

/// What a click takes while Apply waits for clicks: chosen in the prompt
/// above the view, Body first (a click took its body before). A material
/// takes no face: Face is Body for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ApplyLevel {
    Face,
    #[default]
    Body,
    Part,
}

impl ApplyLevel {
    pub fn arg(self) -> &'static str {
        match self {
            ApplyLevel::Face => "face",
            ApplyLevel::Body => "body",
            ApplyLevel::Part => "part",
        }
    }

    pub fn from_arg(s: &str) -> Option<Self> {
        Some(match s {
            "face" => ApplyLevel::Face,
            "body" => ApplyLevel::Body,
            "part" => ApplyLevel::Part,
            _ => return None,
        })
    }

    /// What it is for a look of `kind`: a material's Face is Body.
    pub fn for_kind(self, kind: LookKind) -> Self {
        match (kind, self) {
            (LookKind::Material, ApplyLevel::Face) => ApplyLevel::Body,
            (_, l) => l,
        }
    }

    /// What the prompt says to click; in an assembly the third level is a
    /// component (prkn.3).
    pub fn hint(self, assembly: bool) -> &'static str {
        match (self, assembly) {
            (ApplyLevel::Face, _) => words::CLICK_A_FACE_IN_THE_VIEW.text(),
            (ApplyLevel::Body, false) => words::CLICK_A_BODY_IN_THE_VIEW.text(),
            (ApplyLevel::Body, true) => words::CLICK_A_BODY_OF_A_COMPONENT.text(),
            (ApplyLevel::Part, false) => words::CLICK_THE_PART.text(),
            (ApplyLevel::Part, true) => words::CLICK_A_COMPONENT.text(),
        }
    }
}

/// A face finish's row in an assembly's Outliner (prkn.3): under the body of
/// the component it is on now (one row under each body a split left it on),
/// or, lost or not found yet, after the component's bodies.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentFaceRow {
    /// The body of the component's part, by lasting id; none: lost.
    pub body: Option<ObjectName>,
    /// The face's reference through the component.
    pub face: String,
    pub lost: bool,
    /// Every face it is on is selected.
    pub selected: bool,
}

/// The face finishes the assembly gives component `c`'s faces in the state
/// showing, as its Outliner lists them (prkn.3).
pub fn component_face_rows(d: &OpenDocument, c: &ObjectName) -> Vec<ComponentFaceRow> {
    let mut out = vec![];
    for f in d.state_showing().faces.iter().filter(|f| &f.body == c) {
        let at = d.face_finishes.at.get(&f.face);
        let lost = d.face_finishes.lost(&f.face);
        let selected = at.is_some_and(|at| {
            !at.is_empty()
                && at.iter().all(|e| {
                    d.selection.contains(&cad_core::selection::SelectionItem {
                        object: c.clone(),
                        element: Some(e.clone()),
                    })
                })
        });
        let bodies = at.map(|at| faces_bodies(d, c, at)).unwrap_or_default();
        if bodies.is_empty() {
            out.push(ComponentFaceRow {
                body: None,
                face: f.face.clone(),
                lost,
                selected,
            });
        }
        for b in bodies {
            out.push(ComponentFaceRow {
                body: Some(b),
                face: f.face.clone(),
                lost,
                selected,
            });
        }
    }
    out
}

/// What a click while Apply waits lights under the pointer: its body
/// whole, or every face of the part; nothing for a face, which the hover
/// lights as it always does. Pick ids of the part's faces.
pub fn apply_hover(d: &OpenDocument) -> Vec<u32> {
    use cad_render::pick::PickId;
    let Some((kind, _)) = d.pane.applying.as_ref() else {
        return vec![];
    };
    let level = d.pane.apply_level.for_kind(*kind);
    if level == ApplyLevel::Face || d.feature_tool.is_some() {
        return vec![];
    }
    let Some((object, element)) = &d.hover_element else {
        return vec![];
    };
    // an assembly's: the component under the pointer, or its body (prkn.3)
    let assembly = d
        .state
        .assembly
        .as_ref()
        .is_some_and(|a| a.component(object).is_some());
    let Some(part) = d
        .state
        .part
        .as_ref()
        .map(|p| &p.name)
        .or(assembly.then_some(object))
    else {
        return vec![];
    };
    if object != part {
        return vec![];
    }
    let (Some(shape), Some(slot)) = (d.scene.source(part), d.scene.slot_of(part)) else {
        return vec![];
    };
    let body = match assembly {
        // numbered body after body, as the mesh says
        true => element.parse().and_then(|(kind, n)| {
            // an edge or a corner of the only body is that body's
            if let [only] = &shape.result.bodies[..] {
                return only.body.clone();
            }
            (kind == ElementKind::Face).then_some(())?;
            let mut first = 0;
            for b in &shape.result.bodies {
                if n > first && n <= first + b.faces {
                    return b.body.clone();
                }
                first += b.faces;
            }
            None
        }),
        false => d.body_of_element(object, element).cloned(),
    };
    // numbered body after body
    let mut out = vec![];
    let mut first = 0;
    for b in &shape.result.bodies {
        if level == ApplyLevel::Part || (body.is_some() && b.body == body) {
            out.extend(
                (first + 1..=first + b.faces)
                    .map(|n| PickId::element(slot, ElementKind::Face, n).encode()),
            );
        }
        first += b.faces;
    }
    out
}

/// A material chosen in an assembly, waiting for its part to open: the part, the bodies (lasting ids; none: the part's
/// own material) and the material.
#[derive(Clone, Debug)]
pub struct PendingLook {
    pub link: cad_core::assembly::PartLink,
    pub bodies: Option<Vec<ObjectName>>,
    pub material: Option<String>,
    /// The assembly it was chosen in: shown again once it is sent, as the
    /// part's tab opened over it.
    pub from: Option<DocId>,
}

/// The bodies (lasting ids, as the part names them) faces of component `c`
/// are on, as its part's mesh numbers its faces body after body.
pub fn faces_bodies(d: &OpenDocument, c: &ObjectName, faces: &[ElementName]) -> Vec<ObjectName> {
    let (Some(shape), Some(linked)) = (
        d.scene.source(c),
        d.state
            .assembly
            .as_ref()
            .and_then(|a| a.component(c))
            .and_then(|c| d.assembly.as_ref()?.linked.get(&c.part.key())),
    ) else {
        return vec![];
    };
    let mut out: Vec<ObjectName> = vec![];
    for e in faces {
        let Some((ElementKind::Face, n)) = e.parse() else {
            continue;
        };
        let mut first = 0;
        for b in &shape.result.bodies {
            if n > first && n <= first + b.faces {
                if let Some(id) = b
                    .body
                    .as_ref()
                    .and_then(|m| linked.bodies.iter().find(|x| &x.mesh == m))
                    .map(|x| x.id.clone())
                    && !out.contains(&id)
                {
                    out.push(id);
                }
                break;
            }
            first += b.faces;
        }
    }
    out
}

/// A face of component `c`'s body, where it has only one: any edge or corner of
/// it is that body's.
pub fn only_bodys_face(d: &OpenDocument, c: &ObjectName) -> Option<ElementName> {
    let bodies = &d.scene.source(c)?.result.bodies;
    (bodies.len() == 1).then(|| ElementName::new(ElementKind::Face, 1))
}

/// What a finish's Apply gives it to: the part, whole
/// bodies, or faces picked.
#[derive(Clone, Debug, PartialEq)]
pub enum FinishTarget {
    Part,
    /// By `Body::name`.
    Bodies(Vec<ObjectName>),
    /// Of the part's object.
    Faces(Vec<ElementName>),
    /// An assembly's: faces of a component's part, as
    /// the view names them.
    ComponentFaces(ObjectName, Vec<ElementName>),
    /// An assembly's: bodies of a component's part, by lasting id.
    ComponentBodies(ObjectName, Vec<ObjectName>),
}

/// What a finish goes on in an assembly: faces of one
/// component picked; else bodies inside one component picked (their rows);
/// else none, and the components selected take it.
pub fn assembly_target(d: &OpenDocument) -> Option<FinishTarget> {
    let a = d.state.assembly.as_ref()?;
    let mut faces: Vec<(ObjectName, ElementName)> = d
        .selection
        .items
        .iter()
        .filter(|i| a.component(&i.object).is_some())
        .filter_map(|i| Some((i.object.clone(), i.element.clone()?)))
        .filter(|(_, e)| matches!(e.parse(), Some((ElementKind::Face, _))))
        .collect();
    if let Some((c, _)) = faces.first().cloned() {
        faces.retain(|(x, _)| x == &c);
        return Some(FinishTarget::ComponentFaces(
            c,
            faces.into_iter().map(|(_, e)| e).collect(),
        ));
    }
    let picks = &d.assembly.as_ref()?.inner_picks;
    let first = picks
        .iter()
        .find(|p| p.item.path.is_empty() && p.item.body.is_some())?;
    let bodies = picks
        .iter()
        .filter(|p| p.component == first.component && p.item.path.is_empty())
        .filter_map(|p| p.item.body.clone())
        .collect();
    Some(FinishTarget::ComponentBodies(
        first.component.clone(),
        bodies,
    ))
}

/// What a finish goes on now: the part's row picked; whole bodies (their
/// rows, or every face of each); else the faces picked of the part; else the
/// bodies the selection touches (an edge, a vertex). None with nothing
/// selected.
pub fn finish_target(d: &OpenDocument) -> Option<FinishTarget> {
    if crate::part_state::part_target(d) {
        return Some(FinishTarget::Part);
    }
    let whole = d.selected_whole_bodies();
    if !whole.is_empty() {
        return Some(FinishTarget::Bodies(
            whole.iter().map(|b| b.name.clone()).collect(),
        ));
    }
    if let Some(part) = d.state.part.as_ref().map(|p| &p.name) {
        let faces: Vec<ElementName> = d
            .selection
            .items
            .iter()
            .filter(|i| &i.object == part)
            .filter_map(|i| i.element.clone())
            .filter(|e| matches!(e.parse(), Some((ElementKind::Face, _))))
            .collect();
        if !faces.is_empty() {
            return Some(FinishTarget::Faces(faces));
        }
    }
    let bodies = d.selected_bodies();
    (!bodies.is_empty())
        .then(|| FinishTarget::Bodies(bodies.iter().map(|b| b.name.clone()).collect()))
}

/// What a finish's Apply says, naming what it goes on: Apply to Part, to a
/// body by its name, to N Bodies, to a Face, to N Faces.
pub fn finish_target_label(d: &OpenDocument) -> Option<String> {
    let target = match d.state.assembly {
        Some(_) => assembly_target(d)?,
        None => finish_target(d)?,
    };
    Some(match target {
        FinishTarget::Part => words::APPLY_TO_PART.text().into(),
        FinishTarget::Bodies(b) => match &b[..] {
            [one] => words::apply_to_as_str(
                &(d.body_by_name(one)
                    .map_or(words::BODY.text(), |b| b.label.as_str())),
            )
            .to_string(),
            many => words::apply_to_count_bodies(&many.len()).to_string(),
        },
        FinishTarget::Faces(f) | FinishTarget::ComponentFaces(_, f) => {
            words::apply_to_n_faces(&f.len()).to_string()
        }
        FinishTarget::ComponentBodies(_, b) => words::apply_to_n_bodies(&b.len()).to_string(),
    })
}

/// The finish face `face` of the part shows in the state showing: its own,
/// else its body's (which falls to the part's).
pub fn finish_of_face<'a>(d: &'a OpenDocument, face: &ElementName) -> Option<&'a str> {
    let state = d.state_showing();
    if d.feature_tool.is_none()
        && let Some(f) = state.faces.iter().find(|f| {
            d.face_finishes
                .at
                .get(&f.face)
                .is_some_and(|at| at.contains(face))
        })
    {
        return Some(f.finish.as_str());
    }
    let part = &d.state.part.as_ref()?.name;
    let body = d.body_of_face(part, face).and_then(|b| d.body_by_name(b))?;
    d.finish_of(body)
}

/// Where the finish body `b` shows comes from: its own
/// level, the part's, or none (the material shows).
pub fn body_finish_source(d: &OpenDocument, b: &Body) -> Option<&'static str> {
    let state = d.state_showing();
    let bodies = d.bodies();
    let own = state.body_finish_following(&b.id, b.finish.as_deref(), |id| {
        bodies.iter().find(|x| &x.id == id)?.from.as_ref()
    });
    match (own, &state.part_finish) {
        (Some(_), _) => Some(words::THE_BODYS.text()),
        (None, Some(_)) => Some(words::THE_PARTS.text()),
        (None, None) => None,
    }
}

/// The finish face `face` shows and where it comes from: this face, its
/// body, the part; none where the material shows.
pub fn face_finish_source<'a>(
    d: &'a OpenDocument,
    face: &ElementName,
) -> (Option<&'a str>, Option<&'static str>) {
    let state = d.state_showing();
    if d.feature_tool.is_none()
        && let Some(f) = state.faces.iter().find(|f| {
            d.face_finishes
                .at
                .get(&f.face)
                .is_some_and(|at| at.contains(face))
        })
    {
        return (Some(f.finish.as_str()), Some(words::THIS_FACE.text()));
    }
    let Some(b) = d
        .state
        .part
        .as_ref()
        .and_then(|p| d.body_of_face(&p.name, face))
        .and_then(|b| d.body_by_name(b))
    else {
        return (None, None);
    };
    (d.finish_of(b), body_finish_source(d, b))
}

/// An assembly's faces with a finish of their own, by component, each
/// finish with the faces of its part it is on now: the
/// assembly's first, then the part's own (its display state's, the one the
/// component shows), which the assembly's win over where both give one.
pub fn component_face_sets(
    d: &OpenDocument,
) -> HashMap<ObjectName, Vec<(String, Vec<ElementName>)>> {
    let mut out: HashMap<ObjectName, Vec<(String, Vec<ElementName>)>> = HashMap::new();
    if d.state.assembly.is_none() {
        return out;
    }
    for f in &d.state_showing().faces {
        if let Some(at) = d.face_finishes.at.get(&f.face).filter(|at| !at.is_empty()) {
            out.entry(f.body.clone())
                .or_default()
                .push((f.finish.clone(), at.clone()));
        }
    }
    // a pattern's copy given no finish of its own has its seed's, on its
    // faces too: the same mesh, so the same faces
    let showing = d.state_showing();
    let any = !out.is_empty();
    let all = (d.state.assembly.iter()).flat_map(|a| &a.components);
    for c in all.filter(|_| any) {
        let bare = !out.contains_key(&c.name)
            && !showing.finishes.contains_key(&c.name)
            && !showing.body_finishes.contains_key(&c.name);
        if let Some(sets) = c.seed().filter(|_| bare).and_then(|s| out.get(s)).cloned() {
            out.insert(c.name.clone(), sets);
        }
    }
    for (c, reference, finish) in part_face_refs(d) {
        if let Some(at) = d
            .face_finishes
            .at
            .get(&reference)
            .filter(|at| !at.is_empty())
        {
            out.entry(c).or_default().push((finish, at.clone()));
        }
    }
    out
}

/// The faces each component's part gives a finish of its own, in the part's
/// display state the component shows (prkn.3): through the component, the
/// part's id found among all its bodies (`in:<component>/0/id:<hex>`), with
/// the finish. None for a component the assembly gives a finish over all
/// of it, nor a sub-assembly's.
pub fn part_face_refs(d: &OpenDocument) -> Vec<(ObjectName, String, String)> {
    let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_ref()) else {
        return vec![];
    };
    // asked every tick: nothing to walk the uses for while no part used
    // gives a face a finish, a pass over the parts, not their uses
    let any = v.linked.values().any(|l| {
        l.states
            .as_ref()
            .is_some_and(|s| s.states.iter().any(|st| !st.faces.is_empty()))
    });
    if !any {
        return vec![];
    }
    let showing = d.state_showing();
    let mut out = vec![];
    for c in a
        .components
        .iter()
        .filter(|c| c.sub.is_none() && !c.part.missing)
    {
        if showing.finish_over(&c.name, c.seed()).is_some() {
            continue;
        }
        let Some(state) = v
            .linked
            .get(&c.part.key())
            .and_then(|l| l.state(showing.shows.get(&c.name).copied()))
        else {
            continue;
        };
        for f in &state.faces {
            let reference = cad_protocol::methods::drawing::through_component(
                &c.name,
                &format!("0/{}", f.face),
            );
            out.push((c.name.clone(), reference, f.finish.clone()));
        }
    }
    out
}

/// A component's faces with a finish of their own (`sets`, from
/// [`component_face_sets`]), as its part's mesh (`shape`) numbers them, with
/// their looks: the body's material as drawn, in its part's library, under
/// the face's finish.
pub fn component_face_looks(
    sets: &[(String, Vec<ElementName>)],
    shape: Option<&cad_protocol::attachments::TessellatedShape>,
    linked: &crate::assembly_edit::Linked,
    drawn: &crate::assembly_edit::Drawn,
) -> Vec<(u32, cad_render::looks::LookParams)> {
    let Some(shape) = shape.filter(|_| !sets.is_empty()) else {
        return vec![];
    };
    let mut out = vec![];
    for (finish, at) in sets {
        for e in at {
            let Some((ElementKind::Face, n)) = e.parse() else {
                continue;
            };
            // the body it is on: numbered body after body
            let mut first = 0;
            let mut on = None;
            for b in &shape.result.bodies {
                if n > first && n <= first + b.faces {
                    on = b.body.clone();
                    break;
                }
                first += b.faces;
            }
            let x = on.and_then(|mesh| {
                let i = linked.bodies.iter().position(|b| b.mesh == mesh)?;
                drawn.bodies.get(i)
            });
            let look = x.and_then(|x| x.library.look(x.material.as_deref(), Some(finish)));
            if let Some(look) = look {
                out.push((n, cad_render::looks::LookParams::from_look(&look)));
            }
        }
    }
    out.sort_by_key(|(n, _)| *n);
    out.dedup_by_key(|(n, _)| *n);
    out
}

/// Whether the rollback bar is up: a face found nowhere then is not lost,
/// only not built.
pub fn bar_up(d: &OpenDocument) -> bool {
    d.state
        .part
        .as_ref()
        .is_some_and(|p| p.rollback_index() < p.features.len())
}

/// The face finishes of body `id` (lasting) in the state showing, in the
/// order given, each with whether it is lost (never while the bar is up):
/// those on a face of it now, a face split across bodies under each of them;
/// one not found on any, under the body it was given on.
pub fn of_body<'a>(d: &'a OpenDocument, id: &ObjectName) -> Vec<(&'a FaceFinish, bool)> {
    let up = bar_up(d);
    let part = d.state.part.as_ref().map(|p| &p.name);
    // the lasting ids of the bodies a face finish is on now
    let on = |f: &FaceFinish| -> Vec<ObjectName> {
        let Some(part) = part else { return vec![] };
        d.face_finishes
            .at
            .get(&f.face)
            .into_iter()
            .flatten()
            .filter_map(|e| d.body_of_face(part, e))
            .filter_map(|b| d.body_by_name(b))
            .map(|b| b.id.clone())
            .collect()
    };
    d.state_showing()
        .faces
        .iter()
        .filter(|f| {
            let bodies = on(f);
            match bodies.is_empty() {
                true => &f.body == id,
                false => bodies.contains(id),
            }
        })
        .map(|f| (f, !up && d.face_finishes.lost(&f.face)))
        .collect()
}

/// Each face with a finish of its own in the state showing, as the view
/// numbers it (`Face12` is 12), with its look: its body's material under the
/// face's finish. Sorted by face, without repeats. None while a tool
/// previews: the view shows its shape, numbered afresh, where the faces are
/// not looked up (the engine gives no ids then).
pub fn face_looks(d: &OpenDocument, lib: &Library) -> Vec<(u32, cad_render::looks::LookParams)> {
    if d.feature_tool.is_some() {
        return vec![];
    }
    let state = d.state_showing();
    let Some(part) = d.state.part.as_ref().map(|p| &p.name) else {
        return vec![];
    };
    let mut out = vec![];
    for f in &state.faces {
        for e in d.face_finishes.at.get(&f.face).into_iter().flatten() {
            let Some((ElementKind::Face, n)) = e.parse() else {
                continue;
            };
            let material = d
                .body_of_face(part, e)
                .and_then(|b| d.body_by_name(b))
                .and_then(|b| b.material.as_deref());
            if let Some(look) = lib.look(material, Some(&f.finish)) {
                out.push((n, cad_render::looks::LookParams::from_look(&look)));
            }
        }
    }
    out.sort_by_key(|(n, _)| *n);
    out.dedup_by_key(|(n, _)| *n);
    out
}

impl AppState {
    /// What a finish (`None`: Raw) is called in the part or assembly showing,
    /// for an undo step's name: its name, not its id.
    pub(crate) fn finish_shown(&self, finish: Option<&str>) -> cad_words::Text {
        match finish {
            None => words::RAW.into(),
            // the finish's own name
            Some(f) => cad_words::Text::verbatim(
                self.active()
                    .map_or_else(|| f.to_owned(), |d| d.look_name(LookKind::Finish, f)),
            ),
        }
    }

    /// A finish (`None`: Raw) given to what is selected (`finish_target`),
    /// in the display state showing, one step of the part's Undo. A face's
    /// is kept by its lasting id, asked of the engine first.
    pub(crate) fn apply_finish_to(
        &mut self,
        target: FinishTarget,
        finish: Option<String>,
    ) -> Result<(), cad_words::Text> {
        match target {
            FinishTarget::Part => {
                let step = words::apply_unwrap_or(self.finish_shown(finish.as_deref()));
                self.change_states(step, |d| {
                    let id = d.state_showing().id;
                    d.display
                        .set_part_finish(id, finish.as_deref())
                        .map_err(|e| e.text())
                })
            }
            FinishTarget::Bodies(names) => {
                let d = self
                    .active()
                    .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
                let ids: Vec<ObjectName> = names
                    .iter()
                    .filter_map(|n| d.body_by_name(n))
                    .map(|b| b.id.clone())
                    .collect();
                self.apply_finish_in_state(ids, finish)
            }
            FinishTarget::ComponentBodies(component, bodies) => {
                let step = words::apply_unwrap_or(self.finish_shown(finish.as_deref()));
                self.change_assembly_states(step, false, |d| {
                    let id = d.state_showing().id;
                    d.display
                        .set_body_finish_in(id, &component, &bodies, finish.as_deref())
                        .map_err(|e| e.text())
                })
            }
            FinishTarget::ComponentFaces(component, faces) => {
                let doc = self
                    .active()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?
                    .id;
                // kept through the component: its part's body and the face's
                // lasting id (`in:<component>/<body>/id:<hex>`)
                let params = cad_protocol::methods::drawing::ReferenceAddParams {
                    doc,
                    object: component.clone(),
                    holder: "finishes".into(),
                    elements: faces.clone(),
                    part: None,
                    flat: None,
                    component: Some(component.clone()),
                    configuration: None,
                };
                self.worker.submit_as(Task::Background, move |k| {
                    let ids = block(k.drawing_reference_add(params))
                        .map(|r| r.refs.into_iter().map(Some).collect())
                        .map_err(|e| human_text(&e));
                    KernelReply::FaceFinishIds {
                        doc,
                        faces,
                        finish,
                        ids,
                    }
                });
                Ok(())
            }
            FinishTarget::Faces(faces) => {
                let d = self
                    .active()
                    .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
                let doc = d.id;
                let part = d
                    .state
                    .part
                    .as_ref()
                    .map(|p| p.name.clone())
                    .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
                // Raw takes the faces' own off: their ids are known where
                // they have one
                self.worker.submit_as(Task::Background, move |k| {
                    let ids = block(k.part_element_ids(doc, part, faces.clone()))
                        .map_err(|e| human_text(&e));
                    KernelReply::FaceFinishIds {
                        doc,
                        faces,
                        finish,
                        ids,
                    }
                });
                Ok(())
            }
        }
    }

    /// The selected faces' lasting ids came back: each given the finish in
    /// the state showing, one step. A face with none now (the bar up, a
    /// tool previewing) cannot keep one, and the status bar says so.
    pub(super) fn took_face_finish_ids(
        &mut self,
        doc: DocId,
        faces: Vec<ElementName>,
        finish: Option<String>,
        ids: Result<Vec<Option<String>>, cad_words::Text>,
    ) {
        let ids = match ids {
            Ok(ids) => ids,
            Err(why) => {
                self.say_status(why, true);
                return;
            }
        };
        let Some(d) = self.doc(doc) else { return };
        let assembly = d.state.assembly.is_some();
        let part = d.state.part.as_ref().map(|p| p.name.clone());
        let mut kept: Vec<(String, ObjectName, ElementName)> = vec![];
        for (e, id) in faces.iter().zip(&ids) {
            let Some(id) = id else { continue };
            // an assembly's: through its component, listed under it
            if assembly {
                if let Some((component, _)) = cad_protocol::methods::drawing::component_of(id) {
                    kept.push((id.clone(), component, e.clone()));
                }
                continue;
            }
            let Some(body) = part
                .as_ref()
                .and_then(|p| d.body_of_face(p, e))
                .and_then(|b| d.body_by_name(b))
            else {
                continue;
            };
            kept.push((id.clone(), body.id.clone(), e.clone()));
        }
        if kept.is_empty() {
            self.say_status(words::MOVE_THE_ROLLBACK_BAR_TO_THE, true);
            return;
        }
        if self.active().map(|d| d.id) != Some(doc) {
            return;
        }
        let step = words::apply_unwrap_or(self.finish_shown(finish.as_deref()));
        // what these faces had under another id (found again where it was,
        // or a piece of a face split) goes, so the face has one finish
        let replaced: Vec<(String, ObjectName)> = {
            let state = d.state_showing();
            state
                .faces
                .iter()
                .filter(|f| {
                    !kept.iter().any(|(id, _, _)| id == &f.face)
                        && d.face_finishes
                            .at
                            .get(&f.face)
                            .is_some_and(|at| kept.iter().any(|(_, _, e)| at.contains(e)))
                })
                .map(|f| (f.face.clone(), ObjectName::from("")))
                .collect()
        };
        let pairs: Vec<(String, ObjectName)> = kept
            .iter()
            .map(|(f, b, _)| (f.clone(), b.clone()))
            .collect();
        // Re-attach: the lost one goes in the same step,
        // and the clicks stop
        let lost = self.doc_mut(doc).and_then(|d| {
            let lost = d.pane.reattach.take()?;
            d.pane.applying = None;
            Some(lost)
        });
        let change = |d: &mut OpenDocument| {
            let id = d.state_showing().id;
            if let Some(lost) = &lost {
                d.display
                    .set_face_finish(id, &[(lost.clone(), ObjectName::from(""))], None)
                    .map_err(|e| e.text())?;
            }
            d.display
                .set_face_finish(id, &replaced, None)
                .map_err(|e| e.text())?;
            d.display
                .set_face_finish(id, &pairs, finish.as_deref())
                .map_err(|e| e.text())
        };
        let r = if assembly {
            self.change_assembly_states(step, false, change)
        } else {
            self.change_states(step, change)
        };
        if let Err(why) = r {
            self.say_status(why, true);
            return;
        }
        if let Some(d) = self.doc_mut(doc) {
            for (id, _, e) in kept {
                d.face_finishes.at.insert(id, vec![e]);
            }
            d.render = true;
        }
    }

    /// A face's own finish taken off, by its lasting id: its body's shows
    /// again. One step.
    pub(crate) fn remove_face_finish(&mut self, face: String) -> Result<(), cad_words::Text> {
        self.change_states(words::REMOVE_FACE_FINISH, |d| {
            let id = d.state_showing().id;
            d.display
                .set_face_finish(id, &[(face.clone(), ObjectName::from(""))], None)
                .map_err(|e| e.text())
        })
    }

    /// A material chosen in an assembly: it goes to the part, never the
    /// assembly. A component's menu or the components selected give their
    /// parts their own material, each part once; bodies inside a component
    /// (their rows) or faces of one, those bodies theirs. Sent to each
    /// part's tab, opened first where it is not open, a step of that
    /// part's Undo; every assembly using the part shows it as the part
    /// changes, and the part has something to save. With Imbrex on, a part
    /// not locked to you refuses it as any change to it does, saying to
    /// lock it.
    pub(crate) fn material_from_assembly(
        &mut self,
        args: &Value,
        material: Option<String>,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let a = d
            .state
            .assembly
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let listed: Option<Vec<ObjectName>> =
            args.get("components")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .map(ObjectName::from)
                        .collect()
                });
        let named = args
            .get("component")
            .and_then(Value::as_str)
            .map(ObjectName::from);
        let targets: Vec<(ObjectName, Option<Vec<ObjectName>>)> = match (listed, named) {
            (Some(list), _) => list.into_iter().map(|c| (c, None)).collect(),
            (None, Some(c)) => vec![(c, None)],
            (None, None) => match assembly_target(d) {
                Some(FinishTarget::ComponentBodies(c, bodies)) => vec![(c, Some(bodies))],
                Some(FinishTarget::ComponentFaces(c, faces)) => {
                    let bodies = faces_bodies(d, &c, &faces);
                    vec![(c, Some(bodies))]
                }
                _ => crate::assembly_state::selected_components(d)
                    .into_iter()
                    .map(|c| (c, None))
                    .collect(),
            },
        };
        if targets.is_empty() {
            return Err(words::SELECT_A_COMPONENT_TO_GIVE_ITS.into());
        }
        // each part once, however many of its components are selected, and
        // every one reachable before any is sent
        let mut parts: Vec<(cad_core::assembly::PartLink, Option<Vec<ObjectName>>)> = vec![];
        for (component, bodies) in targets {
            let c = a
                .component(&component)
                .ok_or(cad_words::Text::from(words::THAT_COMPONENT_IS_GONE))?;
            if c.sub.is_some() {
                return Err(words::OPEN_THE_SUB_ASSEMBLY_TO_GIVE.into());
            }
            if parts
                .iter()
                .any(|(p, _)| crate::menus::same_model(&c.part, p))
            {
                continue;
            }
            let open = self.documents.iter().any(|o| {
                o.state.part.is_some()
                    && crate::assembly_state::is_linked(&o.state.path, &o.state.uid, &c.part)
            });
            if !open {
                match &c.part.path {
                    None => return Err(words::label_has_no_file_to_open(&c.part.label)),
                    Some(p) if !p.is_file() => {
                        return Err(words::label_could_not_be_opened_it(
                            &c.part.label,
                            &p.display(),
                        ));
                    }
                    Some(_) => {}
                }
            }
            parts.push((c.part.clone(), bodies));
        }
        let from = d.id;
        for (link, bodies) in parts {
            self.material_to_part(PendingLook {
                link,
                bodies,
                material: material.clone(),
                from: Some(from),
            })?;
        }
        Ok(())
    }

    /// A material chosen in an assembly sent to its part's tab, the part
    /// opened first where it is not open.
    fn material_to_part(&mut self, pending: PendingLook) -> Result<(), cad_words::Text> {
        let link = pending.link.clone();
        if let Some(i) = self.documents.iter().position(|o| {
            o.state.part.is_some()
                && crate::assembly_state::is_linked(&o.state.path, &o.state.uid, &link)
        }) {
            let doc = self.documents[i].id;
            self.send_pending_look(doc, pending);
            return Ok(());
        }
        let path = link
            .path
            .clone()
            .ok_or_else(|| words::label_has_no_file_to_open(&link.label))?;
        self.open_path(path)?;
        self.pending_looks.push(pending);
        Ok(())
    }

    /// Sends a material chosen in an assembly to its part's document `doc`.
    fn send_pending_look(&mut self, doc: DocId, p: PendingLook) {
        let Some(d) = self.doc(doc) else { return };
        match p.bodies {
            None => self.set_looks_in(doc, vec![], p.material, true),
            Some(ids) => {
                let names: Vec<ObjectName> = ids
                    .iter()
                    .filter_map(|id| d.body_by_id(id))
                    .map(|b| b.name.clone())
                    .collect();
                if names.is_empty() {
                    self.say_status(words::THOSE_BODIES_ARE_NO_LONGER_IN, true);
                    return;
                }
                self.set_looks_in(doc, names, p.material, false);
            }
        }
    }

    /// After the replies a tick took: a material waiting for its part to
    /// open is sent once the part is in.
    pub(super) fn send_pending_looks(&mut self) {
        if self.pending_looks.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.pending_looks);
        for p in pending {
            let doc =
                self.documents
                    .iter()
                    .find(|o| {
                        o.state.part.as_ref().is_some_and(|part| {
                            !part.features.is_empty() || !part.bodies.is_empty()
                        }) && crate::assembly_state::is_linked(&o.state.path, &o.state.uid, &p.link)
                    })
                    .map(|o| o.id);
            match doc {
                Some(doc) => {
                    let from = p.from;
                    self.send_pending_look(doc, p);
                    // back to the assembly, where it was chosen
                    if let Some(i) =
                        from.and_then(|id| self.documents.iter().position(|d| d.id == id))
                    {
                        self.show_part(i);
                    }
                }
                None => self.pending_looks.push(p),
            }
        }
    }

    /// A right-click on the part's row in the Outliner, or a click on its
    /// chip.
    pub fn open_part_menu(&mut self, at: (f32, f32)) {
        let Some(d) = self
            .active()
            .filter(|d| d.feature_tool.is_none() && matches!(d.mode, Mode::Model))
        else {
            return;
        };
        let entries = crate::menus::part_row(d);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// A right-click on a face finish's row in the Outliner.
    pub fn open_face_finish_menu(&mut self, face: String, at: (f32, f32)) {
        let Some(d) = self
            .active()
            .filter(|d| d.feature_tool.is_none() && matches!(d.mode, Mode::Model))
        else {
            return;
        };
        let entries = crate::menus::face_finish_row(d, &face);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// After the replies a tick took: the faces given a finish looked up
    /// where the part's tree changed since they were found, and any not
    /// looked up yet (a state shown, an undo bringing one back).
    pub(super) fn ask_face_finishes(&mut self) {
        let mut asks: Vec<(DocId, u64, Vec<String>)> = vec![];
        for d in &mut self.documents {
            if d.state.part.is_none() && d.state.assembly.is_none() {
                continue;
            }
            if d.face_finishes.tree != d.ids.tree {
                d.face_finishes = FaceFinishes {
                    tree: d.ids.tree,
                    ..Default::default()
                };
            }
            let ff = &d.face_finishes;
            // an assembly's, and those its parts give (prkn.3)
            let parts: Vec<String> = part_face_refs(d).into_iter().map(|(_, r, _)| r).collect();
            let wanted: Vec<String> = d
                .state_showing()
                .faces
                .iter()
                .map(|f| f.face.clone())
                .chain(parts)
                .filter(|f| !ff.at.contains_key(f) && !ff.asked.contains(f))
                .collect();
            if wanted.is_empty() {
                continue;
            }
            d.face_finishes.asked.extend(wanted.iter().cloned());
            asks.push((d.id, d.ids.tree, wanted));
        }
        for (doc, tree, refs) in asks {
            self.worker.submit_as(Task::Background, move |k| {
                // a face split keeps its finish on every piece
                let found = block(k.drawing_reference_pieces(doc, refs.clone()))
                    .map(|r| r.results)
                    .map_err(|e| human_text(&e));
                KernelReply::FaceFinishesFound {
                    doc,
                    tree,
                    refs,
                    found,
                }
            });
        }
    }

    /// Where the faces given a finish are now: each kept, its pieces where
    /// it was split, none where it is gone; a look-up for a tree changed
    /// since is dropped, the next tick asking again.
    pub(super) fn face_finishes_found(
        &mut self,
        doc: DocId,
        tree: u64,
        refs: Vec<String>,
        found: Result<Vec<Resolved>, cad_words::Text>,
    ) {
        let Some(d) = self.doc_mut(doc) else { return };
        if d.face_finishes.tree != tree {
            return;
        }
        // refused: they stay asked, not sent again every tick, until the
        // part changes
        let Ok(results) = found else { return };
        for (i, id) in refs.into_iter().enumerate() {
            let Some(r) = results.get(i) else { continue };
            d.face_finishes.asked.remove(&id);
            let elements = match r.state {
                RefState::Ok => r.element.iter().cloned().collect(),
                // split: every piece keeps it
                RefState::Ambiguous => r.candidates.clone(),
                _ => vec![],
            };
            d.face_finishes.at.insert(id, elements);
        }
    }
}
