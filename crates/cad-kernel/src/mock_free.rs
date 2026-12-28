//! The mock kernel's Base, Collapse and Free mode, as the app's engine answers
//! them (`cad-engine/src/base.rs`,
//! `free.rs`): every feature of a part folded into one Base row holding its
//! bodies, the planes, axes and points kept after it and the Curves never
//! folded; the mode with its rule; and the engine's refusals, in its words.
//! The mock builds no solids, so its bodies stay as the tree lists them; their
//! names become their lasting ids, as a body the Base keeps is named. A
//! Collapse brings the curves of the sketches that show into the Curves as the
//! engine does (`cad_sketch::brought`), save what only OCCT works out
//! exactly (a full circle, an ellipse and its arcs, a closed spline), which the
//! mock leaves out.

use cad_core::document::{
    DocumentState, Feature, FeatureBody, FeatureKind, ObjectStatus, ObjectSummary, PartMode,
};
use cad_core::ids::ObjectName;
use cad_protocol::methods::{configuration, feature, object, part, sketch};
use cad_protocol::sketch::{GeoId, GeometryItem, SketchState};
use cad_words::kernel::mock_free as words;
use serde_json::Value;
use std::collections::BTreeMap;

/// The Base's object's name and label (the engine's `base::NAME`).
pub(crate) const NAME: &str = "Base";
/// The Curves' (the engine's `free::CURVES_LABEL`).
const CURVES: &str = "Curves";

/// Whether a row of the timeline stays through a collapse: the Base and
/// reference geometry.
fn stays(f: &Feature) -> bool {
    matches!(
        f.kind,
        FeatureKind::Base | FeatureKind::Plane | FeatureKind::Axis | FeatureKind::Point
    )
}

/// Whether a row is the Curves.
fn is_curves(tree: &DocumentState, f: &Feature) -> bool {
    tree.part
        .as_ref()
        .and_then(|p| p.free_curves.as_ref())
        .is_some_and(|c| *c == f.name)
}

/// Why the part cannot collapse, in the engine's words; none: it can.
pub(crate) fn why_not(
    tree: &DocumentState,
    configurations: usize,
    open: bool,
) -> Option<cad_words::Msg> {
    if tree.assembly.is_some() {
        return Some(words::COLLAPSE_WORKS_ON_A_PART_NOT);
    }
    if open {
        return Some(words::FINISH_WHAT_YOU_ARE_DOING_FIRST);
    }
    if configurations > 1 {
        return Some(words::COLLAPSE_KEEPS_ONE_CONFIGURATION_DELETE_THE);
    }
    let part = tree.part.as_ref()?;
    let last = part.features.last().map(|f| &f.name);
    if last.is_some() && part.tip.as_ref() != last {
        return Some(words::MOVE_THE_ROLLBACK_BAR_TO_THE);
    }
    if !part
        .features
        .iter()
        .any(|f| !stays(f) && !is_curves(tree, f))
    {
        return Some(words::THERE_IS_NOTHING_TO_COLLAPSE_THE);
    }
    None
}

/// Why the part cannot go to Free mode, in the engine's words; none: it can.
pub(crate) fn why_not_free(tree: &DocumentState, configurations: usize) -> Option<cad_words::Msg> {
    let Some(part) = tree.part.as_ref() else {
        return Some(words::FREEFORM_WORKS_ON_A_PART_NOT);
    };
    if configurations > 1 {
        return Some(words::FREEFORM_KEEPS_ONE_CONFIGURATION_DELETE_THE);
    }
    if part
        .features
        .iter()
        .any(|f| !stays(f) && !is_curves(tree, f))
    {
        return Some(words::FREEFORM_WORKS_ON_A_PART_WITH);
    }
    None
}

/// Why Free mode refuses `method`, in the engine's words (`free::refused`);
/// none where the part is not in Free mode or the request is one it takes.
pub(crate) fn refused(tree: &DocumentState, method: &str, p: &Value) -> Option<cad_words::Msg> {
    let part = tree.part.as_ref()?;
    if part.mode != PartMode::Free {
        return None;
    }
    let sheet = || {
        let tool = p["call"]["tool"].as_str().unwrap_or_default();
        cad_tools::SHEET_METAL.iter().any(|t| t.id == tool)
    };
    let curves = || {
        let Some(c) = part.free_curves.as_ref() else {
            return false;
        };
        let named = |v: &Value| v.as_str() == Some(c.as_str());
        named(&p["object"]) || p["objects"].as_array().is_some_and(|a| a.iter().any(named))
    };
    Some(match method {
        sketch::CREATE => words::IN_FREEFORM_CURVES_ARE_DRAWN_IN,
        feature::SET_TIP => words::FREEFORM_HAS_NO_ROLLBACK_BAR_ITS,
        feature::MOVE => words::FREEFORM_HAS_NO_TIMELINE_TO_REORDER,
        feature::SUPPRESS => words::FREEFORM_HAS_NO_FEATURES_TO_SUPPRESS,
        configuration::ADD
        | configuration::VARY
        | configuration::SET_VALUE
        | configuration::LEAVE_OUT
        | configuration::VARY_MATERIAL
        | configuration::SET_MATERIAL
        | configuration::SET_PROPERTY => words::FREEFORM_HAS_NO_CONFIGURATIONS_CONVERT_TO,
        feature::CREATE | feature::UPDATE if sheet() => words::SHEET_METAL_WORKS_IN_FEATURES_MODE,
        object::DELETE | part::DELETE_FEATURES if curves() => {
            words::THE_CURVES_HOLD_THE_PARTS_CURVES
        }
        _ => return None,
    })
}

/// A sketch's lists and where it is, as the mock keeps them.
pub(crate) struct Sketches<'a> {
    pub states: &'a mut BTreeMap<ObjectName, SketchState>,
    pub placements: &'a mut BTreeMap<ObjectName, sketch::SketchPlacement>,
}

/// Makes the Curves right after the Base (first where there is none), an
/// empty 3D sketch seen from above, and names them in `Part.free_curves`: the
/// engine's `free::make_curves`.
fn make_curves(tree: &mut DocumentState, sketches: &mut Sketches<'_>) -> ObjectName {
    let mut name = ObjectName(CURVES.into());
    let mut n = 1;
    while tree.objects.contains_key(&name) {
        name = ObjectName(format!("{CURVES}{n:03}"));
        n += 1;
    }
    sketches.states.insert(
        name.clone(),
        SketchState {
            space: Some(Default::default()),
            ..SketchState::default()
        },
    );
    let [origin, x_axis, y_axis, normal] = cad_core::document::OriginPlane::Top.frame();
    sketches.placements.insert(
        name.clone(),
        sketch::SketchPlacement {
            origin,
            x_axis,
            y_axis,
            normal,
        },
    );
    tree.objects.insert(
        name.clone(),
        ObjectSummary {
            name: name.clone(),
            label: CURVES.into(),
            kind: FeatureKind::Sketch,
            visible: true,
            status: ObjectStatus::Ok,
            feature: Some(name.clone()),
            shape: false,
        },
    );
    if let Some(part) = tree.part.as_mut() {
        let at = part
            .features
            .iter()
            .position(|f| f.kind == FeatureKind::Base)
            .map_or(0, |k| k + 1);
        part.features.insert(
            at,
            Feature {
                name: name.clone(),
                label: CURVES.into(),
                kind: FeatureKind::Sketch,
                status: ObjectStatus::Ok,
                suppressed: false,
                visible: true,
                children: vec![],
                bodies: vec![],
                uses: vec![],
            },
        );
        part.free_curves = Some(name.clone());
    }
    name
}

/// Puts the part in `mode` (the rule checked by the caller): Free makes the
/// Curves where there are none and leaves no rollback bar.
pub(crate) fn set_mode(tree: &mut DocumentState, sketches: &mut Sketches<'_>, mode: PartMode) {
    if mode == PartMode::Free && tree.part.as_ref().is_some_and(|p| p.free_curves.is_none()) {
        make_curves(tree, sketches);
    }
    if let Some(part) = tree.part.as_mut() {
        part.mode = mode;
        if mode == PartMode::Free {
            part.tip = part.features.last().map(|f| f.name.clone());
        }
    }
}

/// Folds the part's features into its Base, the curves of the sketches that
/// show put into the Curves (`shown` where the app says what shows, else as
/// the tree has it, absorbed sketches with the rest): the objects that went,
/// for the caller to forget their sketches and placements.
pub(crate) fn collapse(
    tree: &mut DocumentState,
    sketches: &mut Sketches<'_>,
    shown_here: Option<&[ObjectName]>,
) -> Vec<ObjectName> {
    let Some(part) = tree.part.as_ref() else {
        return vec![];
    };
    let curves_name = part.free_curves.clone();
    // the curves of what shows, where they are
    let mut shown = vec![];
    let every = part
        .features
        .iter()
        .flat_map(|f| std::iter::once(&f.name).chain(&f.children));
    for name in every {
        let Some(o) = tree.objects.get(name) else {
            continue;
        };
        let shows = match shown_here {
            Some(names) => names.contains(name),
            None => o.visible,
        };
        if o.kind != FeatureKind::Sketch || !shows || Some(name) == curves_name.as_ref() {
            continue;
        }
        let (Some(state), Some(p)) = (sketches.states.get(name), sketches.placements.get(name))
        else {
            continue;
        };
        let on = cad_sketch::brought::On {
            origin: p.origin,
            x: p.x_axis,
            y: p.y_axis,
        };
        shown.extend(
            cad_sketch::brought::curves_drawn(state, &on)
                .into_iter()
                .filter_map(|(b, drawn)| match b {
                    cad_sketch::brought::Bring::Shape(s) => Some((s, drawn)),
                    // only OCCT works it out exactly
                    cad_sketch::brought::Bring::Exact(_) => None,
                }),
        );
    }
    let Some(part) = tree.part.as_mut() else {
        return vec![];
    };
    let mut gone: Vec<ObjectName> = vec![];
    let rows = std::mem::take(&mut part.features);
    let mut kept: Vec<Feature> = vec![];
    let mut curves_row = None;
    for f in rows {
        if Some(&f.name) == curves_name.as_ref() {
            curves_row = Some(f);
        } else if stays(&f) && f.kind != FeatureKind::Base {
            kept.push(f);
        } else if f.kind != FeatureKind::Base {
            gone.push(f.name.clone());
            gone.extend(f.children.iter().cloned());
        }
    }
    for b in &mut part.bodies {
        if !b.id.as_str().is_empty() {
            b.name = b.id.clone();
        }
        b.sheet = None;
    }
    let base = Feature {
        name: ObjectName(NAME.into()),
        label: NAME.into(),
        kind: FeatureKind::Base,
        status: ObjectStatus::Ok,
        suppressed: false,
        visible: true,
        children: vec![],
        bodies: part
            .bodies
            .iter()
            .map(|b| FeatureBody {
                id: b.id.clone(),
                label: b.label.clone(),
                kind: b.kind,
                ticked: true,
                shape: None,
            })
            .collect(),
        uses: vec![],
    };
    let mut features = vec![base];
    features.extend(curves_row);
    features.extend(kept);
    part.tip = features.last().map(|f| f.name.clone());
    part.features = features;
    part.base = Some(ObjectName(NAME.into()));
    part.removed.clear();
    for name in &gone {
        tree.objects.remove(name);
    }
    tree.objects.insert(
        ObjectName(NAME.into()),
        ObjectSummary {
            name: ObjectName(NAME.into()),
            label: NAME.into(),
            kind: FeatureKind::Base,
            visible: true,
            status: ObjectStatus::Ok,
            feature: Some(ObjectName(NAME.into())),
            shape: true,
        },
    );
    if !shown.is_empty() {
        let name = match curves_name {
            Some(n) => n,
            None => make_curves(tree, sketches),
        };
        if let Some(state) = sketches.states.get_mut(&name)
            && let Some(space) = state.space.as_deref_mut()
        {
            for (shape, drawn) in shown {
                state.geometry.push(GeometryItem {
                    id: GeoId(state.geometry.len() as i32),
                    geometry: shape.top(),
                    construction: false,
                });
                space.geometry.push(shape);
                // each where it was drawn, as the engine keeps it
                if drawn.is_some() {
                    let i = space.geometry.len() - 1;
                    space.drawn.resize(i + 1, None);
                    space.drawn[i] = drawn;
                }
            }
        }
    }
    gone
}

/// Whether a commit folds, as the engine's `free::folds`: the part is in Free
/// mode and a row besides the Base, the Curves and reference geometry stands.
pub(crate) fn folds(tree: &DocumentState) -> bool {
    tree.part.as_ref().is_some_and(|p| {
        p.mode == PartMode::Free && p.features.iter().any(|f| !stays(f) && !is_curves(tree, f))
    })
}

/// Why a fold is refused: a row it would fold does not build (the engine's
/// words); none: it folds.
pub(crate) fn why_not_fold(tree: &DocumentState) -> Option<cad_words::Text> {
    let part = tree.part.as_ref()?;
    part.features.iter().find_map(|f| match &f.status {
        ObjectStatus::Error { message, .. }
            if !is_curves(tree, f) && f.kind != FeatureKind::Base =>
        {
            Some(words::label_does_not_build_message(
                &f.label,
                message.clone(),
            ))
        }
        _ => None,
    })
}

/// How a mock tool made bodies new, by body id: its row put
/// back by `part.remake`, as the engine's note's feature is.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Notes(pub BTreeMap<ObjectName, MockNote>);

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct MockNote {
    pub row: Feature,
    pub summary: Option<ObjectSummary>,
    /// The mock's own record of what the row is (an Import's), as JSON.
    pub own: Option<Value>,
    /// Every body it made.
    pub bodies: Vec<ObjectName>,
}

/// The note a fold writes, as the engine writes one: the one row folded,
/// where it made bodies (its row's `bodies`). None where several rows fold.
pub(crate) fn note_of(
    tree: &DocumentState,
    own: impl Fn(&ObjectName) -> Option<Value>,
) -> Option<MockNote> {
    let part = tree.part.as_ref()?;
    let mut loose = part
        .features
        .iter()
        .filter(|f| !stays(f) && !is_curves(tree, f));
    let (Some(row), None) = (loose.next(), loose.next()) else {
        return None;
    };
    let bodies: Vec<ObjectName> = row
        .bodies
        .iter()
        .filter(|b| b.ticked)
        .map(|b| b.id.clone())
        .collect();
    if bodies.is_empty() {
        return None;
    }
    Some(MockNote {
        row: row.clone(),
        summary: tree.objects.get(&row.name).cloned(),
        own: own(&row.name),
        bodies,
    })
}

/// After a fold: the note kept by each body it made, `Body.made` its tool's
/// title; notes of bodies gone dropped.
pub(crate) fn keep_note(tree: &mut DocumentState, notes: &mut Notes, note: Option<MockNote>) {
    let Some(part) = tree.part.as_mut() else {
        return;
    };
    if let Some(n) = note {
        for b in &n.bodies {
            notes.0.insert(b.clone(), n.clone());
        }
    }
    notes
        .0
        .retain(|id, _| part.bodies.iter().any(|b| &b.id == id));
    for b in &mut part.bodies {
        b.made = notes
            .0
            .get(&b.id)
            .map(|n| n.row.kind.display_name().to_owned());
    }
}

/// Free mode's Edit in the mock: the note's row put back after the Base and
/// the Curves, its bodies out of the Base's row; its name, and the mock's
/// record of it to put back.
pub(crate) fn remake(tree: &mut DocumentState, notes: &mut Notes, note: &MockNote) -> ObjectName {
    if let Some(part) = tree.part.as_mut() {
        let at = part
            .features
            .iter()
            .position(|f| Some(&f.name) == part.free_curves.as_ref())
            .or_else(|| {
                part.features
                    .iter()
                    .position(|f| f.kind == FeatureKind::Base)
            })
            .map_or(0, |k| k + 1);
        if let Some(base) = part
            .features
            .iter_mut()
            .find(|f| f.kind == FeatureKind::Base)
        {
            base.bodies.retain(|b| !note.bodies.contains(&b.id));
        }
        part.features.insert(at, note.row.clone());
        part.tip = part.features.last().map(|f| f.name.clone());
        for b in &mut part.bodies {
            if note.bodies.contains(&b.id) {
                b.made = None;
            }
        }
    }
    if let Some(s) = &note.summary {
        tree.objects.insert(note.row.name.clone(), s.clone());
    }
    for b in &note.bodies {
        notes.0.remove(b);
    }
    note.row.name.clone()
}
