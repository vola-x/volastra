//! A part's mass, centre of mass and inertia from its bodies': what Mass Properties shows and what an extension
//! asks for (`part.mass`), a flight analysis's weight and balance.
//!
//! The engine gives each body's geometry at unit density: its volume, its
//! centre and its inertia tensor about that centre (mm⁵), along the part's
//! axes. A body's material gives the density; here they become kilograms
//! and kg·mm², and bodies combine about their common centre by the
//! parallel-axis rule. Millimetres and kilograms throughout; kg·m² only at
//! the edges (the panel, the extension protocol), by [`to_kg_m2`].
//!
//! A tensor is the inertia tensor itself (L = I·ω): its products are
//! -∫xy dm, as the engine gives them (`part.mass_properties`). CAD programs
//! often show the products the other way round, +∫xy dm ("positive tensor
//! notation"), as flight-dynamics texts write Ixz: [`product`] gives them
//! so.
//!
//! **A mass typed over the material's** ([`MassOverride`]):
//! a bought part (a battery, a motor) weighs what its maker says, and a
//! body modelled solid may stand for a shell (a canopy). A body can carry
//! its mass and, axis by axis, its centre, as Override Mass
//! Properties does for a whole part; per body here, as the app's parts
//! are multi-body. The rules ([`MassOverride::apply`]):
//!
//! - **Mass**: the body's tensor about its own centre is scaled by the
//!   ratio of the typed mass to the material's, as if the body were of a
//!   uniform density that gives that mass; with no material's to scale
//!   (none, or a surface) it is the engine's tensor per unit measure
//!   times the mass: a solid of uniform density, a surface a shell of
//!   uniform weight per area.
//! - **Centre**: the body's tensor about its centre goes with the centre
//!   typed (the body's spread, carried there), and the part's inertia
//!   moves it from the typed centre by the parallel-axis rule ([`combine`]).
//!   Not the computed tensor moved to the typed centre by the rule: that
//!   adds m·d² of spread the body does not have; a weight that sits
//!   towards one end is more concentrated, not less (a rod's mass at one
//!   end has no inertia about its centre; computed, mL²/12; moved, mL²/3).

use serde::{Deserialize, Serialize};

/// A symmetric 3x3 tensor, rows along the part's X, Y and Z.
pub type Tensor = [[f64; 3]; 3];

/// kg·mm² to kg·m².
pub const KG_MM2_TO_KG_M2: f64 = 1e-6;

/// A density in kg/m³ as kg/mm³.
pub fn per_mm3(kg_per_m3: f64) -> f64 {
    kg_per_m3 * 1e-9
}

/// kg from a density (kg/m³) and a volume (mm³).
pub fn mass_of(kg_per_m3: f64, volume_mm3: f64) -> f64 {
    per_mm3(kg_per_m3) * volume_mm3
}

pub fn scaled(t: &Tensor, k: f64) -> Tensor {
    t.map(|row| row.map(|v| v * k))
}

pub fn to_kg_m2(t: &Tensor) -> Tensor {
    scaled(t, KG_MM2_TO_KG_M2)
}

fn add(a: &Tensor, b: &Tensor) -> Tensor {
    let mut out = *a;
    for (i, row) in out.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v += b[i][j];
        }
    }
    out
}

/// The parallel-axis rule: a tensor about a body's centre of mass, moved
/// to a point `d` away from it (`d` = the centre minus the point):
/// I + m(|d|²E − d dᵀ).
pub fn moved(about_centre: &Tensor, mass: f64, d: [f64; 3]) -> Tensor {
    let r2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    let mut out = *about_centre;
    for (i, row) in out.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            let e = if i == j { r2 } else { 0.0 };
            *v += mass * (e - d[i] * d[j]);
        }
    }
    out
}

/// A tensor along axes turned by `r`: R I Rᵀ (a part's, as its component
/// sits in an assembly).
pub fn turned(t: &Tensor, r: glam::DQuat) -> Tensor {
    let r = glam::DMat3::from_quat(r);
    // symmetric: its rows are its columns
    let i = glam::DMat3::from_cols_array_2d(t);
    (r * i * r.transpose()).to_cols_array_2d()
}

/// A body's mass properties: kg, mm, kg·mm² about `centre`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MassBody {
    pub mass: f64,
    pub centre: [f64; 3],
    pub inertia: Tensor,
}

impl MassBody {
    /// From the engine's unit-density geometry (a volume in mm³, a
    /// tensor in mm⁵) and a density in kg/m³.
    pub fn of(kg_per_m3: f64, volume: f64, centre: [f64; 3], unit_inertia: &Tensor) -> Self {
        let rho = per_mm3(kg_per_m3);
        MassBody {
            mass: rho * volume,
            centre,
            inertia: scaled(unit_inertia, rho),
        }
    }

    /// The same without what is empty in it, of the density it has. None
    /// where nothing would be left.
    pub fn less(&self, kg_per_m3: f64, empty: &Empty) -> Option<Self> {
        let hole = MassBody::of(kg_per_m3, empty.volume, empty.centre, &empty.inertia);
        let mass = self.mass - hole.mass;
        if mass.is_nan() || mass <= 0.0 {
            return None;
        }
        let centre =
            [0, 1, 2].map(|i| (self.mass * self.centre[i] - hole.mass * hole.centre[i]) / mass);
        let about = |b: &MassBody| {
            moved(
                &b.inertia,
                b.mass,
                [0, 1, 2].map(|i| b.centre[i] - centre[i]),
            )
        };
        Some(MassBody {
            mass,
            centre,
            inertia: add(&about(self), &scaled(&about(&hole), -1.0)),
        })
    }
}

/// How a body is 3D printed, as a slicer's settings say it:
/// what its weight hangs on besides its shape. Lengths in mm.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Printed {
    /// Lines round each layer's outline.
    pub walls: u32,
    /// How wide a line is.
    pub line: f64,
    /// Solid layers under a surface that faces up, and over one that faces down.
    pub top: u32,
    pub bottom: u32,
    /// How high a layer is.
    pub layer: f64,
    /// The share of the rest that is plastic, 0 to 1.
    pub infill: f64,
}

impl Default for Printed {
    /// What slicers start with for a 0.4 mm nozzle.
    fn default() -> Self {
        Printed {
            walls: 2,
            line: 0.42,
            top: 5,
            bottom: 3,
            layer: 0.2,
            infill: 0.15,
        }
    }
}

impl Printed {
    /// From one line to the next: a line's sides are round, so lines side by
    /// side are laid into each other by what the rounds leave empty.
    pub fn spacing(&self) -> f64 {
        (self.line - self.layer * (1.0 - std::f64::consts::FRAC_PI_4)).max(0.0)
    }

    /// How far in its infill starts: the middle of where the last wall and the
    /// first line inside it are laid into each other.
    pub fn wall(&self) -> f64 {
        match self.walls {
            0 => 0.0,
            n => self.line / 2.0 + (f64::from(n) - 0.5) * self.spacing(),
        }
    }

    /// How thick its walls are together, side to side, as slicers say it.
    pub fn thickness(&self) -> f64 {
        match self.walls {
            0 => 0.0,
            n => self.line + (f64::from(n) - 1.0) * self.spacing(),
        }
    }
}

/// How much of a body its material fills, where it is not
/// solid.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Fill {
    Printed(Printed),
    /// The same share all through, 0 to 1: a foamed metal.
    Share {
        share: f64,
    },
}

/// The part's axis a body is printed along, upwards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintAxis {
    X,
    Y,
    #[default]
    Z,
}

impl PrintAxis {
    pub const ALL: [PrintAxis; 3] = [PrintAxis::X, PrintAxis::Y, PrintAxis::Z];

    pub fn along(self) -> [f64; 3] {
        match self {
            PrintAxis::X => [1.0, 0.0, 0.0],
            PrintAxis::Y => [0.0, 1.0, 0.0],
            PrintAxis::Z => [0.0, 0.0, 1.0],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            PrintAxis::X => "X",
            PrintAxis::Y => "Y",
            PrintAxis::Z => "Z",
        }
    }
}

/// Where a printed body has no plastic, as the engine works it out: a volume
/// in mm³, its centre in mm, and its inertia tensor about that centre at unit
/// density, as a body's own are given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Empty {
    pub volume: f64,
    pub centre: [f64; 3],
    pub inertia: Tensor,
}

/// A body's mass and centre typed over what its material gives: kg, and mm in the part's frame axis by axis; what is
/// not typed is computed. Kept by the engine with the body's material
/// (`part.set_bodies`), saved with the part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MassOverride {
    /// kg; None: the material's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass: Option<f64>,
    /// mm along X, Y and Z; None: the computed centre's.
    #[serde(default, skip_serializing_if = "no_axis")]
    pub centre: [Option<f64>; 3],
    /// The part's axis it is 3D printed along; None: Z. Typed
    /// over nothing: a printed material's weight hangs on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print: Option<PrintAxis>,
}

fn no_axis(c: &[Option<f64>; 3]) -> bool {
    c.iter().all(Option::is_none)
}

impl MassOverride {
    /// Nothing said: no record at all.
    pub fn is_empty(&self) -> bool {
        !self.typed() && self.print.is_none()
    }

    /// Whether its mass or its centre is typed.
    pub fn typed(&self) -> bool {
        self.mass.is_some() || !no_axis(&self.centre)
    }

    /// Whether the centre is typed on any axis.
    pub fn moves_centre(&self) -> bool {
        !no_axis(&self.centre)
    }

    /// Itself, or None when neither its mass nor its centre is typed.
    pub fn some_typed(self) -> Option<Self> {
        self.typed().then_some(self)
    }

    /// Itself, or None when nothing is said.
    pub fn some(self) -> Option<Self> {
        (!self.is_empty()).then_some(self)
    }

    /// A body's mass properties with what is typed over them (the module's
    /// rules): `computed` is what its material gives (None: no material,
    /// or a surface), `centre` the engine's centre (of its volume or
    /// area), `per_unit` the engine's tensor at unit density divided by
    /// its volume (mm³) or area (mm²): the tensor of a kilogram spread
    /// evenly through it, mm². None when it still has no mass.
    pub fn apply(
        &self,
        computed: Option<MassBody>,
        centre: [f64; 3],
        per_unit: Option<Tensor>,
    ) -> Option<MassBody> {
        let computed = computed.filter(|c| c.mass > 0.0);
        let mass = self
            .mass
            .or(computed.map(|c| c.mass))
            .filter(|m| m.is_finite() && *m > 0.0)?;
        let inertia = match computed {
            Some(c) => scaled(&c.inertia, mass / c.mass),
            // a point mass when the engine gives no measure to spread it by
            None => scaled(&per_unit.unwrap_or_default(), mass),
        };
        let base = computed.map_or(centre, |c| c.centre);
        Some(MassBody {
            mass,
            centre: [0, 1, 2].map(|i| self.centre[i].unwrap_or(base[i])),
            inertia,
        })
    }
}

/// The engine's tensor at unit density divided by the body's volume or
/// area: a kilogram spread evenly through it (mm²). None for a body with
/// no measure.
pub fn per_unit(unit_inertia: &Tensor, measure: f64) -> Option<Tensor> {
    (measure > 0.0).then(|| scaled(unit_inertia, 1.0 / measure))
}

/// Bodies together: their mass, its centre and the inertia about that
/// centre. None when they weigh nothing.
pub fn combine<'a>(bodies: impl IntoIterator<Item = &'a MassBody>) -> Option<MassBody> {
    let bodies: Vec<&MassBody> = bodies.into_iter().filter(|b| b.mass > 0.0).collect();
    let mass: f64 = bodies.iter().map(|b| b.mass).sum();
    if mass <= 0.0 {
        return None;
    }
    let mut centre = [0.0; 3];
    for b in &bodies {
        for (c, x) in centre.iter_mut().zip(b.centre) {
            *c += b.mass * x / mass;
        }
    }
    let mut inertia = [[0.0; 3]; 3];
    for b in &bodies {
        let d = [0, 1, 2].map(|i| b.centre[i] - centre[i]);
        inertia = add(&inertia, &moved(&b.inertia, b.mass, d));
    }
    Some(MassBody {
        mass,
        centre,
        inertia,
    })
}

/// A product of inertia as CAD programs and flight-dynamics texts give it,
/// +∫ij dm: the tensor's entry the other way round.
pub fn product(t: &Tensor, i: usize, j: usize) -> f64 {
    -t[i][j]
}

/// The principal moments, smallest first (Px ≤ Py ≤ Pz), and
/// their axes: unit vectors in the part's frame, a right-handed set.
/// Jacobi rotations: a symmetric 3x3 settles in a few sweeps.
pub fn principal(t: &Tensor) -> ([f64; 3], [[f64; 3]; 3]) {
    let mut a = *t;
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let scale = (0..3)
        .map(|i| a[i][i].abs())
        .fold(0.0, f64::max)
        .max(1e-300);
    for _ in 0..50 {
        let off = a[0][1].abs() + a[0][2].abs() + a[1][2].abs();
        if off <= 1e-15 * scale {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() <= 1e-300 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            // the smaller root (0.0's signum is 1)
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            // A' = Jᵀ A J, J the rotation in the (p, q) plane
            for row in a.iter_mut() {
                let (akp, akq) = (row[p], row[q]);
                row[p] = c * akp - s * akq;
                row[q] = s * akp + c * akq;
            }
            let (rp, rq) = (a[p], a[q]);
            a[p] = [0, 1, 2].map(|k| c * rp[k] - s * rq[k]);
            a[q] = [0, 1, 2].map(|k| s * rp[k] + c * rq[k]);
            for row in v.iter_mut() {
                let (vp, vq) = (row[p], row[q]);
                row[p] = c * vp - s * vq;
                row[q] = s * vp + c * vq;
            }
        }
    }
    // columns of v are the axes
    let mut order = [0usize, 1, 2];
    order.sort_by(|&x, &y| a[x][x].total_cmp(&a[y][y]));
    let moments = order.map(|k| a[k][k]);
    let mut axes = order.map(|k| [v[0][k], v[1][k], v[2][k]]);
    // right-handed: the third is the first across the second
    let [x, y, _] = axes;
    axes[2] = [
        x[1] * y[2] - x[2] * y[1],
        x[2] * y[0] - x[0] * y[2],
        x[0] * y[1] - x[1] * y[0],
    ];
    (moments, axes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * b.abs().max(1.0)
    }

    fn close_tensor(a: &Tensor, b: &Tensor) -> bool {
        (0..3).all(|i| (0..3).all(|j| close(a[i][j], b[i][j])))
    }

    /// A box's tensor about its centre, per unit density: V(b² + c²)/12 ...
    fn box_tensor(a: f64, b: f64, c: f64) -> Tensor {
        let v = a * b * c;
        [
            [v * (b * b + c * c) / 12.0, 0.0, 0.0],
            [0.0, v * (a * a + c * c) / 12.0, 0.0],
            [0.0, 0.0, v * (a * a + b * b) / 12.0],
        ]
    }

    #[test]
    fn a_steel_cube_in_kilograms_and_kg_m2() {
        // a 10 mm steel cube: 7.85 g; m·a²/6 about its centre
        let b = MassBody::of(7850.0, 1000.0, [0.0; 3], &box_tensor(10.0, 10.0, 10.0));
        assert!(close(b.mass, 0.00785));
        let i = to_kg_m2(&b.inertia);
        assert!(close(i[0][0], 0.00785 * 0.01 * 0.01 / 6.0), "{i:?}");
        assert!(close(mass_of(1000.0, 1e6), 1.0), "a litre of water");
    }

    #[test]
    fn the_parallel_axis_rule() {
        // a point mass 2 kg at (3, 4, 0) mm, about the origin
        let p = moved(&[[0.0; 3]; 3], 2.0, [3.0, 4.0, 0.0]);
        assert!(close_tensor(
            &p,
            &[[32.0, -24.0, 0.0], [-24.0, 18.0, 0.0], [0.0, 0.0, 50.0]]
        ));
        assert_eq!(product(&p, 0, 1), 24.0, "+∫xy dm");
    }

    /// Two halves of a box put together are the whole box: its mass, its
    /// centre and its tensor about the centre.
    #[test]
    fn halves_combine_into_the_whole() {
        let rho = 2700.0;
        // 20 x 10 x 6 mm, its halves along x at x = ±5
        let half = |x: f64| {
            MassBody::of(
                rho,
                10.0 * 10.0 * 6.0,
                [x, 7.0, -1.0],
                &box_tensor(10.0, 10.0, 6.0),
            )
        };
        let whole = combine(&[half(-5.0), half(5.0)]).unwrap();
        let want = MassBody::of(
            rho,
            20.0 * 10.0 * 6.0,
            [0.0, 7.0, -1.0],
            &box_tensor(20.0, 10.0, 6.0),
        );
        assert!(close(whole.mass, want.mass));
        assert_eq!(whole.centre, want.centre);
        assert!(close_tensor(&whole.inertia, &want.inertia), "{whole:?}");
        // nothing weighed: no centre, no inertia
        let none = MassBody {
            mass: 0.0,
            ..half(0.0)
        };
        assert_eq!(combine(&[none]), None);
        assert_eq!(combine(&[]), None);
    }

    /// A typed mass scales the body's tensor about its own centre by the
    /// masses' ratio; its centre stays.
    #[test]
    fn a_typed_mass_scales_the_inertia_about_the_body_s_centre() {
        let (v, unit) = (20.0 * 10.0 * 6.0, box_tensor(20.0, 10.0, 6.0));
        let computed = MassBody::of(2700.0, v, [1.0, 2.0, 3.0], &unit);
        let over = MassOverride {
            mass: Some(computed.mass * 2.5),
            ..Default::default()
        };
        let got = over
            .apply(Some(computed), [1.0, 2.0, 3.0], per_unit(&unit, v))
            .unwrap();
        assert!(close(got.mass, computed.mass * 2.5));
        assert_eq!(got.centre, computed.centre);
        assert!(close_tensor(&got.inertia, &scaled(&computed.inertia, 2.5)));
        // the same as the body in a material 2.5 times as dense
        let denser = MassBody::of(2700.0 * 2.5, v, [1.0, 2.0, 3.0], &unit);
        assert!(close_tensor(&got.inertia, &denser.inertia), "{got:?}");
        // nothing typed: what the material gives
        let none = MassOverride::default();
        assert!(none.is_empty() && none.some().is_none());
        assert_eq!(
            none.apply(Some(computed), [1.0, 2.0, 3.0], None),
            Some(computed)
        );
    }

    /// With no material's to scale, a typed mass spreads evenly: through a
    /// solid's volume, over a surface's area (a shell).
    #[test]
    fn a_typed_mass_without_a_material_spreads_evenly() {
        let (v, unit) = (1000.0, box_tensor(10.0, 10.0, 10.0));
        let over = MassOverride {
            mass: Some(0.18),
            ..Default::default()
        };
        let got = over.apply(None, [0.0; 3], per_unit(&unit, v)).unwrap();
        // 0.18 kg in a litre's thousandth: 180000 kg/m³
        let even = MassBody::of(0.18 / 1e-6, v, [0.0; 3], &unit);
        assert!(close(got.mass, 0.18));
        assert!(close_tensor(&got.inertia, &even.inertia), "{got:?}");
        // a square shell 10 x 10 in the XY plane: by area, its tensor per
        // unit area A(a²)/12 about X and Y, A(2a²)/12 about Z
        let a = 10.0;
        let area = a * a;
        let plate = [
            [area * a * a / 12.0, 0.0, 0.0],
            [0.0, area * a * a / 12.0, 0.0],
            [0.0, 0.0, area * 2.0 * a * a / 12.0],
        ];
        let shell = over
            .apply(None, [0.0, 0.0, 5.0], per_unit(&plate, area))
            .unwrap();
        assert!(close(shell.inertia[2][2], 0.18 * 2.0 * a * a / 12.0));
        assert_eq!(shell.centre, [0.0, 0.0, 5.0]);
        // only a centre typed, and no material: still no mass
        let centre_only = MassOverride {
            mass: None,
            centre: [None, None, Some(4.0)],
            ..Default::default()
        };
        assert_eq!(centre_only.apply(None, [0.0; 3], per_unit(&unit, v)), None);
        assert_eq!(
            MassOverride {
                mass: Some(0.0),
                ..Default::default()
            }
            .apply(None, [0.0; 3], None),
            None,
            "nothing weighs nothing"
        );
        // a point mass when there is nothing to spread it through
        let point = over.apply(None, [1.0, 0.0, 0.0], None).unwrap();
        assert_eq!(point.inertia, [[0.0; 3]; 3]);
    }

    /// A typed centre carries the body's tensor with it: the part's
    /// inertia moves it from there by the parallel-axis rule, exactly as
    /// if the body had been built there; axes not typed stay computed.
    #[test]
    fn a_typed_centre_moves_the_body_s_weight_and_its_spread() {
        let rho = 2700.0;
        let unit = box_tensor(10.0, 10.0, 6.0);
        let body = |c: [f64; 3]| MassBody::of(rho, 600.0, c, &unit);
        let other = body([30.0, 0.0, 0.0]);
        let over = MassOverride {
            mass: None,
            centre: [None, Some(-12.0), Some(4.0)],
            ..Default::default()
        };
        let moved = over
            .apply(Some(body([0.0, 7.0, 0.0])), [0.0, 7.0, 0.0], None)
            .unwrap();
        assert_eq!(moved.centre, [0.0, -12.0, 4.0], "x stays computed");
        assert_eq!(moved.inertia, body([0.0; 3]).inertia, "its own spread");
        let together = combine(&[moved, other]).unwrap();
        let built_there = combine(&[body([0.0, -12.0, 4.0]), other]).unwrap();
        assert!(close(together.mass, built_there.mass));
        assert_eq!(together.centre, built_there.centre);
        assert!(close_tensor(&together.inertia, &built_there.inertia));
        assert!(over.moves_centre());
    }

    /// On the wire and in the part's file: kg and mm, what is not typed
    /// left out.
    #[test]
    fn an_override_on_the_wire() {
        let o = MassOverride {
            mass: Some(0.18),
            centre: [None, None, Some(30.5)],
            ..Default::default()
        };
        let v = serde_json::to_value(o).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"mass": 0.18, "centre": [null, null, 30.5]})
        );
        assert_eq!(serde_json::from_value::<MassOverride>(v).unwrap(), o);
        let mass_only = MassOverride {
            mass: Some(0.01),
            ..Default::default()
        };
        let v = serde_json::to_value(mass_only).unwrap();
        assert_eq!(v, serde_json::json!({"mass": 0.01}));
        assert_eq!(
            serde_json::from_value::<MassOverride>(serde_json::json!({})).unwrap(),
            MassOverride::default()
        );
    }

    /// An L of two boxes (the kernel test's), off-diagonal products and
    /// all: its principal moments are the tensor's eigenvalues and its
    /// axes diagonalise it.
    #[test]
    fn principal_moments_and_axes() {
        let a = MassBody::of(
            1e9,
            3000.0,
            [15.0, 35.0, 5.0],
            &box_tensor(30.0, 10.0, 10.0),
        );
        let b = MassBody::of(1e9, 2000.0, [5.0, 50.0, 5.0], &box_tensor(10.0, 20.0, 10.0));
        let l = combine(&[a, b]).unwrap();
        assert_eq!(l.centre, [11.0, 41.0, 5.0]);
        let want = [
            [403333.333333, 180000.0, 0.0],
            [180000.0, 403333.333333, 0.0],
            [0.0, 0.0, 723333.333333],
        ];
        assert!(
            (0..3).all(|i| (0..3).all(|j| (l.inertia[i][j] - want[i][j]).abs() < 1e-3)),
            "{:?}",
            l.inertia
        );
        let (m, axes) = principal(&l.inertia);
        assert!(close(m[0], 403333.333333333 - 180000.0), "{m:?}");
        assert!(close(m[1], 403333.333333333 + 180000.0), "{m:?}");
        assert!(close(m[2], 723333.333333333), "{m:?}");
        // I·v = λv for each axis
        for (k, v) in axes.iter().enumerate() {
            for i in 0..3 {
                let iv: f64 = (0..3).map(|j| l.inertia[i][j] * v[j]).sum();
                assert!((iv - m[k] * v[i]).abs() < 1e-6 * m[2], "axis {k}: {axes:?}");
            }
        }
        // a box's own axes, smallest first
        let (m, axes) = principal(&box_tensor(10.0, 20.0, 30.0));
        assert_eq!(m, [250000.0, 500000.0, 650000.0]);
        assert_eq!(axes[0].map(f64::abs), [0.0, 0.0, 1.0]);
    }
}
