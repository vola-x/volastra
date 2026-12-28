//! Show Me How through the app: a plan sent as an agent
//! sends it, the user's clicks as commands, the card and the rings read as
//! the views draw them, and what the agent hears. An outline's sketch is led
//! on the mock kernel, which solves sketches as the engine does; a whole plan
//! done by Do This Step for Me, and a body clicked into a pattern, need
//! solids, so they are asked of the app's engine (`super::tests::engine`).

use super::tests::{ask, done, engine, volumes};
use super::*;
use crate::files::tests::{draw_line, run, state};
use crate::show_me::{Now, Phase, Target};
use cad_core::document::OriginPlane;
use std::sync::atomic::{AtomicU64, Ordering};

/// `action` sent as the socket sends it, not waited for: a `guide.wait`
/// held while the user goes on.
fn send(s: &mut AppState, action: &str, args: Value) -> crossbeam_channel::Receiver<Answer> {
    static ID: AtomicU64 = AtomicU64::new(1_000_000);
    let (answer, answered) = crossbeam_channel::unbounded();
    let request = Request {
        id: ID.fetch_add(1, Ordering::Relaxed),
        action: action.to_owned(),
        doc: None,
        terminal: None,
        args,
    };
    s.script
        .heard_tx
        .send(socket::Heard { request, answer })
        .expect("the app hears");
    s.tick(Instant::now());
    answered
}

/// A new part, shown to the user as a guide is: commands are of it.
fn shown_part(s: &mut AppState) -> String {
    let made = done(s, "doc.new", json!({"show": true}), None);
    made["name"].as_str().expect("a name").to_owned()
}

/// A part shown with a block in it, Cube, made from the sketch Square:
/// 10 by 10 by 10, off the Z axis.
fn cube(s: &mut AppState) -> String {
    let p = shown_part(s);
    let doc = Some(p.as_str());
    done(
        s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "Square", "shapes": [{"rectangle": [[30, -5], [40, 5]]}]}),
        doc,
    );
    done(
        s,
        "feature.make",
        json!({"tool": "extrude", "name": "Cube", "distance": 10, "profile": "Square"}),
        doc,
    );
    p
}

/// What the guide's card says now.
fn card(s: &AppState) -> crate::show_me::Card {
    s.guide_card().expect("the card shows")
}

/// What the guide rings now.
fn ringed(s: &AppState) -> Option<Target> {
    s.guide_target().map(|(t, _)| t)
}

/// The step the user is on, counted from 1.
fn on(s: &AppState) -> Option<usize> {
    s.show_me.guide.as_ref()?.now.step().map(|i| i + 1)
}

fn phase(s: &AppState) -> Option<Phase> {
    s.show_me.guide.as_ref()?.phase()
}

/// An L on Top Plane from the origin, its relations and dimensions with
/// it, then a note.
fn ell() -> Value {
    json!({"title": "Draw an L", "steps": [
        {"say": "Draw an L from the origin: 40 along, then 20 up.",
         "outline": {"on": "Top Plane",
            "shapes": [{"line": [[0, 0], [40, 0]], "name": "a"},
                       {"line": [[40, 0], [40, 20]], "name": "b"}],
            "relations": [{"horizontal": "a"}, {"vertical": "b"}],
            "dimensions": [{"distance": "a", "value": 40}, {"distance": "b", "value": 20}]}},
        {"say": "Look at the sketch in the Features panel."}]})
}

/// An outline step leads the user through its sketch a click at a time,
/// ringing each: the plane, New Sketch, Line, Automode Dimension while it has
/// sizes to add. Drawn roughly is drawn over. Next and Do This Step for Me
/// never leave a sketch open; Exit Sketch keeps it, and the step is done.
/// The agent's wait answers as the step changes, and Back shows the step
/// done.
#[test]
fn an_outline_step_is_led_through_its_sketch() {
    let mut s = state();
    assert_eq!(
        done(&mut s, "guide.begin", json!({}), None),
        json!({"state": "planning"})
    );
    assert!(
        card(&s).planning.is_some(),
        "the card says a plan is coming"
    );
    done(&mut s, "guide.show", ell(), None);
    let top = s
        .active()
        .unwrap()
        .plane_object(OriginPlane::Top)
        .unwrap()
        .clone();
    assert_eq!(on(&s), Some(1));
    assert_eq!(phase(&s), Some(Phase::Plane));
    assert_eq!(
        card(&s).how.as_deref(),
        Some("Click Top Plane, then New Sketch.")
    );
    assert_eq!(ringed(&s), Some(Target::Feature(top.clone())));
    assert_eq!(s.guide_label().as_deref(), Some("Top Plane"));
    let wait = send(&mut s, "guide.wait", json!({"seconds": 300}));

    run(
        &mut s,
        "selection.set",
        json!({ "object": top.to_string() }),
    )
    .unwrap();
    assert_eq!(phase(&s), Some(Phase::NewSketch));
    assert_eq!(ringed(&s), Some(Target::Command("sketch.new")));
    assert!(card(&s).how.unwrap().starts_with("Click New Sketch"));

    run(&mut s, "sketch.new", Value::Null).unwrap();
    assert_eq!(phase(&s), Some(Phase::Draw("sketch.line")));
    assert_eq!(ringed(&s), Some(Target::Command("sketch.line")));
    let c = card(&s);
    assert_eq!(
        c.how.as_deref(),
        Some("Click Line, then click the outline's points in the order shown.")
    );
    assert!(
        c.next && !c.next_main,
        "Next passes it, the main button being the step's"
    );
    assert_eq!(
        c.do_waits.as_deref(),
        Some("Draw this yourself while a sketch is open")
    );
    assert_eq!(
        run(&mut s, "guide.do_step", Value::Null),
        Err(cad_words::Text::verbatim(
            "Draw this yourself while a sketch is open"
        ))
    );

    // drawn roughly, a millimetre or so off: the dimensions make it exact
    draw_line(&mut s, [0.0, 0.0], [41.0, 1.0]);
    assert_eq!(
        phase(&s),
        Some(Phase::Draw("sketch.line")),
        "one line of two"
    );
    draw_line(&mut s, [41.0, 1.0], [40.0, 21.0]);
    let Some(Phase::Define(free)) = phase(&s) else {
        panic!("drawn over, its sizes still to add: {:?}", phase(&s));
    };
    assert!(free > 0);
    assert_eq!(ringed(&s), Some(Target::Command("constraint.dimension")));
    let c = card(&s);
    assert!(
        c.how
            .unwrap()
            .starts_with("Add the relations and dimensions shown")
    );
    assert_eq!(c.can_do.as_deref(), Some("Clicks Exit Sketch"));
    assert!(wait.try_recv().is_err(), "still on step 1");

    // Exit Sketch, done for the user: kept, and the step is done
    run(&mut s, "guide.do_step", Value::Null).unwrap();
    assert!(
        s.active().unwrap().session().is_none(),
        "the sketch is kept"
    );
    assert_eq!(on(&s), Some(2));
    let heard = wait
        .try_recv()
        .expect("the wait answers as the step changes");
    assert_eq!(heard.result["state"], "step");
    assert_eq!(heard.result["step"], 2);
    assert_eq!(heard.result["of"], 2);
    let said = done(&mut s, "guide.state", json!({}), None);
    assert_eq!(said["say"], "Look at the sketch in the Features panel.");

    // Back: the step done, Next on to the one the user is on
    run(&mut s, "guide.back", Value::Null).unwrap();
    let c = card(&s);
    assert!(c.looked && c.next);
    assert_eq!(c.step_line, "Step 1 of 2");
    assert!(
        run(&mut s, "guide.back", Value::Null).is_err(),
        "nothing before step 1"
    );
    run(&mut s, "guide.next", Value::Null).unwrap();
    assert_eq!(card(&s).step_line, "Step 2 of 2");
    assert!(!card(&s).looked);

    run(&mut s, "guide.next", Value::Null).unwrap();
    assert_eq!(s.show_me.guide.as_ref().unwrap().now, Now::Done);
    let c = card(&s);
    assert!(c.close);
    assert_eq!(c.step_line, "2 of 2 done");
    assert_eq!(
        done(&mut s, "guide.wait", json!({"seconds": 0.05}), None)["state"],
        "done"
    );
    assert_eq!(
        done(&mut s, "guide.end", json!({}), None),
        json!({"ended": true})
    );
    assert!(s.guide_card().is_none());
    assert_eq!(
        done(&mut s, "guide.state", json!({}), None),
        json!({"state": "none"})
    );
}

/// Do This Step for Me on an outline step before its sketch starts makes
/// the sketch, one step of Undo; the step is done, and a later step's pick
/// of what it made names the sketch.
#[test]
fn an_outline_done_for_the_user_is_the_sketch_it_shows() {
    let mut s = state();
    done(
        &mut s,
        "guide.show",
        json!({"title": "Extrude a square", "steps": [
            {"say": "Draw a square on Top Plane.", "outline": {"on": "Top Plane",
                "shapes": [{"rectangle": [[0, 0], [20, 20]]}]}},
            {"say": "Click Extruded Boss/Base.", "command": "extrude"},
            {"say": "Click the square.", "pick": "profile", "elements": {"step": 1}}]}),
        None,
    );
    let undo = s.active().unwrap().state.undo.len();
    assert_eq!(
        card(&s).can_do.as_deref(),
        Some("Makes the sketch on Top Plane")
    );
    run(&mut s, "guide.do_step", Value::Null).unwrap();
    let d = s.active().unwrap();
    assert_eq!(d.state.undo.len(), undo + 1, "one step of Undo");
    assert!(d.session().is_none());
    assert_eq!(on(&s), Some(2));
    let g = s.show_me.guide.as_ref().unwrap();
    let sketch = g.made_of.get(&0).expect("the sketch it kept").clone();
    assert_eq!(g.refs[2].first().map(|r| &r.object), Some(&sketch));
    assert_eq!(ringed(&s), Some(Target::Command("feature.extrude")));
}

/// The step the user is on, counted from 1, only while they are on it:
/// neither off the plan nor missing what it needs.
fn on_step(s: &AppState) -> Option<usize> {
    match s.show_me.guide.as_ref()?.now {
        Now::Step(i) => Some(i + 1),
        _ => None,
    }
}

/// A sketch drawn otherwise than its outline, in the part showing, passed by
/// Next, which shows on every step: the
/// sketch open is what the step made, for the step that picks it, and is
/// never taken as deleted, open or kept.
fn passed_by_next(s: &mut AppState) {
    done(
        s,
        "guide.show",
        json!({"title": "Extrude a square", "steps": [
            {"say": "Draw a square on Top Plane.", "outline": {"on": "Top Plane",
                "shapes": [{"rectangle": [[0, 0], [20, 20]]}]}},
            {"say": "Click Extruded Boss/Base.", "command": "extrude"},
            {"say": "Click the sketch.", "pick": "profile", "elements": {"step": 1}}]}),
        None,
    );
    let c = card(s);
    assert!(
        c.next && !c.next_main,
        "Next on a step with something to click"
    );
    let top = s
        .active()
        .unwrap()
        .plane_object(OriginPlane::Top)
        .unwrap()
        .clone();
    run(s, "selection.set", json!({ "object": top.to_string() })).unwrap();
    run(s, "sketch.new", Value::Null).unwrap();
    draw_line(s, [0.0, 0.0], [10.0, 30.0]);
    assert_eq!(phase(s), Some(Phase::Draw("sketch.rectangle")));
    let open = s
        .active()
        .unwrap()
        .session()
        .unwrap()
        .sketch
        .clone()
        .expect("its name");
    run(s, "guide.next", Value::Null).unwrap();
    assert_eq!(
        on_step(s),
        Some(2),
        "{:?}",
        s.show_me.guide.as_ref().unwrap().now
    );
    assert!(card(s).warn.is_none());
    let g = s.show_me.guide.as_ref().unwrap();
    assert_eq!(g.made_of.get(&0), Some(&open));
    assert_eq!(g.refs[2].first().map(|r| &r.object), Some(&open));
    run(s, "sketch.exit", Value::Null).unwrap();
    assert_eq!(
        on_step(s),
        Some(2),
        "kept, the guide stays where Next put it: {:?}",
        s.show_me.guide.as_ref().unwrap().now
    );
}

#[test]
fn a_sketch_drawn_otherwise_is_passed_by_next() {
    passed_by_next(&mut state());
}

/// The same on the app's engine, which lists a sketch only once it is kept.
#[test]
fn a_sketch_drawn_otherwise_is_passed_by_next_on_the_engine() {
    let mut s = engine();
    shown_part(&mut s);
    passed_by_next(&mut s);
}

/// An outline of `shape` alone in a new part, drawn as the guide leads the
/// user: the tool it rings, the text typed where the card says, the outline's
/// clicks in order where it shows them (round the way it goes, for a
/// Centrepoint Arc), ↵ where the card says, then Exit Sketch. What is wrong,
/// if the guide does not see it drawn over and the step done.
fn drawn_as_led(s: &mut AppState, shape: Value) -> Result<(), String> {
    const W: f64 = 1200.0;
    const H: f64 = 900.0;
    shown_part(s);
    let shapes = json!([shape]);
    done(
        s,
        "guide.show",
        json!({"title": "Draw it", "steps": [
            {"say": "Draw it on Top Plane.", "outline": {"on": "Top Plane", "shapes": shapes}},
            {"say": "Look at it."}]}),
        None,
    );
    let top = s
        .active()
        .unwrap()
        .plane_object(OriginPlane::Top)
        .unwrap()
        .clone();
    run(s, "selection.set", json!({ "object": top.to_string() })).map_err(|e| e.english())?;
    run(s, "sketch.new", Value::Null).map_err(|e| e.english())?;
    let Some(Phase::Draw(tool)) = phase(s) else {
        return Err(format!("not drawing: {:?}", phase(s)).into());
    };
    run(s, tool, Value::Null).map_err(|e| e.english())?;
    if let Some((words, _)) = cad_script::show_me::text_of(&shapes) {
        for c in words.chars() {
            s.text_input(&c.to_string(), Some(c), false);
        }
    }
    let o = s.show_me.guide.as_ref().unwrap().outlines[&0].clone();
    let m = crate::sketch_edit::Mods::default();
    let to = |s: &mut AppState, p: glam::DVec3| -> Result<(f64, f64), String> {
        let (x, y) = s
            .active()
            .unwrap()
            .camera
            .project(p, W, H)
            .ok_or("off screen")?;
        s.sketch_pointer_move(x, y, W, H, m);
        Ok((x, y))
    };
    for (k, p) in o.clicks.iter().enumerate() {
        // a Centrepoint Arc goes round the way the pointer does
        if tool == "sketch.arc_center" && k == 2 {
            let (g, _) = &o.geometry[0];
            let span = cad_sketch::edit::span(g);
            for j in 1..12 {
                if let Some(q) = cad_sketch::edit::point_at(g, span * j as f64 / 12.0) {
                    let [origin, x, y, _] = o.frame;
                    to(s, origin + x * q[0] + y * q[1])?;
                }
            }
        }
        let (x, y) = to(s, *p)?;
        s.sketch_click(x, y, W, H, m);
        s.settle();
    }
    if tool == "sketch.bezier" {
        s.text_input("enter", None, false);
        s.settle();
    }
    match phase(s) {
        // drawn over, nothing asked of it but its curves: Exit Sketch
        Some(Phase::Exit) => {}
        Some(Phase::Draw(t)) => {
            let drawn: Vec<String> = s.active().unwrap().editor.as_ref().map_or(vec![], |e| {
                e.model
                    .state
                    .geometry
                    .iter()
                    .map(|g| format!("{:?}", g.geometry))
                    .collect()
            });
            return Err(format!("still drawing with {t}, the sketch holding {drawn:?}").into());
        }
        other => return Err(format!("{other:?}, not Exit Sketch").into()),
    }
    run(s, "sketch.exit", Value::Null).map_err(|e| e.english())?;
    match on_step(s) {
        Some(2) => Ok(()),
        _ => Err(format!(
            "kept, the guide is at {:?}, not step 2",
            s.show_me.guide.as_ref().map(|g| g.now.clone())
        )
        .into()),
    }
}

/// Every kind of shape an outline takes, a Centrepoint Arc past a half turn
/// too.
fn every_shape() -> Vec<Value> {
    vec![
        json!({"rectangle": [[0, 0], [40, 20]]}),
        json!({"rectangle": {"centre": [10, 5], "size": [40, 20]}}),
        json!({"line": [[0, 0], [30, 10]]}),
        json!({"polyline": [[0, 0], [30, 0], [30, 20]]}),
        json!({"circle": {"centre": [10, 10], "radius": 8}}),
        json!({"arc": {"centre": [0, 0], "radius": 20, "from": 10, "to": 120}}),
        json!({"arc": {"centre": [0, 0], "radius": 20, "from": 10, "to": 250}}),
        json!({"arc": {"start": [20, 0], "through": [0, 20], "end": [-20, 0]}}),
        json!({"ellipse": {"centre": [10, 10], "major": 20, "minor": 8, "angle": 30}}),
        json!({"spline": [[0, 0], [10, 20], [25, -10], [40, 5]]}),
        json!({"slot": {"from": [0, 0], "to": [30, 10], "radius": 5}}),
        json!({"polygon": {"centre": [10, 10], "radius": 15, "sides": 6, "angle": 20}}),
        json!({"text": "HI", "at": [0, 0], "height": 10}),
    ]
}

fn draws_every_shape(s: &mut AppState) {
    let failed: Vec<String> = every_shape()
        .into_iter()
        .filter_map(|shape| {
            drawn_as_led(s, shape.clone())
                .err()
                .map(|e| format!("{shape}: {e}"))
        })
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Every kind of shape an outline takes is drawn with the tool the guide
/// rings, clicked where the outline shows, seen drawn over and, kept, the
/// step done: none needs Next.
#[test]
fn every_shape_is_drawn_with_the_tool_the_guide_rings() {
    draws_every_shape(&mut state());
}

/// The same on the app's engine, which keeps the sketch the step is done by.
#[test]
fn every_shape_is_drawn_with_the_tool_the_guide_rings_on_the_engine() {
    draws_every_shape(&mut engine());
}

/// Another tool open is off the plan: the card says which and how to get
/// back, rings Cancel, and Ask for a New Plan tells the agent where and
/// why. The user closing the card ends the agent's wait. Fillet opens on
/// a solid alone, so on the app's engine.
#[test]
fn off_the_plan_the_agent_is_asked_for_a_new_one() {
    let mut s = engine();
    cube(&mut s);
    done(
        &mut s,
        "guide.show",
        json!({"title": "Pattern it", "steps": [
            {"say": "Click Circular Pattern.", "command": "circular_pattern"},
            {"say": "Click OK.", "ok": true}]}),
        None,
    );
    run(&mut s, "feature.fillet", Value::Null).unwrap();
    assert!(matches!(
        s.show_me.guide.as_ref().unwrap().now,
        Now::Off(0, _)
    ));
    let c = card(&s);
    let (what, how) = c.warn.expect("the card says what happened");
    assert!(
        what.ends_with("is open. This step needs Circular Pattern."),
        "{what}"
    );
    assert!(how.starts_with("Press "), "{how}");
    assert!(c.ask.is_some());
    assert_eq!(ringed(&s), Some(Target::Cancel));
    assert_eq!(
        run(&mut s, "guide.do_step", Value::Null),
        Err(cad_words::Text::verbatim(
            "This step cannot be done for you at the moment"
        ))
    );
    let said = done(&mut s, "guide.state", json!({}), None);
    assert_eq!(said["state"], "off");

    let wait = send(&mut s, "guide.wait", json!({"seconds": 300}));
    run(&mut s, "guide.ask", Value::Null).unwrap();
    let heard = wait.try_recv().expect("the agent hears at once");
    assert_eq!(heard.result["state"], "asked");
    let why = heard.result["why"].as_str().unwrap();
    assert!(
        why.contains("but this step needs a different tool (at step 1)"),
        "{why}"
    );
    let c = card(&s);
    assert!(c.planning.unwrap().ends_with("is making a new plan."));
    assert_eq!(ringed(&s), None, "nothing rung while a new plan comes");

    let wait = send(&mut s, "guide.wait", json!({"seconds": 300}));
    run(&mut s, "guide.end", Value::Null).unwrap();
    assert_eq!(
        wait.try_recv().expect("ended").result,
        json!({"state": "ended"})
    );
    assert!(s.guide_card().is_none());
}

/// A plan naming what the part does not have is refused before anything
/// shows, saying which step and why; so is an argument guide actions do not
/// take.
#[test]
fn a_plan_the_part_cannot_follow_is_refused() {
    let mut s = state();
    let a = ask(
        &mut s,
        "guide.show",
        json!({"title": "t", "steps": [{"say": "Draw.", "outline": {"on": "Side Plane",
            "shapes": [{"line": [[0, 0], [1, 0]]}]}}]}),
        None,
    );
    assert!(!a.ok);
    let why = a.error.unwrap_or_default();
    assert!(
        why.starts_with("Step 1: there is no plane called Side Plane"),
        "{why}"
    );
    let a = ask(
        &mut s,
        "guide.show",
        json!({"title": "t", "steps": [{"say": "Go.", "command": "nothing"}]}),
        None,
    );
    assert!(
        a.error
            .unwrap_or_default()
            .contains("no command or tool called nothing")
    );
    assert!(s.guide_card().is_none(), "nothing shows");
    let a = ask(&mut s, "guide.begin", json!({"plan": 1}), None);
    assert!(!a.ok && a.error.unwrap_or_default().contains("plan"));
}

/// A whole plan done by Do This Step for Me, step after step, on the app's
/// engine: a square drawn, extruded by the sketch the outline step kept,
/// then patterned three times round the Z axis by the feature the extrude
/// step made. Its values are not the tools' own, so each is typed. What it
/// makes is what the plan says: three blocks of 10 by 10 by 12.
#[test]
fn a_plan_done_step_by_step_makes_what_it_says() {
    let mut s = engine();
    let p = shown_part(&mut s);
    done(
        &mut s,
        "guide.show",
        json!({"title": "Three blocks round the centre", "steps": [
            {"say": "Draw a square on Top Plane.", "outline": {"on": "Top Plane",
                "shapes": [{"rectangle": [[30, -5], [40, 5]]}]}},
            {"say": "Click Extruded Boss/Base.", "command": "extrude"},
            {"say": "Click the square.", "pick": "profile", "elements": {"step": 1}},
            {"say": "Type 12 in Distance.", "value": "distance", "to": 12},
            {"say": "Click OK.", "ok": true},
            {"say": "Click Circular Pattern.", "command": "circular_pattern"},
            {"say": "Click the cube.", "pick": "features", "elements": {"step": 2}},
            {"say": "Click the Z axis.", "pick": "axis", "elements": "Z_Axis", "label": "The Z axis"},
            {"say": "Type 3 in Instances.", "value": "count", "to": 3},
            {"say": "Click OK.", "ok": true}]}),
        Some(&p),
    );
    for n in 1..=10 {
        assert_eq!(on(&s), Some(n), "on step {n}");
        run(&mut s, "guide.do_step", Value::Null).unwrap_or_else(|e| panic!("step {n}: {e}"));
        s.settle();
    }
    let g = s.show_me.guide.as_ref().unwrap();
    assert_eq!(g.now, Now::Done);
    let made = g.made_label().expect("the pattern it made");
    assert!(card(&s).done.unwrap().0.contains(&made));
    let said = done(&mut s, "guide.state", json!({}), Some(&p));
    assert_eq!(said["state"], "done");
    assert_eq!(said["made"], made.as_str());
    let v = volumes(&mut s, &p);
    let whole: f64 = v.iter().map(|b| b.1).sum();
    assert!((whole - 3600.0).abs() < 1e-3, "three blocks of 1200: {v:?}");
}

/// A body clicked in the Outliner while a pattern copies features, and its
/// Features box is empty, makes it copy bodies, the body in its Bodies box; with a feature in that box already, it is refused,
/// saying how to copy bodies instead.
#[test]
fn a_body_clicked_into_a_pattern_copies_bodies() {
    let mut s = engine();
    cube(&mut s);
    // the body's row sends its name as the part has it at the bar
    let body = s.active().unwrap().state.part.as_ref().unwrap().bodies[0]
        .name
        .to_string();
    let tool = |s: &AppState| -> (Option<String>, usize, usize) {
        let t = s.active().unwrap().feature_tool.as_ref().unwrap();
        let on = t.contract.as_ref().unwrap();
        let options = crate::tool_bind::options_of(t);
        (
            on.tool.chosen(&options, "of").map(str::to_owned),
            on.inputs.of("features").len(),
            on.inputs.of("bodies").len(),
        )
    };
    run(&mut s, "feature.circular_pattern", Value::Null).unwrap();
    assert_eq!(tool(&s), (Some("features".into()), 0, 0));
    run(&mut s, "selection.body", json!({ "body": body })).unwrap();
    assert_eq!(tool(&s), (Some("bodies".into()), 0, 1));
    run(&mut s, "feature.cancel", Value::Null).unwrap();

    run(&mut s, "feature.circular_pattern", Value::Null).unwrap();
    run(&mut s, "feature.option", json!({ "of": "features" })).unwrap();
    let d = s.active().unwrap();
    let cube = d
        .state
        .part
        .as_ref()
        .unwrap()
        .features
        .iter()
        .find(|f| f.label == "Cube");
    let (on, face) = d
        .faces_made_by(&cube.expect("the cube").name)
        .next()
        .cloned()
        .expect("a face of the cube");
    run(
        &mut s,
        "selection.set",
        json!({ "object": on.to_string(), "element": face.0 }),
    )
    .unwrap();
    assert_eq!(
        tool(&s).1,
        1,
        "a face of the cube: the cube in its Features box"
    );
    assert_eq!(
        run(&mut s, "selection.body", json!({ "body": body })),
        Err(cad_words::Text::verbatim(
            "Circular Pattern is copying features. Click Bodies to copy whole bodies instead."
        ))
    );
    assert_eq!(tool(&s), (Some("features".into()), 1, 0));
}
