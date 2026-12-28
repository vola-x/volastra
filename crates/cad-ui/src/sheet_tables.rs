//! Bend tables of one's own and of the organisation:
//! what a sheet can take a table from beside a material, a copy changed row by row, and
//! that copy kept in the library or shared in the PDM. State and commands, GPUI-free;
//! the panel is `evaluate_panels::bends`.
//!
//! A part always holds a copy and says where it came from. Nothing kept reaches into a
//! part: the panel says when the kept one has moved on, and it moves when someone asks.
//! So a table changing in the PDM never moves a released part's flat pattern, and a
//! part opens and lays out the same with the PDM off.

use crate::app_state::AppState;
use crate::part_state::PartField;
use crate::sheet_bends::{short, str_arg, u64_arg};
use cad_brand::pdm;
use cad_core::ids::ObjectName;
use cad_core::materials::Library;
use cad_core::sheet_metal::{BendError, BendRow, BendRule, BendTable, Between, TableFrom};
use cad_sketch::tools::FieldKind;
use cad_words::ui::sheet_tables as words;
use pdm_protocol::{
    BendTableBetween, BendTableBody, BendTableId, BendTableRow, OnBendTable, SaveBendTable,
    SharedBendTable,
};
use serde_json::Value;

/// A column of a table's rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Thickness,
    RadiusOverThickness,
    K,
}

impl Column {
    pub fn word(self) -> &'static str {
        match self {
            Column::Thickness => "thickness",
            Column::RadiusOverThickness => "r_over_t",
            Column::K => "k",
        }
    }

    fn of(word: &str) -> Option<Column> {
        match word {
            "thickness" => Some(Column::Thickness),
            "r_over_t" => Some(Column::RadiusOverThickness),
            "k" => Some(Column::K),
            _ => None,
        }
    }

    fn field(self) -> FieldKind {
        match self {
            Column::Thickness => FieldKind::Length,
            Column::RadiusOverThickness | Column::K => FieldKind::Factor,
        }
    }

    pub fn read(self, row: &BendRow) -> f64 {
        match self {
            Column::Thickness => row.thickness,
            Column::RadiusOverThickness => row.r_over_t,
            Column::K => row.k,
        }
    }
}

/// A figure as its field opens on it. Shown to more places than the panel's three, so a
/// mistyped one shows; a field left as it opened changes nothing (`type_table_field`).
pub fn cell_text(column: Column, value: f64, units: cad_core::units::Units) -> String {
    use cad_core::units::Quantity;
    match column {
        Column::K => cad_core::expr::format_number(value, 4),
        Column::Thickness => units.number(value, Quantity::Length).kept().to_owned(),
        Column::RadiusOverThickness => short(value).kept().to_owned(),
    }
}

/// Rows in the order a lookup needs, so typing a figure out of order is no mistake.
fn in_order(mut rows: Vec<BendRow>) -> Vec<BendRow> {
    rows.sort_by(|a, b| {
        a.thickness
            .total_cmp(&b.thickness)
            .then(a.r_over_t.total_cmp(&b.r_over_t))
    });
    rows
}

/// `table` with a figure typed. A thickness moves every row of the one it was, where one
/// of them is 0: rows for any thickness become rows for this one together, as they could
/// not one at a time (a table is one or the other).
pub fn figure_typed(
    table: &BendTable,
    row: usize,
    column: Column,
    value: f64,
) -> Result<BendTable, BendError> {
    let mut rows = table.rows().to_vec();
    let Some(r) = rows.get_mut(row) else {
        return Ok(table.clone());
    };
    match column {
        Column::K => r.k = value,
        Column::RadiusOverThickness => r.r_over_t = value,
        Column::Thickness => {
            let was = r.thickness;
            r.thickness = value;
            if was == 0.0 || value == 0.0 {
                for r in rows.iter_mut().filter(|r| r.thickness == was) {
                    r.thickness = value;
                }
            }
        }
    }
    table.with_rows(in_order(rows))
}

/// `table` with one more row: after the last, its K the last's, one more r/t, so it is a
/// row that can be read, to be typed over. Its figures show at once, as every figure does.
pub fn row_added(table: &BendTable) -> Result<BendTable, BendError> {
    let mut rows = table.rows().to_vec();
    let Some(last) = rows.last().copied() else {
        return Err(BendError::EmptyTable);
    };
    rows.push(BendRow {
        r_over_t: (last.r_over_t + 1.0).floor(),
        ..last
    });
    table.with_rows(in_order(rows))
}

pub fn row_removed(table: &BendTable, row: usize) -> Result<BendTable, BendError> {
    let mut rows = table.rows().to_vec();
    if row < rows.len() {
        rows.remove(row);
    }
    table.with_rows(rows)
}

/// A table of the organisation's as a part's copy has it.
pub fn table_of_shared(t: &SharedBendTable) -> Result<BendTable, BendError> {
    BendTable::made(
        t.body
            .rows
            .iter()
            .map(|r| BendRow {
                thickness: r.thickness,
                r_over_t: r.r_over_t,
                k: r.k,
            })
            .collect(),
        match t.body.between {
            BendTableBetween::Straight => Between::Straight,
            BendTableBetween::Log => Between::Log,
        },
        t.body.source.clone(),
    )
}

/// A part's copy as the organisation's table would have it.
pub fn body_of(name: &str, table: &BendTable) -> BendTableBody {
    BendTableBody {
        name: name.trim().to_owned(),
        source: table.source().to_owned(),
        between: match table.between() {
            Between::Straight => BendTableBetween::Straight,
            Between::Log => BendTableBetween::Log,
        },
        rows: table
            .rows()
            .iter()
            .map(|r| BendTableRow {
                thickness: r.thickness,
                r_over_t: r.r_over_t,
                k: r.k,
            })
            .collect(),
    }
}

/// How a part's copy stands against what it was taken from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
    /// A material's, or begun here: nothing kept says otherwise.
    Unkept,
    /// As the library's table.
    Mine,
    /// Changed since it was taken from the library's table.
    MineChanged,
    /// The library's table it came from is gone.
    MineGone,
    /// As the organisation's, at its latest revision.
    Shared { revision: u32 },
    /// Changed from that revision, which is the latest.
    SharedChanged { revision: u32 },
    /// The organisation has moved on since the revision this holds.
    SharedBehind { revision: u32, latest: u32 },
    /// Off the organisation's list.
    SharedGone { revision: u32 },
    /// Taken from the organisation's, and the PDM cannot say now.
    SharedUnknown { revision: u32 },
}

/// `shared`: what the server last said, or none while nobody is signed in.
pub fn stands(
    name: &str,
    table: &BendTable,
    from: Option<&TableFrom>,
    library: &Library,
    shared: Option<&[SharedBendTable]>,
) -> Stands {
    match from {
        None => Stands::Unkept,
        Some(TableFrom::Library { id }) => match library.bend_table(id) {
            None => Stands::MineGone,
            Some(kept) if kept.name == name && &kept.table == table => Stands::Mine,
            Some(_) => Stands::MineChanged,
        },
        Some(TableFrom::Shared { id, revision }) => {
            let revision = *revision;
            let Some(list) = shared else {
                return Stands::SharedUnknown { revision };
            };
            let Some(kept) = list.iter().find(|t| t.id.0.to_string() == *id) else {
                return Stands::SharedGone { revision };
            };
            if kept.revision > revision {
                Stands::SharedBehind {
                    revision,
                    latest: kept.revision,
                }
            } else if kept.body == body_of(name, table) {
                Stands::Shared { revision }
            } else {
                Stands::SharedChanged { revision }
            }
        }
    }
}

/// The figures an own table starts from: what the sheet's first bend comes to now, for any
/// radius and thickness. No number comes from nowhere; none yet is the middle of the sheet.
pub fn first_row(k: Option<f64>) -> BendRow {
    BendRow {
        thickness: 0.0,
        r_over_t: 1.0,
        k: k.unwrap_or(0.5),
    }
}

impl AppState {
    /// The sheet's copy, and its parts: refused where it follows no table.
    fn sheet_copy(
        &self,
        body: &ObjectName,
    ) -> Result<(String, BendTable, Option<TableFrom>), cad_words::Text> {
        let d = self.active().ok_or(words::OPEN_A_PART_FIRST)?;
        let sheet = d.sheet_named(body).ok_or(words::THAT_BODY_IS_GONE)?;
        match &sheet.rule {
            BendRule::Material { name, table, from } => {
                Ok((name.clone(), table.clone(), from.clone()))
            }
            _ => Err(words::IT_FOLLOWS_NO_TABLE.into()),
        }
    }

    /// A table for the sheet: a copy, the part's own from here, from a material, the
    /// library's tables or the organisation's; or a new one to fill in.
    pub(crate) fn sheet_table(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let body = ObjectName::from(str_arg(args, "body")?);
        let rule = if let Some(name) = args.get("material").and_then(Value::as_str) {
            let d = self
                .active()
                .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
            let lib = d.library();
            let m = lib.material(name);
            let table = m
                .and_then(|m| m.bends.clone())
                .ok_or_else(|| words::name_has_no_bend_table(&name))?;
            BendRule::Material {
                // what the rule says it was: the material's name, asked for
                // by id or name
                name: m.map_or_else(|| name.to_owned(), |m| m.name.clone()),
                table,
                from: None,
            }
        } else if let Some(id) = args.get("mine").and_then(Value::as_str) {
            let kept = self
                .library
                .bend_table(id)
                .ok_or(cad_words::Text::from(words::THAT_TABLE_IS_NOT_IN_THE))?;
            BendRule::Material {
                name: kept.name.clone(),
                table: kept.table.clone(),
                from: Some(TableFrom::Library { id: id.to_owned() }),
            }
        } else if let Some(id) = args.get("shared").and_then(Value::as_str) {
            let kept = self
                .pdm
                .bend_tables
                .iter()
                .find(|t| t.id.0.to_string() == id)
                .ok_or(cad_words::Text::from(words::THAT_TABLE_IS_NOT_IN_IMBREX))?;
            BendRule::Material {
                name: kept.body.name.clone(),
                table: table_of_shared(kept).map_err(|e| e.text())?,
                from: Some(TableFrom::Shared {
                    id: id.to_owned(),
                    revision: kept.revision,
                }),
            }
        } else {
            let d = self
                .active()
                .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
            let sheet = d
                .sheet_named(&body)
                .ok_or(cad_words::Text::from(words::THAT_BODY_IS_GONE))?;
            let k = sheet.bends.iter().find_map(|b| Some(b.length.as_ref()?.k));
            BendRule::Material {
                // a name kept in the part: English, as the engine's names
                name: words::NEW_TABLE.english().to_owned(),
                table: BendTable::new(vec![first_row(k)]).map_err(|e| e.text())?,
                from: None,
            }
        };
        if let Some(d) = self.active_mut() {
            d.evaluate.table_asked = None;
        }
        self.send_sheet_rule(body, rule);
        Ok(())
    }

    /// A click on a figure in the sheet's copy.
    pub(crate) fn table_cell(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let body = ObjectName::from(str_arg(args, "body")?);
        let row = u64_arg(args, "row")? as usize;
        let column = Column::of(str_arg(args, "column")?)
            .ok_or(cad_words::Text::from(words::WHICH_COLUMN))?;
        let (_, table, _) = self.sheet_copy(&body)?;
        let value = column.read(
            table
                .rows()
                .get(row)
                .ok_or(cad_words::Text::from(words::THAT_ROW_IS_GONE))?,
        );
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let text = cell_text(column, value, d.units);
        d.begin_typing(PartField::TableCell { body, row, column }, text);
        Ok(())
    }

    fn change_copy(
        &mut self,
        body: ObjectName,
        change: impl FnOnce(&BendTable) -> Result<BendTable, BendError>,
    ) -> Result<(), cad_words::Text> {
        let (name, table, from) = self.sheet_copy(&body)?;
        let table = change(&table).map_err(|e| e.text())?;
        self.send_sheet_rule(body, BendRule::Material { name, table, from });
        Ok(())
    }

    pub(crate) fn table_add_row(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let body = ObjectName::from(str_arg(args, "body")?);
        self.change_copy(body, row_added)
    }

    pub(crate) fn table_remove_row(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let body = ObjectName::from(str_arg(args, "body")?);
        let row = u64_arg(args, "row")? as usize;
        self.change_copy(body, |t| row_removed(t, row))
    }

    pub(crate) fn table_name(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let body = ObjectName::from(str_arg(args, "body")?);
        let (name, ..) = self.sheet_copy(&body)?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.begin_typing(PartField::TableName { body }, name);
        Ok(())
    }

    pub(crate) fn table_source(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let body = ObjectName::from(str_arg(args, "body")?);
        let (_, table, _) = self.sheet_copy(&body)?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.begin_typing(PartField::TableSource { body }, table.source().to_owned());
        Ok(())
    }

    /// A typed value in a table: what `type_bend_field` passes on.
    pub(crate) fn type_table_field(
        &mut self,
        target: PartField,
        text: &str,
    ) -> Result<(), cad_words::Text> {
        match target {
            PartField::TableCell { body, row, column } => {
                // left as it opened: a click in and out must not round a figure down to
                // what its field shows
                let (_, table, _) = self.sheet_copy(&body)?;
                let units = self.units();
                if let Some(r) = table.rows().get(row)
                    && cell_text(column, column.read(r), units) == text.trim()
                {
                    return Ok(());
                }
                let d = self
                    .active()
                    .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
                let value = crate::evaluate::read_value(d, text, column.field())?;
                self.change_copy(body, |t| figure_typed(t, row, column, value))
            }
            PartField::TableName { body } => {
                let (name, table, from) = self.sheet_copy(&body)?;
                if name == text.trim() {
                    return Ok(());
                }
                self.send_sheet_rule(
                    body,
                    BendRule::Material {
                        name: text.trim().to_owned(),
                        table,
                        from,
                    },
                );
                Ok(())
            }
            PartField::TableSource { body } => {
                let (_, table, _) = self.sheet_copy(&body)?;
                if table.source() == text.trim() {
                    return Ok(());
                }
                self.change_copy(body, |t| Ok(t.with_source(text.trim().to_owned())))
            }
            _ => Ok(()),
        }
    }

    /// The sheet's copy into the library's tables: as a new one, or over the one it came
    /// from. The library is the app's, so every part sees it; no part's copy follows.
    pub(crate) fn table_keep(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let body = ObjectName::from(str_arg(args, "body")?);
        let (name, table, from) = self.sheet_copy(&body)?;
        let kept_id = match &from {
            Some(TableFrom::Library { id }) => Some(id.clone()),
            _ => None,
        };
        let mut lib = (*self.library).clone();
        let id = lib.keep_bend_table(kept_id.as_deref(), &name, table.clone())?;
        self.set_library(lib);
        self.say_status(words::name_is_in_my_tables(&name), false);
        self.send_sheet_rule(
            body,
            BendRule::Material {
                name,
                table,
                from: Some(TableFrom::Library { id }),
            },
        );
        Ok(())
    }

    /// The sheet's copy into the organisation's tables: a new one, or the next revision
    /// of the one it came from. The server refuses anyone but an admin, and a revision
    /// someone else has saved over.
    pub(crate) fn table_share(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let body = ObjectName::from(str_arg(args, "body")?);
        let (name, table, from) = self.sheet_copy(&body)?;
        let (id, based_on) = match &from {
            Some(TableFrom::Shared { id, revision })
                if self
                    .pdm
                    .bend_tables
                    .iter()
                    .any(|t| t.id.0.to_string() == *id) =>
            {
                let id = uuid::Uuid::parse_str(id)
                    .map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
                (BendTableId(id), Some(*revision))
            }
            _ => (BendTableId::new(), None),
        };
        let params = SaveBendTable {
            id,
            based_on,
            body: body_of(&name, &table),
        };
        params.body.check().map_err(crate::pdm_state::imbrex_said)?;
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(cad_words::Text::from(words::SIGN_IN_TO_IMBREX_TO_SHARE));
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::SaveBendTableMethod>(&params)
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(saved) => s.table_shared(body, name, table, saved),
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |s| s.say_status(s.pdm.away(), true),
        );
        Ok(())
    }

    fn table_shared(
        &mut self,
        body: ObjectName,
        name: String,
        table: BendTable,
        saved: SharedBendTable,
    ) {
        let org = self.pdm.org_name().unwrap_or(pdm!()).to_owned();
        self.say_status(
            words::name_is_revision_revision_in_org(&name, &org, &saved.revision),
            false,
        );
        let from = TableFrom::Shared {
            id: saved.id.0.to_string(),
            revision: saved.revision,
        };
        match self.pdm.bend_tables.iter_mut().find(|t| t.id == saved.id) {
            Some(t) => *t = saved,
            None => self.pdm.bend_tables.push(saved),
        }
        self.send_sheet_rule(
            body,
            BendRule::Material {
                name,
                table,
                from: Some(from),
            },
        );
    }

    /// A kept table gone. No part changes: each holds its own copy.
    pub(crate) fn table_forget(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        if let Some(id) = args.get("mine").and_then(Value::as_str) {
            let mut lib = (*self.library).clone();
            lib.forget_bend_table(id);
            self.set_library(lib);
            return Ok(());
        }
        let id = str_arg(args, "shared")?;
        let table = BendTableId(
            uuid::Uuid::parse_str(id).map_err(|e| cad_words::Text::verbatim(e.to_string()))?,
        );
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(cad_words::Text::from(words::SIGN_IN_TO_IMBREX_FIRST));
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::DeleteBendTable>(&OnBendTable { table })
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(_) => s.pdm.bend_tables.retain(|t| t.id != table),
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |s| s.say_status(s.pdm.away(), true),
        );
        Ok(())
    }

    /// What the organisation's tables are now.
    pub(crate) fn pdm_load_bend_tables(&mut self) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::ListBendTables>(
                            &pdm_protocol::methods::NoParams {},
                        )
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(list) => s.pdm.bend_tables = list,
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |_| {},
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(thickness: f64, r_over_t: f64, k: f64) -> BendRow {
        BendRow {
            thickness,
            r_over_t,
            k,
        }
    }

    fn table(rows: &[BendRow]) -> BendTable {
        BendTable::new(rows.to_vec()).unwrap()
    }

    #[test]
    fn a_figure_typed_keeps_the_rows_in_order() {
        let t = table(&[row(0.0, 1.0, 0.3), row(0.0, 3.0, 0.4)]);
        // past the next row: no mistake, it moves
        let moved = figure_typed(&t, 0, Column::RadiusOverThickness, 5.0).unwrap();
        assert_eq!(moved.rows()[0], row(0.0, 3.0, 0.4));
        assert_eq!(moved.rows()[1], row(0.0, 5.0, 0.3));
        // on another row's r/t: that is a mistake, and it says so
        assert_eq!(
            figure_typed(&t, 0, Column::RadiusOverThickness, 3.0).unwrap_err(),
            BendError::TableOrder
        );
        assert_eq!(
            figure_typed(&t, 0, Column::K, 1.5).unwrap_err(),
            BendError::K
        );
    }

    #[test]
    fn a_figure_opens_to_enough_places_to_tell_it_from_a_rounded_one() {
        // DIN's K at r/s 0.65 is 0.27822..: the panel's 0.278, its field 0.2782
        assert_eq!(
            cell_text(Column::K, 0.278_228_339, cad_core::units::Units::MM),
            "0.2782"
        );
        assert_eq!(cell_text(Column::K, 0.4, cad_core::units::Units::MM), "0.4");
        assert_eq!(
            cell_text(Column::Thickness, 2.0, cad_core::units::Units::MM),
            "2"
        );
        assert_eq!(
            cell_text(
                Column::RadiusOverThickness,
                5.0119,
                cad_core::units::Units::MM
            ),
            "5.012"
        );
    }

    #[test]
    fn rows_for_any_thickness_become_rows_for_one_together() {
        let t = table(&[row(0.0, 1.0, 0.3), row(0.0, 3.0, 0.4)]);
        let two = figure_typed(&t, 1, Column::Thickness, 2.0).unwrap();
        assert!(two.rows().iter().all(|r| r.thickness == 2.0));
        // a row of another thickness among them then stays on its own
        let more = row_added(&two).unwrap();
        let more = figure_typed(&more, 2, Column::Thickness, 3.0).unwrap();
        assert_eq!(more.rows().iter().filter(|r| r.thickness == 2.0).count(), 2);
        assert_eq!(more.rows().iter().filter(|r| r.thickness == 3.0).count(), 1);
        // and back to any is refused while two thicknesses need telling apart
        assert_eq!(
            figure_typed(&more, 2, Column::Thickness, 0.0).unwrap_err(),
            BendError::TableThickness
        );
        // from one thickness, they all go
        let any = figure_typed(&two, 0, Column::Thickness, 0.0).unwrap();
        assert!(any.rows().iter().all(|r| r.thickness == 0.0));
    }

    #[test]
    fn a_row_added_can_be_read_and_the_last_cannot_go() {
        let t = table(&[row(0.0, 1.5, 0.3)]);
        let two = row_added(&t).unwrap();
        assert_eq!(two.rows()[1], row(0.0, 2.0, 0.3));
        let three = row_added(&two).unwrap();
        assert_eq!(three.rows()[2], row(0.0, 3.0, 0.3));
        let back = row_removed(&three, 1).unwrap();
        assert_eq!(back.rows().len(), 2);
        assert_eq!(back.rows()[1].r_over_t, 3.0);
        assert_eq!(row_removed(&t, 0).unwrap_err(), BendError::EmptyTable);
    }

    #[test]
    fn a_table_goes_to_the_organisation_and_back_as_itself() {
        for t in [BendTable::din_6935(), BendTable::faa_aircraft()] {
            let body = body_of(" Press 2 ", &t);
            assert_eq!(body.name, "Press 2");
            assert!(body.check().is_ok());
            // over the wire, as the server hands it to the next computer
            let saved = SharedBendTable {
                id: BendTableId::new(),
                revision: 1,
                body,
                by: None,
                at: 0,
            };
            let text = serde_json::to_string(&saved).unwrap();
            let read: SharedBendTable = serde_json::from_str(&text).unwrap();
            assert_eq!(table_of_shared(&read).unwrap(), t);
        }
    }

    fn shared(id: BendTableId, name: &str, revision: u32, t: &BendTable) -> SharedBendTable {
        SharedBendTable {
            id,
            revision,
            body: body_of(name, t),
            by: None,
            at: 0,
        }
    }

    #[test]
    fn a_copy_says_how_it_stands_and_nothing_moves_it() {
        let t = table(&[row(0.0, 1.0, 0.3)]);
        let changed = figure_typed(&t, 0, Column::K, 0.35).unwrap();
        let id = BendTableId::new();
        let from = TableFrom::Shared {
            id: id.0.to_string(),
            revision: 2,
        };
        let lib = Library::default();
        let stood = |name: &str, table: &BendTable, list: Option<&[SharedBendTable]>| {
            stands(name, table, Some(&from), &lib, list)
        };
        let at = |r| [shared(id, "Press 2", r, &t)];
        assert_eq!(
            stood("Press 2", &t, Some(&at(2))),
            Stands::Shared { revision: 2 }
        );
        assert_eq!(
            stood("Press 2", &changed, Some(&at(2))),
            Stands::SharedChanged { revision: 2 }
        );
        assert_eq!(
            stood("Press 3", &t, Some(&at(2))),
            Stands::SharedChanged { revision: 2 },
            "renamed is changed too"
        );
        assert_eq!(
            stood("Press 2", &t, Some(&at(3))),
            Stands::SharedBehind {
                revision: 2,
                latest: 3
            }
        );
        assert_eq!(
            stood("Press 2", &t, Some(&[])),
            Stands::SharedGone { revision: 2 }
        );
        assert_eq!(
            stood("Press 2", &t, None),
            Stands::SharedUnknown { revision: 2 },
            "with nobody signed in it cannot say"
        );
        assert_eq!(stands("Steel", &t, None, &lib, None), Stands::Unkept);
    }

    #[test]
    fn a_library_copy_says_how_it_stands() {
        let t = table(&[row(0.0, 1.0, 0.3)]);
        let mut lib = Library::default();
        let id = lib.keep_bend_table(None, "Mine", t.clone()).unwrap();
        let from = TableFrom::Library { id: id.clone() };
        let of = |name: &str, table: &BendTable, lib: &Library| {
            stands(name, table, Some(&from), lib, None)
        };
        assert_eq!(of("Mine", &t, &lib), Stands::Mine);
        let changed = figure_typed(&t, 0, Column::K, 0.35).unwrap();
        assert_eq!(of("Mine", &changed, &lib), Stands::MineChanged);
        assert_eq!(of("Other", &t, &lib), Stands::MineChanged);
        lib.forget_bend_table(&id);
        assert_eq!(of("Mine", &t, &lib), Stands::MineGone);
    }

    #[test]
    fn a_new_table_starts_from_what_the_bend_comes_to() {
        assert_eq!(first_row(Some(0.37)).k, 0.37);
        assert_eq!(first_row(None).k, 0.5);
        assert_eq!(first_row(None).thickness, 0.0, "any thickness");
    }
}
