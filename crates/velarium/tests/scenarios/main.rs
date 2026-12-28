//! Velarium's scenarios: every
//! surface a fix has been made for, generated, and all of them checked
//! together on every change to Velarium, so a fix for one cannot quietly
//! undo another.
//!
//! No scenario is fitted. Each is a family swept over its proportions, run
//! through the one route code ([`route`]) and held to what is true of it
//! whatever the code does, never to numbers it once came to:
//!
//! - **The exact surface where there is one** (a cone, a cylinder, a sphere,
//!   a rolling ball's fillet), through every route that takes its boundary:
//!   the skin (Loft, Boundary through one direction, Velar between two
//!   chains) and the four-sided fill (Velar round a loop, Boundary in two
//!   directions). Both held to the exact surface are held to each other.
//! - **The same surface however it is asked** ([`invariance`]): moved and
//!   turned, its curves in the other order or run the other way, a loop
//!   started elsewhere, a side cut in two.
//! - **The same surface either side of each switch in the code**
//!   ([`gates`]): guided or not, two sections or three, open or closed, a
//!   side in contact, hinted or tangent to the surface's own face. A switch
//!   that changes the answer where the shape asks the same is a case fitted.
//! - **Where there is no exact surface, against what the ends build alone**
//!   ([`construction`]): the plate keeps the construction where it is fair
//!   (ends flared out) and evens it where it rings (a fairing's tight nose).
//!   A wing's root joined to a hole in a wall, its sections
//!   stadiums or faired, straight and raked, nowhere folds, whole round its
//!   nose and in halves each side of it, guided along the nose and not; its
//!   halves each say the guide along the nose is a side of theirs (what
//!   bounds both by the guide's own curve), lie within the guide's tolerance
//!   of each other along it and (the stadiums') meet there in one tangent
//!   plane. Each half as a four-sided fill is held to its sides and their
//!   faces.
//!
//! A scenario of a fault still open is `#[ignore]`d with the reason, asserting
//! what is wanted: `cargo test -p velarium --release -- --ignored` shows where
//! each stands. Run on every change to Velarium (`make velarium`).

mod construction;

mod exact;
mod gates;
mod invariance;
mod measure;
mod route;
mod shape;
mod walls;

use velarium::Error;

/// How far a surface may lie off the exact one, mm: Velarium's tolerance is
/// a tenth of a micron; the refit onto a light net, and sampled boundaries,
/// leave less than this.
pub const EXACT: f64 = 1e-3;

/// One family's cases, each measure against its limit: every case failing
/// is listed together, so one run shows the whole family's state.
pub struct Cases {
    family: &'static str,
    failed: Vec<String>,
}

impl Cases {
    pub fn new(family: &'static str) -> Cases {
        Cases {
            family,
            failed: vec![],
        }
    }

    /// The case's measure `got` is at most `limit`.
    pub fn at_most(&mut self, case: &str, what: &str, got: f64, limit: f64) {
        let ok = got <= limit;
        println!(
            "{} {:<60} {what:<28} {got:>12.6} {} {limit}",
            self.family,
            case,
            if ok { "≤" } else { "> FAILS" }
        );
        if !ok {
            self.failed
                .push(format!("{case}: {what} {got:.6} over {limit}"));
        }
    }

    /// The case's measure `got` is at least `limit`.
    pub fn at_least(&mut self, case: &str, what: &str, got: f64, limit: f64) {
        let ok = got >= limit;
        println!(
            "{} {:<60} {what:<28} {got:>12.6} {} {limit}",
            self.family,
            case,
            if ok { "≥" } else { "< FAILS" }
        );
        if !ok {
            self.failed
                .push(format!("{case}: {what} {got:.6} under {limit}"));
        }
    }

    /// The case built; a refusal is a failure of its own.
    pub fn built<T>(&mut self, case: &str, made: Result<T, Error>) -> Option<T> {
        match made {
            Ok(t) => Some(t),
            Err(e) => {
                println!("{} {case:<60} refused: {e}", self.family);
                self.failed.push(format!("{case}: refused: {e}"));
                None
            }
        }
    }

    pub fn done(self) {
        assert!(
            self.failed.is_empty(),
            "{}: {} failing\n{}",
            self.family,
            self.failed.len(),
            self.failed.join("\n")
        );
    }
}
