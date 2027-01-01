//! Drawings in the mock kernel. The mock builds no solids,
//! so it answers `drawing.*` for any object with the app's engine's
//! projection of the showcase part (as both engines build it), recorded in
//! `fixtures/showcase-drawing.json` by `examples/drawing_fixture.rs`: the
//! six standard views, the eight isometric corners, and one section
//! (Front, through the origin).
//!
//! A frame within 1e-6 of a recorded one gets the recording. Any other
//! frame gets the mock's wireframe fallback: every edge of the part,
//! sampled in 3D, mapped onto the view, all visible and sharp (no hidden
//! line removal). A section other than the recorded one gets the plain
//! projection with no regions. References resolve to the recorded
//! geometry of the element they name and live in memory.

use cad_core::ids::{ElementName, ObjectName};
use cad_protocol::methods::drawing::{
    Curve2, EdgeClass, ElementGeometry, ProjectParams, ProjectResult, ProjectedCurve,
    ProjectedPoint, RefState, Resolved, SectionCut, ViewFrame,
};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const FIXTURE: &str = include_str!("fixtures/showcase-drawing.json");
const SAME: f64 = 1e-6;

#[derive(Deserialize)]
struct Fixture {
    revision: String,
    views: Vec<View>,
    section: SectionView,
    edges: Vec<SampledEdge>,
    vertices: Vec<Vertex>,
    elements: BTreeMap<ElementName, ElementGeometry>,
}

#[derive(Deserialize)]
struct View {
    frame: ViewFrame,
    result: ProjectResult,
}

#[derive(Deserialize)]
struct SectionView {
    frame: ViewFrame,
    section: SectionCut,
    result: ProjectResult,
}

#[derive(Deserialize)]
struct SampledEdge {
    name: ElementName,
    points: Vec<[f64; 3]>,
}

#[derive(Deserialize)]
struct Vertex {
    name: ElementName,
    at: [f64; 3],
}

fn fixture() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    // Invariant: the fixture is compiled in and parsed by a unit test.
    F.get_or_init(|| serde_json::from_str(FIXTURE).expect("the drawing fixture parses"))
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= SAME)
}

fn same_frame(a: &ViewFrame, b: &ViewFrame) -> bool {
    near(a.toward_viewer, b.toward_viewer) && near(a.right, b.right)
}

/// Whether `p` lies on the section's plane: any point of it names the same
/// cut.
fn on_plane(p: [f64; 3], s: &SectionCut) -> bool {
    let d = [p[0] - s.origin[0], p[1] - s.origin[1], p[2] - s.origin[2]];
    (d[0] * s.normal[0] + d[1] * s.normal[1] + d[2] * s.normal[2]).abs() < 1e-6
}

/// `drawing.project` for any object: the recording, or the wireframe.
pub(crate) fn project(p: &ProjectParams) -> ProjectResult {
    let f = fixture();
    let s = &f.section;
    let full = match &p.section {
        Some(cut)
            if cut.parents.is_empty()
                && same_frame(&s.frame, &p.frame)
                && near(s.section.normal, cut.normal)
                && on_plane(cut.origin, &s.section) =>
        {
            s.result.clone()
        }
        _ => f
            .views
            .iter()
            .find(|v| same_frame(&v.frame, &p.frame))
            .map(|v| v.result.clone())
            .unwrap_or_else(|| wireframe(f, &p.frame)),
    };
    filter(full, p)
}

fn wireframe(f: &Fixture, frame: &ViewFrame) -> ProjectResult {
    let curves = f
        .edges
        .iter()
        .map(|e| {
            let points: Vec<[f64; 2]> = e.points.iter().map(|p| frame.map(*p)).collect();
            let curve = match points.as_slice() {
                [start, end] => Curve2::Line {
                    start: *start,
                    end: *end,
                },
                _ => Curve2::Polyline { points },
            };
            ProjectedCurve {
                curve,
                visible: true,
                class: EdgeClass::Sharp,
                source: Some(e.name.clone()),
                component: None,
                edge_on: false,
            }
        })
        .collect();
    let points = f
        .vertices
        .iter()
        .map(|v| ProjectedPoint {
            at: frame.map(v.at),
            visible: true,
            source: v.name.clone(),
            component: None,
        })
        .collect();
    ProjectResult {
        hidden_left_out: false,
        revision: f.revision.clone(),
        curves,
        points,
        regions: vec![],
        bends: Vec::new(),
        bounds: [[0.0; 2]; 2],
    }
}

/// An assembly's edge or vertex, placed: its component, its name on the
/// component's part, its points (mm).
pub(crate) type PlacedEdge = (ObjectName, ElementName, Vec<[f64; 3]>);
pub(crate) type PlacedVertex = (ObjectName, ElementName, [f64; 3]);

/// `drawing.project` of an assembly: the mock's wireframe
/// of its shown components (boxes and cylinders, `mock_assembly`), every
/// curve and point saying its component, all visible and sharp. `edges`
/// and `vertices` are already what the request keeps (`hide`, `only`).
pub(crate) fn project_assembly(
    edges: &[PlacedEdge],
    vertices: &[PlacedVertex],
    p: &ProjectParams,
) -> ProjectResult {
    let frame = &p.frame;
    let curves: Vec<ProjectedCurve> = edges
        .iter()
        .map(|(comp, name, pts)| {
            let points: Vec<[f64; 2]> = pts.iter().map(|q| frame.map(*q)).collect();
            let curve = match points.as_slice() {
                [start, end] => Curve2::Line {
                    start: *start,
                    end: *end,
                },
                _ => Curve2::Polyline { points },
            };
            ProjectedCurve {
                curve,
                visible: true,
                // a round face's outline names the face
                class: if name.as_str().starts_with("Face") {
                    EdgeClass::Silhouette
                } else {
                    EdgeClass::Sharp
                },
                source: Some(name.clone()),
                component: Some(comp.clone()),
                edge_on: false,
            }
        })
        .collect();
    let points = vertices
        .iter()
        .map(|(comp, name, at)| ProjectedPoint {
            at: frame.map(*at),
            visible: true,
            source: name.clone(),
            component: Some(comp.clone()),
        })
        .collect();
    // what it is a picture of: every point, to the micrometre
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (comp, name, pts) in edges {
        for b in comp.as_str().bytes().chain(name.as_str().bytes()) {
            hash = (hash ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
        for q in pts.iter().flatten() {
            hash = (hash ^ ((q * 1000.0).round() as i64 as u64)).wrapping_mul(0x100_0000_01b3);
        }
    }
    // its explode lines, whole: the mock hides nothing
    let trails = p.trails.iter().flat_map(|t| {
        t.points.windows(2).map(|w| ProjectedCurve {
            curve: Curve2::Line {
                start: frame.map(w[0]),
                end: frame.map(w[1]),
            },
            visible: true,
            class: EdgeClass::Trail,
            source: None,
            component: Some(t.component.clone()),
            edge_on: false,
        })
    });
    let curves = Vec::into_iter(curves).chain(trails).collect();
    let r = ProjectResult {
        hidden_left_out: false,
        revision: format!("mock-assembly-{hash:016x}"),
        curves,
        points,
        regions: vec![],
        bends: Vec::new(),
        bounds: [[0.0; 2]; 2],
    };
    filter(r, p)
}

/// The reply to `p`: `r`, or only its revision when `p` only checks one
/// (`ProjectParams::check`), as the app's engine answers.
pub(crate) fn answer(r: ProjectResult, p: &ProjectParams) -> ProjectResult {
    if p.check.is_none() {
        return r;
    }
    ProjectResult {
        revision: r.revision,
        ..Default::default()
    }
}

/// Drops what the request leaves out, as the kernel does, and recomputes
/// the bounds of what is left.
fn filter(mut r: ProjectResult, p: &ProjectParams) -> ProjectResult {
    let tangent = p.tangent;
    r.hidden_left_out = p.hidden
        && p.hidden_at_most
            .is_some_and(|most| r.curves.iter().filter(|c| !c.visible).count() > most);
    let hidden = p.hidden && !r.hidden_left_out;
    r.curves
        .retain(|c| (hidden || c.visible) && (tangent || c.class != EdgeClass::Tangent));
    r.points.retain(|p| hidden || p.visible);
    let mut pts: Vec<[f64; 2]> = r.points.iter().map(|p| p.at).collect();
    for c in r
        .curves
        .iter()
        .map(|c| &c.curve)
        .chain(r.regions.iter().flat_map(|g| g.loops.iter().flatten()))
    {
        extent(c, &mut pts);
    }
    r.bounds = match pts.first() {
        None => [[0.0; 2]; 2],
        Some(&first) => pts.iter().fold([first, first], |[lo, hi], p| {
            [
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            ]
        }),
    };
    r
}

/// Points whose box is the curve's (conics sampled finely enough for a
/// mock).
fn extent(c: &Curve2, out: &mut Vec<[f64; 2]>) {
    use std::f64::consts::TAU;
    let conic = |center: [f64; 2], a: f64, b: f64, rot: f64, t0: f64, t1: f64, out: &mut Vec<_>| {
        let (s, c) = rot.sin_cos();
        for i in 0..=128 {
            let t = t0 + (t1 - t0) * i as f64 / 128.0;
            let (x, y) = (a * t.cos(), b * t.sin());
            out.push([center[0] + x * c - y * s, center[1] + x * s + y * c]);
        }
    };
    match *c {
        Curve2::Line { start, end } => out.extend([start, end]),
        Curve2::Polyline { ref points } => out.extend(points.iter().copied()),
        Curve2::Circle { center, radius } => {
            out.push([center[0] - radius, center[1] - radius]);
            out.push([center[0] + radius, center[1] + radius]);
        }
        Curve2::Arc {
            center,
            radius,
            start,
            end,
        } => conic(center, radius, radius, 0.0, start, end, out),
        Curve2::Ellipse {
            center,
            major,
            minor,
            rotation,
        } => conic(center, major, minor, rotation, 0.0, TAU, out),
        Curve2::EllipticArc {
            center,
            major,
            minor,
            rotation,
            start,
            end,
        } => conic(center, major, minor, rotation, start, end, out),
    }
}

/// References a mock document holds: by id, the object and element.
/// Saved with the mock's file, as FreeCAD's live in the part's.
#[derive(Clone, Default, serde::Serialize, Deserialize)]
pub(crate) struct MockRefs {
    refs: BTreeMap<String, (ObjectName, ElementName)>,
    next: BTreeMap<String, u32>,
}

/// Whether the recorded part has `element`.
pub(crate) fn has_element(element: &ElementName) -> bool {
    fixture().elements.contains_key(element)
}

/// A mock reference by "id": it names its element, so nothing
/// is kept in the part (`id:<object>/<element>`).
pub(crate) const ID_PREFIX: &str = "id:";

fn by_id(reference: &str) -> Option<(ObjectName, ElementName)> {
    let rest = reference.strip_prefix(ID_PREFIX)?;
    let (object, element) = rest.rsplit_once('/')?;
    Some((ObjectName::from(object), ElementName(element.into())))
}

impl MockRefs {
    /// References to `elements`: by id, written nowhere.
    pub(crate) fn add(
        &mut self,
        _holder: &str,
        object: &ObjectName,
        elements: &[ElementName],
    ) -> Vec<String> {
        elements
            .iter()
            .map(|e| format!("{ID_PREFIX}{object}/{}", e.0))
            .collect()
    }

    /// Points a held reference (a mock file's from before ids) elsewhere;
    /// an id names one element, so it is refused.
    pub(crate) fn rebind(&mut self, reference: &str, element: &ElementName) -> bool {
        if reference.starts_with(ID_PREFIX) {
            return false;
        }
        match self.refs.get_mut(reference) {
            Some(entry) => {
                entry.1 = element.clone();
                true
            }
            None => false,
        }
    }

    pub(crate) fn remove(&mut self, refs: &[String]) {
        for r in refs {
            self.refs.remove(r);
        }
    }

    pub(crate) fn resolve(&self, refs: &[String]) -> Vec<Resolved> {
        refs.iter()
            .map(|r| {
                let named = by_id(r);
                let found = named
                    .as_ref()
                    .or_else(|| self.refs.get(r))
                    .and_then(|(_, e)| fixture().elements.get(e).map(|g| (e, g)));
                Resolved {
                    reference: r.clone(),
                    state: if found.is_some() {
                        RefState::Ok
                    } else {
                        RefState::Lost
                    },
                    element: found.map(|(e, _)| e.clone()),
                    geometry: found.map(|(_, g)| g.clone()),
                    candidates: vec![],
                    body: None,
                    hole: None,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(name: &str) -> ElementName {
        ElementName(name.into())
    }

    fn params(toward: [f64; 3], right: [f64; 3]) -> ProjectParams {
        ProjectParams {
            hidden_at_most: None,
            curves: None,
            doc: cad_core::ids::DocId(1),
            object: "Anything".into(),
            frame: ViewFrame {
                toward_viewer: toward,
                right,
            },
            section: None,
            hidden: true,
            tangent: true,
            hide: vec![],
            only: vec![],
            configuration: None,
            part: None,
            flat: None,
            check: None,
            state: None,
            moves: vec![],
            trails: vec![],
        }
    }

    #[test]
    fn the_fixture_has_every_view_and_element() {
        let f = fixture();
        assert_eq!(f.views.len(), 14);
        assert!(!f.section.result.regions.is_empty());
        assert!(f.elements.keys().any(|e| e.as_str() == "Face1"));
        for v in &f.views {
            assert!(v.frame.up()[2] >= -1e-9, "up is never down: {:?}", v.frame);
            assert!(v.result.curves.iter().all(|c| c.source.is_some()));
        }
        // 1.1 MB with the showcase's canopy and surfaces
        assert!(FIXTURE.len() < 3 << 19, "keep the fixture small");
    }

    #[test]
    fn hidden_and_tangent_flags_filter() {
        let all = project(&params([0.0, -1.0, 0.0], [1.0, 0.0, 0.0]));
        assert!(all.curves.iter().any(|c| !c.visible));
        assert!(all.curves.iter().any(|c| c.class == EdgeClass::Tangent));
        let mut p = params([0.0, -1.0, 0.0], [1.0, 0.0, 0.0]);
        p.hidden = false;
        p.tangent = false;
        let some = project(&p);
        assert!(some.curves.len() < all.curves.len());
        assert!(
            some.curves
                .iter()
                .all(|c| c.visible && c.class != EdgeClass::Tangent)
        );
        assert!(some.points.iter().all(|p| p.visible));
        // the showcase's front view spans x -55..40, z 0..rib top
        let [lo, hi] = all.bounds;
        assert!(
            (lo[0] + 55.0).abs() < 1e-3 && (hi[0] - 40.0).abs() < 1e-3,
            "{lo:?} {hi:?}"
        );
    }

    /// A check is answered with the revision alone.
    #[test]
    fn a_check_gets_the_revision_alone() {
        let mut p = params([0.0, -1.0, 0.0], [1.0, 0.0, 0.0]);
        let full = answer(project(&p), &p);
        assert!(!full.curves.is_empty());
        p.check = Some("anything".into());
        let checked = answer(project(&p), &p);
        assert_eq!(checked.revision, full.revision);
        assert!(checked.curves.is_empty() && checked.points.is_empty());
    }

    #[test]
    fn other_frames_get_the_wireframe() {
        let r = project(&params([0.0, -0.6, 0.8], [1.0, 0.0, 0.0]));
        let f = fixture();
        assert_eq!(r.curves.len(), f.edges.len());
        assert!(
            r.curves
                .iter()
                .all(|c| c.visible && c.class == EdgeClass::Sharp)
        );
        assert_eq!(r.points.len(), f.vertices.len());
        assert!(r.bounds[1][0] > r.bounds[0][0]);
    }

    #[test]
    fn only_the_recorded_section_has_regions() {
        let mut p = params([0.0, -1.0, 0.0], [1.0, 0.0, 0.0]);
        p.section = Some(SectionCut {
            origin: [0.0; 3],
            normal: [0.0, -1.0, 0.0],
            parents: Vec::new(),
            uncut: Vec::new(),
        });
        let cut = project(&p);
        assert!(!cut.regions.is_empty());
        assert!(cut.regions[0].loops[0].len() >= 3);
        // a section of a section is not what was recorded
        let mut of_a_section = p.clone();
        if let Some(s) = &mut of_a_section.section {
            s.parents
                .push(cad_protocol::methods::drawing::SectionPlane {
                    origin: [0.0; 3],
                    normal: [0.0, 0.0, 1.0],
                });
        }
        assert!(project(&of_a_section).regions.is_empty());
        p.section = Some(SectionCut {
            origin: [0.0, 5.0, 0.0],
            normal: [0.0, -1.0, 0.0],
            parents: Vec::new(),
            uncut: Vec::new(),
        });
        let plain = project(&p);
        assert!(plain.regions.is_empty());
        assert_eq!(
            plain.curves,
            project(&params([0.0, -1.0, 0.0], [1.0, 0.0, 0.0])).curves
        );
    }

    #[test]
    fn references_resolve_rebind_and_go() {
        let mut refs = MockRefs::default();
        let ids = refs.add(
            "D1",
            &"Body".into(),
            &[el("Edge1"), el("Face2"), el("Edge9999")],
        );
        // by id: each names its element, kept nowhere
        assert_eq!(ids, ["id:Body/Edge1", "id:Body/Face2", "id:Body/Edge9999"]);
        let r = refs.resolve(&ids);
        assert_eq!(r[0].state, RefState::Ok);
        assert_eq!(r[0].element.as_ref().unwrap().as_str(), "Edge1");
        assert!(r[0].geometry.is_some());
        assert_eq!(r[2].state, RefState::Lost);
        assert!(
            !refs.rebind(&ids[0], &el("Vertex1")),
            "Each id belongs to one element"
        );
        refs.remove(&ids[1..2]);
        assert_eq!(
            refs.resolve(&ids[1..2])[0].state,
            RefState::Ok,
            "the part's, not the drawing's"
        );
        // a mock file's held reference from before ids still resolves and rebinds
        refs.refs
            .insert("D1:1".into(), ("Body".into(), el("Edge1")));
        assert!(refs.rebind("D1:1", &el("Vertex1")));
        assert!(matches!(
            refs.resolve(&["D1:1".to_owned()])[0].geometry,
            Some(ElementGeometry::Point { .. })
        ));
    }

    /// An assembly's views: the components' wireframe,
    /// each curve its component's; one hidden is left out, its ghosts are
    /// only it.
    #[test]
    fn an_assembly_projects_its_components() {
        use crate::mock::MockKernel;
        use cad_core::assembly::Placement;
        use cad_protocol::assembly::PartSource;
        use futures::executor::block_on;
        let dir =
            std::env::temp_dir().join(format!("cad-mock-assembly-drawing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let k = MockKernel::spawn().unwrap();
        let c = &k.client;
        let plate = block_on(c.doc_new("Plate", true)).unwrap();
        block_on(c.doc_save(plate.id, Some(&dir.join("Plate.vola")))).unwrap();
        let pin = block_on(c.doc_new("Pin", true)).unwrap();
        block_on(c.doc_save(pin.id, Some(&dir.join("Pin.vola")))).unwrap();
        let asm = block_on(c.doc_new_assembly("Hinge")).unwrap();
        let p = block_on(c.assembly_insert(asm.id, PartSource::Open { part: plate.id }, None))
            .unwrap()
            .made
            .unwrap();
        let q = block_on(c.assembly_insert(
            asm.id,
            PartSource::Open { part: pin.id },
            Some(Placement::translated(glam::DVec3::new(20.0, 30.0, 10.0))),
        ))
        .unwrap();
        let tree = q.tree;
        let q = q.made.unwrap();
        let object = tree.assembly.unwrap().name;
        let top = |hide: Vec<ObjectName>, only: Vec<ObjectName>| {
            block_on(c.drawing_project(ProjectParams {
                curves: None,
                doc: asm.id,
                object: object.clone(),
                hide,
                only,
                ..params([0.0, 0.0, 1.0], [1.0, 0.0, 0.0])
            }))
            .unwrap()
        };
        let all = top(vec![], vec![]);
        let comps: std::collections::BTreeSet<_> = all
            .curves
            .iter()
            .filter_map(|c| c.component.clone())
            .collect();
        assert_eq!(comps, [p.clone(), q.clone()].into_iter().collect());
        // the plate's twelve edges, the pin's three and its outline's
        // three, named on their parts
        assert_eq!(all.curves.len(), 18);
        assert!(all.curves.iter().all(|c| c.source.is_some()));
        assert_eq!(all.points.len(), 10);
        let hidden = top(vec![q.clone()], vec![]);
        assert!(
            hidden
                .curves
                .iter()
                .all(|c| c.component.as_ref() == Some(&p))
        );
        assert_ne!(hidden.revision, all.revision);
        let ghosts = top(vec![], vec![q.clone()]);
        assert_eq!(ghosts.curves.len(), 6);
        // the pin's top rim sits where it was placed, seen from above
        let rim = ghosts
            .curves
            .iter()
            .find(|c| c.source.as_ref().map(|e| e.as_str()) == Some("Edge1"))
            .unwrap();
        let Curve2::Polyline { points } = &rim.curve else {
            panic!("a rim is sampled")
        };
        assert!((points[0][0] - 25.0).abs() < 1e-9 && (points[0][1] - 30.0).abs() < 1e-9);
    }
}
