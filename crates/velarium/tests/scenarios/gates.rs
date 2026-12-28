//! Each switch in the code, from both sides, on a shape that asks the same of
//! either: the answers must agree, so no switch can carry a case fitted to
//! one scenario. The switches: the skin's plate runs only between two ends,
//! unguided and open; the fill is a square on four real
//! corners and trimmed on anything else; it is faired unless every side is
//! in contact (kept for cones); a side in
//! contact may come with its face as a hint (Velar's, on a body).

use crate::measure::{off, on_surface};
use crate::route::{self, Filling, Skinning};
use crate::shape::{self, How, Meet};
use crate::{Cases, EXACT};
use std::f64::consts::{PI, TAU};

/// Half cones and a half cylinder, short and long.
fn halves() -> Vec<shape::Shape> {
    vec![
        shape::cone(10.0, 10.0, 120.0, PI),
        shape::cone(10.0, 24.0, 180.0, PI),
        shape::cone(10.0, 60.0, 60.0, PI),
    ]
}

/// Each half's skin with `ask` changed by `change`, against the cone.
fn skins_on_the_cone(family: &'static str, what: &str, change: &dyn Fn(&mut Skinning)) {
    let mut cases = Cases::new(family);
    for c in halves() {
        for how in [How::Contact, How::Tangent] {
            let mut ask = Skinning::both(how);
            change(&mut ask);
            let case = format!("{} {how:?} {what}", c.name);
            if let Some(s) = cases.built(&case, route::skin(&c, &ask)) {
                cases.at_most(&case, "off the cone", off(&s, &c), EXACT);
            }
        }
    }
    cases.done();
}

#[test]
fn a_skin_through_a_middle_section_on_the_cone_is_the_cone() {
    // either side of the plate's switch: a middle section turns it off, and
    // lying on the cone must not move the answer
    skins_on_the_cone("skin/middle", "middle section", &|ask| {
        ask.middle = vec![0.5]
    });
}

#[test]
fn a_skin_guided_on_the_cone_is_the_cone() {
    // the other side of the plate's switch, and a guide lying on the cone
    // (0.12 to 0.36 mm off it)
    skins_on_the_cone("skin/guided", "guided", &|ask| ask.guides = vec![0.5]);
}

#[test]
fn a_guide_off_the_join_is_met_as_reported() {
    // a guide down a ball, which the join between its rows does not lie on
    // (in contact the straight join, chords under the ball): the skin goes
    // through it, and says how near as it is (through the
    // guide's chords, 0.019 mm inside it, reported met)
    let mut cases = Cases::new("skin/guide off");
    for (r, w, h) in [(50.0, 60.0, 45.0), (100.0, 60.0, 45.0), (50.0, 20.0, 70.0)] {
        let c = shape::sphere(r, w, h);
        for how in [How::Contact, How::Tangent] {
            for guides in [vec![0.5], vec![0.3, 0.7]] {
                let mut ask = Skinning::both(how);
                ask.guides = guides.clone();
                let case = format!("{} {how:?} guides {guides:?}", c.name);
                let Some(skin) = cases.built(&case, route::skinned(&c, &ask)) else {
                    continue;
                };
                let surfaces: Vec<_> = skin.patches.iter().map(|p| p.surface.clone()).collect();
                for (g, s) in guides.iter().enumerate() {
                    let met = (0..=32)
                        .map(|k| {
                            let q = (c.at)(*s, k as f64 / 32.0);
                            surfaces
                                .iter()
                                .map(|f| on_surface(f, q))
                                .fold(f64::MAX, f64::min)
                        })
                        .fold(0.0, f64::max);
                    let said = skin.report.guides[g].unwrap_or(0.0);
                    cases.at_most(&case, "guide off the skin", met, EXACT);
                    cases.at_most(&case, "off beyond what is said", met - said, 1e-6);
                }
            }
        }
    }
    cases.done();
}

#[test]
fn a_ring_of_the_cone_is_the_cone() {
    // closed, the plate never runs
    let mut cases = Cases::new("skin/ring");
    for (r0, r1, len) in [(10.0, 10.0, 120.0), (10.0, 24.0, 180.0)] {
        let c = shape::cone(r0, r1, len, TAU);
        for how in [How::Contact, How::Tangent, How::Curvature] {
            let case = format!("{} {how:?}", c.name);
            if let Some(s) = cases.built(&case, route::skin(&c, &Skinning::both(how))) {
                cases.at_most(&case, "off the cone", off(&s, &c), EXACT);
            }
        }
    }
    cases.done();
}

#[test]
fn a_skin_hinted_in_contact_is_the_skin_in_contact() {
    // the face given with a contact side is a hint, never a condition: here
    // a face square to the cone, which held tangent would fold the strip
    let mut cases = Cases::new("skin/hint");
    for c in halves() {
        let face = |t: f64| shape::turned(shape::continuing(&c, true, t));
        let ask = Skinning::new(
            Meet::by(How::Hinted, face(0.0)),
            Meet::by(How::Hinted, face(1.0)),
        );
        let case = c.name.clone();
        if let Some(s) = cases.built(&case, route::skin(&c, &ask)) {
            cases.at_most(&case, "off the cone", off(&s, &c), EXACT);
        }
    }
    cases.done();
}

#[test]
fn a_fill_guided_on_the_cone_is_the_cone() {
    let mut cases = Cases::new("fill/guided");
    for c in halves() {
        let mut ask = Filling::all(How::Contact);
        ask.guides = vec![0.5];
        let case = c.name.clone();
        if let Some(s) = cases.built(&case, route::fill(&c, &ask)) {
            cases.at_most(&case, "off the cone", off(&[s], &c), EXACT);
        }
    }
    cases.done();
}

/// Each shape's fill with two opposite sides tangent to it carried on and
/// the other two in contact, both ways about, against the shape.
fn mixed(family: &'static str, shapes: Vec<shape::Shape>) {
    let mut cases = Cases::new(family);
    for c in shapes {
        let lines = Filling::new([
            Meet::on(How::Contact),
            Meet::on(How::Tangent),
            Meet::on(How::Contact),
            Meet::on(How::Tangent),
        ]);
        let arcs = Filling::new([
            Meet::on(How::Tangent),
            Meet::on(How::Contact),
            Meet::on(How::Tangent),
            Meet::on(How::Contact),
        ]);
        for (what, ask) in [("lines tangent", lines), ("arcs tangent", arcs)] {
            let case = format!("{} {what}", c.name);
            if let Some(s) = cases.built(&case, route::fill(&c, &ask)) {
                cases.at_most(&case, "off the shape", off(&[s], &c), EXACT);
            }
        }
    }
    cases.done();
}

#[test]
fn a_fill_tangent_to_the_cylinder_along_two_sides_is_the_cylinder() {
    // either side of the fairing's switch: the lines tangent to the
    // cylinder carried on, the arcs in contact (a deleted fillet's sides),
    // and the other way about (the row beside a side in
    // contact left free, the fairing flattened a half pipe across its
    // lines, 10 mm under)
    mixed(
        "fill/mixed/cylinder",
        vec![
            shape::cone(10.0, 10.0, 120.0, PI),
            shape::cone(20.0, 20.0, 120.0, PI / 2.0),
            shape::cone(10.0, 10.0, 20.0, 1.5 * PI),
        ],
    );
}

#[test]
#[ignore = "fairing a fill moves it off a cone (harmonic mean curvature keeps only planes, spheres and cylinders)"]
fn a_fill_tangent_to_the_cone_along_two_sides_is_the_cone() {
    mixed(
        "fill/mixed/cone",
        vec![
            shape::cone(10.0, 24.0, 180.0, PI),
            shape::cone(10.0, 60.0, 60.0, PI),
        ],
    );
}

#[test]
fn a_fill_hinted_in_contact_is_the_fill_in_contact() {
    // The square held a contact side tangent to the face
    // it gave, and faces given that disagreed at a corner sent the fill the
    // trimmed way, 13 to 56 mm under the cone
    let mut cases = Cases::new("fill/hint");
    for c in halves() {
        let row = |t: f64| Meet::by(How::Hinted, shape::turned(shape::continuing(&c, true, t)));
        let column = |s: f64| Meet::by(How::Hinted, shape::turned(shape::continuing(&c, false, s)));
        let ask = Filling::new([row(0.0), column(1.0), row(1.0), column(0.0)]);
        let case = c.name.clone();
        if let Some(s) = cases.built(&case, route::fill(&c, &ask)) {
            cases.at_most(&case, "off the cone", off(&[s], &c), EXACT);
        }
    }
    cases.done();
}
