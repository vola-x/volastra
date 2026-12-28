//! The part's left pane, three tabs as the drawing's has: Features, the feature tree: the part, its three standard
//! planes, its X, Y and Z Axis (hidden until shown) and
//! Origin at the top (FreeCAD's Origin folder and
//! Body never show), then the features in order, each opening to the
//! sketch it absorbed, and the rollback bar: drag it up to see the part as
//! it was, features below it dim and new ones go in above it. A feature suppressed is struck through and faint, a
//! mark after it, apart from a hidden row (faint) and a rolled-back one. Outliner, what the features make: the Solid Bodies
//! and Surface Bodies; Materials, what they are made of and finished
//! with (both drawn by `part_panels`).

use crate::app_state::{AppState, BarSlot, Mode, Problem};
use crate::controls::{Segment, Tone, segmented};
use crate::kit::{TextFit as _, Tooltip, c, command, ic};
use crate::targets::Named as _;
use cad_core::document::{Body, BodyKind, FeatureKind, OriginPlane};
use cad_core::ids::{ElementName, ObjectName};
use cad_words::ui::feature_tree as words;
use gpui::{
    Anchor, App, Bounds, ElementId, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window, anchored, canvas, deferred, div,
    fill, point, px,
};
use serde_json::json;

/// The folders' keys in `OpenDocument::expanded`.
pub const SOLID_BODIES: &str = "__solid_bodies";
pub const SURFACE_BODIES: &str = "__surface_bodies";

/// The left pane's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PartTab {
    #[default]
    Features,
    Outliner,
    Materials,
    /// The part's variables.
    Variables,
}

impl PartTab {
    const ALL: [(PartTab, cad_words::Msg, &'static str); 4] = [
        (PartTab::Features, words::FEATURES, "features"),
        (PartTab::Outliner, words::OUTLINER, "outliner"),
        (PartTab::Materials, words::MATERIALS, "materials"),
        (PartTab::Variables, words::VARIABLES, "variables"),
    ];
}

/// One row as the tree shows it. Built from the state so it can be tested
/// without a window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub depth: u32,
    pub icon: &'static str,
    pub label: String,
    pub object: Option<ObjectName>,
    /// A curve of the Curves in Freeform: a click selects
    /// that curve (`GeoN` of `object`), as one in the view does.
    pub element: Option<ElementName>,
    pub selected: bool,
    pub hovered: bool,
    /// Picking a sketch plane: this row is a candidate.
    pub candidate: bool,
    pub badge: Option<String>,
    pub editing: bool,
    pub sketch: bool,
    /// Below the rollback bar.
    pub rolled_back: bool,
    /// Made a selected face; in the Outliner, a body a picked face, edge
    /// or vertex is of.
    pub related: bool,
    /// Did not build: a failed feature is skipped, the rest builds; a
    /// sketch with a problem fails the feature that uses it.
    pub problem: Option<Problem>,
    /// Its "what went wrong" popover is open.
    pub why_open: bool,
    /// Has absorbed children: whether they show.
    pub expanded: Option<bool>,
    /// Dragging the bar over this row's lower half puts it here (below so
    /// many features; an open feature's, between it and its sketches)...
    pub bar_below: BarSlot,
    /// ...and over its upper half, here: the bar lands on the side of the
    /// row's middle the pointer is on. The same for rows with no slot
    /// above them (the planes, a feature's sketches after the first).
    pub bar_above: BarSlot,
    /// The Solid Bodies or Surface Bodies folder: opens and
    /// closes, selects nothing.
    pub folder: bool,
    /// A body in one: clicking selects its faces.
    pub body: bool,
    /// A plane or sketch that does not show (Hide, the planes off, a
    /// sketch a feature absorbed and not shown): drawn faint.
    pub hidden: bool,
    /// Said faint after the label: an Import's body unticked there
    /// ("unticked").
    pub note: Option<&'static str>,
    /// A body a later Delete Body removes, under the Import that made it:
    /// struck through.
    pub struck: bool,
    /// Left out of the build: struck through and faint,
    /// so it reads apart from a hidden row (faint) and a rolled-back one,
    /// a mark after it saying so...
    pub suppressed: bool,
    /// ...and, when it went with another, which (its label).
    pub suppressed_with: Option<String>,
    /// Left out of the configuration showing only: faint
    /// and not struck through, it is in the part, and says "left out here".
    pub left_out: bool,
    /// A feature's own row, in the model: picked up, it drags to another
    /// place in the tree (`feature.move`).
    pub drags: bool,
    /// Where a carried feature's row lands over this row's upper half,
    /// and over its lower half: the place before `features[n]`. A
    /// feature's own row has one either side; the rows under it, after
    /// it; the rows above the features, first.
    pub slot_above: usize,
    pub slot_below: usize,
    /// The place a carried row would land, drawn as a line at this row's
    /// top (`Some(true)`) or bottom (`Some(false)`)...
    pub drop_line: Option<bool>,
    /// ...in the accent where it can go, the error colour where not.
    pub drop_ok: bool,
    /// The row being carried: faint.
    pub carried: bool,
    /// A group's own row: a click selects all in it and
    /// below it, its chevron opens it, two clicks rename it.
    pub group: Option<cad_core::groups::GroupId>,
    /// A face's finish under its body in the Outliner:
    /// the face's lasting id. `object` is the body's.
    pub face_finish: Option<String>,
    /// An item of a group that is not a body (a curve, a face, an edge, a
    /// vertex, an object): a click selects it as one in the view does.
    pub member: bool,
    /// A folder's own row in the Features tree: a click
    /// selects it, its chevron opens and closes it, two
    /// clicks name it, a row dragged onto it goes in.
    pub feature_folder: Option<cad_core::folders::FolderId>,
    /// In that folder: a row of a feature it holds, or under one. A row
    /// dragged next to it goes in too.
    pub in_folder: Option<cad_core::folders::FolderId>,
}

pub fn rows(state: &AppState) -> Vec<Row> {
    let Some(d) = state.active() else {
        return Vec::new();
    };
    let session = d.session();
    let picking = matches!(d.mode, Mode::Picking { .. });
    // Not while a feature tool runs: the preview numbers faces afresh (the
    // view drops its highlights then too).
    let holds = d.edit_holds();
    let makers = if d.feature_tool.is_some() {
        Default::default()
    } else {
        d.makers_of_selected_faces()
    };
    // bodies whose rows are selected, once for every row
    let chosen = d.body_rows_selected();
    // the bodies by their lasting id, for an Import's rows: each looked
    // for in the list was its bodies times the part's every render
    let by_id: std::collections::HashMap<&ObjectName, &Body> = d
        .state
        .part
        .iter()
        .flat_map(|p| &p.bodies)
        .map(|b| (&b.id, b))
        .collect();
    let mut rows = vec![Row {
        depth: 0,
        icon: "part",
        label: d.state.label.clone(),
        object: None,
        element: None,
        selected: false,
        hovered: false,
        candidate: false,
        badge: None,
        editing: false,
        sketch: false,
        rolled_back: false,
        related: false,
        problem: None,
        why_open: false,
        expanded: None,
        bar_below: BarSlot::default(),
        bar_above: BarSlot::default(),
        folder: false,
        body: false,
        hidden: false,
        note: None,
        struck: false,
        suppressed: false,
        suppressed_with: None,
        left_out: false,
        drags: false,
        slot_above: 0,
        slot_below: 0,
        drop_line: None,
        drop_ok: false,
        carried: false,
        group: None,
        face_finish: None,
        member: false,
        feature_folder: None,
        in_folder: None,
    }];
    let selected = |name: &ObjectName| d.selection.objects().any(|o| o == name);
    for plane in OriginPlane::ALL {
        let Some(name) = d.plane_object(plane) else {
            continue;
        };
        let in_sketch = session.is_some_and(|s| s.plane.as_ref() == Some(name))
            || d.editor
                .as_ref()
                .and_then(|e| e.space.as_ref())
                .is_some_and(|sp| sp.plane_picked.as_ref() == Some(name));
        let plane_hidden = !d.plane_visible(name);
        rows.push(Row {
            depth: 1,
            icon: "plane",
            label: plane.shown_name().into(),
            object: Some(name.clone()),
            element: None,
            selected: selected(name) || in_sketch,
            hovered: d.hover.as_ref() == Some(name),
            candidate: picking,
            badge: None,
            editing: false,
            sketch: false,
            rolled_back: false,
            related: false,
            problem: None,
            why_open: false,
            expanded: None,
            bar_below: BarSlot::default(),
            bar_above: BarSlot::default(),
            folder: false,
            body: false,
            hidden: plane_hidden,
            note: None,
            struck: false,
            suppressed: false,
            suppressed_with: None,
            left_out: false,
            drags: false,
            slot_above: 0,
            slot_below: 0,
            drop_line: None,
            drop_ok: false,
            carried: false,
            group: None,
            face_finish: None,
            member: false,
            feature_folder: None,
            in_folder: None,
        });
    }
    // the part's own X, Y and Z Axis, shown until hidden
    let standard_axes: Vec<(ObjectName, String)> = crate::refgeom_view::all_axes(d)
        .filter(|a| a.standard)
        .map(|a| (a.name.clone(), a.shown_label()))
        .collect();
    for (name, label) in standard_axes {
        rows.push(Row {
            depth: 1,
            icon: "axis",
            label,
            object: Some(name.clone()),
            element: None,
            selected: selected(&name),
            hovered: d.hover.as_ref() == Some(&name),
            candidate: false,
            badge: None,
            editing: false,
            sketch: false,
            rolled_back: false,
            related: false,
            problem: None,
            why_open: false,
            expanded: None,
            bar_below: BarSlot::default(),
            bar_above: BarSlot::default(),
            folder: false,
            body: false,
            hidden: !d.visible(&name),
            note: None,
            struck: false,
            suppressed: false,
            suppressed_with: None,
            left_out: false,
            drags: false,
            slot_above: 0,
            slot_below: 0,
            drop_line: None,
            drop_ok: false,
            carried: false,
            group: None,
            face_finish: None,
            member: false,
            feature_folder: None,
            in_folder: None,
        });
    }
    if let Some(origin) = d.state.part.as_ref().and_then(|b| b.origin.as_ref()) {
        rows.push(Row {
            depth: 1,
            icon: "origin",
            label: words::ORIGIN.text().into(),
            object: Some(origin.point.clone()),
            element: None,
            selected: selected(&origin.point),
            // lit from the view as the axes are
            hovered: d.hover.as_ref() == Some(&origin.point),
            candidate: false,
            badge: None,
            editing: false,
            sketch: false,
            rolled_back: false,
            related: false,
            problem: None,
            why_open: false,
            expanded: None,
            bar_below: BarSlot::default(),
            bar_above: BarSlot::default(),
            folder: false,
            body: false,
            // hidden by Hide, as the axes are
            hidden: !d.visible(&origin.point),
            note: None,
            struck: false,
            suppressed: false,
            suppressed_with: None,
            left_out: false,
            drags: false,
            slot_above: 0,
            slot_below: 0,
            drop_line: None,
            drop_ok: false,
            carried: false,
            group: None,
            face_finish: None,
            member: false,
            feature_folder: None,
            in_folder: None,
        });
    }
    rows.extend(template_rows(d));
    let mut shown_session = false;
    // a feature's row carried: where it would land, and
    // whether it can; the rows that drag, in the model with no tool
    let carried = d.reorder_drag.as_ref().map(|g| &g.feature);
    // a row staying where it is still lands somewhere when it goes into a
    // folder or out of one
    let folder_moves = d.reorder_drag.as_ref().is_some_and(|g| {
        g.folder.is_none() && g.slot.is_some() && d.folder_holding(&g.feature) != g.into
    });
    let landing = d
        .reorder_drag
        .as_ref()
        .and_then(|g| g.slot)
        .zip(d.reorder_drop())
        .filter(|(_, to)| *to != cad_core::document::MoveTo::Stays || folder_moves)
        .map(|(slot, to)| (slot, !matches!(to, cad_core::document::MoveTo::Refused(_))));
    // Freeform has no timeline: no bar, no reorder; the planes, axes and
    // points made, then Solid Bodies and Surface Bodies (the Base's place),
    // then the Curves, open unless folded
    let free = d.is_free();
    let drags =
        !free && matches!(d.mode, Mode::Model) && d.feature_tool.is_none() && d.moving.is_none();
    // a move on its way to the engine shows made (`shown_part`)
    if let Some(body) = d.shown_part() {
        let count = body.features.len();
        let mut order: Vec<usize> = (0..count).collect();
        if free {
            let rank = |f: &cad_core::document::Feature| match f.kind {
                FeatureKind::Plane | FeatureKind::Axis | FeatureKind::Point => 0,
                FeatureKind::Base => 1,
                _ if body.free_curves.as_ref() == Some(&f.name) => 2,
                _ => 3,
            };
            order.sort_by_key(|&i| rank(&body.features[i]));
        }
        for (index, feature) in order.iter().map(|&i| (i, &body.features[i])) {
            let editing = session.is_some_and(|s| s.sketch.as_ref() == Some(&feature.name));
            shown_session |= editing;
            let empty = feature.kind.is_sketch()
                && (editing && session.is_some_and(|s| s.geometry_count == 0));
            // Editing an earlier feature, or a sketch, rolls the part back;
            // a bar dropped shows where it goes while the kernel moves it.
            let rolled_back = index >= d.bar_count() || holds.is_some_and(|n| index >= n);
            // An Import lists the bodies it made; reopened,
            // its row says so and counts as its panel ticks. So does the
            // feature of a file another program made.
            let import = feature.kind == FeatureKind::Import;
            // the Base lists its bodies as an Import does; in
            // Freeform its place holds Solid Bodies and Surface Bodies, the
            // Outliner's folders
            let base = feature.kind == FeatureKind::Base;
            if free && base {
                rows.extend(body_folders(d, 1, index + 1));
                continue;
            }
            let counts = import || base || feature.kind == FeatureKind::Foreign;
            // the Curves: how many they hold
            let curves = body.free_curves.as_ref() == Some(&feature.name);
            // a feature Edit put back to edit (the body's note): its body is listed, the feature never
            let reference = matches!(
                feature.kind,
                FeatureKind::Plane | FeatureKind::Axis | FeatureKind::Point
            );
            if free && !curves && !reference {
                continue;
            }
            let reopened = d
                .feature_tool
                .as_ref()
                .filter(|t| {
                    import && t.editing.is_some() && t.feature.as_ref() == Some(&feature.name)
                })
                .and_then(|t| t.op.as_ref())
                .and_then(crate::feature_ops::Op::import);
            let editing = editing || reopened.is_some();
            // A sketch being edited shows where it is, under its feature.
            // In Freeform the Curves are open until folded.
            let open = (d.expanded.contains(&feature.name) != (free && curves))
                || session.is_some_and(|s| {
                    s.sketch
                        .as_ref()
                        .is_some_and(|k| feature.children.contains(k))
                });
            // open, the bar goes under it, over its sketches: they are
            // built and it is not
            let sketches = open && feature.children.iter().any(|c| d.is_sketch(c));
            // in Freeform the Curves' row lights for the Curves whole, its
            // curves' rows for theirs
            let whole = |name: &ObjectName| {
                d.selection
                    .items
                    .iter()
                    .any(|i| &i.object == name && i.element.is_none())
            };
            rows.push(Row {
                depth: 1,
                icon: if curves && free {
                    "spline"
                } else {
                    feature_icon(&feature.kind)
                },
                label: if base {
                    words::BODIES.text().into()
                } else {
                    feature.label.clone()
                },
                object: Some(feature.name.clone()),
                element: None,
                selected: if curves && free {
                    whole(&feature.name)
                } else {
                    selected(&feature.name)
                } || editing
                    || d.editor
                        .as_ref()
                        .and_then(|e| e.space.as_ref())
                        .is_some_and(|sp| sp.plane_picked.as_ref() == Some(&feature.name)),
                hovered: false,
                // a plane made is one to sketch on as the standard three are
                candidate: picking && d.plane_of(&feature.name).is_some(),
                badge: if counts {
                    // how many bodies it makes
                    Some(
                        reopened
                            .map(|o| o.ticked())
                            .unwrap_or_else(|| feature.bodies.iter().filter(|b| b.ticked).count())
                            .to_string(),
                    )
                } else if curves && free {
                    // its rows: curves joined together one,
                    // and a grouped one is in its group
                    let grouped = d.groups.grouped();
                    d.sketches.get(&feature.name).map(|(state, _)| {
                        let joined = state.space.as_deref().map_or(&[][..], |sp| &sp.joined);
                        let mut joins: Vec<u32> = vec![];
                        state
                            .geometry
                            .iter()
                            .filter(|g| !g.construction)
                            .filter(|g| {
                                !grouped.contains(&cad_core::groups::Member::Curve { geo: g.id.0 })
                            })
                            .filter(|g| {
                                match usize::try_from(g.id.0).ok().and_then(|i| joined.get(i)) {
                                    Some(&n) if n != 0 => {
                                        let first = !joins.contains(&n);
                                        joins.push(n);
                                        first
                                    }
                                    _ => true,
                                }
                            })
                            .count()
                            .to_string()
                    })
                } else {
                    empty.then(|| words::EMPTY_TAG.text().into())
                },
                editing,
                sketch: feature.kind.is_sketch(),
                rolled_back: rolled_back && !editing,
                // not over its own body's row, picked (an Import's)
                related: makers.contains(&feature.name)
                    && !feature
                        .bodies
                        .iter()
                        .any(|m| by_id.get(&m.id).is_some_and(|b| chosen.contains(&b.name))),
                problem: d.problem(&feature.name),
                why_open: d.why.as_ref() == Some(&feature.name),
                expanded: (!feature.children.is_empty()
                    || !feature.bodies.is_empty()
                    || (free && curves && !curve_rows(d, &feature.name).is_empty()))
                .then_some(open),
                bar_below: if sketches {
                    BarSlot::sketches_of(index)
                } else {
                    (index + 1).into()
                },
                bar_above: index.into(),
                folder: false,
                body: false,
                hidden: !editing && d.hides(&feature.name) && !d.visible(&feature.name),
                note: None,
                struck: false,
                suppressed: d.suppressed(&feature.name),
                suppressed_with: d
                    .suppressed_with(&feature.name)
                    .map(|w| row_label(&body, w)),
                left_out: d.left_out_here(&feature.name),
                drags,
                slot_above: index,
                slot_below: index + 1,
                drop_line: landing.filter(|(slot, _)| *slot == index).map(|_| true),
                drop_ok: landing.is_some_and(|(_, ok)| ok),
                carried: carried == Some(&feature.name),
                group: None,
                face_finish: None,
                member: false,
                feature_folder: None,
                in_folder: None,
            });
            if !open {
                continue;
            }
            // the Curves in Freeform: each curve, a click selecting it as one
            // in the view does
            if free && curves {
                let picked: Vec<&ElementName> = d
                    .selection
                    .items
                    .iter()
                    .filter(|i| i.object == feature.name)
                    .filter_map(|i| i.element.as_ref())
                    .collect();
                for (icon, label, element) in curve_rows(d, &feature.name) {
                    // hidden by itself, as a body's
                    // row says it
                    let hidden = crate::app_state::curves::item_of(&element).is_some_and(
                        |i| matches!(i, cad_sketch::items::SketchItem::Edge { geo } if d.curve_hidden(geo)),
                    );
                    rows.push(Row {
                        depth: 2,
                        icon,
                        label,
                        object: Some(feature.name.clone()),
                        element: Some(element.clone()),
                        selected: picked.contains(&&element),
                        hovered: false,
                        candidate: false,
                        badge: None,
                        editing: false,
                        sketch: false,
                        rolled_back: false,
                        related: false,
                        problem: None,
                        why_open: false,
                        expanded: None,
                        bar_below: (index + 1).into(),
                        bar_above: (index + 1).into(),
                        folder: false,
                        body: false,
                        hidden,
                        note: None,
                        struck: false,
                        suppressed: false,
                        suppressed_with: None,
                        left_out: false,
                        drags: false,
                        slot_above: index + 1,
                        slot_below: index + 1,
                        drop_line: None,
                        drop_ok: false,
                        carried: false,
                        group: None,
                        face_finish: None,
                        member: false,
                        feature_folder: None,
                        in_folder: None,
                    });
                }
                continue;
            }
            // an Import's bodies: a click selects one; unticked ones faint,
            // ones a later Delete Body removes struck through
            for made in &feature.bodies {
                let at_bar = by_id.get(&made.id);
                let name = at_bar.map(|b| b.name.clone());
                let all = at_bar.is_some_and(|b| chosen.contains(&b.name));
                let struck = body.removed_by(&made.id).is_some();
                rows.push(Row {
                    depth: 2,
                    icon: if made.kind == BodyKind::Surface {
                        "surface"
                    } else {
                        "solid"
                    },
                    label: made.label.clone(),
                    object: name.clone(),
                    element: None,
                    selected: all,
                    hovered: false,
                    candidate: false,
                    badge: None,
                    editing: false,
                    sketch: false,
                    rolled_back,
                    related: false,
                    problem: None,
                    why_open: false,
                    expanded: None,
                    bar_below: (index + 1).into(),
                    bar_above: (index + 1).into(),
                    folder: false,
                    body: name.is_some(),
                    hidden: !made.ticked || struck,
                    note: (!made.ticked).then_some(words::UNTICKED.text()),
                    struck,
                    suppressed: false,
                    suppressed_with: None,
                    left_out: false,
                    drags: false,
                    slot_above: index + 1,
                    slot_below: index + 1,
                    drop_line: None,
                    drop_ok: false,
                    carried: carried == Some(&feature.name),
                    group: None,
                    face_finish: None,
                    member: false,
                    feature_folder: None,
                    in_folder: None,
                });
            }
            for (nth, child) in feature.children.iter().enumerate() {
                let Some(object) = d.state.objects.get(child) else {
                    continue;
                };
                let editing = session.is_some_and(|s| s.sketch.as_ref() == Some(child));
                shown_session |= editing;
                rows.push(Row {
                    depth: 2,
                    icon: feature_icon(&object.kind),
                    label: object.label.clone(),
                    object: Some(child.clone()),
                    element: None,
                    selected: selected(child) || editing,
                    hovered: d.hover.as_ref() == Some(child),
                    candidate: false,
                    badge: None,
                    editing,
                    sketch: object.kind.is_sketch(),
                    rolled_back: rolled_back && !editing,
                    related: false,
                    problem: d.problem(child),
                    why_open: d.why.as_ref() == Some(child),
                    expanded: None,
                    bar_below: (index + 1).into(),
                    bar_above: if sketches && nth == 0 {
                        BarSlot::sketches_of(index)
                    } else {
                        (index + 1).into()
                    },
                    folder: false,
                    body: false,
                    hidden: !editing && d.hides(child) && !d.visible(child),
                    note: None,
                    struck: false,
                    suppressed: d.suppressed(child),
                    suppressed_with: d.suppressed_with(child).map(|w| row_label(&body, w)),
                    left_out: d.left_out_here(child),
                    drags: false,
                    slot_above: index + 1,
                    slot_below: index + 1,
                    drop_line: None,
                    drop_ok: false,
                    carried: carried == Some(&feature.name),
                    group: None,
                    face_finish: None,
                    member: false,
                    feature_folder: None,
                    in_folder: None,
                });
            }
        }
        // Freeform: the part's groups after the Curves
        if free {
            rows.extend(group_rows(d, 1));
        }
        // after the last: a line under its last row
        if let Some((_, ok)) = landing.filter(|(slot, _)| *slot >= count)
            && let Some(last) = rows.last_mut().filter(|r| r.depth > 0)
        {
            last.drop_line = Some(false);
            last.drop_ok = ok;
        }
    }
    // A new sketch is not in the kernel's tree until the session commits.
    if let Some(s) = session
        && !shown_session
    {
        rows.push(Row {
            depth: 1,
            icon: "sketch",
            label: s.label.clone(),
            object: s.sketch.clone(),
            element: None,
            selected: true,
            hovered: false,
            candidate: false,
            badge: (s.geometry_count == 0).then(|| words::EMPTY_TAG.text().into()),
            editing: true,
            sketch: true,
            rolled_back: false,
            related: false,
            problem: None,
            why_open: false,
            expanded: None,
            bar_below: BarSlot::default(),
            bar_above: BarSlot::default(),
            folder: false,
            body: false,
            hidden: false,
            note: None,
            struck: false,
            suppressed: false,
            suppressed_with: None,
            left_out: false,
            drags: false,
            slot_above: 0,
            slot_below: 0,
            drop_line: None,
            drop_ok: false,
            carried: false,
            group: None,
            face_finish: None,
            member: false,
            feature_folder: None,
            in_folder: None,
        });
    }
    // the features' folders
    fold_imports(d, fold_into_folders(d, rows, landing))
}

/// The row the copies of other parts' sketches and planes are under, among the
/// rows the tree keeps open or shut.
const IMPORTS: &str = "__interface_imports";

fn is_imports(r: &Row) -> bool {
    r.folder && r.object.as_ref().is_some_and(|o| o.as_str() == IMPORTS)
}

/// The part's copies of other parts' sketches and planes under one row at the
/// top of the tree, whichever of
/// them came first; open until folded, and none of them drags out of it.
fn fold_imports(d: &crate::app_state::OpenDocument, rows: Vec<Row>) -> Vec<Row> {
    use crate::app_state::interface;
    if interface::uses(d).is_empty() {
        return rows;
    }
    let copy = |r: &Row| {
        r.depth == 1
            && r.object
                .as_ref()
                .is_some_and(|o| interface::copy_of(d, o).is_some())
    };
    let Some(at) = rows.iter().position(&copy) else {
        return rows;
    };
    let folded = d.expanded.contains(&ObjectName::from(IMPORTS));
    let (mut held, mut rest) = (vec![], Vec::with_capacity(rows.len() + 1));
    for mut row in rows {
        if copy(&row) {
            row.depth = 2;
            row.drags = false;
            held.push(row);
        } else {
            rest.push(row);
        }
    }
    let (Some(first), Some(last)) = (held.first(), held.last()) else {
        return rest;
    };
    let header = Row {
        depth: 1,
        icon: "link",
        label: words::EXTERNAL_INTERFACE_IMPORTS.text().into(),
        object: Some(IMPORTS.into()),
        badge: Some(held.len().to_string()),
        expanded: Some(!folded),
        rolled_back: first.rolled_back,
        related: folded && held.iter().any(|r| r.selected || r.related || r.hovered),
        bar_above: first.bar_above,
        bar_below: if folded {
            last.bar_below
        } else {
            first.bar_above
        },
        folder: true,
        slot_above: first.slot_above,
        slot_below: last.slot_below,
        ..Default::default()
    };
    let tail = rest.split_off(at.min(rest.len()));
    rest.push(header);
    if !folded {
        rest.extend(held);
    }
    rest.extend(tail);
    rest
}

/// The Features tree's rows put in their folders: a folder's
/// row where its first feature is, the rows of what it holds under it one
/// step in while it is open, and none of them while it is closed, the
/// folder's row lit for what of them is lit. A folder opens by itself while
/// the rollback bar is inside it or a feature of it is being edited, as a
/// feature's sketches show while one is. Where a carried row would land
/// (`landing`) is said on the folder's rows: above the folder's own row
/// when it lands before it, outside; under its last row when it lands
/// after it, inside.
fn fold_into_folders(
    d: &crate::app_state::OpenDocument,
    rows: Vec<Row>,
    landing: Option<(usize, bool)>,
) -> Vec<Row> {
    use crate::app_state::folders::folder_key;
    use cad_core::folders::FolderTree;
    if !d.has_folders() || d.state.assembly.is_some() || d.folders.is_empty() {
        return rows;
    }
    let order = d.folder_order(FolderTree::Features);
    let spans = d.folders.spans(FolderTree::Features, &order);
    if spans.is_empty() {
        return rows;
    }
    let index: std::collections::HashMap<&ObjectName, usize> =
        order.iter().enumerate().map(|(i, n)| (n, i)).collect();
    let top_of = |row: &Row| {
        (row.depth == 1)
            .then(|| row.object.as_ref().and_then(|o| index.get(o).copied()))
            .flatten()
    };
    // what is being edited, by its feature's place
    let mut editing: Vec<usize> = vec![];
    let mut last = None;
    for row in &rows {
        if row.depth <= 1 {
            last = top_of(row);
        }
        if row.editing
            && let Some(i) = last
        {
            editing.push(i);
        }
    }
    let bar = d.bar_count();
    let into = d.reorder_drag.as_ref().and_then(|g| g.into);
    let carried_folder = d
        .reorder_drag
        .as_ref()
        .and_then(|g| g.folder.as_ref().map(|(f, _)| *f));
    let mut out: Vec<Row> = Vec::with_capacity(rows.len() + spans.len());
    // the folder whose rows these are, open or not, and its row's place
    let mut current: Option<(cad_core::folders::Span, bool, usize)> = None;
    for mut row in rows {
        if row.depth <= 1 {
            current = None;
            if let Some(i) = top_of(&row)
                && let Some(s) = spans.iter().find(|s| s.holds(i)).copied()
            {
                let named = out.iter().any(|r: &Row| r.feature_folder == Some(s.id));
                if !named {
                    let open = d.expanded.contains(&folder_key(s.id))
                        || (bar > s.start && bar <= s.end)
                        || editing.iter().any(|e| s.holds(*e));
                    let name = d
                        .folders
                        .get(s.id)
                        .map(|f| f.name.clone())
                        .unwrap_or_default();
                    out.push(Row {
                        depth: 1,
                        icon: "folder",
                        label: name,
                        object: Some(folder_key(s.id)),
                        selected: d.folder_selected() == Some(s.id),
                        badge: Some(s.len().to_string()),
                        expanded: Some(open),
                        rolled_back: s.start >= bar,
                        // open, both halves are the slot before its first
                        // feature, which is drawn above this row
                        // (`bar_after`); closed, the lower half is the slot
                        // after its last
                        bar_above: s.start.into(),
                        bar_below: if open { s.start } else { s.end + 1 }.into(),
                        slot_above: s.start,
                        slot_below: if open { s.start } else { s.end + 1 },
                        feature_folder: Some(s.id),
                        // its rows go together
                        drags: !d.is_free()
                            && matches!(d.mode, Mode::Model)
                            && d.feature_tool.is_none()
                            && d.moving.is_none(),
                        carried: d
                            .reorder_drag
                            .as_ref()
                            .is_some_and(|g| g.folder.as_ref().is_some_and(|(f, _)| *f == s.id)),
                        ..Default::default()
                    });
                    current = Some((s, open, out.len() - 1));
                } else if let Some(at) = out.iter().rposition(|r| r.feature_folder == Some(s.id)) {
                    let open = out[at].expanded == Some(true);
                    current = Some((s, open, at));
                }
            }
        }
        match current {
            Some((s, open, at)) => {
                row.in_folder = Some(s.id);
                // a folder carried: all of it fades
                if carried_folder == Some(s.id) {
                    row.carried = true;
                }
                if open {
                    row.depth += 1;
                    out.push(row);
                } else {
                    // closed over what is lit: the folder says where it is
                    if row.selected || row.related {
                        out[at].related = true;
                    }
                    if row.drop_line.is_some() {
                        out[at].drop_line = row.drop_line.map(|_| false);
                        out[at].drop_ok = row.drop_ok;
                    }
                }
            }
            None => out.push(row),
        }
    }
    // where a carried row lands, on the folders' rows
    if let Some((slot, ok)) = landing {
        for s in &spans {
            let Some(at) = out.iter().position(|r| r.feature_folder == Some(s.id)) else {
                continue;
            };
            if slot == s.start && into != Some(s.id) {
                // before the folder, outside it
                for r in out.iter_mut().filter(|r| r.in_folder == Some(s.id)) {
                    r.drop_line = None;
                }
                out[at].drop_line = Some(true);
                out[at].drop_ok = ok;
            } else if slot == s.end + 1 && into == Some(s.id) {
                // after its last row, inside it
                for r in out.iter_mut() {
                    if r.drop_line == Some(true) {
                        r.drop_line = None;
                    }
                }
                let last = out
                    .iter()
                    .rposition(|r| r.in_folder == Some(s.id))
                    .unwrap_or(at);
                out[last].drop_line = Some(false);
                out[last].drop_ok = ok;
            }
        }
    }
    out
}

/// The Curves' curves as their rows say them (Freeform): each curve but
/// construction, named as the sketcher names it everywhere else
/// (`sketch_edit::geo_name`: a relation's tooltip, a pick box), with its
/// element. Curves joined together are one curve, one row: by the first
/// of them, as a tool's box holds them (`OpenDocument::joined_as_one`),
/// named a curve by its number.
fn curve_rows(
    d: &crate::app_state::OpenDocument,
    curves: &ObjectName,
) -> Vec<(&'static str, String, ElementName)> {
    // a curve in a group is listed in its group alone
    let grouped = d.groups.grouped();
    every_curve_row(d, curves)
        .into_iter()
        .filter(|(_, _, e)| {
            !crate::app_state::curves::item_of(e).is_some_and(|i| {
                matches!(i, cad_sketch::items::SketchItem::Edge { geo }
                    if grouped.contains(&cad_core::groups::Member::Curve { geo: geo.0 }))
            })
        })
        .collect()
}

/// [`curve_rows`] grouped or not: a group's Curves folder lists its own
/// from it.
fn every_curve_row(
    d: &crate::app_state::OpenDocument,
    curves: &ObjectName,
) -> Vec<(&'static str, String, ElementName)> {
    use cad_protocol::sketch::{GeoId, Geometry as G, SpaceShape};
    let Some(e) = d
        .editor
        .as_ref()
        .filter(|_| d.free_curves() == Some(curves))
    else {
        return vec![];
    };
    // each join's first curve, read once
    let joined: &[u32] = d
        .sketches
        .get(curves)
        .and_then(|(s, _)| s.space.as_deref())
        .map_or(&[], |sp| sp.joined.as_slice());
    let mut first: std::collections::HashMap<u32, i32> = Default::default();
    for (i, n) in joined.iter().enumerate().filter(|(_, n)| **n != 0) {
        first.entry(*n).or_insert(i as i32);
    }
    let join_of = |g: GeoId| {
        usize::try_from(g.0)
            .ok()
            .and_then(|i| joined.get(i))
            .filter(|n| **n != 0)
            .and_then(|n| first.get(n))
            .copied()
    };
    e.model
        .state
        .geometry
        .iter()
        .filter(|g| !g.construction && g.id.0 >= 0)
        .filter(|g| join_of(g.id).is_none_or(|f| f == g.id.0))
        .map(|g| {
            if join_of(g.id).is_some() {
                return (
                    "spline",
                    format!("Curve{}", g.id.0 + 1),
                    ElementName(format!("Geo{}", g.id.0)),
                );
            }
            // a 3D sketch's arc or whole circle by what it is, not what the
            // view sees of it aslant
            let shape = e
                .model
                .state
                .space
                .as_deref()
                .and_then(|s| s.geometry.get(g.id.0 as usize));
            let icon = match (shape, &g.geometry) {
                (Some(SpaceShape::WholeCircle { .. }), _) => "circle",
                (Some(SpaceShape::Arc { .. }), _) => "arc3",
                (_, geometry) => match geometry {
                    G::Line { .. } => "line",
                    G::Arc { .. } => "arc3",
                    G::Circle { .. } => "circle",
                    G::Ellipse { .. } | G::EllipticalArc { .. } => "ellipse",
                    G::Point { .. } => "point",
                    _ => "spline",
                },
            };
            (
                icon,
                crate::sketch_edit::geo_name(&e.model, g.id),
                ElementName(format!("Geo{}", g.id.0)),
            )
        })
        .collect()
}

/// A feature's name as its row says it: the one a suppressed row went
/// with.
fn row_label(part: &cad_core::document::Part, name: &ObjectName) -> String {
    part.features
        .iter()
        .find(|f| &f.name == name)
        .map_or_else(|| name.to_string(), |f| f.label.clone())
}

/// The Outliner's rows: the Solid Bodies and Surface Bodies folders,
/// what the features before the bar leave.
pub fn outliner_rows(state: &AppState) -> Vec<Row> {
    let Some(d) = state.active() else {
        return Vec::new();
    };
    // dragging the bar over them leaves it at the end
    let end = d.state.part.as_ref().map_or(0, |p| p.features.len());
    let mut rows = body_folders(d, 0, end);
    rows.extend(group_rows(d, 0));
    rows
}

/// What every group's rows ask, found once for all of them.
struct GroupCtx<'a> {
    chosen: std::collections::HashSet<&'a cad_core::selection::SelectionItem>,
    whole_bodies: std::collections::BTreeSet<&'a ObjectName>,
    picked_bodies: std::collections::BTreeSet<&'a ObjectName>,
    by_id: std::collections::HashMap<&'a ObjectName, &'a Body>,
    curves: Option<ObjectName>,
    names: std::collections::HashMap<i32, (&'static str, String)>,
    /// The groups picked by their rows.
    picked: Vec<cad_core::groups::GroupId>,
}

/// The part's groups: a Groups folder at `depth`, each group
/// in it a row of its own, holding its sub-groups and then what it holds
/// itself in folders by kind (Solid Bodies, Surface Bodies, Curves, Faces,
/// Edges, Vertices, References), each item a row a click selects as one in
/// the view does. The Groups folder and the folders by kind are open until
/// folded; a group opens as it is made, else stays as left.
fn group_rows(d: &crate::app_state::OpenDocument, depth: u32) -> Vec<Row> {
    use crate::app_state::groups::GROUPS_FOLDER;
    let mut rows = vec![];
    if d.groups.is_empty() || d.state.part.is_none() {
        return rows;
    }
    let key = ObjectName::from(GROUPS_FOLDER);
    let open = !d.expanded.contains(&key);
    let top: Vec<&cad_core::groups::Group> = d.groups.children(None).collect();
    rows.push(Row {
        depth,
        icon: "group",
        label: words::GROUPS.text().into(),
        object: Some(key),
        badge: Some(top.len().to_string()),
        expanded: Some(open),
        folder: true,
        ..Default::default()
    });
    if !open {
        return rows;
    }
    let ctx = GroupCtx {
        chosen: d.selection.items.iter().collect(),
        whole_bodies: d.body_rows_selected(),
        picked_bodies: d.picked_bodies(),
        by_id: d.bodies().iter().map(|b| (&b.id, b)).collect(),
        curves: d.free_curves().cloned(),
        picked: d.groups_selected(),
        // each curve's icon and name, as the Curves list them
        names: d
            .free_curves()
            .map(|c| every_curve_row(d, c))
            .unwrap_or_default()
            .into_iter()
            .filter_map(
                |(icon, label, e)| match crate::app_state::curves::item_of(&e)? {
                    cad_sketch::items::SketchItem::Edge { geo } => Some((geo.0, (icon, label))),
                    _ => None,
                },
            )
            .collect(),
    };
    for g in top {
        group_row(d, g, depth + 1, &ctx, &mut rows);
    }
    rows
}

/// One group's row and, open, what is in it (`group_rows`).
fn group_row(
    d: &crate::app_state::OpenDocument,
    g: &cad_core::groups::Group,
    depth: u32,
    ctx: &GroupCtx,
    rows: &mut Vec<Row>,
) {
    use crate::app_state::groups::{group_folder_key, group_key};
    use cad_core::groups::Member;
    use cad_core::selection::SelectionItem;
    let id = g.id;
    let key = group_key(id);
    let open = d.expanded.contains(&key);
    // lit from what it holds, each asked of the sets once: never every
    // face of its bodies, as the pane is built again as the pointer moves
    let members = d.groups.members_below(id);
    let (mut shown, mut chosen_n, mut touched) = (0usize, 0usize, false);
    for m in &members {
        let (on, near) = match m {
            Member::Body { id } => match ctx.by_id.get(id) {
                Some(b) if !d.hidden.contains(&crate::part_state::body_key(id)) => {
                    let on = ctx.whole_bodies.contains(&b.name);
                    (Some(on), on || ctx.picked_bodies.contains(&b.name))
                }
                _ => (None, false),
            },
            Member::Curve { geo } => match &ctx.curves {
                Some(c) if ctx.names.contains_key(geo) => {
                    let on = ctx.chosen.contains(&SelectionItem {
                        object: c.clone(),
                        element: Some(ElementName(format!("Geo{geo}"))),
                    });
                    (Some(on), on)
                }
                _ => (None, false),
            },
            Member::Dropped => (None, false),
            Member::Object { name } => {
                let on = ctx.chosen.contains(&SelectionItem {
                    object: name.clone(),
                    element: None,
                });
                (d.state.objects.contains_key(name).then_some(on), on)
            }
        };
        if let Some(on) = on {
            shown += 1;
            chosen_n += usize::from(on);
        }
        touched |= near;
    }
    let all = shown > 0 && chosen_n == shown;
    rows.push(Row {
        depth,
        icon: "group",
        label: g.name.clone(),
        object: Some(key),
        // the group itself, by a click on its row, never
        // what it holds, so F2 on it renames the group
        selected: ctx.picked.contains(&id),
        // closed over something of it picked: the row says where it is
        related: (all || touched) && !open,
        badge: Some(members.len().to_string()),
        expanded: Some(open),
        group: Some(id),
        face_finish: None,
        ..Default::default()
    });
    if !open {
        return;
    }
    for c in d.groups.children(Some(id)) {
        group_row(d, c, depth + 1, ctx, rows);
    }
    // what it holds itself, by kind
    let mut solids: Vec<&Body> = vec![];
    let mut surfaces: Vec<&Body> = vec![];
    let mut curves: Vec<(ObjectName, ElementName, &'static str, String)> = vec![];
    let mut objects: Vec<(ObjectName, String, &'static str)> = vec![];
    for m in &g.members {
        match m {
            Member::Body { id } => match ctx.by_id.get(id) {
                Some(b) if b.kind == BodyKind::Surface => surfaces.push(b),
                Some(b) => solids.push(b),
                None => {}
            },
            Member::Curve { geo } => {
                if let (Some(c), Some((icon, name))) = (&ctx.curves, ctx.names.get(geo)) {
                    curves.push((
                        c.clone(),
                        ElementName(format!("Geo{geo}")),
                        icon,
                        name.clone(),
                    ));
                }
            }
            Member::Dropped => {}
            Member::Object { name } => {
                if let Some(o) = d.groupable(name) {
                    objects.push((name.clone(), o.label.clone(), feature_icon(&o.kind)));
                }
            }
        }
    }
    // a folder of one kind: open until folded
    let folder = |rows: &mut Vec<Row>, kind: &str, icon: &'static str, title: &str, n: usize| {
        let key = group_folder_key(id, kind);
        let open = !d.expanded.contains(&key);
        rows.push(Row {
            depth: depth + 1,
            icon,
            label: title.to_owned(),
            object: Some(key),
            badge: Some(n.to_string()),
            expanded: Some(open),
            folder: true,
            ..Default::default()
        });
        open
    };
    let chosen = |object: &ObjectName, element: Option<&ElementName>| {
        ctx.chosen.contains(&SelectionItem {
            object: object.clone(),
            element: element.cloned(),
        })
    };
    for (kind, icon, title, bodies) in [
        ("solids", "solid", words::SOLID_BODIES.text(), &solids),
        (
            "surfaces",
            "surface",
            words::SURFACE_BODIES.text(),
            &surfaces,
        ),
    ] {
        if bodies.is_empty() || !folder(rows, kind, icon, title, bodies.len()) {
            continue;
        }
        for b in bodies {
            let all = ctx.whole_bodies.contains(&b.name);
            rows.push(Row {
                depth: depth + 2,
                icon,
                label: b.label.clone(),
                object: Some(b.name.clone()),
                selected: all,
                related: !all && ctx.picked_bodies.contains(&b.name),
                body: true,
                hidden: d.hidden.contains(&crate::part_state::body_key(&b.id)),
                ..Default::default()
            });
        }
    }
    if !curves.is_empty() && folder(rows, "curves", "spline", words::CURVES.text(), curves.len()) {
        for (object, element, icon, label) in curves {
            let hidden = crate::app_state::curves::item_of(&element).is_some_and(
                |i| matches!(i, cad_sketch::items::SketchItem::Edge { geo } if d.curve_hidden(geo)),
            );
            rows.push(Row {
                depth: depth + 2,
                icon,
                label,
                selected: chosen(&object, Some(&element)),
                object: Some(object),
                element: Some(element),
                hidden,
                member: true,
                feature_folder: None,
                in_folder: None,
                ..Default::default()
            });
        }
    }
    if !objects.is_empty()
        && folder(
            rows,
            "objects",
            "plane",
            words::REFERENCES.text(),
            objects.len(),
        )
    {
        for (name, label, icon) in objects {
            rows.push(Row {
                depth: depth + 2,
                icon,
                label,
                selected: chosen(&name, None),
                object: Some(name),
                member: true,
                feature_folder: None,
                in_folder: None,
                ..Default::default()
            });
        }
    }
}

/// Solid Bodies and Surface Bodies, each a folder with its count and its
/// bodies under it, the folder at `depth`: the Outliner's, and Freeform's
/// Features panel's in the Base's place, one way of listing them; `end`
/// is where a bar dragged over them is left. The part's own templates in
/// their folder: none where it keeps none.
fn template_rows(d: &crate::app_state::OpenDocument) -> Vec<Row> {
    use crate::app_part_templates as own;
    let list = d.part_templates();
    if list.is_empty() {
        return vec![];
    }
    let key = ObjectName::from(own::FOLDER);
    let open = d.expanded.contains(&key);
    let mut rows = vec![Row {
        depth: 1,
        icon: "part",
        label: words::TEMPLATES.text().into(),
        object: Some(key),
        expanded: Some(open),
        folder: true,
        ..Default::default()
    }];
    if open {
        rows.extend(list.iter().map(|t| Row {
            depth: 2,
            icon: "sketch-entity",
            label: t.name.clone(),
            object: Some(own::row_key(&t.uid)),
            selected: d.template_selected() == Some(t.uid.as_str()),
            ..Default::default()
        }));
    }
    rows
}

fn body_folders(d: &crate::app_state::OpenDocument, depth: u32, end: usize) -> Vec<Row> {
    let mut rows = Vec::new();
    // a face, edge or vertex picked in the view lights its body's row, as
    // a picked face lights its feature's; not while a
    // feature tool runs: its preview numbers faces afresh
    let picked = if d.feature_tool.is_some() {
        Default::default()
    } else {
        d.picked_bodies()
    };
    let chosen = d.body_rows_selected();
    let Some(part) = &d.state.part else {
        return rows;
    };
    // a body in a group is listed in its group alone, the
    // rest in the order their rows were dragged into
    let grouped = d.groups.grouped();
    let rank = d.groups.rank();
    for (kind, key, icon, title) in [
        (
            BodyKind::Solid,
            SOLID_BODIES,
            "solid",
            words::SOLID_BODIES.text(),
        ),
        (
            BodyKind::Surface,
            SURFACE_BODIES,
            "surface",
            words::SURFACE_BODIES.text(),
        ),
    ] {
        let mut bodies: Vec<&Body> = part
            .bodies_of(kind)
            .filter(|b| !grouped.contains(&cad_core::groups::Member::Body { id: b.id.clone() }))
            .collect();
        bodies.sort_by_key(|b| rank.get(&b.id).copied().unwrap_or(usize::MAX));
        if bodies.is_empty() {
            continue;
        }
        let key = ObjectName::from(key);
        let open = d.expanded.contains(&key);
        rows.push(Row {
            depth,
            icon,
            label: title.to_owned(),
            object: Some(key),
            element: None,
            selected: false,
            hovered: false,
            candidate: false,
            // how many, after the name (as the drawing's folders)
            badge: Some(bodies.len().to_string()),
            editing: false,
            sketch: false,
            rolled_back: false,
            // closed over a picked body: the folder says where it is
            related: !open && bodies.iter().any(|b| picked.contains(&b.name)),
            problem: None,
            why_open: false,
            expanded: Some(open),
            bar_below: end.into(),
            bar_above: end.into(),
            folder: true,
            body: false,
            hidden: false,
            note: None,
            struck: false,
            suppressed: false,
            suppressed_with: None,
            left_out: false,
            drags: false,
            slot_above: 0,
            slot_below: 0,
            drop_line: None,
            drop_ok: false,
            carried: false,
            group: None,
            face_finish: None,
            member: false,
            feature_folder: None,
            in_folder: None,
        });
        if !open {
            continue;
        }
        for body in bodies {
            let all = chosen.contains(&body.name);
            rows.push(Row {
                depth: depth + 1,
                icon,
                label: body.label.clone(),
                object: Some(body.name.clone()),
                element: None,
                selected: all,
                hovered: false,
                candidate: false,
                badge: None,
                editing: false,
                sketch: false,
                rolled_back: false,
                related: !all && picked.contains(&body.name),
                problem: None,
                why_open: false,
                expanded: None,
                bar_below: end.into(),
                bar_above: end.into(),
                folder: false,
                body: true,
                hidden: d.hidden.contains(&crate::part_state::body_key(&body.id)),
                note: None,
                struck: false,
                suppressed: false,
                suppressed_with: None,
                left_out: false,
                drags: false,
                slot_above: 0,
                slot_below: 0,
                drop_line: None,
                drop_ok: false,
                carried: false,
                group: None,
                face_finish: None,
                member: false,
                feature_folder: None,
                in_folder: None,
            });
        }
    }
    rows
}

/// A part's left pane as a view of its own, cached: built again only
/// when what it shows changed (`AppState::part_pane_key`), not on every
/// notify of the state, a pointer moving over the view, the view turning
/// or a sketch's cursor moving among them (it was built
/// with the whole window on each).
pub struct PartPane {
    state: Entity<AppState>,
    /// The key it was last built for.
    key: std::cell::Cell<u64>,
}

impl PartPane {
    pub fn new(state: Entity<AppState>, cx: &mut gpui::Context<Self>) -> Self {
        cx.observe(&state, |this: &mut Self, state, cx| {
            let key = state.read(cx).part_pane_key();
            if this.key.replace(key) != key {
                cx.notify();
            }
        })
        .detach();
        Self {
            state,
            key: std::cell::Cell::new(0),
        }
    }

    /// The pane as the window shows it: its last build while its key
    /// holds. One changed with no notify of the state (none seen by the
    /// observer) is built at once, not cached, that frame.
    pub fn element(this: &Entity<Self>, state: &AppState, cx: &App) -> gpui::AnyElement {
        let key = state.part_pane_key();
        if this.read(cx).key.replace(key) != key {
            return this.clone().into_any_element();
        }
        // what it names is kept while it is reused (`targets`)
        crate::targets::scope(
            this.entity_id().as_u64(),
            this.clone().cached(
                gpui::StyleRefinement::default()
                    .w(px(state.settings.left_pane))
                    .flex_none(),
            ),
        )
    }
}

impl gpui::Render for PartPane {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        // a press or a release in it can change what it shows without a
        // command (a rename begun, a menu's row lit): built again
        render(&self.state, state)
            .h_full()
            .capture_any_mouse_down(cx.listener(|_, _, _, cx| cx.notify()))
            .capture_any_mouse_up(cx.listener(|_, _, _, cx| cx.notify()))
    }
}

pub fn render(state_entity: &Entity<AppState>, state: &AppState) -> gpui::Div {
    let t = &state.theme;
    let tab = state.active().map(|d| d.left_tab).unwrap_or_default();
    let st = state_entity.clone();
    let tabs = segmented(
        "part-left-tabs",
        t,
        Tone::Pane,
        PartTab::ALL
            .iter()
            .map(|(value, label, _)| Segment::new(*value, label.text()))
            .collect(),
        Some(&tab),
        move |tab, _, cx| {
            let arg = PartTab::ALL
                .iter()
                .find(|(v, ..)| *v == tab)
                .map(|(.., arg)| *arg)
                .unwrap_or("features");
            st.update(cx, |s, cx| {
                s.run("part.left_tab", json!({ "tab": arg }));
                cx.notify();
            });
        },
    )
    .flex_1();
    let body = match tab {
        PartTab::Features => features(state_entity, state).into_any_element(),
        PartTab::Outliner => crate::part_panels::outliner(state_entity, state, true),
        PartTab::Materials => {
            crate::part_panels::materials(state_entity, state, state.looks.section)
        }
        PartTab::Variables => crate::variables_panel::pane(state_entity, state),
    };
    div()
        .w(px(state.settings.left_pane))
        .flex_none()
        .flex()
        .flex_col()
        .bg(c(t.ui.bg_surface))
        .rounded(crate::kit::radius(10.))
        .overflow_hidden()
        .child(
            div()
                .flex_none()
                .min_h(crate::kit::dense(40.))
                .px(crate::kit::dense(8.))
                .py(crate::kit::dense(6.))
                .flex()
                .items_center()
                .child(tabs),
        )
        .child(body)
}

/// Where the tree draws the rollback bar: where it is dragged to, else
/// where an edit holds the part, else where the part has it.
pub(crate) fn bar_shown(d: &crate::app_state::OpenDocument) -> BarSlot {
    d.rollback_drag
        .or_else(|| d.edit_holds().map(BarSlot::from))
        .unwrap_or_else(|| d.bar_slot())
}

/// The row the rollback bar is drawn under, with the bar at `bar`: the last
/// row of the feature it sits below (and that feature's children), or the
/// last of the planes for the very top.
///
/// A row is above the bar once the bar is at the slot under it
/// (`bar_below`). An open folder's own row is the exception: the place
/// between it and its first feature is the same slot as the place above it,
/// and that slot is outside the folder (a feature made there is not in it,
/// and the folder's rows are all rolled back). So the row is above the bar
/// only once the bar is past that slot, and the bar at it is drawn above
/// the folder. Counting the row at the slot itself drew the bar inside the
/// folder, and no place the bar was dragged to showed it above one
/// (`rollback_folder_tests`).
pub(crate) fn bar_after(rows: &[Row], bar: BarSlot) -> usize {
    rows.iter()
        .rposition(|r| {
            let imports = is_imports(r);
            let above = if (r.feature_folder.is_some() || imports) && r.expanded == Some(true) {
                r.bar_above < bar
            } else {
                r.bar_below <= bar
            };
            (!r.folder || imports) && above && (r.depth > 0 || bar == BarSlot::default())
        })
        .unwrap_or(0)
}

/// The Features tab: the feature tree and its rollback bar.
pub(crate) fn features(state_entity: &Entity<AppState>, state: &AppState) -> gpui::AnyElement {
    // a sketch entity template's tab: its sketch and its origin
    if let Some(d) = state.active().filter(|d| d.state.template) {
        return template_tree(state_entity, state, d);
    }
    let t = &state.theme;
    let picking = state
        .active()
        .is_some_and(|d| matches!(d.mode, Mode::Picking { .. }));
    let mut list = div()
        .flex_none()
        .px(crate::kit::dense(6.))
        .pb(crate::kit::dense(6.))
        .relative()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(1.));
    let d = state.active();
    let bar = d.map(bar_shown).unwrap_or_default();
    let dragging = d.is_some_and(|d| d.rollback_drag.is_some());
    // Freeform has no rollback bar
    let free = d.is_some_and(|d| d.is_free());
    let rows = rows(state);
    let bar_after = bar_after(&rows, bar);
    // Only the rows in view are built, and a screen either side
    // (`controls::rows_in_view`): a part of thousands of features, or an
    // Import of thousands of bodies opened out, built every row on every
    // render. The bar is an item after `bar_after`;
    // each item's height counts the gap after it, so a spacer and the
    // gap after it stand for the items it stands for.
    let (pane, scroll) = crate::controls::scroll_y_in("feature-tree-scroll", d.map(|d| d.id));
    let gap = crate::kit::dense_f(1.);
    let bar_item = bar_after + 1;
    let items = rows.len() + usize::from(!rows.is_empty());
    let tops = crate::controls::tops_of((0..items).map(|k| {
        if k == bar_item && free {
            // no bar drawn: no room for it
            0.
        } else if k == bar_item {
            gap + crate::kit::dense_f(14.)
        } else {
            gap + crate::kit::dense_f(28.)
        }
    }));
    // the sketch open: its row scrolled into sight once as it opens, by where it is, as it may not be built
    let editing = rows.iter().position(|r| r.editing && r.sketch);
    if let Some(d) = d
        && d.pane
            .reveal_editing(editing.map(|i| rows[i].label.as_str()))
        && let Some(i) = editing
    {
        let item = if i <= bar_after { i } else { i + 1 };
        crate::controls::reveal(&scroll, tops[item], tops[item + 1]);
    }
    // a part rebuilding as it opened: the row building
    // scrolled into sight, else the next waiting, and once it has ended the
    // first that failed; each once, so a scroll away stays
    if let Some(r) = d.and_then(|d| d.rebuild.as_ref()).filter(|r| r.shown) {
        use crate::open_rebuild::Mark;
        let mark = |row: &Row| row.object.as_ref().and_then(|o| r.mark(o.as_str()));
        let target = if r.running() {
            rows.iter()
                .position(|row| mark(row) == Some(Mark::Building))
                .or_else(|| rows.iter().position(|row| mark(row) == Some(Mark::Waiting)))
        } else {
            r.finished.as_ref().and_then(|f| {
                rows.iter().position(|row| {
                    row.object
                        .as_ref()
                        .is_some_and(|o| f.failed_objects.iter().any(|n| n == o.as_str()))
                })
            })
        };
        if let Some(i) = target
            && let Some(name) = rows[i].object.as_ref()
            && r.follow(name.as_str())
        {
            // a held rebuild: where the tree was, to go back to; one as the part opens has nowhere to go back to
            if !r.opening()
                && let Some(d) = d
                && d.pane.tree_before_rebuild.get().is_none()
            {
                d.pane
                    .tree_before_rebuild
                    .set(Some(f32::from(scroll.offset().y)));
            }
            let item = if i <= bar_after { i } else { i + 1 };
            // with a few rows after it, so what comes next shows too
            let below = (item + 4).min(tops.len() - 1);
            crate::controls::reveal(&scroll, tops[item], tops[below]);
        }
    }
    // a held rebuild ended: the tree where it was before it
    // followed the row building, unless something failed, whose row it
    // shows instead
    if let Some(d) = d
        && let Some(before) = d.pane.tree_before_rebuild.get()
    {
        let rebuild = d.rebuild.as_ref().filter(|r| !r.opening());
        let running = rebuild.is_some_and(|r| r.running());
        if !running {
            d.pane.tree_before_rebuild.set(None);
            let failed = rebuild
                .and_then(|r| r.finished.as_ref())
                .is_some_and(|f| !f.failed_objects.is_empty());
            if !failed {
                scroll.set_offset(gpui::point(scroll.offset().x, gpui::px(before)));
            }
        }
    }
    // the feature behind a click on the model: its row in
    // the middle, once
    if let Some(d) = d
        && let Some(target) = d.pane.tree_follow.borrow_mut().take()
        && let Some(i) = follow_row(d, &rows, &target)
    {
        let item = if i <= bar_after { i } else { i + 1 };
        let total = tops.last().copied().unwrap_or(0.);
        crate::controls::centre(&scroll, tops[item], tops[item + 1], total);
    }
    let (range, above, below) = crate::controls::rows_in_view(&scroll, &tops);
    if above > gap {
        list = list.child(div().flex_none().h(px(above - gap)));
    }
    // its features stay in their order where it cannot be changed here
    let looks = state.read_only().on();
    for (i, mut row) in rows.into_iter().enumerate() {
        let item = if i <= bar_after { i } else { i + 1 };
        if range.contains(&item) {
            row.drags &= !looks;
            let name = format!("tree/{}", row.label);
            // what the guide made: what to double-click
            let ring = row
                .object
                .clone()
                .filter(|_| row.element.is_none())
                .and_then(|o| state.guide_ringed(&crate::show_me::Target::Feature(o)));
            let el = row_element(state_entity, state, i, row).named(|| name);
            list = list.child(match ring {
                Some(ring) => crate::show_me_view::ringed(el, state, &ring, 6., "ring-tree")
                    .w_full()
                    .into_any_element(),
                None => el.into_any_element(),
            });
        }
        if i == bar_after && range.contains(&bar_item) && !free {
            list = list.child(crate::kit::inert(
                "rollback-bar",
                rollback_bar(state_entity, state, dragging),
                why_not_rolled(state).as_ref(),
                &state.theme,
            ));
        }
    }
    if below > gap {
        list = list.child(div().flex_none().h(px(below - gap)));
    }
    if dragging {
        list = list
            .cursor(gpui::CursorStyle::ResizeUpDown)
            .child(phantom_bar(state))
            .on_mouse_move_all(|_, phase, _, window, _| {
                if phase == gpui::DispatchPhase::Bubble {
                    window.refresh();
                }
            });
    }
    let up = state_entity.clone();
    let up_out = state_entity.clone();
    let finish = |s: &mut AppState, cx: &mut gpui::Context<AppState>| {
        if let Some(slot) = s.rollback_drag_end() {
            s.run("feature.rollback_to", slot.args());
            cx.notify();
        }
    };
    list = list
        .on_mouse_up(gpui::MouseButton::Left, move |_, _, cx| {
            up.update(cx, |s, cx| {
                finish(s, cx);
                // a carried row let go between rows lands where its line
                // showed (on a row, its drop took it already)
                if s.active().is_some_and(|d| d.reorder_drag.is_some()) {
                    drop_carried(s, cx);
                }
            });
        })
        .on_mouse_up_out(gpui::MouseButton::Left, move |_, _, cx| {
            up_out.update(cx, |s, cx| {
                finish(s, cx);
                // let go off the tree: it stays where it was
                if let Some(d) = s.active_mut()
                    && d.reorder_drag.take().is_some()
                {
                    cx.notify();
                }
            });
        });
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        // a long part's tree scrolls; the
        // bar's drag follows the rows under the mouse, wherever they are
        .child(crate::controls::with_thumb(
            pane.flex_1().min_h_0().child(list),
            scroll,
            true,
            t,
        ))
        // Only while picking a plane does the tree need saying how to use.
        .children(picking.then(|| {
            div()
                .flex_none()
                .px(crate::kit::dense(14.))
                .py(crate::kit::dense(10.))
                .text_size(px(11.))
                .text_color(c(t.ui.text_faint))
                .child(words::PICK_A_PLANE_HERE_OR_IN.text())
        }))
        .into_any_element()
}

/// What a click on the model asks the Features tree to scroll to its
/// middle, an assembly's tree alike, when Settings has it follow the view: `named`,
/// what a double-click opened (a feature, a sketch). The tree takes it as it
/// is next drawn; nothing scrolls from a click on a row.
pub(crate) fn follow_view(s: &mut AppState, named: Option<ObjectName>) {
    if !s.settings.tree_follows_view {
        return;
    }
    let Some(d) = s.active() else { return };
    if (d.state.part.is_none() && d.state.assembly.is_none()) || d.is_free() {
        return;
    }
    let Some(target) = named else { return };
    *d.pane.tree_follow.borrow_mut() = Some(target);
    s.pane_gen = s.pane_gen.wrapping_add(1);
}

/// [`follow_view`] for a single click on the model: the feature that made
/// the face, edge or vertex it picked (`element` of `object`), else the
/// sketch, plane or other object of the tree it picked; nothing while a
/// sketch or a tool is open, whose picks are its own.
pub(crate) fn follow_pick(s: &mut AppState, object: &ObjectName, element: Option<&str>) {
    let Some(d) = s.active() else { return };
    if d.session().is_some() || d.feature_tool.is_some() {
        return;
    }
    // a component is what a click in an assembly takes
    if let Some(a) = &d.state.assembly {
        let target = a.component(object).map(|c| c.name.clone());
        follow_view(s, target);
        return;
    }
    let made = element.and_then(|e| {
        let key = (object.clone(), ElementName(e.to_owned()));
        d.face_makers
            .get(&key)
            .or_else(|| d.edge_makers.get(&key))
            .cloned()
    });
    let target = made.or_else(|| {
        (d.state.objects.contains_key(object) && d.body_by_name(object).is_none())
            .then(|| object.clone())
    });
    follow_view(s, target);
}

/// The row of the tree that stands for `target`: its own,
/// else that of the feature it went into, folded.
fn follow_row(
    d: &crate::app_state::OpenDocument,
    rows: &[Row],
    target: &ObjectName,
) -> Option<usize> {
    let row_of = |name: &ObjectName| {
        rows.iter()
            .position(|r| r.object.as_ref() == Some(name) && r.element.is_none() && !r.folder)
    };
    let top = d.top_row(target)?;
    row_of(target).or_else(|| row_of(&top)).or_else(|| {
        // in a folder closed: the folder's row
        let folder = d.folder_holding(&top)?;
        rows.iter().position(|r| r.feature_folder == Some(folder))
    })
}

/// A sketch entity template's tree: the template, and its origin, the
/// point it is placed by. A click on the template opens its sketch,
/// should it not be open.
fn template_tree(
    state_entity: &Entity<AppState>,
    state: &AppState,
    d: &crate::app_state::OpenDocument,
) -> gpui::AnyElement {
    let t = &state.theme;
    let row = |icon: &'static str, color, label: String, strong: bool| {
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .h(crate::kit::dense(28.))
            .px(crate::kit::dense(8.))
            .min_w_0()
            .text_size(px(13.))
            .text_color(c(if strong { t.ui.text_strong } else { t.ui.text }))
            .child(ic(icon, 14., color))
            .child(div().min_w_0().truncate().child(label))
    };
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .px(crate::kit::dense(6.))
        .pb(crate::kit::dense(6.))
        .child(
            div()
                .px(crate::kit::dense(8.))
                .py(crate::kit::dense(6.))
                .child(crate::kit::heading(t, words::TEMPLATE.text())),
        )
        .child({
            let el = row("sketch-entity", t.ui.accent, d.state.label.clone(), true)
                .id("template-row")
                .rounded(crate::kit::radius(6.));
            match d.template_sketch().filter(|_| d.session().is_none()) {
                Some(sketch) => {
                    let st = state_entity.clone();
                    el.hover(|s| s.bg(c(t.ui.bg_hover)))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                s.run("sketch.edit", json!({ "sketch": sketch.to_string() }));
                                cx.notify();
                            });
                        })
                        .into_any_element()
                }
                None => el.into_any_element(),
            }
        })
        .child(row(
            "origin",
            t.ui.text_muted,
            words::ORIGIN_THE_POINT_IT_IS_PLACED.text().into(),
            false,
        ))
        // one a part keeps: which part
        .children(d.template_of.as_ref().and_then(|of| {
            let part = state.doc(of.doc)?;
            let n = part.part_template(&of.uid).map_or(0, |t| t.uses);
            Some(
                div()
                    .child(
                        div()
                            .px(crate::kit::dense(8.))
                            .py(crate::kit::dense(6.))
                            .child(crate::kit::heading(t, words::KEPT_IN.text())),
                    )
                    .child(
                        row("part", t.ui.text_muted, part.state.label.clone(), false)
                            .child(div().flex_1())
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.5))
                                    .text_color(c(t.ui.text_faint))
                                    .child(crate::app_part_templates::uses(n)),
                            ),
                    ),
            )
        }))
        .into_any_element()
}

/// A feature's row being dragged to another place in the tree: gpui carries it, the state says where it would land
/// (`AppState::reorder_drag_to`).
#[derive(Clone, Debug)]
pub struct CarriedRow {
    pub feature: ObjectName,
    /// A folder's row carried: its rows go together.
    pub folder: Option<cad_core::folders::FolderId>,
    pub label: String,
}

/// A carried row let go over the tree: the move it makes, where it was
/// shown landing (refused there, the status bar says why).
fn drop_carried(s: &mut AppState, cx: &mut gpui::Context<AppState>) {
    if let Some(args) = s.reorder_drag_end() {
        s.run("feature.move", args);
    }
    cx.notify();
}

/// Why the rollback bar stays where it is, if it does: the part cannot be
/// changed here.
fn why_not_rolled(state: &AppState) -> Option<gpui::SharedString> {
    state
        .read_only()
        .refuses("feature.set_tip")
        .map(|why| why.to_string().into())
}

/// The rollback bar: drag it between features.
fn rollback_bar(
    state_entity: &Entity<AppState>,
    state: &AppState,
    dragging: bool,
) -> impl IntoElement {
    let t = &state.theme;
    let st = state_entity.clone();
    div()
        .id("rollback-bar")
        .h(crate::kit::dense(14.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .px(crate::kit::dense(6.))
        .cursor(gpui::CursorStyle::ResizeUpDown)
        .child(ic("grip", 12., t.ui.rollback_bar))
        .child(
            div()
                .flex_1()
                .h(px(if dragging { 4. } else { 3. }))
                .rounded(crate::kit::radius(2.))
                .bg(c(t.ui.rollback_bar)),
        )
        .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            st.update(cx, |s, cx| {
                s.rollback_drag_begin();
                cx.notify();
            });
        })
        .named(|| "tree/rollback".into())
}

/// While the bar is dragged, its ghost sits exactly under the pointer, so
/// the drag shows it is held even between the slots the bar snaps to. Painted
/// at the pointer's position each frame, kept inside the list.
fn phantom_bar(state: &AppState) -> impl IntoElement {
    let color = c(state.theme.ui.rollback_phantom);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            // the same span as the real bar's line: list and bar padding,
            // then the grip and its gap
            let left = bounds.origin.x + px(6. + 6. + 12. + 6.);
            let right = bounds.origin.x + bounds.size.width - px(6. + 6.);
            let top = bounds.origin.y + px(1.5);
            let bottom = bounds.origin.y + bounds.size.height - px(1.5);
            // not `clamp`, which panics where a list too short for the bar
            // has its top past its bottom
            let y = window.mouse_position().y.max(top).min(bottom);
            window.paint_quad(
                fill(
                    Bounds::from_corners(point(left, y - px(1.5)), point(right, y + px(1.5))),
                    color,
                )
                .corner_radii(px(2.)),
            );
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The triangle on a row that did not build: its tooltip says why in a
/// few words, a click opens what went wrong and how to fix it beside the
/// row.
fn why_button(
    state_entity: &Entity<AppState>,
    state: &AppState,
    index: usize,
    row: &Row,
    problem: &Problem,
    object: ObjectName,
) -> impl IntoElement {
    let t = &state.theme;
    // A failed feature is red; a sketch's problem is the warning colour,
    // red goes on the feature that uses it.
    let color = if row.sketch { t.ui.warning } else { t.ui.error };
    let tip = if row.sketch {
        words::label_has_a_problem_summary(&row.label, problem.summary.clone()).to_string()
    } else {
        words::label_failed_summary(&row.label, problem.summary.clone()).to_string()
    };
    let theme = t.clone();
    let st = state_entity.clone();
    let clicked = object.clone();
    let mut button = div()
        .id(("tree-why", index))
        .relative()
        .size(crate::kit::dense(22.))
        .mr(px(-4.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(5.))
        .hover(move |s| s.bg(c(color.with_alpha(0.16))))
        .child(ic("alert", 14., color))
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            command(
                &st,
                "feature.why",
                json!({ "feature": clicked.to_string() }),
            )(event, window, cx);
        });
    if row.why_open {
        button = button.bg(c(color.with_alpha(0.22))).child(
            div().absolute().top_0().right_0().child(deferred(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .offset(point(px(14.), px(-8.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(why_card(state_entity, state, row, problem, object)),
            )),
        );
    }
    button
}

/// What went wrong and how to fix it: one sentence and the fixes.
fn why_card(
    state_entity: &Entity<AppState>,
    state: &AppState,
    row: &Row,
    problem: &Problem,
    object: ObjectName,
) -> impl IntoElement {
    let t = &state.theme;
    let color = if row.sketch { t.ui.warning } else { t.ui.error };
    let title = if row.sketch {
        words::label_has_a_problem(&row.label).to_string()
    } else {
        words::label_failed(&row.label).to_string()
    };
    let d = state.active();
    // only looked at where it cannot be changed here
    let looks = state.read_only().on();
    let opens = |label: &str| match looks {
        true => words::view_label(&label).to_string(),
        false => words::edit_label(&label).to_string(),
    };
    let sketch = d.and_then(|d| {
        d.state
            .part
            .iter()
            .flat_map(|b| &b.features)
            .find(|f| f.name == object)
            .and_then(|f| f.children.first().cloned())
    });
    let button = |id: &'static str, label: String, key: Option<&'static str>, primary: bool| {
        let mut b = div()
            .id(id)
            .h(crate::kit::dense(28.))
            .px(crate::kit::dense(10.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(6.))
            .rounded(crate::kit::radius(7.))
            .text_size(px(12.))
            .grows_to_text()
            .bg(c(if primary {
                t.ui.accent
            } else {
                t.ui.bg_selected
            }))
            .text_color(c(if primary { t.ui.accent_fg } else { t.ui.text }))
            .child(label);
        if let Some(key) = key {
            b = b.child(
                div()
                    .font_family(crate::assets::MONO)
                    .text_size(px(10.5))
                    .opacity(0.7)
                    .child(key),
            );
        }
        b
    };
    let mut buttons = div().flex().flex_wrap().gap(crate::kit::dense(8.));
    // A sketch's problem is fixed in the sketch, also from the feature
    // that failed because of it.
    let fix_sketch = if row.sketch {
        Some(object.clone())
    } else if [
        cad_words::features::lib::EMPTY_SKETCH,
        cad_words::features::sketch::INVALID_SKETCH,
        cad_words::features::surface::TWO_SKETCHES,
        cad_words::features::sweep::OWN_SKETCH,
    ]
    .into_iter()
    .any(|m| problem.summary.is(m))
    {
        sketch
    } else {
        None
    };
    if let Some(fix) = problem.fix.clone().filter(|_| !row.sketch) {
        // another feature's edit fixes it (an Import that unticked the
        // body it used): that first, then its own
        let label = d.map(|d| d.label_of(&fix)).unwrap_or_default();
        buttons = buttons
            .child(
                button("why-edit-fix", opens(&label), None, true).on_click(command(
                    state_entity,
                    "feature.edit",
                    json!({ "feature": fix.to_string() }),
                )),
            )
            .child(
                button("why-edit", opens(&row.label), Some("\u{21b5}"), false).on_click(command(
                    state_entity,
                    "feature.edit",
                    json!({ "feature": object.to_string() }),
                )),
            );
    } else if let Some(target) = fix_sketch {
        let label = d.map(|d| d.label_of(&target)).unwrap_or_default();
        buttons = buttons.child(
            button("why-edit-sketch", opens(&label), None, true).on_click(command(
                state_entity,
                "sketch.edit",
                json!({ "sketch": target.to_string() }),
            )),
        );
    } else {
        buttons = buttons.child(
            button("why-edit", opens(&row.label), Some("\u{21b5}"), true).on_click(command(
                state_entity,
                "feature.edit",
                json!({ "feature": object.to_string() }),
            )),
        );
    }
    if !row.sketch && problem.fix.is_none() && !looks {
        buttons =
            buttons.child(
                // Before the failed feature: see the part as it was, then edit
                // what broke it. Roll Back as everywhere.
                button("why-roll-back", words::ROLL_BACK.text().into(), None, false).on_click(
                    command(state_entity, "feature.rollback_to", row.bar_above.args()),
                ),
            );
    }
    div()
        .id("why-card")
        .w(crate::kit::dense(300.))
        .p(crate::kit::dense(14.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(10.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 10., 32.))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(ic("alert", 16., color))
                .child(
                    div()
                        .min_w_0()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.5))
                        .text_color(c(t.ui.text_strong))
                        .child(title),
                ),
        )
        .child(
            div()
                .text_size(px(12.5))
                .line_height(px(18.))
                .text_color(c(t.ui.text))
                .child(problem.message.to_string()),
        )
        .children(details(state_entity, state, problem))
        .child(buttons)
}

/// What the engine itself said, behind a disclosure under the sentence: for a bug report or a search, not for every look.
fn details(
    state_entity: &Entity<AppState>,
    state: &AppState,
    problem: &Problem,
) -> Option<impl IntoElement> {
    let open = state.active().is_some_and(|d| d.why_details);
    engine_details(
        state_entity,
        &state.theme,
        "why-details",
        open,
        &problem.detail,
    )
}

/// The Details disclosure every failure has: the tree's card, a tool's panel, the sketch's
/// status. Closed, a "Details" toggle; open, the engine's own words in
/// a well. `feature.why_details` opens and closes it, one setting for
/// whichever failure shows. Nothing when the engine said nothing.
pub(crate) fn engine_details(
    state_entity: &Entity<AppState>,
    t: &cad_theme::Theme,
    id: &'static str,
    open: bool,
    text: &str,
) -> Option<gpui::Div> {
    if text.trim().is_empty() {
        return None;
    }
    let toggle = div()
        .id(id)
        .flex()
        .items_center()
        .gap(crate::kit::dense(4.))
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .cursor_pointer()
        .hover(|s| s.text_color(c(t.ui.text)))
        .child(ic(
            if open {
                "chevron-down"
            } else {
                "chevron-right"
            },
            12.,
            t.ui.text_muted,
        ))
        .child(words::DETAILS.text())
        .on_click(command(state_entity, "feature.why_details", json!({})));
    let text = text.trim().to_owned();
    Some(
        div()
            .flex()
            .flex_col()
            .gap(crate::kit::dense(6.))
            .child(toggle)
            .children(open.then(|| {
                div()
                    .min_w_0()
                    .px(crate::kit::dense(8.))
                    .py(crate::kit::dense(6.))
                    .rounded(crate::kit::radius(6.))
                    .bg(c(t.ui.bg_base))
                    .font_family(crate::assets::MONO)
                    .text_size(px(11.))
                    .line_height(px(16.))
                    .text_color(c(t.ui.text))
                    .child(text)
            })),
    )
}

fn row_element(
    state_entity: &Entity<AppState>,
    state: &AppState,
    index: usize,
    row: Row,
) -> impl IntoElement {
    let t = &state.theme;
    let toggle_state = state_entity.clone();
    // A row whose feature made the picked face takes the accent, the
    // colour the face is lit in.
    let bg = if row.selected {
        Some(t.ui.bg_selected)
    } else if row.related {
        Some(t.ui.accent_bg)
    } else if row.hovered {
        Some(t.ui.bg_hover)
    } else {
        None
    };
    // a sketch or plane used from another part, in the colour the view has it
    let copied = state
        .active()
        .zip(row.object.as_ref())
        .is_some_and(|(d, o)| crate::app_state::interface::copy_of(d, o).is_some());
    let icon_color = if row.candidate {
        t.cad.edge_preselected
    } else if row.problem.is_some() && !row.sketch {
        t.ui.error
    } else if row.related {
        t.ui.accent
    } else if row.rolled_back || row.hidden || row.suppressed {
        t.ui.text_faint
    } else if copied || is_imports(&row) {
        t.cad.interface
    } else {
        t.ui.text_muted
    };
    // by what the row shows: a row's hover follows its object when rows
    // move under a still pointer, as after an undo; a
    // curve's row by its curve too, or every row of the Curves shares one
    // hover state and the pointer on one flips it each frame
    let id = match (&row.object, &row.element) {
        (Some(object), Some(element)) => {
            ElementId::Name(format!("tree-row:{object}:{element}").into())
        }
        (Some(object), None) => ElementId::Name(format!("tree-row:{object}").into()),
        (None, _) => ElementId::named_usize("tree-row", index),
    };
    let mut el = div()
        .id(id)
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .w_full()
        .h(crate::kit::dense(28.))
        .pl(crate::kit::dense(6. + row.depth as f32 * 16.))
        .pr(crate::kit::dense(8.))
        .rounded(crate::kit::radius(6.))
        .text_size(px(13.))
        .text_color(c(if row.rolled_back || row.hidden || row.suppressed {
            t.ui.text_faint
        } else if row.selected {
            t.ui.text_strong
        } else {
            t.ui.text
        }))
        .border_1()
        .border_color(c(if row.candidate {
            t.cad.edge_preselected
        } else {
            cad_theme::Rgba::default()
        }));
    if let Some(bg) = bg {
        el = el.bg(c(bg));
    } else {
        el = el.hover(|s| s.bg(c(t.ui.bg_hover)));
    }
    let mut chevron = div()
        .id(("tree-chevron", index))
        .w(crate::kit::dense(12.))
        .flex_none()
        .flex();
    if row.depth == 0 {
        chevron = chevron.child(ic("chevron-down", 12., t.ui.text_faint));
    } else if let (Some(open), Some(object)) = (row.expanded, row.object.clone()) {
        chevron = chevron
            .child(ic(
                if open {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                12.,
                t.ui.text_faint,
            ))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |event, window, cx| {
                cx.stop_propagation();
                command(
                    &toggle_state,
                    "tree.toggle",
                    json!({ "object": object.to_string() }),
                )(event, window, cx);
            });
    }
    let drag_state = state_entity.clone();
    let (above, below) = (row.bar_above, row.bar_below);
    el = el.on_mouse_move_all(move |event, phase, hitbox, _, cx| {
        if phase != gpui::DispatchPhase::Bubble || !hitbox.bounds.contains(&event.position) {
            return;
        }
        let upper = event.position.y < hitbox.bounds.center().y;
        drag_state.update(cx, |s, cx| {
            if s.rollback_drag_to(if upper { above } else { below }) {
                cx.notify();
            }
        });
    });
    // a feature's row carried over this one: it would land
    // on the side of the row's middle the pointer is on, and lands there
    // when let go
    let carry_state = state_entity.clone();
    let (slot_above, slot_below) = (row.slot_above, row.slot_below);
    // the folder it would land in: one whose rows it is over;
    // a folder's own row, its lower half
    let (into_above, into_below) = match (row.feature_folder, row.in_folder) {
        (Some(f), _) => (None, Some(f)),
        (None, f) => (f, f),
    };
    el = el
        .on_drag_move::<CarriedRow>(move |ev, _, cx| {
            if !ev.bounds.contains(&ev.event.position) {
                return;
            }
            let upper = ev.event.position.y < ev.bounds.center().y;
            carry_state.update(cx, |s, cx| {
                let (slot, into) = if upper {
                    (slot_above, into_above)
                } else {
                    (slot_below, into_below)
                };
                if s.reorder_drag_to(slot, into) {
                    cx.notify();
                }
            });
        })
        .on_drop::<CarriedRow>({
            let st = state_entity.clone();
            move |_, _, cx| st.update(cx, |s, cx| drop_carried(s, cx))
        });
    if row.drags
        && let Some(feature) = row.object.clone()
    {
        let st = state_entity.clone();
        let theme = t.clone();
        el = el.on_drag(
            CarriedRow {
                feature,
                folder: row.feature_folder,
                label: row.label.clone(),
            },
            move |d, _, _, cx| {
                let feature = d.feature.clone();
                let folder = d.folder;
                st.update(cx, |s, cx| {
                    match folder {
                        Some(id) => s.reorder_folder_begin(id),
                        None => s.reorder_drag_begin(feature),
                    }
                    cx.notify();
                });
                let label = d.label.clone();
                let theme = theme.clone();
                gpui::AppContext::new(cx, move |_| {
                    crate::drawing_panels::StyleDragGhost::new(label, &theme)
                })
            },
        );
    }
    // where a carried row would land: a line at this row's top or bottom
    if let Some(top) = row.drop_line {
        let line = div()
            .absolute()
            .left_0()
            .right_0()
            .h(crate::kit::dense(2.))
            .rounded(crate::kit::radius(1.))
            .bg(c(if row.drop_ok { t.ui.accent } else { t.ui.error }));
        el = el
            .relative()
            .child(if top { line.top_0() } else { line.bottom_0() });
    }
    if row.carried {
        // the row fades while it is carried, as the drawing's outliner's
        el = el.opacity(0.4);
    }
    // F2: the name typed in its row, a body's as the Outliner's
    let renaming = row.object.as_ref().and_then(|o| {
        let d = state.active()?;
        let target = match d.body_by_name(o).filter(|_| row.body) {
            // a group's
            _ if row.group.is_some() => {
                crate::part_state::PartField::GroupName(row.group.unwrap_or_default())
            }
            // a folder's
            _ if row.feature_folder.is_some() => {
                crate::part_state::PartField::FolderName(row.feature_folder.unwrap_or_default())
            }
            Some(b) => crate::part_state::PartField::BodyName(b.id.clone()),
            None if crate::app_part_templates::of_row(o).is_some() => {
                let uid = crate::app_part_templates::of_row(o).unwrap_or_default();
                crate::part_state::PartField::TemplateName(uid.to_owned())
            }
            None => crate::part_state::PartField::FeatureName(o.clone()),
        };
        crate::part_panels::rename_field(state_entity, t, d, &target)
    });
    let fold = format!("tree/{}/fold", row.label);
    el = el
        .child(chevron.named(|| fold))
        .child(ic(row.icon, 16., icon_color))
        .child(match renaming {
            Some(field) => field,
            None => {
                let mut label = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(6.))
                    .overflow_hidden()
                    // the note after the name keeps its words; the name gives way
                    .grows_to_text();
                let text = div().min_w_0().truncate().child(row.label.clone());
                label = label.child(if row.struck || row.suppressed {
                    text.line_through()
                } else {
                    text
                });
                if let Some(note) = row.note {
                    label = label.child(
                        div()
                            .flex_none()
                            .text_size(px(11.5))
                            .text_color(c(t.ui.text_muted))
                            .child(note),
                    );
                }
                label.into_any_element()
            }
        });
    if let Some(badge) = row.badge.clone() {
        el = el.child(
            div()
                .font_family(crate::assets::MONO)
                .text_size(px(10.5))
                .line_height(px(15.))
                .px(crate::kit::dense(5.))
                .rounded(crate::kit::radius(3.))
                .border_1()
                .border_color(c(t.ui.border_strong))
                .text_color(c(t.ui.text_muted))
                .child(badge),
        );
    }
    if row.editing {
        el = el.child(ic("edit", 15., t.ui.accent));
    }
    // suppressed: a mark saying so, and with what; with configurations,
    // in which (Suppress is the configuration showing's)
    if row.suppressed {
        let showing = state
            .active()
            .filter(|d| d.many_configurations())
            .and_then(|d| d.configuration_showing())
            .map(|c| words::in_name(&c.name).to_string())
            .unwrap_or_default();
        let tip = match &row.suppressed_with {
            Some(with) => words::suppressed_showing_with_with(&showing, &with).to_string(),
            None => words::suppressed_showing(&showing).to_string(),
        };
        let theme = t.clone();
        el = el.child(
            div()
                .id(("tree-suppressed", index))
                .flex_none()
                .flex()
                .items_center()
                .child(ic("ban", 14., t.ui.text_faint))
                .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx)),
        );
    }
    // the part's state and lock in the PDM
    if row.depth == 0 {
        el = el.children(crate::pdm_doc_views::tree_mark(state_entity, state));
    }
    // a part rebuilding as it opened: each object it builds says
    // whether it waits, builds or is built
    if let Some(mark) = row
        .object
        .as_ref()
        .and_then(|o| state.open_rebuild_shown()?.mark(o.as_str()))
    {
        use crate::open_rebuild::Mark;
        el = el.child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .pr(px(2.))
                .child(match mark {
                    Mark::Built => ic("check", 13., t.ui.success).into_any_element(),
                    Mark::Building if state.hold_still() => {
                        ic("spinner", 13., t.ui.accent).into_any_element()
                    }
                    Mark::Building => {
                        crate::kit::spinner(("tree-rebuilding", index), 13., t.ui.accent)
                    }
                    Mark::Waiting => div()
                        .size(px(9.))
                        .mx(px(2.))
                        .rounded_full()
                        .border_1()
                        .border_color(c(t.ui.text_faint))
                        .into_any_element(),
                }),
        );
    }
    if let (Some(problem), Some(object)) = (row.problem.clone(), row.object.clone()) {
        el = el.child(why_button(
            state_entity,
            state,
            index,
            &row,
            &problem,
            object,
        ));
    }
    // a group's row: a click selects the group alone, so F2
    // renames it, two rename it, a right-click offers its
    // menu (Select All selects what it holds); its chevron opens it
    if let Some(group) = row.group {
        let st = state_entity.clone();
        let menu_state = state_entity.clone();
        return el
            .on_mouse_down(gpui::MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                let at = (f32::from(event.position.x), f32::from(event.position.y));
                menu_state.update(cx, |s, cx| {
                    s.open_group_menu(group, at);
                    cx.notify();
                });
            })
            .on_click(move |event, window, cx| {
                if event.click_count() >= 2 {
                    command(&st, "group.rename", json!({ "group": group }))(event, window, cx);
                    return;
                }
                command(&st, "group.select_row", json!({ "group": group }))(event, window, cx);
            });
    }
    // a folder's row in the Features tree: a click selects
    // the folder alone, so F2 renames it, two name it, a
    // right-click offers its menu (Select All selects what it holds); its
    // chevron opens it
    if let Some(folder) = row.feature_folder {
        let st = state_entity.clone();
        let menu_state = state_entity.clone();
        return el
            .on_mouse_down(gpui::MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                let at = (f32::from(event.position.x), f32::from(event.position.y));
                menu_state.update(cx, |s, cx| {
                    s.open_folder_menu(folder, at);
                    cx.notify();
                });
            })
            .on_click(move |event, window, cx| {
                if event.click_count() >= 2 {
                    command(&st, "tree.rename_folder", json!({ "folder": folder }))(
                        event, window, cx,
                    );
                    return;
                }
                command(&st, "tree.select_folder", json!({ "folder": folder }))(event, window, cx);
            });
    }
    // one of the part's own templates: a click selects its
    // row, so F2 renames it, a right-click offers its menu
    if let Some(uid) = row
        .object
        .as_ref()
        .and_then(crate::app_part_templates::of_row)
    {
        let n = state
            .active()
            .and_then(|d| d.part_template(uid))
            .map_or(0, |t| t.uses);
        let (st, menu_state) = (state_entity.clone(), state_entity.clone());
        let (uid, menu_uid) = (uid.to_owned(), uid.to_owned());
        return el
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_faint))
                    .child(crate::app_part_templates::uses(n)),
            )
            .on_mouse_down(gpui::MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                let at = (f32::from(event.position.x), f32::from(event.position.y));
                menu_state.update(cx, |s, cx| {
                    s.open_part_template_menu(menu_uid.clone(), at);
                    cx.notify();
                });
            })
            .on_click(move |event, window, cx| {
                // two clicks edit it, as a sketch's row
                let id = match event.click_count() {
                    1 => "part_template.select",
                    _ => "part_template.edit",
                };
                command(&st, id, json!({ "uid": uid }))(event, window, cx);
            });
    }
    if row.folder {
        let st = state_entity.clone();
        let key = row
            .object
            .clone()
            .map(|o| o.to_string())
            .unwrap_or_default();
        return el.on_click(move |event, window, cx| {
            command(&st, "tree.toggle", json!({ "object": key }))(event, window, cx);
        });
    }
    if row.body {
        let st = state_entity.clone();
        let body = row
            .object
            .clone()
            .map(|o| o.to_string())
            .unwrap_or_default();
        // a body's row (an Import's, Freeform's) as its Outliner row: its marks after the name, its eye on hover,
        // kept while it is hidden, and two clicks rename it
        let found = state
            .active()
            .and_then(|d| Some((d, d.body_by_name(row.object.as_ref()?)?)));
        let mut renames = None;
        if let Some((d, b)) = found {
            let key = format!("tree-body-{}", b.id);
            let hidden = d.hidden.contains(&crate::part_state::body_key(&b.id));
            let marks =
                crate::part_panels::body_marks(state_entity, state, d, &d.library(), b, &key);
            let eye = crate::part_panels::body_eye(state_entity, t, &key, b, hidden);
            let group = gpui::SharedString::from(key);
            let eye = div().flex_none().child(eye);
            el = el.group(group.clone()).children(marks).child(if hidden {
                eye
            } else {
                eye.invisible().group_hover(group, |s| s.visible())
            });
            renames = Some(b.id.to_string());
        }
        // An Import's body: the menu its Outliner row has (Rename, View,
        // Hide or Show, Delete Body), the same body.
        let menu_state = state_entity.clone();
        let menu_body = row.object.clone();
        return el
            .on_mouse_down(gpui::MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                let at = (f32::from(event.position.x), f32::from(event.position.y));
                menu_state.update(cx, |s, cx| {
                    let id = menu_body
                        .as_ref()
                        .and_then(|n| s.active()?.body_by_name(n))
                        .map(|b| b.id.clone());
                    if let Some(id) = id {
                        s.open_body_menu(id, at);
                        cx.notify();
                    }
                });
            })
            .on_click(move |event, window, cx| {
                if event.click_count() >= 2
                    && let Some(id) = renames.clone()
                {
                    // or edits how a tool made it
                    let twice = crate::app_state::edit_note::double_click(
                        st.read(cx).active(),
                        &id.as_str().into(),
                    );
                    command(&st, twice, json!({ "body": id }))(event, window, cx);
                    return;
                }
                let extend = event.modifiers().shift || crate::shell::primary(event.modifiers());
                command(
                    &st,
                    "selection.body",
                    json!({ "body": body, "extend": extend }),
                )(event, window, cx);
            });
    }
    if let Some(object) = row.object.clone() {
        let hover_state = state_entity.clone();
        let hovered_object = object.clone();
        el = el.on_hover(move |hovering: &bool, _: &mut Window, cx: &mut App| {
            hover_state.update(cx, |s, cx| {
                // Planes, sketches and features pre-select in the view: a
                // plane or a sketch lights (a sketch through the model), a
                // feature shows its sketches faded, as it was made; an axis or a point, the origin too,
                // lights as hovered there; leave other hovers alone.
                let shows = s.active().is_some_and(|d| {
                    d.plane_of(&hovered_object).is_some()
                        || d.is_sketch(&hovered_object)
                        || crate::refgeom_view::is_axis(d, &hovered_object)
                        || crate::refgeom_view::is_point(d, &hovered_object)
                        || d.state
                            .part
                            .as_ref()
                            .is_some_and(|p| p.features.iter().any(|f| f.name == hovered_object))
                });
                let changed = if !shows {
                    false
                } else if *hovering {
                    s.set_hover(Some(hovered_object.clone()))
                } else {
                    s.leave_hover(&hovered_object)
                };
                if changed {
                    cx.notify();
                }
            });
        });
        let menu_state = state_entity.clone();
        let menu_object = object.clone();
        // a curve of the Curves: its own menu, never the Curves' whole
        let menu_element = row.element.clone();
        el = el.on_mouse_down(gpui::MouseButton::Right, move |event, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(event.position.x), f32::from(event.position.y));
            menu_state.update(cx, |s, cx| {
                match &menu_element {
                    // a curve of the Curves, or a group's face, edge or
                    // vertex
                    Some(e) => s.open_element_menu(menu_object.clone(), e.clone(), at),
                    None => s.open_tree_menu(menu_object.clone(), at),
                }
                cx.notify();
            });
        });
        let click_state = state_entity.clone();
        let is_sketch = row.sketch;
        // the Base has nothing to edit, and Freeform no sketch to open nor
        // feature: a double-click selects as a click does
        let plain = state.active().is_some_and(|d| {
            d.is_free() || d.state.part.as_ref().and_then(|p| p.base.as_ref()) == Some(&object)
        });
        let is_feature = (row.bar_below > BarSlot::default() || row.sketch) && !plain;
        let name = object.to_string();
        // a curve of the Curves: that curve
        let element = row.element.as_ref().map(|e| e.as_str().to_owned());
        el = el.on_click(move |event, window, cx| {
            if is_feature && event.click_count() >= 2 {
                // A sketch opens for sketching, a feature its tool; with a
                // tool or sketch open a double-click is no choice of a tool
                // and is refused, as it was (`make_way_for`)
                let (id, key) = if is_sketch {
                    ("sketch.edit", "sketch")
                } else {
                    ("feature.edit", "feature")
                };
                command(&click_state, id, json!({ key: name, "implicit": true }))(
                    event, window, cx,
                );
            } else {
                // Cmd adds or takes one; Shift every row from the last
                // clicked to this one, adding one while a
                // tool takes picks
                let m = event.modifiers();
                let args = match &element {
                    Some(e) => {
                        json!({ "object": name, "element": e, "extend": m.shift || crate::shell::primary(m) })
                    }
                    None => {
                        let c = crate::shell::row_click(m);
                        json!({ "object": name, "extend": c.extends(), "range": c.ranges() })
                    }
                };
                command(&click_state, "selection.set", args)(event, window, cx);
            }
        });
    } else {
        el = el.on_click(command(state_entity, "selection.set", json!({})));
    }
    el
}

/// The tree icon for a feature kind.
pub(crate) fn feature_icon(kind: &FeatureKind) -> &'static str {
    match kind {
        FeatureKind::Sketch => "sketch",
        FeatureKind::CutExtrude => "cut",
        // a cut drawn as its boss is, what it takes away dashed
        FeatureKind::CutRevolve => "cut-revolve",
        FeatureKind::Fillet => "fillet",
        FeatureKind::Chamfer => "chamfer",
        FeatureKind::Loft => "loft",
        FeatureKind::CutLoft => "cut-loft",
        // a surface tool drawn as its solid one is, in the surfaces'
        // colour
        FeatureKind::SurfaceLoft => "surface-loft",
        FeatureKind::SurfaceExtrude => "surface",
        FeatureKind::Boundary => "boundary",
        FeatureKind::Fill => "fill-surface",
        FeatureKind::VelarFill => "velar",
        FeatureKind::Knit => "knit",
        FeatureKind::Plane => "plane",
        FeatureKind::Revolve => "revolve",
        FeatureKind::SurfaceRevolve => "surface-revolve",
        FeatureKind::Shell => "shell",
        FeatureKind::Hole => "hole",
        FeatureKind::LinearPattern => "linear-pattern",
        FeatureKind::CircularPattern => "circular-pattern",
        FeatureKind::Mirror => "mirror",
        FeatureKind::Sweep => "sweep",
        FeatureKind::SurfaceSweep => "surface-sweep",
        FeatureKind::CutSweep => "cut-sweep",
        FeatureKind::Draft => "draft",
        FeatureKind::Combine => "combine",
        FeatureKind::Cut => "cut-bodies",
        FeatureKind::MoveBodies => "move-bodies",
        FeatureKind::Scale => "scale-bodies",
        FeatureKind::Axis => "axis",
        FeatureKind::Point => "point",
        // a body read from a file
        FeatureKind::Imported => "solid",
        // one feature that makes a file's bodies, and the
        // bodies of a file another program made
        FeatureKind::Import | FeatureKind::Foreign => "import-bodies",
        // the bodies a part keeps with no history
        FeatureKind::Base => "layers",
        FeatureKind::DeleteBody => "delete-body",
        FeatureKind::ProjectedCurve => "projected-curve",
        FeatureKind::BridgeCurve => "bridge-curve",
        FeatureKind::BaseFlange => "base-flange",
        FeatureKind::EdgeFlange => "edge-flange",
        FeatureKind::Hem => "hem",
        FeatureKind::NormalCut => "normal-cut",
        FeatureKind::BreakCorner => "break-corner",
        FeatureKind::CornerRelief => "corner-relief",
        FeatureKind::BendNotch => "bend-notch",
        FeatureKind::SketchedBend => "sketched-bend",
        FeatureKind::Jog => "jog",
        FeatureKind::Tab => "sheet-tab",
        FeatureKind::ClosedCorner => "closed-corner",
        FeatureKind::Thicken => "thicken",
        FeatureKind::CutThicken => "cut-thicken",
        FeatureKind::OffsetSurface => "offset-surface",
        FeatureKind::DeleteFace => "delete-face",
        FeatureKind::ExtendSurface => "extend-surface",
        FeatureKind::RepairSurface => "repair-surface",
        FeatureKind::SplitSurface => "split-surface",
        _ => "boss",
    }
}
