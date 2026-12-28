//! The part's variables in the app, without GPUI: the
//! Variables tab's rows, typing a name, a value or a comment into them,
//! and the commands that make, change, rename and delete a variable. The
//! part keeps them (`variable.*`, each one undo step); what is checked
//! here first (names, expressions, uses of themselves) is checked again by
//! the engine, so a refusal shows in place, under the field, before
//! anything is sent. Drawings of the part read its variables as `{{name}}`
//! (`sync_part_names`). View: `variables_panel.rs`.
//!
//! The values typed anywhere are `cad_core::expr`'s: `=width/2` binds
//! a field to `width`; `ValueField` (value_field.rs) is the one control
//! every numeric field types into.

use crate::app_state::{AppState, KernelReply, OpenDocument, block, human_text};
use crate::feature_tree::PartTab;
use crate::part_state::PartField;
use cad_core::document::Variable;
use cad_core::expr::{self, Kind};
use cad_core::units::Vars;
use cad_drawing::model::PartName;
use cad_drawing::vars::Value as TextValue;
use cad_protocol::methods::variable::{DeleteParams, RenameParams, SetParams};
use cad_words::ui::part_variables as words;
use serde_json::Value;

/// One row of the Variables tab, as it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct VariableRow {
    pub name: String,
    /// What the user typed.
    pub expression: String,
    /// It names other variables (it follows them).
    pub bound: bool,
    /// Its value with its unit (`20 mm`), or why it has none.
    pub value: String,
    pub error: Option<cad_words::Text>,
    pub comment: String,
    pub used_by: Vec<String>,
    pub kind: Kind,
    pub selected: bool,
    /// It has a value per configuration: this row shows
    /// the one in the configuration showing, and is changed in the table.
    pub varies: bool,
}

/// The variables of a part as rows.
pub fn rows(d: &OpenDocument) -> Vec<VariableRow> {
    let vars = d.state.variables();
    let source = |n: &str| {
        vars.iter()
            .find(|v| v.name == n)
            .map(|v| v.expression.clone())
    };
    vars.iter()
        .map(|v| {
            let kind = expr::kind_of_variable(&v.name, &source);
            VariableRow {
                name: v.name.clone(),
                // as typed in the part's units, kept in millimetres
                expression: d.units.typed_variable(&v.expression, &Vars(vars)),
                bound: expr::parse(&v.expression).is_ok_and(|e| e.is_bound()),
                value: match &v.error {
                    Some(_) => "—".into(),
                    None => d.units.show(v.value, kind.into()).to_string(),
                },
                error: v.error.clone(),
                comment: v.comment.clone(),
                used_by: v.used_by.clone(),
                kind,
                selected: d.pane.variable_selected.as_deref() == Some(v.name.as_str()),
                varies: v.varies,
            }
        })
        .collect()
}

/// The part's variables' values by name, as expressions look them up.
pub fn lookup(vars: &[Variable]) -> impl Fn(&str) -> Option<f64> + '_ {
    move |n: &str| {
        vars.iter()
            .find(|v| v.name == n && v.error.is_none())
            .map(|v| v.value)
    }
}

/// A new variable's name nobody has: `var1`, `var2`, ...
pub fn free_name(vars: &[Variable]) -> String {
    (1..)
        .map(|k| format!("var{k}"))
        .find(|n| !vars.iter().any(|v| &v.name == n))
        .unwrap_or_else(|| "var".into())
}

/// Why `text` cannot be `name`'s value among `vars`, if it cannot: it
/// does not read, names something that is not a variable, or uses `name`
/// itself, even through others.
pub fn value_problem(vars: &[Variable], name: &str, text: &str) -> Option<cad_words::Text> {
    if let Err(e) = expr::parse(text) {
        return Some(e.text());
    }
    let mut with: Vec<Variable> = vars.to_vec();
    match with.iter_mut().find(|v| v.name == name) {
        Some(v) => v.expression = text.to_owned(),
        None => with.push(Variable {
            name: name.to_owned(),
            expression: text.to_owned(),
            ..Default::default()
        }),
    }
    let source = |n: &str| {
        with.iter()
            .find(|v| v.name == n)
            .map(|v| v.expression.clone())
    };
    match expr::eval_variable(name, &source) {
        Ok(_) => None,
        Err(expr::ExprError::Cycle(_)) => Some(words::name_cannot_use_itself_even_through(&name)),
        Err(e) => Some(e.text()),
    }
}

/// Why `name` cannot be a new name among `vars` (`old`: the variable
/// being renamed), if it cannot.
pub fn name_problem(vars: &[Variable], name: &str, old: Option<&str>) -> Option<cad_words::Text> {
    if old == Some(name) {
        return None;
    }
    if let Some(why) = expr::name_problem(name) {
        return Some(why);
    }
    vars.iter()
        .any(|v| v.name == name)
        .then(|| words::name_is_taken_by_another_variable(&name))
}

/// Why the variables cannot change now, if they cannot: a sketch or a
/// feature being edited is one undo step of its own, one transaction of
/// the engine's that Discard takes back whole (and the engine's do not
/// nest), so variables change outside it. The + greys with this, and a
/// typed name or value waits in its field saying it.
pub fn variables_wait(d: &OpenDocument) -> Option<cad_words::Msg> {
    // a template's sketch stays open, its variables made beside it
    let sketching = d.session().is_some() && !d.state.template;
    (sketching || d.feature_tool.is_some()).then_some(crate::app_state::FINISH_FIRST)
}

fn busy(d: &OpenDocument) -> Result<(), cad_words::Text> {
    match variables_wait(d) {
        Some(why) => Err(why.into()),
        None => Ok(()),
    }
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

impl AppState {
    /// The Variables tab's commands; `None` for anything else.
    pub(crate) fn variable_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            "variable.show" => {
                let d = self.active_mut()?;
                d.left_tab = PartTab::Variables;
                Ok(())
            }
            // a new row, its name typed first (Tab goes on to its value)
            "variable.new" => {
                self.commit_part_typing();
                let d = self.active_mut()?;
                d.left_tab = PartTab::Variables;
                if let Err(why) = busy(d) {
                    return Some(Err(why));
                }
                let name = free_name(d.state.variables());
                d.pane.variable_error = None;
                d.begin_typing(PartField::NewVariable(None), name);
                Ok(())
            }
            "variable.select" => {
                let d = self.active_mut()?;
                d.pane.variable_selected = str_arg(args, "name")
                    .filter(|n| d.state.variables().iter().any(|v| v.name == *n))
                    .map(str::to_owned);
                Ok(())
            }
            // {"name", "field": "name" | "value" | "comment"}: typing starts
            "variable.edit" => self.variable_edit(args),
            // {"name", "expression"?, "comment"?}
            "variable.set" => {
                let name = str_arg(args, "name").unwrap_or_default().to_owned();
                let expression = str_arg(args, "expression").map(str::to_owned);
                let comment = str_arg(args, "comment").map(str::to_owned);
                self.set_variable(name, expression, comment)
            }
            // {"from", "to"}
            "variable.rename" => {
                let from = str_arg(args, "from").unwrap_or_default().to_owned();
                let to = str_arg(args, "to").unwrap_or_default().trim().to_owned();
                self.rename_variable(from, to)
            }
            // {"name"?}: the selected one without
            "variable.delete" => {
                let d = self.active()?;
                let name = match str_arg(args, "name") {
                    Some(n) => n.to_owned(),
                    None => match d.pane.variable_selected.clone() {
                        Some(n) => n,
                        None => return Some(Err(words::SELECT_A_VARIABLE_TO_DELETE.into())),
                    },
                };
                self.delete_variable(name)
            }
            // ⌫ in the Variables tab: the selected variable
            "edit.delete"
                if self.active().is_some_and(|d| {
                    d.left_tab == PartTab::Variables
                        && d.pane.variable_selected.is_some()
                        && d.selection.is_empty()
                        && d.session().is_none()
                }) =>
            {
                let name = self.active()?.pane.variable_selected.clone()?;
                self.delete_variable(name)
            }
            _ => return None,
        };
        Some(r)
    }

    /// A variable's row right-clicked: selected, and its menu
    /// (`menus::variable_row`).
    pub fn open_variable_menu(&mut self, name: &str, at: (f32, f32)) {
        self.commit_part_typing();
        let Some(d) = self.active() else { return };
        let mut users = vec![];
        if let Some(v) = d.state.variables().iter().find(|v| v.name == name) {
            users.extend(v.used_by.iter().cloned());
            users.extend(self.drawing_uses(d.id, name, &v.former));
        }
        let entries = crate::menus::variable_row(d, name, &users);
        if let Some(d) = self.active_mut() {
            d.pane.variable_selected = Some(name.to_owned());
        }
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    fn variable_edit(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let name = str_arg(args, "name")
            .ok_or(cad_words::Text::from(words::WHICH_VARIABLE))?
            .to_owned();
        let v = d
            .state
            .variables()
            .iter()
            .find(|v| v.name == name)
            .cloned()
            .ok_or_else(|| words::no_variable_is_called_name(&name))?;
        busy(d)?;
        // one that varies is changed in the table alone
        if v.varies && !matches!(str_arg(args, "field"), Some("name" | "comment")) {
            if let Some(d) = self.active_mut() {
                d.pane.variable_selected = Some(name.clone());
            }
            self.open_configuration_table(Some(name));
            return Ok(());
        }
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let (field, text) = match str_arg(args, "field") {
            Some("name") => (PartField::VariableName(name.clone()), v.name.clone()),
            Some("comment") => (PartField::VariableComment(name.clone()), v.comment.clone()),
            // as typed in the part's units
            _ => (
                PartField::VariableValue(name.clone()),
                d.units
                    .typed_variable(&v.expression, &Vars(d.state.variables())),
            ),
        };
        if d.pane.typing.as_ref().is_some_and(|t| t.target != field) {
            self.commit_part_typing();
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.left_tab = PartTab::Variables;
        d.pane.variable_selected = Some(name);
        d.pane.variable_error = None;
        d.begin_typing(field, text);
        Ok(())
    }

    /// Keeps what was typed into a variable's field (`commit_part_typing`
    /// hands these over). A refusal keeps the field open with the text and
    /// says why under it, whatever refused it: the name, the value, a
    /// sketch or a tool open, the PDM (a refusal was
    /// dropped, and the row with it); `next`: Tab or Enter moved on (a new
    /// variable's name goes on to its value).
    pub(crate) fn commit_variable_field(&mut self, target: PartField, text: String, next: bool) {
        let Some(d) = self.active_mut() else {
            return;
        };
        let vars = d.state.variables().to_vec();
        let waits = busy(d).err();
        let refuse = |s: &mut Self, target: PartField, text: String, why: cad_words::Text| {
            if let Some(d) = s.active_mut() {
                d.begin_typing(target, text);
                if let Some(t) = d.pane.typing.as_mut() {
                    t.buf.click(t.buf.text.len(), 1, false);
                }
                d.pane.variable_error = Some(why);
            }
        };
        match target {
            PartField::NewVariable(None) => {
                let name = text.trim().to_owned();
                if name.is_empty() {
                    return;
                }
                if let Some(why) = name_problem(&vars, &name, None).or(waits.into()) {
                    return refuse(self, PartField::NewVariable(None), name, why);
                }
                if next {
                    // its value next, in the same row
                    if let Some(d) = self.active_mut() {
                        d.begin_typing(PartField::NewVariable(Some(name)), "0".into());
                    }
                } else if let Err(why) = self.set_variable(name.clone(), Some("0".into()), None) {
                    // clicked away with a name: it is made, 0 until typed
                    refuse(self, PartField::NewVariable(None), name, why);
                }
            }
            PartField::NewVariable(Some(name)) => {
                let text = if text.trim().is_empty() {
                    "0".to_owned()
                } else {
                    text.trim().to_owned()
                };
                if let Some(why) = value_problem(&vars, &name, &text) {
                    return refuse(self, PartField::NewVariable(Some(name)), text, why);
                }
                match self.set_variable(name.clone(), Some(text.clone()), None) {
                    Ok(()) => {
                        if let Some(d) = self.active_mut() {
                            d.pane.variable_selected = Some(name);
                        }
                    }
                    Err(why) => refuse(self, PartField::NewVariable(Some(name)), text, why),
                }
            }
            PartField::VariableName(old) => {
                let new = text.trim().to_owned();
                if new.is_empty() || new == old {
                    return;
                }
                if let Some(why) = name_problem(&vars, &new, Some(&old)) {
                    return refuse(self, PartField::VariableName(old), new, why);
                }
                if let Err(why) = self.rename_variable(old.clone(), new.clone()) {
                    refuse(self, PartField::VariableName(old), new, why);
                }
            }
            PartField::VariableValue(name) => {
                let text = text.trim().to_owned();
                let units = self.units();
                let same = vars.iter().any(|v| {
                    v.name == name && units.typed_variable(&v.expression, &Vars(&vars)) == text
                });
                if text.is_empty() || same {
                    return;
                }
                if let Some(why) = value_problem(&vars, &name, &text) {
                    return refuse(self, PartField::VariableValue(name), text, why);
                }
                if let Err(why) = self.set_variable(name.clone(), Some(text.clone()), None) {
                    refuse(self, PartField::VariableValue(name), text, why);
                }
            }
            PartField::VariableComment(name) => {
                let text = text.trim().to_owned();
                let same = vars.iter().any(|v| v.name == name && v.comment == text);
                if !same && let Err(why) = self.set_variable(name.clone(), None, Some(text.clone()))
                {
                    refuse(self, PartField::VariableComment(name), text, why);
                }
            }
            _ => {}
        }
    }

    fn set_variable(
        &mut self,
        name: String,
        expression: Option<String>,
        comment: Option<String>,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        // a part's or an assembly's
        if d.state.part.is_none() && d.state.assembly.is_none() {
            return Err(words::VARIABLES_BELONG_TO_A_PART_OR.into());
        }
        busy(d)?;
        let doc = d.id;
        // a part the PDM holds read-only here: a typed value committed by
        // a click passes no command gate
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why);
        }
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let vars = d.state.variables();
        let exists = vars.iter().any(|v| v.name == name);
        if !exists && let Some(why) = name_problem(vars, &name, None) {
            return Err(why);
        }
        if let Some(text) = &expression
            && let Some(why) = value_problem(vars, &name, text)
        {
            return Err(why);
        }
        if !exists && expression.is_none() {
            return Err(words::name_needs_a_value(&name));
        }
        // kept in millimetres whatever the part's units
        let expression = expression.map(|t| d.units.keep_variable(&t, &Vars(vars)));
        let what = if exists {
            words::EDIT_VARIABLE
        } else {
            words::ADD_VARIABLE
        };
        let params = SetParams {
            doc,
            name,
            expression,
            comment,
        };
        // the part builds again with the new values, and shows them: what
        // is bound to the variable changed shape (the view
        // kept the old shapes before)
        self.worker.submit_as(
            crate::busy::Task::named(words::REBUILDING.text()),
            move |k| match block(k.variable_set(params)) {
                Ok(tree) => KernelReply::Tree { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: what.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            },
        );
        self.template_sketch_again(doc);
        Ok(())
    }

    /// A template's sketch, open beside its variables, read again after one
    /// changed or was renamed: a dimension may follow it.
    /// On the same lane, after the change.
    fn template_sketch_again(&mut self, doc: cad_core::ids::DocId) {
        let Some(sketch) = self
            .doc(doc)
            .filter(|d| d.state.template)
            .and_then(|d| d.session())
            .and_then(|s| s.sketch.clone())
        else {
            return;
        };
        self.worker
            .submit_as(crate::busy::Task::Background, move |k| {
                match block(k.sketch_get(doc, &sketch)) {
                    Ok(g) => KernelReply::SketchMoved {
                        doc,
                        state: g.state,
                    },
                    Err(e) => KernelReply::Failed {
                        doc: Some(doc),
                        what: words::THE_TEMPLATES_SKETCH.into(),
                        message: human_text(&e),
                        leave_sketch: false,
                    },
                }
            });
    }

    fn rename_variable(&mut self, from: String, to: String) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        busy(d)?;
        let doc = d.id;
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why);
        }
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let vars = d.state.variables();
        if !vars.iter().any(|v| v.name == from) {
            return Err(words::no_variable_is_called_from(&from));
        }
        if let Some(why) = name_problem(vars, &to, Some(&from)) {
            return Err(why);
        }
        // drawings of the part open say `{{to}}` where they said `{{from}}`
        // or a name it had before; one closed reads it by those still
        // (`Variable::former`)
        let mut names = vec![from.clone()];
        if let Some(v) = vars.iter().find(|v| v.name == from) {
            names.extend(v.former.iter().cloned());
        }
        self.rename_in_drawings(doc, &names, &to);
        if let Some(d) = self.active_mut()
            && d.pane.variable_selected.as_deref() == Some(from.as_str())
        {
            d.pane.variable_selected = Some(to.clone());
        }
        let params = RenameParams { doc, from, to };
        // the part builds again with the new values
        self.worker.submit_as(
            crate::busy::Task::named(words::REBUILDING.text()),
            move |k| match block(k.variable_rename(params)) {
                Ok(tree) => KernelReply::PartChanged { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::RENAME_VARIABLE.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            },
        );
        self.template_sketch_again(doc);
        Ok(())
    }

    fn delete_variable(&mut self, name: String) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        busy(d)?;
        let doc = d.id;
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why);
        }
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let v = d
            .state
            .variables()
            .iter()
            .find(|v| v.name == name)
            .ok_or_else(|| words::no_variable_is_called_name(&name))?;
        let mut users = v.used_by.clone();
        users.extend(self.drawing_uses(d.id, &name, &v.former));
        if !users.is_empty() {
            return Err(words::name_is_used_by_users_change(&name, &list(&users)));
        }
        if let Some(d) = self.active_mut() {
            d.pane.variable_selected = None;
        }
        let params = DeleteParams { doc, name };
        // the part builds again with the new values
        self.worker.submit_as(
            crate::busy::Task::named(words::REBUILDING.text()),
            move |k| match block(k.variable_delete(params)) {
                Ok(tree) => KernelReply::PartChanged { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::DELETE_VARIABLE.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            },
        );
        Ok(())
    }

    /// Drawings of part `doc` open whose text names `name`, or a name it
    /// had before (`former`), by their names.
    fn drawing_uses(
        &self,
        doc: cad_core::ids::DocId,
        name: &str,
        former: &[String],
    ) -> Vec<String> {
        self.drawings
            .iter()
            .filter(|e| e.models.values().any(|m| m.doc == doc))
            .filter(|e| {
                std::iter::once(name)
                    .chain(former.iter().map(String::as_str))
                    .any(|n| crate::drawing_edit::uses_of(&e.drawing, n) > 0)
            })
            .map(|e| e.drawing.name.clone())
            .collect()
    }

    /// Drawings of part `doc` open say `{{to}}` where they said one of
    /// `from` (one step of each drawing's undo).
    fn rename_in_drawings(&mut self, doc: cad_core::ids::DocId, from: &[String], to: &str) {
        for e in self
            .drawings
            .iter_mut()
            .filter(|e| e.models.values().any(|m| m.doc == doc))
        {
            let used: Vec<String> = from
                .iter()
                .filter(|n| crate::drawing_edit::uses_of(&e.drawing, n) > 0)
                .cloned()
                .collect();
            if !used.is_empty() {
                let to = to.to_owned();
                e.change(words::RENAME_VARIABLE.text(), move |d| {
                    for from in &used {
                        rename_in_drawing(d, from, &to);
                    }
                });
            }
        }
    }

    /// Every typed value of each part (its sketch's, its feature tool's)
    /// reads the part's variables as they are now, in the part's units.
    pub(crate) fn sync_variables(&mut self) {
        for d in &mut self.documents {
            let vars = d.state.variables();
            if let Some(t) = d.feature_tool.as_mut() {
                if t.variables != vars {
                    t.variables = vars.to_vec();
                }
                t.units = d.units;
            }
            let panes = d.pane_sketches.iter_mut().map(|p| &mut p.editor);
            for e in d.editor.iter_mut().chain(panes) {
                if e.variables != vars {
                    e.variables = vars.to_vec();
                }
                e.units = d.units;
            }
        }
        for i in 0..self.extensions.tabs.len() {
            let units = self.units_of(self.extensions.tabs[i].part);
            self.extensions.tabs[i].units = units;
        }
    }

    /// Each drawing's link to a part reads the part's variables and what
    /// it knows of itself (`{{width}}`, `{{material}}`), kept current with
    /// the open part.
    pub(crate) fn sync_part_names(&mut self) {
        // only the parts drawings show: their masses are weighed here
        let shown: std::collections::BTreeSet<cad_core::ids::DocId> = self
            .drawings
            .iter()
            .flat_map(|e| e.models.values().map(|m| m.doc))
            .collect();
        type Listed = Vec<cad_core::document::Configuration>;
        type Props = Vec<cad_core::properties::PropertyState>;
        type Weighed = Option<(f64, cad_core::units::Units)>;
        let names: Vec<(cad_core::ids::DocId, Vec<PartName>, Listed, Props, Weighed)> = self
            .documents
            .iter()
            .filter(|d| shown.contains(&d.id))
            .map(|d| {
                (
                    d.id,
                    drawing_names(d),
                    // a part's or an assembly's own: a view shows one of
                    // them
                    d.configurations().to_vec(),
                    d.properties().to_vec(),
                    weighed(d).map(|kg| (kg, d.units)),
                )
            })
            .collect();
        for e in &mut self.drawings {
            let docs: Vec<(cad_drawing::model::ModelId, cad_core::ids::DocId)> =
                e.models.iter().map(|(id, m)| (*id, m.doc)).collect();
            for (model, doc) in docs {
                let Some((_, wanted, listed, props, weighed)) =
                    names.iter().find(|(d, ..)| *d == doc)
                else {
                    continue;
                };
                let Some(link) = e.drawing.models.iter_mut().find(|l| l.id == model) else {
                    continue;
                };
                // the part's configurations, and the name of the one its
                // views show as the part now has it
                let configurations: Vec<cad_core::assembly::PartConfiguration> = listed
                    .iter()
                    .map(|c| cad_core::assembly::PartConfiguration {
                        id: c.id,
                        name: c.name.clone(),
                        default: c.default,
                        status: c.status,
                        // a drawing's views need none of it
                        part_number: None,
                        numbers: Default::default(),
                        display_only: c.display_only,
                    })
                    .collect();
                let mut changed = false;
                if link.configurations != configurations {
                    link.configurations = configurations;
                    changed = true;
                }
                if let Some(id) = link.configuration
                    && let Some(c) = listed.iter().find(|c| c.id == id)
                    && link.configuration_name.as_deref() != Some(c.name.as_str())
                {
                    link.configuration_name = Some(c.name.clone());
                }
                // what the properties come to in the configuration its views
                // show, over the one the part is showing
                let used = link
                    .configuration
                    .and_then(|id| listed.iter().find(|c| c.id == id))
                    .or_else(|| listed.iter().find(|c| c.default));
                let mut wanted = wanted.clone();
                if let Some(c) = used.filter(|c| !c.showing) {
                    configuration_names(&mut wanted, c, props);
                }
                // its mass in the drawing's own unit, where it has one
                if let (Some((kg, units)), Some(mass)) = (weighed, e.drawing.settings.mass)
                    && let Some(n) = wanted.iter_mut().rev().find(|n| n.name == "mass")
                {
                    let units = cad_core::units::Units {
                        mass: Some(mass),
                        ..*units
                    };
                    n.value = TextValue::Text(units.show_mass(*kg).kept().to_owned());
                }
                if link.part_names != wanted {
                    link.part_names = wanted;
                    changed = true;
                }
                if changed {
                    e.relayout();
                }
            }
        }
        // and drawings of assemblies their components
        self.sync_assembly_models();
    }
}

/// What a part tells its drawings' text: each variable, by the names it
/// had before a rename too (a drawing closed through it says those), and its material when its bodies agree on one.
pub fn part_names(d: &OpenDocument) -> Vec<PartName> {
    let vars = d.state.variables();
    let mut out: Vec<PartName> = vars
        .iter()
        .filter(|v| v.error.is_none())
        .map(|v| PartName {
            name: v.name.clone(),
            value: TextValue::Number(v.value),
            description: if v.comment.is_empty() {
                words::PART_VARIABLE.text().into()
            } else {
                v.comment.clone()
            },
            former: false,
        })
        .collect();
    for v in vars.iter().filter(|v| v.error.is_none()) {
        for old in &v.former {
            if !vars.iter().any(|o| &o.name == old) {
                out.push(PartName {
                    name: old.clone(),
                    value: TextValue::Number(v.value),
                    description: words::now_name(&v.name).to_string(),
                    former: true,
                });
            }
        }
    }
    // each material once, as the bodies first have it: a part of two
    // says both (it said nothing unless they agreed)
    // by name (a body names its material by id)
    let mut materials: Vec<String> = Vec::new();
    for m in d
        .state
        .part
        .iter()
        .flat_map(|p| &p.bodies)
        .filter_map(|b| b.material.as_deref())
    {
        let m = d.look_name(cad_core::materials::LookKind::Material, m);
        if !materials.contains(&m) {
            materials.push(m);
        }
    }
    if !materials.is_empty() {
        out.push(PartName {
            name: "material".into(),
            value: TextValue::Text(materials.join(", ")),
            description: words::THE_PARTS_BODIES.text().into(),
            former: false,
        });
    }
    // its properties, each by its key, what it comes to
    // in the configuration showing: one not set is empty text, never a
    // problem; a key it had before a rename still reads it
    for p in d.properties() {
        let q = &p.property;
        out.push(PartName {
            name: q.key.clone(),
            value: TextValue::Text(p.shown.clone()),
            description: q.name.clone(),
            former: false,
        });
        for old in &q.former {
            out.push(PartName {
                name: old.clone(),
                value: TextValue::Text(p.shown.clone()),
                description: words::now_key(&q.key).to_string(),
                former: true,
            });
        }
    }
    out
}

/// `names` as configuration `c` has its properties (what each comes to
/// there, `Configuration::shown`), for a drawing whose views show it.
fn configuration_names(
    names: &mut [PartName],
    c: &cad_core::document::Configuration,
    props: &[cad_core::properties::PropertyState],
) {
    for p in props {
        let q = &p.property;
        // what it comes to there, as the engine says it for the first of a
        // list; past those (an empty map), its own as typed, else the part's
        let there = if c.shown.is_empty() {
            c.properties
                .get(&q.key)
                .cloned()
                .unwrap_or_else(|| p.shown.clone())
        } else {
            c.shown.get(&q.key).cloned().unwrap_or_default()
        };
        for n in names
            .iter_mut()
            .filter(|n| n.name == q.key || q.former.contains(&n.name))
        {
            n.value = TextValue::Text(there.clone());
        }
    }
}

/// What the part weighs, once weighed (`drawings_want_mass`).
fn weighed(d: &OpenDocument) -> Option<f64> {
    d.evaluate
        .mass
        .as_ref()
        .map(|r| crate::evaluate::whole_mass(d, r).mass)
        .filter(|kg| *kg > 0.0)
}

/// What a part tells a drawing's text (its title block's PART NO.,
/// MATERIAL and MASS among them): [`part_names`], its properties among
/// them, the part number and description too (the model's own now; the PDM reads them from it), and its mass as the
/// engine weighed it by its bodies' materials (`{{mass}}`, once weighed:
/// `drawings_want_mass`). A value typed for the part in the drawing's
/// Models tab wins over each.
pub fn drawing_names(d: &OpenDocument) -> Vec<PartName> {
    let mut out = part_names(d);
    if let Some(kg) = weighed(d) {
        out.push(PartName {
            name: "mass".into(),
            // kept by the drawing, which prints a point in every language
            value: TextValue::Text(d.units.show_mass(kg).kept().to_owned()),
            description: words::THE_PARTS_MASS_BY_ITS_BODIES.text().into(),
            former: false,
        });
    }
    out
}

/// Every `{{...}}` of a drawing's text naming `from` names `to` instead:
/// notes, dimension text, title block fields, the drawing's variables.
pub fn rename_in_drawing(d: &mut cad_drawing::model::Drawing, from: &str, to: &str) {
    use cad_drawing::model::AnnKind;
    for a in &mut d.annotations {
        match &mut a.kind {
            AnnKind::Note(n) => n.text = rename_in_text(&n.text, from, to),
            AnnKind::Dimension(dim) => dim.text = rename_in_text(&dim.text, from, to),
            _ => {}
        }
    }
    for s in &mut d.sheets {
        for v in s.fields.values_mut() {
            *v = rename_in_text(v, from, to);
        }
    }
    for v in &mut d.variables {
        v.value = rename_in_text(&v.value, from, to);
    }
}

/// `text` with `from` called `to` inside each `{{...}}` (the one rename,
/// shared with a model's text properties).
pub use cad_drawing::vars::rename_in_text;

fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => {
            words::join_and_last(&rest.join(cad_words::app::LIST_SEPARATOR.text()), &last)
                .to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(name: &str, expression: &str) -> Variable {
        Variable {
            name: name.into(),
            expression: expression.into(),
            ..Default::default()
        }
    }

    #[test]
    fn names_and_values_are_checked_before_they_are_sent() {
        let vars = vec![var("width", "40"), var("half", "=width/2")];
        assert_eq!(free_name(&vars), "var1");
        assert!(name_problem(&vars, "width", None).is_some(), "taken");
        assert!(name_problem(&vars, "width", Some("width")).is_none());
        assert!(name_problem(&vars, "in", None).is_some(), "a unit");
        assert!(name_problem(&vars, "depth", None).is_none());
        assert!(value_problem(&vars, "depth", "=half*2").is_none());
        assert!(value_problem(&vars, "depth", "=nope").is_some());
        assert!(value_problem(&vars, "depth", "12 +").is_some());
        let cycle = value_problem(&vars, "width", "=half*2").unwrap().english();
        assert!(cycle.contains("itself"), "{cycle}");
    }

    #[test]
    fn drawing_text_follows_a_rename() {
        assert_eq!(
            rename_in_text("W {{width}} / {{width/2 + widths}}", "width", "plate"),
            "W {{plate}} / {{plate/2 + widths}}"
        );
        assert_eq!(
            rename_in_text("{{\"width \" + width}} {{max(width, 2)}}", "width", "w"),
            "{{\"width \" + w}} {{max(w, 2)}}"
        );
        assert_eq!(
            rename_in_text("no braces width", "width", "w"),
            "no braces width"
        );
    }

    // ------------------------------------------- through the mock kernel

    use crate::LaunchOptions;
    use crate::sketch_edit::{Editor, Mods};
    use cad_commands::CommandHandler;
    use cad_core::document::OriginPlane;
    use cad_sketch::{ConstraintId, Point2};
    use serde_json::json;
    use std::time::{Duration, Instant};

    const W: f64 = 1200.0;
    const H: f64 = 900.0;

    fn state() -> AppState {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        settle(&mut s);
        s
    }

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

    fn click(s: &mut AppState, p: Point2) {
        let d = s.active().unwrap();
        let (x, y) = d
            .camera
            .project(d.sketch_to_world(p).unwrap(), W, H)
            .unwrap();
        s.sketch_pointer_move(x, y, W, H, Mods::default());
        s.sketch_click(x, y, W, H, Mods::default());
        settle(s);
    }

    fn typed(s: &mut AppState, text: &str) {
        for c in text.chars() {
            assert!(s.text_input(&c.to_string(), Some(c), false), "{c}");
        }
    }

    fn editor(s: &AppState) -> &Editor {
        s.sketch_editor().unwrap()
    }

    fn vars(s: &AppState) -> Vec<Variable> {
        s.active().unwrap().state.variables().to_vec()
    }

    /// A variable's row right-clicked: what it says as the variable has a
    /// description, varies, or is used, and while a sketch is open.
    #[test]
    fn a_variables_menu_says_what_can_be_done_with_it() {
        use crate::menus::{MenuEntry, MenuItem};
        let mut s = state();
        run(&mut s, "file.new", Value::Null).unwrap();
        let set = json!({ "name": "width", "expression": "40" });
        run(&mut s, "variable.set", set).unwrap();
        let menu = |s: &mut AppState| -> Vec<MenuItem> {
            s.open_variable_menu("width", (0.0, 0.0));
            let entries = s.menu.take().unwrap().entries;
            let items = entries.into_iter().filter_map(|e| match e {
                MenuEntry::Item(i) => Some(i),
                MenuEntry::Separator => None,
            });
            items.collect()
        };
        let labels =
            |m: &[MenuItem]| -> Vec<String> { m.iter().map(|i| i.label.clone()).collect() };
        let m = menu(&mut s);
        assert_eq!(
            labels(&m),
            [
                "Rename",
                "Add Description",
                "Vary by Configuration",
                "Delete"
            ]
        );
        assert!(m.iter().all(|i| i.enabled));
        assert!(rows(s.active().unwrap())[0].selected);

        // Add Description types it under the name
        let (id, args) = m[1].command.clone().unwrap();
        run(&mut s, id, args).unwrap();
        typed(&mut s, "Across");
        assert!(s.text_input("enter", None, false));
        settle(&mut s);
        assert_eq!(rows(s.active().unwrap())[0].comment, "Across");
        let (id, args) = m[2].command.clone().unwrap();
        run(&mut s, id, args).unwrap();
        assert!(rows(s.active().unwrap())[0].varies);
        assert_eq!(
            labels(&menu(&mut s))[1..3],
            ["Edit Description", "Same in Every Configuration"]
        );

        // used by another: Delete waits, saying by what
        let set = json!({ "name": "half", "expression": "=width/2" });
        run(&mut s, "variable.set", set).unwrap();
        let delete = menu(&mut s).pop().unwrap();
        assert!(!delete.enabled);
        assert_eq!(
            delete.note.as_deref(),
            Some("width is used by half. Change those first.")
        );

        // a sketch open: nothing in it can be done
        let d = s.active().unwrap();
        let top = d.plane_object(OriginPlane::Top).unwrap().to_string();
        run(&mut s, "selection.set", json!({ "object": top })).unwrap();
        run(&mut s, "sketch.line", Value::Null).unwrap();
        assert!(s.active().unwrap().session().is_some());
        assert!(menu(&mut s).iter().all(|i| !i.enabled && i.note.is_some()));
    }

    /// A variable typed in the Variables
    /// tab, a dimension bound to it by typing `=width/2`, the sketch
    /// following a change of it, a rename following everywhere, a delete
    /// refused while it is used, undo.
    #[test]
    fn a_dimension_follows_a_variable_through_change_rename_and_undo() {
        let mut s = state();
        run(&mut s, "variable.new", Value::Null).unwrap();
        assert_eq!(s.active().unwrap().left_tab, PartTab::Variables);
        typed(&mut s, "width");
        assert!(s.text_input("tab", None, false));
        typed(&mut s, "40");
        assert!(s.text_input("enter", None, false));
        settle(&mut s);
        assert_eq!(vars(&s)[0].name, "width");
        assert_eq!(vars(&s)[0].value, 40.0);
        // a refused name stays in its field, saying why
        run(&mut s, "variable.new", Value::Null).unwrap();
        typed(&mut s, "in");
        assert!(s.text_input("tab", None, false));
        let d = s.active().unwrap();
        assert!(d.pane.variable_error.is_some());
        assert!(d.pane.typing.is_some());
        assert!(s.text_input("escape", None, false));

        // a line, a Automode Dimension on it, typed as an expression
        let top = s
            .active()
            .unwrap()
            .plane_object(OriginPlane::Top)
            .unwrap()
            .to_string();
        run(&mut s, "selection.set", json!({ "object": top })).unwrap();
        run(&mut s, "sketch.line", Value::Null).unwrap();
        click(&mut s, [5.0, 5.0]);
        click(&mut s, [30.0, 9.0]);
        run(&mut s, "sketch.cancel", Value::Null).unwrap();
        run(&mut s, "sketch.cancel", Value::Null).unwrap();
        run(
            &mut s,
            "sketch.select",
            json!({ "items": [{ "type": "edge", "geo": 0 }] }),
        )
        .unwrap();
        run(&mut s, "constraint.dimension", Value::Null).unwrap();
        click(&mut s, [18.0, 20.0]);
        assert!(editor(&s).dim_edit.is_some());
        typed(&mut s, "=width/2");
        assert!(s.text_input("enter", None, false));
        settle(&mut s);
        let c = |s: &AppState| editor(s).constraint(ConstraintId(0)).cloned().unwrap();
        assert_eq!(c(&s).expression.as_deref(), Some("=width/2"));
        assert!((c(&s).value.unwrap() - 20.0).abs() < 1e-9);
        assert_eq!(
            editor(&s).history.undo_label(),
            Some("Dimension"),
            "one step"
        );

        // variables change outside the sketch: it is its own undo step
        let refused = run(
            &mut s,
            "variable.set",
            json!({ "name": "width", "expression": "60" }),
        );
        assert_eq!(
            refused,
            Err(cad_words::Text::from(crate::app_state::FINISH_FIRST))
        );
        run(&mut s, "sketch.exit", Value::Null).unwrap();
        assert_eq!(
            vars(&s)[0].used_by,
            vec!["Sketch1".to_owned()],
            "whatever uses it"
        );
        // a change of the variable moves the line, in the view too: the
        // model is shown again
        let shown = |s: &AppState| {
            s.active()
                .unwrap()
                .sketches
                .values()
                .next()
                .map(|(state, _)| match &state.geometry[0].geometry {
                    cad_sketch::Geometry::Line { start, end } => {
                        ((end[0] - start[0]).powi(2) + (end[1] - start[1]).powi(2)).sqrt()
                    }
                    other => panic!("{other:?}"),
                })
        };
        let was = shown(&s).unwrap();
        run(
            &mut s,
            "variable.set",
            json!({ "name": "width", "expression": "60" }),
        )
        .unwrap();
        settle(&mut s);
        assert_eq!(vars(&s)[0].used_by, vec!["Sketch1".to_owned()]);
        assert!(shown(&s).unwrap() > was + 5.0, "{was} -> {:?}", shown(&s));
        let refused = run(&mut s, "variable.delete", json!({ "name": "width" })).unwrap_err();
        assert!(refused.contains("Sketch1"), "{refused}");
        run(
            &mut s,
            "variable.rename",
            json!({ "from": "width", "to": "plate" }),
        )
        .unwrap();
        assert_eq!(vars(&s)[0].name, "plate");
        let sketch = s.active().unwrap().state.part.as_ref().unwrap().features[0]
            .name
            .clone();
        run(
            &mut s,
            "sketch.edit",
            json!({ "sketch": sketch.to_string() }),
        )
        .unwrap();
        settle(&mut s);
        assert_eq!(c(&s).expression.as_deref(), Some("=plate/2"));
        assert!((c(&s).value.unwrap() - 30.0).abs() < 1e-9);
        // it follows a variable: it opens on its expression, to edit it, and Esc leaves it bound
        s.sketch_edit_dimension(ConstraintId(0));
        assert_eq!(
            editor(&s)
                .dim_edit
                .as_ref()
                .map(|d| d.field.text().to_owned()),
            Some("=plate/2".to_owned())
        );
        assert!(s.text_input("escape", None, false));
        assert_eq!(c(&s).expression.as_deref(), Some("=plate/2"));
        // unlinked, it keeps its value and is typed in again
        run(&mut s, "variable.unlink_field", json!({ "dimension": 0 })).unwrap();
        settle(&mut s);
        assert_eq!(c(&s).expression, None);
        assert!((c(&s).value.unwrap() - 30.0).abs() < 1e-9);
        s.sketch_edit_dimension(ConstraintId(0));
        typed(&mut s, "25");
        assert!(s.text_input("enter", None, false));
        settle(&mut s);
        assert_eq!(c(&s).expression, None);
        assert!((c(&s).value.unwrap() - 25.0).abs() < 1e-9);
        // the value typed, then the unlink
        run(&mut s, "edit.undo", Value::Null).unwrap();
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert_eq!(
            c(&s).expression.as_deref(),
            Some("=plate/2"),
            "undo binds it again"
        );
    }

    /// In a sketch the variables wait (the sketch is one
    /// step of the engine's that Discard takes back whole): + is refused
    /// saying why, greyed in the tab, and a value typed meanwhile stays in
    /// its field with the reason under it; nothing is dropped, nothing
    /// sent. Out of the sketch the same typing takes.
    #[test]
    fn in_a_sketch_a_typed_variable_waits_in_its_field_saying_why() {
        use crate::app_state::FINISH_FIRST;
        let mut s = state();
        let top = s
            .active()
            .unwrap()
            .plane_object(OriginPlane::Top)
            .unwrap()
            .to_string();
        run(&mut s, "selection.set", json!({ "object": top })).unwrap();
        run(&mut s, "sketch.line", Value::Null).unwrap();
        click(&mut s, [5.0, 5.0]);
        click(&mut s, [30.0, 9.0]);
        run(&mut s, "sketch.cancel", Value::Null).unwrap();
        assert!(s.active().unwrap().session().is_some());
        assert_eq!(variables_wait(s.active().unwrap()), Some(FINISH_FIRST));
        assert_eq!(
            run(&mut s, "variable.new", Value::Null),
            Err(cad_words::Text::from(FINISH_FIRST))
        );
        assert_eq!(s.active().unwrap().left_tab, PartTab::Variables);
        assert!(s.active().unwrap().pane.typing.is_none());
        // a name and value typed while it opened: kept in the field
        s.commit_variable_field(PartField::NewVariable(Some("w".into())), "40".into(), true);
        settle(&mut s);
        let d = s.active().unwrap();
        assert_eq!(
            d.pane
                .variable_error
                .as_ref()
                .map(|e| e.english())
                .as_deref(),
            Some(FINISH_FIRST.english())
        );
        let t = d.pane.typing.as_ref().expect("the field stays open");
        assert_eq!(t.target, PartField::NewVariable(Some("w".into())));
        assert_eq!(t.buf.text, "40");
        assert!(vars(&s).is_empty(), "nothing sent");
        assert!(s.text_input("escape", None, false));
        run(&mut s, "sketch.exit", Value::Null).unwrap();
        assert_eq!(variables_wait(s.active().unwrap()), None);
        run(&mut s, "variable.new", Value::Null).unwrap();
        typed(&mut s, "w");
        assert!(s.text_input("tab", None, false));
        typed(&mut s, "40");
        assert!(s.text_input("enter", None, false));
        settle(&mut s);
        assert_eq!(vars(&s)[0].name, "w");
        assert_eq!(vars(&s)[0].value, 40.0);
    }

    /// Names are letters of any script; a renamed variable
    /// is still read by its former name in a drawing's text (one closed
    /// through the rename says it), never offered, and a variable made
    /// with that name takes it.
    #[test]
    fn names_of_any_script_and_former_names_read_on() {
        let mut s = state();
        assert!(name_problem(&[], "länge", None).is_none());
        run(
            &mut s,
            "variable.set",
            json!({ "name": "länge", "expression": "40" }),
        )
        .unwrap();
        run(
            &mut s,
            "variable.set",
            json!({ "name": "幅", "expression": "=länge/2" }),
        )
        .unwrap();
        assert_eq!(vars(&s)[1].value, 20.0);
        run(
            &mut s,
            "variable.rename",
            json!({ "from": "länge", "to": "width" }),
        )
        .unwrap();
        assert_eq!(vars(&s)[0].former, ["länge"]);
        assert_eq!(vars(&s)[1].expression, "=width/2");
        let names = part_names(s.active().unwrap());
        let old = names
            .iter()
            .find(|n| n.name == "länge")
            .expect("read by it");
        assert!(old.former);
        assert_eq!(old.value, TextValue::Number(40.0));
        assert!(names.iter().any(|n| n.name == "width" && !n.former));
        run(
            &mut s,
            "variable.set",
            json!({ "name": "länge", "expression": "7" }),
        )
        .unwrap();
        assert!(vars(&s)[0].former.is_empty(), "the new one has the name");
        let names = part_names(s.active().unwrap());
        assert_eq!(names.iter().filter(|n| n.name == "länge").count(), 1);
    }

    /// A dimension's typed expression shows in place when it does not read.
    #[test]
    fn a_bad_expression_stays_in_its_field_with_why() {
        let mut s = state();
        let top = s
            .active()
            .unwrap()
            .plane_object(OriginPlane::Top)
            .unwrap()
            .to_string();
        run(&mut s, "selection.set", json!({ "object": top })).unwrap();
        run(&mut s, "sketch.line", Value::Null).unwrap();
        click(&mut s, [5.0, 5.0]);
        click(&mut s, [30.0, 9.0]);
        run(&mut s, "sketch.cancel", Value::Null).unwrap();
        run(&mut s, "sketch.cancel", Value::Null).unwrap();
        run(
            &mut s,
            "sketch.select",
            json!({ "items": [{ "type": "edge", "geo": 0 }] }),
        )
        .unwrap();
        run(&mut s, "constraint.dimension", Value::Null).unwrap();
        click(&mut s, [18.0, 20.0]);
        typed(&mut s, "=nope*2");
        assert!(s.text_input("enter", None, false));
        let e = editor(&s).dim_edit.clone().expect("still open");
        assert_eq!(e.field.text(), "=nope*2");
        assert!(e.field.error.unwrap().contains("nope"));
    }
}
