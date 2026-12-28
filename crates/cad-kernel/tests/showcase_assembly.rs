//! Builds the assembly showcase on the app's engine and checks it came out
//! whole: every part in, every standard mate made and
//! met, nothing over-defined, and each component where its mates put it.
//! Skipped (passes trivially) when the engine is not built.

use cad_core::assembly::{Definition, MateKind, MateStatus};
use cad_kernel::showcase::assembly::{
    self as showcase, BASE, FLAP_ANGLE, HOLES, PIN, PIN_PROUD, ROLLER, SHOWCASE_INSET,
};
use cad_kernel::{EngineLocator, KernelLauncher};
use glam::DVec3;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn the_assembly_showcase_builds() {
    if EngineLocator::find().is_none() {
        eprintln!(
            "skipping the_assembly_showcase_builds: the engine is not built (cargo build -p cad-engine)"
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
        assert!(tree.part.is_none());
        let a = tree.assembly.as_ref().expect("the showcase is an assembly");

        // every part in, the base fixed and the rest floating
        let names: Vec<String> = a.components.iter().map(|c| c.display_name()).collect();
        assert_eq!(
            names,
            [
                "Base Plate<1>",
                "Showcase<1>",
                "Pin<1>",
                "Roller<1>",
                "Bracket<1>",
                "Flap<1>",
                "Cap<1>"
            ],
            "{names:?}"
        );
        assert!(a.components[0].fixed);
        assert!(
            a.components[1..]
                .iter()
                .all(|c| !c.fixed && !c.part.missing)
        );

        // every standard mate, every one met
        for kind in MateKind::ALL {
            assert!(
                a.mates.iter().any(|m| m.kind == kind),
                "no {kind:?} mate in the showcase"
            );
        }
        for m in &a.mates {
            assert_eq!(m.status, MateStatus::Ok, "{} is {:?}", m.label, m.status);
        }
        assert!(
            matches!(a.definition, Definition::Under { .. } | Definition::Fully),
            "{:?}",
            a.definition
        );

        let at = |label: &str| {
            a.components
                .iter()
                .find(|c| c.label == label)
                .unwrap_or_else(|| panic!("no {label}"))
                .placement
        };
        // the pin in its hole, standing proud of the plate; the cap on it
        let pin = at("Pin");
        let axis = pin.vector(DVec3::Z);
        let base_top = BASE[2];
        assert!(near(axis.z.abs(), 1.0), "{axis}");
        let foot = pin.point(DVec3::ZERO);
        assert!(
            near(foot.x, HOLES[0][0]) && near(foot.y, HOLES[0][1]),
            "{foot}"
        );
        let pin_top = pin.point(DVec3::new(0.0, 0.0, PIN[1])).z;
        assert!(near(pin_top, base_top + PIN_PROUD), "{pin_top}");
        let cap = at("Cap");
        assert!(near(cap.point(DVec3::ZERO).z, pin_top), "{:?}", cap);
        // the roller on the plate, along x
        let roller = at("Roller");
        assert!(near(roller.point(DVec3::ZERO).z, base_top + ROLLER[0]));
        assert!(near(roller.vector(DVec3::X).x.abs(), 1.0));
        // the bracket and the showcase part standing on the plate
        assert!(near(at("Bracket").point(DVec3::ZERO).z, base_top));
        let part = at("Showcase");
        assert!(near(part.point(DVec3::ZERO).z, base_top));
        assert!(near(
            part.point(DVec3::new(0.0, -25.0, 0.0)).y,
            SHOWCASE_INSET
        ));
        // the flap hinged on the plate's top, at its angle
        let flap = at("Flap");
        assert!(near(flap.point(DVec3::ZERO).z, base_top), "{flap:?}");
        assert!(near(flap.point(DVec3::new(40.0, 0.0, 0.0)).z, base_top));
        let tilt = at("Flap")
            .vector(DVec3::Z)
            .angle_between(DVec3::Z)
            .to_degrees();
        assert!(near(tilt, FLAP_ANGLE), "{tilt}");
    });
}
