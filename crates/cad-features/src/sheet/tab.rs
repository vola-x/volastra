//! Tab: an outline drawn on a panel added to it at the sheet's
//! thickness. The panel's own bends and record stay as they are, so what is added lies
//! flat with it.

use super::normal_cut::{common, panel_of};
use super::{BendRules, dot, scaled, sub};
use crate::bodies::{Bodies, boolean_unchecked, naming_failure, occt_failure, refined};
use crate::extrude::Profile;
use crate::profile::faces_of;
use crate::sketch::Plane;
use cad_model::{BuildError, ObjectId};
use cad_occt::{Boolean, Cancel, Kind, prism, transform, translation};
use cad_topo::{IdHasher, NamedShape};
use cad_words::features::sheet_tab as words;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tab {
    /// The features it builds on.
    pub bases: Vec<ObjectId>,
    /// A closed outline on a sketch parallel to a panel.
    pub profile: Profile,
}

/// What a tab may fuse away unnoticed, mm³: less than a part can mean.
const CLASH: f64 = 1e-3;

fn refuse(summary: impl Into<cad_words::Text>, message: impl Into<cad_words::Text>) -> BuildError {
    BuildError::new(summary, message)
}

fn occt(e: cad_occt::OcctError) -> BuildError {
    occt_failure(e, words::DOES_NOT_BUILD, words::THE_TAB_COULD_NOT_BE_BUILT)
}

/// The outline in `wires`, a sketch's on `plane`, added to the panel it is drawn on.
pub fn tab(
    feature: u64,
    plane: &Plane,
    wires: &NamedShape,
    before: &Bodies,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    let outline = faces_of(feature, plane, wires, cancel)?;
    if outline.faces.is_empty() {
        return Err(refuse(
            words::NO_OUTLINE,
            words::ITS_SKETCH_HAS_NO_CLOSED_OUTLINE,
        ));
    }
    let (body, panel) = panel_of(before, plane, &outline, &BendRules::default())?;
    let Some(sheet) = body.sheet.as_deref() else {
        return Err(refuse(
            words::NOT_SHEET_METAL,
            words::TAB_WORKS_ON_A_SHEET_METAL,
        ));
    };
    let t = sheet.thickness;
    let info = &body.shape.topology.faces[panel as usize - 1];
    let n = info.direction;
    let lift = scaled(n, dot(sub(info.location, plane.origin), n));
    let flat = transform(&outline.shape, translation(lift), false)
        .map_err(occt)?
        .shape;
    let face = body
        .shape
        .shape
        .sub_shape(Kind::Face, panel)
        .and_then(|s| s.deep_copy())
        .map_err(occt)?;
    // what of it the panel has already, which alone it may lie over
    let area = |s: &cad_occt::Shape| -> f64 {
        (1..=s.count(Kind::Face))
            .filter_map(|i| s.face_props(i).ok())
            .map(|(a, _)| a)
            .sum()
    };
    let over = common(&flat, &face, cancel)?.map_or(0.0, |s| area(&s));
    if area(&flat) - over < CLASH / t {
        return Err(refuse(
            words::ADDS_NOTHING,
            words::THE_OUTLINE_IS_ALL_ON_THE,
        ));
    }
    let id = IdHasher::new("sheet.tab").number(feature).finish().0 as u64;
    let tool = NamedShape::roots(id, prism(&flat, scaled(n, -t), cancel).map_err(occt)?.shape)
        .map_err(naming_failure)?
        .owned_by(feature);
    let volume = |s: &NamedShape| s.shape.volume().unwrap_or(0.0);
    let whole = volume(&body.shape) + volume(&tool);
    let fused = boolean_unchecked(
        feature,
        Boolean::Fuse,
        "tab",
        words::TAB,
        &[&body.shape],
        &[&tool],
        cancel,
    )?;
    if whole - volume(&fused) > over * t + CLASH {
        return Err(refuse(
            words::RUNS_INTO_THE_SHEET,
            words::THE_TAB_WOULD_RUN_INTO_A,
        ));
    }
    if fused.shape.solids() != 1 {
        return Err(refuse(
            words::NOT_TOUCHING,
            words::THE_OUTLINE_MUST_TOUCH_THE_PANEL,
        ));
    }
    let out = refined(feature, "tab.refine", &fused, words::TAB)?;
    Ok(before.with(body.id, feature, out))
}
