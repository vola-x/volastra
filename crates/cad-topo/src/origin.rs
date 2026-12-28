//! Which feature made an element, through the features that copied it: a pattern's copy of a hole's wall came from the cut that
//! made the hole, however many mirrors and patterns lie between. An
//! element's `made_by` says the newest feature to make it, so a copy's says
//! the pattern.
//!
//! Read from the derivation tables alone: an image's source is found in what
//! its feature copied, as that feature had it, and so on back. Never by
//! geometry, and never guessed: a step that cannot be followed ends at the
//! feature that made what was reached.

use crate::id::ElementId;
use crate::named::{Element, NamedShape, Role};
use std::collections::HashMap;

/// Where an element came from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Origin {
    /// The feature that made it, or that made what was copied.
    pub feature: u64,
    /// The features that copied it on the way, each once, as they were
    /// met: the last to copy it first.
    pub copied_by: Vec<u64>,
}

impl Origin {
    fn made_by(feature: u64) -> Origin {
        Origin {
            feature,
            copied_by: vec![],
        }
    }

    fn copied(mut self, by: u64) -> Origin {
        self.copied_by.retain(|c| *c != by);
        self.copied_by.insert(0, by);
        self
    }
}

/// Finds elements' [`Origin`]s. `read` gives what feature `f` read of the
/// model (what it copied, the bodies it worked on) that holds an element by
/// its id, and that element as `f` read it: its maker may be another by now
/// (a Draft takes the faces it turns, and they keep their ids).
pub struct Origins<'a, R>
where
    R: FnMut(u64, ElementId) -> Option<(&'a NamedShape, Element)>,
{
    read: R,
    /// What each feature's sources came to: a pattern's copies of one face
    /// are followed once.
    known: HashMap<(u64, ElementId), Option<Origin>>,
    /// What each joined element came to, by the shape whose table says it was
    /// joined and the feature that joined it. A face built on again and again
    /// is joined, each time, of pieces of the one before: each piece followed
    /// afresh, every feature doubled the work, and a part of thirty pads side
    /// by side on one plane never answered.
    joined: HashMap<(*const NamedShape, ElementId, u64), Option<Origin>>,
}

/// How far back copies are followed: past any part's features, and an end
/// where a table damaged in a file runs in a ring.
const DEEPEST: u32 = 512;

impl<'a, R> Origins<'a, R>
where
    R: FnMut(u64, ElementId) -> Option<(&'a NamedShape, Element)>,
{
    pub fn new(read: R) -> Self {
        Origins {
            read,
            known: HashMap::new(),
            joined: HashMap::new(),
        }
    }

    /// Where `element` of `shape` came from:
    ///
    /// - a copy (an image its maker made): where what was copied did, the
    ///   copying feature among [`Origin::copied_by`];
    /// - a piece of a split element: where the whole did;
    /// - an element joined from several: where they all did, when that is
    ///   one feature, else the feature that joined them;
    /// - anything else, and what a feature took over since (a Draft), the
    ///   feature that made it.
    ///
    /// `shape` lives as long as what `read` gives: what was joined is
    /// remembered by where its shape is.
    pub fn of(&mut self, shape: &'a NamedShape, element: &Element) -> Origin {
        self.walk(shape, element.id, Some(element.made_by), None, 0)
            .unwrap_or_else(|| Origin::made_by(element.made_by))
    }

    /// Where `id` came from, read in `shape`'s derivation table. `made`:
    /// the feature that made it, where it is known. `inside`: the feature
    /// one of whose steps it was read from, for an element no shape holds
    /// any more: `made` is then what that feature read, else the feature's
    /// own doing.
    fn walk(
        &mut self,
        shape: &'a NamedShape,
        id: ElementId,
        made: Option<u64>,
        inside: Option<u64>,
        depth: u32,
    ) -> Option<Origin> {
        if depth > DEEPEST {
            return made.map(Origin::made_by);
        }
        let made = match (made, inside) {
            (Some(m), _) => m,
            (None, Some(f)) => {
                if let Some((was, e)) = (self.read)(f, id) {
                    return self.walk(was, id, Some(e.made_by), None, depth + 1);
                }
                f
            }
            (None, None) => return None,
        };
        let Some(d) = shape.derivation.get(&id) else {
            return Some(Origin::made_by(made));
        };
        match d.role {
            // a piece is its whole's: split, it kept its maker
            Role::Split => {
                let [whole] = d.sources[..] else {
                    return Some(Origin::made_by(made));
                };
                // the whole may be no shape's any more: its maker is the
                // piece's, unless the piece is a step of `inside`'s own
                let maker = (inside != Some(made)).then_some(made);
                self.walk(shape, whole, maker, inside, depth + 1)
            }
            Role::Image if d.feature == made => {
                let mut from: Option<Origin> = None;
                for s in &d.sources {
                    let Some(o) = self.source(made, *s, depth) else {
                        return Some(Origin::made_by(made));
                    };
                    if !agree(&mut from, o) {
                        return Some(Origin::made_by(made));
                    }
                }
                Some(from.map_or_else(|| Origin::made_by(made), |o| o.copied(made)))
            }
            Role::Merged if d.feature == made => {
                let key = (std::ptr::from_ref(shape), id, made);
                if let Some(o) = self.joined.get(&key) {
                    return o.clone();
                }
                let o = self.joined(shape, &d.sources, made, depth);
                self.joined.insert(key, o.clone());
                o
            }
            _ => Some(Origin::made_by(made)),
        }
    }

    /// Where what feature `by` joined of `sources` came from: where they all
    /// did, when that is one feature, else `by`.
    fn joined(
        &mut self,
        shape: &'a NamedShape,
        sources: &[ElementId],
        by: u64,
        depth: u32,
    ) -> Option<Origin> {
        let mut from: Option<Origin> = None;
        for s in sources {
            let o = self.walk(shape, *s, None, Some(by), depth + 1)?;
            if !agree(&mut from, o) {
                return Some(Origin::made_by(by));
            }
        }
        Some(from.unwrap_or_else(|| Origin::made_by(by)))
    }

    /// Where `id` came from as `copier` copied it; none where what it
    /// copied does not hold it.
    fn source(&mut self, copier: u64, id: ElementId, depth: u32) -> Option<Origin> {
        if let Some(o) = self.known.get(&(copier, id)) {
            return o.clone();
        }
        let o = (self.read)(copier, id)
            .and_then(|(was, e)| self.walk(was, id, Some(e.made_by), None, depth + 1));
        self.known.insert((copier, id), o.clone());
        o
    }
}

/// `o` taken with those before it: whether they are all of one feature's
/// making, the features that copied any of them together.
fn agree(all: &mut Option<Origin>, o: Origin) -> bool {
    match all {
        None => *all = Some(o),
        Some(a) if a.feature == o.feature => {
            for c in o.copied_by {
                if !a.copied_by.contains(&c) {
                    a.copied_by.push(c);
                }
            }
        }
        Some(_) => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::named::Derivation;
    use std::collections::BTreeMap;

    /// Features, by the names a part would give them.
    const EXTRUDE: u64 = 1;
    const BOSS: u64 = 2;
    const DRAFT: u64 = 3;
    const PATTERN: u64 = 4;
    const MIRROR: u64 = 5;
    const COMBINE: u64 = 6;

    fn id(n: u128) -> ElementId {
        ElementId(n)
    }

    /// A block whose first faces have the ids and makers given, and a
    /// derivation table of its own.
    fn shape(
        faces: &[(u128, u64)],
        table: &[(u128, Role, u64, &[u128])],
    ) -> (NamedShape, Vec<Element>) {
        let face = cad_occt::Shape::plane_face([0.0; 3], [0.0, 0.0, 1.0], 5.0).expect("a face");
        let block = cad_occt::prism(&face, [0.0, 0.0, 3.0], &cad_occt::Cancel::new())
            .expect("a block")
            .shape;
        let t = block.describe().expect("described");
        let element = |n: u128, made_by: u64| Element {
            id: id(n),
            made_by,
            ambiguous: false,
        };
        let list: Vec<Element> = (0..t.faces.len())
            .map(|i| {
                faces
                    .get(i)
                    .map_or_else(|| element(900 + i as u128, 0), |(n, m)| element(*n, *m))
            })
            .collect();
        let edges: Vec<Element> = (0..t.edges.len())
            .map(|i| element(1000 + i as u128, 0))
            .collect();
        let vertices: Vec<Element> = (0..t.vertices.len())
            .map(|i| element(2000 + i as u128, 0))
            .collect();
        let derivation: BTreeMap<ElementId, Derivation> = table
            .iter()
            .map(|(n, role, feature, sources)| {
                (
                    id(*n),
                    Derivation {
                        role: *role,
                        op: "test".into(),
                        feature: *feature,
                        sources: sources.iter().map(|s| id(*s)).collect(),
                        twin_of: None,
                    },
                )
            })
            .collect();
        let named = NamedShape::from_parts(block, list.clone(), edges, vertices, derivation)
            .expect("named");
        (named, list)
    }

    /// The origin of `of`'s first face, each feature having read the shapes
    /// listed for it.
    fn origin(of: &(NamedShape, Vec<Element>), read: &[(u64, &NamedShape)]) -> Origin {
        let mut o = Origins::new(|f, i| {
            read.iter().filter(|(g, _)| *g == f).find_map(|(_, s)| {
                let n = s.index_of(cad_occt::Kind::Face, i)?;
                Some((*s, *s.element(cad_occt::Kind::Face, n)?))
            })
        });
        o.of(&of.0, &of.1[0])
    }

    fn at(feature: u64, copied_by: &[u64]) -> Origin {
        Origin {
            feature,
            copied_by: copied_by.to_vec(),
        }
    }

    #[test]
    fn what_no_feature_copied_is_its_makers() {
        let a = shape(&[(1, EXTRUDE)], &[(1, Role::Generated, EXTRUDE, &[50])]);
        assert_eq!(origin(&a, &[]), at(EXTRUDE, &[]));
    }

    #[test]
    fn a_copy_is_of_what_was_copied_however_often() {
        let tool = shape(&[(1, EXTRUDE)], &[(1, Role::Generated, EXTRUDE, &[50])]);
        let copies = shape(&[(2, PATTERN)], &[(2, Role::Image, PATTERN, &[1])]);
        let body = shape(&[(3, MIRROR)], &[(3, Role::Image, MIRROR, &[2])]);
        assert_eq!(
            origin(&copies, &[(PATTERN, &tool.0)]),
            at(EXTRUDE, &[PATTERN])
        );
        assert_eq!(
            origin(&body, &[(PATTERN, &tool.0), (MIRROR, &copies.0)]),
            at(EXTRUDE, &[MIRROR, PATTERN])
        );
    }

    #[test]
    fn a_piece_of_a_copy_is_as_the_copy() {
        let tool = shape(&[(1, EXTRUDE)], &[]);
        let body = shape(
            &[(3, PATTERN)],
            &[
                (3, Role::Split, COMBINE, &[2]),
                (2, Role::Image, PATTERN, &[1]),
            ],
        );
        assert_eq!(
            origin(&body, &[(PATTERN, &tool.0)]),
            at(EXTRUDE, &[PATTERN])
        );
    }

    /// The copy of a piece: the source's own table says what it is of.
    #[test]
    fn a_copy_of_a_piece_is_of_the_whole() {
        let before = shape(
            &[(2, EXTRUDE)],
            &[
                (2, Role::Split, COMBINE, &[1]),
                (1, Role::Generated, EXTRUDE, &[50]),
            ],
        );
        let body = shape(&[(3, PATTERN)], &[(3, Role::Image, PATTERN, &[2])]);
        assert_eq!(
            origin(&body, &[(PATTERN, &before.0)]),
            at(EXTRUDE, &[PATTERN])
        );
    }

    /// A half mirrored and merged: both pieces are one feature's.
    #[test]
    fn what_is_joined_of_one_feature_is_that_features() {
        let before = shape(&[(1, EXTRUDE)], &[(1, Role::Generated, EXTRUDE, &[50])]);
        let body = shape(
            &[(3, MIRROR)],
            &[
                (3, Role::Merged, MIRROR, &[1, 2]),
                (2, Role::Image, MIRROR, &[1]),
                (1, Role::Generated, EXTRUDE, &[50]),
            ],
        );
        assert_eq!(
            origin(&body, &[(MIRROR, &before.0)]),
            at(EXTRUDE, &[MIRROR])
        );
    }

    /// Two features' faces made one face: the feature that joined them.
    #[test]
    fn what_is_joined_of_several_is_the_joiners() {
        let before = shape(&[(1, EXTRUDE), (2, BOSS)], &[]);
        let body = shape(&[(3, COMBINE)], &[(3, Role::Merged, COMBINE, &[1, 2])]);
        assert_eq!(origin(&body, &[(COMBINE, &before.0)]), at(COMBINE, &[]));
        // one of them the joiner's own
        let body = shape(
            &[(3, BOSS)],
            &[
                (3, Role::Merged, BOSS, &[1, 4]),
                (4, Role::Generated, BOSS, &[60]),
            ],
        );
        assert_eq!(origin(&body, &[(BOSS, &before.0)]), at(BOSS, &[]));
    }

    /// A face cut in two and made one again is nobody's but its maker's.
    #[test]
    fn a_face_split_and_joined_again_is_its_makers() {
        let before = shape(&[(1, EXTRUDE)], &[]);
        let body = shape(
            &[(4, COMBINE)],
            &[
                (4, Role::Merged, COMBINE, &[2, 3]),
                (2, Role::Split, COMBINE, &[1]),
                (3, Role::Split, COMBINE, &[1]),
                (1, Role::Generated, EXTRUDE, &[50]),
            ],
        );
        assert_eq!(origin(&body, &[(COMBINE, &before.0)]), at(EXTRUDE, &[]));
    }

    /// Cut in two and made one again, sixty times over: each time followed
    /// once, not twice as often as the time before.
    #[test]
    fn a_face_joined_time_after_time_is_answered_at_once() {
        const TIMES: u128 = 60;
        // time k: 10 k joined of 10 k + 1 and 10 k + 2, both pieces of 10 (k - 1)
        let sources: Vec<[u128; 3]> = (1..=TIMES)
            .map(|k| [10 * k + 1, 10 * k + 2, 10 * (k - 1)])
            .collect();
        let mut table: Vec<(u128, Role, u64, &[u128])> = vec![];
        for (k, s) in (1..=TIMES).zip(&sources) {
            table.push((10 * k, Role::Merged, COMBINE, &s[..2]));
            table.push((s[0], Role::Split, COMBINE, &s[2..]));
            table.push((s[1], Role::Split, COMBINE, &s[2..]));
        }
        let before = shape(&[(0, EXTRUDE)], &[]);
        let body = shape(&[(10 * TIMES, COMBINE)], &table);
        assert_eq!(origin(&body, &[(COMBINE, &before.0)]), at(EXTRUDE, &[]));
    }

    /// A Draft keeps a face's id and takes it over; a copy of it is then the
    /// Draft's, and so is the piece joined to it.
    #[test]
    fn what_a_feature_took_over_is_its_own() {
        let table: &[(u128, Role, u64, &[u128])] = &[(1, Role::Generated, EXTRUDE, &[50])];
        let drafted = shape(&[(1, DRAFT)], table);
        assert_eq!(origin(&drafted, &[]), at(DRAFT, &[]));
        let copy = shape(&[(3, PATTERN)], &[(3, Role::Image, PATTERN, &[1])]);
        assert_eq!(
            origin(&copy, &[(PATTERN, &drafted.0)]),
            at(DRAFT, &[PATTERN])
        );
        // the copy itself drafted
        let taken = shape(&[(3, DRAFT)], &[(3, Role::Image, PATTERN, &[1])]);
        assert_eq!(origin(&taken, &[(PATTERN, &drafted.0)]), at(DRAFT, &[]));
        let joined = shape(
            &[(5, COMBINE)],
            &[
                (5, Role::Merged, COMBINE, &[1, 2]),
                (1, Role::Generated, EXTRUDE, &[50]),
                (2, Role::Generated, EXTRUDE, &[51]),
            ],
        );
        let both = shape(&[(1, DRAFT), (2, EXTRUDE)], table);
        assert_eq!(origin(&joined, &[(COMBINE, &both.0)]), at(COMBINE, &[]));
    }

    /// A feature's images of a shape of its own (a Hole's bores of its
    /// prototype): the feature's, copied by nothing.
    #[test]
    fn images_of_what_no_feature_before_made_are_the_features() {
        let hole = shape(&[(2, BOSS)], &[(2, Role::Image, BOSS, &[70])]);
        assert_eq!(origin(&hole, &[]), at(BOSS, &[]));
        let copies = shape(&[(3, PATTERN)], &[(3, Role::Image, PATTERN, &[2])]);
        assert_eq!(origin(&copies, &[(PATTERN, &hole.0)]), at(BOSS, &[PATTERN]));
    }

    /// A table damaged into a ring ends, and says the copier.
    #[test]
    fn a_ring_ends() {
        let a = shape(&[(1, PATTERN)], &[(1, Role::Image, PATTERN, &[1])]);
        assert_eq!(origin(&a, &[(PATTERN, &a.0)]).feature, PATTERN);
    }
}
