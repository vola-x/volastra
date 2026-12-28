//! Exploded views of an assembly: named sets of steps, each
//! moving some components a distance in a direction. They change only where
//! components are drawn: the assembly itself, its mates, what is measured and
//! what is exported stay as they are assembled.
//!
//! The assembly's file keeps them (its `exploded_views` section). Which one
//! shows, and how far apart it is, is a state of the view, kept nowhere.
//!
//! [`auto`] works the steps out from boxes alone, so it is quick on an
//! assembly of many parts and needs no engine.

use crate::ids::ObjectName;
use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// An exploded view, for as long as its assembly has it.
pub type ExplodedId = u32;

/// The section of an assembly's file they are kept in.
pub const SECTION: &str = "exploded_views";

/// A component a step moves, by the name the assembly keeps it by. Its label
/// is what is said of it once the assembly has it no more.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Moved {
    pub name: ObjectName,
    pub label: String,
}

/// One step: its components, together, `distance` along `direction` from where
/// the steps before it left them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub components: Vec<Moved>,
    /// A unit vector of the assembly's.
    pub direction: DVec3,
    /// mm.
    pub distance: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppressed: bool,
}

impl Step {
    pub fn by(&self) -> DVec3 {
        if self.suppressed {
            DVec3::ZERO
        } else {
            self.direction * self.distance
        }
    }

    pub fn moves(&self, name: &ObjectName) -> bool {
        self.components.iter().any(|m| &m.name == name)
    }
}

/// One exploded view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExplodedView {
    pub id: ExplodedId,
    pub name: String,
    #[serde(default)]
    pub steps: Vec<Step>,
    /// A line drawn from where each component was to where it is.
    #[serde(default = "yes")]
    pub lines: bool,
    /// The exploded view each of these sub-assemblies shows of its own, while
    /// this one shows.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inside: BTreeMap<ObjectName, ExplodedId>,
}

fn yes() -> bool {
    true
}

impl ExplodedView {
    /// Where every component it moves is, from where it is assembled, `out` of
    /// the way (0 assembled, 1 as it is kept): the steps go one after another,
    /// in their order.
    pub fn offsets(&self, out: f64) -> HashMap<ObjectName, DVec3> {
        let mut at: HashMap<ObjectName, DVec3> = HashMap::new();
        self.each_step(out, |step, by| {
            for m in &step.components {
                *at.entry(m.name.clone()).or_default() += by;
            }
        });
        at
    }

    /// The places `name` stops at on its way, first where it is assembled.
    pub fn path(&self, name: &ObjectName, out: f64) -> Vec<DVec3> {
        let mut path = vec![DVec3::ZERO];
        self.each_step(out, |step, by| {
            if step.moves(name) {
                path.push(path[path.len() - 1] + by);
            }
        });
        path
    }

    fn each_step(&self, out: f64, mut f: impl FnMut(&Step, DVec3)) {
        let steps: Vec<&Step> = self.steps.iter().filter(|s| !s.suppressed).collect();
        let far = out.clamp(0.0, 1.0) * steps.len() as f64;
        for (i, step) in steps.into_iter().enumerate() {
            let share = (far - i as f64).clamp(0.0, 1.0);
            if share > 0.0 {
                f(step, step.by() * share);
            }
        }
    }
}

/// An assembly's exploded views, in the order they were made.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExplodedViews {
    #[serde(default)]
    pub views: Vec<ExplodedView>,
    /// The number the next one gets: never one a deleted one had.
    #[serde(default)]
    pub next: ExplodedId,
}

impl ExplodedViews {
    pub fn is_empty(&self) -> bool {
        self.views.is_empty()
    }

    pub fn get(&self, id: ExplodedId) -> Option<&ExplodedView> {
        self.views.iter().find(|v| v.id == id)
    }

    /// A number no view of this list has had.
    pub fn new_id(&mut self) -> ExplodedId {
        let past = self.views.iter().map(|v| v.id + 1).max().unwrap_or(1);
        let id = self.next.max(past);
        self.next = id + 1;
        id
    }

    /// `v` in place of the one of its number, else after the rest.
    pub fn put(&mut self, v: ExplodedView) {
        self.next = self.next.max(v.id + 1);
        match self.views.iter_mut().find(|x| x.id == v.id) {
            Some(x) => *x = v,
            None => self.views.push(v),
        }
    }

    pub fn remove(&mut self, id: ExplodedId) {
        self.views.retain(|v| v.id != id);
    }

    /// Whether `name` is free, ignoring case, but for view `except`'s.
    pub fn name_free(&self, name: &str, except: Option<ExplodedId>) -> bool {
        !self
            .views
            .iter()
            .any(|v| Some(v.id) != except && v.name.eq_ignore_ascii_case(name))
    }

    /// `stem` and the first number that makes a name no view has.
    pub fn free_name(&self, stem: &str) -> String {
        (1..)
            .map(|n| format!("{stem}{n}"))
            .find(|n| self.name_free(n, None))
            .expect("a number not used")
    }
}

// ------------------------------------------- Make and Dissolve Sub-assembly

impl ExplodedViews {
    /// Once `going` is in the sub-assembly `made` in their place (nothing
    /// moved; `turn` is how the assembly's frame is turned in its): these views
    /// after it, and the sub-assembly's own. A step that moves all of them
    /// moves the sub-assembly; any other's part of them is a step inside, in a
    /// view of the same name, which this one then shows.
    pub fn gone_inside(
        &self,
        going: &[ObjectName],
        made: &Moved,
        turn: DQuat,
    ) -> (ExplodedViews, ExplodedViews) {
        let (mut here, mut inside) = (self.clone(), ExplodedViews::default());
        for v in &mut here.views {
            let mut own = ExplodedView {
                id: inside.next.max(1),
                name: v.name.clone(),
                steps: vec![],
                lines: v.lines,
                inside: BTreeMap::new(),
            };
            v.steps.retain_mut(|s| {
                let (inner, mut stay): (Vec<Moved>, Vec<Moved>) = std::mem::take(&mut s.components)
                    .into_iter()
                    .partition(|m| going.contains(&m.name));
                if !going.is_empty() && going.iter().all(|n| inner.iter().any(|m| &m.name == n)) {
                    stay.push(made.clone());
                } else if !inner.is_empty() {
                    own.steps.push(Step {
                        components: inner,
                        direction: turned(s.direction, turn),
                        ..s.clone()
                    });
                }
                s.components = stay;
                !s.components.is_empty()
            });
            for n in going {
                if let Some(id) = v.inside.remove(n) {
                    own.inside.insert(n.clone(), id);
                }
            }
            if !own.steps.is_empty() || !own.inside.is_empty() {
                v.inside.insert(made.name.clone(), own.id);
                inside.put(own);
            }
        }
        (here, inside)
    }

    /// Once what was in the sub-assembly `gone` is in the assembly in its
    /// place, `names` saying what each is now and `turn` how the sub-assembly
    /// was turned: these views after it. A step that moved it moves them all,
    /// and the steps of the view it showed `inside` it follow.
    pub fn come_back(
        &self,
        gone: &ObjectName,
        inside: &ExplodedViews,
        names: &[(ObjectName, Moved)],
        turn: DQuat,
    ) -> ExplodedViews {
        let mut here = self.clone();
        for v in &mut here.views {
            for s in &mut v.steps {
                if let Some(at) = s.components.iter().position(|m| &m.name == gone) {
                    s.components
                        .splice(at..=at, names.iter().map(|(_, m)| m.clone()));
                }
            }
            let Some(own) = v.inside.remove(gone).and_then(|id| inside.get(id)) else {
                continue;
            };
            let now = |n: &ObjectName| names.iter().find(|(was, _)| was == n).map(|(_, m)| m);
            for s in &own.steps {
                let components: Vec<Moved> = s
                    .components
                    .iter()
                    .filter_map(|m| now(&m.name).cloned())
                    .collect();
                if !components.is_empty() {
                    v.steps.push(Step {
                        components,
                        direction: turned(s.direction, turn),
                        ..s.clone()
                    });
                }
            }
            for (n, id) in &own.inside {
                if let Some(m) = now(n) {
                    v.inside.insert(m.name.clone(), *id);
                }
            }
        }
        here
    }
}

fn turned(v: DVec3, turn: DQuat) -> DVec3 {
    (turn * v).normalize_or(v).round_near()
}

// --------------------------------------------------------------- Auto Explode

/// A box, in the assembly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extent {
    pub lo: DVec3,
    pub hi: DVec3,
}

impl Extent {
    pub fn centre(&self) -> DVec3 {
        (self.lo + self.hi) / 2.0
    }

    pub fn volume(&self) -> f64 {
        let s = (self.hi - self.lo).max(DVec3::ZERO);
        s.x * s.y * s.z
    }

    pub fn with(self, o: Extent) -> Extent {
        Extent {
            lo: self.lo.min(o.lo),
            hi: self.hi.max(o.hi),
        }
    }

    /// Its least and greatest along `d`.
    pub fn along(&self, d: DVec3) -> (f64, f64) {
        let (c, h) = (self.centre().dot(d), (self.hi - self.lo) / 2.0);
        let r = h.dot(d.abs());
        (c - r, c + r)
    }
}

/// What [`auto`] moves as one: a component, or a pattern's all.
#[derive(Clone, Debug)]
pub struct Item {
    pub components: Vec<Moved>,
    /// Of each of them.
    pub boxes: Vec<Extent>,
    /// The axes its mates turn about or go along, the first the surest.
    pub axes: Vec<DVec3>,
    /// Held where it is: the assembly's fixed one.
    pub fixed: bool,
}

impl Item {
    fn extent(&self) -> Option<Extent> {
        self.boxes.iter().copied().reduce(Extent::with)
    }
}

/// `v` as an axis: one way of the two it could be written.
fn axis(v: DVec3) -> DVec3 {
    let v = v.normalize_or_zero();
    let first = [v.x, v.y, v.z].into_iter().find(|c| c.abs() > 1e-6);
    let v = if first.is_some_and(|c| c < 0.0) {
        -v
    } else {
        v
    };
    // the rounding of a turn left out, so X is X
    v.round_near()
}

trait RoundNear {
    fn round_near(self) -> Self;
}

impl RoundNear for DVec3 {
    fn round_near(self) -> Self {
        for a in DVec3::AXES {
            if self.dot(a).abs() > 1.0 - 1e-9 {
                return a * self.dot(a).signum();
            }
        }
        self
    }
}

fn parallel(a: DVec3, b: DVec3) -> bool {
    a.dot(b).abs() > 1.0 - 1e-6
}

/// Whether two boxes overlap seen along `d`, so that one passing the other
/// would go through it. Touching is not.
fn in_line(a: &Extent, b: &Extent, d: DVec3) -> bool {
    let u = d.any_orthonormal_vector();
    // along an axis of the assembly's, its own other two: boxes fit those
    let (u, w) = match DVec3::AXES.iter().position(|x| parallel(*x, d)) {
        Some(i) => (DVec3::AXES[(i + 1) % 3], DVec3::AXES[(i + 2) % 3]),
        None => (u, d.cross(u)),
    };
    [u, w].into_iter().all(|v| {
        let ((a0, a1), (b0, b1)) = (a.along(v), b.along(v));
        let slack = 1e-3 * (a1 - a0).min(b1 - b0).max(1e-6);
        a0 < b1 - slack && b0 < a1 - slack
    })
}

/// The one that stays: the fixed one, the largest of several or of all where
/// none is.
pub fn base(items: &[Item]) -> Option<usize> {
    let size = |i: &Item| i.extent().map_or(0.0, |b| b.volume());
    (0..items.len())
        .filter(|i| !items[*i].boxes.is_empty())
        .max_by(|a, b| {
            let (a, b) = (&items[*a], &items[*b]);
            a.fixed.cmp(&b.fixed).then(size(a).total_cmp(&size(b)))
        })
}

/// Steps that take the assembly apart. The fixed component stays (the largest
/// where none is); every other goes along an axis of its mates, the assembly's
/// commonest where its own mates name none, to the side `blocked` says is
/// clearer, else the nearer one, the ones furthest out first, each far enough
/// to stand clear of what it was in line with.
///
/// `blocked(i, direction)` says how much of item `i` runs into the one that
/// stays going that way, 0 to 1.
pub fn auto(items: &[Item], blocked: &dyn Fn(usize, DVec3) -> f64) -> Vec<Step> {
    let boxes: Vec<Option<Extent>> = items.iter().map(Item::extent).collect();
    let Some(all) = boxes.iter().flatten().copied().reduce(Extent::with) else {
        return vec![];
    };
    let Some(base) = base(items) else {
        return vec![];
    };

    // the axis most of them share
    let mut votes: Vec<(DVec3, f64)> = vec![];
    for a in items.iter().flat_map(|i| i.axes.first()).map(|a| axis(*a)) {
        match votes.iter_mut().find(|(v, _)| parallel(*v, a)) {
            Some((_, n)) => *n += 1.0,
            None => votes.push((a, 1.0)),
        }
    }
    let size = all.hi - all.lo;
    // with no mate to say, the way it is stacked: how far apart the middles are
    let spread = |d: DVec3| {
        let at = |i: &Extent| i.centre().dot(d);
        let (lo, hi) = boxes
            .iter()
            .flatten()
            .fold((f64::MAX, f64::MIN), |(l, h), b| {
                (l.min(at(b)), h.max(at(b)))
            });
        hi - lo
    };
    let common = votes
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|v| v.0)
        .unwrap_or_else(|| {
            DVec3::AXES
                .into_iter()
                .max_by(|a, b| spread(*a).total_cmp(&spread(*b)))
                .unwrap_or(DVec3::Z)
        });
    let gap = 0.05 * size.length();

    // which way each goes
    let base_box = boxes[base].expect("chosen for having one");
    let mut going: Vec<(usize, DVec3, Extent)> = vec![];
    for (i, item) in items.iter().enumerate() {
        let (Some(b), true) = (boxes[i], i != base) else {
            continue;
        };
        let own: Vec<DVec3> = item.axes.iter().map(|a| axis(*a)).collect();
        let along = if own.is_empty() || own.iter().any(|a| parallel(*a, common)) {
            common
        } else {
            own[0]
        };
        let travel = |d: DVec3| base_box.along(d).1 - b.along(d).0;
        let worth = |d: DVec3| ((blocked(i, d) * 20.0).round(), travel(d));
        let (up, down) = (worth(along), worth(-along));
        let d = if down.partial_cmp(&up) == Some(std::cmp::Ordering::Less) {
            -along
        } else {
            along
        };
        going.push((i, d, b));
    }

    // the furthest out along its way goes first and furthest; level with
    // another, the smaller is the one that holds it (a screw in a cover)
    let near = 1e-3 * size.length();
    going.sort_by(|a, b| {
        let out = |x: &(usize, DVec3, Extent)| {
            ((x.2.along(x.1).1 - base_box.along(x.1).1) / near).round()
        };
        out(a)
            .total_cmp(&out(b))
            .then(b.2.volume().total_cmp(&a.2.volume()))
            .then(a.0.cmp(&b.0))
    });
    let mut placed: Vec<(DVec3, Vec<Extent>, f64)> = vec![];
    let mut steps = vec![];
    for (i, d, _) in &going {
        let own = &items[*i].boxes;
        let mut by: f64 = 0.0;
        let met = |x: &Extent, others: &[Extent], moved: f64| {
            others
                .iter()
                .filter(|o| in_line(x, o, *d))
                .map(|o| o.along(*d).1 + moved + gap - x.along(*d).0)
                .fold(0.0, f64::max)
        };
        for x in own {
            by = by.max(met(x, &items[base].boxes, 0.0));
            for (way, others, moved) in &placed {
                if way.dot(*d) > 1.0 - 1e-6 {
                    by = by.max(met(x, others, *moved));
                }
            }
        }
        // clear of everything already: a little, to show it comes apart
        let by = if by > 0.0 { by } else { gap };
        placed.push((*d, own.clone(), by));
        steps.push(Step {
            components: items[*i].components.clone(),
            direction: *d,
            distance: tidy(by),
            suppressed: false,
        });
    }
    // furthest first: the order they come off in
    steps.reverse();
    steps
}

/// A round number near `v`, a little more: 1, 2 or 5 of a tenth of its size.
pub fn tidy(v: f64) -> f64 {
    if v.is_nan() || v <= 0.0 {
        return 0.0;
    }
    let step = 10f64.powf(v.log10().floor()) / 10.0;
    let step = [step, step * 2.0, step * 5.0]
        .into_iter()
        .rfind(|s| *s <= v * 0.05)
        .unwrap_or(step);
    ((v / step).ceil() * step * 1e6).round() / 1e6
}
