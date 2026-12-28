//! Sub-assemblies used flexibly. A sub-assembly solves on its own and is one
//! body to the assembly using it; a use made flexible has the components its
//! own mates leave loose move there instead, solved with that assembly's mates
//! and kept where that use has them.
//!
//! The solver takes such a use as its frame, which is the component as any
//! other, and one body more for each component inside it that moves
//! ([`Rider`]), after all the assembly's own ([`Assembly::bodies`]). What is
//! fixed inside it is the frame's. A use goes about whole wherever that is
//! enough, its insides as they are: they move only for a drag of one of them,
//! or for a mate that cannot be met otherwise, the use then staying put if they
//! can meet it alone.

use super::*;

/// What a flexible use keeps of its insides, in the file of the assembly using
/// it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seats: Vec<Seat>,
    /// What each mate with limits inside it is at. Limits that move past it take
    /// it to their nearer end, which where the parts are does not say: 35° with
    /// a minimum of 100° alone is 395° as well, a turn on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reads: Vec<Reading>,
}

/// Where a flexible use keeps one component inside it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seat {
    pub path: Vec<ObjectName>,
    /// In what it is directly in.
    pub placement: Placement,
}

/// What a mate inside a flexible use is at: mm, or degrees.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    /// The flexible sub-assemblies it is in below the use, then the mate.
    pub path: Vec<ObjectName>,
    pub value: f64,
}

/// What moves inside a sub-assembly and what holds it, as its own file has it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Joints {
    /// Its components that are not fixed, without the one its uses go by where
    /// none is ([`Loose::base`]).
    pub movers: Vec<ObjectName>,
    pub mates: Vec<Joint>,
    /// Those of the sub-assemblies in it that are flexible there.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inside: BTreeMap<ObjectName, Joints>,
}

impl Joints {
    /// What moves, each by its path, what it is in before it.
    pub fn paths(&self) -> Vec<Vec<ObjectName>> {
        let mut out: Vec<Vec<ObjectName>> = self.movers.iter().map(|n| vec![n.clone()]).collect();
        for (name, joints) in &self.inside {
            out.extend(joints.paths().into_iter().map(|p| {
                let mut path = vec![name.clone()];
                path.extend(p);
                path
            }));
        }
        out
    }
}

/// One of a sub-assembly's own mates, with what it holds to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Joint {
    pub mate: Mate,
    pub first: JointSide,
    pub second: JointSide,
    /// A lock's: where the second is from the first.
    #[serde(default)]
    pub relative: Placement,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JointSide {
    /// In the frame of its component, or of the one `within` that.
    pub entity: Entity,
    /// Its component is a flexible sub-assembly too: which of the components
    /// that move in it the entity is on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub within: Vec<ObjectName>,
}

/// A component inside a flexible use that moves there.
#[derive(Clone, Debug, PartialEq)]
pub struct Rider {
    /// The use, by its index among the assembly's components.
    pub component: usize,
    pub path: Vec<ObjectName>,
    /// The body it goes along with: the use's frame, or the rider that is the
    /// flexible sub-assembly it is in.
    seat: usize,
    /// What it is directly in, from `seat`.
    within: Placement,
}

/// A mate inside a flexible use as the assembly's solver takes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Inside {
    /// The use, by its index among the assembly's components.
    pub component: usize,
    /// As [`Reading::path`].
    pub path: Vec<ObjectName>,
    pub mate: Mate,
    pub constraint: Constraint,
    /// Its two sides, in the frames of the bodies `constraint` is between.
    pub first: Entity,
    pub second: Entity,
    /// The frame of the sub-assembly it is a mate of.
    frame: usize,
}

/// All an assembly's solver moves: its components, its own frame, then what
/// moves inside its flexible sub-assemblies, and the mates those have inside.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bodies {
    pub placements: Vec<Placement>,
    pub fixed: Vec<bool>,
    pub riders: Vec<Rider>,
    pub joints: Vec<Inside>,
    /// How many come before the riders.
    first: usize,
}

impl Inside {
    /// The end of its limits nearest to `was`, what it was at, where they do
    /// not hold that.
    pub fn nearest_end(&self, was: f64) -> Option<f64> {
        let limits = self.mate.limits.as_ref();
        let l = limits.filter(|l| l.check(self.mate.kind).is_ok())?;
        (!l.hold(was)).then(|| l.nearest(was))
    }
}

impl Constraint {
    /// The same held by other bodies, its sides being at `first` and `second`
    /// in those.
    fn seated(&self, first: &Placement, second: &Placement) -> Constraint {
        let of = |side: Side| if side == Side::First { first } else { second };
        let pt = |p: Pt| Pt {
            local: of(p.side).point(p.local),
            ..p
        };
        let dir = |d: Dir| Dir {
            side: d.side,
            local: of(d.side).vector(d.local),
            u: of(d.side).vector(d.u),
            v: of(d.side).vector(d.v),
        };
        let equation = |e: &Equation| match *e {
            Equation::Coincide { a, b } => Equation::Coincide { a: pt(a), b: pt(b) },
            Equation::OnPlane {
                p,
                origin,
                normal,
                offset,
            } => Equation::OnPlane {
                p: pt(p),
                origin: pt(origin),
                normal: dir(normal),
                offset,
            },
            Equation::OnLine {
                p,
                origin,
                direction,
            } => Equation::OnLine {
                p: pt(p),
                origin: pt(origin),
                direction: dir(direction),
            },
            Equation::FromLine {
                p,
                origin,
                direction,
                distance,
            } => Equation::FromLine {
                p: pt(p),
                origin: pt(origin),
                direction: dir(direction),
                distance,
            },
            Equation::Apart { a, b, distance } => Equation::Apart {
                a: pt(a),
                b: pt(b),
                distance,
            },
            Equation::Parallel { a, b } => Equation::Parallel {
                a: dir(a),
                b: dir(b),
            },
            Equation::Along { a, b, same } => Equation::Along {
                a: dir(a),
                b: dir(b),
                same,
            },
            Equation::Square { a, b } => Equation::Square {
                a: dir(a),
                b: dir(b),
            },
            Equation::Cosine { a, b, cos } => Equation::Cosine {
                a: dir(a),
                b: dir(b),
                cos,
            },
            Equation::Turned { a, b, axis, angle } => Equation::Turned {
                a: dir(a),
                b: dir(b),
                axis: dir(axis),
                angle,
            },
            Equation::Lock { relative } => Equation::Lock {
                relative: first.then(&relative).then(&second.inverse()),
            },
        };
        let what = |r: Reach| match r {
            Reach::Off {
                p,
                origin,
                normal,
                sign,
                less,
            } => Reach::Off {
                p: pt(p),
                origin: pt(origin),
                normal: dir(normal),
                sign,
                less,
            },
            Reach::FromLine {
                p,
                origin,
                direction,
                less,
            } => Reach::FromLine {
                p: pt(p),
                origin: pt(origin),
                direction: dir(direction),
                less,
            },
            Reach::Apart { a, b, less } => Reach::Apart {
                a: pt(a),
                b: pt(b),
                less,
            },
            Reach::Turn {
                a,
                b,
                axis,
                sign,
                crossed,
            } => Reach::Turn {
                a: dir(a),
                b: dir(b),
                axis: dir(axis),
                sign,
                crossed,
            },
            Reach::Between { a, b, crossed } => Reach::Between {
                a: dir(a),
                b: dir(b),
                crossed,
            },
        };
        Constraint {
            equations: self.equations.iter().map(equation).collect(),
            limit: self.limit.map(|l| Limit {
                what: what(l.what),
                ..l
            }),
            ..self.clone()
        }
    }
}

impl Turning {
    /// The same axis from the frame `at` is a placement in.
    pub fn placed(&self, at: &Placement) -> Turning {
        Turning {
            point: at.point(DVec3::from_array(self.point)).to_array(),
            direction: at.vector(DVec3::from_array(self.direction)).to_array(),
        }
    }
}

/// What an assembly's analysis says of it as a sub-assembly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Loose {
    /// Something in it can move against the rest of it. All of it going about
    /// as one piece, as it does where nothing is fixed, is none.
    pub moves: bool,
    /// Where nothing in it is fixed, the component a use of it goes by, by its
    /// index: held in the use, so that dragging it takes the whole and dragging
    /// any other moves that one against it.
    pub base: Option<usize>,
}

impl Assembly {
    pub fn loose(&self, analysis: &Analysis) -> Loose {
        let there = |c: &Component| !c.out() && !c.part.missing;
        let fixed = |c: &Component| c.fixed && c.pattern.is_none();
        if self.components.iter().any(|c| there(c) && fixed(c)) || analysis.whole == 0 {
            return Loose {
                moves: analysis.free > 0,
                base: None,
            };
        }
        // one that can do no more than go with the whole: holding it takes
        // nothing from the others
        let base = (self.components.iter().zip(&analysis.dof).enumerate())
            .filter(|(_, (c, _))| there(c) && !c.fixed)
            .min_by_key(|(k, (_, dof))| (**dof, *k))
            .map(|(k, _)| k);
        Loose {
            moves: analysis.free > analysis.whole,
            base,
        }
    }

    /// What its solver moves, with what moves inside its flexible
    /// sub-assemblies.
    pub fn bodies(&self) -> Bodies {
        let (placements, fixed) = self.solver_bodies();
        let mut out = Bodies {
            first: placements.len(),
            placements,
            fixed,
            ..Bodies::default()
        };
        for (k, c) in self.components.iter().enumerate() {
            // a pattern's copy is as its seed is
            if c.part.flexible.is_none() || c.pattern.is_some() || c.out() || c.part.missing {
                continue;
            }
            let linked = self.parts.get(&c.part.key());
            if let Some(inner) = c.sub.as_deref()
                && let Some(joints) = linked.and_then(|l| l.joints.as_ref())
            {
                out.go_in(inner, joints, (k, &[]), (k, Placement::IDENTITY));
            }
        }
        out
    }

    /// Where what is at `within` inside component `name` is: the component
    /// itself where that is empty.
    pub fn place_within(&self, name: &ObjectName, within: &[ObjectName]) -> Option<Placement> {
        if within.is_empty() {
            return self.placement_of(name);
        }
        inner_placement(self.component(name)?, within)
    }
}

/// Where what is at `path` in a sub-assembly holding `inner` is in it.
pub fn place_in(inner: &[InnerComponent], path: &[ObjectName]) -> Option<Placement> {
    let mut at = Placement::IDENTITY;
    let mut inner = Some(inner);
    for n in path {
        let i = inner?.iter().find(|i| &i.name == n)?;
        inner = i.sub.as_deref();
        at = at.then(&i.placement);
    }
    Some(at)
}

impl Bodies {
    /// The riders of a flexible sub-assembly holding `inner`, itself at
    /// `frame`: a body, and where in it.
    fn go_in(
        &mut self,
        inner: &[InnerComponent],
        joints: &Joints,
        (component, above): (usize, &[ObjectName]),
        frame: (usize, Placement),
    ) {
        let down = |name: &ObjectName| -> Vec<ObjectName> {
            above.iter().chain([name]).cloned().collect()
        };
        let mut at: BTreeMap<&ObjectName, (usize, Placement)> = BTreeMap::new();
        for i in inner.iter().filter(|i| !i.suppressed && !i.part.missing) {
            let mut here = (frame.0, frame.1.then(&i.placement));
            if i.seed.is_none() && joints.movers.contains(&i.name) {
                let placement = self.placements[here.0].then(&here.1);
                here = (self.placements.len(), Placement::IDENTITY);
                self.placements.push(placement);
                self.fixed.push(false);
                self.riders.push(Rider {
                    component,
                    path: down(&i.name),
                    seat: frame.0,
                    within: frame.1,
                });
            }
            if let (Some(sub), Some(joints)) = (i.sub.as_deref(), joints.inside.get(&i.name)) {
                self.go_in(sub, joints, (component, &down(&i.name)), here);
            }
            at.insert(&i.name, here);
        }
        let whole = self.placements[frame.0].then(&frame.1);
        // which body a side is on, where it is in that, and, on a pattern's
        // copy, its step after its seed
        type On = (usize, Placement, Option<Placement>);
        let side = |all: &Bodies, m: &Mate, r: &MateRef, s: &JointSide| -> Option<On> {
            let Some(i) = inner.iter().find(|i| i.name == r.component) else {
                // the sub-assembly's own planes, axes and origin
                return Some((frame.0, frame.1, None));
            };
            let (name, step) = match &i.seed {
                Some(seed) => {
                    let s = inner.iter().find(|x| &x.name == seed)?;
                    let step = i.placement.then(&s.placement.inverse());
                    (seed, Some(whole.then(&step).then(&whole.inverse())))
                }
                None => (&i.name, None),
            };
            if !s.within.is_empty() && m.kind != MateKind::Lock {
                let mut path = down(name);
                path.extend(s.within.iter().cloned());
                if let Some(k) = all.rider(component, &path) {
                    return Some((k, Placement::IDENTITY, step));
                }
            }
            let (body, at) = *at.get(name)?;
            Some((body, at, step))
        };
        for j in &joints.mates {
            let (Some(first), Some(second)) = (
                side(self, &j.mate, &j.mate.first, &j.first),
                side(self, &j.mate, &j.mate.second, &j.second),
            ) else {
                continue;
            };
            // two things the frame holds
            if first.0 == second.0 {
                continue;
            }
            let made = constraint_between(
                &j.mate,
                &j.first.entity,
                &j.second.entity,
                j.relative,
                (first.0, first.2),
                (second.0, second.2),
            );
            if let Ok(c) = made {
                let mut mate = j.mate.clone();
                if let Some(l) = &mut mate.limits {
                    l.about = l.about.map(|t| t.placed(&first.1));
                }
                self.joints.push(Inside {
                    component,
                    path: down(&mate.name),
                    mate,
                    constraint: c.seated(&first.1, &second.1),
                    first: j.first.entity.placed(&first.1),
                    second: j.second.entity.placed(&second.1),
                    frame: frame.0,
                });
            }
        }
    }

    /// The body that is the component at `path` inside `component`, if it moves
    /// there.
    pub fn rider(&self, component: usize, path: &[ObjectName]) -> Option<usize> {
        self.riders
            .iter()
            .position(|r| r.component == component && r.path == path)
            .map(|k| self.first + k)
    }

    /// What moves inside a flexible use as body `body`.
    pub fn rider_at(&self, body: usize) -> Option<&Rider> {
        body.checked_sub(self.first)
            .and_then(|k| self.riders.get(k))
    }

    /// The placements with each body in `to` put where that says, and what
    /// moves inside a use going along with it unless it is in `to` too.
    pub fn put(&self, to: &[(usize, Placement)]) -> Vec<Placement> {
        let mut after = self.placements.clone();
        for (k, at) in to.iter().filter(|(k, _)| *k < self.first) {
            if !self.fixed[*k] {
                after[*k] = *at;
            }
        }
        for (k, r) in self.riders.iter().enumerate() {
            let k = self.first + k;
            after[k] = match to.iter().find(|(x, _)| *x == k) {
                Some((_, at)) => *at,
                None => after[r.seat]
                    .then(&self.placements[r.seat].inverse())
                    .then(&self.placements[k]),
            };
        }
        after
    }

    /// The nearest thing that moves inside `component` to what is at `path` in
    /// it: how much of `path` that is, none of it where that goes with the
    /// component itself.
    pub fn moves_as<'a>(&self, component: usize, path: &'a [ObjectName]) -> &'a [ObjectName] {
        (1..=path.len())
            .rev()
            .map(|n| &path[..n])
            .find(|p| self.rider(component, p).is_some())
            .unwrap_or_default()
    }

    /// What a drag of what is at `path` inside `component` takes hold of: the
    /// nearest thing there that its mates leave free to move against what it is
    /// in, none of `path` where nothing is and the component goes whole.
    pub fn held_by<'a>(&self, component: usize, path: &'a [ObjectName]) -> &'a [ObjectName] {
        (1..=path.len())
            .rev()
            .map(|n| &path[..n])
            .find(|p| self.rider(component, p).is_some_and(|k| self.is_loose(k)))
            .unwrap_or_default()
    }

    /// Whether rider `body` can move against what it is in.
    fn is_loose(&self, body: usize) -> bool {
        let Some(seat) = self.rider_at(body).map(|r| r.seat) else {
            return false;
        };
        // all else that is in the same goes with it, and what is in that
        let mut fixed = vec![true; self.placements.len()];
        for (k, r) in self.riders.iter().enumerate() {
            fixed[self.first + k] = r.seat != seat && fixed[r.seat];
        }
        let holds: Vec<Constraint> = (self.joints.iter())
            .map(|j| &j.constraint)
            .filter(|c| !fixed[c.first] || !fixed[c.second])
            .cloned()
            .collect();
        analyse(&self.placements, &fixed, &holds).dof[body] > 0
    }

    /// Where each rider is in what it is directly in: the component it is in,
    /// its path there, and its place.
    pub fn seats<'a>(
        &'a self,
        placements: &'a [Placement],
    ) -> impl Iterator<Item = (usize, &'a [ObjectName], Placement)> + 'a {
        self.riders.iter().enumerate().map(move |(k, r)| {
            let within = placements[r.seat].then(&r.within);
            let at = within.inverse().then(&placements[self.first + k]);
            (r.component, r.path.as_slice(), at)
        })
    }

    /// One of the assembly's own mates. Each side is an entity with which of
    /// the components moving inside its component it is on, and in the frame of
    /// that one (none: of the component).
    pub fn constraint_of(
        &self,
        a: &Assembly,
        m: &Mate,
        first: (&Entity, &[ObjectName]),
        second: (&Entity, &[ObjectName]),
        relative: Placement,
    ) -> Result<Constraint, cad_words::Text> {
        let mut c = constraint_of(a, m, first.0, second.0, relative)?;
        let on = |body: usize, path: &[ObjectName]| match path {
            [] => body,
            path => self.rider(body, path).unwrap_or(body),
        };
        (c.first, c.second) = (on(c.first, first.1), on(c.second, second.1));
        Ok(c)
    }

    /// The mates inside, then the assembly's `own`: where two do not go
    /// together the later is said not to, and that is to be the assembly's.
    pub fn with_joints(&self, own: &[Constraint]) -> Vec<Constraint> {
        let joints = self.joints.iter().map(|j| &j.constraint);
        joints.chain(own).cloned().collect()
    }

    /// `own` with every use whole: a side on a rider is on the use, where the
    /// rider now is in it.
    fn stiff(&self, placements: &[Placement], own: &[Constraint]) -> (Vec<bool>, Vec<Constraint>) {
        let mut fixed = self.fixed.clone();
        fixed[self.first..].fill(true);
        let from = |whole: usize, body: usize| match whole == body {
            true => Placement::IDENTITY,
            false => placements[whole].inverse().then(&placements[body]),
        };
        let own = own
            .iter()
            .map(|c| {
                let (a, b) = (self.whole(c.first), self.whole(c.second));
                if (a, b) == (c.first, c.second) {
                    return c.clone();
                }
                let mut c = c.seated(&from(a, c.first), &from(b, c.second));
                (c.first, c.second) = (a, b);
                c
            })
            .collect();
        (fixed, own)
    }

    /// The component a body is, or is inside.
    pub fn whole(&self, body: usize) -> usize {
        self.rider_at(body).map_or(body, |r| r.component)
    }

    /// `after`, the riders where they were in what they go along with `before`.
    fn follow(&self, before: &[Placement], mut after: Vec<Placement>) -> Vec<Placement> {
        for (k, r) in self.riders.iter().enumerate() {
            let k = self.first + k;
            after[k] = if after[r.seat] == before[r.seat] {
                before[k]
            } else {
                let by = after[r.seat].then(&before[r.seat].inverse());
                by.then(&before[k])
            };
        }
        after
    }

    /// Whether any of these holds something that moves inside a use.
    fn reach_in(&self, constraints: &[Constraint]) -> bool {
        let inside = |body: usize| self.rider_at(body).is_some();
        constraints
            .iter()
            .any(|c| inside(c.first) || inside(c.second))
    }

    /// As [`analyse`], of the assembly's `own` mates.
    pub fn analyse(&self, own: &[Constraint]) -> Analysis {
        if self.riders.is_empty() {
            return analyse(&self.placements, &self.fixed, own);
        }
        let all = self.with_joints(own);
        self.own_of(
            analyse(&self.placements, &self.fixed, &all),
            &self.placements,
            own,
        )
    }

    /// What was found of all the mates at `placements`, said of the assembly's
    /// `own`.
    fn own_of(&self, mut all: Analysis, placements: &[Placement], own: &[Constraint]) -> Analysis {
        let n = self.joints.len();
        let ours = |list: &[usize]| -> Vec<usize> {
            list.iter().filter_map(|k| k.checked_sub(n)).collect()
        };
        all.inside = all.conflicting.iter().any(|k| *k < n);
        all.holds.drain(..n.min(all.holds.len()));
        all.redundant = ours(&all.redundant);
        all.conflicting = ours(&all.conflicting);
        // one that takes a part inside past what holds it there
        if all.inside && all.conflicting.is_empty() {
            all.conflicting = (0..own.len())
                .filter(|&k| self.reach_in(&own[k..=k]) && !own[k].met(placements, MET))
                .collect();
        }
        all
    }

    /// As [`solve_and_analyse_preferring`].
    pub fn solve_and_analyse(
        &self,
        own: &[Constraint],
        mover: Option<usize>,
    ) -> (Solved, Analysis) {
        let (at, fixed) = (&self.placements, &self.fixed);
        if self.riders.is_empty() {
            return solve_and_analyse_preferring(at, fixed, own, mover);
        }
        let all = self.with_joints(own);
        let (stuck, stiff) = self.stiff(at, own);
        let first = match mover {
            Some(m) => solve_preferring(at, &stuck, &stiff, self.whole(m)),
            None => solve(at, &stuck, &stiff),
        };
        let first = self.follow(at, first.placements);
        let met = |p: &[Placement]| all.iter().all(|c| c.met(p, MET));
        let mut there = met(&first).then(|| first.clone());
        if there.is_none() {
            // then what is inside them alone, or a use would turn to meet its
            // own lid half way
            let mut held = fixed.clone();
            for r in &self.riders {
                held[r.seat] = true;
            }
            let inside = match mover.filter(|m| !held[*m]) {
                Some(m) => solve_preferring(&first, &held, &all, m),
                None => solve(&first, &held, &all),
            };
            there = met(&inside.placements).then_some(inside.placements);
        }
        if let Some(placements) = there {
            let analysis = self.own_of(analyse(&placements, fixed, &all), &placements, own);
            let solved = Solved {
                placements,
                converged: true,
            };
            return (solved, analysis);
        }
        let (solved, analysis) = solve_and_analyse_preferring(&first, fixed, &all, mover);
        let analysis = self.own_of(analysis, &solved.placements, own);
        (solved, analysis)
    }

    /// Everything solved with what is inside a use taken to the nearer end of
    /// limits that no longer hold what it was at, `was` saying what that is.
    /// None: every one of them holds it.
    pub fn into_limits(
        &self,
        own: &[Constraint],
        was: impl Fn(&Inside) -> Option<f64>,
    ) -> Option<Vec<Placement>> {
        let past: Vec<Option<f64>> = (self.joints.iter())
            .map(|j| j.nearest_end(was(j)?))
            .collect();
        if past.iter().all(Option::is_none) {
            return None;
        }
        let mut to = self.clone();
        for (j, end) in to.joints.iter_mut().zip(past) {
            if end.is_some() {
                j.constraint = j.constraint.holding(end);
            }
        }
        Some(to.solve_and_analyse(own, None).0.placements)
    }

    /// As [`drive`], from `placements`.
    pub fn drive(
        &self,
        placements: &[Placement],
        own: &[Constraint],
        which: usize,
        goal: Goal,
    ) -> Vec<Placement> {
        if self.riders.is_empty() {
            return drive(placements, &self.fixed, own, which, goal);
        }
        let all = self.with_joints(own);
        if self.rider_at(which).is_some() {
            return drive(placements, &self.held_for(which, &all), &all, which, goal);
        }
        let (stuck, stiff) = self.stiff(placements, own);
        let there = drive(placements, &stuck, &stiff, which, goal);
        let there = self.follow(placements, there);
        // short of it, what moves inside a use helps where a mate reaches it
        let miss = goal.miss(&there, which);
        if !self.reach_in(own) || miss.iter().map(|x| x * x).sum::<f64>().sqrt() < DRIVEN {
            return there;
        }
        drive(&there, &self.fixed, &all, which, goal)
    }

    /// As [`stands`].
    pub fn stands(
        &self,
        own: &[Constraint],
        which: usize,
        to: Placement,
    ) -> Option<Vec<Placement>> {
        let at = &self.placements;
        if self.rider_at(which).is_some() {
            return stands(at, &self.fixed, &self.with_joints(own), which, to);
        }
        let (stuck, stiff) = self.stiff(at, own);
        Some(self.follow(at, stands(at, &stuck, &stiff, which, to)?))
    }

    /// What stays as `which`, inside a flexible use, is dragged: the use as
    /// well, or a part at its limit would take the whole along. Not where a mate
    /// from outside holds something that moves in it: then only the use can
    /// give.
    fn held_for(&self, which: usize, all: &[Constraint]) -> Vec<bool> {
        let mut fixed = self.fixed.clone();
        let mut at = which;
        while let Some(r) = self.rider_at(at) {
            let frame = r.seat;
            let rides = |body: usize| self.rider_at(body).is_some_and(|x| x.seat == frame);
            let held = all.iter().enumerate().any(|(k, c)| {
                self.joints.get(k).is_none_or(|j| j.frame != frame)
                    && (rides(c.first) || rides(c.second))
            });
            if held {
                break;
            }
            fixed[frame] = true;
            at = frame;
        }
        fixed
    }
}

fn component_at<'a>(
    inner: &'a mut [InnerComponent],
    path: &[ObjectName],
) -> Option<(&'a mut [InnerComponent], usize)> {
    let (name, rest) = path.split_first()?;
    let k = inner.iter().position(|i| &i.name == name)?;
    if rest.is_empty() {
        return Some((inner, k));
    }
    component_at(inner[k].sub.as_deref_mut()?, rest)
}

/// `inner` with the component at `path` put at `placement`, a pattern's copies
/// of it going along as they stood to it. Nothing where it is no longer there.
pub fn put_inner(inner: &mut [InnerComponent], path: &[ObjectName], placement: Placement) {
    let Some((list, k)) = component_at(inner, path) else {
        return;
    };
    let was = std::mem::replace(&mut list[k].placement, placement);
    if was == placement {
        return;
    }
    let name = list[k].name.clone();
    for i in list.iter_mut().filter(|i| i.seed.as_ref() == Some(&name)) {
        i.placement = i.placement.then(&was.inverse()).then(&placement);
    }
}

/// Whether two of a sub-assembly's insides are the same but for where they are.
pub fn same_but_places(a: &[InnerComponent], b: &[InnerComponent]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            let InnerComponent {
                name,
                label,
                instance,
                part,
                placement: _,
                bodies,
                sub,
                own_bodies,
                visible,
                hidden,
                suppressed,
                seed,
            } = a;
            (name, label, instance, part) == (&b.name, &b.label, &b.instance, &b.part)
                && (bodies, own_bodies, visible) == (&b.bodies, &b.own_bodies, &b.visible)
                && (hidden, suppressed, seed) == (&b.hidden, &b.suppressed, &b.seed)
                && match (sub, &b.sub) {
                    (Some(a), Some(b)) => same_but_places(a, b),
                    (a, b) => a.is_none() && b.is_none(),
                }
        })
}

/// The bodies that lie elsewhere in `to` than in `from`, one sub-assembly's
/// insides twice, by their order in its mesh, and how each was moved.
pub fn moved_inside(
    from: &[InnerComponent],
    to: &[InnerComponent],
) -> Vec<(std::ops::Range<usize>, Placement)> {
    type Moved = Vec<(std::ops::Range<usize>, Placement)>;
    fn walk(
        (from, a): (&[InnerComponent], Placement),
        (to, b): (&[InnerComponent], Placement),
        next: &mut usize,
        out: &mut Moved,
    ) {
        for (x, y) in from.iter().zip(to) {
            let (a, b) = (a.then(&x.placement), b.then(&y.placement));
            if let (Some(p), Some(q)) = (&x.sub, &y.sub) {
                walk((p, a), (q, b), next, out);
                continue;
            }
            let at = *next..*next + x.bodies as usize;
            *next = at.end;
            if at.is_empty() || a.near(&b, 1e-10) {
                continue;
            }
            let by = b.then(&a.inverse());
            match out.last_mut() {
                Some((last, was)) if last.end == at.start && was.near(&by, 1e-10) => {
                    last.end = at.end;
                }
                _ => out.push((at, by)),
            }
        }
    }
    let mut out = vec![];
    let whole = Placement::IDENTITY;
    walk((from, whole), (to, whole), &mut 0, &mut out);
    out
}

/// A number that changes as anything in `inner` is put elsewhere.
pub fn places_mark(inner: &[InnerComponent]) -> u64 {
    use std::hash::{Hash, Hasher};
    fn walk(inner: &[InnerComponent], h: &mut std::collections::hash_map::DefaultHasher) {
        for i in inner {
            i.placement.translation.map(f64::to_bits).hash(h);
            i.placement.rotation.map(f64::to_bits).hash(h);
            walk(i.sub.as_deref().unwrap_or_default(), h);
        }
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    walk(inner, &mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A constraint said of the bodies its sides sit in misses by what it did
    /// said of its own, whatever kind it is.
    #[test]
    fn a_seated_constraint_misses_by_what_it_did() {
        let turned = |a: f64, at: DVec3| {
            Placement::new(
                DQuat::from_euler(glam::EulerRot::XYZ, a, 0.4 - a, 2.0 * a),
                at,
            )
        };
        let (first, second) = (
            turned(0.3, DVec3::new(4.0, -7.0, 2.0)),
            turned(-1.1, DVec3::new(-9.0, 1.0, 5.0)),
        );
        let (a, b) = (
            turned(0.9, DVec3::new(30.0, 2.0, -8.0)),
            turned(2.2, DVec3::new(-3.0, 12.0, 6.0)),
        );
        let point = Entity::Point {
            at: DVec3::new(1.0, 2.0, 3.0),
        };
        let line = Entity::Line {
            origin: DVec3::new(0.0, 5.0, 1.0),
            direction: DVec3::new(1.0, 2.0, -2.0).normalize(),
        };
        let plane = Entity::Plane {
            origin: DVec3::new(-2.0, 0.0, 4.0),
            normal: DVec3::new(0.0, 3.0, 4.0) / 5.0,
        };
        let pin = Entity::Cylinder {
            origin: DVec3::new(3.0, 3.0, 0.0),
            axis: DVec3::new(2.0, -1.0, 2.0) / 3.0,
            radius: 6.0,
        };
        let ball = Entity::Sphere {
            centre: DVec3::new(0.0, 8.0, -1.0),
            radius: 3.0,
        };
        let all = [&point, &line, &plane, &pin, &ball];
        let limits = |about: bool| Limits {
            least: Some(1.0),
            most: Some(2.0),
            about: about.then_some(Turning {
                point: [0.0; 3],
                direction: [1.0, 0.0, 0.0],
            }),
            ..Limits::default()
        };
        let mut tried = 0;
        for kind in MateKind::ALL {
            let pairs = all.iter().flat_map(|x| all.map(|y| (*x, y)));
            for (x, y) in pairs.chain([(&Entity::Whole, &Entity::Whole)]) {
                for limited_by in [None, Some(limits(false)), Some(limits(true))] {
                    let params = MateParams {
                        value: 7.0,
                        relative: turned(0.5, DVec3::ONE),
                        ..MateParams::default()
                    };
                    let made = match &limited_by {
                        Some(l) if kind.has_value() => limited(kind, x, y, &params, l).ok(),
                        Some(_) => None,
                        None => equations(kind, x, y, &params).ok().map(|e| (e, None)),
                    };
                    let Some((equations, limit)) = made else {
                        continue;
                    };
                    let c = Constraint {
                        first: 0,
                        second: 1,
                        equations,
                        limit,
                        ..Constraint::default()
                    };
                    let own = [a.then(&first), b.then(&second)];
                    let seated = c.seated(&first, &second);
                    let (was, now) = (c.residual(&own), seated.residual(&[a, b]));
                    assert_eq!(was.len(), now.len());
                    // a lock's miss is said in its second's frame
                    let size = |r: &[f64]| r.iter().map(|x| x * x).sum::<f64>().sqrt();
                    if kind != MateKind::Lock {
                        for (p, q) in was.iter().zip(&now) {
                            assert!((p - q).abs() < 1e-9, "{kind:?} {x:?} {y:?}: {p}, {q}");
                        }
                    } else {
                        assert!(size(&was) > 1.0 && size(&now) > 1.0);
                        // where it is met, so is it said of the others
                        let met = [own[0], own[0].then(&params.relative)];
                        assert!(size(&c.residual(&met)) < 1e-9);
                        let of = [a, met[1].then(&second.inverse())];
                        assert!(size(&seated.residual(&of)) < 1e-9);
                    }
                    assert_eq!(c.reads(&own).is_some(), seated.reads(&[a, b]).is_some());
                    if let (Some(p), Some(q)) = (c.reads(&own), seated.reads(&[a, b])) {
                        assert!((p - q).abs() < 1e-9, "{kind:?} {x:?} {y:?}: {p}, {q}");
                    }
                    tried += 1;
                }
            }
        }
        assert!(tried > 30, "{tried}");
    }
}
