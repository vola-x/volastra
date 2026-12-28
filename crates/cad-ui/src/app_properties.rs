//! A model's properties in the app, without GPUI: the Properties panel's
//! sections and rows, typing a name, a value, a unit or a Choice's list
//! into them, and the commands that add, rename, set, move, re-kind,
//! require and delete a property.
//!
//! The engine keeps them (`property.*`, each one undo step and a change to
//! the model, `part_changed`); what is checked here first (a name taken, a
//! value not of its kind) the engine checks again, so a refusal shows in
//! place, under the field, before anything is sent. A property some
//! configuration has a value of its own for is read-only here: its values
//! are changed in the Configuration table, on its Properties side.
//!
//! The physical properties (material, mass, volume, surface area, centre of
//! mass) are worked out from the model and never typed: the mass is asked of
//! the engine in the background while the panel shows
//! ([`AppState::properties_want_mass`]), as a drawing's `{{mass}}` is.
//! View: `properties_panel.rs`.

use crate::app_state::{AppState, KernelReply, OpenDocument, block, human_text};
use crate::busy::Task;
use crate::docks::{Kind as DockKind, PanelId, Side};
use crate::part_state::PartField;
use cad_core::document::DocumentState;
use cad_core::ids::DocId;
use cad_core::properties::{Group, Kind, Properties, PropertyState};
use cad_kernel::{KernelClient, KernelError};
use cad_protocol::methods::property as pp;
use cad_words::Shown;
use cad_words::ui::app_properties as words;
use serde_json::Value;

/// What a property's row is, by its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Text,
    Number,
    Choice,
    YesNo,
}

impl RowKind {
    pub fn of(kind: &Kind) -> RowKind {
        match kind {
            Kind::Text => RowKind::Text,
            Kind::Number { .. } => RowKind::Number,
            Kind::Choice { .. } => RowKind::Choice,
            Kind::YesNo => RowKind::YesNo,
        }
    }
}

/// One property's row in the panel, as it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct PropertyRow {
    pub key: String,
    pub name: String,
    pub kind: RowKind,
    /// A Number's unit.
    pub unit: String,
    pub group: Group,
    pub required: bool,
    /// Required and with no value in some configuration:
    /// its `*` lit.
    pub missing: bool,
    /// Required and with no value in the configuration showing: its box
    /// ringed, saying Required.
    pub missing_here: bool,
    /// The model's value as kept (a text with its `{{names}}`).
    pub value: String,
    /// What it comes to in the configuration showing.
    pub shown: String,
    /// A text that names variables: what it comes to goes under it.
    pub names: bool,
    /// What could not be filled in of it.
    pub problems: Vec<cad_words::Text>,
    /// Some configuration has its own: read-only here, changed in the
    /// table.
    pub varies: bool,
    /// One of the model's own: its menu renames, re-kinds and deletes it.
    pub own: bool,
}

/// The model's properties as rows, in the panel's order.
pub fn rows(d: &OpenDocument) -> Vec<PropertyRow> {
    d.properties()
        .iter()
        .map(|p| {
            let mut r = row(p);
            // required and with no value in some configuration: its `*` lit
            r.missing |= d.missing().iter().any(|m| m.key == p.property.key);
            r
        })
        .collect()
}

/// How many required values are not set: one a configuration where a
/// required property comes to nothing, or the model's.
pub fn missing_count(d: &OpenDocument) -> usize {
    d.missing().iter().map(|m| m.count()).sum()
}

fn row(p: &PropertyState) -> PropertyRow {
    let q = &p.property;
    PropertyRow {
        key: q.key.clone(),
        name: q.shown_name().to_owned(),
        kind: RowKind::of(&q.kind),
        unit: match &q.kind {
            Kind::Number { unit } => unit.clone(),
            _ => String::new(),
        },
        group: q.group,
        required: q.required,
        missing: q.required && p.shown.trim().is_empty(),
        missing_here: q.required && p.shown.trim().is_empty(),
        value: q.value.clone(),
        shown: p.shown.clone(),
        names: q.kind == Kind::Text && q.value.contains("{{"),
        problems: p.problems.clone(),
        varies: p.varies,
        own: q.group == Group::Model,
    }
}

/// A property's value as the model has it (not a configuration's own),
/// braces filled in where the configuration showing has no own: what
/// the PDM keeps of the item.
pub fn model_value(p: &PropertyState) -> String {
    if p.here == p.property.value {
        p.shown.clone()
    } else {
        p.property.value.clone()
    }
}

/// The model's name: its Title, which is not stored as a property.
pub fn title(d: &OpenDocument) -> String {
    d.state
        .part
        .as_ref()
        .map(|p| p.label.clone())
        .or_else(|| d.state.assembly.as_ref().map(|a| a.label.clone()))
        .unwrap_or_default()
}

/// The listing as the core's `Properties`, to check a name against.
fn definitions(d: &OpenDocument) -> Properties {
    Properties::from(
        d.properties()
            .iter()
            .map(|p| p.property.clone())
            .collect::<Vec<_>>(),
    )
}

/// Why `name` cannot be a property's (`of`: the one renamed), as the
/// engine would refuse it.
pub fn name_problem(d: &OpenDocument, name: &str, of: Option<&str>) -> Option<cad_words::Text> {
    let vars = d.state.variables();
    definitions(d).name_problem(name, of, &|k| vars.iter().any(|v| v.name == k))
}

/// The property `key` names, as listed.
fn listed<'a>(d: &'a OpenDocument, key: &str) -> Option<&'a PropertyState> {
    d.properties().iter().find(|p| p.property.key == key)
}

/// Whether the field being typed in is a text property's, whose `{{names}}`
/// the variables' list offers (`variable_list`): the model's value, or a
/// configuration's own in the table.
pub fn braced(d: &OpenDocument) -> bool {
    // a body's rule or text: a property's text's names
    if crate::app_state::body_numbers::typing_body(d) {
        return true;
    }
    let key = match d.pane.typing.as_ref().map(|e| &e.target) {
        Some(PartField::PropertyValue(key)) => key,
        Some(PartField::ConfigurationProperty { property, .. }) => property,
        _ => return false,
    };
    listed(d, key).is_some_and(|p| p.property.kind == Kind::Text)
}

/// The physical properties' rows: worked out from the model, never typed.
#[derive(Clone, Debug, PartialEq)]
pub struct PhysicalRow {
    pub label: &'static str,
    /// None: not known (yet), `wait` saying why.
    pub value: Option<String>,
    pub wait: String,
    /// It varies by configuration and is a column of the table: its mark,
    /// a click opening the table at it.
    pub varies: bool,
    /// Edit Mass Properties under it, opening the Mass Properties panel,
    /// where a body's mass is typed over its material's.
    pub opens_mass: bool,
}

/// Material, Mass, Volume, Surface area, Centre of mass of the part as the
/// configuration showing has it; an assembly's the same of all its components
/// but the material, each part having its own.
pub fn physical(d: &OpenDocument) -> Vec<PhysicalRow> {
    if let Some(a) = &d.state.assembly {
        return match a.components.is_empty() {
            true => vec![],
            false => weighed_rows(d, None),
        };
    }
    let Some(part) = d.state.part.as_ref() else {
        return vec![];
    };
    // by name, each once (a body names its material by id)
    let mut materials: Vec<String> = Vec::new();
    for b in &part.bodies {
        if let Some(m) = b.material.as_deref() {
            let m = d.look_name(cad_core::materials::LookKind::Material, m);
            if !materials.contains(&m) {
                materials.push(m);
            }
        }
    }
    // a body's material varies: the table has a column for it
    let material_varies = d.many_configurations()
        && d.pane
            .configuration_table
            .as_ref()
            .is_some_and(|t| !t.materials.is_empty());
    let solids = part
        .bodies
        .iter()
        .any(|b| b.kind == cad_core::document::BodyKind::Solid);
    let mut rows = vec![PhysicalRow {
        label: words::MATERIAL.text(),
        value: Some(if materials.is_empty() {
            words::NONE.text().to_owned()
        } else {
            materials.join(cad_words::app::LIST_SEPARATOR.text())
        }),
        wait: String::new(),
        varies: material_varies,
        opens_mass: false,
    }];
    rows.extend(weighed_rows(d, Some(solids)));
    rows
}

/// Mass, Volume, Surface area and Centre of mass, as the engine measured them.
/// `solids`: whether there is a solid; none, the measuring says.
fn weighed_rows(d: &OpenDocument, solids: Option<bool>) -> Vec<PhysicalRow> {
    let mass = d
        .evaluate
        .mass
        .as_ref()
        .filter(|_| !d.evaluate.mass_stale)
        .map(|r| crate::evaluate::whole_mass(d, r));
    // a part with no bodies: nothing is measured
    let empty = d.state.part.as_ref().is_some_and(|p| p.bodies.is_empty());
    let solids = solids.unwrap_or_else(|| mass.as_ref().is_some_and(|m| m.volume > 0.0));
    let wait = if d.evaluate.mass_unanswered {
        words::NOT_MEASURED.text().to_owned()
    } else {
        words::MEASURING.text().to_owned()
    };
    // the part's units
    let u = d.units;
    // a screw or a boat, as Mass Properties says it
    let show = |v, q| match d.state.assembly.is_some() {
        true => u.show_any_size(v, q).to_string(),
        false => u.show(v, q).to_string(),
    };
    use cad_core::units::Quantity;
    let row = |label, value: Option<String>| PhysicalRow {
        label,
        value,
        wait: wait.clone(),
        varies: false,
        opens_mass: false,
    };
    vec![
        PhysicalRow {
            opens_mass: true,
            ..row(
                words::MASS.text(),
                mass.as_ref().map(|m| {
                    if m.mass > 0.0 {
                        show(m.mass, Quantity::Mass)
                    } else if solids {
                        words::NO_MATERIAL.text().to_owned()
                    } else {
                        words::NONE.text().to_owned()
                    }
                }),
            )
        },
        row(
            words::VOLUME.text(),
            mass.as_ref()
                .map(|m| show(m.volume, Quantity::Volume))
                .filter(|_| solids)
                .or_else(|| mass.as_ref().map(|_| words::NONE.text().to_owned())),
        ),
        row(
            words::SURFACE_AREA.text(),
            mass.as_ref().map(|m| show(m.area, Quantity::Area)),
        ),
        row(
            words::CENTRE_OF_MASS.text(),
            mass.as_ref().map(|m| match m.centre {
                Some(p) => Shown::list([
                    u.number(p[0], Quantity::Length),
                    u.number(p[1], Quantity::Length),
                    u.show(p[2], Quantity::Length),
                ])
                .to_string(),
                None => words::NONE.text().to_owned(),
            }),
        ),
    ]
    .into_iter()
    .map(|mut r| {
        if empty {
            r.value = Some(words::NONE.text().into());
        }
        r
    })
    .collect()
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

/// A kind as a command names it: `"text"`, `"number"`, `"choice"`,
/// `"yes_no"`.
fn kind_name(args: &Value) -> Option<&str> {
    str_arg(args, "kind")
}

impl AppState {
    /// The properties' commands; `None` for anything else.
    pub(crate) fn property_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        if !id.starts_with("property.") {
            return None;
        }
        let r = match id {
            "property.show" => {
                self.dock_show(PanelId::ModelProperties);
                Ok(())
            }
            // the Model properties' +: a row with an empty name box
            "property.new" => self.begin_new_property(),
            // {"key"}: typing starts in its value
            "property.edit" => self.begin_property_value(args),
            // {"key", "value"}
            "property.set" => {
                let key = str_arg(args, "key").unwrap_or_default().to_owned();
                let value = str_arg(args, "value").unwrap_or_default().to_owned();
                self.set_property(key, value)
            }
            // {"key"}: a Yes or No's tick, not set or No to Yes, Yes to No
            "property.toggle" => self.toggle_property(args),
            // {"key"}: typing starts in its name
            "property.rename" => self.begin_property_rename(args),
            // {"key", "required"?}: none, the other way
            "property.required" => self.require_property(args),
            // {"key", "kind"}: Number and Choice ask their unit and list
            "property.kind" => self.rekind_property(args),
            // {"key", "by": -1 | 1}: up or down among the model's own
            "property.move" => self.move_property(args),
            "property.delete" => self.delete_property(args),
            // {"key"?}: the Configuration table, on Properties, at it
            "property.table" => self.property_table(args),
            // {"item"?}: the table on Properties showing only what has a
            // required value missing, the item's open
            // document's when one is named
            "property.missing_table" => self.missing_table(args),
            _ => return None,
        };
        Some(r)
    }

    /// The document a property command acts on, where it may: one whose
    /// engine keeps properties, nothing open that is a step of its own,
    /// and (`changes`) one PDM lets change here.
    pub(crate) fn propertied(&mut self, changes: bool) -> Result<DocId, cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.state.part.is_none() && d.state.assembly.is_none() {
            return Err(words::PROPERTIES_BELONG_TO_A_PART_OR.into());
        }
        // every engine that keeps them lists the core ones
        if d.properties().is_empty() {
            return Err(words::THIS_ENGINE_KEEPS_NO_PROPERTIES.into());
        }
        if let Some(why) = crate::part_variables::variables_wait(d) {
            return Err(why.into());
        }
        let doc = d.id;
        if changes && let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why);
        }
        Ok(doc)
    }

    /// Sends one `property.*` change; the document's new state comes back.
    fn property_request(
        &mut self,
        doc: DocId,
        what: cad_words::Msg,
        job: impl FnOnce(&KernelClient) -> Result<DocumentState, KernelError> + Send + 'static,
    ) {
        // a property builds nothing: nothing holds the app for it
        self.worker
            .submit_as(Task::Background, move |k| match job(k) {
                Ok(tree) => KernelReply::Tree { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: what.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            });
    }

    fn property_key(&self, args: &Value) -> Result<(DocId, PropertyState), cad_words::Text> {
        let d = self.active().ok_or(words::OPEN_A_PART_FIRST)?;
        let key = str_arg(args, "key").ok_or(words::WHICH_PROPERTY)?;
        let p = listed(d, key).ok_or_else(|| words::the_model_has_no_property_key(&key))?;
        Ok((d.id, p.clone()))
    }

    fn begin_new_property(&mut self) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        self.propertied(true)?;
        self.dock_show(PanelId::ModelProperties);
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.pane.property_error = None;
        d.begin_typing(PartField::NewProperty, String::new());
        Ok(())
    }

    fn begin_property_value(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        self.propertied(true)?;
        let (_, p) = self.property_key(args)?;
        if p.varies {
            return Err(words::name_has_a_value_per_configuration(
                &p.property.shown_name(),
            ));
        }
        let text = match &p.property.kind {
            Kind::YesNo | Kind::Choice { .. } => {
                return Err(words::name_is_picked_not_typed(&p.property.name));
            }
            _ => p.property.value.clone(),
        };
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.pane.property_error = None;
        d.begin_typing(PartField::PropertyValue(p.property.key), text);
        Ok(())
    }

    fn begin_property_rename(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        self.propertied(true)?;
        let (_, p) = self.property_key(args)?;
        if p.property.group != Group::Model {
            return Err(words::name_cannot_be_renamed_only_model(
                &p.property.shown_name(),
            ));
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.pane.property_error = None;
        d.begin_typing(PartField::PropertyName(p.property.key), p.property.name);
        Ok(())
    }

    /// What was typed into a property's field: a name taken or a value not
    /// of its kind keeps the field open, saying why; nothing typed, or
    /// nothing changed, sends nothing.
    pub(crate) fn commit_property_field(
        &mut self,
        target: PartField,
        text: String,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.pane.property_error = None;
        let refuse =
            |d: &mut OpenDocument, target: PartField, text: String, why: cad_words::Text| {
                d.begin_typing(target, text);
                if let Some(t) = d.pane.typing.as_mut() {
                    t.buf.click(t.buf.text.len(), 1, false);
                }
                d.pane.property_error = Some(why.clone().into());
                Err(why)
            };
        match target {
            PartField::NewProperty => {
                if text.is_empty() {
                    return Ok(());
                }
                if let Some(why) = name_problem(d, &text, None) {
                    return refuse(d, PartField::NewProperty, text, why);
                }
                let doc = self.propertied(true)?;
                let p = pp::AddParams {
                    doc,
                    name: text,
                    kind: Kind::Text,
                    required: false,
                    starts: String::new(),
                };
                self.property_request(doc, words::ADD_PROPERTY, |k| block(k.property_add(p)));
                Ok(())
            }
            PartField::PropertyName(key) => {
                let Some(p) = listed(d, &key) else {
                    return Ok(());
                };
                if text.is_empty() || text == p.property.name {
                    return Ok(());
                }
                if let Some(why) = name_problem(d, &text, Some(&key)) {
                    return refuse(d, PartField::PropertyName(key), text, why);
                }
                let doc = self.propertied(true)?;
                let p = pp::RenameParams {
                    doc,
                    key,
                    name: text,
                };
                self.property_request(doc, words::RENAME_PROPERTY, |k| block(k.property_rename(p)));
                Ok(())
            }
            PartField::PropertyValue(key) => {
                let Some(p) = listed(d, &key) else {
                    return Ok(());
                };
                let was = p.property.value.clone();
                match p.property.kind.check(&p.property.name, &text) {
                    Err(e) => refuse(d, PartField::PropertyValue(key), text, e.0),
                    Ok(v) if v == was => Ok(()),
                    Ok(v) => self.set_property(key, v),
                }
            }
            target @ (PartField::PropertyUnit(_) | PartField::PropertyChoices(_)) => {
                let (key, kind) = match &target {
                    PartField::PropertyUnit(key) => {
                        (key.clone(), Kind::Number { unit: text.clone() })
                    }
                    PartField::PropertyChoices(key) => {
                        let choices: Vec<String> = text
                            .split(',')
                            .map(|c| c.trim().to_owned())
                            .filter(|c| !c.is_empty())
                            .collect();
                        if choices.is_empty() {
                            return Ok(());
                        }
                        (key.clone(), Kind::Choice { choices })
                    }
                    _ => unreachable!("matched above"),
                };
                let Some(p) = listed(d, &key) else {
                    return Ok(());
                };
                // the kind tidied, and the model's value fitting it; the
                // configurations' own the engine checks, naming the one
                let fits = kind
                    .tidied()
                    .and_then(|k| k.check(&p.property.name, &p.property.value).map(|_| k));
                let same = p.property.kind == kind;
                match fits {
                    Err(e) => refuse(d, target, text, e.0),
                    Ok(_) if same => Ok(()),
                    Ok(kind) => {
                        let doc = self.propertied(true)?;
                        let p = pp::SetKindParams { doc, key, kind };
                        self.property_request(doc, words::EDIT_PROPERTY, |k| {
                            block(k.property_set_kind(p))
                        });
                        Ok(())
                    }
                }
            }
            _ => Ok(()),
        }
    }

    /// The model's value of `key`, checked by its kind here first.
    fn set_property(&mut self, key: String, value: String) -> Result<(), cad_words::Text> {
        let doc = self.propertied(true)?;
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let p = listed(d, &key).ok_or_else(|| words::the_model_has_no_property_key(&key))?;
        let value = p
            .property
            .kind
            .check(&p.property.name, &value)
            .map_err(|e| e.0)?;
        if value == p.property.value {
            return Ok(());
        }
        let p = pp::SetParams { doc, key, value };
        self.property_request(doc, words::EDIT_PROPERTY, |k| block(k.property_set(p)));
        Ok(())
    }

    fn toggle_property(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let (_, p) = self.property_key(args)?;
        if p.property.kind != Kind::YesNo {
            return Err(words::name_is_not_a_yes_or(&p.property.name));
        }
        if p.varies {
            return Err(words::name_has_a_value_per_configuration(
                &p.property.shown_name(),
            ));
        }
        let to = if p.property.value == "yes" {
            "no"
        } else {
            "yes"
        };
        self.set_property(p.property.key, to.into())
    }

    fn require_property(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let doc = self.propertied(true)?;
        let (_, p) = self.property_key(args)?;
        let required = args
            .get("required")
            .and_then(Value::as_bool)
            .unwrap_or(!p.property.required);
        if required == p.property.required {
            return Ok(());
        }
        let p = pp::SetRequiredParams {
            doc,
            key: p.property.key,
            required,
        };
        self.property_request(doc, words::EDIT_PROPERTY, |k| {
            block(k.property_set_required(p))
        });
        Ok(())
    }

    fn rekind_property(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let doc = self.propertied(true)?;
        let (_, p) = self.property_key(args)?;
        if p.property.group != Group::Model {
            return Err(words::name_cannot_change_kind_only_model(
                &p.property.shown_name(),
            ));
        }
        let key = p.property.key.clone();
        let kind = match kind_name(args).ok_or(cad_words::Text::from(words::WHICH_KIND))? {
            "text" => Kind::Text,
            "yes_no" => Kind::YesNo,
            // a unit and a list are typed first, in the row
            "number" => {
                let unit = match &p.property.kind {
                    Kind::Number { unit } => unit.clone(),
                    _ => String::new(),
                };
                let d = self
                    .active_mut()
                    .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
                d.pane.property_error = None;
                d.begin_typing(PartField::PropertyUnit(key), unit);
                return Ok(());
            }
            "choice" => {
                let list = match &p.property.kind {
                    Kind::Choice { choices } => choices.join(", "),
                    _ => String::new(),
                };
                let d = self
                    .active_mut()
                    .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
                d.pane.property_error = None;
                d.begin_typing(PartField::PropertyChoices(key), list);
                return Ok(());
            }
            other => return Err(words::no_kind_is_called_other(&other)),
        };
        if kind == p.property.kind {
            return Ok(());
        }
        kind.check(&p.property.name, &p.property.value)
            .map_err(|e| e.0)?;
        let p = pp::SetKindParams { doc, key, kind };
        self.property_request(doc, words::EDIT_PROPERTY, |k| block(k.property_set_kind(p)));
        Ok(())
    }

    fn move_property(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let doc = self.propertied(true)?;
        let (_, p) = self.property_key(args)?;
        let by = args.get("by").and_then(Value::as_i64).unwrap_or(1);
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        // its place among the model's own, which alone move
        let own: Vec<&str> = d
            .properties()
            .iter()
            .filter(|q| q.property.group == Group::Model)
            .map(|q| q.property.key.as_str())
            .collect();
        let at = own
            .iter()
            .position(|k| *k == p.property.key)
            .ok_or_else(|| words::name_cannot_be_moved_only_model(&p.property.shown_name()))?;
        let to = at as i64 + by;
        if to < 0 || to as usize >= own.len() {
            return Ok(());
        }
        let p = pp::MoveParams {
            doc,
            key: p.property.key,
            to: to as usize,
        };
        self.property_request(doc, words::MOVE_PROPERTY, |k| block(k.property_move(p)));
        Ok(())
    }

    fn delete_property(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let doc = self.propertied(true)?;
        let (_, p) = self.property_key(args)?;
        if p.property.group != Group::Model {
            return Err(words::name_cannot_be_deleted_only_model(
                &p.property.shown_name(),
            ));
        }
        let p = pp::KeyParams {
            doc,
            key: p.property.key,
        };
        self.property_request(doc, words::DELETE_PROPERTY, |k| block(k.property_delete(p)));
        Ok(())
    }

    /// The Configuration table on its Properties side, at `key`'s column.
    fn property_table(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.state.part.is_none() && d.state.assembly.is_none() {
            return Err(words::CONFIGURATIONS_BELONG_TO_A_PART_OR.into());
        }
        d.pane.configuration_side = crate::app_state::configurations::TableSide::Properties;
        d.pane.configuration_column = str_arg(args, "key").map(str::to_owned);
        self.open_configuration_table(None);
        Ok(())
    }

    /// The model's value of `key` in document `doc`, wherever it shows
    /// (the PDM's New Item's part number): one undo step of that document.
    pub(crate) fn property_set_on(&mut self, doc: DocId, key: &str, value: String) {
        let p = pp::SetParams {
            doc,
            key: key.to_owned(),
            value,
        };
        self.property_request(doc, words::EDIT_PROPERTY, |k| block(k.property_set(p)));
    }

    /// What the PDM keeps in an item's file and manifest of its part number
    /// and description: the model's, else, on an engine
    /// that keeps no properties, what its `pdm` section said.
    pub(crate) fn pdm_props(&self, doc: DocId) -> Option<crate::pdm_docs::ItemProps> {
        // a drawing has no model properties: its part number is the one its
        // file keeps for the PDM, as a part's was before them
        let Some(d) = self.doc(doc) else {
            return self.pdm.docs.props.get(&doc).cloned();
        };
        if d.properties().is_empty() {
            return self.pdm.docs.props.get(&doc).cloned();
        }
        let of = |key: &str| {
            d.properties()
                .iter()
                .find(|p| p.property.key == key)
                .map(model_value)
                .unwrap_or_default()
        };
        // an algorithmic part's are its script's base number and base
        // description, whatever arguments show: its properties are those of
        // the set showing
        let (part_number, description) = match &d.state.algo {
            Some(a) => (
                a.base_number.clone().unwrap_or_default(),
                a.base_description.clone().unwrap_or_default(),
            ),
            None => (of("part_number"), of("description")),
        };
        Some(crate::pdm_docs::ItemProps {
            part_number,
            description,
        })
    }

    /// Show in Table: the document showing, or the one
    /// open here of the PDM item `item`, its table on Properties showing
    /// the configurations with a required value missing.
    fn missing_table(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        if let Some(item) = args
            .get("item")
            .cloned()
            .and_then(|v| serde_json::from_value::<pdm_protocol::ItemId>(v).ok())
        {
            let doc = self
                .pdm
                .docs
                .links
                .iter()
                .find(|(_, l)| l.item == item)
                .map(|(d, _)| *d)
                .ok_or(cad_words::Text::from(words::OPEN_IT_HERE_TO_SET_THEM))?;
            let index = self
                .documents
                .iter()
                .position(|d| d.id == doc)
                .ok_or(cad_words::Text::from(words::OPEN_IT_HERE_TO_SET_THEM))?;
            self.pdm.view.dialog = None;
            // one the Add's tree opened out of sight takes a tab
            self.unhide(index);
            self.show_part(index);
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.pane.configuration_side = crate::app_state::configurations::TableSide::Properties;
        d.pane.configuration_missing_only = true;
        self.open_configuration_table(None);
        Ok(())
    }

    /// A property's menu, right-clicked in its row: what it offers by
    /// whose it is.
    pub fn open_property_menu(&mut self, key: &str, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        let entries = crate::menus::property_row(d, key);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// A Choice's value clicked: its choices to pick from.
    pub fn open_property_choices(&mut self, key: &str, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        let entries = crate::menus::property_choices(d, key);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// Whether panel `p` shows now, in a dock that shows.
    pub fn panel_showing(&self, p: PanelId) -> bool {
        let Some(kind) = self.dock_kind() else {
            return false;
        };
        Side::ALL.into_iter().any(|side| {
            self.dock_shown(kind, side)
                && self
                    .dock_open(kind, side)
                    .is_some_and(|e| e.panels().contains(&p))
        })
    }

    /// The Properties panel showing a part weighs it for its physical
    /// properties: asked of the engine once the part changes, in the
    /// background, as a drawing's `{{mass}}` is (`drawings_want_mass`).
    pub(crate) fn properties_want_mass(&mut self) {
        if !matches!(self.dock_kind(), Some(DockKind::Part | DockKind::Assembly))
            || !self.panel_showing(PanelId::ModelProperties)
        {
            return;
        }
        let Some(d) = self.active() else { return };
        let fresh = d.evaluate.mass.is_some() && !d.evaluate.mass_stale;
        let nothing = match &d.state.assembly {
            Some(a) => a.components.is_empty(),
            None => d.bodies().is_empty(),
        };
        if d.evaluate.mass_asked || fresh || d.evaluate.mass_unanswered || nothing {
            return;
        }
        let doc = d.id;
        let params = self.mass_wanted(doc);
        if let Some(d) = self.active_mut() {
            d.evaluate.mass_asked = true;
        }
        self.worker.submit_as(Task::Background, move |k| {
            use crate::evaluate::EvalReply;
            let reply = match block(k.part_mass_properties(params)) {
                Ok(r) => EvalReply::Mass(r),
                Err(_) => EvalReply::MassUnanswered,
            };
            KernelReply::Evaluate { doc, reply }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LaunchOptions;
    use cad_core::properties::Group;
    use std::time::{Duration, Instant};

    fn settle(s: &mut AppState) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.is_animating() && Instant::now() < deadline {
            s.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(2));
        }
        s.tick(Instant::now() + Duration::from_secs(10));
    }

    fn run(s: &mut AppState, id: &str, args: Value) -> Result<(), cad_words::Text> {
        let spec = s.commands.get(id).unwrap().id;
        let r = cad_commands::CommandHandler::execute(s, spec, args);
        settle(s);
        r
    }

    fn typed(s: &mut AppState, text: &str) {
        for c in text.chars() {
            assert!(s.text_input(&c.to_string(), Some(c), false), "{c}");
        }
    }

    fn enter(s: &mut AppState) {
        assert!(s.text_input("enter", None, false));
        settle(s);
    }

    /// A new part on the mock kernel, with the variable `d` (4).
    fn part() -> AppState {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        settle(&mut s);
        run(&mut s, "file.new", Value::Null).unwrap();
        run(
            &mut s,
            "variable.set",
            serde_json::json!({ "name": "d", "expression": "4" }),
        )
        .unwrap();
        s
    }

    fn doc(s: &AppState) -> &OpenDocument {
        s.active().unwrap()
    }

    fn get(s: &AppState, key: &str) -> PropertyRow {
        rows(doc(s))
            .into_iter()
            .find(|r| r.key == key)
            .unwrap_or_else(|| panic!("no property {key}"))
    }

    fn typing(s: &AppState) -> Option<PartField> {
        doc(s).pane.typing.as_ref().map(|e| e.target.clone())
    }

    /// The core ones are listed; + is a row with an empty name box that
    /// a name makes a property of and no name drops; a name taken keeps
    /// the box open saying why; each change is one undo step and a change
    /// to the part.
    #[test]
    fn a_property_is_made_named_and_refused_in_place() {
        let mut s = part();
        let keys: Vec<String> = rows(doc(&s)).into_iter().map(|r| r.key).collect();
        assert_eq!(keys, ["part_number", "description"]);
        run(&mut s, "property.new", Value::Null).unwrap();
        assert_eq!(typing(&s), Some(PartField::NewProperty));
        enter(&mut s);
        assert_eq!(rows(doc(&s)).len(), 2, "no name: dropped");
        run(&mut s, "property.new", Value::Null).unwrap();
        typed(&mut s, "Lead time");
        enter(&mut s);
        assert_eq!(get(&s, "lead_time").name, "Lead time");
        assert!(get(&s, "lead_time").own);
        assert_eq!(doc(&s).state.undo[0], "Add Property");
        // taken, by another property and by a variable
        for (name, says) in [("lead TIME", "Another property"), ("D", "variable")] {
            run(&mut s, "property.new", Value::Null).unwrap();
            typed(&mut s, name);
            enter(&mut s);
            assert_eq!(
                typing(&s),
                Some(PartField::NewProperty),
                "{name}: still open"
            );
            let why = doc(&s).pane.property_error.clone().unwrap();
            assert!(why.contains(says), "{name}: {why}");
            assert!(s.text_input("escape", None, false));
        }
        // renamed
        run(
            &mut s,
            "property.rename",
            serde_json::json!({ "key": "lead_time" }),
        )
        .unwrap();
        assert_eq!(
            typing(&s),
            Some(PartField::PropertyName("lead_time".into()))
        );
        typed(&mut s, "Delivery");
        enter(&mut s);
        assert_eq!(get(&s, "delivery").name, "Delivery");
        // the core ones keep their names
        assert!(
            run(
                &mut s,
                "property.rename",
                serde_json::json!({ "key": "part_number" })
            )
            .is_err()
        );
    }

    /// A value typed by its kind: a Number keeps its number and shows its
    /// unit, a text naming a variable comes to its value, a value not of
    /// the kind is refused under the field; a Yes or No ticks; a required
    /// one with no value is lit.
    #[test]
    fn values_are_typed_by_kind() {
        let mut s = part();
        run(&mut s, "property.new", Value::Null).unwrap();
        typed(&mut s, "Lead time");
        enter(&mut s);
        // a Number: its unit typed first
        run(
            &mut s,
            "property.kind",
            serde_json::json!({ "key": "lead_time", "kind": "number" }),
        )
        .unwrap();
        assert_eq!(
            typing(&s),
            Some(PartField::PropertyUnit("lead_time".into()))
        );
        typed(&mut s, "d");
        enter(&mut s);
        assert_eq!(get(&s, "lead_time").kind, RowKind::Number);
        assert_eq!(get(&s, "lead_time").unit, "d");
        run(
            &mut s,
            "property.edit",
            serde_json::json!({ "key": "lead_time" }),
        )
        .unwrap();
        typed(&mut s, "soon");
        enter(&mut s);
        assert!(
            doc(&s)
                .pane
                .property_error
                .as_ref()
                .map(|e| e.english())
                .as_deref()
                .unwrap()
                .contains("must be"),
            "refused"
        );
        assert!(s.text_input("escape", None, false));
        run(
            &mut s,
            "property.edit",
            serde_json::json!({ "key": "lead_time" }),
        )
        .unwrap();
        typed(&mut s, "10");
        enter(&mut s);
        assert_eq!(get(&s, "lead_time").shown, "10 d");
        // a text naming a variable
        run(
            &mut s,
            "property.edit",
            serde_json::json!({ "key": "description" }),
        )
        .unwrap();
        typed(&mut s, "Hex standoff M{{d");
        // `{{` closed itself as typed
        assert_eq!(
            doc(&s).pane.typing.as_ref().unwrap().buf.text,
            "Hex standoff M{{d}}"
        );
        // the name typed after `{{` lists the variables; ↓ Enter picks
        assert!(s.text_input("backspace", None, false));
        assert_eq!(s.variable_list().0.len(), 1, "d, as `{{` alone lists all");
        assert!(s.text_input("down", None, false));
        assert!(s.text_input("enter", None, false));
        assert_eq!(
            doc(&s).pane.typing.as_ref().unwrap().buf.text,
            "Hex standoff M{{d}}"
        );
        enter(&mut s);
        let desc = get(&s, "description");
        assert!(desc.names);
        assert_eq!(desc.value, "Hex standoff M{{d}}");
        assert_eq!(desc.shown, "Hex standoff M4");
        // a Yes or No: not set, then Yes, then No
        run(&mut s, "property.new", Value::Null).unwrap();
        typed(&mut s, "RoHS");
        enter(&mut s);
        run(
            &mut s,
            "property.kind",
            serde_json::json!({ "key": "rohs", "kind": "yes_no" }),
        )
        .unwrap();
        assert_eq!(get(&s, "rohs").value, "");
        run(
            &mut s,
            "property.toggle",
            serde_json::json!({ "key": "rohs" }),
        )
        .unwrap();
        assert_eq!(get(&s, "rohs").value, "yes");
        run(
            &mut s,
            "property.toggle",
            serde_json::json!({ "key": "rohs" }),
        )
        .unwrap();
        assert_eq!(get(&s, "rohs").value, "no");
        // required, with no value: lit
        run(
            &mut s,
            "property.required",
            serde_json::json!({ "key": "part_number" }),
        )
        .unwrap();
        assert!(get(&s, "part_number").required && get(&s, "part_number").missing);
        run(
            &mut s,
            "property.set",
            serde_json::json!({ "key": "part_number", "value": "SO-4" }),
        )
        .unwrap();
        assert!(!get(&s, "part_number").missing);
        // a kind its value does not fit: refused under the field
        run(
            &mut s,
            "property.kind",
            serde_json::json!({ "key": "lead_time", "kind": "choice" }),
        )
        .unwrap();
        typed(&mut s, "Plain, Anodised");
        enter(&mut s);
        assert!(doc(&s).pane.property_error.is_some(), "10 is no choice");
        assert!(s.text_input("escape", None, false));
        // a Choice: its list typed, then picked from
        run(&mut s, "property.new", Value::Null).unwrap();
        typed(&mut s, "Finish");
        enter(&mut s);
        run(
            &mut s,
            "property.kind",
            serde_json::json!({ "key": "finish", "kind": "choice" }),
        )
        .unwrap();
        typed(&mut s, "Plain, Anodised");
        enter(&mut s);
        assert_eq!(get(&s, "finish").kind, RowKind::Choice);
        let menu = crate::menus::property_choices(doc(&s), "finish");
        assert_eq!(menu.len(), 4, "Not Set, a rule, the two");
        run(
            &mut s,
            "property.set",
            serde_json::json!({ "key": "finish", "value": "anodised" }),
        )
        .unwrap();
        assert_eq!(get(&s, "finish").value, "Anodised");
        // each change one undo step, and a change to the part
        assert!(AppState::part_model_unsaved(doc(&s)));
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert_eq!(get(&s, "finish").value, "");
    }

    /// The model's own move among themselves and are deleted; a property
    /// with a configuration's own value is read-only here and its mark
    /// opens the table on Properties at it.
    #[test]
    fn the_model_properties_move_and_a_varying_one_opens_the_table() {
        let mut s = part();
        for name in ["Finish", "Supplier"] {
            run(&mut s, "property.new", Value::Null).unwrap();
            typed(&mut s, name);
            enter(&mut s);
        }
        let order = |s: &AppState| -> Vec<String> {
            rows(doc(s))
                .into_iter()
                .filter(|r| r.own)
                .map(|r| r.key)
                .collect()
        };
        assert_eq!(order(&s), ["finish", "supplier"]);
        run(
            &mut s,
            "property.move",
            serde_json::json!({ "key": "supplier", "by": -1 }),
        )
        .unwrap();
        assert_eq!(order(&s), ["supplier", "finish"]);
        run(
            &mut s,
            "property.delete",
            serde_json::json!({ "key": "finish" }),
        )
        .unwrap();
        assert_eq!(order(&s), ["supplier"]);
        assert!(
            run(
                &mut s,
                "property.delete",
                serde_json::json!({ "key": "description" })
            )
            .is_err()
        );
        // a configuration's own value
        run(&mut s, "configuration.new", Value::Null).unwrap();
        typed(&mut s, "Long");
        enter(&mut s);
        let long = doc(&s).configuration_showing().unwrap().id.0;
        run(
            &mut s,
            "configuration.set_property",
            serde_json::json!({ "id": long, "property": "part_number", "value": "SO-L" }),
        )
        .unwrap();
        let pn = get(&s, "part_number");
        assert!(pn.varies);
        assert_eq!(pn.shown, "SO-L");
        assert!(
            run(
                &mut s,
                "property.edit",
                serde_json::json!({ "key": "part_number" })
            )
            .is_err()
        );
        run(
            &mut s,
            "property.table",
            serde_json::json!({ "key": "part_number" }),
        )
        .unwrap();
        let d = doc(&s);
        assert_eq!(
            d.pane.configuration_side,
            crate::app_state::configurations::TableSide::Properties
        );
        assert_eq!(d.pane.configuration_column.as_deref(), Some("part_number"));
        assert!(d.pane.configuration_table.is_some(), "the table read");
    }

    /// The Configuration table's Properties side: a
    /// cell is what the property comes to there; typing gives the
    /// configuration its own, clearing it is the model's again, a value
    /// not of the kind stays in the cell; the side is what shows, opened
    /// on Variables at a variable and on Properties at a property.
    #[test]
    fn a_cell_typed_is_the_configurations_own_and_cleared_the_models() {
        use crate::app_state::configurations::TableSide;
        let mut s = part();
        run(&mut s, "property.new", Value::Null).unwrap();
        typed(&mut s, "Lead time");
        enter(&mut s);
        run(
            &mut s,
            "property.kind",
            serde_json::json!({ "key": "lead_time", "kind": "number" }),
        )
        .unwrap();
        typed(&mut s, "d");
        enter(&mut s);
        run(
            &mut s,
            "property.set",
            serde_json::json!({ "key": "lead_time", "value": "10" }),
        )
        .unwrap();
        run(&mut s, "configuration.new", Value::Null).unwrap();
        typed(&mut s, "Long");
        enter(&mut s);
        let ids: Vec<u64> = doc(&s).configurations().iter().map(|c| c.id.0).collect();
        let long = ids[1];
        run(
            &mut s,
            "property.table",
            serde_json::json!({ "key": "lead_time" }),
        )
        .unwrap();
        assert_eq!(doc(&s).pane.configuration_side, TableSide::Properties);
        let row = |s: &AppState, key: &str| {
            doc(s)
                .pane
                .configuration_table
                .as_ref()
                .unwrap()
                .properties
                .iter()
                .find(|r| r.property == key)
                .unwrap()
                .clone()
        };
        // the model's, in each
        assert_eq!(row(&s, "lead_time").cells, ["", ""]);
        assert_eq!(row(&s, "lead_time").shown, ["10 d", "10 d"]);
        // typed: Long's own
        run(
            &mut s,
            "configuration.edit_property",
            serde_json::json!({ "id": long, "property": "lead_time" }),
        )
        .unwrap();
        typed(&mut s, "soon");
        enter(&mut s);
        assert!(doc(&s).pane.configuration_error.is_some(), "not a number");
        assert!(s.text_input("escape", None, false));
        run(
            &mut s,
            "configuration.edit_property",
            serde_json::json!({ "id": long, "property": "lead_time" }),
        )
        .unwrap();
        typed(&mut s, "12 d");
        enter(&mut s);
        assert_eq!(row(&s, "lead_time").cells, ["", "12"]);
        assert_eq!(row(&s, "lead_time").shown, ["10 d", "12 d"]);
        assert!(get(&s, "lead_time").varies);
        // cleared: the model's again
        run(
            &mut s,
            "configuration.edit_property",
            serde_json::json!({ "id": long, "property": "lead_time" }),
        )
        .unwrap();
        assert!(
            s.text_input("backspace", None, false),
            "the own value, selected"
        );
        enter(&mut s);
        assert_eq!(row(&s, "lead_time").cells, ["", ""]);
        assert!(!get(&s, "lead_time").varies);
        // a Choice's menu offers the model's first
        let menu = crate::menus::configuration_property_choices(
            doc(&s),
            cad_core::ids::ConfigurationId(long),
            "lead_time",
        );
        assert!(menu.is_empty(), "a Number has no choices");
        // at a variable: the Variables side
        run(
            &mut s,
            "configuration.vary",
            serde_json::json!({ "variable": "d", "varies": true }),
        )
        .unwrap();
        assert_eq!(doc(&s).pane.configuration_side, TableSide::Variables);
        run(
            &mut s,
            "configuration.table_side",
            serde_json::json!({ "side": "properties" }),
        )
        .unwrap();
        assert_eq!(doc(&s).pane.configuration_side, TableSide::Properties);
    }

    /// A drawing reads the model's properties by their keys: a note and the title block say what each comes to
    /// in the configuration the views show, a configuration's own and its
    /// `{{names}}` filled in as it has its variables; one not set is empty,
    /// never a problem.
    #[test]
    fn a_drawing_reads_the_properties_as_its_views_configuration_has_them() {
        use cad_drawing::layout::model_scope;
        use cad_drawing::vars::Resolver;
        let mut s = part();
        run(&mut s, "property.new", Value::Null).unwrap();
        typed(&mut s, "Lead time");
        enter(&mut s);
        run(&mut s, "property.new", Value::Null).unwrap();
        typed(&mut s, "Supplier");
        enter(&mut s);
        for (key, value) in [("lead_time", "10 days"), ("description", "Standoff M{{d}}")] {
            run(
                &mut s,
                "property.set",
                serde_json::json!({ "key": key, "value": value }),
            )
            .unwrap();
        }
        // a second configuration, its own lead time and its own d
        run(&mut s, "configuration.new", Value::Null).unwrap();
        typed(&mut s, "Long");
        enter(&mut s);
        let ids: Vec<u64> = doc(&s).configurations().iter().map(|c| c.id.0).collect();
        let (default, long) = (ids[0], ids[1]);
        run(
            &mut s,
            "configuration.set_value",
            serde_json::json!({ "id": long, "variable": "d", "expression": "6" }),
        )
        .unwrap();
        run(
            &mut s,
            "configuration.set_property",
            serde_json::json!({ "id": long, "property": "lead_time", "value": "12 days" }),
        )
        .unwrap();
        run(
            &mut s,
            "configuration.show",
            serde_json::json!({ "id": default }),
        )
        .unwrap();
        // what each comes to in each, as the state says it
        let long_cfg = doc(&s).configurations()[1].clone();
        assert_eq!(
            long_cfg.shown.get("lead_time").map(String::as_str),
            Some("12 days")
        );
        assert_eq!(
            long_cfg.shown.get("description").map(String::as_str),
            Some("Standoff M6")
        );
        run(&mut s, "drawing.new_from_part", Value::Null).unwrap();
        run(&mut s, "drawing.create", Value::Null).unwrap();
        settle(&mut s);
        s.sync_part_names();
        let say = |s: &AppState, text: &str| {
            let d = &s.drawing().unwrap().drawing;
            let r = Resolver::new(2).with(model_scope(d, d.models[0].id));
            let out = r.render(text);
            assert!(out.problems.is_empty(), "{text}: {:?}", out.problems);
            out.text
        };
        assert_eq!(
            say(&s, "{{lead_time}} · {{description}}"),
            "10 days · Standoff M4"
        );
        assert_eq!(say(&s, "[{{supplier}}]"), "[]", "not set: empty");
        // the views show Long: its own, and its d
        let model = s.drawing().unwrap().drawing.models[0].id;
        run(
            &mut s,
            "drawing.view_configuration",
            serde_json::json!({ "model": model.0, "configuration": long }),
        )
        .unwrap();
        s.sync_part_names();
        assert_eq!(
            say(&s, "{{lead_time}} · {{description}}"),
            "12 days · Standoff M6"
        );
    }

    /// The PDM reads the model: the manifest's part
    /// number and properties are the model's, every property by its key and
    /// each configuration's own, and what a file from before kept in its
    /// PDM section reads as the model's.
    #[test]
    fn a_commits_manifest_lists_every_property() {
        let mut s = part();
        run(&mut s, "property.new", Value::Null).unwrap();
        typed(&mut s, "Supplier");
        enter(&mut s);
        for (key, value) in [
            ("part_number", "SO-4"),
            ("description", "Standoff M{{d}}"),
            ("supplier", "Acme"),
        ] {
            run(
                &mut s,
                "property.set",
                serde_json::json!({ "key": key, "value": value }),
            )
            .unwrap();
        }
        let id = doc(&s).id;
        let m = s.pdm_manifest(id);
        assert_eq!(m.part_number.as_deref(), Some("SO-4"));
        assert_eq!(
            m.properties.get("description").map(String::as_str),
            Some("Standoff M4")
        );
        assert_eq!(
            m.properties.get("supplier").map(String::as_str),
            Some("Acme")
        );
        // and what the file keeps for an app from before
        let p = s.pdm_props(id).unwrap();
        assert_eq!(
            (p.part_number.as_str(), p.description.as_str()),
            ("SO-4", "Standoff M4")
        );
        // a configuration's own, listed under it
        run(&mut s, "configuration.new", Value::Null).unwrap();
        typed(&mut s, "Long");
        enter(&mut s);
        let long = doc(&s).configurations()[1].id.0;
        run(
            &mut s,
            "configuration.set_property",
            serde_json::json!({ "id": long, "property": "supplier", "value": "Brassworks" }),
        )
        .unwrap();
        let m = s.pdm_manifest(id);
        let listed = &m.configurations[1];
        assert_eq!(
            listed.properties.get("supplier").map(String::as_str),
            Some("Brassworks")
        );
        assert_eq!(
            m.configurations[0]
                .properties
                .get("supplier")
                .map(String::as_str),
            Some("Acme")
        );
    }

    /// What is required and not set: counted for the
    /// model with one configuration, then per configuration; typing a value
    /// takes one off, clearing it puts it back; the Show filter and Show in
    /// Table follow; the manifest says it for the PDM.
    #[test]
    fn required_values_not_set_are_counted_and_follow_typing() {
        let mut s = part();
        let count = |s: &AppState| missing_count(doc(s));
        assert_eq!(count(&s), 0, "nothing required");
        run(
            &mut s,
            "property.required",
            serde_json::json!({ "key": "part_number", "required": true }),
        )
        .unwrap();
        assert_eq!(count(&s), 1, "the model's");
        assert!(get(&s, "part_number").missing);
        run(
            &mut s,
            "property.set",
            serde_json::json!({ "key": "part_number", "value": "SO-4" }),
        )
        .unwrap();
        assert_eq!(count(&s), 0);
        // two configurations: the model's value fills both
        run(&mut s, "configuration.new", Value::Null).unwrap();
        typed(&mut s, "Long");
        enter(&mut s);
        assert_eq!(count(&s), 0);
        // cleared: missing in each
        run(
            &mut s,
            "property.set",
            serde_json::json!({ "key": "part_number", "value": "" }),
        )
        .unwrap();
        assert_eq!(count(&s), 2);
        let ids: Vec<u64> = doc(&s).configurations().iter().map(|c| c.id.0).collect();
        // one typed in the table: one left
        run(
            &mut s,
            "configuration.set_property",
            serde_json::json!({ "id": ids[1], "property": "part_number", "value": "SO-L" }),
        )
        .unwrap();
        assert_eq!(count(&s), 1);
        assert_eq!(
            doc(&s).missing()[0].configurations,
            [cad_core::ids::ConfigurationId(ids[0])]
        );
        // the manifest says it, names and all
        let m = s.pdm_manifest(doc(&s).id);
        assert_eq!(m.unset.len(), 1);
        assert_eq!(m.unset[0].configurations, ["Default"]);
        assert_eq!(m.unset[0].of, 2);
        // Show in Table: the Properties side, what is missing alone
        run(&mut s, "property.missing_table", Value::Null).unwrap();
        let d = doc(&s);
        assert!(d.pane.configuration_missing_only);
        assert_eq!(
            d.pane.configuration_side,
            crate::app_state::configurations::TableSide::Properties
        );
        run(
            &mut s,
            "configuration.table_show",
            serde_json::json!({ "missing": false }),
        )
        .unwrap();
        assert!(!doc(&s).pane.configuration_missing_only);
        // cleared in the table: back
        run(
            &mut s,
            "configuration.set_property",
            serde_json::json!({ "id": ids[1], "property": "part_number", "value": "" }),
        )
        .unwrap();
        assert_eq!(count(&s), 2);
        // a save is never stopped by it
        assert!(AppState::part_model_unsaved(doc(&s)));
    }

    /// An assembly is a model too: its Properties panel in
    /// its docks, its own properties and a template, the table's Properties
    /// side per configuration, what is required and not set counted and in
    /// its manifest, and a drawing of it reading them; its
    /// physical properties.
    #[test]
    fn an_assembly_has_the_panel_the_table_templates_and_the_release_check() {
        let dir = std::env::temp_dir().join(format!("cad-ui-k96h8-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = part();
        run(
            &mut s,
            "file.save",
            serde_json::json!({ "path": dir.join("Plate.vola") }),
        )
        .unwrap();
        run(&mut s, "file.new_assembly", Value::Null).unwrap();
        run(&mut s, "assembly.insert", serde_json::json!({ "part": 1 })).unwrap();
        assert!(doc(&s).state.assembly.is_some());
        // the panel is in an assembly's docks
        assert!(
            crate::docks::panels_of(crate::docks::Kind::Assembly)
                .iter()
                .any(|(p, _)| *p == crate::docks::PanelId::ModelProperties)
        );
        run(&mut s, "property.show", Value::Null).unwrap();
        assert!(s.panel_showing(crate::docks::PanelId::ModelProperties));
        assert_eq!(
            physical(doc(&s)).len(),
            4,
            "all but the material, which each part has its own of"
        );
        // its own, and a template
        run(&mut s, "property.new", Value::Null).unwrap();
        typed(&mut s, "Customer ref");
        enter(&mut s);
        assert!(get(&s, "customer_ref").own);
        let mut lib = (*s.library).clone();
        lib.keep_property_templates(&[cad_core::properties::Template {
            name: "Assembly".into(),
            from: None,
            properties: vec![cad_core::properties::TemplateProperty {
                name: "Drawn by".into(),
                required: true,
                ..Default::default()
            }],
        }])
        .unwrap();
        s.set_library(lib);
        run(
            &mut s,
            "property.use_template",
            serde_json::json!({ "name": "Assembly" }),
        )
        .unwrap();
        assert_eq!(get(&s, "drawn_by").group, Group::Template);
        assert_eq!(missing_count(doc(&s)), 1, "Drawn by, required");
        // two configurations: the table's Properties side per configuration
        run(&mut s, "configuration.new", Value::Null).unwrap();
        typed(&mut s, "Long");
        enter(&mut s);
        let ids: Vec<u64> = doc(&s).configurations().iter().map(|c| c.id.0).collect();
        run(
            &mut s,
            "configuration.set_property",
            serde_json::json!({ "id": ids[1], "property": "drawn_by", "value": "A. Smith" }),
        )
        .unwrap();
        run(&mut s, "property.missing_table", Value::Null).unwrap();
        let row = doc(&s)
            .pane
            .configuration_table
            .as_ref()
            .unwrap()
            .properties
            .iter()
            .find(|r| r.property == "drawn_by")
            .unwrap()
            .clone();
        assert_eq!(row.cells, ["", "A. Smith"]);
        assert_eq!(missing_count(doc(&s)), 1, "Default's");
        // its manifest says what is unset, as a part's does
        let m = s.pdm_manifest(doc(&s).id);
        assert_eq!(m.unset.len(), 1);
        assert_eq!(m.unset[0].configurations, ["Default"]);
        // a drawing of it reads them
        run(
            &mut s,
            "property.set",
            serde_json::json!({ "key": "part_number", "value": "AS-100" }),
        )
        .unwrap();
        run(&mut s, "drawing.new_from_part", Value::Null).unwrap();
        run(&mut s, "drawing.create", Value::Null).unwrap();
        settle(&mut s);
        s.sync_part_names();
        let d = &s.drawing().unwrap().drawing;
        let r = cad_drawing::vars::Resolver::new(2)
            .with(cad_drawing::layout::model_scope(d, d.models[0].id));
        assert_eq!(r.render("{{part_number}}").text, "AS-100");
    }
}
