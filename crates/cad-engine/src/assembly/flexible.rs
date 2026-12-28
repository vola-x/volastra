//! A use of a sub-assembly made flexible (`cad_core::assembly::flexible`). What
//! is read of the sub-assembly is one result for all its uses; a flexible one
//! has a result of its own beside it, made of the same bodies where that use
//! keeps them, under the use's own key. So whatever reads a component's result
//! reads that use's, and the sub-assembly is read, solved and meshed once.

use super::*;
use cad_core::assembly::{Bodies, Joint, JointSide, Joints, Kept, Reading, Seat};

/// What a flexible use's result was made of: made again only when either is
/// another.
#[derive(Clone)]
pub struct Flexed {
    of: Arc<Published>,
    seats: Vec<Seat>,
}

/// As [`entity_of`], with which of the components moving inside a flexible use
/// it is on: the entity is then in the frame of that one.
pub(super) fn entity_in(
    st: &State,
    a: &Assembly,
    bodies: &Bodies,
    r: &MateRef,
) -> Result<(Entity, Vec<ObjectName>), cad_words::Text> {
    let e = entity_of(st, a, r)?;
    let on = || -> Option<(Vec<ObjectName>, Placement)> {
        let c = a.component(&r.component)?;
        if c.part.flexible.is_none() || r.datum.is_some() || r.whole() {
            return None;
        }
        let (kind, index) = parse(&r.element)?;
        let body = st.parts.get(&c.part.key())?.body_at(kind, index)?;
        let path = asm::item_of_body(c, body)?;
        // a pattern's copy moves as its seed does
        let which = a.solver_index(c.seed().unwrap_or(&c.name))?;
        let within = bodies.moves_as(which, &path);
        let at = asm::place_in(c.sub.as_deref()?, within)?;
        (!within.is_empty()).then(|| (within.to_vec(), at))
    };
    Ok(match on() {
        Some((within, at)) => (e.placed(&at.inverse()), within),
        None => (e, vec![]),
    })
}

/// Where what `r` is on is in `a`: its component, or the one of those moving
/// inside a flexible one that it is on. Which that is, is said by its path.
pub(super) fn seat_of(st: &State, a: &Assembly, r: &MateRef) -> (Vec<ObjectName>, Placement) {
    let within = entity_in(st, a, &a.bodies(), r).map_or_else(|_| vec![], |(_, within)| within);
    let at = a.place_within(&r.component, &within).unwrap_or_default();
    (within, at)
}

/// What moves inside an assembly and what holds that, for a use of it that is
/// flexible. A mate it does not meet itself holds nothing there either.
pub(crate) fn joints_of(d: &Doc) -> Joints {
    let st = state(d);
    let a = view(d);
    let bodies = a.bodies();
    let side = |r: &MateRef| {
        let (entity, within) = entity_in(st, &a, &bodies, r).ok()?;
        Some(JointSide { entity, within })
    };
    Joints {
        movers: a
            .components
            .iter()
            .filter(|c| !c.fixed && !c.out() && !c.part.missing)
            .filter(|c| st.analysis.base.as_ref() != Some(&c.name))
            .map(|c| c.name.clone())
            .collect(),
        mates: mates(d)
            .zip(&a.mates)
            .filter(|(_, v)| {
                let met = !matches!(
                    v.status,
                    MateStatus::Broken { .. } | MateStatus::Conflicting
                );
                met && !v.suppressed
            })
            .filter_map(|((_, m), v)| {
                Some(Joint {
                    first: side(&v.first)?,
                    second: side(&v.second)?,
                    relative: m.relative.unwrap_or_default(),
                    mate: CoreMate {
                        status: Default::default(),
                        ..v.clone()
                    },
                })
            })
            .collect(),
        inside: components(d)
            .filter(|(_, c)| c.part.flexible.is_some())
            .filter_map(|(id, c)| {
                let joints = st.parts.get(&c.part.key())?.joints.as_deref()?;
                Some((d.name_of(id), joints.clone()))
            })
            .collect(),
    }
}

/// A result asked for by a use that is flexible: with what is loose in it,
/// which one nothing moves in now does not say unasked.
pub(super) fn asked_flexibly(p: &mut Published, d: &Doc, link: &PartLink) {
    if link.flexible.is_some() && p.joints.is_none() && d.assembly.is_some() {
        p.joints = Some(Arc::new(joints_of(d)));
    }
}

/// `base` as a use of it keeps its insides.
fn flexed(base: &Arc<Published>, seats: &[Seat], held: Option<&Published>) -> Published {
    let mut p = (**base).clone();
    p.flexed = Some(Flexed {
        of: base.clone(),
        seats: seats.to_vec(),
    });
    let (Some(inner), Some(joints)) = (&base.inner, &base.joints) else {
        return p;
    };
    let mut now = inner.clone();
    for path in joints.paths() {
        if let Some(s) = seats.iter().find(|s| s.path == path) {
            asm::put_inner(&mut now, &path, s.placement);
        }
    }
    let kept: BTreeMap<&str, &PublishedBody> = held
        .iter()
        .flat_map(|h| &h.bodies)
        .map(|b| (b.version.as_str(), b))
        .collect();
    let moved: Vec<(usize, cad_occt::Matrix)> = asm::moved_inside(inner, &now)
        .into_iter()
        .flat_map(|(bodies, by)| bodies.map(move |k| (k, matrix_of(&by))))
        .filter(|(k, _)| *k < base.bodies.len())
        .collect();
    let there: Vec<Option<PublishedBody>> = moved
        .par_iter()
        .map(|(k, matrix)| {
            let b = &base.bodies[*k];
            let by: Vec<u64> = matrix.iter().map(|x| x.to_bits()).collect();
            let of = format!("{}/{by:x?}", b.version);
            let version = format!("f{:x}", xxhash_rust::xxh3::xxh3_128(of.as_bytes()));
            let shape = match kept.get(version.as_str()) {
                Some(b) => b.shape.clone(),
                None => cad_topo::moved(0, "", &b.shape, *matrix, false).ok()?,
            };
            Some(PublishedBody {
                shape,
                version,
                mesh_of: b
                    .mesh_of
                    .as_ref()
                    .map(|m| cad_protocol::methods::part::MeshOf {
                        at: after(matrix, &m.at),
                        ..m.clone()
                    }),
                ..b.clone()
            })
        })
        .collect();
    for ((k, _), b) in moved.iter().zip(there) {
        if let Some(b) = b {
            p.bodies[*k] = b;
        }
    }
    p.inner = Some(now);
    p
}

/// Each flexible use's own result up to date with what is read of its
/// sub-assembly and where it keeps its insides. Nothing where there is none.
pub(super) fn flex(d: &mut Doc) {
    if !components(d).any(|(_, c)| c.part.flexible.is_some()) {
        return;
    }
    // each names itself, a copy of another too, or the two would be one
    let named: Vec<(ObjectId, ObjectName)> = components(d)
        .filter(|(_, c)| c.pattern.is_none() && c.part.flexible.is_some())
        .map(|(id, c)| (id, d.name_of(id), &c.part.flexible))
        .filter(|(_, own, as_)| as_.as_ref() != Some(own))
        .map(|(id, own, _)| (id, own))
        .collect();
    if !named.is_empty() {
        d.model.outside(|m| {
            for (id, own) in named {
                let _ = m.set(id, |o| {
                    if let Feature::Component(c) = &mut o.data {
                        c.part.flexible = Some(own);
                    }
                });
            }
        });
    }
    let uses: Vec<(String, String, Vec<Seat>)> = components(d)
        .filter(|(_, c)| c.pattern.is_none() && c.part.flexible.is_some())
        .map(|(_, c)| {
            let seats = c.kept.as_ref().map(|k| k.seats.clone());
            (c.part.key(), c.part.shared_key(), seats.unwrap_or_default())
        })
        .collect();
    for (key, shared, seats) in uses {
        let st = state_mut(d);
        if st.missing.contains(&shared) {
            st.missing.insert(key);
            continue;
        }
        st.missing.remove(&key);
        let Some(base) = st.parts.get(&shared).cloned() else {
            continue;
        };
        let held = st.parts.get(&key).cloned();
        let made_of = held.as_ref().and_then(|h| h.flexed.as_ref());
        if made_of.is_some_and(|f| Arc::ptr_eq(&f.of, &base) && f.seats == seats) {
            continue;
        }
        let p = Arc::new(flexed(&base, &seats, held.as_deref()));
        let same = held
            .as_ref()
            .is_some_and(|h| h.versions() == p.versions() && h.joints == p.joints);
        if same {
            st.parts.insert(key, p);
        } else {
            st.put(key, p);
        }
    }
}

/// Where a solve put what moves inside the flexible uses, written to each.
/// Whether any of it moved.
pub(super) fn seat(
    m: &mut Model<Feature>,
    ids: &[ObjectId],
    bodies: &Bodies,
    after: &[Placement],
) -> bool {
    let mut any = false;
    for ((k, path, now), (_, _, was)) in bodies.seats(after).zip(bodies.seats(&bodies.placements)) {
        if now.near(&was, 1e-10) {
            continue;
        }
        any = true;
        let _ = m.set(ids[k], |o| {
            if let Feature::Component(c) = &mut o.data {
                let seats = &mut c.kept.get_or_insert_default().seats;
                match seats.iter_mut().find(|s| s.path == path) {
                    Some(s) => s.placement = now,
                    None => seats.push(Seat {
                        path: path.to_vec(),
                        placement: now,
                    }),
                }
            }
        });
    }
    any
}

/// What each mate with limits inside a flexible use is at, kept with the use.
pub(super) fn keep_reads(d: &mut Doc, a: &Assembly, outside: bool) {
    let bodies = a.bodies();
    if bodies.riders.is_empty() {
        return;
    }
    let mut now: BTreeMap<usize, Vec<Reading>> = BTreeMap::new();
    for j in &bodies.joints {
        if let Some(value) = j.constraint.value(&bodies.placements) {
            now.entry(j.component).or_default().push(Reading {
                path: j.path.clone(),
                value,
            });
        }
    }
    let set: Vec<(ObjectId, Vec<Reading>)> = components(d)
        .enumerate()
        .filter_map(|(k, (id, c))| {
            let now = now.remove(&k)?;
            let was = c.kept.as_ref().map_or(&[][..], |k| &k.reads);
            let same = was.len() == now.len()
                && was
                    .iter()
                    .zip(&now)
                    .all(|(a, b)| a.path == b.path && (a.value - b.value).abs() < 1e-9);
            (!same).then_some((id, now))
        })
        .collect();
    let write = |m: &mut Model<Feature>| {
        for (id, reads) in set {
            let _ = m.set(id, |o| {
                if let Feature::Component(c) = &mut o.data {
                    c.kept.get_or_insert_default().reads = reads;
                }
            });
        }
    };
    match outside {
        true => d.model.outside(write),
        false => write(&mut d.model),
    }
}

/// What a mate inside a flexible use was last at, as that use keeps it; `ids`
/// the components in order.
fn was_at(d: &Doc, ids: &[ObjectId], j: &asm::Inside) -> Option<f64> {
    let Some(Feature::Component(c)) = d.model.doc.get(ids[j.component]).map(|o| &o.data) else {
        return None;
    };
    let reads = &c.kept.as_ref()?.reads;
    Some(reads.iter().find(|r| r.path == j.path)?.value)
}

/// Whether limits inside a flexible use no longer hold what it was at. Where
/// its parts are does not always say: 60° with a minimum of 100° alone is met,
/// as 420°.
pub(super) fn past_limits(d: &Doc) -> bool {
    if !components(d).any(|(_, c)| c.kept.is_some()) {
        return false;
    }
    let ids: Vec<ObjectId> = components(d).map(|(id, _)| id).collect();
    (view(d).bodies().joints.iter())
        .any(|j| was_at(d, &ids, j).is_some_and(|was| j.nearest_end(was).is_some()))
}

/// Limits a sub-assembly's own mates now have that leave out what a flexible
/// use of it was at take that use to the nearer of them, as [`into_limits`]
/// does for the assembly's own.
pub(super) fn into_limits_inside(d: &mut Doc, outside: bool) {
    if !components(d).any(|(_, c)| c.kept.is_some()) {
        return;
    }
    find_sides(d);
    let a = view(d);
    let found = live(d, &a);
    let ids: Vec<ObjectId> = components(d).map(|(id, _)| id).collect();
    let after = (found.bodies).into_limits(&found.constraints, |j| was_at(d, &ids, j));
    if let Some(after) = after {
        place(d, outside, &ids, &found.bodies, &after);
    }
}

/// Everything where the app's own solve of a drag had it.
pub(super) fn put(d: &mut Doc, p: &pa::MoveParams) {
    let a = view(d);
    let bodies = a.bodies();
    let ids: Vec<ObjectId> = components(d).map(|(id, _)| id).collect();
    let which = |name: &ObjectName, within: &[ObjectName]| {
        let k = a.solver_index(name)?;
        match within {
            [] => Some(k),
            path => bodies.rider(k, path),
        }
    };
    let dragged = which(&p.component, &p.within).map(|k| (k, p.placement));
    let others = p.others.iter();
    let to: Vec<(usize, Placement)> = dragged
        .into_iter()
        .chain(others.filter_map(|o| Some((which(&o.component, &o.within)?, o.placement))))
        .collect();
    let after = bodies.put(&to);
    place(d, false, &ids, &bodies, &after);
}

/// `assembly.set_flexible`: uses of sub-assemblies made flexible, each keeping
/// its insides where its sub-assembly has them now, or rigid again as the
/// sub-assembly has them. One undo step.
pub fn set(e: &mut Engine, p: pa::FlexibleParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    not_a_copy(d, &p.components)?;
    let a = view(d);
    let mut uses: Vec<(ObjectId, ObjectName, Arc<Published>)> = vec![];
    for n in &p.components {
        let id = component_id(d, n).ok_or_else(gone)?;
        let c = a.component(n).ok_or_else(gone)?;
        if c.part.flexible.is_some() == p.flexible {
            continue;
        }
        let base = state(d)
            .parts
            .get(&c.part.shared_key())
            .filter(|b| !p.flexible || b.moves)
            .ok_or_else(|| refuse(words::nothing_inside_name_can_move(c.display_name())))?;
        uses.push((id, n.clone(), base.clone()));
    }
    let d = e.doc_mut(p.doc)?;
    if uses.is_empty() {
        return result(d, None);
    }
    let step = if p.flexible {
        "Make Flexible"
    } else {
        "Make Rigid"
    };
    in_step(d, step, |d| {
        let turned = turned_with(d, &uses);
        for (id, name, base) in &uses {
            let seats = || {
                let inner = base.inner.as_deref()?;
                let paths = base.joints.as_ref()?.paths();
                Some(
                    paths
                        .into_iter()
                        .filter_map(|path| {
                            let placement = asm::inner_at(inner, &path)?.placement;
                            Some(Seat { path, placement })
                        })
                        .collect(),
                )
            };
            d.model
                .set(*id, |o| {
                    if let Feature::Component(c) = &mut o.data {
                        c.part.flexible = p.flexible.then(|| name.clone());
                        c.kept = p.flexible.then(|| Kept {
                            seats: seats().unwrap_or_default(),
                            reads: vec![],
                        });
                    }
                })
                .map_err(|e| refuse(e.text()))?;
        }
        for (id, about) in turned {
            d.model
                .set(id, |o| {
                    if let Feature::Mate(m) = &mut o.data
                        && let Some(l) = &mut m.limits
                    {
                        l.about = Some(about);
                    }
                })
                .map_err(|e| refuse(e.text()))?;
        }
        sync_copies(d)?;
        solve(d, false);
        Ok(())
    })?;
    finish(e, p.doc, None)
}

/// What each limited angle on something moving inside `uses` turns about, said
/// from the other frame: of what moves there while the use is flexible, of the
/// use while it is not.
fn turned_with(
    d: &Doc,
    uses: &[(ObjectId, ObjectName, Arc<Published>)],
) -> Vec<(ObjectId, asm::Turning)> {
    let st = state(d);
    mates(d)
        .filter_map(|(id, m)| {
            let about = m.limits.as_ref()?.about?;
            let (use_id, _, base) = uses.iter().find(|(_, n, _)| *n == m.first.component)?;
            let Some(Feature::Component(c)) = d.model.doc.get(*use_id).map(|o| &o.data) else {
                return None;
            };
            let element = mate_ref(d, id, false, &m.first).element;
            let (kind, index) = parse(&element)?;
            let held = st.parts.get(&c.part.key())?;
            let inner = base.inner.as_deref()?;
            let path = asm::item_in(inner, held.body_at(kind, index)?)?;
            let movers = base.joints.as_ref()?.paths();
            let within = (1..=path.len())
                .rev()
                .map(|n| &path[..n])
                .find(|p| movers.iter().any(|m| m == p))?;
            let at = asm::place_in(inner, within)?;
            Some((
                id,
                match c.part.flexible {
                    Some(_) => about.placed(&at),
                    None => about.placed(&at.inverse()),
                },
            ))
        })
        .collect()
}

/// Whether the assembly, or what it reads, uses the sub-assembly `{path, uid}`
/// flexibly: its own engine is then asked what moves in it.
pub(super) fn uses_flexibly(d: &Doc, path: &Option<PathBuf>, uid: &Option<String>) -> bool {
    components(d).any(|(_, c)| {
        c.part.flexible.is_some()
            && match (&c.part.path, path) {
                (Some(a), Some(b)) => same_file(a, b),
                _ => c.part.uid.is_some() && c.part.uid == *uid,
            }
    }) || state(d)
        .subs
        .values()
        .any(|sub| uses_flexibly(sub, path, uid))
}
