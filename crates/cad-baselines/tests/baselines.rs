//! The engine gives the answers kept, suite by suite (`make baselines`).

use cad_baselines::{Baseline, check, kept};
use cad_baselines::{
    features, geometry, joints, mesh, model, naming, refgeom, sketch_support, sketches, slice, step,
};

macro_rules! suites {
    ($($test:ident => $suite:ty),* $(,)?) => {
        $(#[test]
        fn $test() {
            check::<$suite>();
        })*

        /// Every file kept is a suite's here.
        #[test]
        fn every_file_kept_is_a_suites() {
            let mut names = vec![$(<$suite>::NAME.to_owned()),*, "speed".to_owned()];
            names.sort();
            let mut files: Vec<String> = std::fs::read_dir(cad_baselines::here().join("baselines"))
                .unwrap()
                .filter_map(|f| f.unwrap().file_name().to_str()?.strip_suffix(".json").map(str::to_owned))
                .collect();
            files.sort();
            assert_eq!(files, names);
        }
    };
}

suites! {
    the_slice => slice::Slice,
    curves_and_surfaces => geometry::Evaluated,
    sketches_solved => sketches::Sketches,
    every_feature => features::Features,
    cut_and_the_surface_tools => features::SurfaceOps,
    names_through_edits => naming::Naming,
    planes_axes_and_points => refgeom::RefGeom,
    what_a_sketch_takes_from_its_part => sketch_support::SketchSupport,
    meshes => mesh::Meshes,
    step_files => step::Step,
    update_from_file => step::StepUpdate,
    joints_and_drags => joints::Joints,
    big_parts => model::Models,
}

/// A case that no longer runs is no answer to keep.
#[test]
fn every_case_kept_ran() {
    let mut failed = vec![];
    let refgeom = kept::<refgeom::RefGeom>().unwrap().cases;
    failed.extend(refgeom.into_iter().map(|c| (c.name, c.error)));
    let sketches = kept::<sketch_support::SketchSupport>().unwrap().cases;
    failed.extend(sketches.into_iter().map(|c| (c.name, c.error)));
    let naming = kept::<naming::Naming>().unwrap().cases;
    failed.extend(naming.into_iter().map(|c| (c.name, c.error)));
    failed.retain(|(_, error)| error.is_some());
    assert!(failed.is_empty(), "{failed:#?}");
}
