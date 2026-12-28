//! OCCT work that cannot be stopped from inside, run apart so a cancel
//! answers at once.
//!
//! OCCT 8.0.1's fillet takes a progress range but never asks it whether to
//! stop (measured: no `UserBreak` in a 12-edge or a 164-edge fillet, where a
//! boolean asks hundreds of times and meshing tens). The app's OCCT asks
//! between a fillet's stripes and
//! corners and while an offset intersects and trims (patches 0052 and 0053), but one stripe's walk or one pair of faces still asks
//! nothing. Such a call runs on a thread apart (one of a few kept
//! waiting): the task waits for it or for its cancel token, whichever
//! comes first, and a cancelled call's result is dropped when it comes. A
//! call that never comes back is the deadline's (the engine's Stop, 3.1).
//!
//! A call left running keeps a core busy until OCCT returns. Each is kept
//! here by name until it ends, and the engine says which still run long
//! after their stop (`overdue`): where OCCT should be made
//! to ask, found on real parts rather than guessed.

use cad_occt::{Cancel, OcctError, Operation, Shape};
use cad_topo::NamedShape;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

type Job = Box<dyn FnOnce() + Send>;

/// Threads waiting for work: a call taken apart goes to one of them,
/// never paying for a thread of its own (a thread made per call cost the
/// fillet tens of microseconds, and much more on a busy machine). One
/// still busy with work a stop abandoned is not among them: another is
/// made.
static IDLE: Mutex<Vec<Sender<Job>>> = Mutex::new(Vec::new());

fn worker() -> std::io::Result<Sender<Job>> {
    let (tx, rx) = channel::<Job>();
    let back = tx.clone();
    std::thread::Builder::new()
        .name("cad-occt-apart".into())
        .spawn(move || {
            while let Ok(job) = rx.recv() {
                job();
                IDLE.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(back.clone());
            }
        })?;
    Ok(tx)
}

/// Hands `job` to an idle thread, or a new one.
fn hand(job: Job) -> bool {
    let idle = IDLE.lock().unwrap_or_else(|e| e.into_inner()).pop();
    let tx = match idle {
        Some(tx) => tx,
        None => match worker() {
            Ok(tx) => tx,
            Err(_) => return false,
        },
    };
    tx.send(job).is_ok()
}

/// How often a wait looks at the cancel token.
const LOOK: Duration = Duration::from_micros(500);

/// How many calls run apart now, abandoned ones too: a process that ends
/// while one is inside OCCT has C++'s statics torn down under it, so a
/// test or a program that cancelled one waits for them (`settle`).
static RUNNING: Mutex<usize> = Mutex::new(0);
static SETTLED: Condvar = Condvar::new();

/// Waits, at most `within`, until no call runs apart; whether none does.
pub fn settle(within: Duration) -> bool {
    let running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    let (left, _) = SETTLED
        .wait_timeout_while(running, within, |n| *n > 0)
        .unwrap_or_else(|e| e.into_inner());
    *left == 0
}

/// A call a stop left running: what it is, when it was left, when it ended.
struct Left {
    name: &'static str,
    at: Instant,
    ended: Arc<OnceLock<Instant>>,
    /// Said to be still running (`Overdue::Running`): its end is said too.
    said: bool,
}

static LEFT: Mutex<Vec<Left>> = Mutex::new(Vec::new());

/// What [`overdue`] reports of a call a stop left running.
#[derive(Clone, Debug, PartialEq)]
pub enum Overdue {
    /// Still inside OCCT this long after its stop.
    Running { name: &'static str, after: Duration },
    /// Said to be running, it has now ended, this long after its stop.
    Ended { name: &'static str, after: Duration },
}

/// The calls a stop left running that still run `after` it, each said once,
/// and the end of each so said once it comes. Calls that end sooner are
/// forgotten unsaid: OCCT asked to stop soon enough.
pub fn overdue(after: Duration) -> Vec<Overdue> {
    let mut left = LEFT.lock().unwrap_or_else(|e| e.into_inner());
    let mut said = Vec::new();
    left.retain_mut(|l| match l.ended.get() {
        Some(end) => {
            if l.said {
                said.push(Overdue::Ended {
                    name: l.name,
                    after: end.saturating_duration_since(l.at),
                });
            }
            false
        }
        None => {
            let running = l.at.elapsed();
            if !l.said && running >= after {
                l.said = true;
                said.push(Overdue::Running {
                    name: l.name,
                    after: running,
                });
            }
            true
        }
    });
    said
}

/// Runs `work` on a thread apart and waits for it, or for `cancel`:
/// `None` when cancelled first. `name` says what it is where it runs on
/// long after its stop (`overdue`): the operation, never a feature or part.
pub fn apart<T: Send + 'static>(
    cancel: &Cancel,
    name: &'static str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    if cancel.is_cancelled() {
        return None;
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let ended = Arc::new(OnceLock::new());
    let ends = ended.clone();
    *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    let handed = hand(Box::new(move || {
        let _ = tx.send(work());
        let _ = ends.set(Instant::now());
        let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        *running -= 1;
        SETTLED.notify_all();
    }));
    if !handed {
        *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        return None;
    }
    loop {
        match rx.recv_timeout(LOOK) {
            Ok(v) => return Some(v),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if cancel.is_cancelled() {
                    LEFT.lock().unwrap_or_else(|e| e.into_inner()).push(Left {
                        name,
                        at: Instant::now(),
                        ended,
                        said: false,
                    });
                    return None;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
}

/// `work`, a boolean or a slice, given the shapes of `taking_part`: apart
/// where one has a freeform face. OCCT asks whether to stop between the pairs
/// a boolean meets and never inside one, and an edge that all but lies on a
/// freeform face, over a long way, has kept one pair busy for minutes. It only reads the shapes, as it does while other
/// features build beside it. Flat and round faces are met in closed form, at
/// once: those run here.
pub(crate) fn stoppable(
    cancel: &Cancel,
    name: &'static str,
    taking_part: &[&NamedShape],
    work: impl FnOnce(&[&Shape]) -> cad_occt::Result<Operation> + Send + 'static,
) -> cad_occt::Result<Operation> {
    if !taking_part.iter().any(|n| crate::shell::is_freeform(n)) {
        let shapes: Vec<&Shape> = taking_part.iter().map(|n| &n.shape).collect();
        return work(&shapes);
    }
    let own: Vec<Shape> = taking_part.iter().map(|n| n.shape.clone()).collect();
    match apart(cancel, name, move || work(&own.iter().collect::<Vec<_>>())) {
        Some(made) => made,
        None if cancel.is_cancelled() => Err(OcctError::Cancelled),
        // no thread to run it on, or it died there
        None => Err(OcctError::Failed(format!("{name} did not run"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `overdue` says of the call this test left, by its own name: the
    /// list is the process's, and other tests leave calls in it too.
    fn mine(after: Duration) -> Vec<Overdue> {
        overdue(after)
            .into_iter()
            .filter(|o| match o {
                Overdue::Running { name, .. } | Overdue::Ended { name, .. } => {
                    *name == "a test's long call"
                }
            })
            .collect()
    }

    /// One of these tests at a time: `overdue` forgets what it says, and
    /// `settle` waits for every call in the process, so the other test's
    /// look at what is overdue said, and forgot, this one's ended call.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A call a stop left is said once while it runs on, once when it ends,
    /// and the stop is answered at once all the same.
    #[test]
    fn a_call_left_running_long_after_its_stop_is_said_while_it_runs_and_when_it_ends() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let cancel = Cancel::new();
        let stopper = {
            let cancel = cancel.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(20));
                cancel.cancel();
            })
        };
        let t0 = Instant::now();
        let made = apart(&cancel, "a test's long call", || {
            std::thread::sleep(Duration::from_millis(400));
        });
        assert!(made.is_none(), "stopped");
        assert!(
            t0.elapsed() < Duration::from_millis(300),
            "answered at once"
        );
        stopper.join().unwrap();
        let running = mine(Duration::from_millis(50));
        assert!(running.is_empty(), "not long yet: {running:?}");
        std::thread::sleep(Duration::from_millis(100));
        let running = mine(Duration::from_millis(50));
        assert!(
            matches!(running.as_slice(), [Overdue::Running { .. }]),
            "{running:?}"
        );
        assert!(mine(Duration::from_millis(50)).is_empty(), "said once");
        assert!(settle(Duration::from_secs(5)));
        let ended = mine(Duration::from_millis(50));
        assert!(
            matches!(ended.as_slice(), [Overdue::Ended { after, .. }] if *after >= Duration::from_millis(300)),
            "{ended:?}"
        );
        assert!(mine(Duration::ZERO).is_empty(), "forgotten once said");
    }

    /// A call that ends soon after its stop is forgotten unsaid.
    #[test]
    fn a_call_that_ends_soon_after_its_stop_is_never_said() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let cancel = Cancel::new();
        let stopper = {
            let cancel = cancel.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(10));
                cancel.cancel();
            })
        };
        let made = apart(&cancel, "a test's quick call", || {
            std::thread::sleep(Duration::from_millis(60));
        });
        assert!(made.is_none(), "stopped");
        stopper.join().unwrap();
        assert!(settle(Duration::from_secs(5)));
        let quick = |o: &Overdue| matches!(o, Overdue::Running { name, .. } | Overdue::Ended { name, .. } if *name == "a test's quick call");
        let said = overdue(Duration::from_secs(60));
        assert!(!said.iter().any(quick), "{said:?}");
        let said = overdue(Duration::ZERO);
        assert!(!said.iter().any(quick), "forgotten: {said:?}");
    }

    /// A boolean with a freeform face in it that never asks whether to stop is
    /// stopped at once, as one pair of faces can keep OCCT for minutes; one of flat faces alone runs here, asked as ever.
    #[test]
    fn a_boolean_that_never_asks_is_stopped_at_once() {
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let flat = Shape::plane_face([0.0; 3], [0.0, 0.0, 1.0], 5.0).unwrap();
        let bend = [0.0, 0.0, 0.0, 4.0, 3.0, 0.0, 9.0, 0.0, 0.0];
        let bent = cad_occt::fills::bezier_edge(&bend).unwrap().shape;
        let swept = cad_occt::prism(&bent, [0.0, 0.0, 5.0], &Cancel::new()).unwrap();
        let [flat, freeform] = [flat, swept.shape].map(|s| NamedShape::roots(1, s).unwrap());
        let none = || Err(OcctError::Failed("nothing".into()));

        let here = std::thread::current().id();
        let on = |taking_part: &[&NamedShape]| {
            let (tx, rx) = channel();
            let _ = stoppable(&Cancel::new(), "a test's boolean", taking_part, move |_| {
                tx.send(std::thread::current().id()).unwrap();
                none()
            });
            rx.recv().unwrap()
        };
        assert_eq!(on(&[&flat]), here);
        assert_ne!(on(&[&flat, &freeform]), here);

        let cancel = Cancel::new();
        let stop = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            stop.cancel();
        });
        let at = Instant::now();
        let answer = stoppable(&cancel, "a test's boolean", &[&freeform], move |_| {
            std::thread::sleep(Duration::from_secs(3));
            none()
        });
        assert_eq!(answer.unwrap_err(), OcctError::Cancelled);
        assert!(at.elapsed() < Duration::from_secs(1));
        assert!(settle(Duration::from_secs(30)));
    }
}
