//! Text compared line by line, and two changes of one text merged: an algorithmic part's script, which is all its file
//! holds. The shortest edit is by Myers' method on the lines between what the
//! two start and end with alike, given up past [`MOST_EDITS`] for the whole of
//! that middle removed and added.

use std::ops::Range;

/// The most lines added and removed worked out line by line. Past it the
/// middle of the two is shown removed whole and added whole: its memory
/// grows with its square.
const MOST_EDITS: usize = 2000;

/// An edit of the older lines into the newer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// The older line and the newer one, alike.
    Same(usize, usize),
    Removed(usize),
    Added(usize),
}

/// A script's lines: split at each newline, a last one ending the text
/// starting none, a carriage return before it dropped.
pub fn lines_of(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return vec![];
    }
    let mut lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    if text.ends_with('\n') {
        lines.pop();
    }
    lines
}

/// The edits from `a` to `b`: what they start and end with alike kept, the
/// middle by [`myers`].
pub fn edits(a: &[&str], b: &[&str]) -> Vec<Op> {
    let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let mut ops: Vec<Op> = (0..head).map(|i| Op::Same(i, i)).collect();
    let (am, bm) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    match myers(am, bm) {
        Some(mid) => ops.extend(mid.into_iter().map(|op| match op {
            Op::Same(i, j) => Op::Same(i + head, j + head),
            Op::Removed(i) => Op::Removed(i + head),
            Op::Added(j) => Op::Added(j + head),
        })),
        None => {
            ops.extend((0..am.len()).map(|i| Op::Removed(i + head)));
            ops.extend((0..bm.len()).map(|j| Op::Added(j + head)));
        }
    }
    let (ae, be) = (a.len() - tail, b.len() - tail);
    ops.extend((0..tail).map(|i| Op::Same(ae + i, be + i)));
    ops
}

/// The shortest edit from `a` to `b` (Myers, 1986: the furthest reach on
/// each diagonal for each number of edits, then back from the end); none
/// past [`MOST_EDITS`].
fn myers(a: &[&str], b: &[&str]) -> Option<Vec<Op>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let most = (n + m).min(MOST_EDITS as isize);
    let off = most + 1;
    let mut v = vec![0isize; 2 * off as usize + 1];
    // the reach on each diagonal before each step: diagonals -d..=d
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let at = |k: isize| (k + off) as usize;
    let mut done = None;
    'steps: for d in 0..=most {
        trace.push(v[at(-d)..=at(d)].to_vec());
        let mut k = -d;
        while k <= d {
            let mut x = if k == -d || (k != d && v[at(k - 1)] < v[at(k + 1)]) {
                v[at(k + 1)]
            } else {
                v[at(k - 1)] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[at(k)] = x;
            if x >= n && y >= m {
                done = Some(d);
                break 'steps;
            }
            k += 2;
        }
    }
    let last = done?;
    let mut ops = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (0..=last).rev() {
        let row = &trace[d as usize];
        // the reach on diagonal `k` before step `d`, kept as -d..=d
        let reach = |k: isize| row[(k + d) as usize];
        let k = x - y;
        let prev_k = if k == -d || (k != d && reach(k - 1) < reach(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let (px, py) = if d == 0 {
            (0, 0)
        } else {
            let px = reach(prev_k);
            (px, px - prev_k)
        };
        while x > px && y > py {
            x -= 1;
            y -= 1;
            ops.push(Op::Same(x as usize, y as usize));
        }
        if d > 0 {
            if x == px {
                ops.push(Op::Added(py as usize));
            } else {
                ops.push(Op::Removed(px as usize));
            }
        }
        x = px;
        y = py;
    }
    ops.reverse();
    Some(ops)
}

/// What became of a run of lines in the two texts made from one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// The same in all three.
    Same,
    /// Changed by the first alone, or by the second.
    Ours,
    Theirs,
    /// Changed alike by both.
    Alike,
    /// Changed by both, each its own way.
    Apart,
}

/// A run of lines, by where it is in each of the three: from line 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub base: Range<usize>,
    pub ours: Range<usize>,
    pub theirs: Range<usize>,
    pub made: Made,
}

/// The line of `b` each line of `a` is, where it is in both.
fn kept(a: &[&str], b: &[&str]) -> Vec<Option<usize>> {
    let mut out = vec![None; a.len()];
    for op in edits(a, b) {
        if let Op::Same(i, j) = op {
            out[i] = Some(j);
        }
    }
    out
}

/// `ours` and `theirs`, both made from `base`, as runs of lines in order: the
/// three are cut where a line is the same in all of them, so changes with no
/// such line between them are one run.
pub fn merge(base: &[&str], ours: &[&str], theirs: &[&str]) -> Vec<Run> {
    let (in_ours, in_theirs) = (kept(base, ours), kept(base, theirs));
    let mut out: Vec<Run> = vec![];
    let (mut b, mut o, mut t) = (0, 0, 0);
    loop {
        let next = (b..base.len()).find_map(|i| Some((i, in_ours[i]?, in_theirs[i]?)));
        let (i, j, k) = next.unwrap_or((base.len(), ours.len(), theirs.len()));
        if i > b || j > o || k > t {
            changed(
                &mut out,
                [base, ours, theirs],
                Run {
                    base: b..i,
                    ours: o..j,
                    theirs: t..k,
                    made: Made::Apart,
                },
            );
        }
        if next.is_none() {
            return out;
        }
        match out.last_mut() {
            Some(r) if r.made == Made::Same => {
                (r.base.end, r.ours.end, r.theirs.end) = (i + 1, j + 1, k + 1);
            }
            _ => out.push(Run {
                base: i..i + 1,
                ours: j..j + 1,
                theirs: k..k + 1,
                made: Made::Same,
            }),
        }
        (b, o, t) = (i + 1, j + 1, k + 1);
    }
}

/// Adds a run that is not the same in all three, by whose change it is. Where
/// both changed it, the lines they start and end it with alike are no question.
fn changed(out: &mut Vec<Run>, [base, ours, theirs]: [&[&str]; 3], r: Run) {
    let (b, o, t) = (
        &base[r.base.clone()],
        &ours[r.ours.clone()],
        &theirs[r.theirs.clone()],
    );
    let made = if o == b {
        Made::Theirs
    } else if t == b {
        Made::Ours
    } else if o == t {
        Made::Alike
    } else {
        Made::Apart
    };
    // neither left with nothing, which would read as deleted
    let most = o.len().min(t.len()).saturating_sub(1);
    let head = o.iter().zip(t).take(most).take_while(|(x, y)| x == y);
    let head = if made == Made::Apart { head.count() } else { 0 };
    let ends = o.iter().rev().zip(t.iter().rev()).take(most - head);
    let tail = ends.take_while(|(x, y)| x == y).count();
    let tail = if made == Made::Apart { tail } else { 0 };
    if head > 0 {
        out.push(Run {
            base: r.base.start..r.base.start,
            ours: r.ours.start..r.ours.start + head,
            theirs: r.theirs.start..r.theirs.start + head,
            made: Made::Alike,
        });
    }
    let end = |x: &Range<usize>| x.end - tail;
    out.push(Run {
        base: r.base.clone(),
        ours: r.ours.start + head..end(&r.ours),
        theirs: r.theirs.start + head..end(&r.theirs),
        made,
    });
    if tail > 0 {
        out.push(Run {
            base: r.base.end..r.base.end,
            ours: end(&r.ours)..r.ours.end,
            theirs: end(&r.theirs)..r.theirs.end,
            made: Made::Alike,
        });
    }
}

/// One change of `a` into `b`: the lines of `a` it takes the place of (none:
/// where it puts its own in), and its own.
fn changes<'a>(a: &[&str], b: &[&'a str]) -> Vec<(Range<usize>, Vec<&'a str>)> {
    let mut out: Vec<(Range<usize>, Vec<&str>)> = vec![];
    let (mut at, mut open) = (0, false);
    for op in edits(a, b) {
        if let Op::Same(i, _) = op {
            (at, open) = (i + 1, false);
            continue;
        }
        if !std::mem::replace(&mut open, true) {
            out.push((at..at, vec![]));
        }
        let now = out.last_mut().expect("just opened");
        match op {
            Op::Removed(i) => {
                now.0.end = i + 1;
                at = i + 1;
            }
            Op::Added(j) => now.1.push(b[j]),
            Op::Same(..) => {}
        }
    }
    out
}

/// What both changed of `base` in one: each one's changes where no two are of
/// the same lines or put in at the same place, else the lines of the first and
/// then the second's.
pub fn both<'a>(base: &[&'a str], ours: &[&'a str], theirs: &[&'a str]) -> Vec<&'a str> {
    let mut all = changes(base, ours);
    let by_theirs = changes(base, theirs);
    let meet = |a: &Range<usize>, b: &Range<usize>| {
        (a.start < b.end && b.start < a.end) || (a.is_empty() && a == b)
    };
    if (all.iter()).any(|(a, _)| by_theirs.iter().any(|(b, _)| meet(a, b))) {
        // what they start and end with alike, once
        let most = ours.len().min(theirs.len());
        let same = |(x, y): &(&&str, &&str)| x == y;
        let head = ours.iter().zip(theirs).take_while(same).count();
        let ends = ours.iter().rev().zip(theirs.iter().rev());
        let tail = ends.take(most - head).take_while(same).count();
        return (ours[..ours.len() - tail].iter())
            .chain(&theirs[head..])
            .copied()
            .collect();
    }
    all.extend(by_theirs);
    all.sort_by_key(|(r, _)| (r.start, r.end));
    let (mut out, mut at) = (vec![], 0);
    for (r, lines) in all {
        out.extend(&base[at..r.start]);
        out.extend(lines);
        at = r.end;
    }
    out.extend(&base[at..]);
    out
}
