//! What an assembly document's objects hold: a component, an instance of a
//! part placed in the assembly, and a mate between two of them. Objects of
//! the document model like a part's features, so undo, the journal,
//! variables and `.vola` take them as they are. They build nothing: a
//! component's shape is its part's published result, kept by the engine
//! beside the model, and where components go is the solver's
//! (`cad_core::assembly`).

use cad_core::assembly::{Datum, MateAlign, MateKind, PartLink, Placement};
use cad_core::ids::ObjectName;
use cad_topo::Reference;
use serde::{Deserialize, Serialize};

/// A part placed in the assembly. Its name in the tree is the object's
/// label, whether it shows the object's `visible`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Component {
    /// The part it is an instance of: its name, file and uid as last found.
    /// Whether it is missing is the engine's to find on opening, never kept.
    pub part: PartLink,
    /// The `<n>` after its name: numbered per part as inserted, never reused.
    pub instance: u32,
    pub placement: Placement,
    /// Fixed in place (`(f)`); else it floats.
    pub fixed: bool,
    /// What inside it does not show in this assembly.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<cad_core::assembly::HiddenItem>,
    /// How finely this use is drawn.
    #[serde(
        default,
        skip_serializing_if = "cad_core::assembly::MeshLevel::is_normal"
    )]
    pub mesh: cad_core::assembly::MeshLevel,
    /// A copy a component pattern placed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<cad_core::assembly::PatternCopy>,
    /// One body of the part, by what the part calls it (`Body::id`): this
    /// use is that body alone, a part of its own; none:
    /// the whole part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<ObjectName>,
    /// Where a flexible use of a sub-assembly (`PartLink::flexible`) keeps its
    /// insides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<cad_core::assembly::Kept>,
}

/// A component pattern: copies of its seeds along a
/// direction or round an axis, each a component of its own it places after
/// every solve. Its direction is kept as a mate's side is, found again in
/// the part's next result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentPattern {
    pub seeds: Vec<ObjectName>,
    pub how: cad_core::assembly::PatternHow,
    pub along: Side,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    /// Its second direction, with `how`'s `rows` and only with
    /// them, kept as the first is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub across: Option<Side>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip_across: bool,
    /// The instances it leaves out, by place: each a
    /// copy's index, 1 the first past the seed, for every seed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skip: Vec<u32>,
}

impl ComponentPattern {
    /// Its direction or axis, then its second direction where it has one:
    /// whether it is the second, what it is on, and whether it goes the
    /// other way.
    pub fn ways(&self) -> impl Iterator<Item = (bool, &Side, bool)> {
        std::iter::once((false, &self.along, self.flip))
            .chain(self.across.iter().map(|s| (true, s, self.flip_across)))
    }

    /// [`ways`](Self::ways), to change.
    pub fn ways_mut(&mut self) -> impl Iterator<Item = (bool, &mut Side, &mut bool)> {
        let across = &mut self.flip_across;
        std::iter::once((false, &mut self.along, &mut self.flip)).chain(
            self.across
                .iter_mut()
                .map(|s| (true, s))
                .zip([across])
                .map(|((k, s), f)| (k, s, f)),
        )
    }

    /// Whether either direction is on this component.
    pub fn goes_along(&self, component: &ObjectName) -> bool {
        self.ways().any(|(_, s, _)| s.component == *component)
    }
}

/// One side of a mate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Side {
    /// The component, or the assembly's own name for its planes, axes and
    /// origin.
    pub component: ObjectName,
    /// The element as picked (`Face6`), empty for a datum or the component
    /// whole: what the side reads as when its reference finds nothing newer.
    #[serde(default)]
    pub element: String,
    /// One of its reference planes, axes or its origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datum: Option<Datum>,
    /// The element by its lasting id and geometry, found again in each new
    /// result of the part however its numbering moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<BodyReference>,
}

/// A reference to an element of one of a part's bodies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BodyReference {
    /// The body's lasting id in the part.
    pub body: u64,
    pub reference: Reference,
}

/// A mate. Its name in the tree is the object's label, whether it is left
/// out the object's `suppressed`, the expression its value follows the
/// object's binding at [`VALUE`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mate {
    /// (`Feature`'s own tag is `kind`.)
    #[serde(rename = "mate")]
    pub kind: MateKind,
    pub first: Side,
    pub second: Side,
    pub align: MateAlign,
    /// Distance (mm) or angle (degrees).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    /// How far a Distance or an Angle may go. The expressions its ends follow
    /// are the object's bindings at [`LEAST`] and [`MOST`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<cad_core::assembly::Limits>,
    /// Two origins, Coincident, with their axes lined up too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub align_axes: bool,
    /// A Lock's hold: where the second is in the first's frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative: Option<Placement>,
}

/// The path of a mate's value, for a binding (`Data::number`).
pub const VALUE: &str = "value";

/// The paths of the ends of a mate's limits.
pub const LEAST: &str = "least";
pub const MOST: &str = "most";

/// What starts the path of a component's argument, for a binding: `arg.length` is its argument `length`, a number of
/// an algorithmic part's script.
pub const ARGUMENT: &str = "arg.";

/// The paths of a component pattern's values, each of which can follow a
/// variable: its instances, and its spacing along a
/// direction or its angle round an axis.
pub const COUNT: &str = "count";
pub const SPACING: &str = "spacing";
/// Its second direction's.
pub const COUNT_ACROSS: &str = "count2";
pub const SPACING_ACROSS: &str = "spacing2";
pub const ANGLE: &str = "angle";

/// The most components a pattern makes, its seeds among them: every reply
/// carries each component, and at 5000 a reply held the app a fifth of a
/// second, at 1000 within its tenth (release, measured).
pub const MOST_COPIED: u32 = 1000;

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::assembly::{Kept, Seat};

    /// A use nobody made flexible says nothing of it, so an assembly without
    /// one is the file it always was, read by an older build as well.
    #[test]
    fn a_rigid_use_is_kept_as_every_component_is() {
        let text = concat!(
            r#"{"part":{"label":"Case","path":null,"uid":"case"},"instance":1,"#,
            r#""placement":{"translation":[0.0,0.0,5.0],"rotation":[0.0,0.0,0.0,1.0]},"#,
            r#""fixed":false}"#
        );
        let mut c: Component = serde_json::from_str(text).unwrap();
        assert!(c.part.flexible.is_none() && c.kept.is_none());
        assert_eq!(serde_json::to_string(&c).unwrap(), text);

        c.part.flexible = Some("Case".into());
        c.kept = Some(Kept {
            seats: vec![Seat {
                path: vec!["Lid".into()],
                placement: c.placement,
            }],
            reads: vec![],
        });
        let kept = serde_json::to_string(&c).unwrap();
        let back: Component = serde_json::from_str(&kept).unwrap();
        assert_eq!(back, c);
    }
}
