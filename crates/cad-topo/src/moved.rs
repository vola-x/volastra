//! A shape moved or copied by a rigid motion, named without measuring it
//! again: what a pattern's, a move's and a hole's copies are. Its elements
//! are its source's in the same order (`cad_occt::solids::moved`), so
//! the naming [`crate::name`] gives a transform's history (every element
//! modified one to one, or an image of one) is worked out from the
//! source's own names, and its topology is the source's moved
//! (`cad_occt::solids::moved_topology`). The same ids and derivation
//! as [`crate::name`] gives (the tests hold it to that).

use crate::id::IdHasher;
use crate::named::{Derivation, Element, NamedShape, NamingError, Role};
use cad_occt::{Kind, Matrix, Relation};
use std::collections::BTreeMap;
use std::sync::Arc;

/// `source` moved by `matrix` (a rigid motion), named as feature
/// `feature`'s operation `op`: moved (`image` false), every element keeps
/// its id, as a move's; copied (`image` true), each an image of its
/// source's, as a pattern's copy.
pub fn moved(
    feature: u64,
    op: &str,
    source: &NamedShape,
    matrix: Matrix,
    image: bool,
) -> Result<NamedShape, NamingError> {
    let shape = cad_occt::solids::moved(&source.shape, matrix)?;
    let topology = Arc::new(cad_occt::solids::moved_topology(&source.topology, &matrix));
    if !image {
        // modified one to one: its own ids, and what they came from
        return Ok(source.renamed_onto(shape, topology));
    }
    let mut derivation: BTreeMap<_, Derivation> = BTreeMap::new();
    let mut images = |kind: Kind, list: &[Element]| -> Vec<Element> {
        list.iter()
            .map(|e| {
                let id = IdHasher::new("generated")
                    .number(feature)
                    .text(op)
                    .number(kind as u64)
                    .number(1)
                    .number(Relation::Image as u64)
                    .id(e.id)
                    .finish();
                derivation.insert(
                    id,
                    Derivation {
                        role: Role::Image,
                        op: op.to_owned(),
                        feature,
                        sources: vec![e.id],
                        twin_of: None,
                    },
                );
                Element {
                    id,
                    made_by: feature,
                    ambiguous: false,
                }
            })
            .collect()
    };
    let faces = images(Kind::Face, &source.faces);
    let edges = images(Kind::Edge, &source.edges);
    let vertices = images(Kind::Vertex, &source.vertices);
    Ok(NamedShape::assemble(
        shape, topology, faces, edges, vertices, derivation,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_occt::{Shape, rotation_matrix, transform};

    fn block() -> NamedShape {
        let text = cad_occt::Shape::plane_face([0.0; 3], [0.0, 0.0, 1.0], 5.0).unwrap();
        let prism = cad_occt::prism(&text, [0.0, 0.0, 3.0], &cad_occt::Cancel::new()).unwrap();
        NamedShape::roots(7, prism.shape).unwrap()
    }

    /// The fast naming gives what naming the transform's history gives:
    /// the same ids, sources, roles; the same topology but for boxes.
    #[test]
    fn a_moved_copy_is_named_as_the_transform_names_it() {
        let src = block();
        let m = rotation_matrix([1.0, 2.0, 0.0], [0.3, 0.1, 1.0], 0.7).unwrap();
        for image in [false, true] {
            let fast = moved(42, "copy.3", &src, m, image).unwrap();
            let slow = crate::name(
                42,
                "copy.3",
                &[&src],
                transform(&src.shape, m, image).unwrap(),
            )
            .unwrap();
            let ids = |n: &NamedShape| -> Vec<_> {
                n.faces
                    .iter()
                    .chain(n.edges.iter())
                    .chain(n.vertices.iter())
                    .map(|e| (e.id, e.made_by))
                    .collect()
            };
            assert_eq!(ids(&fast), ids(&slow), "image {image}");
            assert_eq!(*fast.derivation, *slow.derivation, "image {image}");
            let (a, b) = (&fast.topology, &slow.topology);
            for (x, y) in a.faces.iter().zip(&b.faces) {
                for k in 0..3 {
                    assert!((x.centre[k] - y.centre[k]).abs() < 1e-9, "{x:?} {y:?}");
                    assert!(
                        (x.direction[k] - y.direction[k]).abs() < 1e-9,
                        "{x:?} {y:?}"
                    );
                    assert!((x.location[k] - y.location[k]).abs() < 1e-9, "{x:?} {y:?}");
                }
            }
            for (x, y) in a.edges.iter().zip(&b.edges) {
                for k in 0..3 {
                    assert!((x.middle[k] - y.middle[k]).abs() < 1e-9, "{x:?} {y:?}");
                    assert!((x.start[k] - y.start[k]).abs() < 1e-9, "{x:?} {y:?}");
                }
            }
            for (x, y) in a.vertices.iter().zip(&b.vertices) {
                for k in 0..3 {
                    assert!((x[k] - y[k]).abs() < 1e-9);
                }
            }
            let _: &Shape = &fast.shape;
        }
    }
}
