//! An assembly's own UI state, GPUI-free: one mesh per part
//! shared by its instances, the Mate tool (two
//! entities picked, the mate it suggests,
//! Aligned/Anti-Aligned, a distance or an angle), a component being
//! dragged, Isolate, and the Insert Components list. The kernel jobs and
//! commands that drive it are `assembly_state.rs`; the views
//! `assembly_panels.rs`.

use crate::value_field::{Typed, ValueField};
use cad_core::assembly::{
    self as asm, Assembly, Constraint, Entity, Limits, Mate, MateAlign, MateKind, MateRef,
    MateStatus, Placement,
};
use cad_core::expr::Kind;
use cad_core::ids::ObjectName;
use cad_kernel::MateAsk;
use cad_protocol::assembly::Pull;
use cad_protocol::attachments::TessellatedShape;
use cad_words::ui::assembly_edit as words;
use glam::DVec3;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The assembly's left pane: its tree, or its variables.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AssemblyTab {
    #[default]
    Assembly,
    Variables,
}

/// What dragging a component does (Move and Rotate
/// Component); plain dragging moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    #[default]
    Move,
    Rotate,
}

/// After a part's key, its mesh drawn Fast's.
const FAST: &str = "@fast";

/// The mesh component `c` is drawn with: its part's (`PartLink::key`, so a
/// configuration's own), at its level. Every component of the same part at
/// the same level shares one. A flexible sub-assembly's is of where its insides
/// are: moved, it is another.
pub fn mesh_key(c: &cad_core::assembly::Component) -> String {
    let mut key = c.part.key();
    if let Some(inner) = c.sub.as_deref().filter(|_| c.part.flexible.is_some()) {
        key = format!("{key}{PLACES}{:x}", asm::places_mark(inner));
    }
    match c.mesh {
        cad_core::assembly::MeshLevel::Normal => key,
        cad_core::assembly::MeshLevel::Fast => format!("{key}{FAST}"),
    }
}

/// After a flexible use's key, where its insides are in the mesh.
const PLACES: &str = "@places";

/// The part's key a mesh key is of, whatever its level.
pub fn part_of_mesh(key: &str) -> &str {
    let key = key.strip_suffix(FAST).unwrap_or(key);
    match key.rsplit_once(PLACES) {
        Some((part, _)) if part.contains("#~") => part,
        _ => key,
    }
}

/// The Mates folder's key in `OpenDocument::expanded`.
pub const MATES_FOLDER: &str = "__mates";

#[derive(Clone, Debug, Default)]
pub struct AssemblyView {
    /// One tessellation a part (`PartLink::key`), in the part's own frame:
    /// every instance draws it with its placement.
    pub meshes: BTreeMap<String, Arc<TessellatedShape>>,
    /// The boxes of a sub-assembly's bodies, by its mesh and that one's
    /// generation: where an exploded view's lines inside it start.
    pub body_boxes: std::cell::RefCell<
        std::collections::HashMap<String, (u64, std::rc::Rc<crate::exploded::BodyBoxes>)>,
    >,
    /// Bumped when a part's mesh is replaced, so its instances rebuild.
    pub generation: BTreeMap<String, u64>,
    /// Bumped when a part's mesh is replaced at either level (its part's
    /// key): what its drawings follow, so a level changed reprojects nothing.
    pub part_generation: BTreeMap<String, u64>,
    /// What each component's scene object was built from: part and
    /// generation.
    pub built: BTreeMap<ObjectName, (String, u64)>,
    /// Parts whose mesh is out of date (the part changed in its tab).
    pub stale: BTreeSet<String>,
    /// The tree was taken before its meshes, which were asked for and have
    /// not come yet (`AppState::refresh_assembly`): see [`Self::waits`].
    pub meshes_coming: bool,
    /// Isolate's levels, the innermost last:
    /// only the last's components show, each level inside the one before;
    /// Exit Isolate takes the last away.
    pub isolated: Vec<BTreeSet<ObjectName>>,
    /// Components made transparent, for modelling, not
    /// looks: drawn see-through, and clicks, the hover and picks go through
    /// them to what is behind them or inside them. A way of looking, as
    /// Isolate is: not saved, not a step of Undo.
    pub transparent: BTreeSet<ObjectName>,
    pub mate: Option<MateTool>,
    /// Linear or Circular Component Pattern's tool.
    pub pattern: Option<PatternTool>,
    pub drag: Option<ComponentDrag>,
    pub motion: Motion,
    /// The Insert Components list is open.
    pub inserting: bool,
    /// A component going in, following the pointer until a click puts it down.
    pub placing: Option<Placing>,
    /// Split Part… open on a whole component.
    pub splitting: Option<Splitting>,
    /// Make or Dissolve Sub-assembly open.
    pub sub: Option<crate::sub_assembly::SubTool>,
    /// What its OK is doing, said once it is done: the name and how many
    /// components.
    pub regrouped: Option<(crate::sub_assembly::Which, String, usize)>,
    /// The exploded views as Make or Dissolve Sub-assembly leaves them, until
    /// the engine has done it.
    pub exploded_next: Option<cad_core::exploded::ExplodedViews>,
    /// Its exploded view showing, and the tool that makes one.
    pub explode: crate::exploded::Explode,
    /// What an assembly using this one last took of it: each component's
    /// label, its mesh's key (its part, and the level it is drawn at), where
    /// it is and whether it is out of the assembly
    /// (`AppState::tell_users`). Those using it take it again only when this
    /// differs, or `tell_users` is set.
    pub told: Option<crate::flexible::Told>,
    /// A part inside changed the shape of what it publishes, which `told`
    /// cannot see: those using it take it again after its own update.
    pub tell_users: bool,
    /// What picked elements are, as the kernel said (`assembly.entities`).
    pub entities: BTreeMap<MateRef, Option<Entity>>,
    /// Those of them on something that moves inside a flexible sub-assembly,
    /// and what: they are in its frame.
    pub entities_within: BTreeMap<MateRef, Vec<ObjectName>>,
    /// What moves inside each flexible sub-assembly, as the entities were asked
    /// with.
    pub movers: BTreeMap<ObjectName, Vec<Vec<ObjectName>>>,
    /// The mesh each flexible sub-assembly was last drawn from.
    pub inside_drawn: BTreeMap<ObjectName, crate::flexible::Drawn>,
    /// What is drawn beside those, by the scene's name for it: what it shares
    /// its mesh under, and that one's generation.
    pub apart: BTreeMap<ObjectName, (String, u64)>,
    /// The meshes asked for to have those in their places.
    pub insides_asked: BTreeSet<String>,
    /// Those asked for a mate's row and not answered yet.
    pub entities_asked: BTreeSet<MateRef>,
    /// Where a drag solved here left every component, until the kernel's
    /// answer to its end (how far that lands from it goes in the log).
    pub landed: Option<Vec<Placement>>,
    /// Planes on (P): every component's planes and the assembly's drawn,
    /// and picked in the view. Off by default: drawn for
    /// every part they would hide the assembly.
    pub show_datums: bool,
    /// The assembly's own origin hidden (its Origin row's eye, Toggle
    /// Origin): its dot not drawn, as the planes' switch
    /// not kept with the file.
    pub origin_hidden: bool,
    /// The datum whose tree row the pointer is on: drawn lit.
    pub hover_datum: Option<MateRef>,
    /// Datums picked outside the Mate tool (their rows, or in the view
    /// with Planes on): the Mate tool starts with them, as with faces.
    pub datum_picks: Vec<MateRef>,
    /// Move or Rotate Component as a tool with the shared gizmo.
    /// G or R on the selection.
    pub grab: Option<crate::assembly_grab::Grab>,
    pub transform: Option<Transform>,
    /// What is selected inside components, from its rows: a selection apart
    /// from `selection`, since a mate, Fix or Move takes a whole component
    /// and these are not one. Picking one lets everything else go, and any
    /// other pick lets these go.
    pub inner_picks: Vec<InnerPick>,
    /// A component's row carried in the tree, and where it
    /// would land: before or after the row of the component named.
    pub row_carried: Option<ObjectName>,
    pub row_drop: Option<(ObjectName, cad_drawing::outline::DropAt)>,
    /// A mate's row carried in the Mates folder, and where
    /// it would land: before or after the mate named, or into a folder of
    /// mates (its key).
    pub mate_carried: Option<ObjectName>,
    pub mate_drop: Option<(ObjectName, cad_drawing::outline::DropAt)>,
    /// The row inside a component the pointer is on: lit alone in the view.
    pub hover_inner: Option<InnerPick>,
    /// The row inside a component to scroll the tree to once, as it is next
    /// drawn: what was picked in the view.
    pub follow_inner: std::cell::RefCell<Option<InnerPick>>,
    /// The pick whose row in the Mate tool's or a component pattern's panel
    /// the pointer is on: lit as a hover, whatever of the view lies under
    /// the panel.
    pub pointed_pick: Option<MateRef>,
    /// What the assembly shows of each part its components use, by
    /// `PartLink::key`: found again as the assembly's
    /// tree or a part open here changes (`AppState::refresh_linked`).
    pub linked: BTreeMap<String, Linked>,
    /// Raised as `linked` is found again: what was worked out from it is out
    /// of date.
    pub linked_generation: u64,
    /// What each component drew last of what is in it, and what that came
    /// from.
    pub drawn: std::collections::HashMap<ObjectName, KeptDrawn>,
}

/// What of a component draws ([`crate::assembly_state::component_drawn`]),
/// kept until what it is worked out from changes: a walk over every body in
/// it and a look in the library for each, which on a big assembly was most of
/// the time a frame took to make ready.
#[derive(Clone, Debug, Default)]
pub struct KeptDrawn {
    linked: u64,
    key: String,
    shows: Option<cad_core::display_states::StateId>,
    finish: Option<Option<String>>,
    body_finishes: Option<BTreeMap<ObjectName, Option<String>>>,
    hidden_bodies: Vec<ObjectName>,
    sub: Option<Vec<asm::InnerComponent>>,
    /// The bodies its mesh leaves out.
    pub hides: std::rc::Rc<Vec<ObjectName>>,
    /// The looks of the others; none while its part is not known here.
    pub looks: Option<std::rc::Rc<Looks>>,
    /// The version of its mesh the scene's looks were last set for, none
    /// before that.
    pub set_for: Option<u64>,
}

/// Bodies' looks, by what a mesh calls each.
pub type Looks = BTreeMap<ObjectName, Option<cad_render::looks::LookParams>>;

impl KeptDrawn {
    /// Whether it is still what `c` draws in the state `showing`, `linked`
    /// the generation of what the assembly's parts show.
    pub fn stands(
        &self,
        showing: &cad_core::display_states::DisplayState,
        linked: u64,
        c: &asm::Component,
        key: &str,
    ) -> bool {
        self.linked == linked
            && self.key == key
            && self.shows.as_ref() == showing.shows.get(&c.name)
            && self.finish.as_ref() == showing.finish_over(&c.name, c.seed())
            && self.body_finishes.as_ref() == showing.body_finishes_over(&c.name, c.seed())
            && self.hidden_bodies == c.hidden_bodies
            && match (&self.sub, &c.sub) {
                (Some(a), Some(b)) => asm::same_but_places(a, b),
                (a, b) => a.is_none() && b.is_none(),
            }
    }

    pub fn of(
        showing: &cad_core::display_states::DisplayState,
        generation: u64,
        linked: &BTreeMap<String, Linked>,
        c: &asm::Component,
        key: String,
    ) -> KeptDrawn {
        let (hides, looks) = crate::assembly_state::component_drawn(showing, linked, c);
        KeptDrawn {
            linked: generation,
            key,
            shows: showing.shows.get(&c.name).copied(),
            finish: showing.finish_over(&c.name, c.seed()).cloned(),
            body_finishes: showing.body_finishes_over(&c.name, c.seed()).cloned(),
            hidden_bodies: c.hidden_bodies.clone(),
            sub: c.sub.clone(),
            hides: std::rc::Rc::new(hides),
            looks: looks.map(std::rc::Rc::new),
            set_for: None,
        }
    }
}

/// What an assembly shows of a part it uses: the part's
/// own, if it is open here, else as its file has it (`LinkedPart`). A
/// sub-assembly's says the same of its own parts, to any depth.
#[derive(Clone, Debug, Default)]
pub struct Linked {
    /// Its display states; none where it has none to say (a part from
    /// before them, or the mock's).
    pub states: Option<cad_core::display_states::DisplayStates>,
    /// A sub-assembly's exploded views.
    pub exploded: cad_core::exploded::ExplodedViews,
    /// Its bodies in the order of its mesh: what the mesh calls each, the
    /// part's lasting id, its material and own finish. A sub-assembly's are
    /// its parts' one after another, as its components list them.
    pub bodies: Vec<asm::LinkedBody>,
    /// The materials and finishes it sees: the library with its own over
    /// it, as it had them.
    pub library: std::rc::Rc<cad_core::materials::Library>,
    /// A sub-assembly's: what it shows of each part its components use, by
    /// `PartLink::key`.
    pub parts: BTreeMap<String, Linked>,
}

/// What a component shows of what is in it, the display states down
/// through it applied: its part's state; or a
/// sub-assembly's, which hides components and things inside them, sets
/// finishes over theirs and picks the state each of them shows, and so on
/// down.
#[derive(Clone, Default)]
pub struct Drawn {
    /// Per body of its mesh, in the order of `Linked::bodies`.
    pub bodies: Vec<DrawnBody>,
    /// What a state hides inside it, as its tree's rows name it, and that
    /// state's name: the row's "by".
    pub hidden: Vec<(asm::HiddenItem, String)>,
    /// The state a part or sub-assembly inside it shows where that is not
    /// its default, by the way to it: its row's tag.
    pub tags: Vec<(Vec<ObjectName>, String)>,
}

impl Drawn {
    /// The finishes this assembly sets on bodies of a part used directly
    /// over what the component and its part give them:
    /// Raw takes this level off, so what is under it shows. A
    /// sub-assembly's bodies take none yet.
    fn over_bodies(
        &mut self,
        linked: &Linked,
        inner: Option<&[asm::InnerComponent]>,
        bodies_over: Option<&BTreeMap<ObjectName, Option<String>>>,
    ) {
        let (None, Some(set)) = (inner, bodies_over) else {
            return;
        };
        for (b, x) in linked.bodies.iter().zip(&mut self.bodies) {
            if let Some(Some(f)) = set.get(&b.id) {
                x.finish = Some(f.clone());
            }
        }
    }
}

/// One body of a component as it is drawn.
#[derive(Clone)]
pub struct DrawnBody {
    /// A display state hides it (what this use hides is the engine's).
    pub hidden: bool,
    pub material: Option<String>,
    pub finish: Option<String>,
    /// What its material and finish are named in: its part's.
    pub library: std::rc::Rc<cad_core::materials::Library>,
}

/// How deep the walk goes: an assembly inside itself is refused, so only a
/// damaged file could go on.
pub(crate) const MAX_DEPTH: usize = 32;

impl Linked {
    /// The state of it shown by a use that shows `shows` (none: its
    /// default), the default where that is gone.
    pub fn state(
        &self,
        shows: Option<cad_core::display_states::StateId>,
    ) -> Option<&cad_core::display_states::DisplayState> {
        let s = self.states.as_ref()?;
        Some(s.resolve(shows.unwrap_or(s.default)))
    }

    /// The name of the state a use showing `shows` shows, where that is not
    /// its default: the tag on its row ("Lid off").
    pub fn tag(&self, shows: Option<cad_core::display_states::StateId>) -> Option<String> {
        let states = self.states.as_ref()?;
        let shown = self.state(shows)?;
        (shown.id != states.default).then(|| shown.name.clone())
    }

    /// What a use of it shows: one that shows `shows` of its states, with
    /// `over` the finish set over all of it (`Some(None)`: Raw); `inner` is
    /// what is in it, a sub-assembly's.
    pub fn drawn(
        &self,
        inner: Option<&[asm::InnerComponent]>,
        shows: Option<cad_core::display_states::StateId>,
        over: Option<&Option<String>>,
        bodies_over: Option<&BTreeMap<ObjectName, Option<String>>>,
    ) -> Drawn {
        let mut out = Drawn::default();
        self.walk(inner, shows, over, &[], &[], 0, &mut out);
        out.over_bodies(self, inner, bodies_over);
        out
    }

    /// [`Linked::drawn`] with `hiding` hidden too: what the use itself hides
    /// inside it (a state's `inside`, as `Component::hidden` says it). What
    /// a use shows as a state it is not showing has it, where the engine's
    /// `hidden_bodies` say the state showing (a thumbnail drawn as the
    /// default state).
    pub fn drawn_hiding(
        &self,
        inner: Option<&[asm::InnerComponent]>,
        shows: Option<cad_core::display_states::StateId>,
        over: Option<&Option<String>>,
        bodies_over: Option<&BTreeMap<ObjectName, Option<String>>>,
        hiding: &[asm::HiddenItem],
    ) -> Drawn {
        let extra: Vec<(asm::HiddenItem, String)> =
            hiding.iter().map(|h| (h.clone(), String::new())).collect();
        let mut out = Drawn::default();
        self.walk(inner, shows, over, &[], &extra, 0, &mut out);
        out.over_bodies(self, inner, bodies_over);
        out
    }

    /// Each body's look as `drawn` (of this) has it, by what the mesh calls
    /// the body: its material and finish in its part's library.
    pub fn looks(
        &self,
        drawn: &Drawn,
    ) -> BTreeMap<ObjectName, Option<cad_render::looks::LookParams>> {
        self.bodies
            .iter()
            .zip(&drawn.bodies)
            .map(|(b, x)| {
                let look = x
                    .library
                    .look(x.material.as_deref(), x.finish.as_deref())
                    .map(|x| cad_render::looks::LookParams::from_look(&x));
                (b.mesh.clone(), look)
            })
            .collect()
    }

    /// Its bodies as they are, `over` over their finishes: what is drawn of
    /// what nothing more is known of.
    fn as_they_are(&self, over: Option<&Option<String>>, out: &mut Drawn) {
        for b in &self.bodies {
            out.bodies.push(DrawnBody {
                hidden: false,
                material: b.material.clone(),
                finish: over.cloned().unwrap_or_else(|| b.finish.clone()),
                library: self.library.clone(),
            });
        }
    }

    /// [`Linked::drawn`] at `way` inside the component, `extra` what the
    /// state above hides in it (by the way from here, with that state's
    /// name). Pushes one body for each of `bodies`.
    #[allow(clippy::too_many_arguments)]
    fn walk(
        &self,
        inner: Option<&[asm::InnerComponent]>,
        shows: Option<cad_core::display_states::StateId>,
        over: Option<&Option<String>>,
        way: &[ObjectName],
        extra: &[(asm::HiddenItem, String)],
        depth: usize,
        out: &mut Drawn,
    ) {
        let state = self.state(shows);
        let Some(inner) = inner else {
            // a part: its state hides bodies and sets their finishes
            for b in &self.bodies {
                let by = state
                    .filter(|s| s.hidden.contains(&b.id))
                    .map(|s| s.name.clone())
                    .or_else(|| {
                        extra
                            .iter()
                            .find(|(h, _)| h.path.is_empty() && h.body.as_ref() == Some(&b.id))
                            .map(|(_, n)| n.clone())
                    });
                if let Some(name) = &by {
                    out.hidden.push((
                        asm::HiddenItem {
                            path: way.to_vec(),
                            body: Some(b.id.clone()),
                        },
                        name.clone(),
                    ));
                }
                let finish = match over {
                    Some(set) => set.clone(),
                    // a body made from another shows what the state sets of
                    // that one
                    None => match state {
                        Some(s) => s
                            .finish_following(&b.id, b.finish.as_deref(), |id| {
                                if id == &b.id {
                                    return b.from.as_ref();
                                }
                                self.bodies.iter().find(|x| &x.id == id)?.from.as_ref()
                            })
                            .map(str::to_owned),
                        None => b.finish.clone(),
                    },
                };
                out.bodies.push(DrawnBody {
                    hidden: by.is_some(),
                    material: b.material.clone(),
                    finish,
                    library: self.library.clone(),
                });
            }
            return;
        };
        // a sub-assembly read as it changed: its list says other than its
        // bodies, so nothing in it can be told apart
        let listed: usize = inner.iter().map(asm::InnerComponent::body_count).sum();
        if listed != self.bodies.len() || depth > MAX_DEPTH {
            self.as_they_are(over, out);
            return;
        }
        let mut at = 0;
        for c in inner {
            let n = c.body_count();
            let mut here = way.to_vec();
            here.push(c.name.clone());
            let whole = state
                .filter(|s| s.hidden.contains(&c.name))
                .map(|s| s.name.clone())
                .or_else(|| {
                    extra
                        .iter()
                        .find(|(h, _)| h.body.is_none() && h.path.as_slice() == [c.name.clone()])
                        .map(|(_, n)| n.clone())
                });
            if let Some(name) = &whole {
                out.hidden.push((
                    asm::HiddenItem {
                        path: here.clone(),
                        body: None,
                    },
                    name.clone(),
                ));
            }
            // what in it this state hides, and what the state above does
            let mut inside: Vec<(asm::HiddenItem, String)> = state
                .and_then(|s| s.inside.get(&c.name).map(|set| (s, set)))
                .map(|(s, set)| set.iter().map(|h| (h.clone(), s.name.clone())).collect())
                .unwrap_or_default();
            for (h, name) in extra {
                if let Some((first, rest)) = h.path.split_first()
                    && first == &c.name
                    && !(rest.is_empty() && h.body.is_none())
                {
                    inside.push((
                        asm::HiddenItem {
                            path: rest.to_vec(),
                            body: h.body.clone(),
                        },
                        name.clone(),
                    ));
                }
            }
            let picks = state.and_then(|s| s.shows.get(&c.name).copied());
            let over_here =
                over.or_else(|| state.and_then(|s| s.finish_over(&c.name, c.seed.as_ref())));
            let start = out.bodies.len();
            match self.parts.get(&c.part.key()) {
                Some(l) if !c.part.missing && l.bodies.len() == n => {
                    if let Some(tag) = l.tag(picks) {
                        out.tags.push((here.clone(), tag));
                    }
                    l.walk(
                        c.sub.as_deref(),
                        picks,
                        over_here,
                        &here,
                        &inside,
                        depth + 1,
                        out,
                    );
                }
                _ => {
                    for b in self.bodies.iter().skip(at).take(n) {
                        out.bodies.push(DrawnBody {
                            hidden: false,
                            material: b.material.clone(),
                            finish: over_here.cloned().unwrap_or_else(|| b.finish.clone()),
                            library: self.library.clone(),
                        });
                    }
                }
            }
            if whole.is_some() {
                for b in &mut out.bodies[start..] {
                    b.hidden = true;
                }
            }
            at += n;
        }
    }
}

/// A part or body inside a component, as its tree row says it.
#[derive(Clone, Debug, PartialEq)]
pub struct InnerPick {
    pub component: ObjectName,
    pub item: asm::HiddenItem,
}

/// What H does with `picks`: whether it hides, and what. On what shows it hides,
/// on what is hidden itself it shows; what is hidden only for being inside
/// something hidden has nothing to bring back, as its row has no eye.
pub fn inner_toggle(
    a: &Assembly,
    picks: &[InnerPick],
) -> (bool, Vec<(ObjectName, asm::HiddenItem)>) {
    let there: Vec<(&InnerPick, &asm::Component)> = picks
        .iter()
        .filter_map(|p| Some((p, a.component(&p.component)?)))
        .collect();
    let show = there.iter().all(|(p, c)| c.hidden.contains(&p.item));
    let items = there
        .iter()
        .filter(|(p, c)| show || !asm::is_hidden(&c.hidden, &p.item.path, p.item.body.as_ref()))
        .map(|(p, _)| (p.component.clone(), p.item.clone()))
        .collect();
    (!show, items)
}

/// What the tree calls something inside `c`.
pub fn item_label(c: &asm::Component, item: &asm::HiddenItem) -> Option<String> {
    let inner = asm::inner_at(c.sub.as_deref().unwrap_or_default(), &item.path);
    let Some(body) = &item.body else {
        return inner.map(asm::InnerComponent::display_name);
    };
    let own = inner.map_or(c.own_bodies.as_slice(), |i| i.own_bodies.as_slice());
    own.iter()
        .find(|b| &b.name == body)
        .map(|b| b.label.clone())
}

/// The part or sub-assembly something inside `c` is of.
pub fn item_part<'a>(c: &'a asm::Component, item: &asm::HiddenItem) -> Option<&'a asm::PartLink> {
    if item.path.is_empty() {
        return Some(&c.part);
    }
    asm::inner_at(c.sub.as_deref()?, &item.path).map(|i| &i.part)
}

/// A component going in where the user clicks, dropped at the pointer. It is made in a step of the engine's held open, so
/// the view shows the real thing and the part, closed or not, is read once; only
/// the app knows where it is until OK sends that, and Cancel takes it all back.
/// Pasted or duplicated components go in the same way, together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placing {
    /// What goes in, each component where the engine made it; empty until it
    /// has.
    pub made: Vec<(ObjectName, Placement)>,
    /// How far the pointer has them moved from there, all alike, each keeping
    /// its turn. `None`: where they landed, the pointer not yet in the view.
    pub shift: Option<DVec3>,
    /// Where it was let go in the view, dragged in from the PDM's pane
    /// (view px and the view's size): put down there once
    /// the engine has made it and its mesh has come.
    pub drop: Option<[f64; 4]>,
    /// Copies going in: Paste or Duplicate, what the panel
    /// and the status bar call it. `None`: Insert Components.
    pub copying: Option<cad_words::Msg>,
    /// What each of `made` is a copy of, in its order: the
    /// display states give each copy what they hold of its original. Empty for
    /// an insert.
    pub of: Vec<ObjectName>,
    /// An insert's part, to put it in again split into its bodies or whole. None for copies.
    pub again: Option<InsertAgain>,
}

/// Split Part… on a whole component: its part's bodies to keep, and
/// where each of its mates goes. The engine's plan comes back once
/// asked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Splitting {
    pub component: ObjectName,
    pub plan: Option<cad_protocol::assembly::SplitPlan>,
    pub ticked: std::collections::BTreeSet<ObjectName>,
}

/// What Insert Components put on the pointer, so Split parts and a body
/// ticked put it in again in the same held step.
#[derive(Clone, Debug, PartialEq)]
pub struct InsertAgain {
    pub source: cad_protocol::assembly::PartSource,
    pub placement: Option<Placement>,
    pub label: String,
    /// Split parts: the bodies ticked go in, each a component of its own;
    /// off (every insert starts so), the part whole.
    pub split: bool,
    /// The part's solid bodies, what the part calls each and its name, as
    /// the part whole showed them; empty until it has gone in once.
    pub bodies: Vec<(ObjectName, String)>,
    pub ticked: std::collections::BTreeSet<ObjectName>,
}

impl Placing {
    /// The engine has made what goes in.
    pub fn ready(&self) -> bool {
        !self.made.is_empty()
    }

    /// Whether `name` is among what goes in.
    pub fn holds(&self, name: &ObjectName) -> bool {
        self.made.iter().any(|(n, _)| n == name)
    }

    /// Where each goes now: where it was made, moved by `shift`.
    pub fn placements(&self) -> Vec<(ObjectName, Placement)> {
        self.made
            .iter()
            .map(|(n, p)| (n.clone(), shifted(p, self.shift)))
            .collect()
    }
}

/// `p` moved by `by`, its turn kept.
pub fn shifted(p: &Placement, by: Option<DVec3>) -> Placement {
    match by {
        Some(by) => Placement::new(p.rotation(), p.translation() + by),
        None => *p,
    }
}

/// What Copy took in an assembly: its components, to paste
/// copies of into the same assembly, each as it is when pasted.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentClip {
    pub doc: cad_core::ids::DocId,
    pub components: Vec<ObjectName>,
}

/// What the status bar calls `names`: as the tree does for one
/// ("Bracket<2>"), else how many.
pub fn components_said(a: &Assembly, names: &[ObjectName]) -> String {
    match names {
        [one] => a
            .component(one)
            .map(asm::Component::display_name)
            .unwrap_or_else(|| words::count_components(&1usize).to_string()),
        _ => words::count_components(&names.len()).to_string(),
    }
}

/// Move or Rotate Component with the shared gizmo (`gizmo_use` draws and drags it):
/// on the one floating component selected, at its middle along its own
/// axes, the arrows, squares and centre move it and the rings turn it,
/// its mates holding it as a drag does (solved here, the kernel told on
/// release, one undo step); on several, at their middle along the
/// assembly's axes, they go together as G and R take them, their mates
/// solved on release. A distance or an angle typed goes
/// along or about the axis last dragged. OK (Enter, a right-click) or
/// Cancel (Esc) ends it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transform {
    pub motion: Motion,
    /// The component's own axis (0, 1, 2) a typed value goes along or
    /// about: the last handle dragged's, Z at first.
    pub axis: usize,
    pub entry: Option<ValueField>,
    /// How far the drag under way has gone along its handle, mm, or turned,
    /// degrees: what the label beside the pointer says.
    pub amount: f64,
    /// The components a drag under way on several took, each where it was
    /// when taken (`assembly_grab`'s `assembly_group_*`); empty for one,
    /// whose drag is the view's `drag`.
    pub starts: Vec<(ObjectName, Placement)>,
    /// What moves inside a flexible sub-assembly was picked, not the whole of
    /// it: the component, and which by its path there
    /// (`crate::flexible::handled`).
    pub inside: Option<(ObjectName, Vec<ObjectName>)>,
}

impl Transform {
    pub fn new(motion: Motion) -> Self {
        Self {
            motion,
            axis: 2,
            ..Default::default()
        }
    }

    /// What its value field holds.
    pub fn value_kind(&self) -> Kind {
        match self.motion {
            Motion::Move => Kind::Length,
            Motion::Rotate => Kind::Angle,
        }
    }

    /// The label of its value: the axis it goes along or about.
    pub fn value_label(&self) -> String {
        let axis = ["X", "Y", "Z"][self.axis.min(2)];
        match self.motion {
            Motion::Move => words::distance_along_axis(&axis).to_string(),
            Motion::Rotate => words::angle_about_axis(&axis).to_string(),
        }
    }
}

/// Where `start` goes for a gizmo handle's `motion`:
/// moved by the shift, each of the component's own axes it moves along
/// rounded to `step`; or turned about the ring's axis through `centre`,
/// rounded to `turn` degrees. The placement, and how far (mm along the
/// handle, or degrees).
pub fn gizmo_moved(
    start: &Placement,
    centre: DVec3,
    axes: [DVec3; 3],
    handle: cad_render::gizmo::Handle,
    motion: cad_render::gizmo::Motion,
    step: f64,
    turn: f64,
) -> (Placement, f64) {
    use cad_render::gizmo::{Motion as G, snap};
    match motion {
        G::Shift(v) => {
            let along: Vec<f64> = axes.iter().map(|a| snap(v.dot(*a), step)).collect();
            let v = axes[0] * along[0] + axes[1] * along[1] + axes[2] * along[2];
            let amount = match handle.axis() {
                Some(i) if matches!(handle, cad_render::gizmo::Handle::Arrow(_)) => along[i],
                _ => v.length(),
            };
            (
                Placement::new(start.rotation(), start.translation() + v),
                amount,
            )
        }
        G::Turn(deg) => {
            let deg = snap(deg, turn);
            let axis = handle.axis().map(|i| axes[i]).unwrap_or(DVec3::Z);
            (turned(start, centre, axis, deg), deg)
        }
        // a component has no scale circle: it stays
        G::Scale(_) | G::Stretch(_) => (*start, 0.0),
    }
}

/// `start` turned `deg` degrees about `axis` through `centre`.
pub fn turned(start: &Placement, centre: DVec3, axis: DVec3, deg: f64) -> Placement {
    let q = glam::DQuat::from_axis_angle(axis.normalize_or_zero(), deg.to_radians());
    Placement::new(
        q * start.rotation(),
        q * (start.translation() - centre) + centre,
    )
}

impl AssemblyView {
    /// Whether a component shows: visible, in the configuration showing,
    /// its part found, and not left out by Isolate.
    pub fn shows(&self, a: &Assembly, name: &ObjectName) -> bool {
        a.component(name).is_some_and(|c| self.shows_one(c))
    }

    /// [`Self::shows`], of the component itself.
    pub fn shows_one(&self, c: &asm::Component) -> bool {
        c.visible
            && !c.out()
            && !c.part.missing
            && self
                .isolated
                .last()
                .is_none_or(|only| only.contains(&c.name))
    }

    /// Whether the view keeps its last picture whole for now: a component is
    /// to be drawn as something else than it is (another configuration of its
    /// part or sub-assembly), and that one's mesh, or what it looks like, is
    /// still on its way. Not while components are being moved,
    /// which show where the pointer has them.
    pub fn waits(&self, a: &Assembly) -> bool {
        self.meshes_coming
            && self.drag.is_none()
            && self.grab.is_none()
            && self.transform.is_none()
            && a.components.iter().filter(|c| !c.part.missing).any(|c| {
                let key = mesh_key(c);
                self.built.get(&c.name).is_some_and(|(was, _)| *was != key)
                    && (!self.meshes.contains_key(&key)
                        || self.stale.contains(&key)
                        || !self.linked.contains_key(&c.part.key()))
            })
    }

    /// Takes a part's new mesh.
    pub fn set_mesh(&mut self, key: String, mesh: Arc<TessellatedShape>) {
        // the part's first mesh, or one replaced: not the other level's
        // first, which is the same part drawn coarser or finer
        let part = part_of_mesh(&key);
        let first = !self.meshes.keys().any(|k| part_of_mesh(k) == part);
        let moved = key.strip_suffix(FAST).unwrap_or(&key) != part;
        // one flexible use's count goes on from one of its meshes to the next:
        // back where it was, its part may be another
        let before = match moved {
            true => (self.generation.iter())
                .filter(|(k, _)| part_of_mesh(k) == part)
                .map(|(_, g)| *g)
                .max(),
            false => self.generation.get(&key).copied(),
        };
        self.generation.insert(key.clone(), before.unwrap_or(0) + 1);
        if first || moved || self.meshes.contains_key(&key) {
            *self.part_generation.entry(part.to_owned()).or_default() += 1;
        }
        // as its insides were before: nothing shows that now
        if moved {
            let was = |k: &str| {
                k != key && part_of_mesh(k) == part && k.ends_with(FAST) == key.ends_with(FAST)
            };
            self.meshes.retain(|k, _| !was(k));
            self.generation.retain(|k, _| !was(k));
            self.stale.retain(|k| !was(k));
            self.body_boxes.borrow_mut().retain(|k, _| !was(k));
        }
        self.stale.remove(&key);
        self.meshes.insert(key, mesh);
    }

    /// What `r` is as mates take it, when known: a datum (the same in every
    /// part's frame) and a component whole at once, an element once the
    /// kernel has said (`entities`); `Some(None)` for one no mate takes.
    pub fn entity_of(&self, r: &MateRef) -> Option<Option<Entity>> {
        if let Some(d) = r.datum {
            return Some(Some(d.entity()));
        }
        if r.whole() {
            return Some(Some(Entity::Whole));
        }
        self.entities.get(r).cloned()
    }

    /// Which of what moves inside a flexible sub-assembly `r` is on, whose
    /// frame [`Self::entity_of`] is then in; empty: the component itself.
    pub fn within(&self, r: &MateRef) -> &[ObjectName] {
        self.entities_within.get(r).map_or(&[], Vec::as_slice)
    }

    /// What `r` is, where it is in the assembly.
    pub fn placed_entity(&self, a: &Assembly, r: &MateRef) -> Option<Entity> {
        let at = a.place_within(&r.component, self.within(r))?;
        Some(self.entity_of(r)??.placed(&at))
    }

    /// Parts of `a` with no mesh yet, or an old one.
    pub fn needed(&self, a: &Assembly) -> Vec<(String, ObjectName)> {
        let mut out: Vec<(String, ObjectName)> = Vec::new();
        for c in a.components.iter().filter(|c| !c.part.missing) {
            let key = mesh_key(c);
            if (!self.meshes.contains_key(&key) || self.stale.contains(&key))
                && !out.iter().any(|(k, _)| k == &key)
            {
                out.push((key, c.name.clone()));
            }
        }
        out
    }
}

/// What a drag asks of the kernel: the grabbed point pulled toward the
/// pointer's ray (moving), or a placement (Rotate Component).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DragTo {
    Pull(Pull),
    Place(Placement),
}

/// A drag solved here, in the app, on every pointer move (waiting for the kernel's answer to each
/// move, the part followed in slow motion, then as if on elastic): the mates as cad-core's
/// equations, solved by its `pull` and `solve` in microseconds; the kernel hears once, when the
/// component is let go, and its answer replaces this one (the same equations: it lands where it
/// shows).
#[derive(Clone, Debug, PartialEq)]
pub struct LocalDrag {
    /// What is dragged, among what the assembly's solver moves: a component's
    /// index, or that of something moving inside a flexible one.
    pub which: usize,
    /// What the solver moves, as it all was when this began, and the mates
    /// inside flexible sub-assemblies.
    pub bodies: asm::Bodies,
    /// The assembly's own mates.
    pub constraints: Vec<Constraint>,
    /// The mate each constraint is.
    pub mates: Vec<ObjectName>,
    /// Where every component is, as last solved here.
    pub placements: Vec<Placement>,
    /// Where they were when this began solving: what the engine has.
    pub start: Vec<Placement>,
    /// What the pointer last asked for: the same again moves nothing (a
    /// pointer held still sends moves to where it already is).
    pub asked: Option<DragTo>,
    /// How far round from where it is the component is asked to turn
    /// (`asm::followed`).
    turned: DVec3,
}

impl LocalDrag {
    /// The drag of `component` in `a`, or of what is `within` it, once every
    /// mate's entities are known to `v` (`assembly.entities`); else the sides
    /// still to ask for. Suppressed and broken mates, and sides the kernel could
    /// not describe, hold nothing (as the kernel's solve leaves them out).
    pub fn build(
        a: &Assembly,
        component: &ObjectName,
        within: &[ObjectName],
        v: &AssemblyView,
    ) -> Result<LocalDrag, Vec<MateRef>> {
        // the assembly's own frame after the components, fixed: what a mate to
        // its planes, axes or origin holds to
        let bodies = a.bodies();
        let which = a
            .components
            .iter()
            .position(|c| &c.name == component)
            .and_then(|k| match within {
                [] => Some(k),
                path => bodies.rider(k, path),
            })
            .ok_or_else(Vec::new)?;
        let live: Vec<&Mate> = a
            .mates
            .iter()
            .filter(|m| !m.suppressed && !matches!(m.status, asm::MateStatus::Broken { .. }))
            .collect();
        let entity = |r: &MateRef| v.entity_of(r);
        let unknown: Vec<MateRef> = live
            .iter()
            .flat_map(|m| [&m.first, &m.second])
            .filter(|r| entity(r).is_none())
            .cloned()
            .collect();
        if !unknown.is_empty() {
            return Err(unknown);
        }
        let at = |r: &MateRef| a.placement_of(&r.component).unwrap_or_default();
        let (mates, constraints) = live
            .iter()
            .filter_map(|m| {
                let (Some(Some(ea)), Some(Some(eb))) = (entity(&m.first), entity(&m.second)) else {
                    return None;
                };
                // a lock holds them where they are now
                let relative = at(&m.first).inverse().then(&at(&m.second));
                let sides = ((&ea, v.within(&m.first)), (&eb, v.within(&m.second)));
                let c = bodies.constraint_of(a, m, sides.0, sides.1, relative);
                Some((m.name.clone(), c.ok()?))
            })
            .unzip();
        Ok(LocalDrag {
            which,
            mates,
            constraints,
            start: bodies.placements.clone(),
            placements: bodies.placements.clone(),
            bodies,
            asked: None,
            turned: DVec3::ZERO,
        })
    }

    /// Solves for what the pointer asks: the grabbed point pulled toward
    /// its ray, or (turning) the component driven to the placement within its
    /// mates; either way the dragged one alone where it can go alone, the
    /// rest as little as they can (`asm::drive`). Asked the same again, it
    /// stays.
    pub fn step(&mut self, to: &DragTo) {
        if self.asked.as_ref() == Some(to) {
            return;
        }
        self.asked = Some(*to);
        let goal = match to {
            DragTo::Pull(p) => asm::Goal::Ray {
                point: DVec3::from_array(p.point),
                origin: DVec3::from_array(p.origin),
                direction: DVec3::from_array(p.direction),
            },
            DragTo::Place(p) => asm::Goal::Place(asm::followed(
                &self.placements[self.which],
                p,
                &mut self.turned,
            )),
        };
        self.placements = self
            .bodies
            .drive(&self.placements, &self.constraints, self.which, goal);
    }

    /// The limits this drag has come up against: each mate, which end and its
    /// value.
    pub fn stops(&self) -> Vec<(ObjectName, asm::End, f64)> {
        (self.mates.iter().zip(&self.constraints))
            .filter_map(|(name, c)| {
                let (end, at) = self.stop(c)?;
                Some((name.clone(), end, at))
            })
            .collect()
    }

    /// [`Self::stops`] of the mates inside flexible sub-assemblies.
    pub fn stops_inside(&self) -> impl Iterator<Item = (&asm::Inside, asm::End, f64)> {
        self.bodies.joints.iter().filter_map(|j| {
            let (end, at) = self.stop(&j.constraint)?;
            Some((j, end, at))
        })
    }

    /// The end of its reach the drag took a mate to, and its value.
    fn stop(&self, c: &Constraint) -> Option<(asm::End, f64)> {
        let limit = c.limit.as_ref()?;
        let value = c.value(&self.placements)?;
        // one it stood at from the start and leaves alone says nothing
        let moved = [c.first, c.second].iter().any(|&i| {
            (self.placements.get(i).zip(self.start.get(i)))
                .is_some_and(|(now, was)| i == self.which || !now.near(was, 1e-9))
        });
        let end = limit.end_at(value).filter(|_| moved)?;
        let at = match end {
            asm::End::Least => limit.least,
            asm::End::Most => limit.most,
        };
        Some((end, at?))
    }

    /// What a limited mate is at as the drag has it.
    pub fn reads(&self, mate: &ObjectName) -> Option<f64> {
        let k = self.mates.iter().position(|m| m == mate)?;
        self.constraints[k].value(&self.placements)
    }

    /// The components besides the dragged one that this drag moved, and where
    /// it put them (`assembly.move`'s `others`), out of the assembly's
    /// `components` in order (the assembly's own frame, last, is never one).
    pub fn others(&self, a: &Assembly) -> Vec<(ObjectName, Placement)> {
        a.components
            .iter()
            .zip(&self.placements)
            .zip(&self.start)
            .enumerate()
            .filter(|(i, ((c, now), was))| *i != self.which && !c.fixed && !now.near(was, 1e-12))
            .map(|(_, ((c, now), _))| (c.name.clone(), *now))
            .collect()
    }

    /// What this drag moved inside flexible sub-assemblies besides what is
    /// dragged, in the assembly, and which of them that is.
    pub fn others_inside(&self, a: &Assembly) -> Vec<(ObjectName, Vec<ObjectName>, Placement)> {
        let bodies = &self.bodies;
        (bodies
            .seats(&self.placements)
            .zip(bodies.seats(&self.start)))
        .filter(|((_, _, now), (_, _, was))| !now.near(was, 1e-12))
        .filter_map(|((k, path, _), _)| {
            let body = bodies.rider(k, path)?;
            let name = a.components.get(k)?.name.clone();
            (body != self.which).then(|| (name, path.to_vec(), self.placements[body]))
        })
        .collect()
    }

    /// Where the dragged component is now.
    pub fn at(&self) -> Placement {
        self.placements[self.which]
    }
}

/// A component dragged in the view: the point grabbed stays under the
/// pointer as far as its mates allow; or it turns (Rotate Component), the
/// solve keeping it to its mates. Solved here once the mates' entities
/// are known ([`LocalDrag`]), by the kernel until then.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentDrag {
    pub component: ObjectName,
    /// What moves inside it is dragged, not the whole of it: which, by its path
    /// there. `start` and `point` are then of that.
    pub within: Vec<ObjectName>,
    pub start: Placement,
    /// Where the pointer took hold of it, in the component's own frame.
    pub point: DVec3,
    /// The pointer where it took hold (view px), for turning.
    pub at: (f64, f64),
    /// What a turn goes about: the component's middle.
    pub centre: DVec3,
    /// The pointer turns it (Rotate Component's drag); a gizmo's drag
    /// sets it too, its placements coming from the gizmo, never a pull.
    pub rotate: bool,
    /// It turns (Rotate Component, a gizmo's ring): its undo step is
    /// Rotate Component, else Move Component.
    pub turns: bool,
    /// A move is with the kernel; the latest asked for meanwhile goes
    /// next.
    pub in_flight: bool,
    pub pending: Option<DragTo>,
    /// The kernel was told the drag began.
    pub began: bool,
    /// The pointer's latest ray, and when (for the lag in the log).
    pub ray: Option<(DVec3, DVec3, std::time::Instant)>,
    /// The drag solved here, once the mates' entities are known.
    pub local: Option<LocalDrag>,
    /// What the pointer last asked for.
    pub last: Option<DragTo>,
    /// The limit it is up against, as the status bar says it.
    pub stopped: Option<(ObjectName, asm::End)>,
}

impl ComponentDrag {
    /// What it moves: the component, and which of what is inside it.
    pub fn moving(&self) -> (ObjectName, Vec<ObjectName>) {
        (self.component.clone(), self.within.clone())
    }

    /// What the pointer ray `(o, d)` asks: the grabbed point pulled
    /// toward it; or, turning, the placement for the pointer at `(x, y)`
    /// (0.6 degrees a pixel, about the camera's `right` and `up`).
    pub fn target(&self, o: DVec3, d: DVec3, px: (f64, f64), right: DVec3, up: DVec3) -> DragTo {
        if self.rotate {
            let (dx, dy) = (px.0 - self.at.0, px.1 - self.at.1);
            let rate = 0.6_f64.to_radians();
            let turn = glam::DQuat::from_axis_angle(up, dx * rate)
                * glam::DQuat::from_axis_angle(right, dy * rate);
            let r = turn * self.start.rotation();
            let t = turn * (self.start.translation() - self.centre) + self.centre;
            return DragTo::Place(Placement::new(r, t));
        }
        DragTo::Pull(Pull {
            point: self.point.to_array(),
            origin: o.to_array(),
            direction: d.to_array(),
        })
    }
}

/// Which of the Mate tool's values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MateField {
    /// The distance or the angle.
    #[default]
    Value,
    /// The ends of its limits.
    Least,
    Most,
}

impl MateField {
    /// As a command names it, else the value.
    pub fn named(name: Option<&str>) -> Self {
        match name {
            Some("least") => MateField::Least,
            Some("most") => MateField::Most,
            _ => MateField::Value,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            MateField::Value => "value",
            MateField::Least => "least",
            MateField::Most => "most",
        }
    }

    /// The one Tab goes on to.
    pub fn next(self) -> Self {
        match self {
            MateField::Value => MateField::Least,
            MateField::Least => MateField::Most,
            MateField::Most => MateField::Value,
        }
    }
}

/// The Mate tool: two entities on two components, the mate between them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MateTool {
    /// Opened to look at, its assembly one that cannot be changed here: its panel is greyed and it builds nothing.
    pub viewing: bool,
    /// What was picked, in order (two at most).
    pub picks: Vec<MateRef>,
    /// The mates the two picks take, the usual choice first.
    pub kinds: Vec<MateKind>,
    pub kind: Option<MateKind>,
    pub align: MateAlign,
    /// Distance (mm) or angle (degrees).
    pub value: f64,
    /// The value bound to variables, as typed.
    pub expression: Option<String>,
    pub flip: bool,
    /// Two origins, Coincident: their X, Y and Z axes lined up too; off until switched on.
    pub align_axes: bool,
    /// A Distance or an Angle that moves between two ends, and those: kept
    /// while it is switched off, for it to come back as it was.
    pub limited: bool,
    pub limits: Limits,
    /// With limits, `value` is where the part is; this says it was typed or
    /// flipped, and the part is to go there.
    pub put: bool,
    /// Which value is typed in, or was refused.
    pub typing: MateField,
    /// The value being typed.
    pub entry: Option<ValueField>,
    /// The value follows a variable and was clicked or typed at: nothing
    /// happened, and the panel says where it is changed (as a feature tool's bound field: `FeatureTool::refused`).
    pub refused: bool,
    /// The mate previewed in a transaction (made, or the one edited).
    pub mate: Option<ObjectName>,
    /// A transaction is open on the document.
    pub session: bool,
    /// An existing mate opened for editing: its label.
    pub editing: Option<String>,
    pub error: Option<cad_words::Text>,
    /// A build is with the kernel; changes wait for it.
    pub busy: bool,
    /// Since when that build has been out: nothing holds
    /// the app for it, so its panel says Solving… with its time.
    pub busy_since: Option<std::time::Instant>,
    /// A change made while busy: build again once it lands.
    pub dirty: bool,
    /// OK waiting for the build with the value just typed.
    pub accept: bool,
    /// The two entities where they were when picked, before any preview
    /// moved them: a Distance or Angle chosen later starts from how they
    /// were.
    pub placed: Option<(Entity, Entity)>,
    /// Picks (indices) whose element their part no longer has: a mate
    /// opened for editing after its part changed. Shown Lost in the pick
    /// box; the next pick takes the first one's place.
    pub lost: Vec<usize>,
    /// A lost pick was picked again while editing: the mate is built
    /// with it once its entity is known.
    pub repicked: bool,
}

/// Which of a component pattern tool's value fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatternField {
    /// The spacing (a row) or the angle (round an axis).
    Gap,
    /// How many instances, the seed one of them.
    Count,
    /// Direction 2's spacing and its instances.
    GapAcross,
    CountAcross,
}

impl PatternField {
    /// As a command names it: `count`, else the gap.
    pub fn named(name: Option<&str>) -> Option<Self> {
        match name? {
            "count" => Some(PatternField::Count),
            "gap" => Some(PatternField::Gap),
            "gap2" => Some(PatternField::GapAcross),
            "count2" => Some(PatternField::CountAcross),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            PatternField::Count => "count",
            PatternField::Gap => "gap",
            PatternField::GapAcross => "gap2",
            PatternField::CountAcross => "count2",
        }
    }

    /// It holds how many, not how far.
    pub fn counts(self) -> bool {
        matches!(self, PatternField::Count | PatternField::CountAcross)
    }
}

/// The boxes of a component pattern's panel, by `PatternTool::active`: their
/// places in its contract's inputs.
pub const ALONG_BOX: usize = 0;
pub const SEEDS_BOX: usize = 1;
pub const SKIP_BOX: usize = 2;
pub const ACROSS_BOX: usize = 3;

/// Linear or Circular Component Pattern:
/// its direction or axis and the components it copies in pick boxes, its
/// spacing or angle and its count; previewed in a step held open, as the
/// Mate tool's mate is, OK keeping it and Cancel taking it back.
#[derive(Clone, Debug)]
pub struct PatternTool {
    /// Opened to look at, as a mate is (`MateTool::viewing`).
    pub viewing: bool,
    pub circular: bool,
    /// Its direction, or the axis it turns about.
    pub along: Option<MateRef>,
    /// The components it copies.
    pub seeds: Vec<ObjectName>,
    /// The instances it leaves out, each a copy's index (1 the first past
    /// the seed): what Instances to Skip lists.
    pub skip: Vec<u32>,
    /// The expressions its values follow, by value (`count`, `spacing`,
    /// `angle`): a value not here is its own.
    pub expressions: std::collections::BTreeMap<String, String>,
    /// Typing over a value that follows a variable varying by configuration
    /// was refused: which, so the panel says where it is changed.
    pub refused: Option<PatternField>,
    /// The box clicks go into: 0 the direction's, 1 the components', 2
    /// Instances to Skip, 3 Direction 2's.
    pub active: usize,
    /// Direction 2 is on, a linear pattern's alone: what it is,
    /// its spacing (typed, or come with the pattern: `spaced_across`), its
    /// instances and which way it goes.
    pub second: bool,
    pub across: Option<MateRef>,
    pub spacing_across: f64,
    pub spaced_across: bool,
    pub count_across: u32,
    pub flip_across: bool,
    /// mm between instances.
    pub spacing: f64,
    /// The spacing was typed or came with the pattern: what is picked next
    /// no longer sets it (`room`).
    pub spaced: bool,
    /// Degrees between instances, or over all of them with `equal`.
    pub angle: f64,
    pub count: u32,
    pub equal: bool,
    pub flip: bool,
    /// The field typed in, and its text.
    pub typing: PatternField,
    pub entry: Option<ValueField>,
    /// A pattern opened to edit: its name and label.
    pub editing: Option<(ObjectName, String)>,
    /// The pattern previewed in the step held open.
    pub made: Option<ObjectName>,
    /// A step is open on the document.
    pub session: bool,
    pub error: Option<cad_words::Text>,
    /// A build is with the engine; a change waits for it.
    pub busy: bool,
    pub busy_since: Option<std::time::Instant>,
    /// Changed while busy: built again once it lands.
    pub dirty: bool,
    /// OK waiting for the build with the value just typed.
    pub accept: bool,
    /// Its handle in the view being dragged (`pattern_gizmo`).
    pub drag: Option<crate::pattern_gizmo::PatternDrag>,
}

impl PatternTool {
    /// A new pattern: in a row, 3 of them as far apart as what is copied
    /// needs (`room`); round an axis, 4 spread all round.
    pub fn new(circular: bool) -> Self {
        Self {
            viewing: false,
            circular,
            along: None,
            seeds: vec![],
            skip: vec![],
            expressions: Default::default(),
            refused: None,
            active: ALONG_BOX,
            second: false,
            across: None,
            spacing_across: 50.0,
            spaced_across: false,
            count_across: 2,
            flip_across: false,
            spacing: 50.0,
            spaced: false,
            angle: 360.0,
            count: if circular { 4 } else { 3 },
            equal: true,
            flip: false,
            typing: PatternField::Gap,
            entry: None,
            editing: None,
            made: None,
            session: false,
            error: None,
            busy: false,
            busy_since: None,
            dirty: false,
            accept: false,
            drag: None,
        }
    }

    /// The tool opened on a pattern, to change it.
    pub fn editing(p: &asm::ComponentPattern) -> Self {
        let mut t = Self::new(matches!(p.how, asm::PatternHow::Circular { .. }));
        match p.how {
            asm::PatternHow::Linear {
                spacing,
                count,
                rows,
            } => {
                t.spacing = spacing;
                t.spaced = true;
                t.count = count;
                if let Some(rows) = rows {
                    t.second = true;
                    t.spacing_across = rows.spacing;
                    t.spaced_across = true;
                    t.count_across = rows.count;
                }
            }
            asm::PatternHow::Circular {
                angle,
                count,
                equal,
            } => {
                t.angle = angle;
                t.count = count;
                t.equal = equal;
            }
        }
        t.along = Some(p.along.clone());
        t.seeds = p.seeds.clone();
        t.skip = p.skip.clone();
        t.expressions = p.expressions.clone();
        t.flip = p.flip;
        t.across = p.across.clone();
        t.flip_across = p.flip_across;
        t.active = SEEDS_BOX;
        t.editing = Some((p.name.clone(), p.label.clone()));
        t.made = Some(p.name.clone());
        t
    }

    /// What it copies is `long` in its direction: until a spacing is typed,
    /// the copies stand a fifth of that apart at least, a round number of
    /// millimetres on (50 mm put a screw's far away and a
    /// plate's inside one another). With `second`, across, for Direction 2's.
    pub fn room(&mut self, long: f64, second: bool) {
        const ROUND: [f64; 9] = [1.0, 1.2, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 8.0];
        let (spaced, field) = match second {
            true => (self.spaced_across, PatternField::GapAcross),
            false => (self.spaced, PatternField::Gap),
        };
        if self.circular || spaced || self.expression(field).is_some() {
            return;
        }
        // (thinner than this, its copies touch at any spacing worth typing)
        let least = (long * 1.2).max(1.0);
        if !least.is_finite() {
            return;
        }
        let ten = 10f64.powf(least.log10().floor());
        let spacing = ROUND
            .iter()
            .map(|r| r * ten)
            .find(|s| *s >= least * (1.0 - 1e-9))
            .unwrap_or(10.0 * ten);
        match second {
            true => self.spacing_across = spacing,
            false => self.spacing = spacing,
        }
    }

    /// What Direction 2 is on, while it is.
    pub fn second_picked(&self) -> Option<&MateRef> {
        self.across.as_ref().filter(|_| self.has_second())
    }

    /// Direction 2 is on, which a ring never has.
    pub fn has_second(&self) -> bool {
        self.second && !self.circular
    }

    /// Direction 2 switched on or off: on with nothing picked for it, clicks
    /// go into its box.
    pub fn toggle_second(&mut self) {
        self.second = !self.second;
        if self.second && self.across.is_none() {
            self.active = ACROSS_BOX;
        } else if !self.second && self.active == ACROSS_BOX {
            self.active = SEEDS_BOX;
        }
        if !self.second && self.typing_across() {
            self.entry = None;
            self.typing = PatternField::Gap;
        }
        self.error = None;
    }

    fn typing_across(&self) -> bool {
        matches!(
            self.typing,
            PatternField::GapAcross | PatternField::CountAcross
        )
    }

    /// The box Tab goes to next, as the panel lists them.
    pub fn next_box(&self) -> usize {
        match self.active {
            ALONG_BOX => SEEDS_BOX,
            SEEDS_BOX if self.has_second() => ACROSS_BOX,
            SEEDS_BOX | ACROSS_BOX => SKIP_BOX,
            _ => ALONG_BOX,
        }
    }

    /// The field Tab goes to next, as the panel lists them.
    pub fn next_field(&self) -> PatternField {
        match self.typing {
            PatternField::Gap => PatternField::Count,
            PatternField::Count if self.has_second() => PatternField::GapAcross,
            PatternField::GapAcross => PatternField::CountAcross,
            PatternField::Count | PatternField::CountAcross => PatternField::Gap,
        }
    }

    pub fn title(&self) -> String {
        match &self.editing {
            Some((_, label)) => label.clone(),
            None => self.name().text().to_owned(),
        }
    }

    /// The tool's name, as a message.
    pub fn name(&self) -> cad_words::Msg {
        match self.circular {
            true => words::CIRCULAR_COMPONENT_PATTERN,
            false => words::LINEAR_COMPONENT_PATTERN,
        }
    }

    pub fn how(&self) -> asm::PatternHow {
        if self.circular {
            asm::PatternHow::Circular {
                angle: self.angle,
                count: self.count,
                equal: self.equal,
            }
        } else {
            asm::PatternHow::Linear {
                spacing: self.spacing,
                count: self.count,
                rows: self.has_second().then_some(asm::PatternRows {
                    spacing: self.spacing_across,
                    count: self.count_across,
                }),
            }
        }
    }

    /// The instances it leaves out as its count has it: none past its last
    /// copy, each once, in order.
    pub fn skipped(&self) -> Vec<u32> {
        self.how().skipped(&self.skip)
    }

    /// Copy `index` left out, or made again (a click on it while Instances
    /// to Skip takes clicks, its row's ×).
    pub fn toggle_skip(&mut self, index: u32) {
        let mut skip = self.skipped();
        match skip.iter().position(|i| *i == index) {
            Some(k) => {
                skip.remove(k);
            }
            None => skip.push(index),
        }
        skip.sort_unstable();
        self.skip = skip;
    }

    /// Its contract: its boxes, in order the direction's
    /// or axis's, the components', Instances to Skip, what each takes and
    /// says; its values and options.
    pub fn contract(&self) -> &'static cad_tools::Tool {
        if self.circular {
            &cad_tools::CIRCULAR_COMPONENT_PATTERN
        } else {
            &cad_tools::LINEAR_COMPONENT_PATTERN
        }
    }

    /// The path a value of it is bound at (`cad_features::assembly`).
    pub fn path(&self, field: PatternField) -> &'static str {
        match field {
            PatternField::Count => "count",
            PatternField::Gap if self.circular => "angle",
            PatternField::Gap => "spacing",
            PatternField::GapAcross => "spacing2",
            PatternField::CountAcross => "count2",
        }
    }

    /// The expression a value follows, if it follows one.
    pub fn expression(&self, field: PatternField) -> Option<&str> {
        self.expressions.get(self.path(field)).map(String::as_str)
    }

    /// The expressions sent with a build: its count's and this kind's gap's,
    /// and Direction 2's while it is on.
    pub fn sent_expressions(&self) -> std::collections::BTreeMap<String, String> {
        let across: &[PatternField] = match self.has_second() {
            true => &[PatternField::GapAcross, PatternField::CountAcross],
            false => &[],
        };
        [PatternField::Count, PatternField::Gap]
            .into_iter()
            .chain(across.iter().copied())
            .filter_map(|f| Some((self.path(f).to_owned(), self.expression(f)?.to_owned())))
            .collect()
    }

    /// The variable a value follows, when typing over it was refused.
    pub fn refused_variable(&self) -> Option<String> {
        self.expression(self.refused?)
            .and_then(crate::value_field::follows)
    }

    /// Why a value cannot be typed over, when it was just refused, as it
    /// is drawn.
    pub fn refused_note(&self, vars: &[cad_core::document::Variable]) -> Option<String> {
        let e = self.expression(self.refused?)?;
        Some(
            crate::value_field::refused_note(e, vars)
                .render()
                .into_owned(),
        )
    }

    /// Unlink: the value keeps what it comes to and follows nothing.
    /// Whether it followed a variable.
    pub fn unlink(&mut self, field: PatternField) -> bool {
        self.refused = None;
        let path = self.path(field).to_owned();
        self.expressions.remove(&path).is_some()
    }

    /// A value made to follow `expression` (`=name`), its number kept until
    /// the build reads it.
    pub fn bind(&mut self, field: PatternField, expression: &str) {
        let path = self.path(field).to_owned();
        self.expressions.insert(path, expression.to_owned());
    }

    /// Its directions and the components to copy are picked.
    pub fn ready(&self) -> bool {
        self.along.is_some()
            && !self.seeds.is_empty()
            && (!self.has_second() || self.across.is_some())
    }

    /// Why OK keeps nothing yet, as its greyed button says.
    pub fn ok_waits(&self) -> Option<cad_words::Text> {
        if self.along.is_none() {
            return Some(if self.circular {
                words::PICK_AN_AXIS_TO_TURN_ABOUT.into()
            } else {
                words::PICK_A_DIRECTION.into()
            });
        }
        if self.seeds.is_empty() {
            return Some(words::PICK_THE_COMPONENTS_TO_COPY.into());
        }
        if self.has_second() && self.across.is_none() {
            return Some(words::PICK_DIRECTION_2_OR_TURN_IT.into());
        }
        // with a step open too: what it holds is from before the change
        // refused, not what the panel shows
        if self.error.is_some() {
            return Some(words::CHANGE_WHAT_IT_CANNOT_MAKE.into());
        }
        None
    }

    /// The value a field shows, and what it holds.
    pub fn value(&self, field: PatternField) -> f64 {
        match field {
            PatternField::Gap if self.circular => self.angle,
            PatternField::Gap => self.spacing,
            PatternField::Count => f64::from(self.count),
            PatternField::GapAcross => self.spacing_across,
            PatternField::CountAcross => f64::from(self.count_across),
        }
    }

    pub fn kind(&self, field: PatternField) -> Kind {
        match field {
            PatternField::Gap if self.circular => Kind::Angle,
            PatternField::Gap | PatternField::GapAcross => Kind::Length,
            PatternField::Count | PatternField::CountAcross => Kind::Number,
        }
    }

    /// The field typed in kept: whether its value changed. A value it
    /// cannot take stays typed, saying why.
    pub fn commit_entry(&mut self, scope: &dyn cad_core::units::Scope) -> bool {
        let field = self.typing;
        let Some(mut f) = self.entry.take() else {
            return false;
        };
        if f.is_blank() {
            return false;
        }
        let Ok(typed) = f.read(scope) else {
            self.entry = Some(f);
            return false;
        };
        let v = typed.value();
        let refused = match field {
            PatternField::Gap | PatternField::GapAcross if !(v.is_finite() && v > 0.0) => {
                Some(if self.circular {
                    words::THE_ANGLE_MUST_BE_MORE_THAN
                } else {
                    words::THE_SPACING_MUST_BE_MORE_THAN
                })
            }
            PatternField::Gap if self.circular && v > 360.0 => Some(words::THE_ANGLE_IS_360_AT_THE),
            f if f.counts() && !(v.fract() == 0.0 && (2.0..=1000.0).contains(&v)) => {
                Some(words::THE_COUNT_IS_A_WHOLE_NUMBER)
            }
            _ => None,
        };
        if let Some(why) = refused {
            f.error = Some(why.into());
            self.entry = Some(f);
            return false;
        }
        let was = self.value(field);
        match field {
            PatternField::Gap if self.circular => self.angle = v,
            PatternField::Gap => {
                self.spacing = v;
                self.spaced = true;
            }
            PatternField::Count => self.count = v as u32,
            PatternField::GapAcross => {
                self.spacing_across = v;
                self.spaced_across = true;
            }
            PatternField::CountAcross => self.count_across = v as u32,
        }
        // an expression of variables stays one, a number follows nothing
        let path = self.path(field).to_owned();
        let before = self.expressions.get(&path).cloned();
        match typed {
            Typed::Bound { expression, .. } => {
                self.expressions.insert(path.clone(), expression);
            }
            Typed::Value(_) => {
                self.expressions.remove(&path);
            }
        }
        (was - v).abs() > 1e-12 || self.expressions.get(&path) != before.as_ref()
    }
}

/// What a pick did to the tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked {
    /// Taken; the tool waits for another.
    Waiting,
    /// The second one: the mate can be worked out.
    Complete,
    /// Picked again: let go.
    Dropped,
    /// Not taken, and why.
    Refused(cad_words::Text),
}

impl MateTool {
    /// Opens on a mate to edit it.
    pub fn editing(m: &Mate) -> Self {
        Self {
            picks: vec![m.first.clone(), m.second.clone()],
            kinds: vec![m.kind],
            kind: Some(m.kind),
            align: m.align,
            value: m.value.unwrap_or(0.0),
            expression: m.expression.clone(),
            flip: m.flip,
            align_axes: m.align_axes,
            limited: m.limits.is_some(),
            limits: m.limits.clone().unwrap_or_default(),
            mate: Some(m.name.clone()),
            editing: Some(m.label.clone()),
            ..Default::default()
        }
    }

    /// Takes a picked entity: a second on another component; the same one
    /// again lets it go; a third replaces the second.
    pub fn pick(&mut self, r: MateRef) -> Picked {
        if let Some(i) = self.picks.iter().position(|p| p == &r) {
            self.picks.remove(i);
            self.reset_choice();
            return Picked::Dropped;
        }
        if let Some(first) = self.picks.first()
            && first.component == r.component
        {
            return Picked::Refused(words::MATE_TWO_DIFFERENT_COMPONENTS_PICK_ON.into());
        }
        if self.picks.len() >= 2 {
            self.picks.truncate(1);
        }
        self.picks.push(r);
        self.reset_choice();
        if self.picks.len() == 2 {
            Picked::Complete
        } else {
            Picked::Waiting
        }
    }

    /// A pick while editing a mate: it takes the place of
    /// the first entity gone from its part, else fills the place its × left,
    /// else takes the place of the entity on the same component, else the
    /// second's. The same one again lets it go, as in a new mate. The kind and
    /// the value stay while the new entities take them; the mate is built with
    /// them once what they are is known.
    pub fn repick(&mut self, r: MateRef) -> Picked {
        if let Some(i) = self.picks.iter().position(|p| p == &r) {
            self.let_go(i);
            return Picked::Dropped;
        }
        let place = self.lost.first().copied().or_else(|| {
            (self.picks.len() == 2).then(|| {
                self.picks
                    .iter()
                    .position(|p| p.component == r.component)
                    .unwrap_or(1)
            })
        });
        let other = self
            .picks
            .iter()
            .enumerate()
            .find(|(j, _)| Some(*j) != place)
            .map(|(_, p)| &p.component);
        if other == Some(&r.component) {
            return Picked::Refused(words::MATE_TWO_DIFFERENT_COMPONENTS_PICK_ON.into());
        }
        match place {
            Some(i) => self.picks[i] = r,
            None => self.picks.push(r),
        }
        self.lost.retain(|i| Some(*i) != place);
        self.repicked = true;
        self.error = None;
        // worked out again for the new entities (`choose`)
        self.kinds.clear();
        if self.lost.is_empty() && self.picks.len() == 2 {
            Picked::Complete
        } else {
            Picked::Waiting
        }
    }

    /// An edited mate's entity let go (its ×, or picked again): the others and
    /// the kind stay, for a pick to take its place.
    pub fn let_go(&mut self, index: usize) {
        if index >= self.picks.len() {
            return;
        }
        self.picks.remove(index);
        self.lost = self
            .lost
            .iter()
            .filter(|i| **i != index)
            .map(|i| if *i > index { i - 1 } else { *i })
            .collect();
        self.kinds.clear();
        self.error = None;
    }

    fn reset_choice(&mut self) {
        self.kinds.clear();
        self.kind = None;
        self.error = None;
        self.flip = false;
        self.entry = None;
        self.drop_limits();
    }

    fn drop_limits(&mut self) {
        self.limited = false;
        self.limits = Limits::default();
        self.put = false;
        self.typing = MateField::Value;
    }

    /// Limits switched on or off. Off, it is held where it is.
    pub fn set_limited(&mut self, on: bool) {
        self.limited = on;
        self.entry = None;
        self.refused = false;
        self.put = false;
        self.error = None;
        self.typing = MateField::Value;
    }

    /// Whether it has limits, and the kind that takes them.
    pub fn is_limited(&self) -> bool {
        self.limited && self.kind.is_some_and(MateKind::has_value)
    }

    /// Why its limits are none yet, which nothing is built with.
    pub fn limits_wrong(&self) -> Option<cad_words::Text> {
        let kind = self.kind.filter(|_| self.is_limited())?;
        self.limits.check(kind).err().map(|e| e.text())
    }

    /// A value and what it follows, as its field shows them.
    pub fn field(&self, which: MateField) -> (Option<f64>, Option<&str>) {
        match which {
            MateField::Value => (
                Some(self.value),
                // where a part is follows nothing
                self.expression.as_deref().filter(|_| !self.is_limited()),
            ),
            MateField::Least => (self.limits.least, self.limits.least_expression.as_deref()),
            MateField::Most => (self.limits.most, self.limits.most_expression.as_deref()),
        }
    }

    /// The two picks have their entities: what they take, the first
    /// chosen, aligned as they are and keeping the side they are on.
    /// `placed` gives each pick's entity in the assembly. A mate opened
    /// for editing keeps the alignment it was made with: the panel shows
    /// it as it was made, not as the entities point now.
    pub fn choose(&mut self, a: &Entity, b: &Entity) -> Result<(), cad_words::Text> {
        let kinds = asm::suggest(a, b);
        if kinds.is_empty() {
            self.error = Some(words::THESE_CANNOT_BE_MATED.into());
            return Err(words::THESE_CANNOT_BE_MATED.into());
        }
        let keep = self.kind.filter(|k| kinds.contains(k));
        self.kinds = kinds;
        self.placed = Some((*a, *b));
        let kind = keep.unwrap_or(self.kinds[0]);
        self.set_kind(kind, a, b);
        if self.editing.is_none() {
            self.align = asm::alignment_now(a, b);
        }
        Ok(())
    }

    /// An entity of an edited mate replaced by another: its side and its
    /// alignment are the new two's as they are now, as a new mate's, or a
    /// distance to the face beside an edge puts the component across it.
    pub fn stay_put(&mut self, a: &Entity, b: &Entity) {
        if let Some(kind) = self.kind {
            self.align = asm::alignment_now(a, b);
            self.flip = asm::flip_keeps_side(kind, a, b, self.value);
        }
    }

    /// Whether Aligned and Anti-Aligned mean something for the mate as it
    /// is: a vertex or a ball points no way to be aligned, and an edge lies
    /// on a flat face either way up.
    pub fn aligns(&self) -> bool {
        self.kind.is_some_and(|kind| match &self.placed {
            Some((a, b)) => asm::aligns(kind, a, b),
            None => kind.has_alignment(),
        })
    }

    /// Whether Align Axes applies: a Coincident mate of an
    /// origin on an origin, a component's or the assembly's.
    pub fn aligns_axes(&self) -> bool {
        self.kind == Some(MateKind::Coincident)
            && self.picks.len() == 2
            && self
                .picks
                .iter()
                .all(|r| r.datum == Some(cad_core::assembly::Datum::Origin))
    }

    /// Whether Flip means something for the mate as it is: a distance's
    /// other side, a limited angle's, or a tangent's where one of its entities is flat (a
    /// round face on either side of a plane; two round ones touch one
    /// way only).
    pub fn flips(&self) -> bool {
        match self.kind {
            Some(MateKind::Distance) => true,
            Some(MateKind::Angle) => self.limited,
            Some(MateKind::Tangent) => self.placed.is_some_and(|(a, b)| {
                matches!(a, Entity::Plane { .. }) || matches!(b, Entity::Plane { .. })
            }),
            _ => false,
        }
    }

    /// Why OK keeps nothing now, for its greyed button's tooltip and the
    /// refusal OK gives: one entity picked, two whose
    /// mate failed to build, a lost one still to pick again. `None` when
    /// OK does something: keeps the preview, or (nothing picked, or a mate
    /// opened for editing and left as it was) ends the tool.
    pub fn ok_waits(&self) -> Option<cad_words::Text> {
        if !self.lost.is_empty() {
            return Some(words::PICK_ANOTHER_ENTITY_IN_PLACE_OF.into());
        }
        if let Some(why) = self.limits_wrong() {
            return Some(why);
        }
        if self.session || self.busy {
            return None;
        }
        match self.picks.len() {
            0 if self.editing.is_some() => Some(words::PICK_THE_TWO_ENTITIES_IT_MATES.into()),
            0 => None,
            1 => Some(words::PICK_A_SECOND_ENTITY_ON_ANOTHER.into()),
            _ if self.editing.is_some() => None,
            _ => Some(
                self.error
                    .clone()
                    .unwrap_or_else(|| words::WORKING_OUT_WHAT_THESE_TAKE.into()),
            ),
        }
    }

    /// A kind picked in the panel: its value starts from how far apart (or
    /// at what angle) the entities are now.
    pub fn set_kind(&mut self, kind: MateKind, a: &Entity, b: &Entity) {
        if self.kind == Some(kind) {
            return;
        }
        self.kind = Some(kind);
        self.drop_limits();
        self.expression = None;
        self.refused = false;
        self.entry = None;
        self.error = None;
        self.value = match kind {
            MateKind::Distance => distance_now(a, b).unwrap_or(10.0),
            MateKind::Angle => angle_now(a, b).unwrap_or(90.0),
            _ => 0.0,
        };
        self.flip = asm::flip_keeps_side(kind, a, b, self.value);
    }

    /// Whether a number typed now makes it a Distance: both picks made, a mate
    /// with no value of its own chosen, and a Distance between them offered.
    pub fn types_a_distance(&self) -> bool {
        self.ready()
            && self.entry.is_none()
            && !self.kind.is_some_and(MateKind::has_value)
            && self.kinds.contains(&MateKind::Distance)
    }

    /// Both picks made and a kind chosen.
    pub fn ready(&self) -> bool {
        self.picks.len() == 2 && self.kind.is_some()
    }

    /// The mate as the engine is asked for it (its call, `MateAsk::call`).
    pub fn spec(&self) -> Option<MateAsk> {
        let kind = self.kind?;
        let [first, second] = [self.picks.first()?, self.picks.get(1)?];
        if self.limits_wrong().is_some() {
            return None;
        }
        let limited = self.is_limited();
        Some(MateAsk {
            kind,
            first: first.clone(),
            second: second.clone(),
            align: kind.has_alignment().then_some(self.align),
            // with limits, only where it is to go
            value: (kind.has_value() && (!limited || self.put)).then_some(self.value),
            flip: self.flip,
            limits: limited.then(|| self.limits.clone()),
            align_axes: self.align_axes && self.aligns_axes(),
            expression: self
                .field(MateField::Value)
                .1
                .map(str::to_owned)
                .filter(|_| kind.has_value()),
        })
    }

    /// What its value field holds.
    pub fn value_kind(&self) -> Kind {
        match self.kind {
            Some(MateKind::Angle) => Kind::Angle,
            _ => Kind::Length,
        }
    }

    /// Opens the value for typing. One that follows a variable is never
    /// typed over: it is refused, and the
    /// panel says where the variable is changed.
    pub fn type_value(
        &mut self,
        which: MateField,
        vars: &[cad_core::document::Variable],
        units: cad_core::units::Units,
    ) {
        // typed in already: a click places the caret
        if self.entry.is_some() || (which != MateField::Value && !self.is_limited()) {
            return;
        }
        self.typing = which;
        let (value, expression) = self.field(which);
        // a variable that varies by configuration is set in its table
        // alone; any other expression opens to edit
        if expression.is_some_and(|e| crate::value_field::locked(e, vars)) {
            self.refused = true;
            return;
        }
        if self.kind.is_some_and(MateKind::has_value) {
            let mut field = ValueField::open(
                value.unwrap_or(0.0),
                expression,
                self.value_kind(),
                units,
                &cad_core::units::Vars(vars),
            );
            // an end left open opens empty
            if value.is_none() {
                field.edit = Default::default();
            }
            self.entry = Some(field);
        }
    }

    /// The variable the value follows, when typing over it was refused.
    pub fn refused_variable(&self) -> Option<String> {
        self.refused
            .then(|| {
                self.field(self.typing)
                    .1
                    .and_then(crate::value_field::follows)
            })
            .flatten()
    }

    /// Why the value cannot be typed over, when it was just refused, as it
    /// is drawn.
    pub fn refused_note(&self, vars: &[cad_core::document::Variable]) -> Option<String> {
        let e = self.field(self.typing).1.filter(|_| self.refused)?;
        Some(
            crate::value_field::refused_note(e, vars)
                .render()
                .into_owned(),
        )
    }

    /// Unlink: the value keeps what it comes to and follows nothing.
    /// Whether it followed a variable.
    pub fn unlink(&mut self) -> bool {
        self.refused = false;
        match self.typing {
            MateField::Value => &mut self.expression,
            MateField::Least => &mut self.limits.least_expression,
            MateField::Most => &mut self.limits.most_expression,
        }
        .take()
        .is_some()
    }

    /// The typed value, read with the variables: whether it changed.
    pub fn commit_entry(&mut self, scope: &dyn cad_core::units::Scope) -> bool {
        let Some(mut f) = self.entry.take() else {
            return false;
        };
        if self.typing != MateField::Value {
            return self.commit_end(f, scope);
        }
        if f.is_blank() || (self.is_limited() && f.untouched()) {
            return false;
        }
        match f.read(scope) {
            Ok(typed) if self.is_limited() => {
                let v = typed.value();
                // limits that contradict each other are said first
                if self.limits_wrong().is_none() && !self.limits.hold(v) {
                    f.error = Some(self.outside(f.units));
                    self.entry = Some(f);
                    return false;
                }
                let changed = (v - self.value).abs() > 1e-9;
                self.put |= changed;
                self.value = v;
                changed
            }
            Ok(typed) => {
                let v = typed.value();
                if self.kind == Some(MateKind::Distance) && v < 0.0 {
                    f.error = Some(words::A_DISTANCE_CANNOT_BE_NEGATIVE.into());
                    self.entry = Some(f);
                    return false;
                }
                if self.kind == Some(MateKind::Angle) && !(0.0..=180.0).contains(&v) {
                    f.error = Some(words::AN_ANGLE_IS_BETWEEN_0_AND.into());
                    self.entry = Some(f);
                    return false;
                }
                let changed = (v - self.value).abs() > 1e-12
                    || typed.expression() != self.expression.as_deref();
                self.value = v;
                self.expression = match typed {
                    Typed::Bound { expression, .. } => Some(expression),
                    Typed::Value(_) => None,
                };
                changed
            }
            Err(_) => {
                self.entry = Some(f);
                false
            }
        }
    }

    /// An end of the limits as typed: emptied, that end is open. Whether it
    /// changed.
    fn commit_end(&mut self, mut f: ValueField, scope: &dyn cad_core::units::Scope) -> bool {
        let (value, expression) = if f.is_blank() {
            (None, None)
        } else {
            let Ok(typed) = f.read(scope) else {
                self.entry = Some(f);
                return false;
            };
            let v = typed.value();
            if self.kind == Some(MateKind::Angle) && v.abs() > 360.0 {
                f.error = Some(asm::LimitsError::PastATurn.text());
                self.entry = Some(f);
                return false;
            }
            let expression = match typed {
                Typed::Bound { expression, .. } => Some(expression),
                Typed::Value(_) => None,
            };
            (Some(v), expression)
        };
        let l = &mut self.limits;
        let (end, bound) = match self.typing {
            MateField::Least => (&mut l.least, &mut l.least_expression),
            _ => (&mut l.most, &mut l.most_expression),
        };
        let changed = (&*end, &*bound) != (&value, &expression);
        (*end, *bound) = (value, expression);
        // it goes to the nearest end where the new ones leave it out
        self.put &= self.limits.hold(self.value);
        changed
    }

    /// Why a value past the limits is not taken.
    fn outside(&self, units: cad_core::units::Units) -> cad_words::Text {
        let shown = |v: f64| units.show(v, self.value_kind().into());
        let what = match self.kind {
            Some(MateKind::Angle) => "angle",
            _ => "distance",
        };
        match (self.limits.least, self.limits.most) {
            (Some(l), Some(m)) => words::the_value_must_be_between(shown(l), shown(m), what),
            (Some(l), None) => words::the_value_must_be_at_least(shown(l), what),
            (_, m) => words::the_value_must_be_at_most(shown(m.unwrap_or_default()), what),
        }
    }

    /// What the status bar and the panel say to do next; `key` is a
    /// command's key where keys go now (`AppState::key_label`), so a
    /// remapped one shows and an unbound one's clause is left out.
    pub fn hint(&self, key: &dyn Fn(&str) -> Option<String>) -> String {
        if !self.lost.is_empty() {
            return words::EDIT_MATE_AN_ENTITY_IT_TOOK.text().into();
        }
        match (self.picks.len(), self.kind) {
            // Lock takes components picked whole, in the tree
            (0, _) => words::MATE_PICK_A_FACE_EDGE_VERTEX.text().into(),
            (1, _) => words::MATE_PICK_A_FACE_EDGE_VERTEX_2.text().into(),
            (_, None) => words::MATE_WORKING_OUT_WHAT_THESE_TAKE.text().into(),
            // how OK keeps it is the tray's [OK ↵ RMB], said once
            (_, Some(k)) => {
                let mut out = vec![k.shown().to_string()];
                if self.editing.is_some() {
                    out.push(words::PICK_ANOTHER_ENTITY_TO_REPLACE_ONE.text().into());
                }
                if self.aligns() {
                    out.extend(
                        key("mate.align").map(|a| words::a_flips_the_alignment(&a).to_string()),
                    );
                }
                out.extend(key("mate.cancel").map(|c| words::c_cancels(&c).to_string()));
                out.join(cad_words::app::CLAUSE_SEPARATOR.text())
            }
        }
    }
}

/// What the previewed mate does to the assembly, for the Mate panel
/// before OK: over-defining it (an error: OK keeps
/// a mate the others fight), adding nothing, or not solving; `None` when
/// it is fine. The text, and whether it is an error.
pub fn preview_status(a: &Assembly, t: &MateTool) -> Option<(String, bool)> {
    if !t.session {
        return None;
    }
    let m = a.mate(t.mate.as_ref()?)?;
    match &m.status {
        MateStatus::Ok => None,
        MateStatus::Redundant => Some((
            words::REDUNDANT_THE_OTHER_MATES_ALREADY_HOLD
                .text()
                .to_owned(),
            false,
        )),
        MateStatus::Conflicting => {
            let others: Vec<&str> = match &a.definition {
                asm::Definition::Over { mates } => mates
                    .iter()
                    .filter(|n| *n != &m.name)
                    .filter_map(|n| a.mate(n))
                    .map(|o| o.label.as_str())
                    .collect(),
                _ => vec![],
            };
            let fixed = |r: &MateRef| a.component(&r.component).is_none_or(|c| c.fixed);
            Some((
                if others.is_empty() && fixed(&m.first) && fixed(&m.second) {
                    words::BOTH_COMPONENTS_ARE_FIXED.text().to_owned()
                } else if others.is_empty() {
                    words::OVER_DEFINES_THE_ASSEMBLY_THE_OTHER.text().to_owned()
                } else {
                    words::over_defines_the_assembly_it_fights(
                        &others.join(cad_words::app::LIST_SEPARATOR.text()),
                    )
                    .to_string()
                },
                true,
            ))
        }
        MateStatus::Broken { message } => Some((
            words::cannot_be_solved_message(message.clone()).to_string(),
            true,
        )),
    }
}

/// How far apart two entities are now (planes along the second's normal,
/// points, a point and a plane, parallel lines): a Distance mate's first
/// value.
pub fn distance_now(a: &Entity, b: &Entity) -> Option<f64> {
    let (pa, pb) = (a.origin()?, b.origin()?);
    let d = match (a, b) {
        (_, Entity::Plane { normal, .. }) => (pa - pb).dot(*normal).abs(),
        (Entity::Plane { normal, .. }, _) => (pb - pa).dot(*normal).abs(),
        (Entity::Line { direction, .. }, _) | (_, Entity::Line { direction, .. }) => {
            let v = pb - pa;
            (v - direction * v.dot(*direction)).length()
        }
        _ => pa.distance(pb),
    };
    let d = d - a.radius() - b.radius();
    Some((d.max(0.0) * 1000.0).round() / 1000.0)
}

/// The angle between two entities' directions now, degrees.
pub fn angle_now(a: &Entity, b: &Entity) -> Option<f64> {
    let (x, y) = (a.direction()?.normalize(), b.direction()?.normalize());
    let deg = x.dot(y).clamp(-1.0, 1.0).acos().to_degrees();
    Some((deg * 100.0).round() / 100.0)
}

/// What a limited mate may be, as its row says: "0° to 90°", "From 10 mm".
pub fn limits_text(m: &Mate, units: cad_core::units::Units) -> Option<cad_words::Text> {
    let l = m.limits.as_ref()?;
    let q = match m.kind {
        MateKind::Angle => cad_core::units::Quantity::Angle,
        _ => cad_core::units::Quantity::Length,
    };
    let shown = |v: Option<f64>| Some(units.show(v?, q).to_string());
    ends_text(shown(l.least), shown(l.most))
}

/// Limits from their two ends as they are shown.
pub fn ends_text(least: Option<String>, most: Option<String>) -> Option<cad_words::Text> {
    Some(match (least, most) {
        (Some(l), Some(m)) => words::least_to_most(&l, &m),
        (Some(l), None) => words::from_least(&l),
        (None, Some(m)) => words::up_to_most(&m),
        (None, None) => return None,
    })
}

/// The icon of a mate kind (the sketch relations' pictures where they are
/// the same idea).
pub fn mate_icon(kind: MateKind) -> &'static str {
    match kind {
        // the relations' pictures under names of their own, so a mate
        // takes no sketch colour (`icon_look::ALIASES`)
        MateKind::Coincident => "mate-coincident",
        MateKind::Parallel => "mate-parallel",
        MateKind::Perpendicular => "mate-perpendicular",
        MateKind::Tangent => "mate-tangent",
        MateKind::Concentric => "mate-concentric",
        MateKind::Lock => "mate-lock",
        MateKind::Distance => "mate-distance",
        MateKind::Angle => "mate-angle",
    }
}

/// What the assembly has lost: the parts not found, at any
/// depth, and the mates broken, by name where one, else how many. The solve
/// cannot say it, as it holds what is left: an assembly whose only other
/// component is missing would read Fully Defined.
pub fn lost_text(a: &Assembly) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut note = |label: &str| {
        if !parts.iter().any(|p| p == label) {
            parts.push(label.to_owned());
        }
    };
    for c in &a.components {
        if c.part.missing {
            note(&c.part.label);
        }
        asm::visit_inner(c.sub.as_deref().unwrap_or_default(), &mut |i| {
            if i.part.missing {
                note(&i.part.label);
            }
        });
    }
    let broken: Vec<&str> = a
        .mates
        .iter()
        .filter(|m| !m.suppressed && matches!(m.status, MateStatus::Broken { .. }))
        .map(|m| m.label.as_str())
        .collect();
    let mut out = Vec::new();
    match parts.as_slice() {
        [] => {}
        [one] => out.push(words::one_missing(&one).to_string()),
        many => out.push(words::count_parts_missing(&many.len()).to_string()),
    }
    match broken.as_slice() {
        [] => {}
        [one] => out.push(words::one_broken(&one).to_string()),
        many => out.push(words::count_mates_broken(&many.len()).to_string()),
    }
    // an algorithmic part's set the script fails for
    let failing: Vec<String> = a
        .components
        .iter()
        .filter_map(|c| {
            let f = a.parts.get(&c.part.key())?.algo.as_ref()?.failed.as_ref()?;
            Some(match f.line {
                Some(l) => words::display_name_fails_at_line_l(&c.display_name(), &l).to_string(),
                None => words::display_name_fails(&c.display_name()).to_string(),
            })
        })
        .collect();
    match failing.as_slice() {
        [] => {}
        [one] => out.push(one.clone()),
        many => out.push(words::count_components_fail(&many.len()).to_string()),
    }
    (!out.is_empty()).then(|| out.join(cad_words::app::LIST_SEPARATOR.text()))
}

/// The assembly's definition as the status bar says it, and whether it is
/// an error.
pub fn definition_text(a: &Assembly) -> (String, bool) {
    use asm::Definition;
    let (text, bad) = solve_text(a);
    match (lost_text(a), &a.definition) {
        (None, _) => (text, bad),
        // whatever is left holding, the assembly is not as it was made
        (Some(lost), Definition::Fully) => (lost, true),
        (Some(lost), _) => (cad_words::app::clauses(&text, &lost).to_string(), true),
    }
}

fn solve_text(a: &Assembly) -> (String, bool) {
    use asm::Definition;
    match &a.definition {
        Definition::Under { dof } => (words::under_defined_dof_free(&dof).to_string(), false),
        Definition::Over { mates } => (
            words::over_defined_join(
                &(mates
                    .iter()
                    .filter_map(|m| a.mate(m).map(|m| m.label.clone()))
                    .collect::<Vec<_>>()
                    .join(cad_words::app::LIST_SEPARATOR.text())),
            )
            .to_string(),
            true,
        ),
        Definition::Failed { message } => (words::not_solved_message(&message).to_string(), true),
        d => (d.display_name(), false),
    }
}

/// A button of the right pane in an assembly: the command it runs.
#[derive(Clone, Debug, PartialEq)]
pub struct PropsAction {
    pub command: &'static str,
    pub args: serde_json::Value,
    pub label: String,
    pub icon: &'static str,
}

impl PropsAction {
    fn new(command: &'static str, icon: &'static str, label: &str) -> Self {
        Self {
            command,
            args: serde_json::Value::Null,
            label: label.to_owned(),
            icon,
        }
    }

    fn with(mut self, args: serde_json::Value) -> Self {
        self.args = args;
        self
    }
}

/// What the right pane says in an assembly: the
/// assembly's summary (components, mates, how defined), a component's
/// name, part, whether it is fixed or floating and its mates, a mate's
/// type, entities, value and state; or, while the Mate tool runs, that it
/// does. Never a part's words (no sketch, no plane). Drawn by
/// `properties::render`.
#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub icon: &'static str,
    pub title: String,
    pub sub: String,
    pub foot: String,
    /// Headed sections of label and value rows.
    pub sections: Vec<(String, Vec<(String, String)>)>,
    /// The mates the last section's rows are, in order: a click on one
    /// selects it, the pointer on it lights it.
    pub mates: Vec<ObjectName>,
    /// Buttons under the header, the first the primary one.
    pub actions: Vec<PropsAction>,
}

/// How a component stands: fixed, or floating and how free.
fn component_state(c: &asm::Component) -> String {
    if c.part.missing {
        words::MISSING.text().into()
    } else if c.suppressed || c.left_out {
        words::SUPPRESSED.text().into()
    } else if c.fixed {
        words::FIXED.text().into()
    } else if c.over {
        words::FLOATING_OVER_DEFINED.text().into()
    } else if c.dof > 0 {
        words::floating_dof_free(&c.dof).to_string()
    } else {
        words::FLOATING_HELD_BY_ITS_MATES.text().into()
    }
}

/// [`Props`] of the assembly `a` (its document's name `label`) for the
/// selection `items`, the datums picked (`datums`) and the
/// Mate tool, if it runs.
pub fn props(
    a: &Assembly,
    label: &str,
    items: &[cad_core::selection::SelectionItem],
    datums: &[MateRef],
    tool: Option<&MateTool>,
    units: cad_core::units::Units,
) -> Props {
    // a side on the assembly's own planes is the assembly's
    let name_of = |n: &ObjectName| a.owner_name(n);
    if let Some(t) = tool {
        return Props {
            icon: t.kind.map(mate_icon).unwrap_or("mate"),
            title: t
                .editing
                .clone()
                .unwrap_or_else(|| words::MATE.text().into()),
            sub: match (t.kind, t.session) {
                (Some(k), true) => words::display_name_preview(&k.shown()).to_string(),
                (Some(k), false) => k.shown().into(),
                (None, _) => words::PICKING_ENTITIES.text().into(),
            },
            // the tray's words (decision 2), their keys
            // the keymap's: the pane says them (`command_bar::finish_words`)
            foot: String::new(),
            sections: vec![],
            mates: vec![],
            actions: vec![],
        };
    }
    // a plane, axis or origin picked: what it is and whose
    if items.is_empty()
        && let Some(r) = datums.first()
        && let Some(d) = r.datum
    {
        let whose = a.owner_name(&r.component);
        let what = if d.plane().is_some() {
            words::PLANE.text()
        } else if d.is_axis() {
            words::AXIS.text()
        } else {
            words::POINT.text()
        };
        let mut rows = vec![(words::OF.text().to_owned(), whose.clone())];
        if datums.len() > 1 {
            rows.push((
                words::PICKED.text().to_owned(),
                cad_words::app::n_references(datums.len()).to_string(),
            ));
        }
        return Props {
            icon: if d.plane().is_some() {
                "plane"
            } else if d.is_axis() {
                "axis"
            } else {
                "origin"
            },
            title: d.shown_name(),
            sub: cad_words::app::clauses(&what, &whose).to_string(),
            foot: words::MATE_TAKES_IT_AS_IT_TAKES.text().into(),
            sections: vec![(words::REFERENCE.text().into(), rows)],
            mates: vec![],
            actions: vec![PropsAction::new(
                "assembly.mate",
                "mate",
                words::MATE.text(),
            )],
        };
    }
    let mut comps: Vec<&asm::Component> = Vec::new();
    for i in items {
        if let Some(c) = a.component(&i.object)
            && !comps.iter().any(|o| o.name == c.name)
        {
            comps.push(c);
        }
    }
    let mate = match items {
        [one] => a.mate(&one.object),
        _ => None,
    };
    if let Some(m) = mate {
        let mut rows = vec![
            (words::TYPE.text().to_owned(), m.kind.shown().to_owned()),
            (
                words::BETWEEN.text().to_owned(),
                words::component_and_component2(
                    &name_of(&m.first.component),
                    &name_of(&m.second.component),
                )
                .to_string(),
            ),
        ];
        if let Some(v) = m.value {
            let (what, q) = match m.kind {
                MateKind::Angle => (words::ANGLE.text(), cad_core::units::Quantity::Angle),
                _ => (words::DISTANCE.text(), cad_core::units::Quantity::Length),
            };
            let shown = units.show(v, q);
            rows.push((
                what.to_owned(),
                match &m.expression {
                    Some(e) => {
                        let e = cad_words::Shown::new(e.trim_start_matches('='));
                        cad_words::app::with_aside(e, shown).to_string()
                    }
                    None => shown.to_string(),
                },
            ));
        }
        if m.kind.has_alignment() {
            rows.push((
                words::ALIGNMENT.text().to_owned(),
                m.align.shown().to_owned(),
            ));
        }
        rows.push((
            words::STATE.text().to_owned(),
            if m.suppressed {
                words::SUPPRESSED.text().to_owned()
            } else {
                match &m.status {
                    MateStatus::Ok => words::HOLDS.text().to_owned(),
                    MateStatus::Redundant => words::REDUNDANT.text().to_owned(),
                    MateStatus::Conflicting => words::OVER_DEFINES.text().to_owned(),
                    MateStatus::Broken { message } => {
                        words::broken_message(message.clone()).to_string()
                    }
                }
            },
        ));
        return Props {
            icon: mate_icon(m.kind),
            title: m.label.clone(),
            sub: if m.suppressed {
                words::mate_display_name_suppressed(&m.kind.shown()).to_string()
            } else {
                words::mate_display_name(&m.kind.shown()).to_string()
            },
            foot: words::DOUBLE_CLICK_IN_THE_TREE_ALSO.text().into(),
            sections: vec![(words::MATE.text().into(), rows)],
            mates: vec![],
            actions: vec![
                if matches!(m.status, MateStatus::Broken { .. }) {
                    PropsAction::new("assembly.edit_mate", "d-reattach", words::RE_ATTACH.text())
                } else {
                    PropsAction::new("assembly.edit_mate", "edit", words::EDIT_MATE.text())
                }
                .with(serde_json::json!({ "mate": m.name.to_string() })),
                PropsAction::new(
                    "assembly.suppress_mate",
                    "eye",
                    if m.suppressed {
                        words::UNSUPPRESS.text()
                    } else {
                        words::SUPPRESS.text()
                    },
                ),
            ],
        };
    }
    match comps.as_slice() {
        [] => {}
        [c] => {
            let mut rows = Vec::new();
            // a face, edge or vertex of it picked: said, the component
            // shown
            let picked: Vec<&cad_core::ids::ElementName> = items
                .iter()
                .filter(|i| i.object == c.name)
                .filter_map(|i| i.element.as_ref())
                .collect();
            if !picked.is_empty() {
                rows.push((
                    words::PICKED.text().to_owned(),
                    crate::app_state::pick_noun(&picked),
                ));
            }
            rows.push((words::PART.text().to_owned(), c.part.label.clone()));
            let file = c
                .part
                .path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|f| f.to_string_lossy().into_owned());
            // a version's file in the cache and a virtual part's have names no
            // user gave them: the part's stands for the one, and the other's is
            // the assembly's file
            let version = |f: &str| crate::pdm_link::layout::is_file_name(f);
            let said = match (file, c.part.missing) {
                (Some(f), true) if version(&f) => {
                    Some(words::f_not_found(&c.part.label).to_string())
                }
                (Some(f), true) => Some(words::f_not_found(&f).to_string()),
                (Some(_), false) if c.part.inside => Some(words::THIS_ASSEMBLYS.text().to_owned()),
                (Some(f), false) => (!version(&f)).then_some(f),
                (None, _) => Some(words::NONE.text().to_owned()),
            };
            rows.extend(said.map(|f| (words::FILE.text().to_owned(), f)));
            rows.push((words::STATE.text().to_owned(), component_state(c)));
            if !c.visible {
                rows.push((
                    words::SHOWN.text().to_owned(),
                    words::HIDDEN.text().to_owned(),
                ));
            }
            let mut mates: Vec<(String, String)> = a
                .mates
                .iter()
                .filter(|m| m.first.component == c.name || m.second.component == c.name)
                .map(|m| {
                    let other = if m.first.component == c.name {
                        &m.second.component
                    } else {
                        &m.first.component
                    };
                    let with = words::with_other(&name_of(other)).to_string();
                    (
                        m.label.clone(),
                        if m.suppressed {
                            words::with_suppressed(&with).to_string()
                        } else {
                            with
                        },
                    )
                })
                .collect();
            let its = a
                .mates
                .iter()
                .filter(|m| m.first.component == c.name || m.second.component == c.name)
                .map(|m| m.name.clone())
                .collect();
            if mates.is_empty() {
                mates.push((words::NONE_YET.text().to_owned(), String::new()));
            }
            let name = c.name.to_string();
            let mut actions = vec![if c.part.missing {
                PropsAction::new("assembly.locate_part", "folder", words::LOCATE.text())
                    .with(serde_json::json!({ "component": name }))
            } else {
                let opens = match c.sub {
                    Some(_) => words::OPEN_ASSEMBLY,
                    None => words::OPEN_PART,
                };
                PropsAction::new("assembly.open_part", "edit", opens.text())
                    .with(serde_json::json!({ "component": name }))
            }];
            actions.push(if c.fixed {
                PropsAction::new("assembly.float", "float", words::FLOAT.text())
            } else {
                PropsAction::new("assembly.fix", "fix", words::FIX.text())
            });
            return Props {
                icon: if c.sub.is_some() { "assembly" } else { "part" },
                title: c.display_name(),
                sub: words::component_else_hidden(
                    &(if c.fixed {
                        words::FIXED.text()
                    } else {
                        words::FLOATING.text()
                    }),
                    &(if c.visible {
                        ""
                    } else {
                        words::HIDDEN_2.text()
                    }),
                )
                .to_string(),
                foot: if c.part.missing {
                    words::LOCATE_FINDS_ITS_PARTS_FILE.text().into()
                } else if c.sub.is_some() {
                    words::DOUBLE_CLICK_TO_OPEN_THE_ASSEMBLY.text().into()
                } else {
                    words::DOUBLE_CLICK_ITS_ROW_TO_OPEN.text().into()
                },
                sections: vec![
                    (words::COMPONENT.text().into(), rows),
                    (words::MATES.text().into(), mates),
                ],
                mates: its,
                actions,
            };
        }
        many => {
            let rows = many
                .iter()
                .map(|c| (c.display_name(), component_state(c)))
                .collect();
            let mut actions = Vec::new();
            if many.iter().any(|c| !c.fixed) {
                actions.push(PropsAction::new("assembly.fix", "fix", words::FIX.text()));
            }
            if many.iter().any(|c| c.fixed) {
                actions.push(PropsAction::new(
                    "assembly.float",
                    "float",
                    words::FLOAT.text(),
                ));
            }
            actions.push(PropsAction::new(
                "assembly.isolate",
                "eye",
                words::ISOLATE.text(),
            ));
            return Props {
                icon: "part",
                title: cad_words::app::n_components(many.len()).to_string(),
                sub: words::SELECTED.text().into(),
                foot: words::SHIFT_CLICK_ADDS_ESC_CLEARS.text().into(),
                sections: vec![(words::COMPONENTS.text().into(), rows)],
                mates: vec![],
                actions,
            };
        }
    }
    // the assembly itself
    let n = a.components.len();
    if n == 0 {
        return Props {
            icon: "start-assembly",
            title: label.to_owned(),
            sub: words::ASSEMBLY_EMPTY.text().into(),
            foot: words::PARTS_SAVED_TO_A_FILE_GO.text().into(),
            sections: vec![],
            mates: vec![],
            actions: vec![PropsAction::new(
                "assembly.insert",
                "plus",
                words::INSERT_COMPONENTS.text(),
            )],
        };
    }
    let fixed = a.components.iter().filter(|c| c.fixed).count();
    let missing = a.components.iter().filter(|c| c.part.missing).count();
    let suppressed = a.mates.iter().filter(|m| m.suppressed).count();
    let components_out = (a.components.iter())
        .filter(|c| c.suppressed || c.left_out)
        .count();
    let mut rows = vec![
        (words::DEFINITION.text().to_owned(), definition_text(a).0),
        (
            words::COMPONENTS.text().to_owned(),
            if components_out > 0 {
                words::n_fixed_and_suppressed(&fixed, &n, &components_out).to_string()
            } else {
                words::n_fixed_fixed(&fixed, &n).to_string()
            },
        ),
        (
            words::MATES.text().to_owned(),
            if suppressed > 0 {
                words::count_suppressed_suppressed(&a.mates.len(), &suppressed).to_string()
            } else {
                a.mates.len().to_string()
            },
        ),
    ];
    if missing > 0 {
        rows.push((
            words::MISSING.text().to_owned(),
            cad_words::app::n_components(missing).to_string(),
        ));
    }
    let mut actions = vec![PropsAction::new(
        "assembly.insert",
        "plus",
        words::INSERT_COMPONENTS.text(),
    )];
    if n > 1 {
        actions.push(PropsAction::new(
            "assembly.mate",
            "mate",
            words::MATE.text(),
        ));
    }
    Props {
        icon: "start-assembly",
        title: label.to_owned(),
        sub: words::assembly_components_mates(n, a.mates.len()).to_string(),
        foot: words::SELECT_A_COMPONENT_OR_A_MATE.text().into(),
        sections: vec![(words::STATUS.text().into(), rows)],
        mates: vec![],
        actions,
    }
}

/// The mate's label as the tree shows it, with what it mates
/// (`Coincident1 (Plate<1>,Pin<1>)`).
/// `name` gives a component's shown name (`Plate<1>`), from a map built
/// once for the whole tree.
/// What one side of a mate is, as its row says it (a mate
/// origin to origin and one Top Plane to Top Plane read the same; nobody
/// knows a face's number): a plane, an axis or the origin by its name; else
/// what the element is in its component's own frame, as the engine said
/// (`entity`, `assembly.entities`): a flat face and the way it faces, a
/// round face or edge and its diameter, a straight edge and its direction,
/// a vertex; else its kind.
pub fn side_text(
    r: &MateRef,
    entity: Option<&Option<Entity>>,
    units: cad_core::units::Units,
) -> String {
    use cad_core::units::Quantity;
    if let Some(d) = r.datum {
        return d.shown_name();
    }
    if r.element.as_str().is_empty() {
        return words::WHOLE.text().to_owned();
    }
    // +X, -Z: a direction along an axis of its frame, else nothing
    let axis = |v: DVec3| -> Option<String> {
        let v = v.normalize_or_zero();
        [("X", v.x), ("Y", v.y), ("Z", v.z)]
            .into_iter()
            .find(|(_, c)| c.abs() > 1.0 - 1e-6)
            .map(|(n, c)| format!("{}{n}", if c > 0.0 { "+" } else { "−" }))
    };
    let dia = |radius: f64| units.show(2.0 * radius, Quantity::Length);
    match entity.and_then(Option::as_ref) {
        Some(Entity::Plane { normal, .. }) => match axis(*normal) {
            Some(a) => words::flat_face_a(&a).to_string(),
            None => words::FLAT_FACE.text().to_owned(),
        },
        Some(Entity::Cylinder { radius, .. }) => words::round_face_radius(dia(*radius)).to_string(),
        Some(Entity::Turned { .. }) => words::TAPERED_FACE.text().to_owned(),
        Some(Entity::Circle { radius, .. }) => words::round_edge_radius(dia(*radius)).to_string(),
        Some(Entity::Line { direction, .. }) => match axis(*direction) {
            Some(a) => {
                words::edge_along_trim_start_matches(&a.trim_start_matches(['+', '−'])).to_string()
            }
            None => words::STRAIGHT_EDGE.text().to_owned(),
        },
        Some(Entity::Point { .. }) => words::VERTEX.text().to_owned(),
        Some(Entity::Sphere { radius, .. }) => words::ball_radius(dia(*radius)).to_string(),
        Some(Entity::Whole) => words::WHOLE.text().to_owned(),
        None => crate::app_state::pick_noun(&[&r.element]),
    }
}

/// A mate's two sides as its row says them after its name, and the whole
/// of it with the components for its tooltip.
pub fn mate_detail(
    m: &Mate,
    entities: &BTreeMap<MateRef, Option<Entity>>,
    units: cad_core::units::Units,
    name: impl Fn(&ObjectName) -> Option<String>,
) -> (String, String) {
    let side = |r: &MateRef| side_text(r, entities.get(r), units);
    let (a, b) = (side(&m.first), side(&m.second));
    let comp = |r: &MateRef| name(&r.component).unwrap_or_else(|| r.component.to_string());
    (
        limits_text(m, units).map_or_else(|| format!("{a} ↔ {b}"), |l| l.to_string()),
        words::label_a_of_first_b_of(&a, &b, &comp(&m.first), &m.label, &comp(&m.second))
            .to_string(),
    )
}

pub fn mate_row_label(m: &Mate, name: impl Fn(&ObjectName) -> Option<String>) -> String {
    let name = |r: &MateRef| name(&r.component).unwrap_or_else(|| r.component.to_string());
    format!("{} ({},{})", m.label, name(&m.first), name(&m.second))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::assembly::{Component, PartLink};

    fn plane(o: [f64; 3], n: [f64; 3]) -> Entity {
        Entity::Plane {
            origin: DVec3::from_array(o),
            normal: DVec3::from_array(n),
        }
    }

    #[test]
    fn picks_go_on_two_components() {
        let mut t = MateTool::default();
        assert_eq!(t.pick(MateRef::new("Plate", "Face6")), Picked::Waiting);
        assert!(matches!(
            t.pick(MateRef::new("Plate", "Face1")),
            Picked::Refused(_)
        ));
        assert_eq!(t.pick(MateRef::new("Pin", "Face2")), Picked::Complete);
        // picked again: let go
        assert_eq!(t.pick(MateRef::new("Pin", "Face2")), Picked::Dropped);
        assert_eq!(t.picks.len(), 1);
        assert_eq!(t.pick(MateRef::new("Block", "Face5")), Picked::Complete);
        // a third replaces the second
        assert_eq!(t.pick(MateRef::new("Pin", "Face1")), Picked::Complete);
        assert_eq!(t.picks[1], MateRef::new("Pin", "Face1"));
        assert!(t.hint(&|_| None).contains("finding which mates apply"));
    }

    #[test]
    fn faces_apart_suggest_coincident_then_distance_starts_at_the_gap() {
        let mut t = MateTool::default();
        t.pick(MateRef::new("Plate", "Face6"));
        t.pick(MateRef::new("Block", "Face5"));
        let top = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        let under = plane([5.0, 5.0, 35.0], [0.0, 0.0, -1.0]);
        t.choose(&top, &under).unwrap();
        assert_eq!(t.kind, Some(MateKind::Coincident));
        assert_eq!(t.align, MateAlign::AntiAligned);
        let spec = t.spec().unwrap();
        assert_eq!(spec.align, Some(MateAlign::AntiAligned));
        assert_eq!(spec.value, None);
        t.set_kind(MateKind::Distance, &top, &under);
        assert_eq!(t.value, 25.0);
        // the block is on the far side of the top's normal: no flip
        assert!(!t.flip);
        assert_eq!(t.spec().unwrap().value, Some(25.0));
        assert_eq!(t.value_kind(), Kind::Length);
    }

    /// A mate opened for editing shows the alignment it was
    /// made with, whatever the entities point now; a new one takes theirs.
    #[test]
    fn an_edited_mate_keeps_the_alignment_it_was_made_with() {
        let m = Mate {
            name: "Joint".into(),
            label: "Coincident1".into(),
            kind: MateKind::Coincident,
            first: MateRef::new("Plate", "Face6"),
            second: MateRef::new("Block", "Face5"),
            align: MateAlign::AntiAligned,
            value: None,
            flip: false,
            limits: None,
            align_axes: false,
            expression: None,
            suppressed: false,
            left_out: false,
            status: MateStatus::Conflicting,
        };
        let mut t = MateTool::editing(&m);
        // both up: aligned as they point now (the solve did not reach it)
        let up = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        let also_up = plane([5.0, 5.0, 35.0], [0.0, 0.0, 1.0]);
        t.choose(&up, &also_up).unwrap();
        assert_eq!(t.kind, Some(MateKind::Coincident));
        assert_eq!(t.align, MateAlign::AntiAligned, "as it was made");
        assert_eq!(t.spec().unwrap().align, Some(MateAlign::AntiAligned));
        let mut new = MateTool::default();
        new.pick(MateRef::new("Plate", "Face6"));
        new.pick(MateRef::new("Block", "Face5"));
        new.choose(&up, &also_up).unwrap();
        assert_eq!(new.align, MateAlign::Aligned, "a new one as they point");
    }

    /// OK says why it keeps nothing, a failed build's
    /// reason among them; with a preview, nothing picked, or an edited
    /// mate left as it was, OK acts.
    #[test]
    fn ok_says_why_it_waits() {
        let mut t = MateTool::default();
        assert_eq!(t.ok_waits(), None, "nothing picked: OK ends the tool");
        t.pick(MateRef::new("Plate", "Face6"));
        assert!(t.ok_waits().unwrap().contains("second entity"));
        t.pick(MateRef::new("Block", "Face5"));
        t.kind = Some(MateKind::Coincident);
        t.error = Some(cad_words::Text::verbatim("Coincident cannot mate these"));
        assert_eq!(
            t.ok_waits().map(|w| w.english()).as_deref(),
            Some("Coincident cannot mate these"),
            "the failed build's reason"
        );
        t.session = true;
        assert_eq!(t.ok_waits(), None, "a preview to keep");
        t.session = false;
        t.editing = Some("Coincident1".into());
        assert_eq!(t.ok_waits(), None, "an edited mate as it was: OK closes");
        t.lost = vec![1];
        assert!(t.ok_waits().unwrap().contains("the missing one"));
    }

    /// Flip is a distance's and a tangent's on a flat face;
    /// two round faces touch one way only.
    #[test]
    fn a_tangent_on_a_flat_face_flips() {
        let round = Entity::Cylinder {
            origin: DVec3::ZERO,
            axis: DVec3::X,
            radius: 5.0,
        };
        let flat = plane([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        let mut t = MateTool {
            kind: Some(MateKind::Tangent),
            placed: Some((round, flat)),
            ..Default::default()
        };
        assert!(t.flips());
        t.placed = Some((round, round));
        assert!(!t.flips());
        t.kind = Some(MateKind::Distance);
        assert!(t.flips());
        t.kind = Some(MateKind::Coincident);
        assert!(!t.flips());
    }

    fn edited() -> MateTool {
        MateTool {
            picks: vec![
                MateRef::new("Plate", "Face6"),
                MateRef::new("Block", "Face9"),
            ],
            kinds: vec![MateKind::Coincident],
            kind: Some(MateKind::Coincident),
            editing: Some("Coincident1".into()),
            mate: Some("Joint".into()),
            ..Default::default()
        }
    }

    /// Editing a mate whose entity is gone, a pick takes
    /// its place (on any component but the other side's) and the mate is
    /// worked out again.
    #[test]
    fn a_lost_entity_is_picked_again() {
        let mut t = MateTool {
            lost: vec![1],
            ..edited()
        };
        assert!(t.hint(&|_| None).contains("no longer"));
        assert!(matches!(
            t.repick(MateRef::new("Plate", "Face1")),
            Picked::Refused(_)
        ));
        assert_eq!(t.repick(MateRef::new("Block", "Face5")), Picked::Complete);
        assert_eq!(t.picks[1], MateRef::new("Block", "Face5"));
        assert!(t.lost.is_empty() && t.repicked && t.kinds.is_empty());
        assert_eq!(t.kind, Some(MateKind::Coincident), "kept until worked out");
    }

    /// An edited mate's entities change: a pick takes the
    /// place of the one on its component, else the second's, and the kind stays
    /// until what they are is known.
    #[test]
    fn an_edited_mates_entity_changes_by_a_pick() {
        let mut t = edited();
        assert_eq!(t.repick(MateRef::new("Plate", "Face1")), Picked::Complete);
        assert_eq!(t.picks[0], MateRef::new("Plate", "Face1"), "its side's");
        assert_eq!(t.picks[1], MateRef::new("Block", "Face9"));
        assert!(t.repicked && t.kinds.is_empty());
        assert_eq!(t.kind, Some(MateKind::Coincident));

        let mut t = edited();
        assert_eq!(t.repick(MateRef::new("Pin", "Face2")), Picked::Complete);
        assert_eq!(t.picks[0], MateRef::new("Plate", "Face6"));
        assert_eq!(t.picks[1], MateRef::new("Pin", "Face2"), "the second's");
    }

    /// Its × lets one go, the kind kept and OK waiting; the
    /// next pick fills its place, on another component only. Let go twice, OK
    /// still waits: OK with nothing picked only ends a new mate.
    #[test]
    fn an_edited_mates_entity_is_let_go_and_taken_again() {
        let mut t = edited();
        t.let_go(0);
        assert_eq!(t.picks, vec![MateRef::new("Block", "Face9")]);
        assert_eq!(t.kind, Some(MateKind::Coincident));
        assert!(t.ok_waits().is_some());
        assert!(matches!(
            t.repick(MateRef::new("Block", "Face4")),
            Picked::Refused(_)
        ));
        assert_eq!(t.repick(MateRef::new("Pin", "Face2")), Picked::Complete);
        assert_eq!(t.picks.len(), 2);

        let mut t = edited();
        assert_eq!(t.repick(MateRef::new("Plate", "Face6")), Picked::Dropped);
        assert_eq!(t.picks.len(), 1, "picked again: let go");
        t.let_go(0);
        assert!(t.ok_waits().is_some(), "not done: nothing to mate");
    }

    /// Letting one go moves a lost one's number with it, and a
    /// lost one let go is lost no more.
    #[test]
    fn letting_an_entity_go_keeps_track_of_the_lost_one() {
        let mut t = MateTool {
            lost: vec![1],
            ..edited()
        };
        t.let_go(0);
        assert_eq!(t.lost, vec![0]);
        t.let_go(0);
        assert!(t.lost.is_empty());
    }

    /// The right pane offers a broken mate its Re-attach, the
    /// same tool as Edit Mate.
    #[test]
    fn a_broken_mate_offers_re_attach() {
        use cad_core::selection::SelectionItem;
        let mut a = sample();
        let joint = [SelectionItem {
            object: "Joint".into(),
            element: None,
        }];
        let first = |a: &Assembly| {
            props(
                a,
                "Assembly1",
                &joint,
                &[],
                None,
                cad_core::units::Units::MM,
            )
            .actions[0]
                .clone()
        };
        assert_eq!(first(&a).label, "Edit Mate");
        a.mates[0].status = MateStatus::Broken {
            message: cad_words::Text::verbatim("gone"),
        };
        assert_eq!(first(&a).label, "Re-attach");
        assert_eq!(first(&a).command, "assembly.edit_mate");
    }

    /// What the solve holds is not all an assembly is: a part
    /// missing or a mate broken says so, never Fully Defined, and names one.
    #[test]
    fn what_an_assembly_has_lost_is_said_over_how_it_is_defined() {
        let mut a = sample();
        a.definition = asm::Definition::Fully;
        assert_eq!(definition_text(&a), ("Fully Defined".to_owned(), false));

        a.components[1].part.missing = true;
        let label = a.components[1].part.label.clone();
        assert_eq!(definition_text(&a), (format!("{label} missing"), true));

        a.mates[0].status = MateStatus::Broken {
            message: cad_words::Text::verbatim("gone"),
        };
        let mate = a.mates[0].label.clone();
        assert_eq!(
            definition_text(&a),
            (format!("{label} missing, {mate} broken"), true)
        );

        a.definition = asm::Definition::Under { dof: 3 };
        assert_eq!(
            definition_text(&a).0,
            format!("Under Defined · 3 free to move · {label} missing, {mate} broken")
        );

        // a suppressed mate is left out on purpose
        a.mates[0].suppressed = true;
        assert_eq!(lost_text(&a), Some(format!("{label} missing")));
    }

    /// A plate fixed, a block floating and one distance between them.
    fn sample() -> Assembly {
        Assembly {
            components: vec![
                Component {
                    name: "Plate".into(),
                    label: "Plate".into(),
                    instance: 1,
                    fixed: true,
                    visible: true,
                    part: PartLink {
                        label: "Plate".into(),
                        path: Some("/parts/Plate.vola".into()),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                Component {
                    name: "Block".into(),
                    label: "Block".into(),
                    instance: 1,
                    dof: 3,
                    visible: true,
                    part: PartLink {
                        label: "Block".into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            ],
            mates: vec![Mate {
                name: "Joint".into(),
                label: "Distance1".into(),
                kind: MateKind::Distance,
                first: MateRef::new("Plate", "Face6"),
                second: MateRef::new("Block", "Face5"),
                align: MateAlign::AntiAligned,
                value: Some(25.0),
                flip: false,
                limits: None,
                align_axes: false,
                expression: None,
                suppressed: false,
                left_out: false,
                status: MateStatus::Ok,
            }],
            definition: asm::Definition::Under { dof: 3 },
            ..Default::default()
        }
    }

    /// The right pane in an assembly says the assembly's,
    /// a component's and a mate's own, never a part's.
    #[test]
    fn the_right_pane_says_the_assembly_s_words() {
        use cad_core::selection::SelectionItem;
        let a = sample();
        let words = |p: &Props| {
            let mut all = vec![p.title.clone(), p.sub.clone(), p.foot.clone()];
            for (h, rows) in &p.sections {
                all.push(h.clone());
                for (l, v) in rows {
                    all.push(format!("{l}: {v}"));
                }
            }
            all.extend(p.actions.iter().map(|a| a.label.clone()));
            all.join(" | ")
        };
        let p = props(&a, "Assembly1", &[], &[], None, cad_core::units::Units::MM);
        let w = words(&p);
        assert_eq!(p.sub, "Assembly · 2 components · 1 mate");
        assert!(w.contains("Definition: Under Defined · 3 free"), "{w}");
        for part_word in ["sketch", "Sketch", "plane", "Plane", "New part"] {
            assert!(!w.contains(part_word), "{part_word} in {w}");
        }
        let block = SelectionItem {
            object: "Block".into(),
            element: Some(cad_core::ids::ElementName("Face5".into())),
        };
        let p = props(
            &a,
            "Assembly1",
            &[block],
            &[],
            None,
            cad_core::units::Units::MM,
        );
        let w = words(&p);
        assert_eq!(p.title, "Block<1>");
        assert_eq!(p.sub, "Component · Floating");
        assert!(w.contains("Selected: Face"), "{w}");
        assert!(w.contains("State: Floating · 3 free"), "{w}");
        assert!(w.contains("Distance1: with Plate<1>"), "{w}");
        assert!(w.contains("Open Part") && w.contains("Fix"), "{w}");
        let mate = SelectionItem {
            object: "Joint".into(),
            element: None,
        };
        let p = props(
            &a,
            "Assembly1",
            &[mate],
            &[],
            None,
            cad_core::units::Units::MM,
        );
        let w = words(&p);
        assert_eq!(p.title, "Distance1");
        assert!(w.contains("Between: Plate<1> and Block<1>"), "{w}");
        assert!(w.contains("Distance: 25 mm"), "{w}");
        assert!(w.contains("Alignment: Anti-Aligned"), "{w}");
        assert!(w.contains("Edit Mate"), "{w}");
        let tool = MateTool::default();
        let p = props(
            &a,
            "Assembly1",
            &[],
            &[],
            Some(&tool),
            cad_core::units::Units::MM,
        );
        assert_eq!(
            (p.title.as_str(), p.sub.as_str()),
            ("Mate", "Selecting entities")
        );
    }

    #[test]
    fn typed_values_bind_and_refuse() {
        let mut t = MateTool {
            kind: Some(MateKind::Distance),
            value: 5.0,
            ..Default::default()
        };
        let vars = [cad_core::document::Variable {
            name: "gap".into(),
            expression: "3".into(),
            value: 3.0,
            ..Default::default()
        }];
        let lookup = cad_core::units::Vars(&vars);
        let mm = cad_core::units::Units::MM;
        t.type_value(MateField::Value, &vars, mm);
        for c in "gap*2".chars() {
            t.entry.as_mut().unwrap().type_char(c);
        }
        assert!(t.commit_entry(&lookup));
        assert_eq!(t.value, 6.0);
        assert_eq!(t.expression.as_deref(), Some("=gap*2"));
        // it follows a variable now: opened on its expression, to edit it
        t.type_value(MateField::Value, &vars, mm);
        assert_eq!(t.entry.as_ref().map(|f| f.text()), Some("=gap*2"));
        assert!(!t.refused);
        t.entry = None;
        // one that varies by configuration is never typed over, the panel saying where its values are changed
        let varying = [cad_core::document::Variable {
            varies: true,
            ..vars[0].clone()
        }];
        t.type_value(MateField::Value, &varying, mm);
        assert!(t.entry.is_none() && t.refused);
        assert_eq!(t.refused_variable().as_deref(), Some("gap"));
        assert_eq!(
            t.refused_note(&varying).as_deref(),
            Some("gap is different in each configuration. Change it in the Configuration table.")
        );
        // Unlink: a value of its own again, what it came to
        assert!(t.unlink());
        assert_eq!(
            (t.value, t.expression.as_deref(), t.refused),
            (6.0, None, false)
        );
        t.type_value(MateField::Value, &vars, mm);
        let f = t.entry.as_mut().unwrap();
        f.type_char('-');
        f.type_char('2');
        assert!(!t.commit_entry(&lookup));
        assert!(t.entry.as_ref().unwrap().error.is_some());
    }

    /// Limits switched on hold nothing until an end is typed; then the value is
    /// asked for only where it was typed, one past them is refused, and two that
    /// contradict each other leave OK greyed.
    #[test]
    fn a_mates_limits_are_typed_and_checked() {
        let mm = cad_core::units::Units::MM;
        let none = cad_core::units::Vars(&[]);
        let mut t = MateTool {
            kind: Some(MateKind::Angle),
            value: 35.0,
            picks: vec![MateRef::new("Lid", "Face1"), MateRef::new("Box", "Face2")],
            ..Default::default()
        };
        let typed = |t: &mut MateTool, which, text: &str| {
            t.type_value(which, &[], mm);
            let f = t.entry.as_mut().unwrap();
            // typed over what it opened on
            f.edit = Default::default();
            text.chars().for_each(|c| f.type_char(c));
            t.commit_entry(&none)
        };
        assert!(!t.flips(), "an angle held as it is has no other side");
        t.set_limited(true);
        assert!(t.flips() && t.spec().is_none() && t.ok_waits().is_some());

        assert!(typed(&mut t, MateField::Least, "0"));
        assert!(typed(&mut t, MateField::Most, "90"));
        let ask = t.spec().unwrap();
        assert_eq!(ask.value, None, "it stays where it is");
        let l = ask.limits.unwrap();
        assert_eq!((l.least, l.most), (Some(0.0), Some(90.0)));

        assert!(!typed(&mut t, MateField::Value, "120"));
        let why = t.entry.take().unwrap().error.unwrap();
        assert_eq!(
            why.english(),
            "The angle must be between 0\u{b0} and 90\u{b0}"
        );
        assert!(typed(&mut t, MateField::Value, "70"));
        assert_eq!(t.spec().unwrap().value, Some(70.0));

        assert!(typed(&mut t, MateField::Least, "100"));
        assert!(t.spec().is_none());
        assert_eq!(
            t.ok_waits().unwrap().english(),
            "The minimum must be smaller than the maximum"
        );
        // emptied, that end is open again
        assert!(typed(&mut t, MateField::Least, ""));
        assert_eq!(t.spec().unwrap().limits.unwrap().least, None);

        t.set_limited(false);
        let ask = t.spec().unwrap();
        assert_eq!((ask.value, ask.limits), (Some(70.0), None));
    }

    /// Moving pulls the grabbed point (in the component's frame) toward
    /// the pointer's ray, which the kernel follows as far as the mates
    /// allow; turning asks for a placement.
    #[test]
    fn a_drag_pulls_the_grabbed_point_toward_the_pointer() {
        let mut d = ComponentDrag {
            component: "Pin".into(),
            within: vec![],
            start: Placement::translated(DVec3::new(10.0, 0.0, 0.0)),
            point: DVec3::new(0.0, 0.0, 5.0),
            at: (0.0, 0.0),
            centre: DVec3::new(10.0, 0.0, 5.0),
            rotate: false,
            turns: false,
            in_flight: false,
            pending: None,
            began: true,
            ray: None,
            local: None,
            last: None,
            stopped: None,
        };
        let (o, down) = (DVec3::new(30.0, 4.0, 100.0), -DVec3::Z);
        assert_eq!(
            d.target(o, down, (0.0, 0.0), DVec3::X, DVec3::Y),
            DragTo::Pull(Pull {
                point: [0.0, 0.0, 5.0],
                origin: o.to_array(),
                direction: down.to_array(),
            })
        );
        d.rotate = true;
        let DragTo::Place(p) = d.target(o, down, (0.0, 0.0), DVec3::X, DVec3::Y) else {
            panic!("turning asks for a placement");
        };
        assert!(
            p.near(&d.start, 1e-12),
            "no turn without the pointer moving"
        );
    }

    /// A gizmo's arrow moves the component along its own
    /// axis, rounded; a ring turns it about its axis through the middle.
    #[test]
    fn the_gizmo_moves_and_turns_a_component_about_its_middle() {
        use cad_render::gizmo::{Handle, Motion as G};
        let start = Placement::translated(DVec3::new(10.0, 0.0, 0.0));
        let axes = [DVec3::X, DVec3::Y, DVec3::Z];
        let middle = DVec3::new(30.0, 15.0, 10.0);
        let (p, amount) = gizmo_moved(
            &start,
            middle,
            axes,
            Handle::Arrow(0),
            G::Shift(DVec3::new(12.3, 0.4, 0.0)),
            1.0,
            1.0,
        );
        assert_eq!(amount, 12.0);
        assert!(p.near(&Placement::translated(DVec3::new(22.0, 0.0, 0.0)), 1e-12));
        let (p, amount) = gizmo_moved(
            &start,
            middle,
            axes,
            Handle::Ring(2),
            G::Turn(89.6),
            1.0,
            1.0,
        );
        assert_eq!(amount, 90.0);
        // the middle stays where it was, the rest turns about it
        let local_middle = start.inverse().point(middle);
        assert!((p.point(local_middle) - middle).length() < 1e-9);
        assert!((p.vector(DVec3::X) - DVec3::Y).length() < 1e-9);
        let t = Transform::new(Motion::Rotate);
        assert_eq!(t.value_label(), "Angle about Z");
        assert_eq!(t.value_kind(), Kind::Angle);
    }

    #[test]
    fn the_view_shows_what_isolate_leaves() {
        let a = Assembly {
            components: vec![
                Component {
                    name: "A".into(),
                    visible: true,
                    ..Default::default()
                },
                Component {
                    name: "B".into(),
                    visible: true,
                    part: PartLink {
                        missing: true,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut v = AssemblyView::default();
        assert!(v.shows(&a, &"A".into()));
        assert!(!v.shows(&a, &"B".into()), "a missing part is not drawn");
        v.isolated = vec![BTreeSet::new()];
        assert!(!v.shows(&a, &"A".into()));
    }

    // display states down through a sub-assembly

    fn body(id: &str) -> asm::LinkedBody {
        asm::LinkedBody {
            mesh: format!("m-{id}").as_str().into(),
            id: id.into(),
            material: None,
            finish: Some("Own".into()),
            from: None,
        }
    }

    fn link(key: &str) -> PartLink {
        PartLink {
            label: key.into(),
            path: Some(key.into()),
            ..Default::default()
        }
    }

    fn inner(name: &str, key: &str, bodies: u32) -> asm::InnerComponent {
        asm::InnerComponent {
            name: name.into(),
            label: key.into(),
            instance: 1,
            part: link(key),
            placement: Placement::IDENTITY,
            bodies,
            sub: None,
            own_bodies: vec![],
            visible: true,
            hidden: vec![],
            suppressed: false,
            seed: None,
        }
    }

    /// A part of `bodies` whose second state, "Lid off", hides `off`.
    fn part(bodies: &[&str], off: &str) -> (Linked, StateId) {
        use cad_core::display_states::DisplayStates;
        let mut states = DisplayStates::new(BTreeSet::new());
        let lid = states.add("Lid off", [off.into()].into(), BTreeMap::new());
        let l = Linked {
            states: Some(states),
            bodies: bodies.iter().map(|b| body(b)).collect(),
            ..Default::default()
        };
        (l, lid)
    }

    use cad_core::display_states::StateId;

    /// A sub-assembly of P (bodies b1, b2) and Q (c1), its second state
    /// "Open" hiding Q, P showing "Lid off" in it in Gloss.
    fn sub() -> (Linked, Vec<asm::InnerComponent>, StateId) {
        use cad_core::display_states::{DisplayState, DisplayStates};
        let (p, lid) = part(&["b1", "b2"], "b2");
        let (q, _) = part(&["c1"], "c1");
        let mut states = DisplayStates::new(BTreeSet::new());
        let open = states.add_like(
            "Open",
            DisplayState {
                hidden: ["Q1".into()].into(),
                finishes: [("P1".into(), Some("Gloss".to_owned()))].into(),
                shows: [("P1".into(), lid)].into(),
                ..Default::default()
            },
        );
        let l = Linked {
            states: Some(states),
            bodies: vec![body("b1"), body("b2"), body("c1")],
            parts: [("p".to_owned(), p), ("q".to_owned(), q)].into(),
            ..Default::default()
        };
        (l, vec![inner("P1", "p", 2), inner("Q1", "q", 1)], open)
    }

    fn shown(d: &Drawn) -> Vec<(bool, Option<&str>)> {
        d.bodies
            .iter()
            .map(|b| (b.hidden, b.finish.as_deref()))
            .collect()
    }

    /// A part's body made from another (a Mirror image, a piece, a copy:
    /// `LinkedBody::from`) shows in an assembly what the part's state sets
    /// of that one, until it sets its own.
    #[test]
    fn a_body_made_from_another_shows_the_finish_its_part_sets_of_that_one() {
        use cad_core::display_states::{DisplayState, DisplayStates};
        let mut states = DisplayStates::new(BTreeSet::new());
        let painted = states.add_like(
            "Painted",
            DisplayState {
                finishes: [("Wing".into(), Some("Gloss".to_owned()))].into(),
                ..Default::default()
            },
        );
        let made = |id: &str, from: &str| asm::LinkedBody {
            from: Some(from.into()),
            ..body(id)
        };
        let l = Linked {
            states: Some(states),
            bodies: vec![
                body("Wing"),
                made("Image", "Wing"),
                made("Tip", "Image"),
                body("Other"),
            ],
            ..Default::default()
        };
        let d = l.drawn(None, Some(painted), None, None);
        assert_eq!(
            shown(&d),
            vec![
                (false, Some("Gloss")),
                (false, Some("Gloss")),
                (false, Some("Gloss")),
                (false, Some("Own"))
            ]
        );
    }

    #[test]
    fn a_sub_assemblys_state_hides_inside_it_and_picks_its_parts_states() {
        let (l, list, open) = sub();
        // its default: each part's default, nothing hidden
        let d = l.drawn(Some(&list), None, None, None);
        assert_eq!(
            shown(&d),
            vec![
                (false, Some("Own")),
                (false, Some("Own")),
                (false, Some("Own"))
            ]
        );
        assert!(d.hidden.is_empty() && d.tags.is_empty());
        // Open: Q gone, P's lid off, P in Gloss
        let d = l.drawn(Some(&list), Some(open), None, None);
        assert_eq!(
            shown(&d),
            vec![
                (false, Some("Gloss")),
                (true, Some("Gloss")),
                (true, Some("Own"))
            ]
        );
        let q = asm::HiddenItem {
            path: vec!["Q1".into()],
            body: None,
        };
        let b2 = asm::HiddenItem {
            path: vec!["P1".into()],
            body: Some("b2".into()),
        };
        assert!(d.hidden.contains(&(q, "Open".to_owned())));
        assert!(d.hidden.contains(&(b2, "Lid off".to_owned())));
        assert_eq!(d.tags, vec![(vec!["P1".into()], "Lid off".to_owned())]);
        // a finish over the whole use is over all of it
        let raw = None;
        let d = l.drawn(Some(&list), Some(open), Some(&raw), None);
        assert!(d.bodies.iter().all(|b| b.finish.is_none()));
    }

    #[test]
    fn a_state_goes_down_through_every_level() {
        use cad_core::display_states::{DisplayState, DisplayStates};
        let (s, list, open) = sub();
        // T holds S as S1 and a part R; T's "Shut" shows S's Open and hides
        // body b1 inside cad-occt's P1
        let (r, _) = part(&["r1"], "r1");
        let mut states = DisplayStates::new(BTreeSet::new());
        let shut = states.add_like(
            "Shut",
            DisplayState {
                shows: [("S1".into(), open)].into(),
                inside: [(
                    "S1".into(),
                    [asm::HiddenItem {
                        path: vec!["P1".into()],
                        body: Some("b1".into()),
                    }]
                    .into(),
                )]
                .into(),
                ..Default::default()
            },
        );
        let t = Linked {
            states: Some(states),
            bodies: vec![body("b1"), body("b2"), body("c1"), body("r1")],
            parts: [("s".to_owned(), s), ("r".to_owned(), r)].into(),
            ..Default::default()
        };
        let mut s1 = inner("S1", "s", 3);
        s1.sub = Some(list);
        let t_list = vec![s1, inner("R1", "r", 1)];
        let d = t.drawn(Some(&t_list), Some(shut), None, None);
        assert_eq!(
            d.bodies.iter().map(|b| b.hidden).collect::<Vec<_>>(),
            vec![true, true, true, false]
        );
        let b1 = asm::HiddenItem {
            path: vec!["S1".into(), "P1".into()],
            body: Some("b1".into()),
        };
        assert!(d.hidden.contains(&(b1, "Shut".to_owned())));
        assert!(d.tags.contains(&(vec!["S1".into()], "Open".to_owned())));
        assert!(
            d.tags
                .contains(&(vec!["S1".into(), "P1".into()], "Lid off".to_owned()))
        );
    }

    #[test]
    fn a_sub_assembly_listed_otherwise_than_its_bodies_shows_them_as_they_are() {
        let (l, mut list, open) = sub();
        list[1].bodies = 2;
        let d = l.drawn(Some(&list), Some(open), None, None);
        assert_eq!(d.bodies.len(), 3);
        assert!(d.bodies.iter().all(|b| !b.hidden));
    }
}
