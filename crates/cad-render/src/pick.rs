//! Pick ids. The ID pass writes one `u32` per pixel:
//!
//! ```text
//! bits 31..20  object slot   (4096 objects per scene)
//! bits 19..18  kind          (0 none, 1 face, 2 edge, 3 vertex)
//! bits 17..0   element index (1-based, 0 = whole object)
//! ```
//!
//! `0` means background. Slots are allocated by [`crate::scene::Scene`] and
//! map back to `ObjectName`s there.

use cad_core::ids::{ElementKind, ElementName};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PickKind {
    Object,
    Face,
    Edge,
    Vertex,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PickId {
    pub slot: u16,
    pub kind: PickKind,
    /// 1-based element index; 0 with `PickKind::Object`.
    pub index: u32,
}

pub const BACKGROUND: u32 = 0;
const SLOT_SHIFT: u32 = 20;
pub(crate) const KIND_SHIFT: u32 = 18;
pub(crate) const INDEX_MASK: u32 = (1 << KIND_SHIFT) - 1;
/// The bits that say which element of its object an id names.
pub(crate) const ELEMENT_MASK: u32 = (1 << SLOT_SHIFT) - 1;
pub const MAX_SLOTS: u16 = (1 << (32 - SLOT_SHIFT)) as u16 - 1;
/// The last slot that encodes (a slot is stored as one more than itself).
pub const LAST_SLOT: u16 = MAX_SLOTS - 1;

impl PickId {
    pub fn object(slot: u16) -> Self {
        Self {
            slot,
            kind: PickKind::Object,
            index: 0,
        }
    }

    pub fn element(slot: u16, kind: ElementKind, index_1_based: u32) -> Self {
        let kind = match kind {
            ElementKind::Face => PickKind::Face,
            ElementKind::Edge => PickKind::Edge,
            ElementKind::Vertex => PickKind::Vertex,
        };
        Self {
            slot,
            kind,
            index: index_1_based,
        }
    }

    /// Its id in the pick buffer. Past what the bits hold it can no longer
    /// be told apart, and only that is lost, not the app, which a panic here
    /// would stop while drawing: an element past the index's bits picks as
    /// its whole object, a slot past the last (`Scene::slot_for` gives none)
    /// as the last.
    pub fn encode(self) -> u32 {
        let (kind, index) = match self.kind {
            _ if self.index > INDEX_MASK => (0, 0),
            PickKind::Object => (0, self.index),
            PickKind::Face => (1, self.index),
            PickKind::Edge => (2, self.index),
            PickKind::Vertex => (3, self.index),
        };
        let slot = self.slot.min(LAST_SLOT) as u32;
        // slot+1 so that slot 0 / object / index 0 never encodes as BACKGROUND
        ((slot + 1) << SLOT_SHIFT) | (kind << KIND_SHIFT) | index
    }

    /// `raw`, an id of a mesh, as the object in `slot` says it: the objects
    /// drawing one mesh each say their own slot, whatever slot its ids were
    /// made with (instances of one part). What the shader's
    /// `with_slot` does. An id that picks nothing still picks nothing.
    pub fn in_slot(raw: u32, slot: u16) -> u32 {
        if raw == BACKGROUND {
            return BACKGROUND;
        }
        ((slot.min(LAST_SLOT) as u32 + 1) << SLOT_SHIFT) | (raw & ELEMENT_MASK)
    }

    pub fn decode(raw: u32) -> Option<Self> {
        if raw == BACKGROUND {
            return None;
        }
        let slot = (raw >> SLOT_SHIFT) as u16 - 1;
        let kind = match (raw >> KIND_SHIFT) & 0b11 {
            0 => PickKind::Object,
            1 => PickKind::Face,
            2 => PickKind::Edge,
            _ => PickKind::Vertex,
        };
        Some(Self {
            slot,
            kind,
            index: raw & INDEX_MASK,
        })
    }

    pub fn element_name(self) -> Option<ElementName> {
        let kind = match self.kind {
            PickKind::Object => return None,
            PickKind::Face => ElementKind::Face,
            PickKind::Edge => ElementKind::Edge,
            PickKind::Vertex => ElementKind::Vertex,
        };
        Some(ElementName::new(kind, self.index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for id in [
            PickId::object(0),
            PickId::element(0, ElementKind::Face, 1),
            PickId::element(4094, ElementKind::Edge, 200_000),
            PickId::element(7, ElementKind::Vertex, 3),
        ] {
            let raw = id.encode();
            assert_ne!(raw, BACKGROUND);
            assert_eq!(PickId::decode(raw), Some(id));
        }
        assert_eq!(PickId::decode(BACKGROUND), None);
        // one mesh's ids, as the object drawing it says them
        let face = PickId::element(3, ElementKind::Face, 12).encode();
        assert_eq!(
            PickId::decode(PickId::in_slot(face, 7)),
            Some(PickId::element(7, ElementKind::Face, 12))
        );
        assert_eq!(
            PickId::decode(PickId::in_slot(PickId::object(3).encode(), 7)),
            Some(PickId::object(7))
        );
        assert_eq!(PickId::in_slot(BACKGROUND, 7), BACKGROUND);
        assert_eq!(
            PickId::element(1, ElementKind::Face, 12)
                .element_name()
                .unwrap()
                .as_str(),
            "Face12"
        );
    }
}
