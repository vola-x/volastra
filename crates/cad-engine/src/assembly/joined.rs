//! Joints made of mates.
//!
//! A joint holds two components by a frame on each: what the one may still do
//! is said along and about the z of the other's. Here components are held by
//! mates between faces, edges, planes and axes, so a joint is made of the
//! mates a user would put on what its two frames lie on ([`Bench::mates_for`]):
//! an axis on an axis, a face on a face.
//!
//! A joint is made exactly or not at all. Its mates must hold where the
//! components already are, and leave just what the joint leaves: as many ways
//! to move, and those ways ([`Bench::holds`]). All the joints together are then
//! solved, and one that moves a component or goes against the others is taken
//! out again ([`join`]).
//!
//! How far a joint lets its second frame go ([`Within`]) is a limited Distance
//! or Angle beside those mates. Its two sides are planes a joint's own numbers
//! can be read between where there are such, so a joint that turns from -20° to
//! 90° has a mate that says so ([`limits_for`]).

use super::*;
use asm::{Constraint, MateParams};
use glam::DVec3;

/// How far a frame may be from the face or edge it was put on, mm: a
/// part built again is its original to a thousandth ([`crate::fcstd`]).
const NEAR: f64 = 1e-3;

/// How far two directions may be from parallel or square, radians: a
/// thousandth over the length of an arm.
const LEVEL: f64 = 1e-5;

/// The furthest any point of a component may go when the mates are first
/// solved, mm. A joint another program solved is met there to about a
/// millionth, and here to a millionth of that, so the components settle by a
/// hair once: this is a tenth of what the parts themselves may differ by, and
/// well under what can be made or measured.
pub(crate) const SETTLE: f64 = 1e-4;

/// The most sets of mates tried for one joint.
const MOST_TRIED: usize = 400;

/// What a joint leaves free.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Joint {
    /// Nothing.
    Fixed,
    /// A turn about the axis.
    Revolute,
    /// A turn about the axis and a slide along it.
    Cylindrical,
    /// A slide along the axis.
    Slider,
    /// Every turn about the point.
    Ball,
    /// The two axes parallel, square or at an angle (degrees), nothing else held.
    Parallel,
    Perpendicular,
    Angle(f64),
    /// What the two frames were put on, so far apart, mm.
    Distance(f64),
}

/// The least and the most of something, each where it has one.
pub(crate) type Ends = [Option<f64>; 2];

/// How far a joint lets its second frame go, seen from its first.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Within {
    /// Along z, mm.
    pub slide: Ends,
    /// Round z, degrees.
    pub turn: Ends,
}

/// A joint asked for.
#[derive(Clone, Debug)]
pub(crate) struct Ask {
    pub joint: Joint,
    pub first: Frame,
    pub second: Frame,
    pub within: Within,
}

/// One side of a joint.
#[derive(Clone, Debug)]
pub(crate) struct Frame {
    pub component: ObjectName,
    /// Where it is, in the component.
    pub at: Placement,
    /// The kind of element it was put on (none: a plane or a frame of the
    /// component's own), and where it was before it was moved from it.
    pub on: (Option<Kind>, Placement),
}

/// Why a joint is not made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Miss {
    /// The components are not where it would hold them: how far apart its two
    /// frames are, mm, and how far their axes are turned, degrees.
    Apart(f64, f64),
    /// Nothing its frames lie on can be mated so; how far apart they are, as
    /// [`Miss::Apart`] has it.
    Nothing(f64, f64),
    /// The components are further than it lets them go.
    Past,
    /// No limited mate says how far it lets them go.
    Limits,
    /// It goes against the other joints, or moves a component.
    Against,
}

/// A mate not made yet: its two sides, what they are in their components, and
/// its numbers.
#[derive(Clone, Debug)]
struct Spec {
    kind: MateKind,
    sides: [MateRef; 2],
    entities: [Entity; 2],
    align: MateAlign,
    value: Option<f64>,
    flip: bool,
    relative: Option<Placement>,
    limits: Option<asm::Limits>,
}

impl Spec {
    fn constraint(&self, first: usize, second: usize) -> Option<Constraint> {
        let params = MateParams {
            value: self.value.unwrap_or(0.0),
            flip: self.flip,
            relative: self.relative.unwrap_or_default(),
            align: self.kind.has_alignment().then_some(self.align),
            align_axes: false,
        };
        let [a, b] = &self.entities;
        let (equations, limit) = match &self.limits {
            Some(l) => asm::limited(self.kind, a, b, &params, l).ok()?,
            None => (asm::equations(self.kind, a, b, &params).ok()?, None),
        };
        Some(Constraint {
            first,
            second,
            equations,
            limit,
            ..Default::default()
        })
    }
}

/// Something of a component a mate takes.
#[derive(Clone, Debug)]
struct Item {
    side: MateRef,
    entity: Entity,
    /// The kind of element; none for a plane, an axis or the origin of the
    /// component itself.
    kind: Option<Kind>,
    /// About where it is.
    middle: DVec3,
}

/// The faces and edges of each part, as mates take them.
struct Bench {
    items: BTreeMap<String, Arc<Vec<Item>>>,
}

fn v(p: [f64; 3]) -> DVec3 {
    DVec3::from_array(p)
}

/// Everything of `held` with an axis, a plane or a point, by what its bodies'
/// descriptions say: nothing is asked of the shapes, which a big part has
/// thousands of faces for.
fn items_of(held: Option<&Published>) -> Vec<Item> {
    let none = ObjectName::default();
    let mut out: Vec<Item> = Datum::ALL
        .into_iter()
        .map(|d| Item {
            side: MateRef::datum("", d),
            entity: d.entity(),
            kind: None,
            middle: DVec3::ZERO,
        })
        .collect();
    let (mut faces, mut edges, mut points) = (0, 0, 0);
    let mut put = |kind: Kind, word: &str, index: u32, entity: Entity, middle: DVec3| {
        out.push(Item {
            side: MateRef {
                component: none.clone(),
                element: ElementName(format!("{word}{index}")),
                datum: None,
            },
            entity,
            kind: Some(kind),
            middle,
        });
    };
    for b in held.iter().flat_map(|p| &p.bodies) {
        let t = &b.shape.topology;
        for f in &t.faces {
            faces += 1;
            let (on, along) = (v(f.location), v(f.direction));
            let entity = match f.surface {
                0 => Entity::Plane {
                    origin: on,
                    normal: along,
                },
                1 => Entity::Cylinder {
                    origin: on,
                    axis: along,
                    radius: f.radius,
                },
                2 | 4 => Entity::Turned {
                    origin: on,
                    axis: along,
                    cone: None,
                },
                3 => Entity::Sphere {
                    centre: on,
                    radius: f.radius,
                },
                _ => continue,
            };
            put(Kind::Face, "Face", faces, entity, v(f.centre));
        }
        for e in &t.edges {
            edges += 1;
            let (from, to) = (v(e.start), v(e.end));
            let entity = match e.curve {
                0 if (to - from).length() > 1e-9 => Entity::Line {
                    origin: from,
                    direction: (to - from).normalize(),
                },
                1 => Entity::Circle {
                    centre: v(e.location),
                    normal: v(e.direction),
                    radius: e.radius,
                },
                _ => continue,
            };
            let middle = match entity {
                Entity::Circle { centre, .. } => centre,
                _ => (from + to) / 2.0,
            };
            put(Kind::Edge, "Edge", edges, entity, middle);
        }
        for p in &t.vertices {
            points += 1;
            put(
                Kind::Vertex,
                "Vertex",
                points,
                Entity::Point { at: v(*p) },
                v(*p),
            );
        }
    }
    out
}

/// A line through a point.
#[derive(Clone, Copy)]
struct Ray {
    at: DVec3,
    along: DVec3,
}

impl Ray {
    fn of(p: &Placement) -> Ray {
        Ray {
            at: p.translation(),
            along: p.vector(DVec3::Z),
        }
    }

    fn parallel(&self, d: DVec3) -> bool {
        self.along.cross(d).length() <= LEVEL
    }

    fn off(&self, p: DVec3) -> f64 {
        (p - self.at).cross(self.along).length()
    }
}

impl Item {
    fn owned(&self, by: &ObjectName) -> MateRef {
        MateRef {
            component: by.clone(),
            ..self.side.clone()
        }
    }

    /// The line it is round, or is.
    fn axis(&self) -> Option<Ray> {
        let (at, along) = match self.entity {
            Entity::Cylinder { origin, axis, .. } | Entity::Turned { origin, axis, .. } => {
                (origin, axis)
            }
            Entity::Circle { centre, normal, .. } => (centre, normal),
            Entity::Line { origin, direction } => (origin, direction),
            _ => return None,
        };
        Some(Ray { at, along })
    }

    /// The point it is, or is round.
    fn point(&self) -> Option<DVec3> {
        match self.entity {
            Entity::Point { at } => Some(at),
            Entity::Sphere { centre, .. } | Entity::Circle { centre, .. } => Some(centre),
            _ => None,
        }
    }

    fn plane(&self) -> Option<Ray> {
        match self.entity {
            Entity::Plane { origin, normal } => Some(Ray {
                at: origin,
                along: normal,
            }),
            _ => None,
        }
    }
}

/// The first few of `from` that `wanted` gives a rank, the lowest first.
fn first_few(from: &[Item], few: usize, wanted: impl Fn(&Item) -> Option<(u8, f64)>) -> Vec<&Item> {
    let mut out: Vec<((u8, f64), &Item)> =
        from.iter().filter_map(|i| Some((wanted(i)?, i))).collect();
    out.sort_by(|a, b| a.0.0.cmp(&b.0.0).then(a.0.1.total_cmp(&b.0.1)));
    out.truncate(few);
    out.into_iter().map(|(_, i)| i).collect()
}

impl Bench {
    fn of(d: &Doc) -> Bench {
        let st = state(d);
        let items = components(d)
            .map(|(_, c)| c.part.key())
            .collect::<BTreeSet<_>>()
            .into_par_iter()
            .map(|key| {
                let items = items_of(st.parts.get(&key).map(|p| &**p));
                (key, Arc::new(items))
            })
            .collect();
        Bench { items }
    }

    fn of_component(&self, a: &Assembly, name: &ObjectName) -> Arc<Vec<Item>> {
        a.component(name)
            .and_then(|c| self.items.get(&c.part.key()))
            .cloned()
            // the assembly itself: its planes, axes and origin
            .unwrap_or_else(|| Arc::new(items_of(None)))
    }

    /// The mates that hold `first` to `second` as `joint` does, each at its
    /// place now.
    fn mates_for(&self, a: &Assembly, ask: &Ask) -> Result<Vec<Spec>, Miss> {
        let Ask {
            joint,
            first,
            second,
            within,
        } = ask;
        let joint = *joint;
        let places = [first, second].map(|f| a.placement_of(&f.component).unwrap_or_default());
        let world = [places[0].then(&first.at), places[1].then(&second.at)];
        let off = world[0].translation().distance(world[1].translation());
        let along = [0, 1].map(|k| Ray::of(&world[k]).along);
        let turned = along[0].angle_between(along[1]).to_degrees();
        if !met(joint, &world[0], &world[1]) {
            return Err(Miss::Apart(off, turned));
        }
        if joint == Joint::Fixed {
            let whole = |f: &Frame| MateRef::new(f.component.as_str(), "");
            return Ok(vec![Spec {
                kind: MateKind::Lock,
                sides: [whole(first), whole(second)],
                entities: [Entity::Whole, Entity::Whole],
                align: MateAlign::Aligned,
                value: None,
                flip: false,
                relative: Some(places[0].inverse().then(&places[1])),
                limits: None,
            }]);
        }
        let lists = [first, second].map(|f| self.of_component(a, &f.component));
        let sides = [
            Pick {
                frame: first,
                items: &lists[0],
                place: places[0],
            },
            Pick {
                frame: second,
                items: &lists[1],
                place: places[1],
            },
        ];
        let sets = sides_of(joint, &sides);
        // a distance is met or not by what it is between, not by its frames
        let elsewhere = matches!(joint, Joint::Distance(_))
            && sets.iter().flatten().any(|s| s.constraint(0, 1).is_some());
        for mut specs in sets.into_iter().take(MOST_TRIED) {
            if holds(joint, &specs, &places, &world[0]) {
                specs.extend(limits_for(within, &sides, &world)?);
                return Ok(specs);
            }
        }
        Err(if elsewhere {
            Miss::Apart(off, turned)
        } else {
            Miss::Nothing(off, turned)
        })
    }
}

/// One side of a joint while its mates are looked for.
struct Pick<'a> {
    frame: &'a Frame,
    items: &'a [Item],
    place: Placement,
}

impl<'a> Pick<'a> {
    fn ray(&self) -> Ray {
        Ray::of(&self.frame.at)
    }

    /// Where the frame was put, before it was moved from there.
    fn root(&self) -> DVec3 {
        self.frame.on.1.translation()
    }

    /// Nothing for an item of the kind picked, a little for one of the other
    /// kinds, more for the component's own planes and axes.
    fn kind_rank(&self, i: &Item) -> u8 {
        match (i.kind, self.frame.on) {
            (k, on) if k == on.0 => 0,
            (Some(_), _) => 1,
            (None, _) => 2,
        }
    }

    /// What is round the frame's axis, or on it.
    fn axes(&self) -> Vec<&'a Item> {
        let (ray, root) = (self.ray(), self.root());
        first_few(self.items, 6, |i| {
            let x = i.axis()?;
            (ray.parallel(x.along) && x.off(ray.at) <= NEAR).then(|| {
                // an edge or a face round it is what a user would pick
                let straight = matches!(i.entity, Entity::Line { .. }) && i.kind.is_some();
                let rank = self.kind_rank(i) + 3 * u8::from(straight);
                (rank, i.middle.distance(root))
            })
        })
    }

    /// The planes square to the frame's axis, the nearest to it first.
    fn across(&self) -> Vec<&'a Item> {
        let (ray, root) = (self.ray(), self.root());
        first_few(self.items, 8, |i| {
            let p = i.plane()?;
            ray.parallel(p.along).then(|| {
                let from = (p.at - ray.at).dot(ray.along).abs();
                (
                    self.kind_rank(i) / 2 * 2,
                    from + 1e-3 * i.middle.distance(root),
                )
            })
        })
    }

    /// The circles square to the frame's axis: what stands in for a plane on a
    /// part that has none that way.
    fn rims(&self) -> Vec<&'a Item> {
        let (ray, root) = (self.ray(), self.root());
        first_few(self.items, 3, |i| {
            let Entity::Circle { centre, normal, .. } = i.entity else {
                return None;
            };
            ray.parallel(normal).then(|| (0, centre.distance(root)))
        })
    }

    /// The planes the frame's axis runs along: of each way they face, the
    /// nearest.
    fn beside(&self) -> Vec<&'a Item> {
        let (ray, root) = (self.ray(), self.root());
        let all = first_few(self.items, 400, |i| {
            let p = i.plane()?;
            (p.along.dot(ray.along).abs() <= LEVEL).then(|| {
                let from = (p.at - root).dot(p.along).abs();
                (
                    self.kind_rank(i) / 2 * 2,
                    from + 1e-3 * i.middle.distance(root),
                )
            })
        });
        let mut out: Vec<(&'a Item, usize)> = vec![];
        for i in all {
            let Some(p) = i.plane() else { continue };
            let same = |x: &&Item| x.plane().is_some_and(|q| q.along.dot(p.along) > 1.0 - 1e-9);
            let had = out.iter().filter(|(x, _)| same(x)).count();
            if had < 2 && out.len() < 40 {
                out.push((i, had));
            }
        }
        out.into_iter().map(|(i, _)| i).collect()
    }

    /// What stands for the frame's point.
    fn points(&self) -> Vec<&'a Item> {
        let at = self.frame.at.translation();
        first_few(self.items, 6, |i| {
            let p = i.point()?;
            let off = p.distance(at);
            (off <= NEAR).then(|| (self.kind_rank(i), off))
        })
    }

    /// What has a way of its own along the frame's axis.
    fn ways(&self) -> Vec<&'a Item> {
        let (ray, root) = (self.ray(), self.root());
        first_few(self.items, 8, |i| {
            let along = i.axis().or(i.plane())?.along;
            ray.parallel(along)
                .then(|| (self.kind_rank(i), i.middle.distance(root)))
        })
    }

    /// What the frame was put on.
    fn picked(&self) -> Vec<&'a Item> {
        let (kind, on) = &self.frame.on;
        let ray = Ray::of(on);
        first_few(self.items, 8, |i| {
            // what stands on no element holds by its own flat
            let Some(kind) = kind else {
                let p = i.plane()?;
                let off = (p.at - ray.at).dot(p.along).abs();
                let rank = u8::from(i.kind.is_some());
                return (ray.parallel(p.along) && off <= NEAR)
                    .then(|| (rank, i.middle.distance(ray.at)));
            };
            if i.kind != Some(*kind) {
                return None;
            }
            let off = match (kind, i.entity) {
                (Kind::Vertex, Entity::Point { at }) => at.distance(ray.at),
                (Kind::Face, Entity::Plane { origin, normal }) if ray.parallel(normal) => {
                    (origin - ray.at).dot(normal).abs()
                }
                (Kind::Face, Entity::Sphere { centre, .. }) => centre.distance(ray.at),
                (Kind::Face, Entity::Cylinder { .. } | Entity::Turned { .. })
                | (Kind::Edge, Entity::Circle { .. } | Entity::Line { .. }) => {
                    let x = i.axis()?;
                    if !ray.parallel(x.along) {
                        return None;
                    }
                    // a circle's own vertex may have been picked, on it
                    let round = match i.entity {
                        Entity::Circle { radius, .. } | Entity::Cylinder { radius, .. } => {
                            (x.off(ray.at) - radius).abs()
                        }
                        _ => f64::MAX,
                    };
                    x.off(ray.at).min(round)
                }
                _ => return None,
            };
            // of several faces in one plane, the one that is there
            (off <= NEAR).then(|| (0, i.middle.distance(ray.at)))
        })
    }

    fn spec_side(&self, i: &Item) -> (MateRef, Entity) {
        (i.owned(&self.frame.component), i.entity)
    }
}

/// A mate of `kind` between `a` and `b` as they are now.
fn mate(kind: MateKind, picks: &[Pick; 2], a: &Item, b: &Item, value: Option<f64>) -> Spec {
    let ((ra, ea), (rb, eb)) = (picks[0].spec_side(a), picks[1].spec_side(b));
    let now = [ea.placed(&picks[0].place), eb.placed(&picks[1].place)];
    Spec {
        kind,
        sides: [ra, rb],
        entities: [ea, eb],
        align: asm::alignment_now(&now[0], &now[1]),
        value,
        flip: asm::flip_keeps_side(kind, &now[0], &now[1], value.unwrap_or(0.0)),
        relative: None,
        limits: None,
    }
}

/// How far past an end a joint may be and still be at it, mm or degrees: what
/// another program's solve leaves.
const AT_AN_END: f64 = 1e-4;

/// The mates that keep a joint's second frame `within` where it may go,
/// `world` being where its two frames are now.
fn limits_for(
    within: &Within,
    picks: &[Pick; 2],
    world: &[Placement; 2],
) -> Result<Vec<Spec>, Miss> {
    let [first, second] = world;
    let [a, b] = picks;
    let z = first.vector(DVec3::Z);
    // the two ends in one place: it does not go that way at all
    let shut = |ends: Ends| matches!(ends, [Some(a), Some(b)] if b - a <= AT_AN_END);
    let mut out = vec![];
    if within.slide != [None; 2] {
        let now = (second.translation() - first.translation()).dot(z);
        if !is_in(within.slide, now) {
            return Err(Miss::Past);
        }
        let mut on = pairs(&a.across(), &b.across());
        on.extend(pairs(&a.rims(), &b.across()));
        on.extend(pairs(&a.across(), &b.rims()));
        out.push(if shut(within.slide) {
            let (x, y) = on.first().ok_or(Miss::Limits)?;
            level(picks, x, y)
        } else {
            let by = Placement::translated(z);
            limit(
                MateKind::Distance,
                within.slide,
                now,
                picks,
                &on,
                None,
                (&by, 1.0),
            )?
        });
    }
    // where it may go all the way round and more, it is nowhere it may not be
    let whole = matches!(within.turn, [Some(a), Some(b)] if b - a >= 360.0);
    if within.turn != [None; 2] && !whole {
        let x = first.inverse().vector(second.vector(DVec3::X));
        let now = x.y.atan2(x.x).to_degrees();
        // the turn it is on, of those that read alike
        let turns = [0.0, 360.0, -360.0].map(|t| now + t);
        let now = turns.into_iter().find(|t| is_in(within.turn, *t));
        let now = now.ok_or(Miss::Past)?;
        out.push(if shut(within.turn) {
            let (x, y) = *beside_pairs(picks).first().ok_or(Miss::Limits)?;
            mate(MateKind::Parallel, picks, x, y, None)
        } else {
            let axis = &a.frame.at;
            let about = asm::Turning {
                point: axis.translation().to_array(),
                direction: axis.vector(DVec3::Z).to_array(),
            };
            let by: f64 = 6.0;
            let turn = glam::DQuat::from_axis_angle(z.normalize_or(DVec3::Z), by.to_radians());
            let at = first.translation();
            let turned = Placement::new(turn, at - turn * at);
            let on = beside_all(picks);
            limit(
                MateKind::Angle,
                within.turn,
                now,
                picks,
                &on,
                Some(about),
                (&turned, by),
            )?
        });
    }
    Ok(out)
}

fn is_in([least, most]: Ends, now: f64) -> bool {
    least.is_none_or(|l| now >= l - AT_AN_END) && most.is_none_or(|m| now <= m + AT_AN_END)
}

/// The limited mate of `kind` on one of the pairs `on` that lets go just as far
/// as `ends` do of what is at `now`. What a mate reads differs from what the joint
/// does by what its two sides are off by, and may run the other way: both are
/// found by moving the second component, `by` a known amount. Of all that do,
/// one that never reads below nothing where it can be, that says the joint's own
/// numbers, and is on faces.
fn limit(
    kind: MateKind,
    ends: Ends,
    now: f64,
    picks: &[Pick; 2],
    on: &[(&Item, &Item)],
    about: Option<asm::Turning>,
    (by, amount): (&Placement, f64),
) -> Result<Spec, Miss> {
    let round = kind == MateKind::Angle;
    let near = |x: f64| {
        if round {
            x - 360.0 * (x / 360.0).round()
        } else {
            x
        }
    };
    let places = [picks[0].place, picks[1].place];
    let moved = [places[0], by.then(&places[1])];
    let mut best: Option<((bool, bool, usize, f64), Spec)> = None;
    for (x, y) in on {
        for flip in [false, true] {
            let mut spec = mate(kind, picks, x, y, None);
            spec.flip = flip;
            spec.limits = Some(asm::Limits {
                about,
                ..Default::default()
            });
            let Some(c) = spec.constraint(0, 1) else {
                continue;
            };
            let (Some(here), Some(there)) = (c.reads(&places), c.reads(&moved)) else {
                continue;
            };
            let way = near(there - here) / amount;
            if (way.abs() - 1.0).abs() > 1e-6 {
                continue;
            }
            let way = way.signum();
            // to a millionth: what a value typed there would be
            let off = (near(here - way * now) * 1e6).round() / 1e6;
            let [a, b] = ends.map(|e| e.map(|e| way * e + off));
            let (least, most) = if way > 0.0 { (a, b) } else { (b, a) };
            let limits = asm::Limits {
                least,
                most,
                about,
                ..Default::default()
            };
            if limits.check(kind).is_err() {
                continue;
            }
            let all = [least, most, Some(way * now + off)];
            let below = !round && all.iter().flatten().any(|v| *v < -1e-9);
            let away = [(least, ends[0]), (most, ends[1])]
                .iter()
                .map(|(a, b)| match (a, b) {
                    (Some(a), Some(b)) => (a - b).abs(),
                    (None, None) => 0.0,
                    _ => 1e3,
                })
                .sum::<f64>();
            let own = [x, y].iter().filter(|i| i.kind.is_none()).count();
            let rank = (below, away > 1e-6, own, away);
            let better = best.as_ref().is_none_or(|(had, _)| {
                (rank.0, rank.1, rank.2)
                    .cmp(&(had.0, had.1, had.2))
                    .then(rank.3.total_cmp(&had.3))
                    .is_lt()
            });
            if better {
                spec.limits = Some(limits);
                best = Some((rank, spec));
            }
        }
    }
    best.map(|(_, s)| s).ok_or(Miss::Limits)
}

/// Every pair of the planes the two frames' axes run along, the best few of
/// each.
fn beside_all<'a>(picks: &[Pick<'a>; 2]) -> Vec<(&'a Item, &'a Item)> {
    let few = |p: &Pick<'a>| -> Vec<&'a Item> {
        let all = p.beside();
        // its own planes too, however many faces come before them
        let own = all.iter().filter(|i| i.kind.is_none()).copied();
        let faces = all.iter().filter(|i| i.kind.is_some()).copied();
        faces.take(12).chain(own).collect()
    };
    pairs(&few(&picks[0]), &few(&picks[1]))
}

/// Two planes, or a circle's and a plane, held as far apart as they are.
fn level(picks: &[Pick; 2], a: &Item, b: &Item) -> Spec {
    let at = |p: &Pick, i: &Item| {
        let e = i.entity.placed(&p.place);
        (
            e.origin().unwrap_or_default(),
            e.direction().unwrap_or(DVec3::Z),
        )
    };
    let ((pa, na), (pb, _)) = (at(&picks[0], a), at(&picks[1], b));
    let off = (pb - pa).dot(na).abs();
    if off <= NEAR {
        mate(MateKind::Coincident, picks, a, b, None)
    } else {
        // to a millionth: what a value typed there would be
        let off = (off * 1e6).round() / 1e6;
        mate(MateKind::Distance, picks, a, b, Some(off))
    }
}

/// `a`'s axis on `b`'s.
fn coaxial(picks: &[Pick; 2], a: &Item, b: &Item) -> Spec {
    let lines = [a, b].map(|i| matches!(i.entity, Entity::Line { .. }));
    let kind = if lines == [true, true] {
        MateKind::Coincident
    } else {
        MateKind::Concentric
    };
    mate(kind, picks, a, b, None)
}

fn pairs<'a>(a: &[&'a Item], b: &[&'a Item]) -> Vec<(&'a Item, &'a Item)> {
    // the best of both first
    let mut out: Vec<(usize, &Item, &Item)> = vec![];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            out.push((i + j, *x, *y));
        }
    }
    out.sort_by_key(|(n, ..)| *n);
    out.into_iter().map(|(_, x, y)| (x, y)).collect()
}

/// The pairs of planes along the axis that face the same way or opposite ways
/// now, the nearest to each other first.
fn beside_pairs<'a>(picks: &[Pick<'a>; 2]) -> Vec<(&'a Item, &'a Item)> {
    let (a, b): (Vec<&Item>, Vec<&Item>) = (picks[0].beside(), picks[1].beside());
    let mut out: Vec<(f64, &Item, &Item)> = vec![];
    for (x, y) in pairs(&a, &b) {
        let (Some(p), Some(q)) = (x.plane(), y.plane()) else {
            continue;
        };
        let (p, q) = (
            (picks[0].place.point(p.at), picks[0].place.vector(p.along)),
            (picks[1].place.point(q.at), picks[1].place.vector(q.along)),
        );
        if p.1.cross(q.1).length() <= LEVEL {
            out.push(((q.0 - p.0).dot(p.1).abs(), x, y));
        }
    }
    // (a stable sort: of two alike, the better picked stays first)
    out.sort_by(|a, b| (a.0 / NEAR).round().total_cmp(&(b.0 / NEAR).round()));
    out.into_iter().map(|(_, x, y)| (x, y)).collect()
}

/// The sets of mates to try for a joint, the likeliest first.
fn sides_of(joint: Joint, picks: &[Pick; 2]) -> Vec<Vec<Spec>> {
    use MateKind as K;
    let [a, b] = picks;
    let axes = || pairs(&a.axes(), &b.axes());
    let ways = |kind: K, value: Option<f64>| -> Vec<Vec<Spec>> {
        pairs(&a.ways(), &b.ways())
            .into_iter()
            // a plane against a line is said the other way about
            .filter(|(x, y)| x.plane().is_some() == y.plane().is_some())
            .map(|(x, y)| vec![mate(kind, picks, x, y, value)])
            .collect()
    };
    match joint {
        Joint::Fixed => vec![],
        Joint::Cylindrical => axes()
            .into_iter()
            .map(|(x, y)| vec![coaxial(picks, x, y)])
            .collect(),
        Joint::Revolute => {
            let axes = axes();
            // two rims at one place hold both at once
            let rims = axes.iter().filter_map(|(x, y)| {
                let round = [x, y].map(|i| matches!(i.entity, Entity::Circle { .. }));
                (round == [true, true]).then(|| vec![mate(K::Coincident, picks, x, y, None)])
            });
            let mut flats = pairs(&a.across(), &b.across());
            flats.extend(pairs(&a.rims(), &b.across()));
            flats.extend(pairs(&a.across(), &b.rims()));
            let both = axes.iter().take(12).flat_map(|(x, y)| {
                flats
                    .iter()
                    .take(24)
                    .map(|(p, q)| vec![coaxial(picks, x, y), level(picks, p, q)])
            });
            rims.chain(both).collect()
        }
        Joint::Slider => {
            let beside = beside_pairs(picks);
            let axes = axes();
            let turned = axes.iter().take(6).flat_map(|(x, y)| {
                beside
                    .iter()
                    .take(4)
                    .map(|(p, q)| vec![coaxial(picks, x, y), mate(K::Parallel, picks, p, q, None)])
            });
            let mut out: Vec<Vec<Spec>> = turned.collect();
            for (i, (p, q)) in beside.iter().enumerate().take(20) {
                let way = p.plane().map(|r| r.along).unwrap_or_default();
                for (r, s) in beside.iter().skip(i + 1) {
                    let other = r.plane().map(|r| r.along).unwrap_or_default();
                    if way.cross(other).length() > 0.1 {
                        out.push(vec![level(picks, p, q), level(picks, r, s)]);
                        break;
                    }
                }
            }
            out
        }
        Joint::Ball => pairs(&a.points(), &b.points())
            .into_iter()
            .map(|(x, y)| {
                let corners = [x, y].map(|i| matches!(i.entity, Entity::Point { .. }));
                let kind = if corners == [true, true] {
                    K::Coincident
                } else {
                    K::Concentric
                };
                vec![mate(kind, picks, x, y, None)]
            })
            .collect(),
        Joint::Parallel => ways(K::Parallel, None),
        Joint::Perpendicular => ways(K::Perpendicular, None),
        Joint::Angle(angle) => {
            let angle = angle.abs().rem_euclid(360.0);
            let angle = if angle > 180.0 { 360.0 - angle } else { angle };
            // what a face or an edge points along may be the other way than its
            // frame's z
            let mut out = ways(K::Angle, Some(angle));
            out.extend(ways(K::Angle, Some(180.0 - angle)));
            out
        }
        Joint::Distance(off) => {
            let mut out = vec![];
            for (x, y) in pairs(&a.picked(), &b.picked()) {
                let kind = if off.abs() > 1e-9 {
                    K::Distance
                } else if [x, y]
                    .iter()
                    .any(|i| matches!(i.entity, Entity::Cylinder { .. } | Entity::Sphere { .. }))
                {
                    K::Tangent
                } else {
                    K::Coincident
                };
                let value = (kind == K::Distance).then_some(off.abs());
                let one = mate(kind, picks, x, y, value);
                // the other side of a plane, where that is what it was
                let mut other = one.clone();
                other.flip = !other.flip;
                out.extend([vec![one], vec![other]]);
            }
            out
        }
    }
}

/// Whether two frames are now as `joint` holds them.
fn met(joint: Joint, a: &Placement, b: &Placement) -> bool {
    let (x, y) = (Ray::of(a), Ray::of(b));
    let one_place = x.at.distance(y.at) <= NEAR;
    // a frame on another, or turned over about one of its own axes: a joint that
    // lets nothing turn is met either way, and keeps the side it was made on
    let axes = [DVec3::X, DVec3::Y, DVec3::Z];
    let square = || {
        let all = axes.map(|p| axes.map(|q| (p != q).then(|| a.vector(p).dot(b.vector(q)))));
        all.iter().flatten().flatten().all(|c| c.abs() <= LEVEL)
    };
    match joint {
        Joint::Fixed => one_place && square(),
        Joint::Revolute => one_place && x.parallel(y.along),
        Joint::Cylindrical => x.off(y.at) <= NEAR && x.parallel(y.along),
        Joint::Slider => x.off(y.at) <= NEAR && square(),
        Joint::Ball => one_place,
        Joint::Parallel => x.parallel(y.along),
        Joint::Perpendicular => x.along.dot(y.along).abs() <= LEVEL,
        Joint::Angle(angle) => {
            (x.along.angle_between(y.along) - angle.abs().to_radians().rem_euclid(TAU)).abs()
                <= LEVEL
                || (x.along.angle_between(y.along) + angle.abs().to_radians().rem_euclid(TAU) - TAU)
                    .abs()
                    <= LEVEL
        }
        // its mate says, which has what the frames were put on
        Joint::Distance(_) => true,
    }
}

const TAU: f64 = std::f64::consts::TAU;

/// How many ways a joint leaves its second component to move, the first held;
/// none for a distance, whose mate holds what a mate on the same two things
/// does wherever it was made.
fn freedom(joint: Joint) -> Option<u32> {
    Some(match joint {
        Joint::Fixed => 0,
        Joint::Revolute | Joint::Slider => 1,
        Joint::Cylindrical => 2,
        Joint::Ball => 3,
        Joint::Parallel => 4,
        Joint::Perpendicular => 5,
        Joint::Angle(a) if a.rem_euclid(180.0) < 1e-9 => 4,
        Joint::Angle(_) => 5,
        Joint::Distance(_) => return None,
    })
}

/// Whether `specs` hold two components where they are, and leave what `joint`
/// does about `axis`, the first's frame: as many ways to move, counted by the
/// solver, and each of those ways, tried by moving the second along it a good
/// way and looking at whether every mate still holds. As many ways as there are
/// and each of them one of the joint's, it leaves no other.
fn holds(joint: Joint, specs: &[Spec], places: &[Placement; 2], axis: &Placement) -> bool {
    let Some(cs) = specs
        .iter()
        .map(|s| s.constraint(0, 1))
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    // where they are, to what the parts themselves may be off by; from there on
    // to the solver's own measure
    if !cs.iter().all(|c| c.met(places, 2.0 * NEAR)) {
        return false;
    }
    let fixed = [true, false];
    let solved = asm::solve(places, &fixed, &cs);
    if !solved.converged {
        return false;
    }
    let now = [solved.placements[0], solved.placements[1]];
    let left = asm::analyse(&now, &fixed, &cs);
    if !left.conflicting.is_empty() {
        return false;
    }
    let Some(want) = freedom(joint) else {
        return true;
    };
    if left.free != want {
        return false;
    }
    let (at, z) = (axis.translation(), axis.vector(DVec3::Z));
    let turned = |about: DVec3, by: f64| -> Placement {
        let turn = glam::DQuat::from_axis_angle(about.normalize_or(DVec3::Z), by);
        Placement::new(turn, at - turn * at)
    };
    let slid = |by: DVec3| Placement::translated(by);
    let (x, y) = (axis.vector(DVec3::X), axis.vector(DVec3::Y));
    let ways: Vec<Placement> = match joint {
        Joint::Revolute => vec![turned(z, 0.7)],
        Joint::Slider => vec![slid(z * 7.0)],
        Joint::Cylindrical => vec![turned(z, 0.7), slid(z * 7.0)],
        Joint::Ball => vec![turned(x, 0.7), turned(y, 0.7), turned(z, 0.7)],
        Joint::Parallel | Joint::Perpendicular | Joint::Angle(_) => {
            vec![turned(z, 0.7), slid(x * 7.0), slid(y * 7.0), slid(z * 7.0)]
        }
        Joint::Fixed | Joint::Distance(_) => vec![],
    };
    // the solve met them to a millionth; the arm of a turn makes it a little more
    ways.iter().all(|w| {
        let moved = [now[0], w.then(&now[1])];
        cs.iter().all(|c| c.met(&moved, 2.0 * NEAR))
    })
}

/// How far any point of a component goes from `a` to `b`, `size` how far its
/// farthest is from its origin.
fn moved(a: &Placement, b: &Placement, size: f64) -> f64 {
    a.translation().distance(b.translation()) + a.rotation().angle_between(b.rotation()) * size
}

/// What came of joints asked for together.
#[derive(Clone, Debug, Default)]
pub(crate) struct Joined {
    /// Each joint's mates, by name, or why it has none.
    pub made: Vec<Result<Vec<ObjectName>, Miss>>,
    /// The furthest any point of a component went, mm.
    pub moved: f64,
}

/// Mates for each of `joints` that can be made of them, put in `d`: every
/// component stays where it is, to [`SETTLE`].
pub(crate) fn join(d: &mut Doc, joints: &[Ask]) -> Joined {
    let a = view(d);
    let bench = Bench::of(d);
    let found: Vec<Result<Vec<Spec>, Miss>> = joints
        .par_iter()
        .map(|ask| bench.mates_for(&a, ask))
        .collect();
    let (places, fixed) = a.solver_bodies();
    let sizes: Vec<f64> = a
        .components
        .iter()
        .map(|c| {
            let held = state(d).parts.get(&c.part.key());
            let faces = held.iter().flat_map(|p| &p.bodies);
            faces
                .flat_map(|b| &b.shape.topology.faces)
                .flat_map(|f| [v(f.low).length(), v(f.high).length()])
                .fold(0.0, f64::max)
        })
        .chain([0.0])
        .collect();
    // each joint's constraints, with the numbers of its two components
    let held: Vec<(usize, Vec<Constraint>)> = found
        .iter()
        .enumerate()
        .filter_map(|(k, r)| {
            let specs = r.as_ref().ok()?;
            let at = |s: usize| a.solver_index(&specs.first()?.sides[s].component);
            let (i, j) = (at(0)?, at(1)?);
            let cs = specs
                .iter()
                .map(|s| s.constraint(i, j))
                .collect::<Option<Vec<_>>>()?;
            Some((k, cs))
        })
        .collect();
    let stays = |some: &[usize]| -> bool {
        let cs: Vec<Constraint> = some.iter().flat_map(|k| held[*k].1.clone()).collect();
        let solved = asm::solve(&places, &fixed, &cs);
        solved.converged
            && places
                .iter()
                .zip(&solved.placements)
                .zip(&sizes)
                .all(|((p, q), size)| moved(p, q, *size) <= SETTLE)
            && asm::analyse(&solved.placements, &fixed, &cs)
                .conflicting
                .is_empty()
    };
    // all of them; where that is not to be, as many as go together, in order
    let mut kept: Vec<usize> = vec![];
    let mut next: Vec<Vec<usize>> = vec![(0..held.len()).collect()];
    while let Some(some) = next.pop() {
        if some.is_empty() {
            continue;
        }
        let with: Vec<usize> = kept.iter().chain(&some).copied().collect();
        if stays(&with) {
            kept = with;
        } else if some.len() > 1 {
            let (first, rest) = some.split_at(some.len() / 2);
            next.push(rest.to_vec());
            next.push(first.to_vec());
        }
    }
    kept.sort_unstable();
    let kept: BTreeSet<usize> = kept.into_iter().map(|k| held[k].0).collect();
    let mut numbers: BTreeMap<&'static str, u32> = BTreeMap::new();
    let mut made = vec![];
    for (k, r) in found.into_iter().enumerate() {
        made.push(match r {
            Err(why) => Err(why),
            Ok(_) if !kept.contains(&k) => Err(Miss::Against),
            Ok(specs) => Ok(specs
                .into_iter()
                .map(|s| put(d, &a, s, &mut numbers))
                .collect()),
        });
    }
    solve(d, true);
    let after = view(d);
    let furthest = a
        .components
        .iter()
        .zip(&after.components)
        .zip(&sizes)
        .map(|((p, q), size)| moved(&p.placement, &q.placement, *size))
        .fold(0.0, f64::max);
    Joined {
        made,
        moved: furthest,
    }
}

/// One mate put in the assembly.
fn put(
    d: &mut Doc,
    a: &Assembly,
    s: Spec,
    numbers: &mut BTreeMap<&'static str, u32>,
) -> ObjectName {
    let word = s.kind.display_name();
    let n = numbers.entry(word).or_default();
    *n += 1;
    let label = format!("{word}{n}");
    let mate = Mate {
        kind: s.kind,
        first: side_of(state(d), a, &s.sides[0]),
        second: side_of(state(d), a, &s.sides[1]),
        align: s.align,
        value: s.value,
        flip: s.flip,
        limits: s.limits,
        align_axes: false,
        relative: s.relative,
    };
    let name = fresh_name(d, "Mate", "Mate");
    let at = d.model.doc.order().len();
    d.model.add(&name, &label, Feature::Mate(mate), Some(at));
    ObjectName(name)
}
