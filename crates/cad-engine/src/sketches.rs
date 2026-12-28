//! `sketch.*`: sketches made on the part's planes, their ops applied
//! (`cad_sketch::ops`, as the mock applies them) and solved by
//! the app's solver (`cad-gcs`; a relation the user adds between
//! picks solved relating, the first pick kept put), drags,
//! and sketches the app holds (`sketch.solve_state`).
//!
//! Ids at the protocol are list positions, renumbered by deletions (the
//! protocol's convention); inside, each curve keeps its lasting tag, which
//! its edges' ids are made from, and which names it to the solver across
//! edits. Each sketch's solver is kept between requests ([`Solvers`]), so
//! an edit diagnoses only the parts of the sketch it changed and a drag's
//! steps build nothing; it is a cache, never saved, and stands wherever
//! the sketch comes from (an undo, a file).

use crate::{Answer, Engine, fail, plain, refuse};
use cad_core::document::OriginPlane;
use cad_core::ids::{DocId, ObjectName};
use cad_features::{Feature, Plane, Sketch};
use cad_gcs::Solver;
use cad_model::ObjectId;
use cad_protocol::envelope::{ErrorCode, RpcError};
use cad_protocol::methods::feature::Scope;
use cad_protocol::methods::sketch as ps;
use cad_protocol::sketch::{ConstraintId, ConstraintKind, GeoId, RefSlot, SketchOp, SketchState};
use cad_sketch::ops;
use cad_words::engine::sketches as words;
use std::collections::{BTreeSet, HashMap};

/// Each sketch's solver, and the drags the engine opened an undo step for.
#[derive(Default)]
pub struct Solvers {
    solvers: HashMap<(DocId, ObjectId), Solver>,
    dragging: BTreeSet<(DocId, ObjectId)>,
    /// The sketches a drag has moved since they were built: its next step
    /// goes on from the last, whoever the undo step is
    /// ([`cad_features::placed::as_built`] is as the drag began).
    moved: BTreeSet<(DocId, ObjectId)>,
}

impl Solvers {
    fn of(&mut self, doc: DocId, id: ObjectId) -> &mut Solver {
        self.solvers.entry((doc, id)).or_default()
    }

    /// Forgets a closed document's.
    pub fn forget(&mut self, doc: DocId) {
        self.solvers.retain(|(d, _), _| *d != doc);
        self.dragging.retain(|(d, _)| *d != doc);
        self.moved.retain(|(d, _)| *d != doc);
    }
}

/// A base plane's frame, as a sketch on it is placed (FreeCAD's, which the
/// app's views follow).
pub(crate) fn base_plane(p: ps::BasePlane) -> Plane {
    let which = match p {
        ps::BasePlane::Xy => OriginPlane::Top,
        ps::BasePlane::Xz => OriginPlane::Front,
        ps::BasePlane::Yz => OriginPlane::Right,
    };
    Plane::of(which.frame())
}

pub(crate) fn placement(p: &Plane) -> ps::SketchPlacement {
    ps::SketchPlacement {
        origin: p.origin,
        x_axis: p.x_axis,
        y_axis: p.y_axis,
        normal: p.normal,
    }
}

fn sketch_of<'a>(d: &'a crate::Doc, name: &ObjectName) -> Result<&'a Sketch, RpcError> {
    let id = d.object_id(name)?;
    match d.model.doc.get(id).map(|o| &o.data) {
        Some(Feature::Sketch(s)) => Ok(s),
        _ => Err(refuse(words::name_is_not_a_sketch(name.as_str()))),
    }
}

pub fn create(e: &mut Engine, p: ps::CreateParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    // a plane, or a body's flat face, which the sketch then follows
    let (frame, on, on_plane) = crate::sketch_model::support(d, &p.support, None)?;
    let in_space = matches!(p.support, ps::SketchSupport::Space);
    let label = p.label.clone().unwrap_or_else(|| {
        let n = d.model.doc.objects().filter(|o| o.data.is_sketch()).count();
        if in_space {
            format!("3D Sketch{}", n + 1)
        } else {
            format!("Sketch{}", n + 1)
        }
    });
    let name = crate::base::free_name(&d.model.doc, &label);
    let at = d.at_bar();
    let support = serde_json::to_value(&p.support).unwrap_or_default();
    let id = d.step("New Sketch", |m| {
        let id = m.add(
            &name,
            &label,
            Feature::Sketch(Sketch {
                on,
                on_plane,
                state: SketchState {
                    space: in_space.then(Default::default),
                    ..SketchState::default()
                },
                ..Sketch::new(frame, support)
            }),
            Some(at),
        );
        m.set_tip(Some(id));
        crate::sketch_model::rebase(m);
        Ok(id)
    })?;
    d.rebuild(&cancel);
    let name = d.name_of(id);
    let (state, plane) =
        crate::sketch_model::read(d, id).unwrap_or((SketchState::default(), frame));
    plain(ps::CreateResult {
        sketch: name,
        state,
        placement: placement(&plane),
    })
}

pub fn get(e: &mut Engine, p: ps::SketchParams) -> Answer {
    let d = e.doc(p.doc)?;
    sketch_of(d, &p.sketch)?;
    let id = d.object_id(&p.sketch)?;
    // as it is now: on its face, the model's geometry where it is
    let (state, plane) =
        crate::sketch_model::read(d, id).ok_or_else(|| refuse(words::THAT_IS_NOT_A_SKETCH))?;
    plain(ps::GetResult {
        state,
        placement: placement(&plane),
    })
}

/// A sketch's key: its state and placement as sent, hashed.
fn key(state: &SketchState, plane: &Plane) -> String {
    let bytes = serde_json::to_vec(&(state, placement(plane))).unwrap_or_default();
    format!("{:032x}", xxhash_rust::xxh3::xxh3_128(&bytes))
}

pub fn states(e: &mut Engine, p: ps::StatesParams) -> Answer {
    let d = e.doc(p.doc)?;
    let have: BTreeSet<&str> = p.have.iter().map(String::as_str).collect();
    let mut sketches = vec![];
    // each feature's fold once for every sketch's links
    let mut folds = crate::sketch_model::Throughs::default();
    for id in d.model.doc.order() {
        let Some(o) = d.model.doc.get(*id) else {
            continue;
        };
        if !o.data.is_sketch() {
            continue;
        }
        let Some((state, plane)) = crate::sketch_model::read_with(d, *id, &mut folds) else {
            continue;
        };
        let k = key(&state, &plane);
        let fresh = !have.contains(k.as_str());
        sketches.push(ps::SketchEntry {
            sketch: ObjectName(o.name.clone()),
            placement: fresh.then(|| placement(&plane)),
            state: fresh.then_some(state),
            key: k,
        });
    }
    plain(ps::StatesResult { sketches })
}

fn missing_doc() -> RpcError {
    fail(
        ErrorCode::DocumentNotFound,
        cad_words::engine::lib::THAT_DOCUMENT_IS_NOT_OPEN,
    )
}

pub fn solve(e: &mut Engine, p: ps::SketchParams) -> Answer {
    let doc = p.doc;
    let d = e.docs.get(&doc).ok_or_else(missing_doc)?;
    let id = d.object_id(&p.sketch)?;
    sketch_of(d, &p.sketch)?;
    let s =
        crate::sketch_model::current(d, id).ok_or_else(|| refuse(words::THAT_IS_NOT_A_SKETCH))?;
    let mut state = s.state.clone();
    let tags = s.tags.clone();
    cad_gcs::solve_with(e.sketches.of(doc, id), &mut state, Some(&tags));
    plain(state.solve)
}

/// `set_expression`: a dimension bound to the part's variables, its value
/// what the expression comes to with `vars` (every name one of them), or
/// unbound keeping its value. A text that names no variable is a value,
/// not a binding (as the mock and the kernel take it).
pub(crate) fn expression(
    state: &mut SketchState,
    constraint: ConstraintId,
    text: Option<String>,
    vars: &cad_model::Variables,
) -> Result<(), ops::Refusal> {
    let Some(c) = state.constraints.iter_mut().find(|c| c.id == constraint) else {
        return Err(ops::Refusal::Invalid(
            words::THAT_DIMENSION_IS_NOT_THERE.into(),
        ));
    };
    if !c.kind.is_dimensional() {
        return Err(ops::Refusal::Invalid(
            words::ONLY_A_DIMENSION_TAKES_AN_EXPRESSION.into(),
        ));
    }
    let Some(text) = text else {
        c.expression = None;
        return Ok(());
    };
    let names = cad_model::Variables::names_in(&text);
    for n in &names {
        if vars.get(n).is_none() {
            return Err(ops::Refusal::Invalid(words::no_variable_is_called_n(n)));
        }
    }
    let v = vars
        .evaluate(&text)
        .map_err(|e| ops::Refusal::Invalid(e.text()))?;
    c.value = Some(match c.kind {
        ConstraintKind::Distance | ConstraintKind::Radius | ConstraintKind::Diameter => v.abs(),
        // an offset's tie keeps its side, the sign it has
        ConstraintKind::Offset => c.value.unwrap_or(1.0).signum() * v.abs(),
        _ => v,
    });
    c.expression = (!names.is_empty()).then(|| text.trim().to_owned());
    Ok(())
}

pub(crate) fn refused(e: ops::Refusal) -> RpcError {
    match e {
        ops::Refusal::Invalid(s) => refuse(s),
        ops::Refusal::NotBuilt(s) => fail(ErrorCode::NotImplemented, s),
    }
}

/// What a batch added: its geometry and its relations, and of those the
/// relations the user added between what they picked, each with the
/// reference picked first (solved relating).
pub(crate) type Added = (Vec<GeoId>, Vec<ConstraintId>, Vec<(ConstraintId, RefSlot)>);

/// Applies `batch` to a sketch, all or nothing, its tags kept with its
/// curves: what it added. A dimension bound to the variables
/// (`set_expression`) takes what its expression comes to with `vars`.
pub(crate) fn apply_ops(
    s: &mut Sketch,
    batch: Vec<SketchOp>,
    links: ops::Refusal,
    vars: &cad_model::Variables,
) -> Result<Added, RpcError> {
    let mut next = s.next_tag;
    let mut tags = s.tags.clone();
    let mut mint = || {
        let t = next;
        next += 1;
        t
    };
    let mut journal = ops::Tags {
        tags: &mut tags,
        mint: &mut mint,
    };
    let mut expr = |state: &mut SketchState, c: ConstraintId, text: Option<String>| {
        expression(state, c, text, vars)
    };
    let mut ctx = ops::Ctx {
        journal: &mut journal,
        expression: &mut expr,
        links,
        picked: vec![],
        plane: None,
    };
    let (geometry, constraints) = ops::apply(&mut s.state, batch, &mut ctx).map_err(refused)?;
    let picked = std::mem::take(&mut ctx.picked);
    s.tags = tags;
    s.next_tag = next;
    Ok((geometry, constraints, picked))
}

pub fn apply(e: &mut Engine, p: ps::ApplyParams) -> Answer {
    let cancel = e.cancel.clone();
    let doc = p.doc;
    let d = e.docs.get_mut(&doc).ok_or_else(missing_doc)?;
    let id = d.object_id(&p.sketch)?;
    crate::interface::not_a_copy(d, id)?;
    // as it is now (on its face, the model's geometry where it is): what
    // the app shows and edits
    let Some(mut changed) = crate::sketch_model::current(d, id) else {
        return Err(refuse(words::THAT_IS_NOT_A_SKETCH));
    };
    let before = changed.clone();
    let vars = d.model.doc.variables().clone();
    let (added, made, picked) = crate::sketch_model::apply_ops(d, id, &mut changed, p.ops, &vars)?;
    let tags = changed.tags.clone();
    if changed.state.space.is_some() {
        let read = |o: ObjectId| d.results.ok(o).cloned();
        let faces = cad_features::placed::SpaceFaces::of(&changed, &read);
        cad_gcs::relate_space(&mut changed.state, &faces, &picked);
    } else {
        cad_gcs::relate_with(
            e.sketches.of(doc, id),
            &mut changed.state,
            Some(&tags),
            &picked,
        );
    }
    let d = e.docs.get_mut(&doc).ok_or_else(missing_doc)?;
    d.step(p.name.as_str(), |m| {
        m.set(id, |o| {
            bind_dimensions(o, &changed.state);
            o.data = Feature::Sketch(changed.clone());
        })
        .map_err(|e| refuse(e.text()))?;
        // the regions features hold, where its curves took them
        crate::features::regions_follow(m, id, &before, &changed)
    })?;
    match p.scope {
        Scope::All => d.rebuild(&cancel),
        Scope::Feature => d.rebuild_upto(&cancel, id),
    };
    let (state, _) =
        crate::sketch_model::read(d, id).ok_or_else(|| refuse(words::THAT_IS_NOT_A_SKETCH))?;
    plain(ps::ApplyResult {
        state,
        new_geometry: added,
        new_constraints: made,
    })
}

/// A sketch's dimensions bound to the variables, by place (renumbered with
/// them): the model's bindings follow.
pub(crate) fn bind_dimensions(o: &mut cad_model::Object<Feature>, state: &ps::SketchState) {
    o.bindings.exprs = state
        .constraints
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            c.expression
                .clone()
                .map(|t| (format!("constraints.{i}"), t))
        })
        .collect();
    if o.bindings.exprs.is_empty() {
        o.bindings.failure = None;
    }
}

/// `sketch.move_point`: a drag step. Outside a transaction the app opened,
/// a drag (begin to end) is one undo step "Drag", cancel taking it back;
/// inside one it joins it. A step keeps the sketch's verdict, as
/// FreeCAD's drag diagnoses nothing; the end solves it again, as FreeCAD's
/// rebuild after a drag does.
pub fn move_point(e: &mut Engine, p: ps::MovePointParams) -> Answer {
    let cancel = e.cancel.clone();
    let doc = p.doc;
    let d = e.docs.get_mut(&doc).ok_or_else(missing_doc)?;
    let id = d.object_id(&p.sketch)?;
    crate::interface::not_a_copy(d, id)?;
    let joined = d.app_open;
    let key = (doc, id);
    match p.phase {
        ps::DragPhase::Begin if !joined => {
            if !e.sketches.dragging.contains(&key) {
                d.model
                    .begin("Drag")
                    .map_err(|_| refuse(words::FINISH_WHAT_YOU_ARE_DOING_FIRST))?;
                e.sketches.dragging.insert(key);
            }
        }
        ps::DragPhase::Cancel => {
            e.sketches.moved.remove(&key);
            if e.sketches.dragging.remove(&key) {
                d.model.abort().map_err(|e| refuse(e.text()))?;
            }
            sketch_of(d, &p.sketch)?;
            let (state, _) = crate::sketch_model::read(d, id)
                .ok_or_else(|| refuse(words::THAT_IS_NOT_A_SKETCH))?;
            return plain(state);
        }
        _ => {}
    }
    // a drag's next step begins where its last left the sketch. Read as last
    // built, a sketch on a face or holding the model's geometry was back where
    // the drag began at every step, solved whole again there and dragged from
    // there afresh: slow, and it jumped where there are two ways to go
    let on = p.phase != ps::DragPhase::Begin && e.sketches.moved.contains(&key);
    let read = if on {
        sketch_of(d, &p.sketch).ok().cloned()
    } else {
        crate::sketch_model::current(d, id)
    };
    let Some(mut changed) = read else {
        return Err(refuse(words::THAT_IS_NOT_A_SKETCH));
    };
    let before = changed.clone();
    // a projected copy's free end slides along what it is a copy of from the
    // drag's start
    let freed = cad_sketch::held::free(
        &mut changed.state,
        cad_protocol::sketch::GeoRef {
            geo: p.geo,
            pos: p.pos,
        },
    );
    let tags = changed.tags.clone();
    // what the drag leaves is held where it was as it began: this one's
    if p.phase == ps::DragPhase::Begin {
        e.sketches.of(doc, id).let_go();
    }
    if changed.state.space.is_some() {
        let read = |o: ObjectId| d.results.ok(o).cloned();
        let faces = cad_features::placed::SpaceFaces::of(&changed, &read);
        let to = p.to3.unwrap_or_else(|| {
            let here = cad_protocol::sketch::GeoRef {
                geo: p.geo,
                pos: p.pos,
            };
            let z = cad_gcs::point_now(&changed.state, here).map_or(0.0, |q| q[2]);
            [p.to[0], p.to[1], z]
        });
        let solver = e.sketches.of(doc, id);
        cad_gcs::drag_space(
            solver,
            &mut changed.state,
            &faces,
            p.geo,
            p.pos,
            to,
            &p.along,
        );
    } else {
        let solver = e.sketches.of(doc, id);
        cad_gcs::drag_with(
            solver,
            &mut changed.state,
            p.geo,
            p.pos,
            p.to,
            &p.along,
            Some(&tags),
        );
        if p.phase == ps::DragPhase::End {
            cad_gcs::solve_with(solver, &mut changed.state, Some(&tags));
        }
    }
    e.sketches.moved.insert(key);
    let d = e.docs.get_mut(&doc).ok_or_else(missing_doc)?;
    let state = crate::sketch_model::named(d, id, &changed, changed.state.clone());
    let mine = e.sketches.dragging.contains(&key);
    // the regions features hold follow its curves, step by step
    if mine || joined {
        // the open transaction takes it
        d.model
            .set(id, |o| {
                if freed {
                    bind_dimensions(o, &changed.state);
                }
                o.data = Feature::Sketch(changed.clone());
            })
            .map_err(|e| refuse(e.text()))?;
        crate::features::regions_follow(&mut d.model, id, &before, &changed)?;
        d.modified = true;
    } else {
        d.step("Drag", |m| {
            m.set(id, |o| {
                if freed {
                    bind_dimensions(o, &changed.state);
                }
                o.data = Feature::Sketch(changed.clone());
            })
            .map_err(|e| refuse(e.text()))?;
            crate::features::regions_follow(m, id, &before, &changed)
        })?;
    }
    if p.phase == ps::DragPhase::End {
        e.sketches.moved.remove(&key);
        if e.sketches.dragging.remove(&key) {
            d.model.commit().map_err(|e| refuse(e.text()))?;
        }
        // in the app's transaction (a sketch open, a tool's) what depends on
        // the sketch waits for its commit, as after `sketch.apply` with
        // `scope` `feature`: every drag built the whole part
        if joined {
            d.rebuild_upto(&cancel, id);
        } else {
            d.rebuild(&cancel);
        }
    }
    plain(state)
}

/// `sketch.solve_state`: a sketch the app holds (a drawing's), solved as a
/// part's: its ops applied as `sketch.apply` applies them, or a drag made
/// as `sketch.move_point` makes it. Nothing is kept.
pub fn solve_state(_e: &mut Engine, p: ps::SolveStateParams) -> Answer {
    let mut state = p.state;
    ops::renumber(&mut state);
    for (k, item) in state.external.iter_mut().enumerate() {
        item.id = GeoId(-3 - k as i32);
    }
    let externals = state.external.clone();
    let links = state.external_links.clone();
    let mut s = Sketch {
        tags: (1..=state.geometry.len() as u64).collect(),
        next_tag: state.geometry.len() as u64 + 1,
        state,
        ..Sketch::new(base_plane(ps::BasePlane::Xy), serde_json::Value::Null)
    };
    let (added, made, picked) = apply_ops(
        &mut s,
        p.ops,
        ops::Refusal::Invalid(words::SKETCH_SOLVE_STATE_TAKES_EXTERNAL_GEOMETRY.into()),
        // a drawing's sketch has no part, so no variables
        &cad_model::Variables::default(),
    )?;
    let mut solver = Solver::new();
    let tags = s.tags.clone();
    match p.drag {
        Some(drag) if drag.phase != ps::DragPhase::Cancel => {
            cad_gcs::drag_with(
                &mut solver,
                &mut s.state,
                drag.geo,
                drag.pos,
                drag.to,
                &drag.along,
                Some(&tags),
            );
            if drag.phase == ps::DragPhase::End {
                cad_gcs::solve_with(&mut solver, &mut s.state, Some(&tags));
            }
        }
        _ => cad_gcs::relate_with(&mut solver, &mut s.state, Some(&tags), &picked),
    }
    // the externals and their links as the app gave them
    s.state.external = externals;
    s.state.external_links = links;
    plain(ps::ApplyResult {
        state: s.state,
        new_geometry: added,
        new_constraints: made,
    })
}
