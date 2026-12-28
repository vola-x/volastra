//! The conformance suite's engine half:
//! every named set a contract names, held to the helper its builds read it
//! through (`cad_tools::conformance::READS`). On a generated part (a
//! block, a cylinder and an elliptic prism, a sketch of every kind of curve,
//! a reference plane, axis and point), one of every kind and shape the set
//! takes (`conformance::examples`) is read by its helper: so the view never
//! offers what the engine cannot use. And what a helper cannot use it
//! refuses with a reason in the app's voice (`voice::check`).

use crate::attach::Frame;
use crate::attach::{AxisMethod, PointMethod};
use crate::datum::{self, DatumKind, Placed};
use crate::resolve::{
    Cx, Pick, axis_of, bodies_of, cutter_of, direction_of, edges_of, faces_of_body, flat_face,
    path_of, plane_of, point_of, profile_of, profile_shape, surface_profile_shape,
};
use crate::{Bodies, Extrude, Plane, Profile, Sketch, Target, extrude, sketch_wires};
use cad_model::ObjectId;
use cad_occt::Cancel;
use cad_protocol::sketch::{GeoId, Geometry, GeometryItem};
use cad_tools::conformance::{READS, examples};
use cad_tools::{EdgeKind, Element, FaceKind, Picks, voice};
use cad_topo::{Kind, NamedShape, Reference};

const XY: Plane = Plane {
    origin: [0.0; 3],
    x_axis: [1.0, 0.0, 0.0],
    y_axis: [0.0, 1.0, 0.0],
    normal: [0.0, 0.0, 1.0],
};

/// The sketch every curve and point is picked in (object 1).
const SKETCH: u64 = 1;
const BLOCK: u64 = 2;
const CYLINDER: u64 = 4;
const PRISM: u64 = 6;
const AXIS: u64 = 10;
const PLANE: u64 = 11;
const POINT: u64 = 12;

fn sketch(geos: Vec<(Geometry, bool)>) -> Sketch {
    let mut s = Sketch::new(XY, serde_json::json!({}));
    for (i, (g, construction)) in geos.into_iter().enumerate() {
        let t = s.mint();
        s.tags.push(t);
        s.state.geometry.push(GeometryItem {
            id: GeoId(i as i32),
            geometry: g,
            construction,
        });
    }
    s
}

fn line(a: [f64; 2], b: [f64; 2]) -> (Geometry, bool) {
    (Geometry::Line { start: a, end: b }, false)
}

fn rectangle(x: f64, y: f64, w: f64, h: f64) -> Vec<(Geometry, bool)> {
    vec![
        line([x, y], [x + w, y]),
        line([x + w, y], [x + w, y + h]),
        line([x + w, y + h], [x, y + h]),
        line([x, y + h], [x, y]),
    ]
}

/// The generated part and what it is read against.
struct Part {
    bodies: Bodies,
    sketch: Sketch,
    wires: NamedShape,
}

/// The sketch's curves, by their place in it.
const LINE: usize = 0;
const CONSTRUCTION: usize = 4;
const ARC: usize = 5;
const ELLIPSE: usize = 6;
const DOT: usize = 7;
const CONSTRUCTION_ARC: usize = 8;
const CONSTRUCTION_ELLIPSE: usize = 9;

fn part() -> Part {
    let c = Cancel::new();
    let solid = |id: u64, outline: Vec<(Geometry, bool)>, depth: f64, on: &Bodies| {
        let s = sketch(outline);
        let w = sketch_wires(id - 1, &s).unwrap().unwrap();
        let x = Extrude {
            merge: false,
            ..Extrude::blind(ObjectId(id - 1), depth)
        };
        extrude(id, &x, &XY, &w, &Cx::of(on), &c).unwrap().0
    };
    let none = Bodies::default();
    // a block 20 x 10 x 5, a cylinder of radius 3 and an elliptic prism
    // (a face and edges neither flat, round nor straight), apart
    let b = solid(BLOCK, rectangle(0.0, 0.0, 20.0, 10.0), 5.0, &none);
    let b = solid(
        CYLINDER,
        vec![(
            Geometry::Circle {
                center: [50.0, 0.0],
                radius: 3.0,
            },
            false,
        )],
        4.0,
        &b,
    );
    let b = solid(
        PRISM,
        vec![(
            Geometry::Ellipse {
                center: [80.0, 0.0],
                major_radius: 4.0,
                minor_radius: 2.0,
                angle: 0.0,
            },
            false,
        )],
        3.0,
        &b,
    );
    // the sketch: the block's outline (a region), a construction line, an
    // arc, an ellipse and a point
    let mut geos = rectangle(0.0, 0.0, 20.0, 10.0);
    geos.push((
        Geometry::Line {
            start: [0.0, -5.0],
            end: [20.0, -5.0],
        },
        true,
    ));
    geos.push((
        Geometry::Arc {
            center: [40.0, 0.0],
            radius: 2.0,
            start_angle: 0.0,
            end_angle: 1.0,
        },
        false,
    ));
    geos.push((
        Geometry::Ellipse {
            center: [60.0, 20.0],
            major_radius: 3.0,
            minor_radius: 1.0,
            angle: 0.0,
        },
        false,
    ));
    geos.push((Geometry::Point { at: [70.0, 0.0] }, false));
    // construction ones of every shape: an arc, an ellipse
    geos.push((
        Geometry::Arc {
            center: [40.0, 20.0],
            radius: 2.0,
            start_angle: 0.0,
            end_angle: 1.0,
        },
        true,
    ));
    geos.push((
        Geometry::Ellipse {
            center: [60.0, 40.0],
            major_radius: 3.0,
            minor_radius: 1.0,
            angle: 0.0,
        },
        true,
    ));
    let s = sketch(geos);
    let wires = sketch_wires(SKETCH, &s).unwrap().unwrap();
    Part {
        bodies: b,
        sketch: s,
        wires,
    }
}

fn frame(origin: [f64; 3], z: [f64; 3]) -> Frame {
    let x = if z[0].abs() > 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    // y = z x x
    let y = [
        z[1] * x[2] - z[2] * x[1],
        z[2] * x[0] - z[0] * x[2],
        z[0] * x[1] - z[1] * x[0],
    ];
    Frame { origin, x, y, z }
}

/// Where the part's reference axis, plane and point are.
fn datum(id: ObjectId) -> Option<Placed> {
    let (kind, at) = match id.0 {
        AXIS => (DatumKind::Axis, frame([0.0, 0.0, 0.0], [0.0, 0.0, 1.0])),
        PLANE => (DatumKind::Plane, frame([0.0, 0.0, 2.0], [0.0, 0.0, 1.0])),
        POINT => (DatumKind::Point, frame([1.0, 2.0, 3.0], [0.0, 0.0, 1.0])),
        _ => return None,
    };
    Some(Placed {
        kind,
        frame: at,
        refs: vec![],
    })
}

impl Part {
    fn element(&self, body: u64, kind: Kind, pred: impl Fn(&NamedShape, u32) -> bool) -> Pick {
        let b = self.bodies.get(ObjectId(body)).unwrap();
        let i = (1..=b.shape.elements(kind).len() as u32)
            .find(|&i| pred(&b.shape, i))
            .unwrap_or_else(|| panic!("no such {kind:?} on body {body}"));
        Pick::Element {
            target: Target {
                body: b.id,
                reference: Reference::to(&b.shape, kind, i).unwrap(),
            },
        }
    }

    fn face(&self, kind: FaceKind) -> Pick {
        let (body, surface) = match kind {
            FaceKind::Flat => (BLOCK, 0),
            FaceKind::Round => (CYLINDER, 1),
            FaceKind::Other => (PRISM, u8::MAX),
        };
        self.element(body, Kind::Face, |s, i| {
            let f = &s.topology.faces[i as usize - 1];
            match surface {
                u8::MAX => crate::mesh::face_kind(f.surface) == FaceKind::Other,
                // the block's top
                0 => f.surface == 0 && f.direction[2] > 0.9,
                k => f.surface == k,
            }
        })
    }

    fn edge(&self, kind: EdgeKind) -> Pick {
        let body = match kind {
            EdgeKind::Straight => BLOCK,
            EdgeKind::Circular => CYLINDER,
            EdgeKind::Other => PRISM,
        };
        self.element(body, Kind::Edge, |s, i| {
            let e = &s.topology.edges[i as usize - 1];
            crate::mesh::edge_kind(e.curve, e.degenerated) == kind
        })
    }

    fn curve(&self, at: usize) -> Pick {
        Pick::Curve {
            sketch: ObjectId(SKETCH),
            tag: self.sketch.tags[at],
        }
    }

    fn sketch_point(&self, construction: bool) -> Pick {
        Pick::SketchPoint {
            sketch: ObjectId(SKETCH),
            tag: self.sketch.tags[if construction { CONSTRUCTION } else { DOT }],
            at: 0,
        }
    }

    /// The pick an element of the generated part is, as the app sends it:
    /// a face standing for its body is that body.
    fn pick(&self, set: Picks, e: &Element) -> Option<Pick> {
        use cad_tools::Taken;
        Some(match *e {
            Element::Face(facts) => {
                let face = self.face(facts.kind?);
                match set.check(e) {
                    Ok(Taken::Body) => match face {
                        Pick::Element { target } => Pick::Body { body: target.body },
                        _ => unreachable!("a face is an element"),
                    },
                    _ => face,
                }
            }
            Element::Edge(kind) => self.edge(kind?),
            Element::Vertex => self.element(BLOCK, Kind::Vertex, |_, i| i == 1),
            Element::Curve {
                straight,
                round,
                construction,
                ..
            } => self.curve(match (straight, round, construction) {
                (Some(true), _, true) => CONSTRUCTION,
                (_, Some(true), true) => CONSTRUCTION_ARC,
                (_, _, true) => CONSTRUCTION_ELLIPSE,
                (Some(true), _, _) => LINE,
                (_, Some(true), _) => ARC,
                _ => ELLIPSE,
            }),
            Element::SketchPoint { construction, .. } => self.sketch_point(construction),
            Element::Sketch => Pick::Sketch {
                sketch: ObjectId(SKETCH),
            },
            Element::Plane => Pick::Datum {
                datum: ObjectId(PLANE),
            },
            Element::Axis => Pick::Datum {
                datum: ObjectId(AXIS),
            },
            Element::Point => Pick::Datum {
                datum: ObjectId(POINT),
            },
            Element::Body => Pick::Body {
                body: ObjectId(BLOCK),
            },
            Element::Region
            | Element::Feature
            | Element::Place
            | Element::Instance
            | Element::Component => {
                return None;
            }
        })
    }
}

fn target(p: &Pick) -> Option<Target> {
    match p {
        Pick::Element { target } => Some(target.clone()),
        _ => None,
    }
}

/// `edges_of` and `faces_of_body` refuse by verdict: the first problem.
fn elements_read(
    read: (
        Vec<crate::PickVerdict>,
        Option<&crate::Body>,
        Vec<(usize, u32)>,
    ),
) -> Result<(), String> {
    match read.0.iter().find_map(|v| v.problem.clone()) {
        Some(why) => Err(why.english()),
        None if read.1.is_none() => Err("no body".into()),
        None => Ok(()),
    }
}

/// A model element or a sketch's curve or point as a reference places a
/// datum: what Axis, Point and Plane read their references as.
fn datum_input(p: &Part, pick: &Pick) -> Result<crate::attach::Input, String> {
    match pick {
        Pick::Element { target } => {
            let b = p.bodies.get(target.body).ok_or("no body")?;
            let i = cad_topo::resolve(&target.reference, &b.shape)
                .one()
                .ok_or("not found")?;
            datum::element_input(b, target.kind(), i).map_err(|e| e.english())
        }
        Pick::Curve { tag, .. } => {
            datum::sketch_input(&p.sketch, *tag, None).map_err(|e| format!("{e:?}"))
        }
        Pick::SketchPoint { tag, at, .. } => {
            datum::sketch_input(&p.sketch, *tag, Some(*at)).map_err(|e| format!("{e:?}"))
        }
        Pick::Datum { datum: id } => {
            let d = datum(*id).ok_or("no datum")?;
            Ok(datum::input_of(d.kind, d.frame))
        }
        _ => Err("no reference".into()),
    }
}

/// Reads element `e` of set `name` with the set's helper, as its builds do.
fn read(p: &Part, name: &str, set: Picks, e: &Element) -> Result<(), String> {
    let sketches = |id: ObjectId| (id.0 == SKETCH).then(|| p.sketch.clone());
    let wires = |id: ObjectId| (id.0 == SKETCH).then(|| p.wires.clone());
    let cx = Cx::new(&p.bodies, &sketches, &wires).with_datums(&datum);
    let c = Cancel::new();
    let words = |r: crate::Refusal| r.reason.english();
    // what is not a pick of the model
    match (name, e) {
        ("PROFILE" | "SECTIONS" | "PROFILE_CURVES" | "SURFACE_PROFILE", Element::Region) => {
            let profile = Profile::Regions {
                sketch: ObjectId(SKETCH),
                regions: vec![[10.0, 5.0]],
                bounds: vec![],
            };
            return profile_shape(&cx, &profile, 99, None, &c)
                .map(drop)
                .map_err(words);
        }
        ("PLACES", Element::Place) => {
            return flat_face(&cx, &p.face(FaceKind::Flat))
                .map(drop)
                .map_err(words);
        }
        ("PLACES", Element::Sketch) => {
            return match crate::hole::hole_places(&p.sketch).is_empty() {
                true => Err("no places in the sketch".into()),
                false => Ok(()),
            };
        }
        ("FEATURES", Element::Feature | Element::Face(_)) => {
            // a feature by its id (a face standing for the feature that
            // made it): what a pattern or a mirror copies
            let made = p
                .bodies
                .get(ObjectId(BLOCK))
                .and_then(|b| b.shape.faces.first());
            return match made.map(|f| f.made_by) {
                Some(f) if f == BLOCK => {
                    let of = crate::mirror::MirrorOf::Features {
                        features: vec![ObjectId(f)],
                    };
                    match of {
                        crate::mirror::MirrorOf::Features { features } if !features.is_empty() => {
                            Ok(())
                        }
                        _ => Err("no feature".into()),
                    }
                }
                other => Err(format!("its faces name feature {other:?}")),
            };
        }
        ("INSTANCES", Element::Instance) => {
            let pattern = crate::LinearPattern {
                bases: vec![],
                of: crate::mirror::MirrorOf::Features {
                    features: vec![ObjectId(BLOCK)],
                },
                first: crate::pattern::Direction {
                    direction: p.edge(EdgeKind::Straight),
                    spacing: 30.0,
                    count: 3,
                    reversed: false,
                },
                second: None,
                skip: vec![[1, 0]],
                only: vec![],
            };
            let places =
                crate::pattern::linear_places(&cx, &pattern).map_err(|e| e.message.english())?;
            return match places
                .iter()
                .map(|(_, k)| *k)
                .collect::<Vec<_>>()
                .as_slice()
            {
                [2] => Ok(()),
                kept => Err(format!("kept instances {kept:?}, not the third alone")),
            };
        }
        _ => {}
    }
    let pick = p.pick(set, e).ok_or("no such pick in the generated part")?;
    match name {
        "AXIS" => axis_of(&cx, &pick).map(drop).map_err(words),
        "DIRECTION" => direction_of(&cx, &pick).map(drop).map_err(words),
        "PLANE" => plane_of(&cx, &pick).map(drop).map_err(words),
        "POINT" => point_of(&cx, &pick).map(drop).map_err(words),
        // Sweep's path: a whole sketch, or curves and edges end to end
        "PATH" => crate::sweep::path_shape(99, &cx, std::slice::from_ref(&pick))
            .map(drop)
            .map_err(|e| e.message.english()),
        "BODIES" => bodies_of(&cx, &pick).map(drop).map_err(words),
        // one curve, read as Extrude reads curves
        "CUTTER" if matches!(e, Element::Edge(_)) => {
            let rows = [crate::surface::Meeting::new(
                pick,
                crate::surface::Contact::Contact,
            )];
            crate::curves_profile::read(99, &cx, &rows)
                .map(drop)
                .map_err(|e| e.message.english())
        }
        "CUTTER" | "END_AT" => cutter_of(&cx, &pick).map(drop).map_err(words),
        "SKETCHES" => profile_of(&cx, &pick).map(drop).map_err(words),
        "EDGES" | "SHEET_EDGES" => elements_read(edges_of(
            &cx,
            &[target(&pick).ok_or("no edge")?],
            cad_words::Text::verbatim("The edge it takes"),
        )),
        "FACES" => elements_read(faces_of_body(
            &cx,
            &[target(&pick).ok_or("no face")?],
            cad_words::Text::verbatim("The face it takes"),
        )),
        // an edge, or a face standing for its edges: Fillet's and
        // Chamfer's (all its edges) and Extend
        // Surface's (its open ones) through `edges_of`
        "FACE_EDGES" => elements_read(edges_of(
            &cx,
            &[target(&pick).ok_or("no edge or face")?],
            cad_words::Text::verbatim("The edge it takes"),
        )),
        "SHEET_CORNERS" => {
            let t = target(&pick).ok_or("no element")?;
            match t.kind() {
                Kind::Edge => elements_read(edges_of(
                    &cx,
                    &[t],
                    cad_words::Text::verbatim("The edge it takes"),
                )),
                _ => elements_read(faces_of_body(
                    &cx,
                    &[t],
                    cad_words::Text::verbatim("The face it takes"),
                )),
            }
        }
        "CURVES" => crate::surface::given_edge(99, "curves", &cx, &pick)
            .map(drop)
            .map_err(words),
        "GUIDES" => match e {
            Element::Vertex | Element::SketchPoint { .. } => {
                point_of(&cx, &pick).map(drop).map_err(words)
            }
            _ => crate::surface::given_edge(99, "guides", &cx, &pick)
                .map(drop)
                .map_err(words),
        },
        // curves end to end, read as chains
        "PROFILE_CURVES" | "SURFACE_PROFILE"
            if matches!(e, Element::Edge(_) | Element::Curve { .. }) =>
        {
            let rows = [crate::surface::Meeting::new(
                pick,
                crate::surface::Contact::Contact,
            )];
            crate::curves_profile::read(99, &cx, &rows)
                .map(drop)
                .map_err(|e| e.message.english())
        }
        "PROFILE" | "SECTIONS" | "PROFILE_CURVES" | "SURFACE_PROFILE" => match e {
            Element::Sketch => profile_shape(&cx, &Profile::Sketch(ObjectId(SKETCH)), 99, None, &c)
                .map(drop)
                .map_err(words),
            Element::Face(f) if f.kind == Some(FaceKind::Flat) => {
                profile_shape(&cx, &Profile::Face { face: pick }, 99, None, &c)
                    .map(drop)
                    .map_err(words)
            }
            // a loft's section of a face that is not flat: its edges
            Element::Face(_) => surface_profile_shape(
                &cx,
                &Profile::Face { face: pick },
                99,
                cad_words::features::lib::A_SURFACE_EXTRUDE_TAKES_THE_WHOLE,
            )
            .map(drop)
            .map_err(words),
            // a loft's section of model edges, a row each
            _ => crate::surface::given_edge(99, "sections", &cx, &pick)
                .map(drop)
                .map_err(words),
        },
        "PLACES" => flat_face(&cx, &pick).map(drop).map_err(words),
        "LINE" | "ROUND" | "ARCS" | "PLANE_REFS" => {
            use crate::attach::Method;
            let input = datum_input(p, &pick)?;
            let method = match name {
                "LINE" => Some(Method::Axis(AxisMethod::Line)),
                "ROUND" => Some(Method::Axis(AxisMethod::Cylinder)),
                "ARCS" => Some(Method::Point(PointMethod::ArcCentre)),
                _ => None,
            };
            match method {
                Some(m) => crate::attach::check(m, &[input]).map_err(|e| e.english()),
                None => Ok(()),
            }
        }
        other => Err(format!("no reader for {other}")),
    }
}

/// Every named set a contract names, read by its helper: one of every kind
/// and shape the set takes, on the generated part (the engine's half). A kind
/// the generated part cannot hold (an engine
/// kind not known: none here) is skipped, said.
#[test]
fn every_set_is_read_by_its_helper() {
    let p = part();
    let mut failures = vec![];
    let mut read_count = 0;
    for (name, helper) in READS {
        // a mate's entities are the engine's assembly's to read: held in
        // cad-engine's tests (assembly_mates)
        if helper.starts_with("engine ") {
            continue;
        }
        let set = Picks::NAMED
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, s)| *s)
            .unwrap_or_else(|| panic!("{name} is no named set"));
        for e in examples(set) {
            read_count += 1;
            if let Err(why) = read(&p, name, set, &e) {
                failures.push(format!("{name} ({helper}) does not read {e:?}: {why}"));
            }
        }
    }
    eprintln!("{read_count} examples read");
    assert!(read_count > 100, "{read_count} examples");
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// What a helper cannot use it refuses, saying why in the app's voice: a
/// kind no set of its takes (a body where an axis is wanted, a point where
/// a path is), never quietly taken.
#[test]
fn what_a_helper_cannot_use_it_refuses_in_words() {
    let p = part();
    let sketches = |id: ObjectId| (id.0 == SKETCH).then(|| p.sketch.clone());
    let wires = |id: ObjectId| (id.0 == SKETCH).then(|| p.wires.clone());
    let cx = Cx::new(&p.bodies, &sketches, &wires).with_datums(&datum);
    let body = Pick::Body {
        body: ObjectId(BLOCK),
    };
    let point = p.sketch_point(false);
    let curved = p.face(FaceKind::Other);
    let refusals = [
        ("axis_of a body", axis_of(&cx, &body).map(drop)),
        ("axis_of a point", axis_of(&cx, &point).map(drop)),
        ("axis_of a freeform face", axis_of(&cx, &curved).map(drop)),
        ("plane_of a curved face", plane_of(&cx, &curved).map(drop)),
        ("plane_of a body", plane_of(&cx, &body).map(drop)),
        ("point_of a body", point_of(&cx, &body).map(drop)),
        ("path_of a point", path_of(&cx, &point).map(drop)),
        ("bodies_of a point", bodies_of(&cx, &point).map(drop)),
        ("profile_of a body", profile_of(&cx, &body).map(drop)),
        (
            "flat_face of a round face",
            flat_face(&cx, &p.face(FaceKind::Round)).map(drop),
        ),
    ];
    let mut failures = vec![];
    for (what, r) in refusals {
        match r {
            Ok(()) => failures.push(format!("{what}: taken")),
            Err(refusal) => {
                if let Err(fault) = voice::check(&refusal.reason.english()) {
                    failures.push(format!("{what}: {:?}: {fault}", refusal.reason));
                }
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
