//! The assembly showcase: the showcase part on a base
//! plate with a pin and its cap, a roller, a bracket and a flap, put
//! together with every standard mate (Coincident, Concentric, Distance,
//! Lock, Tangent, Parallel, Perpendicular, Angle), through the protocol as
//! the app would. Needs an engine that builds solids. The parts are saved
//! (an assembly links parts by their files) in a folder of their own under
//! the system's temporary folder; the assembly is left unsaved.

use super::{Builder, Ends, ShowcaseError, Step, add, blind, fail, line, text};
use crate::KernelClient;
use crate::MateAsk;
use cad_core::assembly::{Entity, MateAlign, MateKind, MateRef, Placement};
use cad_core::document::DocumentState;
use cad_core::ids::{DocId, ElementKind, ElementName, ObjectName};
use cad_protocol::assembly::PartSource;
use cad_protocol::methods::{feature, shape, sketch};
use cad_protocol::sketch::{Geometry, SketchOp};
use glam::DVec3;
use std::path::{Path, PathBuf};

/// The assembly's label, and so its tab's.
pub const LABEL: &str = "Assembly Showcase";

/// Where the showcase's parts are saved: a folder of this run's.
pub fn folder() -> PathBuf {
    std::env::temp_dir().join(format!("cad-assembly-showcase-{}", std::process::id()))
}

/// The base plate, mm: 200 by 120, 10 thick, two holes for pins at its
/// back corners.
pub const BASE: [f64; 3] = [200.0, 120.0, 10.0];
pub const HOLE_R: f64 = 5.0;
pub const HOLES: [[f64; 2]; 2] = [[20.0, 100.0], [180.0, 100.0]];
/// The pin: 5 mm radius, 30 long; it stands this far above the plate.
pub const PIN: [f64; 2] = [5.0, 30.0];
pub const PIN_PROUD: f64 = 15.0;
/// The roller's radius and length (along x).
pub const ROLLER: [f64; 2] = [8.0, 60.0];
/// The flap's angle to the plate, degrees.
pub const FLAP_ANGLE: f64 = 30.0;
/// How far the showcase part's straight side is from the plate's front.
pub const SHOWCASE_INSET: f64 = 25.0;

/// Builds the assembly showcase and returns its tree.
pub async fn build(k: &KernelClient) -> Result<DocumentState, ShowcaseError> {
    let dir = folder();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| ShowcaseError {
        doc: None,
        step: "the parts' folder",
        message: e.to_string(),
    })?;
    // the showcase part, as File > Open Showcase Part makes it
    let showcase = super::build(k).await?;
    let ext = cad_brand::PART_EXT;
    k.doc_save(showcase.id, Some(&dir.join(format!("Showcase.{ext}"))))
        .await
        .map_err(|e| fail(Some(showcase.id), "saving the showcase part", e))?;
    let base = part(k, &dir, "Base Plate", Shape::Plate).await?;
    let pin = part(k, &dir, "Pin", Shape::Rod(PIN[0], PIN[1])).await?;
    let cap = part(k, &dir, "Cap", Shape::Rod(8.0, 6.0)).await?;
    let roller = part(k, &dir, "Roller", Shape::Roller).await?;
    let bracket = part(k, &dir, "Bracket", Shape::Block([30.0, 20.0, 40.0])).await?;
    let flap = part(k, &dir, "Flap", Shape::Block([40.0, 30.0, 4.0])).await?;

    let info = k
        .doc_new_assembly(LABEL)
        .await
        .map_err(|e| fail(None, "New Assembly", e))?;
    let mut a = Assembler {
        k,
        doc: info.id,
        step: "Insert Components",
    };
    let parts = Parts {
        base,
        showcase: showcase.id,
        pin,
        cap,
        roller,
        bracket,
        flap,
    };
    a.run(parts).await.map_err(|message| ShowcaseError {
        doc: Some(info.id),
        step: a.step,
        message,
    })?;
    k.doc_tree(info.id)
        .await
        .map_err(|e| fail(Some(info.id), "the tree", e))
}

enum Shape {
    /// The base plate: a box with two holes through it.
    Plate,
    /// A cylinder standing on the Top Plane: radius, length.
    Rod(f64, f64),
    /// A cylinder lying along x, from the Right Plane.
    Roller,
    /// A box from the origin.
    Block([f64; 3]),
}

/// A part made and saved as `<label>.volapart` in `dir`.
async fn part(
    k: &KernelClient,
    dir: &Path,
    label: &str,
    shape: Shape,
) -> Result<DocId, ShowcaseError> {
    let info = k
        .doc_new(label, true)
        .await
        .map_err(|e| fail(None, "New Part", e))?;
    let doc = info.id;
    let mut b = Builder {
        k,
        doc,
        part: ObjectName::from(""),
        step: "New Part",
        all: true,
    };
    b.make(shape).await.map_err(|message| ShowcaseError {
        doc: Some(doc),
        step: b.step,
        message,
    })?;
    let ext = cad_brand::PART_EXT;
    k.doc_save(doc, Some(&dir.join(format!("{label}.{ext}"))))
        .await
        .map_err(|e| fail(Some(doc), "saving a part", e))?;
    Ok(doc)
}

fn rectangle(min: [f64; 2], max: [f64; 2]) -> Vec<SketchOp> {
    let c = [
        [min[0], min[1]],
        [max[0], min[1]],
        [max[0], max[1]],
        [min[0], max[1]],
    ];
    (0..4).map(|i| line(c[i], c[(i + 1) % 4])).collect()
}

fn circle(center: [f64; 2], radius: f64) -> SketchOp {
    add(Geometry::Circle { center, radius })
}

impl Builder<'_> {
    async fn make(&mut self, shape: Shape) -> Step<()> {
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        self.part = tree
            .part
            .as_ref()
            .map(|p| p.name.clone())
            .ok_or("the new document has no part")?;
        self.step = "the sketch";
        let (plane, ops, length) = match &shape {
            Shape::Plate => (
                sketch::BasePlane::Xy,
                rectangle([0.0, 0.0], [BASE[0], BASE[1]]),
                BASE[2],
            ),
            Shape::Rod(r, h) => (sketch::BasePlane::Xy, vec![circle([0.0, 0.0], *r)], *h),
            Shape::Roller => (
                sketch::BasePlane::Yz,
                vec![circle([0.0, 0.0], ROLLER[0])],
                ROLLER[1],
            ),
            Shape::Block(size) => (
                sketch::BasePlane::Xy,
                rectangle([0.0, 0.0], [size[0], size[1]]),
                size[2],
            ),
        };
        let (s, _) = self.sketch_on_plane(plane).await?;
        self.apply(&s, "Profile", ops).await?;
        self.step = "the solid";
        self.extrude(&s, vec![], feature::Operation::Add, blind(length))
            .await?;
        if let Shape::Plate = shape {
            self.step = "the holes";
            let (s, _) = self.sketch_on_plane(sketch::BasePlane::Xy).await?;
            let ops = HOLES.iter().map(|c| circle(*c, HOLE_R)).collect();
            self.apply(&s, "Holes", ops).await?;
            self.extrude(
                &s,
                vec![],
                feature::Operation::Cut,
                Ends::ThroughAll { reversed: false },
            )
            .await?;
        }
        Ok(())
    }
}

struct Parts {
    base: DocId,
    showcase: DocId,
    pin: DocId,
    cap: DocId,
    roller: DocId,
    bracket: DocId,
    flap: DocId,
}

struct Assembler<'a> {
    k: &'a KernelClient,
    doc: DocId,
    step: &'static str,
}

/// A flat face whose plane passes through `at` with normal `n` (in the
/// component's frame).
fn plane(at: [f64; 3], n: [f64; 3]) -> impl Fn(&Entity) -> bool {
    move |e: &Entity| {
        matches!(e, Entity::Plane { origin, normal }
            if (*normal - DVec3::from_array(n)).length() < 1e-3
                && (*origin - DVec3::from_array(at)).dot(*normal).abs() < 1e-3)
    }
}

/// A round face of `radius`, its axis through `(x, y)` when given.
fn round(radius: f64, through: Option<[f64; 2]>) -> impl Fn(&Entity) -> bool {
    move |e: &Entity| {
        matches!(e, Entity::Cylinder { origin, radius: r, .. }
            if (r - radius).abs() < 1e-3
                && through.is_none_or(|[x, y]| (origin.x - x).abs() < 1e-3 && (origin.y - y).abs() < 1e-3))
    }
}

fn whole(component: &ObjectName) -> MateRef {
    MateRef {
        component: component.clone(),
        element: ElementName::default(),
        datum: None,
    }
}

impl Assembler<'_> {
    async fn insert(&self, part: DocId, at: [f64; 3]) -> Step<ObjectName> {
        // on an engine that publishes, the part stays in its own engine and
        // its result comes over
        let hello = self.k.hello().await.map_err(text)?;
        let publishes = hello
            .capabilities
            .iter()
            .any(|c| c == cad_protocol::methods::part::RESULT_CAPABILITY);
        let source = if publishes {
            let tree = self.k.doc_tree(part).await.map_err(text)?;
            let path = tree.path.clone().ok_or("the part has no file")?;
            self.k
                .forward_part_result(part, self.doc, tree.path, tree.uid)
                .await
                .map_err(text)?;
            PartSource::file(path)
        } else {
            PartSource::Open { part }
        };
        let r = self
            .k
            .assembly_insert(
                self.doc,
                source,
                Some(Placement::translated(DVec3::from_array(at))),
            )
            .await
            .map_err(text)?;
        r.made.ok_or_else(|| "the insert named no component".into())
    }

    /// The one face of a component whose entity (in the component's own
    /// frame) `matches`.
    async fn face(
        &self,
        component: &ObjectName,
        matches: impl Fn(&Entity) -> bool,
    ) -> Step<MateRef> {
        let shape = self
            .k
            .shape_tessellate(shape::TessellateParams {
                fineness: None,
                fast: None,
                doc: self.doc,
                object: component.clone(),
                linear_deflection: 1.0,
                angular_deflection: 30.0,
                part: Default::default(),
                have: None,
            })
            .await
            .map_err(text)?;
        let refs: Vec<MateRef> = (1..=shape.result.faces.len() as u32)
            .map(|i| MateRef {
                component: component.clone(),
                element: ElementName::new(ElementKind::Face, i),
                datum: None,
            })
            .collect();
        let entities = self
            .k
            .assembly_entities(self.doc, refs.clone())
            .await
            .map_err(text)?;
        let mut found: Vec<MateRef> = refs
            .into_iter()
            .zip(entities)
            .filter(|(_, e)| e.as_ref().is_some_and(&matches))
            .map(|(r, _)| r)
            .collect();
        match found.len() {
            1 => Ok(found.remove(0)),
            n => Err(format!("expected one face of {component} there, found {n}")),
        }
    }

    /// The one edge of a component whose entity (in its own frame)
    /// `matches`.
    async fn edge(
        &self,
        component: &ObjectName,
        matches: impl Fn(&Entity) -> bool,
    ) -> Step<MateRef> {
        let shape = self
            .k
            .shape_tessellate(shape::TessellateParams {
                fineness: None,
                fast: None,
                doc: self.doc,
                object: component.clone(),
                linear_deflection: 1.0,
                angular_deflection: 30.0,
                part: Default::default(),
                have: None,
            })
            .await
            .map_err(text)?;
        let refs: Vec<MateRef> = (1..=shape.result.edges.len() as u32)
            .map(|i| MateRef {
                component: component.clone(),
                element: ElementName::new(ElementKind::Edge, i),
                datum: None,
            })
            .collect();
        let entities = self
            .k
            .assembly_entities(self.doc, refs.clone())
            .await
            .map_err(text)?;
        let mut found: Vec<MateRef> = refs
            .into_iter()
            .zip(entities)
            .filter(|(_, e)| e.as_ref().is_some_and(&matches))
            .map(|(r, _)| r)
            .collect();
        match found.len() {
            1 => Ok(found.remove(0)),
            n => Err(format!("expected one edge of {component} there, found {n}")),
        }
    }

    /// The first face of a component that `matches`: one of several in a
    /// plane (the showcase part's underside is split by its recesses).
    async fn some_face(
        &self,
        component: &ObjectName,
        matches: impl Fn(&Entity) -> bool,
    ) -> Step<MateRef> {
        let shape = self
            .k
            .shape_tessellate(shape::TessellateParams {
                fineness: None,
                fast: None,
                doc: self.doc,
                object: component.clone(),
                linear_deflection: 1.0,
                angular_deflection: 30.0,
                part: Default::default(),
                have: None,
            })
            .await
            .map_err(text)?;
        let refs: Vec<MateRef> = (1..=shape.result.faces.len() as u32)
            .map(|i| MateRef {
                component: component.clone(),
                element: ElementName::new(ElementKind::Face, i),
                datum: None,
            })
            .collect();
        let entities = self
            .k
            .assembly_entities(self.doc, refs.clone())
            .await
            .map_err(text)?;
        refs.into_iter()
            .zip(entities)
            .find(|(_, e)| e.as_ref().is_some_and(&matches))
            .map(|(r, _)| r)
            .ok_or_else(|| format!("no face of {component} there"))
    }

    /// Whether a distance keeps the side its components are on now with
    /// `flip`, as the Mate tool works it out.
    async fn keeps_side(
        &self,
        kind: MateKind,
        first: &MateRef,
        second: &MateRef,
        value: f64,
    ) -> Step<bool> {
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        let a = tree.assembly.as_ref().ok_or("no assembly")?;
        let es = self
            .k
            .assembly_entities(self.doc, vec![first.clone(), second.clone()])
            .await
            .map_err(text)?;
        let placed = |r: &MateRef, e: &Option<Entity>| -> Step<Entity> {
            let c = a.component(&r.component).ok_or("a component is gone")?;
            let e = e.ok_or("an entity no mate takes")?;
            Ok(e.placed(&c.placement))
        };
        let (x, y) = (placed(first, &es[0])?, placed(second, &es[1])?);
        Ok(cad_core::assembly::flip_keeps_side(kind, &x, &y, value))
    }

    async fn mate(
        &self,
        kind: MateKind,
        first: MateRef,
        second: MateRef,
        align: Option<MateAlign>,
        value: Option<f64>,
    ) -> Step<ObjectName> {
        let flip = self
            .keeps_side(kind, &first, &second, value.unwrap_or(0.0))
            .await?;
        let r = self
            .k
            .mate_create(
                self.doc,
                &MateAsk {
                    kind,
                    first,
                    second,
                    align,
                    value,
                    flip,
                    limits: None,
                    align_axes: false,
                    expression: None,
                },
            )
            .await
            .map_err(text)?;
        r.made.ok_or_else(|| "the mate was not named".into())
    }

    async fn run(&mut self, p: Parts) -> Step<()> {
        self.step = "Insert Components";
        let base = self.insert(p.base, [0.0, 0.0, 0.0]).await?;
        let showcase = self.insert(p.showcase, [100.0, 60.0, 40.0]).await?;
        let pin = self.insert(p.pin, [16.0, 96.0, 50.0]).await?;
        let roller = self.insert(p.roller, [60.0, 100.0, 40.0]).await?;
        let bracket = self.insert(p.bracket, [160.0, 10.0, 30.0]).await?;
        let flap = self.insert(p.flap, [150.0, 50.0, 30.0]).await?;
        let top = self
            .face(&base, plane([0.0, 0.0, BASE[2]], [0.0, 0.0, 1.0]))
            .await?;
        let right = self
            .face(&base, plane([BASE[0], 0.0, 0.0], [1.0, 0.0, 0.0]))
            .await?;
        let front = self
            .face(&base, plane([0.0, 0.0, 0.0], [0.0, -1.0, 0.0]))
            .await?;

        // the showcase part stands on the plate, square to its front and
        // set in from it
        self.step = "Coincident: the showcase part on the plate";
        let under = self
            .some_face(&showcase, plane([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]))
            .await?;
        self.mate(MateKind::Coincident, top.clone(), under, None, None)
            .await?;
        self.step = "Parallel: the showcase part square to the front";
        let straight = self
            .some_face(&showcase, plane([0.0, -25.0, 0.0], [0.0, -1.0, 0.0]))
            .await?;
        self.mate(
            MateKind::Parallel,
            front.clone(),
            straight.clone(),
            Some(MateAlign::Aligned),
            None,
        )
        .await?;
        self.step = "Distance: the showcase part set in from the front";
        self.mate(
            MateKind::Distance,
            front.clone(),
            straight,
            Some(MateAlign::Aligned),
            Some(SHOWCASE_INSET),
        )
        .await?;

        // the pin in the first hole, standing proud of the plate
        self.step = "Concentric: the pin in its hole";
        let hole = self.face(&base, round(HOLE_R, Some(HOLES[0]))).await?;
        let pin_side = self.face(&pin, round(PIN[0], None)).await?;
        self.mate(MateKind::Concentric, hole, pin_side, None, None)
            .await?;
        self.step = "Distance: the pin proud of the plate";
        let pin_top = self
            .face(&pin, plane([0.0, 0.0, PIN[1]], [0.0, 0.0, 1.0]))
            .await?;
        self.mate(
            MateKind::Distance,
            top.clone(),
            pin_top,
            Some(MateAlign::Aligned),
            Some(PIN_PROUD),
        )
        .await?;

        // the cap on the pin's top, locked where it sits
        self.step = "Lock: the cap on the pin";
        let tree = self.k.doc_tree(self.doc).await.map_err(text)?;
        let pin_at = tree
            .assembly
            .as_ref()
            .and_then(|a| a.component(&pin))
            .map(|c| c.placement.point(DVec3::new(0.0, 0.0, PIN[1])))
            .ok_or("the pin is gone")?;
        let cap = self.insert(p.cap, pin_at.to_array()).await?;
        self.mate(MateKind::Lock, whole(&pin), whole(&cap), None, None)
            .await?;

        // the roller on the plate, along it
        self.step = "Tangent: the roller on the plate";
        let roll = self.face(&roller, round(ROLLER[0], None)).await?;
        self.mate(MateKind::Tangent, top.clone(), roll, None, None)
            .await?;
        self.step = "Parallel: the roller along the plate";
        let roller_end = self
            .face(&roller, plane([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0]))
            .await?;
        self.mate(MateKind::Parallel, right.clone(), roller_end, None, None)
            .await?;

        // the bracket on the plate, square to its side
        self.step = "Coincident: the bracket on the plate";
        let bracket_under = self
            .face(&bracket, plane([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]))
            .await?;
        self.mate(MateKind::Coincident, top.clone(), bracket_under, None, None)
            .await?;
        self.step = "Perpendicular: the bracket square to the side";
        let bracket_front = self
            .face(&bracket, plane([0.0, 0.0, 0.0], [0.0, -1.0, 0.0]))
            .await?;
        self.mate(MateKind::Perpendicular, right, bracket_front, None, None)
            .await?;

        // the flap hinged on the plate along its front edge, tilted
        self.step = "Coincident: the flap's edge on the plate";
        let hinge = self
            .edge(&flap, |e| {
                matches!(e, Entity::Line { origin, direction }
                    if direction.x.abs() > 1.0 - 1e-6 && origin.y.abs() < 1e-3 && origin.z.abs() < 1e-3)
            })
            .await?;
        self.mate(MateKind::Coincident, top.clone(), hinge, None, None)
            .await?;
        self.step = "Angle: the flap";
        let flap_top = self
            .face(&flap, plane([0.0, 0.0, 4.0], [0.0, 0.0, 1.0]))
            .await?;
        self.mate(MateKind::Angle, top, flap_top, None, Some(FLAP_ANGLE))
            .await?;
        Ok(())
    }
}
