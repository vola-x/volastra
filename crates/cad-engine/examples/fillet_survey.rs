//! Fillets tried on a real part's own edges: a spread of the
//! sharp edges of the bodies it ends with, and of its faces' whole loops, each
//! at three radii that leave the faces beside it room. A line each, tabs
//! between: what it is, whether it builds, how long that took and, refused,
//! where OCCT's own fillet stopped. The fillet matrix asks the same of
//! generated parts; this says how it goes on models people draw.
//!
//! `cargo run --release -p cad-engine --example fillet_survey -- part.vola [edges] [loops] [at once] > out.tsv`
//!
//! `FILLET_ONLY=<body>:<edge>[,<edge>…]:<radius>` tries that one alone, as the
//! lines name it (with `CAD_FILLET_TIMES`, `CAD_BLEND_LOG`), or several
//! with `;` between, `FILLET_AGAIN` times over: whether they come out the same
//! side by side. `FILLET_OUT=<folder>` keeps what each makes there, and the next
//! time says how far what is made then is from it. `FILLET_HELD` says each try
//! that changes the body it is given.
use cad_engine::Engine;
use cad_features::Built;
use cad_occt::{Cancel, Kind, Shape, fillet_radii, fillet_report};
use cad_topo::NamedShape;
use serde_json::json;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

type V = [f64; 3];

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V, b: V, k: f64) -> V {
    [a[0] + k * b[0], a[1] + k * b[1], a[2] + k * b[2]]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: V) -> V {
    let n = dot(a, a).sqrt().max(1e-300);
    [a[0] / n, a[1] / n, a[2] / n]
}

const SURFACES: [&str; 11] = [
    "plane",
    "cylinder",
    "cone",
    "sphere",
    "torus",
    "bezier",
    "b-spline",
    "revolution",
    "extrusion",
    "offset",
    "other",
];

/// A sharp edge: how it meets, and the widest radius its faces have room for.
struct Sharp {
    edge: u32,
    convex: bool,
    /// The angle between the ways its two faces go from it, degrees.
    angle: f64,
    kinds: String,
    room: f64,
}

/// Edge `e` of `s` where it is sharp: between two faces turning by more than
/// five degrees at its middle.
fn sharp(s: &NamedShape, e: u32) -> Option<Sharp> {
    let info = &s.topology.edges[e as usize - 1];
    if info.degenerated || s.topology.is_seam(e) || info.length < 1e-3 {
        return None;
    }
    let mut faces = s.topology.faces_of_edge(e).to_vec();
    faces.sort_unstable();
    faces.dedup();
    let [f, g] = faces[..] else { return None };
    let pts = s.shape.edge_points(e, 41).ok().filter(|p| p.len() == 41)?;
    let (m, t) = (pts[20], unit(sub(pts[21], pts[19])));
    let step = (info.length * 0.01).clamp(1e-4, 0.05);
    let mut normals = vec![];
    let mut into = vec![];
    let mut clear = f64::MAX;
    for face in [f, g] {
        let shape = s.shape.sub_shape(Kind::Face, face).ok()?;
        let (_, n) = cad_occt::solids::face_near(&shape, m).ok()?;
        let c = unit(cross(n, t));
        let off = |p| shape.distances_of(&[p]).map_or(f64::MAX, |d| d[0]);
        into.push(if off(add(m, c, step)) < off(add(m, c, -step)) {
            c
        } else {
            [-c[0], -c[1], -c[2]]
        });
        normals.push(n);
        // as far as the face's other edges are, those that meet this one left
        // out: how far a round can reach over it
        for &other in s.topology.edges_of_face(face) {
            let o = &s.topology.edges[other as usize - 1];
            let meets = |v: u32| v != 0 && (v == info.first_vertex || v == info.last_vertex);
            if other == e || o.degenerated || meets(o.first_vertex) || meets(o.last_vertex) {
                continue;
            }
            let edge = s.shape.sub_shape(Kind::Edge, other).ok()?;
            for d in edge
                .distances_of(&[pts[4], pts[12], m, pts[28], pts[36]])
                .ok()?
            {
                clear = clear.min(d);
            }
        }
    }
    let (a, b) = (dot(into[0], normals[1]), dot(into[1], normals[0]));
    let turn = dot(normals[0], normals[1])
        .clamp(-1.0, 1.0)
        .acos()
        .to_degrees();
    if turn < 5.0 || a.abs() < 1e-3 || a * b <= 0.0 {
        return None;
    }
    let angle = dot(into[0], into[1]).clamp(-1.0, 1.0).acos();
    // no wider than the edge is long: past that its ends are all there is
    let room = clear.min(info.length) * (0.5 * angle).tan();
    let mut kinds =
        [f, g].map(|f| SURFACES[s.topology.faces[f as usize - 1].surface.min(10) as usize]);
    kinds.sort_unstable();
    Some(Sharp {
        edge: e,
        convex: a < 0.0,
        angle: angle.to_degrees(),
        kinds: kinds.join("/"),
        room,
    })
}

/// What meets edge `x` at each of its ends: the other edges there, convex
/// (`+`) or concave (`-`) with the angle between their faces, or smooth (`~`),
/// and how far each turns from the way the edge runs.
fn ends(s: &NamedShape, x: &Sharp, all: &BTreeMap<u32, Sharp>) -> String {
    let info = &s.topology.edges[x.edge as usize - 1];
    let Ok(pts) = s.shape.edge_points(x.edge, 41) else {
        return String::new();
    };
    let mut said = vec![];
    for (v, at, way) in [
        (info.first_vertex, pts[0], unit(sub(pts[0], pts[1]))),
        (info.last_vertex, pts[40], unit(sub(pts[40], pts[39]))),
    ] {
        if v == 0 || info.first_vertex == info.last_vertex {
            said.push("closed".to_owned());
            continue;
        }
        let mut there: Vec<String> = s
            .topology
            .edges_of_vertex(v)
            .iter()
            .filter(|&&o| o != x.edge && !s.topology.edges[o as usize - 1].degenerated)
            .map(|&o| {
                let on = s.shape.edge_points(o, 41).unwrap_or_default();
                let turn = on.first().zip(on.last()).map_or(f64::NAN, |(a, b)| {
                    let near = |p: &V| dot(sub(*p, at), sub(*p, at));
                    let away = if near(a) < near(b) {
                        sub(on[1], *a)
                    } else {
                        sub(on[on.len() - 2], *b)
                    };
                    dot(unit(away), way).clamp(-1.0, 1.0).acos().to_degrees()
                });
                match all.get(&o) {
                    Some(o) if o.convex => format!("+{:.0}@{turn:.0}", o.angle),
                    Some(o) => format!("-{:.0}@{turn:.0}", o.angle),
                    None => format!("~@{turn:.0}"),
                }
            })
            .collect();
        there.sort();
        said.push(there.join(" "));
    }
    said.join(" | ")
}

/// `x` to two figures, as a person types a radius.
fn typed(x: f64) -> f64 {
    let k = 10f64.powi(1 - x.abs().log10().floor() as i32);
    (x * k).round() / k
}

/// `n` of `list`, spread evenly.
fn spread<T>(list: Vec<T>, n: usize) -> Vec<T> {
    let all = list.len();
    let take = |i: usize| all <= n || (i * n) / all != ((i + 1) * n) / all;
    let mut i = 0;
    list.into_iter()
        .filter(|_| {
            i += 1;
            take(i - 1)
        })
        .collect()
}

struct Try {
    body: usize,
    edges: Vec<u32>,
    radius: f64,
    what: String,
    rung: &'static str,
}

/// Keeps what a fillet made in the file `at`, or, where one is kept there, says
/// how far apart the two are: the same places of each edge and face of both,
/// by their parameters.
fn beside(at: &std::path::Path, made: &Shape) {
    let Ok(kept) = std::fs::read(at) else {
        let bytes = made.to_binary().expect("the shape's bytes");
        std::fs::write(at, bytes).expect("FILLET_OUT is a folder");
        return;
    };
    let kept = Shape::from_binary(&kept).expect("a shape kept before");
    let places = |s: &Shape| s.sample(9, 9).expect("places on it");
    let (was, is) = (places(&kept), places(made));
    let apart = |(a, b): (&[f64; 3], &[f64; 3])| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>();
    let furthest = was.iter().zip(&is).map(apart).fold(0.0, f64::max).sqrt();
    let volume = |s: &Shape| s.volume().unwrap_or(f64::NAN);
    eprintln!(
        "{}: {} and {} places, at most {furthest:.1e} apart; volume {:.17e} and {:.17e}",
        at.display(),
        was.len(),
        is.len(),
        volume(&kept),
        volume(made)
    );
}

/// How a try went: "ok", or why not in a word; seconds; what OCCT said.
fn go(shape: &Shape, t: &Try) -> (String, f64, String) {
    let radii = vec![t.radius; t.edges.len()];
    let cancel = Cancel::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let (s, e, r, c) = (
        shape.clone(),
        t.edges.clone(),
        radii.clone(),
        cancel.clone(),
    );
    std::thread::spawn(move || {
        let from = Instant::now();
        let made = fillet_radii(&s, &e, &r, &r, &c);
        let took = from.elapsed().as_secs_f64();
        // what it made, by all that is in it: two builds that say the same made
        // the same
        let said = made.map(|m| {
            let mut h = DefaultHasher::new();
            m.shape.to_binary().unwrap_or_default().hash(&mut h);
            let volume = |s: &Shape| s.volume().unwrap_or(f64::NAN);
            if let Some(out) = std::env::var_os("FILLET_OUT") {
                let name = format!("{e:?}-{}", r[0]);
                beside(&std::path::Path::new(&out).join(name), &m.shape);
            }
            format!(
                "{:016x} volume {:+.4e}",
                h.finish(),
                volume(&m.shape) - volume(&s)
            )
        });
        let _ = tx.send((said.map_err(|e| e.to_string()), took));
    });
    let got = rx.recv_timeout(Duration::from_secs(60));
    match got {
        Ok((Ok(made), took)) => ("ok".into(), took, made),
        Ok((Err(why), took)) => {
            // what the checks say of OCCT's own, where it built one
            let checks = cad_occt::fillet_try(shape, &t.edges, &radii, &radii, &[], 0)
                .map_or_else(
                    |e| e.to_string(),
                    |n| {
                        format!(
                            "state {} loosest {:.1e} strays {:.1e} wrapped {} angle {:.2} local {} gap {:.1e} mends {}",
                            n[0], n[1], n[2], n[3], n[5], n[6], n[7], n[8]
                        )
                    },
                );
            let said = fillet_report(shape, &t.edges, &radii, &radii).map_or_else(
                |e| e.to_string(),
                |r| {
                    let faults: Vec<&str> = r.faults().iter().map(|f| f.1).collect();
                    format!(
                        "{} {} {}; {checks}",
                        r.stage_word(),
                        faults.join(","),
                        r.vertices.len() / 3
                    )
                },
            );
            (why.replace(['\n', '\t'], " "), took, said)
        }
        Err(_) => {
            cancel.cancel();
            ("still running after 60 s".into(), 60.0, String::new())
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a part");
    let mut number = |or: usize| args.next().and_then(|a| a.parse().ok()).unwrap_or(or);
    let (edges, loops, at_once) = (number(60), number(20), number(1));
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    e.handle("doc.open", json!({ "path": path }))
        .unwrap_or_else(|err| panic!("{}", err.message));
    let doc = e.docs.values().next().expect("the part");
    // each body as the last feature that has it left it
    let mut last = BTreeMap::new();
    for id in doc.model.doc.order() {
        let built = doc.results.built.get(id).map(|b| &b.result);
        if let Some(Ok(Built::Solid { bodies, .. })) = built.map(|r| r.as_ref().map(|r| &**r)) {
            last = bodies.iter().map(|b| (b.id.0, b.shape.clone())).collect();
        }
    }
    let bodies: Vec<(u64, NamedShape)> = last
        .into_iter()
        .filter(|(_, s): &(u64, NamedShape)| s.topology.solids == 1)
        .collect();
    let name = std::path::Path::new(&path)
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());

    let mut tries: Vec<Try> = vec![];
    if let Ok(only) = std::env::var("FILLET_ONLY") {
        let again: usize =
            std::env::var("FILLET_AGAIN").map_or(1, |n| n.parse().expect("how often"));
        for one in std::iter::repeat_n(only.split(';'), again).flatten() {
            let mut said = one.split(':');
            let mut next = || said.next().expect("body:edges:radius");
            let id: u64 = next().parse().expect("a body");
            let edges = next()
                .split(',')
                .map(|e| e.parse().expect("an edge"))
                .collect();
            tries.push(Try {
                body: bodies.iter().position(|b| b.0 == id).expect("that body"),
                edges,
                radius: next().parse().expect("a radius"),
                what: "asked".into(),
                rung: "",
            });
        }
    } else {
        let mut single = vec![];
        let mut whole = vec![];
        for (k, (_, s)) in bodies.iter().enumerate() {
            let found: BTreeMap<u32, Sharp> = (1..=s.topology.edges.len() as u32)
                .filter_map(|e| sharp(s, e).map(|x| (e, x)))
                .collect();
            for f in 1..=s.topology.faces.len() as u32 {
                let on: Vec<&Sharp> = s
                    .topology
                    .edges_of_face(f)
                    .iter()
                    .filter_map(|e| found.get(e))
                    .collect();
                if on.len() > 1 {
                    let room = on.iter().map(|x| x.room).fold(f64::MAX, f64::min);
                    let kind = SURFACES[s.topology.faces[f as usize - 1].surface.min(10) as usize];
                    whole.push((k, on.iter().map(|x| x.edge).collect::<Vec<_>>(), room, kind));
                }
            }
            let at: BTreeMap<u32, String> = found
                .iter()
                .map(|(e, x)| (*e, ends(s, x, &found)))
                .collect();
            single.extend(found.into_values().map(|x| (k, at[&x.edge].clone(), x)));
        }
        eprintln!(
            "{name}: {} bodies, {} sharp edges, {} loops",
            bodies.len(),
            single.len(),
            whole.len()
        );
        for (k, at, x) in spread(single, edges) {
            for (rung, part) in [("small", 0.1), ("middle", 0.35), ("wide", 0.7)] {
                tries.push(Try {
                    body: k,
                    edges: vec![x.edge],
                    radius: typed(x.room * part),
                    what: format!(
                        "{} {} {:.0} ends {at}",
                        if x.convex { "convex" } else { "concave" },
                        x.kinds,
                        x.angle
                    ),
                    rung,
                });
            }
        }
        for (k, on, room, kind) in spread(whole, loops) {
            for (rung, part) in [("small", 0.1), ("middle", 0.35)] {
                tries.push(Try {
                    body: k,
                    radius: typed(room * part),
                    what: format!("loop of {} round a {kind}", on.len()),
                    edges: on.clone(),
                    rung,
                });
            }
        }
    }
    // whether each body is still what it was after each try (one at a time)
    let held = std::env::var_os("FILLET_HELD").is_some();
    let bytes = |k: usize| bodies[k].1.shape.to_binary().unwrap_or_default();
    let was: Vec<Vec<u8>> = (0..bodies.len()).filter(|_| held).map(bytes).collect();
    let next = AtomicUsize::new(0);
    let said = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..at_once.max(1) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(t) = tries.get(i) else { return };
                    let edges: Vec<String> = t.edges.iter().map(u32::to_string).collect();
                    let id = format!("{}:{}:{}", bodies[t.body].0, edges.join(","), t.radius);
                    // named before it is tried: one may take the process with it
                    if std::env::var_os("FILLET_SAY").is_some() {
                        eprintln!("trying {id}");
                    }
                    let (how, took, report) = go(&bodies[t.body].1.shape, t);
                    if held && was[t.body] != bytes(t.body) {
                        eprintln!("{name}: {id} ({how}) changed the body it was given");
                    }
                    let line = format!(
                        "{name}\t{}:{}:{}\t{}\t{}\t{how}\t{took:.2}\t{report}",
                        bodies[t.body].0,
                        edges.join(","),
                        t.radius,
                        t.what,
                        t.rung
                    );
                    said.lock().unwrap().insert(i, (line, how == "ok", took));
                }
            });
        }
    });
    let said = said.into_inner().unwrap();
    for (line, ..) in said.values() {
        println!("{line}");
    }
    let ok = said.values().filter(|s| s.1).count();
    let took: f64 = said.values().map(|s| s.2).sum();
    eprintln!("{name}: {ok} of {} build, {took:.1} s in all", said.len());
    // a try still running holds no exit, nor loses what it runs on under it
    cad_engine::leave(0);
}
