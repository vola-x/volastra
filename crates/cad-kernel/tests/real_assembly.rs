//! Assemblies on the app's engine: the flow
//! of the mock's `insert_mate_move_fix_over_the_wire`, on parts built by
//! extruding sketches. Skipped (passes trivially) when the engine is not
//! built, or when it has no assemblies (`capabilities`).

use cad_core::assembly::{Definition, Entity, MateAlign, MateKind, MateRef, Placement};
use cad_core::ids::{DocId, ObjectName};
use cad_kernel::MateAsk;
use cad_kernel::{EngineLocator, KernelClient, KernelLauncher};
use cad_protocol::assembly::PartSource;
use cad_protocol::methods::{feature, shape, sketch};
use cad_protocol::sketch::{ConstraintKind, GeoRef, Geometry, PointPos, SketchOp, pending_geo};
use glam::DVec3;
use std::path::Path;

fn add(geometry: Geometry) -> SketchOp {
    SketchOp::AddGeometry {
        geometry,
        construction: false,
    }
}

/// A closed rectangle, its corners joined.
fn rectangle(w: f64, h: f64) -> Vec<SketchOp> {
    let c = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
    let mut ops: Vec<SketchOp> = (0..4)
        .map(|i| {
            add(Geometry::Line {
                start: c[i],
                end: c[(i + 1) % 4],
            })
        })
        .collect();
    for i in 0..4 {
        ops.push(SketchOp::AddConstraint {
            kind: ConstraintKind::Coincident,
            first: GeoRef {
                geo: pending_geo(i),
                pos: PointPos::End,
            },
            second: Some(GeoRef {
                geo: pending_geo((i + 1) % 4),
                pos: PointPos::Start,
            }),
            third: None,
            value: None,
            driving: true,
            picked_first: None,
        });
    }
    ops
}

/// A part of one extrude from a sketch on the Top Plane, saved in `dir`.
async fn part(k: &KernelClient, dir: &Path, name: &str, ops: Vec<SketchOp>, length: f64) -> DocId {
    let doc = k.doc_new(name, true).await.unwrap();
    let created = k
        .sketch_create(sketch::CreateParams {
            doc: doc.id,
            support: sketch::SketchSupport::BasePlane {
                plane: sketch::BasePlane::Xy,
            },
            label: None,
        })
        .await
        .unwrap();
    k.sketch_apply(sketch::ApplyParams {
        doc: doc.id,
        sketch: created.sketch.clone(),
        name: cad_words::StepName::plain("Draw"),
        ops,
        scope: Default::default(),
    })
    .await
    .unwrap();
    let made = k
        .feature_create(feature::CreateParams {
            doc: doc.id,
            call: feature::ToolCall::of(&cad_tools::EXTRUDE)
                .with_picks("profile", [feature::PickRef::whole(created.sketch)])
                .with_choice("end", "blind")
                .with_param("distance", length)
                .with_choice("operation", "add"),
            label: None,
            scope: feature::Scope::All,
            expressions: Default::default(),
            progress: None,
        })
        .await
        .unwrap();
    assert!(made.recompute.ok, "{:?}", made.recompute.failures);
    k.doc_save(
        doc.id,
        Some(&dir.join(format!("{name}.{}", cad_brand::PART_EXT))),
    )
    .await
    .unwrap();
    doc.id
}

/// The flat face of a component facing `up` (or down) at height `z` in
/// its part, found through `assembly.entities`.
async fn flat_face(k: &KernelClient, asm: DocId, comp: &ObjectName, z: f64, up: bool) -> String {
    for n in 1..=12 {
        let element = format!("Face{n}");
        let got = k
            .assembly_entities(asm, vec![MateRef::new(comp.as_str(), element.as_str())])
            .await
            .unwrap();
        if let Some(Some(Entity::Plane { origin, normal })) = got.first()
            && (origin.z - z).abs() < 1e-6
            && (normal.z > 0.5) == up
            && normal.z.abs() > 0.5
        {
            return element;
        }
    }
    panic!("{comp} has no flat face at {z}");
}

fn at(tree: &cad_core::document::DocumentState, comp: &ObjectName) -> DVec3 {
    tree.assembly
        .as_ref()
        .unwrap()
        .component(comp)
        .unwrap()
        .placement
        .translation()
}

#[test]
fn real_assembly_insert_mate_move_fix() {
    if EngineLocator::find().is_none() {
        eprintln!("skipping real_assembly: the engine is not built (cargo build -p cad-engine)");
        return;
    }
    let launcher = KernelLauncher::discover().expect("discover the engine");
    let mut spawned = launcher.spawn().expect("spawn kernel");
    if !spawned
        .hello
        .capabilities
        .iter()
        .any(|c| c == cad_protocol::assembly::CAPABILITY)
    {
        eprintln!("skipping real_assembly: this engine has no assemblies");
        return;
    }
    let k = spawned.client.clone();
    let dir = std::env::temp_dir().join(format!("cad-real-assembly-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    futures::executor::block_on(async {
        let plate = part(&k, &dir, "Plate", rectangle(100.0, 60.0), 10.0).await;
        let pin = part(
            &k,
            &dir,
            "Pin",
            vec![add(Geometry::Circle {
                center: [0.0, 0.0],
                radius: 5.0,
            })],
            40.0,
        )
        .await;
        let asm = k.doc_new_assembly("Hinge").await.unwrap();
        assert!(asm.path.is_none(), "an assembly has no file until Save As");

        let r = k
            .assembly_insert(asm.id, PartSource::Open { part: plate }, None)
            .await
            .unwrap();
        let plate_c = r.made.unwrap();
        let start = Placement::translated(DVec3::new(70.0, 10.0, 30.0));
        let r = k
            .assembly_insert(asm.id, PartSource::Open { part: pin }, Some(start))
            .await
            .unwrap();
        let pin_c = r.made.unwrap();
        let a = r.tree.assembly.clone().unwrap();
        assert!(a.components[0].fixed && !a.components[1].fixed);
        assert_eq!(a.components[1].dof, 6);
        assert_eq!(a.definition, Definition::Under { dof: 6 });
        assert_eq!(r.tree.undo[0], "Insert Pin");

        // instances share their part's mesh, in the part's own frame
        let mesh = k
            .shape_tessellate(shape::TessellateParams {
                fineness: None,
                fast: None,
                doc: asm.id,
                object: pin_c.clone(),
                linear_deflection: 0.1,
                angular_deflection: 15.0,
                part: Default::default(),
                have: None,
            })
            .await
            .unwrap();
        assert_eq!(mesh.result.faces.len(), 3);
        assert!((mesh.result.bbox[1][2] - 40.0).abs() < 1e-3);

        // the pin's bottom on the plate's top
        let top = flat_face(&k, asm.id, &plate_c, 10.0, true).await;
        let bottom = flat_face(&k, asm.id, &pin_c, 0.0, false).await;
        let spec = |kind, value| MateAsk {
            kind,
            first: MateRef::new(plate_c.as_str(), top.as_str()),
            second: MateRef::new(pin_c.as_str(), bottom.as_str()),
            align: None,
            value,
            flip: false,
            limits: None,
            align_axes: false,
            expression: None,
        };
        let r = k
            .mate_create(asm.id, &spec(MateKind::Coincident, None))
            .await
            .unwrap();
        let a = r.tree.assembly.clone().unwrap();
        assert_eq!(a.mates[0].label, "Coincident1");
        assert_eq!(a.mates[0].align, MateAlign::AntiAligned);
        assert!((at(&r.tree, &pin_c).z - 10.0).abs() < 1e-5);
        assert_eq!(a.components[1].dof, 3);

        // dragging slides it in the plane, never off it
        let to = Placement::translated(DVec3::new(20.0, 20.0, 50.0));
        let r = k
            .assembly_move(asm.id, &pin_c, to, None, None, false, vec![])
            .await
            .unwrap();
        let p = at(&r.tree, &pin_c);
        assert!((p - DVec3::new(20.0, 20.0, 10.0)).length() < 1e-3, "{p}");

        // a second, contradicting mate over-defines
        let r = k
            .mate_create(asm.id, &spec(MateKind::Distance, Some(3.0)))
            .await
            .unwrap();
        let a = r.tree.assembly.clone().unwrap();
        assert!(
            matches!(a.definition, Definition::Over { .. }),
            "{:?}",
            a.definition
        );
        assert!(a.components[1].over);
        let distance = r.made.unwrap();
        let tree = k.object_delete(asm.id, &distance).await.unwrap();
        assert_eq!(
            tree.assembly.unwrap().definition,
            Definition::Under { dof: 3 }
        );

        // fixing the pin fully defines it
        let r = k
            .assembly_fix(asm.id, vec![pin_c.clone()], true)
            .await
            .unwrap();
        assert_eq!(r.tree.assembly.unwrap().definition, Definition::Fully);

        // the assembly saves and opens as it was
        let file = dir.join(format!("Hinge.{}", cad_brand::ASSEMBLY_EXT));
        k.doc_save(asm.id, Some(&file)).await.unwrap();
        k.doc_close(asm.id).await.unwrap();
        let info = k.doc_open(&file).await.unwrap();
        let tree = k.doc_tree(info.id).await.unwrap();
        let a = tree.assembly.unwrap();
        assert_eq!(a.components.len(), 2);
        assert_eq!(a.components[1].display_name(), "Pin<1>");
        assert!(!a.components[1].part.missing);
        assert_eq!(a.definition, Definition::Fully);

        k.shutdown().await.unwrap();
    });
    let status = spawned.child.wait().expect("wait for kernel");
    assert!(status.success(), "kernel exit status {status:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
