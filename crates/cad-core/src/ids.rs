//! Identifiers. These are deliberately *not* numeric handles invented by the UI:
//! they are FreeCAD's own names, so every reference round-trips through the
//! kernel and the saved file unchanged.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Identifier of an open document inside one kernel session. Allocated by the
/// kernel on `doc.open` / `doc.new`; never persisted.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct DocId(pub u32);

impl fmt::Display for DocId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "doc#{}", self.0)
    }
}

/// One of a document's configurations: a lasting id the
/// engine gives, never twice in a document, so what names a configuration
/// (an assembly's component, a drawing's view, a kept result) survives its
/// rename. Kept in the file.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct ConfigurationId(pub u64);

/// FreeCAD's internal object name (for example `Sketch001`, `Pad`). Stable for
/// the lifetime of the document, unlike the user-facing `Label`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ObjectName(pub String);

impl ObjectName {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ObjectName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for ObjectName {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

/// Kind of topological sub-element.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ElementKind {
    Face,
    Edge,
    Vertex,
}

impl ElementKind {
    pub fn prefix(self) -> &'static str {
        match self {
            ElementKind::Face => "Face",
            ElementKind::Edge => "Edge",
            ElementKind::Vertex => "Vertex",
        }
    }
}

/// A sub-element of an object's shape, named the way FreeCAD names it:
/// `Face3`, `Edge12`, `Vertex4`. Indices are 1-based, as in FreeCAD.
///
/// With FreeCAD 1.0's toponaming mitigation an element can also carry a mapped
/// name (`;g1;SKT;...`). The kernel resolves those; the UI only ever sees the
/// indexed form.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ElementName(pub String);

impl ElementName {
    pub fn new(kind: ElementKind, index_1_based: u32) -> Self {
        Self(format!("{}{}", kind.prefix(), index_1_based))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Splits `Face12` into `(Face, 12)`. Returns `None` for unknown shapes of
    /// name (mapped names, empty strings).
    pub fn parse(&self) -> Option<(ElementKind, u32)> {
        let s = self.0.as_str();
        for kind in [ElementKind::Face, ElementKind::Edge, ElementKind::Vertex] {
            if let Some(rest) = s.strip_prefix(kind.prefix())
                && let Ok(index) = rest.parse::<u32>()
                && index >= 1
            {
                return Some((kind, index));
            }
        }
        None
    }

    pub fn kind(&self) -> Option<ElementKind> {
        self.parse().map(|(k, _)| k)
    }

    /// 1-based index within its kind.
    pub fn index(&self) -> Option<u32> {
        self.parse().map(|(_, i)| i)
    }
}

impl fmt::Display for ElementName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Reference to a sub-element of a specific object. This is what a pick in the
/// viewport produces and what feature parameters (`Profile`, `UpToFace`, ...)
/// store.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ElementRef {
    pub object: ObjectName,
    pub element: ElementName,
}

impl fmt::Display for ElementRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.object, self.element)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_element_names() {
        assert_eq!(
            ElementName("Face3".into()).parse(),
            Some((ElementKind::Face, 3))
        );
        assert_eq!(
            ElementName("Edge12".into()).parse(),
            Some((ElementKind::Edge, 12))
        );
        assert_eq!(
            ElementName("Vertex1".into()).parse(),
            Some((ElementKind::Vertex, 1))
        );
        assert_eq!(ElementName("Face0".into()).parse(), None);
        assert_eq!(ElementName(";g1;SKT".into()).parse(), None);
        assert_eq!(ElementName("".into()).parse(), None);
    }

    #[test]
    fn builds_element_names() {
        assert_eq!(ElementName::new(ElementKind::Edge, 7).as_str(), "Edge7");
    }

    #[test]
    fn serde_is_transparent() {
        let name = ObjectName::new("Pad");
        assert_eq!(serde_json::to_string(&name).unwrap(), "\"Pad\"");
        let back: ObjectName = serde_json::from_str("\"Pad\"").unwrap();
        assert_eq!(back, name);
    }
}
