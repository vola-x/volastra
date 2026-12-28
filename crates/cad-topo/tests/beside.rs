//! An edge found by what it runs between (`beside`): a rod let
//! into a tube's side meets it in a ring that is in pieces, and one long enough
//! to come through into the tube has its own side in pieces, which gives every
//! piece of the ring another id. A reference to each is put on that piece all
//! the same, there and back, the whole moved and made larger with it.

mod common;
use cad_occt::Curve3;
use cad_topo::{Kind, NamedShape, Reference, resolve};
use common::*;

/// A disc of radius `r` about `centre`, square to `normal`, everything scaled
/// by `s`.
fn disc(tag: u64, centre: [f64; 3], normal: [f64; 3], r: f64, s: f64) -> Vec<Tagged> {
    vec![Tagged(
        tag,
        Curve3 {
            kind: 1,
            centre: centre.map(|x| x * s),
            normal,
            // its seam neither level nor upright
            x_axis: match normal[0] == 0.0 {
                true => [1.0, 0.0, 0.0],
                false => [0.0, 0.6, 0.8],
            },
            radius: r * s,
            ..Default::default()
        },
    )]
}

/// A tube 20 across with a bore 14 across, and a rod let into its side from
/// outside, as far as `to` from the axis.
fn joined(to: f64, s: f64) -> NamedShape {
    let z = [0.0, 0.0, 1.0];
    let up = [0.0, 0.0, 30.0 * s];
    let outer = extrude_by(10, &sketch_as(11, &disc(100, [0.0; 3], z, 10.0, s)), up);
    let bore = extrude_by(12, &sketch_as(13, &disc(110, [0.0; 3], z, 7.0, s)), up);
    let rod = extrude_by(
        14,
        &sketch_as(15, &disc(120, [25.0, 0.0, 15.0], [1.0, 0.0, 0.0], 2.0, s)),
        [(to - 25.0) * s, 0.0, 0.0],
    );
    fuse(17, &cut(16, &outer, &bore), &rod)
}

/// The edges between the tube's outside and the rod: outside it, so further
/// from its axis than its bore.
fn ring(shape: &NamedShape, s: f64) -> Vec<u32> {
    let t = &shape.topology;
    let far = |p: [f64; 3]| p[0].hypot(p[1]);
    (1..=t.edges.len() as u32)
        .filter(|&i| {
            let e = &t.edges[i as usize - 1];
            e.curve > 1 && far(e.middle) > 9.0 * s
        })
        .collect()
}

/// Whether `edge` of `to` is `was` of `from`, `s` times as large: its ends where
/// those are, and its middle about there (a curve fitted again has another
/// halfway).
fn is(from: &NamedShape, was: u32, to: &NamedShape, edge: u32, s: f64) -> bool {
    let (a, b) = (
        &from.topology.edges[was as usize - 1],
        &to.topology.edges[edge as usize - 1],
    );
    let off =
        |p: [f64; 3], q: [f64; 3]| (0..3).map(|k| (p[k] * s - q[k]).abs()).fold(0.0, f64::max);
    let ends = off(a.start, b.start).max(off(a.end, b.end));
    let turned = off(a.start, b.end).max(off(a.end, b.start));
    ends.min(turned) < 1e-3 && off(a.middle, b.middle) < 0.2
}

#[test]
fn a_ring_is_found_when_what_it_joins_is_split() {
    let (short, through) = (joined(8.5, 1.0), joined(0.0, 1.2));
    for (from, to, s) in [(&short, &through, 1.2), (&through, &short, 1.0 / 1.2)] {
        let pieces = ring(from, if s > 1.0 { 1.0 } else { 1.2 });
        assert!(pieces.len() > 1, "the ring is in pieces");
        for i in pieces {
            let was = Reference::to(from, Kind::Edge, i).expect("a reference");
            assert!(to.index_of(Kind::Edge, was.id).is_none(), "its id is gone");
            let found = resolve(&was, to).one();
            assert!(
                found.is_some_and(|j| is(from, i, to, j, s)),
                "piece {i}: {found:?}, {:?}",
                was.beside
            );
        }
    }
}

/// What it ran between is not enough where nothing runs there now: the tube
/// without its rod has no such edge, and none is found.
#[test]
fn a_ring_is_lost_with_what_it_joined() {
    let whole = joined(0.0, 1.0);
    let z = [0.0, 0.0, 1.0];
    let bare = extrude_by(
        10,
        &sketch_as(11, &disc(100, [0.0; 3], z, 10.0, 1.0)),
        [0.0, 0.0, 30.0],
    );
    for i in ring(&whole, 1.0) {
        let was = Reference::to(&whole, Kind::Edge, i).expect("a reference");
        assert_eq!(resolve(&was, &bare).one(), None);
    }
}
