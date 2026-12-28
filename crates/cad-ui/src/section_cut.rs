//! A Precise section's cut: the faces the engine makes
//! where the plane crosses each solid (`part.section_faces`), drawn as one
//! object over the view's own cut, in each body's material, picked and
//! measured as `section:cut`.
//!
//! The view's cut (Fast) shows until the engine's comes, and again while
//! the plane is dragged or typed, a component dragged, a tool running or a
//! sketch open: a cut made for another plane or another part would float.
//! One request at a time, asked once what it is for has held still for a
//! moment; a reply for what no longer shows is dropped.
//!
//! Where it is drawn, the view's cut fills nothing but the bodies the
//! engine could not cut (`group_solid`), so the two are never on the plane
//! together. In an assembly the cut runs through every component, a
//! sub-assembly's parts too, each where the assembly places it, so the cut
//! is drawn, picked and measured where it is, never moved by a component's
//! placement.

use crate::app_state::{AppState, KernelReply, Mode, OpenDocument, block, human_text};
use crate::evaluate::EvalReply;
use crate::part_state::PartField;
use cad_core::ids::{DocId, ElementKind, ElementName, ObjectName};
use cad_core::section_views::SectionMode;
use cad_protocol::attachments::TessellatedShape;
use cad_protocol::evaluate::{SECTION_OBJECT, SectionFacesParams};
use cad_protocol::methods::shape::CutPlane;
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long what the cut is for holds still before it is asked: a drag or
/// a camera's turn asks once, at its end.
const STILL: Duration = Duration::from_millis(120);

/// The object the cut is drawn and picked as.
pub fn name() -> ObjectName {
    ObjectName::from(SECTION_OBJECT)
}

/// What a cut is for: where the plane is, and the shapes it cuts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutKey {
    pub at: CutPlane,
    pub source: u64,
}

/// A cut the engine made.
#[derive(Clone, Debug)]
pub struct Made {
    pub key: CutKey,
    pub shape: Arc<TessellatedShape>,
    /// The bodies it could not cut (an assembly's `<component>/<body>`).
    pub failed: Vec<ObjectName>,
}

/// The cut asked for and made (not saved, not undone).
#[derive(Clone, Debug, Default)]
pub struct SectionCut {
    pub made: Option<Made>,
    /// Asked, not answered yet.
    pub asking: Option<CutKey>,
    /// What it was last seen for, and since when.
    pub seen: Option<(CutKey, Instant)>,
    /// Why the engine could not make it, for what it was asked for: not
    /// asked again until that changes.
    pub refused: Option<(CutKey, cad_words::Text)>,
    /// What the scene's object was last made from: the cut, whether it
    /// picks, and its mesh's version then (a mesh made again elsewhere, a
    /// body hidden, picks again until it is made from here).
    pub drawn: Option<(CutKey, bool, u64)>,
}

/// The shapes the cut is made of, as a number: a part's bodies as meshed,
/// an assembly's components as meshed and where they are.
fn source_key(d: &OpenDocument) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let cut = name();
    for o in &d.scene.objects {
        if o.name == cut || d.scene.source(&o.name).is_none() {
            continue;
        }
        o.name.hash(&mut h);
        d.scene.source_version(&o.name).hash(&mut h);
        for v in o.transform.iter().flatten() {
            v.to_bits().hash(&mut h);
        }
    }
    h.finish()
}

/// What the cut would be for now: none where the view's cut is to show
/// (Fast, or the plane, a component or a tool on the move).
pub fn wanted(d: &OpenDocument) -> Option<CutKey> {
    let s = d.evaluate.section.as_ref()?;
    if s.mode != SectionMode::Precise
        || d.feature_tool.is_some()
        || !matches!(d.mode, Mode::Model)
        || d.gizmo.drag.is_some()
        || d.state.part.is_none() && d.state.assembly.is_none()
    {
        return None;
    }
    let typing = d.pane.typing.as_ref().is_some_and(|e| {
        matches!(
            e.target,
            PartField::SectionOffset | PartField::SectionTilt(_)
        )
    });
    if typing {
        return None;
    }
    let (o, n) = s.plane(d)?;
    Some(CutKey {
        at: CutPlane {
            origin: o.to_array(),
            normal: n.to_array(),
        },
        source: source_key(d),
    })
}

/// The cut drawn now: the one made for what shows.
pub fn shown(d: &OpenDocument) -> Option<&Made> {
    let want = wanted(d)?;
    d.evaluate
        .section_cut
        .made
        .as_ref()
        .filter(|m| m.key == want)
}

/// Why the engine could not cut for what shows.
pub fn refused(d: &OpenDocument) -> Option<&cad_words::Text> {
    let want = wanted(d)?;
    let (key, why) = d.evaluate.section_cut.refused.as_ref()?;
    (*key == want).then_some(why)
}

/// Whether the engine is cutting for what shows: Precise, not there yet.
pub fn cutting(d: &OpenDocument) -> bool {
    wanted(d).is_some() && shown(d).is_none() && refused(d).is_none()
}

/// Each body's look as the objects drawing it have it, by the name the
/// cut gives the body (an assembly's `<component>/<body>`).
fn looks(d: &OpenDocument) -> HashMap<ObjectName, Option<cad_render::looks::LookParams>> {
    let assembly = d.state.assembly.is_some();
    let cut = name();
    let mut out = HashMap::new();
    for o in d.scene.objects.iter().filter(|o| o.name != cut) {
        for (g, b) in o.mesh.group_bodies.iter().enumerate() {
            let Some(b) = b else { continue };
            let key = match assembly {
                true => ObjectName(format!("{}/{}", o.name, b)),
                false => b.clone(),
            };
            out.insert(key, o.group_looks.get(g).copied().flatten());
        }
    }
    out
}

/// What of the cut is hidden: in an assembly, the bodies of components
/// not shown, and those each hides of its own. A part's hidden bodies are
/// the scene's, which the cut's object takes as any object does.
fn hidden(d: &OpenDocument, shape: &TessellatedShape) -> BTreeSet<ObjectName> {
    if d.state.assembly.is_none() {
        return BTreeSet::new();
    }
    shape
        .result
        .bodies
        .iter()
        .filter_map(|b| b.body.clone())
        .filter(|b| {
            let Some((component, body)) = b.as_str().rsplit_once('/') else {
                return false;
            };
            let c = ObjectName::from(component);
            match d.scene.get(&c) {
                Some(o) => !o.visible || o.see_through || d.scene.hidden_in_has(&c, body),
                None => true,
            }
        })
        .collect()
}

/// The scene's share of it, every frame (after `evaluate::sync_scene` set
/// which groups are solids): the cut drawn, or taken out. It picks only
/// while Measure is open (`measuring`): a tool, a menu or a double-click
/// on it would name faces the model does not have.
pub fn sync_scene(d: &mut OpenDocument, color: cad_theme::color::Rgba, measuring: bool) {
    let cut = name();
    let Some(made) = shown(d).cloned() else {
        if d.scene.get(&cut).is_some() {
            d.scene.remove(&cut);
        }
        d.evaluate.section_cut.drawn = None;
        return;
    };
    let looks = looks(d);
    let hide = hidden(d, &made.shape);
    d.scene.set_hidden_in(&cut, hide);
    let version = d.scene.get(&cut).map(|o| o.mesh_version);
    let same = match (d.evaluate.section_cut.drawn, version) {
        (Some((key, picks, v)), Some(now)) => key == made.key && picks == measuring && v == now,
        _ => false,
    };
    if !same {
        let o = d.scene.upsert(&cut, &made.shape);
        if !measuring {
            crate::app_state::picks_nothing(o);
        }
        let v = o.mesh_version;
        d.evaluate.section_cut.drawn = Some((made.key, measuring, v));
    }
    // the view's own cut fills only what the engine could not cut: every
    // other solid the plane crosses has its cut here, and what is left is
    // no solid (an assembly's surfaces, which the view takes for solids)
    let failed: BTreeSet<&ObjectName> = made.failed.iter().collect();
    let assembly = d.state.assembly.is_some();
    for o in d.scene.objects.iter_mut().filter(|o| o.name != cut) {
        for (g, b) in o.mesh.group_bodies.iter().enumerate() {
            let Some(b) = b else { continue };
            let key = match assembly {
                true => ObjectName(format!("{}/{}", o.name, b)),
                false => b.clone(),
            };
            if let Some(solid) = o.group_solid.get_mut(g) {
                *solid = *solid && failed.contains(&key);
            }
        }
    }
    let Some(o) = d.scene.get_mut(&cut) else {
        return;
    };
    o.uncut = true;
    o.visible = true;
    o.color = Some(color);
    o.group_looks = o
        .mesh
        .group_bodies
        .iter()
        .map(|b| b.as_ref().and_then(|b| looks.get(b).copied().flatten()))
        .collect();
    o.group_solid = vec![false; o.mesh.group_bodies.len()];
}

/// The plane a pick on the cut was made at, for Measure to cut again.
pub fn plane_of(d: &OpenDocument, object: &ObjectName) -> Option<CutPlane> {
    (object.as_str() == SECTION_OBJECT)
        .then(|| d.evaluate.section_cut.made.as_ref().map(|m| m.key.at))
        .flatten()
}

impl AppState {
    /// Asks for the cut once what it is for has held still, one request at
    /// a time; drops what was picked on a cut no longer shown.
    pub(crate) fn section_cut_due(&mut self, now: Instant) -> bool {
        if !self.kernel_solids {
            return false;
        }
        let linear = self.view_mesh().linear;
        let Some(d) = self.active_mut() else {
            return false;
        };
        let doc = d.id;
        let want = wanted(d);
        let mut changed = forget_picks(d);
        let Some(want) = want else {
            return changed;
        };
        let c = &mut d.evaluate.section_cut;
        if c.made.as_ref().is_some_and(|m| m.key == want)
            || c.asking.is_some()
            || c.refused.as_ref().is_some_and(|(k, _)| *k == want)
        {
            return changed;
        }
        match c.seen {
            Some((k, since)) if k == want => {
                if now.duration_since(since) < STILL {
                    return changed;
                }
            }
            _ => {
                c.seen = Some((want, now));
                return true;
            }
        }
        c.asking = Some(want);
        c.refused = None;
        changed = true;
        self.worker
            .submit_as(crate::busy::Task::Background, move |k| {
                let params = SectionFacesParams {
                    doc,
                    at: want.at,
                    linear_deflection: linear,
                };
                let result = block(k.part_section_faces(params))
                    .map(|(shape, failed)| (Arc::new(shape), failed))
                    .map_err(|e| human_text(&e));
                KernelReply::Evaluate {
                    doc,
                    reply: EvalReply::SectionCut { key: want, result },
                }
            });
        changed
    }

    /// The engine's cut came.
    pub(crate) fn section_cut_came(
        &mut self,
        doc: DocId,
        key: CutKey,
        result: Result<(Arc<TessellatedShape>, Vec<ObjectName>), cad_words::Text>,
    ) {
        let Some(d) = self.documents.iter_mut().find(|d| d.id == doc) else {
            return;
        };
        let c = &mut d.evaluate.section_cut;
        if c.asking == Some(key) {
            c.asking = None;
        }
        match result {
            Ok((shape, failed)) => {
                c.made = Some(Made { key, shape, failed });
                c.refused = None;
                // what was picked on the cut before is another cut's
                drop_picks(d);
            }
            Err(why) => c.refused = Some((key, why)),
        }
    }
}

/// What was picked or measured on a cut no longer shown goes, its faces'
/// numbers being another cut's; and what was picked on it once Measure
/// closes, so no tool takes it.
fn forget_picks(d: &mut OpenDocument) -> bool {
    let measuring = d.evaluate.panel == Some(crate::evaluate::EvalPanel::Measure);
    if shown(d).is_some() && measuring {
        return false;
    }
    drop_picks(d)
}

/// Drops whatever names the cut: picks, what Measure read of them, a
/// distance between them. Whether any did.
pub fn drop_picks(d: &mut OpenDocument) -> bool {
    let cut = name();
    let before = d.selection.items.len();
    d.selection.items.retain(|i| i.object != cut);
    let picked = d.selection.items.len() != before;
    let info = d.element_info.len();
    d.element_info.retain(|(o, _), _| *o != cut);
    let distance = d
        .evaluate
        .distance
        .as_ref()
        .is_some_and(|(a, b, _)| a.0 == cut || b.0 == cut);
    if distance {
        d.evaluate.distance = None;
    }
    picked || distance || d.element_info.len() != info
}

/// Before a command runs: one that is not Measure's, the view's, the
/// selection's or a tab's never sees a pick on the cut (a tool would take
/// it as picked before it started).
pub fn before_command(d: &mut OpenDocument, id: &str) {
    let keeps = [
        "evaluate.",
        "view.",
        "selection.",
        "command_bar.",
        "window.",
        "part.left_tab",
    ]
    .iter()
    .any(|p| id.starts_with(p));
    if !keeps {
        drop_picks(d);
    }
}

/// The cut faces' `section` for a request about `objects`: the plane the
/// cut shown was made at, where one of them is it.
pub fn section_for<'a>(
    d: &OpenDocument,
    objects: impl IntoIterator<Item = &'a ObjectName>,
) -> Option<CutPlane> {
    objects.into_iter().find_map(|o| plane_of(d, o))
}

/// What a pick on the cut is a cut of, as Measure's row names it: the
/// body in a part, the component in an assembly. The
/// cut's faces, edges and vertices are numbered body after body
/// (`BodyElements`), as a part's are.
pub fn cut_of(d: &OpenDocument, element: &ElementName) -> Option<String> {
    let made = d.evaluate.section_cut.made.as_ref()?;
    let (kind, index) = element.parse()?;
    let mut before = 0;
    let body = made.shape.result.bodies.iter().find_map(|b| {
        let n = match kind {
            ElementKind::Face => b.faces,
            ElementKind::Edge => b.edges,
            ElementKind::Vertex => b.vertices,
        };
        let here = index > before && index <= before + n;
        before += n;
        b.body.as_ref().filter(|_| here)
    })?;
    match &d.state.assembly {
        Some(a) => {
            let (component, _) = body.as_str().split_once('/')?;
            Some(a.component(&ObjectName::from(component))?.display_name())
        }
        None => d
            .bodies()
            .iter()
            .find(|b| &b.name == body)
            .map(|b| b.label.clone()),
    }
}

/// Says the scene's cut object apart from the others: an object of that
/// name is the cut.
pub fn is_cut(object: &ObjectName) -> bool {
    object.as_str() == SECTION_OBJECT
}
