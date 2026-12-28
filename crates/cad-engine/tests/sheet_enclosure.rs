//! The enclosure, through the engine program as the app starts it, built
//! as `showcase::sheet` builds it, and held to dimensions worked by hand. Every number here
//! is worked from the part's sizes and the bend's formulas alone, as
//! They are worked by hand, and nothing is read back from the engine to
//! work it. What gets cut is the DXF, so that is read as a shop's CAM would read it.

use cad_core::ids::DocId;
use cad_kernel::{KernelClient, KernelLauncher, SpawnedKernel, showcase};
use cad_protocol::geometry::{GeometryParams, differences};
use cad_protocol::methods::{feature, part};
use futures::executor::block_on;
use serde_json::Value;
use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, SQRT_2};
use std::path::PathBuf;

const EXACT: f64 = 1e-6;
/// A mesh's corners are f32s: about 1e-5 mm at 200 mm.
const IN_THE_MESH: f64 = 1e-4;
/// The DXF's numbers are written to six places.
const IN_THE_FILE: f64 = 2e-6;

const T: f64 = 2.0;
const R: f64 = 2.0;
/// DIN 6935's k = 0.65 + 0.5 lg(r/s) at r/s = 1, halved for the K in `BA = θ(r + K t)`.
const K: f64 = 0.325;
const W: f64 = 200.0;
const D: f64 = 120.0;
const H: f64 = 40.0;

/// `s = (r + t) tan(45°)`: a right-angle bend starts this far in from the outer sharp.
const S: f64 = R + T;
/// A wall stops this far short of the outer corner: `t + gap / √2`.
const WALL_BACK: f64 = T + 1.0 / SQRT_2;
/// A bend stops this far short: `s` and the corner's own relief, `t`.
const BEND_BACK: f64 = S + T;
/// The straight of a full wall, bend to top.
const WALL: f64 = H - S;
/// The hem's straight back down: reach less `r + t`.
const HEM_STRAIGHT: f64 = 12.0 - S;
/// The lip's straight, from its outer sharp.
const LIP: f64 = 15.0 - S;

/// `θ(r + K t)`, a right angle: 4.162610 mm.
fn ba() -> f64 {
    FRAC_PI_2 * (R + K * T)
}

/// The same at the hem's half turn: 8.325221 mm.
fn ba_hem() -> f64 {
    PI * (R + K * T)
}

/// The back wall's top edge less the lip's two offsets.
fn lip_width() -> f64 {
    W - 2.0 * WALL_BACK - 2.0 * 50.0
}

/// The flat's corners, in the place where the base lies: the base's panel stays put.
fn flat_box() -> ([f64; 2], [f64; 2]) {
    let across = ba() + WALL;
    let front = ba() + (WALL - S) + ba_hem() + HEM_STRAIGHT;
    let back = ba() + (WALL - S) + ba() + LIP;
    ([S - across, S - front], [W - S + across, D - S + back])
}

/// What the holes take from the sheet: four of ⌀6 and one of ⌀30 in the base, ⌀8 in the
/// right wall, ⌀5 in the front wall and two in the back, and the left wall's 30 by 12.
fn holes_area() -> f64 {
    PI * (4.0 * 9.0 + 225.0 + 16.0 + 3.0 * 6.25) + 30.0 * 12.0
}

/// Four rounds of radius 5, each taking `ρ²(1 − π/4)` off a square corner.
fn rounds_area() -> f64 {
    4.0 * 25.0 * (1.0 - PI / 4.0)
}

/// The V notches where the bends' lines meet the edge, 1 mm deep: at both ends of each
/// wall's bend (at its corners' reliefs), of the hem's and of the lip's (in its slots).
const NOTCHES: f64 = 12.0;
const NOTCH: f64 = 1.0;

/// What a V notch takes from the flat: square at its point, `d` in, `2d` across.
fn notch_area() -> f64 {
    NOTCH * NOTCH
}

/// The metal's area in the flat, worked panel by panel: 48320.1693 mm².
fn flat_area() -> f64 {
    let walled = W - 2.0 * WALL_BACK;
    let sided = D - 2.0 * WALL_BACK;
    // less a thickness-square notch at each of its corners
    let panel = (W - 2.0 * S) * (D - 2.0 * S) - 4.0 * T * T;
    let sides = 2.0 * ((D - 2.0 * BEND_BACK) * ba() + sided * WALL);
    let front = (W - 2.0 * BEND_BACK) * ba() + walled * (WALL - S + ba_hem() + HEM_STRAIGHT);
    // the wall along its whole top, less what the lip's bend takes back along its width
    // and a slot `t` wide and `s + t` deep at each end of it; then the lip
    let back = (W - 2.0 * BEND_BACK) * ba() + walled * WALL - lip_width() * S - 2.0 * T * (S + T)
        + lip_width() * (ba() + LIP);
    panel + sides + front + back - holes_area() - rounds_area() - NOTCHES * notch_area()
}

/// The folded part's volume: flat panels at their area times the thickness, each bend the
/// ring between its two radii along its run. A notch lies on its bend, where an area of the
/// flat is `t (r + t/2) / (r + K t)` of volume folded, the bend's middle over its neutral line.
fn folded_volume() -> f64 {
    let walled = W - 2.0 * WALL_BACK;
    let sided = D - 2.0 * WALL_BACK;
    let ring = |turn: f64| turn / 2.0 * ((R + T) * (R + T) - R * R);
    let panel = (W - 2.0 * S) * (D - 2.0 * S) - 4.0 * T * T;
    let flat = panel
        + 2.0 * sided * WALL
        + walled * (WALL - S + HEM_STRAIGHT)
        + walled * WALL
        + -lip_width() * S
        + -2.0 * T * (S + T)
        + lip_width() * LIP
        - holes_area()
        - rounds_area();
    let quarter_bends = 2.0 * (D - 2.0 * BEND_BACK) + 2.0 * (W - 2.0 * BEND_BACK) + lip_width();
    let notches = NOTCHES * notch_area() * T * (R + T / 2.0) / (R + K * T);
    flat * T + ring(FRAC_PI_2) * quarter_bends + ring(PI) * walled - notches
}

fn close(what: &str, got: f64, want: f64, tol: f64) {
    assert!(
        (got - want).abs() <= tol,
        "{what}: got {got}, want {want} (off by {})",
        got - want
    );
}

struct Enclosure {
    /// Held so the engine stays up.
    _spawned: SpawnedKernel,
    k: KernelClient,
    doc: DocId,
}

fn enclosure() -> Enclosure {
    let spawned = KernelLauncher::new(env!("CARGO_BIN_EXE_cad-engine"))
        .spawn()
        .expect("the engine starts");
    let k = spawned.client.clone();
    let tree = block_on(showcase::sheet::build(&k)).unwrap_or_else(|e| panic!("{e}"));
    Enclosure {
        _spawned: spawned,
        k,
        doc: tree.id,
    }
}

impl Enclosure {
    /// Its box as drawn: a body's own box is the quick one, which counts the whole surface
    /// of a B-spline face, and a notch wrapped on a bend walls itself with those
    /// (`tests/geometry/README.md`). The part's outside is flat walls, which a mesh has where
    /// they are.
    fn drawn_box(&self) -> [[f64; 3]; 2] {
        let tree = block_on(self.k.doc_tree(self.doc)).expect("its tree");
        let part = tree.part.expect("a part").name;
        let shape = block_on(self.k.shape_tessellate(
            cad_protocol::methods::shape::TessellateParams {
                fineness: None,
                fast: None,
                doc: self.doc,
                object: part,
                linear_deflection: 0.05,
                angular_deflection: 5.0,
                part: Default::default(),
                have: None,
            },
        ))
        .expect("its mesh");
        let [lo, hi] = shape.result.bbox;
        [lo.map(f64::from), hi.map(f64::from)]
    }

    fn geometry(&self) -> Value {
        block_on(self.k.part_geometry(GeometryParams {
            doc: self.doc,
            check: None,
        }))
        .expect("its geometry")
    }

    fn flat(&self) -> part::FlatBody {
        let mut flat = block_on(self.k.part_flat(self.doc)).expect("its flat");
        assert_eq!(flat.bodies.len(), 1);
        let body = flat.bodies.remove(0);
        assert_eq!(body.refused, None, "it should lie flat");
        body
    }

    fn dxf(&self, name: &str) -> String {
        let dir =
            std::env::temp_dir().join(format!("cad-sheet-enclosure-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path: PathBuf = dir.join("flat.dxf");
        block_on(self.k.part_export(part::ExportParams {
            doc: self.doc,
            path: path.clone(),
            format: part::ExportFormat::FlatDxf,
            bodies: vec![],
            tolerance: None,
            per_body: false,
            looks: vec![],
            replace: true,
        }))
        .expect("the flat written");
        std::fs::read_to_string(path).expect("the file")
    }
}

#[test]
fn folded_it_is_the_size_it_was_drawn() {
    let e = enclosure();
    let g = e.geometry();
    let bodies = g["bodies"].as_array().unwrap();
    assert_eq!(bodies.len(), 1);
    let b = &bodies[0];
    assert_eq!(b["valid"], Value::Bool(true));
    assert_eq!(b["solid"], Value::Bool(true));
    assert_eq!(b["shells"], 1);
    let [low, high] = e.drawn_box();
    for (i, (lo, hi)) in [(0.0, W), (0.0, D), (0.0, H)].into_iter().enumerate() {
        close("the low side", low[i], lo, IN_THE_MESH);
        close("the high side", high[i], hi, IN_THE_MESH);
    }
    close(
        "its volume",
        b["volume"].as_f64().unwrap(),
        folded_volume(),
        1e-3,
    );
    assert!(
        g["features"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["state"] == "ok"),
        "{}",
        g["features"]
    );
}

#[test]
fn flat_it_is_the_size_worked_by_hand() {
    let e = enclosure();
    let f = e.flat();
    close("thickness", f.thickness, T, EXACT);
    let (lo, hi) = flat_box();
    close(
        "across, 272.325 mm",
        f.high[0] - f.low[0],
        hi[0] - lo[0],
        EXACT,
    );
    close(
        "along, 215.813 mm",
        f.high[1] - f.low[1],
        hi[1] - lo[1],
        EXACT,
    );
    close("its low x", f.low[0], lo[0], EXACT);
    close("its low y", f.low[1], lo[1], EXACT);

    let g = e.geometry();
    let flats = g["flats"].as_array().unwrap();
    assert_eq!(flats.len(), 1, "one flat, held by the geometry tests");
    assert_eq!(flats[0]["lies_flat"], Value::Bool(true));
    let solid = &flats[0]["shape"];
    assert_eq!(solid["valid"], Value::Bool(true));
    close(
        "the metal's area, 48332.17 mm²",
        solid["volume"].as_f64().unwrap() / T,
        flat_area(),
        1e-3,
    );
    assert_eq!(flats[0]["bends"].as_array().unwrap().len(), 6);
}

/// Each bend where the flat says, in the middle of its own run, with what it comes to.
#[test]
fn each_bend_lies_where_the_hand_says_and_all_fold_the_one_way() {
    let e = enclosure();
    let f = e.flat();
    assert_eq!(f.bends.len(), 6, "{:?}", f.bends);
    let half = ba() / 2.0;
    let front_top = S - ba() - (WALL - S);
    let back_top = D - S + ba() + (WALL - S);
    // the line's constant coordinate, from and to along it, the angle and the allowance
    let across = |y: f64, from: f64, to: f64, a: f64, ba: f64| (1usize, y, from, to, a, ba);
    let along = |x: f64, from: f64, to: f64, a: f64, ba: f64| (0usize, x, from, to, a, ba);
    let wanted = [
        along(W - S + half, BEND_BACK, D - BEND_BACK, 90.0, ba()),
        along(S - half, BEND_BACK, D - BEND_BACK, 90.0, ba()),
        across(S - half, BEND_BACK, W - BEND_BACK, 90.0, ba()),
        across(D - S + half, BEND_BACK, W - BEND_BACK, 90.0, ba()),
        // the hem, the whole of the wall's top
        across(
            front_top - ba_hem() / 2.0,
            WALL_BACK,
            W - WALL_BACK,
            180.0,
            ba_hem(),
        ),
        // the lip, 50 mm short of each end of it
        across(
            back_top + half,
            WALL_BACK + 50.0,
            W - WALL_BACK - 50.0,
            90.0,
            ba(),
        ),
    ];
    for (fixed, at, from, to, angle, allowance) in wanted {
        let run = 1 - fixed;
        let found = f.bends.iter().find(|b| {
            (b.from[fixed] - at).abs() < 1e-3
                && (b.to[fixed] - at).abs() < 1e-3
                && (b.angle - angle).abs() < 1e-9
        });
        let Some(b) = found else {
            panic!(
                "no {angle}° bend at {at} on axis {fixed}: {:?}",
                f.bends
                    .iter()
                    .map(|b| (b.from, b.to, b.angle))
                    .collect::<Vec<_>>()
            );
        };
        let (a, z) = (b.from[run].min(b.to[run]), b.from[run].max(b.to[run]));
        // each end at its notch's point, the notch's depth in from where it met the edge
        close("where it starts", a, from + NOTCH, EXACT);
        close("where it ends", z, to - NOTCH, EXACT);
        close("its allowance", b.allowance, allowance, EXACT);
        close("its K", b.k, K, 1e-9);
        close("its radius", b.radius, R, EXACT);
    }
    // `up` is read from the face it happens to lie flat from: all alike is what the part
    // says, and which way that is for the shop the DXF's layers say
    assert!(
        f.bends.iter().all(|b| b.up == f.bends[0].up),
        "{:?}",
        f.bends
    );
}

/// A DXF's entities as a CAM package reads them: the layer and the numbers by group code.
#[derive(Debug)]
struct Entity {
    kind: String,
    layer: String,
    codes: HashMap<u32, f64>,
}

impl Entity {
    fn at(&self, code: u32) -> f64 {
        self.codes[&code]
    }
}

fn entities(text: &str) -> Vec<Entity> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let pairs: Vec<(u32, &str)> = lines
        .chunks(2)
        .filter(|c| c.len() == 2)
        .map(|c| (c[0].parse().expect("a group code"), c[1]))
        .collect();
    let start = pairs
        .iter()
        .position(|(c, v)| *c == 2 && *v == "ENTITIES")
        .expect("an ENTITIES section");
    let mut out: Vec<Entity> = vec![];
    for (code, value) in &pairs[start + 1..] {
        match code {
            0 if *value == "ENDSEC" => break,
            0 => out.push(Entity {
                kind: (*value).to_owned(),
                layer: String::new(),
                codes: HashMap::new(),
            }),
            8 => out.last_mut().expect("in an entity").layer = (*value).to_owned(),
            _ => {
                if let (Some(e), Ok(v)) = (out.last_mut(), value.parse::<f64>()) {
                    e.codes.insert(*code, v);
                }
            }
        }
    }
    out
}

/// The ends of an entity that has ends, in the file's coordinates.
fn ends(e: &Entity) -> Option<[[f64; 2]; 2]> {
    match e.kind.as_str() {
        "LINE" => Some([[e.at(10), e.at(20)], [e.at(11), e.at(21)]]),
        "ARC" => {
            let (c, r) = ([e.at(10), e.at(20)], e.at(40));
            let on = |deg: f64| {
                let a = deg.to_radians();
                [c[0] + r * a.cos(), c[1] + r * a.sin()]
            };
            Some([on(e.at(50)), on(e.at(51))])
        }
        _ => None,
    }
}

fn length_of(e: &Entity) -> f64 {
    match e.kind.as_str() {
        "LINE" => (e.at(11) - e.at(10)).hypot(e.at(21) - e.at(20)),
        "ARC" => {
            let mut sweep = e.at(51) - e.at(50);
            if sweep < 0.0 {
                sweep += 360.0;
            }
            e.at(40) * sweep.to_radians()
        }
        "CIRCLE" => 2.0 * PI * e.at(40),
        other => panic!("a {other} in a flat"),
    }
}

/// The file a laser is sent: the sheet's low corner at its origin, every hole where the
/// hand says, the outline closed, and every bend line marked to fold towards the reader.
#[test]
fn the_dxf_is_the_flat_worked_by_hand() {
    let e = enclosure();
    let all = entities(&e.dxf("worked"));
    let (lo, hi) = flat_box();
    let cut: Vec<&Entity> = all.iter().filter(|x| x.layer == "CUT").collect();
    assert!(
        all.iter()
            .all(|x| matches!(x.kind.as_str(), "LINE" | "ARC" | "CIRCLE")),
        "only what every CAM package reads"
    );

    // its extent: the outline's outermost edges here are all straight
    let (mut xs, mut ys) = (vec![], vec![]);
    for c in &cut {
        if let Some([p, q]) = ends(c) {
            xs.extend([p[0], q[0]]);
            ys.extend([p[1], q[1]]);
        }
    }
    let extent = |v: &[f64]| {
        (
            v.iter().copied().fold(f64::MAX, f64::min),
            v.iter().copied().fold(f64::MIN, f64::max),
        )
    };
    let (x0, x1) = extent(&xs);
    let (y0, y1) = extent(&ys);
    close("its low corner on the origin", x0, 0.0, IN_THE_FILE);
    close("its low corner on the origin", y0, 0.0, IN_THE_FILE);
    close("across", x1, hi[0] - lo[0], IN_THE_FILE);
    close("along", y1, hi[1] - lo[1], IN_THE_FILE);

    // every circle by hand, where it lies in the flat
    let mut wanted: Vec<(f64, [f64; 2])> = vec![
        (3.0, [20.0, 20.0]),
        (3.0, [180.0, 20.0]),
        (3.0, [20.0, 100.0]),
        (3.0, [180.0, 100.0]),
        (15.0, [100.0, 60.0]),
        // the right wall's, at 20 up from the base's outer face
        (4.0, [W - S + ba() + (20.0 - S), 60.0]),
        // the front wall's, 16 up, going the other way
        (2.5, [100.0, S - ba() - (16.0 - S)]),
        // the back wall's, 20 up
        (2.5, [60.0, D - S + ba() + (20.0 - S)]),
        (2.5, [140.0, D - S + ba() + (20.0 - S)]),
    ];
    let circles: Vec<&&Entity> = cut.iter().filter(|c| c.kind == "CIRCLE").collect();
    assert_eq!(circles.len(), wanted.len(), "{circles:?}");
    for c in circles {
        let at = [c.at(10) + lo[0], c.at(20) + lo[1]];
        let i = wanted
            .iter()
            .position(|(r, p)| {
                (r - c.at(40)).abs() < IN_THE_FILE
                    && (p[0] - at[0]).abs() < IN_THE_FILE
                    && (p[1] - at[1]).abs() < IN_THE_FILE
            })
            .unwrap_or_else(|| panic!("no hole of {} at {at:?}: {wanted:?}", c.at(40)));
        wanted.remove(i);
    }

    // the left wall's rectangle: its four sides, 12 across the bend and 30 along it
    let centre = [S - ba() - (20.0 - S) - lo[0], 60.0 - lo[1]];
    let side = |p: [f64; 2], q: [f64; 2]| {
        let same = |a: [f64; 2], b: [f64; 2]| {
            (a[0] - b[0]).abs() < IN_THE_FILE && (a[1] - b[1]).abs() < IN_THE_FILE
        };
        cut.iter().any(|c| {
            c.kind == "LINE"
                && ends(c)
                    .is_some_and(|[a, b]| (same(a, p) && same(b, q)) || (same(a, q) && same(b, p)))
        })
    };
    let (a, b) = (6.0, 15.0);
    let corners = [
        [centre[0] - a, centre[1] - b],
        [centre[0] + a, centre[1] - b],
        [centre[0] + a, centre[1] + b],
        [centre[0] - a, centre[1] + b],
    ];
    for i in 0..4 {
        assert!(
            side(corners[i], corners[(i + 1) % 4]),
            "the left wall's cut should have a side from {:?} to {:?}",
            corners[i],
            corners[(i + 1) % 4]
        );
    }

    // closed: every end met by exactly one other, so a CAM package finds a loop
    let mut met: HashMap<(i64, i64), u32> = HashMap::new();
    for c in &cut {
        if let Some([p, q]) = ends(c) {
            for at in [p, q] {
                let key = ((at[0] * 1e3).round() as i64, (at[1] * 1e3).round() as i64);
                *met.entry(key).or_default() += 1;
            }
        }
    }
    let open: Vec<_> = met.iter().filter(|(_, n)| **n != 2).collect();
    assert!(open.is_empty(), "ends not met once each: {open:?}");

    // the outline's whole length against the flat solid's own: its sides' area over `t`
    let g = e.geometry();
    let solid = &g["flats"][0]["shape"];
    let (area, volume) = (
        solid["area"].as_f64().unwrap(),
        solid["volume"].as_f64().unwrap(),
    );
    let around = (area - 2.0 * volume / T) / T;
    let written: f64 = cut.iter().map(|c| length_of(c)).sum();
    close("the outline's length", written, around, 1e-3);

    // all six fold the one way: up, out of the page, to the side the walls rise on
    let up: Vec<&Entity> = all.iter().filter(|x| x.layer == "BEND_UP").collect();
    let down = all.iter().filter(|x| x.layer == "BEND_DOWN").count();
    assert_eq!((up.len(), down), (6, 0));
    assert!(up.iter().all(|b| b.kind == "LINE"));
    let mut runs: Vec<f64> = up.iter().map(|b| length_of(b)).collect();
    runs.sort_by(f64::total_cmp);
    let mut hand = vec![
        lip_width(),
        D - 2.0 * BEND_BACK,
        D - 2.0 * BEND_BACK,
        W - 2.0 * BEND_BACK,
        W - 2.0 * BEND_BACK,
        W - 2.0 * WALL_BACK,
    ];
    hand.sort_by(f64::total_cmp);
    for (got, want) in runs.iter().zip(&hand) {
        close(
            "a bend line's length",
            *got,
            *want - 2.0 * NOTCH,
            IN_THE_FILE,
        );
    }
}

#[test]
fn sheet_checks_have_nothing_to_say_about_it() {
    let e = enclosure();
    let c = block_on(e.k.part_sheet_checks(e.doc)).expect("its checks");
    assert_eq!(c.bodies.len(), 1);
    let b = &c.bodies[0];
    assert_eq!(b.refused, None);
    assert_eq!((b.holes, b.bends), (10, 6), "what it looked at");
    assert!(b.findings.is_empty(), "{:?}", b.findings);
}

/// Saved and opened it is the same, numbers and all, with no rebuild.
#[test]
fn saved_and_opened_it_is_the_same_part() {
    let e = enclosure();
    let before = e.geometry();
    let dir =
        std::env::temp_dir().join(format!("cad-sheet-enclosure-saved-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Enclosure.vola");
    block_on(e.k.doc_save(e.doc, Some(&file))).expect("saved");
    let opened = block_on(e.k.doc_open(&file)).expect("opened").id;
    let after = block_on(e.k.part_geometry(GeometryParams {
        doc: opened,
        check: None,
    }))
    .expect("its geometry");
    let d = differences(&before, &after);
    assert!(d.is_empty(), "{d:?}");
}

/// The whole part from one number. The thickness changed, each bend reads its new K from
/// the table, every wall keeps its outside and the flat follows, as it must for a shop
/// whose stock is another gauge. r/t is now 4/3, so `k = 0.65 + 0.5 lg(4/3)`.
#[test]
fn another_thickness_goes_through_the_whole_part() {
    let e = enclosure();
    let tree = block_on(e.k.doc_tree(e.doc)).expect("its tree");
    let base = tree
        .part
        .expect("a part")
        .features
        .into_iter()
        .find(|f| f.kind == cad_core::document::FeatureKind::BaseFlange)
        .expect("a Base Flange");
    let got = block_on(e.k.feature_get(feature::GetParams {
        doc: e.doc,
        feature: base.name.clone(),
    }))
    .expect("it reads back");
    let mut call = got.call.clone().expect("a Base Flange's call");
    assert_eq!(call.tool, "feature.base_flange", "{call:?}");
    let t = 1.5;
    call.params.insert("sheet_thickness".into(), t);
    let made = block_on(e.k.feature_update(feature::UpdateParams {
        doc: e.doc,
        feature: base.name.clone(),
        call,
        scope: feature::Scope::All,
        expressions: Default::default(),
        progress: None,
    }))
    .expect("it rebuilds");
    assert!(
        made.recompute.failures.is_empty(),
        "{:?}",
        made.recompute.failures
    );

    let g = e.geometry();
    let _ = &g["bodies"][0];
    let [_, high] = e.drawn_box();
    close("still as wide", high[0], W, IN_THE_MESH);
    close("still as deep", high[1], D, IN_THE_MESH);
    close("still as high", high[2], H, IN_THE_MESH);

    let f = e.flat();
    let k = (0.65 + 0.5 * (R / t).log10()) / 2.0;
    let (s, ba) = (R + t, FRAC_PI_2 * (R + k * t));
    let across = W - 2.0 * s + 2.0 * (ba + H - s);
    close("across at 1.5 mm", f.high[0] - f.low[0], across, 1e-5);
    let hem = PI * (R + k * t);
    let along = (D - 2.0 * s)
        + (ba + (H - 2.0 * s) + hem + (12.0 - s))
        + (ba + (H - 2.0 * s) + ba + (15.0 - s));
    close("along at 1.5 mm", f.high[1] - f.low[1], along, 1e-5);
    assert_eq!(f.bends.len(), 6);
    for b in &f.bends {
        close("every bend's new K", b.k, k, 1e-9);
    }
    // the lip's two reliefs are a thickness deep unless typed, now less than the radius
    // they are held to: true, and it is the one thing the thinner sheet has to answer
    let c = block_on(e.k.part_sheet_checks(e.doc)).expect("its checks");
    let said = &c.bodies[0].findings;
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(
        said.iter().all(|x| x.kind == part::SheetCheck::SmallRelief),
        "{said:?}"
    );
}

/// A brake's punch decides the radius, so that has to go through the whole part too. The
/// walls and the lip take the sheet's new radius and K; the hem keeps its typed gap, so its
/// radius and K stay as they were.
#[test]
fn another_radius_goes_through_the_whole_part() {
    let e = enclosure();
    let tree = block_on(e.k.doc_tree(e.doc)).expect("its tree");
    let base = tree
        .part
        .expect("a part")
        .features
        .into_iter()
        .find(|f| f.kind == cad_core::document::FeatureKind::BaseFlange)
        .expect("a Base Flange");
    let got = block_on(e.k.feature_get(feature::GetParams {
        doc: e.doc,
        feature: base.name.clone(),
    }))
    .expect("it reads back");
    let r = 3.0;
    let mut call = got.call.clone().expect("a Base Flange's call");
    assert_eq!(call.tool, "feature.base_flange", "{call:?}");
    call.params.insert("radius".into(), r);
    let made = block_on(e.k.feature_update(feature::UpdateParams {
        doc: e.doc,
        feature: base.name.clone(),
        call,
        scope: feature::Scope::All,
        expressions: Default::default(),
        progress: None,
    }))
    .expect("it rebuilds");
    assert!(
        made.recompute.failures.is_empty(),
        "{:?}",
        made.recompute.failures
    );

    let g = e.geometry();
    let _ = &g["bodies"][0];
    let [_, high] = e.drawn_box();
    close("still as wide", high[0], W, IN_THE_MESH);
    close("still as deep", high[1], D, IN_THE_MESH);
    close("still as high", high[2], H, IN_THE_MESH);

    let f = e.flat();
    let k = (0.65 + 0.5 * (r / T).log10()) / 2.0;
    let (s, ba) = (r + T, FRAC_PI_2 * (r + k * T));
    let across = W - 2.0 * s + 2.0 * (ba + H - s);
    close("across at R 3", f.high[0] - f.low[0], across, 1e-5);
    let along = (D - 2.0 * s)
        + (ba + (H - s - S) + ba_hem() + HEM_STRAIGHT)
        + (ba + (H - 2.0 * s) + ba + (15.0 - s));
    close("along at R 3", f.high[1] - f.low[1], along, 1e-5);
    assert_eq!(f.bends.len(), 6);
    for b in &f.bends {
        if b.angle > 179.0 {
            close("the hem's own radius", b.radius, R, EXACT);
            close("the hem's own K", b.k, K, 1e-9);
        } else {
            close("the new radius", b.radius, r, EXACT);
            close("the new K", b.k, k, 1e-9);
        }
    }
}
