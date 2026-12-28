//! Delete Body and Move/Copy Bodies: where a moved body's centre goes, turns of every angle,
//! copies from one to a hundred each a body at its step, bodies made by
//! mirrors and patterns deleted and the pattern changed, the features that
//! use a body deleted before them failing with their reason.

mod common;

use cad_baselines::features::named_ids;
use cad_features::Built;
use common::*;
use serde_json::{Value, json};

fn bodies_apart(n: usize, size: f64, gap: f64, h: f64) -> Vec<Value> {
    let mut f = vec![];
    for k in 0..n {
        f.push(sketch(
            &format!("s{}", k + 1),
            rect(1, k as f64 * (size + gap), 0.0, size, size),
            xy(),
        ));
        f.push(extrude_new(
            &format!("e{}", k + 1),
            &format!("s{}", k + 1),
            h,
        ));
    }
    f
}

fn mv(bodies: &[&str], extra: Value) -> Value {
    let mut m = json!({"id": "mv1", "type": "move_bodies", "bodies": bodies});
    for (k, v) in extra.as_object().unwrap() {
        m[k] = v.clone();
    }
    m
}

fn delete(bodies: &[&str], id: &str) -> Value {
    json!({"id": id, "type": "delete_body", "bodies": bodies})
}

fn rotated(p: [f64; 3], about: [f64; 3], deg: f64) -> [f64; 3] {
    let (s, c) = deg.to_radians().sin_cos();
    let d = [p[0] - about[0], p[1] - about[1]];
    [
        about[0] + c * d[0] - s * d[1],
        about[1] + s * d[0] + c * d[1],
        p[2],
    ]
}

/// A body (a block 10 x 10 x 6, centre (5, 5, 3)) moved by a vector, along a
/// direction and from point to point, ends with its centre where the vector
/// says and keeps its volume; a hundred metres and a millionth of a millimetre
/// are moves like the rest.
#[test]
fn a_moved_bodys_centre_goes_where_the_move_says() {
    let cases: Vec<(&str, Value, [f64; 3])> = vec![
        (
            "by a vector",
            json!({"how": "translate", "translate": [5.0, -3.0, 2.0]}),
            [10.0, 2.0, 5.0],
        ),
        (
            "by a negative vector",
            json!({"how": "translate", "translate": [-5.0, -5.0, -3.0]}),
            [0.0, 0.0, 0.0],
        ),
        (
            "a hundred metres",
            json!({"how": "translate", "translate": [1e5, 0.0, 0.0]}),
            [100005.0, 5.0, 3.0],
        ),
        (
            "a millionth",
            json!({"how": "translate", "translate": [1e-6, 0.0, 0.0]}),
            [5.000001, 5.0, 3.0],
        ),
        (
            "along a diagonal",
            json!({"how": "along", "along": [1.0, 2.0, 2.0], "distance": 9.0}),
            [8.0, 11.0, 9.0],
        ),
        (
            "along backwards",
            json!({"how": "along", "along": [0.0, 0.0, 1.0], "distance": -4.0}),
            [5.0, 5.0, -1.0],
        ),
        (
            "point to point",
            json!({"how": "point_to_point", "from": [10.0, 10.0, 6.0], "to": [0.0, 0.0, 0.0]}),
            [-5.0, -5.0, -3.0],
        ),
    ];
    for (what, motion, centre_after) in cases {
        let mut f = bodies_apart(1, 10.0, 0.0, 6.0);
        f.push(mv(&["e1"], motion));
        let b = built(f).bodies();
        assert_eq!(b.len(), 1);
        assert!(valid(&b), "{what}");
        assert_close(what, volume(&b), 600.0, 1e-9);
        let c = centre(&b, 0);
        assert!(
            (0..3).all(|k| (c[k] - centre_after[k]).abs() < 1e-6 * (1.0 + centre_after[k].abs())),
            "{what}: {c:?} for {centre_after:?}"
        );
    }
}

/// Turns of the body about the Z axis through a point: the centre goes round
/// at its radius to the angle worked out; a whole turn or two comes back; a
/// minus quarter is three quarters; 359.999 is within a hair of back.
#[test]
fn a_turned_bodys_centre_goes_round_the_axis_and_whole_turns_come_back() {
    let about = [20.0, 10.0, 0.0];
    for angle in [
        0.001, 1.0, 45.0, 90.0, 180.0, 270.0, 359.999, 360.0, 720.0, -90.0, -360.0,
    ] {
        let mut f = bodies_apart(1, 10.0, 0.0, 6.0);
        f.push(mv(
            &["e1"],
            json!({"how": "rotate", "about": "z", "centre": about, "angle": angle}),
        ));
        let b = built(f).bodies();
        assert!(valid(&b), "{angle}");
        assert_close(&format!("{angle}"), volume(&b), 600.0, 1e-9);
        let want = rotated([5.0, 5.0, 3.0], about, angle);
        let c = centre(&b, 0);
        assert!(
            (0..3).all(|k| (c[k] - want[k]).abs() < 1e-9),
            "{angle}: {c:?} for {want:?}"
        );
    }
    // minus a quarter is three quarters
    let at = |a: f64| {
        let mut f = bodies_apart(1, 10.0, 0.0, 6.0);
        f.push(mv(
            &["e1"],
            json!({"how": "rotate", "about": "z", "centre": about, "angle": a}),
        ));
        centre(&built(f).bodies(), 0)
    };
    let (a, b) = (at(-90.0), at(270.0));
    assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-9));
    // about X and Y through the origin too
    let mut f = bodies_apart(1, 10.0, 0.0, 6.0);
    f.push(mv(
        &["e1"],
        json!({"how": "rotate", "about": "x", "angle": 90.0}),
    ));
    let c = centre(&built(f).bodies(), 0);
    assert!(
        (c[0] - 5.0).abs() < 1e-9 && (c[1] + 3.0).abs() < 1e-9 && (c[2] - 5.0).abs() < 1e-9,
        "{c:?}"
    );
    // about a tilted axis the body keeps its volume and its centre keeps its distance from the axis
    let mut f = bodies_apart(1, 10.0, 0.0, 6.0);
    f.push(mv(&["e1"], json!({"how": "rotate", "axis": {"point": [0, 0, 0], "direction": [1, 2, 3]}, "angle": 71.0})));
    let b = built(f).bodies();
    let dist = |p: [f64; 3]| {
        let t = (p[0] + 2.0 * p[1] + 3.0 * p[2]) / 14.0;
        ((p[0] - t).powi(2) + (p[1] - 2.0 * t).powi(2) + (p[2] - 3.0 * t).powi(2)).sqrt()
    };
    assert_close("tilted", volume(&b), 600.0, 1e-9);
    assert_close(
        "the distance to the axis",
        dist(centre(&b, 0)),
        dist([5.0, 5.0, 3.0]),
        1e-9,
    );
}

/// Copies are bodies: from one to fifty in a row, the body stays, copy k is
/// k steps on, every body its own id; copies turned round a point are k
/// angles round; the copies of two bodies at once; moving a copy's source
/// afterwards leaves the copies where they are.
#[test]
fn copies_are_a_body_each_k_steps_on_with_ids_of_their_own() {
    for n in [1u32, 2, 10, 50] {
        let mut f = bodies_apart(1, 10.0, 0.0, 6.0);
        f.push(mv(
            &["e1"],
            json!({"how": "translate", "translate": [11.0, 0.0, 0.0], "copy": true, "count": n}),
        ));
        let b = built(f).bodies();
        assert_eq!(b.len(), n as usize + 1);
        assert_unique_ids(&b);
        let mut ids: Vec<_> = b.iter().map(|x| x.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n as usize + 1, "{n}");
        for (k, body) in b.iter().enumerate() {
            let c = body.shape.shape.mass_properties().unwrap().centre;
            assert!(
                (c[0] - (5.0 + 11.0 * k as f64)).abs() < 1e-9,
                "{n}: copy {k}: {c:?}"
            );
        }
    }
    // five copies turned 60 degrees round a point: a ring of six
    let mut f = bodies_apart(1, 10.0, 0.0, 6.0);
    f.push(mv(&["e1"], json!({"how": "rotate", "about": "z", "centre": [-20.0, 0.0, 0.0], "angle": 60.0, "copy": true, "count": 5})));
    let b = built(f).bodies();
    for (k, body) in b.iter().enumerate() {
        let want = rotated([5.0, 5.0, 3.0], [-20.0, 0.0, 0.0], 60.0 * k as f64);
        let c = body.shape.shape.mass_properties().unwrap().centre;
        assert!(
            (0..3).all(|j| (c[j] - want[j]).abs() < 1e-9),
            "{k}: {c:?} for {want:?}"
        );
    }
    // two bodies copied twice: six bodies, each copy of the first before the second's
    let mut f = bodies_apart(2, 10.0, 5.0, 6.0);
    f.push(mv(
        &["e1", "e2"],
        json!({"how": "translate", "translate": [0.0, 20.0, 0.0], "copy": true, "count": 2}),
    ));
    let b = built(f).bodies();
    assert_eq!(b.len(), 6);
    let ys: Vec<f64> = (0..6).map(|k| centre(&b, k)[1]).collect();
    assert_eq!(
        ys.iter().filter(|y| (**y - 5.0).abs() < 1e-9).count(),
        2,
        "{ys:?}"
    );
    assert_eq!(ys.iter().filter(|y| (**y - 25.0).abs() < 1e-9).count(), 2);
    assert_eq!(ys.iter().filter(|y| (**y - 45.0).abs() < 1e-9).count(), 2);
}

/// A body moved is still a body of the part: a boss drawn at its new place
/// merges into it, and one drawn where it was does not.
#[test]
fn a_boss_at_a_moved_bodys_new_place_merges_into_it_and_at_the_old_place_does_not() {
    let mut f = bodies_apart(1, 10.0, 0.0, 6.0);
    f.push(mv(
        &["e1"],
        json!({"how": "translate", "translate": [30.0, 0.0, 0.0]}),
    ));
    let mut at_new = f.clone();
    at_new.push(sketch("s9", rect(1, 33.0, 3.0, 4.0, 4.0), at(6.0)));
    at_new.push(extrude("e9", "s9", 3.0));
    let b = built(at_new).bodies();
    assert_eq!(b.len(), 1, "merged into the moved body");
    assert_close("merged", volume(&b), 600.0 + 48.0, 1e-9);
    let mut at_old = f;
    at_old.push(sketch("s9", rect(1, 3.0, 3.0, 4.0, 4.0), at(0.0)));
    at_old.push(extrude_new("e9", "s9", 3.0));
    assert_eq!(
        built(at_old).bodies().len(),
        2,
        "a body of its own where the first was"
    );
}

/// A mirror's second image deleted and then the part edited before the mirror:
/// the others keep their ids, and the image stays gone. A pattern of bodies with
/// one copy deleted and the count grown: the copy stays gone, the new ones come.
#[test]
fn a_deleted_image_or_copy_stays_deleted_when_what_made_it_changes() {
    let mirror = |plane_x: f64| {
        let mut f = bodies_apart(2, 10.0, 4.0, 5.0);
        f.push(json!({"id": "m1", "type": "mirror", "plane": {"origin": [plane_x, 0, 0], "normal": [1, 0, 0]}, "merge": false}));
        f.push(delete(&["m1.2"], "d1"));
        f
    };
    let mut part = built(mirror(-5.0));
    let names = |p: &cad_baselines::script::Scripted| {
        named_ids(p, &p.bodies())
            .into_iter()
            .map(|(n, _)| n)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&part), ["e1", "e2", "m1"]);
    let ids_before: Vec<_> = part.bodies().iter().map(|b| b.id).collect();
    assert!(edit(&mut part, mirror(-8.0)).is_none());
    assert_eq!(names(&part), ["e1", "e2", "m1"]);
    let ids_after: Vec<_> = part.bodies().iter().map(|b| b.id).collect();
    assert_eq!(
        ids_before, ids_after,
        "the image keeps its id when the plane moves"
    );
    // the first image is at -8 - (x - -8): the body at 0..10 lands at -26..-16
    let (lo, _) = bounds(&cad_features::Bodies(vec![part.bodies().0[2].clone()]));
    assert!((lo[0] + 26.0).abs() < 1e-9, "{lo:?}");

    let pattern = |count: u32| {
        let mut f = bodies_apart(1, 6.0, 0.0, 4.0);
        f.push(
            json!({"id": "lp1", "type": "linear_pattern", "of": "bodies", "bodies": ["e1"],
                      "first": {"direction": [1, 0, 0], "spacing": 10.0, "count": count}}),
        );
        f.push(delete(&["lp1.2"], "d1"));
        f
    };
    let mut part = built(pattern(4));
    let before: Vec<_> = part.bodies().iter().map(|b| b.id).collect();
    assert_eq!(before.len(), 3, "the seed and copies 1 and 3");
    assert!(edit(&mut part, pattern(6)).is_none());
    let after: Vec<_> = part.bodies().iter().map(|b| b.id).collect();
    assert_eq!(after.len(), 5);
    assert_eq!(&after[..3], &before[..], "the survivors keep their ids");
    let c: Vec<f64> = (0..5).map(|k| centre(&part.bodies(), k)[0]).collect();
    assert_eq!(
        c.iter().map(|x| x.round() as i64).collect::<Vec<_>>(),
        [3, 13, 33, 43, 53],
        "copy 2 stays gone"
    );
}

/// Every way of using what a Delete Body took out fails, with a sentence that
/// says so: a combine, a pattern or a move of it, a hole over where it was,
/// (a fillet whose edge was on it is in the protocol's flows).
#[test]
fn what_uses_a_body_that_was_deleted_fails_saying_so() {
    let two = || bodies_apart(2, 10.0, 6.0, 5.0);
    let cases: Vec<(&str, Vec<Value>, &str)> = vec![
        (
            "a combine",
            [two(), vec![delete(&["e2"], "d1"), json!({"id": "b1", "type": "combine", "op": "add", "main": "e1", "bodies": ["e2"]})]].concat(),
            "does not exist before this feature",
        ),
        (
            "a pattern of it",
            [two(), vec![delete(&["e2"], "d1"), json!({"id": "lp1", "type": "linear_pattern", "of": "bodies", "bodies": ["e2"], "first": {"direction": [1, 0, 0], "spacing": 20.0, "count": 3}})]].concat(),
            "does not exist before this feature",
        ),
        (
            "a move of it",
            [two(), vec![delete(&["e2"], "d1"), mv(&["e2"], json!({"how": "translate", "translate": [0.0, 20.0, 0.0]}))]].concat(),
            "does not exist before this feature",
        ),
        (
            "a hole over where it was",
            [two(), vec![delete(&["e2"], "d1"), sketch("s9", vec![json!({"tag": 1, "point": [21.0, 5.0]})], at(5.0)), json!({"id": "h1", "type": "hole", "sketch": "s9", "size": "M3"})]].concat(),
            "No solid body is under the holes",
        ),
        (
            "a second delete of it",
            [two(), vec![delete(&["e2"], "d1"), delete(&["e2"], "d2")]].concat(),
            "no longer exists",
        ),
    ];
    for (what, f, word) in cases {
        let why = refused(f);
        assert!(why.contains(word), "{what}: {why}");
        assert!(why.len() > 12, "{what}: a sentence: {why}");
    }
}

/// A deleted body leaves the others as they were: the same states, the same
/// ids, the changing feature the one that last changed each.
#[test]
fn a_delete_leaves_the_other_bodies_as_they_were() {
    let mut f = bodies_apart(5, 8.0, 4.0, 4.0);
    let before = built(f.clone()).bodies();
    f.push(delete(&["e2", "e4"], "d1"));
    let part = built(f);
    let after = part.bodies();
    assert_eq!(after.len(), 3);
    for (a, want) in after.iter().zip([0usize, 2, 4]) {
        assert_eq!(a.id, before.0[want].id);
        assert_eq!(a.changed_by, before.0[want].changed_by);
        assert_close(
            "volume",
            a.shape.shape.mass_properties().unwrap().volume,
            256.0,
            1e-12,
        );
    }
    // the result lists the rest as its bodies and keeps no tool
    let Some(Built::Solid { bodies, tool, .. }) =
        part.results.ok(part.ids["d1"]).map(|b| (**b).clone())
    else {
        panic!("built")
    };
    assert_eq!(bodies.len(), 3);
    assert!(tool.is_none());
}
