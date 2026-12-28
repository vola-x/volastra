//! The arena the objects live in: slots by index, in chunks shared
//! between copies, so a copy of a document (a snapshot for a reader, the
//! state an undo step keeps) costs a pointer per 64 objects, and a change
//! afterwards copies only the chunk it falls in. Chunks are kept by their
//! place, only those that hold something: ids far apart (a damaged file's,
//! or a long session's) cost a chunk each, never a slot for every id
//! between them.

use std::collections::BTreeMap;
use std::sync::Arc;

const SHIFT: usize = 6;
/// Slots per chunk.
pub(crate) const CHUNK: usize = 1 << SHIFT;
const MASK: usize = CHUNK - 1;

/// Slots by index, `T::default()` where nothing was put.
#[derive(Debug)]
pub(crate) struct Arena<T> {
    chunks: BTreeMap<usize, Arc<Vec<T>>>,
}

impl<T> Clone for Arena<T> {
    fn clone(&self) -> Self {
        Arena {
            chunks: self.chunks.clone(),
        }
    }
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Arena {
            chunks: BTreeMap::new(),
        }
    }
}

impl<T: Clone + Default> Arena<T> {
    pub fn get(&self, i: usize) -> Option<&T> {
        self.chunks.get(&(i >> SHIFT)).map(|c| &c[i & MASK])
    }

    /// Slot `i` to change, its chunk copied first when another copy of
    /// the arena shares it.
    pub fn get_mut(&mut self, i: usize) -> &mut T {
        let c = self
            .chunks
            .entry(i >> SHIFT)
            .or_insert_with(|| Arc::new(vec![T::default(); CHUNK]));
        &mut Arc::make_mut(c)[i & MASK]
    }

    /// Every slot of every chunk held, with its index.
    pub fn iter(&self) -> impl Iterator<Item = (usize, &T)> {
        self.chunks.iter().flat_map(|(c, chunk)| {
            chunk
                .iter()
                .enumerate()
                .map(move |(k, t)| (c * CHUNK + k, t))
        })
    }

    /// Every chunk place either arena holds, in order, with the two
    /// chunks there (empty where one holds none) and whether they are one
    /// chunk shared (a quick "equal" for copies of one arena). One walk of
    /// both, nothing allocated: what a document's comparison runs on every
    /// rebuild.
    pub fn zip<'a>(
        &'a self,
        other: &'a Self,
    ) -> impl Iterator<Item = (usize, &'a [T], &'a [T], bool)> + 'a {
        let mut a = self.chunks.iter().peekable();
        let mut b = other.chunks.iter().peekable();
        std::iter::from_fn(move || {
            let at = match (a.peek(), b.peek()) {
                (None, None) => return None,
                (Some((x, _)), Some((y, _))) => (**x).min(**y),
                (Some((x, _)), None) => **x,
                (None, Some((y, _))) => **y,
            };
            let x = a.next_if(|(k, _)| **k == at).map(|(_, v)| v);
            let y = b.next_if(|(k, _)| **k == at).map(|(_, v)| v);
            let shared = matches!((x, y), (Some(x), Some(y)) if Arc::ptr_eq(x, y));
            let slice = |v: Option<&'a Arc<Vec<T>>>| v.map_or(&[][..], |v| v.as_slice());
            Some((at, slice(x), slice(y), shared))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_shares_its_chunks_until_one_changes() {
        let mut a: Arena<u32> = Arena::default();
        for i in 0..200 {
            *a.get_mut(i) = i as u32;
        }
        let b = a.clone();
        assert!(a.zip(&b).all(|(_, _, _, shared)| shared));
        *a.get_mut(70) = 7;
        let shared: Vec<(usize, bool)> = a.zip(&b).map(|(c, _, _, s)| (c, s)).collect();
        assert_eq!(shared, vec![(0, true), (1, false), (2, true), (3, true)]);
        assert_eq!((a.get(70), b.get(70)), (Some(&7), Some(&70)));
        assert_eq!(a.get(10_000), None);
        // a chunk one holds and the other not: empty on the other side
        let c: Arena<u32> = Arena::default();
        let one_sided: Vec<(usize, usize, usize, bool)> = a
            .zip(&c)
            .map(|(k, x, y, s)| (k, x.len(), y.len(), s))
            .collect();
        assert_eq!(one_sided[0], (0, CHUNK, 0, false));
        assert_eq!(c.zip(&a).count(), 4);
    }

    #[test]
    fn far_slots_cost_a_chunk_each() {
        let mut a: Arena<u32> = Arena::default();
        *a.get_mut(0) = 1;
        *a.get_mut(1 << 40) = 2;
        assert_eq!(a.chunks.len(), 2);
        assert_eq!(a.get(1 << 40), Some(&2));
        assert_eq!(a.iter().filter(|(_, v)| **v != 0).count(), 2);
    }
}
