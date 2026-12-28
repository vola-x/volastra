//! A component's arguments: an algorithmic part used in an assembly is a set
//! of its script's arguments, its part number in a pill on the component's
//! row, a click on which opens the set's rows (the Arguments panel's,
//! `app_algo_args`) in a popover beside it. Each change is one step of the
//! assembly's Undo (`assembly.set_arguments`); the components that use the
//! same set are one line of a BOM. A set the script fails for leaves the
//! component as it last built, its pill saying the line and its tooltip why.
//! GPUI-free; the view is `component_args_view.rs`.
//!
//! A number may follow the assembly's variables:
//! typed as an expression (`=width/2`, the variable list as a name is
//! typed), the engine binds it and works it out again as a variable changes
//! or another configuration shows, each set a configuration uses built as
//! any set is. Its right-click has Vary by Configuration, Show Variable and
//! Unlink, as a component pattern's Instances has; one
//! following a variable that varies by configuration is not typed over, its
//! values set in the Configuration table alone.

use cad_words::ui::app_component_args as words;
use std::collections::BTreeMap;

use cad_core::algo::{SetUse, same};
use cad_core::ids::{DocId, ObjectName};
use cad_protocol::assembly as pa;
use serde_json::{Value, json};

use crate::app_algo_args::{Control, field_text, read, rows_of, values_of};
use crate::app_state::{AppState, KernelReply, OpenDocument, block, human_text};
use crate::busy::Task;
use crate::part_state::PartField;

/// The popover of a component's arguments, open.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentArgs {
    pub doc: DocId,
    pub component: ObjectName,
    /// Where it opened: beside the pill clicked, in the window.
    pub at: (f32, f32),
    /// The argument a click could not open, as it follows a variable that
    /// varies by configuration: its row says where it is changed.
    pub refused: Option<String>,
}

/// What a component's pill says.
#[derive(Clone, Debug, PartialEq)]
pub struct ArgsPill {
    /// Its set's part number; "Arguments" where the script gives none.
    pub label: String,
    /// The set fails: "Fails at line N" and the sentence.
    pub failed: Option<(String, String)>,
}

impl ArgsPill {
    pub fn of(set: &SetUse) -> ArgsPill {
        ArgsPill {
            label: set
                .part_number
                .clone()
                .unwrap_or_else(|| words::ARGUMENTS.text().to_owned()),
            failed: set.failed.as_ref().map(|f| {
                let at = match f.line {
                    Some(l) => words::fails_at_line_l(&l).to_string(),
                    None => words::FAILS.text().to_owned(),
                };
                (at, f.message.clone())
            }),
        }
    }
}

/// The set the component `c` of the assembly `d` uses, as its engine built
/// it; none: its part is not algorithmic.
pub fn set_of<'a>(d: &'a OpenDocument, c: &ObjectName) -> Option<&'a SetUse> {
    let a = d.state.assembly.as_ref()?;
    let comp = a.component(c)?;
    d.use_of(comp)?.algo.as_ref()
}

/// The set the component `c` uses in each of the assembly's configurations, the one showing first; one entry, by no
/// configuration, where the assembly has no list. A configuration whose
/// arguments differ from the one showing's (they follow variables that vary)
/// has its set worked out from the arguments the engine says it takes,
/// every value given, its part number the one its set says where the engine
/// holds that set, else none.
pub fn sets_by_configuration(
    d: &OpenDocument,
    c: &ObjectName,
) -> Vec<(Option<cad_core::ids::ConfigurationId>, SetUse)> {
    let Some(set) = set_of(d, c) else {
        return vec![];
    };
    let configurations = d.configurations();
    if configurations.len() < 2 {
        return vec![(None, set.clone())];
    }
    let (Some(a), showing) = (d.state.assembly.as_ref(), d.configuration_showing()) else {
        return vec![(None, set.clone())];
    };
    let Some(comp) = a.component(c) else {
        return vec![];
    };
    let mut out = vec![(showing.map(|x| x.id), set.clone())];
    for x in configurations.iter().filter(|x| !x.showing) {
        let there = comp
            .arguments_elsewhere
            .iter()
            .find(|e| e.configuration == x.id);
        let Some(there) = there.filter(|e| e.arguments != comp.part.arguments) else {
            out.push((Some(x.id), set.clone()));
            continue;
        };
        let arguments = &there.arguments;
        let values = set
            .declared
            .iter()
            .filter_map(|decl| {
                let v = match arguments.get(&decl.name) {
                    Some(v) => v.clone(),
                    None => decl.regular(&decl.default).ok()?,
                };
                Some((decl.name.clone(), v))
            })
            .collect();
        let link = cad_core::assembly::PartLink {
            arguments: arguments.clone(),
            ..comp.part.clone()
        };
        let built = a.parts.get(&link.key()).and_then(|l| l.algo.as_ref());
        out.push((
            Some(x.id),
            SetUse {
                declared: set.declared.clone(),
                values,
                base_number: set.base_number.clone(),
                part_number: there
                    .part_number
                    .clone()
                    .or_else(|| built.and_then(|b| b.part_number.clone())),
                description: there
                    .description
                    .clone()
                    .or_else(|| built.and_then(|b| b.description.clone())),
                failed: None,
            },
        ));
    }
    out
}

/// A set as a person reads it, its values that are not their defaults in
/// the order its script declares them ("M4, 20 mm"); empty: the defaults
/// (where-used, a release's baked set).
pub fn set_label(set: &SetUse, units: cad_core::units::Units) -> String {
    set.declared
        .iter()
        .filter_map(|d| {
            let v = set.values.get(&d.name)?;
            let default = d.regular(&d.default).ok()?;
            (!same(v, &default)).then(|| crate::app_algo_args::shown(d, v, units))
        })
        .collect::<Vec<_>>()
        .join(cad_words::app::LIST_SEPARATOR.text())
}

/// The sentence a failing component's set says in the status bar: the
/// first of the assembly's, by its component's name.
pub fn failing(d: &OpenDocument) -> Option<String> {
    let a = d.state.assembly.as_ref()?;
    a.components.iter().find_map(|c| {
        let f = d.use_of(c)?.algo.as_ref()?.failed.as_ref()?;
        let at = f
            .line
            .map(|l| words::at_line_l(&l).to_string())
            .unwrap_or_default();
        Some(
            words::display_name_fails_at_trim_end(
                &at,
                &c.display_name(),
                &f.message.trim_end_matches('.'),
            )
            .to_string(),
        )
    })
}

impl AppState {
    /// `assembly.arguments` `{component, at}` opens a component's popover
    /// (`{close: true}` closes it); with no component, the one selected.
    pub(crate) fn component_arguments(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        if args.get("close").and_then(Value::as_bool) == Some(true) {
            self.component_args = None;
            return Ok(());
        }
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let component = match args.get("component").and_then(Value::as_str) {
            Some(n) => ObjectName::from(n),
            None => crate::assembly_state::selected_components(d)
                .into_iter()
                .next()
                .ok_or(cad_words::Text::from(
                    words::SELECT_A_COMPONENT_OF_AN_ALGORITHMIC,
                ))?,
        };
        if set_of(d, &component).is_none() {
            return Err(words::ITS_PART_HAS_NO_ARGUMENTS_ONLY.into());
        }
        let at = args
            .get("at")
            .and_then(Value::as_array)
            .and_then(|a| Some((a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32)))
            .unwrap_or((320., 160.));
        if let Some(d) = self.active_mut() {
            d.pane.argument_error = None;
        }
        self.component_args = Some(ComponentArgs {
            doc: self.active().map(|d| d.id).unwrap_or_default(),
            component,
            at,
            refused: None,
        });
        Ok(())
    }

    /// The popover's component and its set, or why an argument cannot be
    /// changed now.
    fn argued_component(&self, component: &ObjectName) -> Result<(DocId, SetUse), cad_words::Text> {
        let d = self.active().ok_or(words::OPEN_AN_ASSEMBLY_FIRST)?;
        let set = set_of(d, component).ok_or(words::ITS_PART_HAS_NO_ARGUMENTS)?;
        Ok((d.id, set.clone()))
    }

    /// `assembly.edit_argument` `{component, name}`: its field opened.
    pub(crate) fn edit_component_argument(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let (component, name) = component_and_name(args)?;
        let (_, set) = self.argued_component(&component)?;
        let units = self.active().map(|d| d.units).unwrap_or_default();
        let row = rows_of(&set.declared, &set.values, units)
            .into_iter()
            .find(|r| r.name == name)
            .ok_or_else(|| words::its_part_has_no_argument_name(&name))?;
        if row.control != Control::Field {
            return Err(words::label_is_picked_not_typed(&row.label));
        }
        let decl = set.declared.iter().find(|d| d.name == name);
        let number = decl.is_some_and(|d| d.kind.numeric());
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let vars = d.state.variables();
        // one that follows a variable opens on its expression, unless the
        // variable varies by configuration: the table alone sets those
        let text = match (expression_of(d, &component, &name), decl) {
            (Some(e), _) if crate::value_field::locked(&e, vars) => {
                let why = crate::value_field::refused_note(&e, vars);
                if let Some(open) = self.component_args.as_mut() {
                    open.refused = Some(name);
                }
                return Err(why.into());
            }
            (Some(e), Some(decl)) => {
                units.typed(&e, kind_of(decl.kind), &cad_core::units::Vars(vars))
            }
            (_, decl) => decl
                .map(|d| field_text(d, &row.value, units))
                .unwrap_or_default(),
        };
        if let Some(open) = self.component_args.as_mut() {
            open.refused = None;
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        d.pane.argument_error = None;
        d.begin_typing_as(PartField::ComponentArgument(component, name), text, number);
        Ok(())
    }

    /// What was typed into a component's argument: refused, the field stays
    /// open saying why; the value it has, nothing sent; else the new set.
    pub(crate) fn commit_component_argument(
        &mut self,
        component: ObjectName,
        name: String,
        text: String,
    ) -> Result<(), cad_words::Text> {
        let (doc, set) = self.argued_component(&component)?;
        let units = self.active().map(|d| d.units).unwrap_or_default();
        let Some(decl) = set.declared.iter().find(|d| d.name == name).cloned() else {
            return Ok(());
        };
        let now = set
            .values
            .get(&name)
            .cloned()
            .unwrap_or(decl.default.clone());
        let mut expressions = self
            .active()
            .map(|d| expressions_of(d, &component))
            .unwrap_or_default();
        // an expression of the assembly's variables: bound, the engine
        // working it out
        if decl.kind.numeric() {
            let vars = self
                .active()
                .map(|d| d.state.variables().to_vec())
                .unwrap_or_default();
            let scope = cad_core::units::Vars(&vars);
            if let Ok(crate::value_field::Typed::Bound { expression, value }) =
                crate::value_field::read(&text, kind_of(decl.kind), units, &scope)
            {
                if expressions.get(&name) == Some(&expression) {
                    return Ok(());
                }
                expressions.insert(name.clone(), expression);
                let v = serde_json::Value::from(value);
                let values = values_of(&set.declared, &set.values, Some(&name), Some(&v));
                self.send_component_arguments(doc, component, values, expressions);
                return Ok(());
            }
        }
        let unbound = expressions.remove(&name).is_some();
        match read(&decl, &text, units) {
            Err(why) => {
                let d = self
                    .active_mut()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                let target = PartField::ComponentArgument(component, name);
                d.begin_typing_as(target, text, decl.kind.numeric());
                if let Some(t) = d.pane.typing.as_mut() {
                    t.buf.click(t.buf.text.len(), 1, false);
                }
                d.pane.argument_error = Some(why.clone().into());
                Err(why.into())
            }
            Ok(v) if same(&now, &v) && !unbound => Ok(()),
            Ok(v) => {
                let values = values_of(&set.declared, &set.values, Some(&name), Some(&v));
                self.send_component_arguments(doc, component, values, expressions);
                Ok(())
            }
        }
    }

    /// `assembly.set_argument` `{component, name, value}`: a switch, a
    /// segment or a menu's choice.
    pub(crate) fn set_component_argument(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let (component, name) = component_and_name(args)?;
        let value = args.get("value").ok_or(cad_words::Text::from(
            words::ASSEMBLY_SET_ARGUMENT_NEEDS_A_VALUE,
        ))?;
        let (doc, set) = self.argued_component(&component)?;
        let decl = set
            .declared
            .iter()
            .find(|d| d.name == name)
            .ok_or_else(|| words::its_part_has_no_argument_name(&name))?;
        let v = decl.regular(value)?;
        let values = values_of(&set.declared, &set.values, Some(&name), Some(&v));
        if values == values_of(&set.declared, &set.values, None, None) {
            return Ok(());
        }
        let expressions = self
            .active()
            .map(|d| expressions_of(d, &component))
            .unwrap_or_default();
        self.send_component_arguments(doc, component, values, expressions);
        Ok(())
    }

    /// `assembly.unlink_argument` `{component, name}`: an argument that
    /// follows a variable keeps what it comes to and follows nothing.
    pub(crate) fn unlink_component_argument(
        &mut self,
        args: &Value,
    ) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let (component, name) = component_and_name(args)?;
        let (doc, set) = self.argued_component(&component)?;
        let mut expressions = self
            .active()
            .map(|d| expressions_of(d, &component))
            .unwrap_or_default();
        if expressions.remove(&name).is_none() {
            return Ok(());
        }
        if let Some(open) = self.component_args.as_mut() {
            open.refused = None;
        }
        let values = values_of(&set.declared, &set.values, None, None);
        self.send_component_arguments(doc, component, values, expressions);
        Ok(())
    }

    /// `configuration.vary_argument` `{component, name}`: Vary by
    /// Configuration on a component's argument, as on a
    /// component pattern's value: the variable it follows, or one made from
    /// it and named after the argument, varies, and the table opens at it.
    pub(crate) fn vary_component_argument(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let (component, name) = component_and_name(args)?;
        let (doc, set) = self.argued_component(&component)?;
        if !self.kernel_configurations {
            return Err(words::THIS_ENGINE_KEEPS_NO_CONFIGURATIONS.into());
        }
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why);
        }
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let decl = set
            .declared
            .iter()
            .find(|x| x.name == name)
            .ok_or_else(|| words::its_part_has_no_argument_name(&name))?;
        if !decl.kind.numeric() {
            return Err(words::label_is_not_a_number_so(&decl.label));
        }
        let vars = d.state.variables();
        let follows = expression_of(d, &component, &name)
            .as_deref()
            .and_then(crate::value_field::follows);
        let (variable, made) = match follows {
            Some(v) => {
                if vars.iter().any(|x| x.name == v && x.varies) {
                    return self.show_variable(v);
                }
                (v, None)
            }
            None => {
                let base = cad_core::expr::name_problem(&name)
                    .is_none()
                    .then(|| name.clone())
                    .unwrap_or_else(|| "argument".to_owned());
                let taken = |n: &str| {
                    vars.iter().any(|v| v.name == n) || cad_core::expr::name_problem(n).is_some()
                };
                let variable = std::iter::once(base.clone())
                    .chain((2..).map(|k| format!("{base}{k}")))
                    .find(|n| !taken(n))
                    .unwrap_or(base);
                let value = set
                    .values
                    .get(&name)
                    .and_then(Value::as_f64)
                    .or_else(|| decl.default.as_f64())
                    .unwrap_or(0.0);
                let kind = kind_of(decl.kind);
                let q = kind.into();
                let text = match (kind, d.units == cad_core::units::Units::MM) {
                    (cad_core::expr::Kind::Length, false) => {
                        format!("{}{}", d.units.field(value, q), d.units.suffix(q))
                    }
                    _ => d.units.field(value, q),
                };
                (variable, Some(text))
            }
        };
        if let Some(text) = made {
            self.add_variable_for(doc, &variable, text);
            let mut expressions = self
                .active()
                .map(|d| expressions_of(d, &component))
                .unwrap_or_default();
            expressions.insert(name.clone(), format!("={variable}"));
            let values = values_of(&set.declared, &set.values, None, None);
            self.send_component_arguments(doc, component, values, expressions);
        }
        self.vary_variable_for(doc, &variable);
        if let Some(d) = self.active_mut() {
            d.pane.variable_selected = Some(variable.clone());
        }
        if let Some(open) = self.component_args.as_mut() {
            open.refused = None;
        }
        self.open_configuration_table(Some(variable));
        Ok(())
    }

    /// A right-click on a component's argument field in its popover: what it
    /// offers.
    pub fn open_component_argument_menu(
        &mut self,
        component: &ObjectName,
        name: &str,
        at: (f32, f32),
    ) {
        let Some(d) = self.active() else { return };
        let entries = crate::menus::component_argument(d, component, name);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// `assembly.reset_arguments` `{component}`: its script's defaults.
    pub(crate) fn reset_component_arguments(
        &mut self,
        args: &Value,
    ) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let component = args
            .get("component")
            .and_then(Value::as_str)
            .map(ObjectName::from)
            .ok_or(cad_words::Text::from(
                words::ASSEMBLY_RESET_ARGUMENTS_NEEDS_A_COMPONENT,
            ))?;
        let (doc, set) = self.argued_component(&component)?;
        let bound = self
            .active()
            .is_some_and(|d| !expressions_of(d, &component).is_empty());
        if values_of(&set.declared, &set.values, None, None).is_empty() && !bound {
            return Ok(());
        }
        // its defaults follow nothing
        self.send_component_arguments(doc, component, BTreeMap::new(), BTreeMap::new());
        Ok(())
    }

    /// The component `component` of `doc` takes `values`, one step of the
    /// assembly's Undo; a part open in an engine of its own then sends each
    /// set now used, unsaved edits and all.
    fn send_component_arguments(
        &mut self,
        doc: DocId,
        component: ObjectName,
        values: BTreeMap<String, Value>,
        expressions: BTreeMap<String, String>,
    ) {
        if let Some(d) = self.doc_mut(doc) {
            d.pane.argument_error = None;
        }
        let p = pa::SetArgumentsParams {
            doc,
            components: vec![component],
            arguments: values,
            expressions,
        };
        self.worker
            .submit_as(Task::named(words::REBUILDING.text()), move |k| match block(
                k.assembly_set_arguments(p),
            ) {
                Ok(tree) => KernelReply::Tree { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::SET_ARGUMENTS.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            });
        self.take_open_parts(doc);
    }

    /// A specified argument of many choices clicked in the popover: its menu
    /// under the pointer, the one in the set ticked.
    pub fn open_component_choices(&mut self, component: &ObjectName, name: &str, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        let Some(set) = set_of(d, component) else {
            return;
        };
        let Some(row) = rows_of(&set.declared, &set.values, d.units)
            .into_iter()
            .find(|r| r.name == name)
        else {
            return;
        };
        let entries: Vec<crate::menus::MenuEntry> = row
            .choices
            .iter()
            .map(|(v, label)| {
                crate::menus::MenuItem::new(
                    label,
                    "circle",
                    "assembly.set_argument",
                    json!({ "component": component.0, "name": name, "value": v }),
                )
                .no_keys()
                .checked(same(v, &row.value))
                .into()
            })
            .collect();
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }
}

/// The expression the argument `name` of the component `c` follows, if it
/// follows one.
pub fn expression_of(d: &OpenDocument, c: &ObjectName, name: &str) -> Option<String> {
    d.state
        .assembly
        .as_ref()?
        .component(c)?
        .argument_expressions
        .get(name)
        .cloned()
}

/// Every expression the component `c`'s arguments follow, by argument.
fn expressions_of(d: &OpenDocument, c: &ObjectName) -> BTreeMap<String, String> {
    d.state
        .assembly
        .as_ref()
        .and_then(|a| a.component(c))
        .map(|x| x.argument_expressions.clone())
        .unwrap_or_default()
}

/// What an expression of an argument of `kind` is read as.
pub fn kind_of(kind: cad_core::algo::ArgKind) -> cad_core::expr::Kind {
    use cad_core::algo::ArgKind;
    match kind {
        ArgKind::Length => cad_core::expr::Kind::Length,
        ArgKind::Angle => cad_core::expr::Kind::Angle,
        _ => cad_core::expr::Kind::Number,
    }
}

/// A command's `{component, name}`.
fn component_and_name(args: &Value) -> Result<(ObjectName, String), cad_words::Text> {
    let component = args
        .get("component")
        .and_then(Value::as_str)
        .ok_or(words::WHICH_COMPONENT)?;
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .ok_or(words::WHICH_ARGUMENT)?;
    Ok((ObjectName::from(component), name.to_owned()))
}
