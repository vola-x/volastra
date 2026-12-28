//! The ids a file from before [`crate::pieces`] gave the bodies of a feature
//! that left several of one, kept as that file has them.
//!
//! Those ids were numbers, in the order OCCT listed the pieces. A body's id is
//! what its name, its material, a later feature, a display state, an assembly
//! and a drawing know it by, so a file rebuilt with new ones lost its bodies'
//! names and every feature that took a piece by its body. The file keeps each
//! feature's bodies as it was saved, and each piece's faces say what it was made
//! from, so which id each has by the rules now is worked out from them, before
//! anything is built. The feature keeps the two side by side ([`SAVED_IDS`]) and
//! its builds give a piece the id it was saved with. No size or place is asked,
//! then or later: a piece goes on being told by what it was made from.

use crate::bodies::{Bodies, Body, MADE, made_body, maker_of, piece_body};
use crate::cut::Pieces;
use crate::pieces::{Piece, Sources, told};
use crate::{Built, Feature};
use cad_model::{Document, Object, ObjectId};
use cad_topo::NamedShape;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// The attribute a feature of such a file carries: `[id now, id saved]` for
/// each piece, in the order they were saved in, which is what numbers those
/// with no name of their own and which body an old merge goes into
/// ([`crate::KEEPS_BODIES`]).
pub const SAVED_IDS: &str = "saved_ids";

/// The attribute a Knit carries whose file kept apart surfaces that a newer
/// engine sews together: which of them each body was sewn from,
/// by their places in what it knits. They were a hair apart, further than edges
/// were sewn then and nearer than they are now, and features after
/// it take each by itself. So each body goes on being sewn alone, until what it
/// knits is changed. Sewing at the old tolerance is not the same: the surfaces
/// themselves are built nearer each other than they were.
pub const SEWN_APART: &str = "sewn_apart";

/// What the engine notes on a feature of an older file, never the user's: a
/// merge compares neither.
pub const NOTES: [&str; 2] = [SAVED_IDS, SEWN_APART];

/// Which surfaces a Knit sews into each body, by their places among them.
pub type Sets = Vec<Vec<usize>>;

/// The [`SEWN_APART`] of `object`.
pub(crate) fn sewn_apart(object: &Object<Feature>) -> Option<Sets> {
    serde_json::from_value(object.attrs.get(SEWN_APART)?.clone()).ok()
}

/// Which of `surfaces` each body was sewn from that the file has of `object`, in
/// `last`, its result there: where they are more bodies than the `now` it leaves.
/// Told by where their faces are, as [`by_shape`] does, never by their names.
/// None where any cannot be told.
pub(crate) fn sets_saved(
    object: ObjectId,
    surfaces: &[&NamedShape],
    last: Option<&Built>,
    now: usize,
) -> Option<Sets> {
    let Some(Built::Solid { bodies, .. }) = last else {
        return None;
    };
    let was = left(object, bodies, None);
    if was.len() <= now {
        return None;
    }
    // how far a face may be from where it was, as a share of its size: a blend
    // is built a little otherwise than it was; and how much nearer that is than
    // any face of another body
    const NEAR: f64 = 0.25;
    const CLEARLY: f64 = 4.0;
    // each face's area and middle
    let faces = |s: &NamedShape| -> Option<Vec<(f64, [f64; 3])>> {
        (1..=s.faces.len() as u32)
            .map(|f| s.shape.face_props(f).ok())
            .collect()
    };
    let mut there = vec![];
    for (k, (_, s)) in was.iter().enumerate() {
        there.extend(faces(s)?.into_iter().map(|f| (k, f)));
    }
    let mut sets: Sets = vec![vec![]; was.len()];
    for (i, s) in surfaces.iter().enumerate() {
        let mut of = None;
        for (area, at) in faces(s)? {
            let long = area.abs().sqrt().max(1e-6);
            let off = |(a, p): &(f64, [f64; 3])| {
                let apart: f64 = (0..3).map(|k| (at[k] - p[k]).abs()).sum();
                apart / long + (area - a).abs() / area.abs().max(a.abs()).max(1e-9)
            };
            let mut nearest = vec![f64::INFINITY; was.len()];
            for (k, f) in &there {
                nearest[*k] = nearest[*k].min(off(f));
            }
            let k = (0..nearest.len()).min_by(|a, b| nearest[*a].total_cmp(&nearest[*b]))?;
            let near = nearest[k];
            let other = |o: usize| o != k && nearest[o] < (near * CLEARLY).max(1e-6);
            if near > NEAR || (0..nearest.len()).any(other) || of.is_some_and(|of| of != k) {
                return None;
            }
            of = Some(k);
        }
        sets[of?].push(i);
    }
    sets.iter().all(|s| !s.is_empty()).then_some(sets)
}

/// The last geometry engine that numbered pieces: a file built by a later one
/// has the ids it has now. A few files say 65 and have them too, from the
/// branch this was made on: worked out again, each comes to the id it has.
pub const NUMBERED_UNTIL: u32 = 67;

/// The id the `n`-th piece (from 1) of body `source` had while they were
/// numbered.
fn numbered(feature: u64, source: ObjectId, n: u32) -> ObjectId {
    let h = cad_topo::IdHasher::new("piece of a body")
        .number(source.0)
        .number(n as u64)
        .finish()
        .0 as u64;
    ObjectId(MADE | ((feature & 0x7fff_ffff) << 32) | (h & 0xffff_ffff))
}

/// What `object`'s builds are to give each of its bodies back as, for
/// [`SAVED_IDS`]: from `built`, its result as a file from before kept it. None
/// where every id is what it was.
pub fn adopt(
    doc: &Document<Feature>,
    object: &Object<Feature>,
    built: &Built,
) -> Option<serde_json::Value> {
    let Built::Solid {
        bodies,
        tool,
        refs,
        pieces,
        ..
    } = built
    else {
        return None;
    };
    let feature = object.id.0;
    let sources = Sources::new(crate::drawn(doc, &object.data), refs, tool.as_ref());
    let mut out: Vec<(ObjectId, ObjectId)> = vec![];
    // the pieces of one body, each with the id it was saved with and whether
    // it is a body: which has which id now
    let group = |source: ObjectId, own: bool, of: Vec<(ObjectId, bool, NamedShape)>| {
        let mut out: Vec<(usize, ObjectId, ObjectId)> = vec![];
        let was: Vec<(ObjectId, bool)> = of.iter().map(|(id, kept, _)| (*id, *kept)).collect();
        let shapes = of.into_iter().map(|(.., s)| s).collect();
        let mut first = true;
        for Piece { shape, key, at } in told(feature, own, shapes, &sources, None) {
            let (saved, kept) = was[at];
            // one a mutual Cut left whole has no other to be told from
            let key = if was.len() > 1 {
                key
            } else {
                Default::default()
            };
            let beside = own && source.0 == feature && !sources.is_first(&shape);
            let now = if kept && first && !beside {
                source
            } else {
                piece_body(feature, source, key)
            };
            first &= !kept;
            out.push((at, now, saved));
        }
        out.sort_by_key(|(at, ..)| *at);
        out.into_iter().map(|(_, now, saved)| (now, saved))
    };
    if let Some(cut) = pieces {
        for source in &cut.sources {
            let of = cut.list.iter().filter(|x| x.source == *source);
            let of = of.map(|x| (x.id, x.body.is_some(), x.shape.clone()));
            out.extend(group(*source, false, of.collect()));
        }
    } else {
        for b in bodies.iter().filter(|b| b.changed_by.0 == feature) {
            let rest = (1..)
                .map_while(|n| {
                    let set = matches!(object.data, Feature::OffsetSurface(_))
                        .then(|| made_body(feature, b.id, n));
                    bodies
                        .get(numbered(feature, b.id, n))
                        .or_else(|| bodies.get(set?))
                })
                .map(|p| (p.id, true, p.shape.clone()));
            let of: Vec<_> = std::iter::once((b.id, true, b.shape.clone()))
                .chain(rest)
                .collect();
            let own = maker_of(b.id).0 == feature;
            if of.len() > 1 {
                out.extend(group(b.id, own, of));
            } else if b.id.0 == feature && !sources.is_first(&b.shape) {
                out.push((sources.apart(feature, b.id, &b.shape), b.id));
            }
        }
    }
    // none to keep where all are as they were and as they are listed
    let same = out.iter().all(|(now, saved)| now == saved);
    (!same).then(|| {
        out.iter()
            .map(|(now, saved)| serde_json::json!([now.0, saved.0]))
            .collect()
    })
}

/// A file built by an older geometry engine, as it is built again whole. The newer engine may name a feature's faces otherwise (a
/// face in two that was one), and what tells its pieces apart is their faces: so
/// which piece each is cannot be worked out from the names the file has. But
/// nothing else has changed, so each piece is where it was and as big: each
/// takes the id of the one saved there. That is all the size and place of a piece
/// are ever asked for. What each is told by from now on is found with it, for the
/// document to keep ([`SAVED_IDS`]).
#[derive(Debug, Default)]
pub struct Upgrade(Mutex<Found>);

/// What an [`Upgrade`] found.
#[derive(Clone, Debug, Default)]
pub struct Found {
    /// Every feature built so far and its [`SAVED_IDS`], none where it needs
    /// none.
    pub ids: BTreeMap<ObjectId, Option<serde_json::Value>>,
    /// The Knits that keep surfaces apart, each with its [`SEWN_APART`].
    pub apart: BTreeMap<ObjectId, serde_json::Value>,
}

impl Upgrade {
    /// What it has found so far.
    pub fn found(&self) -> Found {
        let found = self.0.lock().unwrap_or_else(|e| e.into_inner());
        found.clone()
    }

    /// The Knit `object` sews each of `sets` alone, as its file has them.
    pub(crate) fn keep_apart(&self, object: ObjectId, sets: &Sets) {
        let mut found = self.0.lock().unwrap_or_else(|e| e.into_inner());
        found.apart.insert(object, serde_json::json!(sets));
    }

    fn note(&self, object: ObjectId, table: &[(ObjectId, ObjectId)]) {
        let same = table.iter().all(|(now, saved)| now == saved);
        let table = (!same).then(|| {
            table
                .iter()
                .map(|(now, saved)| serde_json::json!([now.0, saved.0]))
                .collect()
        });
        let mut found = self.0.lock().unwrap_or_else(|e| e.into_inner());
        found.ids.insert(object, table);
    }
}

/// Each of a feature's pieces and the id it has: a Cut's, those it deletes too;
/// any other's, the bodies it changed.
fn left<'a>(
    feature: ObjectId,
    bodies: &'a Bodies,
    pieces: Option<&'a Pieces>,
) -> Vec<(ObjectId, &'a NamedShape)> {
    match pieces {
        Some(cut) => cut.list.iter().map(|x| (x.id, &x.shape)).collect(),
        None => bodies
            .iter()
            .filter(|b| b.changed_by == feature)
            .map(|b| (b.id, &b.shape))
            .collect(),
    }
}

/// How many faces, edges and corners a piece has, and the box round its corners.
fn outline(s: &NamedShape) -> ([usize; 3], [f64; 6]) {
    let t = &s.topology;
    let mut round = [f64::INFINITY; 6];
    for p in &t.vertices {
        for k in 0..3 {
            round[k] = round[k].min(p[k]);
            round[k + 3] = round[k + 3].min(-p[k]);
        }
    }
    ([t.faces.len(), t.edges.len(), t.vertices.len()], round)
}

/// The id each of `now` has by the rules, with the one it was saved with: of
/// `was`, the piece it is. In the order they were saved in. Nothing where the
/// feature left none then.
fn by_shape(
    feature: u64,
    was: &[(ObjectId, &NamedShape)],
    now: &[(ObjectId, &NamedShape)],
) -> Vec<(ObjectId, ObjectId)> {
    let mut is: Vec<Option<usize>> = vec![None; was.len()];
    let mut taken = vec![false; now.len()];
    if let ([_], [_]) = (was, now) {
        (is[0], taken[0]) = (Some(0), true);
    }
    // the same to the last corner, and no other like it: almost every one
    let then: Vec<_> = was.iter().map(|(_, s)| outline(s)).collect();
    let here: Vec<_> = now.iter().map(|(_, s)| outline(s)).collect();
    let alike = |a: &([usize; 3], [f64; 6]), b: &([usize; 3], [f64; 6])| {
        a.0 == b.0 && (0..6).all(|k| (a.1[k] - b.1[k]).abs() < 1e-5)
    };
    for (i, a) in then.iter().enumerate() {
        if is[i].is_some() {
            continue;
        }
        let mut like = (0..now.len()).filter(|j| alike(a, &here[*j]));
        if let (Some(j), None) = (like.next(), like.next())
            && then.iter().filter(|b| alike(b, &here[j])).count() == 1
        {
            (is[i], taken[j]) = (Some(j), true);
        }
    }
    // the others by how big they are and where their middle is, nearest first
    let weigh = |s: &NamedShape| s.shape.weigh().ok();
    let mut near: Vec<(f64, f64, usize, usize)> = vec![];
    let rest: Vec<_> = (0..now.len())
        .filter(|j| !taken[*j])
        .filter_map(|j| Some((j, weigh(now[j].1)?)))
        .collect();
    for i in (0..was.len()).filter(|i| is[*i].is_none()) {
        let Some(a) = weigh(was[i].1) else { continue };
        for (j, b) in &rest {
            let long = (0..3)
                .map(|k| (a.high[k] - a.low[k]).abs())
                .fold(a.area.sqrt(), f64::max)
                .max(1e-6);
            let off: f64 = (0..3).map(|k| (a.centre[k] - b.centre[k]).abs()).sum();
            let more = |x: f64, y: f64| (x - y).abs() / x.abs().max(y.abs()).max(1e-9);
            let size = more(a.volume, b.volume) + more(a.area, b.area);
            near.push((off / long + size, off / long, i, *j));
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    // a sliver, as thin as the tolerance, weighs what it likes: last, by where
    // it is alone
    for (apart, size) in [(0.01, true), (0.25, false)] {
        for &(both, off, i, j) in &near {
            let far = if size { both } else { off };
            if far < apart && is[i].is_none() && !taken[j] {
                (is[i], taken[j]) = (Some(j), true);
            }
        }
    }
    let mut out: Vec<(ObjectId, ObjectId)> = (is.iter().zip(was))
        .filter_map(|(j, (saved, _))| Some((now[(*j)?].0, *saved)))
        .collect();
    // one that was not there then has an id of its own
    let mut used: HashSet<ObjectId> = was.iter().map(|(id, _)| *id).collect();
    for (j, (id, _)) in now.iter().enumerate().filter(|(j, _)| !taken[*j]) {
        let mut n = j as u32;
        let mut own = *id;
        while !used.insert(own) {
            own = made_body(feature, own, n);
            n += 1;
        }
        out.push((*id, own));
    }
    out
}

/// What `object` built, each body under the id it was saved with
/// ([`SAVED_IDS`]): in an `upgrade`, that of the piece of `last`, its result as
/// the file has it, that it is.
pub(crate) fn as_saved(
    object: &Object<Feature>,
    bodies: &mut Bodies,
    pieces: &mut Option<Arc<Pieces>>,
    last: Option<&Built>,
    upgrade: Option<&Upgrade>,
) {
    let shapes = match (last, upgrade) {
        (
            Some(Built::Solid {
                bodies: b,
                pieces: p,
                ..
            }),
            Some(upgrade),
        ) => {
            let was = left(object.id, b, p.as_deref());
            let now = left(object.id, bodies, pieces.as_deref());
            (!was.is_empty()).then(|| {
                let table = by_shape(object.id.0, &was, &now);
                upgrade.note(object.id, &table);
                table
            })
        }
        _ => None,
    };
    let kept = || {
        let table = object.attrs.get(SAVED_IDS)?;
        let table: Vec<(u64, u64)> = serde_json::from_value(table.clone()).ok()?;
        let ids = |(now, saved)| (ObjectId(now), ObjectId(saved));
        Some(table.into_iter().map(ids).collect())
    };
    let Some(table): Option<Vec<(ObjectId, ObjectId)>> = shapes.or_else(kept) else {
        return;
    };
    let place: HashMap<ObjectId, usize> = table
        .iter()
        .enumerate()
        .map(|(k, (now, _))| (*now, k))
        .collect();
    let saved = |id: ObjectId| place.get(&id).map_or(id, |k| table[*k].1);
    // where each of them stands, and those there in the order they were saved
    let at: Vec<usize> = (0..bodies.0.len())
        .filter(|k| {
            let b = &bodies.0[*k];
            b.changed_by == object.id && place.contains_key(&b.id)
        })
        .collect();
    let mut of: Vec<Body> = at.iter().map(|k| bodies.0[*k].clone()).collect();
    of.sort_by_key(|b| place[&b.id]);
    // what the body was made from goes with its id: the piece that has the
    // id is that body, every other one taken off it
    let made_from: HashMap<ObjectId, Option<ObjectId>> =
        of.iter().map(|b| (b.id, b.from)).collect();
    for (k, mut b) in at.into_iter().zip(of) {
        let now = b.id;
        b.id = saved(now);
        if b.id != now {
            b.from = match made_from.get(&b.id) {
                Some(from) => *from,
                None if table.iter().any(|(_, was)| *was == now) => Some(now),
                None => b.from,
            };
        }
        bodies.0[k] = b;
    }
    if let Some(pieces) = pieces {
        for x in &mut Arc::make_mut(pieces).list {
            x.id = saved(x.id);
            x.body = x.body.map(saved);
        }
    }
}
