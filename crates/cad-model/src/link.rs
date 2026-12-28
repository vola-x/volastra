//! Links: one type for every reference an object holds, by scope, and
//! references across documents.
//!
//! FreeCAD has sixteen link property classes for what is one idea with a
//! scope (PropertyLinks.cpp, 6,160 lines), keeps the back-links by hand in
//! thirteen places, and re-resolves every link on every set, undo and
//! recompute (a 3.1 s rebuild, a 4.4 s delete of a fillet on a big part). Here
//! a link is a value: what it points at,
//! optionally which element of it, and its scope. The dependency graph and
//! every in-list are derived from the links an object's fields hold
//! ([`crate::Data::links`], [`crate::Data::other_links`]), maintained by the
//! one function that puts an object in the arena, never by hand.

use crate::ObjectId;
use serde::{Deserialize, Serialize};

/// How a link binds.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// What the object is built from, in its own part: a dependency.
    #[default]
    Local,
    /// A dependency on an object outside the object's own group (a
    /// drawing's references to the part, FreeCAD's `LinkGlobal`).
    Global,
    /// Kept, not a dependency: a change of the target rebuilds nothing,
    /// and the link does not order the rebuild (FreeCAD's `LinkHidden`).
    /// Still an in-list entry, so a delete knows who names the target.
    Hidden,
}

impl Scope {
    /// Whether the target's change rebuilds the holder.
    pub fn depends(self) -> bool {
        !matches!(self, Scope::Hidden)
    }
}

/// Another document's published result: a part an assembly or a drawing
/// uses, by the part's lasting uid and the body (the object that first
/// made it) whose result it takes. The part's own engine publishes the
/// result; the document holding the link subscribes to it, and the
/// result's `version` goes into the holder's fingerprint so a new result
/// rebuilds what uses it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct External {
    /// The other document's lasting identity (`DocInfo::uid`).
    pub doc: String,
    /// Where it was last found, for people and for opening it unopened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The published result taken: a body's id in that document (its
    /// `ObjectId`, lasting there).
    pub body: ObjectId,
}

/// What a link points at.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// An object of the same document.
    Object(ObjectId),
    /// Another document's published result.
    External(External),
}

/// One link: its target, an element of it (a face's lasting id, kept
/// opaque here: `cad-topo` knows what it means), and its scope.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Link {
    pub target: Target,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    #[serde(default)]
    pub scope: Scope,
}

impl Link {
    /// A local link to a whole object: what it is built from.
    pub fn local(id: ObjectId) -> Link {
        Link {
            target: Target::Object(id),
            element: None,
            scope: Scope::Local,
        }
    }

    pub fn global(id: ObjectId) -> Link {
        Link {
            scope: Scope::Global,
            ..Link::local(id)
        }
    }

    pub fn hidden(id: ObjectId) -> Link {
        Link {
            scope: Scope::Hidden,
            ..Link::local(id)
        }
    }

    pub fn external(external: External) -> Link {
        Link {
            target: Target::External(external),
            element: None,
            scope: Scope::Global,
        }
    }

    pub fn element(mut self, element: impl Into<String>) -> Link {
        self.element = Some(element.into());
        self
    }

    /// The object of this document it points at, if it is one.
    pub fn object(&self) -> Option<ObjectId> {
        match self.target {
            Target::Object(id) => Some(id),
            Target::External(_) => None,
        }
    }

    pub fn depends(&self) -> bool {
        self.scope.depends()
    }
}

/// An entry of an object's in-list: who links to it, and whether through
/// a dependency.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct User {
    pub id: ObjectId,
    /// At least one of its links to the target is a dependency.
    pub depends: bool,
}
