//! Interfaces between parts (draft): the sketches, planes,
//! axes and points a part offers to other parts, and the copies of them other parts use.
//!
//! Nothing here is live. A part using an item keeps a copy of that one item,
//! changed only when the user asks (Update), so a part opens and builds with
//! no other file and no rebuild crosses from one part to another. And little is
//! said: an assembly's state
//! lists each item as an [`InterfaceRow`], its curves asked for once by
//! [`InterfaceRow::key`], where something draws or uses them; never a solid.
//!
//! No two parts may each build on the other, directly or through others: each
//! Update of one would leave the other out of date, and what they make could
//! move on for ever. So a part takes nothing of a part that already uses it
//! ([`way_back`]). A loop can still be found in files (an Undo, two people's
//! work brought together): they open as they are, and no copy in the loop is
//! updated until a link of it is broken.

use crate::assembly::Placement;
use crate::ids::{ConfigurationId, ObjectName};
use cad_words::Text;
use cad_words::core::interface as words;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;

/// What an item of an interface is. Faces and edges are not offered: they are the first to go when a part changes. A
/// surface body is, whole: what is cut to it, or offset from
/// it, follows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceKind {
    #[default]
    Sketch,
    Plane,
    Axis,
    Point,
    /// A 3D sketch.
    SpaceSketch,
    /// A surface body, whole.
    Surface,
}

impl InterfaceKind {
    /// A sketch, on a plane or in space: what has curves.
    pub fn is_sketch(self) -> bool {
        matches!(self, InterfaceKind::Sketch | InterfaceKind::SpaceSketch)
    }
}

/// One item a part offers, as what uses the part lists it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InterfaceRow {
    /// Its lasting id in the part.
    pub id: u64,
    pub label: String,
    pub kind: InterfaceKind,
    /// A hash of what it is, where it is in the part: the same key is the
    /// same curves on the same plane, whatever it is called.
    pub key: String,
    /// A plane's: where it is drawn in its own axes, `[x0, y0, x1, y1]` mm,
    /// where the user sized it in its part, so it is drawn as big in what uses
    /// it. No part of `key`: a plane sized again is the same plane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f64; 4]>,
}

/// Where a copy came from: the part, and which of its configurations.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InterfaceSource {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    /// What the part was called when the copy was last made or updated.
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<ConfigurationId>,
}

impl InterfaceSource {
    /// Whether both are one part in one configuration.
    pub fn same(&self, other: &InterfaceSource) -> bool {
        self.same_part(other) && self.configuration == other.configuration
    }

    /// Whether both are one part, whichever configuration of it: by its lasting
    /// identity where both have one, else its file.
    pub fn same_part(&self, other: &InterfaceSource) -> bool {
        match (&self.uid, &other.uid) {
            (Some(a), Some(b)) => a == b,
            _ => self.path.is_some() && self.path == other.path,
        }
    }
}

/// A part, and the parts its copies are from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartSources {
    pub part: InterfaceSource,
    /// Each once, whichever configuration of it the copies are of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<InterfaceSource>,
}

impl PartSources {
    pub fn new(part: InterfaceSource, uses: &[InterfaceUse]) -> Self {
        let mut from: Vec<InterfaceSource> = vec![];
        for u in uses {
            if !from.iter().any(|f| f.same_part(&u.from.source)) {
                from.push(u.from.source.clone());
            }
        }
        Self { part, from }
    }
}

/// The way from the part `source` back to `part` by what each part has copies
/// of, the shortest: the parts on it by name, `source` first, the last the one
/// with a copy of `part`'s. None where there is none, so `part` may use
/// `source`. `from`: the parts a part's copies are from.
pub fn way_back(
    part: &InterfaceSource,
    source: &InterfaceSource,
    mut from: impl FnMut(&InterfaceSource) -> Vec<InterfaceSource>,
) -> Option<Vec<String>> {
    // each part come to, and which it was come to from
    let mut seen: Vec<(InterfaceSource, Option<usize>)> = vec![(source.clone(), None)];
    let mut next = VecDeque::from([0]);
    while let Some(i) = next.pop_front() {
        for s in from(&seen[i].0) {
            if s.same_part(part) {
                let mut way = vec![];
                let mut at = Some(i);
                while let Some(k) = at {
                    way.push(seen[k].0.label.clone());
                    at = seen[k].1;
                }
                way.reverse();
                return Some(way);
            }
            if !seen.iter().any(|(p, _)| p.same_part(&s)) {
                seen.push((s, Some(i)));
                next.push_back(seen.len() - 1);
            }
        }
    }
    None
}

/// Why a part cannot use an item of the part first on `way`
/// ([`way_back`]).
pub fn use_refused(way: &[String]) -> Text {
    match way {
        [] => words::uses_this_part(""),
        [part] => words::uses_this_part(part),
        [part, through @ ..] => {
            words::uses_this_part_through(part, cad_words::few_names_text(through))
        }
    }
}

/// Why a copy of an item of the part first on `way` is not updated.
pub fn update_refused(way: &[String]) -> Text {
    match way {
        [] => words::use_each_other(""),
        [part] => words::use_each_other(part),
        [part, through @ ..] => {
            words::use_each_other_through(part, cad_words::few_names_text(through))
        }
    }
}

/// A sketch or plane of the part that is a copy of another part's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InterfaceUse {
    /// The part's own object holding the copy.
    pub object: ObjectName,
    #[serde(flatten)]
    pub from: InterfaceOrigin,
}

/// What a copy keeps of where it is from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InterfaceOrigin {
    pub source: InterfaceSource,
    /// The item it is a copy of, as the source had it then.
    pub item: InterfaceRow,
    /// Where the source part sits in this one, as it was in the assembly
    /// when the copy was made. An Update keeps it: a mate changed later moves
    /// the part, never what is in it.
    pub placement: Placement,
}

/// A part's interface as its state says it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartInterface {
    /// Its own sketches and planes other parts may use, in the timeline's
    /// order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<ObjectName>,
    /// The copies it has of other parts' items, in the timeline's order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<InterfaceUse>,
}

impl PartInterface {
    pub fn is_empty(&self) -> bool {
        self.offers.is_empty() && self.uses.is_empty()
    }

    /// The copy `object` is, if it is one.
    pub fn use_of(&self, object: &ObjectName) -> Option<&InterfaceUse> {
        self.uses.iter().find(|u| &u.object == object)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: &str) -> InterfaceSource {
        InterfaceSource {
            uid: Some(format!("uid-{name}")),
            label: name.to_owned(),
            ..InterfaceSource::default()
        }
    }

    /// The way from `source` back to `to`, where each of `uses` is a part and
    /// one it has a copy from.
    fn way(uses: &[(&str, &str)], to: &str, source: &str) -> Option<String> {
        way_back(&part(to), &part(source), |p| {
            uses.iter()
                .filter(|(user, _)| part(user).same_part(p))
                .map(|(_, of)| part(of))
                .collect()
        })
        .map(|w| w.join(" "))
    }

    #[test]
    fn a_part_that_uses_this_one_is_found_directly_and_through_others() {
        let uses = [("Deck", "Hull"), ("Mast", "Deck"), ("Rail", "Mast")];
        assert_eq!(way(&uses, "Hull", "Deck").as_deref(), Some("Deck"));
        assert_eq!(
            way(&uses, "Hull", "Rail").as_deref(),
            Some("Rail Mast Deck")
        );
        // the way they already go, and a part that uses nothing
        assert_eq!(way(&uses, "Rail", "Hull"), None);
        assert_eq!(way(&uses, "Deck", "Keel"), None);
        // two parts using the same one are no loop
        assert_eq!(
            way(&[("Deck", "Hull"), ("Mast", "Hull")], "Mast", "Deck"),
            None
        );
    }

    #[test]
    fn the_shortest_way_is_said_and_a_loop_elsewhere_ends() {
        let uses = [
            ("Rail", "Mast"),
            ("Mast", "Deck"),
            ("Deck", "Hull"),
            ("Rail", "Deck"),
        ];
        assert_eq!(way(&uses, "Hull", "Rail").as_deref(), Some("Rail Deck"));
        // a loop this part is not in is walked once
        let uses = [("Mast", "Deck"), ("Deck", "Mast")];
        assert_eq!(way(&uses, "Hull", "Mast"), None);
    }

    #[test]
    fn a_part_is_the_same_in_any_configuration_and_by_its_file_without_an_id() {
        let long = InterfaceSource {
            configuration: Some(ConfigurationId(2)),
            ..part("Hull")
        };
        assert!(long.same_part(&part("Hull")) && !long.same(&part("Hull")));
        let file = |path: &str| InterfaceSource {
            path: Some(path.into()),
            ..InterfaceSource::default()
        };
        assert!(file("/a/Hull").same_part(&file("/a/Hull")));
        assert!(!file("/a/Hull").same_part(&file("/b/Hull")));
        // nothing known of either is no one part
        assert!(!InterfaceSource::default().same_part(&InterfaceSource::default()));
        let copy = |of: InterfaceSource| InterfaceUse {
            object: ObjectName::from("Copy"),
            from: InterfaceOrigin {
                source: of,
                ..InterfaceOrigin::default()
            },
        };
        let sources = PartSources::new(part("Deck"), &[copy(long), copy(part("Hull"))]);
        assert_eq!(sources.from.len(), 1);
    }

    #[test]
    fn a_refusal_names_the_parts_on_the_way() {
        let way = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let direct = use_refused(&way(&["Deck"])).english();
        assert!(direct.contains("while Deck uses this part."), "{direct}");
        let through = use_refused(&way(&["Rail", "Mast", "Deck"])).english();
        assert!(
            through.contains("while Rail uses this part through Mast and Deck."),
            "{through}"
        );
        let update = update_refused(&way(&["Rail", "Mast"])).english();
        assert!(
            update.contains("this part and Rail use each other through Mast."),
            "{update}"
        );
    }
}
