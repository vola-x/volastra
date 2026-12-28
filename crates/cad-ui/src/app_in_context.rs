//! Edit in Context: a component's
//! part opened in Part mode, in its own tab as Open Part opens it, with the
//! rest of the assembly drawn around it, faint, placed in the part's own
//! frame where the assembly has it. Nothing of the other components picks,
//! so nothing of theirs can be clicked into a feature: every edit is the
//! part's alone, saved, undone and locked as the part's. The banner over the
//! view names the part and the assembly and returns to it; the camera is
//! carried across both ways, so the view does not jump.
//!
//! What is edited may be a sub-assembly, opened in its own tab, or a part
//! inside one at any depth: a [`Spot`], the
//! assembly's component and the way down inside it. The sub-assembly holding
//! a part edited is drawn around it without that part. A part entered from a
//! sub-assembly's tab that is itself edited in context sits in the same
//! assembly, drawn whole around it, and Return goes back to that tab.
//!
//! What is drawn around the part are the assembly's own meshes, shared (one
//! tessellation for every instance), under names of their own
//! (`cad_render::scene::CONTEXT_PREFIX`) that a fit, the part's hidden
//! bodies and its looks pass over. They follow the assembly as it changes,
//! the part's other instances too, which take the part's new result as the
//! assembly always does.

use crate::app_state::{AppState, OpenDocument};
use cad_core::assembly::{self as asm, Assembly, Component, PartLink, Placement};
use cad_core::ids::{ConfigurationId, DocId, ElementName, ObjectName};
use cad_protocol::attachments::TessellatedShape;
use cad_render::camera::Camera;
use cad_render::looks::LookParams;
use cad_render::scene::CONTEXT_PREFIX;
use cad_words::ui::app_in_context as words;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long a part asked for in context may take to open before the ask is
/// dropped, so it never attaches to an unrelated open of the part later.
const OPENING: Duration = Duration::from_secs(120);

/// Something inside an assembly: one of its components, and the way down
/// inside it to a part or sub-assembly in it (`HiddenItem::path`'s), empty
/// for the component itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    component: ObjectName,
    inside: Vec<ObjectName>,
}

impl Spot {
    /// Where it sits in `a`.
    fn placement(&self, a: &Assembly) -> Option<Placement> {
        asm::inner_placement(a.component(&self.component)?, &self.inside)
    }

    /// The part or sub-assembly it is.
    fn link<'a>(&self, a: &'a Assembly) -> Option<&'a PartLink> {
        let c = a.component(&self.component)?;
        match self.inside.is_empty() {
            true => Some(&c.part),
            false => asm::inner_at(c.sub.as_deref()?, &self.inside).map(|i| &i.part),
        }
    }

    /// `here`, a spot in the sub-assembly this is, as a spot in `a`.
    fn down(&self, here: &Spot) -> Spot {
        let mut inside = self.inside.clone();
        inside.push(here.component.clone());
        inside.extend(here.inside.iter().cloned());
        Spot {
            component: self.component.clone(),
            inside,
        }
    }

    /// What holds it: the assembly, or the sub-assembly it is right inside.
    fn holder(&self, a: &Assembly, label: &str) -> String {
        let Some((_, up)) = self.inside.split_last() else {
            return label.to_owned();
        };
        let c = a.component(&self.component);
        match up.is_empty() {
            true => c.map(|c| c.display_name()),
            false => c
                .and_then(|c| asm::inner_at(c.sub.as_deref()?, up))
                .map(|i| i.display_name()),
        }
        .unwrap_or_else(|| label.to_owned())
    }

    /// What the banner says it is in: the assembly, then each sub-assembly
    /// down to it, as the tree names them.
    fn within(&self, a: &Assembly, label: &str) -> String {
        let mut out = label.to_owned();
        let Some(c) = a.component(&self.component) else {
            return out;
        };
        if self.inside.is_empty() {
            return out;
        }
        out.push_str(" › ");
        out.push_str(&c.display_name());
        let mut list = c.sub.as_deref().unwrap_or_default();
        for name in &self.inside[..self.inside.len() - 1] {
            let Some(i) = list.iter().find(|i| &i.name == name) else {
                break;
            };
            out.push_str(" › ");
            out.push_str(&i.display_name());
            list = i.sub.as_deref().unwrap_or_default();
        }
        out
    }
}

/// A part or sub-assembly being edited in the context of an assembly.
#[derive(Clone, Debug)]
pub struct InContext {
    /// The assembly drawn around it.
    pub assembly: DocId,
    /// Where it is in the assembly.
    at: Spot,
    /// The tab Return goes back to, and where that is in the assembly:
    /// none, the assembly itself; else a sub-assembly's tab, itself edited in
    /// context.
    back: DocId,
    back_at: Option<Spot>,
    /// The rest of the assembly drawn (the banner's switch).
    pub shown: bool,
    /// What the other parts offer drawn (the banner's second switch), whether the rest of them is or not.
    pub interfaces: bool,
    /// What they offer, as the assembly has it now
    /// (`AppState::sync_interfaces`).
    pub offered: Vec<super::interface::Offered>,
    /// The part's copies when `offered` was worked out.
    pub(super) paired: Vec<ObjectName>,
    /// Their sketches that are drawn, as sketches of the part, by the name an
    /// open sketch knows each by (`Offered::name`): found and lit where they
    /// are drawn, as the part's own.
    pub sketches: BTreeMap<ObjectName, (cad_protocol::sketch::SketchState, [glam::DVec3; 4])>,
    /// What `sketches` was made of: each one's name, what it is, where.
    pub sketched: Vec<(ObjectName, String, Placement)>,
    /// The one of them lit, by its key: its row or it in the view pointed at.
    pub lit: Option<String>,
    /// A face double-clicked in the assembly, as its body's lasting id and
    /// its number on that body: the feature that made it opens once the part
    /// has loaded.
    face: Option<(ObjectName, u32)>,
    /// The configuration the component uses, shown once the part is open.
    configuration: Option<ConfigurationId>,
    /// What each drawn component last took: its mesh's key and generation.
    built: BTreeMap<ObjectName, (String, u64)>,
}

impl InContext {
    /// Where what is edited sits in its assembly, `a`.
    pub(super) fn placement(&self, a: &Assembly) -> Option<Placement> {
        self.at.placement(a)
    }
}

/// Edit in Context asked for, the part or sub-assembly still opening.
#[derive(Clone, Debug)]
pub struct Pending {
    assembly: DocId,
    at: Spot,
    back: DocId,
    back_at: Option<Spot>,
    part: PartLink,
    /// The camera of the tab it was asked from, `back`.
    camera: Camera,
    face: Option<(ObjectName, u32)>,
    asked: Instant,
    /// The tab it takes the place of, with what that one drew.
    replaces: Option<Replaced>,
}

/// A version edited in context that a branch was started from: the branch's working copy, a file of its own, takes its
/// tab's place in the assembly.
#[derive(Clone, Debug)]
struct Replaced {
    doc: DocId,
    shown: bool,
    interfaces: bool,
}

/// What the assembly uses where a branch is edited in it: another version of
/// the same item.
pub struct StillUses {
    /// What names the version there: the assembly, or the sub-assembly the
    /// part is in.
    pub within: String,
    /// The version, as the user reads it.
    pub version: cad_words::Text,
    /// `pdm.reference_follow`'s arguments, pointing every component
    /// using that version at the branch; none inside a sub-assembly, whose
    /// own tab changes it.
    pub follow: Option<Value>,
}

/// One component drawn around the part, as the assembly has it now.
struct Around {
    name: ObjectName,
    key: String,
    generation: u64,
    mesh: Arc<TessellatedShape>,
    /// Where it is in the part's frame.
    placement: Placement,
    shows: bool,
    hides: Vec<ObjectName>,
    looks: Option<BTreeMap<ObjectName, Option<LookParams>>>,
}

fn context_name(component: &ObjectName) -> ObjectName {
    ObjectName(format!("{CONTEXT_PREFIX}{component}"))
}

fn is_context(name: &ObjectName) -> bool {
    name.as_str().starts_with(CONTEXT_PREFIX)
}

/// `camera` seen from a frame placed at `inv`'s inverse: what looked at a
/// point of the assembly looks at the same point of the part, from the same
/// side, so the picture is the same. A turned frame tilts the picture: the
/// tilt is kept as the camera's roll, which an orbit keeps, so the first
/// orbit after the switch does not stand the view upright with a jump.
fn carried(camera: &Camera, inv: &Placement) -> Camera {
    let mut out = *camera;
    out.target = inv.point(camera.target);
    if inv.rotation().angle_between(glam::DQuat::IDENTITY) > 1e-9 {
        let (_, up, _) = camera.basis();
        let up = inv.vector(up);
        out.look_along(inv.vector(camera.direction()), up);
        // the roll that turns upright (world Z on the screen) into `up`, as
        // `Camera::rolled_up` reads it
        let (sp, cp) = out.pitch.sin_cos();
        let (sy, cy) = out.yaw.sin_cos();
        let upright = glam::DVec3::new(-sp * cy, -sp * sy, cp).normalize();
        let right = (-out.direction()).cross(upright).normalize();
        out.roll = up.dot(right).atan2(up.dot(upright));
        out.up = up;
    }
    out
}

/// A component's face as the index of the body it is on in the component's
/// mesh and its number on that body, from how many faces each body has,
/// numbered one body after another.
fn face_on_body(mesh: &TessellatedShape, element: &str) -> Option<(usize, u32)> {
    let n: u32 = element.strip_prefix("Face")?.parse().ok()?;
    let mut before = 0;
    for (i, b) in mesh.result.bodies.iter().enumerate() {
        if n > before && n <= before + b.faces {
            return Some((i, n - before));
        }
        before += b.faces;
    }
    None
}

/// The part's own face that `body`'s `k`th face is, as the part's view
/// numbers its faces (each object's bodies one after another). An assembly's
/// mesh names a body by its lasting id, the part's view by the engine object
/// holding it now.
fn part_face(d: &OpenDocument, body: &ObjectName, k: u32) -> Option<(ObjectName, ElementName)> {
    let body = &d
        .bodies()
        .iter()
        .find(|b| &b.id == body || &b.name == body)?
        .name;
    d.body_elements.iter().find_map(|(object, bodies)| {
        let mut before = 0;
        for b in bodies {
            if b.body.as_ref() == Some(body) {
                return (k <= b.faces)
                    .then(|| (object.clone(), ElementName(format!("Face{}", before + k))));
            }
            before += b.faces;
        }
        None
    })
}

impl AppState {
    pub(crate) fn in_context_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            // {"component"?, "inner"?, "face"?}: its part in Part mode, or the
            // part or sub-assembly at the way `inner` inside it, the assembly
            // around it; a face double-clicked opens the part it is of, at any
            // depth, and the feature that made it
            "assembly.edit_in_context" => self.edit_in_context(args),
            "part.return_to_assembly" => self.return_to_assembly(),
            // {"on"?}: the rest of the assembly drawn around the part, or not
            "part.show_context" => {
                let on = args.get("on").and_then(Value::as_bool);
                match self.active_mut().and_then(|d| d.context.as_mut()) {
                    Some(c) => {
                        c.shown = on.unwrap_or(!c.shown);
                        Ok(())
                    }
                    None => Err(words::EDIT_A_PART_IN_THE_CONTEXT.into()),
                }
            }
            _ => return None,
        };
        Some(r)
    }

    /// Whether an assembly's tool is open: a mate, a pattern, Split Part…,
    /// a component going in or moving. Edit in Context waits for its OK or
    /// Cancel, and a double-click is the tool's.
    pub(crate) fn assembly_tool_open(&self) -> bool {
        self.active_assembly()
            .and_then(|d| d.assembly.as_ref())
            .is_some_and(|v| {
                v.mate.is_some()
                    || v.pattern.is_some()
                    || v.splitting.is_some()
                    || v.sub.is_some()
                    || v.placing.is_some()
                    || v.transform.is_some()
            })
    }

    /// What Edit in Context waits for opens as the file at `path`: one a
    /// sub-assembly keeps in its file lies elsewhere for each engine that has
    /// it.
    pub(crate) fn context_opens(&mut self, path: &std::path::Path) {
        if let Some(p) = &mut self.context_pending {
            p.part.path = Some(path.to_owned());
        }
    }

    /// Whether a double-click on `component` in the view edits its part in
    /// context, or the part in it the face is of: no tool open.
    pub fn edits_in_context(&self, component: &ObjectName) -> bool {
        !self.assembly_tool_open()
            && self
                .active_assembly()
                .and_then(|d| d.state.assembly.as_ref()?.component(component))
                .is_some_and(|c| !c.part.missing)
    }

    fn edit_in_context(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        if self.assembly_tool_open() {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let a = d
            .state
            .assembly
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let inner: Vec<ObjectName> = args
            .get("inner")
            .and_then(|l| serde_json::from_value(l.clone()).ok())
            .unwrap_or_default();
        let (name, mut inside) = match args.get("component").and_then(Value::as_str) {
            Some(name) => (ObjectName::from(name), inner),
            // a row inside a component picked: what it is; else the
            // component selected
            None => d
                .assembly
                .as_ref()
                .and_then(|v| v.inner_picks.first())
                .map(|p| (p.component.clone(), p.item.path.clone()))
                .or_else(|| {
                    crate::assembly_state::selected_components(d)
                        .into_iter()
                        .next()
                        .map(|c| (c, vec![]))
                })
                .ok_or(cad_words::Text::from(words::SELECT_A_COMPONENT_TO_EDIT_ITS))?,
        };
        let c = a
            .component(&name)
            .ok_or(cad_words::Text::from(words::THAT_COMPONENT_IS_GONE))?;
        // a face double-clicked: the part it is of, however deep in a
        // sub-assembly, and the face as its body's lasting id and its number
        // on that body, which the part's own tab knows it by
        let mut face = None;
        if let Some(f) = args.get("face").and_then(Value::as_str)
            && let Some(v) = d.assembly.as_ref()
            && let Some(mesh) = v.meshes.get(&crate::assembly_edit::mesh_key(c))
            && let Some((index, k)) = face_on_body(mesh, f)
        {
            let on = mesh.result.bodies[index].body.clone();
            let linked = v.linked.get(&c.part.key());
            if c.sub.is_none() {
                face = on.map(|on| {
                    let id = linked
                        .and_then(|l| l.bodies.iter().find(|b| b.mesh == on))
                        .map_or(on, |b| b.id.clone());
                    (id, k)
                });
            } else if inside.is_empty() {
                // its parts' bodies lie in its mesh one after another, as it
                // lists them, unless the mesh was read as it changed: then the
                // sub-assembly itself
                let lines_up = asm::listed_bodies(c) == Some(mesh.result.bodies.len());
                let body = linked
                    .and_then(|l| l.bodies.get(index))
                    .filter(|b| Some(&b.mesh) == on.as_ref());
                if let (true, Some(body), Some(way)) = (lines_up, body, asm::item_of_body(c, index))
                {
                    inside = way;
                    face = Some((body.id.clone(), k));
                }
            }
        }
        let here = Spot {
            component: name,
            inside,
        };
        let part = here
            .link(a)
            .ok_or(cad_words::Text::from(words::THAT_COMPONENT_IS_GONE))?
            .clone();
        if part.missing {
            return Err(match here.inside.is_empty() {
                true => words::label_is_missing_locate_finds_it(&part.label),
                false => words::label_is_missing_open_the_assembly(&part.label),
            });
        }
        // this tab a sub-assembly edited in context itself: what it edits
        // sits in that assembly, drawn whole around it
        let (assembly, at, back_at) = match d.context.as_ref() {
            Some(ctx)
                if self
                    .doc(ctx.assembly)
                    .and_then(|t| t.state.assembly.as_ref())
                    .and_then(|t| ctx.at.down(&here).link(t).cloned())
                    .is_some_and(|l| l.same(&part)) =>
            {
                (ctx.assembly, ctx.at.down(&here), Some(ctx.at.clone()))
            }
            _ => (d.id, here, None),
        };
        self.context_pending = Some(Pending {
            assembly,
            at,
            back: d.id,
            back_at,
            part: part.clone(),
            camera: d.camera,
            face,
            asked: Instant::now(),
            replaces: None,
        });
        let link =
            serde_json::to_value(&part).map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
        let opened = self.open_part_of_selection(&json!({ "inner": link }));
        if opened.is_err() {
            self.context_pending = None;
        }
        opened
    }

    fn return_to_assembly(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let ctx = d
            .context
            .take()
            .ok_or(cad_words::Text::from(words::THIS_PART_IS_NOT_BEING_EDITED))?;
        d.scene.retain(|n| !is_context(n));
        let camera = d.camera;
        // back to the tab it was entered from, else the assembly
        let (index, back_at) = match self.documents.iter().position(|o| o.id == ctx.back) {
            Some(i) => (i, ctx.back_at.clone()),
            None => (
                self.documents
                    .iter()
                    .position(|o| o.id == ctx.assembly)
                    .ok_or(cad_words::Text::from(words::THE_ASSEMBLY_IS_CLOSED))?,
                None,
            ),
        };
        let back = self.documents[index].id;
        // the camera from the part's frame into that tab's, through the
        // assembly
        let carry = self
            .doc(ctx.assembly)
            .and_then(|a| a.state.assembly.as_ref())
            .and_then(|a| {
                let at = ctx.at.placement(a)?;
                let from = match &back_at {
                    Some(s) => s.placement(a)?,
                    None => Placement::default(),
                };
                Some(from.inverse().then(&at))
            });
        // one the Add's tree opened out of sight takes a tab and stays
        self.unhide(index);
        self.show_part(index);
        if let (Some(p), Some(b)) = (carry, self.doc_mut(back)) {
            b.camera = carried(&camera, &p);
            b.anim = None;
        }
        Ok(())
    }

    /// Each tick: a part asked for in context taken in once it is open, then
    /// the configuration its component uses shown and the feature of the face
    /// double-clicked opened. Whether anything changed.
    pub(crate) fn context_tick(&mut self) -> bool {
        let attached = self.attach_context();
        let Some(i) = self
            .active()
            .and_then(|d| self.documents.iter().position(|o| o.id == d.id))
        else {
            return attached;
        };
        attached | self.context_opened(i)
    }

    /// Once replies are taken: a copy come or gone moves between both lists
    /// before the next frame, which else showed its item in neither, the rows
    /// under it out of place.
    pub(crate) fn pair_interfaces(&mut self) {
        let Some(i) = self
            .active()
            .and_then(|d| self.documents.iter().position(|o| o.id == d.id))
        else {
            return;
        };
        let d = &self.documents[i];
        let uses = super::interface::uses(d).iter().map(|u| &u.object);
        if d.context
            .as_ref()
            .is_some_and(|c| !c.paired.iter().eq(uses))
        {
            self.sync_interfaces(i);
        }
    }

    /// Each frame: the active part's surroundings drawn as the assembly has
    /// them.
    pub(crate) fn sync_context(&mut self) {
        let Some(i) = self
            .active()
            .and_then(|d| self.documents.iter().position(|o| o.id == d.id))
        else {
            return;
        };
        let Some(ctx) = self.documents[i].context.clone() else {
            return;
        };
        self.sync_interfaces(i);
        let around = self.around(&ctx);
        let d = &mut self.documents[i];
        let Some(around) = around else {
            // the assembly closed, or the component gone: the part alone
            d.context = None;
            d.scene.retain(|n| !is_context(n));
            return;
        };
        let want: BTreeSet<ObjectName> = match ctx.shown {
            true => around.iter().map(|a| context_name(&a.name)).collect(),
            false => BTreeSet::new(),
        };
        d.scene.retain(|n| !is_context(n) || want.contains(n));
        let mut built = ctx.built.clone();
        built.retain(|n, _| want.contains(&context_name(n)));
        if ctx.shown {
            for a in &around {
                let name = context_name(&a.name);
                let made = (a.key.clone(), a.generation);
                if built.get(&a.name) != Some(&made) || d.scene.get(&name).is_none() {
                    d.scene.upsert_shared(&name, &a.mesh);
                    built.insert(a.name.clone(), made);
                }
                if !a.hides.is_empty() || d.scene.hides_in(&name) {
                    d.scene
                        .set_hidden_in(&name, a.hides.iter().cloned().collect());
                }
                if let Some(o) = d.scene.get_mut(&name) {
                    o.transform = a.placement.matrix().as_mat4().to_cols_array_2d();
                    o.visible = a.shows;
                    o.see_through = true;
                    o.highlight = cad_render::scene::Highlight::None;
                    // one copy on the GPU with the assembly's own
                    let shared = match a.hides.is_empty() {
                        true => a.key.clone(),
                        false => {
                            let hides: Vec<&str> = a.hides.iter().map(|b| b.as_str()).collect();
                            format!("{}#{}", a.key, hides.join(","))
                        }
                    };
                    o.shared = Some((shared, a.generation));
                    o.group_looks = match &a.looks {
                        Some(looks) => o
                            .mesh
                            .group_bodies
                            .iter()
                            .map(|g| g.as_ref().and_then(|g| looks.get(g).copied().flatten()))
                            .collect(),
                        None => Vec::new(),
                    };
                }
            }
        }
        if let Some(c) = d.context.as_mut() {
            c.built = built;
        }
    }

    /// Once the part has loaded: the configuration its component uses shown,
    /// then the feature that made the face double-clicked opened.
    fn context_opened(&mut self, i: usize) -> bool {
        let d = &self.documents[i];
        let Some(ctx) = d.context.as_ref() else {
            return false;
        };
        if ctx.configuration.is_none() && ctx.face.is_none() {
            return false;
        }
        // a part once its faces are in, a sub-assembly once it has loaded
        let ready = match (&d.state.part, &d.state.assembly) {
            (Some(_), _) => !d.body_elements.is_empty(),
            (None, Some(_)) => !d.loading,
            _ => false,
        };
        if !ready || self.part_working() {
            return false;
        }
        if let Some(want) = ctx.configuration {
            let showing = d.configuration_showing().map(|c| c.id);
            if let Some(c) = self.documents[i].context.as_mut() {
                c.configuration = None;
            }
            if showing.is_some_and(|s| s != want) {
                let _ = self.run("configuration.show", json!({ "id": want.0 }));
                // the face waits for the configuration's build
                return true;
            }
        }
        let d = &self.documents[i];
        let Some((body, k)) = d.context.as_ref().and_then(|c| c.face.clone()) else {
            return false;
        };
        let found = part_face(d, &body, k);
        let args = found
            .as_ref()
            .and_then(|(object, element)| d.face_edit(object, element, None));
        if let Some(c) = self.documents[i].context.as_mut() {
            c.face = None;
        }
        // the face picked, as a double-click's first click picks it, then its
        // feature opened
        if let (Some((object, element)), Some(mut args)) = (found, args) {
            let pick = json!({ "items": [{
                "object": object.to_string(),
                "element": element.as_str(),
            }] });
            let _ = self.run("selection.set", pick);
            args["implicit"] = true.into();
            let _ = self.run("feature.edit", args);
        }
        true
    }

    /// The part or sub-assembly asked for in context, open now: it takes the
    /// context, and the camera as the tab it was asked from had it.
    fn attach_context(&mut self) -> bool {
        let Some(p) = self.context_pending.as_ref() else {
            return false;
        };
        if self.doc(p.assembly).is_none()
            || self.doc(p.back).is_none()
            || p.asked.elapsed() > OPENING
        {
            self.context_pending = None;
            return false;
        }
        let Some(i) = self.documents.iter().position(|o| {
            (o.state.part.is_some() || o.state.assembly.is_some())
                && o.id != p.back
                && o.id != p.assembly
                && crate::assembly_state::is_linked(&o.state.path, &o.state.uid, &p.part)
        }) else {
            return false;
        };
        let Some(p) = self.context_pending.take() else {
            return false;
        };
        let Some(a) = self.doc(p.assembly) else {
            return false;
        };
        let label = a.state.label.clone();
        let top = a.state.assembly.as_ref();
        let at = top.and_then(|t| p.at.placement(t)).unwrap_or_default();
        // the frame of the tab it was asked from: the assembly's, or a
        // sub-assembly's in it
        let from = top
            .zip(p.back_at.as_ref())
            .and_then(|(t, s)| s.placement(t))
            .unwrap_or_default();
        // the configuration it uses: its own, else the part's default
        let configuration = top.and_then(|t| p.at.link(t)).and_then(|l| l.configuration);
        let within = top.map_or(label, |t| p.at.within(t, &a.state.label));
        let (shown, interfaces) = p
            .replaces
            .as_ref()
            .map_or((true, true), |r| (r.shown, r.interfaces));
        let d = &mut self.documents[i];
        let configuration =
            configuration.or_else(|| d.configurations().iter().find(|c| c.default).map(|c| c.id));
        d.camera = carried(&p.camera, &at.inverse().then(&from));
        d.anim = None;
        d.fit_on_load = false;
        d.context = Some(InContext {
            assembly: p.assembly,
            at: p.at,
            back: p.back,
            back_at: p.back_at,
            shown,
            interfaces,
            offered: vec![],
            paired: vec![],
            sketches: BTreeMap::new(),
            sketched: vec![],
            lit: None,
            face: p.face,
            configuration,
            built: BTreeMap::new(),
        });
        let part = d.state.label.clone();
        self.say_status(
            words::editing_part_in_within_the_rest(&part, &within),
            false,
        );
        // the version it was branched from: read-only, so nothing of the
        // user's is in it, and the branch is what they edit now
        if let Some(r) = p.replaces
            && self.doc(r.doc).is_some_and(|d| !self.has_unsaved_work(d))
        {
            let _ = self.close_document(&json!({ "doc": r.doc.0 }));
        }
        true
    }

    /// `doc`, edited in the context of an assembly, was branched: the
    /// branch's working copy at `path`, about to open as a document of its
    /// own, takes its place in the assembly. Which version
    /// the assembly uses does not change: the banner says it, and changes it.
    pub(crate) fn context_moves_to(&mut self, doc: DocId, path: &std::path::Path) {
        let Some(d) = self.doc(doc) else {
            return;
        };
        let Some(ctx) = d.context.as_ref() else {
            return;
        };
        let Some(t) = self
            .doc(ctx.assembly)
            .and_then(|a| a.state.assembly.as_ref())
        else {
            return;
        };
        let (Some(at), Some(link)) = (ctx.at.placement(t), ctx.at.link(t)) else {
            return;
        };
        // the view stays where it is: the part's camera, as the tab it
        // returns to would have it
        let from = ctx
            .back_at
            .as_ref()
            .and_then(|s| s.placement(t))
            .unwrap_or_default();
        self.context_pending = Some(Pending {
            assembly: ctx.assembly,
            at: ctx.at.clone(),
            back: ctx.back,
            back_at: ctx.back_at.clone(),
            part: PartLink {
                path: Some(path.to_owned()),
                ..link.clone()
            },
            camera: carried(&d.camera, &from.inverse().then(&at)),
            face: None,
            asked: Instant::now(),
            replaces: Some(Replaced {
                doc,
                shown: ctx.shown,
                interfaces: ctx.interfaces,
            }),
        });
    }

    /// What the assembly still uses where the branch showing is edited in
    /// it; none where it uses the branch.
    pub(crate) fn context_still_uses(&self, d: &OpenDocument) -> Option<StillUses> {
        let ctx = d.context.as_ref()?;
        let mine = self.pdm_link(d.id)?;
        let branch = mine.branch()?;
        let a_doc = self.doc(ctx.assembly)?;
        let a = a_doc.state.assembly.as_ref()?;
        let used = self.pdm_file_link(ctx.at.link(a)?.path.as_deref()?)?;
        if used.item != mine.item || used.branch() == Some(branch) {
            return None;
        }
        let detail = self.pdm.details.get(&used.item)?;
        let v = detail.version(used.version)?;
        let version = match crate::pdm_releases::newest(v) {
            Some(r) => words::rev_label(&r.label),
            None => words::v_number(&v.number),
        };
        let follow = ctx.at.inside.is_empty().then(|| {
            let names: Vec<String> = crate::pdm_refs::components(self, a_doc)
                .into_iter()
                .find(|r| r.names.contains(&ctx.at.component))
                .map(|r| r.names.iter().map(ToString::to_string).collect())
                .unwrap_or_default();
            json!({
                "doc": ctx.assembly.0,
                "item": used.item,
                "components": names,
                "line": pdm_protocol::Follow::Branch(branch),
            })
        });
        Some(StillUses {
            within: ctx.at.holder(a, &a_doc.state.label),
            version,
            follow,
        })
    }

    /// The components drawn around what is edited, in its frame: every one
    /// the assembly has but the one being edited and the other bodies of its
    /// part where it is (split from it: the part draws them itself), each
    /// hiding and looking as the assembly draws it. The sub-assembly holding a
    /// part edited is drawn without that part. None once the assembly or what
    /// is edited is gone.
    fn around(&self, ctx: &InContext) -> Option<Vec<Around>> {
        let a_doc = self.doc(ctx.assembly)?;
        let a = a_doc.state.assembly.as_ref()?;
        let v = a_doc.assembly.as_ref()?;
        let edited = a.component(&ctx.at.component)?;
        let into = ctx.at.placement(a)?.inverse();
        let whole = ctx.at.inside.is_empty();
        let same_part = |c: &Component| {
            whole && c.part.key() == edited.part.key() && c.placement.near(&edited.placement, 1e-6)
        };
        let showing = a_doc.display.resolve(a_doc.showing);
        Some(
            a.components
                .iter()
                .filter(|c| !c.out() && !c.part.missing)
                .filter(|c| !(whole && c.name == edited.name) && !same_part(c))
                .filter_map(|c| {
                    let key = crate::assembly_edit::mesh_key(c);
                    let mesh = v.meshes.get(&key)?.clone();
                    let (mut hides, looks) =
                        crate::assembly_state::component_drawn(showing, &v.linked, c);
                    if c.name == edited.name {
                        // without what is edited: its bodies, unless the mesh
                        // was read as it changed and they cannot be told
                        // apart, and then none of it
                        if asm::listed_bodies(c) != Some(mesh.result.bodies.len()) {
                            return None;
                        }
                        let item = asm::HiddenItem {
                            path: ctx.at.inside.clone(),
                            body: None,
                        };
                        let range = asm::item_bodies(c, &item)?;
                        for b in mesh.result.bodies.get(range)? {
                            if let Some(n) = &b.body
                                && !hides.contains(n)
                            {
                                hides.push(n.clone());
                            }
                        }
                        hides.sort();
                    }
                    Some(Around {
                        name: c.name.clone(),
                        generation: v.generation.get(&key).copied().unwrap_or(0),
                        key,
                        mesh,
                        placement: into.then(&c.placement),
                        shows: v.shows(a, &c.name),
                        hides,
                        looks,
                    })
                })
                .collect(),
        )
    }
}

/// What the banner over a part edited in context says: the part, the
/// assembly and each sub-assembly down to it, and whether the assembly is
/// drawn.
pub fn banner(d: &OpenDocument, app: &AppState) -> Option<(String, String, bool)> {
    let c = d.context.as_ref()?;
    let a = app.doc(c.assembly)?;
    let within = match a.state.assembly.as_ref() {
        Some(t) => c.at.within(t, &a.state.label),
        None => a.state.label.clone(),
    };
    Some((d.state.label.clone(), within, c.shown))
}

#[cfg(test)]
#[path = "app_in_context_tests.rs"]
mod tests;
