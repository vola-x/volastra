//! Element ids: 128 bits of xxh3 over what makes the element what it is.

use serde::{Deserialize, Serialize};
use std::fmt;

/// A face's, edge's or vertex's lasting id. Written as 32 hex digits.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct ElementId(pub u128);

impl ElementId {
    /// The hex text the protocol and files carry.
    pub fn hex(self) -> String {
        format!("{:032x}", self.0)
    }

    pub fn from_hex(s: &str) -> Option<ElementId> {
        (s.len() == 32)
            .then(|| u128::from_str_radix(s, 16).ok())
            .flatten()
            .map(ElementId)
    }

    pub fn to_le_bytes(self) -> [u8; 16] {
        self.0.to_le_bytes()
    }
}

impl fmt::Debug for ElementId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // the first 8 digits say enough in a test's output
        write!(f, "#{}", &self.hex()[..8])
    }
}

impl fmt::Display for ElementId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.hex())
    }
}

impl Serialize for ElementId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for ElementId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        ElementId::from_hex(&s).ok_or_else(|| serde::de::Error::custom("not an element id"))
    }
}

/// What an id is made of, written field by field: each field tagged with
/// its kind and length, so no two different sequences write the same
/// bytes.
#[derive(Default)]
pub struct IdHasher(Vec<u8>);

impl IdHasher {
    pub fn new(what: &str) -> IdHasher {
        let mut h = IdHasher(Vec::with_capacity(96));
        h.text(what);
        h
    }

    pub fn text(&mut self, s: &str) -> &mut Self {
        self.0.push(b't');
        self.0.extend_from_slice(&(s.len() as u32).to_le_bytes());
        self.0.extend_from_slice(s.as_bytes());
        self
    }

    pub fn number(&mut self, n: u64) -> &mut Self {
        self.0.push(b'n');
        self.0.extend_from_slice(&n.to_le_bytes());
        self
    }

    pub fn id(&mut self, id: ElementId) -> &mut Self {
        self.0.push(b'i');
        self.0.extend_from_slice(&id.to_le_bytes());
        self
    }

    /// A set of ids, order-free: sorted before they are written.
    pub fn ids(&mut self, ids: impl IntoIterator<Item = ElementId>) -> &mut Self {
        let mut v: Vec<ElementId> = ids.into_iter().collect();
        v.sort_unstable();
        self.0.push(b's');
        self.0.extend_from_slice(&(v.len() as u32).to_le_bytes());
        for id in v {
            self.0.extend_from_slice(&id.to_le_bytes());
        }
        self
    }

    pub fn finish(&self) -> ElementId {
        ElementId(xxhash_rust::xxh3::xxh3_128(&self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_fields_not_concatenations() {
        let a = IdHasher::new("x").text("ab").text("c").finish();
        let b = IdHasher::new("x").text("a").text("bc").finish();
        assert_ne!(a, b);
        let c = IdHasher::new("x").number(1).finish();
        let d = IdHasher::new("x").number(1).finish();
        assert_eq!(c, d);
    }

    #[test]
    fn a_set_of_ids_is_order_free() {
        let (p, q) = (ElementId(1), ElementId(2));
        assert_eq!(
            IdHasher::new("s").ids([p, q]).finish(),
            IdHasher::new("s").ids([q, p]).finish()
        );
        assert_ne!(
            IdHasher::new("s").ids([p, q]).finish(),
            IdHasher::new("s").ids([p]).finish()
        );
    }

    #[test]
    fn hex_round_trips() {
        let id = IdHasher::new("h").finish();
        assert_eq!(ElementId::from_hex(&id.hex()), Some(id));
        assert_eq!(ElementId::from_hex("zz"), None);
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(serde_json::from_str::<ElementId>(&json).unwrap(), id);
    }
}
