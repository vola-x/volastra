//! The same surface however it is asked: moved and turned, its curves the
//! other way round or in the other order, a loop started elsewhere or run
//! backwards, its edges sampled more finely, a side cut in two. Code that reads the model's axes, or the
//! order it is handed things in, fails here whatever the shape.

use crate::measure::{apart, apart_moved};
use crate::route::{self, Filling, Motion, Skinning};
use crate::shape::{self, How, Meet, Shape};
use crate::{Cases, EXACT};
use std::f64::consts::PI;

/// Skins of every kind: a half cone in contact and tangent, flared ends, a
/// tied fillet, a fairing's nose in curvature.
fn skins() -> Vec<(Shape, Skinning)> {
    let cone = shape::cone(10.0, 24.0, 180.0, PI);
    let strip = shape::strip(0.0, 10.0, 24.0, 180.0);
    let flared = Skinning::new(
        Meet::by(How::Tangent, shape::flared(&strip, 0.0, 20.0)),
        Meet::by(How::Tangent, shape::flared(&strip, 1.0, 20.0)),
    );
    let (fillet, wall, wing) = shape::fillet(2.0, 15.0, 150.0);
    let mut tied = Skinning::new(
        Meet::by(How::Tangent, wall.clone()),
        Meet::by(How::Tangent, wing.clone()),
    );
    tied.tie = true;
    let nose = Skinning::new(
        Meet::by(How::Curvature, wall),
        Meet::by(How::Curvature, wing),
    );
    vec![
        (cone.clone(), Skinning::both(How::Contact)),
        (cone, Skinning::both(How::Tangent)),
        (strip, flared),
        (fillet.clone(), tied),
        (fillet, nose),
    ]
}

/// How far apart two halves of a skin turn across where they meet: Velarium's
/// own angle tolerance for meeting a face.
const ACROSS_A_CUT: f64 = 0.05;

/// Each skin cut in two at a quarter and at its middle, each half asked as
/// the whole was: the halves' ends one curve, turning no more apart across
/// it than [`ACROSS_A_CUT`].
fn cut_in_two(family: &'static str, skins: Vec<(Shape, Skinning)>) {
    let mut cases = Cases::new(family);
    for (c, ask) in skins {
        for cut in [0.25, 0.5] {
            let half = |a: f64, b: f64| {
                let part = |m: &Meet| Meet {
                    how: m.how,
                    face: m.face.as_ref().map(|f| shape::part_of_face(f, a, b)),
                };
                let asked = Skinning {
                    first: part(&ask.first),
                    last: part(&ask.last),
                    ..ask.clone()
                };
                route::skin(&shape::part_of(&c, a, b), &asked)
            };
            let case = format!("{} cut at {cut}", skin_case(&c, &ask, ""));
            let (Some(one), Some(two)) = (
                cases.built(&case, half(0.0, cut)),
                cases.built(&case, half(cut, 1.0)),
            ) else {
                continue;
            };
            let (end, start) = (&one[one.len() - 1], &two[0]);
            let (mut apart, mut turned) = (0.0f64, 0.0f64);
            for k in 0..=32 {
                let v = k as f64 / 32.0;
                let ([p, pu, pv], [q, qu, qv]) = (end.derivs(1.0, v), start.derivs(0.0, v));
                apart = apart.max(p.distance(q));
                let (n, m) = (pu.cross(pv).normalize(), qu.cross(qv).normalize());
                turned = turned.max(n.angle_between(m).to_degrees());
            }
            cases.at_most(&case, "ends apart", apart, EXACT);
            cases.at_most(
                &case,
                "turned across the cut, degrees",
                turned,
                ACROSS_A_CUT,
            );
        }
    }
    cases.done();
}

/// Whether a skin's rows pair up the same way whatever stretch of them is
/// skinned: none has joints but where they are tied.
fn paired_alike(c: &Shape, ask: &Skinning) -> bool {
    c.joints.is_empty() || ask.tie
}

#[test]
fn a_skin_cut_in_two_meets_itself_across_the_cut() {
    // two strips ending where they meet, each faired by the plate: it moved
    // the columns beside their free ends, and the strips turned up to 14
    // degrees apart across the cut, a crease
    let alike = skins()
        .into_iter()
        .filter(|(c, a)| paired_alike(c, a))
        .collect();
    cut_in_two("skin/cut in two", alike);
}

#[test]
fn an_untied_skin_cut_in_two_meets_itself_across_the_cut() {
    // untied, each half pairs its rows by its own share of length: they stood 0.34 to 0.48 degrees apart, the plate on or
    // off, until each row between two stations left them as its own points
    // do (`leaving`)
    let untied = skins()
        .into_iter()
        .filter(|(c, a)| !paired_alike(c, a))
        .collect();
    cut_in_two("skin/untied cut in two", untied);
}

#[test]
fn two_skins_through_the_halves_of_the_same_sections_meet_along_their_ends() {
    // Each spaced its sections across by the mean distance
    // over its half, and the two lofts through an outline's halves stood
    // 0.025 mm apart between the sections, too far to knit
    let mut cases = Cases::new("skin/halves");
    for lean in [0.0, 20.0] {
        let c = shape::leaning_ring(lean);
        for middle in [vec![0.35], vec![0.3, 0.65]] {
            for cut in [0.1, 0.25] {
                let ask = Skinning {
                    middle: middle.clone(),
                    ..Skinning::both(How::Contact)
                };
                let case = format!("{} middle {middle:?} cut at {cut}", c.name);
                let (Some(one), Some(two)) = (
                    cases.built(
                        &case,
                        route::skin(&shape::part_of(&c, cut, cut + 0.5), &ask),
                    ),
                    cases.built(
                        &case,
                        route::skin(&shape::part_of(&c, cut + 0.5, cut + 1.0), &ask),
                    ),
                ) else {
                    continue;
                };
                // where one half ends the other starts, round both ways
                let seams = [
                    (&one[one.len() - 1], 1.0, &two[0], 0.0),
                    (&two[two.len() - 1], 1.0, &one[0], 0.0),
                ];
                let mut apart = 0.0f64;
                for (a, ua, b, ub) in seams {
                    for k in 0..=64 {
                        let p = a.point(ua, k as f64 / 64.0);
                        let near = (0..=2048)
                            .map(|m| b.point(ub, m as f64 / 2048.0).distance(p))
                            .fold(f64::MAX, f64::min);
                        apart = apart.max(near);
                    }
                }
                cases.at_most(&case, "seams apart", apart, EXACT);
            }
        }
    }
    cases.done();
}

#[test]
fn a_skin_whose_rows_meet_at_an_end_moved_is_the_skin_moved() {
    // Where the rows meet, the plate's frame read the way
    // across from the rounding between two equal points
    let mut cases = Cases::new("wedge/moved");
    let c = shape::wedge(180.0);
    for flare in [0.0, 20.0] {
        let ask = Skinning::new(
            Meet::by(How::Tangent, shape::flared(&c, 0.0, flare)),
            Meet::by(How::Tangent, shape::flared(&c, 1.0, flare)),
        );
        let case = format!("{} flared {flare}°", c.name);
        let moved = Skinning {
            motion: Motion::askew(),
            ..ask.clone()
        };
        if let (Some(a), Some(b)) = (
            cases.built(&case, route::skin(&c, &ask)),
            cases.built(&case, route::skin(&c, &moved)),
        ) {
            cases.at_most(
                &case,
                "apart from the first moved",
                apart_moved(&a, Motion::askew(), &b),
                SAME,
            );
        }
    }
    cases.done();
}

/// How far two answers to one question may lie apart, mm: each is within
/// tolerance of what was asked, and the refits choose their knots apart.
const SAME: f64 = EXACT;

/// Whether a skin or a fill meets any side in curvature: how those come out
/// still hangs on where and in what order their sides are sampled, held apart below.
fn curved(hows: &[How]) -> bool {
    hows.contains(&How::Curvature)
}

fn skin_case(c: &Shape, ask: &Skinning, what: &str) -> String {
    format!(
        "{} {:?}/{:?}{} {what}",
        c.name,
        ask.first.how,
        ask.last.how,
        if ask.tie { " tied" } else { "" }
    )
}

#[test]
fn a_skin_moved_is_the_skin_moved() {
    let mut cases = Cases::new("skin/moved");
    for (c, ask) in skins() {
        let case = skin_case(&c, &ask, "moved");
        let moved = Skinning {
            motion: Motion::askew(),
            ..ask.clone()
        };
        if let (Some(a), Some(b)) = (
            cases.built(&case, route::skin(&c, &ask)),
            cases.built(&case, route::skin(&c, &moved)),
        ) {
            cases.at_most(
                &case,
                "apart from the first moved",
                apart_moved(&a, Motion::askew(), &b),
                SAME,
            );
        }
    }
    cases.done();
}

/// Each skin asked again each way `others` gives, against the first: its
/// curves reversed and in the other order, and sampled twice as finely
/// where `finer`.
fn skins_asked_again(cases: &mut Cases, skins: Vec<(Shape, Skinning)>, finer: bool) {
    for (c, ask) in skins {
        let Some(a) = cases.built(&c.name, route::skin(&c, &ask)) else {
            continue;
        };
        let reversed = Skinning {
            reversed: true,
            ..ask.clone()
        };
        let swapped = Skinning {
            swapped: true,
            ..ask.clone()
        };
        let finely = Skinning {
            fine: 2.0,
            ..ask.clone()
        };
        let mut others = vec![("curves reversed", reversed), ("last first", swapped)];
        if finer {
            others.push(("sampled twice as finely", finely));
        }
        for (what, other) in others {
            let case = skin_case(&c, &ask, what);
            if let Some(b) = cases.built(&case, route::skin(&c, &other)) {
                cases.at_most(&case, "apart from the first", apart(&a, &b), SAME);
            }
        }
    }
}

#[test]
fn a_skin_asked_the_other_way_or_sampled_finer_is_the_same_skin() {
    let mut cases = Cases::new("skin/order");
    let skins = skins()
        .into_iter()
        .filter(|(_, a)| !curved(&[a.first.how, a.last.how]))
        .collect();
    skins_asked_again(&mut cases, skins, true);
    cases.done();
}

/// Fills of every kind that stands today: a half cone in contact, a deleted
/// fillet (lines tangent, arcs in contact), holes in spheres tangent and in
/// curvature.
fn fills() -> Vec<(Shape, Filling)> {
    let deleted = Filling::new([
        Meet::on(How::Contact),
        Meet::on(How::Tangent),
        Meet::on(How::Contact),
        Meet::on(How::Tangent),
    ]);
    vec![
        (
            shape::cone(10.0, 24.0, 180.0, PI),
            Filling::all(How::Contact),
        ),
        (shape::cone(20.0, 20.0, 120.0, PI / 2.0), deleted),
        (shape::sphere(100.0, 60.0, 45.0), Filling::all(How::Tangent)),
        (
            shape::sphere(50.0, 60.0, 45.0),
            Filling::all(How::Curvature),
        ),
    ]
}

#[test]
fn a_fill_moved_is_the_fill_moved() {
    let mut cases = Cases::new("fill/moved");
    fills_moved(&mut cases, fills());
    cases.done();
}

/// Each fill moved, against the fill moved.
fn fills_moved(cases: &mut Cases, fills: Vec<(Shape, Filling)>) {
    for (c, ask) in fills {
        let case = format!("{} moved", c.name);
        let moved = Filling {
            motion: Motion::askew(),
            ..ask.clone()
        };
        if let (Some(a), Some(b)) = (
            cases.built(&case, route::fill(&c, &ask)),
            cases.built(&case, route::fill(&c, &moved)),
        ) {
            cases.at_most(
                &case,
                "apart from the first moved",
                apart_moved(&[a], Motion::askew(), &[b]),
                SAME,
            );
        }
    }
}

/// Curve networks: a bump through a curve each way, another
/// through two across it, a half cylinder met tangent through two lines
/// along it. Turned about the loop or run backwards, a network's guides
/// run the other way round the square and its rows become its columns.
fn networks() -> Vec<(Shape, Filling)> {
    let network = |how: How, guides: Vec<f64>, across: Vec<f64>| Filling {
        guides,
        across,
        network: true,
        ..Filling::all(how)
    };
    vec![
        (
            shape::bump(120.0, 96.0, 26.0),
            network(How::Contact, vec![0.5], vec![0.5]),
        ),
        (
            shape::bump(80.0, 160.0, -40.0),
            network(How::Contact, vec![], vec![0.3, 0.7]),
        ),
        (
            shape::cone(10.0, 10.0, 180.0, PI),
            network(How::Tangent, vec![1.0 / 3.0, 2.0 / 3.0], vec![]),
        ),
    ]
}

#[test]
fn a_network_moved_started_elsewhere_or_run_backwards_is_the_same_fill() {
    let mut cases = Cases::new("network/order");
    fills_asked_again(&mut cases, networks(), true);
    fills_moved(&mut cases, networks());
    cases.done();
}

/// Each fill asked again: started at each side, backwards, and sampled
/// twice as finely where `finer`.
fn fills_asked_again(cases: &mut Cases, fills: Vec<(Shape, Filling)>, finer: bool) {
    for (c, ask) in fills {
        let Some(a) = cases.built(&c.name, route::fill(&c, &ask)) else {
            continue;
        };
        let mut others = vec![];
        for start in 1..4 {
            others.push((
                format!("started at side {start}"),
                Filling {
                    start,
                    ..ask.clone()
                },
            ));
        }
        others.push((
            "backwards".to_string(),
            Filling {
                backwards: true,
                ..ask.clone()
            },
        ));
        if finer {
            others.push((
                "sampled twice as finely".to_string(),
                Filling {
                    fine: 2.0,
                    ..ask.clone()
                },
            ));
        }
        for (what, other) in others {
            let case = format!("{} {what}", c.name);
            if let Some(b) = cases.built(&case, route::fill(&c, &other)) {
                cases.at_most(
                    &case,
                    "apart from the first",
                    apart(std::slice::from_ref(&a), &[b]),
                    SAME,
                );
            }
        }
    }
}

#[test]
fn a_fill_started_elsewhere_run_backwards_or_sampled_finer_is_the_same_fill() {
    let mut cases = Cases::new("fill/order");
    for (c, ask) in fills() {
        let finer = !curved(&ask.meets.iter().map(|m| m.how).collect::<Vec<_>>());
        fills_asked_again(&mut cases, vec![(c, ask)], finer);
    }
    cases.done();
}

/// Each case's skins and fills, with the shape each was built on.
type Met = (Vec<(Shape, Skinning)>, Vec<(Shape, Filling)>);

/// The skins and fills of `fills()` and `skins()` met in curvature.
fn met_in_curvature() -> Met {
    let skins = skins()
        .into_iter()
        .filter(|(_, a)| curved(&[a.first.how, a.last.how]))
        .collect();
    let fills = fills()
        .into_iter()
        .filter(|(_, a)| curved(&a.meets.iter().map(|m| m.how).collect::<Vec<_>>()))
        .collect();
    (skins, fills)
}

#[test]
fn a_side_met_in_curvature_is_the_same_however_given() {
    // The skin read the end across at the first sample at
    // or after each place, so its rows given the other way round came out
    // 0.027 mm apart
    let mut cases = Cases::new("curvature/order");
    let (skins, fills) = met_in_curvature();
    skins_asked_again(&mut cases, skins, false);
    fills_asked_again(&mut cases, fills, false);
    cases.done();
}

#[test]
#[ignore = "a side met in curvature comes out differently sampled more finely"]
fn a_side_met_in_curvature_is_the_same_however_sampled() {
    // a fairing's nose skinned in curvature 0.022 mm apart, a ball's hole
    // filled in curvature 0.002
    let mut cases = Cases::new("curvature/sampled");
    let (skins, fills) = met_in_curvature();
    for (c, ask) in skins {
        let Some(a) = cases.built(&c.name, route::skin(&c, &ask)) else {
            continue;
        };
        let finely = Skinning {
            fine: 2.0,
            ..ask.clone()
        };
        let case = format!("{} sampled twice as finely", c.name);
        if let Some(b) = cases.built(&case, route::skin(&c, &finely)) {
            cases.at_most(&case, "apart from the first", apart(&a, &b), SAME);
        }
    }
    for (c, ask) in fills {
        let Some(a) = cases.built(&c.name, route::fill(&c, &ask)) else {
            continue;
        };
        let finely = Filling {
            fine: 2.0,
            ..ask.clone()
        };
        let case = format!("{} sampled twice as finely", c.name);
        if let Some(b) = cases.built(&case, route::fill(&c, &finely)) {
            cases.at_most(&case, "apart from the first", apart(&[a], &[b]), SAME);
        }
    }
    cases.done();
}

#[test]
fn a_fill_with_a_side_cut_in_two_is_the_same_fill() {
    // five sides, the cut no corner: the loop runs on through it, so the
    // square's edge is both halves, and the report still says each side
    // as given (sent the trimmed way, 1.9 to 19.5 mm
    // from the four-sided)
    let mut cases = Cases::new("fill/cut");
    for (c, ask) in fills() {
        let Some(a) = cases.built(&c.name, route::fill(&c, &ask)) else {
            continue;
        };
        // started at the cut and past it (a run of the square's edge then
        // wraps past the first side given), each way round (the edges read
        // backwards): each side's report stays its own
        for (start, backwards) in [(0, false), (3, false), (1, true), (4, true)] {
            let case = format!("{} first side cut, from {start}, back {backwards}", c.name);
            let cut = Filling {
                cut: true,
                start,
                backwards,
                ..ask.clone()
            };
            if let Some(b) = cases.built(&case, route::filled(&c, &cut)) {
                cases.at_most(
                    &case,
                    "apart from the four-sided",
                    apart(std::slice::from_ref(&a), std::slice::from_ref(&b.surface)),
                    SAME,
                );
                cases.at_least(&case, "sides reported", b.report.sides.len() as f64, 5.0);
                let gap = b.report.sides.iter().map(|s| s.gap).fold(0.0, f64::max);
                cases.at_most(&case, "worst side's gap", gap, ask.opts.tolerance);
                // each side met as asked: those with a face report a turn
                for (k, s) in b.report.sides.iter().enumerate() {
                    let turned = s.angle.unwrap_or(0.0);
                    cases.at_most(
                        &format!("{case} side {k}"),
                        "turn from its face",
                        turned,
                        ask.opts.angle_tolerance,
                    );
                }
            }
        }
    }
    cases.done();
}

#[test]
#[ignore = "a trimmed fill still sinks where its sides are round"]
fn a_fill_trimmed_is_the_four_sided_fill() {
    // the trimmed fill's way (three sides, five, or four without real
    // corners) on a boundary the square fills too (`Options::trimmed`),
    // which must come to what the square does
    let mut cases = Cases::new("fill/trimmed");
    for (c, ask) in fills() {
        let Some(a) = cases.built(&c.name, route::fill(&c, &ask)) else {
            continue;
        };
        let case = format!("{} trimmed", c.name);
        let mut trimmed = ask.clone();
        trimmed.opts.trimmed = true;
        if let Some(b) = cases.built(&case, route::fill(&c, &trimmed)) {
            cases.at_most(&case, "apart from the four-sided", apart(&[a], &[b]), SAME);
        }
    }
    cases.done();
}
