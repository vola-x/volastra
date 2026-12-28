//! Writes a generated stand-in for a big real part, the size of an imported
//! aircraft: a lofted fuselage and wings of airfoil sections, ribs with
//! lightening holes, filleted brackets and bolts, some hundreds of solids
//! and a few hundred thousand triangles at the app's tolerance. Everything
//! here is made up. It is an aircraft from OCCT's calls:
//!
//! ```sh
//! make big-part            # target/big-part.step; BIG_PART_SCALE=2 doubles the small parts
//! cargo run --release -p cad-occt --example big_part -- out.step
//! ```
//!
//! File > Open of it is a new part with Import1 run in it, as for a real one.

use cad_occt::sweeps::{self, LoftOptions};
use cad_occt::{
    Boolean, Cancel, Curve3, Kind, Shape, boolean, fillet, make_faces, prism, refine,
    rotation_matrix, sketch_wires, transform, translation,
};
use std::f64::consts::PI;

type P = [f64; 3];
type R<T> = Result<T, cad_occt::OcctError>;

/// The airframe's size: a model aircraft's, whose mesh at the app's
/// 0.05 mm weighs what a real project's does (a few hundred thousand
/// triangles, about a second of meshing); a full-size one weighs six times.
const S: f64 = 0.35;

fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn line(a: P, b: P) -> Curve3 {
    Curve3 {
        kind: 0,
        start: a,
        end: b,
        centre: [0.0; 3],
        normal: [0.0, 0.0, 1.0],
        x_axis: [1.0, 0.0, 0.0],
        radius: 0.0,
        first: 0.0,
        last: 0.0,
    }
}

fn circle(centre: P, normal: P, radius: f64) -> Curve3 {
    // any direction square to the normal
    let a = if normal[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let d = a[0] * normal[0] + a[1] * normal[1] + a[2] * normal[2];
    let x = [
        a[0] - d * normal[0],
        a[1] - d * normal[1],
        a[2] - d * normal[2],
    ];
    let l = (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt();
    let x_axis = [x[0] / l, x[1] / l, x[2] / l];
    Curve3 {
        kind: 1,
        start: [0.0; 3],
        end: [0.0; 3],
        centre,
        normal,
        x_axis,
        radius,
        first: 0.0,
        last: 2.0 * PI,
    }
}

fn wire(curves: &[Curve3]) -> R<Shape> {
    Ok(sketch_wires(curves)?.0)
}

fn moved(shape: &Shape, by: P) -> R<Shape> {
    Ok(transform(shape, translation(by), false)?.shape)
}

/// A NACA 00xx section in XZ, leading edge at the origin: a B-spline from
/// the trailing edge over the top, round the nose and back underneath to
/// where it began.
fn airfoil(chord: f64, at: P) -> R<Shape> {
    let (thickness, n) = (0.12, 24);
    let pts: Vec<(f64, f64)> = (0..=n)
        .map(|i| {
            let x = (1.0 - (PI * i as f64 / n as f64).cos()) / 2.0;
            let t = 5.0
                * thickness
                * (0.2969 * x.sqrt() - 0.1260 * x - 0.3516 * x * x + 0.2843 * x.powi(3)
                    - 0.1036 * x.powi(4));
            (x, t)
        })
        .collect();
    let mut through: Vec<P> = pts
        .iter()
        .rev()
        .map(|&(x, t)| add([x * chord, 0.0, t * chord], at))
        .collect();
    through.extend(
        pts[1..]
            .iter()
            .map(|&(x, t)| add([x * chord, 0.0, -t * chord], at)),
    );
    // its thickness is nothing at the trailing edge: the curve ends where
    // it starts
    let last = through.len() - 1;
    through[last] = through[0];
    let skin = cad_occt::solids::edge_through(&through)?;
    Ok(sweeps::wires(&skin)?.shape)
}

fn loft(sections: &[Shape]) -> R<Shape> {
    let refs: Vec<&Shape> = sections.iter().collect();
    Ok(sweeps::loft(
        &refs,
        &[],
        LoftOptions {
            solid: true,
            ruled: false,
            closed: false,
            ..LoftOptions::default()
        },
        None,
        &Cancel::new(),
    )?
    .shape)
}

/// A tapered, swept wing of lofted airfoils, root at y0.
fn wing(span: f64, root: f64, tip: f64, sweep: f64, y0: f64, side: f64) -> R<Shape> {
    let sections = (0..5)
        .map(|k| {
            let f = k as f64 / 4.0;
            airfoil(
                root + (tip - root) * f,
                [sweep * f, side * (y0 + span * f), 0.0],
            )
        })
        .collect::<R<Vec<_>>>()?;
    loft(&sections)
}

/// A body of revolution, lofted through circles of varying radius.
fn fuselage(length: f64, radius: f64) -> R<Shape> {
    let rings = (0..9)
        .map(|k| {
            let f = k as f64 / 8.0;
            let r = radius * (PI * (0.06 + 0.88 * f)).sin().max(0.08);
            wire(&[circle([length * f, 0.0, 0.0], [1.0, 0.0, 0.0], r)])
        })
        .collect::<R<Vec<_>>>()?;
    loft(&rings)
}

fn extruded(profile: &Shape, by: P) -> R<Shape> {
    let face = make_faces(profile)?.shape;
    Ok(prism(&face, by, &Cancel::new())?.shape)
}

fn cylinder(radius: f64, height: f64, at: P, axis: P) -> R<Shape> {
    let w = wire(&[circle(at, axis, radius)])?;
    extruded(&w, [axis[0] * height, axis[1] * height, axis[2] * height])
}

fn cut(base: &Shape, tool: &Shape) -> R<Shape> {
    Ok(boolean(Boolean::Cut, &[base], &[tool], &Cancel::new())?.shape)
}

/// A rib: an airfoil plate 3 thick with lightening holes.
fn rib(chord: f64, at: P, holes: usize) -> R<Shape> {
    let mut plate = extruded(&airfoil(chord, [0.0; 3])?, [0.0, 3.0, 0.0])?;
    for h in 0..holes {
        let x = chord * (0.25 + 0.5 * h as f64 / (holes.max(2) - 1) as f64);
        plate = cut(
            &plate,
            &cylinder(chord * 0.03, 3.0, [x, 0.0, 0.0], [0.0, 1.0, 0.0])?,
        )?;
    }
    moved(&plate, at)
}

fn polygon(points: &[P]) -> R<Shape> {
    let curves: Vec<Curve3> = points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(&a, &b)| line(a, b))
        .collect();
    wire(&curves)
}

fn bracket(at: P, size: f64) -> R<Shape> {
    let (w, d, h) = (size, size * 0.6, size * 0.4);
    let base = polygon(&[
        at,
        add(at, [w, 0.0, 0.0]),
        add(at, [w, d, 0.0]),
        add(at, [0.0, d, 0.0]),
    ])?;
    let mut b = extruded(&base, [0.0, 0.0, h])?;
    // its upright edges rounded, where they round
    let upright: Vec<u32> = (1..=b.count(Kind::Edge) as u32)
        .filter(|&e| {
            sweeps::edge_discretized(&b, e, 2).is_ok_and(|p| {
                let v = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
                let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                l > 0.0 && (v[2] / l).abs() > 0.9
            })
        })
        .collect();
    let radii = vec![size * 0.15; upright.len()];
    if let Ok(o) = fillet(&b, &upright, &radii, &Cancel::new()) {
        b = o.shape;
    }
    for dx in [0.25, 0.75] {
        b = cut(
            &b,
            &cylinder(
                size * 0.08,
                size,
                add(at, [size * dx, size * 0.3, 0.0]),
                [0.0, 0.0, 1.0],
            )?,
        )?;
    }
    Ok(b)
}

fn bolt(at: P, d: f64) -> R<Shape> {
    let shank = cylinder(d / 2.0, d * 4.0, at, [0.0, 0.0, 1.0])?;
    let corners: Vec<P> = (0..6)
        .map(|i| {
            let a = PI / 3.0 * i as f64;
            add(at, [d * a.cos(), d * a.sin(), d * 4.0])
        })
        .collect();
    let head = extruded(&polygon(&corners)?, [0.0, 0.0, d * 0.7])?;
    let fused = boolean(Boolean::Fuse, &[&shank], &[&head], &Cancel::new())?.shape;
    Ok(refine(&fused)?.shape)
}

fn main() -> R<()> {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/big-part.step".into());
    let scale: usize = std::env::var("BIG_PART_SCALE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1)
        .max(1);
    let mut solids = vec![fuselage(2400.0 * S, 160.0 * S)?];
    for side in [1.0, -1.0] {
        solids.push(wing(
            1400.0 * S,
            520.0 * S,
            220.0 * S,
            260.0 * S,
            120.0 * S,
            side,
        )?);
        let tail = wing(420.0 * S, 240.0 * S, 120.0 * S, 140.0 * S, 30.0 * S, side)?;
        solids.push(moved(&tail, [2050.0 * S, 0.0, 60.0 * S])?);
    }
    let fin = wing(380.0 * S, 300.0 * S, 140.0 * S, 240.0 * S, 0.0, 1.0)?;
    let turn = rotation_matrix([0.0; 3], [1.0, 0.0, 0.0], PI / 2.0).expect("an axis");
    let fin = transform(&fin, turn, false)?.shape;
    solids.push(moved(&fin, [2000.0 * S, 0.0, 80.0 * S])?);
    for side in [1.0, -1.0] {
        let n = 12 * scale;
        for k in 0..n {
            let f = k as f64 / n as f64;
            let chord = (500.0 - 280.0 * f) * S;
            let at = [(260.0 * f + 20.0) * S, side * (150.0 + 1350.0 * f) * S, 0.0];
            solids.push(rib(chord, at, 3)?);
        }
    }
    for k in 0..60 * scale {
        let x = (150.0 + (k % 20) as f64 * 100.0) * S;
        let y = (-40.0 + (k / 20) as f64 * 30.0) * S;
        solids.push(bracket([x, y, -120.0 * S], 30.0 * S)?);
    }
    for k in 0..200 * scale {
        let x = (160.0 + (k % 40) as f64 * 50.0) * S;
        let y = (-60.0 + (k / 40) as f64 * 28.0) * S;
        solids.push(bolt([x, y, -125.0 * S], 4.0 * S)?);
    }
    let compound = Shape::compound(solids.iter())?;
    let mut writer = cad_occt::step::StepWriter::new()?;
    writer.add_part("big-part", &compound)?;
    let bytes = writer.write("big_part", &Cancel::new(), None)?;
    if let Some(dir) = std::path::Path::new(&out).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&out, bytes).map_err(|e| cad_occt::OcctError::Failed(e.to_string()))?;
    println!(
        "big-part: {} solids, {} faces -> {out}",
        solids.len(),
        compound.count(Kind::Face)
    );
    Ok(())
}
