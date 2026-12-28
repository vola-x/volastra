//! Where a script's annotation goes when it says no place: clear of what is drawn on the sheet, near what it is
//! on, as a draughtsman would put it. Only a first place: `at` puts it
//! anywhere.

use crate::drawing_edit::DrawingEditor;
use cad_drawing::display::{Item, Owner};
use cad_drawing::geom::{self, Bounds, P2};
use cad_drawing::model::{AnnKind, Placement, SheetId, ViewId};

/// What is drawn on a sheet, for a new annotation to keep clear of.
pub(super) struct Space {
    room: Bounds,
    /// Text, arrowheads and pictures.
    boxes: Vec<Bounds>,
    /// Every straight piece of every line, and the view it is of.
    lines: Vec<(P2, P2)>,
    of_view: Vec<Option<ViewId>>,
    /// Dimension lines and leaders: what another dimension's line must
    /// not run along.
    dim_lines: Vec<(P2, P2)>,
    /// Hatched faces.
    faces: Vec<Vec<Vec<P2>>>,
    /// The model's own lines, and whose view.
    curves: Vec<(P2, P2, ViewId)>,
}

impl Space {
    pub(super) fn of(e: &DrawingEditor, sheet: SheetId) -> Space {
        let d = &e.drawing;
        let room = match d.sheet_format(sheet) {
            Some(f) => f.room(),
            None => d
                .sheet(sheet)
                .map(|s| Bounds::new([0.0, 0.0], s.size()))
                .unwrap_or(Bounds::EMPTY),
        };
        let mut s = Space {
            room,
            boxes: vec![],
            lines: vec![],
            of_view: vec![],
            dim_lines: vec![],
            faces: vec![],
            curves: vec![],
        };
        let Some(sd) = e.layout().sheet(sheet) else {
            return s;
        };
        for item in &sd.items {
            let owner = item.owner();
            // the border and the title block are the room's edge
            if matches!(owner, Owner::Format(_)) {
                continue;
            }
            match item {
                Item::Stroke(k) => {
                    let ann = matches!(owner, Owner::Annotation(_));
                    for w in k.points.windows(2) {
                        s.lines.push((w[0], w[1]));
                        s.of_view.push(owner.view());
                        if ann {
                            s.dim_lines.push((w[0], w[1]));
                        }
                        if let Owner::Curve { view, .. } = owner {
                            s.curves.push((w[0], w[1], view));
                        }
                    }
                }
                Item::Fill(f) if matches!(owner, Owner::View(_)) => s.faces.push(f.rings.clone()),
                Item::Fill(f) => s.boxes.push(Bounds::of(f.rings.iter().flatten().copied())),
                Item::Text(t) => s.boxes.push(t.bounds()),
                Item::Picture(p) => s.boxes.push(p.rect),
            }
        }
        s
    }

    /// Whether `b` is in the room and touches nothing drawn.
    pub(super) fn free(&self, b: &Bounds) -> bool {
        if b.is_empty()
            || b.min[0] < self.room.min[0]
            || b.min[1] < self.room.min[1]
            || b.max[0] > self.room.max[0]
            || b.max[1] > self.room.max[1]
        {
            return false;
        }
        let near = b.inflate(1.0);
        !self.boxes.iter().any(|x| x.intersects(&near))
            && !self.lines.iter().any(|(p, q)| crosses(&near, *p, *q))
            && !self
                .faces
                .iter()
                .any(|f| geom::inside_rings(near.center(), f))
    }

    /// Whether `a`-`b` crosses a line of a view other than `own` outside
    /// `inside` (own's frame): a section's cutting line and a detail's
    /// circle are drawn on the view they are of, and are not crossed there.
    fn crosses_other_view(
        &self,
        own: Option<ViewId>,
        inside: Option<Bounds>,
        a: P2,
        b: P2,
    ) -> bool {
        let span = Bounds::new(a, b);
        self.lines.iter().zip(&self.of_view).any(|((p, q), v)| {
            v.is_some()
                && *v != own
                && span.intersects(&Bounds::new(*p, *q))
                && geom::segment_intersection(a, b, *p, *q)
                    .is_some_and(|x| !inside.is_some_and(|i| i.contains(x)))
        })
    }

    /// Whether `a`-`b` crosses another annotation's line (a dimension's,
    /// a leader, a table's) other than where either ends.
    fn crosses_annotation(&self, a: P2, b: P2) -> bool {
        let span = Bounds::new(a, b);
        self.dim_lines.iter().any(|(p, q)| {
            span.intersects(&Bounds::new(*p, *q))
                && geom::segment_intersection(a, b, *p, *q)
                    .is_some_and(|x| [a, b, *p, *q].iter().all(|e| geom::dist(x, *e) > 1.0))
        })
    }

    /// Whether `a`-`b` crosses a line of `own`'s model other than where
    /// it ends: a leader through the part.
    fn crosses_model(&self, own: ViewId, a: P2, b: P2) -> bool {
        let span = Bounds::new(a, b);
        self.curves.iter().any(|(p, q, v)| {
            *v == own
                && span.intersects(&Bounds::new(*p, *q))
                && geom::segment_intersection(a, b, *p, *q)
                    .is_some_and(|x| geom::dist(x, a) > 1.0 && geom::dist(x, b) > 1.0)
        })
    }

    /// Whether a dimension's line along `a`-`b` runs on top of another's.
    fn along_another(&self, a: P2, b: P2) -> bool {
        let u = geom::norm(geom::sub(b, a));
        let strip = Bounds::new(a, b).inflate(3.0);
        self.dim_lines.iter().any(|(p, q)| {
            let v = geom::sub(*q, *p);
            geom::len(v) > 1.0
                && geom::cross(u, geom::norm(v)).abs() < 0.05
                && crosses(&strip, *p, *q)
                && geom::dist_to_polyline(geom::mid(*p, *q), &[a, b]) < 3.0
        })
    }
}

/// Whether the segment `p`-`q` touches the box.
fn crosses(b: &Bounds, p: P2, q: P2) -> bool {
    if !b.intersects(&Bounds::new(p, q)) {
        return false;
    }
    if b.contains(p) || b.contains(q) {
        return true;
    }
    let c = [b.min, [b.max[0], b.min[1]], b.max, [b.min[0], b.max[1]]];
    (0..4).any(|i| geom::segment_intersection(p, q, c[i], c[(i + 1) % 4]).is_some())
}

/// How badly the annotation `kind` lands at sheet point `p`, laid out as
/// it will be: 0 is clear. Its text touching anything drawn is worst; its
/// lines crossing text, another view or (with a leader's `tip`) anything
/// but where it ends, or running along another dimension's, next; then
/// its lines through its own view's model, then across another
/// annotation's line.
pub(super) fn fit(
    e: &DrawingEditor,
    space: &Space,
    placement: Placement,
    kind: AnnKind,
    tip: Option<P2>,
) -> u32 {
    let Some((_, items, info)) = e.trial_layout(placement, kind) else {
        return 100;
    };
    // its text as drawn: a tolerance and a turned text too
    let text = items
        .iter()
        .filter_map(|i| match i {
            Item::Text(t) => Some(t.bounds()),
            _ => None,
        })
        .fold(Bounds::EMPTY, |b, x| b.union(&x));
    let text = if text.is_empty() {
        info.text_box.unwrap_or(info.bounds)
    } else {
        text
    };
    if !space.free(&text) {
        return 20;
    }
    let lines: Vec<(P2, P2)> = items
        .iter()
        .filter_map(|i| match i {
            Item::Stroke(s) => Some(
                s.points
                    .windows(2)
                    .map(|w| (w[0], w[1]))
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .flatten()
        .collect();
    let long = || lines.iter().filter(|(a, b)| geom::dist(*a, *b) > 2.0);
    let hits_text = lines
        .iter()
        .any(|(a, b)| space.boxes.iter().any(|x| crosses(&x.inflate(0.5), *a, *b)));
    let along = long().any(|(a, b)| space.along_another(*a, *b));
    let own = match placement {
        Placement::View(v) => Some(v),
        Placement::Sheet(_) => None,
    };
    let inside = own
        .and_then(|v| e.layout().views.get(&v))
        .map(|i| i.bounds.inflate(1.0));
    let across = lines
        .iter()
        .any(|(a, b)| space.crosses_other_view(own, inside, *a, *b));
    let through = tip.is_some_and(|t| {
        lines.iter().any(|(a, b)| {
            space.lines.iter().any(|(p, q)| {
                geom::segment_intersection(*a, *b, *p, *q).is_some_and(|x| geom::dist(x, t) > 1.0)
            })
        })
    });
    if hits_text || along || across || through {
        return 10;
    }
    let model = own.is_some_and(|v| long().any(|(a, b)| space.crosses_model(v, *a, *b)));
    let other = long().any(|(a, b)| space.crosses_annotation(*a, *b));
    2 * u32::from(model) + u32::from(other)
}

/// Whether the annotation `kind` lands clear enough at sheet point `p`:
/// its text touches nothing, and its lines cross no text, no other view
/// and (with a leader's `tip`) nothing drawn.
pub(super) fn clear_at(
    e: &DrawingEditor,
    space: &Space,
    placement: Placement,
    kind: AnnKind,
    tip: Option<P2>,
) -> bool {
    fit(e, space, placement, kind, tip) < 10
}

/// The first of `places` (sheet mm, in order of liking) where the
/// annotation `make` makes there lands clear; else the first where it
/// lands least badly (its text clear before its lines).
pub(super) fn first_clear(
    e: &DrawingEditor,
    space: &Space,
    placement: Placement,
    places: &[P2],
    make: impl Fn(P2) -> AnnKind,
) -> Option<P2> {
    let d = &e.drawing;
    let mut best: Option<(u32, P2)> = None;
    for p in places {
        let at = cad_drawing::layout::from_sheet(d, placement, *p);
        let f = fit(e, space, placement, make(at), None);
        if f == 0 {
            return Some(*p);
        }
        if best.is_none_or(|(b, _)| f < b) {
            best = Some((f, *p));
        }
    }
    best.map(|(_, p)| p)
}

/// Places round a point in rings, going outward, those toward `out` first.
pub(super) fn round(c: P2, from: f64, step: f64, rings: usize, out: P2) -> Vec<P2> {
    let mut angles: Vec<f64> = (0..16)
        .map(|k| f64::from(k) * std::f64::consts::TAU / 16.0)
        .collect();
    let toward = if geom::len(out) > 1e-9 {
        out[1].atan2(out[0])
    } else {
        // up and right on the sheet (y down)
        -std::f64::consts::FRAC_PI_4
    };
    angles.sort_by(|a, b| {
        geom::wrap_pi(a - toward)
            .abs()
            .total_cmp(&geom::wrap_pi(b - toward).abs())
    });
    (0..rings)
        .flat_map(|r| {
            let dist = from + step * r as f64;
            angles
                .iter()
                .map(move |a| geom::add(c, [dist * a.cos(), dist * a.sin()]))
                .collect::<Vec<_>>()
        })
        .collect()
}
