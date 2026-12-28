//! A mesh's edge lines at several finenesses: a round edge drawn as
//! true as its faces has dozens of segments, which a body a few pixels across
//! does not need, and an assembly of hundreds of them spent most of a frame
//! on. Each level leaves out the points that stray less than so much from the
//! lines left; a frame draws each run of bodies at the coarsest that strays
//! less than a pixel shows (`fitting`).

use crate::renderer::LineInstance;
use glam::Vec3;
use std::ops::Range;

/// How far a level strays, as a share of the run's box's diagonal: each good
/// up to four times the size on screen of the next.
const SHARES: [f32; 4] = [1.0 / 2048.0, 1.0 / 512.0, 1.0 / 128.0, 1.0 / 32.0];
/// A level is kept where it leaves out at least this share of the segments
/// of the one before it; else it would be memory for nothing.
const WORTH: f32 = 0.2;
/// The most a line drawn may stray from the true one, pixels of the frame.
const STRAY_PX: f32 = 0.4;

/// Some of a buffer's segments: all of a mesh's edges, no point further from
/// the true ones than `strays`, in the mesh's units.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Level {
    pub strays: f32,
    pub segments: Range<u32>,
}

/// `lines`, a mesh's edges as they are (each edge's segments one after
/// another), with its coarser levels put after them; `diagonal`, its box's.
pub(crate) fn add(lines: &mut Vec<LineInstance>, diagonal: f32) -> Vec<Level> {
    let mut levels = vec![Level {
        strays: 0.0,
        segments: 0..lines.len() as u32,
    }];
    if !diagonal.is_finite() || diagonal <= 0.0 {
        return levels;
    }
    for share in SHARES {
        let last = levels.last().expect("the edges as they are are the first");
        let strays = share * diagonal;
        let from = last.segments.start as usize..last.segments.end as usize;
        // simplified from the last level, so what it strays is in it already
        let coarser = simplified(&lines[from.clone()], strays - last.strays);
        if coarser.len() as f32 > (1.0 - WORTH) * from.len() as f32 {
            continue;
        }
        let start = lines.len() as u32;
        lines.extend(coarser);
        levels.push(Level {
            strays,
            segments: start..lines.len() as u32,
        });
    }
    levels
}

/// The segments to draw where a unit of the mesh is `scale` pixels: the
/// coarsest level straying less than shows.
pub(crate) fn fitting(levels: &[Level], scale: f32) -> Range<u32> {
    let fits = |l: &&Level| l.strays * scale <= STRAY_PX;
    // (a scale that is no number fits none: the edges as they are)
    let level = levels.iter().rev().find(fits).or(levels.first());
    level.map_or(0..0, |l| l.segments.clone())
}

/// `lines` with every run of joined segments of one edge drawn by as few of
/// its points as keep the rest within `most` of it.
fn simplified(lines: &[LineInstance], most: f32) -> Vec<LineInstance> {
    let mut out = Vec::new();
    let mut from = 0;
    while from < lines.len() {
        let mut to = from + 1;
        while to < lines.len() && carries_on(&lines[to - 1], &lines[to]) {
            to += 1;
        }
        simplify_run(&lines[from..to], most, &mut out);
        from = to;
    }
    out
}

/// `b` goes on from where `a` ends, a line of the same edge.
fn carries_on(a: &LineInstance, b: &LineInstance) -> bool {
    a.b == b.a
        && a.pick_id == b.pick_id
        && a.color == b.color
        && a.width == b.width
        && a.background == b.background
}

/// One run: split at the point furthest from the chord while that is further
/// than `most` (Douglas and Peucker's), its ends kept.
fn simplify_run(run: &[LineInstance], most: f32, out: &mut Vec<LineInstance>) {
    let point = |k: usize| {
        Vec3::from(if k < run.len() {
            run[k].a
        } else {
            run[k - 1].b
        })
    };
    // spans of points still to do, the first last
    let mut spans = vec![(0, run.len())];
    while let Some((i, j)) = spans.pop() {
        let (a, b) = (point(i), point(j));
        let mut worst = (0.0f32, i);
        for k in i + 1..j {
            let d = to_segment(point(k), a, b);
            // (a point nowhere is kept: its lines are not drawn, as before)
            if d > worst.0 || d.is_nan() {
                worst = (if d.is_nan() { f32::INFINITY } else { d }, k);
            }
        }
        // a closed edge has no chord to be near: a dot of it stays
        let closed = a == b && worst.1 > i;
        if worst.0 > most || closed {
            spans.push((worst.1, j));
            spans.push((i, worst.1));
            continue;
        }
        let pull = run[i..j].iter().fold(-1.0f32, |p, l| p.max(l.pull));
        out.push(LineInstance {
            a: a.to_array(),
            b: b.to_array(),
            // it is hidden by what is in front of it by more than it strays
            pull: if pull < 0.0 || j == i + 1 {
                pull
            } else {
                pull + most
            },
            ..run[i]
        });
    }
}

fn to_segment(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let along = ab.length_squared();
    if along <= 0.0 {
        return p.distance(a);
    }
    p.distance(a + ab * ((p - a).dot(ab) / along).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: Vec3, b: Vec3, pick_id: u32) -> LineInstance {
        LineInstance {
            a: a.to_array(),
            b: b.to_array(),
            color: [0.0; 4],
            pick_id,
            width: 1.0,
            background: 0,
            pull: 0.01,
        }
    }

    /// A circle of `r` in `n` segments, edge `id`.
    fn circle(r: f32, n: usize, id: u32) -> Vec<LineInstance> {
        let at = |k: usize| {
            let t = std::f32::consts::TAU * (k % n) as f32 / n as f32;
            Vec3::new(r * t.cos(), r * t.sin(), 0.0)
        };
        (0..n).map(|k| line(at(k), at(k + 1), id)).collect()
    }

    #[test]
    fn each_level_is_all_the_edges_and_strays_no_more_than_it_says() {
        let mut lines = circle(3.0, 126, 1);
        lines.extend(circle(1.5, 126, 2));
        lines.push(line(Vec3::ZERO, Vec3::Z * 10.0, 3));
        let whole = lines.clone();
        let levels = add(&mut lines, 12.0);
        assert_eq!(levels[0].segments, 0..whole.len() as u32);
        assert_eq!(lines[..whole.len()], whole);
        assert!(levels.len() > 2, "{levels:?}");
        for l in &levels {
            let of = &lines[l.segments.start as usize..l.segments.end as usize];
            for id in 1..=3 {
                let of: Vec<_> = of.iter().filter(|x| x.pick_id == id).collect();
                assert!(!of.is_empty(), "edge {id} left out");
                for w in whole.iter().filter(|w| w.pick_id == id) {
                    let p = Vec3::from(w.a);
                    let near = of.iter().map(|x| to_segment(p, x.a.into(), x.b.into()));
                    let near = near.fold(f32::INFINITY, f32::min);
                    assert!(near <= l.strays + 1e-5, "{near} past {}", l.strays);
                }
            }
        }
        for two in levels.windows(2) {
            assert!(two[1].segments.len() < two[0].segments.len());
        }
    }

    #[test]
    fn a_body_big_on_screen_is_drawn_as_it_is_and_a_small_one_by_a_few() {
        let mut lines = circle(3.0, 126, 1);
        let levels = add(&mut lines, 8.5);
        assert_eq!(fitting(&levels, 1000.0), 0..126);
        assert_eq!(fitting(&levels, f32::INFINITY), 0..126);
        assert_eq!(fitting(&levels, f32::NAN), 0..126);
        // (round still where it is three pixels across)
        let dot = fitting(&levels, 0.5);
        assert!((2..=16).contains(&dot.len()), "{dot:?}");
        // a mesh with no edges, or no box, has its own and no more
        assert_eq!(fitting(&add(&mut vec![], 8.5), 1.0), 0..0);
        assert_eq!(add(&mut circle(3.0, 9, 1), f32::NEG_INFINITY).len(), 1);
    }
}
