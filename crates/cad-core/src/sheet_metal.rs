//! A bend's arithmetic: how long it is in the
//! flat, and the rules that say so. Shared by the engine, which lays the flat
//! out with it, and the app, which shows it.
//!
//! A bend turns by its angle from flat, so a right-angle flange is 90° and a
//! closed hem 180°. Millimetres and degrees, as a user types them; radians
//! only inside. With `θ` the angle in radians, `r` the inner radius and `t`
//! the thickness:
//!
//! ```text
//! allowance  BA = θ (r + K t)
//! setback    SB = (r + t) tan(θ / 2)
//! deduction  BD = 2 SB − BA
//! ```
//!
//! K is the ANSI figure: where the neutral layer sits, as a fraction of the
//! thickness from the inner face. DIN's k is twice it ([`k_from_din`]).
//!
//! Every value a rule gives is checked here, once, so nothing downstream lays
//! out a flat with a nonsense length: a shop would cut it.

use cad_words::core::sheet_metal as words;
use serde::{Deserialize, Serialize};

/// From this angle on a deduction means nothing: `tan(θ / 2)` runs away at
/// 180° and turns negative past it. A hem takes a K or an allowance.
pub const DEDUCTION_MAX_ANGLE: f64 = 179.0;

/// Why a bend or a rule cannot be used, in words a panel can show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BendError {
    Thickness,
    Radius,
    Angle,
    K,
    EmptyTable,
    TableOrder,
    TableRatio,
    TableLog,
    TableThickness,
    Allowance,
    DeductionAngle,
}

impl BendError {
    /// What it says, sent by its id.
    pub fn text(&self) -> cad_words::Text {
        use cad_words::core::sheet_metal;
        match self {
            BendError::Thickness => sheet_metal::THE_THICKNESS_MUST_BE_MORE_THAN,
            BendError::Radius => sheet_metal::THE_BEND_RADIUS_CANNOT_BE_NEGATIVE,
            BendError::Angle => sheet_metal::A_BENDS_ANGLE_MUST_BE_MORE,
            BendError::K => sheet_metal::A_K_FACTOR_MUST_BE_FROM,
            BendError::EmptyTable => sheet_metal::A_BEND_TABLE_NEEDS_AT_LEAST,
            BendError::TableOrder => sheet_metal::A_BEND_TABLES_RADIUS_OVER_THICKNESS,
            BendError::TableRatio => sheet_metal::A_BEND_TABLES_RADIUS_OVER_THICKNESS_2,
            BendError::TableLog => sheet_metal::A_TABLE_READ_ALONG_LG_R,
            BendError::TableThickness => sheet_metal::A_BEND_TABLES_ROWS_ARE_EITHER,
            BendError::Allowance => sheet_metal::A_BENDS_LENGTH_IN_THE_FLAT,
            BendError::DeductionAngle => sheet_metal::A_DEDUCTION_CANNOT_BE_USED_AT,
        }
        .into()
    }
}

impl std::fmt::Display for BendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.text())
    }
}

impl std::error::Error for BendError {}

/// One row of a [`KTable`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct KRow {
    /// Inner radius over thickness.
    pub r_over_t: f64,
    pub k: f64,
}

/// K by inner radius over thickness: linear between rows, held at the first
/// and last beyond them. Its rows always rise, checked however it is made,
/// reading from a file included: a lookup relies on that order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Vec<KRow>", into = "Vec<KRow>")]
pub struct KTable {
    rows: Vec<KRow>,
}

impl KTable {
    pub fn new(rows: Vec<KRow>) -> Result<KTable, BendError> {
        if rows.is_empty() {
            return Err(BendError::EmptyTable);
        }
        for r in &rows {
            if !r.r_over_t.is_finite() || r.r_over_t < 0.0 {
                return Err(BendError::TableRatio);
            }
            check_k(r.k)?;
        }
        if rows.windows(2).any(|w| w[0].r_over_t >= w[1].r_over_t) {
            return Err(BendError::TableOrder);
        }
        Ok(KTable { rows })
    }

    pub fn rows(&self) -> &[KRow] {
        &self.rows
    }

    /// K at this radius over thickness.
    pub fn k_at(&self, r_over_t: f64) -> f64 {
        self.read(r_over_t, Between::Straight)
    }

    /// K at this radius over thickness, read between rows as `between` says.
    fn read(&self, r_over_t: f64, between: Between) -> f64 {
        // the first row past it: 0 before the table, len after it
        let above = self.rows.partition_point(|r| r.r_over_t <= r_over_t);
        if above == 0 {
            return self.rows[0].k;
        }
        if above == self.rows.len() {
            return self.rows[above - 1].k;
        }
        let (a, b) = (self.rows[above - 1], self.rows[above]);
        let along = match between {
            Between::Straight => (r_over_t - a.r_over_t) / (b.r_over_t - a.r_over_t),
            Between::Log => (r_over_t / a.r_over_t).ln() / (b.r_over_t / a.r_over_t).ln(),
        };
        a.k + (b.k - a.k) * along
    }
}

impl TryFrom<Vec<KRow>> for KTable {
    type Error = BendError;
    fn try_from(rows: Vec<KRow>) -> Result<KTable, BendError> {
        KTable::new(rows)
    }
}

impl From<KTable> for Vec<KRow> {
    fn from(t: KTable) -> Vec<KRow> {
        t.rows
    }
}

/// One row of a [`BendTable`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BendRow {
    /// mm; 0 for any thickness.
    pub thickness: f64,
    /// Inner radius over thickness.
    pub r_over_t: f64,
    pub k: f64,
}

/// How a table reads K between two of its rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Between {
    /// A straight line in r/t: what a table of measured figures means.
    #[default]
    Straight,
    /// A straight line in lg(r/t): DIN 6935's equation is one, so its rows read exactly
    /// on the standard between them, where a straight line in r/t would be up to 0.02 mm
    /// out per bend on 2 mm sheet.
    Log,
}

/// K by thickness and radius over thickness. Between two listed thicknesses K is read at
/// each and interpolated, and past the first or last it is held, as a [`KTable`] holds
/// its ends. Its rows are checked however it is made, reading from a file included.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "TableForm", into = "TableForm")]
pub struct BendTable {
    rows: Vec<BendRow>,
    between: Between,
    /// Where its figures come from, in its maker's words: shown wherever the table is,
    /// so nobody cuts metal on a number they cannot trace. Empty: not said.
    source: String,
    /// Each thickness and its rows, thinnest first: what a lookup reads.
    by_thickness: Vec<(f64, KTable)>,
}

/// A table as a file has it: its rows alone in a part from before tables said where they
/// came from.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum TableForm {
    Whole {
        rows: Vec<BendRow>,
        #[serde(default)]
        between: Between,
        #[serde(default)]
        source: String,
    },
    Rows(Vec<BendRow>),
}

/// DIN 6935's k for a radius over thickness of 5 or less; 1 past that.
fn din_6935_k(r_over_t: f64) -> f64 {
    (0.65 + 0.5 * r_over_t.log10()).min(1.0)
}

/// Just past where DIN 6935's equation itself reaches k = 1 (`lg(r / t) = 0.7`, r/t
/// 5.01187). The standard says 1 from r/t 5, where the equation gives 0.9995: the last
/// row sits here so the table holds no step, at most 0.00026 of the thickness from the
/// standard's figure in the hundredth of an r/t between.
const DIN_K_REACHES_1: f64 = 5.0119;

/// A figure of a table made here, to places that read back from a file as exactly
/// themselves, so a copy and the kept table it came from compare equal.
fn table_figure(v: f64) -> f64 {
    (v * 1e12).round() / 1e12
}

/// The FAA's constant in `(0.01743 R + 0.0078 T) × N`, as K: the thickness's term is
/// kept exactly and the radius's is the true arc length. The FAA's 0.01743 is π/180
/// (0.017453) rounded down, and a bend's arc is an arc.
const FAA_K: f64 = 0.0078 * 180.0 / std::f64::consts::PI;

impl BendTable {
    /// A table of measured figures, its source not said.
    pub fn new(rows: Vec<BendRow>) -> Result<BendTable, BendError> {
        BendTable::made(rows, Between::Straight, String::new())
    }

    /// A table saying how it reads and where it came from.
    pub fn made(
        rows: Vec<BendRow>,
        between: Between,
        source: String,
    ) -> Result<BendTable, BendError> {
        if rows.is_empty() {
            return Err(BendError::EmptyTable);
        }
        let mut thicknesses: Vec<f64> = vec![];
        for r in &rows {
            if !r.thickness.is_finite() || r.thickness < 0.0 {
                return Err(BendError::Thickness);
            }
            if between == Between::Log && r.r_over_t <= 0.0 {
                return Err(BendError::TableLog);
            }
            if !thicknesses.contains(&r.thickness) {
                thicknesses.push(r.thickness);
            }
        }
        // 0 is any thickness: read beside another as a thickness of nothing it would pull
        // every K towards a row nobody measured there
        if thicknesses.len() > 1 && thicknesses.contains(&0.0) {
            return Err(BendError::TableThickness);
        }
        thicknesses.sort_by(f64::total_cmp);
        let mut by_thickness = vec![];
        for t in thicknesses {
            let of: Vec<KRow> = rows
                .iter()
                .filter(|r| r.thickness == t)
                .map(|r| KRow {
                    r_over_t: r.r_over_t,
                    k: r.k,
                })
                .collect();
            by_thickness.push((t, KTable::new(of)?));
        }
        Ok(BendTable {
            rows,
            between,
            source,
            by_thickness,
        })
    }

    pub fn rows(&self) -> &[BendRow] {
        &self.rows
    }

    pub fn between(&self) -> Between {
        self.between
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// Whether it names a published source its figures are no longer all from: one of
    /// the app's tables with a row changed, added or removed.
    pub fn strays_from_source(&self) -> bool {
        [BendTable::din_6935(), BendTable::faa_aircraft()]
            .iter()
            .any(|t| t.source == self.source && t.rows != self.rows)
    }

    /// These rows in place of its own, reading as it reads and from its source.
    pub fn with_rows(&self, rows: Vec<BendRow>) -> Result<BendTable, BendError> {
        BendTable::made(rows, self.between, self.source.clone())
    }

    /// The same rows, from this source.
    pub fn with_source(&self, source: String) -> BendTable {
        BendTable {
            source,
            ..self.clone()
        }
    }

    /// The r/t its rows cover at this thickness: past either end K is only held. A
    /// last K at the sheet's middle has no upper end: that is where the neutral layer
    /// stays as a bend opens out (DIN 6935's k = 1), so holding it is no guess.
    pub fn covers(&self, thickness: f64) -> (f64, f64) {
        let t = &self.by_thickness;
        let above = t.partition_point(|(at, _)| *at <= thickness);
        let of = |i: usize| {
            let rows = t[i].1.rows();
            let last = rows[rows.len() - 1];
            let top = if last.k >= 0.5 - 1e-9 {
                f64::INFINITY
            } else {
                last.r_over_t
            };
            (rows[0].r_over_t, top)
        };
        if above == 0 {
            return of(0);
        }
        if above == t.len() || t[above - 1].0 == thickness {
            return of(above - 1);
        }
        let ((lo0, hi0), (lo1, hi1)) = (of(above - 1), of(above));
        (lo0.max(lo1), hi0.min(hi1))
    }

    /// K at this thickness and radius over thickness.
    pub fn k_at(&self, thickness: f64, r_over_t: f64) -> f64 {
        let t = &self.by_thickness;
        let read = |table: &KTable| table.read(r_over_t, self.between);
        let above = t.partition_point(|(at, _)| *at <= thickness);
        if above == 0 {
            return read(&t[0].1);
        }
        if above == t.len() {
            return read(&t[above - 1].1);
        }
        let ((t0, a), (t1, b)) = (&t[above - 1], &t[above]);
        let (k0, k1) = (read(a), read(b));
        k0 + (k1 - k0) * (thickness - t0) / (t1 - t0)
    }

    /// DIN 6935:2011-10, for cold bending flat steel at any thickness: its equation
    /// `k = 0.65 + 0.5 lg(r / s)`, read as ANSI's K by halving ([`k_from_din`]). The rows
    /// are where the standard's own rounded Table 5 changes value; they lie on the
    /// equation and are read along it ([`Between::Log`]), so the table is the equation.
    /// From r/s 0.65 up: below it the standard's table stops, and K is held.
    pub fn din_6935() -> BendTable {
        let rows = [0.65, 1.0, 1.5, 2.4, 3.8, 5.0, DIN_K_REACHES_1]
            .into_iter()
            .map(|r_over_t: f64| BendRow {
                thickness: 0.0,
                r_over_t,
                k: table_figure(k_from_din(din_6935_k(r_over_t))),
            })
            .collect();
        BendTable::made(
            rows,
            Between::Log,
            "DIN 6935:2011-10, k = 0.65 + 0.5 lg(r/s), 1 past r/s 5, K = k/2. Written for steel."
                .to_owned(),
        )
        .expect("its rows rise and its K is in range")
    }

    /// The FAA's for aircraft sheet metal (AC 65-15A, chapter 5: bend allowance =
    /// `(0.01743 R + 0.0078 T) × N`, "for any degree of bend from 1° to 180°"): one K at
    /// any radius and thickness. No standard for aluminium that could be found gives a K;
    /// those that could be found give minimum radii. This is what a public body has
    /// published, and it is not a shop's figure for its own tools.
    pub fn faa_aircraft() -> BendTable {
        BendTable::made(
            vec![BendRow {
                thickness: 0.0,
                r_over_t: 1.0,
                k: table_figure(FAA_K),
            }],
            Between::Straight,
            "FAA AC 65-15A ch. 5, BA = (0.01743 R + 0.0078 T) N, for aircraft sheet metal. \
             Not an aluminium standard: none gives a K. Check with a test bend."
                .to_owned(),
        )
        .expect("one row, its K in range")
    }
}

impl TryFrom<TableForm> for BendTable {
    type Error = BendError;
    fn try_from(form: TableForm) -> Result<BendTable, BendError> {
        match form {
            TableForm::Whole {
                rows,
                between,
                source,
            } => BendTable::made(rows, between, source),
            TableForm::Rows(rows) => BendTable::new(rows),
        }
    }
}

impl From<BendTable> for TableForm {
    fn from(t: BendTable) -> TableForm {
        TableForm::Whole {
            rows: t.rows,
            between: t.between,
            source: t.source,
        }
    }
}

/// A table the user keeps, by a name of theirs, in the library; a part takes a copy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NamedBendTable {
    /// Lasts through renames: what a part's copy says it came from.
    pub id: String,
    pub name: String,
    pub table: BendTable,
}

/// Which kept table a part's copy was taken from: the panel says when the kept one has
/// moved on. Nothing follows it by itself: a part's flat changes only when asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableFrom {
    /// The library's own tables ([`NamedBendTable::id`]).
    Library { id: String },
    /// The PDM's, at this revision. The PDM's id, as text: this crate does not know it.
    Shared { id: String, revision: u32 },
}

/// What the manufacturing checks hold a sheet to, the part's own. A
/// limit none follows the usual rule, in the words and numbers the panel shows, so none
/// is assumed silently: each rule is a fabricators' rule of thumb, or DIN 6935's where
/// said, and a shop's own tools come first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SheetLimits {
    /// From a hole's edge to where a bend starts, mm. Usually 2.5 t: the rule fabricators
    /// publish as 2.5 t + R, measured from the wall's inner face.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hole_to_bend: Option<f64>,
    /// The shortest leg a brake can hold, to the sharp, mm. Usually 4 times the larger of
    /// the radius and the thickness: DIN 6935 gives 4 r for a machine's leg, and
    /// fabricators 4 t.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flange: Option<f64>,
    /// A relief's width, mm. Usually the thickness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relief_width: Option<f64>,
    /// How far a relief runs past where its bend starts, mm. Usually the bend's radius,
    /// the least any source gives (others ask for R + t).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relief_depth: Option<f64>,
}

impl SheetLimits {
    pub fn hole_to_bend_at(&self, thickness: f64) -> f64 {
        self.hole_to_bend.unwrap_or(2.5 * thickness)
    }

    pub fn flange_at(&self, radius: f64, thickness: f64) -> f64 {
        self.flange.unwrap_or(4.0 * radius.max(thickness))
    }

    pub fn relief_width_at(&self, thickness: f64) -> f64 {
        self.relief_width.unwrap_or(thickness)
    }

    pub fn relief_depth_at(&self, radius: f64) -> f64 {
        self.relief_depth.unwrap_or(radius)
    }

    /// A limit typed is a length: nothing else can be held to.
    pub fn check(&self) -> Result<(), cad_words::Text> {
        for v in [
            self.hole_to_bend,
            self.flange,
            self.relief_width,
            self.relief_depth,
        ]
        .into_iter()
        .flatten()
        {
            if !v.is_finite() || v < 0.0 {
                return Err(words::A_LIMIT_MUST_BE_ZERO_OR.into());
            }
        }
        Ok(())
    }
}

/// What the app is told of a sheet body: it is a solid, and a sheet too.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SheetFacts {
    /// mm.
    pub thickness: f64,
    /// What a bend with no rule of its own follows.
    pub rule: BendRule,
    /// The inner radius a new bend takes unless it has its own, mm.
    #[serde(default)]
    pub radius: f64,
    pub bends: u32,
}

/// What says how long a bend is in the flat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BendRule {
    /// One K-factor.
    K(f64),
    /// K by radius over thickness.
    Table(KTable),
    /// A kept table, the part's own copy of it: the material's, the library's or
    /// the PDM's changing later changes nothing here, and the name says which it was.
    Material {
        name: String,
        table: BendTable,
        /// Which kept table of the user's or the organisation's it came from; none for
        /// a material's, or one begun in the part.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<TableFrom>,
    },
    /// A bend allowance, typed (mm).
    Allowance(f64),
    /// A bend deduction, typed (mm).
    Deduction(f64),
}

impl BendRule {
    /// What it is, in a few words a panel can show.
    pub fn words(&self) -> cad_words::Text {
        let number = |v: f64| {
            let s = format!("{v:.4}");
            cad_words::Shown::new(s.trim_end_matches('0').trim_end_matches('.'))
        };
        match self {
            BendRule::K(k) => words::k_k(number(*k)),
            BendRule::Table(_) => words::K_TABLE.into(),
            BendRule::Material { name, .. } => words::name_s_table(name),
            BendRule::Allowance(a) => words::allowance_a_mm(number(*a)),
            BendRule::Deduction(d) => words::deduction_number_mm(number(*d)),
        }
    }
}

/// DIN's k as the K used here.
pub fn k_from_din(k: f64) -> f64 {
    k / 2.0
}

fn check_k(k: f64) -> Result<f64, BendError> {
    if (0.0..=1.0).contains(&k) {
        Ok(k)
    } else {
        Err(BendError::K)
    }
}

/// A bend's shape: all that its length in the flat depends on but its rule.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BendShape {
    /// Degrees from flat.
    pub angle: f64,
    /// Inner radius, mm.
    pub radius: f64,
    /// mm.
    pub thickness: f64,
}

/// A bend worked out: what the flat is laid out with and what a panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BendLength {
    /// mm.
    pub allowance: f64,
    /// mm; none at [`DEDUCTION_MAX_ANGLE`] or more.
    pub deduction: Option<f64>,
    /// The K in use: the rule's, or what a typed length comes to.
    pub k: f64,
}

impl BendShape {
    pub fn new(angle: f64, radius: f64, thickness: f64) -> Result<BendShape, BendError> {
        let s = BendShape {
            angle,
            radius,
            thickness,
        };
        s.check()?;
        Ok(s)
    }

    /// A value read back from a file or the wire has not been through
    /// [`BendShape::new`].
    pub fn check(&self) -> Result<(), BendError> {
        if !self.thickness.is_finite() || self.thickness <= 0.0 {
            return Err(BendError::Thickness);
        }
        if !self.radius.is_finite() || self.radius < 0.0 {
            return Err(BendError::Radius);
        }
        if !self.angle.is_finite() || self.angle <= 0.0 || self.angle >= 360.0 {
            return Err(BendError::Angle);
        }
        Ok(())
    }

    fn radians(&self) -> f64 {
        self.angle.to_radians()
    }

    /// From the bend's tangent line to the outer sharp, along a leg. None
    /// where a deduction means nothing.
    pub fn setback(&self) -> Option<f64> {
        (self.angle < DEDUCTION_MAX_ANGLE)
            .then(|| (self.radius + self.thickness) * (self.radians() / 2.0).tan())
    }

    /// Its allowance at this K.
    pub fn allowance_at(&self, k: f64) -> f64 {
        self.radians() * (self.radius + k * self.thickness)
    }

    /// Its K at this allowance.
    pub fn k_at(&self, allowance: f64) -> f64 {
        (allowance / self.radians() - self.radius) / self.thickness
    }

    /// Its length under `rule`.
    pub fn length(&self, rule: &BendRule) -> Result<BendLength, BendError> {
        self.check()?;
        let allowance = match rule {
            BendRule::K(k) => self.allowance_at(check_k(*k)?),
            BendRule::Table(t) => self.allowance_at(t.k_at(self.radius / self.thickness)),
            BendRule::Material { table, .. } => {
                self.allowance_at(table.k_at(self.thickness, self.radius / self.thickness))
            }
            BendRule::Allowance(a) => *a,
            BendRule::Deduction(d) => {
                let Some(setback) = self.setback() else {
                    return Err(BendError::DeductionAngle);
                };
                2.0 * setback - d
            }
        };
        if !allowance.is_finite() || allowance <= 0.0 {
            return Err(BendError::Allowance);
        }
        Ok(BendLength {
            allowance,
            deduction: self.setback().map(|s| 2.0 * s - allowance),
            k: self.k_at(allowance),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    const CLOSE: f64 = 1e-9;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < CLOSE
    }

    fn rows(r: &[(f64, f64)]) -> Vec<KRow> {
        r.iter()
            .map(|&(r_over_t, k)| KRow { r_over_t, k })
            .collect()
    }

    fn shape(angle: f64, radius: f64, thickness: f64) -> BendShape {
        BendShape::new(angle, radius, thickness).expect("a good bend")
    }

    fn table(rows: &[(f64, f64, f64)]) -> BendTable {
        BendTable::new(
            rows.iter()
                .map(|&(thickness, r_over_t, k)| BendRow {
                    thickness,
                    r_over_t,
                    k,
                })
                .collect(),
        )
        .expect("good rows")
    }

    #[test]
    fn din_6935_reads_exactly_on_its_equation() {
        let t = BendTable::din_6935();
        // everywhere the equation holds, not only at its rows: 2000 steps of r/t
        for i in 0..=2000 {
            let r_over_t = 0.65 + (5.0 - 0.65) * f64::from(i) / 2000.0;
            let by_equation = (0.65 + 0.5 * r_over_t.log10()) / 2.0;
            let read = t.k_at(2.0, r_over_t);
            assert!(
                (read - by_equation).abs() < 1e-11,
                "at r/t {r_over_t}: {read} against {by_equation}"
            );
        }
        // the same whatever the thickness
        assert_eq!(t.k_at(0.5, 2.0), t.k_at(6.0, 2.0));
    }

    #[test]
    fn din_6935_is_1_past_r_over_s_5_and_held_below_its_range() {
        let t = BendTable::din_6935();
        assert!(close(t.k_at(2.0, 5.02), 0.5), "k = 1");
        assert!(close(t.k_at(2.0, 40.0), 0.5), "and held");
        // just past 5 the table is as near the standard's 1 as a table without a step is
        assert!((t.k_at(2.0, 5.0001) - 0.5).abs() < 0.0003);
        // its Table 5 stops at r/s 0.65: held from there down, never lg's run to nothing
        let at_end = (0.65 + 0.5 * 0.65f64.log10()) / 2.0;
        assert!(close(t.k_at(2.0, 0.65), at_end));
        assert!(close(t.k_at(2.0, 0.05), at_end));
        assert_eq!(t.covers(2.0).0, 0.65);
    }

    #[test]
    fn din_6935_rounded_table_5_agrees_with_its_rows() {
        // the standard's Table 5: each band's rounded k, its rows at the band's ends. Its
        // bands are not cut where k rounds: at r/s 1.5 k is 0.738, the end of the 0.7s
        // and the start of the 0.8s. So near, and no nearer, whichever band an end is in.
        let t = BendTable::din_6935();
        for (from, to, rounded) in [
            (0.65, 1.0, 0.6),
            (1.0, 1.5, 0.7),
            (1.5, 2.4, 0.8),
            (2.4, 3.8, 0.9),
        ] {
            for r_over_t in [from, (from + to) / 2.0, to] {
                let k = t.k_at(2.0, r_over_t) * 2.0;
                assert!(
                    (k - rounded).abs() < 0.065,
                    "r/s {r_over_t}: k {k} rounds to {rounded}"
                );
            }
        }
    }

    /// DIN 6935's compensating value v from an allowance: its legs are measured to the
    /// sharp up to a bend of 90°, and past that to `r + s` from the bend's start (the
    /// tangent's line, so `tan` gives way to 1). The published examples say it to 2 places.
    fn din_v(angle: f64, radius: f64, thickness: f64) -> f64 {
        let l = shape(angle, radius, thickness)
            .length(&BendRule::Material {
                name: "DIN".into(),
                table: BendTable::din_6935(),
                from: None,
            })
            .unwrap();
        let legs = if angle > 90.0 {
            2.0 * (radius + thickness)
        } else {
            2.0 * (radius + thickness) * (angle.to_radians() / 2.0).tan()
        };
        l.allowance - legs
    }

    #[test]
    fn din_6935s_worked_examples_come_out() {
        // (opening angle β, r, s, v), each as its worked examples have it
        for (beta, r, s, v) in [
            (90.0, 6.0, 4.0, -8.26),
            (90.0, 20.0, 4.0, -13.44),
            (90.0, 20.0, 12.0, -25.41),
            (45.0, 20.0, 12.0, -6.12),
            (135.0, 32.0, 12.0, -7.25),
            (45.0, 10.0, 5.0, -1.72),
            (135.0, 10.0, 5.0, -3.00),
        ] {
            let got = din_v(180.0 - beta, r, s);
            assert!(
                (got - v).abs() < 0.006,
                "β {beta}, r {r}, s {s}: {got} against the standard's {v}"
            );
        }
    }

    #[test]
    fn faas_formula_and_its_90_degree_chart_come_out() {
        let t = BendTable::faa_aircraft();
        // inches, as AC 65-15A's chart: (thickness, radius, bend allowance at 90°)
        for (thick, radius, chart) in [
            (0.020, 1.0 / 32.0, 0.062),
            (0.020, 1.0 / 16.0, 0.113),
            (0.020, 1.0 / 4.0, 0.406),
            (0.020, 1.0 / 2.0, 0.799),
            (0.025, 1.0 / 16.0, 0.116),
            (0.032, 1.0 / 16.0, 0.121),
            (0.032, 1.0 / 2.0, 0.807),
        ] {
            let l = shape(90.0, radius, thick)
                .length(&BendRule::Material {
                    name: "FAA".into(),
                    table: t.clone(),
                    from: None,
                })
                .unwrap();
            assert!(
                (l.allowance - chart).abs() < 0.002,
                "t {thick}, r {radius}: {} against the chart's {chart}",
                l.allowance
            );
            // and the formula it prints, its 0.01743 rounded down from π/180
            let formula = (0.01743 * radius + 0.0078 * thick) * 90.0;
            assert!((l.allowance - formula).abs() < 0.003 * (1.0 + radius));
        }
        // one K at any radius and thickness
        assert_eq!(t.k_at(0.5, 0.2), t.k_at(6.0, 30.0));
        assert!((t.k_at(1.0, 1.0) - 0.4469).abs() < 1e-4);
    }

    #[test]
    fn a_table_says_where_it_came_from_and_a_file_keeps_it() {
        assert!(
            BendTable::din_6935()
                .source()
                .starts_with("DIN 6935:2011-10")
        );
        assert!(BendTable::faa_aircraft().source().contains("AC 65-15A"));
        let t = BendTable::din_6935();
        let text = serde_json::to_string(&t).unwrap();
        let back: BendTable = serde_json::from_str(&text).unwrap();
        assert_eq!(back, t);
        assert_eq!(back.between(), Between::Log);
        assert_eq!(back.source(), t.source());
        // a part from before tables said so reads as measured rows, not said
        let old: BendTable =
            serde_json::from_str(r#"[{"thickness":0,"r_over_t":1,"k":0.33}]"#).unwrap();
        assert_eq!(old.between(), Between::Straight);
        assert_eq!(old.source(), "");
        // and keeps how it reads once its rows change
        let changed = t
            .with_rows(vec![BendRow {
                thickness: 0.0,
                r_over_t: 1.0,
                k: 0.3,
            }])
            .unwrap();
        assert_eq!(changed.between(), Between::Log);
        assert_eq!(changed.source(), t.source());
        // and it says its figures are not the standard's any more
        assert!(changed.strays_from_source() && !t.strays_from_source());
        assert_eq!(
            BendTable::din_6935()
                .with_rows(vec![BendRow {
                    thickness: 0.0,
                    r_over_t: 0.0,
                    k: 0.3,
                }])
                .unwrap_err(),
            BendError::TableLog
        );
    }

    #[test]
    fn a_table_says_what_it_covers_at_a_thickness() {
        let t = table(&[
            (1.0, 1.0, 0.30),
            (1.0, 4.0, 0.40),
            (2.0, 0.5, 0.34),
            (2.0, 3.0, 0.44),
        ]);
        assert_eq!(t.covers(1.0), (1.0, 4.0));
        assert_eq!(t.covers(2.0), (0.5, 3.0));
        assert_eq!(t.covers(9.0), (0.5, 3.0), "held past the last");
        assert_eq!(t.covers(1.5), (1.0, 3.0), "only what both read");
        // K at the sheet's middle is where it stays: DIN's has no upper end to leave
        assert_eq!(BendTable::din_6935().covers(2.0), (0.65, f64::INFINITY));
    }

    #[test]
    fn a_limit_follows_its_rule_until_it_is_typed() {
        let usual = SheetLimits::default();
        assert!(close(usual.hole_to_bend_at(2.0), 5.0));
        assert!(close(usual.flange_at(1.0, 2.0), 8.0), "4 t");
        assert!(close(usual.flange_at(3.0, 2.0), 12.0), "4 r");
        assert!(close(usual.relief_width_at(2.0), 2.0));
        assert!(close(usual.relief_depth_at(3.0), 3.0));
        let typed = SheetLimits {
            hole_to_bend: Some(7.0),
            flange: Some(10.0),
            relief_width: Some(1.0),
            relief_depth: Some(4.0),
        };
        assert!(close(typed.hole_to_bend_at(2.0), 7.0));
        assert!(close(typed.flange_at(9.0, 9.0), 10.0));
        assert!(typed.check().is_ok());
        let bad = SheetLimits {
            flange: Some(-1.0),
            ..usual
        };
        assert!(bad.check().is_err());
        let text = serde_json::to_string(&usual).unwrap();
        assert_eq!(
            text, "{}",
            "the part says nothing of what it leaves as usual"
        );
    }

    #[test]
    fn a_rules_copy_says_which_kept_table_it_came_from() {
        let rule = BendRule::Material {
            name: "Shop 5052".into(),
            table: BendTable::faa_aircraft(),
            from: Some(TableFrom::Shared {
                id: "abc".into(),
                revision: 3,
            }),
        };
        let text = serde_json::to_string(&rule).unwrap();
        assert_eq!(serde_json::from_str::<BendRule>(&text).unwrap(), rule);
        // a copy from before it said: none
        let old =
            r#"{"material":{"name":"Steel","table":[{"thickness":0,"r_over_t":1,"k":0.33}]}}"#;
        let read: BendRule = serde_json::from_str(old).unwrap();
        assert!(matches!(read, BendRule::Material { from: None, .. }));
    }

    #[test]
    fn a_table_reads_between_thicknesses_and_holds_past_them() {
        let t = table(&[
            (1.0, 1.0, 0.30),
            (1.0, 3.0, 0.40),
            (2.0, 1.0, 0.34),
            (2.0, 3.0, 0.44),
        ]);
        assert!(close(t.k_at(1.0, 1.0), 0.30));
        assert!(close(t.k_at(2.0, 3.0), 0.44));
        assert!(close(t.k_at(1.0, 2.0), 0.35), "along r/t");
        assert!(close(t.k_at(1.5, 1.0), 0.32), "along the thickness");
        assert!(close(t.k_at(1.5, 2.0), 0.37), "along both");
        assert!(close(t.k_at(0.5, 1.0), 0.30), "held below");
        assert!(close(t.k_at(9.0, 3.0), 0.44), "held above");
    }

    #[test]
    fn a_table_refuses_rows_it_could_not_read() {
        let bad = |rows: Vec<BendRow>| BendTable::new(rows).unwrap_err();
        assert_eq!(bad(vec![]), BendError::EmptyTable);
        let row = |thickness, r_over_t, k| BendRow {
            thickness,
            r_over_t,
            k,
        };
        assert_eq!(
            bad(vec![row(1.0, 2.0, 0.3), row(1.0, 1.0, 0.4)]),
            BendError::TableOrder
        );
        assert_eq!(bad(vec![row(1.0, 1.0, 1.2)]), BendError::K);
        assert_eq!(bad(vec![row(-1.0, 1.0, 0.3)]), BendError::Thickness);
        assert_eq!(
            bad(vec![row(0.0, 1.0, 0.3), row(2.0, 1.0, 0.4)]),
            BendError::TableThickness,
            "any thickness beside one"
        );
        let read: Result<BendTable, _> = serde_json::from_str(
            r#"[{"thickness":1,"r_over_t":2,"k":0.3},{"thickness":1,"r_over_t":1,"k":0.3}]"#,
        );
        assert!(read.is_err(), "from a file too");
    }

    #[test]
    fn a_materials_rule_lays_out_by_its_table_and_keeps_its_name() {
        let rule = BendRule::Material {
            name: "Mild Steel".into(),
            table: table(&[(2.0, 1.0, 0.33), (2.0, 2.0, 0.40)]),
            from: None,
        };
        // r 3, t 2: r/t 1.5, K 0.365
        let l = shape(90.0, 3.0, 2.0).length(&rule).unwrap();
        assert!(close(l.k, 0.365));
        assert!(close(l.allowance, FRAC_PI_2 * (3.0 + 0.365 * 2.0)));
        assert_eq!(rule.words(), "Mild Steel's table");
        let text = serde_json::to_string(&rule).unwrap();
        let back: BendRule = serde_json::from_str(&text).unwrap();
        assert_eq!(back, rule);
    }

    #[test]
    fn a_rule_says_what_it_is() {
        assert_eq!(BendRule::K(0.4).words(), "K 0.4");
        assert_eq!(BendRule::Allowance(4.25).words(), "Allowance 4.25 mm");
        assert_eq!(BendRule::Deduction(3.0).words(), "Deduction 3 mm");
    }

    #[test]
    fn a_right_angle_comes_to_the_closed_form() {
        // θ = π/2, r 2, t 2, K 0.4: BA = π/2 (2 + 0.8), SB = 4, BD = 8 − BA
        let l = shape(90.0, 2.0, 2.0).length(&BendRule::K(0.4)).unwrap();
        let ba = std::f64::consts::FRAC_PI_2 * 2.8;
        assert!(close(l.allowance, ba));
        assert!(close(l.deduction.unwrap(), 8.0 - ba));
        assert!(close(l.k, 0.4));
    }

    #[test]
    fn the_addons_worked_example_holds() {
        // its README and tools/calc-unfold.py: legs reaching a 50 mould line
        let l = shape(90.0, 1.64, 2.0).length(&BendRule::K(0.38)).unwrap();
        assert!((l.allowance - 3.7699).abs() < 1e-4);
        let leg = 50.0 - l.allowance / 2.0;
        assert!((leg - 48.115).abs() < 1e-3);
    }

    #[test]
    fn allowance_and_deduction_agree_over_a_sweep() {
        for angle in [
            1.0, 15.0, 30.0, 45.0, 60.0, 90.0, 120.0, 135.0, 150.0, 175.0,
        ] {
            for radius in [0.1, 0.5, 1.0, 2.0, 5.0, 25.0] {
                for thickness in [0.5, 1.0, 1.5, 2.0, 3.0, 6.0] {
                    for k in [0.0, 0.25, 0.33, 0.38, 0.44, 0.5, 1.0] {
                        let s = shape(angle, radius, thickness);
                        let by_k = s.length(&BendRule::K(k)).unwrap();
                        let th = angle.to_radians();
                        assert!(close(by_k.allowance, th * (radius + k * thickness)));
                        // each way round gives the same bend
                        let d = by_k.deduction.unwrap();
                        let by_d = s.length(&BendRule::Deduction(d)).unwrap();
                        assert!(close(by_d.allowance, by_k.allowance));
                        let by_a = s.length(&BendRule::Allowance(by_k.allowance)).unwrap();
                        assert!(close(by_a.k, k));
                        assert!(close(by_a.deduction.unwrap(), d));
                    }
                }
            }
        }
    }

    #[test]
    fn a_table_is_linear_between_every_pair_of_rows() {
        let t = KTable::new(rows(&[(1.0, 0.38), (3.0, 0.43), (99.0, 0.5)])).unwrap();
        // the rows themselves
        assert!(close(t.k_at(1.0), 0.38));
        assert!(close(t.k_at(3.0), 0.43));
        assert!(close(t.k_at(99.0), 0.5));
        // the first pair
        assert!(close(t.k_at(2.0), 0.405));
        // past the first pair: the addon stays on it and reads 0.48 here
        assert!(close(t.k_at(5.0), 0.43 + 0.07 * 2.0 / 96.0));
        assert!(close(t.k_at(10.0), 0.43 + 0.07 * 7.0 / 96.0));
        assert!(close(t.k_at(51.0), 0.43 + 0.07 * 48.0 / 96.0));
    }

    #[test]
    fn a_table_never_leaves_its_rows_values() {
        let t = KTable::new(rows(&[(0.5, 0.3), (1.0, 0.35), (2.0, 0.4), (8.0, 0.5)])).unwrap();
        let mut last = t.k_at(0.0);
        for i in 0..=2000 {
            let k = t.k_at(i as f64 / 100.0);
            assert!((0.3..=0.5).contains(&k));
            assert!(k >= last, "it only rises here");
            last = k;
        }
    }

    #[test]
    fn a_table_holds_at_its_ends() {
        let t = KTable::new(rows(&[(1.0, 0.38), (3.0, 0.43)])).unwrap();
        assert!(close(t.k_at(0.0), 0.38));
        assert!(close(t.k_at(0.99), 0.38));
        assert!(close(t.k_at(3.01), 0.43));
        assert!(close(t.k_at(1e6), 0.43));
        let one = KTable::new(rows(&[(1.0, 0.4)])).unwrap();
        assert!(close(one.k_at(0.0), 0.4));
        assert!(close(one.k_at(9.0), 0.4));
    }

    #[test]
    fn a_table_is_read_by_the_inner_radius_over_the_thickness() {
        let t = KTable::new(rows(&[(1.0, 0.38), (3.0, 0.43)])).unwrap();
        let l = shape(90.0, 4.0, 2.0).length(&BendRule::Table(t)).unwrap();
        // r/t 2 reads 0.405, not (r + t)/t 3 as reading it off the outer face
        assert!(close(l.k, 0.405));
    }

    #[test]
    fn bad_tables_are_refused() {
        assert_eq!(KTable::new(vec![]), Err(BendError::EmptyTable));
        assert_eq!(
            KTable::new(rows(&[(2.0, 0.4), (1.0, 0.3)])),
            Err(BendError::TableOrder)
        );
        assert_eq!(
            KTable::new(rows(&[(1.0, 0.4), (1.0, 0.5)])),
            Err(BendError::TableOrder)
        );
        assert_eq!(
            KTable::new(rows(&[(-1.0, 0.4)])),
            Err(BendError::TableRatio)
        );
        assert_eq!(KTable::new(rows(&[(1.0, 1.4)])), Err(BendError::K));
        assert_eq!(
            KTable::new(rows(&[(f64::NAN, 0.4)])),
            Err(BendError::TableRatio)
        );
    }

    #[test]
    fn a_table_read_from_a_file_is_checked_too() {
        let good: KTable =
            serde_json::from_str(r#"[{"r_over_t":1,"k":0.38},{"r_over_t":3,"k":0.43}]"#).unwrap();
        assert!(close(good.k_at(2.0), 0.405));
        let text = serde_json::to_string(&good).unwrap();
        assert_eq!(serde_json::from_str::<KTable>(&text).unwrap(), good);
        assert!(
            serde_json::from_str::<KTable>(r#"[{"r_over_t":3,"k":0.43},{"r_over_t":1,"k":0.38}]"#)
                .is_err()
        );
    }

    #[test]
    fn din_is_twice_the_k_used_here() {
        assert!(close(k_from_din(0.8), 0.4));
    }

    #[test]
    fn bad_bends_are_refused() {
        assert_eq!(BendShape::new(90.0, 1.0, 0.0), Err(BendError::Thickness));
        assert_eq!(BendShape::new(90.0, 1.0, -1.0), Err(BendError::Thickness));
        assert_eq!(BendShape::new(90.0, -1.0, 1.0), Err(BendError::Radius));
        assert_eq!(BendShape::new(0.0, 1.0, 1.0), Err(BendError::Angle));
        assert_eq!(BendShape::new(360.0, 1.0, 1.0), Err(BendError::Angle));
        assert_eq!(BendShape::new(f64::NAN, 1.0, 1.0), Err(BendError::Angle));
        let s = shape(90.0, 1.0, 1.0);
        assert_eq!(s.length(&BendRule::K(1.5)), Err(BendError::K));
        assert_eq!(s.length(&BendRule::K(-0.1)), Err(BendError::K));
        assert_eq!(
            s.length(&BendRule::Allowance(0.0)),
            Err(BendError::Allowance)
        );
        assert_eq!(
            s.length(&BendRule::Allowance(f64::INFINITY)),
            Err(BendError::Allowance)
        );
        // a deduction past the whole of the setbacks
        assert_eq!(
            s.length(&BendRule::Deduction(100.0)),
            Err(BendError::Allowance)
        );
    }

    #[test]
    fn a_hem_has_no_deduction() {
        for angle in [179.0, 180.0, 200.0, 270.0] {
            let s = shape(angle, 0.5, 1.0);
            assert_eq!(s.setback(), None);
            let l = s.length(&BendRule::K(0.4)).unwrap();
            assert_eq!(l.deduction, None);
            assert!(close(l.allowance, angle.to_radians() * 0.9));
            assert_eq!(
                s.length(&BendRule::Deduction(1.0)),
                Err(BendError::DeductionAngle)
            );
            // a typed allowance still works, and says what K it comes to
            let typed = s.length(&BendRule::Allowance(l.allowance)).unwrap();
            assert!(close(typed.k, 0.4));
        }
    }

    #[test]
    fn a_zero_radius_bend_lays_out_on_its_k_alone() {
        let l = shape(90.0, 0.0, 2.0).length(&BendRule::K(0.5)).unwrap();
        assert!(close(l.allowance, std::f64::consts::FRAC_PI_2));
        // with no radius and no K there is nothing to lay out
        assert_eq!(
            shape(90.0, 0.0, 2.0).length(&BendRule::K(0.0)),
            Err(BendError::Allowance)
        );
    }

    #[test]
    fn a_rule_survives_the_wire() {
        for rule in [
            BendRule::K(0.38),
            BendRule::Allowance(3.77),
            BendRule::Deduction(1.2),
            BendRule::Table(KTable::new(rows(&[(1.0, 0.38), (3.0, 0.43)])).unwrap()),
        ] {
            let text = serde_json::to_string(&rule).unwrap();
            assert_eq!(serde_json::from_str::<BendRule>(&text).unwrap(), rule);
        }
    }
}
