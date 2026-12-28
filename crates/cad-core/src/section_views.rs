//! Kept section views: a section
//! view the user saved, listed under Sections in the Outliner of a part or an
//! assembly, shown again from its menu or a double-click. It builds nothing
//! and nothing depends on it, so it is no feature: the document's file keeps
//! it beside the engine's objects, and each change to the list (Save, Edit,
//! Rename, Delete) is a step of the document's Undo. Which one shows is
//! display-only, as which display state shows is.
//!
//! A section is where it cuts (a plane of the part or the assembly by its
//! lasting name, one of an assembly's own standard planes, or a flat face as
//! it was when picked), an offset along that reference's normal, which side
//! goes, its Tilt and Turn, and whether it is drawn Fast (the view's own cut)
//! or Precise (the engine's cut faces).

use crate::document::OriginPlane;
use crate::ids::ObjectName;
use serde::{Deserialize, Serialize};

/// A kept section's lasting number in its document.
pub type SectionId = u32;

/// How a section is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SectionMode {
    /// The view cuts the bodies and fills what it cuts, flat: at once,
    /// however big the part.
    #[default]
    Fast,
    /// The engine cuts each solid the plane crosses: its cut faces are drawn
    /// in the body's material, and are picked and measured as faces are.
    Precise,
}

impl SectionMode {
    /// As commands and files name it.
    pub fn id(self) -> &'static str {
        match self {
            SectionMode::Fast => "fast",
            SectionMode::Precise => "precise",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "fast" => Some(SectionMode::Fast),
            "precise" => Some(SectionMode::Precise),
            _ => None,
        }
    }
}

/// What a section's plane is placed by.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SectionAt {
    /// A plane of the part, standard or made, or a component's plane in an
    /// assembly: it follows the plane.
    Plane { plane: ObjectName },
    /// One of an assembly's own standard planes.
    Standard { plane: OriginPlane },
    /// A flat face as it was when picked (a face's name changes with edits;
    /// the cut stays where it was put).
    Face {
        label: String,
        origin: [f64; 3],
        normal: [f64; 3],
    },
}

/// One kept section.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeptSection {
    pub id: SectionId,
    /// As the Outliner names it: Section1, Section2, renamed there.
    pub name: String,
    pub at: SectionAt,
    /// mm along the reference's normal.
    #[serde(default)]
    pub offset: f64,
    /// The other side goes.
    #[serde(default)]
    pub flipped: bool,
    /// Degrees: Tilt about the reference's first axis, then Turn about its
    /// second as Tilt left it.
    #[serde(default)]
    pub tilt: [f64; 2],
    /// Where on the reference its gizmo sits, from the reference's origin
    /// (square to its normal): what it tilts about.
    #[serde(default)]
    pub drift: [f64; 3],
    #[serde(default)]
    pub mode: SectionMode,
}

/// A document's kept sections, in the order they were made.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeptSections {
    #[serde(default)]
    pub sections: Vec<KeptSection>,
    /// The number the next one gets: never one a deleted one had, so an
    /// Undo past a delete finds its own again.
    #[serde(default)]
    pub next: SectionId,
}

impl KeptSections {
    pub fn is_empty(&self) -> bool {
        self.sections.is_empty()
    }

    pub fn get(&self, id: SectionId) -> Option<&KeptSection> {
        self.sections.iter().find(|s| s.id == id)
    }

    /// A number no section of this list has had.
    pub fn new_id(&mut self) -> SectionId {
        let past = self.sections.iter().map(|s| s.id + 1).max().unwrap_or(0);
        let id = self.next.max(past);
        self.next = id + 1;
        id
    }

    /// `s` in place of the one of its number, else after the rest.
    pub fn put(&mut self, s: KeptSection) {
        match self.sections.iter_mut().find(|x| x.id == s.id) {
            Some(x) => *x = s,
            None => self.sections.push(s),
        }
    }

    pub fn remove(&mut self, id: SectionId) {
        self.sections.retain(|s| s.id != id);
    }

    /// Whether `name` is free, ignoring case, but for section `except`'s.
    pub fn name_free(&self, name: &str, except: Option<SectionId>) -> bool {
        !self
            .sections
            .iter()
            .any(|s| Some(s.id) != except && s.name.eq_ignore_ascii_case(name))
    }

    /// The name a new one gets: Section and the next number free.
    pub fn next_name(&self) -> String {
        let mut n = self.sections.len() + 1;
        loop {
            let name = format!("Section{n}");
            if self.name_free(&name, None) {
                return name;
            }
            n += 1;
        }
    }
}
