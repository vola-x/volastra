//! What bodies weigh, kept between openings of a file, as
//! their meshes are and in the same folder ([`crate::mesh_cache`]).
//!
//! A drawing of an assembly asks what its parts weigh as it opens, for its
//! parts list, and weighed every body again each time: 45 processor seconds
//! for the boat, its first view waiting behind them. A weight is named by the
//! shape's own bytes and this very build of the engine, which are all it is
//! made from: the same name can only be the same weight.

use crate::measuring::Weighed;
use crate::mesh_cache::{Folder, Kind, kept, opened, sealed, word};
use cad_topo::NamedShape;
use xxhash_rust::xxh3::Xxh3;

/// An entry's extension in the folder.
pub(crate) const EXTENSION: &str = "weights";

/// What an entry starts with; another number where its layout changes.
const MAGIC: [u8; 8] = *b"weight 1";

/// What `shapes` weigh, each with whether it is as a save holds it: those
/// kept are read, the others are weighed by `weigh` and, of a save, kept.
pub(crate) fn weights<E: Send + Sync>(
    folder: Option<&Folder>,
    shapes: &[(&NamedShape, bool)],
    weigh: impl FnOnce(&[&NamedShape]) -> Vec<Result<Weighed, E>>,
) -> Vec<Result<Weighed, E>> {
    let weights = Kind {
        extension: EXTENSION,
        name: &name_of,
        written,
        read,
    };
    kept(folder, shapes, &weights, weigh)
}

/// What `shape`'s weight is named by, and how many bytes the shape is
/// written in; none where it cannot be written.
fn name_of(shape: &NamedShape, engine: u128) -> Option<(u128, usize)> {
    let bytes = shape.shape.to_binary().ok()?;
    let mut h = Xxh3::new();
    h.update(&engine.to_le_bytes());
    h.update(&bytes);
    Some((h.digest128(), bytes.len()))
}

/// An entry: each weight's numbers to the last bit, one body after another.
fn written(weights: &[&Weighed]) -> Vec<u8> {
    sealed(MAGIC, |out| {
        for w in weights {
            out.extend_from_slice(&u64::from(w.volume.is_some()).to_le_bytes());
            let numbers = [w.volume.unwrap_or_default(), w.area];
            let numbers = numbers.iter().chain(&w.centre);
            for x in numbers.chain(w.inertia.as_flattened()) {
                out.extend_from_slice(&x.to_le_bytes());
            }
        }
    })
}

/// `written`'s weights again, of `shapes`; none where the entry is damaged or
/// not of so many shapes.
fn read(bytes: &[u8], shapes: &[&NamedShape]) -> Option<Vec<Weighed>> {
    let mut rest = opened(MAGIC, bytes)?;
    let mut weight = || {
        let solid = u64::from_le_bytes(word(&mut rest)?) != 0;
        let mut next = || Some(f64::from_le_bytes(word(&mut rest)?));
        let volume = next()?;
        let mut w = Weighed {
            volume: solid.then_some(volume),
            area: next()?,
            ..Weighed::default()
        };
        for x in w.centre.iter_mut().chain(w.inertia.as_flattened_mut()) {
            *x = next()?;
        }
        Some(w)
    };
    let weights = shapes.iter().map(|_| weight()).collect::<Option<_>>()?;
    rest.is_empty().then_some(weights)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weighed(of: f64, volume: Option<f64>) -> Weighed {
        Weighed {
            volume,
            area: of / 3.0,
            centre: [of, -0.0, of / 7.0],
            inertia: [[of; 3], [1.0 / of; 3], [0.1; 3]],
        }
    }

    /// What is read back is what was written, a surface's missing volume too,
    /// and nothing of an entry damaged, cut short or of other shapes.
    #[test]
    fn a_weight_read_back_is_the_one_written() {
        let face = cad_occt::Shape::plane_face([0.0; 3], [0.0, 0.0, 1.0], 1.0).unwrap();
        let shape = NamedShape::roots(7, face).unwrap();
        let made = vec![weighed(2.0, Some(5.0)), weighed(3.0, None)];
        let bytes = written(&made.iter().collect::<Vec<_>>());
        assert_eq!(read(&bytes, &[&shape, &shape]).unwrap(), made);
        assert!(read(&bytes, &[&shape]).is_none(), "of other shapes");
        let mut damaged = bytes.clone();
        *damaged.last_mut().unwrap() ^= 1;
        assert!(read(&damaged, &[&shape, &shape]).is_none(), "damaged");
        let cut = &bytes[..bytes.len() - 9];
        assert!(
            read(cut, &[&shape, &shape]).is_none(),
            "part of it is missing"
        );
    }
}
