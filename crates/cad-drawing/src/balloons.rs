//! Where Auto Balloon puts the balloons of a view: round
//! it, evenly spaced, clear of what is beside it, each as near as can be to
//! the part it numbers and no two leaders crossing.

use crate::geom::{self, Bounds, P2};

/// The space between a view and the balloons round it, sheet mm.
const GAP: f64 = 8.0;
/// The space between two balloons beside each other, sheet mm.
pub const BETWEEN: f64 = 4.0;
/// How many rows of balloons a view may have round it.
const ROWS: usize = 6;

/// Where the balloons of a view go: for each item, which of its points
/// (`tips`, sheet mm, never empty) its leader ends on, and the balloon's
/// centre. `around` is the view, `frame` what is inside the border, `taken`
/// what else is on the sheet, `spacing` between two balloons' centres
/// (a balloon across and [`BETWEEN`]).
pub fn place(
    tips: &[Vec<P2>],
    around: &Bounds,
    frame: &Bounds,
    taken: &[Bounds],
    spacing: f64,
) -> Vec<(P2, P2)> {
    if tips.is_empty() {
        return vec![];
    }
    let mut free = Vec::new();
    let mut any = Vec::new();
    for row in 0..ROWS {
        // every second row between the balloons of the one before, for its
        // leaders to go between them
        let ring = ring(
            &around.inflate(GAP + spacing * (row as f64 + 0.5)),
            spacing,
            row % 2 == 1,
        );
        for at in ring {
            let mine = Bounds::new(at, at).inflate(spacing / 2.0);
            let inside = frame.contains(mine.min) && frame.contains(mine.max);
            if inside && !taken.iter().any(|b| b.intersects(&mine)) {
                free.push(at);
            }
            any.push(at);
        }
        // half as many places again as balloons, for each to be near its part
        if free.len() * 2 >= tips.len() * 3 {
            break;
        }
    }
    // no room for them all beside the view: over what is there, to be moved
    let places = if free.len() >= tips.len() { free } else { any };
    let nearest = |p: P2| {
        places
            .iter()
            .map(|q| geom::dist(p, *q))
            .fold(f64::INFINITY, f64::min)
    };
    let tips: Vec<P2> = tips
        .iter()
        .map(|points| {
            points
                .iter()
                .copied()
                .min_by(|a, b| nearest(*a).total_cmp(&nearest(*b)))
                .unwrap_or(around.center())
        })
        .collect();
    // the leaders shortest in all: two that crossed would be shorter swapped
    let cost: Vec<Vec<f64>> = tips
        .iter()
        .map(|t| places.iter().map(|q| geom::dist(*t, *q)).collect())
        .collect();
    let mut at = matched(&cost);
    untangle(&tips, &places, &mut at, spacing);
    let mut at: Vec<P2> = at.into_iter().map(|k| places[k]).collect();
    slide(&tips, &mut at, frame, taken, spacing);
    tips.into_iter().zip(at).collect()
}

/// What is wrong with balloon `i` among the others at `at`: how many
/// balloons its leader goes through, theirs through it, and how many leaders
/// it crosses; and how long its leader is.
fn tangled(i: usize, tips: &[P2], at: &[P2], spacing: f64) -> (usize, f64) {
    // the circle and a hair: half the spacing would call every leader between
    // two balloons one that goes through both
    let radius = (spacing - BETWEEN) / 2.0 + 0.5;
    let through = |a: P2, b: P2, c: P2| geom::dist(geom::closest_on_segment(c, a, b).0, c) < radius;
    let (tip, me) = (tips[i], at[i]);
    let wrong = (0..at.len())
        .filter(|j| *j != i)
        .map(|j| {
            let (other, its) = (tips[j], at[j]);
            usize::from(through(tip, me, its))
                + usize::from(through(other, its, me))
                + usize::from(cross(tip, me, other, its))
        })
        .sum();
    (wrong, geom::dist(tip, me))
}

/// Slides a balloon still tangled along or across its row, as little as
/// makes it less so, clear of the others and of what is taken: a leader at a
/// slant goes between two balloons of the row in front only from beside the
/// gap.
fn slide(tips: &[P2], at: &mut [P2], frame: &Bounds, taken: &[Bounds], spacing: f64) {
    /// Steps to a spacing, and how many of them a balloon may go.
    const STEPS: f64 = 8.0;
    const MOST: i32 = 12;
    for i in 0..at.len() {
        let mut best = tangled(i, tips, at, spacing).0;
        let from = at[i];
        let mut to = from;
        for k in 1..=MOST {
            for (x, y) in [
                (0, k),
                (0, -k),
                (k, 0),
                (-k, 0),
                (k, k),
                (k, -k),
                (-k, k),
                (-k, -k),
            ] {
                if best == 0 {
                    break;
                }
                let step = |n: i32| f64::from(n) * spacing / STEPS;
                let p = [from[0] + step(x), from[1] + step(y)];
                let mine = Bounds::new(p, p).inflate(spacing / 2.0);
                let clear = frame.contains(mine.min)
                    && frame.contains(mine.max)
                    && !taken.iter().any(|b| b.intersects(&mine))
                    && (0..at.len())
                        .all(|j| j == i || geom::dist(at[j], p) > spacing - BETWEEN / 2.0);
                if !clear {
                    continue;
                }
                at[i] = p;
                let wrong = tangled(i, tips, at, spacing).0;
                if wrong < best {
                    best = wrong;
                    to = p;
                }
            }
        }
        at[i] = to;
    }
}

/// Moves a balloon, or swaps two, where a leader goes through another
/// balloon or crosses another leader and the change leaves fewer that do: the
/// shortest leaders in all may still run through the row in front of theirs. `at`: each balloon's place.
fn untangle(tips: &[P2], places: &[P2], at: &mut [usize], spacing: f64) {
    /// Times every balloon is looked at: few are left tangled after one.
    const PASSES: usize = 4;
    let cost = |i: usize, at: &[usize]| {
        let at: Vec<P2> = at.iter().map(|k| places[*k]).collect();
        tangled(i, tips, &at, spacing)
    };
    // fewer wrong, then shorter; a tenth of a millimetre is no gain
    let better = |a: (usize, f64), b: (usize, f64)| a.0 < b.0 || (a.0 == b.0 && a.1 < b.1 - 0.1);
    for _ in 0..PASSES {
        let mut moved = false;
        for i in 0..at.len() {
            let now = cost(i, at);
            if now.0 == 0 {
                continue;
            }
            let was = at[i];
            // the gain of the best change, and the place it takes
            let mut best: Option<(i64, f64, usize)> = None;
            for k in 0..places.len() {
                if k == was {
                    continue;
                }
                let holder = at.iter().position(|x| *x == k);
                let before = holder.map_or(now, |j| add(now, cost(j, at)));
                at[i] = k;
                if let Some(j) = holder {
                    at[j] = was;
                }
                let after = holder.map_or_else(|| cost(i, at), |j| add(cost(i, at), cost(j, at)));
                at[i] = was;
                if let Some(j) = holder {
                    at[j] = k;
                }
                let gain = (before.0 as i64 - after.0 as i64, before.1 - after.1);
                if better(after, before)
                    && best.is_none_or(|b| gain.0 > b.0 || (gain.0 == b.0 && gain.1 > b.1))
                {
                    best = Some((gain.0, gain.1, k));
                }
            }
            if let Some((_, _, k)) = best {
                if let Some(j) = at.iter().position(|x| *x == k) {
                    at[j] = was;
                }
                at[i] = k;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
}

fn add(a: (usize, f64), b: (usize, f64)) -> (usize, f64) {
    (a.0 + b.0, a.1 + b.1)
}

/// Whether two leaders cross; two that end on the same point do not.
fn cross(a: P2, b: P2, c: P2, d: P2) -> bool {
    let side = |p: P2, q: P2, r: P2| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    side(a, b, c) * side(a, b, d) < -1e-9 && side(c, d, a) * side(c, d, b) < -1e-9
}

/// Points round a rectangle, `spacing` apart at least, each side's centred
/// on it, the corners left out. `between`: where the gaps would be.
fn ring(b: &Bounds, spacing: f64, between: bool) -> Vec<P2> {
    let mut out = Vec::new();
    for axis in 0..2 {
        let (lo, hi) = (b.min[axis], b.max[axis]);
        let n = (((hi - lo) / spacing).floor() as usize).max(1);
        // one fewer, centred on the side as well, falls between them
        let n = if between { (n - 1).max(1) } else { n };
        let first = (lo + hi) / 2.0 - spacing * (n - 1) as f64 / 2.0;
        for k in 0..n {
            let along = first + spacing * k as f64;
            for across in [b.min[1 - axis], b.max[1 - axis]] {
                out.push(if axis == 0 {
                    [along, across]
                } else {
                    [across, along]
                });
            }
        }
    }
    out
}

/// Which column each row takes for the least sum, each column once: the
/// Hungarian method by shortest augmenting paths (rows no more than columns).
fn matched(cost: &[Vec<f64>]) -> Vec<usize> {
    let n = cost.len();
    let m = cost.first().map_or(0, Vec::len);
    // potentials and matches from 1, column 0 the row being put in
    let (mut u, mut v) = (vec![0.0; n + 1], vec![0.0; m + 1]);
    let mut row_of = vec![0usize; m + 1];
    let mut before = vec![0usize; m + 1];
    for i in 1..=n {
        row_of[0] = i;
        let mut at = 0;
        let mut least = vec![f64::INFINITY; m + 1];
        let mut used = vec![false; m + 1];
        loop {
            used[at] = true;
            let row = row_of[at];
            let (mut delta, mut next) = (f64::INFINITY, 0);
            for j in 1..=m {
                if used[j] {
                    continue;
                }
                let c = cost[row - 1][j - 1] - u[row] - v[j];
                if c < least[j] {
                    least[j] = c;
                    before[j] = at;
                }
                if least[j] < delta {
                    delta = least[j];
                    next = j;
                }
            }
            for j in 0..=m {
                if used[j] {
                    u[row_of[j]] += delta;
                    v[j] -= delta;
                } else {
                    least[j] -= delta;
                }
            }
            at = next;
            if row_of[at] == 0 {
                break;
            }
        }
        while at != 0 {
            row_of[at] = row_of[before[at]];
            at = before[at];
        }
    }
    let mut out = vec![0; n];
    for j in 1..=m {
        if row_of[j] > 0 {
            out[row_of[j] - 1] = j - 1;
        }
    }
    out
}
