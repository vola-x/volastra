//! The relations audit: what the
//! pairs of two curves in `relation_section` leave out, and the list of every
//! pick with every pick.
//!
//! The matrix pairs two different curves. Here, each through [`try_relation`] as
//! the pairs are (offered either way round and one pick at a time, applied,
//! solved, measured, dragged; refused, never lit in the dock):
//!
//! - two picks of one curve: its ends, an end and its centre, an end and its
//!   edge, a control point and its curve's end or leg ([`own_section`]);
//! - a pick and the origin, the horizontal axis or the vertical axis
//!   ([`fixed_section`]);
//! - three or more picked at once ([`many_section`]);
//! - Symmetric about the axes, and of one curve's two points ([`symmetric_more`]).
//!
//! [`write_list`] writes every relation's rows as tables of pick by pick,
//! `target/sketch-relations.md`: the list of what each relation takes.

use super::*;

/// The relations of two picks (Symmetric, of three, has its own sections).
const TWO: [Relation; 12] = [
    Relation::Coincident,
    Relation::Horizontal,
    Relation::Vertical,
    Relation::Parallel,
    Relation::Perpendicular,
    Relation::Tangent,
    Relation::Curvature,
    Relation::Equal,
    Relation::Collinear,
    Relation::Concentric,
    Relation::Midpoint,
    Relation::Fix,
];

/// Which table of the list a row goes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Table {
    /// Two picks of two curves, or a curve and the origin or an axis.
    Pairs(Relation),
    /// Two picks of one curve.
    Own,
    /// Two picks about a line ("a line", "the V axis", "the H axis").
    Symmetric(&'static str),
    /// Three or more picked at once.
    Many,
}

/// A pick of a curve of two (`relation_section`'s forms), as a person names
/// it: an end is an end, whichever.
pub(super) fn pick_name(k: K, f: Form) -> String {
    match f {
        Form::Itself => "point".into(),
        Form::Edge => format!("{} edge", k.name()),
        Form::Near | Form::Far => format!("{} end", k.name()),
        Form::Centre => format!("{} centre", k.name()),
    }
}

// ------------------------------------------------------ two picks of one curve

/// What of one curve a click selects (`items::pickable_points` and the hit
/// test): its edge, an end, its centre, a control point (by its centre), a
/// control polygon's leg (by its edge, never its ends).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Pick {
    Edge,
    Start,
    End,
    Centre,
    Pole(usize),
    Leg(usize),
}

impl Pick {
    fn name(self) -> String {
        match self {
            Pick::Edge => "edge".into(),
            Pick::Start => "start".into(),
            Pick::End => "end".into(),
            Pick::Centre => "centre".into(),
            Pick::Pole(i) => format!("control point {}", i + 1),
            Pick::Leg(i) => format!("leg {}", i + 1),
        }
    }

    fn point(self) -> bool {
        matches!(self, Pick::Start | Pick::End | Pick::Centre | Pick::Pole(_))
    }
}

/// What can be picked of a curve of kind `k`. A Control Point Curve's four
/// control points and its three legs: the first two, the last, and the legs
/// at its start.
fn picks_of(k: K) -> Vec<Pick> {
    use Pick::*;
    match k {
        K::Point => vec![],
        K::Line => vec![Edge, Start, End],
        K::Arc | K::EllArc => vec![Edge, Start, End, Centre],
        K::Circle | K::Ellipse => vec![Edge, Centre],
        K::Spline | K::Bezier | K::Closed => vec![Edge, Start, End],
        K::Cv => vec![Edge, Start, End, Pole(0), Pole(1), Pole(3), Leg(0), Leg(1)],
    }
}

/// The item a click on `p` of curve `geo` selects.
fn own_item(model: &SketchModel, geo: GeoId, p: Pick) -> SketchItem {
    let at = |pos| SketchItem::Point { geo, pos };
    match p {
        Pick::Edge => SketchItem::Edge { geo },
        Pick::Start => at(PointPos::Start),
        Pick::End => at(PointPos::End),
        Pick::Centre => at(PointPos::Mid),
        Pick::Pole(i) => {
            let poles = model
                .control_points()
                .into_iter()
                .find(|(c, _)| *c == geo)
                .expect("its control points shown")
                .1;
            SketchItem::Point {
                geo: poles[i],
                pos: PointPos::Mid,
            }
        }
        Pick::Leg(i) => {
            let leg = model
                .control_legs()
                .iter()
                .find(|(_, (c, k))| *c == geo && *k == i)
                .map(|(leg, _)| *leg)
                .expect("its control polygon shown");
            SketchItem::Edge { geo: leg }
        }
    }
}

/// What a relation should do with two picks `x`, `y` of one curve of kind `k`.
///
/// - Horizontal, Vertical: any two of its points, level or plumb: an arc's ends, an end and its centre, a spline's ends, two control points
///   (a tangent at the end made level). A line's two ends are the line made so.
/// - Fix: the curve, whatever of it is picked.
/// - Two lines' relations (Parallel, Perpendicular, Equal, Collinear) of two
///   legs of a control polygon, which are lines.
/// - Nothing else of one curve with itself: its end on its own edge is there
///   already, its centre on it or at its end would shrink it to nothing, and a
///   curve is not parallel, tangent or concentric to itself.
/// - Either way (not settled): a spline's two ends made one (closing it) or
///   smooth (closing it smoothly); a control point or a leg with its own curve's
///   points or edge; two picks that are one place (a closed curve's ends, an end
///   and the control point on it).
fn expect_own(rel: Relation, k: K, x: Pick, y: Pick) -> Expect {
    use Expect::*;
    use Pick::*;
    let pair = |a: Pick, b: Pick| (x == a && y == b) || (x == b && y == a);
    let legs = matches!((x, y), (Leg(_), Leg(_)));
    let leg = matches!(x, Leg(_)) || matches!(y, Leg(_));
    let pole = matches!(x, Pole(_)) || matches!(y, Pole(_));
    let one_place =
        (k == K::Closed && pair(Start, End)) || pair(Start, Pole(0)) || pair(End, Pole(3));
    let points = x.point() && y.point();
    let spline_ends = k.spline() && pair(Start, End);
    match rel {
        Relation::Fix => Yes,
        Relation::Horizontal | Relation::Vertical => {
            if one_place {
                Either
            } else if points || legs {
                Yes
            } else {
                No
            }
        }
        Relation::Parallel | Relation::Perpendicular | Relation::Equal | Relation::Collinear
            if legs =>
        {
            Yes
        }
        Relation::Coincident => {
            if one_place || spline_ends || pole || leg {
                Either
            } else {
                No
            }
        }
        Relation::Tangent | Relation::Curvature if spline_ends => Either,
        _ if leg || pole => Either,
        _ => No,
    }
}

/// Two picks of one curve, as `relation_section`'s two curves.
fn own_pair(rel: Relation, k: K, x: Pick, y: Pick) -> Option<Result<(), String>> {
    let mut scene = Scene::new();
    // turned, so no two of its points are level or plumb already
    let id = scene.add(k, placed(&shape(k), 0.3, AT));
    scene.settle();
    let model = SketchModel::new(scene.s.clone());
    let (ix, iy) = (own_item(&model, id, x), own_item(&model, id, y));
    let geo = |i: SketchItem| i.geo().expect("a pick of a curve");
    let drag = if k.ends() {
        PointPos::Start
    } else {
        PointPos::None
    };
    try_relation(
        &scene.s,
        rel,
        [ix, iy],
        (geo(ix), geo(iy)),
        Try {
            joined: false,
            sized: true,
            drag: Some((id, drag)),
        },
    )
}

pub(super) fn own_section(book: &Book) {
    std::thread::scope(|scope| {
        for rel in TWO {
            scope.spawn(move || {
                for k in KINDS {
                    let picks = picks_of(k);
                    for (i, &x) in picks.iter().enumerate() {
                        for &y in &picks[i + 1..] {
                            let pair = format!("{}+{}", x.name(), y.name());
                            book.run_picks(
                                &format!("Relation: {}, two of one curve", rel.title()),
                                k.name(),
                                pair.clone(),
                                "",
                                expect_own(rel, k, x, y),
                                move || own_pair(rel, k, x, y),
                                Some(Picked {
                                    table: Table::Own,
                                    a: format!("{}: {pair}", k.name()),
                                    b: rel.title().into(),
                                }),
                            );
                        }
                    }
                }
            });
        }
    });
}

/// Automode Dimension of two picks of one curve: two points of it in two places
/// are a distance (an arc's chord, its end from its centre), as two curves'
/// are; two in one place are refused. An edge with a point of its own, or a
/// leg, is whatever the dimension makes of it (a line's length, an arc's
/// radius), or refused.
fn expect_own_dimension(k: K, x: Pick, y: Pick) -> Expect {
    use Pick::*;
    let pair = |a: Pick, b: Pick| (x == a && y == b) || (x == b && y == a);
    let one_place =
        (k == K::Closed && pair(Start, End)) || pair(Start, Pole(0)) || pair(End, Pole(3));
    if one_place {
        Expect::No
    } else if x.point() && y.point() {
        Expect::Yes
    } else {
        Expect::Either
    }
}

fn own_dimension(k: K, x: Pick, y: Pick) -> Option<Result<(), String>> {
    let mut scene = Scene::new();
    let id = scene.add(k, placed(&shape(k), 0.3, AT));
    scene.settle();
    let model = SketchModel::new(scene.s.clone());
    let picks = [own_item(&model, id, x), own_item(&model, id, y)];
    let spec = dimension::plan(&model, &picks, [0.0, 0.0]).ok()?;
    Some(dimension_solved(scene.s, spec))
}

pub(super) fn own_dimension_section(book: &Book) {
    for k in KINDS {
        let picks = picks_of(k);
        for (i, &x) in picks.iter().enumerate() {
            for &y in &picks[i + 1..] {
                let pair = format!("{}+{}", x.name(), y.name());
                book.run_picks(
                    "Automode Dimension, two of one curve",
                    k.name(),
                    pair.clone(),
                    "",
                    expect_own_dimension(k, x, y),
                    move || own_dimension(k, x, y),
                    Some(Picked {
                        table: Table::Own,
                        a: format!("{}: {pair}", k.name()),
                        b: "Automode Dimension".into(),
                    }),
                );
            }
        }
    }
}

// -------------------------------------------------------- the origin, the axes

/// What the sketch has of its own that stays where it is: the origin, a point,
/// and the axes, lines through it without end.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Fixed {
    Origin,
    HAxis,
    VAxis,
}

const FIXED: [Fixed; 3] = [Fixed::Origin, Fixed::HAxis, Fixed::VAxis];

impl Fixed {
    fn name(self) -> &'static str {
        match self {
            Fixed::Origin => "origin",
            Fixed::HAxis => "H axis",
            Fixed::VAxis => "V axis",
        }
    }

    fn item(self) -> SketchItem {
        match self {
            Fixed::Origin => SketchItem::origin(),
            Fixed::HAxis => SketchItem::Edge { geo: GeoId::H_AXIS },
            Fixed::VAxis => SketchItem::Edge { geo: GeoId::V_AXIS },
        }
    }

    fn id(self) -> GeoId {
        match self {
            Fixed::VAxis => GeoId::V_AXIS,
            _ => GeoId::H_AXIS,
        }
    }

    /// A place on it, clear of the other axis.
    fn on(self) -> Point2 {
        match self {
            Fixed::Origin => [0.0, 0.0],
            Fixed::HAxis => [25.0, 0.0],
            Fixed::VAxis => [0.0, 25.0],
        }
    }
}

/// A curve of kind `a` clear of the origin and the axes, or with its end (a
/// point itself) on `f`, arriving there 40 degrees off the axis's way. None
/// where it has no end to put there.
/// Where a curve apart from the origin and the axes starts. Two curves laid
/// apart are 48 mm from each other and each goes half way; the origin and an
/// axis stay, so the curve goes the whole way, its end not picked staying where
/// it is, as the app solves. From 40 mm off an axis an arc's end made square
/// to it, its start staying, is at least 40 mm in radius, which the matrix
/// takes for a curve blown up: this is as far as half the way.
const OFF_AXES: Point2 = [30.0, 24.0];

fn arrange_fixed(a: K, f: Fixed, on: bool) -> Option<Geometry> {
    let sa = shape(a);
    if !on {
        return Some(placed(&sa, 0.3, OFF_AXES));
    }
    if a == K::Point {
        return Some(placed(&sa, 0.0, f.on()));
    }
    if !a.ends() {
        return None;
    }
    let ga = Along::of(&sa);
    let (e, _) = ga.eval(1.0);
    let run = g::scale(away(&ga, true), -1.0);
    let way = if f == Fixed::VAxis { FRAC_PI_2 } else { 0.0 };
    let t = way + 40f64.to_radians() - run[1].atan2(run[0]);
    let turned_a = placed(&sa, t, [0.0, 0.0]);
    Some(placed(&turned_a, 0.0, g::sub(f.on(), turned(e, t))))
}

/// What a relation should do with a pick `fa` of a curve `a` and the origin
/// or an axis. The origin is a point that stays: a point on it, level or plumb
/// with it, the middle of a line or the centre of a round curve at it, it on a
/// curve. An axis is a line that stays: a point on it, a line parallel,
/// collinear or square to it, a curve tangent or square to it. Neither is the
/// sketch's to fix, nor has a length to be equal to or a middle.
fn expect_fixed(rel: Relation, a: K, fa: Form, f: Fixed) -> Expect {
    use Expect::*;
    let yes_if = |x: bool| if x { Yes } else { No };
    let point_like = fa != Form::Edge;
    match f {
        Fixed::Origin => match rel {
            Relation::Coincident => Yes,
            Relation::Horizontal | Relation::Vertical => yes_if(point_like),
            Relation::Midpoint => yes_if(a == K::Line && fa == Form::Edge),
            Relation::Concentric => yes_if(a.centred() && matches!(fa, Form::Edge | Form::Centre)),
            _ => No,
        },
        Fixed::HAxis | Fixed::VAxis => match rel {
            Relation::Coincident => yes_if(point_like),
            Relation::Parallel | Relation::Collinear => yes_if(a == K::Line && fa == Form::Edge),
            Relation::Perpendicular => {
                if !a.curve() || fa == Form::Centre {
                    No
                } else if a == K::Line {
                    if fa == Form::Edge { Yes } else { Either }
                } else if fa == Form::Edge && !(a.round() || a.ends()) {
                    // a closed curve has no end to put on it square
                    Either
                } else {
                    Yes
                }
            }
            Relation::Tangent => yes_if(a.curve() && a != K::Line && fa != Form::Centre),
            Relation::Curvature => {
                if a.spline() && fa != Form::Centre {
                    Either
                } else {
                    No
                }
            }
            // a line made level by an axis is Parallel's; Horizontal takes the
            // line alone
            Relation::Horizontal | Relation::Vertical if a == K::Line && fa == Form::Edge => Either,
            _ => No,
        },
    }
}

fn fixed_one(
    rel: Relation,
    a: K,
    fa: Form,
    f: Fixed,
    on: bool,
) -> Option<Option<Result<(), String>>> {
    let ga = arrange_fixed(a, f, on)?;
    let mut scene = Scene::new();
    let ia = scene.add(a, ga);
    scene.settle();
    let ka = item(ia, fa, true);
    let drag = if a.ends() {
        (ia, PointPos::Start)
    } else {
        (ia, PointPos::None)
    };
    Some(try_relation(
        &scene.s,
        rel,
        [ka, f.item()],
        (ia, f.id()),
        Try {
            joined: false,
            sized: fa != Form::Far,
            drag: Some(drag),
        },
    ))
}

pub(super) fn fixed_section(book: &Book) {
    std::thread::scope(|scope| {
        for rel in TWO {
            scope.spawn(move || {
                for f in FIXED {
                    for a in KINDS {
                        for (lay, on) in [(Lay::Apart, false), (Lay::OnMiddle, true)] {
                            for fa in forms(a, lay, true) {
                                let e = expect_fixed(rel, a, fa, f);
                                let r = std::panic::catch_unwind(|| fixed_one(rel, a, fa, f, on))
                                    .unwrap_or_else(|p| {
                                        Some(Some(Err(format!("PANIC {}", said(p)))))
                                    });
                                let Some(got) = r else { continue };
                                let lay_name = if on { "on it" } else { "apart" };
                                book.put_picks(
                                    &format!("Relation: {}", rel.title()),
                                    a.name(),
                                    f.name(),
                                    format!("{lay_name} / {}", fa.name()),
                                    e,
                                    got,
                                    Some(Picked {
                                        table: Table::Pairs(rel),
                                        a: pick_name(a, fa),
                                        b: f.name().into(),
                                    }),
                                );
                            }
                        }
                    }
                }
            });
        }
    });
}

/// What a panic said.
fn said(p: Box<dyn std::any::Any + Send>) -> String {
    p.downcast_ref::<String>()
        .cloned()
        .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default()
}

// -------------------------------------------------------- three or more at once

/// Three or more of a kind picked at once: each related to the first, as relations
/// that pair them do (three lines selected and Equal did nothing); three points
/// level or plumb in one go.
pub(super) fn many_section(book: &Book) {
    use Expect::*;
    // what is picked: each a curve of a kind and a form, placed apart
    type Case = (Relation, &'static str, Vec<(K, Form)>, Expect);
    let cases: Vec<Case> = vec![
        (
            Relation::Horizontal,
            "a point, a line's end, an arc's centre",
            vec![
                (K::Point, Form::Itself),
                (K::Line, Form::Near),
                (K::Arc, Form::Centre),
            ],
            Yes,
        ),
        (
            Relation::Vertical,
            "a point, a line's end, an arc's centre",
            vec![
                (K::Point, Form::Itself),
                (K::Line, Form::Near),
                (K::Arc, Form::Centre),
            ],
            Yes,
        ),
        (
            Relation::Horizontal,
            "four points",
            vec![
                (K::Point, Form::Itself),
                (K::Spline, Form::Near),
                (K::Circle, Form::Centre),
                (K::EllArc, Form::Far),
            ],
            Yes,
        ),
        (
            Relation::Horizontal,
            "three lines",
            vec![
                (K::Line, Form::Edge),
                (K::Line, Form::Edge),
                (K::Line, Form::Edge),
            ],
            Yes,
        ),
        (
            Relation::Vertical,
            "three lines",
            vec![
                (K::Line, Form::Edge),
                (K::Line, Form::Edge),
                (K::Line, Form::Edge),
            ],
            Yes,
        ),
        (
            Relation::Horizontal,
            "two lines and a point",
            vec![
                (K::Line, Form::Edge),
                (K::Line, Form::Edge),
                (K::Point, Form::Itself),
            ],
            Either,
        ),
        (
            Relation::Coincident,
            "a point, a line's end, an arc's end",
            vec![
                (K::Point, Form::Itself),
                (K::Line, Form::Near),
                (K::Arc, Form::Far),
            ],
            Yes,
        ),
        (
            Relation::Equal,
            "three lines",
            vec![
                (K::Line, Form::Edge),
                (K::Line, Form::Edge),
                (K::Line, Form::Edge),
            ],
            Yes,
        ),
        (
            Relation::Equal,
            "a circle and two arcs",
            vec![
                (K::Circle, Form::Edge),
                (K::Arc, Form::Edge),
                (K::Arc, Form::Edge),
            ],
            Yes,
        ),
        (
            Relation::Equal,
            "an ellipse and two partial ellipses",
            vec![
                (K::Ellipse, Form::Edge),
                (K::EllArc, Form::Edge),
                (K::EllArc, Form::Edge),
            ],
            Yes,
        ),
        (
            Relation::Parallel,
            "three lines",
            vec![
                (K::Line, Form::Edge),
                (K::Line, Form::Edge),
                (K::Line, Form::Edge),
            ],
            Yes,
        ),
        (
            Relation::Collinear,
            "three lines",
            vec![
                (K::Line, Form::Edge),
                (K::Line, Form::Edge),
                (K::Line, Form::Edge),
            ],
            Yes,
        ),
        (
            Relation::Concentric,
            "a circle, an arc, an ellipse",
            vec![
                (K::Circle, Form::Edge),
                (K::Arc, Form::Edge),
                (K::Ellipse, Form::Edge),
            ],
            Yes,
        ),
        (
            Relation::Fix,
            "a line, an arc, a spline",
            vec![
                (K::Line, Form::Edge),
                (K::Arc, Form::Edge),
                (K::Spline, Form::Edge),
            ],
            Yes,
        ),
        (
            Relation::Perpendicular,
            "three lines",
            vec![
                (K::Line, Form::Edge),
                (K::Line, Form::Edge),
                (K::Line, Form::Edge),
            ],
            No,
        ),
        (
            Relation::Tangent,
            "a line and two arcs",
            vec![
                (K::Line, Form::Edge),
                (K::Arc, Form::Edge),
                (K::Arc, Form::Edge),
            ],
            No,
        ),
        (
            Relation::Midpoint,
            "a line and two points",
            vec![
                (K::Line, Form::Edge),
                (K::Point, Form::Itself),
                (K::Point, Form::Itself),
            ],
            No,
        ),
    ];
    for (rel, what, picks, e) in cases {
        book.run_picks(
            &format!("Relation: {}, three or more", rel.title()),
            what,
            "",
            "",
            e,
            move || many_one(rel, &picks),
            Some(Picked {
                table: Table::Many,
                a: format!("{}: {what}", rel.title()),
                b: String::new(),
            }),
        );
    }
    // two of them joined: one place
    for (joined_first, what) in [
        (false, "a point and two lines' ends joined"),
        (true, "two lines' ends joined and a point"),
    ] {
        book.run_picks(
            "Relation: Horizontal, three or more",
            what,
            "",
            "",
            Yes,
            move || many_joined(joined_first),
            Some(Picked {
                table: Table::Many,
                a: format!("Horizontal: {what}"),
                b: String::new(),
            }),
        );
    }
    // with the origin among them
    book.run_picks(
        "Relation: Horizontal, three or more",
        "a point, the origin, an arc's centre",
        "",
        "",
        Yes,
        || {
            let mut scene = Scene::new();
            let ia = scene.add(K::Point, placed(&shape(K::Point), 0.0, AT));
            let ib = scene.add(
                K::Arc,
                placed(&shape(K::Arc), -0.35, g::add(AT, [8.0, 48.0])),
            );
            scene.settle();
            let picks = vec![
                item(ia, Form::Itself, true),
                SketchItem::origin(),
                item(ib, Form::Centre, false),
            ];
            many_check(scene.s, Relation::Horizontal, &picks)
        },
        Some(Picked {
            table: Table::Many,
            a: "Horizontal: a point, the origin, an arc's centre".into(),
            b: String::new(),
        }),
    );
}

/// Horizontal of a point and two lines' ends joined: the two ends are one
/// place, so it makes the point level with them once, whichever is first.
fn many_joined(joined_first: bool) -> Option<Result<(), String>> {
    let mut scene = Scene::new();
    let (ga, gb) = arrange(K::Line, K::Line, Lay::Joined)?;
    let ia = scene.add(K::Line, ga);
    let ib = scene.add(K::Line, gb);
    scene.join(at_end(ia, PointPos::End), at_end(ib, PointPos::Start));
    let ip = scene.add(
        K::Point,
        placed(&shape(K::Point), 0.0, g::add(AT, [-30.0, 25.0])),
    );
    scene.settle();
    let end = |geo, pos| SketchItem::Point { geo, pos };
    let (ja, jb) = (end(ia, PointPos::End), end(ib, PointPos::Start));
    let point = end(ip, PointPos::Start);
    let picks = if joined_first {
        vec![ja, jb, point]
    } else {
        vec![point, ja, jb]
    };
    many_check(scene.s, Relation::Horizontal, &picks)
}

fn many_one(rel: Relation, picks: &[(K, Form)]) -> Option<Result<(), String>> {
    let mut scene = Scene::new();
    let items: Vec<SketchItem> = picks
        .iter()
        .enumerate()
        .map(|(i, &(k, f))| {
            // apart, each turned its own way
            let at = g::add(AT, [40.0 * i as f64, 37.0 * (i % 2) as f64]);
            let id = scene.add(k, placed(&shape(k), 0.25 * i as f64 - 0.2, at));
            item(id, f, i % 2 == 0)
        })
        .collect();
    scene.settle();
    many_check(scene.s, rel, &items)
}

/// The relation on all of `picks` at once, as the app offers it; then each
/// related to the first holding.
fn many_check(
    state: SketchState,
    rel: Relation,
    picks: &[SketchItem],
) -> Option<Result<(), String>> {
    let model = SketchModel::new(state.clone());
    let made = match relations::fresh_ops(&model, rel, picks) {
        Ok(made) => made,
        Err(why) => {
            if why == WhyNot::Needs && relations::why_not(&model, rel, picks).is_none() {
                return Some(Err(
                    "lit in the dock, yet it adds nothing: no further pick can finish it".into(),
                ));
            }
            return None;
        }
    };
    let geo = |i: SketchItem| i.geo().expect("a pick of a curve");
    let mut s = state;
    Some((|| {
        commit(&mut s, made)?;
        sound(&s)?;
        for other in &picks[1..] {
            holds(&s, rel, picks[0], *other, (geo(picks[0]), geo(*other)))?;
        }
        Ok(())
    })())
}

// ------------------------------------------------------------------- Symmetric

/// Symmetric beyond `symmetric_section`'s two curves about a line: two picks of
/// two curves about the vertical or the horizontal axis, and two points of one
/// curve about a line or an axis.
pub(super) fn symmetric_more(book: &Book) {
    let point_like = |f: Form| !matches!(f, Form::Edge);
    // two curves about an axis
    for f in [Fixed::VAxis, Fixed::HAxis] {
        let about = if f == Fixed::VAxis {
            "the V axis"
        } else {
            "the H axis"
        };
        for a in KINDS {
            for fa in forms(a, Lay::Apart, false) {
                for b in KINDS {
                    for fb in forms(b, Lay::Apart, false) {
                        let edges = fa == Form::Edge && fb == Form::Edge;
                        let e = if (point_like(fa) && point_like(fb))
                            || (edges
                                && a == b
                                && matches!(
                                    a,
                                    K::Line | K::Arc | K::Circle | K::Ellipse | K::EllArc
                                )) {
                            Expect::Yes
                        } else {
                            Expect::Either
                        };
                        book.run_picks(
                            "Relation: Symmetric",
                            a.name(),
                            b.name(),
                            format!("{}+{} about {about}", fa.name(), fb.name()),
                            e,
                            move || {
                                // either side of the axis, as the line's are
                                let side = |p: Point2| {
                                    if f == Fixed::VAxis { p } else { [p[1], p[0]] }
                                };
                                let mut scene = Scene::new();
                                let ia = scene.add(a, placed(&shape(a), 0.0, side([20.0, 40.0])));
                                let ib = scene.add(b, placed(&shape(b), 0.2, side([-45.0, 38.0])));
                                scene.settle();
                                let picks = [item(ia, fa, true), item(ib, fb, false), f.item()];
                                symmetric_check(scene.s, &picks, (ia, ib), f.id())
                            },
                            Some(Picked {
                                table: Table::Symmetric(about),
                                a: pick_name(a, fa),
                                b: pick_name(b, fb),
                            }),
                        );
                    }
                }
            }
        }
    }
    // two points of one curve about a line apart, or about the V axis
    for about in ["a line", "the V axis"] {
        for k in KINDS {
            let picks: Vec<Pick> = picks_of(k).into_iter().filter(|p| p.point()).collect();
            for (i, &x) in picks.iter().enumerate() {
                for &y in &picks[i + 1..] {
                    let one_place = (k == K::Closed && matches!((x, y), (Pick::Start, Pick::End)))
                        || matches!(
                            (x, y),
                            (Pick::Start, Pick::Pole(0)) | (Pick::End, Pick::Pole(3))
                        );
                    let pole = matches!(x, Pick::Pole(_)) || matches!(y, Pick::Pole(_));
                    let e = if one_place || pole {
                        Expect::Either
                    } else {
                        Expect::Yes
                    };
                    let pair = format!("{}+{}", x.name(), y.name());
                    book.run_picks(
                        "Relation: Symmetric, two of one curve",
                        k.name(),
                        pair.clone(),
                        format!("about {about}"),
                        e,
                        move || {
                            let mut scene = Scene::new();
                            let id = scene.add(k, placed(&shape(k), 0.3, AT));
                            let axis = if about == "a line" {
                                // upright, through the curve's middle
                                let x0 = AT[0] + 8.0;
                                let l = scene.add(
                                    K::Line,
                                    Geometry::Line {
                                        start: [x0, -200.0],
                                        end: [x0, 200.0],
                                    },
                                );
                                apply(
                                    &mut scene.s,
                                    vec![SketchOp::SetConstruction {
                                        geo: l,
                                        construction: true,
                                    }],
                                )
                                .ok();
                                l
                            } else {
                                GeoId::V_AXIS
                            };
                            scene.settle();
                            let model = SketchModel::new(scene.s.clone());
                            let picks = [
                                own_item(&model, id, x),
                                own_item(&model, id, y),
                                SketchItem::Edge { geo: axis },
                            ];
                            symmetric_check(scene.s, &picks, (id, id), axis)
                        },
                        Some(Picked {
                            table: Table::Own,
                            a: format!("{}: {pair}", k.name()),
                            b: format!("Symmetric about {about}"),
                        }),
                    );
                }
            }
        }
    }
    // a line's two ends about the line itself: no such mirror
    book.run_picks(
        "Relation: Symmetric, two of one curve",
        "line",
        "start+end",
        "about itself",
        Expect::No,
        || {
            let mut scene = Scene::new();
            let id = scene.add(K::Line, placed(&shape(K::Line), 0.3, AT));
            scene.settle();
            let picks = [
                SketchItem::Point {
                    geo: id,
                    pos: PointPos::Start,
                },
                SketchItem::Point {
                    geo: id,
                    pos: PointPos::End,
                },
                SketchItem::Edge { geo: id },
            ];
            symmetric_check(scene.s, &picks, (id, id), id)
        },
        Some(Picked {
            table: Table::Own,
            a: "line: start+end".into(),
            b: "Symmetric about itself".into(),
        }),
    );
}

/// Symmetric on three picks as the app offers it (each prefix taken while
/// picking), applied and solved; then the two mirror each other about `axis`:
/// points, or the curves' own points.
fn symmetric_check(
    state: SketchState,
    picks: &[SketchItem; 3],
    ids: (GeoId, GeoId),
    axis: GeoId,
) -> Option<Result<(), String>> {
    let model = SketchModel::new(state.clone());
    let made = match relations::fresh_ops(&model, Relation::Symmetric, picks) {
        Ok(made) => made,
        Err(why) => {
            if why == WhyNot::Needs
                && relations::why_not(&model, Relation::Symmetric, picks).is_none()
            {
                return Some(Err(
                    "lit in the dock, yet it adds nothing: no further pick can finish it".into(),
                ));
            }
            return None;
        }
    };
    let mut s = state;
    Some((|| {
        for n in 1..3 {
            if !relations::accepts(&model, Relation::Symmetric, &picks[..n]) {
                return Err(format!(
                    "offered, but the first {n} picked alone are refused"
                ));
            }
        }
        commit(&mut s, made)?;
        sound(&s)?;
        let m = SketchModel::new(s.clone());
        let Geometry::Line { start, end } = geometry_of(&s, axis) else {
            return Err("no line".into());
        };
        let image = |p: Point2| cad_sketch::edit::mirror_point(p, start, end);
        let check = |p: Point2, q: Point2| {
            let d = g::distance(image(p), q);
            (d < 2e-3)
                .then_some(())
                .ok_or(format!("{d:.3} off its image"))
        };
        let at = |i: SketchItem| match i {
            SketchItem::Point { geo, pos } => m.point(geo, pos),
            _ => None,
        };
        match (at(picks[0]), at(picks[1])) {
            (Some(p), Some(q)) => check(p, q),
            _ => {
                let (x, y) = (geometry_of(&s, ids.0), geometry_of(&s, ids.1));
                let (cx, cy) = (Along::of(&x), Along::of(&y));
                for t in [0.0, 0.3, 0.7, 1.0] {
                    let d = cy.foot(image(cx.point(t))).1;
                    if d > 2e-3 {
                        return Err(format!("{d:.3} off its image"));
                    }
                }
                Ok(())
            }
        }
    })())
}

// --------------------------------------------------------------------- the list

/// The rules in words, as [`expect`], [`expect_own`], [`expect_fixed`] and the
/// Symmetric and many sections say them: the list's head.
const RULES: &str = r#"## What each relation takes

What can be picked: a sketch point; a line's edge and either end; an arc's
edge, either end and its centre; a circle's or an ellipse's edge and its
centre; a partial ellipse's edge, ends and centre; a spline's (through points,
by control points, a Control Point Curve, closed) edge and ends; a Control
Point Curve's control points and the legs of its control polygon; the origin;
and the model's curves and other sketches', projected (their ends where the
engine numbers them as drawn: a line's). The horizontal and vertical axes are
here as the relations and the solver take them, but no click in a sketch picks
the sketch's own axis (`Picks::IN_SKETCH`): a click on the part's X, Y or Z
Axis drawn short at the origin, or on its row, takes the part's axis as the
sketch sees it, a line of the model (its column, "model line"), so the
axes' own columns are not offered in the app. A
control point is a construction circle and a leg a construction line: with
another curve's picks each is related as a circle or a line is, in the tables
below; with its own curve, in Two picks of one curve.

- **Coincident**: two points made one; a point on a curve (an end, a centre,
  the origin on any curve, a curve's end on an axis). Not a curve's own end on
  itself, nor its centre on itself or at its end, nor two control points next
  to each other or a curve's end and the control point on it (a leg of the
  control polygon shrunk to nothing).
- **Horizontal, Vertical**: a line or lines, each made so; two or more points,
  level or plumb, of any curves, the origin among them, two of one curve too
  (an arc's ends, an arc's end and its centre, a spline's ends, two control
  points; a line's two ends are the line made so). Not a curve, an axis or the
  model's line (Parallel makes a line level with those), nor two points held
  in one place (two ends joined, a closed spline's ends), which are level and
  plumb already; among more points, those count once.
- **Parallel, Collinear**: two or more lines, a line with the model's line or
  an axis; two legs of a control polygon (Collinear of two that meet at a
  control point is Parallel).
- **Perpendicular**: two lines; a line with an axis; any two curves, at an end
  picked or lying on the other, square there (a line and a circle or an arc:
  the line through its centre). Not a curve with a leg of its own control
  polygon.
- **Tangent**: any two curves but two lines, wherever they touch, end to end
  where they meet; a curve and an axis (a circle or a spline on the H axis).
  Not a curve with its own control polygon.
- **Equal Curvature**: two curves meeting smoothly and as curved; a line only
  with a spline, which can come to none there. Not an axis.
- **Equal**: two or more lines, two or more round curves (arcs, circles), two
  or more ellipses or partial ellipses. Not an axis, which has no length.
- **Concentric**: two or more round or elliptic curves by their edges or
  centres; a point at one's centre, the origin too.
- **Midpoint**: a point at the middle of a line, the origin too. Not the
  line's own end, nor the middle of an axis, which has none.
- **Symmetric**: two points (of two curves or of one: an arc's ends) or two
  curves of a kind (lines, arcs, circles, ellipses, partial ellipses) about a
  line or an axis. Not a point on that line already (its own end, the origin
  about an axis), nor two points held in one place.
- **Fix**: the sketch's own curves and points, whatever of them is picked.
  Never the model's, another sketch's, the origin or an axis.
"#;

/// A cell of the list: what its rows came to, the worst first.
fn cell(these: &[&Row]) -> &'static str {
    if these.is_empty() {
        return " ";
    }
    let ok = |r: &&Row| r.mark() == "ok";
    if these.iter().any(|r| r.failed().is_some()) {
        "✗"
    } else if these.iter().any(|r| r.expect == Expect::Yes && ok(r)) {
        "✓"
    } else if these.iter().any(ok) {
        "◐"
    } else if these.iter().any(|r| r.expect == Expect::Either) {
        "○"
    } else {
        "·"
    }
}

/// A table of the list: `lines` by `cols`, each cell `rows_of` them.
fn table<'r>(
    out: &mut String,
    title: &str,
    rows_of: &dyn Fn(&str, &str) -> Vec<&'r Row>,
    lines: &[String],
    cols: &[String],
) {
    use std::fmt::Write;
    let _ = write!(out, "\n### {title}{}\n\n| |", axis_mark(title));
    for c in cols {
        let _ = write!(out, " {c}{} |", axis_mark(c));
    }
    out.push_str("\n|---|");
    out.push_str(&"---|".repeat(cols.len()));
    out.push('\n');
    for l in lines {
        let _ = write!(out, "| **{l}** |");
        for c in cols {
            let _ = write!(out, " {} |", cell(&rows_of(l, c)));
        }
        out.push('\n');
    }
    if !axis_mark(title).is_empty() || cols.iter().any(|c| !axis_mark(c).is_empty()) {
        out.push_str(AXIS_NOTE);
    }
}

/// The sketch's own axes, which no click in the app picks (`Picks::IN_SKETCH`):
/// what the relations and the solver do with them, never offered by a click.
const AXIS_NOTE: &str = "\n† The sketch's own axis: the relation takes it and the solver holds it, \
                         but no click in a sketch picks it (`Picks::IN_SKETCH`). A click on the \
                         part's axis drawn at the origin takes that axis as a line of the model \
                         (\"model line\").\n";

/// A dagger after a column or a table of an axis.
fn axis_mark(name: &str) -> &'static str {
    if name.contains("axis") { "†" } else { "" }
}

/// A row with an axis among its picks.
fn with_an_axis(r: &Row) -> bool {
    r.picks.as_ref().is_some_and(|p| {
        p.b.contains("axis") || matches!(p.table, Table::Symmetric(about) if about.contains("axis"))
    })
}

/// The list: every relation's rows as tables of pick by pick.
pub(super) fn write_list(rows: &[Row]) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let listed: Vec<&Row> = rows.iter().filter(|r| r.picks.is_some()).collect();
    let fails = listed.iter().filter(|r| r.failed().is_some()).count();
    out.push_str("# Sketch relations: every pick with every pick\n\n");
    out.push_str(
        "Written by `make sketch-matrix` (`crates/cad-kernel/tests/sketch_matrix.rs` and \
         `sketch_matrix/audit.rs`): what each relation should do with what is picked, and what \
         it did. Each pairing offered is offered either way round and one pick at a time, \
         applied, solved as the engine solves it, measured and dragged; each refused is never \
         lit in the dock. The full matrix, with the tools, is `sketch-matrix.md`. One \
         case of each kind the app took wrongly before (an arc's two ends made level, three \
         circles made equal, two control points made level and the rest) is drawn and related \
         in the app by `make app-script SCRIPT=tests/app/sketch-relations.json` (`ENGINE=1` \
         for the app's engine), its pictures and the part it saves (`Relations.volapart`, to \
         open in the app) in `target/sketch-relations`. The tables are of sketches on a plane; \
         a 3D sketch's relations are read on the plane the view is normal to and solved in \
         space, which the matrix does not cover.\n\n",
    );
    let working = |axes: bool| {
        listed
            .iter()
            .filter(|r| r.mark() == "ok" && with_an_axis(r) == axes)
            .count()
    };
    let _ = writeln!(
        out,
        "{} pairings, {} offered in the app and working, {} more with an axis that work but a \
         click does not pick (†), {} refused as they should or may be, {} failed.\n",
        listed.len(),
        working(false),
        working(true),
        listed.iter().filter(|r| r.mark() == "-").count(),
        fails
    );
    out.push_str(
        "In each cell: **✓** should be offered, is, and works (or holds already, and the \
         dock says so); **·** should be refused, and is; \
         **◐** may be offered, is, and works; **○** may be offered, and is refused; **✗** fails \
         (under Failures). A cell stands for every way the two can lie (apart, end to end, one's \
         end on the other) and either end picked.\n\n",
    );
    out.push_str(RULES);

    let own_picks: Vec<String> = KINDS
        .iter()
        .flat_map(|&k| {
            forms(k, Lay::Apart, false)
                .into_iter()
                .map(move |f| pick_name(k, f))
        })
        .fold(vec![], |mut v, n| {
            if !v.contains(&n) {
                v.push(n);
            }
            v
        });
    let theirs_picks: Vec<String> = THEIRS
        .iter()
        .flat_map(|&k| {
            forms(k, Lay::Apart, false)
                .into_iter()
                .map(move |f| format!("model {}", pick_name(k, f)))
        })
        .chain(FIXED.iter().map(|f| f.name().to_string()))
        .collect();

    let of_table = |t: Table| -> Vec<&Row> {
        listed
            .iter()
            .copied()
            .filter(|r| r.picks.as_ref().is_some_and(|p| p.table == t))
            .collect()
    };

    for rel in TWO {
        let _ = write!(out, "\n## {}\n", rel.title());
        let these = of_table(Table::Pairs(rel));
        let rows_of = |a: &str, b: &str| -> Vec<&Row> {
            these
                .iter()
                .copied()
                .filter(|r| r.picks.as_ref().is_some_and(|p| p.a == a && p.b == b))
                .collect()
        };
        table(
            &mut out,
            "With the sketch's own",
            &rows_of,
            &own_picks,
            &own_picks,
        );
        table(
            &mut out,
            "With the model's, the origin and the axes",
            &rows_of,
            &own_picks,
            &theirs_picks,
        );
    }

    out.push_str("\n## Symmetric\n");
    for about in ["a line", "the V axis", "the H axis"] {
        let these = of_table(Table::Symmetric(about));
        let rows_of = |a: &str, b: &str| -> Vec<&Row> {
            these
                .iter()
                .copied()
                .filter(|r| r.picks.as_ref().is_some_and(|p| p.a == a && p.b == b))
                .collect()
        };
        table(
            &mut out,
            &format!("Two picks about {about}"),
            &rows_of,
            &own_picks,
            &own_picks,
        );
    }

    // two picks of one curve: a row a pair, a column a relation
    let own = of_table(Table::Own);
    let mut pairs: Vec<String> = vec![];
    let mut columns: Vec<String> = TWO.iter().map(|r| r.title().to_string()).collect();
    for r in &own {
        let p = r.picks.as_ref().expect("listed");
        if !pairs.contains(&p.a) {
            pairs.push(p.a.clone());
        }
        if !columns.contains(&p.b) {
            columns.push(p.b.clone());
        }
    }
    let rows_of = |a: &str, b: &str| -> Vec<&Row> {
        own.iter()
            .copied()
            .filter(|r| r.picks.as_ref().is_some_and(|p| p.a == a && p.b == b))
            .collect()
    };
    out.push_str("\n## Two picks of one curve\n");
    table(
        &mut out,
        "Each pair, each relation",
        &rows_of,
        &pairs,
        &columns,
    );

    out.push_str("\n## Three or more at once\n\n");
    out.push_str("| picked | should be | got |\n|---|---|---|\n");
    for r in of_table(Table::Many) {
        let p = r.picks.as_ref().expect("listed");
        let should = match r.expect {
            Expect::Yes => "offered",
            Expect::No => "refused",
            Expect::Either => "either",
        };
        let got = match (&r.got, r.failed()) {
            (_, Some(why)) => format!("✗ {why}"),
            (Some(Ok(())), None) => "✓ offered, works".into(),
            (None, None) => "· refused".into(),
            (Some(Err(e)), None) => e.clone(),
        };
        let _ = writeln!(out, "| {} | {should} | {got} |", p.a);
    }

    let bad: Vec<&&Row> = listed.iter().filter(|r| r.failed().is_some()).collect();
    if !bad.is_empty() {
        out.push_str("\n## Failures\n\n");
        for r in bad {
            let _ = writeln!(
                out,
                "- {}: {} × {} ({}): {}",
                r.section,
                r.a,
                r.b,
                r.case,
                r.failed().unwrap_or_default()
            );
        }
    }
    out
}
