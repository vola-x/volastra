//! The Base: a part's bodies kept with no
//! history. One object, always first in the timeline, linking to nothing:
//! a table of bodies, each kept as its shape and element ids by the hash
//! of its blob in the document's store ([`Imports`], beside an Import's
//! file copies). It builds as an Import does, a pure function of its table
//! and the store, so an undo is the table going back and nothing is read
//! twice: a blob parsed is kept parsed by its hash.
//!
//! A row keeps what the feature that made the body would have answered
//! once it is gone: the body's lasting id (its maker's id, or a made
//! body's, `made_body`), its protocol name and its label as it showed. So
//! everything kept by the body's id (its material, finish and name, a
//! display state, a mate, a drawing's reference) holds through a collapse
//! and every fold. Element ids are kept as built, to the letter.

use crate::Built;
use crate::bodies::{Bodies, Body};
use crate::import::Imports;
use cad_core::document::BodyKind;
use cad_model::{BuildError, Document, ObjectId};
use cad_occt::{Cancel, Shape};
use cad_topo::{Element, NamedShape};
use cad_words::features::base as words;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The bodies a part keeps with no history.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Base {
    /// Its bodies, in the order they show.
    #[serde(default)]
    pub rows: Vec<BaseRow>,
    /// The serial the next row takes: never one a row had.
    #[serde(default = "one")]
    pub next: u32,
    /// The bytes of the blobs this version names that the version it
    /// replaced did not: what a step holding it keeps alive in the store,
    /// for the undo log's budget (`Data::weight`).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub added: u64,
}

fn one() -> u32 {
    1
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// One body of the Base.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BaseRow {
    /// The row's own number in the Base, never reused.
    pub serial: u32,
    /// The body's lasting id, as it was when the row was made.
    pub body: ObjectId,
    /// Its name in the protocol (`Body::id`), as it was: reserved, so no
    /// later object takes it.
    pub name: String,
    /// Its name as it showed (`Body::label`) when the row was made, the
    /// user's own name aside (that is the body's record's).
    pub label: String,
    pub kind: BodyKind,
    /// Its blob's hash in the document's store.
    pub shape: String,
    /// Its blob's bytes.
    #[serde(default)]
    pub size: u64,
    /// How a tool made it, where one made it new: what
    /// Free mode's Edit puts back. It holds only while `shape` is the note's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
    /// The body this one was made from (`Body::from`: a piece, a copy, an
    /// image), as the fold found it and kept through later folds, so it
    /// looks as that body with the tool that made it gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<ObjectId>,
}

/// How a tool made a body new, changing and taking away no other: the feature
/// kept whole as the model had it at the fold, its
/// references as found, and the body's blob as that fold left it. Small: its
/// picks and numbers, no shape. A tool that changed or took away a body
/// leaves none, as editing it would need those bodies as they were (their
/// blobs kept as long as the note: room for their hashes here, not built).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// The feature, with its id, name, label, data and bindings.
    pub feature: Box<cad_model::Object<crate::Feature>>,
    /// The body's blob as the fold left it.
    pub shape: String,
    /// Every body it made (several where its result was several solids):
    /// the note holds while each is as it left it.
    pub bodies: Vec<ObjectId>,
}

impl BaseRow {
    /// Its note, while it holds: the body as the tool left it.
    pub fn note(&self) -> Option<&Note> {
        self.note.as_ref().filter(|n| n.shape == self.shape)
    }
}

impl Base {
    /// The row of body `body`.
    pub fn row_of(&self, body: ObjectId) -> Option<&BaseRow> {
        self.rows.iter().find(|r| r.body == body)
    }

    /// Whether a row holds the protocol name `name`, or its note's
    /// feature's: Edit puts that one back under it; or a body a feature of
    /// that name made beside its own (`Move#dc8d5aa6`): such a body's name
    /// is its maker's and a hash of its source and number, so a later
    /// feature of the same name copying the same body would make one named
    /// alike, and the part could not be saved.
    pub fn holds_name(&self, name: &str) -> bool {
        self.rows.iter().any(|r| {
            r.name == name
                || r.name
                    .strip_prefix(name)
                    .is_some_and(|rest| rest.starts_with('#'))
                || r.note.as_ref().is_some_and(|n| n.feature.name == name)
        })
    }

    /// Every blob it names.
    pub fn hashes(&self) -> impl Iterator<Item = &str> {
        self.rows.iter().map(|r| r.shape.as_str())
    }
}

/// The Base of a document: the first object of its timeline, where a Base
/// always is (one look, not a search: whatever asks about a body asks it).
pub fn base_of(doc: &Document<crate::Feature>) -> Option<(ObjectId, &Base)> {
    let first = *doc.order().first()?;
    match &doc.get(first)?.data {
        crate::Feature::Base(b) => Some((first, b)),
        _ => None,
    }
}

/// Whether something in the document knows body `body`: the feature that
/// made it, or the Base that keeps it now.
pub fn body_known(doc: &Document<crate::Feature>, body: ObjectId) -> bool {
    doc.get(crate::bodies::maker_of(body)).is_some()
        || base_of(doc).is_some_and(|(_, b)| b.row_of(body).is_some())
}

/// What a blob starts with: its kind and the form it is written in.
const MAGIC: &[u8; 8] = b"PLDBASE1";

/// Whether `bytes` is one [`encode`] made.
pub fn is_blob(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

/// A body's shape and ids as one blob: the magic, the BRep's length, OCCT's
/// binary BRep, then the ids as JSON.
pub fn encode(n: &NamedShape) -> Result<Vec<u8>, String> {
    let brep = n.shape.to_binary().map_err(|e| e.to_string())?;
    let ids = crate::named_io::ids_json(n);
    let mut out = Vec::with_capacity(16 + brep.len() + ids.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(brep.len() as u64).to_le_bytes());
    out.extend_from_slice(&brep);
    out.extend_from_slice(&ids);
    Ok(out)
}

/// A blob read back into the body it holds.
/// Why not is for Details, in English as the engine says it.
pub fn decode(bytes: &[u8]) -> Result<NamedShape, String> {
    let rest = bytes
        .strip_prefix(MAGIC.as_slice())
        .ok_or_else(|| words::IT_IS_NO_BODYS_SHAPE.english())?;
    let (len, rest) = rest
        .split_at_checked(8)
        .ok_or_else(|| words::IT_IS_CUT_SHORT.english())?;
    let len = u64::from_le_bytes(
        len.try_into()
            .map_err(|_| words::IT_IS_CUT_SHORT.english())?,
    ) as usize;
    let (brep, ids) = rest
        .split_at_checked(len)
        .ok_or_else(|| words::IT_IS_CUT_SHORT.english())?;
    let shape =
        Shape::from_binary(brep).map_err(|e| words::its_shape_is_damaged_e(e.text()).english())?;
    crate::named_io::named_from(shape, ids).map_err(|why| why.english())
}

/// A body's shape with every element whose maker is not `stays` said to be
/// made by `base`: what a row keeps of a body whose features are going
/// (their ids, its references' lasting names, never change).
pub fn made_by_base(n: &NamedShape, base: u64, stays: &dyn Fn(u64) -> bool) -> NamedShape {
    let fix = |list: &Arc<Vec<Element>>| -> Arc<Vec<Element>> {
        if list.iter().all(|e| stays(e.made_by)) {
            return list.clone();
        }
        Arc::new(
            list.iter()
                .map(|e| Element {
                    made_by: if stays(e.made_by) { e.made_by } else { base },
                    ..*e
                })
                .collect(),
        )
    };
    let mut out = n.clone();
    out.faces = fix(&n.faces);
    out.edges = fix(&n.edges);
    out.vertices = fix(&n.vertices);
    out
}

/// Builds the Base: each row's body from its blob (parsed once, kept by
/// hash), under the row's lasting id, the Base the last to change it. A
/// blob missing or damaged fails it, saying which body.
pub fn build(id: u64, x: &Base, store: &Imports, cancel: &Cancel) -> Result<Built, BuildError> {
    use rayon::prelude::*;
    let bodies: Vec<Result<Body, BuildError>> = x
        .rows
        .par_iter()
        .map(|r| {
            if cancel.is_cancelled() {
                return Err(BuildError::cancelled());
            }
            let shape = store.shape(&r.shape).map_err(|why| {
                BuildError::new(
                    words::DOES_NOT_BUILD,
                    words::the_shape_of_label_could_not(&r.label),
                )
                .detail(why)
            })?;
            Ok(Body {
                id: r.body,
                changed_by: ObjectId(id),
                from: r.from,
                shape,
                sheet: None,
            })
        })
        .collect();
    Ok(Built::Solid {
        bodies: Bodies(bodies.into_iter().collect::<Result<_, _>>()?),
        tool: None,
        verdicts: vec![],
        refs: vec![],
        regions: None,
        gaps: vec![],
        pieces: None,
        met: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A blob is the body it was made from: its shape, and every element's
    /// id, maker and derivation to the letter.
    #[test]
    fn a_blob_reads_back_as_the_body() {
        let shape = cad_occt::sketch::vertex([1.0, 2.0, 3.0]).expect("a vertex");
        let n = crate::import::name_body(7, 1, &shape).expect("named");
        let blob = encode(&n).expect("encoded");
        let back = decode(&blob).expect("decoded");
        assert_eq!(back.faces, n.faces);
        assert_eq!(back.edges, n.edges);
        assert_eq!(back.vertices, n.vertices);
        assert_eq!(back.derivation, n.derivation);
        assert_eq!(back.topology.vertices, n.topology.vertices);
        assert!(decode(b"not a body").is_err());
        assert!(decode(&blob[..20]).is_err());
    }

    /// Elements made by features that go are the Base's; those of what
    /// stays keep their maker; ids never change.
    #[test]
    fn makers_that_go_are_the_base() {
        let shape = cad_occt::sketch::vertex([0.0; 3]).expect("a vertex");
        let n = crate::import::name_body(7, 1, &shape).expect("named");
        let moved = made_by_base(&n, 99, &|m| m == 3);
        assert!(moved.vertices.iter().all(|v| v.made_by == 99));
        assert_eq!(
            moved.vertices.iter().map(|v| v.id).collect::<Vec<_>>(),
            n.vertices.iter().map(|v| v.id).collect::<Vec<_>>()
        );
        let kept = made_by_base(&n, 99, &|m| m == 7);
        assert!(Arc::ptr_eq(&kept.vertices, &n.vertices));
    }
}
