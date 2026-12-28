//! What a [`SplineMesher`] made of faces lately, kept for the next mesh, as `cpp/kept_faces.h` keeps BRepMesh's: a feature
//! changes a few of a body's faces and the view meshes the body whole.
//!
//! A mesher is given a face's numbers and a tolerance and reads nothing else, so
//! what it made is found again by a digest of 128 bits of them all ([`Key`]).
//! Nothing makes an entry out of date: anything that changes the triangles
//! changes the numbers, and those are another entry. At most [`KEPT`] bytes are
//! kept, those used longest ago let go first.

use crate::mesh::{Elementary, FaceTriangles, SplineFace, SplineMesher, TrimPoint};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

/// Bytes kept at most.
const KEPT: usize = 32 << 20;

/// What a kept face takes beside its numbers, roughly.
const EACH: usize = 300;

/// 128 bits that tell what was put into them from anything else.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key(u64, u64);

impl Key {
    fn new() -> Key {
        Key(0x243F_6A88_85A3_08D3, 0x1319_8A2E_0370_7344)
    }

    fn put(&mut self, v: u64) {
        self.0 = (self.0 ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 ^= self.0 >> 32;
        self.1 = self.1.wrapping_add(v).wrapping_mul(0xD6E8_FEB8_6659_FD93);
        self.1 ^= self.1 >> 29;
    }

    fn put_all<'a>(&mut self, of: impl ExactSizeIterator<Item = &'a f64>) {
        self.put(of.len() as u64);
        for x in of {
            self.put(x.to_bits());
        }
    }

    fn put_points<const N: usize>(&mut self, of: &[[f64; N]]) {
        self.put(of.len() as u64);
        for x in of.iter().flatten() {
            self.put(x.to_bits());
        }
    }

    /// Everything a mesher reads of `face`: all but which it is among the
    /// shape's faces, and which are beside it.
    fn of(mesher: SplineMesher, face: &SplineFace, deflection: f64) -> Key {
        let SplineFace {
            face: _,
            degree,
            knots_u,
            knots_v,
            poles,
            weights,
            loops,
            reversed,
            points,
            shared,
            neighbours: _,
            offset,
            elementary,
        } = face;
        let mut k = Key::new();
        k.put(mesher.0 as usize as u64);
        k.put(deflection.to_bits());
        k.put(degree[0] as u64);
        k.put(degree[1] as u64);
        k.put_all(knots_u.iter());
        k.put_all(knots_v.iter());
        k.put_points(poles);
        k.put(weights.is_some() as u64);
        k.put_all(weights.iter().flatten().collect::<Vec<_>>().into_iter());
        k.put(loops.len() as u64);
        for l in loops {
            k.put_points(l);
        }
        k.put(*reversed as u64);
        k.put(points.len() as u64);
        for l in points {
            k.put_points(l);
        }
        k.put(shared.len() as u64);
        for l in shared {
            k.put(l.len() as u64);
            for &x in l {
                k.put(x as u64);
            }
        }
        k.put(offset.to_bits());
        k.put(elementary.is_some() as u64);
        if let Some(Elementary {
            kind,
            origin,
            x,
            y,
            z,
            r1,
            r2,
        }) = elementary
        {
            k.put(*kind as u64);
            k.put_points(&[*origin, *x, *y, *z]);
            k.put_all([r1, r2].into_iter());
        }
        k
    }
}

struct Entry {
    /// None where the mesher gave the face back.
    made: Option<Arc<FaceTriangles>>,
    bytes: usize,
    used: u64,
}

#[derive(Default)]
struct Store {
    faces: HashMap<Key, Entry>,
    /// Each face by when it was used last.
    order: BTreeMap<u64, Key>,
    bytes: usize,
    clock: u64,
}

/// Whether any are kept, BRepMesh's too ([`crate::keep_faces`]).
static ON: AtomicBool = AtomicBool::new(true);

pub(crate) fn keep(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub(crate) fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

static STORE: LazyLock<Mutex<Store>> = LazyLock::new(Default::default);

fn store() -> MutexGuard<'static, Store> {
    STORE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lets go of them all.
pub(crate) fn forget() {
    let gone = std::mem::take(&mut *store());
    drop(gone);
}

/// How many bytes are kept, about.
pub(crate) fn bytes() -> usize {
    store().bytes
}

/// `face` meshed by `mesher` at `deflection`: what it made of the same face
/// lately, else what it makes of it now.
pub(crate) fn meshed(
    mesher: SplineMesher,
    face: &SplineFace,
    deflection: f64,
) -> Option<Arc<FaceTriangles>> {
    if !on() {
        return (mesher.0)(face, deflection).map(Arc::new);
    }
    let key = Key::of(mesher, face, deflection);
    {
        let mut s = store();
        let Store {
            faces,
            order,
            clock,
            ..
        } = &mut *s;
        if let Some(e) = faces.get_mut(&key) {
            *clock += 1;
            order.remove(&e.used);
            order.insert(*clock, key);
            e.used = *clock;
            return e.made.clone();
        }
    }
    let made = (mesher.0)(face, deflection).map(Arc::new);
    let bytes = EACH
        + made.as_ref().map_or(0, |m| {
            (m.positions.capacity() + m.normals.capacity()) * size_of::<f32>()
                + m.trim.capacity() * size_of::<TrimPoint>()
        });
    if bytes > KEPT / 2 {
        return made;
    }
    // what is let go of is freed once the lock is
    let mut gone = vec![];
    let mut s = store();
    s.clock += 1;
    let used = s.clock;
    let entry = Entry {
        made: made.clone(),
        bytes,
        used,
    };
    s.order.insert(used, key);
    if let Some(same) = s.faces.insert(key, entry) {
        s.bytes -= same.bytes;
        s.order.remove(&same.used);
        gone.push(same);
    }
    s.bytes += bytes;
    // no more than there is no room for: a quarter at once would keep the mesh
    // waiting on this thread
    while s.bytes > KEPT {
        let Some((_, longest_ago)) = s.order.pop_first() else {
            break;
        };
        if let Some(e) = s.faces.remove(&longest_ago) {
            s.bytes -= e.bytes;
            gone.push(e);
        }
    }
    drop(s);
    drop(gone);
    made
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    static MADE: AtomicUsize = AtomicUsize::new(0);

    /// A triangle as high as the tolerance; none of a face turned round.
    fn mesher(face: &SplineFace, tolerance: f64) -> Option<FaceTriangles> {
        MADE.fetch_add(1, Ordering::Relaxed);
        (!face.reversed).then(|| FaceTriangles {
            positions: vec![tolerance as f32; 9],
            normals: vec![0.0; 9],
            trim: vec![],
        })
    }

    #[test]
    fn a_face_is_meshed_once_until_a_number_of_it_changes() {
        let mesher = SplineMesher(mesher);
        let made = |f: &SplineFace, d: f64| {
            let before = MADE.load(Ordering::Relaxed);
            let t = meshed(mesher, f, d);
            (t, MADE.load(Ordering::Relaxed) - before)
        };
        let face = SplineFace {
            degree: [1, 1],
            poles: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            loops: vec![vec![[0.0, 0.0], [1.0, 0.0]], vec![[0.5, 0.5]]],
            ..Default::default()
        };
        let (first, n) = made(&face, 0.1);
        assert_eq!(n, 1);
        // the same face, elsewhere among its shape's
        let moved = SplineFace {
            face: 7,
            neighbours: vec![1, 2],
            ..face.clone()
        };
        let (again, n) = made(&moved, 0.1);
        assert_eq!((again, n), (first, 0));
        // anything else about it, and the tolerance
        let turned = SplineFace {
            reversed: true,
            ..face.clone()
        };
        assert_eq!(made(&turned, 0.1), (None, 1));
        assert_eq!(made(&turned, 0.1), (None, 0));
        assert_eq!(made(&face, 0.2).1, 1);
        let mut digit = face.clone();
        digit.poles[1][0] = 1.0 + f64::EPSILON;
        assert_eq!(made(&digit, 0.1).1, 1);
        // the same points, looped another way
        let looped = SplineFace {
            loops: vec![vec![[0.0, 0.0]], vec![[1.0, 0.0], [0.5, 0.5]]],
            ..face.clone()
        };
        assert_eq!(made(&looped, 0.1).1, 1);
        forget();
        assert_eq!(made(&face, 0.1).1, 1);
    }
}
