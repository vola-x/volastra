//! Velarium's surfaces, each kept with all it was solved from.
//!
//! A feature builds again whenever the part before it changes, whether what
//! changed is anything to it or not: a hole moved at the top of a hull's
//! timeline solved every Velar and Loft below it again, seconds of them, for
//! the same curves. The solver is a function of the numbers it is given and
//! nothing else, so what it made of them once is what it makes of them
//! again, to the bit. An answer is taken only for the very same numbers,
//! every one of them compared by its bits, and no surface is changed by it:
//! where one number differs in its last place, it is solved.
//!
//! One asked for while it is being solved is waited for, so a Velar tried
//! ahead of its turn (`ahead.rs`) and the Velar itself solve it once.

use glam::DVec3;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use velarium::{
    Error, Fill, Guide, Options, Section, Side, Skin, SkinOptions, SkinReport, fair::Fairness,
};

/// How much is kept in all, the numbers solved from and what was made of
/// them: some hundreds of surfaces. Past it, those asked for longest ago go.
const MOST_BYTES: usize = 64 << 20;

/// All that goes into a solve, each number by its bits, each list by its
/// length first, so two alike were given the same.
#[derive(Default, PartialEq, Eq)]
struct Given(Vec<u64>);

// Each struct is taken apart whole, no `..`: a field added to what Velarium
// is given does not compile until it is written here too.
impl Given {
    fn number(&mut self, x: f64) {
        self.0.push(x.to_bits());
    }

    fn count(&mut self, n: usize) {
        self.0.push(n as u64);
    }

    fn flag(&mut self, b: bool) {
        self.0.push(u64::from(b));
    }

    fn numbers(&mut self, v: &[f64]) {
        self.count(v.len());
        self.0.extend(v.iter().map(|x| x.to_bits()));
    }

    fn points(&mut self, v: &[DVec3]) {
        self.count(v.len());
        for p in v {
            self.0.extend(p.to_array().map(f64::to_bits));
        }
    }

    fn maybe<T: ?Sized>(&mut self, x: Option<&T>, write: impl FnOnce(&mut Self, &T)) {
        self.flag(x.is_some());
        if let Some(x) = x {
            write(self, x);
        }
    }

    fn side(&mut self, side: &Side) {
        let Side {
            points,
            normals,
            beside,
            curvature,
            params,
            knots,
            degree,
            contact,
        } = side;
        self.points(points);
        self.maybe(normals.as_deref(), Self::points);
        self.maybe(beside.as_deref(), Self::points);
        self.maybe(curvature.as_deref(), |g, forms| {
            g.count(forms.len());
            for f in forms {
                g.0.extend(f.map(f64::to_bits));
            }
        });
        self.maybe(params.as_deref(), Self::numbers);
        self.maybe(knots.as_deref(), Self::numbers);
        self.maybe(degree.as_ref(), |g, d| g.count(*d));
        self.flag(*contact);
    }

    fn sides(&mut self, sides: &[Side]) {
        self.count(sides.len());
        for s in sides {
            self.side(s);
        }
    }

    fn of_fill(sides: &[Side], guides: &[Guide], options: &Options) -> Given {
        let Options {
            degree,
            tolerance,
            angle_tolerance,
            curvature_tolerance,
            min_spans,
            max_spans,
            across_spans,
            tangent_weight,
            fairing_rounds,
            fairness,
            damping,
            trimmed,
            open,
            light,
            relax_within,
        } = options;
        let mut g = Given::default();
        g.sides(sides);
        g.count(guides.len());
        for Guide { points } in guides {
            g.points(points);
        }
        for n in [degree, min_spans, max_spans, across_spans, fairing_rounds] {
            g.count(*n);
        }
        for x in [
            tolerance,
            angle_tolerance,
            curvature_tolerance,
            tangent_weight,
            damping,
        ] {
            g.number(*x);
        }
        g.flag(match fairness {
            Fairness::Harmonic => false,
            Fairness::Variation => true,
        });
        for b in [trimmed, open, light] {
            g.flag(*b);
        }
        g.maybe(relax_within.as_ref(), |g, x| g.number(*x));
        g
    }

    fn of_skin(sections: &[Section], guides: &[Guide], options: &SkinOptions) -> Given {
        let SkinOptions {
            tolerance,
            angle_tolerance,
            curvature_tolerance,
            max_spans,
            start_tension,
            end_tension,
            even,
        } = options;
        let mut g = Given::default();
        g.count(sections.len());
        for Section { parts, joints } in sections {
            g.sides(parts);
            g.count(joints.len());
            for j in joints {
                g.maybe(j.as_ref(), |g, b| g.flag(*b));
            }
        }
        g.count(guides.len());
        for Guide { points } in guides {
            g.points(points);
        }
        for x in [
            tolerance,
            angle_tolerance,
            curvature_tolerance,
            start_tension,
            end_tension,
        ] {
            g.number(*x);
        }
        g.count(*max_spans);
        g.flag(*even);
        g
    }
}

enum State<T> {
    Solving,
    Solved(Arc<Result<T, Error>>),
    /// Its solve never came back (a panic): whoever waits solves it.
    Lost,
}

struct Slot<T> {
    state: Mutex<State<T>>,
    changed: Condvar,
}

impl<T> Slot<T> {
    fn state(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, state: State<T>) {
        *self.state() = state;
        self.changed.notify_all();
    }

    /// The answer, waited for where it is being solved; none, lost.
    fn wait(&self) -> Option<Arc<Result<T, Error>>> {
        let mut state = self.state();
        loop {
            match &*state {
                State::Solved(x) => return Some(x.clone()),
                State::Lost => return None,
                State::Solving => {
                    state = self
                        .changed
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            }
        }
    }
}

struct Entry<T> {
    given: Arc<Given>,
    slot: Arc<Slot<T>>,
    bytes: usize,
    /// When it was last asked for, by the table's own count.
    used: u64,
}

/// The answers of one of Velarium's solvers.
struct Table<T> {
    entries: Vec<Entry<T>>,
    asked: u64,
}

impl<T> Table<T> {
    const fn new() -> Self {
        Table {
            entries: Vec::new(),
            asked: 0,
        }
    }
}

/// Marks a solve lost unless it was set: a panic never leaves a waiter
/// waiting.
struct Lost<'a, T>(&'a Slot<T>);

impl<T> Drop for Lost<'_, T> {
    fn drop(&mut self) {
        let mut state = self.0.state();
        if matches!(*state, State::Solving) {
            *state = State::Lost;
            self.0.changed.notify_all();
        }
    }
}

/// What `solve` makes of `given`: as it was made before, or made now and
/// kept, `size` saying how many bytes it holds.
fn answer<T>(
    table: &Mutex<Table<T>>,
    given: Given,
    size: impl FnOnce(&T) -> usize,
    solve: impl FnOnce() -> Result<T, Error>,
) -> Arc<Result<T, Error>> {
    let locked = || table.lock().unwrap_or_else(PoisonError::into_inner);
    let given = Arc::new(given);
    let slot = {
        let mut t = locked();
        t.asked += 1;
        let now = t.asked;
        if let Some(e) = t.entries.iter_mut().find(|e| e.given == given) {
            e.used = now;
            let slot = e.slot.clone();
            drop(t);
            if let Some(x) = slot.wait() {
                return x;
            }
            // lost: solved here, for this asker alone
            return Arc::new(solve());
        }
        let slot = Arc::new(Slot {
            state: Mutex::new(State::Solving),
            changed: Condvar::new(),
        });
        t.entries.push(Entry {
            given: given.clone(),
            slot: slot.clone(),
            bytes: given.0.len() * 8,
            used: now,
        });
        slot
    };
    let lost = Lost(&slot);
    let made = Arc::new(solve());
    let bytes = given.0.len() * 8 + made.as_ref().as_ref().map_or(64, size);
    slot.set(State::Solved(made.clone()));
    drop(lost);
    let mut t = locked();
    if let Some(e) = t.entries.iter_mut().find(|e| Arc::ptr_eq(&e.slot, &slot)) {
        e.bytes = bytes;
    }
    t.entries
        .retain(|e| !matches!(*e.slot.state(), State::Lost));
    let mut held: usize = t.entries.iter().map(|e| e.bytes).sum();
    while held > MOST_BYTES {
        let oldest = t
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(*e.slot.state(), State::Solved(_)))
            .min_by_key(|(_, e)| e.used)
            .map(|(k, _)| k);
        let Some(k) = oldest else { break };
        held -= t.entries.swap_remove(k).bytes;
    }
    made
}

fn bytes_of(s: &velarium::Surface) -> usize {
    8 * (s.knots_u.len() + s.knots_v.len() + 3 * s.poles.len())
}

/// [`velarium::fill_through`], kept.
pub(crate) fn fill(
    sides: &[Side],
    guides: &[Guide],
    options: &Options,
) -> Arc<Result<Fill, Error>> {
    static FILLS: Mutex<Table<Fill>> = Mutex::new(Table::new());
    answer(
        &FILLS,
        Given::of_fill(sides, guides, options),
        |f| 1024 + bytes_of(&f.surface),
        || velarium::fill_through(sides, guides, options),
    )
}

/// [`velarium::skin`], kept.
pub(crate) fn skin(
    sections: &[Section],
    guides: &[Guide],
    options: &SkinOptions,
) -> Arc<Result<Skin, Error>> {
    static SKINS: Mutex<Table<Skin>> = Mutex::new(Table::new());
    let size = |s: &Skin| {
        let Skin {
            patches,
            closed: _,
            report: SkinReport { .. },
        } = s;
        1024 + patches
            .iter()
            .map(|p| {
                let runs = p.first.iter().chain(&p.last);
                bytes_of(&p.surface) + runs.map(|r| 16 * r.t.len()).sum::<usize>()
            })
            .sum::<usize>()
    };
    answer(
        &SKINS,
        Given::of_skin(sections, guides, options),
        size,
        || velarium::skin(sections, guides, options),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn given(x: f64) -> Given {
        let mut g = Given::default();
        g.numbers(&[x, 2.0]);
        g
    }

    #[test]
    fn an_answer_is_kept_for_the_very_same_numbers_and_no_others() {
        let table = Mutex::new(Table::new());
        let solves = AtomicUsize::new(0);
        let ask = |x: f64| {
            let made = answer(
                &table,
                given(x),
                |_| 8,
                || {
                    solves.fetch_add(1, Ordering::SeqCst);
                    Ok(x)
                },
            );
            made.as_ref().as_ref().ok().copied()
        };
        assert_eq!(ask(1.0), Some(1.0));
        assert_eq!(ask(1.0), Some(1.0));
        assert_eq!(solves.load(Ordering::SeqCst), 1);
        // one that differs in its last place is another
        assert_eq!(ask(1.0f64.next_up()), Some(1.0f64.next_up()));
        assert_eq!(solves.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn one_being_solved_is_waited_for_and_one_lost_is_solved_again() {
        let table = Mutex::new(Table::new());
        let solves = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    let made = answer(
                        &table,
                        given(3.0),
                        |_| 8,
                        || {
                            solves.fetch_add(1, Ordering::SeqCst);
                            std::thread::sleep(std::time::Duration::from_millis(30));
                            Ok(3.0)
                        },
                    );
                    assert_eq!(made.as_ref().as_ref().ok(), Some(&3.0));
                });
            }
        });
        assert_eq!(solves.load(Ordering::SeqCst), 1);
        let lost = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            answer(&table, given(4.0), |_| 8, || panic!("a solve that fails"))
        }));
        assert!(lost.is_err());
        let made = answer(&table, given(4.0), |_| 8, || Ok(4.0));
        assert_eq!(made.as_ref().as_ref().ok(), Some(&4.0));
    }

    /// A list's length goes before it: points moved from one side to the
    /// next are not the same sides.
    #[test]
    fn where_one_list_ends_and_the_next_begins_is_part_of_it() {
        let side = |n: usize| Side {
            points: vec![DVec3::ZERO; n],
            normals: None,
            beside: None,
            curvature: None,
            params: None,
            knots: None,
            degree: None,
            contact: false,
        };
        let options = Options::default();
        let of = |a, b| Given::of_fill(&[side(a), side(b)], &[], &options);
        assert!(of(2, 3) == of(2, 3));
        assert!(of(2, 3) != of(3, 2));
    }
}
