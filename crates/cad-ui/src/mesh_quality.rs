//! How finely the 3D view meshes parts and a drawing draws its curves
//! (Settings): Simple, a level on a slider; Advanced, the numbers the engine
//! takes. The view's Medium is what the app always asked for; a drawing's
//! Medium draws a big model's curves coarser as the view meshes a big body
//! coarser. Each is this computer's, whatever part is open, so Settings
//! keeps them. No GPUI.

use cad_protocol::methods::drawing::CurveFineness;
use cad_protocol::methods::shape::Fineness;
use cad_render::effects::Quality;
use serde::{Deserialize, Serialize};

/// The view's meshes in numbers: how far a facet may lie from the surface
/// (mm), how far it may turn from the one beside it (degrees), and what a
/// big body's deviation may grow to: its box's diagonal over `per_size`
/// (0: never coarser).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeshNumbers {
    pub deviation: f64,
    pub angle: f64,
    pub per_size: f64,
}

/// A drawing's curves in numbers: how far a drawn curve that is neither a
/// line, an arc nor an ellipse may lie from the true one (mm), and what it
/// may grow to on a big model, its box's diagonal over `per_size` (0:
/// never coarser).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CurveNumbers {
    pub deviation: f64,
    pub per_size: f64,
}

/// Each number's bounds, (least, most): a value typed is held within them.
pub const DEVIATION: (f64, f64) = (0.001, 10.0);
pub const ANGLE: (f64, f64) = (0.5, 45.0);
pub const PER_SIZE: (f64, f64) = (0.0, 1_000_000.0);

/// What the view's meshes were before there was a setting, and Medium
/// still: 0.05 mm, FreeCAD's angle from it (0.1 rad), a body down to its
/// size over 5000.
const VIEW_DEVIATION: f64 = 0.05;

/// The view's meshes at a level.
pub fn mesh_preset(level: Quality) -> MeshNumbers {
    match level {
        Quality::Low => MeshNumbers {
            deviation: 0.2,
            angle: 15.0,
            per_size: 1000.0,
        },
        // as the app always meshed: FreeCAD's angle from 0.05 mm is 0.1
        // rad, shown to two decimals
        Quality::Medium => MeshNumbers {
            deviation: VIEW_DEVIATION,
            angle: 5.73,
            per_size: Fineness::PER_SIZE,
        },
        Quality::High => MeshNumbers {
            deviation: 0.02,
            angle: 4.0,
            per_size: 10_000.0,
        },
    }
}

/// A component drawn Fast in an assembly, for a part used
/// many times over whose detail nobody looks at: a facet up to 0.5 mm off
/// and 30° from the next, a big body coarser past its size over 200.
pub const FAST: MeshNumbers = MeshNumbers {
    deviation: 0.5,
    angle: 30.0,
    per_size: 200.0,
};

/// What Fast asks, never finer than `linear` and `fineness`, the view's
/// Normal: each number the coarser of the two.
pub fn fast_of(linear: f64, fineness: Option<Fineness>) -> (f64, Option<Fineness>) {
    let angle = fineness
        .and_then(|f| f.max_angle)
        .map_or(FAST.angle, |a| a.max(FAST.angle));
    let per_size = match fineness.map(|f| f.per_size) {
        Some(p) if p > 0.0 => p.min(FAST.per_size),
        _ => FAST.per_size,
    };
    (
        linear.max(FAST.deviation),
        Some(Fineness {
            max_angle: Some(angle),
            per_size,
        }),
    )
}

/// A drawing's curves at a level.
pub fn curve_preset(level: Quality) -> CurveNumbers {
    match level {
        Quality::Low => CurveNumbers {
            deviation: 0.05,
            per_size: 2000.0,
        },
        // the engine's 0.01 mm, coarser only on a model over half a metre,
        // where the view's meshes are too
        Quality::Medium => CurveNumbers {
            deviation: 0.01,
            per_size: 25_000.0,
        },
        Quality::High => CurveNumbers {
            deviation: 0.002,
            per_size: 0.0,
        },
    }
}

/// Settings' Mesh quality (Appearance › 3D view).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MeshQuality {
    /// The numbers below, else the level's.
    pub advanced: bool,
    /// "low", "medium" or "high" (`effects::Quality`'s ids).
    pub level: String,
    pub numbers: MeshNumbers,
}

impl Default for MeshQuality {
    fn default() -> Self {
        MeshQuality {
            advanced: false,
            level: Quality::Medium.id().into(),
            numbers: mesh_preset(Quality::Medium),
        }
    }
}

impl MeshQuality {
    pub fn level(&self) -> Quality {
        Quality::parse(&self.level).unwrap_or_default()
    }

    /// The numbers it meshes at.
    pub fn in_use(&self) -> MeshNumbers {
        if self.advanced {
            self.numbers
        } else {
            mesh_preset(self.level())
        }
    }

    /// What a mesh is asked at: the linear deflection and how finely past
    /// it. Medium's numbers ask as the app always did, nothing more, so
    /// the meshes are those it always made.
    pub fn asked(&self) -> (f64, Option<Fineness>) {
        let n = self.in_use();
        if n == mesh_preset(Quality::Medium) {
            return (VIEW_DEVIATION, None);
        }
        (
            n.deviation,
            Some(Fineness {
                max_angle: Some(n.angle),
                per_size: n.per_size,
            }),
        )
    }

    /// Switches to Advanced (its numbers the level's, to start from) or back
    /// to the level, which stays as it was.
    pub fn set_advanced(&mut self, on: bool) {
        if on && !self.advanced {
            self.numbers = mesh_preset(self.level());
        }
        self.advanced = on;
    }

    /// Sets one number, by its key's last part, within its bounds; false
    /// for a key it has not.
    pub fn set_number(&mut self, which: &str, value: f64) -> bool {
        let n = &mut self.numbers;
        match which {
            "deviation" => n.deviation = within(value, DEVIATION),
            "angle" => n.angle = within(value, ANGLE),
            "per_size" => n.per_size = within(value, PER_SIZE).round(),
            _ => return false,
        }
        true
    }

    pub fn number(&self, which: &str) -> Option<f64> {
        let n = &self.numbers;
        Some(match which {
            "deviation" => n.deviation,
            "angle" => n.angle,
            "per_size" => n.per_size,
            _ => return None,
        })
    }
}

/// Settings' Curve quality (Drawings).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CurveQuality {
    pub advanced: bool,
    pub level: String,
    pub numbers: CurveNumbers,
}

impl Default for CurveQuality {
    fn default() -> Self {
        CurveQuality {
            advanced: false,
            level: Quality::Medium.id().into(),
            numbers: curve_preset(Quality::Medium),
        }
    }
}

impl CurveQuality {
    pub fn level(&self) -> Quality {
        Quality::parse(&self.level).unwrap_or_default()
    }

    pub fn in_use(&self) -> CurveNumbers {
        if self.advanced {
            self.numbers
        } else {
            curve_preset(self.level())
        }
    }

    /// What a projection is asked to draw its curves at.
    pub fn asked(&self) -> CurveFineness {
        let n = self.in_use();
        CurveFineness {
            tolerance: n.deviation,
            per_size: n.per_size,
        }
    }

    pub fn set_advanced(&mut self, on: bool) {
        if on && !self.advanced {
            self.numbers = curve_preset(self.level());
        }
        self.advanced = on;
    }

    pub fn set_number(&mut self, which: &str, value: f64) -> bool {
        let n = &mut self.numbers;
        match which {
            "deviation" => n.deviation = within(value, DEVIATION),
            "per_size" => n.per_size = within(value, PER_SIZE).round(),
            _ => return false,
        }
        true
    }

    pub fn number(&self, which: &str) -> Option<f64> {
        let n = &self.numbers;
        Some(match which {
            "deviation" => n.deviation,
            "per_size" => n.per_size,
            _ => return None,
        })
    }
}

/// A number's step for its spinner, up or down: a deviation halves or
/// doubles, an angle moves a degree, a size ratio halves or doubles (from
/// nought to 1000).
pub fn stepped(which: &str, value: f64, up: bool) -> f64 {
    match which {
        "angle" => (value + if up { 1.0 } else { -1.0 }).round(),
        "per_size" if value <= 0.0 => {
            if up {
                1000.0
            } else {
                0.0
            }
        }
        "per_size" => {
            let v = if up { value * 2.0 } else { value / 2.0 };
            if v < 1000.0 { 0.0 } else { v.round() }
        }
        _ => {
            if up {
                value * 2.0
            } else {
                value / 2.0
            }
        }
    }
}

fn within(v: f64, (lo, hi): (f64, f64)) -> f64 {
    if v.is_finite() { v.clamp(lo, hi) } else { lo }
}

/// The deflection `asked` comes to on something `diagonal` across, the
/// engine's rule: doubled while it stays within the diagonal over
/// `per_size` (0: as asked). The engine's own is the one that meshes; this
/// says in Settings what a body of a size gets.
pub fn for_size(asked: f64, diagonal: f64, per_size: f64) -> f64 {
    let mut d = asked;
    if per_size <= 0.0 {
        return d;
    }
    while diagonal.is_finite() && d * 2.0 <= diagonal / per_size {
        d *= 2.0;
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medium_asks_as_cad_always_did() {
        let q = MeshQuality::default();
        assert_eq!(q.asked(), (0.05, None));
        // Advanced at Medium's numbers is Medium
        let mut a = q.clone();
        a.set_advanced(true);
        assert_eq!(a.numbers, mesh_preset(Quality::Medium));
        assert_eq!(a.asked(), (0.05, None));
        // a number changed asks for it, and the rest as shown
        a.set_number("deviation", 0.1);
        assert_eq!(
            a.asked(),
            (
                0.1,
                Some(Fineness {
                    max_angle: Some(5.73),
                    per_size: 5000.0
                })
            )
        );
    }

    #[test]
    fn a_level_asks_its_numbers() {
        let q = MeshQuality {
            level: "low".into(),
            ..Default::default()
        };
        let (linear, fine) = q.asked();
        assert_eq!(linear, 0.2);
        assert_eq!(
            fine,
            Some(Fineness {
                max_angle: Some(15.0),
                per_size: 1000.0
            })
        );
        // coarser to finer
        let dev = |l| mesh_preset(l).deviation;
        assert!(dev(Quality::Low) > dev(Quality::Medium));
        assert!(dev(Quality::Medium) > dev(Quality::High));
        let tol = |l| curve_preset(l).deviation;
        assert!(tol(Quality::Low) > tol(Quality::Medium));
        assert!(tol(Quality::Medium) > tol(Quality::High));
    }

    #[test]
    fn advanced_starts_from_the_level_and_back_keeps_it() {
        let mut q = MeshQuality {
            level: "high".into(),
            ..Default::default()
        };
        q.set_advanced(true);
        assert_eq!(q.numbers, mesh_preset(Quality::High));
        q.set_number("angle", 90.0);
        assert_eq!(q.numbers.angle, ANGLE.1);
        q.set_advanced(false);
        assert_eq!(q.in_use(), mesh_preset(Quality::High));
        // the numbers typed are kept for the next time
        assert_eq!(q.numbers.angle, ANGLE.1);
        assert!(!q.set_number("nothing", 1.0));
        assert!(q.set_number("deviation", f64::NAN));
        assert_eq!(q.numbers.deviation, DEVIATION.0);
    }

    #[test]
    fn a_drawings_medium_draws_a_big_model_coarser() {
        let c = CurveQuality::default();
        let f = c.asked();
        assert_eq!(f.tolerance, 0.01);
        // a part a few hundred millimetres across as always; a model of
        // metres coarser, by doublings
        assert_eq!(for_size(f.tolerance, 300.0, f.per_size), 0.01);
        assert_eq!(for_size(f.tolerance, 3000.0, f.per_size), 0.08);
        assert_eq!(for_size(f.tolerance, 3000.0, 0.0), 0.01);
        // the view's rule, the engine's
        assert_eq!(for_size(0.05, 9000.0, 5000.0), 1.6);
    }

    #[test]
    fn spinners_step_each_number_its_own_way() {
        assert_eq!(stepped("deviation", 0.05, true), 0.1);
        assert_eq!(stepped("deviation", 0.05, false), 0.025);
        assert_eq!(stepped("angle", 5.73, true), 7.0);
        assert_eq!(stepped("per_size", 5000.0, true), 10_000.0);
        assert_eq!(stepped("per_size", 1000.0, false), 0.0);
        assert_eq!(stepped("per_size", 0.0, true), 1000.0);
    }

    #[test]
    fn settings_saved_before_read_as_medium() {
        let q: MeshQuality = serde_json::from_str("{}").unwrap();
        assert_eq!(q, MeshQuality::default());
        let c: CurveQuality = serde_json::from_str(r#"{"level": "low"}"#).unwrap();
        assert_eq!(c.in_use(), curve_preset(Quality::Low));
    }
}
