//! A document's units in the app: which [`Units`] every
//! value of the document in front reads and is typed in, and changing
//! them. GPUI-free.
//!
//! Each document keeps its own: a part's and an
//! assembly's in their file (`files::section::UNITS`), a drawing's in its
//! Drawing Properties as before; a new one takes Settings' (Get Started's
//! Units). Changing a part's or an assembly's is one step of its Undo and
//! a change to it (`AppStep::Units`); nothing in it changes but how it
//! reads, every length and expression being kept in millimetres
//! (`cad_core::units`).
//!
//! Every view asks [`AppState::units`] and goes through its `show`,
//! `number`, `field` and `read`: no widget has units of its own.

use crate::app_state::{AppState, FINISH_FIRST, OpenDocument};
use crate::menus::{MenuEntry, MenuItem, OpenMenu};
use crate::part_state::AppStep;
use cad_core::units::{LengthUnit, MassUnit, Units};
use cad_words::ui::app_units as words;
use serde_json::{Value, json};

impl AppState {
    /// The units of the document in front, a part's, an assembly's or a
    /// drawing's; Settings' with none (the start page, a new document).
    pub fn units(&self) -> Units {
        if let Some(d) = self.drawing() {
            return d.drawing.units();
        }
        match self.active() {
            Some(d) => d.units,
            None => self.default_units(),
        }
    }

    /// What a new document takes: Settings' Units (Get Started's).
    pub fn default_units(&self) -> Units {
        Units::of(self.settings.units)
    }

    /// The units of the open document `doc`, Settings' if it is not open.
    pub fn units_of(&self, doc: cad_core::ids::DocId) -> Units {
        self.documents
            .iter()
            .find(|d| d.id == doc)
            .map(|d| d.units)
            .unwrap_or_else(|| self.default_units())
    }

    /// The units of the open document of an Imbrex item, Settings' if
    /// none is open: what comparing its versions reads in.
    pub(crate) fn units_of_item(&self, item: pdm_protocol::ItemId) -> Units {
        self.documents
            .iter()
            .find(|d| self.pdm_link(d.id).is_some_and(|l| l.item == item))
            .map(|d| d.units)
            .unwrap_or_else(|| self.default_units())
    }

    /// `document.units`: the document in front reads in `unit` (`mm`,
    /// `cm`, `m`, `in`, `ft`), or its masses in `mass` (`g`, `kg`, `t`,
    /// `lb`, or `auto`, by how big each is). A drawing's
    /// are its Drawing Properties'; a part's or an assembly's one step of
    /// its Undo.
    pub(crate) fn set_document_units(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let mut to = self.units();
        let (prop, value) = match args.get("mass").and_then(Value::as_str) {
            Some(m) => {
                to.mass = parse_mass(m).ok_or(cad_words::Text::from(words::SAY_WHICH_MASS_UNIT))?;
                ("mass_unit", m)
            }
            None => {
                to.length = args
                    .get("unit")
                    .and_then(Value::as_str)
                    .and_then(LengthUnit::parse)
                    .ok_or(cad_words::Text::from(words::SAY_WHICH_UNIT_MM_CM_M))?;
                ("units", to.length.suffix())
            }
        };
        if self.drawing().is_some() {
            self.run(
                "drawing.set",
                json!({ "target": "settings", "prop": prop, "value": value }),
            );
            return Ok(());
        }
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let doc = d.id;
        if d.units == to {
            return Ok(());
        }
        if d.session().is_some() || d.feature_tool.is_some() {
            return Err(FINISH_FIRST.into());
        }
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why.into());
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let before = d.units;
        d.units = to;
        let number = self.next_library_step;
        self.next_library_step += 1;
        self.library_steps
            .insert(number, AppStep::Units(before, to));
        self.send_library_step(doc, words::UNITS, number, vec![]);
        Ok(())
    }

    /// `document.units_menu`: the five units, the document's ticked, and the
    /// units its masses read in, from the status bar's unit.
    pub(crate) fn open_units_menu(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let at = crate::settings::menu_at(args);
        let now = self.units();
        let row = |label: &str, args: Value, on: bool| {
            MenuEntry::Item(MenuItem {
                label: label.to_owned(),
                icon: None,
                command: Some(("document.units", args)),
                key_for: None,
                keys: None,
                enabled: true,
                note: None,
                danger: false,
                checked: on,
                children: vec![],
                many: false,
                views: None,
            })
        };
        let mut entries: Vec<MenuEntry> = LengthUnit::ALL
            .into_iter()
            .map(|u| row(u.label(), json!({ "unit": u.suffix() }), u == now.length))
            .collect();
        entries.push(MenuEntry::Separator);
        entries.push(crate::menus::heading_item(words::MASS.text().to_owned()));
        entries.extend(
            mass_choices()
                .into_iter()
                .map(|(label, key, unit)| row(label, json!({ "mass": key }), unit == now.mass)),
        );
        self.menu = Some(OpenMenu::new(at, entries));
        Ok(())
    }
}

/// What a document's masses may read in: each one's name, its key in a
/// command's arguments, and the unit, none for by how big each is.
pub(crate) fn mass_choices() -> Vec<(&'static str, &'static str, Option<MassUnit>)> {
    std::iter::once((words::AUTOMATIC.text(), "auto", None))
        .chain(
            MassUnit::ALL
                .into_iter()
                .map(|u| (u.label(), u.suffix(), Some(u))),
        )
        .collect()
}

/// The choice a key of [`mass_choices`] names.
pub(crate) fn parse_mass(key: &str) -> Option<Option<MassUnit>> {
    mass_choices()
        .into_iter()
        .find(|(_, k, _)| *k == key)
        .map(|(_, _, u)| u)
}

impl OpenDocument {
    /// Its units as Undo or Redo leave them.
    pub(crate) fn set_units(&mut self, units: Units) {
        self.units = units;
    }
}
