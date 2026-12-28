//! Interfaces between parts in the app (draft;
//! `cad_core::interface`), without GPUI: a part's sketches, planes, axes and points
//! offered to other parts, what the other parts of an assembly offer a part
//! edited in its context, and the part's copies of them.
//!
//! What the others offer is found in the assembly's state as rows
//! ([`offered`]); each item's curves are asked for once, by its key, and kept
//! here, so nothing else of another part is read, and never its bodies. Only
//! the user takes or updates a copy: the assembly changing, or the part it is
//! from, only changes what a copy's row says ([`CopyState`]).
//!
//! An item of a part that already uses this one is listed greyed, with why, and
//! neither drawn nor picked in the view (`cad_core::interface::way_back`). The
//! engine asked for a copy checks again, by what the app says of the parts it
//! has ([`AppState::part_sources`]) and the files of those it has not.
//!
//! Views: `interface_view.rs` (the Outliner's Interface), `viewport_scene.rs`
//! (drawn), `in_context_view.rs` (the banner's switch).

use crate::app_state::{AppState, KernelReply, Mode, OpenDocument, block, human_text};
use crate::busy::Task;
use crate::menus::{MenuEntry, MenuItem};
use crate::sketch_edit::AfterApply;
use cad_core::assembly::{Component, HiddenItem, InnerComponent, LinkedPart, PartLink, Placement};
use cad_core::document::DocumentState;
use cad_core::ids::{DocId, ElementName, ObjectName};
use cad_core::interface::{
    self as core_interface, InterfaceKind, InterfaceRow, InterfaceSource, InterfaceUse, PartSources,
};
use cad_protocol::interface as pi;
use cad_protocol::methods::sketch as psketch;
use cad_protocol::sketch::{SketchOp, SketchState};
use cad_words::ui::app_interface as words;
use glam::DVec3;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The Interface section folded, among the rows the tree keeps open or shut.
pub const FOLDED_KEY: &str = "__interface_folded";
/// How far off a copy may sit from where its part is in the assembly, mm and
/// radians, and still be there.
pub(super) const NEAR: f64 = 1e-5;
/// How near the pointer takes an item in the view, pixels.
const REACH: f64 = 6.0;

/// One item another part offers the part edited in the assembly.
#[derive(Clone, Debug)]
pub struct Offered {
    /// Which it is among those offered: the way to the component, and the
    /// item in its part.
    pub key: String,
    pub source: InterfaceSource,
    pub row: InterfaceRow,
    /// The component it is in, as the tree names it.
    pub component: String,
    /// Where its part is in the part edited.
    pub placement: Placement,
    /// Whether its part shows in the assembly. Of one hidden there nothing is
    /// drawn, so its items are not either; the Outliner lists
    /// them all the same, to be used from there.
    pub shows: bool,
    /// The part's copy of it.
    pub used: Option<ObjectName>,
    /// What it is, once the assembly's engine has said.
    pub item: Option<Arc<pi::InterfaceItem>>,
    /// The way its part already uses the part edited
    /// (`cad_core::interface::way_back`); none: it may be used.
    pub way_back: Option<Vec<String>>,
}

/// What the name an open sketch knows an offered item by starts with: no
/// object of a part is called so.
const NAMED: &str = "offered:";

/// Whether `name` is an item another part offers, not one of the part's own.
pub fn is_offered(name: &ObjectName) -> bool {
    name.as_str().starts_with(NAMED)
}

impl Offered {
    /// What an open sketch knows it by while the part has no copy of it.
    pub fn name(&self) -> ObjectName {
        ObjectName(format!("{NAMED}{}", self.key))
    }

    /// It as the engine takes it: into the copy `object`, or a new one;
    /// `there`: where its part is now, not where the copy is. None until its
    /// curves are read.
    fn to_use(&self, object: Option<ObjectName>, there: bool) -> Option<pi::UseItem> {
        Some(pi::UseItem {
            name: self.name(),
            source: self.source.clone(),
            item: {
                let i = self.item.as_ref()?;
                pi::InterfaceItem {
                    row: self.row.clone(),
                    frame: i.frame,
                    curves: i.curves.clone(),
                    tags: i.tags.clone(),
                    space: i.space.clone(),
                    surface: i.surface.clone(),
                    // what it is drawn as is the view's alone
                    drawn: None,
                }
            },
            object,
            placement: there.then_some(self.placement),
        })
    }

    /// Why the part edited cannot use it, or bring its copy of it up to date:
    /// its part already uses this one. None where it can.
    pub fn refused(&self) -> Option<cad_words::Text> {
        let way = self.way_back.as_ref()?;
        Some(match self.used {
            Some(_) => core_interface::update_refused(way),
            None => core_interface::use_refused(way),
        })
    }

    /// Its frame in the part edited: origin, x, y, normal; an axis runs along
    /// the normal, a point is the origin.
    pub fn frame(&self) -> Option<[DVec3; 4]> {
        let [o, x, y, n] = self.item.as_ref()?.frame.map(DVec3::from_array);
        let p = &self.placement;
        Some([p.point(o), p.vector(x), p.vector(y), p.vector(n)])
    }
}

/// How a copy stands to the part it is from, as the assembly it is edited in
/// has that part; nothing is known outside one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyState {
    /// As the part has it, where the part is.
    Current,
    /// The part's has changed since: Update takes it.
    Changed,
    /// The part, or the item in it, sits elsewhere in the assembly now.
    Moved,
    /// The part no longer offers it, or is not in the assembly.
    Gone,
}

/// What a walk of an assembly finds: the items its parts offer, and the parts
/// with copies of others', each once.
#[derive(Default)]
struct Around<'a> {
    offered: Vec<Offered>,
    users: Vec<(&'a PartLink, &'a LinkedPart)>,
}

impl<'a> Around<'a> {
    /// Every component is asked, each frame: one with no copies costs a look.
    fn user(&mut self, part: &'a PartLink, l: &'a LinkedPart) {
        if !l.interface_uses.is_empty() && !self.users.iter().any(|(_, u)| std::ptr::eq(*u, l)) {
            self.users.push((part, l));
        }
    }
}

/// The items of the parts under `list` that offer any, each part's placement
/// from `at`, `way` the tree's names down to it and `path` its components';
/// `shows` says whether the part at a path does.
fn walk_inner<'a>(
    list: &'a [InnerComponent],
    parts: &'a BTreeMap<String, LinkedPart>,
    at: Placement,
    (way, path): (&str, &[ObjectName]),
    shows: &dyn Fn(&[ObjectName]) -> bool,
    out: &mut Around<'a>,
) {
    for i in list {
        let Some(l) = parts.get(&i.part.key()) else {
            continue;
        };
        let at = at.then(&i.placement);
        let key = format!("{way}/{}", i.name);
        let path = [path, std::slice::from_ref(&i.name)].concat();
        out.user(&i.part, l);
        match &i.sub {
            Some(sub) => walk_inner(sub, &l.parts, at, (&key, &path), shows, out),
            None if l.interface.is_empty() => {}
            None => push(&i.part, l, at, (&key, shows(&path)), &i.display_name(), out),
        }
    }
}

fn push(
    part: &PartLink,
    l: &LinkedPart,
    at: Placement,
    (way, shows): (&str, bool),
    component: &str,
    out: &mut Around<'_>,
) {
    out.offered.extend(l.interface.iter().map(|row| Offered {
        key: format!("{way}#{}", row.id),
        source: InterfaceSource {
            uid: part.uid.clone(),
            path: part.path.clone(),
            label: part.label.clone(),
            configuration: part.configuration,
        },
        row: row.clone(),
        component: component.to_owned(),
        placement: at,
        shows,
        used: None,
        item: None,
        way_back: None,
    }));
}

/// Which bodies of a sub-assembly's mesh do not show, in the mesh's order.
struct HiddenInside(Vec<bool>);

impl HiddenInside {
    /// Whether nothing shows of the part at `path` in `c`; a part with no
    /// bodies has nothing hidden.
    fn all_of(&self, c: &Component, path: &[ObjectName]) -> bool {
        let item = HiddenItem {
            path: path.to_vec(),
            body: None,
        };
        cad_core::assembly::item_bodies(c, &item)
            .and_then(|range| self.0.get(range))
            .is_some_and(|bodies| !bodies.is_empty() && bodies.iter().all(|h| *h))
    }
}

/// What does not show inside the sub-assembly `c`, as it is drawn: hidden in
/// this use of it, or by its display state. None where nothing is, or its mesh
/// is not here yet.
fn hidden_inside(
    v: &crate::assembly_edit::AssemblyView,
    showing: &cad_core::display_states::DisplayState,
    c: &Component,
) -> Option<HiddenInside> {
    let (hides, _) = crate::assembly_state::component_drawn(showing, &v.linked, c);
    if hides.is_empty() {
        return None;
    }
    let mesh = v.meshes.get(&crate::assembly_edit::mesh_key(c))?;
    let hidden = |b: &Option<ObjectName>| b.as_ref().is_some_and(|b| hides.contains(b));
    Some(HiddenInside(
        mesh.result.bodies.iter().map(|b| hidden(&b.body)).collect(),
    ))
}

/// Whether any part among `parts`, at any depth, offers something: false in
/// nearly every assembly, and then no component is walked.
fn any_offers(parts: &BTreeMap<String, LinkedPart>) -> bool {
    parts
        .values()
        .any(|l| !l.interface.is_empty() || any_offers(&l.parts))
}

/// Pairs each copy in `uses` with the offered item it is of: the same item of
/// the same part, the nearest where the part is there more than once.
fn pair(offers: &mut [Offered], uses: &[InterfaceUse]) {
    for u in uses {
        let far = |o: &Offered| {
            o.placement
                .translation()
                .distance(u.from.placement.translation())
                + o.placement
                    .rotation()
                    .angle_between(u.from.placement.rotation())
        };
        let nearest = offers
            .iter_mut()
            .filter(|o| {
                o.used.is_none() && o.row.id == u.from.item.id && o.source.same(&u.from.source)
            })
            .min_by(|a, b| far(a).total_cmp(&far(b)));
        if let Some(o) = nearest {
            o.used = Some(u.object.clone());
        }
    }
}

/// The part's copies of other parts' items.
pub fn uses(d: &OpenDocument) -> &[InterfaceUse] {
    d.state
        .part
        .as_ref()
        .map_or(&[][..], |p| p.interface.uses.as_slice())
}

/// The part `d` as another part's copy of an item of it names it.
pub(super) fn identity(d: &OpenDocument) -> InterfaceSource {
    InterfaceSource {
        uid: d.state.uid.clone(),
        path: d.state.path.clone(),
        label: d.state.label.clone(),
        configuration: None,
    }
}

/// Its own sketches, planes, axes and points other parts may use.
pub fn offers(d: &OpenDocument) -> &[ObjectName] {
    d.state
        .part
        .as_ref()
        .map_or(&[][..], |p| p.interface.offers.as_slice())
}

/// The copy `name` is, where it is one.
pub fn copy_of<'a>(d: &'a OpenDocument, name: &ObjectName) -> Option<&'a InterfaceUse> {
    d.state.part.as_ref()?.interface.use_of(name)
}

/// What the other parts of the assembly offer the part edited in it.
pub fn offered(d: &OpenDocument) -> &[Offered] {
    d.context.as_ref().map_or(&[][..], |c| c.offered.as_slice())
}

/// Those drawn and picked in the view: not yet used (a copy is the part's
/// own, drawn as its own are) and free to be, of the parts that show, while the
/// banner shows them.
pub fn in_view(d: &OpenDocument) -> impl Iterator<Item = &Offered> {
    let shown = d.context.as_ref().is_some_and(|c| c.interfaces);
    offered(d).iter().filter(move |o| {
        shown && o.shows && o.used.is_none() && o.way_back.is_none() && o.item.is_some()
    })
}

/// The sketches among them an open sketch snaps to, dimensions to and relates
/// to, as it does the part's own.
pub(crate) fn to_snap_to(d: &OpenDocument) -> Vec<pi::UseItem> {
    in_view(d)
        .filter(|o| o.row.kind.is_sketch())
        .filter_map(|o| o.to_use(None, true))
        .collect()
}

/// The part's copies of others' planes, axes and points that the view shows,
/// each with the line it is picked by. They stay drawn and picked in an open
/// sketch, where the part's own made ones are not, as they were before they
/// were copied: a second dimension to one is made as the first was.
fn copies_drawn(d: &OpenDocument, upp: f64) -> Vec<(ObjectName, Vec<DVec3>)> {
    let Some(part) = d.state.part.as_ref().filter(|_| d.references) else {
        return vec![];
    };
    let ours = |name: &ObjectName| part.interface.use_of(name).is_some();
    let bounds = d.plane_fit_bounds();
    let planes = part
        .planes
        .iter()
        .filter(|p| ours(&p.name) && d.plane_drawn(&p.name))
        .map(|p| {
            let [a, b, c, e] = d.plane_quad_in(p, bounds);
            (p.name.clone(), vec![a, b, c, e, a])
        });
    let axes = part
        .axes
        .iter()
        .filter(|a| ours(&a.name) && crate::refgeom_view::drawn(d, &a.name))
        .filter_map(|a| {
            let line = crate::refgeom_view::drawn_line(d, &a.name, upp)?;
            Some((a.name.clone(), line.to_vec()))
        });
    let points = part
        .points
        .iter()
        .filter(|p| ours(&p.name) && crate::refgeom_view::drawn(d, &p.name))
        .map(|p| (p.name.clone(), vec![DVec3::from_array(p.at); 2]));
    planes.chain(axes).chain(points).collect()
}

/// How far the pointer is from the line through `points` as the view shows it,
/// pixels.
fn distance(view: &cad_render::camera::Projector, points: &[DVec3], x: f64, y: f64) -> Option<f64> {
    let on: Vec<_> = points.iter().map(|p| view.project(*p)).collect();
    on.windows(2)
        .filter_map(|s| {
            let (a, b) = (s[0]?, s[1]?);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx * dx + dy * dy;
            let t = match len > 0.0 {
                true => (((x - a.0) * dx + (y - a.1) * dy) / len).clamp(0.0, 1.0),
                false => 0.0,
            };
            Some((a.0 + t * dx - x).hypot(a.1 + t * dy - y))
        })
        .min_by(f64::total_cmp)
}

/// The offered items a sketch's step refers to: they come in with it.
pub(crate) fn imports_of(d: &OpenDocument, ops: &[SketchOp]) -> Vec<pi::UseItem> {
    let named: BTreeSet<&ObjectName> = ops
        .iter()
        .filter_map(|op| match op {
            SketchOp::AddExternal { object, .. }
            | SketchOp::Project { object, .. }
            | SketchOp::Intersect { object, .. }
            | SketchOp::Pierce { object, .. } => Some(object),
            _ => None,
        })
        .filter(|o| is_offered(o))
        .collect();
    if named.is_empty() {
        return vec![];
    }
    offered(d)
        .iter()
        .filter(|o| named.contains(&o.name()))
        .filter_map(|o| o.to_use(None, true))
        .collect()
}

/// Whether the tool open, or a sketch waiting for its plane, takes `kind`.
fn wanted(d: &OpenDocument, kind: InterfaceKind) -> bool {
    match (&d.mode, d.feature_tool.is_some()) {
        (Mode::Picking { .. }, _) => kind == InterfaceKind::Plane,
        (Mode::Model, true) => {
            use cad_tools::Kind;
            let takes = d.view_takes();
            let any = |kinds: &[Kind]| kinds.iter().any(|k| takes.looks_for(*k));
            match kind {
                InterfaceKind::Sketch | InterfaceKind::SpaceSketch => {
                    any(&[Kind::Sketch, Kind::Curve])
                }
                InterfaceKind::Plane => any(&[Kind::Plane]),
                InterfaceKind::Axis => any(&[Kind::Axis]),
                InterfaceKind::Point => any(&[Kind::Point]),
                // from its row or its menu, before the tool starts
                InterfaceKind::Surface => false,
            }
        }
        _ => false,
    }
}

/// Whether the tool open takes a curve of a sketch and not the sketch whole:
/// what a click on an offered sketch is then a pick of.
fn wants_a_curve(d: &OpenDocument) -> bool {
    use cad_tools::Kind;
    let takes = d.view_takes();
    d.feature_tool.is_some() && takes.looks_for(Kind::Curve) && !takes.looks_for(Kind::Sketch)
}

/// Copies made while a sketch or a tool is open: what came back.
pub(crate) struct Imported {
    doc: DocId,
    tree: DocumentState,
    /// What each was offered as, and the copy.
    copies: Vec<(ObjectName, ObjectName)>,
    /// The copies that are sketches, as the document keeps its own.
    sketches: Vec<(ObjectName, SketchState, [DVec3; 4])>,
    /// The sketch's step that brought them in.
    step: Option<(psketch::ApplyResult, AfterApply)>,
    /// Picked for the tool that waits for it, once it is in.
    pick: Option<Pick>,
    /// Copies the step's Undo took out.
    out: Vec<ObjectName>,
    /// The step it came in inside is open for the sketch that goes on it.
    begun: bool,
}

/// An item to bring in, and what is picked of it once it is in.
#[derive(Clone, Debug)]
pub struct BringIn {
    item: pi::UseItem,
    pick: Option<Pick>,
    /// [`AppState::part_sources`].
    parts: Vec<PartSources>,
}

impl PartialEq for BringIn {
    fn eq(&self, other: &Self) -> bool {
        self.item.name == other.item.name
    }
}

impl BringIn {
    /// Asks the engine for it, the step `begin` opened first; `for_sketch`:
    /// that step is the new sketch's, which goes on it.
    pub(crate) fn ask(
        self,
        k: &cad_kernel::KernelClient,
        doc: DocId,
        begin: Option<cad_words::StepName>,
        for_sketch: bool,
    ) -> KernelReply {
        let names = vec![self.item.name.clone()];
        let got = block(async {
            if let Some(label) = begin {
                k.transaction_begin(doc, label).await?;
            }
            let used = k
                .interface_use(pi::UseParams {
                    doc,
                    items: vec![self.item],
                    parts: self.parts,
                })
                .await;
            if used.is_err() && for_sketch {
                let _ = k.transaction_abort(doc).await;
            }
            read_imported(k, doc, &names, used?.objects, None, self.pick).await
        });
        match got {
            Ok(got) => KernelReply::Imported(Box::new(Imported {
                begun: for_sketch,
                ..got
            })),
            Err(e) => replied(doc, words::USE_IN_THIS_PART, Err(e)),
        }
    }
}

/// What a step of a sketch brings in of other parts, and, undoing or redoing
/// one, the copies that go and come back with it.
#[derive(Default)]
pub(crate) struct Brings {
    items: Vec<pi::UseItem>,
    out: Vec<ObjectName>,
    back: Vec<ObjectName>,
}

impl Brings {
    pub(crate) fn any(&self) -> bool {
        !(self.items.is_empty() && self.out.is_empty() && self.back.is_empty())
    }

    /// The offered item `name` alone.
    pub(crate) fn one(d: &OpenDocument, name: &ObjectName) -> Self {
        Self {
            items: offered(d)
                .iter()
                .filter(|o| &o.name() == name)
                .filter_map(|o| o.to_use(None, true))
                .collect(),
            ..Self::default()
        }
    }

    /// What `ops`, the open sketch's next step, bring in.
    pub(crate) fn of(d: &mut OpenDocument, ops: &[SketchOp]) -> Self {
        let mut brings = Self {
            items: imports_of(d, ops),
            ..Self::default()
        };
        let has: BTreeSet<ObjectName> = uses(d).iter().map(|u| u.object.clone()).collect();
        if matches!(ops, [SketchOp::Restore { .. }])
            && let Some(e) = d.editor.as_mut()
        {
            let (there, gone) = e.history.copies_at(&e.model.state);
            brings.back = there.into_iter().filter(|n| !has.contains(n)).collect();
            brings.out = gone.into_iter().filter(|n| has.contains(n)).collect();
        }
        brings
    }
}

/// What of a copy a tool waiting takes.
#[derive(Clone, Debug)]
enum Pick {
    Whole,
    /// A curve of the sketch.
    Curve(ElementName),
}

/// The part's tree and the new copies' curves, after `made`.
async fn read_imported(
    k: &cad_kernel::KernelClient,
    doc: DocId,
    items: &[ObjectName],
    made: Vec<ObjectName>,
    step: Option<(psketch::ApplyResult, AfterApply)>,
    pick: Option<Pick>,
) -> Result<Imported, cad_kernel::KernelError> {
    let tree = k.doc_tree(doc).await?;
    let sketches = k
        .sketch_states(doc, vec![])
        .await?
        .sketches
        .into_iter()
        .filter(|s| made.contains(&s.sketch))
        .filter_map(|s| {
            let at = s.placement?;
            let frame = [at.origin, at.x_axis, at.y_axis, at.normal].map(DVec3::from_array);
            Some((s.sketch, s.state?, frame))
        })
        .collect();
    Ok(Imported {
        doc,
        tree,
        copies: items.iter().cloned().zip(made).collect(),
        sketches,
        step,
        pick,
        out: vec![],
        begun: false,
    })
}

/// How the copy `u` stands; none outside an assembly.
pub fn state_of(d: &OpenDocument, u: &InterfaceUse) -> Option<CopyState> {
    d.context.as_ref()?;
    let Some(o) = offered(d)
        .iter()
        .find(|o| o.used.as_ref() == Some(&u.object))
    else {
        return Some(CopyState::Gone);
    };
    Some(if o.row.key != u.from.item.key {
        CopyState::Changed
    } else if !o.placement.near(&u.from.placement, NEAR) {
        CopyState::Moved
    } else {
        CopyState::Current
    })
}

/// Why the copy `u` cannot be brought up to date: its part uses this one. None
/// where it can, or outside an assembly that has the part.
pub fn update_refusal(d: &OpenDocument, u: &InterfaceUse) -> Option<cad_words::Text> {
    offered(d)
        .iter()
        .find(|o| o.used.as_ref() == Some(&u.object))?
        .refused()
}

/// Why `name` cannot be edited: a copy is changed in the part it is from.
pub fn refusal(d: &OpenDocument, name: &ObjectName) -> Option<cad_words::Text> {
    let u = copy_of(d, name)?;
    Some(words::label_is_from_part(
        &d.label_of(name),
        &u.from.source.label,
    ))
}

/// What `name` is as an item of an interface; none where it can be none: a solid,
/// a feature that made no surface, the part's own planes, axes and origin, which every part has,
/// and Free mode's Curves.
pub fn kind_of(d: &OpenDocument, name: &ObjectName) -> Option<InterfaceKind> {
    use crate::refgeom_view as refs;
    if let Some(p) = d.plane_of(name) {
        return p.standard.is_none().then_some(InterfaceKind::Plane);
    }
    if refs::is_axis(d, name) {
        return (!refs::is_standard_axis(d, name)).then_some(InterfaceKind::Axis);
    }
    if refs::is_point(d, name) {
        return refs::made_points(d)
            .any(|p| &p.name == name)
            .then_some(InterfaceKind::Point);
    }
    if !d.is_sketch(name) || d.free_curves() == Some(name) {
        return surface_body(d, name).map(|_| InterfaceKind::Surface);
    }
    let space = d.sketches.get(name).is_some_and(|(s, _)| s.space.is_some());
    Some(match space {
        true => InterfaceKind::SpaceSketch,
        false => InterfaceKind::Sketch,
    })
}

/// The surface body `name` is: by its lasting id, or as it is selected.
fn surface_body<'a>(d: &'a OpenDocument, name: &ObjectName) -> Option<&'a cad_core::Body> {
    d.body_by_id(name)
        .or_else(|| d.body_by_name(name))
        .filter(|b| b.kind == cad_core::document::BodyKind::Surface)
}

/// What the item `name` of the part's own is called: a surface as its body is.
pub fn label_of(d: &OpenDocument, name: &ObjectName) -> String {
    match kind_of(d, name) {
        Some(InterfaceKind::Surface) => surface_body(d, name).map(|b| b.label.clone()),
        _ => None,
    }
    .unwrap_or_else(|| d.label_of(name))
}

/// Whether `name` is of the part's own that it may offer: not a copy.
fn offerable(d: &OpenDocument, name: &ObjectName) -> bool {
    d.state.part.is_some()
        && d.state.algo.is_none()
        && copy_of(d, name).is_none()
        && kind_of(d, name).is_some()
}

/// `item` greyed where there is a reason it waits, which its tooltip says.
fn greyed(mut item: MenuItem, why: Option<cad_words::Text>) -> MenuItem {
    if let Some(why) = why {
        item.enabled = false;
        item.note = Some(why.to_string());
    }
    item
}

/// What the menu of a sketch, plane, axis or point, in the tree or the view, offers of the
/// interface: in it or out of it; a copy, brought up to date or made the
/// part's own.
pub fn menu(d: &OpenDocument, name: &ObjectName) -> Vec<MenuEntry> {
    // of several selected, every one it can be done to
    let picked: Vec<&ObjectName> = d
        .selection
        .items
        .iter()
        .filter(|i| i.element.is_none())
        .map(|i| &i.object)
        .collect();
    let all = |takes: &dyn Fn(&ObjectName) -> bool| -> Value {
        let names: Vec<String> = match picked.contains(&name) {
            true => picked
                .iter()
                .filter(|n| takes(n))
                .map(|n| n.to_string())
                .collect(),
            false => vec![name.to_string()],
        };
        json!({ "objects": names })
    };
    if let Some(u) = copy_of(d, name) {
        let one = json!({ "object": name.to_string() });
        let mut out: Vec<MenuEntry> = vec![];
        let update = match state_of(d, u) {
            Some(CopyState::Changed) => Some(MenuItem::new(
                words::UPDATE.text(),
                "rebuild",
                "interface.update",
                one,
            )),
            Some(CopyState::Moved) => Some(
                MenuItem::new(
                    words::MOVE_TO_ASSEMBLY_POSITION.text(),
                    "rebuild",
                    "interface.update",
                    json!({ "object": name.to_string(), "position": true }),
                )
                .no_keys(),
            ),
            _ => None,
        };
        out.extend(update.map(|i| greyed(i, update_refusal(d, u)).into()));
        out.push(
            MenuItem::new(
                words::BREAK_LINK.text(),
                "link",
                "interface.break_link",
                all(&|n| copy_of(d, n).is_some()),
            )
            .into(),
        );
        return out;
    }
    if offers(d).contains(name) {
        return vec![
            MenuItem::new(
                words::REMOVE_FROM_INTERFACE.text(),
                "minus",
                "interface.remove",
                all(&|n| offers(d).contains(n)),
            )
            .into(),
        ];
    }
    if offerable(d, name) {
        return vec![
            MenuItem::new(
                words::ADD_TO_INTERFACE.text(),
                "link",
                "interface.add",
                all(&|n| offerable(d, n) && !offers(d).contains(n)),
            )
            .into(),
        ];
    }
    vec![]
}

impl AppState {
    pub(crate) fn interface_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            // {"objects"?}: sketches, planes, axes and points, those selected
            // without it
            "interface.add" => self.offer(args, true),
            "interface.remove" => self.offer(args, false),
            // {"item"}: `Offered::key`, a copy of it put in the part
            "interface.use" => self.use_offered(args),
            // {"object"?, "position"?}: the copy as the part it is from has it
            // now, where the copy is; `position`, where that part is
            "interface.update" => self.update_copy(args),
            // {"object"?}: the copy the part's own
            "interface.break_link" => self.break_link(args),
            "interface.update_moved" => self.update_moved(args),
            // {"on"?}: what the other parts offer drawn, or not
            "part.show_interfaces" => {
                let on = args.get("on").and_then(Value::as_bool);
                match self.active_mut().and_then(|d| d.context.as_mut()) {
                    Some(c) => {
                        c.interfaces = on.unwrap_or(!c.interfaces);
                        c.lit = None;
                        Ok(())
                    }
                    None => Err(words::EDIT_A_PART_IN_THE_CONTEXT.into()),
                }
            }
            _ => return None,
        };
        Some(r)
    }

    /// The part showing, where its interface can be changed now.
    fn interface_part(&mut self) -> Result<DocId, cad_words::Text> {
        let d = self
            .active()
            .filter(|d| d.state.part.is_some())
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.state.algo.is_some() {
            return Err(words::ONLY_A_PART_HAS_AN_INTERFACE.into());
        }
        if d.feature_tool.is_some() || !matches!(d.mode, Mode::Model) {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let doc = d.id;
        self.interface_changes(doc)
    }

    /// `doc`, where Imbrex lets it be changed.
    fn interface_changes(&mut self, doc: DocId) -> Result<DocId, cad_words::Text> {
        match self.pdm_refuse_change(doc) {
            Some(why) => Err(why),
            None => Ok(doc),
        }
    }

    fn offer(&mut self, args: &Value, on: bool) -> Result<(), cad_words::Text> {
        let doc = self.interface_part()?;
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let named: Vec<ObjectName> = match args.get("objects").and_then(Value::as_array) {
            Some(l) => l
                .iter()
                .filter_map(Value::as_str)
                .map(ObjectName::from)
                .collect(),
            None => {
                let whole: BTreeSet<ObjectName> =
                    d.selection.items.iter().map(|i| i.object.clone()).collect();
                whole.into_iter().collect()
            }
        };
        let objects: Vec<ObjectName> = named
            .into_iter()
            // a surface is offered by its lasting id, whatever changed it last
            .map(|n| match kind_of(d, &n) {
                Some(InterfaceKind::Surface) => surface_body(d, &n).map_or(n, |b| b.id.clone()),
                _ => n,
            })
            .filter(|n| match on {
                true => offerable(d, n),
                false => offers(d).contains(n),
            })
            .collect();
        if objects.is_empty() {
            return Err(match on {
                true => words::SELECT_A_SKETCH_PLANE_AXIS_OR_POINT.into(),
                false => words::SELECT_AN_ITEM_OF_THE_INTERFACE.into(),
            });
        }
        let what = match on {
            true => words::ADD_TO_INTERFACE,
            false => words::REMOVE_FROM_INTERFACE,
        };
        self.worker.submit_as(Task::Background, move |k| {
            replied(
                doc,
                what,
                block(k.interface_offer(pi::OfferParams { doc, objects, on })),
            )
        });
        Ok(())
    }

    /// {"item", "pick"?, "element"?}: with a sketch or a tool open too, the copy
    /// then picked for the tool where `pick`, `element` the curve of it.
    fn use_offered(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let key = args.get("item").and_then(Value::as_str).unwrap_or_default();
        let element = args.get("element").and_then(Value::as_str);
        let pick = (args.get("pick").and_then(Value::as_bool) == Some(true))
            .then(|| element.map_or(Pick::Whole, |e| Pick::Curve(ElementName(e.to_owned()))));
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let o = offered(d)
            .iter()
            .find(|o| o.key == key)
            .cloned()
            .ok_or(cad_words::Text::from(words::THAT_ITEM_IS_GONE))?;
        if o.used.is_some() {
            return Err(words::THIS_PART_USES_IT_ALREADY.into());
        }
        if let Some(why) = o.refused() {
            return Err(why);
        }
        let busy = d.feature_tool.is_some() || !matches!(d.mode, Mode::Model);
        if !busy {
            let doc = self.interface_part()?;
            return self.take(doc, vec![(o, None)], true);
        }
        let doc = d.id;
        self.interface_changes(doc)?;
        let item = o
            .to_use(None, true)
            .ok_or(cad_words::Text::from(words::STILL_READING_IT))?;
        let parts = self.part_sources(doc);
        let Some(d) = self.active_mut() else {
            return Ok(());
        };
        let item = BringIn { item, pick, parts };
        if let Some(t) = d.feature_tool.as_mut() {
            t.bring_in(item);
            self.flush_feature();
        } else if let Some(e) = d
            .editor
            .as_mut()
            .filter(|_| matches!(d.mode, Mode::Sketch(_)))
        {
            e.bring_in(o.name(), words::USE_IN_THIS_PART);
            self.after_sketch_input();
        } else {
            let begin = Some(cad_words::ui::app_state::NEW_SKETCH.into());
            self.worker
                .submit_as(Task::Background, move |k| item.ask(k, doc, begin, true));
        }
        Ok(())
    }

    /// A step of the open sketch that refers to what other parts offer: the
    /// copies made and the step applied to them, one step of Undo.
    pub(crate) fn apply_importing(
        &mut self,
        doc: DocId,
        sketch: ObjectName,
        name: cad_words::StepName,
        ops: Vec<SketchOp>,
        then: AfterApply,
        Brings { items, out, back }: Brings,
    ) {
        let parts = self.part_sources(doc);
        self.worker.submit_as(Task::Background, move |k| {
            let names: Vec<ObjectName> = items.iter().map(|i| i.name.clone()).collect();
            let gone = out.clone();
            let kept = then.clone();
            let got = block(async {
                let got = k
                    .interface_apply(pi::ApplyParams {
                        items,
                        parts,
                        out,
                        back,
                        step: psketch::ApplyParams {
                            doc,
                            sketch,
                            name: name.clone(),
                            ops,
                            scope: Default::default(),
                        },
                    })
                    .await?;
                let step = Some((got.step, kept));
                let read = read_imported(k, doc, &names, got.objects, step, None).await?;
                Ok::<_, cad_kernel::KernelError>(Imported { out: gone, ..read })
            });
            match got {
                Ok(got) => KernelReply::Imported(Box::new(got)),
                Err(e) => KernelReply::SketchApplyFailed {
                    doc,
                    name,
                    message: crate::app_state::human_text(&e),
                    detail: e.detail(),
                    then,
                },
            }
        });
    }

    pub(crate) fn take_imported(&mut self, got: Imported) {
        let Imported {
            doc,
            tree,
            copies,
            sketches,
            step,
            pick,
            out,
            begun,
        } = got;
        let Some(d) = self.doc_mut(doc) else { return };
        d.take_tree(tree);
        // a plane's copy is as big as the plane it is of
        let sizes: Vec<(ObjectName, [f64; 4])> = d
            .context
            .iter()
            .flat_map(|c| &c.offered)
            .filter_map(|o| {
                let was = o.name();
                let (_, now) = copies.iter().find(|(w, _)| *w == was)?;
                Some((
                    now.clone(),
                    o.row.size.filter(crate::app_state::plane_size::sound)?,
                ))
            })
            .collect();
        d.plane_rects.extend(sizes);
        for (name, state, frame) in sketches {
            d.regions.insert(
                name.clone(),
                cad_sketch::regions::Regions::find_offered(&state),
            );
            // no key: the next look at the model asks for it again
            d.sketch_keys.remove(&name);
            d.sketches.insert(name, (state, frame));
        }
        d.sketches.retain(|n, _| !out.contains(n));
        // its row goes from under the pointer, which nothing says has left it
        if let Some(x) = d.context.as_mut() {
            x.lit = None;
        }
        if d.hover.as_ref().is_some_and(|h| out.contains(h)) {
            d.hover = None;
        }
        d.sketches_came += 1;
        // now its own: what the sketch has of it goes on
        if let Some(c) = d.context.as_mut() {
            c.sketched
                .retain(|(n, ..)| !copies.iter().any(|(was, _)| was == n));
            c.sketches
                .retain(|n, _| !copies.iter().any(|(was, _)| was == n));
        }
        if let Some(e) = d.editor.as_mut() {
            for (was, now) in &copies {
                e.underlay_is_now(was, now);
            }
            if let Some((step, then)) = step {
                e.history.bring(copies.iter().map(|(_, now)| now.clone()));
                e.applied(step.state, &step.new_geometry, &step.new_constraints, then);
            }
        }
        for i in d.selection.items.iter_mut() {
            if let Some((_, now)) = copies.iter().find(|(was, _)| *was == i.object) {
                i.object = now.clone();
            }
        }
        d.prune_selection();
        d.sync_session();
        // no new sketch waits for its plane any more
        if begun && !matches!(d.mode, Mode::Picking { .. }) {
            self.end_step(doc, false);
            return;
        }
        d.step_begun = begun;
        if let (Some(pick), Some((_, now))) = (pick, copies.first()) {
            let args = match pick {
                Pick::Whole => json!({ "object": now.to_string() }),
                Pick::Curve(e) => json!({ "object": now.to_string(), "element": e.as_str() }),
            };
            self.run("selection.set", args);
        }
        // the sketch opened in the step it came in inside; else the sketch
        // edited is on it now, or it was no plane to sketch on
        if let Some(d) = self.doc_mut(doc)
            && std::mem::take(&mut d.step_begun)
        {
            let kept = !matches!(d.mode, Mode::Picking { .. });
            self.end_step(doc, kept);
        }
    }

    /// Ends the step an item came in inside, kept or taken back.
    fn end_step(&mut self, doc: DocId, kept: bool) {
        self.worker.submit_as(Task::Background, move |k| {
            let got = block(async {
                match kept {
                    true => k.transaction_commit(doc).await?,
                    false => k.transaction_abort(doc).await?,
                }
                k.doc_tree(doc).await
            });
            replied(doc, words::USE_IN_THIS_PART, got)
        });
    }

    /// One copy brought up to date where it is; `position`: it and every other
    /// copy from the same place put where their part is now, so that they stay
    /// together.
    fn update_copy(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let doc = self.interface_part()?;
        let copy = self.copy_named(args)?;
        let there = args.get("position").and_then(Value::as_bool) == Some(true);
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let of = |copy: &ObjectName| {
            offered(d)
                .iter()
                .find(|o| o.used.as_ref() == Some(copy))
                .cloned()
        };
        let one = of(&copy).ok_or(cad_words::Text::from(words::UPDATE_IT_IN_AN_ASSEMBLY))?;
        if let Some(why) = one.refused() {
            return Err(why);
        }
        let from = copy_of(d, &copy).map(|u| u.from.clone());
        let mut all = vec![(one, Some(copy.clone()))];
        if there && let Some(from) = from {
            all.extend(
                uses(d)
                    .iter()
                    .filter(|u| u.object != copy)
                    .filter(|u| {
                        u.from.source.same(&from.source)
                            && u.from.placement.near(&from.placement, NEAR)
                    })
                    .filter_map(|u| Some((of(&u.object)?, Some(u.object.clone())))),
            );
        }
        self.take(doc, all, there)
    }

    /// Items sent to the part `doc`, each into its copy or a new one, one step
    /// of Undo; `there`: where their part is now, not where the copies are.
    fn take(
        &mut self,
        doc: DocId,
        items: Vec<(Offered, Option<ObjectName>)>,
        there: bool,
    ) -> Result<(), cad_words::Text> {
        let Some((first, into)) = items.first() else {
            return Ok(());
        };
        let what = match into {
            Some(_) => words::UPDATE,
            None => words::USE_IN_THIS_PART,
        };
        let task = Task::named(words::adding_label(&first.row.label).to_string());
        let items = items
            .into_iter()
            .map(|(o, object)| o.to_use(object, there))
            .collect::<Option<Vec<_>>>()
            .ok_or(cad_words::Text::from(words::STILL_READING_IT))?;
        let parts = self.part_sources(doc);
        self.worker.submit_as(task, move |k| {
            let got = block(async {
                k.interface_use(pi::UseParams { doc, items, parts }).await?;
                k.doc_tree(doc).await
            });
            replied(doc, what, got)
        });
        Ok(())
    }

    fn break_link(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let doc = self.interface_part()?;
        let objects = self.copies_named(args)?;
        self.worker.submit_as(Task::Background, move |k| {
            replied(
                doc,
                words::BREAK_LINK,
                block(k.interface_break(pi::BreakParams { doc, objects })),
            )
        });
        Ok(())
    }

    /// The copies `{"objects"}` names, or those selected.
    fn copies_named(&self, args: &Value) -> Result<Vec<ObjectName>, cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let named: BTreeSet<ObjectName> = match args.get("objects").and_then(Value::as_array) {
            Some(l) => l
                .iter()
                .filter_map(Value::as_str)
                .map(ObjectName::from)
                .collect(),
            None => d.selection.items.iter().map(|i| i.object.clone()).collect(),
        };
        let copies: Vec<ObjectName> = named
            .into_iter()
            .filter(|n| copy_of(d, n).is_some())
            .collect();
        match copies.is_empty() {
            true => Err(words::SELECT_AN_ITEM_FROM_ANOTHER_PART.into()),
            false => Ok(copies),
        }
    }

    /// The copy `{"object"}` names, or the one selected.
    fn copy_named(&self, args: &Value) -> Result<ObjectName, cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        args.get("object")
            .and_then(Value::as_str)
            .map(ObjectName::from)
            .or_else(|| d.selection.items.first().map(|i| i.object.clone()))
            .filter(|n| copy_of(d, n).is_some())
            .ok_or(cad_words::Text::from(
                words::SELECT_AN_ITEM_FROM_ANOTHER_PART,
            ))
    }

    /// What the parts round document `i`, edited in an assembly, offer it, as
    /// the assembly has them now; what is not known yet of those is asked for.
    pub(crate) fn sync_interfaces(&mut self, i: usize) {
        let Some(ctx) = self.documents[i].context.as_ref() else {
            return;
        };
        let assembly = ctx.assembly;
        let d = &self.documents[i];
        let mut around = Around::default();
        if d.state.part.is_some()
            && d.state.algo.is_none()
            && let Some(a_doc) = self.doc(assembly)
            && let Some(a) = a_doc.state.assembly.as_ref()
            && any_offers(&a.parts)
            && let Some(into) = ctx.placement(a)
        {
            let into = into.inverse();
            let v = a_doc.assembly.as_ref();
            let showing = a_doc.display.resolve(a_doc.showing);
            for c in a.components.iter().filter(|c| !c.out() && !c.part.missing) {
                let Some(l) = a.parts.get(&c.part.key()) else {
                    continue;
                };
                let at = into.then(&c.placement);
                let key = c.name.to_string();
                let shows = v.is_none_or(|v| v.shows(a, &c.name));
                around.user(&c.part, l);
                match &c.sub {
                    Some(sub) if any_offers(&l.parts) => {
                        let inside = v
                            .filter(|_| shows)
                            .and_then(|v| hidden_inside(v, showing, c));
                        let part_shows = |path: &[ObjectName]| {
                            shows && inside.as_ref().is_none_or(|h| !h.all_of(c, path))
                        };
                        walk_inner(sub, &l.parts, at, (&key, &[]), &part_shows, &mut around);
                    }
                    Some(_) => {}
                    None => push(
                        &c.part,
                        l,
                        at,
                        (&key, shows),
                        &c.display_name(),
                        &mut around,
                    ),
                }
            }
            // never its own, another use of it neither
            around
                .offered
                .retain(|o| match (&o.source.uid, &d.state.uid) {
                    (Some(a), Some(b)) => a != b,
                    _ => o.source.path != d.state.path,
                });
            pair(&mut around.offered, uses(d));
            self.find_ways_back(d, &mut around);
        }
        let mut found = around.offered;
        // a plane of a part open here is as big as it is there now; the engine
        // knows only what was saved
        for o in found
            .iter_mut()
            .filter(|o| o.row.kind == InterfaceKind::Plane)
        {
            if let Some(size) = self.plane_size_there(&o.source, o.row.id) {
                o.row.size = size;
            }
        }
        let mut keys = vec![];
        for o in &mut found {
            o.item = self.interface_items.get(&o.row.key).cloned();
            if o.item.is_none() {
                keys.push(o.row.key.clone());
            }
        }
        let paired = uses(&self.documents[i])
            .iter()
            .map(|u| u.object.clone())
            .collect();
        if let Some(c) = self.documents[i].context.as_mut() {
            c.paired = paired;
            if c.lit
                .as_ref()
                .is_some_and(|k| !found.iter().any(|o| &o.key == k))
            {
                c.lit = None;
            }
            c.offered = found;
        }
        self.sync_offered_sketches(i);
        self.read_interface_items(assembly, &keys);
    }

    /// Says of each item offered to `d` whether its part already uses `d`.
    /// Every frame: where no part known uses `d`, as nearly always, nothing
    /// more than that is looked for.
    fn find_ways_back(&self, d: &OpenDocument, around: &mut Around<'_>) {
        let part = identity(d);
        let used = |uses: &[InterfaceUse]| uses.iter().any(|u| u.from.source.same_part(&part));
        if !around.users.iter().any(|(_, l)| used(&l.interface_uses))
            && !self.documents.iter().any(|o| used(uses(o)))
        {
            return;
        }
        let known = self.sources_among(around.users.iter().copied());
        let mut ways: Vec<(InterfaceSource, Option<Vec<String>>)> = vec![];
        for o in &mut around.offered {
            let found = ways.iter().find(|(s, _)| s.same_part(&o.source));
            o.way_back = match found {
                Some((_, way)) => way.clone(),
                None => {
                    let way = core_interface::way_back(&part, &o.source, |s| {
                        let of = known.iter().find(|p| p.part.same_part(s));
                        of.map_or_else(Vec::new, |p| p.from.clone())
                    });
                    ways.push((o.source.clone(), way.clone()));
                    way
                }
            };
        }
    }

    /// What each part open, and each among `linked`, parts of an assembly, has
    /// copies of: one open as it is now, saved or not.
    pub(super) fn sources_among<'a>(
        &self,
        linked: impl Iterator<Item = (&'a PartLink, &'a LinkedPart)>,
    ) -> Vec<PartSources> {
        let mut out: Vec<PartSources> = vec![];
        let mut add = |p: PartSources| {
            if !out.iter().any(|o| o.part.same_part(&p.part)) {
                out.push(p);
            }
        };
        let read = |d: &&OpenDocument| d.state.part.is_some() && d.opening.is_none() && !d.loading;
        for (link, l) in linked {
            let open = self
                .documents
                .iter()
                .filter(read)
                .find(|d| crate::assembly_state::is_linked(&d.state.path, &d.state.uid, link));
            let part = InterfaceSource {
                uid: link.uid.clone(),
                path: link.path.clone(),
                label: link.label.clone(),
                configuration: None,
            };
            add(PartSources::new(
                part,
                open.map_or(l.interface_uses.as_slice(), |d| uses(d)),
            ));
        }
        for d in self.documents.iter().filter(read) {
            add(PartSources::new(identity(d), uses(d)));
        }
        out
    }

    /// What the parts open have copies of, and those of the assembly `doc` is
    /// edited in: what the engine is told as it is asked for a copy, since it
    /// has neither.
    pub(super) fn part_sources(&self, doc: DocId) -> Vec<PartSources> {
        let assembly = self
            .doc(doc)
            .and_then(|d| Some(d.context.as_ref()?.assembly));
        self.sources_in(assembly.unwrap_or(doc))
    }

    /// How big the plane of lasting id `id` is drawn in the part `source`, none
    /// where it suits the part; None where the part is not open.
    fn plane_size_there(&self, source: &InterfaceSource, id: u64) -> Option<Option<[f64; 4]>> {
        let d = self.documents.iter().find(|d| {
            d.state.part.is_some()
                && match (&source.uid, &d.state.uid) {
                    (Some(a), Some(b)) => a == b,
                    _ => source.path.is_some() && source.path == d.state.path,
                }
        })?;
        let plane = d.all_planes().iter().find(|p| p.id == Some(id))?;
        Some(d.plane_rects.get(&plane.name).copied())
    }

    /// Asks the assembly's engine what the items `keys` name are, those not
    /// asked for before.
    pub(super) fn read_interface_items(&mut self, assembly: DocId, keys: &[String]) {
        let ask: Vec<String> = keys
            .iter()
            .filter(|k| !self.interface_items.contains_key(*k))
            .filter(|k| self.interface_asked.insert((*k).clone()))
            .cloned()
            .collect();
        if ask.is_empty() {
            return;
        }
        let was = self.worker.lane;
        self.worker.lane = crate::engines::engine_of(assembly);
        self.worker.submit_as(Task::Background, move |k| {
            let asked = ask.clone();
            match block(k.interface_read(pi::ReadParams {
                doc: assembly,
                keys: ask,
            })) {
                Ok(got) => KernelReply::InterfaceItems(got.items),
                Err(e) => {
                    log::warn!("{} interface items not read: {e}", asked.len());
                    KernelReply::InterfaceItems(vec![])
                }
            }
        });
        self.worker.lane = was;
    }

    /// The offered sketches drawn, as an open sketch takes them; it asks for
    /// what it snaps to again where they are not what they were.
    fn sync_offered_sketches(&mut self, i: usize) {
        let d = &self.documents[i];
        let now: Vec<(ObjectName, String, Placement)> = in_view(d)
            .filter(|o| o.row.kind.is_sketch())
            .map(|o| (o.name(), o.row.key.clone(), o.placement))
            .collect();
        if d.context.as_ref().is_none_or(|c| c.sketched == now) {
            return;
        }
        let sketches = in_view(d)
            .filter(|o| o.row.kind.is_sketch())
            .filter_map(|o| {
                let item = o.item.as_ref()?;
                let state = SketchState {
                    geometry: item.curves.clone(),
                    space: item.space_at(&o.placement),
                    ..SketchState::default()
                };
                // a 3D sketch is seen as the view looks (`relens`)
                let frame = match state.space.is_some() {
                    true => [DVec3::ZERO; 4],
                    false => o.frame()?,
                };
                Some((o.name(), (state, frame)))
            })
            .collect();
        let doc = d.id;
        let open = matches!(d.mode, Mode::Sketch(_)) && d.editor.is_some();
        if let Some(c) = self.documents[i].context.as_mut() {
            c.sketched = now;
            c.sketches = sketches;
        }
        if open {
            self.request_underlay(doc);
        }
    }

    pub(crate) fn take_interface_items(&mut self, items: Vec<pi::InterfaceItem>) {
        for item in items {
            self.interface_items
                .insert(item.row.key.clone(), Arc::new(item));
        }
    }

    /// The item under the pointer of those drawn in the view, `Offered::key`:
    /// a point, else a curve of a sketch, an axis or a plane's edge, the
    /// nearest.
    pub fn offered_at(&self, x: f64, y: f64, w: f64, h: f64) -> Option<String> {
        Some(self.offered_part_at(x, y, w, h)?.0)
    }

    /// What `interface.use` takes for a click there: the item, picked where a
    /// tool or a new sketch waits for one, the curve clicked where the tool
    /// takes curves.
    pub fn offered_click(&self, x: f64, y: f64, w: f64, h: f64) -> Option<Value> {
        let d = self.active()?;
        let (item, line) = self.offered_part_at(x, y, w, h)?;
        let waits = d.feature_tool.is_some() || matches!(d.mode, Mode::Picking { .. });
        let mut args = json!({ "item": item, "pick": waits });
        let sketch = offered(d)
            .iter()
            .any(|o| o.key == item && o.row.kind.is_sketch());
        if sketch && wants_a_curve(d) {
            args["element"] = json!(format!("Geo{line}"));
        }
        Some(args)
    }

    fn offered_part_at(&self, x: f64, y: f64, w: f64, h: f64) -> Option<(String, usize)> {
        let d = self.active()?;
        let free = d.feature_tool.is_none() && matches!(d.mode, Mode::Model);
        self.offered_among(x, y, w, h, &|o| free || wanted(d, o.row.kind))
            .map(|(_, key, i)| (key, i))
    }

    /// A plane whose edge is under the pointer, an axis or a point that another
    /// part offers or this one has a copy of, by the name an open sketch knows
    /// it by, and whether it is a point.
    pub(crate) fn theirs_at(&self, x: f64, y: f64, w: f64, h: f64) -> Option<(ObjectName, bool)> {
        let d = self.active()?;
        let offered = self
            .offered_among(x, y, w, h, &|o| !o.row.kind.is_sketch())
            .map(|(rank, key, _)| (rank, ObjectName(format!("{NAMED}{key}"))));
        let view = d.camera.projector(w, h);
        let copies = copies_drawn(d, d.camera.units_per_pixel(h))
            .into_iter()
            .filter_map(|(name, line)| {
                let far = distance(&view, &line, x, y).filter(|far| *far <= REACH)?;
                Some(((!crate::refgeom_view::is_point(d, &name), far), name))
            });
        copies
            .chain(offered)
            .min_by(|(a, _), (b, _)| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
            .map(|((line, _), name)| (name, !line))
    }

    /// An offered item's row clicked, `extend` adding it to what is selected:
    /// with a sketch open taken as the part's own row of its kind is, to select,
    /// relate to, dimension to or project; with a tool or a new sketch waiting
    /// for one, picked for it. False where nothing takes it.
    pub(crate) fn pick_offered_row(&mut self, key: &str, extend: bool) -> bool {
        let Some(d) = self.active() else { return false };
        let Some(o) = offered(d).iter().find(|o| o.key == key) else {
            return false;
        };
        if o.way_back.is_some() {
            // greyed: its tooltip says why
            return true;
        }
        let (name, kind) = (o.name(), o.row.kind);
        if matches!(d.mode, Mode::Sketch(_)) {
            if !self.pick_datum_row(&name, extend) {
                self.pick_sketch_whole(name, extend);
            }
            return true;
        }
        if !wanted(d, kind) {
            return false;
        }
        self.run("interface.use", json!({ "item": key, "pick": true }));
        true
    }

    fn offered_among(
        &self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        takes: &dyn Fn(&Offered) -> bool,
    ) -> Option<((bool, f64), String, usize)> {
        let d = self.active()?;
        in_view(d).next()?;
        let view = d.camera.projector(w, h);
        let upp = d.camera.units_per_pixel(h);
        let bounds = d.plane_fit_bounds();
        // how far, a point nearer than any line
        let mut best: Option<((bool, f64), &str, usize)> = None;
        for o in in_view(d).filter(|o| takes(o)) {
            let line = o.row.kind != InterfaceKind::Point;
            for (i, points) in crate::viewport_scene::offered_lines(d, o, bounds, upp) {
                if let Some(far) = distance(&view, &points, x, y)
                    && far <= REACH
                    && best.is_none_or(|b| (line, far) < b.0)
                {
                    best = Some(((line, far), &o.key, i));
                }
            }
        }
        best.map(|(rank, k, i)| (rank, k.to_owned(), i))
    }

    /// The item lit, from its row or the pointer in the view. Whether that
    /// changed.
    pub fn light_offered(&mut self, key: Option<String>) -> bool {
        match self.active_mut().and_then(|d| d.context.as_mut()) {
            Some(c) if c.lit != key => {
                c.lit = key;
                true
            }
            _ => false,
        }
    }

    /// The menu of an item another part offers: its row's, and the view's.
    pub fn open_offered_menu(&mut self, key: &str, at: (f32, f32)) {
        let use_it = MenuItem::new(
            words::USE_IN_THIS_PART.text(),
            "plus",
            "interface.use",
            json!({ "item": key }),
        );
        let why = self
            .active()
            .and_then(|d| offered(d).iter().find(|o| o.key == key)?.refused());
        let entries = vec![greyed(use_it, why).into()];
        self.menu = Some(crate::menus::OpenMenu::new(at, entries));
    }

    /// The menu of a row of the part's own interface: an item it offers, or a
    /// copy.
    pub fn open_interface_menu(&mut self, name: &ObjectName, at: (f32, f32)) {
        let entries = self.active().map(|d| menu(d, name)).unwrap_or_default();
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }
}

fn replied(
    doc: DocId,
    what: cad_words::Msg,
    got: Result<cad_core::document::DocumentState, cad_kernel::KernelError>,
) -> KernelReply {
    match got {
        Ok(tree) => KernelReply::Tree { doc, tree },
        Err(e) => KernelReply::Failed {
            doc: Some(doc),
            what: what.into(),
            message: human_text(&e),
            leave_sketch: false,
        },
    }
}

/// An item's icon, as the tree draws its kind.
pub fn icon(kind: InterfaceKind) -> &'static str {
    match kind {
        InterfaceKind::Sketch => "sketch",
        InterfaceKind::Plane => "plane",
        InterfaceKind::Axis => "axis",
        InterfaceKind::Point => "point",
        InterfaceKind::SpaceSketch => "sketch-3d",
        InterfaceKind::Surface => "surface",
    }
}
