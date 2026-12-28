//! Flexible sub-assemblies in the solver: a box with a lid used more than once,
//! what is loose in each use moving in the assembly by the sub-assembly's own
//! mates and limits.

use cad_core::assembly::{
    Analysis, Assembly, Bodies, Component, Constraint, Datum, Entity, Goal, InnerComponent, Joint,
    JointSide, Joints, Limits, LinkedPart, Mate, MateAlign, MateKind, MateRef, PartLink, Placement,
    Turning,
};
use cad_core::ids::ObjectName;
use glam::{DQuat, DVec3};

/// Where the hinge is on the box; the lid's origin is on it.
const HINGE: DVec3 = DVec3::new(0.0, 170.0, 80.0);

fn inner(name: &str, placement: Placement) -> InnerComponent {
    InnerComponent {
        name: name.into(),
        label: name.into(),
        instance: 1,
        part: PartLink::default(),
        placement,
        bodies: 1,
        sub: None,
        own_bodies: vec![],
        visible: true,
        hidden: vec![],
        suppressed: false,
        seed: None,
    }
}

fn mate(name: &str, kind: MateKind, first: &str, second: &str) -> Mate {
    Mate {
        name: name.into(),
        label: name.into(),
        kind,
        first: MateRef::datum(first, Datum::XAxis),
        second: MateRef::datum(second, Datum::XAxis),
        align: MateAlign::Aligned,
        value: None,
        flip: false,
        limits: None,
        align_axes: false,
        expression: None,
        suppressed: false,
        left_out: false,
        status: Default::default(),
    }
}

fn joint(mate: Mate, first: Entity, second: Entity) -> Joint {
    let side = |entity| JointSide {
        entity,
        within: vec![],
    };
    Joint {
        mate,
        first: side(first),
        second: side(second),
        relative: Placement::IDENTITY,
    }
}

fn line(origin: DVec3) -> Entity {
    Entity::Line {
        origin,
        direction: DVec3::X,
    }
}

fn plane(origin: DVec3, normal: DVec3) -> Entity {
    Entity::Plane { origin, normal }
}

/// The lid open by `degrees` on its box.
fn open(degrees: f64) -> Placement {
    Placement::new(
        DQuat::from_axis_angle(-DVec3::X, degrees.to_radians()),
        HINGE,
    )
}

/// A box and the lid hinged on it, within `limits` where it has any.
fn case(limits: Option<(Option<f64>, Option<f64>)>) -> (Vec<InnerComponent>, Joints) {
    let mut mates = vec![
        joint(
            mate("Hinge", MateKind::Coincident, "Lid", "Box"),
            line(DVec3::ZERO),
            line(HINGE),
        ),
        joint(
            mate("Ends", MateKind::Coincident, "Lid", "Box"),
            plane(DVec3::ZERO, DVec3::X),
            plane(HINGE, DVec3::X),
        ),
    ];
    if let Some((least, most)) = limits {
        let mut angle = mate("Opens", MateKind::Angle, "Lid", "Box");
        angle.limits = Some(Limits {
            least,
            most,
            about: Some(Turning {
                point: [0.0; 3],
                direction: [1.0, 0.0, 0.0],
            }),
            ..Limits::default()
        });
        mates.push(joint(
            angle,
            plane(DVec3::ZERO, DVec3::Z),
            plane(HINGE, DVec3::Z),
        ));
    }
    let joints = Joints {
        movers: vec!["Lid".into()],
        mates,
        ..Joints::default()
    };
    let inner = vec![inner("Box", Placement::IDENTITY), inner("Lid", open(35.0))];
    (inner, joints)
}

/// `a` with one more use of the sub-assembly, flexible, at `placement`.
fn add(a: &mut Assembly, name: &str, of: &(Vec<InnerComponent>, Joints), placement: Placement) {
    let part = PartLink {
        label: "Case".into(),
        uid: Some("case".into()),
        flexible: Some(name.into()),
        ..PartLink::default()
    };
    let linked = LinkedPart {
        moves: true,
        joints: Some(of.1.clone()),
        ..LinkedPart::default()
    };
    a.parts.insert(part.key(), linked);
    a.components.push(Component {
        name: name.into(),
        label: "Case".into(),
        part,
        placement,
        sub: Some(of.0.clone()),
        ..Component::default()
    });
}

/// Two uses, the first fixed and the second turned and free to go.
fn two(limits: Option<(Option<f64>, Option<f64>)>) -> Assembly {
    let mut a = Assembly {
        name: "Assembly".into(),
        ..Assembly::default()
    };
    let of = case(limits);
    add(&mut a, "A", &of, Placement::IDENTITY);
    a.components[0].fixed = true;
    let aside = Placement::new(DQuat::from_rotation_z(1.2), DVec3::new(900.0, 40.0, 7.0));
    add(&mut a, "B", &of, aside);
    a
}

fn path(names: &[&str]) -> Vec<ObjectName> {
    names.iter().map(|n| ObjectName::from(*n)).collect()
}

/// How far open the lid of each use is at `placements`, by where it is in its
/// use, and that it has not left its hinge.
fn lids(b: &Bodies, placements: &[Placement]) -> Vec<f64> {
    b.seats(placements)
        .map(|(_, _, at)| {
            assert!(at.translation().distance(HINGE) < 1e-6, "{at:?}");
            let up = at.vector(DVec3::Z);
            assert!(up.x.abs() < 1e-9, "{up}");
            up.y.atan2(up.z).to_degrees()
        })
        .collect()
}

#[track_caller]
fn near(got: &[f64], want: &[f64]) {
    let same = got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4);
    assert!(same && got.len() == want.len(), "{got:?}, not {want:?}");
}

/// The lid of the use at `whole` taken by its edge to where that is with it
/// open `degrees`.
fn pulled(
    b: &Bodies,
    from: &[Placement],
    lid: usize,
    whole: &Placement,
    to: f64,
) -> Vec<Placement> {
    let edge = DVec3::new(0.0, -170.0, 0.0);
    let at = whole.then(&open(to)).point(edge);
    let goal = Goal::Ray {
        point: edge,
        origin: at + whole.vector(DVec3::X) * 500.0,
        direction: whole.vector(-DVec3::X),
    };
    b.drive(from, &[], lid, goal)
}

#[test]
fn a_lid_dragged_in_one_use_stops_at_its_limits_and_moves_nothing_else() {
    let a = two(Some((Some(0.0), Some(90.0))));
    let b = a.bodies();
    near(&lids(&b, &b.placements), &[35.0, 35.0]);
    for (which, name) in ["A", "B"].into_iter().enumerate() {
        let lid = b.rider(which, &path(&["Lid"])).expect("it moves");
        let whole = a.placement_of(&name.into()).unwrap();
        let mut now = b.placements.clone();
        for (to, want) in [
            (60.0, 60.0),
            (88.0, 88.0),
            (130.0, 90.0),
            (20.0, 20.0),
            (-30.0, 0.0),
        ] {
            now = pulled(&b, &now, lid, &whole, to);
            let mut both = [35.0; 2];
            both[which] = want;
            near(&lids(&b, &now), &both);
            assert_eq!(now[..3], b.placements[..3], "the uses stay, free or not");
        }
        // and put where it is asked for, as a handle does
        let goal = Goal::Place(whole.then(&open(75.0)));
        let now = b.drive(&b.placements, &[], lid, goal);
        near(&[lids(&b, &now)[which]], &[75.0]);
    }
}

#[test]
fn a_use_dragged_takes_its_insides_along_as_they_are() {
    let b = two(Some((Some(0.0), Some(90.0)))).bodies();
    let to = Placement::new(DQuat::from_rotation_y(0.7), DVec3::new(10.0, 20.0, 900.0));
    let now = b.drive(&b.placements, &[], 1, Goal::Place(to));
    assert!(now[1].near(&to, 1e-7));
    near(&lids(&b, &now), &[35.0, 35.0]);
    assert_eq!(now[0], b.placements[0]);
}

/// With no limits it goes round as often as it is taken round.
#[test]
fn a_lid_with_no_limits_goes_round() {
    let a = two(None);
    let b = a.bodies();
    let lid = b.rider(0, &path(&["Lid"])).unwrap();
    let mut now = b.placements.clone();
    for k in 1..=24 {
        let to = 35.0 + 25.0 * f64::from(k);
        now = pulled(&b, &now, lid, &Placement::IDENTITY, to);
        let want = to - (to / 360.0).round() * 360.0;
        near(&lids(&b, &now)[..1], &[want]);
    }
}

/// A mate of the assembly's own on a lid: with the use fixed the lid goes to
/// it; one free to go goes whole, its lid as it was.
#[test]
fn a_mate_on_a_part_inside_is_solved_with_the_sub_assemblys() {
    let mut a = two(Some((Some(0.0), Some(90.0))));
    a.components.push(Component {
        name: "Wall".into(),
        fixed: true,
        placement: Placement::IDENTITY,
        ..Component::default()
    });
    let b = a.bodies();
    let lean = open(70.0).vector(DVec3::Z);
    let on = |component: &str| -> Constraint {
        let mut m = mate("Own", MateKind::Parallel, component, "Wall");
        m.first = MateRef::new(component, "Face1");
        m.second = MateRef::new("Wall", "Face1");
        let lid = path(&["Lid"]);
        b.constraint_of(
            &a,
            &m,
            (&plane(DVec3::ZERO, DVec3::Z), &lid),
            (&plane(DVec3::ZERO, lean), &[]),
            Placement::IDENTITY,
        )
        .unwrap()
    };
    let own = vec![on("A"), on("B")];
    let (solved, analysis) = b.solve_and_analyse(&own, None);
    assert!(solved.converged && analysis.conflicting.is_empty());
    let now = lids(&b, &solved.placements);
    near(&now, &[70.0, 35.0]);
    assert_eq!(solved.placements[0], a.components[0].placement);
    assert!(!solved.placements[1].near(&a.components[1].placement, 1e-3));

    // out of the lid's reach: the assembly's mate is the one that does not hold
    let beyond = b
        .constraint_of(
            &a,
            &{
                let mut m = mate("Beyond", MateKind::Angle, "A", "Wall");
                m.value = Some(90.0);
                m
            },
            (&line(DVec3::ZERO), &path(&["Lid"])),
            (&line(DVec3::ZERO), &[]),
            Placement::IDENTITY,
        )
        .unwrap();
    let (_, analysis) = b.solve_and_analyse(&[beyond], None);
    assert_eq!(analysis.conflicting, [0]);
}

/// Limits that moved past where a lid is take it to their nearer end; a lone
/// minimum above it is that end, and not a turn on.
#[test]
fn limits_that_move_take_a_lid_to_the_nearer_end() {
    let ends = [
        ((Some(0.0), Some(20.0)), [20.0, 20.0]),
        ((Some(50.0), Some(90.0)), [50.0, 50.0]),
        ((Some(100.0), None), [100.0, 100.0]),
    ];
    for (limits, want) in ends {
        let b = two(Some(limits)).bodies();
        let now = b.into_limits(&[], |_| Some(35.0)).expect("it is past them");
        near(&lids(&b, &now), &want);
        assert_eq!(now[..3], b.placements[..3], "no use turns to meet its lid");
    }
    let b = two(Some((Some(0.0), Some(90.0)))).bodies();
    assert!(b.into_limits(&[], |_| Some(35.0)).is_none());
}

/// A flexible sub-assembly in one: its lid moves by the way down to it. In a
/// rigid one it does not.
#[test]
fn what_moves_two_levels_down_is_found_by_its_way() {
    let (sub, joints) = case(Some((Some(0.0), Some(90.0))));
    let seat = Placement::new(DQuat::from_rotation_x(0.4), DVec3::new(5.0, 6.0, 7.0));
    let mut within = inner("Case", seat);
    within.sub = Some(sub);
    let outer = Joints {
        inside: [("Case".into(), joints)].into(),
        ..Joints::default()
    };
    let mut a = Assembly::default();
    add(
        &mut a,
        "Outer",
        &(vec![within.clone()], outer),
        Placement::IDENTITY,
    );
    let b = a.bodies();
    let way = path(&["Case", "Lid"]);
    let lid = b.rider(0, &way).expect("it moves");
    assert_eq!(b.riders.len(), 1);
    assert_eq!(b.held_by(0, &way), way);
    assert!(b.held_by(0, &way[..1]).is_empty(), "the case is firm there");
    let now = pulled(&b, &b.placements, lid, &seat, 130.0);
    near(&lids(&b, &now), &[90.0]);

    let mut a = Assembly::default();
    add(
        &mut a,
        "Outer",
        &(vec![within], Joints::default()),
        Placement::IDENTITY,
    );
    let b = a.bodies();
    assert!(b.riders.is_empty());
    assert!(b.held_by(0, &way).is_empty());
}

/// A part its own mates hold firm is not taken by itself: the use is.
#[test]
fn a_drag_of_a_part_held_firm_takes_the_use() {
    let (sub, mut joints) = case(None);
    joints.mates.push(joint(
        mate("Shut", MateKind::Lock, "Lid", "Box"),
        Entity::Whole,
        Entity::Whole,
    ));
    joints.mates[2].relative = sub[1].placement.inverse();
    let mut a = Assembly::default();
    add(&mut a, "A", &(sub, joints), Placement::IDENTITY);
    let b = a.bodies();
    let lid = path(&["Lid"]);
    assert!(b.rider(0, &lid).is_some());
    assert!(b.held_by(0, &lid).is_empty());
    assert_eq!(two(None).bodies().held_by(0, &lid), lid);
}

/// A pattern's copy of a component inside goes by its original.
#[test]
fn a_copy_inside_stands_to_its_original_as_it_did() {
    let (mut sub, _) = case(None);
    let step = Placement::translated(DVec3::X * 300.0);
    let mut copy = inner("Lid001", step.then(&open(35.0)));
    copy.seed = Some("Lid".into());
    sub.push(copy);
    cad_core::assembly::put_inner(&mut sub, &path(&["Lid"]), open(80.0));
    assert!(sub[1].placement.near(&open(80.0), 1e-6));
    assert!(sub[2].placement.near(&step.then(&open(80.0)), 1e-6));
}

/// What an assembly says of itself as a sub-assembly, from the freedom its
/// analysis found.
#[test]
fn an_assembly_says_whether_anything_in_it_moves() {
    let of = |fixed: &[bool], constraints: &[Constraint]| {
        let components = fixed
            .iter()
            .enumerate()
            .map(|(k, fixed)| Component {
                name: ObjectName(format!("C{k}")),
                fixed: *fixed,
                ..Component::default()
            })
            .collect();
        let a = Assembly {
            components,
            ..Assembly::default()
        };
        let analysis: Analysis = a.bodies().analyse(constraints);
        let loose = a.loose(&analysis);
        (loose.moves, loose.base)
    };
    let held = |kind: MateKind, a: Entity, b: Entity, first: usize, second: usize| Constraint {
        first,
        second,
        equations: cad_core::assembly::equations(kind, &a, &b, &Default::default()).unwrap(),
        ..Constraint::default()
    };
    let lock = || held(MateKind::Lock, Entity::Whole, Entity::Whole, 0, 1);
    let axes = || {
        held(
            MateKind::Coincident,
            line(DVec3::ZERO),
            line(DVec3::ZERO),
            0,
            1,
        )
    };
    let ends = |a: usize, b: usize| {
        let x = plane(DVec3::ZERO, DVec3::X);
        held(MateKind::Coincident, x, x, a, b)
    };
    // locked together, on something fixed and not
    assert_eq!(of(&[true, false], &[lock()]), (false, None));
    assert_eq!(of(&[false, false], &[lock()]), (false, Some(0)));
    // a hinge
    assert_eq!(of(&[true, false], &[axes(), ends(0, 1)]), (true, None));
    assert_eq!(of(&[false, false], &[axes(), ends(0, 1)]), (true, Some(0)));
    // and one held twice over, which its definition alone would say is over
    let twice = [axes(), axes(), ends(0, 1), ends(1, 0)];
    assert_eq!(of(&[true, false], &twice), (true, None));
    // one part, and none
    assert_eq!(of(&[false], &[]), (false, Some(0)));
    assert_eq!(of(&[true], &[]), (false, None));
    assert!(!of(&[], &[]).0);
}

/// Where no use is flexible the solver has what it had, and a use says nothing
/// of it in the file.
#[test]
fn an_assembly_with_nothing_flexible_is_as_it_was() {
    let mut a = two(Some((Some(0.0), Some(90.0))));
    for c in &mut a.components {
        c.part.flexible = None;
    }
    let b = a.bodies();
    assert!(b.riders.is_empty() && b.joints.is_empty());
    assert_eq!((b.placements, b.fixed), a.solver_bodies());
    let link = &a.components[0].part;
    assert_eq!(link.key(), link.shared_key());
    let kept = serde_json::to_value(link).unwrap();
    assert!(kept.get("flexible").is_none(), "{kept}");
    let back: PartLink = serde_json::from_value(kept).unwrap();
    assert_eq!(&back, link);
}
