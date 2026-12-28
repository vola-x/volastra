//! Each solid body's part number and description in the app, without GPUI:
//! the part's rule typed in the Properties panel's Bodies section, a body's
//! own rule or one configuration's text typed in the Configuration table,
//! and the names a rule reads. The engine keeps them and works out what
//! each comes to (`property.set_body_rule`, `configuration.set_body`); each
//! change is one undo step. Views: `properties_panel.rs` (the Bodies
//! section), `outliner` rows (each body's number), `configurations_view.rs`
//! (the Bodies groups).

use crate::app_state::{AppState, KernelReply, OpenDocument, block, human_text};
use crate::busy::Task;
use crate::docks::PanelId;
use crate::part_state::PartField;
use cad_core::document::Variable;
use cad_core::ids::{ConfigurationId, ObjectName};
use cad_core::properties::{BodyField, BodyNumber};
use cad_protocol::methods::configuration as pc;
use cad_protocol::methods::property as pp;
use cad_words::ui::app_body_numbers as words;
use serde_json::Value;

/// The part's rule, part number then description, when the part has two
/// or more solid bodies (else no Bodies section).
pub fn rule(d: &OpenDocument) -> Option<&[String; 2]> {
    d.state.part.as_ref()?.body_rule.as_ref()
}

/// Each solid body's number and description in the configuration showing.
pub fn numbers(d: &OpenDocument) -> &[BodyNumber] {
    d.state
        .part
        .as_ref()
        .map_or(&[][..], |p| p.body_numbers.as_slice())
}

/// The body `id`'s number in the configuration showing, for its Outliner
/// row.
pub fn number_of<'a>(d: &'a OpenDocument, id: &ObjectName) -> Option<&'a BodyNumber> {
    numbers(d).iter().find(|n| &n.body == id)
}

fn at(field: BodyField) -> usize {
    match field {
        BodyField::PartNumber => 0,
        BodyField::Description => 1,
    }
}

/// The names a body's rule reads beyond the variables, each with what it
/// is, as the variables' list shows them: so they are coloured as names,
/// not as names of nothing, and offered as they are typed.
const NAMES: [(&str, cad_words::Msg); 5] = [
    ("body", words::THE_BODYS_NAME),
    ("configuration", words::THE_CONFIGURATIONS_NAME),
    ("part_number", words::THE_PARTS_PART_NUMBER),
    ("description", words::THE_PARTS_DESCRIPTION),
    ("title", words::THE_PARTS_NAME),
];

/// The variables, then the names only a body's rule reads.
pub fn rule_names(vars: &[Variable]) -> Vec<Variable> {
    let mut out = vars.to_vec();
    for (name, says) in NAMES {
        if out.iter().any(|v| v.name == name) {
            continue;
        }
        out.push(Variable {
            name: name.into(),
            comment: says.text().into(),
            // a text, not a number: the list says no value for it
            error: Some(cad_words::Text::default()),
            ..Default::default()
        });
    }
    out
}

/// Whether the field being typed is one of a body's (its rule, its own, a
/// configuration's): its `{{names}}` are a rule's.
pub fn typing_body(d: &OpenDocument) -> bool {
    matches!(
        d.pane.typing.as_ref().map(|e| &e.target),
        Some(PartField::BodyRule(_) | PartField::ConfigurationBody { .. })
    )
}

fn field_arg(args: &Value) -> Result<BodyField, cad_words::Text> {
    match args.get("field").and_then(Value::as_str) {
        Some("description") => Ok(BodyField::Description),
        Some("part_number") | None => Ok(BodyField::PartNumber),
        Some(other) => Err(words::a_body_has_no_other(&other)),
    }
}

fn id_arg(args: &Value) -> Option<ConfigurationId> {
    args.get("id").and_then(Value::as_u64).map(ConfigurationId)
}

fn body_arg(args: &Value) -> Result<ObjectName, cad_words::Text> {
    args.get("body")
        .and_then(Value::as_str)
        .map(|b| ObjectName(b.to_owned()))
        .ok_or_else(|| words::WHICH_BODY.into())
}

/// What a cell of the table holds: kept and shown, in configuration `id`
/// (none: the All configurations column).
fn cell_text(
    d: &OpenDocument,
    body: &ObjectName,
    field: BodyField,
    id: Option<ConfigurationId>,
) -> String {
    let Some(x) = d.pane.configuration_table.as_ref() else {
        return String::new();
    };
    let Some(row) = x
        .bodies
        .iter()
        .find(|r| &r.body == body && r.field == field)
    else {
        return String::new();
    };
    match id {
        // its own rule, else the part's to start from
        None => row.all.clone().unwrap_or_else(|| row.rule.clone()),
        // what it comes to there, to type over
        Some(id) => x
            .configurations
            .iter()
            .position(|c| *c == id)
            .and_then(|k| row.cells.get(k))
            .map(|c| {
                if c.source == cad_core::properties::BodySource::Configuration {
                    c.value.clone()
                } else {
                    c.shown.clone()
                }
            })
            .unwrap_or_default(),
    }
}

impl AppState {
    /// The body numbers' commands; `None` for anything else.
    pub(crate) fn body_number_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            // {"field"}: typing starts in the part's rule
            "property.edit_body_rule" => self.begin_body_rule(args),
            // {"field", "text"}: empty, the default rule again
            "property.set_body_rule" => field_arg(args).and_then(|f| {
                let text = args.get("text").and_then(Value::as_str).unwrap_or_default();
                self.set_body_rule(f, text.to_owned())
            }),
            // {"body", "field", "id"?}: typing starts in the table's cell,
            // the All configurations column without an id
            "configuration.edit_body" => self.begin_body_cell(args),
            // {"body", "field", "id"?, "text"}: empty, the rule again
            "configuration.set_body" => (|| {
                let body = body_arg(args)?;
                let field = field_arg(args)?;
                let text = args.get("text").and_then(Value::as_str).unwrap_or_default();
                self.set_body_text(id_arg(args), body, field, text.to_owned())
            })(),
            // {"bodies"?, "role"}: what they are; the
            // bodies selected in the Outliner without bodies
            "property.set_body_role" => self.set_body_role(args),
            // {"field"?}: the table, on Properties, at the bodies
            // {"item"?}: that item's part, open here, from the release
            // dialog
            "property.body_table" => self.body_table(args),
            _ => return None,
        };
        Some(r)
    }

    /// The Configuration table at the bodies' numbers: of the part showing,
    /// or of the item `{"item"}` names where it is open here, the dialog it
    /// was asked from closed.
    fn body_table(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        if let Some(item) = args
            .get("item")
            .cloned()
            .and_then(|v| serde_json::from_value::<pdm_protocol::ItemId>(v).ok())
        {
            let index = self
                .pdm
                .docs
                .links
                .iter()
                .find(|(_, l)| l.item == item)
                .map(|(d, _)| *d)
                .and_then(|doc| self.documents.iter().position(|d| d.id == doc))
                .ok_or(cad_words::Text::from(words::OPEN_IT_HERE_TO_CHANGE_ITS))?;
            self.pdm.view.dialog = None;
            // one the Add's tree opened out of sight takes a tab
            self.unhide(index);
            self.show_part(index);
        }
        self.open_configuration_table(None);
        if let Some(d) = self.active_mut() {
            d.pane.configuration_side = crate::app_state::configurations::TableSide::Properties;
        }
        Ok(())
    }

    fn begin_body_rule(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        self.propertied(true)?;
        let field = field_arg(args)?;
        self.dock_show(PanelId::ModelProperties);
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let text = rule(d)
            .map(|r| r[at(field)].clone())
            .ok_or(cad_words::Text::from(words::THE_PART_HAS_ONE_SOLID_BODY))?;
        d.pane.property_error = None;
        d.begin_typing(PartField::BodyRule(field), text);
        Ok(())
    }

    fn begin_body_cell(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        self.propertied(true)?;
        let body = body_arg(args)?;
        let field = field_arg(args)?;
        let id = id_arg(args);
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let text = cell_text(d, &body, field, id);
        d.pane.configuration_error = None;
        d.begin_typing(PartField::ConfigurationBody { id, body, field }, text);
        Ok(())
    }

    /// What was typed into a body's field: nothing changed sends nothing.
    pub(crate) fn commit_body_field(
        &mut self,
        target: PartField,
        text: String,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        match target {
            PartField::BodyRule(field) => {
                if rule(d).is_some_and(|r| r[at(field)] == text) {
                    return Ok(());
                }
                self.set_body_rule(field, text)
            }
            PartField::ConfigurationBody { id, body, field } => {
                if cell_text(d, &body, field, id) == text {
                    return Ok(());
                }
                self.set_body_text(id, body, field, text)
            }
            _ => Ok(()),
        }
    }

    fn set_body_rule(&mut self, field: BodyField, text: String) -> Result<(), cad_words::Text> {
        let doc = self.propertied(true)?;
        let p = pp::SetBodyRuleParams { doc, field, text };
        self.body_request(doc, words::EDIT_BODY_RULE, move |k| {
            block(k.property_set_body_rule(p))
        });
        Ok(())
    }

    /// Says what bodies are: a piece of the part, its own
    /// part or a modelling helper, by their lasting ids (`Body::id`).
    fn set_body_role(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        use cad_core::properties::BodyRole;
        let role: BodyRole = args
            .get("role")
            .cloned()
            .and_then(|r| serde_json::from_value(r).ok())
            .ok_or(cad_words::Text::from(words::WHICH_ROLE_PART_OWN_OR))?;
        let doc = self.propertied(true)?;
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.state.part.is_none() {
            return Err(words::ONLY_A_PARTS_BODIES_CAN_BE.into());
        }
        let named: Vec<ObjectName> = match args.get("bodies").and_then(Value::as_array) {
            Some(l) => l
                .iter()
                .filter_map(Value::as_str)
                .map(ObjectName::from)
                .collect(),
            // the rows selected, by their lasting ids
            None => d
                .body_rows_selected()
                .iter()
                .filter_map(|n| d.body_by_name(n))
                .map(|b| b.id.clone())
                .collect(),
        };
        if named.is_empty() {
            return Err(words::SELECT_A_BODY_FIRST.into());
        }
        let p = pp::SetBodyRoleParams {
            doc,
            bodies: named,
            role,
        };
        self.body_request(doc, words::SET_BODY_ROLE, move |k| {
            block(k.property_set_body_role(p))
        });
        Ok(())
    }

    fn set_body_text(
        &mut self,
        id: Option<ConfigurationId>,
        body: ObjectName,
        field: BodyField,
        text: String,
    ) -> Result<(), cad_words::Text> {
        let doc = self.propertied(true)?;
        let p = pc::SetBodyParams {
            doc,
            id,
            body,
            field,
            text,
        };
        self.body_request(doc, words::EDIT_BODY_NUMBER, move |k| {
            block(k.configuration_set_body(p))
        });
        Ok(())
    }

    /// A body's text in `doc`, open or not: empty, the rule again. Copy as
    /// New Item clears its original's numbers with it.
    pub(crate) fn body_text_set_on(
        &mut self,
        doc: cad_core::ids::DocId,
        id: Option<ConfigurationId>,
        body: ObjectName,
        field: BodyField,
        text: String,
    ) {
        let p = pc::SetBodyParams {
            doc,
            id,
            body,
            field,
            text,
        };
        self.body_request(doc, words::EDIT_BODY_NUMBER, move |k| {
            block(k.configuration_set_body(p))
        });
    }

    /// Sends one change; the document's new state comes back. A number
    /// builds nothing: nothing holds the app for it.
    fn body_request(
        &mut self,
        doc: cad_core::ids::DocId,
        what: cad_words::Msg,
        job: impl FnOnce(
            &cad_kernel::KernelClient,
        ) -> Result<cad_core::document::DocumentState, cad_kernel::KernelError>
        + Send
        + 'static,
    ) {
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
}

/// What the checks of the bodies' numbers found.
pub fn checks(d: &OpenDocument) -> Option<&cad_core::properties::BodyChecks> {
    d.state.part.as_ref()?.body_checks.as_ref()
}

/// Whether body `id`'s number clashes in configuration `at` (none: the one
/// showing).
pub fn clashes(d: &OpenDocument, id: &ObjectName, at: Option<ConfigurationId>) -> bool {
    let at = at.or_else(|| d.configurations().iter().find(|c| c.showing).map(|c| c.id));
    checks(d).is_some_and(|c| {
        c.clashes.iter().any(|x| {
            x.bodies.contains(id)
                && (x.configurations.is_empty() || at.is_none_or(|a| x.configurations.contains(&a)))
        })
    })
}

/// Whether body `id` is one shape under several numbers.
pub fn alike(d: &OpenDocument, id: &ObjectName) -> bool {
    checks(d).is_some_and(|c| c.alike.iter().any(|x| &x.body == id))
}

/// A body's name as the part's state has it.
fn label(d: &OpenDocument, id: &ObjectName) -> String {
    d.body_by_id(id)
        .map_or_else(|| id.to_string(), |b| b.label.clone())
}

/// The Bodies section's warning: what clashes and what to change, by why
/// it clashes: different bodies given one number want the body's name in
/// the rule; one body whose shape changes between configurations wants the
/// configuration, or a variable that differs between them. None without a
/// clash.
pub fn clash_said(d: &OpenDocument) -> Option<String> {
    let c = checks(d)?;
    let first = c.clashes.first()?;
    // in the document's order, not the order they were checked in
    let names: Vec<String> = d
        .configurations()
        .iter()
        .filter(|c| first.configurations.contains(&c.id))
        .map(|c| c.name.clone())
        .collect();
    let bodies: Vec<String> = first.bodies.iter().map(|b| label(d, b)).collect();
    let mut said = match bodies.as_slice() {
        [one] => {
            words::number_is_given_to_one_whose(&cad_words::and_list(&names), &first.number, &one)
                .to_string()
        }
        _ => words::number_is_given_to_bodies_of(&cad_words::and_list(&bodies), &first.number)
            .to_string(),
    };
    if c.clashes.len() > 1 {
        said.push_str(&words::count_more_numbers_clash(c.clashes.len() - 1).to_string());
    }
    Some(said)
}

/// Why the part cannot be released, added or committed while its numbers
/// clash (an Add and a commit): "SHOW-Shelf is given to bodies of
/// different shapes", or how many are. None without a clash. The server
/// refuses it too, from the manifest's `clashes`
/// (`Manifest::numbers_refused`).
pub fn release_refused(d: &OpenDocument) -> Option<cad_words::Text> {
    refused_by(checks(d)?)
}

/// [`release_refused`] of checks however they came: the part open, or its
/// file as an assembly read it (`LinkedPart::body_checks`).
pub fn refused_by(c: &cad_core::properties::BodyChecks) -> Option<cad_words::Text> {
    match c.clashes.as_slice() {
        [] => None,
        [one] => Some(words::number_is_given_to_bodies_of_2(&one.number)),
        many => Some(words::count_part_numbers_are_given_to(&many.len())),
    }
}

/// The clashes as a commit's manifest lists them: bodies and configurations
/// by name, for the server to refuse a release with and the release dialog
/// to show.
pub fn manifest_clashes(d: &OpenDocument) -> Vec<pdm_protocol::BodyNumberClash> {
    let Some(c) = checks(d) else {
        return vec![];
    };
    c.clashes
        .iter()
        .map(|x| pdm_protocol::BodyNumberClash {
            number: x.number.clone(),
            bodies: x.bodies.iter().map(|b| label(d, b)).collect(),
            // in the document's order
            configurations: d
                .configurations()
                .iter()
                .filter(|c| x.configurations.contains(&c.id))
                .map(|c| c.name.clone())
                .collect(),
        })
        .collect()
}

/// Each body's part number in the configuration showing, as a commit's
/// manifest lists them: what it sends when the engine's
/// table was not read. None where the part has no Bodies section.
pub fn showing_uses(d: &OpenDocument) -> Vec<pdm_protocol::BodyNumberUse> {
    if rule(d).is_none() {
        return vec![];
    }
    let all = d.configurations();
    let showing = all.iter().find(|c| c.showing);
    // one made to show something gives none, and says
    // nothing of the others
    if all.len() > 1 && showing.is_some_and(|c| c.display_only) {
        return vec![];
    }
    let configuration = (all.iter().filter(|c| !c.display_only).count() > 1)
        .then_some(showing)
        .flatten()
        .map(|c| c.name.clone());
    numbers(d)
        .iter()
        .filter(|n| !n.part_number.shown.trim().is_empty())
        .map(|n| pdm_protocol::BodyNumberUse {
            number: n.part_number.shown.trim().to_owned(),
            body: label(d, &n.body),
            configuration: configuration.clone(),
        })
        .collect()
}

/// Each body's part number in each configuration, from the engine's
/// configuration table: what a commit's manifest lists. A
/// body a configuration does not have is left out of it, and so is a
/// configuration `names` does not list (one made to show something); a name none: the part's (it has one other).
pub fn table_uses(
    t: &pc::Table,
    names: &std::collections::HashMap<ConfigurationId, Option<String>>,
) -> Vec<pdm_protocol::BodyNumberUse> {
    let mut out = Vec::new();
    for row in t.bodies.iter().filter(|r| r.field == BodyField::PartNumber) {
        for (i, cell) in row.cells.iter().enumerate() {
            let number = cell.shown.trim();
            if number.is_empty() || row.absent.get(i).copied().unwrap_or(false) {
                continue;
            }
            let Some(configuration) = t.configurations.get(i).and_then(|c| names.get(c)) else {
                continue;
            };
            let configuration = configuration.clone();
            out.push(pdm_protocol::BodyNumberUse {
                number: number.to_owned(),
                body: row.label.clone(),
                configuration,
            });
        }
    }
    out
}

/// The Bodies section's hint: a body of one shape under several numbers.
pub fn alike_said(d: &OpenDocument) -> Option<String> {
    let c = checks(d)?;
    let first = c.alike.first()?;
    let mut said =
        words::body_is_the_same_shape_in(&label(d, &first.body), &first.numbers.len()).to_string();
    if c.alike.len() > 1 {
        said.push_str(&words::count_more_bodies_too(&(c.alike.len() - 1)).to_string());
    }
    Some(said)
}

/// What the checks could not look at: configurations not built as the part
/// now is.
pub fn unchecked_said(d: &OpenDocument) -> Option<String> {
    let n = checks(d)?.unchecked.len();
    (n > 0).then(|| words::n_are_not_built_yet_so(n).to_string())
}
