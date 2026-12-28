//! The organisation's bend tables: K by thickness and bend
//! radius, kept once so a whole organisation and its projects bend by the same figures.
//!
//! Each save is a revision, kept for good. A part takes a copy of a table and says which
//! revision it took, so a table changing here moves no part's flat pattern, released or
//! not: the part's copy changes only when someone asks, and the app says when there is
//! a newer one. This is why a table is not an item with its own branches and locks: what
//! pins it for a released part is the copy inside the part's own file.

use crate::*;

id!(
    /// A bend table of the organisation's.
    BendTableId
);

/// How many rows a table may have.
pub const BEND_TABLE_ROWS_MAX: usize = 2000;
/// A table's name's length at most, in bytes.
pub const BEND_TABLE_NAME_MAX: usize = 200;
/// Its source's length at most, in bytes.
pub const BEND_TABLE_SOURCE_MAX: usize = 2000;

/// One row: K at this thickness and radius over thickness.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BendTableRow {
    /// mm; 0 for any thickness.
    pub thickness: f64,
    /// Inner radius over thickness.
    pub r_over_t: f64,
    /// As a fraction of the thickness from the inner face (ANSI's K, half of DIN's k).
    pub k: f64,
}

/// How K reads between two rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BendTableBetween {
    /// A straight line in r/t.
    #[default]
    Straight,
    /// A straight line in lg(r/t).
    Log,
}

/// What a table says, whatever its revision.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BendTableBody {
    pub name: String,
    /// Where its figures come from, in its maker's words.
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub between: BendTableBetween,
    pub rows: Vec<BendTableRow>,
}

impl BendTableBody {
    /// Whether a table can be read: the server refuses one that cannot, as flats would
    /// be laid out with it on every computer of the organisation.
    pub fn check(&self) -> Result<(), String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("A bend table needs a name".to_owned());
        }
        if name.len() > BEND_TABLE_NAME_MAX {
            return Err("That name is too long".to_owned());
        }
        if self.source.len() > BEND_TABLE_SOURCE_MAX {
            return Err("That source is too long".to_owned());
        }
        if self.rows.is_empty() {
            return Err("A bend table needs at least one row".to_owned());
        }
        if self.rows.len() > BEND_TABLE_ROWS_MAX {
            return Err(format!(
                "A bend table can have at most {BEND_TABLE_ROWS_MAX} rows"
            ));
        }
        for r in &self.rows {
            if !r.thickness.is_finite() || r.thickness < 0.0 {
                return Err("A row's thickness cannot be negative".to_owned());
            }
            if !r.r_over_t.is_finite() || r.r_over_t < 0.0 {
                return Err("A row's radius over thickness cannot be negative".to_owned());
            }
            if self.between == BendTableBetween::Log && r.r_over_t <= 0.0 {
                return Err(
                    "With lg(r/t), every radius over thickness must be more than zero".to_owned(),
                );
            }
            if !(0.0..=1.0).contains(&r.k) {
                return Err("A K-factor must be between 0 and 1".to_owned());
            }
        }
        // each thickness's rows rise, as a lookup relies on
        let mut thicknesses: Vec<u64> = self.rows.iter().map(|r| r.thickness.to_bits()).collect();
        thicknesses.sort_unstable();
        thicknesses.dedup();
        if thicknesses.len() > 1 && thicknesses.contains(&0f64.to_bits()) {
            return Err(
                "Set a thickness on every row, or 0 on every row for any thickness".to_owned(),
            );
        }
        for t in thicknesses {
            let mut last = None;
            for r in self.rows.iter().filter(|r| r.thickness.to_bits() == t) {
                if last.is_some_and(|l| l >= r.r_over_t) {
                    return Err("Radius over thickness must increase from row to row".to_owned());
                }
                last = Some(r.r_over_t);
            }
        }
        Ok(())
    }
}

/// A table as the organisation has it now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SharedBendTable {
    pub id: BendTableId,
    /// 1 for the first; rises with each save.
    pub revision: u32,
    #[serde(flatten)]
    pub body: BendTableBody,
    /// Who saved this revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<UserRef>,
    pub at: i64,
}

/// A new table, or the next revision of one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SaveBendTable {
    /// Whoever makes it names it (the crate's rule for ids).
    pub id: BendTableId,
    /// The revision this was changed from; none for a new table. Someone having saved
    /// since is a conflict, so nobody's figures are lost without their knowing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<u32>,
    #[serde(flatten)]
    pub body: BendTableBody,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnBendTable {
    pub table: BendTableId,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(rows: &[(f64, f64, f64)]) -> BendTableBody {
        BendTableBody {
            name: "Press 2".into(),
            source: String::new(),
            between: BendTableBetween::Straight,
            rows: rows
                .iter()
                .map(|&(thickness, r_over_t, k)| BendTableRow {
                    thickness,
                    r_over_t,
                    k,
                })
                .collect(),
        }
    }

    #[test]
    fn a_table_that_could_not_be_read_is_refused() {
        assert!(body(&[(0.0, 1.0, 0.4)]).check().is_ok());
        assert!(
            body(&[(1.0, 1.0, 0.4), (2.0, 1.0, 0.4), (1.0, 2.0, 0.45)])
                .check()
                .is_ok(),
            "each thickness rises on its own, its rows in any order among the others"
        );
        assert!(body(&[]).check().is_err());
        assert!(body(&[(0.0, 2.0, 0.4), (0.0, 1.0, 0.4)]).check().is_err());
        assert!(body(&[(0.0, 1.0, 0.4), (0.0, 1.0, 0.5)]).check().is_err());
        assert!(body(&[(0.0, 1.0, 1.2)]).check().is_err());
        assert!(body(&[(-1.0, 1.0, 0.4)]).check().is_err());
        assert!(body(&[(0.0, 1.0, 0.4), (2.0, 1.0, 0.4)]).check().is_err());
        assert!(body(&[(0.0, f64::NAN, 0.4)]).check().is_err());
        let mut unnamed = body(&[(0.0, 1.0, 0.4)]);
        unnamed.name = "  ".into();
        assert!(unnamed.check().is_err());
        let mut log = body(&[(0.0, 0.0, 0.4)]);
        assert!(log.check().is_ok());
        log.between = BendTableBetween::Log;
        assert!(log.check().is_err());
    }

    #[test]
    fn a_table_reads_back_flat_on_the_wire() {
        let t = SharedBendTable {
            id: BendTableId::new(),
            revision: 3,
            body: body(&[(0.0, 1.0, 0.4)]),
            by: None,
            at: 5,
        };
        let v = serde_json::to_value(&t).unwrap();
        assert_eq!(v["name"], "Press 2");
        assert_eq!(v["rows"][0]["k"], 0.4);
        assert_eq!(serde_json::from_value::<SharedBendTable>(v).unwrap(), t);
    }
}
