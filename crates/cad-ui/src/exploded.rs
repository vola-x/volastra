//! Exploded views in an assembly: the tool that makes and
//! edits one, the one showing with how far apart it is, and the list's
//! commands. The model is `cad_core::exploded`; the panels, the list and
//! the pill are `exploded_view.rs`.
//!
//! - Which one shows, and how far, changes only what is drawn: never a change
//!   to the assembly, never undone. A list changed is one step of the
//!   assembly's Undo (`AppStep::Exploded`).
//! - Components stay where the assembly has them. What places or measures
//!   them works on those places, so it collapses the view first
//!   ([`collapses`]).

use crate::app_state::{AppState, FINISH_FIRST, OpenDocument};
use crate::gizmos::Gizmo;
use crate::part_state::PartField;
use cad_core::assembly::{Assembly, Component, MateRef};
use cad_core::exploded::{self, ExplodedId, ExplodedView, ExplodedViews, Extent, Moved, Step};
use cad_core::ids::{ElementKind, ObjectName};
use cad_core::units::Quantity;
use cad_tools::Handle;
use cad_words::StepName;
use cad_words::Text;
use cad_words::ui::exploded as words;
use glam::DVec3;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

/// An assembly's exploded view as its window has it.
#[derive(Clone, Debug, Default)]
pub struct Explode {
    /// The one showing.
    pub showing: Option<ExplodedId>,
    /// How far apart it is shown, 0 to 1.
    pub out: f64,
    pub tool: Option<ExplodeTool>,
}

/// Which box of the tool a click goes into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Box_ {
    #[default]
    Components,
    Direction,
}

/// The tool open.
#[derive(Clone, Debug)]
pub struct ExplodeTool {
    /// The view edited; none: a new one.
    pub editing: Option<ExplodedId>,
    /// As it will be kept.
    pub view: ExplodedView,
    /// The step the panel shows; none: the next click begins one.
    pub step: Option<usize>,
    pub active: Box_,
    pub drag: Option<StepDrag>,
    /// What showed before, for Cancel.
    before: (Option<ExplodedId>, f64),
    /// Which way each component comes out, worked out once.
    ways: HashMap<ObjectName, DVec3>,
    /// The step as it was before its distance began to be typed, which shows
    /// as it is typed.
    before_typing: Option<Step>,
}

/// The arrow held.
#[derive(Clone, Debug)]
pub struct StepDrag {
    gizmo: Gizmo,
    grab: f64,
    last: f64,
    /// Turned round since it was taken.
    way: DVec3,
}

impl ExplodeTool {
    pub fn current(&self) -> Option<&Step> {
        self.view.steps.get(self.step?)
    }

    fn current_mut(&mut self) -> Option<&mut Step> {
        self.view.steps.get_mut(self.step?)
    }

    /// A distance typed and dropped: the step as it was.
    pub(crate) fn untype(&mut self) {
        if let Some(before) = self.before_typing.take()
            && let Some(s) = self.current_mut()
        {
            *s = before;
        }
    }

    /// Why OK waits.
    pub fn waits(&self) -> Option<cad_words::Msg> {
        self.view
            .steps
            .is_empty()
            .then_some(words::SELECT_A_COMPONENT)
    }
}

impl OpenDocument {
    /// A step's distance typed in the Exploded View tool and dropped.
    pub(crate) fn explode_untype(&mut self) {
        if let Some(t) = self.assembly.as_mut().and_then(|v| v.explode.tool.as_mut()) {
            t.untype();
        }
    }
}

/// The commands that place or measure components: the view collapses for them.
pub fn collapses(id: &str) -> bool {
    matches!(
        id,
        "assembly.insert"
            | "assembly.mate"
            | "assembly.edit_mate"
            | "assembly.move_component"
            | "assembly.rotate_component"
            | "assembly.linear_pattern"
            | "assembly.circular_pattern"
            | "assembly.edit_pattern"
            | "assembly.split_part"
            | "assembly.make_sub_assembly"
            | "assembly.dissolve_sub_assembly"
            | "assembly.new_part"
            | "assembly.edit_in_context"
            | "evaluate.measure"
            | "evaluate.interference"
            | "edit.paste"
            | "edit.duplicate"
    )
}

/// The view drawn now, and how far apart: the tool's, else the one showing.
pub fn shown(d: &OpenDocument) -> Option<(&ExplodedView, f64)> {
    let x = &d.assembly.as_ref()?.explode;
    if let Some(t) = &x.tool {
        return Some((&t.view, 1.0));
    }
    Some((d.exploded.get(x.showing?)?, x.out))
}

/// How far each component is drawn from where the assembly has it.
pub fn offsets(d: &OpenDocument) -> HashMap<ObjectName, DVec3> {
    shown(d).map(|(v, out)| v.offsets(out)).unwrap_or_default()
}

/// The sub-assemblies drawn as an exploded view of their own: what tells the
/// mesh apart, and how far each body of it is moved, by its name in the mesh.
pub fn inside(d: &OpenDocument) -> HashMap<ObjectName, (String, HashMap<ObjectName, DVec3>)> {
    let mut all = HashMap::new();
    let (Some((view, out)), Some(a), Some(v)) = (
        shown(d).filter(|(v, _)| !v.inside.is_empty()),
        d.state.assembly.as_ref(),
        d.assembly.as_ref(),
    ) else {
        return all;
    };
    for (name, id) in &view.inside {
        let Some(c) = a.component(name) else { continue };
        let (Some(inner), Some(l)) = (c.sub.as_deref(), v.linked.get(&c.part.key())) else {
            continue;
        };
        let Some(own) = l.exploded.get(*id) else {
            continue;
        };
        let by = moved_inside(own, out, inner, l).by;
        if !by.is_empty() {
            all.insert(name.clone(), (format!("~{:x}", mark(&by)), by));
        }
    }
    all
}

/// What an exploded view of a sub-assembly moves, in its own frame, down
/// through the sub-assemblies in it that the view shows apart too.
#[derive(Default)]
pub struct MovedInside {
    /// How far each body of its mesh is moved, by its name in the mesh.
    pub by: HashMap<ObjectName, DVec3>,
    /// A line each: the bodies of the component it follows, and the places it
    /// stops at from where that is assembled.
    pub lines: Vec<(Vec<ObjectName>, Vec<DVec3>)>,
}

/// What `view` of the sub-assembly `l` holding `inner` moves.
pub fn moved_inside(
    view: &ExplodedView,
    out: f64,
    inner: &[cad_core::assembly::InnerComponent],
    l: &crate::assembly_edit::Linked,
) -> MovedInside {
    let mut all = MovedInside::default();
    let whole = (glam::DQuat::IDENTITY, DVec3::ZERO);
    walk(view, out, inner, l, &l.bodies, whole, &mut all);
    all
}

/// One level of it: `bodies` its own of the mesh's, `turn` how it is turned in
/// that mesh and `before` how far what it is in has moved.
fn walk(
    view: &ExplodedView,
    out: f64,
    inner: &[cad_core::assembly::InnerComponent],
    l: &crate::assembly_edit::Linked,
    bodies: &[cad_core::assembly::LinkedBody],
    (turn, before): (glam::DQuat, DVec3),
    all: &mut MovedInside,
) {
    let mut at = 0;
    for i in inner {
        let end = at + i.bodies as usize;
        let own = bodies.get(at..end).unwrap_or_default();
        at = end;
        let path: Vec<DVec3> = view
            .path(&i.name, out)
            .into_iter()
            .map(|p| before + turn * p)
            .collect();
        let to = path.last().copied().unwrap_or(before);
        if view.lines && path.len() > 1 && !own.is_empty() {
            let names = own.iter().map(|b| b.mesh.clone()).collect();
            all.lines.push((names, path));
        }
        let nested = view.inside.get(&i.name).and_then(|id| {
            let l = l.parts.get(&i.part.key())?;
            Some((i.sub.as_deref()?, l, l.exploded.get(*id)?))
        });
        if let Some((inner, l, view)) = nested {
            let within = (turn * i.placement.rotation(), to);
            walk(view, out, inner, l, own, within, all);
        } else if to != DVec3::ZERO {
            all.by.extend(own.iter().map(|b| (b.mesh.clone(), to)));
        }
    }
}

/// A number that changes when what is moved does.
fn mark(by: &HashMap<ObjectName, DVec3>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut names: Vec<_> = by.iter().collect();
    names.sort_by_key(|(n, _)| *n);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for (n, o) in names {
        n.hash(&mut h);
        o.to_array().map(f64::to_bits).hash(&mut h);
    }
    h.finish()
}

/// The box of each body of a sub-assembly's mesh.
pub type BodyBoxes = HashMap<ObjectName, [DVec3; 2]>;

fn body_boxes(shape: &cad_protocol::attachments::TessellatedShape) -> BodyBoxes {
    let mut boxes = HashMap::new();
    let mut face = 0usize;
    for b in &shape.result.bodies {
        let end = face + b.faces as usize;
        let (mut lo, mut hi) = (DVec3::MAX, DVec3::MIN);
        for f in shape.result.faces.get(face..end).unwrap_or_default() {
            let r = f.start as usize..(f.start + f.count) as usize;
            for p in shape
                .indices
                .get(r)
                .unwrap_or_default()
                .iter()
                .filter_map(|i| shape.positions.get(*i as usize))
            {
                let p = DVec3::from_array(p.map(f64::from));
                (lo, hi) = (lo.min(p), hi.max(p));
            }
        }
        face = end;
        if let Some(n) = b.body.as_ref().filter(|_| lo.x <= hi.x) {
            boxes.insert(n.clone(), [lo, hi]);
        }
    }
    boxes
}

/// [`body_boxes`] of the mesh `c` draws, worked out once a mesh: the lines are
/// asked for at every frame.
fn boxes_of(v: &crate::assembly_edit::AssemblyView, c: &Component) -> Option<Rc<BodyBoxes>> {
    boxes_by_key(v, &crate::assembly_edit::mesh_key(c))
}

/// [`boxes_of`], of the mesh kept under `key`.
pub(crate) fn boxes_by_key(
    v: &crate::assembly_edit::AssemblyView,
    key: &str,
) -> Option<Rc<BodyBoxes>> {
    let shape = v.meshes.get(key)?;
    let generation = v.generation.get(key).copied().unwrap_or(0);
    let mut kept = v.body_boxes.borrow_mut();
    if kept.get(key).is_none_or(|(g, _)| *g != generation) {
        kept.insert(key.to_owned(), (generation, Rc::new(body_boxes(shape))));
    }
    kept.get(key).map(|(_, b)| b.clone())
}

/// The lines of what `c` shows apart inside it, moved itself by `moved`: in the
/// assembly's frame.
fn lines_inside(
    v: &crate::assembly_edit::AssemblyView,
    c: &Component,
    inside: MovedInside,
    moved: DVec3,
) -> Option<Vec<Vec<DVec3>>> {
    let boxes = boxes_of(v, c)?;
    let turn = c.placement.rotation();
    Some(
        inside
            .lines
            .into_iter()
            .filter_map(|(names, path)| {
                let [lo, hi] = names
                    .iter()
                    .filter_map(|n| boxes.get(n).copied())
                    .reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])?;
                let from = c.placement.point((lo + hi) / 2.0) + moved;
                Some(path.into_iter().map(|p| from + turn * p).collect())
            })
            .collect(),
    )
}

/// The middle of what `c` draws where it is assembled, in the assembly's frame.
fn middle(v: &crate::assembly_edit::AssemblyView, c: &Component) -> Option<DVec3> {
    let shape = v.meshes.get(&crate::assembly_edit::mesh_key(c))?;
    let [lo, hi] = shape.result.bbox.map(DVec3::from_array);
    Some(c.placement.point((lo + hi) / 2.0))
}

/// `shape` with the bodies `by` names moved.
pub fn moved(
    shape: &cad_protocol::attachments::TessellatedShape,
    by: &HashMap<ObjectName, DVec3>,
) -> cad_protocol::attachments::TessellatedShape {
    let mut out = shape.clone();
    let mut positions: Vec<[f32; 3]> = shape.positions.to_vec();
    let go = |p: &mut [f32; 3], o: DVec3| {
        *p = (DVec3::from_array(p.map(f64::from)) + o)
            .as_vec3()
            .to_array();
    };
    let mut gone = vec![false; positions.len()];
    let bodies = &shape.result.bodies;
    // the bodies' elements are numbered one after another
    let (mut face, mut edge, mut vertex) = (0usize, 0usize, 0usize);
    for b in bodies {
        let (f1, e1, v1) = (
            face + b.faces as usize,
            edge + b.edges as usize,
            vertex + b.vertices as usize,
        );
        if let Some(o) = b.body.as_ref().and_then(|n| by.get(n)) {
            for f in shape.result.faces.get(face..f1).unwrap_or_default() {
                let r = f.start as usize..(f.start + f.count) as usize;
                for i in shape.indices.get(r).unwrap_or_default() {
                    let i = *i as usize;
                    if let (Some(p), Some(g)) = (positions.get_mut(i), gone.get_mut(i))
                        && !std::mem::replace(g, true)
                    {
                        go(p, *o);
                    }
                }
            }
            for e in shape.result.edges.get(edge..e1).unwrap_or_default() {
                let r = e.start as usize..(e.start + e.count) as usize;
                for p in out.edge_positions.get_mut(r).unwrap_or_default() {
                    go(p, *o);
                }
            }
            for p in out.vertex_positions.get_mut(vertex..v1).unwrap_or_default() {
                go(p, *o);
            }
        }
        (face, edge, vertex) = (f1, e1, v1);
    }
    if !positions.is_empty() {
        let (lo, hi) = positions
            .iter()
            .fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| {
                let p = DVec3::from_array(p.map(f64::from));
                (lo.min(p), hi.max(p))
            });
        out.result.bbox = [lo.to_array(), hi.to_array()];
    }
    out.positions = positions.into();
    out
}

/// The lines of what shows: each component's, from where it is assembled,
/// through where each step left it, to where it is drawn.
pub fn lines(d: &OpenDocument) -> Vec<Vec<DVec3>> {
    let (Some((view, out)), Some(a), Some(v)) =
        (shown(d), d.state.assembly.as_ref(), d.assembly.as_ref())
    else {
        return vec![];
    };
    if !view.lines {
        return vec![];
    }
    let drawn = |name: &ObjectName| {
        a.component(name)
            .filter(|c| !c.out() && !c.part.missing && v.shows(a, &c.name))
    };
    let mut done = std::collections::BTreeSet::new();
    let mut all = vec![];
    for m in view.steps.iter().flat_map(|s| &s.components) {
        let Some(c) = drawn(&m.name).filter(|_| done.insert(&m.name)) else {
            continue;
        };
        let path = view.path(&m.name, out);
        if path.len() > 1
            && let Some(from) = middle(v, c)
        {
            all.push(path.into_iter().map(|p| from + p).collect());
        }
    }
    let offsets = view.offsets(out);
    for (name, id) in &view.inside {
        let Some(c) = drawn(name) else { continue };
        let Some((inner, l)) = c.sub.as_deref().zip(v.linked.get(&c.part.key())) else {
            continue;
        };
        let Some(own) = l.exploded.get(*id) else {
            continue;
        };
        let moved = offsets.get(name).copied().unwrap_or_default();
        let inside = moved_inside(own, out, inner, l);
        all.extend(lines_inside(v, c, inside, moved).unwrap_or_default());
    }
    all
}

/// The assembly's exploded views as its drawings keep them, each all the way
/// out: what each moves, down inside the sub-assemblies it shows exploded, and
/// its lines. None while a part of it is not in the view yet, whose middle its
/// line starts from.
pub(crate) fn for_drawings(d: &OpenDocument) -> Option<Vec<cad_drawing::model::ModelExploded>> {
    use cad_drawing::model::{ModelExploded, ModelMove};
    use cad_protocol::methods::drawing::{ExplodeTrail, ExplodedMove};
    let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_ref()) else {
        return Some(vec![]);
    };
    // as the part has it, not as an exploded view showing now draws it
    let mesh = |c| v.meshes.get(&crate::assembly_edit::mesh_key(c));
    let mut all = vec![];
    for view in &d.exploded.views {
        let mut moves = vec![];
        let mut trails = vec![];
        let offsets = view.offsets(1.0);
        for c in a.components.iter().filter(|c| !c.out() && !c.part.missing) {
            if let Some(by) = offsets.get(&c.name) {
                moves.push(ModelMove {
                    moved: ExplodedMove {
                        component: c.name.clone(),
                        body: None,
                        by: by.to_array(),
                    },
                    elements: None,
                });
                let from = middle(v, c)?;
                trails.push(ExplodeTrail {
                    component: c.name.clone(),
                    points: view
                        .path(&c.name, 1.0)
                        .into_iter()
                        .map(|p| (from + p).to_array())
                        .collect(),
                });
            }
            let Some((id, inner)) = view.inside.get(&c.name).zip(c.sub.as_deref()) else {
                continue;
            };
            let l = v.linked.get(&c.part.key())?;
            let Some(own) = l.exploded.get(*id) else {
                continue;
            };
            let inside = moved_inside(own, 1.0, inner, l);
            let by = inside.by.clone();
            let moved = offsets.get(&c.name).copied().unwrap_or_default();
            for points in lines_inside(v, c, inside, moved)? {
                trails.push(ExplodeTrail {
                    component: c.name.clone(),
                    points: points.into_iter().map(|p| p.to_array()).collect(),
                });
            }
            let turn = c.placement.rotation();
            let mut first = [1u32; 3];
            for b in &mesh(c)?.result.bodies {
                let count = [b.faces, b.edges, b.vertices];
                if let Some((body, o)) = b.body.as_ref().and_then(|n| by.get_key_value(n)) {
                    moves.push(ModelMove {
                        moved: ExplodedMove {
                            component: c.name.clone(),
                            body: Some(body.clone()),
                            by: (turn * *o).to_array(),
                        },
                        elements: Some(std::array::from_fn(|k| [first[k], count[k]])),
                    });
                }
                for k in 0..3 {
                    first[k] += count[k];
                }
            }
        }
        all.push(ModelExploded {
            id: view.id,
            name: view.name.clone(),
            lines: view.lines,
            moves,
            trails,
        });
    }
    Some(all)
}

// ------------------------------------------------------- what the parts are

/// The way a face, an edge or a plane of `r`'s goes: a flat face's or a
/// plane's normal, a round face's axis, a straight edge's run, a round edge's
/// axis. The assembly's own frame.
fn way_of(d: &OpenDocument, r: &MateRef) -> Option<DVec3> {
    let a = d.state.assembly.as_ref()?;
    let turn = |v: DVec3| {
        let on = a.placement_of(&r.component)?;
        (on.rotation() * v).try_normalize()
    };
    if let Some(datum) = r.datum {
        let (_, dir) = cad_core::assembly::pattern_axis(&datum.entity(), false)?;
        return turn(dir);
    }
    let (kind, index) = r.element.parse()?;
    let shape = d.scene.source(&r.component)?;
    let i = (index as usize).checked_sub(1)?;
    let at = |p: &[f32; 3]| DVec3::from_array(p.map(f64::from));
    turn(match kind {
        ElementKind::Vertex => return None,
        ElementKind::Edge => {
            let e = shape.result.edges.get(i)?;
            let pts: Vec<DVec3> = shape
                .edge_positions
                .get(e.start as usize..(e.start + e.count) as usize)?
                .iter()
                .map(at)
                .collect();
            let first = (*pts.get(1)? - pts[0]).try_normalize()?;
            // the bend that turns it most: none in a straight one
            pts.windows(2)
                .filter_map(|w| Some(first.cross((w[1] - w[0]).try_normalize()?)))
                .filter(|n| n.length() > 1e-3)
                .max_by(|a, b| a.length().total_cmp(&b.length()))
                .unwrap_or(first)
        }
        ElementKind::Face => {
            let f = shape.result.faces.get(i)?;
            let normals: Vec<DVec3> = shape
                .indices
                .get(f.start as usize..(f.start + f.count) as usize)?
                .chunks_exact(3)
                .filter_map(|t| {
                    let p = |k: usize| shape.positions.get(t[k] as usize).map(at);
                    let (a, b, c) = (p(0)?, p(1)?, p(2)?);
                    (b - a).cross(c - a).try_normalize()
                })
                .collect();
            let first = *normals.first()?;
            let across = normals
                .iter()
                .map(|n| first.cross(*n))
                .max_by(|a, b| a.length().total_cmp(&b.length()))?;
            if across.length() < 1e-3 {
                first
            } else {
                let axis = across.normalize();
                normals
                    .iter()
                    .all(|n| n.dot(axis).abs() < 1e-3)
                    .then_some(axis)?
            }
        }
    })
}

/// Components that show, a pattern's seed with its copies as one where they
/// can go one way together.
fn items(d: &OpenDocument) -> Vec<exploded::Item> {
    let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_ref()) else {
        return vec![];
    };
    // each component's, a round mate's first
    let mut axes: HashMap<&ObjectName, Vec<(bool, DVec3)>> = HashMap::new();
    for m in a.mates.iter().filter(|m| !m.suppressed && !m.left_out) {
        for r in [&m.first, &m.second] {
            if r.whole() || a.component(&r.component).is_none() {
                continue;
            }
            let round = matches!(m.kind, cad_core::assembly::MateKind::Concentric);
            if let Some(w) = way_of(d, r) {
                axes.entry(&r.component).or_default().push((!round, w));
            }
        }
    }
    let boxes: HashMap<&ObjectName, Extent> = a
        .components
        .iter()
        .filter(|c| !c.out() && !c.part.missing && v.shows(a, &c.name))
        .filter_map(|c| {
            let [lo, hi] =
                crate::assembly_state::group_bounds(d, &[(c.name.clone(), c.placement)])?;
            Some((&c.name, Extent { lo, hi }))
        })
        .collect();
    let mut out: Vec<exploded::Item> = vec![];
    for c in a.components.iter().filter(|c| c.pattern.is_none()) {
        let Some(own_box) = boxes.get(&c.name) else {
            continue;
        };
        let mut own = axes.get(&c.name).cloned().unwrap_or_default();
        own.sort_by_key(|x| x.0);
        let own: Vec<DVec3> = own.into_iter().map(|x| x.1).collect();
        let mut item = exploded::Item {
            components: vec![moved_of(c)],
            boxes: vec![*own_box],
            axes: own.clone(),
            fixed: c.fixed,
        };
        for copy in copies(a, &c.name) {
            let Some(b) = boxes.get(&copy.name) else {
                continue;
            };
            let turn = copy.placement.rotation() * c.placement.rotation().inverse();
            let turned: Vec<DVec3> = own.iter().map(|x| turn * *x).collect();
            let alike = own
                .first()
                .zip(turned.first())
                .is_none_or(|(x, y)| x.dot(*y) > 1.0 - 1e-6);
            if alike {
                item.components.push(moved_of(copy));
                item.boxes.push(*b);
            } else {
                out.push(exploded::Item {
                    components: vec![moved_of(copy)],
                    boxes: vec![*b],
                    axes: turned,
                    fixed: false,
                });
            }
        }
        out.push(item);
    }
    out
}

fn moved_of(c: &Component) -> Moved {
    Moved {
        name: c.name.clone(),
        label: c.display_name(),
    }
}

/// The copies a pattern makes of `seed`.
fn copies<'a>(a: &'a Assembly, seed: &'a ObjectName) -> impl Iterator<Item = &'a Component> {
    a.components
        .iter()
        .filter(move |c| c.pattern.as_ref().is_some_and(|p| &p.seed == seed))
}

/// `c` with all its pattern makes of the same component: they move as one.
fn with_copies(a: &Assembly, c: &Component) -> Vec<Moved> {
    let seed = c.pattern.as_ref().map_or(&c.name, |p| &p.seed);
    a.component(seed)
        .into_iter()
        .chain(copies(a, seed))
        .filter(|c| !c.out())
        .map(moved_of)
        .collect()
}

/// How many rays say whether a component comes out one way.
const RAYS: usize = 12;

/// Takes the assembly apart by itself (`cad_core::exploded::auto`), as it
/// is assembled: no exploded view may be drawn meanwhile.
fn auto(d: &OpenDocument) -> Vec<Step> {
    let items = items(d);
    let Some(base) = exploded::base(&items) else {
        return vec![];
    };
    let objects: HashMap<&ObjectName, &cad_render::scene::RenderObject> =
        d.scene.objects.iter().map(|o| (&o.name, o)).collect();
    let slots = |i: usize| -> Vec<u16> {
        items[i]
            .components
            .iter()
            .filter_map(|m| objects.get(&m.name))
            .map(|o| o.slot)
            .collect()
    };
    let base_slots = slots(base);
    // how much of it runs into the one that stays: the others come off first
    let blocked = |i: usize, way: DVec3| -> f64 {
        let Some(o) = items[i]
            .components
            .first()
            .and_then(|m| objects.get(&m.name))
        else {
            return 0.0;
        };
        let m = glam::Mat4::from_cols_array_2d(&o.transform).as_dmat4();
        let tris = o.mesh.indices.len() / 3;
        let (mut met, mut cast) = (0.0, 0);
        // an even share of its triangles, those that lead that way
        let step = (tris / (RAYS * 8)).max(1);
        for t in (0..tris).step_by(step) {
            if cast == RAYS {
                break;
            }
            let p = |k: usize| {
                let q = o.mesh.positions[o.mesh.indices[3 * t + k] as usize];
                m.transform_point3(DVec3::from_array(q.map(f64::from)))
            };
            let (a, b, c) = (p(0), p(1), p(2));
            if (b - a).cross(c - a).normalize_or_zero().dot(way) < 0.3 {
                continue;
            }
            cast += 1;
            let hit = cad_render::raypick::first_face(
                &d.scene,
                (a + b + c) / 3.0 + way * 1e-4,
                way,
                &|slot| base_slots.contains(&slot),
            );
            met += match hit {
                Some(_) => 1.0,
                None => 0.0,
            };
        }
        if cast == 0 { 0.0 } else { met / cast as f64 }
    };
    exploded::auto(&items, &blocked)
}

/// How a direction is written: +X, −Z, or its three numbers.
pub fn direction_text(v: DVec3) -> String {
    for (name, axis) in [("X", DVec3::X), ("Y", DVec3::Y), ("Z", DVec3::Z)] {
        let c = v.dot(axis);
        if c.abs() > 1.0 - 1e-6 {
            return format!("{}{name}", if c > 0.0 { "+" } else { "\u{2212}" });
        }
    }
    let n = |c: f64| {
        let t = format!("{:.2}", c.abs());
        cad_words::Shown::new(if c < -0.005 {
            format!("\u{2212}{t}")
        } else {
            t
        })
    };
    cad_words::Shown::list([n(v.x), n(v.y), n(v.z)]).to_string()
}

/// How a step names its components: the first, and how many more.
pub fn step_name(s: &Step, a: &Assembly) -> (String, usize) {
    let live = s
        .components
        .iter()
        .find_map(|m| a.component(&m.name))
        .map(|c| c.display_name());
    let first = live.unwrap_or_else(|| {
        s.components
            .first()
            .map(|m| m.label.clone())
            .unwrap_or_default()
    });
    (first, s.components.len().saturating_sub(1))
}

/// Whether the assembly has none of a step's components any more.
pub fn step_lost(s: &Step, a: &Assembly) -> bool {
    s.components.iter().all(|m| a.component(&m.name).is_none())
}

/// The faces a click takes with the one under the pointer while a tool takes
/// whole components: an exploded view's step, or Make Sub-assembly.
pub fn hovered(d: &OpenDocument) -> Vec<u32> {
    let whole = |v: &crate::assembly_edit::AssemblyView| {
        v.sub.is_some() || (v.explode.tool.as_ref()).is_some_and(|t| t.active == Box_::Components)
    };
    let (Some(a), Some((o, _))) = (
        d.state
            .assembly
            .as_ref()
            .filter(|_| d.assembly.as_ref().is_some_and(whole)),
        d.hover_element.as_ref(),
    ) else {
        return vec![];
    };
    let Some(c) = a.component(o) else {
        return vec![];
    };
    with_copies(a, c)
        .iter()
        .flat_map(|m| crate::assembly_state::component_faces(d, &m.name))
        .collect()
}

/// The arrow of the step the tool is on: out of the middle of what it moves,
/// its dot past its far side.
pub fn gizmo(d: &OpenDocument) -> Option<Gizmo> {
    let t = d.assembly.as_ref()?.explode.tool.as_ref()?;
    let s = t.current().filter(|s| !s.suppressed)?;
    if let Some(drag) = &t.drag {
        let at = drag.gizmo.at + s.distance * s.direction.dot(drag.way) - drag.gizmo.from;
        return Some(Gizmo {
            at,
            label: d.units.show(s.distance, Quantity::Length).to_string(),
            ..drag.gizmo.clone()
        });
    }
    let a = d.state.assembly.as_ref()?;
    let offsets = t.view.offsets(1.0);
    let c = s.components.iter().find_map(|m| a.component(&m.name))?;
    let now = offsets.get(&c.name).copied().unwrap_or_default();
    let mut on = c.placement;
    on.translation = (on.translation() + now).to_array();
    let [lo, hi] = crate::assembly_state::group_bounds(d, &[(c.name.clone(), on)])?;
    let e = Extent { lo, hi };
    let anchor = e.centre();
    let reach = e.along(s.direction).1 - anchor.dot(s.direction);
    Some(Gizmo {
        param: "explode.distance",
        handle: Handle::Arrow,
        anchor,
        axis: s.direction,
        pivot: anchor,
        // past the part by a length seen at any zoom
        at: reach + ARROW_PX * d.camera.units_per_pixel(d.view_size.1),
        from: s.distance,
        main: true,
        label: d.units.show(s.distance, Quantity::Length).to_string(),
        round: false,
    })
}

/// How far past the component its arrow's dot is, pixels.
const ARROW_PX: f64 = 64.0;

// ---------------------------------------------------------------- commands

fn view_arg(d: &OpenDocument, args: &Value) -> Result<ExplodedId, Text> {
    args.get("view")
        .and_then(Value::as_u64)
        .map(|n| n as ExplodedId)
        .or(d.assembly.as_ref().and_then(|v| v.explode.showing))
        .filter(|id| d.exploded.get(*id).is_some())
        .ok_or_else(|| words::NO_SUCH_VIEW.into())
}

impl AppState {
    pub fn explode_tool(&self) -> Option<&ExplodeTool> {
        self.active_assembly()?
            .assembly
            .as_ref()?
            .explode
            .tool
            .as_ref()
    }

    fn explode_tool_mut(&mut self) -> Option<&mut ExplodeTool> {
        self.view_mut()?.explode.tool.as_mut()
    }

    /// An exploded view shows, its tool closed.
    pub fn exploded_showing(&self) -> bool {
        self.active_assembly()
            .is_some_and(|d| shown(d).is_some_and(|(_, out)| out > 0.0))
    }

    pub(crate) fn collapse_exploded(&mut self) {
        if let Some(v) = self.view_mut().filter(|v| v.explode.tool.is_none()) {
            v.explode.showing = None;
            v.explode.out = 0.0;
        }
    }

    /// The tool's, the list's and the pill's commands; none for any other.
    pub(crate) fn exploded_command(&mut self, id: &str, args: &Value) -> Option<Result<(), Text>> {
        let step = args.get("step").and_then(Value::as_u64).map(|n| n as usize);
        Some(match id {
            // {"view"?}: that one edited, else a new one
            "assembly.exploded_view" => self.open_explode(args.get("view").is_some(), args),
            "assembly.auto_explode" => self.auto_explode(),
            "assembly.collapse" => {
                self.collapse_exploded();
                Ok(())
            }
            // {"view"}: it shows, all the way out
            "assembly.exploded_show" => self.exploded_show(args),
            // {"out"}: how far apart, 0 to 1
            "assembly.exploded_out" => {
                let out = args.get("out").and_then(Value::as_f64).unwrap_or(1.0);
                if let Some(v) = self.view_mut() {
                    v.explode.out = out.clamp(0.0, 1.0);
                }
                Ok(())
            }
            "assembly.exploded_rename" => self.exploded_rename(args),
            "assembly.exploded_duplicate" => self.exploded_duplicate(args),
            "assembly.exploded_delete" => self.exploded_delete(args),
            // the tool's: {"step"} chosen, taken out, left out or back in
            "assembly.explode_step" => {
                if let Some(t) = self.explode_tool_mut() {
                    t.step = step.filter(|i| *i < t.view.steps.len());
                    t.active = Box_::Components;
                }
                Ok(())
            }
            "assembly.explode_drop" => {
                if let Some(t) = self.explode_tool_mut()
                    && let Some(i) = step.filter(|i| *i < t.view.steps.len())
                {
                    t.view.steps.remove(i);
                    t.step = None;
                }
                Ok(())
            }
            "assembly.explode_suppress" => {
                if let Some(t) = self.explode_tool_mut()
                    && let Some(s) = step.and_then(|i| t.view.steps.get_mut(i))
                {
                    s.suppressed = !s.suppressed;
                }
                Ok(())
            }
            // {"component"}: out of the step
            "assembly.explode_unpick" => {
                let name = args
                    .get("component")
                    .and_then(Value::as_str)
                    .map(ObjectName::from);
                if let (Some(t), Some(name)) = (self.explode_tool_mut(), name) {
                    unpick(t, &name);
                }
                Ok(())
            }
            // {"index"}: 0 the components, 1 the direction
            "assembly.explode_box" => {
                if let Some(t) = self.explode_tool_mut() {
                    t.active = match args.get("index").and_then(Value::as_u64) {
                        Some(1) if t.current().is_some() => Box_::Direction,
                        _ => Box_::Components,
                    };
                }
                Ok(())
            }
            "assembly.explode_flip" => {
                if let Some(s) = self.explode_tool_mut().and_then(|t| t.current_mut()) {
                    s.direction = -s.direction;
                }
                Ok(())
            }
            "assembly.explode_lines" => {
                if let Some(t) = self.explode_tool_mut() {
                    t.view.lines = !t.view.lines;
                }
                Ok(())
            }
            "assembly.explode_name" => {
                let now = self.explode_tool().map(|t| t.view.name.clone());
                if let (Some(d), Some(now)) = (self.active_mut(), now) {
                    d.begin_typing(PartField::ExplodeName, now);
                }
                Ok(())
            }
            "assembly.explode_distance" => {
                let now = self
                    .explode_tool()
                    .and_then(|t| Some(t.current()?.distance));
                if let (Some(d), Some(now)) = (self.active_mut(), now) {
                    d.begin_typing(
                        PartField::ExplodeDistance,
                        d.units.field(now, Quantity::Length),
                    );
                }
                Ok(())
            }
            "assembly.explode_accept" => self.explode_accept(),
            "assembly.explode_cancel" => {
                self.close_explode();
                Ok(())
            }
            _ => return None,
        })
    }

    /// A tool of the assembly's is open, or a drag held.
    fn explode_waits(&self) -> bool {
        self.assembly_tool_running() || self.assembly_splitting()
    }

    fn open_explode(&mut self, edit: bool, args: &Value) -> Result<(), Text> {
        if self.explode_tool().is_some() {
            return Ok(());
        }
        let doc = self.assembly_doc()?;
        if self.explode_waits() {
            return Err(FINISH_FIRST.into());
        }
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why.into());
        }
        let d = self
            .active_assembly()
            .ok_or(Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let editing = edit.then(|| view_arg(d, args)).transpose()?;
        let picked: Vec<ObjectName> = d.selection.items.iter().map(|i| i.object.clone()).collect();
        let view = match editing.and_then(|id| d.exploded.get(id)) {
            Some(v) => v.clone(),
            None => ExplodedView {
                id: 0,
                name: d.exploded.free_name(words::EXPLODED_VIEW_STEM.english()),
                steps: vec![],
                lines: true,
                inside: BTreeMap::new(),
            },
        };
        // the ways the parts come out, read while nothing is drawn apart
        self.assembled();
        let ways = self
            .active_assembly()
            .map(auto)
            .unwrap_or_default()
            .into_iter()
            .flat_map(|s| {
                let way = s.direction;
                s.components.into_iter().map(move |m| (m.name, way))
            })
            .collect();
        let Some(d) = self.active_mut() else {
            return Ok(());
        };
        d.selection.items.clear();
        let Some(v) = d.assembly.as_mut() else {
            return Ok(());
        };
        v.inner_picks.clear();
        v.datum_picks.clear();
        v.inserting = false;
        let before = (v.explode.showing.take(), v.explode.out);
        v.explode.tool = Some(ExplodeTool {
            editing,
            view,
            step: None,
            active: Box_::Components,
            drag: None,
            before,
            ways,
            before_typing: None,
        });
        // what was selected goes in its box, as one step
        for name in picked {
            // (what is no component of it is left where it is)
            let _ = self.explode_take(&name, true);
        }
        Ok(())
    }

    /// Draws the assembly together, for what is read off the view.
    fn assembled(&mut self) {
        let Some(d) = self.active_mut() else { return };
        let Some(was) = d.assembly.as_mut().map(|v| std::mem::take(&mut v.explode)) else {
            return;
        };
        crate::assembly_state::sync_scene(d);
        if let Some(v) = d.assembly.as_mut() {
            v.explode = was;
        }
    }

    /// Auto Explode: the tool opened where it is not, its steps worked out
    /// again, whatever they were.
    fn auto_explode(&mut self) -> Result<(), Text> {
        self.open_explode(false, &Value::Null)?;
        self.assembled();
        let steps = self.active_assembly().map(auto).unwrap_or_default();
        if steps.is_empty() {
            return Err(words::NOTHING_TO_EXPLODE.into());
        }
        if let Some(t) = self.explode_tool_mut() {
            t.view.steps = steps;
            t.step = None;
        }
        Ok(())
    }

    /// A click while the tool is open.
    pub(crate) fn explode_pick(&mut self, args: &Value) -> Option<Result<(), Text>> {
        let active = self.explode_tool()?.active;
        let Some(object) = args.get("object").and_then(Value::as_str) else {
            // a click on nothing is a slip: the picks stay
            return Some(Ok(()));
        };
        let object = ObjectName::from(object);
        if active == Box_::Components {
            return Some(self.explode_take(&object, false));
        }
        let element = args
            .get("element")
            .and_then(Value::as_str)
            .filter(|e| !e.is_empty());
        let r = MateRef::from_pick(&object, element);
        let Some(way) = self.active_assembly().and_then(|d| way_of(d, &r)) else {
            return Some(Err(words::SELECT_A_DIRECTION.into()));
        };
        if let Some(t) = self.explode_tool_mut() {
            t.active = Box_::Components;
            if let Some(s) = t.current_mut() {
                // the same way round as it went, where it can be
                s.direction = if way.dot(s.direction) < -1e-6 {
                    -way
                } else {
                    way
                };
            }
        }
        Some(Ok(()))
    }

    /// `name` clicked: the step that moves it is the one shown; else it goes in
    /// a step not moved yet, or begins the next. `more`: into the step shown
    /// whatever its distance.
    fn explode_take(&mut self, name: &ObjectName, more: bool) -> Result<(), Text> {
        let a = self
            .active_assembly()
            .and_then(|d| d.state.assembly.as_ref())
            .ok_or(Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let pattern = a.patterns.iter().find(|p| &p.name == name);
        let all: Vec<Moved> = match (a.component(name), pattern) {
            (Some(c), _) => with_copies(a, c),
            (None, Some(p)) => p
                .seeds
                .iter()
                .filter_map(|s| a.component(s))
                .flat_map(|c| with_copies(a, c))
                .collect(),
            _ => return Err(words::NOT_A_COMPONENT.into()),
        };
        let lost = self
            .explode_tool()
            .and_then(|t| t.current())
            .is_some_and(|s| step_lost(s, a));
        let t = self
            .explode_tool_mut()
            .ok_or(Text::from(words::NO_SUCH_VIEW))?;
        // clicked again, in the step shown: out of it
        if t.current().is_some_and(|s| s.moves(name)) && !more {
            unpick(t, name);
            return Ok(());
        }
        // a step whose components are gone takes another in their place
        if lost && let Some(s) = t.current_mut() {
            s.components = all;
            return Ok(());
        }
        let open = t.current().is_some_and(|s| more || s.distance == 0.0);
        if !open && let Some(i) = t.view.steps.iter().rposition(|s| s.moves(name)) {
            t.step = Some(i);
            return Ok(());
        }
        if open && let Some(s) = t.current_mut() {
            for m in all {
                if !s.moves(&m.name) {
                    s.components.push(m);
                }
            }
            return Ok(());
        }
        let direction = all
            .iter()
            .find_map(|m| t.ways.get(&m.name))
            .copied()
            .unwrap_or(DVec3::Z);
        t.view.steps.push(Step {
            components: all,
            direction,
            distance: 0.0,
            suppressed: false,
        });
        t.step = Some(t.view.steps.len() - 1);
        Ok(())
    }

    fn close_explode(&mut self) {
        if let Some(d) = self.active_mut() {
            if d.pane.typing.as_ref().is_some_and(|e| {
                matches!(
                    e.target,
                    PartField::ExplodeName | PartField::ExplodeDistance
                )
            }) {
                d.pane.typing = None;
            }
            if let Some(v) = d.assembly.as_mut()
                && let Some(t) = v.explode.tool.take()
            {
                (v.explode.showing, v.explode.out) = t.before;
            }
        }
    }

    /// Esc: the arrow let go, then the direction's box left, then the tool.
    pub(crate) fn explode_escape(&mut self) -> bool {
        let Some(t) = self.explode_tool_mut() else {
            return false;
        };
        if t.active == Box_::Direction {
            t.active = Box_::Components;
            return true;
        }
        self.close_explode();
        true
    }

    fn explode_accept(&mut self) -> Result<(), Text> {
        self.commit_typing();
        let t = self
            .explode_tool()
            .ok_or(Text::from(words::NO_SUCH_VIEW))?
            .clone();
        if let Some(why) = t.waits() {
            return Err(why.into());
        }
        let mut view = t.view;
        // a step that goes nowhere is a click by mistake
        view.steps.retain(|s| s.distance != 0.0);
        if view.steps.is_empty() {
            return Err(words::DRAG_THE_ARROW_FIRST.into());
        }
        let d = self
            .active_assembly()
            .ok_or(Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        if !d.exploded.name_free(&view.name, t.editing) {
            return Err(words::name_is_taken(&view.name));
        }
        let mut list = d.exploded.clone();
        let id = t.editing.unwrap_or_else(|| list.new_id());
        view.id = id;
        let step = match t.editing {
            Some(_) => words::EDIT_EXPLODED_VIEW,
            None => words::EXPLODED_VIEW,
        };
        if let Some(v) = self.view_mut() {
            v.explode.tool = None;
            v.explode.showing = Some(id);
            v.explode.out = 1.0;
        }
        self.change_exploded(step, |x| x.put(view))
    }

    fn exploded_show(&mut self, args: &Value) -> Result<(), Text> {
        let d = self
            .active_assembly()
            .ok_or(Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let id = view_arg(d, args)?;
        if self.explode_waits() {
            return Err(FINISH_FIRST.into());
        }
        if let Some(v) = self.view_mut() {
            v.explode.showing = Some(id);
            v.explode.out = 1.0;
        }
        Ok(())
    }

    fn exploded_rename(&mut self, args: &Value) -> Result<(), Text> {
        let d = self
            .active_mut()
            .ok_or(Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let id = view_arg(d, args)?;
        let name = d
            .exploded
            .get(id)
            .map(|v| v.name.clone())
            .unwrap_or_default();
        d.pane.name_error = None;
        d.begin_typing(PartField::ExplodedName(id), name);
        Ok(())
    }

    /// The name typed in the list: kept where it is free.
    pub(crate) fn commit_exploded_name(
        &mut self,
        id: ExplodedId,
        text: String,
    ) -> Result<(), Text> {
        let d = self
            .active_mut()
            .ok_or(Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let Some(now) = d.exploded.get(id).map(|v| v.name.clone()) else {
            return Ok(());
        };
        if text.is_empty() || text == now {
            return Ok(());
        }
        if !d.exploded.name_free(&text, Some(id)) {
            return Err(words::name_is_taken(&text));
        }
        self.change_exploded(words::RENAME_EXPLODED_VIEW, |x| {
            if let Some(v) = x.views.iter_mut().find(|v| v.id == id) {
                v.name = text;
            }
        })
    }

    /// The tool's name, typed.
    pub(crate) fn commit_explode_name(&mut self, text: String) -> Result<(), Text> {
        if let Some(t) = self.explode_tool_mut()
            && !text.is_empty()
        {
            t.view.name = text;
        }
        Ok(())
    }

    /// The step's distance shown as it is typed: where it is read, else as it
    /// last was.
    pub(crate) fn preview_explode_typing(&mut self) {
        let Some(text) = self
            .active()
            .and_then(|d| d.pane.typing.as_ref())
            .filter(|e| e.target == PartField::ExplodeDistance)
            .map(|e| e.text.trim().to_owned())
        else {
            return;
        };
        let Some(before) = self.explode_tool_mut().and_then(|t| {
            let now = t.current()?.clone();
            Some(t.before_typing.get_or_insert(now).clone())
        }) else {
            return;
        };
        if self.type_explode_distance(&text).is_ok()
            && let Some(t) = self.explode_tool_mut()
        {
            t.before_typing = Some(before);
        }
    }

    /// The step's distance, typed and kept; refused, the step is as it was.
    pub(crate) fn commit_explode_distance(&mut self, text: &str) -> Result<(), Text> {
        let kept = self.type_explode_distance(text);
        if kept.is_err()
            && let Some(t) = self.explode_tool_mut()
        {
            t.untype();
        }
        kept
    }

    /// The step's distance from `text`: less than nothing goes the other way,
    /// nothing at all is as it was.
    fn type_explode_distance(&mut self, text: &str) -> Result<(), Text> {
        let d = self
            .active()
            .ok_or(Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let v = match text.is_empty() {
            true => None,
            false => Some(crate::evaluate::read_value(
                d,
                text,
                cad_sketch::tools::FieldKind::Length,
            )?),
        };
        // from the step as it was, whatever was shown of it since
        if let Some(t) = self.explode_tool_mut() {
            t.untype();
        }
        if let Some(v) = v
            && let Some(s) = self.explode_tool_mut().and_then(|t| t.current_mut())
        {
            s.distance = v.abs();
            if v < 0.0 {
                s.direction = -s.direction;
            }
        }
        Ok(())
    }

    fn exploded_duplicate(&mut self, args: &Value) -> Result<(), Text> {
        let d = self
            .active_assembly()
            .ok_or(Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let id = view_arg(d, args)?;
        let Some(mut copy) = d.exploded.get(id).cloned() else {
            return Ok(());
        };
        copy.name = d.exploded.free_name(&format!("{} ", copy.name));
        self.change_exploded(words::DUPLICATE_EXPLODED_VIEW, |x| {
            copy.id = x.new_id();
            x.put(copy);
        })
    }

    fn exploded_delete(&mut self, args: &Value) -> Result<(), Text> {
        let d = self
            .active_assembly()
            .ok_or(Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let id = view_arg(d, args)?;
        self.change_exploded(words::DELETE_EXPLODED_VIEW, |x| x.remove(id))
    }

    /// The assembly's exploded views changed by `f`: one step of its Undo, a
    /// change to the assembly.
    fn change_exploded(
        &mut self,
        step: impl Into<StepName>,
        f: impl FnOnce(&mut ExplodedViews),
    ) -> Result<(), Text> {
        let step = step.into();
        let doc = self.assembly_doc()?;
        if self.explode_waits() {
            return Err(FINISH_FIRST.into());
        }
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why.into());
        }
        let d = self
            .active_mut()
            .ok_or(Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let before = d.exploded.clone();
        f(&mut d.exploded);
        let after = d.exploded.clone();
        if after == before {
            return Ok(());
        }
        let number = self.next_library_step;
        self.next_library_step += 1;
        self.library_steps.insert(
            number,
            crate::part_state::AppStep::Exploded(Box::new(before), Box::new(after)),
        );
        self.send_library_step(doc, step, number, vec![]);
        self.refresh_linked_all();
        self.pane_gen += 1;
        Ok(())
    }

    /// A row's menu.
    pub fn open_exploded_menu(&mut self, id: ExplodedId, at: (f32, f32)) {
        use crate::menus::{MenuEntry, MenuItem, OpenMenu};
        let Some(d) = self.active_assembly() else {
            return;
        };
        if d.exploded.get(id).is_none() || self.explode_waits() {
            return;
        }
        let showing = d.assembly.as_ref().and_then(|v| v.explode.showing) == Some(id);
        let args = json!({ "view": id });
        let item = |msg: cad_words::Msg, icon, cmd| {
            MenuItem::new(msg.text(), icon, cmd, args.clone()).no_keys()
        };
        let mut entries: Vec<MenuEntry> = vec![
            item(words::EDIT_EXPLODED_VIEW, "edit", "assembly.exploded_view").into(),
            item(words::RENAME, "pencil", "assembly.exploded_rename").into(),
            item(words::DUPLICATE, "copy", "assembly.exploded_duplicate").into(),
        ];
        if showing {
            entries.push(item(words::COLLAPSE, "collapse-view", "assembly.collapse").into());
        }
        entries.push(MenuEntry::Separator);
        entries.push(item(words::DELETE, "trash", "assembly.exploded_delete").into());
        self.menu = Some(OpenMenu::new(at, entries));
    }

    /// A step's menu, in the tool.
    pub fn open_explode_step_menu(&mut self, step: usize, at: (f32, f32)) {
        use crate::menus::{MenuItem, OpenMenu};
        let Some(s) = self.explode_tool().and_then(|t| t.view.steps.get(step)) else {
            return;
        };
        let word = if s.suppressed {
            words::UNSUPPRESS
        } else {
            words::SUPPRESS
        };
        let args = json!({ "step": step });
        let entries = vec![
            MenuItem::new(
                word.text(),
                "hide",
                "assembly.explode_suppress",
                args.clone(),
            )
            .no_keys()
            .into(),
            MenuItem::new(words::DELETE.text(), "trash", "assembly.explode_drop", args)
                .no_keys()
                .into(),
        ];
        self.menu = Some(OpenMenu::new(at, entries));
    }

    /// The keys while the tool runs and nothing is typed.
    pub(crate) fn explode_key(&mut self, key: &str, ch: Option<char>) -> bool {
        let Some(t) = self.explode_tool() else {
            return false;
        };
        if let Some(c) = ch.filter(|c| crate::value_field::starts_value(*c)) {
            if t.current().is_none() {
                return false;
            }
            self.run("assembly.explode_distance", Value::Null);
            if let Some(e) = self.active_mut().and_then(|d| d.pane.typing.as_mut()) {
                e.buf = crate::text_field::TextField::number(String::new(), false);
                e.buf.type_char(c);
            }
            self.preview_explode_typing();
            return true;
        }
        match key {
            "enter" => {
                self.run("assembly.explode_accept", Value::Null);
                true
            }
            "tab" => {
                let next = u8::from(t.active == Box_::Components);
                self.run("assembly.explode_box", json!({ "index": next }));
                true
            }
            "backspace" | "delete" => {
                let Some(step) = t.step else { return false };
                self.run("assembly.explode_drop", json!({ "step": step }));
                true
            }
            _ => false,
        }
    }

    // ---------------------------------------------------------- the arrow

    pub(crate) fn explode_drag_begin(&mut self, x: f64, y: f64, w: f64, h: f64) -> bool {
        let Some(d) = self.active_assembly() else {
            return false;
        };
        let Some(g) = gizmo(d) else { return false };
        let near = d
            .camera
            .project(g.tip(), w, h)
            .is_some_and(|(gx, gy)| (gx - x).hypot(gy - y) <= crate::app_state::HANDLE_GRAB_PX);
        if !near {
            return false;
        }
        let (o, dir) = d.camera.ray(x, y, w, h);
        let Some(read) = g.measure(o, dir, g.at) else {
            return false;
        };
        let Some(t) = self.explode_tool_mut() else {
            return false;
        };
        t.drag = Some(StepDrag {
            grab: read - g.from,
            last: read,
            way: g.axis,
            gizmo: g,
        });
        true
    }

    pub(crate) fn explode_drag_to(&mut self, x: f64, y: f64, w: f64, h: f64, free: bool) -> bool {
        let Some(d) = self.active_assembly() else {
            return false;
        };
        let upp = d.camera.units_per_pixel(h);
        let (o, dir) = d.camera.ray(x, y, w, h);
        let Some(t) = self.explode_tool_mut() else {
            return false;
        };
        let Some(drag) = t.drag.as_mut() else {
            return false;
        };
        let Some(read) = drag.gizmo.measure(o, dir, drag.last) else {
            return true;
        };
        drag.last = read;
        let (raw, way) = (read - drag.grab, drag.way);
        let step = if free {
            0.0
        } else {
            cad_render::gizmo::length_step(upp)
        };
        let v = if step > 0.0 {
            (raw / step).round() * step
        } else {
            raw
        };
        if let Some(s) = t.current_mut() {
            s.distance = v.abs();
            s.direction = if v < 0.0 { -way } else { way };
        }
        true
    }

    pub(crate) fn explode_drag_end(&mut self) -> bool {
        self.explode_tool_mut()
            .is_some_and(|t| t.drag.take().is_some())
    }

    /// The status bar's line while the tool is open.
    pub(crate) fn explode_hint(&self) -> Option<String> {
        let d = self.active_assembly()?;
        let t = d.assembly.as_ref()?.explode.tool.as_ref()?;
        let a = d.state.assembly.as_ref()?;
        let now: Text = match (t.current(), t.active) {
            (Some(_), Box_::Direction) => words::SELECT_A_DIRECTION.into(),
            (Some(s), _) if step_lost(s, a) => words::was_deleted_select_another(
                s.components.first().map_or("", |m| m.label.as_str()),
            ),
            (Some(s), _) if s.distance == 0.0 => words::DRAG_THE_ARROW.into(),
            (Some(_), _) => words::CLICK_THE_NEXT.into(),
            (None, _) => words::CLICK_A_COMPONENT.into(),
        };
        Some(cad_words::app::label_value(words::EXPLODED_VIEW.text(), now).to_string())
    }

    /// What a document's file keeps of its exploded views.
    pub(crate) fn exploded_data(d: &OpenDocument) -> (&'static str, Value) {
        let kept = if d.exploded.is_empty() {
            Value::Null
        } else {
            json!(d.exploded)
        };
        (exploded::SECTION, kept)
    }

    pub(crate) fn exploded_from_file(d: &mut OpenDocument, sections: &BTreeMap<String, Value>) {
        d.exploded = sections
            .get(exploded::SECTION)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
    }
}

/// `name`, with its pattern's others in the step, out of the step shown; the
/// step too, once nothing is left in it.
fn unpick(t: &mut ExplodeTool, name: &ObjectName) {
    let Some(i) = t.step else { return };
    let Some(s) = t.view.steps.get_mut(i) else {
        return;
    };
    s.components.retain(|m| &m.name != name);
    if s.components.is_empty() {
        t.view.steps.remove(i);
        t.step = None;
    }
}
