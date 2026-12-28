//! A named shape's element ids as the engine keeps them beside its shape:
//! a part file's `results/<body>.ids` and its feature cache
//! (`cad-engine`'s `files.rs`), `part.result`, and a Base row's blob
//! (`base.rs`). One form, written from the shape's own tables and read
//! straight into the types (the Base had a copy).

use cad_occt::Shape;
use cad_topo::{Derivation, Element, ElementId, NamedShape};
use cad_words::features::named_io as words;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A named shape's ids, to write.
#[derive(Serialize)]
pub struct IdsRef<'a> {
    faces: &'a [Element],
    edges: &'a [Element],
    vertices: &'a [Element],
    derivation: &'a BTreeMap<ElementId, Derivation>,
}

/// A named shape's ids, read back.
#[derive(Deserialize)]
pub struct Ids {
    faces: Vec<Element>,
    edges: Vec<Element>,
    vertices: Vec<Element>,
    derivation: BTreeMap<ElementId, Derivation>,
}

/// `n`'s ids, to write.
pub fn ids_ref(n: &NamedShape) -> IdsRef<'_> {
    IdsRef {
        faces: &n.faces,
        edges: &n.edges,
        vertices: &n.vertices,
        derivation: &n.derivation,
    }
}

/// `n`'s ids as bytes.
pub fn ids_json(n: &NamedShape) -> Vec<u8> {
    serde_json::to_vec(&ids_ref(n)).unwrap_or_default()
}

/// A named shape from a shape and its ids' bytes.
pub fn named_from(shape: Shape, ids: &[u8]) -> Result<NamedShape, cad_words::Text> {
    let ids: Ids = serde_json::from_slice(ids).map_err(|e| words::its_ids_are_damaged_e(&e))?;
    named(shape, ids)
}

/// A named shape from a shape and its ids read back.
pub fn named(shape: Shape, ids: Ids) -> Result<NamedShape, cad_words::Text> {
    NamedShape::from_parts(shape, ids.faces, ids.edges, ids.vertices, ids.derivation)
        .map_err(|e| words::its_ids_do_not_fit_its(e.text()))
}
