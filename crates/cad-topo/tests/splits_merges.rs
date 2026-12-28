//! Splits, merges and refine: a face cut in two
//! is followed into both pieces, however many cuts later; faces fused into
//! one are followed from each source; and a split joined again is followed
//! through both. Each element's verdict is said, and the elements named.

mod common;
use cad_topo::{Kind, NamedShape, Role, Verdict, resolve};
use common::*;

const W: f64 = 30.0;
const D: f64 = 10.0;
const H: f64 = 5.0;

fn base() -> NamedShape {
    block(10, W, D, H)
}

/// A slot across the whole block at x in [x0, x1], through its height: the
/// block falls in two.
fn slot_tool(feature: u64, tag: u64, x0: f64, x1: f64) -> NamedShape {
    let c = lifted(&rectangle(tag, [x0, -1.0], x1 - x0, D + 2.0), H + 1.0);
    extrude_by(feature, &sketch_as(feature - 1, &c), [0.0, 0.0, -(H + 2.0)])
}

fn slotted(x0: f64, x1: f64) -> NamedShape {
    cut(40, &base(), &slot_tool(41, 50, x0, x1))
}

/// What a verdict must be: the elements of `now` at each of `points`.
fn followed(now: &NamedShape, kind: Kind, points: &[[f64; 3]]) -> Verdict {
    let mut v: Vec<u32> = points.iter().map(|p| one(now, kind, *p)).collect();
    v.sort();
    Verdict::Followed(v)
}

fn sorted(v: Verdict) -> Verdict {
    match v {
        Verdict::Followed(mut p) => {
            p.sort();
            Verdict::Followed(p)
        }
        other => other,
    }
}

#[test]
fn a_slot_across_a_block_splits_four_faces_and_each_is_followed_into_both_pieces() {
    let before = base();
    let after = slotted(13.0, 17.0);
    assert_unique(&after);
    assert_eq!(after.shape.solids(), 2, "the block falls in two");
    // faces: left and right whole; top, bottom, front, back each in two
    let left = reference(&before, Kind::Face, face_at(&before, [0.0, 5.0, 2.5]));
    let right = reference(&before, Kind::Face, face_at(&before, [W, 5.0, 2.5]));
    assert_eq!(
        resolve(&left, &after),
        Verdict::Kept(face_at(&after, [0.0, 5.0, 2.5]))
    );
    assert_eq!(
        resolve(&right, &after),
        Verdict::Kept(face_at(&after, [W, 5.0, 2.5]))
    );
    let halves = |p: fn(f64) -> [f64; 3]| [p(6.0), p(23.0)];
    // (name, a point of the face before, a point on each of its two pieces)
    type Face = (&'static str, [f64; 3], [[f64; 3]; 2]);
    let cases: [Face; 4] = [
        ("top", [10.0, 5.0, H], halves(|x| [x, 5.0, H])),
        ("bottom", [10.0, 5.0, 0.0], halves(|x| [x, 5.0, 0.0])),
        ("front", [10.0, 0.0, 2.5], halves(|x| [x, 0.0, 2.5])),
        ("back", [10.0, D, 2.5], halves(|x| [x, D, 2.5])),
    ];
    for (name, was, now) in cases {
        let r = reference(&before, Kind::Face, face_at(&before, was));
        assert!(
            after.index_of(Kind::Face, r.id).is_none(),
            "{name}: its id is gone"
        );
        assert_eq!(
            sorted(resolve(&r, &after)),
            followed(&after, Kind::Face, &now),
            "{name}"
        );
    }
    // the four edges along the slot's cut, top and bottom, front and back
    for (y, z) in [(0.0, H), (D, H), (0.0, 0.0), (D, 0.0)] {
        let r = reference(&before, Kind::Edge, edge_at(&before, [15.0, y, z]));
        assert_eq!(
            sorted(resolve(&r, &after)),
            followed(&after, Kind::Edge, &[[6.0, y, z], [23.0, y, z]]),
            "edge at y={y} z={z}"
        );
    }
    // the edges across the block stay one each, and so do the corners
    for (p, q) in [
        ([0.0, 0.0, 0.0], [0.0, 0.0, H]),
        ([W, D, 0.0], [W, D, H]),
        ([0.0, 0.0, 0.0], [0.0, D, 0.0]),
    ] {
        let r = reference(&before, Kind::Edge, edge_between(&before, p, q));
        assert_eq!(
            resolve(&r, &after),
            Verdict::Kept(edge_between(&after, p, q)),
            "{p:?}-{q:?}"
        );
    }
    for p in [[0.0, 0.0, 0.0], [W, D, H], [0.0, D, H], [W, 0.0, 0.0]] {
        let r = reference(&before, Kind::Vertex, vertex_at(&before, p));
        assert_eq!(resolve(&r, &after), Verdict::Kept(vertex_at(&after, p)));
    }
}

#[test]
fn the_pieces_of_a_split_say_so_and_are_the_cuts_own_to_name() {
    let before = base();
    let after = slotted(13.0, 17.0);
    let top = before.faces[face_at(&before, [10.0, 5.0, H]) as usize - 1].id;
    let pieces: Vec<_> = after
        .faces
        .iter()
        .filter(|f| {
            after
                .derivation
                .get(&f.id)
                .is_some_and(|d| d.role == Role::Split && d.sources == vec![top])
        })
        .collect();
    assert_eq!(pieces.len(), 2, "two pieces say they are the top's");
    assert_ne!(pieces[0].id, pieces[1].id);
    // the slot's two walls are new faces of the cut, not the block's
    let wall = after.faces[face_at(&after, [13.0, 5.0, 2.5]) as usize - 1];
    assert_eq!(wall.made_by, 41);
    assert!(
        before.faces.iter().all(|f| f.id != wall.id),
        "a wall of the cut is no face the block had"
    );
}

/// The two pieces' ids do not come from OCCT's order or the tool's drawing
/// order: the same cut with its curves listed otherwise is named alike.
#[test]
fn a_cut_is_named_the_same_whatever_order_its_tool_was_drawn_in() {
    let tool = |c: Vec<Tagged>| {
        let c = lifted(&c, H + 1.0);
        extrude_by(41, &sketch_as(40, &c), [0.0, 0.0, -(H + 2.0)])
    };
    let curves = rectangle(50, [13.0, -1.0], 4.0, D + 2.0);
    let a = cut(42, &base(), &tool(curves.clone()));
    for turn in 1..4 {
        let mut c = curves.clone();
        c.rotate_left(turn);
        let b = cut(42, &base(), &tool(c));
        let (mut x, mut y) = (a.ids(), b.ids());
        x.sort();
        y.sort();
        assert_eq!(x, y, "rotated by {turn}");
    }
    let mut c = curves.clone();
    c.reverse();
    let b = cut(42, &base(), &tool(c));
    let (mut x, mut y) = (a.ids(), b.ids());
    x.sort();
    y.sort();
    assert_eq!(x, y, "reversed");
}

/// A second slot cuts a piece the first made: the original top is followed
/// through both cuts into all three pieces.
#[test]
fn a_face_split_twice_is_followed_into_all_its_pieces() {
    let before = base();
    let once = slotted(8.0, 11.0);
    let twice = cut(60, &once, &slot_tool(61, 70, 20.0, 24.0));
    assert_unique(&twice);
    assert_eq!(twice.shape.solids(), 3);
    let r = reference(&before, Kind::Face, face_at(&before, [10.0, 5.0, H]));
    assert_eq!(
        sorted(resolve(&r, &twice)),
        followed(
            &twice,
            Kind::Face,
            &[[4.0, 5.0, H], [15.0, 5.0, H], [27.0, 5.0, H]]
        )
    );
    // the reference to what the first cut made of it follows the second
    let top_left = reference(&once, Kind::Face, face_at(&once, [4.0, 5.0, H]));
    assert_eq!(
        resolve(&top_left, &twice),
        Verdict::Kept(face_at(&twice, [4.0, 5.0, H]))
    );
    let top_right = reference(&once, Kind::Face, face_at(&once, [20.0, 5.0, H]));
    assert_eq!(
        sorted(resolve(&top_right, &twice)),
        followed(&twice, Kind::Face, &[[15.0, 5.0, H], [27.0, 5.0, H]])
    );
    // the same two cuts in the other order give the same pieces
    let other = cut(60, &slotted(20.0, 24.0), &slot_tool(61, 70, 8.0, 11.0));
    assert_eq!(other.faces.len(), twice.faces.len());
    assert_eq!(
        sorted(resolve(&r, &other)),
        followed(
            &other,
            Kind::Face,
            &[[4.0, 5.0, H], [15.0, 5.0, H], [27.0, 5.0, H]]
        )
    );
}

/// A slot filled exactly by a block: the pieces and the filler's top join
/// into one face again, and the reference to the original top is followed
/// through the split and the merge to it.
#[test]
fn a_split_joined_again_is_followed_through_both() {
    let before = base();
    let cut_open = slotted(13.0, 17.0);
    let filler = extrude(81, &sketch_as(80, &rectangle(90, [13.0, 0.0], 4.0, D)), H);
    let whole = fuse(82, &cut_open, &filler);
    assert_unique(&whole);
    assert_eq!(whole.shape.solids(), 1);
    assert_eq!(whole.faces.len(), 6, "a block again");
    assert!((volume(&whole) - W * D * H).abs() < 1e-9);
    for (name, p) in [
        ("top", [10.0, 5.0, H]),
        ("bottom", [10.0, 5.0, 0.0]),
        ("front", [10.0, 0.0, 2.5]),
        ("back", [10.0, D, 2.5]),
    ] {
        let r = reference(&before, Kind::Face, face_at(&before, p));
        let now = face_at(&whole, p);
        assert_eq!(resolve(&r, &whole), Verdict::Followed(vec![now]), "{name}");
    }
    // the ends were never touched
    let left = reference(&before, Kind::Face, face_at(&before, [0.0, 5.0, 2.5]));
    assert_eq!(
        resolve(&left, &whole),
        Verdict::Kept(face_at(&whole, [0.0, 5.0, 2.5]))
    );
    // the merged top says it is a merge of its three
    let top = &whole.faces[face_at(&whole, [10.0, 5.0, H]) as usize - 1];
    let d = &whole.derivation[&top.id];
    assert_eq!(d.role, Role::Merged);
    assert_eq!(d.sources.len(), 3, "both pieces and the filler's top");
}

/// Two blocks fused along a face: their coplanar sides become one face,
/// followed from each; the shared face is gone, and said so.
#[test]
fn blocks_fused_along_a_face_follow_their_sides_into_one_and_lose_the_shared_face() {
    let a = block(10, 10.0, D, H);
    let b = extrude(21, &sketch_as(20, &rectangle(30, [10.0, 0.0], 15.0, D)), H);
    let ab = fuse(22, &a, &b);
    assert_unique(&ab);
    assert_eq!(ab.faces.len(), 6);
    for p in [
        [5.0, 5.0, H],
        [5.0, 0.0, 2.5],
        [5.0, D, 2.5],
        [5.0, 5.0, 0.0],
    ] {
        let now = face_at(&ab, [p[0] + 5.0, p[1], p[2]]);
        let from_a = reference(&a, Kind::Face, face_at(&a, p));
        let q = [p[0] + 10.0, p[1], p[2]];
        let from_b = reference(&b, Kind::Face, face_at(&b, q));
        assert_eq!(
            resolve(&from_a, &ab),
            Verdict::Followed(vec![now]),
            "A's side at {p:?}"
        );
        assert_eq!(
            resolve(&from_b, &ab),
            Verdict::Followed(vec![now]),
            "B's side at {q:?}"
        );
    }
    // A's far end and B's far end are theirs still
    let a_left = reference(&a, Kind::Face, face_at(&a, [0.0, 5.0, 2.5]));
    assert_eq!(
        resolve(&a_left, &ab),
        Verdict::Kept(face_at(&ab, [0.0, 5.0, 2.5]))
    );
    let b_right = reference(&b, Kind::Face, face_at(&b, [25.0, 5.0, 2.5]));
    assert_eq!(
        resolve(&b_right, &ab),
        Verdict::Kept(face_at(&ab, [25.0, 5.0, 2.5]))
    );
    // the shared face: A's right and B's left are no face now
    let shared_a = reference(&a, Kind::Face, face_at(&a, [10.0, 5.0, 2.5]));
    let shared_b = reference(&b, Kind::Face, face_at(&b, [10.0, 5.0, 2.5]));
    assert_eq!(resolve(&shared_a, &ab), Verdict::Lost);
    assert_eq!(resolve(&shared_b, &ab), Verdict::Lost);
    // fusing in the other order names the same
    let ba = fuse(22, &b, &a);
    let (mut x, mut y) = (ab.ids(), ba.ids());
    x.sort();
    y.sort();
    assert_eq!(x, y, "a fuse does not depend on which is first");
}

/// A fuse of two solids apart: nothing is touched, every element is the
/// same one and keeps its id.
#[test]
fn a_fuse_of_bodies_apart_changes_no_id() {
    let a = block(10, 10.0, D, H);
    let b = extrude(21, &sketch_as(20, &rectangle(30, [40.0, 0.0], 10.0, D)), H);
    let ab = fuse(22, &a, &b);
    assert_eq!(ab.shape.solids(), 2);
    assert_unique(&ab);
    for (k, i, v) in verdicts(&a, &ab).into_iter().chain(verdicts(&b, &ab)) {
        assert!(matches!(v, Verdict::Kept(_)), "{k:?}{i}: {v:?}");
    }
    let (mut x, mut y) = (a.ids(), b.ids());
    x.append(&mut y);
    let mut z = ab.ids();
    x.sort();
    z.sort();
    assert_eq!(x, z, "exactly the two bodies' ids");
}

/// A cut that takes nothing: the same shape, the same ids.
#[test]
fn a_cut_that_misses_changes_no_id() {
    let a = base();
    let far = extrude(
        21,
        &sketch_as(20, &lifted(&rectangle(30, [100.0, 100.0], 4.0, 4.0), 0.0)),
        3.0,
    );
    let r = cut(22, &a, &far);
    let (mut x, mut y) = (r.ids(), a.ids());
    x.sort();
    y.sort();
    assert_eq!(x, y);
}

/// A common of two overlapping blocks: every face that survives is its
/// source's, where both blocks' faces coincide it is the merge of both.
#[test]
fn a_common_keeps_each_survivors_id_and_merges_where_two_faces_meet() {
    let a = block(10, 20.0, D, H);
    let b = extrude(21, &sketch_as(20, &rectangle(30, [10.0, 0.0], 20.0, D)), H);
    let c = common(22, &a, &b);
    assert_unique(&c);
    assert!((volume(&c) - 10.0 * D * H).abs() < 1e-9, "{}", volume(&c));
    // A's right face (x=20) and B's left face (x=10) bound the common
    let a_right = reference(&a, Kind::Face, face_at(&a, [20.0, 5.0, 2.5]));
    assert_eq!(
        resolve(&a_right, &c),
        Verdict::Kept(face_at(&c, [20.0, 5.0, 2.5]))
    );
    let b_left = reference(&b, Kind::Face, face_at(&b, [10.0, 5.0, 2.5]));
    assert_eq!(
        resolve(&b_left, &c),
        Verdict::Kept(face_at(&c, [10.0, 5.0, 2.5]))
    );
    // the top of the common is both blocks' tops cut down, merged
    let at = [15.0, 5.0, H];
    let now = face_at(&c, at);
    let a_top = reference(&a, Kind::Face, face_at(&a, at));
    let b_top = reference(&b, Kind::Face, face_at(&b, at));
    assert_eq!(resolve(&a_top, &c), Verdict::Followed(vec![now]));
    assert_eq!(resolve(&b_top, &c), Verdict::Followed(vec![now]));
    // A's far end is outside the common
    let a_left = reference(&a, Kind::Face, face_at(&a, [0.0, 5.0, 2.5]));
    assert_eq!(resolve(&a_left, &c), Verdict::Lost);
}

/// A refine of what is already refined names nothing anew.
#[test]
fn refining_what_is_refined_keeps_every_id() {
    let once = fuse(
        22,
        &block(10, 10.0, D, H),
        &extrude(21, &sketch_as(20, &rectangle(30, [10.0, 0.0], 15.0, D)), H),
    );
    let again = refined(23, "refine", &once);
    assert_eq!(again.ids(), once.ids());
    for (k, i, v) in verdicts(&once, &again) {
        assert_eq!(v, Verdict::Kept(i), "{k:?}{i}");
    }
    // a block with nothing to merge is the same too
    let plain = base();
    assert_eq!(refined(23, "refine", &plain).ids(), plain.ids());
}

/// A cut that leaves nothing: every reference is lost, none is put on
/// what is not there, and naming it does not panic.
#[test]
fn a_cut_that_takes_the_whole_body_loses_every_reference() {
    let a = base();
    let same = base();
    let empty = {
        let made = cad_occt::boolean(
            cad_occt::Boolean::Cut,
            &[&a.shape],
            &[&same.shape],
            &cad_occt::Cancel::new(),
        );
        match made {
            Ok(op) => cad_topo::name(9, "cut", &[&a, &same], op).ok(),
            Err(_) => None,
        }
    };
    if let Some(e) = empty {
        assert_eq!(e.shape.solids(), 0);
        for r in all_references(&a) {
            assert_eq!(resolve(&r, &e), Verdict::Lost);
        }
    }
}

/// A cut flush with two sides of the block: the faces it only trims keep
/// their ids, the new faces are the tool's.
#[test]
fn a_notch_in_a_corner_trims_the_faces_it_meets_and_leaves_the_rest() {
    let before = base();
    let tool = extrude_by(
        41,
        &sketch_as(40, &lifted(&rectangle(50, [-1.0, -1.0], 6.0, 5.0), H + 1.0)),
        [0.0, 0.0, -(H + 2.0)],
    );
    let after = cut(42, &before, &tool);
    assert_unique(&after);
    assert_eq!(after.shape.solids(), 1);
    // all six faces survive as themselves (trimmed or whole), and two new
    for p in [
        [20.0, 5.0, H],
        [20.0, 5.0, 0.0],
        [W, 5.0, 2.5],
        [20.0, D, 2.5],
        [20.0, 0.0, 2.5],
        [0.0, 8.0, 2.5],
    ] {
        let r = reference(&before, Kind::Face, face_at(&before, p));
        assert!(
            matches!(resolve(&r, &after), Verdict::Kept(_)),
            "{p:?}: {:?}",
            resolve(&r, &after)
        );
    }
    assert_eq!(after.faces.len(), 8);
    // the walls of the notch are the tool's faces, as its extrude made them
    assert_eq!(after.faces.iter().filter(|f| f.made_by == 41).count(), 2);
}

/// A hole drilled before the slot, inside what becomes the left piece:
/// the pieces are still the pieces, by their ids.
#[test]
fn an_earlier_hole_does_not_rename_the_pieces_of_a_later_split() {
    let part = |hole_first: bool| {
        let mut b = base();
        if hole_first {
            let tool = extrude_by(
                61,
                &sketch_as(60, &lifted(&[circle(70, [6.0, 5.0], 2.0)], H + 1.0)),
                [0.0, 0.0, -(H + 2.0)],
            );
            b = cut(62, &b, &tool);
        }
        cut(40, &b, &slot_tool(41, 50, 13.0, 17.0))
    };
    let (plain, drilled) = (part(false), part(true));
    assert_unique(&drilled);
    // the top's left piece (the one with the hole in it) and right piece
    for p in [
        [4.0, 2.0, H],
        [23.0, 5.0, H],
        [4.0, 2.0, 0.0],
        [23.0, 5.0, 0.0],
    ] {
        let r = reference(&plain, Kind::Face, face_at(&plain, p));
        assert_eq!(
            resolve(&r, &drilled),
            Verdict::Kept(face_at(&drilled, p)),
            "the piece at {p:?}"
        );
    }
}

/// A body fused with itself: the same elements twice over, one each.
#[test]
fn a_body_fused_with_itself_changes_no_id() {
    let a = base();
    let aa = fuse(22, &a, &a);
    assert_unique(&aa);
    let (mut x, mut y) = (aa.ids(), a.ids());
    x.sort();
    y.sort();
    assert_eq!(x, y);
}

/// A hole and a boss of one cylinder, end to end: a reference to the hole's
/// wall, once the hole is gone, is not the boss' wall, which is a cylinder
/// of the same radius on the same axis whose box touches.
#[test]
fn a_gone_hole_wall_is_not_found_on_a_boss_wall_of_the_same_cylinder() {
    let plate = |hole: bool| {
        let mut p = block(10, 30.0, 30.0, 5.0);
        if hole {
            let tool = extrude_by(
                31,
                &sketch_as(30, &lifted(&[circle(40, [15.0, 15.0], 4.0)], 6.0)),
                [0.0, 0.0, -4.0],
            );
            // a blind hole from the top, 4 deep: ends 1 mm above the bottom
            p = cut(32, &p, &tool);
        }
        // a boss of the same circle on the top face, coaxial with the hole
        let boss = extrude_by(
            51,
            &sketch_as(50, &lifted(&[circle(60, [15.0, 15.0], 4.0)], 5.0)),
            [0.0, 0.0, 3.0],
        );
        fuse(52, &p, &boss)
    };
    let (with, without) = (plate(true), plate(false));
    // the hole's wall: z in [1, 5], the boss' wall z in [5, 8], one cylinder
    let wall = face_at(&with, [19.0, 15.0, 3.0]);
    let r = reference(&with, Kind::Face, wall);
    assert_eq!(resolve(&r, &without), Verdict::Lost);
}

/// A slot filled exactly by a block makes the top one face again (a merge
/// of the two pieces and the filler's top). A reference taken to that face,
/// and the filler then taken out: the top is the two pieces again, and the
/// reference is followed back into them, not left to guess between them by
/// where it was.
#[test]
fn a_merged_face_is_followed_back_into_its_sources_when_an_edit_separates_them() {
    let open = slotted(13.0, 17.0);
    let filler = extrude(81, &sketch_as(80, &rectangle(90, [13.0, 0.0], 4.0, D)), H);
    let whole = fuse(82, &open, &filler);
    assert_eq!(whole.faces.len(), 6);
    let merged = reference(&whole, Kind::Face, face_at(&whole, [10.0, 5.0, H]));
    let (left, right) = (
        face_at(&open, [4.0, 5.0, H]),
        face_at(&open, [25.0, 5.0, H]),
    );
    match resolve(&merged, &open) {
        Verdict::Followed(mut v) => {
            v.sort();
            assert_eq!(v, vec![left.min(right), left.max(right)]);
        }
        other => panic!("the merged top is the two pieces again: {other:?}"),
    }
}
