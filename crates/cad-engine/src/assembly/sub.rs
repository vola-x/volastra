//! Make Sub-assembly and Dissolve Sub-assembly: components
//! of an assembly put in one of their own, with the mates between them and
//! the patterns that made them, and the way back.
//!
//! The new sub-assembly is kept in the assembly's own file (`crate::inside`):
//! no file appears beside it, and it opens, edits and saves as any other until
//! the user gives it a file of its own.
//!
//! It starts as the assembly itself with everything else taken out: its
//! components keep their names, so what a mate or a configuration says of them
//! stays true, and what uses it finds each body again by its component's name
//! (`body_id`).
//!
//! What a tool's panel says will happen is what happens: both work on a copy
//! of the document ([`apart`]) for the panel and on the document itself at OK.

use super::*;
use crate::inside::{self, Folder};
use cad_model::{Object, Variables};
use cad_words::engine::sub_assembly as words;

/// An element no part has: a side that must be attached again.
const LOST: &str = "Face0";

/// A copy of the assembly to try something on: its model as it is, with no
/// history, and what it holds of its parts.
fn apart(d: &Doc) -> Box<Doc> {
    let mut out = Box::new(Doc::new(DocId(0), &d.label));
    out.uid = d.uid.clone();
    out.path = d.path.clone();
    out.data = d.data.clone();
    out.model = Model::of(d.model.doc.clone());
    // where the parts it keeps in its file lie: without it their links would
    // look like anyone's, and a dissolve would leave them behind
    out.inside = d.inside.clone();
    out.assembly = Some(State {
        parts: state(d).parts.clone(),
        missing: state(d).missing.clone(),
        ..Default::default()
    });
    find_sides(&mut out);
    out
}

// --------------------------------------------- parts kept in the assembly's file

/// What of one assembly's own parts another now has as its own: each file and
/// where it goes.
type Copies = Vec<(PathBuf, PathBuf)>;

/// The links of `doc` that name a part `from` keeps in its file, made links to
/// one `doc` keeps in its own: where each goes is `to`'s to say. What `doc`
/// holds of them goes with them.
fn rehome(doc: &mut Doc, from: &Folder, to: &BTreeMap<PathBuf, (PathBuf, String)>) {
    let moved: Vec<(ObjectId, PathBuf, String)> = components(doc)
        .filter_map(|(id, c)| {
            let path = c.part.path.as_ref()?;
            let (at, uid) = to
                .get(path)
                .filter(|_| path.parent() == Some(from.path()))?;
            Some((id, at.clone(), uid.clone()))
        })
        .collect();
    for (id, at, uid) in moved {
        let _ = doc.model.set(id, |o| {
            if let Feature::Component(c) = &mut o.data {
                c.part.path = Some(at);
                c.part.uid = Some(uid);
            }
        });
    }
    let held: Vec<Arc<Published>> = state(doc).parts.values().cloned().collect();
    for p in held {
        if let Some((at, uid)) = p.path.as_ref().and_then(|p| to.get(p)) {
            let mut p = (*p).clone();
            p.path = Some(at.clone());
            p.uid = Some(uid.clone());
            state_mut(doc).put(link_of(&p).key(), Arc::new(p));
        }
    }
}

/// The files `doc` uses of those `from` keeps.
fn used_of(doc: &Doc, from: &Folder) -> BTreeSet<PathBuf> {
    components(doc)
        .filter_map(|(_, c)| c.part.path.clone())
        .filter(|p| p.parent() == Some(from.path()))
        .collect()
}

fn copy_all(copies: &Copies) -> Result<(), RpcError> {
    for (from, to) in copies {
        inside::copy_to(from, to, None).map_err(refuse)?;
    }
    Ok(())
}

// ------------------------------------------------------- finding things again

/// What a pattern goes along, or a mate's planes, axes and origin, in a frame
/// other than its own: the same line of the same way round, or the same plane.
fn same(a: &Entity, b: &Entity) -> bool {
    const NEAR: f64 = 1e-6;
    let way = |x: glam::DVec3, y: glam::DVec3| x.dot(y) > 1.0 - 1e-10;
    match (a, b) {
        (
            Entity::Plane { origin, normal },
            Entity::Plane {
                origin: at,
                normal: n,
            },
        ) => way(*normal, *n) && (*at - *origin).dot(*normal).abs() < NEAR,
        (
            Entity::Line { origin, direction },
            Entity::Line {
                origin: at,
                direction: n,
            },
        ) => way(*direction, *n) && (*at - *origin).cross(*direction).length() < NEAR,
        (Entity::Point { at: p }, Entity::Point { at: q }) => (*p - *q).length() < NEAR,
        _ => false,
    }
}

/// The plane, axis or origin of something placed at `on` that lies where
/// `wanted` does, in one frame.
fn datum_at(wanted: &Entity, on: &Placement) -> Option<Datum> {
    Datum::ALL
        .into_iter()
        .find(|d| same(&d.entity().placed(on), wanted))
}

/// An axis or a direction as a pattern takes it, found again among `d`'s own
/// axes and planes, then on the faces and edges of `of`'s parts: its side,
/// and whether it points the other way. The one it `was` on first, or an axis
/// comes back as the plane square to it.
fn axis_again(
    d: &Doc,
    of: &[ObjectName],
    was: Option<Datum>,
    origin: glam::DVec3,
    dir: glam::DVec3,
    circular: bool,
) -> Option<(Side, bool)> {
    let fits = |e: &Entity| -> Option<bool> {
        let (at, along) = asm::pattern_axis(e, circular)?;
        let cos = along.dot(dir);
        let one_line = !circular || (at - origin).cross(dir).length() < 1e-6;
        (cos.abs() > 1.0 - 1e-10 && one_line).then_some(cos < 0.0)
    };
    for datum in was.into_iter().chain(Datum::ALL) {
        if let Some(back) = fits(&datum.entity()) {
            let side = Side {
                component: ObjectName(OWN.to_owned()),
                element: String::new(),
                datum: Some(datum),
                reference: None,
            };
            return Some((side, back));
        }
    }
    let a = view(d);
    for name in of {
        let Some(c) = a.component(name) else {
            continue;
        };
        let Some(held) = state(d).parts.get(&c.part.key()) else {
            continue;
        };
        for b in &held.bodies {
            if c.body.as_ref().is_some_and(|only| *only != b.name) {
                continue;
            }
            for (kind, n) in [
                (Kind::Face, b.shape.topology.faces.len()),
                (Kind::Edge, b.shape.topology.edges.len()),
            ] {
                for local in 1..=n as u32 {
                    let Some(back) =
                        describe(&b.shape, kind, local).and_then(|e| fits(&e.placed(&c.placement)))
                    else {
                        continue;
                    };
                    let r = MateRef {
                        component: name.clone(),
                        element: ElementName(element_of(held, b.id, kind, local)?),
                        datum: None,
                    };
                    return Some((side_of(state(d), &a, &r), back));
                }
            }
        }
    }
    None
}

/// What a body's element is called in the whole of a part's result.
fn element_of(held: &Published, body: u64, kind: Kind, local: u32) -> Option<String> {
    let word = match kind {
        Kind::Face => "Face",
        Kind::Edge => "Edge",
        Kind::Vertex => "Vertex",
    };
    Some(format!("{word}{}", held.index_in_all(body, kind, local)?))
}

/// A Lock's hold after its two owners became others: where the second is in
/// the first's frame, `was` and `now` where each owner is.
fn held_as(hold: &Placement, was: [Placement; 2], now: [Placement; 2]) -> Placement {
    now[0]
        .inverse()
        .then(&was[0])
        .then(hold)
        .then(&was[1].inverse().then(&now[1]))
}

/// What a limited angle turns about, its first side on something at `now` that
/// was on something at `was`.
fn turned_from(m: &mut Mate, was: &Placement, now: &Placement) {
    if let Some(l) = &mut m.limits {
        let by = now.inverse().then(was);
        l.about = l.about.map(|t| t.placed(&by));
    }
}

fn seat(d: &Doc, name: &ObjectName) -> Placement {
    match component_id(d, name)
        .and_then(|id| d.model.doc.get(id))
        .map(|o| &o.data)
    {
        Some(Feature::Component(c)) => c.placement,
        _ => Placement::default(),
    }
}

fn object_name(d: &Doc, id: ObjectId) -> ObjectName {
    ObjectName(
        d.model
            .doc
            .get(id)
            .map(|o| o.name.clone())
            .unwrap_or_default(),
    )
}

fn shown_name(d: &Doc, id: ObjectId) -> String {
    match d.model.doc.get(id) {
        Some(o) => match &o.data {
            Feature::Component(c) => format!("{}<{}>", o.label, c.instance),
            _ => o.label.clone(),
        },
        None => String::new(),
    }
}

// --------------------------------------------------------------------- make

/// What goes in: the components asked for, and all of any pattern one of them
/// is a seed or a copy of (never half a pattern).
fn taken(d: &Doc, asked: &[ObjectName]) -> Result<BTreeSet<ObjectName>, RpcError> {
    let mut out = BTreeSet::new();
    for n in asked {
        component_id(d, n).ok_or_else(gone)?;
        out.insert(n.clone());
    }
    let sets: Vec<Vec<ObjectName>> = patterns(d)
        .map(|(id, p)| {
            let name = object_name(d, id);
            let copies = components(d)
                .filter(|(_, c)| c.pattern.as_ref().is_some_and(|k| k.pattern == name))
                .map(|(id, _)| object_name(d, id));
            p.seeds.iter().cloned().chain(copies).collect()
        })
        .collect();
    loop {
        let before = out.len();
        for set in &sets {
            if set.iter().any(|n| out.contains(n)) {
                out.extend(set.iter().cloned());
            }
        }
        if out.len() == before {
            return Ok(out);
        }
    }
}

/// Which of the components going in is fixed inside: the one asked for, else
/// the first fixed now, else the first a mate holds to what stays, else the
/// first.
fn fixed_inside(
    d: &Doc,
    inside: &BTreeSet<ObjectName>,
    asked: Option<&ObjectName>,
) -> Option<ObjectName> {
    let own: Vec<(ObjectName, bool)> = components(d)
        .filter(|(_, c)| c.pattern.is_none())
        .map(|(id, c)| (object_name(d, id), c.fixed))
        .filter(|(n, _)| inside.contains(n))
        .collect();
    let mated = || {
        mates(d).find_map(|(_, m)| {
            let (a, b) = (&m.first.component, &m.second.component);
            [(a, b), (b, a)]
                .into_iter()
                .find(|(x, y)| inside.contains(*x) && !inside.contains(*y))
                .map(|(x, _)| x.clone())
        })
    };
    asked
        .filter(|a| own.iter().any(|(n, _)| n == *a))
        .cloned()
        .or_else(|| own.iter().find(|(_, f)| *f).map(|(n, _)| n.clone()))
        .or_else(|| mated().filter(|m| own.iter().any(|(n, _)| n == m)))
        .or_else(|| own.first().map(|(n, _)| n.clone()))
}

/// The variables `objects` read, with those these read.
fn variables_used(m: &Model<Feature>, objects: &[ObjectId]) -> BTreeSet<String> {
    let vars = m.doc.variables();
    let mut out = BTreeSet::new();
    let mut next: Vec<String> = objects
        .iter()
        .filter_map(|id| m.doc.get(*id))
        .flat_map(|o| o.bindings.exprs.values())
        .flat_map(|t| Variables::names_in(t))
        .collect();
    while let Some(name) = next.pop() {
        if vars.get(&name).is_none() || !out.insert(name.clone()) {
            continue;
        }
        next.extend(vars.text(&name).iter().flat_map(|t| Variables::names_in(t)));
        for c in &vars.configurations.list {
            next.extend(
                c.values
                    .get(&name)
                    .iter()
                    .flat_map(|t| Variables::names_in(t)),
            );
        }
    }
    out
}

/// A sub-assembly made, its files not written yet.
struct Made {
    component: ObjectName,
    plan: pa::MakeSubPlan,
    sub: Box<Doc>,
    /// What the assembly kept in its file that the sub-assembly now does.
    copies: Copies,
    /// What it is held as.
    published: Published,
}

/// Puts `asked` in a sub-assembly of their own called `name`, in the step open
/// (or on a copy).
fn make_on(
    d: &mut Doc,
    asked: &[ObjectName],
    name: &str,
    fixed: Option<&ObjectName>,
    data: &BTreeMap<String, serde_json::Value>,
) -> Result<Made, RpcError> {
    let inside = taken(d, asked)?;
    let all = components(d).count();
    if inside.len() < 2 {
        return Err(refuse(words::SELECT_AT_LEAST_TWO));
    }
    if inside.len() == all {
        return Err(refuse(words::LEAVE_ONE_OUT));
    }
    let has = |n: &ObjectName| inside.contains(n);
    let going: Vec<ObjectId> = d
        .model
        .doc
        .order()
        .iter()
        .copied()
        .filter(|id| component_id_of(d, *id) && has(&object_name(d, *id)))
        .collect();
    let with_them: Vec<ObjectId> = patterns(d)
        .filter(|(_, p)| p.seeds.iter().any(has))
        .map(|(id, _)| id)
        .collect();
    let between: Vec<ObjectId> = mates(d)
        .filter(|(_, m)| has(&m.first.component) && has(&m.second.component))
        .map(|(id, _)| id)
        .collect();
    let staying: Vec<(ObjectId, Mate)> = mates(d)
        .filter(|(_, m)| has(&m.first.component) != has(&m.second.component))
        .map(|(id, m)| (id, m.clone()))
        .collect();
    let hold = fixed_inside(d, &inside, fixed);

    // where the sub-assembly's own origin is: the assembly's, unless a mate
    // that stays is on a component's planes or origin, which its own then are
    let on_own = patterns(d)
        .any(|(id, p)| with_them.contains(&id) && p.ways().any(|(_, s, _)| is_own(&s.component)));
    let datums: Vec<&ObjectName> = staying
        .iter()
        .flat_map(|(_, m)| [&m.first, &m.second])
        .filter(|s| s.datum.is_some() && has(&s.component))
        .map(|s| &s.component)
        .collect();
    let frame = match (on_own, datums.first()) {
        (false, Some(first)) => {
            let most = hold
                .as_ref()
                .filter(|h| datums.contains(h))
                .unwrap_or(first);
            seat(d, most)
        }
        _ => Placement::default(),
    };
    let into = frame.inverse();

    let (mut sub, copies) = pruned(d, &going, &with_them, &between, name, &into, hold.as_ref())?;
    sub.data = named(data, name);
    let path = inside::folder_of(d).file(&sub.uid, true);
    sub.path = Some(path.clone());
    let many = sub.model.configurations().many();
    let showing = sub.model.configurations().showing;
    let link = PartLink {
        label: name.to_owned(),
        path: Some(path),
        uid: Some(sub.uid.clone()),
        configuration: many.then_some(showing),
        ..Default::default()
    };
    // what it is as a sub-assembly says whether anything in it moves
    refresh(&mut sub);
    let mut published = publish(&sub, None);
    published.configuration = link.configuration;

    // each side that stays, on the sub-assembly
    let new = ObjectName(fresh_name(d, name, "Component"));
    let mut lost = vec![];
    let mut remapped: Vec<(ObjectId, Feature)> = vec![];
    let whole = view(d);
    for (id, m) in &staying {
        let mut m = m.clone();
        if has(&m.first.component) {
            let on = mate_ref(d, *id, false, &m.first);
            let (_, at) = flexible::seat_of(state(d), &whole, &on);
            turned_from(&mut m, &at, &frame);
        }
        let was = [seat(d, &m.first.component), seat(d, &m.second.component)];
        let mut now = was;
        for (k, side) in [&mut m.first, &mut m.second].into_iter().enumerate() {
            if !has(&side.component) {
                continue;
            }
            now[k] = frame;
            *side = match side_inside(d, *id, k == 1, side, &new, &into, &published) {
                Some(s) => s,
                None => {
                    lost.push(object_name(d, *id));
                    Side {
                        component: new.clone(),
                        element: LOST.to_owned(),
                        datum: None,
                        reference: None,
                    }
                }
            };
        }
        m.relative = m.relative.map(|r| held_as(&r, was, now));
        remapped.push((*id, Feature::Mate(m)));
    }
    for (id, p) in patterns(d) {
        if with_them.contains(&id) || !p.ways().any(|(_, s, _)| has(&s.component)) {
            continue;
        }
        let mut p = p.clone();
        for (second, side, _) in p.ways_mut() {
            if !has(&side.component) {
                continue;
            }
            *side = side_inside(d, id, second, side, &new, &into, &published).ok_or_else(|| {
                refuse(words::a_pattern_goes_along(
                    seat_name(d, &side.component),
                    shown_name(d, id),
                ))
            })?;
        }
        remapped.push((id, Feature::ComponentPattern(p)));
    }

    let plan = pa::MakeSubPlan {
        made: new.clone(),
        placement: frame,
        components: going.iter().map(|id| object_name(d, *id)).collect(),
        patterns: with_them.iter().map(|id| object_name(d, *id)).collect(),
        moving: between.iter().map(|id| object_name(d, *id)).collect(),
        staying: staying.iter().map(|(id, _)| object_name(d, *id)).collect(),
        lost,
        fixed: hold,
        turning: components(&sub)
            .filter(|(id, c)| {
                c.pattern.is_none() && state(&sub).analysis.dof.get(id).is_some_and(|n| *n > 0)
            })
            .map(|(id, _)| object_name(&sub, id))
            .collect(),
        variables: sub
            .model
            .doc
            .variables()
            .list
            .iter()
            .map(|v| v.name.clone())
            .collect(),
    };

    // the assembly, with it in their place
    let any_fixed = components(d).any(|(id, c)| going.contains(&id) && c.fixed);
    let at = d
        .model
        .doc
        .order()
        .iter()
        .position(|id| Some(id) == going.first())
        .unwrap_or(0);
    let no = |e: cad_model::HistoryError| refuse(e.text());
    for (id, data) in remapped {
        d.model.set(id, |o| o.data = data).map_err(no)?;
    }
    for id in between.iter().chain(&with_them).chain(&going) {
        d.model.remove(*id).map_err(no)?;
    }
    let hidden = published
        .inner
        .as_deref()
        .map(asm::hidden_inside)
        .unwrap_or_default();
    let id = d.model.add(
        new.as_str(),
        name,
        Feature::Component(Component {
            part: link.clone(),
            instance: 1,
            placement: frame,
            fixed: any_fixed,
            hidden,
            mesh: Default::default(),
            pattern: None,
            body: None,
            kept: None,
        }),
        Some(at),
    );
    // each of the assembly's configurations uses the one of the same name
    if many {
        let ids: Vec<_> = d.model.configurations().list.iter().map(|c| c.id).collect();
        for c in ids {
            d.model
                .set_configuration_use(Some(c), id, Some(c), link.configuration)
                .map_err(|e| refuse(e.0))?;
        }
    }
    Ok(Made {
        component: new,
        plan,
        sub,
        copies,
        published,
    })
}

/// The app's sections of a document kept in an assembly's file: its name is one
/// of them, as its file has none a person would read.
pub(super) fn named(
    data: &BTreeMap<String, serde_json::Value>,
    name: &str,
) -> BTreeMap<String, serde_json::Value> {
    let mut data = data.clone();
    let file = data
        .entry("file".into())
        .or_insert_with(|| serde_json::json!({}));
    if let Some(file) = file.as_object_mut() {
        file.insert("name".into(), name.into());
    }
    data
}

fn seat_name(d: &Doc, name: &ObjectName) -> String {
    match component_id(d, name) {
        Some(id) => shown_name(d, id),
        None => name.to_string(),
    }
}

/// The new sub-assembly's document: `d` with nothing in it but `going`, the
/// patterns `with_them` and the mates `between`, moved by `into`, solved on
/// its own.
fn pruned(
    d: &Doc,
    going: &[ObjectId],
    with_them: &[ObjectId],
    between: &[ObjectId],
    name: &str,
    into: &Placement,
    hold: Option<&ObjectName>,
) -> Result<(Box<Doc>, Copies), RpcError> {
    let a = view(d);
    let mut sub = apart(d);
    sub.uid = uuid::Uuid::now_v7().to_string();
    sub.label = name.to_owned();
    sub.path = None;
    sub.data = BTreeMap::new();
    sub.inside = None;
    let keep: Vec<ObjectId> = going
        .iter()
        .chain(with_them)
        .chain(between)
        .copied()
        .collect();
    let names: Vec<ObjectName> = going.iter().map(|id| object_name(d, *id)).collect();
    let no = |e: cad_model::HistoryError| refuse(e.text());

    // a pattern along something that stays: the same axis on what goes in
    for id in with_them {
        let Some(Feature::ComponentPattern(p)) = d.model.doc.get(*id).map(|o| &o.data) else {
            continue;
        };
        let circular = matches!(p.how, PatternHow::Circular { .. });
        for (second, on, _) in p.ways() {
            if names.contains(&on.component)
                || (is_own(&on.component) && *into == Placement::default())
            {
                continue;
            }
            // lost already: it goes in as it is, saying so there as it did here
            let Ok((origin, dir)) = pattern_side(d, &a, *id, p, second) else {
                continue;
            };
            let mut moved = apart(d);
            for (cid, _) in components(d) {
                let _ = moved.model.set(cid, |o| place_in(o, into));
            }
            let (side, back) = axis_again(
                &moved,
                &names,
                on.datum,
                into.point(origin),
                into.vector(dir),
                circular,
            )
            .ok_or_else(|| {
                refuse(words::a_pattern_goes_along(
                    seat_name(d, &on.component),
                    shown_name(d, *id),
                ))
            })?;
            sub.model
                .set(*id, |o| {
                    if let Feature::ComponentPattern(p) = &mut o.data {
                        for (k, on, flip) in p.ways_mut() {
                            if k == second {
                                (*on, *flip) = (side.clone(), back);
                            }
                        }
                    }
                })
                .map_err(no)?;
        }
    }

    let others: Vec<ObjectId> = sub
        .model
        .doc
        .objects()
        .map(|o| o.id)
        .filter(|id| !keep.contains(id))
        .collect();
    // mates and patterns first, then what they are on
    let (parts, on): (Vec<_>, Vec<_>) = others
        .into_iter()
        .partition(|id| component_id_of(&sub, *id));
    for id in on.into_iter().chain(parts) {
        sub.model.remove(id).map_err(no)?;
    }
    for id in going {
        let is_hold = hold == Some(&object_name(d, *id));
        sub.model
            .set(*id, |o| {
                place_in(o, into);
                if let Feature::Component(c) = &mut o.data
                    && is_hold
                {
                    c.fixed = true;
                }
            })
            .map_err(no)?;
    }

    // the variables they read, and its configurations where one differs
    let used = variables_used(&sub.model, &keep);
    let mut vars = sub.model.doc.variables().clone();
    vars.list.retain(|v| used.contains(&v.name));
    vars.renamed = BTreeMap::new();
    vars.properties = Default::default();
    vars.bodies = Default::default();
    for c in &mut vars.configurations.list {
        let c = Arc::make_mut(c);
        c.values.retain(|n, _| used.contains(n));
        c.left_out.retain(|id| keep.contains(id));
        c.uses.retain(|id, _| keep.contains(id));
        c.materials.clear();
        c.properties.clear();
        c.bodies.clear();
    }
    let differ = vars
        .configurations
        .list
        .iter()
        .any(|c| !c.values.is_empty() || !c.left_out.is_empty() || !c.uses.is_empty());
    if !differ {
        vars.configurations = Default::default();
    }
    sub.model.set_variables(vars);
    // what the assembly keeps in its file and goes in, the sub-assembly keeps
    // in its own
    let mut copies = vec![];
    if let Some(from) = &d.inside {
        let used = used_of(&sub, from);
        if !used.is_empty() {
            let own = inside::folder_of(&mut sub);
            let to = used
                .into_iter()
                .filter_map(|p| {
                    let at = own.path().join(p.file_name()?);
                    let uid = p.file_stem()?.to_string_lossy().into_owned();
                    copies.push((p.clone(), at.clone()));
                    Some((p, (at, uid)))
                })
                .collect();
            rehome(&mut sub, from, &to);
        }
    }
    // a model with no history: what made it is nobody's to undo
    sub.model = Model::of(sub.model.doc.clone());
    solve(&mut sub, true);
    Ok((sub, copies))
}

fn place_in(o: &mut Object<Feature>, into: &Placement) {
    if let Feature::Component(c) = &mut o.data {
        c.placement = into.then(&c.placement);
    }
}

/// A side on a component that goes in, as it is on the sub-assembly `new`
/// (`into` takes the assembly's frame to its own); none: nothing there says
/// the same, and it must be attached again.
fn side_inside(
    d: &Doc,
    id: ObjectId,
    second: bool,
    side: &Side,
    new: &ObjectName,
    into: &Placement,
    published: &Published,
) -> Option<Side> {
    let on = |element: String, datum, reference| Side {
        component: new.clone(),
        element,
        datum,
        reference,
    };
    if let Some(datum) = side.datum {
        let here = into.then(&seat(d, &side.component));
        let same = datum_at(&datum.entity().placed(&here), &Placement::default())?;
        return Some(on(String::new(), Some(same), None));
    }
    if side.element.is_empty() {
        return Some(on(String::new(), None, None));
    }
    let r = mate_ref(d, id, second, side);
    let held = held_part(d, &side.component)?;
    let (kind, index) = parse(&r.element)?;
    let (body, local) = held.locate(kind, index)?;
    let body = body_id(side.component.as_str(), body.id, held.inner.is_some());
    let element = element_of(published, body, kind, local)?;
    let shape = &published.bodies.iter().find(|b| b.id == body)?.shape;
    let reference = Reference::to(shape, kind, local)?;
    Some(on(element, None, Some(BodyReference { body, reference })))
}

/// What the assembly holds of a component's part.
fn held_part(d: &Doc, component: &ObjectName) -> Option<Arc<Published>> {
    let id = component_id(d, component)?;
    let Feature::Component(c) = &d.model.doc.get(id)?.data else {
        return None;
    };
    state(d).parts.get(&c.part.key()).cloned()
}

/// `assembly.make_sub_plan`: what Make Sub-assembly would do.
pub fn make_plan(e: &mut Engine, p: pa::MakeSubParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    let made = make_on(
        &mut apart(d),
        &p.components,
        &p.name,
        p.fixed.as_ref(),
        &p.data,
    )?;
    plain(made.plan)
}

/// `assembly.make_sub`.
pub fn make(e: &mut Engine, p: pa::MakeSubParams) -> Answer {
    asm_of(e, p.doc)?;
    let name = p.name.trim().to_owned();
    if name.is_empty() {
        return Err(refuse(words::GIVE_IT_A_NAME));
    }
    in_place(e, p.doc, "Make Sub-assembly", p.library_step, |d, _, _| {
        let Made {
            component,
            mut sub,
            copies,
            mut published,
            ..
        } = make_on(d, &p.components, &name, p.fixed.as_ref(), &p.data)?;
        copy_all(&copies)?;
        let path = sub.path.clone().unwrap_or_default();
        let stamp = crate::files::write_apart(&sub, &path).map_err(refuse)?;
        // held as the file just written, which so is not read again
        sub.stamp = Some(stamp.clone());
        published.stamp = Some(stamp);
        let key = link_of(&published).key();
        state_mut(d).subs.insert(key.clone(), sub);
        state_mut(d).put(key, Arc::new(published));
        Ok(vec![component])
    })
}

/// A step on the assembly with the other documents at hand, its parts found
/// and solved after, answered with what it `made`. `app` is the app's own step
/// in it.
pub(super) fn in_place(
    e: &mut Engine,
    doc: DocId,
    step: &str,
    app: Option<u64>,
    f: impl FnOnce(
        &mut Doc,
        &BTreeMap<DocId, Doc>,
        &crate::algo::Reads,
    ) -> Result<Vec<ObjectName>, RpcError>,
) -> Answer {
    let reads = crate::algo::Reads::of(e);
    let mut d = e.docs.remove(&doc).ok_or_else(no_assembly)?;
    let made = in_step(&mut d, step, |d| {
        let made = f(d, &e.docs, &reads)?;
        if let Some(n) = app {
            d.model
                .set_attr(crate::objects::LIBRARY_STEP, Some(serde_json::json!(n)));
        }
        load_parts(&e.docs, &reads, d);
        solve(d, false);
        Ok(made)
    });
    e.docs.insert(doc, d);
    let made = made?;
    let cancel = e.cancel.clone();
    let d = e.doc_mut(doc)?;
    d.rebuild(&cancel);
    plain(pa::AssemblyResult {
        tree: tree(d),
        made: made.first().cloned(),
        copies: made,
        verdicts: Default::default(),
        against: vec![],
    })
}

// ----------------------------------------------------------------- dissolve

/// The document of the sub-assembly a component is, to take apart: the one
/// this engine reads or holds, else its file.
fn inside_of(
    docs: &BTreeMap<DocId, Doc>,
    reads: &crate::algo::Reads,
    d: &Doc,
    c: &Component,
) -> Result<Box<Doc>, RpcError> {
    if let Some(sub) = state(d).subs.get(&c.part.key()) {
        return Ok(apart(sub));
    }
    let mut sub = match open_here(docs, &c.part) {
        Some(open) if open.assembly.is_some() => apart(open),
        _ => {
            let path = c
                .part
                .path
                .as_deref()
                .filter(|p| p.is_file())
                .ok_or_else(|| refuse(super::words::label_is_missing(&c.part.label)))?;
            let file = cad_files::read(path).map_err(|e| refuse(e.text()))?;
            Box::new(crate::files::from_version(DocId(0), file, path).map_err(refuse)?)
        }
    };
    if sub.assembly.is_none() {
        return Err(refuse(words::NOT_A_SUB_ASSEMBLY));
    }
    if let Some(want) = other_configuration(&sub, c.part.configuration) {
        show_apart(&mut sub, want);
    }
    load_within(docs, reads, &mut sub, &[]);
    solve(&mut sub, true);
    Ok(sub)
}

/// The sub-assembly `component` is, checked: one of its own, not a pattern's.
fn to_dissolve(d: &Doc, component: &ObjectName) -> Result<(ObjectId, Component), RpcError> {
    let id = component_id(d, component).ok_or_else(gone)?;
    let Some(Feature::Component(c)) = d.model.doc.get(id).map(|o| &o.data) else {
        return Err(gone());
    };
    if c.pattern.is_some() || patterns(d).any(|(_, p)| p.seeds.contains(component)) {
        return Err(refuse(words::DELETE_ITS_PATTERN_FIRST));
    }
    let held = state(d).parts.get(&c.part.key());
    if held.is_none_or(|h| h.inner.is_none()) {
        return Err(refuse(words::NOT_A_SUB_ASSEMBLY));
    }
    Ok((id, c.clone()))
}

/// The names of `labels`' kind counted on from the last there is.
fn next_of(taken: &mut BTreeSet<String>, label: &str) -> String {
    if taken.insert(label.to_owned()) {
        return label.to_owned();
    }
    let base = label.trim_end_matches(|c: char| c.is_ascii_digit());
    let next = (1..)
        .map(|n| format!("{base}{n}"))
        .find(|l| !taken.contains(l))
        .expect("a number not used");
    taken.insert(next.clone());
    next
}

/// Puts what is in the sub-assembly `component` in the assembly in its place,
/// in the step open (or on a copy): the components it is now, and what a panel
/// says of it.
///
/// `homes`: where what the sub-assembly keeps in its file goes, the assembly
/// keeping it in its own from then on.
fn dissolve_on(
    d: &mut Doc,
    component: &ObjectName,
    sub: &Doc,
    homes: &BTreeMap<PathBuf, (PathBuf, String)>,
) -> Result<(Vec<ObjectName>, pa::DissolvePlan), RpcError> {
    let (old, c) = to_dissolve(d, component)?;
    let outer = d.model.doc.get(old).cloned().ok_or_else(gone)?;
    let whole = state(d)
        .parts
        .get(&c.part.key())
        .cloned()
        .ok_or_else(gone)?;
    let no = |e: cad_model::HistoryError| refuse(e.text());

    // its variables: those the assembly has with the same text are the same,
    // one with another text keeps what it came to instead
    let subs_own: Vec<ObjectId> = sub.model.doc.objects().map(|o| o.id).collect();
    let used = variables_used(&sub.model, &subs_own);
    let mut vars = d.model.doc.variables().clone();
    let mut clash = BTreeSet::new();
    for name in &used {
        let Some(v) = sub.model.doc.variables().get(name) else {
            continue;
        };
        match vars.get(name) {
            None => vars.list.push(v.clone()),
            Some(here) if here.text == v.text && !vars.configurations.varies(name) => {}
            Some(_) => {
                clash.insert(name.clone());
            }
        }
    }
    if vars != *d.model.doc.variables() {
        d.model.set_variables(vars);
    }
    let free = |o: &mut Object<Feature>| {
        o.bindings
            .exprs
            .retain(|_, t| !Variables::names_in(t).iter().any(|n| clash.contains(n)));
        o.base = None;
    };

    let mut at = d
        .model
        .doc
        .order()
        .iter()
        .position(|id| *id == old)
        .unwrap_or(0);
    let mut names: BTreeMap<ObjectName, ObjectName> = BTreeMap::new();
    names.insert(ObjectName(OWN.to_owned()), ObjectName(OWN.to_owned()));
    let mut made: Vec<(ObjectName, ObjectId)> = vec![];
    let mut out = vec![];
    let mut renamed = vec![];
    let a = view(d);
    let mut last: BTreeMap<String, u32> = BTreeMap::new();
    let inner: Vec<(ObjectId, Component)> =
        components(sub).map(|(id, c)| (id, c.clone())).collect();
    for (id, mut x) in inner {
        let Some(from) = sub.model.doc.get(id) else {
            continue;
        };
        let mut o = (**from).clone();
        free(&mut o);
        if let Some((at, uid)) = x.part.path.as_ref().and_then(|p| homes.get(p)) {
            x.part.path = Some(at.clone());
            x.part.uid = Some(uid.clone());
        }
        // one an older version had, laid out for it alone
        let path = x.part.path.as_deref();
        x.part.path = path.map(cad_files::as_it_was::real);
        let was = ObjectName(o.name.clone());
        let shown_as = format!("{}<{}>", o.label, x.instance);
        let n = last.entry(use_key(&x)).or_insert_with(|| {
            a.instances_of(&x.part, x.body.as_ref())
                .map(|c| c.instance)
                .max()
                .unwrap_or(0)
        });
        *n += 1;
        x.instance = *n;
        // a flexible use's, where that keeps it and what moves inside it
        for s in c.kept.iter().flat_map(|k| &k.seats) {
            match s.path.split_first() {
                Some((first, [])) if *first == was => x.placement = s.placement,
                Some((first, path)) if *first == was && x.part.flexible.is_some() => {
                    let seats = &mut x.kept.get_or_insert_default().seats;
                    seats.retain(|x| x.path != path);
                    seats.push(asm::Seat {
                        path: path.to_vec(),
                        placement: s.placement,
                    });
                }
                _ => {}
            }
        }
        x.placement = c.placement.then(&x.placement);
        x.fixed &= c.fixed;
        if c.mesh == asm::MeshLevel::Fast {
            x.mesh = c.mesh;
        }
        // what shows in this use of it, its own Hide and Show set aside
        let mine: Vec<&HiddenItem> = c
            .hidden
            .iter()
            .filter(|h| h.path.first() == Some(&was))
            .collect();
        o.visible = outer.visible && !mine.iter().any(|h| h.path.len() == 1 && h.body.is_none());
        x.hidden = mine
            .into_iter()
            .filter(|h| h.path.len() > 1 || h.body.is_some())
            .map(|h| HiddenItem {
                path: h.path[1..].to_vec(),
                body: h.body.clone(),
            })
            .collect();
        let suppressed = from.left_out || from.suppressed;
        (o.suppressed, o.left_out) = (false, false);
        o.name = fresh_name(d, &o.label, "Component");
        let now = ObjectName(o.name.clone());
        x.part.flexible = x.part.flexible.map(|_| now.clone());
        let is_now = format!("{}<{}>", o.label, x.instance);
        o.data = Feature::Component(x);
        let new = d.model.add_object(o, Some(at)).map_err(no)?;
        at += 1;
        if suppressed {
            d.model
                .suppress_here(&[new], true)
                .map_err(|e| refuse(e.0))?;
        }
        if shown_as != is_now {
            renamed.push((shown_as.clone(), is_now));
        }
        out.push(now.clone());
        made.push((now.clone(), new));
        names.insert(was, now);
    }

    // its patterns, each along the same line in the assembly
    let sub_view = view(sub);
    let mut labels: BTreeSet<String> = d
        .model
        .doc
        .objects()
        .filter(|o| !matches!(o.data, Feature::Component(_)))
        .map(|o| o.label.clone())
        .collect();
    let own: Vec<ObjectName> = out.clone();
    let mut pattern_names = vec![];
    let list: Vec<(ObjectId, ComponentPattern)> =
        patterns(sub).map(|(id, p)| (id, p.clone())).collect();
    for (id, mut p) in list {
        let Some(from) = sub.model.doc.get(id) else {
            continue;
        };
        let circular = matches!(p.how, PatternHow::Circular { .. });
        let inside = p.clone();
        for (second, on, flip) in p.ways_mut() {
            if is_own(&on.component)
                && let Ok((origin, dir)) = pattern_side(sub, &sub_view, id, &inside, second)
            {
                let (side, back) = axis_again(
                    d,
                    &own,
                    on.datum,
                    c.placement.point(origin),
                    c.placement.vector(dir),
                    circular,
                )
                .ok_or_else(|| {
                    refuse(words::a_pattern_goes_along_its_own(
                        shown_name(d, old),
                        &from.label,
                    ))
                })?;
                (*on, *flip) = (side, back);
            } else if let Some(n) = names.get(&on.component) {
                on.component = n.clone();
            }
        }
        for s in &mut p.seeds {
            if let Some(n) = names.get(s) {
                *s = n.clone();
            }
        }
        let mut o = (**from).clone();
        free(&mut o);
        let was = ObjectName(o.name.clone());
        o.label = next_of(&mut labels, &o.label);
        o.name = fresh_name(d, &o.label, "Pattern");
        let now = ObjectName(o.name.clone());
        o.data = Feature::ComponentPattern(p);
        let end = d.model.doc.order().len();
        d.model.add_object(o, Some(end)).map_err(no)?;
        for (_, id) in &made {
            d.model
                .set(*id, |o| {
                    if let Feature::Component(x) = &mut o.data
                        && let Some(copy) = x.pattern.as_mut().filter(|k| k.pattern == was)
                    {
                        copy.pattern = now.clone();
                        if let Some(n) = names.get(&copy.seed) {
                            copy.seed = n.clone();
                        }
                    }
                })
                .map_err(no)?;
        }
        pattern_names.push((shown_label(d, &now), circular));
    }

    // the mates inside it come back; one on its own planes or origin only
    // where the assembly's are the same
    let mut back = vec![];
    let mut gone_with_it = vec![];
    let list: Vec<(ObjectId, Mate)> = mates(sub).map(|(id, m)| (id, m.clone())).collect();
    for (id, mut m) in list {
        let Some(from) = sub.model.doc.get(id) else {
            continue;
        };
        let mut whole = true;
        if is_own(&m.first.component) {
            turned_from(&mut m, &c.placement, &Placement::default());
        }
        for side in [&mut m.first, &mut m.second] {
            match (is_own(&side.component), side.datum) {
                (true, Some(datum)) => {
                    match datum_at(&datum.entity().placed(&c.placement), &Placement::default()) {
                        Some(same) => side.datum = Some(same),
                        None => whole = false,
                    }
                }
                _ => match names.get(&side.component) {
                    Some(n) => side.component = n.clone(),
                    None => whole = false,
                },
            }
        }
        if !whole {
            gone_with_it.push(from.label.clone());
            continue;
        }
        let mut o = (**from).clone();
        free(&mut o);
        let suppressed = from.left_out || from.suppressed;
        (o.suppressed, o.left_out) = (false, false);
        o.label = next_of(&mut labels, &o.label);
        o.name = fresh_name(d, &o.label, "Mate");
        back.push(o.label.clone());
        o.data = Feature::Mate(m);
        let end = d.model.doc.order().len();
        let new = d.model.add_object(o, Some(end)).map_err(no)?;
        if suppressed {
            d.model
                .suppress_here(&[new], true)
                .map_err(|e| refuse(e.0))?;
        }
    }

    // the mates on it, and patterns along it, on what they were on inside
    let mut holding = vec![];
    let mut lost = vec![];
    let sides_of = |f: &Feature| match f {
        Feature::Mate(m) => m.first.component == *component || m.second.component == *component,
        Feature::ComponentPattern(p) => p.goes_along(component),
        _ => false,
    };
    let on_it: Vec<ObjectId> = d
        .model
        .doc
        .objects()
        .filter(|o| sides_of(&o.data))
        .map(|o| o.id)
        .collect();
    for id in on_it {
        let mut data = d.model.doc.get(id).ok_or_else(gone)?.data.clone();
        let label = shown_name(d, id);
        match &mut data {
            Feature::Mate(m) => {
                let was = [seat(d, &m.first.component), seat(d, &m.second.component)];
                let first = (m.first.component == *component)
                    .then(|| mate_ref(d, id, false, &m.first))
                    .map(|on| flexible::seat_of(state(d), &a, &on).1);
                for (k, side) in [&mut m.first, &mut m.second].into_iter().enumerate() {
                    if side.component != *component {
                        continue;
                    }
                    match side_outside(d, id, k == 1, side, &c, &whole, sub, &names) {
                        Some(s) => *side = s,
                        None => {
                            lost.push(label.clone());
                            side.component = own.first().cloned().unwrap_or_default();
                            side.element = LOST.to_owned();
                            (side.datum, side.reference) = (None, None);
                        }
                    }
                }
                let now = [seat(d, &m.first.component), seat(d, &m.second.component)];
                m.relative = m.relative.map(|r| held_as(&r, was, now));
                let inside = names.iter().find(|(_, now)| **now == m.first.component);
                if let (Some(was), Some((name, _))) = (first, inside) {
                    // on the same as it was, or on what that is in no longer
                    let on = MateRef {
                        component: name.clone(),
                        element: ElementName(m.first.element.clone()),
                        datum: m.first.datum,
                    };
                    let (mut path, _) = flexible::seat_of(state(sub), &sub_view, &on);
                    path.insert(0, name.clone());
                    let inner = a.component(component).and_then(|c| c.sub.as_deref());
                    if let Some(at) = inner.and_then(|inner| asm::place_in(inner, &path)) {
                        turned_from(m, &was, &c.placement.then(&at));
                    }
                }
                holding.push(label);
            }
            Feature::ComponentPattern(p) => {
                for (second, on, _) in p.ways_mut() {
                    if on.component != *component {
                        continue;
                    }
                    *on = side_outside(d, id, second, on, &c, &whole, sub, &names).ok_or_else(
                        || {
                            refuse(words::a_pattern_goes_along_its_own(
                                shown_name(d, old),
                                &label,
                            ))
                        },
                    )?;
                }
            }
            _ => {}
        }
        d.model.set(id, |o| o.data = data).map_err(no)?;
    }
    d.model.remove(old).map_err(no)?;

    // what it held of their parts, held here
    let theirs: Vec<(String, Arc<Published>)> = state(sub)
        .parts
        .iter()
        .map(|(k, p)| match p.path.as_ref().and_then(|p| homes.get(p)) {
            Some((at, uid)) => {
                let mut p = (**p).clone();
                p.path = Some(at.clone());
                p.uid = Some(uid.clone());
                (link_of(&p).key(), Arc::new(p))
            }
            None => (k.clone(), p.clone()),
        })
        .collect();
    for (k, p) in theirs {
        if !state(d).parts.contains_key(&k) {
            state_mut(d).put(k, p);
        }
    }
    let mut same: Vec<(ObjectName, ObjectName, String)> = vec![];
    for (id, _) in components(sub) {
        let was = object_name(sub, id);
        if let Some(now) = names.get(&was) {
            let shown = component_id(d, now).map_or_else(String::new, |id| shown_name(d, id));
            same.push((was, now.clone(), shown));
        }
    }
    let plan = pa::DissolvePlan {
        names: same,
        components: own
            .iter()
            .filter_map(|n| component_id(d, n))
            .filter(|id| {
                !matches!(d.model.doc.get(*id).map(|o| &o.data),
                    Some(Feature::Component(c)) if c.pattern.is_some())
            })
            .map(|id| shown_name(d, id))
            .collect(),
        count: own.len(),
        renamed,
        patterns: pattern_names,
        back,
        holding,
        lost,
        gone: gone_with_it,
        // one the assembly keeps itself goes with it
        file: c
            .part
            .path
            .clone()
            .filter(|p| !cad_core::assembly::kept_inside(p)),
    };
    Ok((own, plan))
}

fn shown_label(d: &Doc, name: &ObjectName) -> String {
    d.model
        .doc
        .by_name(name.as_str())
        .map(|o| o.label.clone())
        .unwrap_or_default()
}

/// A side on the sub-assembly `c`, as it is on the component inside it that it
/// was on (`names`: what each is called now).
#[allow(clippy::too_many_arguments)]
fn side_outside(
    d: &Doc,
    id: ObjectId,
    second: bool,
    side: &Side,
    c: &Component,
    whole: &Published,
    sub: &Doc,
    names: &BTreeMap<ObjectName, ObjectName>,
) -> Option<Side> {
    if let Some(datum) = side.datum {
        let wanted = datum.entity();
        // the fixed one first: what the others are held to
        let mut all: Vec<(ObjectId, &Component)> = components(sub).collect();
        all.sort_by_key(|(_, x)| !x.fixed);
        return all.into_iter().find_map(|(id, x)| {
            Some(Side {
                component: names.get(&object_name(sub, id))?.clone(),
                element: String::new(),
                datum: Some(datum_at(&wanted, &x.placement)?),
                reference: None,
            })
        });
    }
    if side.element.is_empty() {
        // the whole of it (a Lock): the one the others are held to
        let first = components(sub)
            .find(|(_, x)| x.fixed)
            .or_else(|| components(sub).next())?;
        return Some(Side {
            component: names.get(&object_name(sub, first.0))?.clone(),
            element: String::new(),
            datum: None,
            reference: None,
        });
    }
    debug_assert_eq!(side.component, object_named(d, c));
    let r = mate_ref(d, id, second, side);
    let (kind, index) = parse(&r.element)?;
    let (body, local) = whole.locate(kind, index)?;
    for (cid, x) in components(sub) {
        let was = object_name(sub, cid);
        let Some(held) = state(sub).parts.get(&x.part.key()) else {
            continue;
        };
        let nested = held.inner.is_some();
        let Some(own) = held
            .bodies
            .iter()
            .find(|b| body_id(was.as_str(), b.id, nested) == body.id)
        else {
            continue;
        };
        return Some(Side {
            component: names.get(&was)?.clone(),
            element: element_of(held, own.id, kind, local)?,
            datum: None,
            reference: Some(BodyReference {
                body: own.id,
                reference: Reference::to(&own.shape, kind, local)?,
            }),
        });
    }
    None
}

fn object_named(d: &Doc, c: &Component) -> ObjectName {
    components(d)
        .find(|(_, x)| *x == c)
        .map(|(id, _)| object_name(d, id))
        .unwrap_or_default()
}

/// `assembly.dissolve_sub_plan`: what Dissolve Sub-assembly would do.
pub fn dissolve_plan(e: &mut Engine, p: pa::DissolveSubParams) -> Answer {
    let reads = crate::algo::Reads::of(e);
    let d = asm_of(e, p.doc)?;
    let (_, c) = to_dissolve(d, &p.component)?;
    let sub = inside_of(&e.docs, &reads, d, &c)?;
    let mut on = apart(d);
    let (homes, _) = homes(&mut on, &sub)?;
    let (_, plan) = dissolve_on(&mut on, &p.component, &sub, &homes)?;
    plain(plan)
}

/// Where each part `sub` keeps in its file goes in `d`'s, and the files to
/// copy: each keeps its identity, unless `d` has another document of it there
/// (the sub-assembly used twice, one dissolved and its part changed since).
#[allow(clippy::type_complexity)]
fn homes(
    d: &mut Doc,
    sub: &Doc,
) -> Result<
    (
        BTreeMap<PathBuf, (PathBuf, String)>,
        Vec<(PathBuf, PathBuf, String)>,
    ),
    RpcError,
> {
    let mut to = BTreeMap::new();
    let mut copies = vec![];
    let Some(from) = &sub.inside else {
        return Ok((to, copies));
    };
    let used = used_of(sub, from);
    if used.is_empty() {
        return Ok((to, copies));
    }
    let own = inside::folder_of(d);
    let read = |p: &Path| cad_files::read_meta(p).map(|(m, _)| m);
    for p in used {
        let meta = read(&p).map_err(|e| refuse(e.text()))?;
        let assembly = meta.kind == "assembly";
        let at = own.file(&meta.uid, assembly);
        // the same save of it is there: the one document
        let same = at.is_file() && read(&at).is_ok_and(|m| m.stamp == meta.stamp);
        let (at, uid) = if at.is_file() && !same {
            let uid = uuid::Uuid::now_v7().to_string();
            (own.file(&uid, assembly), uid)
        } else {
            (at, meta.uid)
        };
        if !same {
            copies.push((p.clone(), at.clone(), uid.clone()));
        }
        to.insert(p, (at, uid));
    }
    Ok((to, copies))
}

/// `assembly.dissolve_sub`.
pub fn dissolve(e: &mut Engine, p: pa::DissolveSubParams) -> Answer {
    asm_of(e, p.doc)?;
    let step = p.library_step;
    in_place(e, p.doc, "Dissolve Sub-assembly", step, |d, docs, reads| {
        let (_, c) = to_dissolve(d, &p.component)?;
        let sub = inside_of(docs, reads, d, &c)?;
        let (homes, copies) = homes(d, &sub)?;
        for (from, to, uid) in &copies {
            let new = cad_files::AsNew {
                uid,
                label: None,
                sections: &BTreeMap::new(),
            };
            inside::copy_to(from, to, Some(&new)).map_err(refuse)?;
        }
        dissolve_on(d, &p.component, &sub, &homes).map(|(made, _)| made)
    })
}
