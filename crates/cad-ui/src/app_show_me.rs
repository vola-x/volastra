//! Show Me How's side of the app: what the guide is shown
//! from ([`seen_of`]), after every command and on every tick, and the
//! agent's `guide.wait`s answered as where the user is changes.
//!
//! A child module of `app_state` (declared there). GPUI-free.

use super::*;
use crate::show_me::{
    Card, Guide, Mark, Now, Phase, Ring, Row, Seen, Side, Target, Told, View, Wait,
};
use cad_commands::CommandId;
use cad_script::Answer;
use cad_script::show_me::{Aim, Choice};
use cad_tools::{InputVerdict, OptKind};
use cad_words::ui::app_show_me as words;
use serde_json::json;

/// What the app holds of `d` that a guide's steps are done by.
pub(crate) fn seen_of(d: &OpenDocument, curves: bool) -> Seen {
    let mut seen = Seen::default();
    // every kept sketch's curves in the model, and the one open as drawn
    // now: an outline's step leads the user through the sketch, and is
    // done once it is kept with curves on the outline
    if curves {
        let open = d
            .session()
            .and_then(|s| Some((s.sketch.clone(), s.frame, d.editor.as_ref()?)));
        if let Some(s) = d.session() {
            seen.sketch = Some(crate::show_me::OpenSketch {
                state: d
                    .editor
                    .as_ref()
                    .map(|e| e.model.state.clone())
                    .unwrap_or_default(),
                name: s.sketch.clone(),
                frame: s.frame,
                tool: s.tool.map(crate::app_state::SketchTool::command),
                dof: s.dof,
                curves: vec![],
            });
        }
        for (name, (state, frame)) in &d.sketches {
            if open
                .as_ref()
                .is_some_and(|(n, _, _)| n.as_ref() == Some(name))
            {
                continue;
            }
            seen.curves.extend(
                state
                    .geometry
                    .iter()
                    .filter_map(|g| crate::show_me::Curve::of(&g.geometry, frame)),
            );
        }
        if let (Some((_, frame, e)), Some(s)) = (&open, seen.sketch.as_mut()) {
            s.curves.extend(
                e.model
                    .state
                    .geometry
                    .iter()
                    .filter_map(|g| crate::show_me::Curve::of(&g.geometry, frame)),
            );
        }
    }
    seen.selected.extend(
        d.selection
            .items
            .iter()
            .filter(|i| i.element.is_none())
            .map(|i| i.object.clone()),
    );
    // the sketch open is the part's, though the engine lists it only once
    // kept: what an outline passed by Next mid-sketch made
    if let Some(name) = d.session().and_then(|s| s.sketch.clone()) {
        seen.objects.insert(name);
    }
    if let Some(part) = d.state.part.as_ref() {
        seen.objects.insert(part.name.clone());
        for f in &part.features {
            seen.objects.insert(f.name.clone());
            seen.objects.extend(f.children.iter().cloned());
            seen.features.push((f.name.clone(), f.label.clone()));
        }
        seen.objects
            .extend(part.bodies.iter().map(|b| b.name.clone()));
        seen.objects
            .extend(part.planes.iter().map(|p| p.name.clone()));
        seen.objects
            .extend(part.axes.iter().map(|a| a.name.clone()));
        seen.objects
            .extend(part.points.iter().map(|p| p.name.clone()));
    }
    // Reference Image, on its contract though its panel is its own: its boxes, its values entered, its switch
    if let Some(t) = d.ref_image_tool.as_ref() {
        let tool = &cad_tools::REFERENCE_IMAGE;
        seen.tool = Some(tool.id);
        seen.tool_title = Some(tool.title.text().to_owned());
        if t.plane.is_some() {
            seen.filled.insert("plane");
        }
        if t.picture.is_some() {
            seen.filled.insert("image");
        }
        // the values entered alone: the edges the picture's coming moved
        // are none entered, and would read as changed from how it opened
        for f in crate::ref_images::Field::ALL
            .into_iter()
            .filter(|f| t.entered.contains(f.word()))
        {
            seen.params.insert(f.word().to_owned(), t.value(f));
        }
        seen.entered = t.entered.iter().map(|p| (*p).to_owned()).collect();
        seen.options
            .insert("keep_aspect".to_owned(), t.keep_aspect.to_string());
        return seen;
    }
    let Some(t) = d.feature_tool.as_ref() else {
        return seen;
    };
    let Some(on) = t.contract.as_ref() else {
        seen.tool_title = Some(t.result_name().to_owned());
        return seen;
    };
    let tool = on.tool;
    seen.tool = Some(tool.id);
    seen.tool_title = Some(tool.title.text().to_owned());
    let options = crate::tool_bind::options_of(t);
    for (id, status) in on.statuses(&options) {
        if status.verdict == InputVerdict::Ok && !on.inputs.of(id).is_empty() {
            seen.filled.insert(id);
        }
    }
    if let Some(call) = crate::tool_bind::call_of(t) {
        seen.params = call.params;
    }
    for opt in tool.options {
        let now = match &opt.kind {
            OptKind::OneOf { .. } => tool.chosen(&options, opt.id).map(str::to_owned),
            OptKind::Switch { .. } => Some(tool.is_on(&options, opt.id).to_string()),
            OptKind::Text => None,
        };
        if let Some(now) = now {
            seen.options.insert(opt.id.to_owned(), now);
        }
    }
    seen
}

/// What the tree calls `name` in `d`: a feature's, a body's or a plane's
/// label, else the name.
fn called_of(d: &OpenDocument, name: &ObjectName) -> String {
    let Some(part) = d.state.part.as_ref() else {
        return name.to_string();
    };
    if &part.name == name {
        return part.label.clone();
    }
    part.features
        .iter()
        .find(|f| &f.name == name)
        .map(|f| f.label.clone())
        .or_else(|| {
            part.bodies
                .iter()
                .find(|b| &b.name == name)
                .map(|b| b.label.clone())
        })
        .or_else(|| part.reference_shown(name))
        .unwrap_or_else(|| name.to_string())
}

/// Each outline step of `plan` placed on its plane in `d`.
fn outlines_of(
    d: &OpenDocument,
    plan: &cad_script::show_me::Plan,
) -> std::collections::BTreeMap<usize, crate::show_me::Outline> {
    let mut out = std::collections::BTreeMap::new();
    for (i, s) in plan.steps.iter().enumerate() {
        let Aim::Outline {
            on,
            shapes,
            relations,
            dimensions,
            clicks,
        } = &s.aim
        else {
            continue;
        };
        let Some((plane, plane_label, frame)) = outline_plane(d, on) else {
            continue;
        };
        let Ok(drawing) = cad_script::show_me::outline_drawing(shapes, relations, dimensions)
        else {
            continue;
        };
        let geometry = drawing
            .ops
            .iter()
            .filter_map(|op| match op {
                cad_protocol::sketch::SketchOp::AddGeometry {
                    geometry,
                    construction,
                } => Some((geometry.clone(), *construction)),
                _ => None,
            })
            .collect();
        let state = outline_state(drawing);
        let defines =
            !state.constraints.is_empty() && (!relations.is_null() || !dimensions.is_null());
        let model = cad_sketch::SketchModel::new(state.clone());
        // what is drawn faint: its dimensions, and its relations but a
        // coincidence of ends that meet
        let shown = state
            .constraints
            .iter()
            .filter(|c| cad_sketch::dimension::DimSpec::from_constraint(c).is_some())
            .map(|c| c.id)
            .chain(
                cad_sketch::glyphs::layout(&model)
                    .into_iter()
                    .filter(|g| !g.subtle)
                    .map(|g| g.constraint),
            )
            .collect();
        let tol = model.bounds().map_or(1., |[lo, hi]| {
            (0.1 * (hi[0] - lo[0]).max(hi[1] - lo[1])).max(crate::show_me::ON)
        });
        let [o, x, y, _] = frame;
        out.insert(
            i,
            crate::show_me::Outline {
                plane,
                plane_label,
                frame,
                geometry,
                state,
                defines,
                shown,
                tools: cad_script::show_me::tools_of(shapes),
                tol,
                clicks: clicks.iter().map(|p| o + x * p[0] + y * p[1]).collect(),
            },
        );
    }
    out
}

/// An outline as a sketch, its relations and dimensions in it, to draw them
/// faint as the sketch's own are drawn: applied as an engine applies them,
/// never solved, the shapes being where the plan put them.
fn outline_state(drawing: cad_script::sketch::Drawing) -> cad_protocol::sketch::SketchState {
    use cad_sketch::ops;
    let mut state = cad_protocol::sketch::SketchState::default();
    let mut expression = |_: &mut cad_protocol::sketch::SketchState, _, _| Ok(());
    let mut ctx = ops::Ctx {
        journal: &mut ops::NoJournal,
        expression: &mut expression,
        links: ops::Refusal::NotBuilt(words::AN_OUTLINE_LINKS_NOTHING.into()),
        picked: vec![],
        plane: None,
    };
    // one batch, as sketch.make sends it: its relations and dimensions name
    // the shapes by their place in it; refused (a relation of a spline's
    // control points, which only a sketch shows), the shapes alone. Showing
    // a spline's control points is the user's sketch's, never the outline's
    let shapes: Vec<_> = drawing
        .ops
        .into_iter()
        .filter(|op| !matches!(op, cad_protocol::sketch::SketchOp::ShowControlPoints { .. }))
        .collect();
    let mut all = shapes.clone();
    all.extend(drawing.related);
    all.extend(drawing.dimensions.into_iter().map(|(op, _)| op));
    if ops::apply(&mut state, all, &mut ctx).is_err() {
        let _ = ops::apply(&mut state, shapes, &mut ctx);
    }
    place_dimensions(&mut state);
    state
}

/// The outline's linear dimensions placed a fifth of its size out from it,
/// away from its middle: by default they sit as near as its relations'
/// glyphs, which then cover their values.
fn place_dimensions(state: &mut cad_protocol::sketch::SketchState) {
    use cad_sketch::dimension::{self, DimSpec};
    let model = cad_sketch::SketchModel::new(state.clone());
    let Some([lo, hi]) = model.bounds() else {
        return;
    };
    let centre = [(lo[0] + hi[0]) / 2., (lo[1] + hi[1]) / 2.];
    let out = 0.22 * (hi[0] - lo[0]).max(hi[1] - lo[1]).max(5.);
    for c in &mut state.constraints {
        let Some(spec) = DimSpec::from_constraint(c).filter(|_| c.label.is_none()) else {
            continue;
        };
        if spec.is_angle() || dimension::round_dimension(&model, &spec, None).is_some() {
            continue;
        }
        let Some((a, b, u)) = dimension::linear_ends(&model, &spec) else {
            continue;
        };
        let mid = [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.];
        let mut n = [-u[1], u[0]];
        if n[0] * (mid[0] - centre[0]) + n[1] * (mid[1] - centre[1]) < 0. {
            n = [-n[0], -n[1]];
        }
        let at = [mid[0] + n[0] * out, mid[1] + n[1] * out];
        c.label = dimension::label_at(&model, &spec, at);
    }
}

/// The plane an outline goes on, by what the tree calls it or its name.
/// Its name, what the tree calls it, and its frame.
pub(crate) fn outline_plane(
    d: &OpenDocument,
    on: &str,
) -> Option<(ObjectName, String, [glam::DVec3; 4])> {
    let plane = d
        .state
        .part
        .as_ref()?
        .planes
        .iter()
        .find(|p| p.kept_label.eq_ignore_ascii_case(on) || p.name.0 == on)?;
    Some((
        plane.name.clone(),
        plane.kept_label.clone(),
        plane.frame.map(glam::DVec3::from_array),
    ))
}

/// The guide as the agent reads it.
pub(crate) fn guide_said(g: &Guide) -> Value {
    let Some(plan) = g.plan.as_ref() else {
        return json!({ "state": g.now.word() });
    };
    let mut out = json!({
        "title": plan.title,
        "of": plan.steps.len(),
        "state": g.now.word(),
    });
    if let Some((i, step)) = g.step() {
        out["step"] = json!(i + 1);
        out["say"] = json!(step.say);
    }
    let why = g.now.why();
    if !why.is_empty() {
        out["why"] = json!(why);
    }
    if let Some(label) = g.made_label().filter(|_| g.now == Now::Done) {
        out["made"] = json!(label);
    }
    out
}

impl AppState {
    /// The guide of `doc`, when one shows.
    pub(crate) fn guide_of(&self, doc: DocId) -> Option<&Guide> {
        self.show_me.guide.as_ref().filter(|g| g.doc == doc)
    }

    /// Takes in what the guide's document holds now; whether what the guide
    /// shows changed. Its document closed, the guide ends.
    fn guide_look(&mut self) -> bool {
        let Some(doc) = self.show_me.guide.as_ref().map(|g| g.doc) else {
            return false;
        };
        // the sketches' curves, while any step is an outline: one done
        // stays done only while they still lie on it, so they are looked
        // at on every step, not only the outline's
        let curves = self
            .show_me
            .guide
            .as_ref()
            .and_then(|g| g.plan.as_ref())
            .is_some_and(|p| p.steps.iter().any(|s| matches!(s.aim, Aim::Outline { .. })));
        let Some(seen) = self.doc(doc).map(|d| seen_of(d, curves)) else {
            self.show_me.guide = None;
            self.show_me.told.push((doc, Told::Ended));
            return true;
        };
        // each outline's sketch once kept: what a later step's pick of what
        // it makes is
        let kept: Vec<(usize, ObjectName, String)> =
            match (self.doc(doc), self.show_me.guide.as_ref()) {
                (Some(d), Some(g)) => g
                    .outlines
                    .iter()
                    .filter(|(i, _)| !g.made_of.contains_key(i))
                    .filter_map(|(i, o)| {
                        let drawn = d.sketches.iter().find(|(_, (state, frame))| {
                            let curves: Vec<_> = state
                                .geometry
                                .iter()
                                .filter_map(|g| crate::show_me::Curve::of(&g.geometry, frame))
                                .collect();
                            o.drawn(&curves)
                        });
                        // passed by Next, drawn otherwise: the newest sketch on its
                        // plane made since the plan came
                        let name = match drawn {
                            Some((name, _)) => name,
                            None if g.acked.get(*i).copied().unwrap_or(false) => d
                                .sketches
                                .iter()
                                .filter(|(n, (_, frame))| !g.had.contains(*n) && o.on(frame))
                                .map(|(n, _)| n)
                                .max_by_key(|n| seen.features.iter().position(|f| &f.0 == *n))?,
                            None => return None,
                        };
                        let label = seen
                            .features
                            .iter()
                            .find(|f| &f.0 == name)
                            .map_or_else(|| name.to_string(), |f| f.1.clone());
                        Some((*i, name.clone(), label))
                    })
                    .collect(),
                _ => vec![],
            };
        let Some(g) = self.show_me.guide.as_mut() else {
            return false;
        };
        let any_kept = !kept.is_empty();
        for (i, name, label) in kept {
            g.kept(i, name, label);
        }
        if g.seen == seen && !any_kept {
            return false;
        }
        g.update(seen);
        true
    }

    /// After command `id` ran: the guide looks again, and a command step it
    /// was on is done.
    pub(crate) fn guide_after(&mut self, id: &str, ran: bool) {
        if self.show_me.guide.is_none() && self.show_me.waits.is_empty() {
            self.guide_light();
            return;
        }
        self.guide_look();
        if ran && let Some(g) = self.show_me.guide.as_mut() {
            g.ran(id);
        }
        self.guide_answer_waits(Instant::now());
        self.guide_light();
    }

    /// Each tick: what changed without a command (a reply, a value typed),
    /// and the waits whose time is up.
    pub(crate) fn guide_tick(&mut self, now: Instant) -> bool {
        let lit = self.guide_light();
        if self.show_me.guide.is_none() && self.show_me.waits.is_empty() {
            return lit;
        }
        let changed = self.guide_look();
        self.guide_answer_waits(now);
        changed | self.guide_light() | lit
    }

    /// What the step says to click, set on its document to be lit
    /// (`tool_lit::sync_guide`), and taken off every other; whether any
    /// changed.
    fn guide_light(&mut self) -> bool {
        let want = self.show_me.guide.as_ref().and_then(|g| {
            // an outline's plane, until its sketch starts
            if let Some(Phase::Plane | Phase::NewSketch) = g.phase() {
                let (i, _) = g.live()?;
                let plane = g.outlines.get(&i)?.plane.clone();
                return Some((
                    g.doc,
                    vec![cad_core::ids::ElementRef {
                        object: plane,
                        element: ElementName::default(),
                    }],
                ));
            }
            let (i, step) = g.shown()?;
            matches!(step.aim, Aim::Pick { .. })
                .then(|| (g.doc, g.refs.get(i).cloned().unwrap_or_default()))
        });
        let outline = self
            .show_me
            .guide
            .as_ref()
            .and_then(|g| Some((g.doc, g.outline()?.clone())));
        let mut changed = false;
        for d in &mut self.documents {
            let refs = match &want {
                Some((doc, refs)) if *doc == d.id => refs.clone(),
                _ => vec![],
            };
            if d.guide_refs != refs {
                d.guide_refs = refs;
                changed = true;
            }
            let o = outline
                .as_ref()
                .filter(|(doc, _)| *doc == d.id)
                .map(|(_, o)| o.clone());
            if d.guide_outline != o {
                d.guide_outline_editor = o
                    .as_ref()
                    .map(|o| crate::sketch_edit::Editor::new(o.state.clone()));
                d.guide_outline = o;
                changed = true;
            }
        }
        changed
    }

    /// Show It: the view turned to what the step says to click, as Zoom to
    /// Selection frames the selection.
    fn guide_show_target(&mut self) -> Result<(), cad_words::Text> {
        let now = Instant::now();
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::NO_PART_SHOWS))?;
        let (lo, hi) = d
            .guide_bounds
            .ok_or(cad_words::Text::from(words::THIS_STEP_HAS_NOTHING_TO_SHOW))?;
        let pad = ((hi - lo).length() * 0.6).max(10.);
        let mut to = d.camera_next();
        to.fit(lo - glam::DVec3::splat(pad), hi + glam::DVec3::splat(pad));
        d.animate_to(to, crate::app_state::SNAP_DURATION, now);
        Ok(())
    }

    /// A plan shown for `doc`: what the agent said before is forgotten.
    pub(crate) fn guide_show(
        &mut self,
        doc: DocId,
        plan: cad_script::show_me::Plan,
        refs: Vec<Vec<cad_core::ids::ElementRef>>,
    ) -> Value {
        let seen = self.doc(doc).map(|d| seen_of(d, true)).unwrap_or_default();
        let outlines = self
            .doc(doc)
            .map_or_else(Default::default, |d| outlines_of(d, &plan));
        let called = self.doc(doc).map_or_else(Default::default, |d| {
            refs.iter()
                .flatten()
                .map(|r| (r.object.clone(), called_of(d, &r.object)))
                .collect()
        });
        self.show_me.told.retain(|(d, _)| *d != doc);
        let view = self.guide_of(doc).map(|g| g.view).unwrap_or_default();
        let mut g = Guide::planning(doc);
        g.view = view;
        g.outlines = outlines;
        g.show(plan, refs, called, seen);
        let said = guide_said(&g);
        self.show_me.guide = Some(g);
        said
    }

    /// The tool open in `doc` closed (`finish_feature`): with OK (`kept`),
    /// the guide's step that opened it is done.
    pub(crate) fn guide_closed(
        &mut self,
        doc: DocId,
        tool: &str,
        kept: bool,
        made: Option<ObjectName>,
    ) {
        if let Some(g) = self.show_me.guide.as_mut().filter(|g| g.doc == doc) {
            g.closed(tool, kept, made);
        }
    }

    /// The guide ended, by the user (`told`, for the agent) or by the agent.
    pub(crate) fn guide_end(&mut self, told: bool) {
        let Some(g) = self.show_me.guide.take() else {
            return;
        };
        if told {
            self.show_me.told.push((g.doc, Told::Ended));
        }
        self.guide_answer_waits(Instant::now());
    }

    /// Answers each wait whose answer is in: something the user did, a
    /// move from where it was asked, or its time up.
    pub(crate) fn guide_answer_waits(&mut self, now: Instant) {
        let mut i = 0;
        while i < self.show_me.waits.len() {
            let w = &self.show_me.waits[i];
            let doc = w.doc;
            let guide = self.show_me.guide.as_ref().filter(|g| g.doc == doc);
            let told = self.show_me.told.iter().position(|(d, _)| *d == doc);
            let said = match (told, guide) {
                (Some(k), g) => {
                    let (_, told) = self.show_me.told.remove(k);
                    let mut said = g.map_or_else(|| json!({}), guide_said);
                    match told {
                        Told::Asked(why) => {
                            said["state"] = json!("asked");
                            said["why"] = json!(why);
                        }
                        Told::Ended => said = json!({ "state": "ended" }),
                    }
                    Some(said)
                }
                (None, None) => Some(json!({ "state": "none" })),
                (None, Some(g)) if g.now != w.from || now >= w.until => Some(guide_said(g)),
                (None, Some(_)) => None,
            };
            match said {
                Some(said) => {
                    let w = self.show_me.waits.remove(i);
                    let _ = w.answer.send(Answer::done(w.id, said));
                }
                None => i += 1,
            }
        }
    }

    /// `guide.wait` of `doc`, answered when where the user is changes or in
    /// `seconds`.
    pub(crate) fn guide_wait(
        &mut self,
        doc: DocId,
        id: u64,
        seconds: f64,
        answer: crossbeam_channel::Sender<Answer>,
    ) {
        let from = self.guide_of(doc).map_or(Now::Planning, |g| g.now.clone());
        let until = Instant::now() + std::time::Duration::from_secs_f64(seconds);
        self.show_me.waits.push(Wait {
            answer,
            id,
            doc,
            from,
            until,
        });
        self.guide_answer_waits(Instant::now());
    }

    /// What the guide's card says, when one shows over the document
    /// showing.
    pub(crate) fn guide_card(&self) -> Option<Card> {
        let g = self.show_me.guide.as_ref()?;
        if self.active().map(|d| d.id) != Some(g.doc) {
            return None;
        }
        let who = self.show_me.agent.unwrap_or(words::THE_AGENT.text());
        let Some(plan) = g.plan.as_ref().filter(|_| !g.asked) else {
            return Some(Card {
                title: g
                    .plan
                    .as_ref()
                    .map_or_else(|| words::SHOW_ME_HOW.text().to_owned(), |p| p.title.clone()),
                planning: Some(match g.asked {
                    true => words::who_is_making_a_new_plan(&who).to_string(),
                    false => words::who_is_making_a_plan(&who).to_string(),
                }),
                ..Card::default()
            });
        };
        let n = plan.steps.len();
        let at = g.now.step();
        let mark = |i: usize| match (g.looking, at, &g.now) {
            (Some(k), ..) if i == k => Mark::Now,
            (_, _, Now::Done) => Mark::Done,
            (_, Some(a), _) if i < a => Mark::Done,
            (None, Some(a), _) if i == a => Mark::Now,
            _ => Mark::Next,
        };
        let marks: Vec<Mark> = (0..n).map(mark).collect();
        let rows = plan
            .steps
            .iter()
            .enumerate()
            .map(|(i, s)| Row {
                n: i + 1,
                text: s.say.clone(),
                mark: marks[i],
            })
            .collect();
        let mut card = Card {
            title: plan.title.clone(),
            step_line: match g.looking.or(at) {
                Some(i) => words::step_i_of_n(&(i + 1), &n).to_string(),
                None => words::n_of_n_done(&n).to_string(),
            },
            marks,
            view: g.view,
            rows,
            back: g.view == View::Step && g.can_back(),
            ..Card::default()
        };
        if let Some((_, step)) = g.looked().or_else(|| g.step()) {
            card.text = step.say.clone();
            card.tip = step.tip.clone();
        }
        // a step gone back to: done, and Next goes on
        if g.looked().is_some() {
            card.looked = true;
            card.next = true;
            card.next_main = true;
            return Some(card);
        }
        // Next on every step, the user's to pass whether or not the app sees
        // it done; the main button only where
        // the step has nothing to click
        card.next = matches!(g.now, Now::Step(_) | Now::Off(..) | Now::Lost(..));
        let key =
            |command: &str, or: &str| self.key_label(command).unwrap_or_else(|| or.to_owned());
        match &g.now {
            Now::Off(i, open) => {
                let wanted = plan.steps[*i]
                    .tool
                    .map_or(words::ANOTHER_TOOL.text(), |t| t.title.text());
                card.warn = Some((
                    words::open_is_open_this_step_needs(&open, &wanted).to_string(),
                    words::press_cancel_to_cancel_open(&key("feature.cancel", "Esc"), &open)
                        .to_string(),
                ));
                card.ask = Some(words::tells_who_what_happened_in_the(&who).to_string());
            }
            Now::Lost(_, what) => {
                card.warn = Some((
                    words::what_was_deleted_and_the_plan(&what).to_string(),
                    words::undo_the_delete_undo_or_ask(&key(
                        "edit.undo",
                        cad_words::command_title("edit.undo").unwrap_or_default(),
                    ))
                    .to_string(),
                ));
                card.ask = Some(words::tells_who_what_happened_in_the(&who).to_string());
            }
            Now::Done => {
                card.close = true;
                card.done = Some(match g.made_label() {
                    Some(made) => (
                        words::done_made_is_in_the_features(&made).to_string(),
                        words::double_click_made_to_change_it(&made).to_string(),
                    ),
                    None => (words::DONE.text().to_owned(), String::new()),
                });
            }
            Now::Step(i) => {
                card.next_main =
                    matches!(plan.steps[*i].aim, Aim::Note | Aim::Option { to: None, .. });
                card.can_do = self.guide_does(g, *i);
                if let Some(phase) = g.phase() {
                    let plane = g.outlines.get(i).map_or("", |o| o.plane_label.as_str());
                    let title =
                        |id: &str| self.commands.get(id).map_or(id, |c| c.title()).to_owned();
                    card.how = Some(match phase {
                        Phase::Plane => words::click_plane_then_new_sketch(&plane).to_string(),
                        Phase::NewSketch => match self.key_label("sketch.new") {
                            Some(k) => words::click_new_sketch_or_press_k(&k).to_string(),
                            None => words::CLICK_NEW_SKETCH.text().to_owned(),
                        },
                        Phase::Draw(tool) => {
                            // what the tool takes after it is chosen: a
                            // Bezier ends at ↵, a text is typed first
                            let shapes = match &plan.steps[*i].aim {
                                Aim::Outline { shapes, .. } => Some(shapes),
                                _ => None,
                            };
                            let then = match (tool, shapes.and_then(cad_script::show_me::text_of)) {
                                ("sketch.text", Some((words, height))) => {
                                    words::type_words_height_mm_high_then(
                                        &(crate::show_me::typed(height)),
                                        &words,
                                    )
                                    .to_string()
                                }
                                ("sketch.bezier", _) => {
                                    words::CLICK_THE_OUTLINES_POINTS_IN_THE.text().to_owned()
                                }
                                _ => words::CLICK_THE_OUTLINES_POINTS_IN_THE_2.text().to_owned(),
                            };
                            match g.seen.sketch.as_ref().and_then(|s| s.tool) == Some(tool) {
                                true => {
                                    let mut c = then.chars();
                                    c.next().map_or(String::new(), |f| {
                                        f.to_uppercase().chain(c).collect::<String>() + "."
                                    })
                                }
                                false => {
                                    words::click_tool_then_then(&then, &title(tool)).to_string()
                                }
                            }
                        }
                        Phase::Define(n) => {
                            words::add_the_relations_and_dimensions_shown(n).to_string()
                        }
                        Phase::Exit => words::CLICK_EXIT_SKETCH_TO_KEEP_THE.text().to_owned(),
                        Phase::Elsewhere => {
                            words::click_exit_sketch_this_sketch_is(&plane).to_string()
                        }
                    });
                    match phase {
                        Phase::Define(_) | Phase::Exit => {
                            card.can_do = Some(words::CLICKS_EXIT_SKETCH.text().into());
                        }
                        Phase::Draw(_) | Phase::Elsewhere => {
                            card.can_do = None;
                            card.do_waits = Some(words::DRAW_IT_BY_HAND_WHILE_A.text().into());
                        }
                        Phase::Plane | Phase::NewSketch => {}
                    }
                }
                card.refused = g
                    .refused
                    .as_ref()
                    .filter(|(k, _)| k == i)
                    .map(|(_, why)| why.clone());
            }
            Now::Planning => {}
        }
        Some(card)
    }

    /// What Do This Step for Me does on step `i`, as its tooltip says it;
    /// none where the plan does not say enough to do it.
    fn guide_does(&self, g: &Guide, i: usize) -> Option<String> {
        let step = g.plan.as_ref()?.steps.get(i)?;
        let title = |id: &str| self.commands.get(id).map_or(id, |c| c.title()).to_owned();
        // a reference image's picture is the user's own file
        if step
            .tool
            .is_some_and(|t| t.id == cad_tools::REFERENCE_IMAGE.id)
            && matches!(step.aim, Aim::Pick { input: "image", .. })
        {
            return Some(words::OPENS_THE_PANEL_TO_CHOOSE_THE.text().to_owned());
        }
        Some(match &step.aim {
            Aim::Tool(id, _) => words::opens_id(&title(*id)).to_string(),
            Aim::Command(id) => words::runs_id(&title(*id)).to_string(),
            Aim::Pick { input, .. } => {
                let refs = g.refs.get(i).filter(|r| !r.is_empty())?;
                let what = match step.label.is_empty() {
                    false => step.label.clone(),
                    true => {
                        let names: Vec<String> =
                            refs.iter()
                                .map(|r| {
                                    let called = g
                                        .called
                                        .get(&r.object)
                                        .cloned()
                                        .unwrap_or_else(|| r.object.to_string());
                                    match r.element.0.is_empty() {
                                        true => called,
                                        false => words::called_s_element(&called, &r.element.0)
                                            .to_string(),
                                    }
                                })
                                .collect();
                        cad_words::and_list(&names)
                    }
                };
                let box_label = step
                    .tool
                    .and_then(|t| t.inputs.iter().find(|x| x.id == *input))
                    .map_or(*input, |x| x.label.text());
                words::puts_what_in_the_box_label(&box_label, &what).to_string()
            }
            Aim::Value { param, to: Some(v) } => {
                let value = crate::show_me::typed(*v);
                match step
                    .tool
                    .and_then(|t| t.params.iter().find(|p| p.id == *param))
                {
                    // chosen on its row of buttons, not typed
                    Some(p) if !p.presets.is_empty() => {
                        words::sets_label_to_label2(p.label, &value).to_string()
                    }
                    p => {
                        let label = p.map_or(*param, |p| p.label.text());
                        words::types_typed_in_label(&label, &value).to_string()
                    }
                }
            }
            Aim::Option {
                option,
                to: Some(to),
            } => {
                let opt = step
                    .tool
                    .and_then(|t| t.options.iter().find(|o| o.id == *option))?;
                match to {
                    Choice::On(true) => words::turns_label_on(opt.label).to_string(),
                    Choice::On(false) => words::turns_label_off(opt.label).to_string(),
                    Choice::Is(id) => {
                        let label = match &opt.kind {
                            OptKind::OneOf { choices, .. } => choices
                                .iter()
                                .find(|c| c.id == *id)
                                .map_or(*id, |c| c.label.text()),
                            _ => *id,
                        };
                        words::sets_label_to_label2(opt.label, &label).to_string()
                    }
                }
            }
            Aim::Ok => words::CLICKS_OK.text().to_owned(),
            Aim::Outline { on, .. } => words::makes_the_sketch_on_on(&on).to_string(),
            Aim::Value { to: None, .. } | Aim::Option { to: None, .. } | Aim::Note => {
                return None;
            }
        })
    }

    /// The guide's commands: its card's buttons.
    pub(crate) fn show_me_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        Some(match id {
            "guide.show_target" => self.guide_show_target(),
            "guide.ask" => self.guide_ask(),
            "guide.end" => {
                self.guide_end(true);
                Ok(())
            }
            "guide.back" => match self.show_me.guide.as_mut().map(Guide::back) {
                Some(true) => Ok(()),
                Some(false) => Err(words::THERE_IS_NO_STEP_BEFORE_THIS.into()),
                None => Err(words::NO_GUIDE_IS_SHOWING.into()),
            },
            "guide.next" => match self.show_me.guide.as_mut().map(Guide::next) {
                Some(true) => {
                    self.guide_answer_waits(Instant::now());
                    Ok(())
                }
                Some(false) => Err(words::THERE_IS_NO_STEP_TO_GO.into()),
                None => Err(words::NO_GUIDE_IS_SHOWING.into()),
            },
            "guide.view" => {
                let view = match args.get("view").and_then(Value::as_str) {
                    Some("list") => View::List,
                    _ => View::Step,
                };
                if let Some(g) = self.show_me.guide.as_mut() {
                    g.view = view;
                }
                Ok(())
            }
            "guide.do_step" => {
                let done = self.guide_do_step();
                if let Some(g) = self.show_me.guide.as_mut() {
                    g.refused = done
                        .as_ref()
                        .err()
                        .and_then(|why| Some((g.now.step()?, why.clone())));
                }
                done
            }
            _ => return None,
        })
    }

    /// Ask for a New Plan: the agent hears where the plan stopped fitting
    /// (its `guide.wait` answers "asked"), and the card says a new plan is
    /// being made until it comes.
    fn guide_ask(&mut self) -> Result<(), cad_words::Text> {
        let g = self
            .show_me
            .guide
            .as_mut()
            .ok_or(cad_words::Text::from(words::NO_GUIDE_IS_SHOWING))?;
        let why = match g.now.why() {
            why if why.is_empty() => words::THE_USER_ASKED_FOR_A_NEW.text().to_owned(),
            why => why,
        };
        let step = g.now.step().map(|i| i + 1);
        g.asked = true;
        let doc = g.doc;
        let why = match step {
            Some(n) => words::why_at_step_n(&n, &why).to_string(),
            None => why,
        };
        self.show_me.told.push((doc, Told::Asked(why)));
        self.guide_answer_waits(Instant::now());
        Ok(())
    }

    /// Do This Step for Me: the step done through the commands its clicks
    /// run, each a step of Undo as the user's would be.
    fn guide_do_step(&mut self) -> Result<(), cad_words::Text> {
        let g = self
            .show_me
            .guide
            .as_ref()
            .ok_or(cad_words::Text::from(words::NO_GUIDE_IS_SHOWING))?;
        let (i, step) = g
            .live()
            .ok_or(cad_words::Text::from(words::THIS_STEP_CANNOT_BE_DONE_FOR))?;
        let aim = step.aim.clone();
        let refs = g.refs.get(i).cloned().unwrap_or_default();
        let called = g.called.clone();
        let tool = step.tool;
        let g_phase = g.phase();
        // Reference Image's steps, through its own commands
        if tool.is_some_and(|t| t.id == cad_tools::REFERENCE_IMAGE.id)
            && !matches!(aim, Aim::Tool(..) | Aim::Command(_))
        {
            return self.ref_image_do_step(aim, &refs);
        }
        match aim {
            Aim::Tool(id, _) | Aim::Command(id) => self.execute(CommandId(id), Value::Null),
            Aim::Pick { input, .. } => {
                if refs.is_empty() {
                    return Err(words::THIS_STEP_DOES_NOT_SAY_WHAT.into());
                }
                self.execute(CommandId("feature.pick_box"), json!({ "input": input }))?;
                let box_label = tool
                    .and_then(|t| t.inputs.iter().find(|x| x.id == input))
                    .map_or(input, |x| x.label.text());
                for r in refs {
                    // a pick the box holds already stays in: itself, or a
                    // face of the feature named whole
                    let held = self
                        .active()
                        .and_then(|d| d.feature_tool.as_ref())
                        .and_then(|t| t.contract.as_ref())
                        .is_some_and(|on| {
                            on.inputs.of(input).iter().any(|p| {
                                (p.at.object == r.object && p.at.element.0 == r.element.0)
                                    || (r.element.0.is_empty()
                                        && p.made_by.as_ref() == Some(&r.object))
                            })
                        });
                    if held {
                        continue;
                    }
                    // a whole object (a feature, a sketch, a body) as its
                    // row in the tree is clicked: no element at all
                    let mut args = json!({ "object": r.object.to_string() });
                    if !r.element.0.is_empty() {
                        args["element"] = json!(r.element.0);
                    }
                    // a box that takes features by their faces (a pattern's,
                    // beside its bodies) takes no row: one of its faces
                    if !self.click_would(&args).takes()
                        && r.element.0.is_empty()
                        && let Some((body, face)) = self
                            .active()
                            .and_then(|d| d.faces_made_by(&r.object).next().cloned())
                    {
                        args = json!({ "object": body.to_string(), "element": face.0 });
                    }
                    if !self.click_would(&args).takes() {
                        let what = called
                            .get(&r.object)
                            .cloned()
                            .unwrap_or_else(|| r.object.to_string());
                        return Err(words::the_box_label_box_does_not(&box_label, &what));
                    }
                    self.execute(CommandId("selection.set"), args)?;
                }
                Ok(())
            }
            // offered as buttons, no field to type into (`Param::presets`)
            Aim::Value { param, to: Some(v) }
                if tool
                    .and_then(|t| t.params.iter().find(|p| p.id == param))
                    .is_some_and(|p| !p.presets.is_empty()) =>
            {
                self.execute(CommandId("feature.option"), json!({ param: v }))
            }
            Aim::Value { param, to: Some(v) } => {
                let t = self
                    .active_mut()
                    .and_then(|d| d.feature_tool.as_mut())
                    .ok_or(cad_words::Text::from(words::OPEN_THE_TOOL_FIRST))?;
                // the tool's main value is its field 0, which `field_of`
                // leaves to the caller
                let main = t
                    .contract
                    .as_ref()
                    .and_then(|on| on.tool.params.iter().find(|p| p.id == param))
                    .is_some_and(|p| p.main);
                let field = crate::tool_bind::field_of(t, param)
                    .or(main.then_some(0))
                    .ok_or(cad_words::Text::from(words::THAT_VALUE_IS_NOT_IN_THE))?;
                t.focus_field(field);
                if t.entry.is_none() {
                    return Err(words::THAT_VALUE_FOLLOWS_A_VARIABLE_CHANGE.into());
                }
                for c in crate::show_me::typed(v).chars() {
                    t.type_char(c);
                }
                t.tab();
                self.flush_feature();
                Ok(())
            }
            Aim::Option {
                option,
                to: Some(to),
            } => {
                let value = match to {
                    Choice::On(on) => json!(on),
                    Choice::Is(id) => json!(id),
                };
                self.execute(CommandId("feature.option"), json!({ option: value }))
            }
            Aim::Ok => self.execute(CommandId("feature.accept"), Value::Null),
            Aim::Outline { .. } if matches!(g_phase, Some(Phase::Exit | Phase::Define(_))) => {
                self.execute(CommandId("sketch.exit"), Value::Null)
            }
            Aim::Outline { .. } if matches!(g_phase, Some(Phase::Draw(_) | Phase::Elsewhere)) => {
                Err(words::DRAW_IT_BY_HAND_WHILE_A.into())
            }
            Aim::Outline {
                on,
                shapes,
                relations,
                dimensions,
                ..
            } => {
                let mut args = json!({ "on": on, "shapes": shapes });
                if !relations.is_null() {
                    args["relations"] = relations;
                }
                if !dimensions.is_null() {
                    args["dimensions"] = dimensions;
                }
                self.execute(
                    CommandId("model.change"),
                    json!({ "do": "sketch.make", "args": args }),
                )
            }
            Aim::Value { to: None, .. } | Aim::Option { to: None, .. } | Aim::Note => {
                Err(words::THIS_STEP_IS_DONE_BY_DOING.into())
            }
        }
    }

    /// The words beside what the step says to click in the view (empty
    /// for none): an outline's plane by what the tree calls it until its
    /// sketch starts, else the step's label.
    pub(crate) fn guide_label(&self) -> Option<String> {
        let g = self.show_me.guide.as_ref()?;
        if let Some(Phase::Plane | Phase::NewSketch) = g.phase() {
            let (i, _) = g.live()?;
            return Some(g.outlines.get(&i)?.plane_label.clone());
        }
        Some(g.shown()?.1.label.clone())
    }

    /// What the guide rings now, over the document showing, and its ring.
    pub(crate) fn guide_target(&self) -> Option<(Target, Ring)> {
        let g = self.show_me.guide.as_ref()?;
        if self.active().map(|d| d.id) != Some(g.doc) || g.asked {
            return None;
        }
        let ring = |n: usize| Ring {
            n: Some(n + 1),
            words: None,
        };
        let target = |aim: &Aim| match aim {
            Aim::Tool(id, _) | Aim::Command(id) => Some(Target::Command(*id)),
            Aim::Pick { input, .. } => Some(Target::Input(*input)),
            Aim::Value { param, .. } => Some(Target::Param(*param)),
            Aim::Option { option, .. } => Some(Target::Option(*option)),
            Aim::Ok => Some(Target::Ok),
            Aim::Note | Aim::Outline { .. } => None,
        };
        if let Some((k, step)) = g.looked() {
            return Some((target(&step.aim)?, ring(k)));
        }
        // an outline's sketch, a click at a time: the plane, New Sketch,
        // the drawing tool (none once it is active), Exit Sketch
        if let Some(phase) = g.phase() {
            let (i, _) = g.live()?;
            let target = match phase {
                Phase::Plane => Target::Feature(g.outlines.get(&i)?.plane.clone()),
                Phase::NewSketch => Target::Command("sketch.new"),
                Phase::Draw(tool) => {
                    if g.seen.sketch.as_ref().and_then(|s| s.tool) == Some(tool) {
                        return None;
                    }
                    Target::Command(tool)
                }
                // Automode Dimension while the outline has sizes to add
                Phase::Define(_)
                    if g.outlines.get(&i).is_some_and(|o| {
                        o.state.constraints.iter().any(|c| c.kind.is_dimensional())
                    }) =>
                {
                    Target::Command("constraint.dimension")
                }
                Phase::Define(_) | Phase::Exit | Phase::Elsewhere => Target::Command("sketch.exit"),
            };
            return Some((target, ring(i)));
        }
        match &g.now {
            Now::Step(i) => {
                let step = g.plan.as_ref()?.steps.get(*i)?;
                Some((target(&step.aim)?, ring(*i)))
            }
            Now::Off(i, _) => Some((Target::Cancel, ring(*i))),
            Now::Done => Some((
                Target::Feature(g.made.clone()?),
                Ring {
                    n: None,
                    words: Some((words::DOUBLE_CLICK_TO_EDIT.text().into(), Side::Right)),
                },
            )),
            Now::Lost(..) | Now::Planning => None,
        }
    }

    /// The ring `target` is drawn with, when the guide rings it.
    pub(crate) fn guide_ringed(&self, target: &Target) -> Option<Ring> {
        let (now, ring) = self.guide_target()?;
        (now == *target).then_some(ring)
    }
}
