//! Which piece of a cut body is which, as the cut moves across it: each keeps
//! its id, so what a later feature, a name or a material was given to it stays
//! on that side. The bodies cut have notches, holes and bosses the cut moves
//! past, whose faces go from one piece to the other.

mod common;

use cad_features::{
    Bodies, Built, Cut, CutMode, DeleteBody, Extrude, Feature, Library, Operation, Pick, Plane,
};
use cad_model::{Model, ObjectId, Results, rebuild};
use common::*;
use rayon::prelude::*;

/// Where the cut goes: in both ends, between and either side of the features.
const ACROSS: [f64; 7] = [8.0, 20.0, 45.0, 52.0, 70.0, 80.0, 85.0];

type Outline = fn() -> Vec<Geo>;

fn plain() -> Vec<Geo> {
    rect(0.0, 0.0, 100.0, 40.0)
}

fn notched() -> Vec<Geo> {
    polygon(&[
        [0.0, 0.0],
        [30.0, 0.0],
        [30.0, 10.0],
        [40.0, 10.0],
        [40.0, 0.0],
        [60.0, 0.0],
        [60.0, 15.0],
        [65.0, 15.0],
        [65.0, 0.0],
        [100.0, 0.0],
        [100.0, 40.0],
        [0.0, 40.0],
    ])
}

fn holed() -> Vec<Geo> {
    let mut g = plain();
    g.push(circle([35.0, 20.0], 5.0));
    g.push(circle([60.0, 20.0], 4.0));
    g
}

/// A part: its last feature the cut.
struct Part {
    model: Model<Feature>,
    /// The body cut.
    body: ObjectId,
    cut: ObjectId,
}

fn add(m: &mut Model<Feature>, f: Feature) -> ObjectId {
    let id = m.add("Feature", "", f, Some(m.doc.order().len()));
    m.set_tip(Some(id));
    id
}

fn sketch(m: &mut Model<Feature>, plane: Plane, geos: Vec<Geo>) -> ObjectId {
    add(m, Feature::Sketch(sketch_on(plane, geos)))
}

/// Cuts body `.1` of a part whose last feature is `.2` at `x`.
type By = fn(&mut Model<Feature>, ObjectId, ObjectId, f64) -> ObjectId;

fn cut_with(m: &mut Model<Feature>, body: ObjectId, last: ObjectId, tool: Pick) -> ObjectId {
    add(
        m,
        Feature::Cut(Cut {
            bases: vec![last],
            mode: CutMode::Standard,
            tool: Some(tool),
            bodies: vec![body],
            delete: vec![],
            deleted: vec![],
            along: None,
        }),
    )
}

fn plane(m: &mut Model<Feature>, body: ObjectId, last: ObjectId, x: f64) -> ObjectId {
    let tool = Pick::Plane {
        origin: [x, 0.0, 0.0],
        normal: [1.0, 0.0, 0.0],
    };
    cut_with(m, body, last, tool)
}

/// Three lines that run on, not all drawn the one way.
fn bent_line(m: &mut Model<Feature>, body: ObjectId, last: ObjectId, x: f64) -> ObjectId {
    let geos = vec![
        line([x, 12.0], [x, -10.0]),
        line([x, 12.0], [x + 3.0, 20.0]),
        line([x + 3.0, 50.0], [x + 3.0, 20.0]),
    ];
    let sketch = sketch(m, XY, geos);
    cut_with(m, body, last, Pick::Sketch { sketch })
}

fn two_lines(m: &mut Model<Feature>, body: ObjectId, last: ObjectId, x: f64) -> ObjectId {
    let of = |x: f64| line([x, -10.0], [x, 50.0]);
    let sketch = sketch(m, XY, vec![of(x + 9.0), of(x)]);
    cut_with(m, body, last, Pick::Sketch { sketch })
}

/// A curved surface body.
fn surface(m: &mut Model<Feature>, body: ObjectId, last: ObjectId, x: f64) -> ObjectId {
    let a = (45.0f64).atan2(60.0);
    let s = sketch(m, at(-20.0), vec![arc([x - 60.0, 20.0], 60.0, -a, a)]);
    let tool = add(
        m,
        Feature::Extrude(Extrude {
            surface: true,
            bases: vec![last],
            ..Extrude::blind(s, 60.0)
        }),
    );
    cut_with(m, body, tool, Pick::Body { body: tool })
}

/// A slot right across, extruded.
fn slot(m: &mut Model<Feature>, _: ObjectId, last: ObjectId, x: f64) -> ObjectId {
    let s = sketch(m, at(-20.0), rect(x, -10.0, 2.0, 80.0));
    add(
        m,
        Feature::Extrude(Extrude {
            bases: vec![last],
            operation: Operation::Cut,
            ..Extrude::blind(s, 100.0)
        }),
    )
}

/// `first` ids are used up before the part, so its faces' ids, which are
/// hashes, come in another order in each.
fn part(first: usize, outline: Outline, bosses: bool, sheet: bool, by: By, x: f64) -> Part {
    let mut m: Model<Feature> = Model::new();
    m.begin("Part").unwrap();
    for _ in 0..first {
        sketch(&mut m, XY, vec![]);
    }
    let s = sketch(&mut m, XY, outline());
    let body = add(
        &mut m,
        Feature::Extrude(Extrude {
            surface: sheet,
            ..Extrude::blind(s, 10.0)
        }),
    );
    let mut last = body;
    for x in [25.0, 60.0].into_iter().filter(|_| bosses) {
        let s = sketch(&mut m, at(10.0), rect(x, 10.0, 6.0, 10.0));
        last = add(
            &mut m,
            Feature::Extrude(Extrude {
                bases: vec![last],
                operation: Operation::Add,
                ..Extrude::blind(s, 5.0)
            }),
        );
    }
    let cut = by(&mut m, body, last, x);
    m.commit().unwrap();
    Part {
        model: m,
        body,
        cut,
    }
}

fn built(p: &Part, of: ObjectId) -> Bodies {
    let mut results = Results::default();
    let report = rebuild(&p.model.doc, &Library::default(), &mut results, &|| false);
    assert!(report.failed.is_empty(), "{report:?}");
    results.ok(of).unwrap().bodies().unwrap().clone()
}

/// The pieces of the body cut, from the left: each one's id.
fn from_the_left(p: &Part) -> Vec<ObjectId> {
    let bodies = built(p, p.cut);
    let ours = bodies
        .iter()
        .filter(|b| b.id == p.body || b.from == Some(p.body));
    let mut out: Vec<(f64, ObjectId)> = ours
        .map(|b| {
            let (lo, hi) = bounds(&Bodies(vec![b.clone()]));
            (lo[0] + hi[0], b.id)
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|(_, id)| id).collect()
}

/// Every outline cut every way, at each place across it: the same ids, from the
/// left, at them all.
fn holds(cuts: &[(&str, By)], outlines: &[(&str, Outline, bool)], sheet: bool) {
    let mut all = vec![];
    for o in outlines {
        for c in cuts {
            all.extend((0..5usize).map(|first| (*o, *c, first)));
        }
    }
    let swapped: Vec<String> = all
        .par_iter()
        .filter_map(|((on, outline, bosses), (name, by), first)| {
            let at = |x: &f64| from_the_left(&part(*first, *outline, *bosses, sheet, *by, *x));
            let ids: Vec<Vec<ObjectId>> = ACROSS.iter().map(at).collect();
            assert!(ids[0].len() > 1, "{name}, {on}: cut in pieces");
            let same = ids.iter().all(|i| *i == ids[0]);
            (!same).then(|| format!("{name}, {on}, {first} before it: {ids:?}"))
        })
        .collect();
    assert!(swapped.is_empty(), "{}", swapped.join("\n"));
}

const SOLIDS: [(&str, Outline, bool); 4] = [
    ("plain", plain, false),
    ("notched", notched, false),
    ("holed", holed, false),
    ("with bosses", plain, true),
];

#[test]
fn a_cuts_pieces_keep_their_ids_wherever_it_moves_to() {
    let cuts: [(&str, By); 4] = [
        ("a plane", plane),
        ("a bent line", bent_line),
        ("two lines", two_lines),
        ("a surface", surface),
    ];
    holds(&cuts, &SOLIDS, false);
    holds(&cuts, &SOLIDS[..2], true);
}

#[test]
fn a_body_a_slot_parts_keeps_which_piece_is_which() {
    holds(&[("a slot", slot)], &SOLIDS, false);
}

/// The Cut of `p`, changed by `f`.
fn change(p: &mut Part, f: impl FnOnce(&mut Cut)) {
    p.model.begin("Change").unwrap();
    p.model
        .set(p.cut, |o| {
            let Feature::Cut(c) = &mut o.data else {
                panic!("a Cut");
            };
            f(c);
        })
        .unwrap();
    p.model.commit().unwrap();
}

fn move_to(p: &mut Part, x: f64) {
    change(p, |c| {
        c.tool = Some(Pick::Plane {
            origin: [x, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        });
    });
}

/// The one body left lies right of the cut at `x`.
fn only_the_right_is_left(p: &Part, of: ObjectId, x: f64) {
    let bodies = built(p, of);
    assert_eq!(bodies.len(), 1);
    let (lo, hi) = bounds(&bodies);
    assert!(
        close(lo[0], x, 1e-6) && close(hi[0], 100.0, 1e-6),
        "{lo:?} {hi:?} at {x}"
    );
}

#[test]
fn a_delete_body_takes_the_same_side_wherever_the_cut_moves_to() {
    for first in 0..6 {
        let mut p = part(first, notched, false, false, plane, 20.0);
        let left = from_the_left(&p)[0];
        p.model.begin("Delete").unwrap();
        let delete = add(
            &mut p.model,
            Feature::DeleteBody(DeleteBody {
                bases: vec![p.cut],
                bodies: vec![left],
                labels: vec![],
            }),
        );
        p.model.commit().unwrap();
        for x in ACROSS {
            move_to(&mut p, x);
            only_the_right_is_left(&p, delete, x);
        }
    }
}

#[test]
fn a_cuts_deleted_piece_stays_the_one_clicked() {
    for first in 0..6 {
        let mut p = part(first, notched, false, false, plane, 70.0);
        // clicked on the left piece, at a place the right one holds once the
        // cut is at 8, with the notches the left one had
        let on = [[15.0, 20.0, 10.0]];
        let mut results = Results::default();
        rebuild(&p.model.doc, &Library::default(), &mut results, &|| false);
        let Some(Built::Solid {
            pieces: Some(made), ..
        }) = results.ok(p.cut).map(|b| &**b)
        else {
            panic!("a Cut has its pieces");
        };
        let Feature::Cut(was) = &p.model.doc.get(p.cut).unwrap().data else {
            panic!("a Cut");
        };
        let marks = made.marks(was, &on);
        change(&mut p, |c| (c.delete, c.deleted) = (on.to_vec(), marks));
        for x in ACROSS {
            move_to(&mut p, x);
            only_the_right_is_left(&p, p.cut, x);
        }
    }
}

/// Lines at 20 and 70, then a third at 85: the pieces it does not cut, and the
/// one it takes a piece off, are the bodies they were.
#[test]
fn one_more_line_leaves_the_other_pieces_ids() {
    let at = |xs: &[f64]| {
        let mut p = part(0, notched, false, false, two_lines, 20.0);
        let lines = xs.iter().map(|x| line([*x, -10.0], [*x, 50.0])).collect();
        let Feature::Cut(c) = &p.model.doc.get(p.cut).unwrap().data else {
            panic!("a Cut");
        };
        let sketch = c.tool.as_ref().unwrap().links().unwrap();
        p.model.begin("Lines").unwrap();
        let of = Feature::Sketch(sketch_on(XY, lines));
        p.model.set(sketch, |o| o.data = of).unwrap();
        p.model.commit().unwrap();
        from_the_left(&p)
    };
    let (two, three) = (at(&[20.0, 70.0]), at(&[20.0, 70.0, 85.0]));
    assert_eq!((two.len(), three.len()), (3, 4));
    assert_eq!(two[..], three[..3]);
}

/// Two prongs, one notched on the inside: a plane across them cuts them both
/// off, on the one side of it, and moves up past the notch.
#[test]
fn prongs_cut_off_together_keep_which_is_which() {
    fn fork() -> Vec<Geo> {
        polygon(&[
            [0.0, 0.0],
            [60.0, 0.0],
            [60.0, 100.0],
            [40.0, 100.0],
            [40.0, 60.0],
            [45.0, 60.0],
            [45.0, 50.0],
            [40.0, 50.0],
            [40.0, 10.0],
            [20.0, 10.0],
            [20.0, 95.0],
            [0.0, 95.0],
        ])
    }
    fn across(m: &mut Model<Feature>, body: ObjectId, last: ObjectId, y: f64) -> ObjectId {
        let tool = Pick::Plane {
            origin: [0.0, y, 0.0],
            normal: [0.0, 1.0, 0.0],
        };
        cut_with(m, body, last, tool)
    }
    for first in 0..24 {
        let at = |y: f64| from_the_left(&part(first, fork, false, false, across, y));
        let ids = at(20.0);
        assert_eq!(ids.len(), 3);
        for y in [40.0, 55.0, 70.0, 90.0] {
            assert_eq!(at(y), ids, "{first} before it, cut at {y}");
        }
    }
}
