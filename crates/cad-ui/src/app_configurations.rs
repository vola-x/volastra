//! Configurations in the app, without GPUI: a part's list, the one
//! showing, and the commands that make, name, show and delete one, make
//! a variable vary, set what it is in a configuration, and leave a
//! feature out of one.
//!
//! The engine keeps them (`configuration.*`, each one undo step) and the
//! part is always the configuration showing, so nothing else in the app
//! knows of them: the tree, the fields and the view read the part as it
//! is. What varies is in one table (`configuration.table`), read when the
//! table is looked at and again after each change; values are changed
//! there alone, never in the field bound to a variable.
//!
//! Showing another configuration is what shows, not a change
//! ([`SHOW_STEP`] is among `part_state::SHOWN_STEPS`): it never makes a
//! part unsaved or something to commit, though Undo takes it back.
//! Views: `configurations_view.rs`.

use crate::app_state::{AppState, KernelReply, OpenDocument, block, human_text};
use crate::busy::Task;
use crate::docks::PanelId;
use crate::part_state::PartField;
use cad_core::document::{Configuration, DocumentState};
use cad_core::ids::{ConfigurationId, DocId, ObjectName};
use cad_kernel::{KernelClient, KernelError};
use cad_protocol::methods::configuration as pc;
use cad_words::ui::app_configurations as words;
use serde_json::Value;

/// The engine's name for the step that shows another configuration.
pub const SHOW_STEP: cad_words::Msg = words::SHOW_CONFIGURATION;

/// Rebuild All Configurations as it goes: the ones out
/// of date, built one request at a time in the background, so each waits
/// its turn behind whatever the user does meanwhile and nothing holds the
/// app.
#[derive(Clone, Debug, PartialEq)]
pub struct Builds {
    pub doc: DocId,
    /// Still to build, the next first.
    pub todo: Vec<ConfigurationId>,
    pub total: usize,
}

impl Builds {
    /// "Building 3 of 12".
    pub fn said(&self) -> String {
        words::building_max_of_total(&((self.total - self.todo.len()).max(1)), &self.total)
            .to_string()
    }
}

/// What a part with one configuration calls it where it must be named.
pub const ONLY_NAME: &str = "Default";

/// Which side of the Configuration table shows: what varies (variables,
/// features, materials) or the properties. What shows, never a change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableSide {
    #[default]
    Variables,
    Properties,
}

impl OpenDocument {
    /// The part's or the assembly's configurations (none: it has one, and
    /// nothing varies).
    pub fn configurations(&self) -> &[Configuration] {
        match (&self.state.part, &self.state.assembly) {
            (Some(p), _) => p.configurations.as_slice(),
            (None, Some(a)) => a.configurations.as_slice(),
            _ => &[],
        }
    }

    /// Its required properties with no value somewhere.
    pub fn missing(&self) -> &[cad_core::properties::Missing] {
        match (&self.state.part, &self.state.assembly) {
            (Some(p), _) => p.missing.as_slice(),
            (None, Some(a)) => a.missing.as_slice(),
            _ => &[],
        }
    }

    /// The part's or the assembly's properties, in the
    /// Properties panel's order, the core ones first.
    pub fn properties(&self) -> &[cad_core::properties::PropertyState] {
        match (&self.state.part, &self.state.assembly) {
            (Some(p), _) => p.properties.as_slice(),
            (None, Some(a)) => a.properties.as_slice(),
            _ => &[],
        }
    }

    /// What the assembly's engine says of the part `c` uses as it uses it:
    /// the part's configurations and which this use is.
    pub fn use_of(
        &self,
        c: &cad_core::assembly::Component,
    ) -> Option<&cad_core::assembly::LinkedPart> {
        self.state.assembly.as_ref()?.parts.get(&c.part.key())
    }

    /// The configuration the part is now (none: it has no list).
    pub fn configuration_showing(&self) -> Option<&Configuration> {
        self.configurations().iter().find(|c| c.showing)
    }

    /// Whether anything can vary: there is more than one.
    pub fn many_configurations(&self) -> bool {
        self.configurations().len() > 1
    }

    fn configuration(&self, id: ConfigurationId) -> Option<&Configuration> {
        self.configurations().iter().find(|c| c.id == id)
    }

    /// Whether configuration `id` (none: the one showing) is made to show
    /// something, not a product; a document of one
    /// configuration is a product.
    pub fn display_only(&self, id: Option<ConfigurationId>) -> bool {
        id.or(self.configuration_showing().map(|c| c.id))
            .and_then(|i| self.configuration(i))
            .is_some_and(|c| c.display_only)
    }

    /// Which configuration of its part component `c` uses in this
    /// assembly's configuration `id`: the one showing's from the component,
    /// another's from the table where it was read (none: not known here).
    fn component_uses_in(
        &self,
        c: &cad_core::assembly::Component,
        id: ConfigurationId,
    ) -> Option<Option<ConfigurationId>> {
        if self.configuration_showing().map(|x| x.id) == Some(id) {
            return Some(c.part.configuration);
        }
        let t = self.pane.configuration_table.as_ref()?;
        let col = t.configurations.iter().position(|x| *x == id)?;
        let row = t.uses.iter().find(|r| r.component == c.name)?;
        row.cells.get(col).copied()
    }

    /// Why this assembly's configuration `id` stays display only: a component uses a display-only configuration of
    /// its part in it. None: none does, or what it uses there is not known
    /// here (a configuration not showing whose table was not read).
    pub fn display_uses_in(&self, id: ConfigurationId) -> Option<cad_words::Text> {
        let a = self.state.assembly.as_ref()?;
        let here = self.configuration(id).map(|x| x.name.clone())?;
        a.components.iter().find_map(|c| {
            let used = self.component_uses_in(c, id)?;
            let l = self.use_of(c)?;
            let x = l
                .configurations
                .iter()
                .find(|x| x.display_only && Some(x.id) == used)?;
            Some(words::component_uses_part_configuration_in(
                &c.display_name(),
                &x.name,
                &here,
                &c.part.label,
            ))
        })
    }

    /// What the table's search holds now: what is being typed in it, else
    /// what it kept.
    pub fn configuration_query(&self) -> &str {
        match self.pane.typing.as_ref() {
            Some(e) if e.target == PartField::ConfigurationSearch => e.text.as_str(),
            _ => self.pane.configuration_search.as_str(),
        }
    }

    /// Whether the table's search lists `c`: its name or its part number
    /// has what is searched for, whatever the case.
    pub fn configuration_listed(&self, c: &Configuration) -> bool {
        let q = self.configuration_query().trim().to_lowercase();
        q.is_empty()
            || c.name.to_lowercase().contains(&q)
            || c.properties
                .get("part_number")
                .is_some_and(|p| p.to_lowercase().contains(&q))
    }
}

/// `{"id": n}`; none: the one showing.
fn id_arg(d: &OpenDocument, args: &Value) -> Result<ConfigurationId, cad_words::Text> {
    match args.get("id").and_then(Value::as_u64) {
        Some(n) => d
            .configuration(ConfigurationId(n))
            .map(|c| c.id)
            .ok_or_else(|| cad_words::Text::from(words::THAT_CONFIGURATION_IS_NO_LONGER_IN)),
        None => d
            .configuration_showing()
            .map(|c| c.id)
            .ok_or_else(|| cad_words::Text::from(words::THE_PART_HAS_ONE_CONFIGURATION)),
    }
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

/// Why a name typed for a configuration is refused, as the engine would.
pub fn name_problem(
    d: &OpenDocument,
    name: &str,
    of: Option<ConfigurationId>,
) -> Option<cad_words::Text> {
    let lower = name.to_lowercase();
    let taken = |n: &str| n.to_lowercase() == lower;
    // the first made names the one there was
    let only = d.configurations().is_empty() && taken(ONLY_NAME);
    d.configurations()
        .iter()
        .find(|c| Some(c.id) != of && taken(&c.name))
        .map(|c| c.name.as_str())
        .or(only.then_some(ONLY_NAME))
        .map(|n| words::another_configuration_is_called_n(&n))
}

impl AppState {
    /// The configurations' commands; `None` for anything else.
    pub(crate) fn configuration_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        if !id.starts_with("configuration.") {
            return None;
        }
        let r = match id {
            // a row with an empty name box: Enter with a name makes it, a
            // copy of the one showing; Esc or no name drops it
            "configuration.new" => self.begin_new_configuration(),
            "configuration.rename" => self.begin_configuration_rename(args),
            "configuration.show" => self.show_configuration(args),
            "configuration.delete" => self.delete_configuration(args),
            "configuration.make_default" => self.make_default_configuration(args),
            // {"id", "display_only"?}: none toggles it
            "configuration.set_display_only" => self.set_display_only(args),
            // {"variable", "varies"}
            "configuration.vary" => self.vary_variable(args),
            // {"id", "variable"}: typing starts in the table's cell
            "configuration.edit_value" => self.begin_configuration_value(args),
            // {"id", "variable", "expression"}
            "configuration.set_value" => {
                let variable = str_arg(args, "variable").unwrap_or_default().to_owned();
                let text = str_arg(args, "expression").unwrap_or_default().to_owned();
                self.active()
                    .ok_or_else(|| cad_words::Text::from(words::OPEN_A_PART_FIRST))
                    .and_then(|d| id_arg(d, args))
                    .and_then(|id| self.set_configuration_value(id, variable, text))
            }
            // {"id"?, "features": [names], "left_out"}
            "configuration.leave_out" => self.leave_out(args),
            // {"variable"?}: the table shows, at that variable's row;
            // {"hide": true}: it no longer does
            "configuration.table" => self.show_configuration_table(args),
            // {"field"?}: from a running tool's field, none the one refused
            "configuration.vary_field" => self.vary_field(args),
            // {"field": "count" | "gap"}: a component pattern's value
            "configuration.vary_pattern" => self.vary_pattern_field(args),
            // {"component", "name"}: a component's argument
            "configuration.vary_argument" => self.vary_component_argument(args),
            // {"body", "varies"}; {"id"?, "body", "material"?}
            "configuration.vary_material" => self.vary_material(args),
            "configuration.set_material" => self.set_configuration_material(args),
            // {"id"?, "components": [names], "configuration"?}: none, the
            // components selected
            "configuration.use" => self.use_configuration(args),
            // {"id", "property"}: typing starts in the table's cell
            "configuration.edit_property" => self.begin_configuration_property(args),
            // {"id", "property", "value"}
            "configuration.set_property" => {
                let property = str_arg(args, "property").unwrap_or_default().to_owned();
                let value = str_arg(args, "value").unwrap_or_default().to_owned();
                self.active()
                    .ok_or_else(|| cad_words::Text::from(words::OPEN_A_PART_FIRST))
                    .and_then(|d| id_arg(d, args))
                    .and_then(|id| self.set_configuration_property(id, property, value))
            }
            // {"text"?}: the table's search set, or typed in from what it
            // holds
            "configuration.search" => self.search_configurations(args),
            "configuration.rebuild_all" => self.rebuild_all_configurations(),
            "configuration.stop_builds" => {
                self.configuration_builds = None;
                Ok(())
            }
            // {"missing": bool}: the Properties side shows only what has a
            // required value missing
            "configuration.table_show" => {
                let only = args
                    .get("missing")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                match self.active_mut() {
                    Some(d) => {
                        d.pane.configuration_missing_only = only;
                        Ok(())
                    }
                    None => Err(words::OPEN_A_PART_FIRST.into()),
                }
            }
            // {"side": "variables" | "properties"}
            "configuration.table_side" => {
                let side = match str_arg(args, "side") {
                    Some("properties") => TableSide::Properties,
                    Some("variables") => TableSide::Variables,
                    _ => return Some(Err(words::WHICH_SIDE_VARIABLES_OR_PROPERTIES.into())),
                };
                self.commit_part_typing();
                match self.active_mut() {
                    Some(d) => {
                        d.pane.configuration_side = side;
                        Ok(())
                    }
                    None => Err(words::OPEN_A_PART_FIRST.into()),
                }
            }
            // {"across": bool}
            "configuration.table_layout" => {
                self.configuration_table_across =
                    args.get("across").and_then(Value::as_bool).unwrap_or(false);
                Ok(())
            }
            _ => return None,
        };
        Some(r)
    }

    /// Show Variable, Unlink (`variable.show_bound`, `variable.unlink_field`):
    /// what a field that follows a variable offers instead of being typed
    /// in. `None` for anything else.
    pub(crate) fn bound_field_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            // {"name"?}: none, the variable the tool's refused field follows
            "variable.show_bound" => {
                let name = str_arg(args, "name")
                    .map(str::to_owned)
                    .or_else(|| self.active()?.feature_tool.as_ref()?.refused_variable())
                    .or_else(|| self.mate_tool()?.refused_variable())
                    .or_else(|| self.pattern_tool()?.refused_variable());
                match name {
                    Some(name) => self.show_variable(name),
                    None => Err(words::WHICH_VARIABLE.into()),
                }
            }
            // {"dimension": id}: a dimension of the sketch open
            "variable.unlink_field" if args.get("dimension").is_some() => {
                let id = args.get("dimension").and_then(Value::as_u64).unwrap_or(0) as u32;
                match self.active_mut().and_then(|d| d.editor.as_mut()) {
                    Some(e) => {
                        e.unlink_dimension(cad_sketch::ConstraintId(id));
                        self.flush_sketch();
                        Ok(())
                    }
                    None => Err(words::OPEN_THE_SKETCH_FIRST.into()),
                }
            }
            // a component pattern's value: {"pattern_field"},
            // none the one refused
            "variable.unlink_field"
                if self.active().is_some_and(|d| d.feature_tool.is_none())
                    && self.pattern_tool().is_some() =>
            {
                let doc = self.active().map(|d| d.id);
                let field =
                    crate::assembly_edit::PatternField::named(str_arg(args, "pattern_field"));
                let unlinked = self.pattern_tool_mut().is_some_and(|t| {
                    let f = field
                        .or(t.refused)
                        .unwrap_or(crate::assembly_edit::PatternField::Gap);
                    t.unlink(f)
                });
                if let (true, Some(doc)) = (unlinked, doc) {
                    self.pattern_build(doc);
                }
                Ok(())
            }
            // the Mate tool's value
            "variable.unlink_field"
                if self.active().is_some_and(|d| d.feature_tool.is_none())
                    && self.mate_tool().is_some() =>
            {
                let doc = self.active().map(|d| d.id);
                let unlinked = self.mate_tool_mut().is_some_and(|t| t.unlink());
                if let (true, Some(doc)) = (unlinked, doc) {
                    self.mate_build(doc);
                }
                Ok(())
            }
            // {"field"?}: none, the field refused
            "variable.unlink_field" => {
                let t = self
                    .active_mut()
                    .and_then(|d| d.feature_tool.as_mut())
                    .ok_or(cad_words::Text::from(words::START_A_FEATURE_TOOL_FIRST));
                t.map(|t| {
                    let field = args
                        .get("field")
                        .and_then(Value::as_u64)
                        .map(|n| n as usize)
                        .or(t.refused)
                        .unwrap_or(0);
                    t.unlink(field);
                })
                .map(|_| self.flush_feature())
            }
            _ => return None,
        };
        Some(r)
    }

    /// Show Variable: where `name` is changed. One that varies opens the
    /// Configuration table at it; one that is the same in every
    /// configuration is selected in the Variables panel.
    pub(crate) fn show_variable(&mut self, name: String) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let Some(v) = d.state.variables().iter().find(|v| v.name == name) else {
            return Err(words::no_variable_is_called_name(&name));
        };
        let varies = v.varies;
        d.pane.variable_selected = Some(name.clone());
        if let Some(t) = d.feature_tool.as_mut() {
            t.refused = None;
        }
        if let Some(t) = self.mate_tool_mut() {
            t.refused = false;
        }
        if varies {
            self.open_configuration_table(Some(name));
        } else {
            self.dock_show(PanelId::Variables);
        }
        Ok(())
    }

    /// Vary by Configuration from a running tool's field: the variable
    /// it follows is made to vary, or, where it follows none, one is
    /// made from the field and the field bound to it; the table opens
    /// at its row. Part of the tool's own step, so Cancel takes all of
    /// it back.
    fn vary_field(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let doc = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?
            .id;
        if !self.kernel_configurations {
            return Err(words::THIS_ENGINE_KEEPS_NO_CONFIGURATIONS.into());
        }
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why);
        }
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let t = d
            .feature_tool
            .as_ref()
            .ok_or(cad_words::Text::from(words::START_A_FEATURE_TOOL_FIRST))?;
        let field = args
            .get("field")
            .and_then(Value::as_u64)
            .map(|n| n as usize)
            .or(t.refused)
            .unwrap_or(0);
        let vars = d.state.variables();
        let follows = t.bound_at(field).and_then(crate::value_field::follows);
        // the variable to vary, and what makes it first where the field
        // follows none
        let (name, made) = match follows {
            Some(name) => {
                if vars.iter().any(|v| v.name == name && v.varies) {
                    return self.show_variable(name);
                }
                (name, None)
            }
            None => {
                let (base, value) = t.field_as_variable(field).ok_or(cad_words::Text::from(
                    words::THAT_VALUE_CANNOT_FOLLOW_A_VARIABLE,
                ))?;
                let taken = |n: &str| {
                    vars.iter().any(|v| v.name == n) || cad_core::expr::name_problem(n).is_some()
                };
                let name = std::iter::once(base.clone())
                    .chain((2..).map(|k| format!("{base}{k}")))
                    .find(|n| !taken(n))
                    .unwrap_or(base);
                // in the part's units, a length marked so outside millimetres,
                // so it stays the length it is
                let kind = t.kind_at(field);
                let q = kind.into();
                let text = match (kind, d.units == cad_core::units::Units::MM) {
                    (cad_core::expr::Kind::Length, false) => {
                        format!("{}{}", d.units.field(value, q), d.units.suffix(q))
                    }
                    _ => d.units.field(value, q),
                };
                (name, Some(text))
            }
        };
        if let Some(text) = made {
            let set = cad_protocol::methods::variable::SetParams {
                doc,
                name: name.clone(),
                expression: Some(text),
                comment: None,
            };
            self.configuration_request(doc, words::ADD_VARIABLE, Task::Background, |k| {
                block(k.variable_set(set))
            });
            // the field follows it from here
            if let Some(t) = self.active_mut().and_then(|d| d.feature_tool.as_mut()) {
                t.bind_to(field, &format!("={name}"));
            }
            self.flush_feature();
        }
        let p = pc::VaryParams {
            doc,
            variable: name.clone(),
            varies: true,
        };
        self.configuration_request(doc, words::VARY_BY_CONFIGURATION, Task::Background, |k| {
            block(k.configuration_vary(p))
        });
        if let Some(d) = self.active_mut() {
            d.pane.variable_selected = Some(name.clone());
            if let Some(t) = d.feature_tool.as_mut() {
                t.refused = None;
            }
        }
        self.open_configuration_table(Some(name));
        Ok(())
    }

    /// Vary by Configuration on a component pattern's value, as on a feature tool's: the variable it follows,
    /// or one made from it, varies, and the table opens at it.
    fn vary_pattern_field(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        use crate::assembly_edit::PatternField;
        let doc = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?
            .id;
        if !self.kernel_configurations {
            return Err(words::THIS_ENGINE_KEEPS_NO_CONFIGURATIONS.into());
        }
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why);
        }
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let t = self
            .pattern_tool()
            .ok_or(cad_words::Text::from(words::THE_PATTERN_TOOL_IS_NOT_OPEN))?;
        let field = PatternField::named(str_arg(args, "field"))
            .or(t.refused)
            .unwrap_or(PatternField::Gap);
        let vars = d.state.variables();
        let follows = t.expression(field).and_then(crate::value_field::follows);
        let (name, made) = match follows {
            Some(name) => {
                if vars.iter().any(|v| v.name == name && v.varies) {
                    return self.show_variable(name);
                }
                (name, None)
            }
            None => {
                let base = match field {
                    PatternField::Count | PatternField::CountAcross => "instances",
                    PatternField::Gap if t.circular => "angle",
                    PatternField::Gap | PatternField::GapAcross => "spacing",
                };
                let taken = |n: &str| {
                    vars.iter().any(|v| v.name == n) || cad_core::expr::name_problem(n).is_some()
                };
                let name = std::iter::once(base.to_owned())
                    .chain((2..).map(|k| format!("{base}{k}")))
                    .find(|n| !taken(n))
                    .unwrap_or_else(|| base.to_owned());
                let kind = t.kind(field);
                let value = t.value(field);
                let q = kind.into();
                let text = match (kind, d.units == cad_core::units::Units::MM) {
                    (cad_core::expr::Kind::Length, false) => {
                        format!("{}{}", d.units.field(value, q), d.units.suffix(q))
                    }
                    _ => d.units.field(value, q),
                };
                (name, Some(text))
            }
        };
        if let Some(text) = made {
            let set = cad_protocol::methods::variable::SetParams {
                doc,
                name: name.clone(),
                expression: Some(text),
                comment: None,
            };
            self.configuration_request(doc, words::ADD_VARIABLE, Task::Background, |k| {
                block(k.variable_set(set))
            });
            if let Some(t) = self.pattern_tool_mut() {
                t.bind(field, &format!("={name}"));
            }
            self.pattern_build(doc);
        }
        let p = pc::VaryParams {
            doc,
            variable: name.clone(),
            varies: true,
        };
        self.configuration_request(doc, words::VARY_BY_CONFIGURATION, Task::Background, |k| {
            block(k.configuration_vary(p))
        });
        if let Some(d) = self.active_mut() {
            d.pane.variable_selected = Some(name.clone());
        }
        if let Some(t) = self.pattern_tool_mut() {
            t.refused = None;
        }
        self.open_configuration_table(Some(name));
        Ok(())
    }

    /// Variable `name` added at `text`, in the engine's lane before what is
    /// sent after it (a component's argument bound to it).
    pub(crate) fn add_variable_for(&mut self, doc: DocId, name: &str, text: String) {
        let set = cad_protocol::methods::variable::SetParams {
            doc,
            name: name.to_owned(),
            expression: Some(text),
            comment: None,
        };
        self.configuration_request(doc, words::ADD_VARIABLE, Task::Background, |k| {
            block(k.variable_set(set))
        });
    }

    /// Variable `name` made to vary by configuration.
    pub(crate) fn vary_variable_for(&mut self, doc: DocId, name: &str) {
        let p = pc::VaryParams {
            doc,
            variable: name.to_owned(),
            varies: true,
        };
        self.configuration_request(doc, words::VARY_BY_CONFIGURATION, Task::Background, |k| {
            block(k.configuration_vary(p))
        });
    }

    /// A right-click on a component pattern's value field: what it offers.
    pub fn open_pattern_field_menu(
        &mut self,
        field: crate::assembly_edit::PatternField,
        at: (f32, f32),
    ) {
        let Some(d) = self.active() else { return };
        let Some(t) = self.pattern_tool() else { return };
        let entries = crate::menus::pattern_field(d, t, field);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// A right-click on a running tool's value field: what it offers.
    pub fn open_field_menu(&mut self, field: usize, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        let entries = crate::menus::tool_field(d, field);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// The part a configuration command acts on, where it may: a part on
    /// an engine that keeps configurations, nothing open that is a step
    /// of its own; `changes`: and one PDM lets change here.
    fn configurable(&mut self, changes: bool) -> Result<DocId, cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.state.part.is_none() && d.state.assembly.is_none() {
            return Err(words::CONFIGURATIONS_BELONG_TO_A_PART_OR.into());
        }
        if !self.kernel_configurations {
            return Err(words::THIS_ENGINE_KEEPS_NO_CONFIGURATIONS.into());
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

    /// Sends one `configuration.*` change; the part's new state comes back.
    fn configuration_request(
        &mut self,
        doc: DocId,
        what: cad_words::Msg,
        task: Task,
        job: impl FnOnce(&KernelClient) -> Result<DocumentState, KernelError> + Send + 'static,
    ) {
        self.worker.submit_as(task, move |k| match job(k) {
            Ok(tree) => KernelReply::Tree { doc, tree },
            Err(e) => KernelReply::Failed {
                doc: Some(doc),
                what: what.into(),
                message: human_text(&e),
                leave_sketch: false,
            },
        });
    }

    fn begin_new_configuration(&mut self) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        self.configurable(true)?;
        self.dock_show(PanelId::Configurations);
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.begin_typing(PartField::NewConfiguration, String::new());
        Ok(())
    }

    fn begin_configuration_rename(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        self.configurable(true)?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = id_arg(d, args)?;
        let name = d
            .configuration(id)
            .map(|c| c.name.clone())
            .unwrap_or_default();
        d.begin_typing(PartField::ConfigurationName(id), name);
        self.dock_show(PanelId::Configurations);
        Ok(())
    }

    /// A name typed for a new configuration or over one's: none typed
    /// drops it; one taken keeps the field open, saying why.
    pub(crate) fn commit_configuration_name(
        &mut self,
        target: PartField,
        text: String,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let of = match &target {
            PartField::ConfigurationName(id) => Some(*id),
            _ => None,
        };
        let now = of.and_then(|id| d.configuration(id).map(|c| c.name.clone()));
        if text.is_empty() || now.as_deref() == Some(text.as_str()) {
            return Ok(());
        }
        if let Some(why) = name_problem(d, &text, of) {
            d.begin_typing(target, text);
            if let Some(t) = d.pane.typing.as_mut() {
                t.buf.click(t.buf.text.len(), 1, false);
            }
            d.pane.name_error = Some(why.clone());
            return Err(why);
        }
        let doc = self.configurable(true)?;
        match of {
            Some(id) => {
                let p = pc::RenameParams {
                    doc,
                    id,
                    name: text,
                };
                self.configuration_request(
                    doc,
                    words::RENAME_CONFIGURATION,
                    Task::Background,
                    |k| block(k.configuration_rename(p)),
                );
            }
            None => {
                let p = pc::AddParams { doc, name: text };
                self.configuration_request(doc, words::ADD_CONFIGURATION, Task::Background, |k| {
                    block(k.configuration_add(p))
                });
            }
        }
        Ok(())
    }

    fn show_configuration(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let doc = self.configurable(false)?;
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = id_arg(d, args)?;
        if d.configuration_showing().is_some_and(|c| c.id == id) {
            return Ok(());
        }
        let p = pc::IdParams { doc, id };
        if let Some(d) = self.active_mut()
            && d.fitted == Some(d.camera_next())
        {
            d.fit_again = Some(d.content_bounds());
        }
        self.configuration_request(doc, SHOW_STEP, Task::named(words::REBUILDING.text()), |k| {
            block(k.configuration_show(p))
        });
        self.follow_open_parts(doc);
        Ok(())
    }

    fn delete_configuration(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let doc = self.configurable(true)?;
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = id_arg(d, args)?;
        if d.configuration(id).is_some_and(|c| c.default) {
            return Err(words::THE_DEFAULT_CONFIGURATION_CANNOT_BE_DELETED.into());
        }
        // in the PDM: one that assemblies or drawings use is not deleted: where-used says which use it, as of
        // each user's latest commit. A file outside the PDM keeps no such
        // record: there the component says "Missing" and shows the default.
        if let Some(link) = self.pdm.docs.links.get(&doc) {
            let users = crate::pdm_refs::users_of_configuration(self, link.item, id.0);
            if !users.is_empty() {
                let name = self
                    .active()
                    .and_then(|d| d.configuration(id))
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| words::IT.text().into());
                return Err(words::name_is_used_in_join_point(
                    &users.join(cad_words::app::LIST_SEPARATOR.text()),
                    users.len(),
                    &name,
                ));
            }
        }
        let p = pc::IdParams { doc, id };
        self.configuration_request(
            doc,
            words::DELETE_CONFIGURATION,
            Task::named(words::REBUILDING.text()),
            |k| block(k.configuration_delete(p)),
        );
        Ok(())
    }

    fn make_default_configuration(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let doc = self.configurable(true)?;
        let id = id_arg(
            self.active()
                .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?,
            args,
        )?;
        let p = pc::IdParams { doc, id };
        self.configuration_request(
            doc,
            words::SET_DEFAULT_CONFIGURATION,
            Task::Background,
            |k| block(k.configuration_set_default(p)),
        );
        Ok(())
    }

    /// A configuration made to show something, not a product, or a product
    /// again: no part number of its own, used only by
    /// drawings and an assembly's own display-only configurations. In an
    /// assembly one is a product again only while no component uses a
    /// display-only configuration of its part in it.
    /// `doc` names another part than the one showing: a single part's Add
    /// dialog marks its configurations there.
    fn set_display_only(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let doc = match args
            .get("doc")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
        {
            Some(n) => {
                let doc = DocId(n);
                if self.doc(doc).is_none_or(|d| d.state.part.is_none()) {
                    return Err(words::THAT_PART_IS_NO_LONGER_OPEN.into());
                }
                if let Some(why) = self.pdm_refuse_change(doc) {
                    return Err(why);
                }
                doc
            }
            None => self.configurable(true)?,
        };
        let d = self
            .doc(doc)
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = id_arg(d, args)?;
        let c = d.configuration(id).ok_or(cad_words::Text::from(
            words::THAT_CONFIGURATION_IS_NO_LONGER_IN,
        ))?;
        let display_only = args
            .get("display_only")
            .and_then(Value::as_bool)
            .unwrap_or(!c.display_only);
        if display_only && c.default {
            return Err(cad_core::document::DEFAULT_NOT_DISPLAY.into());
        }
        if !display_only && let Some(why) = d.display_uses_in(id) {
            return Err(why);
        }
        let p = pc::DisplayOnlyParams {
            doc,
            id,
            display_only,
        };
        let what = if display_only {
            words::MARK_DISPLAY_ONLY
        } else {
            words::UNMARK_DISPLAY_ONLY
        };
        self.configuration_request(doc, what, Task::Background, |k| {
            block(k.configuration_set_display_only(p))
        });
        Ok(())
    }

    fn vary_variable(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let doc = self.configurable(true)?;
        let variable = str_arg(args, "variable")
            .ok_or(cad_words::Text::from(words::WHICH_VARIABLE))?
            .to_owned();
        let varies = args.get("varies").and_then(Value::as_bool).unwrap_or(true);
        let p = pc::VaryParams {
            doc,
            variable: variable.clone(),
            varies,
        };
        let what = if varies {
            words::VARY_BY_CONFIGURATION
        } else {
            words::SAME_IN_EVERY_CONFIGURATION
        };
        self.configuration_request(doc, what, Task::Background, |k| {
            block(k.configuration_vary(p))
        });
        // a variable made to vary is changed in the table: it opens there
        if varies {
            self.open_configuration_table(Some(variable));
        }
        Ok(())
    }

    fn begin_configuration_value(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        self.configurable(true)?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = id_arg(d, args)?;
        let variable = str_arg(args, "variable")
            .ok_or(cad_words::Text::from(words::WHICH_VARIABLE))?
            .to_owned();
        let text = d
            .pane
            .configuration_table
            .as_ref()
            .and_then(|t| {
                let col = t.configurations.iter().position(|c| *c == id)?;
                let row = t.variables.iter().find(|r| r.name == variable)?;
                row.cells.get(col).map(|c| c.expression.clone())
            })
            .ok_or_else(|| words::variable_does_not_vary(&variable))?;
        // as typed in the part's units
        let text = d
            .units
            .typed_variable(&text, &cad_core::units::Vars(d.state.variables()));
        d.pane.configuration_row = Some(variable.clone());
        d.pane.configuration_error = None;
        d.begin_typing(PartField::ConfigurationValue { id, variable }, text);
        Ok(())
    }

    /// What was typed into a cell kept: a text that does not read stays
    /// in its field, saying why; the engine refuses the rest (a name that
    /// is no variable, a variable using itself).
    pub(crate) fn commit_configuration_value(
        &mut self,
        id: ConfigurationId,
        variable: String,
        text: String,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let was = d.pane.configuration_table.as_ref().and_then(|t| {
            let col = t.configurations.iter().position(|c| *c == id)?;
            let row = t.variables.iter().find(|r| r.name == variable)?;
            row.cells.get(col).map(|c| c.expression.clone())
        });
        let vars = cad_core::units::Vars(d.state.variables());
        let was = was.map(|w| d.units.typed_variable(&w, &vars));
        if text.is_empty() || was.as_deref() == Some(text.as_str()) {
            return Ok(());
        }
        if let Err(e) = cad_core::expr::parse(&text) {
            let why = e.text();
            d.begin_typing(PartField::ConfigurationValue { id, variable }, text);
            d.pane.configuration_error = Some(why.clone());
            return Err(why);
        }
        self.set_configuration_value(id, variable, text)
    }

    fn set_configuration_value(
        &mut self,
        id: ConfigurationId,
        variable: String,
        expression: String,
    ) -> Result<(), cad_words::Text> {
        let doc = self.configurable(true)?;
        // kept in millimetres whatever the part's units
        let expression = match self.active() {
            Some(d) => d
                .units
                .keep_variable(&expression, &cad_core::units::Vars(d.state.variables())),
            None => expression,
        };
        let p = pc::SetValueParams {
            doc,
            id,
            variable,
            expression,
        };
        // in the one showing the part builds again; in another nothing does
        self.configuration_request(
            doc,
            words::EDIT_VARIABLE,
            Task::named(words::REBUILDING.text()),
            |k| block(k.configuration_set_value(p)),
        );
        Ok(())
    }

    fn leave_out(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let doc = self.configurable(true)?;
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = id_arg(d, args)?;
        let features: Vec<ObjectName> = args
            .get("features")
            .and_then(Value::as_array)
            .map(|l| {
                l.iter()
                    .filter_map(Value::as_str)
                    .map(ObjectName::from)
                    .collect()
            })
            .unwrap_or_default();
        if features.is_empty() {
            return Err(words::WHICH_FEATURES.into());
        }
        if !d.many_configurations() {
            return Err(words::THERE_IS_ONE_CONFIGURATION_USE_SUPPRESS.into());
        }
        let left_out = args
            .get("left_out")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let p = pc::LeaveOutParams {
            doc,
            id,
            features,
            left_out,
        };
        let what = if left_out {
            words::SUPPRESS
        } else {
            words::UNSUPPRESS
        };
        self.configuration_request(doc, what, Task::named(words::REBUILDING.text()), |k| {
            block(k.configuration_leave_out(p))
        });
        Ok(())
    }

    fn show_configuration_table(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.state.part.is_none() && d.state.assembly.is_none() {
            return Err(words::CONFIGURATIONS_BELONG_TO_A_PART_OR.into());
        }
        if args.get("hide").and_then(Value::as_bool) == Some(true) {
            self.hide_panel(PanelId::ConfigurationTable);
        } else {
            self.open_configuration_table(str_arg(args, "variable").map(str::to_owned));
        }
        Ok(())
    }

    /// The active part's configurations where their part numbers are
    /// given (Go to Configurations from the Add dialog):
    /// the Configurations panel, and the table on its Properties side.
    pub(crate) fn show_configurations_for_numbers(&mut self) {
        self.dock_show(PanelId::Configurations);
        self.open_configuration_table(None);
        if let Some(d) = self.active_mut() {
            d.pane.configuration_side = TableSide::Properties;
        }
    }

    /// The table's panel shows, at `variable`'s row when one is named, and
    /// reads what varies.
    pub(crate) fn open_configuration_table(&mut self, variable: Option<String>) {
        self.dock_show(PanelId::ConfigurationTable);
        let Some(d) = self.active_mut() else {
            return;
        };
        // at a variable: on the Variables side
        if variable.is_some() {
            d.pane.configuration_row = variable;
            d.pane.configuration_side = TableSide::Variables;
        }
        d.pane
            .configuration_table
            .get_or_insert_with(Default::default);
        let doc = d.id;
        self.refresh_configuration_table(doc);
    }

    /// The table showing reads what varies once, however it came to show:
    /// only `configuration.table` asked before, so the panel shown by the
    /// dock (its toggle, its tab, a layout) said Reading… for good. Changes read it again from then on
    /// (`refresh_configuration_table`).
    pub(crate) fn table_wants_reading(&mut self) {
        if !self.kernel_configurations || !self.panel_showing(PanelId::ConfigurationTable) {
            return;
        }
        let Some(d) = self.active_mut() else { return };
        let configures = d.state.part.is_some() || d.state.assembly.is_some();
        // a part with bodies to number reads it with one configuration too
        let numbers = crate::app_state::body_numbers::rule(d).is_some();
        if !configures
            || !(d.many_configurations() || numbers)
            || d.pane.configuration_table.is_some()
        {
            return;
        }
        d.pane.configuration_table = Some(Default::default());
        let doc = d.id;
        self.refresh_configuration_table(doc);
    }

    /// Reads the table again for a part that has looked at it: after every
    /// change to the part, since any may change what a cell comes to.
    pub(crate) fn refresh_configuration_table(&mut self, doc: DocId) {
        if !self.kernel_configurations {
            return;
        }
        let Some(d) = self.doc(doc) else { return };
        let configures = d.state.part.is_some() || d.state.assembly.is_some();
        if !configures || d.pane.configuration_table.is_none() {
            return;
        }
        let p = pc::TableParams {
            doc,
            configurations: vec![],
        };
        self.worker.submit_as(Task::Background, move |k| {
            match block(k.configuration_table(p)) {
                Ok(table) => KernelReply::ConfigurationTable { doc, table },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::CONFIGURATION_TABLE.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            }
        });
    }

    pub(crate) fn take_configuration_table(&mut self, doc: DocId, table: pc::Table) {
        if let Some(d) = self.doc_mut(doc) {
            d.pane.configuration_table = Some(table);
        }
    }

    /// Which configuration of its part each component named (none named:
    /// those selected) uses, in one of the assembly's configurations
    /// (none: the one showing).
    fn use_configuration(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let doc = self.configurable(true)?;
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let a = d.state.assembly.as_ref().ok_or(cad_words::Text::from(
            words::A_COMPONENTS_CONFIGURATION_IS_PICKED_IN,
        ))?;
        let named: Vec<ObjectName> = match args.get("components").and_then(Value::as_array) {
            Some(l) => l
                .iter()
                .filter_map(Value::as_str)
                .map(ObjectName::from)
                .collect(),
            None => crate::assembly_state::selected_components(d),
        };
        let components: Vec<ObjectName> = named
            .into_iter()
            .filter(|n| a.component(n).is_some())
            .collect();
        if components.is_empty() {
            return Err(words::WHICH_COMPONENTS.into());
        }
        let id = match args.get("id").and_then(Value::as_u64) {
            Some(_) => Some(id_arg(d, args)?),
            None => None,
        };
        let configuration = args
            .get("configuration")
            .and_then(Value::as_u64)
            .map(ConfigurationId);
        // a display-only configuration of a part is used only in one of the
        // assembly's own
        if !d.display_only(id) {
            for n in &components {
                let Some(c) = a.component(n) else { continue };
                if let Some(x) = d.use_of(c).and_then(|l| {
                    l.configurations
                        .iter()
                        .find(|x| x.display_only && Some(x.id) == configuration)
                }) {
                    return Err(words::name_is_display_only_a_component(&x.name));
                }
            }
        }
        let p = pc::SetUseParams {
            doc,
            id,
            components,
            configuration,
        };
        self.configuration_request(
            doc,
            words::USE_CONFIGURATION,
            Task::named(words::REBUILDING.text()),
            |k| block(k.configuration_set_use(p)),
        );
        self.follow_open_parts(doc);
        Ok(())
    }

    /// After an assembly's components came to use other configurations of
    /// their parts: a part open in an engine of its own sends each one now
    /// used, so the assembly shows it as it is there, unsaved edits and
    /// all, not as its file has it.
    fn follow_open_parts(&mut self, doc: DocId) {
        if self.doc(doc).is_some_and(|d| d.state.assembly.is_some()) {
            self.take_open_parts(doc);
        }
    }

    /// The table's search: `{"text"}` sets it, none starts typing in it.
    fn search_configurations(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        if let Some(text) = str_arg(args, "text") {
            let d = self
                .active_mut()
                .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
            if d.pane
                .typing
                .as_ref()
                .is_some_and(|t| t.target == PartField::ConfigurationSearch)
            {
                d.pane.typing = None;
            }
            d.pane.configuration_search = text.to_owned();
            return Ok(());
        }
        self.commit_part_typing();
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let text = d.pane.configuration_search.clone();
        d.begin_typing(PartField::ConfigurationSearch, text);
        Ok(())
    }

    /// A click on a component's pill: its part's configurations to pick
    /// from for this use, in the assembly's configuration showing.
    pub fn open_use_menu(&mut self, component: ObjectName, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        let entries = crate::menus::component_use(d, &component, None);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// A click on a component's cell of the table: the same, for the
    /// configuration of that row.
    pub fn open_use_cell_menu(
        &mut self,
        id: ConfigurationId,
        component: ObjectName,
        at: (f32, f32),
    ) {
        let Some(d) = self.active() else { return };
        let entries = crate::menus::component_use(d, &component, Some(id));
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    fn begin_configuration_property(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        self.configurable(true)?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = id_arg(d, args)?;
        // one the document defines, or the protocol's title of one
        let property = str_arg(args, "property")
            .filter(|p| *p == "title" || d.properties().iter().any(|x| x.property.key == *p))
            .ok_or(cad_words::Text::from(words::WHICH_PROPERTY))?
            .to_owned();
        let text = d
            .configuration(id)
            .and_then(|c| c.properties.get(&property).cloned())
            .unwrap_or_default();
        d.pane.configuration_error = None;
        d.begin_typing(PartField::ConfigurationProperty { id, property }, text);
        Ok(())
    }

    /// What was typed into a property's cell kept; emptied, the
    /// configuration has none of its own again. A value not of the
    /// property's kind stays in the cell, saying why.
    pub(crate) fn commit_configuration_property(
        &mut self,
        id: ConfigurationId,
        property: String,
        text: String,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.pane.configuration_error = None;
        let was = d
            .configuration(id)
            .and_then(|c| c.properties.get(&property).cloned())
            .unwrap_or_default();
        let checked = match d.properties().iter().find(|p| p.property.key == property) {
            Some(p) => p
                .property
                .kind
                .check(&p.property.name, &text)
                .map_err(|e| e.0),
            None => Ok(text.clone()),
        };
        let text = match checked {
            Ok(v) => v,
            Err(why) => {
                d.begin_typing(PartField::ConfigurationProperty { id, property }, text);
                if let Some(t) = d.pane.typing.as_mut() {
                    t.buf.click(t.buf.text.len(), 1, false);
                }
                d.pane.configuration_error = Some(why.clone().into());
                return Err(why.into());
            }
        };
        if was == text {
            return Ok(());
        }
        self.set_configuration_property(id, property, text)
    }

    /// A Choice's cell clicked: the model's value, then its choices, for
    /// that configuration.
    pub fn open_configuration_choices(&mut self, id: ConfigurationId, key: &str, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        let entries = crate::menus::configuration_property_choices(d, id, key);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// A property's cell right-clicked: the model's value again.
    pub fn open_configuration_property_menu(
        &mut self,
        id: ConfigurationId,
        key: &str,
        at: (f32, f32),
    ) {
        let Some(d) = self.active() else { return };
        let entries = crate::menus::configuration_property_cell(d, id, key);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    fn set_configuration_property(
        &mut self,
        id: ConfigurationId,
        property: String,
        value: String,
    ) -> Result<(), cad_words::Text> {
        let doc = self.configurable(true)?;
        let p = pc::SetPropertyParams {
            doc,
            id,
            property,
            value,
        };
        self.configuration_request(
            doc,
            words::EDIT_CONFIGURATION_PROPERTIES,
            Task::Background,
            |k| block(k.configuration_set_property(p)),
        );
        Ok(())
    }

    /// A configuration's property in `doc`, open or not: empty, the
    /// model's again. Copy as New Item clears its original's numbers with
    /// it.
    pub(crate) fn configuration_property_set_on(
        &mut self,
        doc: DocId,
        id: ConfigurationId,
        property: String,
        value: String,
    ) {
        let p = pc::SetPropertyParams {
            doc,
            id,
            property,
            value,
        };
        self.configuration_request(
            doc,
            words::EDIT_CONFIGURATION_PROPERTIES,
            Task::Background,
            |k| block(k.configuration_set_property(p)),
        );
    }

    /// A body's material said per configuration, or once again. The
    /// table opens at it, where each is picked.
    fn vary_material(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let doc = self.configurable(true)?;
        let body = ObjectName::from(
            str_arg(args, "body").ok_or(cad_words::Text::from(words::WHICH_BODY))?,
        );
        let varies = args.get("varies").and_then(Value::as_bool).unwrap_or(true);
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if varies && !d.many_configurations() {
            return Err(words::A_MATERIAL_CAN_VARY_ONCE_THERE.into());
        }
        let p = pc::VaryMaterialParams { doc, body, varies };
        let what = if varies {
            words::VARY_BY_CONFIGURATION
        } else {
            words::SAME_IN_EVERY_CONFIGURATION
        };
        self.configuration_request(doc, what, Task::Background, |k| {
            block(k.configuration_vary_material(p))
        });
        if varies {
            self.open_configuration_table(None);
        }
        Ok(())
    }

    /// A body's material in one configuration (none: no material).
    fn set_configuration_material(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let doc = self.configurable(true)?;
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = id_arg(d, args)?;
        let body = ObjectName::from(
            str_arg(args, "body").ok_or(cad_words::Text::from(words::WHICH_BODY))?,
        );
        // kept as its id, asked for by a name too
        let material = str_arg(args, "material")
            .map(|m| d.look_typed(cad_core::materials::LookKind::Material, m))
            .transpose()?;
        let step = material.as_deref().map(|m| {
            let name = d.look_name(cad_core::materials::LookKind::Material, m);
            cad_words::ui::app_face_finishes::apply_unwrap_or(&name).into()
        });
        let p = pc::SetMaterialParams {
            doc,
            id,
            body,
            material,
            step,
        };
        self.configuration_request(doc, words::APPLY_MATERIAL, Task::Background, |k| {
            block(k.configuration_set_material(p))
        });
        Ok(())
    }

    /// A click on a material's cell of the table: the materials to pick
    /// from for that body in that configuration.
    pub fn open_material_menu(&mut self, id: ConfigurationId, body: ObjectName, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        let entries = crate::menus::configuration_material(d, id, &body);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// Rebuild All Configurations: every one out of date, in the
    /// background, the one showing as it is.
    fn rebuild_all_configurations(&mut self) -> Result<(), cad_words::Text> {
        let doc = self.configurable(false)?;
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let todo: Vec<ConfigurationId> = d
            .configurations()
            .iter()
            .filter(|c| {
                !c.showing
                    && c.status != Some(cad_core::document::ConfigurationStatus::Built)
                    && c.status != Some(cad_core::document::ConfigurationStatus::Fails)
            })
            .map(|c| c.id)
            .collect();
        if todo.is_empty() {
            self.say_status(words::EVERY_CONFIGURATION_IS_BUILT, false);
            return Ok(());
        }
        self.configuration_builds = Some(Builds {
            doc,
            total: todo.len(),
            todo,
        });
        self.next_configuration_build();
        Ok(())
    }

    /// Asks for the next configuration of the run to be built.
    fn next_configuration_build(&mut self) {
        let Some(doc) = self.configuration_builds.as_ref().map(|r| r.doc) else {
            return;
        };
        let open = self.doc(doc).is_some();
        let Some(run) = self.configuration_builds.as_mut() else {
            return;
        };
        if run.todo.is_empty() || !open {
            let total = self.configuration_builds.take().map_or(0, |r| r.total);
            if total > 0 {
                self.say_status(words::built_n_configurations(&total), false);
            }
            return;
        }
        let id = run.todo.remove(0);
        let p = pc::IdParams { doc, id };
        // an assembly's: what it uses of the parts open in engines of their
        // own is built there, each as it is asked for, then told here
        let parts = self.open_parts_of(doc);
        self.worker.submit_as(Task::Background, move |k| {
            let built = block(async {
                let tree = k.configuration_build(p).await?;
                if parts.is_empty() {
                    return Ok(tree);
                }
                for (part, path, uid) in parts {
                    k.forward_part_result_of(part, doc, path, uid, Some(id))
                        .await?;
                }
                k.assembly_update(doc).await.map(|r| r.tree)
            });
            match built {
                Ok(tree) => KernelReply::ConfigurationBuilt { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::REBUILD_ALL_CONFIGURATIONS.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            }
        });
    }

    /// One of a run's configurations came back built: the part's state
    /// says how it stands, and the next is asked for. A run that was
    /// refused (a sketch or a tool opened meanwhile) ends with its reply.
    pub(crate) fn configuration_built(&mut self, doc: DocId, tree: DocumentState) {
        self.apply_reply(KernelReply::Tree { doc, tree });
        if self
            .configuration_builds
            .as_ref()
            .is_some_and(|r| r.doc == doc)
        {
            self.next_configuration_build();
        }
    }

    /// The status bar's list: every configuration, the one showing ticked,
    /// then the table.
    pub fn open_configurations_menu(&mut self, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        let entries = crate::menus::configurations_list(d);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// A right-click on a configuration's row: what it offers.
    pub fn open_configuration_menu(&mut self, id: ConfigurationId, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        let entries = crate::menus::configuration_row(d, id);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// A right-click on a configuration's heading in the table.
    pub fn open_configuration_head_menu(&mut self, id: ConfigurationId, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        let entries = crate::menus::configuration_head(d, id);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LaunchOptions;
    use cad_commands::CommandHandler;
    use serde_json::json;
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
        let r = s.execute(spec, args);
        settle(s);
        r
    }

    fn typed(s: &mut AppState, text: &str) {
        for c in text.chars() {
            assert!(s.text_input(&c.to_string(), Some(c), false), "{c}");
        }
    }

    /// A part with the variable `t` (5), on the mock kernel.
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
            json!({ "name": "t", "expression": "5" }),
        )
        .unwrap();
        s
    }

    fn doc(s: &AppState) -> &OpenDocument {
        s.active().unwrap()
    }

    fn names(s: &AppState) -> Vec<(String, bool, bool)> {
        doc(s)
            .configurations()
            .iter()
            .map(|c| (c.name.clone(), c.default, c.showing))
            .collect()
    }

    fn id(s: &AppState, name: &str) -> u64 {
        doc(s)
            .configurations()
            .iter()
            .find(|c| c.name == name)
            .unwrap()
            .id
            .0
    }

    fn make(s: &mut AppState, name: &str) {
        run(s, "configuration.new", Value::Null).unwrap();
        typed(s, name);
        assert!(s.text_input("enter", None, false));
        settle(s);
    }

    /// + is a row with an empty name box: no name, or Esc, drops it; a
    /// name makes a copy of the one showing and shows it; a name taken
    /// keeps the box open saying why.
    #[test]
    fn a_new_configuration_is_named_by_the_user_or_dropped() {
        let mut s = part();
        assert!(names(&s).is_empty(), "one, and nothing said of it");
        run(&mut s, "configuration.new", Value::Null).unwrap();
        let typing = |s: &AppState| doc(s).pane.typing.as_ref().map(|e| e.target.clone());
        assert_eq!(typing(&s), Some(PartField::NewConfiguration));
        assert!(s.text_input("enter", None, false), "name is missing");
        settle(&mut s);
        assert!(names(&s).is_empty(), "dropped");
        make(&mut s, "Thick");
        assert_eq!(
            names(&s),
            vec![
                ("Default".to_owned(), true, false),
                ("Thick".to_owned(), false, true)
            ]
        );
        run(&mut s, "configuration.new", Value::Null).unwrap();
        typed(&mut s, "thick");
        assert!(s.text_input("enter", None, false));
        settle(&mut s);
        assert_eq!(typing(&s), Some(PartField::NewConfiguration), "still open");
        assert!(
            doc(&s)
                .pane
                .name_error
                .as_ref()
                .map(|e| e.english())
                .as_deref()
                .unwrap()
                .contains("Thick")
        );
        assert_eq!(names(&s).len(), 2);
    }

    /// A variable made to vary is changed in the table alone: a cell of
    /// the one showing changes the part's value, a cell of another does
    /// not, and the Variables panel sends its value's field to the table.
    #[test]
    fn a_value_per_configuration_is_typed_in_the_table() {
        let mut s = part();
        make(&mut s, "Thick");
        let (default, thick) = (id(&s, "Default"), id(&s, "Thick"));
        run(
            &mut s,
            "configuration.vary",
            json!({ "variable": "t", "varies": true }),
        )
        .unwrap();
        let t = |s: &AppState| doc(s).state.variables()[0].clone();
        assert!(t(&s).varies);
        let table = |s: &AppState| doc(s).pane.configuration_table.clone().unwrap();
        assert_eq!(
            table(&s).variables[0].name,
            "t",
            "the table opened and read"
        );
        // a cell typed
        run(
            &mut s,
            "configuration.edit_value",
            json!({ "id": thick, "variable": "t" }),
        )
        .unwrap();
        typed(&mut s, "8");
        assert!(s.text_input("enter", None, false));
        settle(&mut s);
        assert_eq!(t(&s).value, 8.0, "the one showing: the part's");
        run(
            &mut s,
            "configuration.set_value",
            json!({ "id": default, "variable": "t", "expression": "6" }),
        )
        .unwrap();
        assert_eq!(t(&s).value, 8.0, "another: the table's alone");
        let cells: Vec<f64> = table(&s).variables[0]
            .cells
            .iter()
            .map(|c| c.value)
            .collect();
        assert_eq!(cells, [6.0, 8.0]);
        // its value's field in the Variables panel opens the table at it
        run(
            &mut s,
            "variable.edit",
            json!({ "name": "t", "field": "value" }),
        )
        .unwrap();
        assert!(doc(&s).pane.typing.is_none(), "nothing to type in there");
        assert_eq!(doc(&s).pane.configuration_row.as_deref(), Some("t"));
        // shown: the part is the other configuration
        run(&mut s, "configuration.show", json!({ "id": default })).unwrap();
        assert_eq!(t(&s).value, 6.0);
        assert_eq!(doc(&s).state.undo[0], SHOW_STEP);
    }

    /// Looking at another configuration is what shows: the part saved is
    /// not changed by it, though Undo takes it back.
    #[test]
    fn showing_a_configuration_is_no_change_to_the_part() {
        let mut s = part();
        make(&mut s, "Thick");
        let default = id(&s, "Default");
        // as saved now
        let d = s.active_mut().unwrap();
        d.saved = crate::files::SavedMark::of(d);
        assert!(!AppState::part_model_unsaved(doc(&s)));
        run(&mut s, "configuration.show", json!({ "id": default })).unwrap();
        assert_eq!(names(&s)[0], ("Default".to_owned(), true, true));
        assert!(!AppState::part_model_unsaved(doc(&s)), "what shows only");
        run(&mut s, "configuration.rename", json!({ "id": default })).unwrap();
        typed(&mut s, "Thin");
        assert!(s.text_input("enter", None, false));
        settle(&mut s);
        assert_eq!(names(&s)[0].0, "Thin");
        assert!(
            AppState::part_model_unsaved(doc(&s)),
            "a rename is a change"
        );
    }

    /// Rebuild All Configurations builds those out of date one at a
    /// time, each a request of its own, and says how many when done.
    #[test]
    fn rebuild_all_builds_what_is_out_of_date() {
        use cad_core::document::ConfigurationStatus as S;
        let mut s = part();
        make(&mut s, "Thick");
        make(&mut s, "Thin");
        let (default, thick) = (id(&s, "Default"), id(&s, "Thick"));
        for cfg in [default, thick] {
            run(
                &mut s,
                "configuration.set_value",
                json!({ "id": cfg, "variable": "t", "expression": "9" }),
            )
            .unwrap();
        }
        let statuses = |s: &AppState| -> Vec<Option<S>> {
            doc(s).configurations().iter().map(|c| c.status).collect()
        };
        assert_eq!(
            statuses(&s),
            [Some(S::OutOfDate), Some(S::OutOfDate), Some(S::Built)]
        );
        run(&mut s, "configuration.rebuild_all", Value::Null).unwrap();
        assert_eq!(statuses(&s), [Some(S::Built); 3]);
        assert!(s.configuration_builds.is_none(), "the run is over");
        // with nothing out of date there is no run
        run(&mut s, "configuration.rebuild_all", Value::Null).unwrap();
        assert!(s.configuration_builds.is_none());
    }

    /// A body's material said per configuration: the table lists the
    /// body, a cell's menu offers the library's materials, and the body
    /// shows the material of the configuration showing.
    #[test]
    fn a_bodys_material_is_picked_per_configuration() {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        settle(&mut s);
        // the mock's sample part, which has a body
        s.worker.submit(|k| {
            let info = block(k.doc_open(std::path::Path::new("/tmp/9l0f-sample.vola"))).unwrap();
            KernelReply::ShowcaseBuilt {
                tree: block(k.doc_tree(info.id)).unwrap(),
                problem: None,
            }
        });
        settle(&mut s);
        let body = doc(&s).bodies()[0].id.clone();
        // typed by name, kept by id: read back as the name
        let material = |s: &AppState| {
            let d = doc(s);
            d.bodies()[0]
                .material
                .as_deref()
                .map(|m| d.look_name(cad_core::materials::LookKind::Material, m))
        };
        let id_of = |s: &AppState, name: &str| {
            doc(s)
                .library()
                .id_of(cad_core::materials::LookKind::Material, name)
                .map(str::to_owned)
        };
        assert!(
            run(
                &mut s,
                "configuration.vary_material",
                json!({ "body": body.to_string() })
            )
            .is_err(),
            "one configuration"
        );
        make(&mut s, "Brass");
        let (default, brass) = (id(&s, "Default"), id(&s, "Brass"));
        run(
            &mut s,
            "configuration.vary_material",
            json!({ "body": body.to_string() }),
        )
        .unwrap();
        let table = |s: &AppState| doc(s).pane.configuration_table.clone().unwrap();
        assert_eq!(table(&s).materials[0].body, body, "the table opened at it");
        let menu = crate::menus::configuration_material(doc(&s), ConfigurationId(brass), &body);
        assert!(menu.len() > 3, "No Material, a rule, the library's");
        run(
            &mut s,
            "configuration.set_material",
            json!({ "id": brass, "body": body.to_string(), "material": "Brass" }),
        )
        .unwrap();
        assert_eq!(material(&s).as_deref(), Some("Brass"), "the one showing");
        run(
            &mut s,
            "configuration.set_material",
            json!({ "id": default, "body": body.to_string(), "material": "Steel" }),
        )
        .unwrap();
        assert_eq!(
            material(&s).as_deref(),
            Some("Brass"),
            "another: the table's"
        );
        assert_eq!(
            table(&s).materials[0].cells,
            [id_of(&s, "Steel"), id_of(&s, "Brass")]
        );
        run(&mut s, "configuration.show", json!({ "id": default })).unwrap();
        assert_eq!(material(&s).as_deref(), Some("Steel"));
    }

    /// Vary by Configuration with one configuration: the second is made, the one
    /// there was still showing, and the table opens at the variable.
    #[test]
    fn varying_with_one_configuration_makes_the_second_and_opens_the_table() {
        let mut s = part();
        run(&mut s, "configuration.vary", json!({ "variable": "t" })).unwrap();
        assert_eq!(
            names(&s),
            vec![
                ("Default".to_owned(), true, true),
                ("Configuration 2".to_owned(), false, false)
            ]
        );
        assert!(doc(&s).state.variables()[0].varies);
        assert!(s.panel_showing(PanelId::ConfigurationTable));
        assert_eq!(doc(&s).pane.configuration_row.as_deref(), Some("t"));
        let table = doc(&s).pane.configuration_table.as_ref().unwrap();
        assert_eq!(table.variables[0].cells.len(), 2);
        run(&mut s, "configuration.table", json!({ "hide": true })).unwrap();
        assert!(!s.panel_showing(PanelId::ConfigurationTable));
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert!(names(&s).is_empty() && !doc(&s).state.variables()[0].varies);
    }

    #[test]
    fn the_default_is_never_deleted() {
        let mut s = part();
        make(&mut s, "Thick");
        let (default, thick) = (id(&s, "Default"), id(&s, "Thick"));
        assert!(run(&mut s, "configuration.delete", json!({ "id": default })).is_err());
        run(&mut s, "configuration.make_default", json!({ "id": thick })).unwrap();
        run(&mut s, "configuration.delete", json!({ "id": default })).unwrap();
        assert_eq!(names(&s), vec![("Thick".to_owned(), true, true)]);
        assert!(!doc(&s).many_configurations());
    }
    /// A part (`t`, 5) with a second configuration Thick, saved, and a new
    /// assembly with it in twice: the components' names.
    fn assembled(name: &str) -> (AppState, ObjectName, ObjectName) {
        let dir = std::env::temp_dir().join(format!(
            "cad-ui-configurations-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = part();
        make(&mut s, "Thick");
        run(
            &mut s,
            "file.save",
            json!({ "path": dir.join("Plate.vola") }),
        )
        .unwrap();
        run(&mut s, "file.new_assembly", Value::Null).unwrap();
        run(&mut s, "assembly.insert", json!({ "part": 1 })).unwrap();
        run(&mut s, "assembly.insert", json!({ "part": 1 })).unwrap();
        let a = doc(&s).state.assembly.clone().unwrap();
        let (one, two) = (a.components[0].name.clone(), a.components[1].name.clone());
        (s, one, two)
    }

    fn component<'a>(s: &'a AppState, name: &ObjectName) -> &'a cad_core::assembly::Component {
        doc(s)
            .state
            .assembly
            .as_ref()
            .unwrap()
            .component(name)
            .unwrap()
    }

    /// A component pattern's values take variables and vary by
    /// configuration: Instances typed as a variable
    /// follows it and goes with the build; Vary by Configuration on Spacing
    /// makes a variable of it, binds it, makes it vary and shows it; typed
    /// over then, it is refused, saying where it changes, its menu offering
    /// Show Variable and Unlink; Unlink makes it its own again.
    #[test]
    fn a_component_patterns_values_follow_variables_and_vary_by_configuration() {
        use crate::assembly_edit::PatternField;
        let (mut s, one, _) = assembled("pattern-vary");
        make(&mut s, "Short");
        run(
            &mut s,
            "variable.set",
            json!({ "name": "n", "expression": "4" }),
        )
        .unwrap();
        settle(&mut s);
        run(&mut s, "selection.clear", Value::Null).unwrap();
        run(&mut s, "assembly.linear_pattern", Value::Null).unwrap();
        let own = doc(&s).state.assembly.as_ref().unwrap().name.clone();
        let t = s.pattern_tool_mut().unwrap();
        t.along = Some(cad_core::assembly::MateRef::datum(
            own.as_str(),
            cad_core::assembly::Datum::XAxis,
        ));
        t.seeds = vec![one];
        let id = doc(&s).id;
        s.pattern_build(id);
        settle(&mut s);
        // Instances typed as n
        run(&mut s, "pattern.type", json!({ "field": "count" })).unwrap();
        typed(&mut s, "n");
        // (a click elsewhere: Enter is OK too, as in every tool)
        s.commit_typing();
        settle(&mut s);
        let t = s.pattern_tool().unwrap();
        assert_eq!(t.expression(PatternField::Count), Some("=n"));
        assert_eq!(t.count, 4);
        let pattern = |s: &AppState| doc(s).state.assembly.as_ref().unwrap().patterns[0].clone();
        assert_eq!(
            pattern(&s).expressions.get("count").map(String::as_str),
            Some("=n")
        );
        // Spacing varied by configuration
        run(
            &mut s,
            "configuration.vary_pattern",
            json!({ "field": "gap" }),
        )
        .unwrap();
        settle(&mut s);
        let t = s.pattern_tool().unwrap();
        assert_eq!(t.expression(PatternField::Gap), Some("=spacing"));
        let vars = doc(&s).state.variables().to_vec();
        assert!(
            vars.iter().any(|v| v.name == "spacing" && v.varies),
            "{vars:?}"
        );
        assert_eq!(doc(&s).pane.variable_selected.as_deref(), Some("spacing"));
        assert_eq!(
            pattern(&s).expressions.get("spacing").map(String::as_str),
            Some("=spacing")
        );
        // typed over: refused, saying where it changes
        run(&mut s, "pattern.type", json!({ "field": "gap" })).unwrap();
        let t = s.pattern_tool().unwrap();
        assert!(t.entry.is_none());
        assert_eq!(t.refused, Some(PatternField::Gap));
        assert_eq!(
            t.refused_note(&vars).as_deref(),
            Some(
                "spacing is different in each configuration. Change it in the Configuration table."
            )
        );
        let menu = crate::menus::pattern_field(doc(&s), t, PatternField::Gap);
        let labels = crate::menus::labels(&menu);
        assert!(
            labels.contains(&"Show Variable".to_owned())
                && labels.contains(&"Unlink from spacing".to_owned()),
            "{labels:?}"
        );
        // Unlink: its own value again
        run(&mut s, "variable.unlink_field", Value::Null).unwrap();
        settle(&mut s);
        let t = s.pattern_tool().unwrap();
        assert_eq!(t.expression(PatternField::Gap), None);
        assert_eq!(t.refused, None);
        assert!(!pattern(&s).expressions.contains_key("spacing"));
    }

    /// A component's pill lists its part's configurations,
    /// The Part's Default first; a pick is one undo step of the assembly.
    #[test]
    fn a_component_picks_which_configuration_of_its_part_it_uses() {
        let (mut s, one, _) = assembled("use");
        let c = component(&s, &one).clone();
        assert_eq!(c.part.configuration, None);
        let l = doc(&s).use_of(&c).unwrap();
        assert_eq!(l.configurations.len(), 2);
        assert_eq!(l.configuration_name(), Some("Default"));
        let menu = crate::menus::component_use(doc(&s), &one, None);
        let labels = crate::menus::labels(&menu);
        assert_eq!(
            labels[1..],
            ["The Part's Default", "Default", "Thick"].map(str::to_owned)
        );
        let thick = l.configurations[1].id;
        run(
            &mut s,
            "configuration.use",
            json!({ "components": [one.to_string()], "configuration": thick.0 }),
        )
        .unwrap();
        let c = component(&s, &one).clone();
        assert_eq!(c.part.configuration, Some(thick));
        assert_eq!(
            doc(&s).use_of(&c).unwrap().configuration_name(),
            Some("Thick")
        );
        assert_eq!(
            doc(&s).state.undo.first().map(String::as_str),
            Some("Use Configuration")
        );
        // its row's menu has it too, saying the one it uses
        let row = crate::menus::assembly_row(doc(&s), &one);
        assert!(crate::menus::labels(&row).contains(&"Configuration".to_owned()));
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert_eq!(component(&s, &one).part.configuration, None);
    }

    /// An assembly's own configurations: a component left out of one is
    /// faint in its row and gone from the view, and which configuration of
    /// its part another uses is that configuration's alone; the table
    /// lists both, and each one's part number.
    #[test]
    fn an_assemblys_configuration_leaves_components_out_and_picks_their_parts() {
        let (mut s, one, two) = assembled("own");
        assert!(names(&s).is_empty());
        make(&mut s, "Compact");
        assert_eq!(
            names(&s),
            vec![
                ("Default".to_owned(), true, false),
                ("Compact".to_owned(), false, true)
            ]
        );
        let (default, compact) = (id(&s, "Default"), id(&s, "Compact"));
        // its row's menu suppresses it in the one showing
        let row = crate::menus::assembly_row(doc(&s), &one);
        assert!(crate::menus::labels(&row).contains(&"Suppress".to_owned()));
        run(
            &mut s,
            "configuration.leave_out",
            json!({ "features": [one.to_string()], "left_out": true }),
        )
        .unwrap();
        assert!(component(&s, &one).left_out);
        let d = doc(&s);
        let a = d.state.assembly.as_ref().unwrap();
        let v = d.assembly.as_ref().unwrap();
        assert!(!v.shows(a, &one), "not drawn");
        assert!(v.shows(a, &two));
        let thick = d.use_of(component(&s, &two)).unwrap().configurations[1].id;
        run(
            &mut s,
            "configuration.use",
            json!({ "components": [two.to_string()], "configuration": thick.0 }),
        )
        .unwrap();
        run(
            &mut s,
            "configuration.set_property",
            json!({ "id": compact, "property": "part_number", "value": "MA-201" }),
        )
        .unwrap();
        run(&mut s, "configuration.table", Value::Null).unwrap();
        let t = doc(&s).pane.configuration_table.clone().unwrap();
        assert_eq!(t.features.len(), 1);
        assert_eq!(t.features[0].left_out, vec![false, true]);
        assert_eq!(t.uses.len(), 1);
        assert_eq!(t.uses[0].cells, vec![None, Some(thick)]);
        assert_eq!(t.statuses.len(), 2, "each stands as the parts it uses do");

        // the search lists by name and by part number
        let listed = |s: &AppState| -> Vec<String> {
            let d = doc(s);
            d.configurations()
                .iter()
                .filter(|c| d.configuration_listed(c))
                .map(|c| c.name.clone())
                .collect()
        };
        run(&mut s, "configuration.search", Value::Null).unwrap();
        typed(&mut s, "ma-2");
        assert_eq!(listed(&s), ["Compact"], "as it is typed");
        assert!(s.text_input("enter", None, false));
        assert_eq!(doc(&s).pane.configuration_search, "ma-2");
        run(&mut s, "configuration.search", json!({ "text": "def" })).unwrap();
        assert_eq!(listed(&s), ["Default"]);
        run(&mut s, "configuration.search", json!({ "text": "" })).unwrap();
        assert_eq!(listed(&s).len(), 2);

        // the other shown: all of it, each its part's default; no change
        // to the assembly
        run(&mut s, "configuration.show", json!({ "id": default })).unwrap();
        assert!(!component(&s, &one).left_out);
        assert_eq!(component(&s, &two).part.configuration, None);
        assert_eq!(
            doc(&s).state.undo.first().map(String::as_str),
            Some(SHOW_STEP.text())
        );
    }
    /// A commit tells the PDM each configuration with its
    /// own part number, so one item lists them all; a part with one says
    /// none.
    #[test]
    fn a_commits_manifest_lists_each_configuration_and_its_part_number() {
        let mut s = part();
        let id_of_doc = doc(&s).id;
        assert!(s.pdm_manifest(id_of_doc).configurations.is_empty());
        make(&mut s, "Thick");
        let thick = id(&s, "Thick");
        run(
            &mut s,
            "configuration.set_property",
            json!({ "id": thick, "property": "part_number", "value": "PL-030" }),
        )
        .unwrap();
        let listed = s.pdm_manifest(id_of_doc).configurations;
        let said: Vec<(&str, bool, Option<&str>)> = listed
            .iter()
            .map(|c| (c.name.as_str(), c.default, c.part_number.as_deref()))
            .collect();
        assert_eq!(
            said,
            [("Default", true, None), ("Thick", false, Some("PL-030"))]
        );
        // it reads back as it was written, and without them as before
        let text = serde_json::to_string(&listed).unwrap();
        let back: Vec<pdm_protocol::ItemConfiguration> = serde_json::from_str(&text).unwrap();
        assert_eq!(back, listed);
        let old: pdm_protocol::Manifest = serde_json::from_str(r#"{"title": "Plate"}"#).unwrap();
        assert!(old.configurations.is_empty());
    }
    /// A drawing's views show the configuration of their part they name, as a component does in an assembly: the model's
    /// row picks for all its views, a view's menu for it and the views
    /// hanging from it, and the title block reads that configuration's
    /// part number.
    #[test]
    fn a_drawings_views_pick_which_configuration_of_their_part_they_show() {
        let mut s = part();
        make(&mut s, "Thick");
        let thick = id(&s, "Thick");
        run(
            &mut s,
            "configuration.set_property",
            json!({ "id": thick, "property": "part_number", "value": "PL-8" }),
        )
        .unwrap();
        run(&mut s, "drawing.new_from_part", Value::Null).unwrap();
        run(&mut s, "drawing.create", Value::Null).unwrap();
        settle(&mut s);
        // two views of the part, each a root of its own
        let model = s.drawing().unwrap().drawing.models[0].id;
        for at in [[60.0, 260.0], [300.0, 260.0]] {
            s.run(
                "drawing.orientation",
                json!({ "orient": "front", "model": model.0 }),
            );
            let d = s.drawing_mut().unwrap();
            let o = d.drawing.sheet_origin(d.drawing.sheets[0].id);
            let p = [o[0] + at[0], o[1] + at[1]];
            d.pointer_move(p);
            d.click(p, false, 1);
            s.flush_drawings();
            settle(&mut s);
        }
        s.sync_part_names();
        let d = s.drawing().unwrap();
        let link = d.drawing.models[0].clone();
        assert_eq!(link.configurations.len(), 2, "the part's, live");
        assert_eq!(link.configuration, None);
        let menu = crate::menus::drawing_configurations(&link, true, json!({ "model": model.0 }));
        assert_eq!(
            crate::menus::labels(&menu)[1..],
            ["The Part's Default", "Default", "Thick"].map(str::to_owned)
        );
        let roots: Vec<_> = d
            .drawing
            .views
            .iter()
            .filter(|v| v.kind.parent().is_none())
            .map(|v| v.id)
            .collect();
        assert!(roots.len() >= 2, "{roots:?}");

        // one view alone: the part is in the drawing as two configurations
        run(
            &mut s,
            "drawing.view_configuration",
            json!({ "view": roots[0].0, "configuration": thick }),
        )
        .unwrap();
        let d = s.drawing().unwrap();
        assert_eq!(d.drawing.models.len(), 2);
        let shown = d.drawing.view(roots[0]).unwrap().model;
        let as_thick = d.drawing.model(shown).unwrap();
        assert_eq!(as_thick.configuration.map(|c| c.0), Some(thick));
        assert_eq!(as_thick.configuration_name.as_deref(), Some("Thick"));
        assert_eq!(d.drawing.view(roots[1]).unwrap().model, model);
        // what the engine is asked for names it
        assert_eq!(d.configuration_of(shown).map(|c| c.0), Some(thick));
        assert_eq!(d.configuration_of(model), None);
        // the title block's part number is that configuration's
        assert!(
            as_thick.part_names.iter().any(|n| n.name == "part_number"
                && n.value == cad_drawing::vars::Value::Text("PL-8".into())),
            "{:?}",
            as_thick.part_names
        );
        assert!(
            !d.drawing
                .model(model)
                .unwrap()
                .part_names
                .iter()
                .any(|n| n.name == "part_number"
                    && n.value == cad_drawing::vars::Value::Text("PL-8".into())),
            "the default has none of its own"
        );

        // the model's row: every view of it, and the link left with none goes
        run(
            &mut s,
            "drawing.view_configuration",
            json!({ "model": model.0, "configuration": thick }),
        )
        .unwrap();
        let d = s.drawing().unwrap();
        assert_eq!(d.drawing.models.len(), 1);
        assert!(d.drawing.views.iter().all(|v| v.model == shown));

        // one undo step each
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert_eq!(s.drawing().unwrap().drawing.models.len(), 2);
        run(&mut s, "edit.undo", Value::Null).unwrap();
        let d = s.drawing().unwrap();
        assert_eq!(d.drawing.models.len(), 1);
        assert_eq!(d.drawing.models[0].configuration, None);
    }
}
