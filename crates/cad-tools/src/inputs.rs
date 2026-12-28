//! What a running tool holds: its picks by input id ([`Inputs`]), each a
//! [`Pick`] carrying what the shared logic must know of it: what it is
//! (for the sets), which it is (for `Distinct`), whose it is (for
//! `SameBody`, `SameSketch` and what a face stands for), and where it
//! lies when known (for `EndToEnd`, `Closed` and `Coplanar`). The app
//! fills a pick from what it knows of the view, the engine from the
//! shape: the same rules run on both, each deciding what it knows.

use crate::picks::{Element, Picks, Taken};
use cad_core::ids::{ElementName, ElementRef, ObjectName};
use std::collections::BTreeMap;

/// One thing picked into an input.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    /// What it is: the sets read it.
    pub element: Element,
    /// Which it is: its object, and its element there (empty for a whole
    /// object: a sketch, a plane, a body by its row).
    pub at: ElementRef,
    /// Whose it is: the body a face, an edge or a vertex is on, the
    /// sketch a region, a curve or a point is of; a whole object its own.
    /// `None` while not known.
    pub owner: Option<ObjectName>,
    /// The feature that made it (a face), when known: what it stands for
    /// where a set takes features by their faces.
    pub made_by: Option<ObjectName>,
    /// Where an edge or a curve runs, when known: its two ends, mm.
    pub ends: Option<[[f64; 3]; 2]>,
    /// The plane it lies in, when known: a point on it and its normal.
    pub plane: Option<[[f64; 3]; 2]>,
    /// A region's point well inside it, in its sketch's plane, mm: what
    /// names it to the engine, whose numbering of regions moves when the
    /// sketch changes.
    pub inside: Option<[f64; 2]>,
    /// Where it was clicked, mm, where that is what names it: a Cut's
    /// piece, which the engine finds again by the point on every rebuild.
    pub point: Option<[f64; 3]>,
}

impl Pick {
    /// `name` of `object` (`Face3` of the part, `Region1` of a sketch);
    /// whose it is is said with [`Pick::on`].
    pub fn new(element: Element, object: impl Into<ObjectName>, name: impl Into<String>) -> Self {
        Self {
            element,
            at: ElementRef {
                object: object.into(),
                element: ElementName(name.into()),
            },
            owner: None,
            made_by: None,
            ends: None,
            plane: None,
            inside: None,
            point: None,
        }
    }

    /// A whole object (a sketch, a plane, a body or a feature by its
    /// row): its own owner.
    pub fn whole(element: Element, object: impl Into<ObjectName>) -> Self {
        let object = object.into();
        let mut pick = Self::new(element, object.clone(), "");
        pick.owner = Some(object);
        pick
    }

    /// On `owner`: the body or the sketch it is of.
    pub fn on(mut self, owner: impl Into<ObjectName>) -> Self {
        self.owner = Some(owner.into());
        self
    }

    /// Made by the feature `feature`.
    pub fn made_by(mut self, feature: impl Into<ObjectName>) -> Self {
        self.made_by = Some(feature.into());
        self
    }

    /// Running from `a` to `b`.
    pub fn ends(mut self, a: [f64; 3], b: [f64; 3]) -> Self {
        self.ends = Some([a, b]);
        self
    }

    /// Lying in the plane through `point` with `normal`.
    pub fn in_plane(mut self, point: [f64; 3], normal: [f64; 3]) -> Self {
        self.plane = Some([point, normal]);
        self
    }

    /// A region named by `point`, well inside it.
    pub fn inside(mut self, point: [f64; 2]) -> Self {
        self.inside = Some(point);
        self
    }

    /// Named by `point`, where it was clicked.
    pub fn at_point(mut self, point: [f64; 3]) -> Self {
        self.point = Some(point);
        self
    }

    /// What it stands for in `set`: a face its body or its feature where
    /// the set takes those by their faces (once it knows whose), a curve
    /// its sketch where the set takes sketches whole, else itself. Two picks standing for one thing are one pick (`Distinct`,
    /// `Tool::fill`).
    pub fn stands_for(&self, set: Picks) -> ElementRef {
        let whole = |o: &ObjectName| ElementRef {
            object: o.clone(),
            element: ElementName::default(),
        };
        match set.check(&self.element) {
            Ok(Taken::Body) => self.owner.as_ref().map_or_else(|| self.at.clone(), whole),
            Ok(Taken::Feature) => self.made_by.as_ref().map_or_else(|| self.at.clone(), whole),
            Ok(Taken::Sketch) => whole(&self.at.object),
            _ => self.at.clone(),
        }
    }
}

/// A running tool's picks, by input id, each in the order picked: what
/// the app's panel shows and what the protocol sends (`{id: [pick]}`), so
/// a build reads `inputs.one("axis")`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inputs(BTreeMap<String, Vec<Pick>>);

impl Inputs {
    pub fn new() -> Self {
        Self::default()
    }

    /// The picks of input `id`, in order; none for an input with none.
    pub fn of(&self, id: &str) -> &[Pick] {
        self.0.get(id).map_or(&[], Vec::as_slice)
    }

    /// The first pick of `id`: an input of one.
    pub fn one(&self, id: &str) -> Option<&Pick> {
        self.of(id).first()
    }

    /// Adds `pick` to input `id`, last.
    pub fn put(&mut self, id: &str, pick: Pick) {
        self.0.entry(id.to_owned()).or_default().push(pick);
    }

    /// Input `id`'s picks, all of them.
    pub fn set(&mut self, id: &str, picks: Vec<Pick>) {
        if picks.is_empty() {
            self.0.remove(id);
        } else {
            self.0.insert(id.to_owned(), picks);
        }
    }

    /// Takes input `id`'s picks out.
    pub fn clear(&mut self, id: &str) -> Vec<Pick> {
        self.0.remove(id).unwrap_or_default()
    }

    /// The inputs holding picks.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }
}
