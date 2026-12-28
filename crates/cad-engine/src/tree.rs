//! The document as the app's tree reads it (`DocumentState`): the part's
//! own objects (its planes, axes and origin), its timeline's rows, the
//! rollback bar and the bodies at it.

use crate::doc::{AXES, Doc, ORIGIN, PART, PLANES};
use crate::part::Upto;
use cad_core::document::{
    Body, BodyKind, DocumentState, Feature as Row, FeatureKind, ObjectStatus, ObjectSummary,
    OriginPlane, Part, PartOrigin, RefAxis, RefPlane, RefPoint,
};
use cad_core::ids::ObjectName;
use cad_features::Feature;
use cad_model::ObjectId;
use cad_words::engine::tree as words;
use std::collections::BTreeMap;

pub(crate) fn kind_of(d: &Doc, id: ObjectId, f: &Feature) -> FeatureKind {
    let cut =
        || crate::features::chosen(d, id) == Some(cad_protocol::methods::feature::Operation::Cut);
    match f {
        Feature::Sketch(_) => FeatureKind::Sketch,
        Feature::Extrude(x) if x.surface => FeatureKind::SurfaceExtrude,
        Feature::Extrude(_) if cut() => FeatureKind::CutExtrude,
        Feature::Extrude(_) => FeatureKind::Extrude,
        Feature::Fillet(_) => FeatureKind::Fillet,
        Feature::Chamfer(_) => FeatureKind::Chamfer,
        Feature::Revolve(r) if r.surface => FeatureKind::SurfaceRevolve,
        Feature::Revolve(_) if cut() => FeatureKind::CutRevolve,
        Feature::Revolve(_) => FeatureKind::Revolve,
        Feature::Loft(l) if l.surface => FeatureKind::SurfaceLoft,
        Feature::Loft(_) if cut() => FeatureKind::CutLoft,
        Feature::Loft(_) => FeatureKind::Loft,
        Feature::Sweep(s) if s.surface => FeatureKind::SurfaceSweep,
        Feature::Sweep(_) if cut() => FeatureKind::CutSweep,
        Feature::Sweep(_) => FeatureKind::Sweep,
        Feature::Combine(_) => FeatureKind::Combine,
        Feature::Mirror(_) => FeatureKind::Mirror,
        Feature::Shell(_) => FeatureKind::Shell,
        Feature::Draft(_) => FeatureKind::Draft,
        Feature::Hole(_) => FeatureKind::Hole,
        Feature::LinearPattern(_) => FeatureKind::LinearPattern,
        Feature::CircularPattern(_) => FeatureKind::CircularPattern,
        Feature::DeleteBody(_) => FeatureKind::DeleteBody,
        Feature::MoveBodies(_) => FeatureKind::MoveBodies,
        Feature::Scale(_) => FeatureKind::Scale,
        Feature::Datum(x) => match x.kind() {
            cad_features::DatumKind::Plane => FeatureKind::Plane,
            cad_features::DatumKind::Axis => FeatureKind::Axis,
            cad_features::DatumKind::Point => FeatureKind::Point,
        },
        Feature::Import(_) => FeatureKind::Import,
        Feature::Base(_) => FeatureKind::Base,
        Feature::Boundary(_) => FeatureKind::Boundary,
        Feature::Fill(x) if x.velar => FeatureKind::VelarFill,
        Feature::Fill(_) => FeatureKind::Fill,
        Feature::Knit(_) => FeatureKind::Knit,
        Feature::ProjectedCurve(_) => FeatureKind::ProjectedCurve,
        Feature::Bridge(_) => FeatureKind::BridgeCurve,
        Feature::BaseFlange(_) => FeatureKind::BaseFlange,
        Feature::EdgeFlange(_) => FeatureKind::EdgeFlange,
        Feature::Hem(_) => FeatureKind::Hem,
        Feature::NormalCut(_) => FeatureKind::NormalCut,
        Feature::BreakCorner(_) => FeatureKind::BreakCorner,
        Feature::CornerRelief(_) => FeatureKind::CornerRelief,
        Feature::BendNotch(_) => FeatureKind::BendNotch,
        Feature::SketchedBend(_) => FeatureKind::SketchedBend,
        Feature::Jog(_) => FeatureKind::Jog,
        Feature::Tab(_) => FeatureKind::Tab,
        Feature::ClosedCorner(_) => FeatureKind::ClosedCorner,
        Feature::Cut(_) => FeatureKind::Cut,
        Feature::Thicken(_) if cut() => FeatureKind::CutThicken,
        Feature::Thicken(_) => FeatureKind::Thicken,
        Feature::OffsetSurface(_) => FeatureKind::OffsetSurface,
        Feature::DeleteFace(_) => FeatureKind::DeleteFace,
        Feature::ExtendSurface(_) => FeatureKind::ExtendSurface,
        Feature::RepairSurface(_) => FeatureKind::RepairSurface,
        Feature::SplitSurface(_) => FeatureKind::SplitSurface,
        Feature::Component(_) => FeatureKind::Component,
        Feature::Mate(_) => FeatureKind::Mate,
        Feature::ComponentPattern(_) => FeatureKind::ComponentPattern,
    }
}

/// An object's state as its card says it.
pub(crate) fn status(d: &Doc, id: ObjectId) -> ObjectStatus {
    let error = |e: &cad_model::BuildError| match crate::import::card(d, id) {
        // what an Import did, in the kernel's words, with no details
        // of the engine's: the sentence says which and where
        Some(c) => ObjectStatus::Error {
            message: c.message,
            summary: Some(c.summary),
            fix: c.fix,
            detail: String::new(),
            blame: crate::features::blame(d, id),
        },
        None => {
            let message = crate::features::sentence(d, id, &e.message);
            ObjectStatus::Error {
                detail: crate::features::detail_said(&e.detail, &message.english()).0,
                message,
                summary: Some(e.summary.clone()),
                fix: None,
                blame: crate::features::blame(d, id),
            }
        }
    };
    // left out, not failed: by the user, or with the one it does not
    // build without
    // left out of the configuration showing alone, not of the whole part
    let here = |o: ObjectId| {
        d.model
            .doc
            .get(o)
            .is_some_and(|x| x.left_out && !x.suppressed)
    };
    match d.suppressed(id) {
        Some(cad_model::Suppressed::Own) => {
            return ObjectStatus::Suppressed {
                with: None,
                here: here(id),
            };
        }
        Some(cad_model::Suppressed::With(root)) => {
            return ObjectStatus::Suppressed {
                with: Some(d.name_of(root)),
                here: here(root),
            };
        }
        None => {}
    }
    match d.results.get(id).map(|b| &b.result) {
        Some(Err(e)) if e.is_failure() => error(e),
        // a sketch that lost its face or a link builds where it was, and
        // says so
        Some(Ok(b)) => match b.placed().and_then(|p| p.problem.as_ref()) {
            // on a face of a body its Import reads and does not make:
            // nothing to say
            Some(_) if crate::import::on_unticked_face(d, id) => ObjectStatus::Ok,
            Some(e) => error(e),
            None => overlapping(d, id, b).unwrap_or(ObjectStatus::Ok),
        },
        _ => ObjectStatus::Ok,
    }
}

/// A sketch with a curve drawn twice (two the same, one over the other), said
/// on the sketch itself, its card lighting each pair's second curve. The sketch builds as drawn: what is made of it is not
/// mended, and may fail or build wrong, so the sketch is where it is said and
/// put right. A curve along only part of another is not said: outlines sharing
/// a stretch are the regions Extrude picks, as Exit Sketch stops
/// only for a curve drawn twice (`check::on_exit`). A 3D sketch's curves are
/// its own and not looked at.
fn overlapping(d: &Doc, id: ObjectId, built: &cad_features::Built) -> Option<ObjectStatus> {
    let Some(Feature::Sketch(s)) = d.model.doc.get(id).map(|o| &o.data) else {
        return None;
    };
    if s.state.space.is_some() {
        return None;
    }
    let (plane, state) = match built.placed() {
        Some(p) => (p.plane, &p.state),
        None => (s.plane, &s.state),
    };
    let model = cad_sketch::SketchModel::new(state.clone());
    let twice = |a: cad_sketch::GeoId, b: cad_sketch::GeoId| {
        model
            .geometry(a)
            .zip(model.geometry(b))
            .is_some_and(|(a, b)| {
                cad_sketch::geometry::same_curve(&a.geometry, &b.geometry, cad_sketch::check::MEET)
            })
    };
    let found: Vec<_> = cad_sketch::check::overlaps(&model)
        .into_iter()
        .filter(|f| matches!(f.curves.as_slice(), [a, b] if twice(*a, *b)))
        .collect();
    if found.is_empty() {
        return None;
    }
    let at = |p: [f64; 2]| {
        [0, 1, 2].map(|k| plane.origin[k] + p[0] * plane.x_axis[k] + p[1] * plane.y_axis[k])
    };
    let blame = found
        .iter()
        .filter_map(|f| model.geometry(*f.curves.last()?))
        .map(|g| {
            cad_sketch::geometry::polyline(&g.geometry)
                .into_iter()
                .map(at)
                .collect()
        })
        .collect();
    Some(ObjectStatus::Error {
        message: words::count_curves_of_this_sketch_are(found.len()),
        summary: Some(words::CURVE_DRAWN_TWICE.into()),
        fix: None,
        detail: String::new(),
        blame,
    })
}

/// The bodies the Delete Body features above the bar take out, in
/// timeline order (`Part.removed`): each by its lasting id, its name and
/// kind where it goes, and the feature that takes it. One that fails takes
/// nothing.
fn removed(d: &Doc) -> Vec<cad_core::document::RemovedBody> {
    let namer = crate::bodies::Namer::new(d);
    let mut out = vec![];
    for id in d.model.doc.built() {
        let Some(Feature::DeleteBody(x)) = d.model.doc.get(*id).map(|o| &o.data) else {
            continue;
        };
        if d.results.ok(*id).is_none() {
            continue;
        }
        let before = d.bodies(Upto::Before(*id));
        for b in &x.bodies {
            let Some(body) = before.get(*b) else {
                continue;
            };
            out.push(cad_core::document::RemovedBody {
                id: crate::part::body_id_name(&d.model.doc, body.id),
                label: namer.label(body),
                // counted, not described: a body a Delete Body took is
                // read from its file undescribed (`cad_topo::Described`)
                kind: if body.shape.shape.solids() > 0 {
                    BodyKind::Solid
                } else {
                    BodyKind::Surface
                },
                by: d.name_of(*id),
            });
        }
    }
    out
}

pub fn tree(d: &Doc) -> DocumentState {
    if d.assembly.is_some() {
        return crate::assembly::tree(d);
    }
    // the bodies at the bar described side by side first: one read from the
    // file is described when first read, and below one after another
    // (a rollback to where none was read yet)
    crate::files::describe_bar(d);
    let mut objects = BTreeMap::new();
    let other = |name: &str, label: &str, kind: &str| ObjectSummary {
        name: ObjectName(name.into()),
        label: label.into(),
        kind: FeatureKind::Other(kind.into()),
        visible: true,
        status: ObjectStatus::Ok,
        feature: None,
        shape: false,
    };
    objects.insert(ObjectName(PART.into()), other(PART, &d.label, "part"));
    for p in PLANES {
        objects.insert(ObjectName(p.into()), other(p, p, "plane"));
    }
    objects.insert(ObjectName(ORIGIN.into()), other(ORIGIN, "Origin", "point"));
    let mut under = crate::part::absorbed(d);
    // the bar dropped between a feature and its sketch leaves the sketch
    // built, a row of its own above the bar and shown, to edit as it was,
    // and the feature not
    let loose: Vec<ObjectId> = under
        .iter()
        .filter(|(sketch, by)| d.model.doc.is_built(**sketch) && !d.model.doc.is_built(**by))
        .map(|(sketch, _)| *sketch)
        .collect();
    under.retain(|sketch, _| !loose.contains(sketch));
    for o in d.model.doc.objects() {
        let name = ObjectName(o.name.clone());
        let feature = match under.get(&o.id) {
            Some(by) => d.name_of(*by),
            None => name.clone(),
        };
        objects.insert(
            name.clone(),
            ObjectSummary {
                name,
                label: o.label.clone(),
                kind: kind_of(d, o.id, &o.data),
                visible: o.visible || loose.contains(&o.id),
                status: status(d, o.id),
                feature: Some(feature),
                shape: !o.data.is_sketch(),
            },
        );
    }

    // the rows: every object of the timeline but the sketches a feature
    // absorbed, which are its children
    let mut rows = vec![];
    for id in d.model.doc.order() {
        let Some(o) = d.model.doc.get(*id) else {
            continue;
        };
        if under.contains_key(id) {
            continue;
        }
        let children: Vec<ObjectName> = under
            .iter()
            .filter(|(_, by)| **by == *id)
            .map(|(s, _)| d.name_of(*s))
            .collect();
        let uses: Vec<ObjectName> = crate::part::uses(d, *id, &under)
            .into_iter()
            .map(|u| d.name_of(u))
            .collect();
        rows.push(Row {
            name: ObjectName(o.name.clone()),
            label: o.label.clone(),
            kind: kind_of(d, o.id, &o.data),
            status: status(d, *id),
            suppressed: d.suppressed(*id).is_some(),
            visible: o.visible || loose.contains(id),
            children,
            // an Import's: every body its file holds, ticked or not; the
            // Base's: every body it keeps
            bodies: match &o.data {
                Feature::Base(_) => crate::base::rows(d, *id),
                _ => crate::import::rows(d, *id),
            },
            uses,
        });
    }
    // the bar: under the tip, or, when the tip is a sketch a feature
    // absorbed (and built), under that feature
    let tip = d.model.doc.tip().map(|t| match under.get(&t) {
        Some(by) => d.name_of(*by),
        None => d.name_of(t),
    });
    let at_bar = d.bodies(Upto::Bar);
    let names = crate::part::body_names(&d.model.doc, &at_bar);
    let namer = crate::bodies::Namer::new(d);
    let role = |b: &cad_features::Body| crate::body_numbers::role_of(d, at_bar.iter(), b);
    let bodies: Vec<Body> = at_bar
        .iter()
        .zip(names)
        .map(|(body, name)| {
            // what the user gave it (`part.set_bodies`)
            let own = crate::bodies::record(&d.model.doc, body.id);
            let looks = crate::bodies::looks(&d.model.doc, &d.results.built, body.id);
            Body {
                role: role(body),
                name,
                id: crate::part::body_id_name(&d.model.doc, body.id),
                label: namer.label_given(body, &own),
                kind: if body.shape.topology.solids > 0 {
                    BodyKind::Solid
                } else {
                    BodyKind::Surface
                },
                visible: true,
                // its own, or a copy's original's
                material: looks.0,
                finish: looks.1,
                mass: own.mass,
                sheet: body
                    .sheet
                    .as_ref()
                    .map(|s| cad_core::sheet_metal::SheetFacts {
                        radius: s.radius,
                        thickness: s.thickness,
                        rule: s.rule.clone(),
                        bends: s.bends.len() as u32,
                    }),
                // the body it was made from, for what a display state sets
                // of that one
                from: crate::bodies::from_name(&d.model.doc, &d.results.built, body),
                // how a tool made it, while its note holds
                made: crate::base::made(&d.model.doc, body.id),
            }
        })
        .collect();
    let origin = PartOrigin {
        xy_plane: ObjectName(PLANES[0].into()),
        xz_plane: ObjectName(PLANES[1].into()),
        yz_plane: ObjectName(PLANES[2].into()),
        point: ObjectName(ORIGIN.into()),
    };
    let axes = AXES
        .iter()
        .zip([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
        .map(|(name, direction)| RefAxis {
            name: ObjectName((*name).into()),
            kept_label: format!("{} Axis", &name[..1]),
            origin: [0.0; 3],
            direction,
            standard: true,
        })
        .collect();
    // the made planes, axes and points before the bar, after the part's
    // own
    let (made_planes, made_axes, made_points) = crate::refgeom::listed(d);
    let mut axes: Vec<RefAxis> = axes;
    axes.extend(made_axes);
    let mut planes: Vec<RefPlane> = OriginPlane::ALL
        .into_iter()
        .map(|p| RefPlane::standard(origin.plane(p).clone(), p))
        .collect();
    planes.extend(made_planes);
    let mut points = vec![RefPoint {
        name: ObjectName(ORIGIN.into()),
        kept_label: "Origin".into(),
        at: [0.0; 3],
        standard: true,
    }];
    points.extend(made_points);
    let part = Part {
        name: ObjectName(PART.into()),
        label: d.label.clone(),
        features: rows,
        tip,
        planes,
        origin: Some(origin),
        bodies,
        axes,
        points,
        base: crate::base::base_of(&d.model.doc).map(|(id, _)| d.name_of(id)),
        mode: crate::free::mode_of(&d.model.doc),
        free_curves: crate::free::curves_of(&d.model.doc).map(|id| d.name_of(id)),
        curves: crate::surfaces::curves(d),
        material: crate::bodies::part_material(&d.model.doc),
        material_from_part: match crate::bodies::part_material(&d.model.doc) {
            Some(_) => at_bar
                .iter()
                .filter(|b| {
                    crate::bodies::chain_looks(&d.model.doc, &d.results.built, b.id)
                        .0
                        .is_none()
                })
                .map(|b| crate::part::body_id_name(&d.model.doc, b.id))
                .collect(),
            None => vec![],
        },
        configuration_materials: crate::configurations::materials_named(d),
        library_step: d
            .model
            .doc
            .attr(crate::objects::LIBRARY_STEP)
            .and_then(serde_json::Value::as_u64),
        variables: d.model.variable_listing(),
        configurations: crate::configurations::listing(d),
        properties: d.model.doc.variables().property_listing(),
        property_template: d.model.doc.variables().properties.template().cloned(),
        missing: d.model.doc.variables().missing(),
        body_numbers: crate::body_numbers::listing(d),
        body_rule: crate::body_numbers::rule(d),
        body_checks: crate::body_numbers::checks_told(d),
        removed: removed(d),
        interface: crate::interface::of_part(d),
        templates: crate::part_templates::listing(d),
        template_copies: crate::part_templates::copies(d),
        merged: crate::merge::merged(&d.model.doc),
    };
    DocumentState {
        id: d.id,
        label: d.label.clone(),
        path: d.path.clone(),
        modified: d.modified,
        part: Some(part),
        assembly: None,
        objects,
        undo: d.model.undo_names(),
        undo_steps: d.model.undo_numbers(),
        redo: d.model.redo_names(),
        uid: Some(d.uid.clone()),
        template: d.template,
        algo: d.algo.then(|| crate::algo::state(d)),
    }
}
