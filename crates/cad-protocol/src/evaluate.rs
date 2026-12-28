//! Evaluating the part without changing it (the
//! Evaluate tab): the distance between two picked elements, for Measure,
//! and each body's volume, area, centre and inertia, for Mass Properties.
//! What one element is (its area, length, radius) is `shape.measure`
//! (`methods::shape`). Mass is the app's: it knows each body's material
//! and the library's densities; the engine gives the geometry, inertia
//! at unit density, which the app weighs. And the
//! bodies cut across a span into outlines: a wing's
//! sections, which the flight engines take as stations.

use cad_core::ids::{DocId, ElementName, ObjectName};
use cad_core::mass::{Empty, MassOverride, Printed};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// **later** The shortest distance between two elements (faces, edges,
/// vertices) of an object's shape, the part's as `shape.measure` names
/// them, or of whole bodies (a body its object, its element empty), and the
/// two points it is between. In an assembly the objects are components,
/// each element where its component is. -> DistanceResult
pub const DISTANCE: &str = "shape.distance";

/// **later** Each body's volume (a solid's), surface area, centre (of its
/// volume for a solid, of its area for a surface) and inertia about that
/// centre at unit density. -> MassPropertiesResult
pub const MASS_PROPERTIES: &str = "part.mass_properties";

/// The part rebuilt whole, each feature, sketch and plane timed as it
/// builds (Part Performance): into a store of its own,
/// so nothing of the part changes, nothing is unsaved and nothing using it
/// rebuilds. As long as a Rebuild takes. -> PerformanceResult
pub const PERFORMANCE: &str = "part.performance";

/// Which of the part's solid bodies, or of the assembly's components at its
/// top level, overlap, and with `near` which touch or come that close
/// (Interference Analysis). Nothing is built and
/// nothing changes. It answers within a second or so however big the part,
/// `next` saying where to go on from. -> InterferencesResult
pub const INTERFERENCES: &str = "part.interferences";

/// What two of them share, meshed, to show. ->
/// TessellateResult, with no faces where they share nothing.
pub const INTERFERENCE_MESH: &str = "part.interference_mesh";

/// The faces a plane cuts across the solid bodies, a part's or an assembly's
/// components' where they are (a Precise section view):
/// what is cut of each body as a face of its own, in its material, picked
/// and measured as [`SECTION_OBJECT`]. -> SectionFacesResult
pub const SECTION_FACES: &str = "part.section_faces";

/// The object a section's cut faces are picked as: `shape.measure` and
/// `shape.distance` find them by it, cut again at their `section`.
pub const SECTION_OBJECT: &str = "section:cut";

/// Bodies cut by planes across a span: at each station, each body's
/// outlines (a wing's sections, for the flight engines). -> SectionsResult
pub const SECTIONS: &str = "part.sections";
/// The most stations a `part.sections` may ask for; the engine's own
/// spacing stays within it.
pub const MAX_STATIONS: usize = 200;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DistanceParams {
    pub doc: DocId,
    pub object: ObjectName,
    pub a: ElementName,
    pub b: ElementName,
    /// `b`'s object where it is another (a Projected Curve's edge and a
    /// face of the part); `object`'s when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_b: Option<ObjectName>,
    /// Of the part laid flat (`ShapePart::Flat`), numbered as its mesh is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flat: bool,
    /// Where the section cuts whose faces either side is, as
    /// [`SECTION_OBJECT`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<crate::methods::shape::CutPlane>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DistanceResult {
    /// mm; 0 where they touch.
    pub distance: f64,
    /// The nearest point of `a` and of `b`, mm.
    pub points: [[f64; 3]; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PerformanceParams {
    pub doc: DocId,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PerformanceResult {
    /// The rebuild from start to end, s. Objects build side by side where
    /// they can, so their times add up to more.
    pub total: f64,
    /// Each object it built, in the timeline's order (what is outside the
    /// timeline after): its own build's time, not the wait for what it uses.
    pub objects: Vec<ObjectTime>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectTime {
    pub object: ObjectName,
    /// As the tree shows it.
    pub label: String,
    /// s.
    pub seconds: f64,
    /// It did not build (as the part's own rebuild says why).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MassPropertiesParams {
    pub doc: DocId,
    /// An assembly's: the masses typed in the parts open elsewhere, by their
    /// file and then the body (`Body::id`), in place of what the file has.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub typed: BTreeMap<PathBuf, BTreeMap<ObjectName, MassOverride>>,
    /// The bodies whose material is 3D printed, by `Body::name`, and how: the material library is the app's.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub printed: BTreeMap<ObjectName, Printed>,
    /// An assembly's: by `PartLink::key`, each body's in the order of
    /// `LinkedPart::bodies`, none for one that is not printed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts_printed: BTreeMap<String, Vec<Option<Printed>>>,
}

impl MassPropertiesParams {
    pub fn of(doc: DocId) -> Self {
        MassPropertiesParams {
            doc,
            typed: BTreeMap::new(),
            printed: BTreeMap::new(),
            parts_printed: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MassPropertiesResult {
    /// The bodies at the rollback bar, in the part's order; none of an
    /// assembly's.
    pub bodies: Vec<BodyMass>,
    /// An assembly's: the bodies of each part and
    /// sub-assembly it uses, by `PartLink::key`, in the order of
    /// `LinkedPart::bodies` and in that part's own axes. One used ten times is
    /// here once: the app places it by its components.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, Vec<BodyMass>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BodyMass {
    /// `Body::name`.
    pub body: ObjectName,
    /// mm³; a solid's only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<f64>,
    /// mm².
    pub area: f64,
    /// mm: the centre of the volume (a solid), else of the area.
    pub centre: [f64; 3],
    /// The inertia tensor about `centre`, along the part's axes, at unit
    /// density: by volume for a solid (mm⁵), by area for a surface (mm⁴).
    /// Symmetric; its products are the tensor's, -∫xy. Times a density
    /// (kg/mm³) it is kg·mm².
    pub inertia: [[f64; 3]; 3],
    /// kg: typed over its material's in its part, said of an assembly's parts
    /// alone (a part's own bodies say theirs, `Body::mass`); `centre` is then
    /// the typed one, on the axes it is typed on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass: Option<f64>,
    /// Where it has no plastic, asked of a 3D printed solid: along the same
    /// axes as `centre`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<Empty>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InterferencesParams {
    pub doc: DocId,
    /// Bodies by name or id, in an assembly components by name: one against
    /// every other, several against one another; none, all of them, hidden
    /// ones too. A component left out of the configuration showing is never
    /// compared, and a sub-assembly is one component.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<ObjectName>,
    /// The pairs this close or closer as well, mm, touching ones too (0: those
    /// alone); none, only what overlaps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<f64>,
    /// Where to go on from: `InterferencesResult::next` of the request before.
    #[serde(default)]
    pub from: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InterferencesResult {
    pub interferences: Vec<Interference>,
    /// How many pairs of bodies there are whose boxes meet (or come within
    /// `near`): those compared, in all the requests together.
    pub pairs: u32,
    /// Where the next request goes on from, when some are still to compare.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<u32>,
    /// The surface bodies asked about, in an assembly the component of each:
    /// no volume to overlap, not compared.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surfaces: Vec<ObjectName>,
    /// An assembly's: the components whose part is missing, as its tree names
    /// them, not compared.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// How many bodies or components with a solid there are.
    #[serde(default)]
    pub compared: u32,
}

/// Two bodies that overlap, touch, or come near; in an assembly a body of each
/// of two components, which come once for each two of their bodies that do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Interference {
    /// `Body::name`s, in an assembly `Component::name`s.
    pub a: ObjectName,
    pub b: ObjectName,
    /// In an assembly, the body of each it is, as its part's tree names it, one
    /// inside a sub-assembly after what it is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bodies: Option<[String; 2]>,
    /// What they share, where they overlap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlap: Option<Overlap>,
    /// How far apart they are, mm, where they do not (0: they touch), and
    /// the nearest point of each.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<[[f64; 3]; 2]>,
    /// Why the two could not be compared.
    #[serde(
        with = "cad_words::wire::option",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub problem: Option<cad_words::Text>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Overlap {
    /// mm³.
    pub volume: f64,
    /// The box round it, mm.
    pub low: [f64; 3],
    pub high: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InterferenceMeshParams {
    pub doc: DocId,
    /// As `Interference` names them.
    pub a: ObjectName,
    pub b: ObjectName,
    /// The most a triangle strays, mm: finer where what they share is small.
    pub linear_deflection: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SectionFacesParams {
    pub doc: DocId,
    pub at: crate::methods::shape::CutPlane,
    /// The most a triangle strays, mm.
    pub linear_deflection: f64,
}

/// The cut faces, meshed: each solid body's one piece of `mesh.bodies`,
/// its faces saying the body (a part's as its tree names it; in an assembly
/// `<component>/<body>`, the body as the component's mesh names it), its
/// faces turned to the side cut away.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SectionFacesResult {
    #[serde(flatten)]
    pub mesh: crate::methods::shape::TessellateResult,
    /// The bodies the plane crosses whose cut could not be made, named as a
    /// face's `body` is: drawn as the view cuts them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<ObjectName>,
}

/// What to cut and where. Lengths are mm in the part's frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SectionsParams {
    pub doc: DocId,
    /// `Body::name`s; every body when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bodies: Option<Vec<ObjectName>>,
    /// The direction stations are measured along (any length); the
    /// longest side of the bodies' box when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<[f64; 3]>,
    /// Where to cut: mm along `span` from the part's origin (the plane
    /// `span · p = at`), at most [`MAX_STATIONS`]. When absent, the
    /// engine's spacing, never refused: the extent's middle, its ends just
    /// inside, every twentieth of it, and either side of each kink.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stations: Option<Vec<f64>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SectionsResult {
    /// The span used, a unit vector.
    pub span: [f64; 3],
    /// The bodies' extent along it, mm.
    pub extent: [f64; 2],
    /// Where along it the bodies' outlines have corners (their vertices
    /// inside the ends, at the front or back of their cut there): a
    /// planform's kinks, a control surface's ends.
    #[serde(default)]
    pub kinks: Vec<f64>,
    /// The engine's spacing passed corners over: those
    /// inside the outlines (a hole's, a slot's, a rib's), or kinks so
    /// many that runs of them were cut either side of the run, to stay
    /// within [`MAX_STATIONS`]. False for stations asked for.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub simplified: bool,
    /// In order along the span.
    pub stations: Vec<StationCut>,
}

/// One plane's cut.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StationCut {
    /// mm along the span.
    pub at: f64,
    /// Each body's wires in the plane (none where it misses the bodies).
    pub outlines: Vec<Outline>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Outline {
    /// `Body::name`.
    pub body: ObjectName,
    /// A solid's cut closes; a surface's may not.
    pub closed: bool,
    /// Along the wire, mm, the part's frame; a closed one's first point
    /// not repeated at its end.
    pub points: Vec<[f64; 3]>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluations_on_the_wire() {
        let r: MassPropertiesResult = serde_json::from_value(serde_json::json!({
            "bodies": [
                {"body": "Extrude", "volume": 1000.0, "area": 600.0, "centre": [0.0, 0.0, 5.0],
                 "inertia": [[16666.7, 0.0, 0.0], [0.0, 16666.7, 0.0], [0.0, 0.0, 16666.7]]},
                {"body": "Loft", "area": 12.5, "centre": [1.0, 2.0, 3.0],
                 "inertia": [[1.0, -0.5, 0.0], [-0.5, 2.0, 0.0], [0.0, 0.0, 3.0]]}
            ]
        }))
        .unwrap();
        assert_eq!(r.bodies[0].volume, Some(1000.0));
        assert_eq!(r.bodies[1].volume, None, "a surface has no volume");
        assert_eq!(r.bodies[1].inertia[0][1], -0.5);
        let d: DistanceResult = serde_json::from_value(serde_json::json!({
            "distance": 3.0, "points": [[0.0, 0.0, 0.0], [0.0, 0.0, 3.0]]
        }))
        .unwrap();
        assert_eq!(d.points[1][2], 3.0);
        let s: SectionsResult = serde_json::from_value(serde_json::json!({
            "span": [1.0, 0.0, 0.0], "extent": [-450.0, 450.0], "kinks": [110.0],
            "stations": [{"at": 0.0, "outlines": [{"body": "Loft", "closed": true,
                "points": [[0.0, -170.0, 0.0], [0.0, 150.0, 0.0], [0.0, 0.0, 30.0]]}]},
                {"at": 600.0, "outlines": []}]
        }))
        .unwrap();
        assert_eq!(s.stations[0].outlines[0].body.as_str(), "Loft");
        assert!(s.stations[1].outlines.is_empty());
        assert!(!s.simplified, "absent: nothing passed over");
        let simplified = SectionsResult {
            simplified: true,
            ..s.clone()
        };
        let v = serde_json::to_value(&simplified).unwrap();
        assert_eq!(v["simplified"], true);
        assert_eq!(
            serde_json::from_value::<SectionsResult>(v).unwrap(),
            simplified
        );
        assert!(
            serde_json::to_value(&s)
                .unwrap()
                .get("simplified")
                .is_none(),
            "false stays out"
        );
        let p = serde_json::to_value(SectionsParams {
            doc: DocId(1),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            p,
            serde_json::json!({"doc": 1}),
            "what is not given stays out"
        );
    }
}
