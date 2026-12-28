//! A Cut's slices worked out before its turn.
//!
//! Every feature takes the whole part before it, so a timeline of cuts
//! builds one after another though most of them touch bodies of their own: a
//! third of the rebuild of a boat's structure went by with one to three
//! threads busy. What a Cut does to a body is a function of that body's
//! shape, the tool's and the Cut's id alone ([`crate::cut::sliced`]), and a
//! shape is never changed once made. So as a feature finishes, the Cuts
//! still to come are looked at, and each body one of them cuts that nothing
//! pending changes first is sliced by its tool then, on a thread that has
//! nothing to do.
//!
//! What comes out is only ever the slice the Cut would have made itself: at
//! its turn it takes one made of the very shapes it has ([`same`], by
//! address, held so that no other can have it) and makes any other. Which
//! bodies a pending feature changes is a guess that only says where to
//! start: a wrong one costs its slice's time, never the result. The order
//! features build in, what each is told and what is kept of it are as they
//! were, so undo, the rollback bar and a stop know nothing of this.

use crate::cut::{Cut, CutMode, sliced};
use crate::kept::{Again, same_shape};
use crate::{Bodies, Built, Feature, Pick, Profile};
use cad_model::{BuildError, Data, Document, ObjectId, Results};
use cad_occt::Cancel;
use cad_topo::NamedShape;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How many slices wait or are kept at once: enough for every thread, few
/// enough that what a wrong guess costs, and holds, stays small.
const MOST: usize = 48;

type Pieces = Result<Vec<NamedShape>, BuildError>;

enum State {
    /// Asked for, not started.
    Waiting,
    Running,
    Done(Pieces, Duration),
    /// Taken, or let go: whoever comes to it makes nothing.
    Gone,
}

/// One body sliced by one Cut's tool.
struct Slice {
    feature: u64,
    base: NamedShape,
    tool: NamedShape,
    state: Mutex<State>,
    changed: Condvar,
}

impl Slice {
    fn state(&self) -> MutexGuard<'_, State> {
        // a panic while it is held leaves a state that was whole
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn set(&self, state: State) {
        *self.state() = state;
        self.changed.notify_all();
    }

    /// Makes it, unless the Cut came to it first.
    ///
    /// Nothing in here may wait on rayon's pool: a thread waiting for this
    /// slice ([`Ahead::take`]) does nothing else meanwhile, and a thread
    /// making it that took up other work while it waited could take up the
    /// very Cut that waits for it. `sliced` runs on this thread and on
    /// OCCT's own.
    fn make(&self, cancel: &Cancel) {
        {
            let mut state = self.state();
            if !matches!(*state, State::Waiting) {
                return;
            }
            *state = State::Running;
        }
        let started = Instant::now();
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // its tool's faces meshed once for every body it cuts, as the
            // Cut keeps them (`cut::cut`)
            let _kept = cad_occt::surfaces::keep_polyhedra();
            sliced(self.feature, &self.base, &[&self.tool], false, true, cancel)
        }));
        // one that panicked is the Cut's to make, and to fail
        self.set(match made {
            Ok(made) => State::Done(made, started.elapsed()),
            Err(_) => State::Gone,
        });
    }
}

/// What a Cut's last build made of one body.
struct Had {
    base: NamedShape,
    tool: NamedShape,
    pieces: Vec<NamedShape>,
}

impl Had {
    fn is_of(&self, base: &NamedShape, tool: &NamedShape) -> bool {
        same(&self.base, base) && same(&self.tool, tool)
    }
}

/// A surface to come, and what it waits for to be tried.
struct Wait {
    id: ObjectId,
    /// Each body it takes edges of, and the feature that leaves it as it will
    /// be at its turn.
    bodies: Vec<(ObjectId, ObjectId)>,
    /// The sketches, curves and planes it uses.
    links: Vec<ObjectId>,
    asked: bool,
}

/// What `m` holds; a panic while it was held left it whole.
fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether two are one shape with one set of names: clones of one another.
fn same(a: &NamedShape, b: &NamedShape) -> bool {
    a.shares(b)
}

/// The slices a rebuild works out ahead of their Cuts; one a rebuild
/// ([`crate::Library`]).
#[derive(Default)]
pub struct Ahead {
    /// What the rebuild builds, in the timeline's order.
    plan: Mutex<Arc<[ObjectId]>>,
    /// Which bodies each feature changed when it last built, where its
    /// kind does not say.
    before: HashMap<ObjectId, Vec<ObjectId>>,
    slices: Mutex<HashMap<(u64, ObjectId), Arc<Slice>>>,
    /// Those the last rebuild made, by Cut and body: taken where the body and
    /// the tool are the very shapes they were.
    had: Mutex<HashMap<(u64, ObjectId), Had>>,
    /// What each Cut by a sketch or a plane last cut with.
    tools: Mutex<HashMap<u64, NamedShape>>,
    /// What features of several bodies last made of each.
    again: Mutex<HashMap<ObjectId, Box<Again>>>,
    /// Those guessed wrong that were being made as it showed: nobody takes
    /// them, but the rebuild's end waits for them.
    wrong: Mutex<Vec<Arc<Slice>>>,
    /// How long each Cut's longest slice took, of those made ahead, less
    /// what the Cut waited for it.
    spent: Mutex<HashMap<u64, Duration>>,
    /// The surfaces to come that are worth trying, and what each waits for.
    waits: Mutex<Option<Vec<Wait>>>,
    /// How long each one tried took.
    tried: Mutex<HashMap<ObjectId, Duration>>,
    stop: Cancel,
}

impl std::fmt::Debug for Ahead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ahead").finish_non_exhaustive()
    }
}

impl Ahead {
    /// Ready for a rebuild after `results`.
    pub fn after(results: &Results<Built>) -> Ahead {
        let before = results
            .built
            .iter()
            .filter_map(|(id, b)| match b.result.as_ref().ok().map(|r| &**r) {
                Some(Built::Solid { bodies, .. }) => Some((
                    *id,
                    bodies
                        .iter()
                        .filter(|b| b.changed_by == *id)
                        .map(|b| b.id)
                        .collect(),
                )),
                _ => None,
            })
            .collect();
        let mut ahead = Ahead::default();
        ahead.before = before;
        ahead
    }

    /// What the rebuild builds, in order.
    pub fn planned(&self, ids: Vec<ObjectId>) {
        *self.plan() = ids.into();
        *locked(&self.waits) = None;
    }

    /// The pieces Cut `feature` last made of `body` by `tool`, both as they
    /// were then.
    pub fn had(
        &self,
        feature: u64,
        body: ObjectId,
        base: &NamedShape,
        tool: &NamedShape,
        pieces: Vec<NamedShape>,
    ) {
        let had = Had {
            base: base.clone(),
            tool: tool.clone(),
            pieces,
        };
        locked(&self.had).insert((feature, body), had);
    }

    /// Cut `feature` last cut with `tool`, a shape it made.
    pub fn had_tool(&self, feature: u64, tool: &NamedShape) {
        locked(&self.tools).insert(feature, tool.clone());
    }

    /// `tool`, just made by Cut `feature`, or the one it last cut with where
    /// the two are the same to the bit: its slices are of that one.
    pub(crate) fn tool(&self, feature: u64, tool: NamedShape) -> NamedShape {
        match locked(&self.tools).get(&feature) {
            Some(had) if same_shape(had, &tool) => had.clone(),
            _ => tool,
        }
    }

    /// The pieces Cut `feature` last made of `body`, where it was `base` and
    /// the tool `tool`.
    pub(crate) fn again(
        &self,
        feature: u64,
        body: ObjectId,
        base: &NamedShape,
        tool: &NamedShape,
    ) -> Option<Vec<NamedShape>> {
        let had = locked(&self.had);
        let had = had.get(&(feature, body)).filter(|h| h.is_of(base, tool))?;
        Some(had.pieces.clone())
    }

    /// What `feature` last made of each of its bodies, for its build.
    pub(crate) fn keep(&self, feature: ObjectId, again: Box<Again>) {
        locked(&self.again).insert(feature, again);
    }

    /// The same, taken by its build.
    pub(crate) fn kept(&self, feature: ObjectId) -> Option<Box<Again>> {
        locked(&self.again).remove(&feature)
    }

    /// The token what is worked out ahead stops by.
    pub fn stop(&self) -> Cancel {
        self.stop.clone()
    }

    /// Every feature is decided: nothing is wanted ahead any more.
    pub fn decided(&self) {
        self.stop.cancel();
    }

    /// The surfaces to come that can be tried now: `ready` has the features
    /// that leave the bodies they take edges of as they will be at their
    /// turn, and the sketches they use. Each once.
    pub fn worth_trying(
        &self,
        doc: &Document<Feature>,
        ready: &dyn Fn(ObjectId) -> bool,
    ) -> Vec<ObjectId> {
        if rayon::current_num_threads() < 2 || self.stop.is_cancelled() {
            return vec![];
        }
        let mut waits = locked(&self.waits);
        let waits = waits.get_or_insert_with(|| self.waits_of(doc));
        let mut now = vec![];
        for w in waits.iter_mut().filter(|w| !w.asked) {
            if w.bodies.iter().all(|(_, f)| ready(*f)) && w.links.iter().all(|l| ready(*l)) {
                w.asked = true;
                now.push(w.id);
            }
        }
        now
    }

    /// The bodies `id` takes edges of, each as the feature that changed it
    /// last before `id` left it.
    pub fn bodies_for<'r>(
        &self,
        id: ObjectId,
        got: &dyn Fn(ObjectId) -> Option<&'r Built>,
    ) -> Option<Bodies> {
        let from = {
            let waits = locked(&self.waits);
            let wait = waits.as_ref()?.iter().find(|w| w.id == id)?;
            wait.bodies.clone()
        };
        from.into_iter()
            .map(|(body, feature)| got(feature)?.bodies()?.get(body).cloned())
            .collect::<Option<Vec<_>>>()
            .map(Bodies)
    }

    /// What each surface of the plan that Velarium solves from bodies'
    /// edges waits for; one is left out where some feature before it might
    /// have changed a body it uses and there is no telling.
    fn waits_of(&self, doc: &Document<Feature>) -> Vec<Wait> {
        let order = doc.built();
        let place: HashMap<ObjectId, usize> =
            order.iter().enumerate().map(|(k, id)| (*id, k)).collect();
        let plan = self.plan().clone();
        plan.iter()
            .filter_map(|id| {
                let o = doc.get(*id)?;
                if o.suppressed || o.left_out || o.bindings.failure.is_some() {
                    return None;
                }
                let (picked, bases) = edges_of(&o.data)?;
                let before = &order[..*place.get(id)?];
                let bodies = picked
                    .into_iter()
                    .map(|b| Some((b, self.left_by(doc, before, b)?)))
                    .collect::<Option<Vec<_>>>()?;
                let links = o.data.links();
                Some(Wait {
                    id: *id,
                    bodies,
                    links: links.into_iter().filter(|l| !bases.contains(l)).collect(),
                    asked: false,
                })
            })
            .collect()
    }

    /// The last of `before` that changed or made `body`, by what each did
    /// when it last built.
    fn left_by(
        &self,
        doc: &Document<Feature>,
        before: &[ObjectId],
        body: ObjectId,
    ) -> Option<ObjectId> {
        for id in before.iter().rev() {
            let Some(o) = doc.get(*id) else { continue };
            if o.suppressed || o.left_out {
                continue;
            }
            match self.before.get(id) {
                Some(changed) if changed.contains(&body) => return Some(*id),
                Some(_) => {}
                None if matches!(
                    o.data,
                    Feature::Sketch(_)
                        | Feature::Datum(_)
                        | Feature::ProjectedCurve(_)
                        | Feature::Bridge(_)
                ) => {}
                None => return None,
            }
        }
        None
    }

    /// `id` tried ahead of its turn, in `took`.
    pub fn tried(&self, id: ObjectId, took: Duration) {
        locked(&self.tried).insert(id, took);
    }

    /// How long `id` took, its own build `own` of it: what was worked out for
    /// it ahead too, not twice where it waited for that.
    pub fn took(&self, id: ObjectId, own: Duration) -> Duration {
        let spent = locked(&self.spent).get(&id.0).copied().unwrap_or_default();
        let tried = locked(&self.tried).get(&id).copied().unwrap_or_default();
        (own + spent).max(tried)
    }

    fn plan(&self) -> MutexGuard<'_, Arc<[ObjectId]>> {
        self.plan
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn slices(&self) -> MutexGuard<'_, HashMap<(u64, ObjectId), Arc<Slice>>> {
        self.slices
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Lets a slice guessed wrong go, `state` its own: one being made is
    /// left to end, none of it used.
    fn let_go(&self, slice: &Arc<Slice>, mut state: MutexGuard<'_, State>) {
        if matches!(*state, State::Running) {
            self.wrong
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(slice.clone());
        } else {
            *state = State::Gone;
        }
    }

    /// The bodies a pending feature may change; none where it is not known,
    /// which is as if it changed them all.
    fn changes(&self, id: ObjectId, feature: &Feature) -> Option<Vec<ObjectId>> {
        match feature {
            Feature::Sketch(_)
            | Feature::Datum(_)
            | Feature::ProjectedCurve(_)
            | Feature::Bridge(_)
            | Feature::Import(_)
            | Feature::OffsetSurface(_) => Some(vec![]),
            Feature::Cut(c) if !c.bodies.is_empty() && c.bodies.iter().all(|b| plain(*b)) => {
                Some(c.bodies.clone())
            }
            _ => self.before.get(&id).cloned(),
        }
    }

    /// `after` has finished and left `bodies`: starts the slices of the Cuts
    /// to come that nothing before them changes any more.
    pub fn look(&self, doc: &Document<Feature>, after: ObjectId, bodies: &Bodies) {
        let plan = self.plan().clone();
        let Some(at) = plan.iter().position(|id| *id == after) else {
            return;
        };
        if rayon::current_num_threads() < 2 || self.stop.is_cancelled() {
            return;
        }
        let mut changing: HashSet<ObjectId> = HashSet::new();
        for id in &plan[at + 1..] {
            let Some(o) = doc.get(*id) else { continue };
            if o.suppressed || o.left_out {
                continue;
            }
            if let Feature::Cut(c) = &o.data
                && o.bindings.failure.is_none()
                && let Some((tool, cut)) = whole(c)
                && !changing.contains(&tool)
                && let Some(tool) = bodies.get(tool)
            {
                for b in cut {
                    if !changing.contains(b)
                        && *b != tool.id
                        && let Some(base) = bodies.get(*b)
                        && !self.start(id.0, *b, &base.shape, &tool.shape)
                    {
                        return;
                    }
                }
            }
            match self.changes(*id, &o.data) {
                Some(those) => changing.extend(those),
                None => return,
            }
        }
    }

    /// Starts one, where it is not made already; whether there is room for
    /// more.
    fn start(&self, feature: u64, body: ObjectId, base: &NamedShape, tool: &NamedShape) -> bool {
        if let Some(had) = locked(&self.had).get(&(feature, body))
            && had.is_of(base, tool)
        {
            return true;
        }
        let mut slices = self.slices();
        if let Some(s) = slices.get(&(feature, body))
            && same(&s.base, base)
            && same(&s.tool, tool)
        {
            return true;
        }
        // boxes that miss one another are not cut (`cut::cut`)
        let (a, z) = crate::bodies::box_of(tool);
        let (p, q) = crate::bodies::box_of(base);
        if (0..3).any(|k| a[k] > q[k] || p[k] > z[k]) {
            return true;
        }
        match slices.get(&(feature, body)) {
            Some(wrong) => self.let_go(wrong, wrong.state()),
            None => {
                if slices.len() >= MOST {
                    return false;
                }
            }
        }
        let slice = Arc::new(Slice {
            feature,
            base: base.clone(),
            tool: tool.clone(),
            state: Mutex::new(State::Waiting),
            changed: Condvar::new(),
        });
        slices.insert((feature, body), slice.clone());
        drop(slices);
        let stop = self.stop.clone();
        rayon::spawn(move || slice.make(&stop));
        true
    }

    /// `body`'s slice by Cut `feature`'s `tool`, where it was made ahead of
    /// these very shapes, waited for where it is being made; none where the
    /// Cut is to make it.
    pub(crate) fn take(
        &self,
        feature: u64,
        body: ObjectId,
        base: &NamedShape,
        tool: &NamedShape,
        cancel: &Cancel,
    ) -> Option<Pieces> {
        let slice = self.slices().remove(&(feature, body))?;
        let mut state = slice.state();
        if !same(&slice.base, base) || !same(&slice.tool, tool) {
            self.let_go(&slice, state);
            return None;
        }
        let waited = Instant::now();
        while matches!(*state, State::Running) {
            if cancel.is_cancelled() {
                return Some(Err(BuildError::cancelled()));
            }
            state = slice
                .changed
                .wait_timeout(state, Duration::from_millis(5))
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        match std::mem::replace(&mut *state, State::Gone) {
            // stopped as nothing was wanted ahead, not by the Cut's own stop
            State::Done(Err(e), _) if e.cancelled => None,
            State::Done(made, took) => {
                let mut spent = locked(&self.spent);
                let longest = spent.entry(feature).or_default();
                *longest = took.saturating_sub(waited.elapsed()).max(*longest);
                Some(made)
            }
            _ => None,
        }
    }
}

/// The rebuild is over: what nobody took is let go, and what is being made
/// is stopped and waited for, so that nothing of it runs on.
impl Drop for Ahead {
    fn drop(&mut self) {
        self.stop.cancel();
        let slices = std::mem::take(&mut *self.slices());
        let wrong = std::mem::take(
            self.wrong
                .get_mut()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        for slice in slices.into_values().chain(wrong) {
            let mut state = slice.state();
            while matches!(*state, State::Running) {
                state = slice
                    .changed
                    .wait_timeout(state, Duration::from_millis(5))
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .0;
            }
            *state = State::Gone;
        }
    }
}

/// The bodies whose edges a surface that Velarium solves takes, and what it
/// builds on: none of any other feature, nor of one that takes no body's
/// edge, which waits for nothing but its sketches as it is.
fn edges_of(f: &Feature) -> Option<(Vec<ObjectId>, &[ObjectId])> {
    let (picks, bases): (Vec<&Pick>, &[ObjectId]) = match f {
        Feature::Fill(f) if f.velar => (
            f.edges.iter().map(|m| &m.curve).chain(&f.guides).collect(),
            &f.bases,
        ),
        Feature::Boundary(b) if b.skin.is_some() => {
            (b.curves().map(|m| &m.curve).collect(), &b.bases)
        }
        Feature::Loft(l) if l.skin.is_some() && l.surface => {
            let rows = l.profiles.iter().map(|p| match p {
                Profile::Curve(m) => Some(&m.curve),
                _ => None,
            });
            let mut picks = rows.collect::<Option<Vec<_>>>()?;
            picks.extend(&l.guides);
            (picks, &l.bases)
        }
        _ => return None,
    };
    let mut bodies = vec![];
    for p in picks {
        if let Pick::Element { target } = p
            && !bodies.contains(&target.body)
        {
            bodies.push(target.body);
        }
    }
    (!bodies.is_empty() && !bases.is_empty()).then_some((bodies, bases))
}

/// Whether a pick names one body, not all a pattern made (found at the
/// feature's turn, `resolve::bodies_each`).
fn plain(id: ObjectId) -> bool {
    crate::bodies::made_by_of(id).is_none()
}

/// The tool's body and those cut, of a Cut whose slices are its bodies' by
/// a whole body (`cut::cut` slices each so): one of picked bodies by a body
/// picked; none of any other, which it reads more for.
fn whole(c: &Cut) -> Option<(ObjectId, &[ObjectId])> {
    match (&c.mode, &c.tool) {
        (CutMode::Standard, Some(Pick::Body { body })) if !c.bodies.is_empty() => {
            (plain(*body) && c.bodies.iter().all(|b| plain(*b))).then_some((*body, &c.bodies[..]))
        }
        _ => None,
    }
}
