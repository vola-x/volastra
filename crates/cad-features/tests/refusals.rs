//! Every pick through the resolve module:
//! each helper against every kind of pick, eight helpers by thirty picks,
//! 240 answers; the ones that are refusals come back with a
//! reason in the app's voice, never the engine's, and a feature that
//! reads a pick says that reason as its own.

mod common;
use cad_features::resolve::{
    axis_of, bodies_of, cutter_of, direction_of, path_of, plane_of, point_of, profile_of,
};
use cad_features::{Bodies, Cx, Extrude, Pick, Refusal};
use cad_model::ObjectId;
use cad_occt::Kind;
use cad_protocol::sketch::Geometry;
use common::*;
use std::f64::consts::FRAC_PI_2;

/// The world picks are read in: a block (body 2), a cylinder (body 4) apart
/// from it, a sketch (object 1) of a square, a construction line, an arc, a
/// circle and a point, a sketch (object 3) of nothing but construction.
fn world() -> World {
    let block = block(20.0, 10.0, 5.0);
    let add = Extrude {
        merge: false,
        operation: cad_features::Operation::Add,
        ..Extrude::blind(ObjectId(4), 4.0)
    };
    let both = extrude_on(&block, 4, &add, XY, vec![circle([50.0, 0.0], 3.0)])
        .unwrap()
        .0;
    let mut geos = rect(0.0, 0.0, 10.0, 10.0);
    geos.push(construction(line([0.0, -5.0], [10.0, -5.0])));
    geos.push(arc([30.0, 30.0], 2.0, 0.0, 1.0));
    geos.push(circle([40.0, 30.0], 2.0));
    geos.push((Geometry::Point { at: [5.0, 5.0] }, false));
    World::of(both).with_sketch(1, XY, geos).with_sketch(
        3,
        XY,
        vec![construction(line([0.0, 0.0], [1.0, 1.0]))],
    )
}

/// A sketch's tags: 1..4 the square, 5 the construction line, 6 the arc, 7
/// the circle, 8 the point.
fn curve(tag: u64) -> Pick {
    Pick::Curve {
        sketch: ObjectId(1),
        tag,
    }
}

fn spt(tag: u64, at: u8) -> Pick {
    Pick::SketchPoint {
        sketch: ObjectId(1),
        tag,
        at,
    }
}

fn picks(w: &World) -> Vec<(&'static str, Pick)> {
    let b = &w.bodies;
    vec![
        ("flat face", pick_at(b, 2, Kind::Face, [10.0, 5.0, 5.0])),
        ("round face", pick_at(b, 4, Kind::Face, [53.0, 0.0, 2.0])),
        ("straight edge", pick_at(b, 2, Kind::Edge, [10.0, 0.0, 0.0])),
        ("round edge", pick_at(b, 4, Kind::Edge, [50.0, 3.0, 4.0])),
        ("vertex", pick_at(b, 2, Kind::Vertex, [20.0, 10.0, 5.0])),
        ("body", Pick::Body { body: ObjectId(2) }),
        ("gone body", Pick::Body { body: ObjectId(77) }),
        (
            "sketch",
            Pick::Sketch {
                sketch: ObjectId(1),
            },
        ),
        (
            "gone sketch",
            Pick::Sketch {
                sketch: ObjectId(99),
            },
        ),
        (
            "construction-only sketch",
            Pick::Sketch {
                sketch: ObjectId(3),
            },
        ),
        ("sketch line", curve(1)),
        ("construction line", curve(5)),
        ("sketch arc", curve(6)),
        ("sketch circle", curve(7)),
        ("sketch point as a curve", curve(8)),
        ("curve gone from its sketch", curve(77)),
        (
            "curve of a gone sketch",
            Pick::Curve {
                sketch: ObjectId(99),
                tag: 1,
            },
        ),
        ("line's start", spt(1, 0)),
        ("line's end", spt(1, 1)),
        ("arc's end", spt(6, 1)),
        ("arc's centre", spt(6, 2)),
        ("circle's centre", spt(7, 2)),
        ("point", spt(8, 0)),
        ("point of a gone curve", spt(77, 0)),
        ("point that line has not", spt(1, 2)),
        (
            "plane",
            Pick::Plane {
                origin: [0.0; 3],
                normal: [0.0, 0.0, 2.0],
            },
        ),
        (
            "plane without a normal",
            Pick::Plane {
                origin: [0.0; 3],
                normal: [0.0; 3],
            },
        ),
        (
            "axis",
            Pick::Axis {
                point: [0.0; 3],
                direction: [0.0, 3.0, 0.0],
            },
        ),
        (
            "axis without a direction",
            Pick::Axis {
                point: [0.0; 3],
                direction: [0.0; 3],
            },
        ),
        (
            "point in space",
            Pick::Point {
                at: [1.0, 2.0, 3.0],
            },
        ),
    ]
}

type Helper = (&'static str, fn(&Cx<'_>, &Pick) -> Result<(), Refusal>);

fn helpers() -> Vec<Helper> {
    vec![
        ("axis_of", |cx, p| axis_of(cx, p).map(|_| ())),
        ("direction_of", |cx, p| direction_of(cx, p).map(|_| ())),
        ("plane_of", |cx, p| plane_of(cx, p).map(|_| ())),
        ("point_of", |cx, p| point_of(cx, p).map(|_| ())),
        ("profile_of", |cx, p| profile_of(cx, p).map(|_| ())),
        ("path_of", |cx, p| path_of(cx, p).map(|_| ())),
        ("bodies_of", |cx, p| bodies_of(cx, p).map(|_| ())),
        ("cutter_of", |cx, p| cutter_of(cx, p).map(|_| ())),
    ]
}

/// Which picks each helper takes.
fn takes(helper: &str) -> &'static [&'static str] {
    match helper {
        // what an axis can be read from
        "axis_of" | "direction_of" => &[
            "flat face",
            "round face",
            "straight edge",
            "round edge",
            "sketch line",
            "construction line",
            "sketch arc",
            "sketch circle",
            "axis",
            "plane",
        ],
        "plane_of" => &["flat face", "plane"],
        "point_of" => &[
            "vertex",
            "line's start",
            "line's end",
            "arc's end",
            "arc's centre",
            "circle's centre",
            "point",
            "point in space",
        ],
        "profile_of" => &["sketch"],
        "path_of" => &[
            "straight edge",
            "round edge",
            "sketch line",
            "sketch arc",
            "sketch circle",
        ],
        "bodies_of" => &[
            "flat face",
            "round face",
            "straight edge",
            "round edge",
            "vertex",
            "body",
        ],
        "cutter_of" => &["flat face", "round face", "body", "sketch", "plane"],
        _ => &[],
    }
}

#[test]
fn every_helper_takes_what_it_takes_and_refuses_the_rest_with_a_reason_in_cads_voice() {
    let w = world();
    let all = picks(&w);
    let mut taken = 0;
    for (helper, run) in helpers() {
        let yes = takes(helper);
        for (name, pick) in &all {
            let got = w.with(|cx| run(cx, pick));
            let should = match (helper, *name) {
                // a flat face's direction; a plane with a normal; an axis
                ("direction_of", "axis without a direction")
                | ("plane_of", "plane without a normal") => false,
                _ => yes.contains(name),
            };
            match (&got, should) {
                (Ok(()), true) => taken += 1,
                (Err(r), false) => {
                    assert_eq!(
                        &*r.pick, pick,
                        "{helper} / {name}: the refusal holds its pick"
                    );
                    let why = &r.reason.english();
                    assert!(why.len() >= 15, "{helper} / {name}: a sentence: {why:?}");
                    for engine in [
                        "OCCT",
                        "Standard_",
                        "gp_",
                        "BRep",
                        "FreeCAD",
                        "Geom_",
                        "TopoDS",
                    ] {
                        assert!(
                            !why.contains(engine),
                            "{helper} / {name}: the engine's words: {why}"
                        );
                    }
                    assert!(
                        why.chars().next().unwrap().is_uppercase(),
                        "{helper} / {name}: {why}"
                    );
                    assert_eq!(
                        why.ends_with('.'),
                        why.contains(". "),
                        "{helper} / {name}: one sentence ends without a stop, two with: {why}"
                    );
                }
                (Ok(()), false) => panic!("{helper} took {name}, which it should refuse"),
                (Err(r), true) => panic!("{helper} refused {name}: {}", r.reason),
            }
        }
    }
    assert_eq!(taken, 47, "picks taken of {} answers", 8 * all.len());
}

#[test]
fn the_gone_the_missing_and_the_wrong_say_which_in_their_reasons() {
    let w = world();
    let reason = |f: fn(&Cx<'_>, &Pick) -> Result<(), Refusal>, p: Pick| {
        w.with(|cx| f(cx, &p)).unwrap_err().reason
    };
    let axis: fn(&Cx<'_>, &Pick) -> Result<(), Refusal> = |cx, p| axis_of(cx, p).map(|_| ());
    let profile: fn(&Cx<'_>, &Pick) -> Result<(), Refusal> = |cx, p| profile_of(cx, p).map(|_| ());
    let path: fn(&Cx<'_>, &Pick) -> Result<(), Refusal> = |cx, p| path_of(cx, p).map(|_| ());
    let bodies: fn(&Cx<'_>, &Pick) -> Result<(), Refusal> = |cx, p| bodies_of(cx, p).map(|_| ());
    let point: fn(&Cx<'_>, &Pick) -> Result<(), Refusal> = |cx, p| point_of(cx, p).map(|_| ());
    assert_eq!(
        reason(
            axis,
            Pick::Curve {
                sketch: ObjectId(99),
                tag: 1
            }
        ),
        "That sketch no longer exists. Select another."
    );
    assert_eq!(
        reason(axis, curve(77)),
        "That curve is no longer in its sketch. Select it again."
    );
    assert_eq!(
        reason(axis, curve(8)),
        "That curve is not straight or round. Select a line or a circle."
    );
    assert_eq!(
        reason(
            axis,
            Pick::Axis {
                point: [0.0; 3],
                direction: [0.0; 3]
            }
        ),
        "That line has no length. Select another."
    );
    assert_eq!(
        reason(
            profile,
            Pick::Sketch {
                sketch: ObjectId(99)
            }
        ),
        "That sketch no longer exists. Select another."
    );
    assert_eq!(
        reason(
            profile,
            Pick::Sketch {
                sketch: ObjectId(3)
            }
        ),
        "That sketch has nothing to sweep. Draw a closed shape in it."
    );
    assert!(
        reason(
            profile,
            Pick::Curve {
                sketch: ObjectId(1),
                tag: 1
            }
        )
        .starts_with("That cannot be a profile")
    );
    assert!(reason(path, curve(5)).starts_with("That is a construction curve"));
    assert_eq!(
        reason(path, curve(8)),
        "That is a point, not a curve. Select a curve."
    );
    assert_eq!(
        reason(bodies, Pick::Body { body: ObjectId(77) }),
        "That body does not exist before this feature. Select an earlier one."
    );
    assert_eq!(
        reason(point, spt(1, 2)),
        "That curve has no centre. Select one of its ends."
    );
    assert_eq!(
        reason(
            point,
            Pick::Plane {
                origin: [0.0; 3],
                normal: [0.0, 0.0, 1.0]
            }
        ),
        "That is not a point. Select a vertex or a sketch's point."
    );
}

/// A pick of an element a part no longer has: lost, ambiguous, or split.
#[test]
fn an_element_lost_ambiguous_or_gone_with_its_body_is_refused_in_the_tools_words() {
    let w = world();
    let face = |mutate: &dyn Fn(&mut cad_features::Target)| {
        let Pick::Element { mut target } = pick_at(&w.bodies, 2, Kind::Face, [10.0, 5.0, 5.0])
        else {
            unreachable!()
        };
        mutate(&mut target);
        Pick::Element { target }
    };
    let plane: fn(&Cx<'_>, &Pick) -> Result<(), Refusal> = |cx, p| plane_of(cx, p).map(|_| ());
    // its body is gone
    let r = w
        .with(|cx| plane(cx, &face(&|t| t.body = ObjectId(99))))
        .unwrap_err();
    assert_eq!(
        r.reason,
        "The body it was on no longer exists. Select it again."
    );
    // its place holds nothing
    let r = w.with(|cx| {
        let p = face(&|t| {
            t.reference.id = cad_topo::ElementId(5);
            t.reference.signature.low = [900.0; 3];
            t.reference.signature.high = [901.0; 3];
            t.reference.signature.points = vec![[900.5; 3]];
        });
        let out = plane(cx, &p);
        (out, cx.take_verdicts())
    });
    let (out, verdicts) = r;
    assert_eq!(
        out.unwrap_err().reason,
        "That face no longer exists on the body. Select it again."
    );
    assert_eq!(
        verdicts.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
        vec![cad_topo::Verdict::Lost],
        "the verdict is logged beside the refusal"
    );
    let _ = (Bodies::default(), FRAC_PI_2);
}
