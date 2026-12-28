//! Placing views: the Projected View sector gesture, the alignment that
//! moves views in line with one another together along their line, and
//! snapping a dragged view to its neighbours' centres and edges with
//! guides (Alt turns it off), and snapping a dragged sheet to the other
//! sheets on the canvas.

use crate::geom::{self, Bounds, P2};
use crate::layout::Layout;
use crate::model::{Drawing, SHEET_GAP, SheetId, View, ViewId, ViewKind};

/// The sector of the cursor around a view's centre (sheet frame, y down)
/// as a projection direction `(right, up)`: eight sectors of 45°.
pub fn sector(center: P2, p: P2) -> [i8; 2] {
    let d = geom::sub(p, center);
    let a = (-d[1]).atan2(d[0]); // y up
    let k = ((a / std::f64::consts::FRAC_PI_4).round() as i32).rem_euclid(8);
    match k {
        0 => [1, 0],
        1 => [1, 1],
        2 => [0, 1],
        3 => [-1, 1],
        4 => [-1, 0],
        5 => [-1, -1],
        6 => [0, -1],
        _ => [1, -1],
    }
}

/// What an aligned view shares with its parent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lock {
    Free,
    /// Beside it: the same height, this one.
    KeepY(f64),
    /// Above or below it: the same x, this one.
    KeepX(f64),
}

pub fn lock(d: &Drawing, v: &View) -> Lock {
    if !v.aligned {
        return Lock::Free;
    }
    let Some(parent) = v.kind.parent().and_then(|p| d.view(p)) else {
        return Lock::Free;
    };
    if parent.sheet != v.sheet {
        return Lock::Free;
    }
    let Some(quarters) = turned_alike(d, v, parent) else {
        return Lock::Free;
    };
    let lock = match &v.kind {
        ViewKind::Projected { dir: [_, 0], .. } => Lock::KeepY(parent.at[1]),
        ViewKind::Projected { dir: [0, _], .. } => Lock::KeepX(parent.at[0]),
        ViewKind::Section { a, b, .. } => {
            let u = geom::norm(geom::sub(*b, *a));
            if u[1].abs() < 1e-9 {
                Lock::KeepX(parent.at[0])
            } else if u[0].abs() < 1e-9 {
                Lock::KeepY(parent.at[1])
            } else {
                Lock::Free
            }
        }
        _ => Lock::Free,
    };
    // both a quarter turn round: beside becomes above or below
    match (lock, quarters % 2 == 1) {
        (Lock::KeepY(_), true) => Lock::KeepX(parent.at[0]),
        (Lock::KeepX(_), true) => Lock::KeepY(parent.at[1]),
        (lock, _) => lock,
    }
}

/// How many quarter turns a view and its parent are both turned, when they
/// are turned alike by a whole number of them: only then do their lines
/// meet across the sheet's rows and columns. None: turned apart, so not
/// kept in line.
fn turned_alike(d: &Drawing, v: &View, parent: &View) -> Option<u32> {
    let (tv, tp) = (
        crate::layout::view_turn(d, v).rem_euclid(360.0),
        crate::layout::view_turn(d, parent).rem_euclid(360.0),
    );
    let apart = (tv - tp).rem_euclid(360.0);
    if apart > 1e-9 && apart < 360.0 - 1e-9 {
        return None;
    }
    let q = tp / 90.0;
    ((q - q.round()).abs() < 1e-9).then(|| q.round() as u32 % 4)
}

/// Which share of a move passes between an aligned view and its parent:
/// `(down, up)`, parent to view and view to parent, as masks. One beside
/// its parent shares its height, both ways; one above or below it, its
/// x; one in line at another angle (an oblique section) follows all of
/// its parent's move and leads none of it; one not aligned, or on another
/// sheet, none.
fn link(d: &Drawing, v: &View) -> Option<(P2, P2)> {
    match lock(d, v) {
        Lock::KeepY(_) => Some(([0.0, 1.0], [0.0, 1.0])),
        Lock::KeepX(_) => Some(([1.0, 0.0], [1.0, 0.0])),
        Lock::Free
            if v.aligned
                && v.kind
                    .parent()
                    .and_then(|p| d.view(p))
                    .is_some_and(|p| p.sheet == v.sheet && turned_alike(d, v, p).is_some()) =>
        {
            Some(([1.0, 1.0], [0.0, 0.0]))
        }
        Lock::Free => None,
    }
}

/// Every view a move of `id` by `delta` moves, and by how much: it all of
/// it, and the views in line with it, through its parent and the views
/// projected from it, only the share along their line. Dragging the front view sideways takes the views above and
/// below it along and leaves the one beside it; dragging that one up takes
/// the front view, and the row, with it.
/// Views align in a tree, so each is reached one way.
pub fn moves(d: &Drawing, id: ViewId, delta: P2) -> Vec<(ViewId, P2)> {
    let mask = |a: P2, m: P2| [a[0] * m[0], a[1] * m[1]];
    let mut out = vec![(id, delta)];
    let mut i = 0;
    while i < out.len() {
        let (v, dv) = out[i];
        i += 1;
        let Some(view) = d.view(v) else { continue };
        let mut next = Vec::new();
        if let (Some(parent), Some((_, up))) = (view.kind.parent(), link(d, view)) {
            next.push((parent, mask(dv, up)));
        }
        for k in d.children_of(v) {
            if let Some((down, _)) = d.view(k).and_then(|child| link(d, child)) {
                next.push((k, mask(dv, down)));
            }
        }
        for (n, dn) in next {
            if dn != [0.0, 0.0] && !out.iter().any(|(o, _)| *o == n) {
                out.push((n, dn));
            }
        }
    }
    out
}

impl Drawing {
    /// Moves a view's origin to `at` (sheet millimetres); the views in
    /// line with it take the share of the move along their line
    /// ([`moves`]).
    pub fn move_view(&mut self, id: ViewId, at: P2) {
        let Some(v) = self.view(id) else { return };
        let delta = geom::sub(at, v.at);
        if delta == [0.0, 0.0] {
            return;
        }
        for (k, dk) in moves(self, id, delta) {
            if let Some(view) = self.view_mut(k) {
                view.at = geom::add(view.at, dk);
            }
        }
    }
}

/// A dashed guide drawn while a view snaps, sheet millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guide {
    pub a: P2,
    pub b: P2,
}

/// Where a dragged view lands: `proposed` origin, locked if aligned, then
/// snapped (within `tol` mm) so its centre or a facing edge lines up with
/// another view on the sheet. Returns the origin and the guides to show.
pub fn snap_view(
    d: &Drawing,
    layout: &Layout,
    id: ViewId,
    proposed: P2,
    tol: f64,
) -> (P2, Vec<Guide>) {
    let rel = d.view(id).and_then(|v| extent(layout, id, v.at));
    snap_view_sized(d, layout, id, proposed, rel, tol)
}

/// A view's drawn box relative to its position `at`, from a layout made
/// with the view there.
pub fn extent(layout: &Layout, id: ViewId, at: P2) -> Option<Bounds> {
    let info = layout.views.get(&id)?;
    Some(Bounds {
        min: geom::sub(info.bounds.min, at),
        max: geom::sub(info.bounds.max, at),
    })
}

/// [`snap_view`] with the view's box relative to its position given: a
/// drag restores the drawing to where it began each step while the layout
/// is still the last step's, so the box comes from that step (the view
/// would snap to and from a line at every move otherwise).
pub fn snap_view_sized(
    d: &Drawing,
    layout: &Layout,
    id: ViewId,
    proposed: P2,
    rel: Option<Bounds>,
    tol: f64,
) -> (P2, Vec<Guide>) {
    let Some(v) = d.view(id) else {
        return (proposed, vec![]);
    };
    let mut at = proposed;
    let Some(rel) = rel else {
        return (at, vec![]);
    };
    let mut guides = Vec::new();
    for axis in 0..2 {
        // what moves along this axis with it is in line with it already
        let mut unit = [0.0, 0.0];
        unit[axis] = 1.0;
        let moving: Vec<ViewId> = moves(d, id, unit).into_iter().map(|(k, _)| k).collect();
        let others: Vec<Bounds> = d
            .views_on(v.sheet)
            .filter(|o| !moving.contains(&o.id))
            .filter_map(|o| layout.views.get(&o.id).map(|i| i.bounds))
            .collect();
        let mine = |at: P2| {
            let b = Bounds {
                min: geom::add(rel.min, at),
                max: geom::add(rel.max, at),
            };
            [b.min[axis], b.center()[axis], b.max[axis]]
        };
        let mut best: Option<(f64, f64, Bounds)> = None; // |delta|, delta, other
        for o in &others {
            let theirs = [o.min[axis], o.center()[axis], o.max[axis]];
            for (i, m) in mine(at).iter().enumerate() {
                for (j, t) in theirs.iter().enumerate() {
                    // centre to centre, or edge to the same edge
                    if (i == 1) != (j == 1) {
                        continue;
                    }
                    let delta = t - m;
                    if delta.abs() <= tol && best.is_none_or(|b| delta.abs() < b.0) {
                        best = Some((delta.abs(), delta, *o));
                    }
                }
            }
        }
        if let Some((_, delta, o)) = best {
            at[axis] += delta;
            let b = Bounds {
                min: geom::add(rel.min, at),
                max: geom::add(rel.max, at),
            };
            let line_at = mine(at)
                .into_iter()
                .find(|m| {
                    [o.min[axis], o.center()[axis], o.max[axis]]
                        .iter()
                        .any(|t| (t - m).abs() < 1e-6)
                })
                .unwrap_or(b.center()[axis]);
            let span = b.union(&o);
            let (a, c) = if axis == 0 {
                ([line_at, span.min[1]], [line_at, span.max[1]])
            } else {
                ([span.min[0], line_at], [span.max[0], line_at])
            };
            guides.push(Guide { a, b: c });
        }
    }
    (at, guides)
}

/// Where a dragged sheet lands on the canvas: `proposed`
/// top-left corner snapped (within `tol` mm), each way apart, so an edge
/// lines up with another sheet's same edge, or sits the sheets' gap from
/// its facing edge, as sheets laid side by side sit. Returns the corner and
/// the guides to show, canvas millimetres.
pub fn snap_sheet(d: &Drawing, id: SheetId, proposed: P2, tol: f64) -> (P2, Vec<Guide>) {
    let Some(size) = d.sheet(id).map(|s| s.size()) else {
        return (proposed, Vec::new());
    };
    let others: Vec<(P2, P2)> = d
        .sheets
        .iter()
        .filter(|s| s.id != id && !s.hidden)
        .map(|s| (d.sheet_origin(s.id), s.size()))
        .collect();
    let mut at = proposed;
    let mut guides = Vec::new();
    // k: 0 across (x), 1 down (y)
    for k in 0..2 {
        let mut best: Option<(f64, f64, (P2, P2))> = None; // |move|, move, other
        for &(o, z) in &others {
            let (lo, hi) = (o[k], o[k] + z[k]);
            // (this edge, where it would go)
            let pairs = [
                (proposed[k], lo),
                (proposed[k] + size[k], hi),
                (proposed[k], hi + SHEET_GAP),
                (proposed[k] + size[k], lo - SHEET_GAP),
            ];
            for (edge, to) in pairs {
                let m = to - edge;
                if m.abs() <= tol && best.is_none_or(|b| m.abs() < b.0) {
                    best = Some((m.abs(), m, (o, z)));
                }
            }
        }
        if let Some((_, m, (o, z))) = best {
            at[k] = proposed[k] + m;
            // a line along the lined-up edge, over both sheets
            let j = 1 - k;
            let from = at[j].min(o[j]);
            let to = (at[j] + size[j]).max(o[j] + z[j]);
            let line = |c: f64| {
                let (mut a, mut b) = ([0.0; 2], [0.0; 2]);
                a[k] = c;
                b[k] = c;
                a[j] = from;
                b[j] = to;
                Guide { a, b }
            };
            // which of its own edges met: the one that moved onto the target
            let near = if (at[k] - o[k]).abs() < 1e-6
                || (at[k] - (o[k] + z[k] + SHEET_GAP)).abs() < 1e-6
            {
                at[k]
            } else {
                at[k] + size[k]
            };
            guides.push(line(near));
        }
    }
    (at, guides)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Orient, ViewKind};
    use crate::standard::{Orientation, Paper, Standard};

    #[test]
    fn eight_sectors() {
        let c = [0.0, 0.0];
        assert_eq!(sector(c, [10.0, 0.5]), [1, 0]);
        assert_eq!(sector(c, [10.0, -10.0]), [1, 1]); // up-right (y down)
        assert_eq!(sector(c, [0.0, -10.0]), [0, 1]);
        assert_eq!(sector(c, [-10.0, 0.0]), [-1, 0]);
        assert_eq!(sector(c, [-7.0, 7.0]), [-1, -1]);
        assert_eq!(sector(c, [0.2, 10.0]), [0, -1]);
    }

    /// A view turned apart from its parent is no longer kept in line with
    /// it; turned alike a quarter turn, the one beside it is in line above
    /// or below.
    #[test]
    fn views_turned_apart_are_not_kept_in_line() {
        let mut d = Drawing::new("D", "D1", Standard::Iso);
        let m = d.add_model("P", "Body".into());
        let s = d.add_sheet(Paper::A3, Orientation::Landscape, None);
        let front = d.add_view(
            s,
            m,
            ViewKind::Model {
                orient: Orient::Front,
            },
            [100.0, 100.0],
        );
        let side = d.add_view(
            s,
            m,
            ViewKind::Projected {
                parent: front,
                dir: [1, 0],
            },
            [200.0, 100.0],
        );
        let lock_of = |d: &Drawing| lock(d, d.view(side).unwrap());
        assert_eq!(lock_of(&d), Lock::KeepY(100.0));
        d.view_mut(front).unwrap().turn = 90.0;
        assert_eq!(lock_of(&d), Lock::Free, "the front turned alone");
        assert!(moves(&d, front, [5.0, 5.0]).iter().all(|(v, _)| *v != side));
        d.view_mut(side).unwrap().turn = 90.0;
        assert_eq!(lock_of(&d), Lock::KeepX(100.0), "both turned");
        d.view_mut(front).unwrap().turn = 45.0;
        d.view_mut(side).unwrap().turn = 45.0;
        assert_eq!(lock_of(&d), Lock::Free, "turned alike, across the rows");
    }

    #[test]
    fn views_in_line_move_together_along_their_line_only() {
        let mut d = Drawing::new("D", "D1", Standard::Iso);
        let m = d.add_model("P", "Body".into());
        let s = d.add_sheet(Paper::A3, Orientation::Landscape, None);
        let front = d.add_view(
            s,
            m,
            ViewKind::Model {
                orient: Orient::Front,
            },
            [100.0, 100.0],
        );
        let side = d.add_view(
            s,
            m,
            ViewKind::Projected {
                parent: front,
                dir: [1, 0],
            },
            [200.0, 100.0],
        );
        let left = d.add_view(
            s,
            m,
            ViewKind::Projected {
                parent: front,
                dir: [-1, 0],
            },
            [0.0, 100.0],
        );
        let top = d.add_view(
            s,
            m,
            ViewKind::Projected {
                parent: front,
                dir: [0, 1],
            },
            [100.0, 40.0],
        );
        let iso = d.add_view(
            s,
            m,
            ViewKind::Projected {
                parent: front,
                dir: [1, 1],
            },
            [200.0, 40.0],
        );
        let at = |d: &Drawing, v| d.view(v).unwrap().at;
        // a side view dragged anywhere goes there; its row comes up with
        // it (its parent, and the view on the parent's other side), the
        // view above stays
        d.move_view(side, [230.0, 140.0]);
        assert_eq!(at(&d, side), [230.0, 140.0]);
        assert_eq!(at(&d, front), [100.0, 140.0], "the parent: up and down");
        assert_eq!(at(&d, left), [0.0, 140.0], "the rest of the row");
        assert_eq!(at(&d, top), [100.0, 40.0], "above: not up and down");
        // the parent dragged: each view in line takes only its line's
        // share; the isometric, not aligned, stays
        d.move_view(front, [110.0, 120.0]);
        assert_eq!(at(&d, side), [230.0, 120.0], "beside: up and down");
        assert_eq!(at(&d, left), [0.0, 120.0]);
        assert_eq!(at(&d, top), [110.0, 40.0], "above: sideways");
        assert_eq!(at(&d, iso), [200.0, 40.0]);
        // the view above dragged: its column goes sideways with it, the
        // row does not
        d.move_view(top, [130.0, 30.0]);
        assert_eq!(at(&d, top), [130.0, 30.0]);
        assert_eq!(at(&d, front), [130.0, 120.0]);
        assert_eq!(at(&d, side), [230.0, 120.0]);
        // a view of a view: through its parent, only what keeps both
        // lines
        let beyond = d.add_view(
            s,
            m,
            ViewKind::Projected {
                parent: side,
                dir: [0, 1],
            },
            [230.0, 40.0],
        );
        d.move_view(front, [130.0, 130.0]);
        assert_eq!(at(&d, side), [230.0, 130.0]);
        assert_eq!(
            at(&d, beyond),
            [230.0, 40.0],
            "its parent did not move sideways"
        );
        d.move_view(beyond, [250.0, 40.0]);
        assert_eq!(at(&d, side), [250.0, 130.0], "sideways, its column");
        assert_eq!(at(&d, front), [130.0, 130.0], "not the row");
        // not aligned: on its own
        d.view_mut(side).unwrap().aligned = false;
        d.move_view(side, [260.0, 150.0]);
        assert_eq!(at(&d, side), [260.0, 150.0]);
        assert_eq!(at(&d, front), [130.0, 130.0]);
        assert_eq!(
            at(&d, beyond),
            [260.0, 40.0],
            "the view above it is still in line with it"
        );
    }

    #[test]
    fn views_snap_centre_to_centre() {
        use crate::geom::ViewXform;
        use crate::layout::{Layout, ViewInfo};
        let mut d = Drawing::new("D", "D1", Standard::Iso);
        let m = d.add_model("P", "Body".into());
        let s = d.add_sheet(Paper::A3, Orientation::Landscape, None);
        let a = d.add_view(
            s,
            m,
            ViewKind::Model {
                orient: Orient::Front,
            },
            [100.0, 100.0],
        );
        let b = d.add_view(
            s,
            m,
            ViewKind::Model {
                orient: Orient::Top,
            },
            [250.0, 60.0],
        );
        let mut l = Layout::default();
        for (id, at) in [(a, [100.0, 100.0]), (b, [250.0, 60.0])] {
            l.views.insert(
                id,
                ViewInfo {
                    sheet: s,
                    xform: ViewXform {
                        origin: at,
                        scale: 1.0,
                        turn: 0.0,
                    },
                    frame: Orient::Front.frame(),
                    bounds: Bounds::new(geom::sub(at, [20.0, 10.0]), geom::add(at, [20.0, 10.0])),
                    ready: true,
                },
            );
        }
        let (at, guides) = snap_view(&d, &l, b, [250.0, 102.0], 3.0);
        assert_eq!(at, [250.0, 100.0]);
        assert_eq!(guides.len(), 1);
        let (at, guides) = snap_view(&d, &l, b, [250.0, 150.0], 3.0);
        assert_eq!(at, [250.0, 150.0]);
        assert!(guides.is_empty());
    }
}
