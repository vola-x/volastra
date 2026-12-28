//! Builds the showcase part on the app's engine and checks it came out whole:
//! every sketch fully defined, every feature built, and the solid where the
//! recipe puts it. Skipped (passes trivially) when the engine is not built.

use cad_core::document::{FeatureKind, ObjectStatus};
use cad_kernel::{EngineLocator, KernelLauncher, showcase};
use cad_protocol::methods::shape;
use cad_protocol::sketch::Geometry;
use cad_protocol::sketch::SolveStatus;

#[test]
fn the_showcase_builds() {
    if EngineLocator::find().is_none() {
        eprintln!(
            "skipping the_showcase_builds: the engine is not built (cargo build -p cad-engine)"
        );
        return;
    }
    let spawned = KernelLauncher::discover()
        .expect("discover the engine")
        .spawn()
        .expect("spawn kernel");
    let k = spawned.client.clone();
    futures::executor::block_on(async {
        let tree = showcase::build(&k).await.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(tree.label, showcase::LABEL);
        let body = tree.part.as_ref().expect("the showcase has its part");
        let kinds: Vec<String> = body
            .features
            .iter()
            .map(|f| format!("{:?}", f.kind))
            .collect();
        eprintln!("{kinds:?}");
        let solids = body.features.iter().filter(|f| !f.kind.is_sketch()).count();
        // 25 to the recesses and three more moves, then the
        // groove (its plane, Cut-Sweep), the dimple (plane, Cut-Loft), the ring
        // groove, the sleeve and the ramp (its plane); the
        // sleeve's Cut by a sketch, which absorbs it; the
        // ramp's path, a Projected Curve; the dome's
        // band and its Velar; the post
        // and the knob's thin collar; the Bridge Curve across
        // the 3D sketch, where the engine has them
        let space = spawned
            .hello
            .capabilities
            .iter()
            .any(|c| c == cad_protocol::methods::sketch::SPACE_CAPABILITY);
        // and the sheet metal enclosure, where the engine has that: a
        // Base Flange, two Edge Flanges, a Hem, five Normal Cuts, a Break Corner, a
        // Corner Relief and a Bend Notch
        let sheet = spawned
            .hello
            .capabilities
            .iter()
            .any(|c| c == cad_protocol::methods::part::SHEET_METAL_CAPABILITY);
        // and the ramp's lanes, a Split Surface, where the engine has it
        let split = spawned
            .hello
            .capabilities
            .iter()
            .any(|c| c == cad_protocol::methods::feature::SPLIT_SURFACE_CAPABILITY);
        // and the block scaled twice, where the engine builds Scale: its Boss-Extrude and two Scales; with it the bar
        // whose Cut and Combine are copied: two
        // Boss-Extrudes, the Cut, its pattern and that's Mirror, the Combine
        // and its pattern
        let scale = spawned
            .hello
            .tools
            .iter()
            .any(|t| t.id == cad_tools::SCALE.id);
        let wanted = 42
            + usize::from(space)
            + if sheet { 12 } else { 0 }
            + usize::from(split)
            + if scale { 10 } else { 0 };
        assert_eq!(solids, wanted, "{kinds:?}");
        // the lane line under it, the ramp one surface of two faces
        let lanes: Vec<(&str, usize)> = body
            .features
            .iter()
            .filter(|f| f.kind == FeatureKind::SplitSurface)
            .map(|f| (f.label.as_str(), f.children.len()))
            .collect();
        assert_eq!(
            lanes,
            if split {
                vec![("Split Surface1", 1)]
            } else {
                vec![]
            },
            "{kinds:?}"
        );
        // a 3D sketch of its own, and a Bridge Curve from it: no body
        assert_eq!(
            body.features.iter().any(|f| f.label == "3D Sketch1"),
            space,
            "{kinds:?}"
        );
        assert_eq!(
            body.features
                .iter()
                .any(|f| f.kind == FeatureKind::BridgeCurve),
            space,
            "{kinds:?}"
        );
        // the ramp's path: a Projected Curve of its two sketches, hidden,
        // no body
        let curve = body
            .features
            .iter()
            .find(|f| f.kind == FeatureKind::ProjectedCurve)
            .expect("a Projected Curve");
        assert_eq!(curve.label, "Projected Curve1");
        assert_eq!(curve.children.len(), 2, "its two sketches under it");
        // the ramp's path hidden; the Bridge Curve shown
        let mut curves = vec![(curve.name.clone(), false)];
        if space {
            curves.push(("BridgeCurve".into(), true));
        }
        assert_eq!(
            body.curves
                .iter()
                .map(|c| (c.name.clone(), c.visible))
                .collect::<Vec<_>>(),
            curves
        );
        // Cuts by a surface (the recesses') and by a sketch (the sleeve's, the
        // bar's hole)
        let cuts: Vec<(&str, usize)> = body
            .features
            .iter()
            .filter(|f| f.kind == FeatureKind::Cut)
            .map(|f| (f.label.as_str(), f.children.len()))
            .collect();
        assert_eq!(
            cuts,
            if scale {
                vec![("Cut1", 0), ("Cut2", 1), ("Cut3", 1)]
            } else {
                vec![("Cut1", 0), ("Cut2", 1)]
            }
        );
        // the recesses' right half moved each way Move/Copy Bodies moves
        let moves: Vec<&str> = body
            .features
            .iter()
            .filter(|f| f.kind == FeatureKind::MoveBodies)
            .map(|f| f.label.as_str())
            .collect();
        assert_eq!(
            moves,
            [
                "Body-Move/Copy1",
                "Body-Move/Copy2",
                "Body-Move/Copy3",
                "Body-Move/Copy4"
            ]
        );
        // the recesses' cutting surface, taken out by a Delete Body
        let delete = body
            .features
            .iter()
            .find(|f| f.kind == FeatureKind::DeleteBody)
            .expect("a Delete Body");
        assert_eq!(delete.label, "Delete Body1");
        assert_eq!(
            body.removed
                .iter()
                .map(|r| (r.label.as_str(), r.kind, &r.by))
                .collect::<Vec<_>>(),
            [(
                "Surface-Extrude1",
                cad_core::document::BodyKind::Surface,
                &delete.name
            )]
        );
        // the hole's axis and the knob's point
        let axis = body
            .axes
            .iter()
            .find(|a| !a.standard)
            .expect("the hole's axis");
        assert!(
            (axis.origin[0] + 30.0).abs() < 1e-6 && axis.origin[1].abs() < 1e-6,
            "{axis:?}"
        );
        assert!((axis.direction[2].abs() - 1.0).abs() < 1e-9, "{axis:?}");
        let point = body
            .points
            .iter()
            .find(|p| !p.standard)
            .expect("the knob's point");
        assert_eq!(point.at.map(|c| (c * 1e6).round() / 1e6), [-8.0, 0.0, 22.0]);
        // the cover, and the sleeve and the ramp in it:
        // the recesses' bar is gone into the cover; the dome's band and
        // cap under it
        // and the enclosure behind it, a solid that is also a sheet
        let mut kinds_wanted = vec![
            cad_core::document::BodyKind::Solid,
            cad_core::document::BodyKind::Surface,
            cad_core::document::BodyKind::Surface,
            cad_core::document::BodyKind::Surface,
            cad_core::document::BodyKind::Surface,
        ];
        if sheet {
            kinds_wanted.push(cad_core::document::BodyKind::Solid);
        }
        // the scaled block, a solid of its own, and the bar
        if scale {
            kinds_wanted.push(cad_core::document::BodyKind::Solid);
            kinds_wanted.push(cad_core::document::BodyKind::Solid);
        }
        assert_eq!(
            body.bodies.iter().map(|b| b.kind).collect::<Vec<_>>(),
            kinds_wanted,
            "{:?}",
            body.bodies
        );
        assert_eq!(
            body.bodies.iter().filter(|b| b.sheet.is_some()).count(),
            usize::from(sheet),
            "{:?}",
            body.bodies
        );
        for label in [
            "Cut-Sweep1",
            "Cut-Loft1",
            "Cut-Revolve1",
            "Surface-Revolve1",
            "Surface-Sweep1",
            "Surface-Revolve2",
            "Velar1",
            // the knob's collar, a thin Revolve
            "Revolve2",
        ] {
            assert!(
                body.features.iter().any(|f| f.label == label),
                "no {label} in {kinds:?}"
            );
        }
        assert!(
            body.features
                .iter()
                .all(|f| !matches!(f.kind, FeatureKind::Other(_))),
            "{kinds:?}"
        );
        for (name, object) in &tree.objects {
            assert_eq!(object.status, ObjectStatus::Ok, "{name}");
            if object.kind.is_sketch() {
                let got = k.sketch_get(tree.id, name).await.unwrap();
                // a guide in space is left free where it need not be held
                if got.state.space.is_some() {
                    assert_eq!(got.state.solve.status, SolveStatus::Ok, "{name}");
                    continue;
                }
                assert_eq!(got.state.solve.dof, 0, "{name} is not fully defined");
            }
        }
        let shape = k
            .shape_tessellate(shape::TessellateParams {
                fineness: None,
                fast: None,
                doc: tree.id,
                object: body.name.clone(),
                linear_deflection: 0.05,
                angular_deflection: 5.0,
                part: Default::default(),
                have: None,
            })
            .await
            .unwrap();
        // from the mesh, so a curve can fall short by its deflection
        let [min, max] = shape.result.bbox;
        let rib = 12.0 + 6.0 * 70f64.to_radians().tan();
        // the scaled block (28) stands in front of the plate and below it (the
        // bar, 29, beside it, within these)
        let nearest = if scale {
            [-55.0, -41.5, -1.5]
        } else {
            [-55.0, -25.0, 0.0]
        };
        for (got, want) in min.iter().zip(nearest) {
            assert!((got - want).abs() < 0.05, "min {min:?}");
        }
        // the enclosure stands behind the cover: past it in x and y, lower than its rib
        let farthest = if sheet {
            [50.0, 115.0, rib]
        } else {
            [40.0, 25.0, rib]
        };
        for (got, want) in max.iter().zip(farthest) {
            assert!((got - want).abs() < 0.05, "max {max:?}");
        }

        // Which feature made each face, by where the face is.
        let by_label = |label: &str| {
            body.features
                .iter()
                .find(|f| f.label == label)
                .map(|f| f.name.clone())
                .unwrap_or_else(|| panic!("no {label}"))
        };
        let made_by = |what: &str, matches: &dyn Fn(&[[f64; 3]]) -> bool| {
            let found: Vec<_> = shape
                .result
                .faces
                .iter()
                .filter(|f| {
                    let points: Vec<[f64; 3]> = shape.indices
                        [f.start as usize..(f.start + f.count) as usize]
                        .iter()
                        .map(|&i| shape.positions[i as usize].map(f64::from))
                        .collect();
                    // what is asked here is of the cover, not the enclosure behind it
                    // or the block and the bar in front
                    let apart = points.iter().all(|q| q[1] > 54.0 || q[1] < -31.0);
                    !apart && matches(&points)
                })
                .collect();
            assert!(!found.is_empty(), "no {what} face");
            let makers: Vec<_> = found.iter().map(|f| f.made_by.clone()).collect();
            assert!(makers.iter().all(|m| m == &makers[0]), "{what}: {makers:?}");
            makers[0]
                .clone()
                .unwrap_or_else(|| panic!("{what}: made by nothing"))
        };
        let near = |a: f64, b: f64| (a - b).abs() < 0.05;
        let all = |p: &[[f64; 3]], f: &dyn Fn([f64; 3]) -> bool| p.iter().all(|q| f(*q));
        let radius =
            |q: [f64; 3], c: [f64; 2]| ((q[0] - c[0]).powi(2) + (q[1] - c[1]).powi(2)).sqrt();
        // opened from below (the shell): the walls' feet, and the inside
        // of the cover 2 mm under its top
        assert_eq!(
            made_by("feet", &|p| all(p, &|q| near(q[2], 0.0))),
            by_label("Boss-Extrude1")
        );
        assert_eq!(
            made_by("inside of the top", &|p| all(p, &|q| near(q[2], 10.0))
                && p.iter().any(|q| q[0] < -40.0)),
            by_label("Shell1")
        );
        assert_eq!(
            made_by("pocket floor", &|p| all(p, &|q| near(q[2], 7.0))),
            by_label("Cut-Extrude1")
        );
        assert_eq!(
            made_by("hole wall", &|p| all(p, &|q| near(
                radius(q, [-30.0, 0.0]),
                10.0
            )) && p.iter().any(|q| q[2] < 6.0)),
            by_label("Cut-Extrude2")
        );
        assert_eq!(
            made_by("rib slope", &|p| all(p, &|q| {
                near(q[2] - 12.0, (q[0] - 32.0) * 70f64.to_radians().tan()) && q[1].abs() < 3.05
            }) && p.iter().any(|q| q[2] > 20.0)),
            by_label("Boss-Extrude2")
        );
        for y in [-19.0, 19.0] {
            assert_eq!(
                made_by("round", &|p| all(p, &|q| near(radius(q, [34.0, y]), 6.0))
                    && p.iter().any(|q| q[0] > 39.0)),
                by_label("Fillet1")
            );
        }
        assert_eq!(
            made_by("chamfer", &|p| all(p, &|q| {
                let r = radius(q, [-30.0, 0.0]);
                r > 10.0 - 0.05 && r < 11.5 + 0.05 && q[2] > 10.5 - 0.05
            }) && p
                .iter()
                .any(|q| radius(*q, [-30.0, 0.0]) > 11.0)),
            by_label("Chamfer1")
        );
        // the dome in the hollow: its cap, Velar's
        // fill of the band's top, tangent to it, is the ball of radius 4
        // about (0, -14, 1) again, to a micrometre, wherever the mesh puts
        // a node on the surface; at the rim (z = 1 + 2√2) the mesh's nodes
        // lie on the chords between its points on the circle, its sag
        // (0.05 mm on the engine), not the surface's
        let ball =
            |q: [f64; 3]| (q[0].powi(2) + (q[1] + 14.0).powi(2) + (q[2] - 1.0).powi(2)).sqrt();
        let rim = 1.0 + 8f64.sqrt();
        assert_eq!(
            made_by("dome's cap", &|p| all(p, &|q| q[2] > rim - 1e-3
                && (q[2] < rim + 1e-3 || (ball(q) - 4.0).abs() < 1e-3))
                && p.iter().any(|q| q[2] > rim + 1.0)),
            by_label("Velar1")
        );
        // the screw holes: M3, ISO 273's 3.4 mm through
        // the cover's top, the first by the Hole Wizard, three more 60°
        // apart round the round end by the circular pattern,
        // and none at its fifth, skipped
        let hole_at = |k: usize| {
            let a = (90.0 + 60.0 * k as f64).to_radians();
            [-30.0 + 18.0 * a.cos(), 18.0 * a.sin()]
        };
        for (k, maker) in [
            "M3 Countersink1",
            "CirPattern1",
            "CirPattern1",
            "CirPattern1",
        ]
        .into_iter()
        .enumerate()
        {
            let at = hole_at(k);
            assert_eq!(
                made_by("screw hole", &|p| all(p, &|q| near(radius(q, at), 1.7))),
                by_label(maker),
                "the screw hole at {at:?}"
            );
        }
        let skipped = hole_at(4);
        assert!(
            !shape.result.faces.iter().any(|f| {
                shape.indices[f.start as usize..(f.start + f.count) as usize]
                    .iter()
                    .all(|&i| {
                        near(
                            radius(shape.positions[i as usize].map(f64::from), skipped),
                            1.7,
                        )
                    })
            }),
            "no screw hole at the skipped {skipped:?}"
        );
        // the ribs: the rib, the pattern's two along
        // the edge one way, the mirror's two the other
        let rib_at = |y: f64| {
            made_by("rib slope", &|p| {
                all(p, &|q| {
                    near(q[2] - 12.0, (q[0] - 32.0) * 70f64.to_radians().tan())
                        && (q[1] - y).abs() < 3.05
                }) && p.iter().any(|q| q[2] > 20.0)
            })
        };
        let (pattern, mirror) = (by_label("LPattern1"), by_label("Mirror1"));
        let side = |y: f64| [rib_at(y), rib_at(2.0 * y)];
        let (plus, minus) = (side(9.0), side(-9.0));
        assert!(
            (plus == [pattern.clone(), pattern.clone()]
                && minus == [mirror.clone(), mirror.clone()])
                || (plus == [mirror.clone(), mirror.clone()]
                    && minus == [pattern.clone(), pattern]),
            "ribs at +9, +18: {plus:?}; at -9, -18: {minus:?}"
        );
        // the handle's bar: swept round y = 19, z = 22
        assert_eq!(
            made_by("handle", &|p| all(p, &|q| near(
                ((q[1] - 19.0).powi(2) + (q[2] - 22.0).powi(2)).sqrt(),
                2.0
            )) && p.iter().any(|q| q[0] > 0.0)),
            by_label("Sweep1")
        );
        // the groove along the front, a Cut-Sweep: half a 1.2 mm
        // circle round y = -20, z = 12, from x = 8 to 32
        assert_eq!(
            made_by("groove", &|p| all(p, &|q| near(
                ((q[1] + 20.0).powi(2) + (q[2] - 12.0).powi(2)).sqrt(),
                1.2
            ) && q[0] > 7.95
                && q[0] < 32.05)),
            by_label("Cut-Sweep1")
        );
        // the dimple's floor, the circle 1.5 mm under the top: a Cut-Loft
        assert_eq!(
            made_by("dimple floor", &|p| all(p, &|q| near(q[2], 10.5)
                && near(radius(q, [20.0, -15.5]), 1.0))),
            by_label("Cut-Loft1")
        );
        // the ring groove's floor round the knob's stem: a Cut-Revolve
        assert_eq!(
            made_by("ring groove", &|p| all(p, &|q| near(
                radius(q, [-8.0, 0.0]),
                3.8
            ) && q[2] > 13.45
                && q[2] < 14.55)),
            by_label("Cut-Revolve1")
        );
        // the step's long side, drafted 5° in from the top:
        // at its foot y = -20, at its top 4 tan 5° further in
        let lean = 4.0 * 5f64.to_radians().tan();
        assert_eq!(
            made_by("drafted side", &|p| all(p, &|q| near(
                q[1],
                -20.0 + (q[2] - 12.0) / 4.0 * lean
            ) && q[2] > 11.95)
                && p.iter().any(|q| q[2] > 15.9)),
            by_label("Draft1")
        );
        // the recesses' floors, 1 mm into the top: left of the web, and
        // right of it (moved 4 mm, four ways)
        for (x0, x1) in [(-12.0, 0.0), (4.0, 20.0)] {
            let floor = made_by("recess floor", &|p| {
                all(p, &|q| {
                    near(q[2], 11.0)
                        && q[0] > x0 - 0.05
                        && q[0] < x1 + 0.05
                        && q[1] > 15.95
                        && q[1] < 22.05
                })
            });
            // the bar's face, through the cut, the moves and the combine
            let maker = body
                .features
                .iter()
                .find(|f| f.name == floor)
                .map(|f| f.label.clone());
            assert_eq!(maker.as_deref(), Some("Boss-Extrude4"), "recess {x0}..{x1}");
        }
        // the knob: its stem and its neck, turned
        for (r, z0, z1) in [(5.0, 12.0, 17.0), (3.0, 17.0, 22.0)] {
            assert_eq!(
                made_by("knob side", &|p| all(p, &|q| near(
                    radius(q, [-8.0, 0.0]),
                    r
                ) && q[2] > z0 - 0.05
                    && q[2] < z1 + 0.05)),
                by_label("Revolve1")
            );
        }
    });
    let _ = futures::executor::block_on(k.shutdown());
}

/// What a drag of the showcase's first extrude costs per update: the whole
/// part rebuilt (`all`) against rolled back to it (`feature`). Printed for
/// the record (`--nocapture`); rolled back must be the cheaper.
#[test]
fn editing_rolled_back_is_cheaper_than_the_final_part() {
    use cad_protocol::methods::feature::{GetParams, Scope, UpdateParams};
    use std::time::Instant;

    if EngineLocator::find().is_none() {
        eprintln!("skipping: the engine is not built (cargo build -p cad-engine)");
        return;
    }
    let spawned = KernelLauncher::discover().unwrap().spawn().unwrap();
    let k = spawned.client.clone();
    futures::executor::block_on(async {
        let tree = showcase::build(&k).await.unwrap_or_else(|e| panic!("{e}"));
        let first = tree
            .part
            .as_ref()
            .unwrap()
            .features
            .iter()
            .find(|f| !f.kind.is_sketch())
            .unwrap()
            .name
            .clone();
        let got = k
            .feature_get(GetParams {
                doc: tree.id,
                feature: first.clone(),
            })
            .await
            .unwrap();
        k.transaction_begin(tree.id, cad_words::StepName::plain("Edit Boss-Extrude1"))
            .await
            .unwrap();
        let time = |scope: Scope, length: f64| {
            let mut call = got.call.clone().expect("an extrude's call");
            call.params.insert("distance".into(), length);
            let (k, doc, feature) = (k.clone(), tree.id, first.clone());
            async move {
                let started = Instant::now();
                k.feature_update(UpdateParams {
                    doc,
                    feature,
                    call,
                    scope,
                    expressions: Default::default(),
                    progress: None,
                })
                .await
                .unwrap();
                started.elapsed().as_secs_f64() * 1000.0
            }
        };
        let mut all = vec![];
        let mut rolled = vec![];
        for i in 0..5 {
            all.push(time(Scope::All, 12.0 + 0.1 * i as f64).await);
            rolled.push(time(Scope::Feature, 12.5 + 0.1 * i as f64).await);
        }
        let median = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        let (all, rolled) = (median(&mut all), median(&mut rolled));
        eprintln!(
            "showcase, first extrude: final part {all:.1} ms, rolled back {rolled:.1} ms per update"
        );
        assert!(rolled < all, "rolled back {rolled} ms, final {all} ms");
        k.transaction_abort(tree.id).await.unwrap();
    });
    let _ = futures::executor::block_on(k.shutdown());
}

#[test]
fn the_surface_showcase_builds() {
    if EngineLocator::find().is_none() {
        eprintln!(
            "skipping the_surface_showcase_builds: the engine is not built (cargo build -p cad-engine)"
        );
        return;
    }
    let spawned = KernelLauncher::discover()
        .expect("discover the engine")
        .spawn()
        .expect("spawn kernel");
    let k = spawned.client.clone();
    futures::executor::block_on(async {
        let tree = showcase::build_surfaces(&k)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(tree.label, showcase::SURFACES_LABEL);
        let part = tree.part.as_ref().expect("its part");
        let kinds: Vec<FeatureKind> = part
            .features
            .iter()
            .filter(|f| !f.kind.is_sketch())
            .map(|f| f.kind.clone())
            .collect();
        use FeatureKind::*;
        let wing = [Plane, Plane, Loft, CutExtrude];
        let elevons = [Plane, Plane, Loft, Plane, Plane, Loft];
        let winglets = [Plane, Plane, Plane, Loft, Plane, Loft];
        let held = [
            // pitot, camera and lens, the lens's glass (offset, extended,
            // thickened), GPS, battery, motor, spinner (on
            // the motor's face), two blades
            Plane,
            Extrude,
            Plane,
            Extrude,
            Extrude,
            OffsetSurface,
            ExtendSurface,
            Thicken,
            Plane,
            Extrude,
            Fillet,
            Plane,
            Extrude,
            Plane,
            Extrude,
            Chamfer,
            Extrude,
            Fillet,
            Plane,
            Plane,
            Plane,
            Loft,
            Plane,
            Plane,
            Plane,
            Loft,
        ];
        let pod = [
            Plane,
            Plane,
            Plane,
            SurfaceLoft,
            VelarFill,
            VelarFill,
            Knit,
            // the flat nose filled again round
            DeleteFace,
            Fillet,
        ];
        let canopy = [Plane, Boundary, VelarFill, Knit];
        let expected: Vec<FeatureKind> =
            [&wing[..], &elevons, &winglets, &held, &pod, &canopy].concat();
        assert_eq!(kinds, expected);
        for f in &part.features {
            assert_eq!(f.status, ObjectStatus::Ok, "{}", f.label);
        }
        // a body of its own each, named, in its material and finish
        let bodies: Vec<_> = part
            .bodies
            .iter()
            .map(|b| (b.label.as_str(), b.material.as_deref(), b.finish.as_deref()))
            .collect();
        // a model aircraft's: foam, balsa and Depron
        // under paint
        let elevon = (Some("Balsa"), Some("Gloss Paint"));
        let winglet = (Some("XPS Foam (Depron)"), Some("Gloss Paint"));
        let dressed = |label, (m, f): (Option<&'static str>, Option<&'static str>)| (label, m, f);
        assert_eq!(
            bodies,
            [
                dressed("Wing", (Some("EPP Foam"), Some("White Powder Coat"))),
                // named from the pilot's seat, +X (the pilot's left)
                // built first
                dressed("Elevon L", elevon),
                dressed("Elevon R", elevon),
                dressed("Winglet L", winglet),
                dressed("Winglet R", winglet),
                dressed("Pitot", (Some("Stainless Steel"), None)),
                dressed("Camera", (Some("Aluminium"), Some("Black Anodised"))),
                dressed("Lens Glass", (Some("Acrylic"), None)),
                dressed("GPS", (Some("ABS"), Some("White Powder Coat"))),
                // aluminium-laminate pouches in red shrink-wrap
                dressed("Battery", (Some("Aluminium"), Some("Gloss Paint"))),
                dressed("Motor", (Some("Aluminium"), None)),
                dressed("Propeller", (Some("Nylon"), Some("Black Powder Coat"))),
                dressed("Pod", (Some("EPO Foam"), Some("Matte Paint"))),
                dressed("Canopy", (Some("Acrylic"), None)),
            ]
        );
        assert!(
            part.bodies
                .iter()
                .all(|b| b.kind == cad_core::document::BodyKind::Solid)
        );
        // a bought part's weight and a shell's typed over their materials', the materials kept for their look
        let typed = |label: &str| {
            part.bodies
                .iter()
                .find(|b| b.label == label)
                .and_then(|b| b.mass)
        };
        let grams_typed = |label: &str| typed(label).and_then(|o| o.mass).map(|kg| kg * 1000.0);
        assert_eq!(grams_typed("Battery"), Some(180.0));
        assert_eq!(grams_typed("Canopy"), Some(10.0));
        assert!(
            part.bodies
                .iter()
                .filter(|b| b.mass.is_some())
                .all(|b| ["Battery", "Canopy"].contains(&b.label.as_str())
                    && b.mass.unwrap().centre == [None; 3]),
            "only those two, their centres computed"
        );
        // weighed as Flight weighs it: a foam drone with its battery, not
        // 6.2 kg of ABS; the airframe (wing, elevons, winglets, pod) about
        // 200 g, the whole about half a kilogram
        let weighed = weigh(&k, &tree).await;
        let grams = |labels: &[&str]| -> f64 {
            weighed
                .iter()
                .filter(|(l, _)| labels.is_empty() || labels.contains(&l.as_str()))
                .map(|(_, b)| b.mass * 1000.0)
                .sum()
        };
        let airframe = grams(&[
            "Wing",
            "Elevon L",
            "Elevon R",
            "Winglet L",
            "Winglet R",
            "Pod",
        ]);
        let total = grams(&[]);
        let whole = cad_core::mass::combine(weighed.iter().map(|(_, b)| b)).unwrap();
        eprintln!(
            "airframe {airframe:.0} g, total {total:.0} g, centre {:.1?} mm",
            whole.centre
        );
        assert!(airframe > 150.0 && airframe < 250.0, "{airframe} g");
        assert!(total > 450.0 && total < 600.0, "{total} g");
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(near(grams(&["Battery"]), 180.0) && near(grams(&["Canopy"]), 10.0));
        // balanced for a 10% static margin against the wind tunnel's
        // neutral point, 30.5% of the mean chord (233.6 mm from y = -37.2), and
        // in the green band (5-15%) against the
        // quick engines' 27.5% (the wing alone) to 34.9% (with the winglets)
        let at = (whole.centre[1] + 37.2) / 233.6 * 100.0;
        let margins = [30.5, 27.5, 34.9].map(|np| np - at);
        eprintln!("centre at {at:.1}% of the mean chord, margins {margins:.1?}%");
        assert!((margins[0] - 10.0).abs() < 0.5, "{margins:?}");
        assert!(
            margins.iter().all(|m| (5.0..15.0).contains(m)),
            "{margins:?}"
        );
        // on the middle, within a hundredth of a millimetre: the nose is a
        // plate fill (Delete Face), which is not exactly
        // symmetric (a micron off on 26.3)
        assert!(
            whole.centre[0].abs() < 1e-2,
            "on the middle: {:?}",
            whole.centre
        );
        let spec = |kind: FeatureKind, nth: usize| {
            let f = part
                .features
                .iter()
                .filter(|f| f.kind == kind)
                .nth(nth)
                .unwrap();
            let k = k.clone();
            let (doc, name) = (tree.id, f.name.clone());
            async move {
                k.feature_get(cad_protocol::methods::feature::GetParams { doc, feature: name })
                    .await
                    .unwrap()
                    .call
                    .expect("its call")
            }
        };
        use cad_tools as tools;
        // the wing ruled through its three sections, the winglets smooth
        let wing = spec(Loft, 0).await;
        assert!(
            wing.is_on(&tools::LOFT, "ruled") && wing.input("profiles").len() == 3,
            "{wing:?}"
        );
        // apart where they touch (Merge result off): the
        // elevons, the winglets, the spinner; the lens and the blades
        // merge into what they stand on
        for (kind, nth, merge) in [
            (Loft, 1, false),
            (Loft, 2, false),
            (Loft, 3, false),
            (Loft, 4, false),
            (Extrude, 6, false),
            (Extrude, 2, true),
            (Loft, 5, true),
        ] {
            let what = format!("{kind:?} {nth}");
            let c = spec(kind, nth).await;
            let tool = tools::ALL.iter().find(|t| t.id == c.tool).unwrap();
            assert_eq!(c.is_on(tool, "merge"), merge, "{what}");
        }
        // the pod's nose filled flat, knitted, then taken out and filled
        // again tangent to the skin (Delete Face)
        let nose = spec(VelarFill, 0).await;
        assert_eq!(nose.tool, "feature.velar", "a Velar, the app's one fill");
        // the nose's loop, in as many edges as the skin closes it with (one
        // on Velarium's skin, every surface Loft's since it is a call)
        let edges = nose.input("edges");
        assert!(
            !edges.is_empty() && edges.iter().all(|e| e.choice.is_none()),
            "{edges:?}"
        );
        let refill = spec(DeleteFace, 0).await;
        assert_eq!(
            (
                refill.input("faces").len(),
                refill.chosen(&tools::DELETE_FACE, "delete_option"),
                refill.is_on(&tools::DELETE_FACE, "tangent")
            ),
            (1, Some("fill"), true),
            "the nose's fill is a Delete Face: {refill:?}"
        );
        // the lens's glass offset, widened, thickened
        let glass = spec(Thicken, 0).await;
        assert_eq!(
            (
                glass.param("thickness"),
                glass.chosen(&tools::THICKEN, "thicken_op"),
                glass.is_on(&tools::THICKEN, "thicken_merge")
            ),
            (Some(0.8), Some("add"), false),
            "the lens glass thickened, a new body: {glass:?}"
        );
        let widened = spec(ExtendSurface, 0).await;
        assert_eq!(
            widened.chosen(&tools::EXTEND_SURFACE, "extension"),
            Some("linear"),
            "the lens glass extended: {widened:?}"
        );
        // the canopy: a network of 3 by 2 over its rim; its spine a Bezier
        // whose ends are pierced to the rim
        let canopy = spec(Boundary, 0).await;
        let first = canopy.input("first");
        assert_eq!(
            (first.len(), canopy.input("second").len()),
            (3, 2),
            "a network of 3 by 2"
        );
        let spine = k.sketch_get(tree.id, &first[1].object).await.unwrap().state;
        let Geometry::BSpline { poles, .. } = &spine.geometry[0].geometry else {
            panic!("the spine is a Bezier: {:?}", spine.geometry[0]);
        };
        let at =
            |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6;
        assert!(
            at(poles[0], [-112.0, 24.0]) && at(poles[4], [-268.0, 24.0]),
            "{poles:?}"
        );
        let shape = k
            .shape_tessellate(shape::TessellateParams {
                fineness: None,
                fast: None,
                doc: tree.id,
                object: part.name.clone(),
                linear_deflection: 0.5,
                angular_deflection: 15.0,
                part: Default::default(),
                have: None,
            })
            .await
            .unwrap();
        let [min, max] = shape.result.bbox;
        // symmetric, the winglets curling out past the tips; from the
        // pitot's end to the winglets' tops; their tops 105 above the tips
        let near = |a: f64, b: f64, by: f64| (a - b).abs() < by;
        assert!(
            near(min[0], -max[0], 0.01) && max[0] > 480.0 && max[0] < 510.0,
            "{min:?} {max:?}"
        );
        assert!(
            near(min[1], -345.0, 0.01) && max[1] > 270.0 && max[1] < 300.0,
            "{min:?} {max:?}"
        );
        let tip = 450.0 * 3f64.to_radians().tan();
        assert!(
            near(max[2], tip + 105.0, 0.01) && min[2] < -20.0,
            "{min:?} {max:?}"
        );
        // named from the pilot's seat: the nose
        // at -Y (the pitot's end, above), Z up, so the pilot's right is
        // -X; each sided body wholly on its side (its faces' points in
        // the part's tessellation)
        for (label, side, pilots) in [
            ("Elevon R", -1.0, "right (-X)"),
            ("Elevon L", 1.0, "left (+X)"),
            ("Winglet R", -1.0, "right (-X)"),
            ("Winglet L", 1.0, "left (+X)"),
        ] {
            let body = &part.bodies.iter().find(|b| b.label == label).unwrap().name;
            let xs: Vec<f64> = shape
                .result
                .faces
                .iter()
                .filter(|f| f.body.as_ref() == Some(body))
                .flat_map(|f| &shape.indices[f.start as usize..(f.start + f.count) as usize])
                .map(|&i| side * f64::from(shape.positions[i as usize][0]))
                .collect();
            let nearest = xs.iter().copied().fold(f64::INFINITY, f64::min);
            assert!(
                !xs.is_empty() && nearest > 100.0,
                "{label} on the pilot's {pilots}: {} points, the nearest {nearest} mm from the middle",
                xs.len()
            );
        }
        wing_sections(&k, &tree).await;
    });
}

/// The surface showcase's wing cut into sections (`part.sections`), against the planform it is built on
/// (showcase.rs): root chord 320 with its leading edge at y = -170, tip
/// chord 115, the leading edge swept 35°, 3° of dihedral, no twist, and
/// the elevons apart from the wing between 110 and 410 behind its hinge
/// at 72% of the chord. The winglets are left out (a span that bends up). With `CAD_RECORD_SECTIONS=<file>` the answer
/// is written there: Flow's test of the planform it makes
/// (`extensions/flow/tests/fixtures/showcase-sections.json`).
async fn wing_sections(
    k: &cad_kernel::client::KernelClient,
    tree: &cad_core::document::DocumentState,
) {
    use cad_protocol::evaluate::SectionsParams;
    let part = tree.part.as_ref().unwrap();
    let named = |label: &str| {
        part.bodies
            .iter()
            .find(|b| b.label == label)
            .unwrap_or_else(|| panic!("no {label}"))
            .name
            .clone()
    };
    let (wing, right, left) = (named("Wing"), named("Elevon R"), named("Elevon L"));
    let r = k
        .part_sections(SectionsParams {
            doc: tree.id,
            bodies: Some(vec![wing.clone(), right.clone(), left.clone()]),
            span: None,
            stations: None,
        })
        .await
        .unwrap();
    if let Ok(path) = std::env::var("CAD_RECORD_SECTIONS") {
        std::fs::write(&path, serde_json::to_string(&r).unwrap()).unwrap();
    }
    assert_eq!(
        r.span,
        [1.0, 0.0, 0.0],
        "the span along X, the longest side"
    );
    let near = |a: f64, b: f64, by: f64| (a - b).abs() < by;
    assert!(
        near(r.extent[0], -450.0, 0.01) && near(r.extent[1], 450.0, 0.01),
        "{:?}",
        r.extent
    );
    for k in [-410.0, -110.0, 110.0, 410.0] {
        assert!(
            r.kinks.iter().any(|x| near(*x, k, 1e-6)),
            "a kink at {k}: {:?}",
            r.kinks
        );
    }
    // a station's outlines of one body: (leading edge, trailing edge) as
    // the extreme points along Y, each (y, z)
    let ends = |at: f64, body: &cad_core::ids::ObjectName| {
        let s = r
            .stations
            .iter()
            .find(|s| near(s.at, at, 1e-6))
            .unwrap_or_else(|| panic!("no station at {at}"));
        let o: Vec<_> = s.outlines.iter().filter(|o| &o.body == body).collect();
        assert_eq!(o.len(), 1, "one outline of {body} at {at}");
        assert!(o[0].closed && o[0].points.iter().all(|p| near(p[0], at, 1e-6)));
        let pts = &o[0].points;
        let le = pts.iter().min_by(|a, b| a[1].total_cmp(&b[1])).unwrap();
        // the blunt trailing edge: the middle of its two corners
        let y1 = pts.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
        let te: Vec<_> = pts.iter().filter(|p| p[1] > y1 - 1e-3).collect();
        let z_te = te.iter().map(|p| p[2]).sum::<f64>() / te.len() as f64;
        ((le[1], le[2]), (y1, z_te))
    };
    let gap = 900.0 * 0.0005;
    let tip = 450.0 - gap;
    let ((root_le, root_z), (root_te, root_te_z)) = ends(0.0, &wing);
    let ((tip_le, tip_z), (tip_te, tip_te_z)) = ends(tip, &wing);
    let chord = |s: f64| 320.0 + (115.0 - 320.0) * s / 450.0;
    assert!(
        near(root_le, -170.0, 0.01) && near(root_z, 0.0, 0.01),
        "{root_le} {root_z}"
    );
    assert!(
        near(root_te - root_le, 320.0, 0.01),
        "root chord {}",
        root_te - root_le
    );
    assert!(
        near(tip_te - tip_le, chord(tip), 0.01),
        "tip chord {}",
        tip_te - tip_le
    );
    let sweep = ((tip_le - root_le) / tip).atan().to_degrees();
    let dihedral = ((tip_z - root_z) / tip).atan().to_degrees();
    assert!(near(sweep, 35.0, 0.01), "leading edge swept {sweep}°");
    assert!(near(dihedral, 3.0, 0.01), "dihedral {dihedral}°");
    for ((le_y, le_z), (te_y, te_z)) in [
        ((root_le, root_z), (root_te, root_te_z)),
        ((tip_le, tip_z), (tip_te, tip_te_z)),
    ] {
        let twist = ((le_z - te_z) / (te_y - le_y)).atan().to_degrees();
        assert!(near(twist, 0.0, 0.01), "twist {twist}°");
    }
    // in the elevons' span the wing stops at the hinge and the elevon
    // goes on from just behind it to the trailing edge; each elevon on
    // its side from the pilot's seat (the nose at -Y): Elevon L on +X,
    // Elevon R on -X
    for (at, elevon) in [(225.0f64, &left), (-315.0, &right)] {
        let s = at.abs();
        let le = -170.0 + s * 35f64.to_radians().tan();
        let ((w_le, _), (w_te, _)) = ends(at, &wing);
        let ((e_le, _), (e_te, _)) = ends(at, elevon);
        assert!(near(w_le, le, 0.01), "{w_le} {le}");
        assert!(near(w_te, le + 0.72 * chord(s), 0.05), "the hinge: {w_te}");
        assert!(
            near(e_le, le + 0.72 * chord(s) + 1.5, 0.05),
            "behind the gap: {e_le}"
        );
        assert!(near(e_te, le + chord(s), 0.01), "the trailing edge: {e_te}");
    }
}

/// Each body's mass, centre and inertia, as Mass Properties weighs it:
/// the engine's volume and inertia at unit density times the built-in
/// library's density for the body's material, or the mass and centre
/// typed over it (`MassOverride::apply`).
async fn weigh(
    k: &cad_kernel::KernelClient,
    tree: &cad_core::document::DocumentState,
) -> Vec<(String, cad_core::mass::MassBody)> {
    use cad_protocol::evaluate::MassPropertiesParams;
    let lib = cad_core::materials::Library::builtin();
    let measured = k
        .part_mass_properties(MassPropertiesParams::of(tree.id))
        .await
        .unwrap();
    let part = tree.part.as_ref().unwrap();
    part.bodies
        .iter()
        .map(|b| {
            let m = measured
                .bodies
                .iter()
                .find(|m| m.body == b.name)
                .unwrap_or_else(|| panic!("{} is not measured", b.label));
            let volume = m
                .volume
                .unwrap_or_else(|| panic!("{} has no volume", b.label));
            let material = b.material.as_deref().unwrap_or_default();
            let density = lib
                .material(material)
                .unwrap_or_else(|| panic!("{} is in no material of the library", b.label))
                .density;
            let computed = cad_core::mass::MassBody::of(density, volume, m.centre, &m.inertia);
            let weighed = match b.mass {
                Some(o) => o
                    .apply(
                        Some(computed),
                        m.centre,
                        cad_core::mass::per_unit(&m.inertia, volume),
                    )
                    .unwrap(),
                None => computed,
            };
            eprintln!(
                "{:<10} {:<18} {:<18} {:>8.0} mm3 {:>7.1} g{} at {:>6.1?}",
                b.label,
                material,
                b.finish.as_deref().unwrap_or("Raw"),
                volume,
                weighed.mass * 1000.0,
                if b.mass.is_some() {
                    format!(" (typed; {:.1} g)", computed.mass * 1000.0)
                } else {
                    String::new()
                },
                weighed.centre,
            );
            (b.label.clone(), weighed)
        })
        .collect()
}

/// How long the showcase takes to rebuild whole (what decides whether a
/// drag follows the final part, `SLOW_REBUILD_MS`). A measurement.
#[test]
#[ignore = "a measurement; run with --ignored --nocapture"]
fn showcase_rebuild_time() {
    if EngineLocator::find().is_none() {
        return;
    }
    let spawned = KernelLauncher::discover().unwrap().spawn().unwrap();
    let k = spawned.client.clone();
    futures::executor::block_on(async {
        let tree = showcase::build(&k).await.unwrap();
        let first = tree.part.as_ref().unwrap().features[0].name.clone();
        let got = k
            .feature_get(cad_protocol::methods::feature::GetParams {
                doc: tree.id,
                feature: first.clone(),
            })
            .await
            .unwrap();
        let mut times = vec![];
        for _ in 0..5 {
            let t = std::time::Instant::now();
            k.feature_update(cad_protocol::methods::feature::UpdateParams {
                doc: tree.id,
                feature: first.clone(),
                call: got.call.clone().expect("an extrude's call"),
                scope: cad_protocol::methods::feature::Scope::All,
                expressions: Default::default(),
                progress: None,
            })
            .await
            .unwrap();
            times.push(t.elapsed().as_millis());
        }
        eprintln!("full rebuild after an edit of the first feature: {times:?} ms");
    });
}
